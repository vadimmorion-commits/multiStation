//! Действия над локальными медиафайлами: перемещение в корзину и передача в хранилище файлов
//! (для «Поделиться»). Все действия только для взрослого устройства.

use crate::crypto;
use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::extract::{Path, State};
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::sync::Arc;

const MAX_IDS: usize = 1000;
/// Не больше, чем контакты и обновления: файл читается в память целиком.
const MAX_SHARE_BYTES: u64 = 256 * 1024 * 1024;

fn path_of(node: &Node, id: &str) -> AppResult<(String, String)> {
    let conn = node.db.lock().expect("db lock");
    conn.query_row(
        "SELECT path, title FROM local_media WHERE id=?1",
        params![id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .map_err(|_| AppError::not_found("media entry not found"))
}

/// Отправляет файлы в корзину. Для тестов и нестандартных систем `DPP_TRASH_DIR` переносит файлы в указанную папку.
fn move_to_trash(paths: &[String]) -> AppResult<()> {
    if paths.is_empty() {
        return Ok(());
    }
    if let Ok(dir) = std::env::var("DPP_TRASH_DIR") {
        std::fs::create_dir_all(&dir)?;
        for p in paths {
            let name = std::path::Path::new(p)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "file".into());
            let target = std::path::Path::new(&dir)
                .join(format!("{}-{name}", crate::crypto::random_token()));
            std::fs::rename(p, &target)
                .or_else(|_| std::fs::copy(p, &target).and_then(|_| std::fs::remove_file(p)))?;
        }
        return Ok(());
    }
    #[cfg(windows)]
    {
        // Список путей передаётся файлом в UTF-8: так не мешают кавычки, пробелы и русские имена.
        use std::os::windows::process::CommandExt;
        let list =
            std::env::temp_dir().join(format!("dpp-trash-{}.txt", crate::crypto::random_token()));
        std::fs::write(&list, paths.join("\n"))?;
        let script = format!(
            "Add-Type -AssemblyName Microsoft.VisualBasic; \
             Get-Content -LiteralPath '{}' -Encoding UTF8 | Where-Object {{ $_ }} | ForEach-Object {{ \
               try {{ [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile($_, 'OnlyErrorDialogs', 'SendToRecycleBin') }} catch {{ }} }}",
            list.display().to_string().replace('\'', "''")
        );
        let status = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &script,
            ])
            .creation_flags(0x0800_0000)
            .status();
        let _ = std::fs::remove_file(&list);
        status.map_err(|e| AppError::internal(format!("recycle bin: {e}")))?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        for p in paths {
            let ok = std::process::Command::new("gio")
                .args(["trash", p])
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if !ok {
                return Err(AppError::internal(
                    "cannot move to trash: `gio trash` is not available",
                ));
            }
        }
        Ok(())
    }
}

/// POST /api/media/local/trash {ids} — переместить файлы в корзину и убрать их из библиотеки.
pub async fn trash(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    crate::update::require_adult_for_update(&node)?;
    let ids: Vec<String> = body["ids"]
        .as_array()
        .ok_or_else(|| AppError::bad_request("ids must be a list"))?
        .iter()
        .filter_map(|v| v.as_str())
        .map(String::from)
        .collect();
    if ids.is_empty() || ids.len() > MAX_IDS {
        return Err(AppError::bad_request("ids must contain 1..1000 entries"));
    }
    let mut entries: Vec<(String, String)> = Vec::new();
    for id in &ids {
        if let Ok((path, _)) = path_of(&node, id) {
            entries.push((id.clone(), path));
        }
    }
    let content: Vec<&String> = entries
        .iter()
        .filter(|(_, p)| p.starts_with("content:"))
        .map(|(id, _)| id)
        .collect();
    let mut existing: Vec<String> = Vec::new();
    for (_, p) in &entries {
        if !p.starts_with("content:") && std::path::Path::new(p).is_file() {
            existing.push(p.clone());
        }
    }
    let to_trash = existing.clone();
    tokio::task::spawn_blocking(move || move_to_trash(&to_trash))
        .await
        .map_err(|e| AppError::internal(format!("trash task: {e}")))??;
    let mut results = Vec::new();
    let mut removed = 0;
    for (id, path) in &entries {
        if content.contains(&id) {
            results.push(json!({ "id": id, "status": "unsupported" }));
            continue;
        }
        let gone = !std::path::Path::new(path).exists();
        if gone {
            let conn = node.db.lock().expect("db lock");
            conn.execute("DELETE FROM local_media WHERE id=?1", params![id])?;
            removed += 1;
            results.push(json!({ "id": id, "status": "trashed" }));
        } else {
            results.push(json!({ "id": id, "status": "failed" }));
        }
    }
    crate::applog::important(
        &node,
        "info",
        "media",
        "Файлы перемещены в корзину",
        &format!("{removed} из {}", ids.len()),
    );
    Ok(Json(json!({ "results": results, "trashed": removed })))
}

/// POST /api/photos/trash {paths} — фото из папок фоторамки в корзину. Чужие пути не принимаются.
pub async fn trash_photos(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    crate::update::require_adult_for_update(&node)?;
    let paths: Vec<String> = body["paths"]
        .as_array()
        .ok_or_else(|| AppError::bad_request("paths must be a list"))?
        .iter()
        .filter_map(|v| v.as_str())
        .map(String::from)
        .collect();
    if paths.is_empty() || paths.len() > MAX_IDS {
        return Err(AppError::bad_request("paths must contain 1..1000 entries"));
    }
    let mut allowed: Vec<(String, String)> = Vec::new();
    let mut results = Vec::new();
    for p in &paths {
        match crate::photos::allowed_photo_path(&node, p) {
            Some(canon) => allowed.push((
                p.clone(),
                canon
                    .to_string_lossy()
                    .trim_start_matches(r"\\?\")
                    .to_string(),
            )),
            None => results.push(json!({ "id": p, "status": "failed" })),
        }
    }
    let to_trash: Vec<String> = allowed.iter().map(|(_, c)| c.clone()).collect();
    tokio::task::spawn_blocking(move || move_to_trash(&to_trash))
        .await
        .map_err(|e| AppError::internal(format!("trash task: {e}")))??;
    let mut trashed = 0;
    for (orig, canon) in &allowed {
        if std::path::Path::new(canon).exists() {
            results.push(json!({ "id": orig, "status": "failed" }));
        } else {
            trashed += 1;
            results.push(json!({ "id": orig, "status": "trashed" }));
        }
    }
    crate::applog::important(
        &node,
        "info",
        "media",
        "Фото перемещены в корзину",
        &format!("{trashed} из {}", paths.len()),
    );
    Ok(Json(json!({ "results": results, "trashed": trashed })))
}

/// POST /api/photos/import {path, share} — положить фото в хранилище файлов узла (для «Поделиться»).
pub async fn import_photo(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    crate::update::require_adult_for_update(&node)?;
    let share = body["share"].as_bool().unwrap_or(false);
    let path = body["path"]
        .as_str()
        .ok_or_else(|| AppError::bad_request("path is required"))?;
    let canon = crate::photos::allowed_photo_path(&node, path)
        .ok_or_else(|| AppError::not_found("photo not found in the photo folders"))?;
    let meta =
        std::fs::metadata(&canon).map_err(|_| AppError::not_found("photo is no longer on disk"))?;
    if meta.len() > MAX_SHARE_BYTES {
        return Err(AppError::bad_request(
            "file is too large to share (limit 256 MB)",
        ));
    }
    let name = canon
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "photo".into());
    let n = Arc::clone(&node);
    let uploaded = tokio::task::spawn_blocking(move || {
        let bytes = std::fs::read(&canon)?;
        let mime = match canon
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .as_deref()
        {
            Some("png") => "image/png",
            Some("webp") => "image/webp",
            Some("gif") => "image/gif",
            Some("bmp") => "image/bmp",
            _ => "image/jpeg",
        };
        store_once(&n, &name, mime, &bytes, share)
    })
    .await
    .map_err(|e| AppError::internal(format!("import task: {e}")))??;
    Ok(Json(json!(uploaded)))
}

/// Копия в «Файлах» для «Поделиться» и «В документы». Тот же файл (содержимое и имя) этого устройства
/// второй записью не заводится: раньше фото после обоих действий стояло в списке дважды.
fn store_once(
    node: &Arc<Node>,
    name: &str,
    mime: &str,
    bytes: &[u8],
    share: bool,
) -> AppResult<crate::files::UploadedFile> {
    let hash = crypto::sha256_hex(bytes);
    let owner = node.identity().device_id;
    let existing: Option<(String, String)> = node
        .db
        .lock()
        .expect("db lock")
        .query_row(
            "SELECT file_id, share_mode FROM files
             WHERE hash=?1 AND name=?2 AND owner_device_id=?3
             ORDER BY share_mode='network_read' DESC, created_at LIMIT 1",
            params![hash, name, owner],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((file_id, share_mode)) = existing else {
        return crate::files::store_file(node, name, mime, bytes, share);
    };
    // Куски могли освободить («по требованию»): возвращаем на место.
    let mut chunks = 0;
    for (idx, chunk) in bytes.chunks(crate::files::CHUNK_SIZE).enumerate() {
        crate::files::write_chunk(node, &hash, idx as u64, chunk)?;
        node.db.lock().expect("db lock").execute(
            "INSERT OR REPLACE INTO file_chunks(hash, idx, size) VALUES(?1, ?2, ?3)",
            params![hash, idx as i64, chunk.len() as i64],
        )?;
        chunks += 1;
    }
    if share && share_mode != "network_read" {
        crate::files::set_share(node, &file_id, "network_read")?;
    }
    Ok(crate::files::UploadedFile {
        file_id,
        hash,
        name: name.to_string(),
        size: bytes.len() as u64,
        chunks,
    })
}

const DOCUMENT_TAG: &str = "document";

fn tags_with(tags: Option<String>, add: bool) -> String {
    let mut list: Vec<String> = tags
        .unwrap_or_default()
        .split(',')
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty() && t != DOCUMENT_TAG)
        .collect();
    if add {
        list.push(DOCUMENT_TAG.to_string());
    }
    list.join(",")
}

fn set_document_tag(node: &Node, file_id: &str, add: bool) -> AppResult<()> {
    let conn = node.db.lock().expect("db lock");
    let current: Option<String> = conn
        .query_row(
            "SELECT tags FROM files WHERE file_id=?1",
            params![file_id],
            |r| r.get(0),
        )
        .ok()
        .flatten();
    conn.execute(
        "UPDATE files SET tags=?1 WHERE file_id=?2",
        params![tags_with(current, add), file_id],
    )?;
    Ok(())
}

/// Пути фото, помеченных как документы (для списка фото).
pub fn document_paths(node: &Node) -> std::collections::HashSet<String> {
    let conn = node.db.lock().expect("db lock");
    let Ok(mut stmt) = conn.prepare("SELECT path FROM photo_documents") else {
        return Default::default();
    };
    let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) else {
        return Default::default();
    };
    rows.flatten().collect()
}

/// POST /api/photos/documents {paths, on} — отправить фото в «Документы» (копия в файлы с меткой) или убрать метку.
/// Оригинал остаётся на месте; убрать фото с диска можно через корзину.
pub async fn photos_documents(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    crate::update::require_adult_for_update(&node)?;
    let on = body["on"].as_bool().unwrap_or(true);
    let paths: Vec<String> = body["paths"]
        .as_array()
        .ok_or_else(|| AppError::bad_request("paths must be a list"))?
        .iter()
        .filter_map(|v| v.as_str())
        .map(String::from)
        .collect();
    if paths.is_empty() || paths.len() > MAX_IDS {
        return Err(AppError::bad_request("paths must contain 1..1000 entries"));
    }
    let mut done = 0u32;
    let mut failed: Vec<Value> = Vec::new();
    for p in paths {
        let existing: Option<String> = {
            let conn = node.db.lock().expect("db lock");
            conn.query_row(
                "SELECT file_id FROM photo_documents WHERE path=?1
                 AND (?2 OR file_id IN (SELECT file_id FROM files))",
                params![p, !on],
                |r| r.get(0),
            )
            .ok()
        };
        if !on {
            if let Some(file_id) = existing {
                set_document_tag(&node, &file_id, false)?;
                node.db
                    .lock()
                    .expect("db lock")
                    .execute("DELETE FROM photo_documents WHERE path=?1", params![p])?;
            }
            done += 1;
            continue;
        }
        if existing.is_some() {
            done += 1;
            continue;
        }
        let Some(canon) = crate::photos::allowed_photo_path(&node, &p) else {
            failed.push(json!({ "path": p, "error": "photo not found in the photo folders" }));
            continue;
        };
        let size = std::fs::metadata(&canon).map(|m| m.len()).unwrap_or(0);
        if size == 0 || size > MAX_SHARE_BYTES {
            failed.push(json!({ "path": p, "error": "file is empty or too large (limit 256 MB)" }));
            continue;
        }
        let name = canon
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "scan".into());
        let n = Arc::clone(&node);
        let stored = tokio::task::spawn_blocking(move || {
            let bytes = std::fs::read(&canon)?;
            let mime = match canon
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_lowercase())
                .as_deref()
            {
                Some("png") => "image/png",
                Some("webp") => "image/webp",
                Some("gif") => "image/gif",
                Some("bmp") => "image/bmp",
                _ => "image/jpeg",
            };
            store_once(&n, &name, mime, &bytes, false)
        })
        .await
        .map_err(|e| AppError::internal(format!("import task: {e}")))?;
        match stored {
            Ok(file) => {
                set_document_tag(&node, &file.file_id, true)?;
                node.db.lock().expect("db lock").execute(
                    "INSERT OR REPLACE INTO photo_documents(path, file_id, created_at) VALUES(?1, ?2, ?3)",
                    params![p, file.file_id, crate::crypto::now_rfc3339()],
                )?;
                done += 1;
            }
            Err(e) => failed.push(json!({ "path": p, "error": e.message })),
        }
    }
    Ok(Json(json!({ "done": done, "failed": failed })))
}

fn mime_for(name: &str) -> &'static str {
    match std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .as_deref()
    {
        Some("mp4" | "m4v") => "video/mp4",
        Some("mkv") => "video/x-matroska",
        Some("webm") => "video/webm",
        Some("avi") => "video/x-msvideo",
        Some("mov") => "video/quicktime",
        Some("mp3") => "audio/mpeg",
        Some("flac") => "audio/flac",
        Some("wav") => "audio/wav",
        Some("ogg" | "oga" | "opus") => "audio/ogg",
        Some("m4a" | "aac") => "audio/aac",
        _ => "application/octet-stream",
    }
}

/// POST /api/media/local/{id}/import {share} — положить файл в хранилище файлов узла (для отправки в чат или контакту).
pub async fn import_file(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    crate::update::require_adult_for_update(&node)?;
    let share = body["share"].as_bool().unwrap_or(false);
    let (path, title) = path_of(&node, &id)?;
    if path.starts_with("content:") {
        return Err(AppError::bad_request(
            "this file cannot be shared from this device yet",
        ));
    }
    let meta = std::fs::metadata(&path)
        .map_err(|_| AppError::not_found("media file is no longer on disk"))?;
    if meta.len() > MAX_SHARE_BYTES {
        return Err(AppError::bad_request(
            "file is too large to share (limit 256 MB)",
        ));
    }
    let n = Arc::clone(&node);
    let uploaded = tokio::task::spawn_blocking(move || {
        let bytes = std::fs::read(&path)?;
        let name = if title.is_empty() {
            "file".to_string()
        } else {
            title
        };
        store_once(&n, &name, mime_for(&name), &bytes, share)
    })
    .await
    .map_err(|e| AppError::internal(format!("import task: {e}")))??;
    Ok(Json(json!(uploaded)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_and_documents_reuse_one_record() {
        let dir = tempfile::tempdir().expect("tmp");
        let node = crate::db::Node::open(crate::NodeConfig {
            data_dir: dir.path().to_path_buf(),
            node_name: "T".into(),
            local_port: 0,
            peer_port: 0,
            advertise_url: None,
        })
        .expect("node");
        let first = store_once(&node, "a.jpg", "image/jpeg", b"photo", false).expect("store");
        let again = store_once(&node, "a.jpg", "image/jpeg", b"photo", false).expect("store");
        assert_eq!(first.file_id, again.file_id);
        let other = store_once(&node, "b.jpg", "image/jpeg", b"photo", false).expect("store");
        assert_ne!(first.file_id, other.file_id);
    }
}
