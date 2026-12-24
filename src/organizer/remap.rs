//! Перенос ссылок медиатеки после применения пакета и после отката (шаг 8 плана
//! `docs/plans/organizer-plan-2026-12-22.md`): избранное, позиции воспроизведения, плейлисты и документы
//! переезжают на новый путь вместе с записью `local_media`; затронутые папки пересканируются.
//! Всё выполняется в одной транзакции и повторный вызов безопасен.

use super::io;
use crate::crypto;
use crate::db::Node;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::path::Path;

/// Идентификатор локального медиа (`local_media.id` и ссылки на него в избранном, плейлистах, позициях).
pub fn media_id_for_path(path: &str) -> String {
    format!("lm-{}", &crypto::sha256_hex(path.as_bytes())[..16])
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemapReport {
    pub local_media: usize,
    pub favorites: usize,
    pub positions: usize,
    pub playlist_items: usize,
    pub photo_documents: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScanReport {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
}

/// Файл медиатеки, найденный при скане папки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanFile {
    pub path: String,
    pub title: String,
    pub kind: &'static str,
    pub size: i64,
    pub mtime: i64,
}

fn one_u64(conn: &Connection, sql: &str, a: &str, b: &str) -> rusqlite::Result<usize> {
    conn.execute(sql, params![a, b]).map(|n| n as usize)
}

/// Переводит всё, что ссылается на путь `old`, на путь `new`: запись `local_media`, избранное, позиции
/// воспроизведения, плейлисты и `photo_documents`. Вызывается внутри транзакции вызывающего.
pub fn remap_path(conn: &Connection, old: &str, new: &str) -> rusqlite::Result<RemapReport> {
    let mut rep = RemapReport::default();
    if old == new {
        return Ok(rep);
    }
    let old_row: Option<String> = conn
        .query_row("SELECT id FROM local_media WHERE path=?1", [old], |r| {
            r.get(0)
        })
        .ok();
    let new_row: Option<String> = conn
        .query_row("SELECT id FROM local_media WHERE path=?1", [new], |r| {
            r.get(0)
        })
        .ok();
    let old_id = old_row.clone().unwrap_or_else(|| media_id_for_path(old));
    let new_id = new_row.clone().unwrap_or_else(|| media_id_for_path(new));

    if old_row.is_some() {
        if new_row.is_some() {
            rep.local_media = conn.execute("DELETE FROM local_media WHERE path=?1", [old])?;
        } else {
            rep.local_media = conn.execute(
                "UPDATE local_media SET id=?2, path=?3 WHERE path=?1",
                params![old, new_id, new],
            )?;
        }
    }

    if old_id != new_id {
        rep.favorites = one_u64(
            conn,
            "INSERT OR IGNORE INTO media_favorites(media_id, created_at) \
             SELECT ?2, created_at FROM media_favorites WHERE media_id=?1",
            &old_id,
            &new_id,
        )?;
        conn.execute("DELETE FROM media_favorites WHERE media_id=?1", [&old_id])?;

        rep.positions = one_u64(
            conn,
            "INSERT OR IGNORE INTO media_positions(media_id, position, updated_at) \
             SELECT ?2, position, updated_at FROM media_positions WHERE media_id=?1",
            &old_id,
            &new_id,
        )?;
        conn.execute("DELETE FROM media_positions WHERE media_id=?1", [&old_id])?;

        rep.playlist_items = one_u64(
            conn,
            "INSERT OR IGNORE INTO playlist_items(playlist_id, media_id, position) \
             SELECT playlist_id, ?2, position FROM playlist_items WHERE media_id=?1",
            &old_id,
            &new_id,
        )?;
        conn.execute("DELETE FROM playlist_items WHERE media_id=?1", [&old_id])?;
    }

    let old_doc: Option<String> = conn
        .query_row(
            "SELECT file_id FROM photo_documents WHERE path=?1",
            [old],
            |r| r.get(0),
        )
        .ok();
    if old_doc.is_some() {
        let new_doc: Option<String> = conn
            .query_row(
                "SELECT file_id FROM photo_documents WHERE path=?1",
                [new],
                |r| r.get(0),
            )
            .ok();
        rep.photo_documents = if new_doc.is_some() {
            conn.execute("DELETE FROM photo_documents WHERE path=?1", [old])?
        } else {
            conn.execute(
                "UPDATE photo_documents SET path=?2 WHERE path=?1",
                params![old, new],
            )?
        };
    }
    Ok(rep)
}

/// Верхний уровень папок, затронутых пакетом: файлы, которые подходят медиатеке (`photos::media_kind`).
pub fn collect_dirs(dirs: &[String]) -> Vec<ScanFile> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let Some(kind) = crate::photos::media_kind(&path, meta.len()) else {
                continue;
            };
            let path_str = path.to_string_lossy().to_string();
            if !seen.insert(path_str.clone()) {
                continue;
            }
            let title = entry.file_name().to_string_lossy().to_string();
            let mtime = meta.modified().ok().map(io::unix_secs).unwrap_or(0);
            out.push(ScanFile {
                path: path_str,
                title,
                kind,
                size: meta.len() as i64,
                mtime,
            });
        }
    }
    out
}

/// Обновляет `local_media` по найденным файлам и убирает из индекса записи `gone` (пары `id`, `path`, которые
/// вызывающий уже проверил на диске без блокировки БД). Вызывается внутри транзакции вызывающего.
pub fn apply_scan(
    conn: &Connection,
    files: &[ScanFile],
    gone: &[(String, String)],
    now: &str,
) -> rusqlite::Result<ScanReport> {
    let mut rep = ScanReport::default();
    for f in files {
        let id = media_id_for_path(&f.path);
        let inserted = conn.execute(
            "INSERT OR IGNORE INTO local_media(id, title, path, kind, size, mtime, created_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, f.title, f.path, f.kind, f.size, f.mtime, now],
        )?;
        if inserted > 0 {
            rep.added += 1;
        } else {
            rep.updated += conn.execute(
                "UPDATE local_media SET title=?2, kind=?3, size=?4, mtime=?5, tags_done=0 \
                 WHERE path=?1 AND (mtime<>?5 OR size<>?4 OR title<>?2 OR kind<>?3)",
                params![f.path, f.title, f.kind, f.size, f.mtime],
            )?;
        }
    }
    for (id, path) in gone {
        rep.removed += conn.execute(
            "DELETE FROM local_media WHERE id=?1 AND path=?2",
            params![id, path],
        )?;
    }
    Ok(rep)
}

/// Ключ сравнения путей: на Windows без учёта регистра (полный Unicode, в том числе кириллица) и вида разделителя,
/// без префикса `\\?\`; на других ОС путь как есть.
pub fn path_key(p: &str) -> String {
    let s = io::strip_long_path_str(p);
    if cfg!(windows) {
        s.replace('/', "\\").to_lowercase()
    } else {
        s
    }
}

/// Путь с ключом `key` лежит в папке с ключом `dir_key` (или совпадает с ней): сравнение по границе компонента.
fn key_within(key: &str, dir_key: &str) -> bool {
    let sep = if cfg!(windows) { '\\' } else { '/' };
    let dir = dir_key.trim_end_matches(sep);
    if dir.is_empty() {
        return key.starts_with(sep);
    }
    key == dir || (key.starts_with(dir) && key[dir.len()..].starts_with(sep))
}

/// Грубый шаблон `LIKE` для папки — заведомо шире точного условия: ASCII-часть пути до первой не-ASCII буквы
/// (SQLite `LIKE` без учёта регистра только для ASCII), любой разделитель (`_` вместо `\` и `/`), служебные
/// символы экранируются `!`. Точная проверка — [`under_dirs`] через [`path_key`].
fn like_pattern(dir: &str) -> String {
    let d = io::strip_long_path_str(dir);
    let mut out = String::with_capacity(d.len() + 1);
    for c in d.chars() {
        match c {
            '\\' | '/' => out.push('_'),
            '!' | '%' | '_' => {
                out.push('!');
                out.push(c);
            }
            c if c.is_ascii() => out.push(c),
            _ => break,
        }
    }
    out.push('%');
    out
}

/// Больше папок — читаем все записи (длинная цепочка `OR` упирается в пределы SQLite и не быстрее).
const MAX_LIKE_PATTERNS: usize = 64;

/// Кандидаты `local_media` (`id`, `path`) для папок `dirs`: один короткий `SELECT` под блокировкой с грубым
/// отбором по ASCII-префиксу. Регистр не-ASCII букв (кириллица «Фото»/«фото») SQLite не сравнивает, поэтому
/// точный отбор — в памяти, без блокировки ([`under_dirs`]).
fn read_paths(conn: &Connection, dirs: &[String]) -> Vec<(String, String)> {
    let mut pats: Vec<String> = dirs.iter().map(|d| like_pattern(d)).collect();
    pats.sort();
    pats.dedup();
    if pats.is_empty() {
        return Vec::new();
    }
    let all = pats.len() > MAX_LIKE_PATTERNS || pats.iter().any(|p| p == "%");
    let sql = if all {
        "SELECT id, path FROM local_media".to_string()
    } else {
        let conds: Vec<String> = (1..=pats.len())
            .map(|i| format!("path LIKE ?{i} ESCAPE '!'"))
            .collect();
        format!(
            "SELECT id, path FROM local_media WHERE {}",
            conds.join(" OR ")
        )
    };
    let Ok(mut st) = conn.prepare(&sql) else {
        return Vec::new();
    };
    let map = |r: &rusqlite::Row<'_>| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?));
    let rows = if all {
        st.query_map([], map).map(|rows| rows.flatten().collect())
    } else {
        st.query_map(rusqlite::params_from_iter(pats.iter()), map)
            .map(|rows| rows.flatten().collect())
    };
    rows.unwrap_or_default()
}

/// Записи из `rows`, чей путь лежит под одной из папок `dirs` (сравнение через [`path_key`]).
fn under_dirs(rows: Vec<(String, String)>, dirs: &[String]) -> Vec<(String, String)> {
    let dir_keys: Vec<String> = dirs.iter().map(|d| path_key(d)).collect();
    if dir_keys.is_empty() {
        return Vec::new();
    }
    rows.into_iter()
        .filter(|(_, path)| {
            let k = path_key(path);
            dir_keys.iter().any(|d| key_within(&k, d))
        })
        .collect()
}

/// Переносит ссылки и пересканирует папки. Обращения к диску (обход папок, проверка, что файл на месте) и
/// сравнение путей идут без блокировки БД; под блокировкой — одно короткое чтение путей медиатеки и одна
/// транзакция записи. Записи медиатеки, чей путь отличается от пути пакета только регистром (любые буквы,
/// в том числе кириллица) или разделителями (Windows), переносятся тоже.
/// Ошибка БД не срывает пакет: возвращается `{"error": "..."}` рядом с итогом.
pub fn after_batch(node: &Node, moves: &[(String, String)], dirs: &[String]) -> Value {
    let files = collect_dirs(dirs);
    let now = crypto::now_rfc3339();
    let rough = {
        let conn = node.db.lock().unwrap_or_else(|p| p.into_inner());
        read_paths(&conn, dirs)
    };
    let candidates = under_dirs(rough, dirs);
    // Без блокировки: какие записи под папками исчезли с диска, какие записи — другое написание путей пакета.
    let roots: Vec<&Path> = dirs.iter().map(Path::new).collect();
    let move_keys: std::collections::HashMap<String, &String> = moves
        .iter()
        .map(|(old, new)| (path_key(old), new))
        .collect();
    let mut all_moves: Vec<(String, String)> = moves.to_vec();
    let mut gone: Vec<(String, String)> = Vec::new();
    for (id, path) in &candidates {
        if crate::media_bridge::is_content_uri(path) {
            continue;
        }
        if let Some(new) = move_keys.get(&path_key(path)) {
            if !moves.iter().any(|(old, _)| old == path) {
                all_moves.push((path.clone(), (*new).clone()));
            }
            continue;
        }
        let p = Path::new(path);
        if !roots.iter().any(|root| io::path_within(p, root)) || p.is_file() {
            continue;
        }
        gone.push((id.clone(), path.clone()));
    }
    let mut conn = node.db.lock().unwrap_or_else(|p| p.into_inner());
    let res = (|| -> rusqlite::Result<(RemapReport, ScanReport)> {
        let tx = conn.transaction()?;
        let mut rep = RemapReport::default();
        for (old, new) in &all_moves {
            let r = remap_path(&tx, old, new)?;
            rep.local_media += r.local_media;
            rep.favorites += r.favorites;
            rep.positions += r.positions;
            rep.playlist_items += r.playlist_items;
            rep.photo_documents += r.photo_documents;
        }
        let scan = apply_scan(&tx, &files, &gone, &now)?;
        tx.commit()?;
        Ok((rep, scan))
    })();
    match res {
        Ok((r, s)) => json!({
            "moves": moves.len(),
            "local_media": r.local_media,
            "favorites": r.favorites,
            "positions": r.positions,
            "playlist_items": r.playlist_items,
            "photo_documents": r.photo_documents,
            "scan": { "added": s.added, "updated": s.updated, "removed": s.removed },
        }),
        Err(e) => json!({ "error": e.to_string() }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_pattern_is_a_superset_and_stops_at_non_ascii() {
        assert_eq!(like_pattern(r"C:\Media\Фото\2024"), "C:_Media_%");
        assert_eq!(like_pattern("/home/u/50%_off!"), "_home_u_50!%!_off!!%");
        assert_eq!(like_pattern(r"\\?\C:\x"), "C:_x%");
        assert_eq!(like_pattern("Фото"), "%");
    }

    #[test]
    fn under_dirs_compares_by_component_and_ignores_case_on_windows() {
        let rows = vec![
            (
                "1".to_string(),
                if cfg!(windows) {
                    r"C:\m\фото\a.jpg"
                } else {
                    "/m/Фото/a.jpg"
                }
                .to_string(),
            ),
            (
                "2".to_string(),
                if cfg!(windows) {
                    r"C:\m\Фото2\b.jpg"
                } else {
                    "/m/Фото2/b.jpg"
                }
                .to_string(),
            ),
            (
                "3".to_string(),
                if cfg!(windows) {
                    "C:/M/ФОТО/c.jpg"
                } else {
                    "/m/фото/c.jpg"
                }
                .to_string(),
            ),
        ];
        let dir = if cfg!(windows) {
            r"C:\m\Фото"
        } else {
            "/m/Фото"
        }
        .to_string();
        let ids: Vec<String> = under_dirs(rows, &[dir])
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        if cfg!(windows) {
            assert_eq!(
                ids,
                vec!["1", "3"],
                "кириллица в другом регистре и прямые слэши — та же папка"
            );
        } else {
            assert_eq!(ids, vec!["1"], "на Unix регистр различается");
        }
    }
}
