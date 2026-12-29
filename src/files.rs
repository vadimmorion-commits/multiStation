use crate::crypto;
use crate::db::{index_for_search, Node};
use crate::error::{AppError, AppResult};
use crate::events::{create_local_event, FileMetaPayload};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::Digest;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

pub const CHUNK_SIZE: usize = 256 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct UploadedFile {
    pub file_id: String,
    pub hash: String,
    pub name: String,
    pub size: u64,
    pub chunks: u64,
}

pub fn store_file(
    node: &Arc<Node>,
    name: &str,
    mime: &str,
    bytes: &[u8],
    share: bool,
) -> AppResult<UploadedFile> {
    if bytes.is_empty() {
        return Err(AppError::bad_request("empty file"));
    }
    let hash = crypto::sha256_hex(bytes);
    let chunk_count = chunk_count_for(bytes.len() as u64);
    for (idx, chunk) in bytes.chunks(CHUNK_SIZE).enumerate() {
        write_chunk(node, &hash, idx as u64, chunk)?;
    }
    let file_id = uuid::Uuid::new_v4().to_string();
    let identity = node.identity();
    let now = crypto::now_rfc3339();
    {
        let conn = node.db.lock().expect("db lock");
        conn.execute(
            "INSERT OR IGNORE INTO file_objects(hash, size, created_at) VALUES(?1, ?2, ?3)",
            params![hash, bytes.len() as i64, now],
        )?;
        conn.execute(
            "INSERT INTO files(file_id, hash, name, mime, size, owner_device_id, share_mode, chunks, created_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                file_id,
                hash,
                name,
                mime,
                bytes.len() as i64,
                identity.device_id,
                if share { "network_read" } else { "private" },
                chunk_count as i64,
                now
            ],
        )?;
        conn.execute(
            "INSERT OR REPLACE INTO file_locations(hash, device_id, verified, added_at)
             VALUES(?1, ?2, 1, ?3)",
            params![hash, identity.device_id, now],
        )?;
        for (idx, chunk) in bytes.chunks(CHUNK_SIZE).enumerate() {
            conn.execute(
                "INSERT OR REPLACE INTO file_chunks(hash, idx, size) VALUES(?1, ?2, ?3)",
                params![hash, idx as i64, chunk.len() as i64],
            )?;
        }
        index_for_search(&conn, "file", &file_id, name, "")?;
    }
    if share {
        let payload = file_meta_payload(node, &file_id)?;
        create_local_event(node, "file", "upsert", &file_id, payload)?;
    }
    Ok(UploadedFile {
        file_id,
        hash,
        name: name.to_string(),
        size: bytes.len() as u64,
        chunks: chunk_count,
    })
}

pub fn chunk_count_for(size: u64) -> u64 {
    if size == 0 {
        0
    } else {
        size.div_ceil(CHUNK_SIZE as u64)
    }
}

#[allow(clippy::type_complexity)]
pub fn file_meta_payload(node: &Node, file_id: &str) -> AppResult<Value> {
    let conn = node.db.lock().expect("db lock");
    let row: Option<(String, String, String, i64, String, String, i64, String)> = conn
        .query_row(
            "SELECT hash, name, mime, size, owner_device_id, share_mode, chunks, created_at
             FROM files WHERE file_id=?1",
            params![file_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                ))
            },
        )
        .optional()?;
    let Some((hash, name, mime, size, owner_device_id, share_mode, chunks, created_at)) = row
    else {
        return Err(AppError::not_found("file not found"));
    };
    Ok(json!(FileMetaPayload {
        file_id: file_id.to_string(),
        hash,
        name,
        mime,
        size: size as u64,
        owner_device_id,
        share_mode,
        chunks: chunks as u64,
        created_at,
    }))
}

/// Каталог чанков файла. Хэш из базы мог прийти по сети: всё, кроме SHA-256 в hex, в путь не попадает.
fn blob_dir(node: &Node, hash: &str) -> AppResult<std::path::PathBuf> {
    if !crate::chat::valid_blob_hash(hash) {
        return Err(AppError::bad_request("invalid file hash"));
    }
    Ok(node.data_dir.join("blobs").join(hash))
}

/// Записывает чанк на диск: при наличии сетевого ключа — в зашифрованном виде
/// (FEN1-конверт), маркер `enc` в каталоге блоба показывает, что чанки зашифрованы.
pub fn write_chunk(node: &Node, hash: &str, idx: u64, plain: &[u8]) -> AppResult<()> {
    if let Ok(existing) = local_chunk(node, hash, idx) {
        if existing == plain {
            return Ok(());
        }
    }
    let blob_dir = blob_dir(node, hash)?;
    std::fs::create_dir_all(&blob_dir)?;
    let key = crate::e2ee::network_key(node)?;
    let payload = match &key {
        Some(k) => crate::e2ee::seal_bytes(plain, k)?,
        None => plain.to_vec(),
    };
    let tmp = blob_dir.join(format!("{idx}.part-{}", std::process::id()));
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(&payload)?;
    file.sync_all()?;
    if key.is_some() {
        let _ = std::fs::write(blob_dir.join("enc"), b"1");
    }
    let final_path = blob_dir.join(format!("{idx}.chunk"));
    std::fs::rename(&tmp, &final_path)?;
    Ok(())
}

pub fn local_chunk(node: &Node, hash: &str, idx: u64) -> AppResult<Vec<u8>> {
    let dir = blob_dir(node, hash)?;
    let path = node.blob_path(hash, idx);
    if !path.exists() {
        return Err(AppError::not_found("chunk is not stored locally"));
    }
    let raw = std::fs::read(path)?;
    let marker = dir.join("enc");
    if marker.exists() {
        let key = crate::e2ee::network_key(node)?.ok_or_else(|| {
            AppError::internal("chunks are encrypted but this node has no network key")
        })?;
        crate::e2ee::open_bytes(&raw, &key).or_else(|e| {
            let ring = {
                let conn = node.db.lock().expect("db lock");
                crate::family_keys::load(&conn)
            };
            ring.iter()
                .find_map(|k| crate::e2ee::open_bytes(&raw, &k.key).ok())
                .ok_or(e)
        })
    } else {
        Ok(raw)
    }
}

/// Ограничение скорости скачивания (settings `rate_limit_kbps`, 0 = без лимита).
pub async fn throttle(node: &Node, bytes: usize) {
    let kbps: u64 = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT value FROM settings WHERE key='rate_limit_kbps'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .ok()
        .flatten()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
    };
    if kbps > 0 {
        let millis = (bytes as f64 / (kbps as f64 * 1024.0 / 1000.0)) as u64;
        if millis > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(millis)).await;
        }
    }
}

/// Политика хранения: удаляет локальные чанки файла (метаданные остаются,
/// файл дотянут заново по требованию).
pub fn drop_local_chunks(node: &Node, hash: &str) -> AppResult<u64> {
    let removed = local_chunk_count(node, hash)?;
    let blob_dir = blob_dir(node, hash)?;
    if blob_dir.exists() {
        for entry in std::fs::read_dir(&blob_dir)? {
            let entry = entry?;
            if entry.file_name().to_string_lossy().ends_with(".chunk") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    let conn = node.db.lock().expect("db lock");
    conn.execute("DELETE FROM file_chunks WHERE hash=?1", params![hash])?;
    Ok(removed)
}

pub fn local_chunk_count(node: &Node, hash: &str) -> AppResult<u64> {
    let conn = node.db.lock().expect("db lock");
    let n: i64 = conn.query_row(
        "SELECT COUNT(*) FROM file_chunks WHERE hash=?1",
        params![hash],
        |r| r.get(0),
    )?;
    Ok(n as u64)
}

pub fn set_share(node: &Node, file_id: &str, share_mode: &str) -> AppResult<Value> {
    if share_mode != "private" && share_mode != "network_read" {
        return Err(AppError::bad_request(
            "share_mode must be private or network_read",
        ));
    }
    {
        let conn = node.db.lock().expect("db lock");
        conn.execute(
            "UPDATE files SET share_mode=?2 WHERE file_id=?1",
            params![file_id, share_mode],
        )?;
    }
    let payload = file_meta_payload(node, file_id)?;
    create_local_event(node, "file", "upsert", file_id, payload)?;
    Ok(json!({ "file_id": file_id, "share_mode": share_mode }))
}

/// Pull missing chunks from one peer with resumable cursor and full-hash verification.
pub async fn pull_file(
    node: &Arc<Node>,
    file_id: &str,
    peer_device_id: &str,
    max_chunks: Option<u64>,
) -> AppResult<Value> {
    let (hash, name, size, chunks): (String, String, i64, i64) = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT hash, name, size, chunks FROM files WHERE file_id=?1",
            params![file_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(|_| AppError::not_found("file not found"))?
    };
    let total = chunks as u64;
    if total == 0 {
        return Err(AppError::bad_request("file has no chunks"));
    }
    let peer_address: String = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT address FROM devices WHERE device_id=?1 AND status='active'",
            params![peer_device_id],
            |r| r.get(0),
        )
        .map_err(|_| AppError::not_found("peer is unknown or unavailable"))?
    };
    if peer_address.is_empty() {
        return Err(AppError::bad_request("peer has no known address"));
    }
    let mut next_chunk: u64 = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT next_chunk FROM transfers WHERE hash=?1 AND peer_device_id=?2",
            params![hash, peer_device_id],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
        .map(|v| v as u64)
        .unwrap_or(0)
    };
    let limit = max_chunks.unwrap_or(total).min(total - next_chunk);
    let start = next_chunk;
    for idx in start..start + limit {
        let url = format!("{peer_address}/api/peer/files/{file_id}/chunks/{idx}");
        let response = crate::sync::signed_get_to(node, &url, peer_device_id).await?;
        let status = response.status();
        if !status.is_success() {
            let message = if status == reqwest::StatusCode::NOT_FOUND {
                "peer does not have this chunk".to_string()
            } else {
                format!("chunk request failed with status {status}")
            };
            return Err(AppError::new(
                reqwest::StatusCode::from_u16(status.as_u16())
                    .unwrap_or(reqwest::StatusCode::BAD_GATEWAY),
                message,
            ));
        }
        let bytes = response.bytes().await.map_err(AppError::from)?.to_vec();
        let chunk_size = if idx + 1 == total {
            size as u64 - (total - 1) * CHUNK_SIZE as u64
        } else {
            CHUNK_SIZE as u64
        };
        if bytes.len() as u64 != chunk_size {
            return Err(AppError::conflict(format!(
                "chunk {idx} integrity failed: expected {chunk_size} bytes, got {}",
                bytes.len()
            )));
        }
        write_chunk(node, &hash, idx, &bytes)?;
        let chunk_size_i = chunk_size as i64;
        {
            let conn = node.db.lock().expect("db lock");
            conn.execute(
                "INSERT OR REPLACE INTO file_chunks(hash, idx, size) VALUES(?1, ?2, ?3)",
                params![hash, idx as i64, chunk_size_i],
            )?;
        }
        next_chunk = idx + 1;
        throttle(node, bytes.len()).await;
        let now = crypto::now_rfc3339();
        {
            let conn = node.db.lock().expect("db lock");
            conn.execute(
                "INSERT INTO transfers(hash, peer_device_id, next_chunk, total_chunks, updated_at)
                 VALUES(?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(hash, peer_device_id) DO UPDATE SET next_chunk=excluded.next_chunk,
                   updated_at=excluded.updated_at",
                params![hash, peer_device_id, next_chunk as i64, total as i64, now],
            )?;
        }
    }

    let mut complete = false;
    if next_chunk >= total {
        let mut hasher = crypto_sha256();
        for idx in 0..total {
            let bytes = local_chunk(node, &hash, idx)?;
            hasher.update(&bytes);
        }
        let actual = hex_digest(&hasher);
        if actual == hash {
            complete = true;
            let now = crypto::now_rfc3339();
            let conn = node.db.lock().expect("db lock");
            conn.execute(
                "INSERT OR REPLACE INTO file_locations(hash, device_id, verified, added_at)
                 VALUES(?1, ?2, 1, ?3)",
                params![hash, node.identity().device_id, now],
            )?;
            conn.execute(
                "DELETE FROM transfers WHERE hash=?1 AND peer_device_id=?2",
                params![hash, peer_device_id],
            )?;
        } else {
            return Err(AppError::conflict(format!(
                "file integrity failed after download: expected {hash}, got {actual}"
            )));
        }
    }
    Ok(json!({
        "file_id": file_id,
        "hash": hash,
        "name": name,
        "next_chunk": next_chunk,
        "total_chunks": total,
        "complete": complete,
    }))
}

type Sha256 = sha2::Sha256;
fn crypto_sha256() -> Sha256 {
    Sha256::new()
}
fn hex_digest(hasher: &Sha256) -> String {
    crate::crypto::hex(&hasher.clone().finalize())
}

pub fn read_file_bytes(node: &Node, file_id: &str) -> AppResult<(Vec<u8>, String, String)> {
    let (hash, name, size, chunks): (String, String, i64, i64) = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT hash, name, size, chunks FROM files WHERE file_id=?1",
            params![file_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(|_| AppError::not_found("file not found"))?
    };
    let total = chunks as u64;
    if total == 0 {
        return Err(AppError::not_found("file content is not available"));
    }
    let mut hasher = crypto_sha256();
    let mut out = Vec::with_capacity(size as usize);
    for idx in 0..total {
        let bytes = local_chunk(node, &hash, idx)?;
        hasher.update(&bytes);
        out.extend_from_slice(&bytes);
    }
    let actual = hex_digest(&hasher);
    if actual != hash {
        return Err(AppError::conflict(
            "local file content failed integrity check",
        ));
    }
    Ok((out, name, hash))
}

pub fn file_id_for_hash(node: &Node, hash: &str) -> AppResult<Option<String>> {
    let conn = node.db.lock().expect("db lock");
    Ok(conn
        .query_row(
            "SELECT file_id FROM files WHERE hash=?1 ORDER BY created_at DESC LIMIT 1",
            params![hash],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn delete_chunk_file(path: &Path) {
    let _ = std::fs::remove_file(path);
}

/// Ссылается ли ещё кто-то на содержимое с этим хэшем: другой файл с тем же содержимым или вложение сообщения.
pub fn hash_in_use(conn: &Connection, hash: &str) -> AppResult<bool> {
    let file: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM files WHERE hash=?1 LIMIT 1",
            params![hash],
            |r| r.get(0),
        )
        .optional()?;
    if file.is_some() {
        return Ok(true);
    }
    let attachment: Option<i64> = conn
        .query_row(
            // У удалённых сообщений вложение отвязано (attachment_hash=NULL), поэтому фильтр не нужен.
            "SELECT 1 FROM messages WHERE attachment_hash=?1 LIMIT 1",
            params![hash],
            |r| r.get(0),
        )
        .optional()?;
    Ok(attachment.is_some())
}

/// Убирает из базы служебные записи содержимого (`file_chunks`, `file_locations`, `transfers`, `file_objects`),
/// если на этот хэш больше никто не ссылается. `true` — записи удалены.
pub fn release_hash_rows(conn: &Connection, hash: &str) -> AppResult<bool> {
    if hash_in_use(conn, hash)? {
        return Ok(false);
    }
    conn.execute("DELETE FROM file_chunks WHERE hash=?1", params![hash])?;
    conn.execute("DELETE FROM file_locations WHERE hash=?1", params![hash])?;
    conn.execute("DELETE FROM transfers WHERE hash=?1", params![hash])?;
    conn.execute("DELETE FROM file_objects WHERE hash=?1", params![hash])?;
    Ok(true)
}

/// Убирает с диска куски содержимого, на которое больше нет ссылок (после удаления файла, в том числе по событию
/// семьи). Возвращает число удалённых кусков. Исходные файлы пользователя вне `data_dir` не затрагиваются.
pub fn cleanup_orphan_chunks(node: &Node, hash: &str) -> AppResult<u64> {
    let dir = blob_dir(node, hash)?;
    let freed = {
        let conn = node.db.lock().expect("db lock");
        release_hash_rows(&conn, hash)?
    };
    if !freed {
        return Ok(0);
    }
    let mut removed = 0u64;
    if dir.exists() {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                if entry.file_name().to_string_lossy().ends_with(".chunk") {
                    removed += 1;
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    Ok(removed)
}

/// Удаление файла на узле: подписанное событие семьи (как у заметок) и уборка кусков, если содержимое больше
/// не нужно ни другому файлу, ни вложению сообщения. Исходный файл пользователя не трогаем: узел удаляет только
/// свои копии в `data_dir/blobs` и запись о файле.
pub fn delete_file(node: &Arc<Node>, file_id: &str) -> AppResult<Value> {
    let hash: String = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT hash FROM files WHERE file_id=?1",
            params![file_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("file not found"))?
    };
    let event_id = if node.network_id().is_some() {
        let identity = node.identity();
        let event = create_local_event(
            node,
            "file",
            "delete",
            file_id,
            json!({
                "file_id": file_id,
                "deleted_at": crypto::now_rfc3339(),
                "deleted_by": identity.name,
            }),
        )?;
        Some(event.event_id)
    } else {
        // Вне сети событие записать некуда: удаляем только локальную запись.
        let conn = node.db.lock().expect("db lock");
        conn.execute("DELETE FROM files WHERE file_id=?1", params![file_id])?;
        crate::db::remove_from_search(&conn, "file", file_id)?;
        release_hash_rows(&conn, &hash)?;
        None
    };
    let freed_chunks = cleanup_orphan_chunks(node, &hash)?;
    Ok(json!({
        "deleted": true,
        "file_id": file_id,
        "event_id": event_id,
        "freed_chunks": freed_chunks,
    }))
}

/// Swarm-режим загрузки: недостающие блоки качаются параллельно с нескольких
/// узлов-источников (владелец первым), каждый блок проверяется по размеру,
/// файл целиком — по SHA-256.
pub async fn swarm_pull_file(
    node: &Arc<Node>,
    file_id: &str,
    peers: Option<Vec<String>>,
    max_chunks: Option<u64>,
    concurrency: usize,
) -> AppResult<Value> {
    let (hash, name, size, chunks, owner): (String, String, i64, i64, String) = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT hash, name, size, chunks, owner_device_id FROM files WHERE file_id=?1",
            params![file_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .map_err(|_| AppError::not_found("file not found"))?
    };
    let total = chunks as u64;
    if total == 0 {
        return Err(AppError::bad_request("file has no chunks"));
    }
    let local_id = node.identity().device_id;
    let wanted = peers.unwrap_or_default();
    // Адрес и устройство, которому он принадлежит: запрос куска называет получателя.
    let mut candidates: Vec<(String, String)> = Vec::new();
    let rows: Vec<(String, String)> = {
        let conn = node.db.lock().expect("db lock");
        let collected = {
            let mut stmt = conn.prepare(
                "SELECT device_id, address FROM devices WHERE status='active' AND address != '' AND device_id != ?1 ORDER BY device_id != ?2",
            )?;
            let mapped =
                stmt.query_map(params![local_id, owner], |r| Ok((r.get(0)?, r.get(1)?)))?;
            let collected_inner: Vec<(String, String)> = mapped.collect::<Result<Vec<_>, _>>()?;
            collected_inner
        };
        collected
    };
    for (id, addr) in rows {
        if !wanted.is_empty() && !wanted.iter().any(|w| w == &id) {
            continue;
        }
        // Один адрес у двух устройств (у одного он устарел) — пробуем оба: чужой получатель откажет.
        candidates.push((id, addr));
    }
    if candidates.is_empty() {
        return Err(AppError::bad_request(
            "нет доступных источников для рой-загрузки",
        ));
    }

    let blob_dir = blob_dir(node, &hash)?;
    std::fs::create_dir_all(&blob_dir)?;
    let mut missing: Vec<u64> = (0..total)
        .filter(|i| !blob_dir.join(format!("{i}.chunk")).exists())
        .collect();
    let have_before = total - missing.len() as u64;
    if let Some(m) = max_chunks {
        missing.truncate(m as usize);
    }

    let window = concurrency.clamp(1, 8);
    #[allow(clippy::type_complexity)]
    let mut set: tokio::task::JoinSet<(u64, Option<String>, Result<Vec<u8>, String>)> =
        tokio::task::JoinSet::new();
    let mut queue = std::collections::VecDeque::from(missing.clone());
    let mut fetched = 0u64;
    let mut sources_used: Vec<String> = Vec::new();

    loop {
        while set.len() < window {
            let Some(idx) = queue.pop_front() else { break };
            let addrs: Vec<(String, String)> = {
                let rot = (idx as usize) % candidates.len();
                let mut v = candidates[rot..].to_vec();
                v.extend_from_slice(&candidates[..rot]);
                v
            };
            let node2 = node.clone();
            let fid = file_id.to_string();
            set.spawn(async move {
                let mut last = "нет источников".to_string();
                for (id, addr) in addrs {
                    let url = format!("{addr}/api/peer/files/{fid}/chunks/{idx}");
                    match crate::sync::signed_get_to(&node2, &url, &id).await {
                        Ok(resp) if resp.status().is_success() => match resp.bytes().await {
                            Ok(bytes) => {
                                return (idx, Some(addr), Ok(bytes.to_vec()));
                            }
                            Err(e) => last = e.to_string(),
                        },
                        Ok(resp) => last = format!("status {}", resp.status()),
                        Err(e) => last = e.to_string(),
                    }
                }
                (idx, None, Err(last))
            });
        }
        let Some(done) = set.join_next().await else {
            break;
        };
        let (idx, source, result) =
            done.map_err(|e| AppError::internal(format!("swarm task failed: {e}")))?;
        if let Some(s) = source {
            sources_used.push(s);
        }
        let bytes = match result {
            Ok(b) => b,
            Err(e) => {
                return Err(AppError::new(
                    reqwest::StatusCode::BAD_GATEWAY,
                    format!("chunk {idx}: {e}"),
                ))
            }
        };
        let chunk_size = if idx + 1 == total {
            size as u64 - (total - 1) * CHUNK_SIZE as u64
        } else {
            CHUNK_SIZE as u64
        };
        if bytes.len() as u64 != chunk_size {
            return Err(AppError::conflict(format!(
                "chunk {idx} integrity failed: expected {chunk_size} bytes, got {}",
                bytes.len()
            )));
        }
        write_chunk(node, &hash, idx, &bytes)?;
        {
            let conn = node.db.lock().expect("db lock");
            conn.execute(
                "INSERT OR REPLACE INTO file_chunks(hash, idx, size) VALUES(?1, ?2, ?3)",
                params![hash, idx as i64, chunk_size as i64],
            )?;
        }
        fetched += 1;
        throttle(node, bytes.len()).await;
    }

    let mut have = have_before + fetched;
    let mut complete = false;
    if have == total {
        let mut hasher = crypto_sha256();
        for idx in 0..total {
            let bytes = local_chunk(node, &hash, idx)?;
            hasher.update(&bytes);
        }
        let actual = hex_digest(&hasher);
        if actual == hash {
            complete = true;
            let now = crypto::now_rfc3339();
            let conn = node.db.lock().expect("db lock");
            conn.execute(
                "INSERT OR REPLACE INTO file_locations(hash, device_id, verified, added_at) VALUES(?1, ?2, 1, ?3)",
                params![hash, local_id, now],
            )?;
        } else {
            return Err(AppError::conflict(format!(
                "file integrity failed after swarm download: expected {hash}, got {actual}"
            )));
        }
    } else {
        have = (0..total)
            .filter(|i| blob_dir.join(format!("{i}.chunk")).exists())
            .count() as u64;
    }

    sources_used.sort();
    sources_used.dedup();
    Ok(json!({
        "file_id": file_id,
        "hash": hash,
        "name": name,
        "mode": "swarm",
        "fetched": fetched,
        "have_chunks": have,
        "total_chunks": total,
        "sources": sources_used,
        "complete": complete,
    }))
}
