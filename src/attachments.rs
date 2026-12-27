//! Вложения в чате: фото, файлы и голосовые.
//!
//! Содержимое лежит там же, где и куски файлов (`blobs/<sha256>/<n>.chunk`, в семье — зашифрованно), но записи в
//! таблице `files` у вложения нет: в разделе «Файлы» оно не появляется. Имя, размер и миниатюра идут в подписанном
//! событии сообщения и считаются недоверенными: всё проверяется при чтении. Права на скачивание по сети — только у
//! активных устройств своей семьи и только для хэшей из живых сообщений.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use crate::files::{chunk_count_for, local_chunk, write_chunk, CHUNK_SIZE};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Предел одного вложения (решение владельца).
pub const MAX_ATTACHMENT: u64 = 100 * 1024 * 1024;
/// Голосовое скачивается само, поэтому предел у него меньше.
pub const MAX_VOICE: u64 = 10 * 1024 * 1024;
const MAX_DURATION_SECS: i64 = 15 * 60;
/// Миниатюра фото в тексте события (base64 JPEG).
const MAX_THUMB_CHARS: usize = 64 * 1024;
const MAX_NAME_CHARS: usize = 120;

pub const KINDS: [&str; 3] = ["photo", "file", "voice"];

pub const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS chat_uploads (
    hash        TEXT NOT NULL,
    kind        TEXT NOT NULL,
    name        TEXT NOT NULL,
    mime        TEXT NOT NULL,
    size        INTEGER NOT NULL,
    duration    INTEGER,
    created_at  TEXT NOT NULL,
    PRIMARY KEY(hash, kind)
);";

/// Сведения о вложении, годные для записи в сообщение.
#[derive(Debug, Clone, Default)]
pub struct Meta {
    pub name: Option<String>,
    pub mime: Option<String>,
    pub size: Option<i64>,
    pub duration: Option<i64>,
    pub thumb: Option<String>,
}

/// Имя с чужого устройства: без путей, управляющих знаков и имён, которые Windows не примет.
pub fn clean_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let mut out: String = base
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|')
                // Переворот направления текста: «gpj.exe» не должно выглядеть картинкой.
                && !matches!(*c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}')
        })
        .collect();
    out = out.trim().trim_matches('.').trim().to_string();
    if out.chars().count() > MAX_NAME_CHARS {
        let ext: String = match out.rsplit_once('.') {
            Some((_, e)) if e.chars().count() <= 12 => format!(".{e}"),
            _ => String::new(),
        };
        let keep = MAX_NAME_CHARS - ext.chars().count();
        out = out.chars().take(keep).collect::<String>() + &ext;
    }
    let stem = out.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    if reserved {
        out = format!("_{out}");
    }
    if out.is_empty() {
        "file".to_string()
    } else {
        out
    }
}

/// Растровая картинка по содержимому (SVG и HTML сюда не попадают).
pub fn sniff_image(head: &[u8]) -> Option<&'static str> {
    match head {
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        _ if head.len() > 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP" => {
            Some("image/webp")
        }
        _ => None,
    }
}

/// Звуковая запись по содержимому.
pub fn sniff_audio(head: &[u8]) -> Option<&'static str> {
    match head {
        [0x1A, 0x45, 0xDF, 0xA3, ..] => Some("audio/webm"),
        [b'O', b'g', b'g', b'S', ..] => Some("audio/ogg"),
        [b'I', b'D', b'3', ..] | [0xFF, 0xFB, ..] | [0xFF, 0xF3, ..] => Some("audio/mpeg"),
        _ if head.len() > 12 && &head[4..8] == b"ftyp" => Some("audio/mp4"),
        _ if head.len() > 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WAVE" => {
            Some("audio/wav")
        }
        _ => None,
    }
}

fn valid_thumb(thumb: &str) -> bool {
    thumb.len() <= MAX_THUMB_CHARS
        && crate::crypto::b64_decode(thumb)
            .ok()
            .and_then(|b| sniff_image(&b))
            == Some("image/jpeg")
}

/// Поля вложения из события сообщения: негодный хэш или вид отбрасывают вложение целиком, негодные сведения —
/// только себя. `None` — вложения нет.
pub fn sanitize(
    hash: Option<&str>,
    kind: Option<&str>,
    meta: Meta,
) -> Option<(String, String, Meta)> {
    let hash = hash.filter(|h| crate::chat::valid_blob_hash(h))?;
    let kind = kind.filter(|k| KINDS.contains(k))?;
    let limit = if kind == "voice" {
        MAX_VOICE
    } else {
        MAX_ATTACHMENT
    };
    let size = meta.size.filter(|s| *s > 0 && *s as u64 <= limit);
    let meta = Meta {
        name: meta.name.map(|n| clean_name(&n)),
        mime: meta.mime.filter(|m| {
            m.len() <= 100
                && m.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/+-.".contains(&b))
        }),
        size,
        duration: meta
            .duration
            .filter(|d| (0..=MAX_DURATION_SECS).contains(d)),
        thumb: meta.thumb.filter(|t| kind == "photo" && valid_thumb(t)),
    };
    Some((hash.to_string(), kind.to_string(), meta))
}

/// Подпись вложения там, где вместо текста нужна строка: уведомление и список чатов.
pub fn label(kind: &str, name: Option<&str>) -> String {
    match kind {
        "photo" => "📷 Фото".to_string(),
        "voice" => "🎤 Голосовое сообщение".to_string(),
        _ => match name.filter(|n| !n.is_empty()) {
            Some(n) => format!("📎 {n}"),
            None => "📎 Файл".to_string(),
        },
    }
}

fn blob_path(node: &Node, hash: &str) -> AppResult<PathBuf> {
    if !crate::chat::valid_blob_hash(hash) {
        return Err(AppError::bad_request("invalid file hash"));
    }
    Ok(node.data_dir.join("blobs").join(hash))
}

/// Все ли куски содержимого лежат на этом устройстве.
pub fn is_local(node: &Node, hash: &str, size: u64) -> bool {
    let Ok(dir) = blob_path(node, hash) else {
        return false;
    };
    let chunks = chunk_count_for(size);
    // Сначала последний кусок: при недокачке этого хватает без обхода всех.
    chunks > 0
        && (0..chunks)
            .rev()
            .all(|i| dir.join(format!("{i}.chunk")).exists())
}

fn record_chunks(node: &Node, hash: &str, size: u64) -> AppResult<()> {
    let conn = node.db.lock().expect("db lock");
    for idx in 0..chunk_count_for(size) {
        let len = (size - idx * CHUNK_SIZE as u64).min(CHUNK_SIZE as u64);
        conn.execute(
            "INSERT OR REPLACE INTO file_chunks(hash, idx, size) VALUES(?1, ?2, ?3)",
            params![hash, idx as i64, len as i64],
        )?;
    }
    Ok(())
}

/// Ребёнку нельзя отправить то, что лежит в закрытой родителем папке. Выбор файла не сообщает путь, поэтому
/// сравниваем содержимое с файлами этих папок того же размера.
fn in_blocked_folder(policy: &Value, bytes: &[u8]) -> bool {
    let hash = crate::crypto::sha256_hex(bytes);
    let mut queue: Vec<PathBuf> = Vec::new();
    for entry in crate::roles::blocked_paths(policy) {
        let path = Path::new(&entry);
        if path.is_dir() {
            queue.push(path.to_path_buf());
        } else if cfg!(target_os = "android") {
            // На телефоне запрет часто записан от корня памяти: `DCIM/Camera`.
            let full = Path::new("/storage/emulated/0").join(entry.trim_start_matches('/'));
            if full.is_dir() {
                queue.push(full);
            }
        }
    }
    let mut seen = 0usize;
    while let Some(dir) = queue.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            seen += 1;
            if seen > 50_000 {
                return false;
            }
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_dir() {
                queue.push(e.path());
            } else if meta.len() == bytes.len() as u64
                && std::fs::read(e.path()).is_ok_and(|b| crate::crypto::sha256_hex(&b) == hash)
            {
                return true;
            }
        }
    }
    false
}

/// Убирает брошенные загрузки (выбрали и не отправили) старше суток.
fn sweep_uploads(conn: &Connection) -> AppResult<()> {
    let cut = (chrono::Utc::now() - chrono::Duration::days(1))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    conn.execute(
        "INSERT OR IGNORE INTO chat_blob_gc(hash) SELECT hash FROM chat_uploads WHERE created_at < ?1",
        params![cut],
    )?;
    conn.execute(
        "DELETE FROM chat_uploads WHERE created_at < ?1",
        params![cut],
    )?;
    Ok(())
}

/// Принять содержимое вложения перед отправкой сообщения.
pub fn upload(
    node: &Node,
    kind: &str,
    name: &str,
    duration: Option<i64>,
    bytes: &[u8],
) -> AppResult<Value> {
    if !KINDS.contains(&kind) {
        return Err(AppError::bad_request("unknown attachment kind").with_code("bad_attachment"));
    }
    let limit = if kind == "voice" {
        MAX_VOICE
    } else {
        MAX_ATTACHMENT
    };
    if bytes.is_empty() {
        return Err(AppError::bad_request("empty file").with_code("attachment_empty"));
    }
    if bytes.len() as u64 > limit {
        return Err(AppError::new(
            axum::http::StatusCode::PAYLOAD_TOO_LARGE,
            "attachment is too large",
        )
        .with_code("attachment_too_large"));
    }
    let head = &bytes[..bytes.len().min(16)];
    let mime = match kind {
        "photo" => sniff_image(head)
            .ok_or_else(|| AppError::bad_request("not a photo").with_code("bad_attachment"))?,
        "voice" => sniff_audio(head).ok_or_else(|| {
            AppError::bad_request("not a voice recording").with_code("bad_attachment")
        })?,
        _ => "application/octet-stream",
    };
    if let Some(policy) = crate::child_mode::child_policy(node) {
        if kind == "file" {
            crate::child_mode::log_block(node, "POST /api/chats/attachments", "", "child_file");
            return Err(crate::child_mode::forbidden(
                "a child can send only photos and voice messages",
            ));
        }
        if kind == "photo" && in_blocked_folder(&policy, bytes) {
            crate::child_mode::log_block(node, "POST /api/chats/attachments", "", "blocked_path");
            return Err(crate::child_mode::forbidden(
                "this folder is closed by a parent",
            ));
        }
    }
    let hash = crate::crypto::sha256_hex(bytes);
    let size = bytes.len() as u64;
    let name = clean_name(name);
    let duration = duration.filter(|d| (0..=MAX_DURATION_SECS).contains(d));
    for (idx, chunk) in bytes.chunks(CHUNK_SIZE).enumerate() {
        write_chunk(node, &hash, idx as u64, chunk)?;
    }
    record_chunks(node, &hash, size)?;
    let conn = node.db.lock().expect("db lock");
    sweep_uploads(&conn)?;
    conn.execute(
        "INSERT OR REPLACE INTO chat_uploads(hash, kind, name, mime, size, duration, created_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            hash,
            kind,
            name,
            mime,
            size as i64,
            duration,
            crate::crypto::now_rfc3339()
        ],
    )?;
    // Уборка могла ждать это же содержимое (его только что удалили из другого сообщения).
    conn.execute("DELETE FROM chat_blob_gc WHERE hash=?1", params![hash])?;
    Ok(json!({ "hash": hash, "kind": kind, "name": name, "mime": mime, "size": size }))
}

/// Что известно о хэше: из живого сообщения, из загрузки перед отправкой или из файлов этого устройства.
pub fn find(conn: &Connection, hash: &str, kind: &str) -> AppResult<Option<Meta>> {
    let uploaded = conn
        .query_row(
            "SELECT name, mime, size, duration FROM chat_uploads WHERE hash=?1 AND kind=?2",
            params![hash, kind],
            |r| {
                Ok(Meta {
                    name: r.get(0)?,
                    mime: r.get(1)?,
                    size: r.get(2)?,
                    duration: r.get(3)?,
                    thumb: None,
                })
            },
        )
        .optional()?;
    if uploaded.is_some() {
        return Ok(uploaded);
    }
    let sent = conn
        .query_row(
            "SELECT attachment_name, attachment_mime, attachment_size, attachment_duration, attachment_thumb
             FROM messages WHERE attachment_hash=?1 AND attachment_kind=?2 AND deleted_at IS NULL
             ORDER BY attachment_size IS NULL, created_at DESC LIMIT 1",
            params![hash, kind],
            |r| {
                Ok(Meta {
                    name: r.get(0)?,
                    mime: r.get(1)?,
                    size: r.get(2)?,
                    duration: r.get(3)?,
                    thumb: r.get(4)?,
                })
            },
        )
        .optional()?;
    if sent.is_some() {
        return Ok(sent);
    }
    Ok(conn
        .query_row(
            "SELECT name, mime, size FROM files WHERE hash=?1 LIMIT 1",
            params![hash],
            |r| {
                Ok(Meta {
                    name: r.get(0)?,
                    mime: r.get(1)?,
                    size: r.get(2)?,
                    ..Meta::default()
                })
            },
        )
        .optional()?)
}

/// Вложение живого сообщения (или только что загруженное): сведения и вид.
pub fn referenced(node: &Node, hash: &str) -> AppResult<(String, Meta)> {
    let conn = node.db.lock().expect("db lock");
    let kind: Option<String> = conn
        .query_row(
            "SELECT attachment_kind FROM messages WHERE attachment_hash=?1 AND deleted_at IS NULL
             AND attachment_kind IS NOT NULL ORDER BY attachment_size IS NULL LIMIT 1",
            params![hash],
            |r| r.get(0),
        )
        .optional()?;
    let kind = match kind {
        Some(k) => Some(k),
        None => conn
            .query_row(
                "SELECT kind FROM chat_uploads WHERE hash=?1 LIMIT 1",
                params![hash],
                |r| r.get(0),
            )
            .optional()?,
    };
    let kind = kind.ok_or_else(|| AppError::not_found("attachment not found"))?;
    let meta =
        find(&conn, hash, &kind)?.ok_or_else(|| AppError::not_found("attachment not found"))?;
    Ok((kind, meta))
}

/// Содержимое с проверкой SHA-256.
pub fn read(node: &Node, hash: &str, size: u64) -> AppResult<Vec<u8>> {
    if size == 0 || size > MAX_ATTACHMENT || !is_local(node, hash, size) {
        return Err(AppError::not_found("attachment is not downloaded yet"));
    }
    let mut out = Vec::with_capacity(size as usize);
    for idx in 0..chunk_count_for(size) {
        out.extend_from_slice(&local_chunk(node, hash, idx)?);
    }
    if out.len() as u64 != size || crate::crypto::sha256_hex(&out) != hash {
        return Err(AppError::conflict("attachment failed integrity check"));
    }
    Ok(out)
}

fn in_flight() -> &'static Mutex<HashSet<String>> {
    static SET: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    SET.get_or_init(Mutex::default)
}

struct Claim(String);

impl Claim {
    fn take(node: &Node, hash: &str) -> Option<Claim> {
        // Ключ включает каталог данных: в тестах несколько узлов живут в одном процессе.
        let key = format!("{}|{hash}", node.data_dir.display());
        in_flight()
            .lock()
            .ok()?
            .insert(key.clone())
            .then_some(Claim(key))
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        if let Ok(mut set) = in_flight().lock() {
            set.remove(&self.0);
        }
    }
}

async fn pull_from(node: &Node, address: &str, hash: &str, size: u64) -> AppResult<()> {
    let dir = blob_path(node, hash)?;
    for idx in 0..chunk_count_for(size) {
        // Докачка: уже полученные куски не запрашиваем.
        if dir.join(format!("{idx}.chunk")).exists() {
            continue;
        }
        let url = format!("{address}/api/peer/attachments/{hash}/chunks/{idx}");
        let response = crate::sync::signed_get(node, &url).await?;
        if !response.status().is_success() {
            return Err(AppError::not_found("peer does not have this attachment"));
        }
        let bytes = response.bytes().await.map_err(AppError::from)?;
        let expected = (size - idx * CHUNK_SIZE as u64).min(CHUNK_SIZE as u64);
        if bytes.len() as u64 != expected {
            return Err(AppError::conflict("attachment chunk has a wrong size"));
        }
        write_chunk(node, hash, idx, &bytes)?;
        crate::files::throttle(node, bytes.len()).await;
    }
    Ok(())
}

/// Скачать вложение с любого устройства семьи, у которого оно есть.
pub async fn fetch(node: &Node, hash: &str) -> AppResult<Value> {
    let (_, meta) = referenced(node, hash)?;
    let size = meta
        .size
        .filter(|s| *s > 0 && *s as u64 <= MAX_ATTACHMENT)
        .ok_or_else(|| AppError::not_found("attachment size is unknown"))? as u64;
    if is_local(node, hash, size) {
        return Ok(json!({ "complete": true }));
    }
    let Some(_claim) = Claim::take(node, hash) else {
        return Ok(json!({ "complete": false, "busy": true }));
    };
    let me = node.identity().device_id;
    let peers: Vec<String> = {
        let conn = node.db.lock().expect("db lock");
        let mut stmt = conn.prepare(
            "SELECT address FROM devices WHERE status='active' AND device_id<>?1 AND address<>''",
        )?;
        let rows = stmt.query_map(params![me], |r| r.get::<_, String>(0))?;
        rows.collect::<Result<_, _>>()?
    };
    for address in peers {
        if pull_from(node, &address, hash, size).await.is_err() {
            continue;
        }
        match read(node, hash, size) {
            Ok(_) => {
                record_chunks(node, hash, size)?;
                return Ok(json!({ "complete": true }));
            }
            // Куски не сошлись с хэшем: стираем и пробуем другое устройство.
            Err(_) => {
                let _ = std::fs::remove_dir_all(blob_path(node, hash)?);
            }
        }
    }
    Err(
        AppError::not_found("no family device with this attachment is reachable")
            .with_code("attachment_unavailable"),
    )
}

/// Голосовые за неделю скачиваются сами (остальное — по нажатию).
pub async fn auto_fetch(node: &Node) {
    let wanted: Vec<(String, i64)> = {
        let Ok(conn) = node.db.lock() else { return };
        let cut = (chrono::Utc::now() - chrono::Duration::days(7))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
        let Ok(mut stmt) = conn.prepare(
            "SELECT DISTINCT attachment_hash, attachment_size FROM messages
             WHERE attachment_kind='voice' AND deleted_at IS NULL AND attachment_size BETWEEN 1 AND ?1
               AND created_at >= ?2 AND attachment_hash IS NOT NULL LIMIT 50",
        ) else {
            return;
        };
        let Ok(rows) = stmt.query_map(params![MAX_VOICE as i64, cut], |r| {
            Ok((r.get(0)?, r.get(1)?))
        }) else {
            return;
        };
        rows.filter_map(Result::ok).collect()
    };
    for (hash, size) in wanted {
        if !is_local(node, &hash, size as u64) {
            let _ = fetch(node, &hash).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_other_devices_are_made_safe() {
        assert_eq!(clean_name("..\\..\\windows\\a.txt"), "a.txt");
        assert_eq!(clean_name("con.txt"), "_con.txt");
        assert_eq!(clean_name("a:b*c?.pdf"), "abc.pdf");
        assert_eq!(clean_name("photo\u{202E}gpj.exe"), "photogpj.exe");
        assert_eq!(clean_name("..."), "file");
        let long = clean_name(&format!("{}.docx", "я".repeat(300)));
        assert_eq!(long.chars().count(), 120);
        assert!(long.ends_with(".docx"));
    }

    #[test]
    fn bad_fields_from_an_event_are_dropped() {
        let hash = "a".repeat(64);
        assert!(sanitize(Some("../x"), Some("photo"), Meta::default()).is_none());
        assert!(sanitize(Some(&hash), Some("program"), Meta::default()).is_none());
        let (_, _, meta) = sanitize(
            Some(&hash),
            Some("file"),
            Meta {
                name: Some("../a.txt".into()),
                mime: Some("text/html\r\nX: 1".into()),
                size: Some(MAX_ATTACHMENT as i64 + 1),
                duration: Some(-1),
                thumb: Some("AAAA".into()),
            },
        )
        .unwrap();
        assert_eq!(meta.name.as_deref(), Some("a.txt"));
        assert!(meta.mime.is_none() && meta.size.is_none());
        assert!(meta.duration.is_none() && meta.thumb.is_none());
    }
}
