//! Папки, исключённые из медиатеки: узел запоминает их локально (в настройках), сразу убирает их записи из
//! медиатеки и пропускает эти папки (с вложенными) при следующих поисках, в том числе на Android.
//! Список локальный: в журнал событий не пишется и семье не передаётся.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::extract::State;
use axum::Json;
use rusqlite::{params, Connection};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

/// Ключ настройки (только этот узел): пути по одному в строке.
pub const KEY: &str = "media_excluded_dirs";

/// Путь для сравнения: прямые косые черты, без `\\?\` и завершающей черты, в нижнем регистре.
pub fn normalize(path: &str) -> String {
    let s = path.trim().replace('\\', "/");
    let s = s.strip_prefix("//?/").unwrap_or(&s);
    let s = s.trim_end_matches('/');
    s.to_lowercase()
}

/// Путь лежит в папке или совпадает с ней: сравнение по границе имени (`муз` не закрывает `музыка`).
fn under(path_norm: &str, dir_norm: &str) -> bool {
    if dir_norm.is_empty() {
        return false;
    }
    path_norm == dir_norm
        || path_norm
            .strip_prefix(dir_norm)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Исключён ли путь (файл или папка) хотя бы одной из исключённых папок.
pub fn is_excluded(list: &[String], path: &str) -> bool {
    let p = normalize(path);
    if p.is_empty() {
        return false;
    }
    list.iter().any(|dir| under(&p, &normalize(dir)))
}

/// Исключённые папки этого устройства.
pub fn list(node: &Node) -> Vec<String> {
    node.get_setting(KEY)
        .ok()
        .flatten()
        .unwrap_or_default()
        .split('\n')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn store(node: &Node, folders: &[String]) -> AppResult<()> {
    node.set_setting(KEY, &folders.join("\n"))
}

fn is_covered(list: &[String], folder: &str) -> bool {
    is_excluded(list, folder)
}

/// Добавить папку (с вложенными). Уже закрытая родительская папка дубля не даёт, вложенные записи убираются.
pub fn add(node: &Node, folder: &str) -> AppResult<Vec<String>> {
    let folder = folder.trim();
    if folder.is_empty() {
        return Err(AppError::bad_request("folder is required"));
    }
    let current = list(node);
    if is_covered(&current, folder) {
        return Ok(current);
    }
    let mut next: Vec<String> = current
        .into_iter()
        .filter(|d| !is_excluded(std::slice::from_ref(&folder.to_string()), d))
        .collect();
    next.push(folder.to_string());
    store(node, &next)?;
    Ok(next)
}

/// Вернуть папку в медиатеку (список исключённых уменьшается; записи появятся при следующем поиске).
pub fn remove(node: &Node, folder: &str) -> AppResult<Vec<String>> {
    let folder = folder.trim();
    if folder.is_empty() {
        return Err(AppError::bad_request("folder is required"));
    }
    let key = normalize(folder);
    let current = list(node);
    let next: Vec<String> = current
        .into_iter()
        .filter(|d| normalize(d) != key)
        .collect();
    store(node, &next)?;
    Ok(next)
}

/// Сразу убрать из медиатеки записи файлов из исключённых папок. Файлы на диске не трогаются.
pub fn purge(conn: &Connection, list: &[String]) -> AppResult<u64> {
    if list.is_empty() {
        return Ok(0);
    }
    let mut removed = 0u64;
    let media: Vec<(String, String, String)> = {
        let mut stmt = conn.prepare("SELECT id, path, folder FROM local_media")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get::<_, String>(2).unwrap_or_default(),
            ))
        })?;
        rows.collect::<Result<_, _>>()?
    };
    for (id, path, folder) in media {
        // На Android путь — `content://`, папка хранится отдельным полем (относительно памяти телефона).
        let subject = if path.starts_with("content:") {
            folder.as_str()
        } else {
            path.as_str()
        };
        if is_excluded(list, subject) {
            removed += conn.execute("DELETE FROM local_media WHERE id=?1", params![id])? as u64;
        }
    }
    let photos: Vec<String> = {
        let mut stmt = conn.prepare("SELECT path FROM local_photos")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<Result<_, _>>()?
    };
    for path in photos {
        if is_excluded(list, &path) {
            removed +=
                conn.execute("DELETE FROM local_photos WHERE path=?1", params![path])? as u64;
        }
    }
    Ok(removed)
}

/// GET /api/media/excluded — исключённые папки (только этот узел).
pub async fn excluded_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    Ok(Json(json!({ "folders": list(&node) })))
}

#[derive(Deserialize)]
pub struct FolderRequest {
    folder: String,
}

/// POST /api/media/excluded — убрать папку (с вложенными) из медиатеки.
pub async fn excluded_add(
    State(node): State<Arc<Node>>,
    Json(body): Json<FolderRequest>,
) -> AppResult<Json<Value>> {
    // В папке могут быть десятки тысяч записей: работаем вне потоков сервера и одной транзакцией.
    tokio::task::spawn_blocking(move || {
        let folders = add(&node, &body.folder)?;
        let removed = {
            let conn = node.db.lock().expect("db lock");
            let tx = conn.unchecked_transaction()?;
            let removed = purge(&tx, &folders)?;
            tx.commit()?;
            removed
        };
        Ok(Json(json!({ "folders": folders, "removed": removed })))
    })
    .await
    .map_err(|e| AppError::internal(format!("exclude folder: {e}")))?
}

/// POST /api/media/excluded/restore — вернуть папку в медиатеку.
pub async fn excluded_restore(
    State(node): State<Arc<Node>>,
    Json(body): Json<FolderRequest>,
) -> AppResult<Json<Value>> {
    let folders = remove(&node, &body.folder)?;
    Ok(Json(json!({ "folders": folders })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_case_and_slashes() {
        let list = vec!["C:\\Users\\Ann\\Music".to_string()];
        assert!(is_excluded(&list, "c:/users/ann/music"));
        assert!(is_excluded(&list, "C:\\USERS\\ANN\\Music\\Album\\song.mp3"));
        assert!(is_excluded(&list, "C:/Users/Ann/Music/"));
        assert!(!is_excluded(&list, "C:/Users/Ann/Music2/song.mp3"));
    }

    #[test]
    fn similar_names_are_not_covered() {
        let list = vec!["/муз".to_string()];
        assert!(is_excluded(&list, "/муз/песня.mp3"));
        assert!(is_excluded(&list, "/МУЗ/песня.mp3"));
        assert!(!is_excluded(&list, "/музыка/песня.mp3"));
        assert!(!is_excluded(&list, "/музы/песня.mp3"));
    }

    #[test]
    fn nested_and_relative_paths() {
        let list = vec!["DCIM/Camera".to_string()];
        assert!(is_excluded(&list, "dcim/camera"));
        assert!(is_excluded(&list, "DCIM/Camera/2026/photo.jpg"));
        assert!(!is_excluded(&list, "DCIM/CameraRoll/photo.jpg"));
        assert!(!is_excluded(&list, ""));
    }

    #[test]
    fn add_removes_nested_duplicates_and_ignores_covered() {
        let dir = tempfile::tempdir().unwrap();
        let node = Node::open(crate::NodeConfig {
            data_dir: dir.path().to_path_buf(),
            node_name: "media-exclude".into(),
            local_port: 0,
            peer_port: 0,
            advertise_url: Some("http://127.0.0.1:0".into()),
        })
        .unwrap();
        let after_child = add(&node, "C:/Media/Photos/2026").unwrap();
        assert_eq!(after_child.len(), 1);
        // Родительская папка покрывает вложенную: вложенная запись убирается.
        let after_parent = add(&node, "c:\\media\\photos").unwrap();
        assert_eq!(after_parent.len(), 1);
        assert!(is_excluded(&after_parent, "C:/Media/Photos/2026/a.jpg"));
        // Повторное добавление вложенной ничего не меняет.
        assert_eq!(add(&node, "C:/Media/Photos/2026").unwrap().len(), 1);
        // Возврат убирает ровно свою папку.
        let after_remove = remove(&node, "C:/MEDIA/Photos").unwrap();
        assert!(after_remove.is_empty());
    }

    #[test]
    fn purge_removes_only_records_inside_excluded_folders() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(crate::db::SCHEMA).unwrap();
        crate::db::migrate_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO local_media(id, title, path, kind, size, mtime, created_at, folder)
             VALUES('lm-1', 'a.mp3', 'C:/Music/a.mp3', 'audio', 1, 1, 'x', ''),
                   ('lm-2', 'b.mp3', 'C:/Music2/b.mp3', 'audio', 1, 1, 'x', ''),
                   ('lm-3', 'c.mp3', 'content://media/1', 'audio', 1, 1, 'x', 'DCIM/Camera')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO local_photos(path, size, mtime) VALUES('C:/Music/p.jpg', 1, 1), ('C:/Music2/p.jpg', 1, 1)",
            [],
        )
        .unwrap();
        let list = vec!["C:/Music".to_string(), "dcim/camera".to_string()];
        let removed = purge(&conn, &list).unwrap();
        assert_eq!(removed, 3);
        let left: i64 = conn
            .query_row(
                "SELECT (SELECT COUNT(*) FROM local_media) + (SELECT COUNT(*) FROM local_photos)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 2);
    }
}
