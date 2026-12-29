//! Запросы проводника к другому устройству семьи: только подписанные, только по TLS, только в домашней сети.

use super::fsops::{refused, Chunk};
use super::host::{HEADER_MTIME, HEADER_SIZE};
use super::CHUNK;
use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::http::StatusCode;
use rusqlite::{params, OptionalExtension};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::time::Duration;

/// Ответ JSON (список папки) не больше.
const MAX_JSON: usize = 24 * 1024 * 1024;
/// Паузы, когда отдающий отвечает «слишком часто».
const RETRY_MS: [u64; 6] = [100, 300, 700, 1500, 3000, 6000];

#[derive(Debug, Clone)]
pub struct Peer {
    pub device_id: String,
    base: String,
}

/// Устройство, к которому можно обратиться: действующее, не отозванное, с IP-адресом из домашней сети.
pub fn peer(node: &Node, device_id: &str) -> AppResult<Peer> {
    let network = node.network_id().unwrap_or_default();
    let address: Option<String> = {
        let conn = node.db.lock().expect("db lock");
        let address = conn
            .query_row(
                "SELECT COALESCE(address, '') FROM devices
                 WHERE device_id=?1 AND network_id=?2 AND status='active'",
                params![device_id, network],
                |r| r.get(0),
            )
            .optional()?;
        address.filter(|_| !crate::family_keys::is_revoked(&conn, device_id))
    };
    let base = address
        .ok_or_else(|| AppError::not_found("device not found"))?
        .trim_end_matches('/')
        .to_string();
    if !crate::sync::peer_url_ok(&base) {
        return Err(refused("explorer_unreachable"));
    }
    // Имя вместо адреса могло бы при отправке разрешиться иначе, чем при проверке.
    let ip = reqwest::Url::parse(&base)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .and_then(|h| {
            h.trim_start_matches('[')
                .trim_end_matches(']')
                .parse::<std::net::IpAddr>()
                .ok()
        });
    if !ip.is_some_and(|ip| super::source_allowed(node, &ip)) {
        return Err(refused("explorer_not_home"));
    }
    // Номер устройства идёт в адрес запроса: только буквы, цифры и дефис.
    if !device_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(refused("explorer_unreachable"));
    }
    Ok(Peer {
        device_id: device_id.to_string(),
        base,
    })
}

/// Отказ отдающего → код для интерфейса. 401 и 403 своему окну не передаются: свой узел счёл бы их неудачным входом.
fn remote_error(status: StatusCode, body: &[u8]) -> AppError {
    const KNOWN: &[&str] = &[
        "explorer_bad_name",
        "explorer_busy",
        "explorer_changed",
        "explorer_child",
        "explorer_denied",
        "explorer_exists",
        "explorer_io",
        "explorer_is_folder",
        "explorer_no_access",
        "explorer_no_space",
        "explorer_no_tls",
        "explorer_no_trash",
        "explorer_not_found",
        "explorer_not_home",
        "explorer_read_only",
        "explorer_refused",
        "explorer_upload",
    ];
    let code = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|v| v["code"].as_str().map(str::to_string))
        .unwrap_or_default();
    let code = KNOWN
        .iter()
        .find(|k| **k == code)
        .copied()
        .unwrap_or(match status {
            // Старая версия не знает этих маршрутов.
            StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED => "explorer_old",
            StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => "explorer_refused",
            StatusCode::TOO_MANY_REQUESTS => "explorer_busy",
            _ => "explorer_io",
        });
    refused(code)
}

async fn body_of(mut response: reqwest::Response, limit: usize) -> AppResult<Vec<u8>> {
    let mut out = Vec::new();
    while let Some(piece) = response
        .chunk()
        .await
        .map_err(|_| refused("explorer_unreachable"))?
    {
        if out.len() + piece.len() > limit {
            return Err(refused("explorer_io"));
        }
        out.extend_from_slice(&piece);
    }
    Ok(out)
}

async fn send(node: &Node, peer: &Peer, op: &str, body: Vec<u8>) -> AppResult<reqwest::Response> {
    let url = format!("{}{}{}/{op}", peer.base, super::PEER_PREFIX, peer.device_id);
    let mut waits = RETRY_MS.iter();
    loop {
        let response = crate::sync::signed_post_tls_bytes(node, &url, body.clone())
            .await
            .map_err(|_| refused("explorer_unreachable"))?
            .ok_or_else(|| refused("explorer_no_tls"))?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        if status == StatusCode::TOO_MANY_REQUESTS {
            if let Some(ms) = waits.next() {
                tokio::time::sleep(Duration::from_millis(*ms)).await;
                continue;
            }
        }
        let body = body_of(response, 64 * 1024).await.unwrap_or_default();
        return Err(remote_error(status, &body));
    }
}

pub async fn call<T: DeserializeOwned>(
    node: &Node,
    peer: &Peer,
    op: &str,
    body: &Value,
) -> AppResult<T> {
    let response = send(node, peer, op, serde_json::to_vec(body)?).await?;
    let bytes = body_of(response, MAX_JSON).await?;
    serde_json::from_slice(&bytes).map_err(|_| refused("explorer_io"))
}

pub async fn thumb(node: &Node, peer: &Peer, root: &str, parts: &[String]) -> AppResult<Vec<u8>> {
    let body = json!({ "root": root, "parts": parts });
    let response = send(node, peer, "thumb", serde_json::to_vec(&body)?).await?;
    body_of(response, super::fsops::MAX_PREVIEW).await
}

pub async fn read(
    node: &Node,
    peer: &Peer,
    root: &str,
    parts: &[String],
    offset: u64,
) -> AppResult<Chunk> {
    let body = json!({ "root": root, "parts": parts, "offset": offset });
    let response = send(node, peer, "read", serde_json::to_vec(&body)?).await?;
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<i64>().ok())
    };
    let (Some(size), Some(mtime)) = (header(HEADER_SIZE), header(HEADER_MTIME)) else {
        return Err(refused("explorer_io"));
    };
    let size = u64::try_from(size).map_err(|_| refused("explorer_io"))?;
    let data = body_of(response, CHUNK).await?;
    Ok(Chunk { data, size, mtime })
}

pub async fn write(
    node: &Node,
    peer: &Peer,
    id: &str,
    offset: u64,
    data: Vec<u8>,
) -> AppResult<()> {
    // Номер приёма идёт в адрес запроса: только буквы и цифры.
    if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(refused("explorer_upload"));
    }
    send(node, peer, &format!("chunk/{id}/{offset}"), data).await?;
    Ok(())
}
