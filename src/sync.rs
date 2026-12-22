use crate::crypto;
use crate::db::{signing_key, state_vector, Node};
use crate::error::{AppError, AppResult};
use crate::events::{apply_remote_event_tx, event_from_row, json_event, Event, EVENT_COLUMNS};
use axum::http::{HeaderMap, StatusCode};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

pub const HEADER_DEVICE: &str = "x-dpp-device-id";
pub const HEADER_TIMESTAMP: &str = "x-dpp-timestamp";
pub const HEADER_NONCE: &str = "x-dpp-nonce";
pub const HEADER_SIGNATURE: &str = "x-dpp-signature";

const TIMESTAMP_TOLERANCE_SECS: i64 = 300;
const NONCE_TTL_SECS: i64 = 600;

#[derive(Debug, Clone, Serialize)]
pub struct AuthenticatedDevice {
    pub device_id: String,
    pub network_id: String,
    pub name: String,
    pub public_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerInfo {
    pub device_id: String,
    pub name: String,
    pub public_key: String,
    #[serde(default)]
    pub address: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InvitePayload {
    pub network_id: String,
    pub network_name: String,
    pub invite_secret: String,
    pub url: String,
    #[serde(default)]
    pub expires_at: i64,
    #[serde(default)]
    pub invite_signature: String,
}

pub const INVITE_TTL_SECS: i64 = 24 * 60 * 60;

pub fn invite_signing_input(
    network_id: &str,
    network_name: &str,
    invite_secret: &str,
    url: &str,
    expires_at: i64,
) -> String {
    format!("dpp-invite-v1|{network_id}|{network_name}|{invite_secret}|{url}|{expires_at}")
}

pub fn build_invite(
    node: &Node,
    network_id: String,
    network_name: String,
    invite_secret: String,
) -> AppResult<InvitePayload> {
    let identity = node.identity();
    let sk = signing_key(&identity)?;
    let mut invite = InvitePayload {
        network_id,
        network_name,
        invite_secret,
        url: node.advertise_url.clone(),
        expires_at: crypto::now_unix() + INVITE_TTL_SECS,
        invite_signature: String::new(),
    };
    let input = invite_signing_input(
        &invite.network_id,
        &invite.network_name,
        &invite.invite_secret,
        &invite.url,
        invite.expires_at,
    );
    invite.invite_signature = crypto::sign(&sk, input.as_bytes());
    Ok(invite)
}

pub fn verify_invite_signature(payload: &InvitePayload, owner_public_key: &str) -> bool {
    if payload.invite_signature.is_empty() || payload.expires_at <= 0 {
        return false;
    }
    let input = invite_signing_input(
        &payload.network_id,
        &payload.network_name,
        &payload.invite_secret,
        &payload.url,
        payload.expires_at,
    );
    crypto::verify(owner_public_key, input.as_bytes(), &payload.invite_signature)
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PullRequest {
    pub network_id: String,
    pub have: BTreeMap<String, u64>,
    pub limit: u64,
    #[serde(default)]
    pub listen_url: String,
    /// Возможности протокола запрашивающего узла (например, [`crate::events::CAP_REDACTED`]).
    /// Старые версии поле не шлют.
    #[serde(default)]
    pub caps: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PullResponse {
    pub events: Vec<Event>,
    pub more: bool,
    pub have: BTreeMap<String, u64>,
    pub peers: Vec<PeerInfo>,
    /// Возможности протокола отвечающего узла. У старых версий пусто.
    #[serde(default)]
    pub caps: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PushRequest {
    pub network_id: String,
    pub events: Vec<Event>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PushResponse {
    pub accepted: u64,
    pub duplicates: u64,
    pub errors: Vec<String>,
}

pub fn encode_invite(payload: &InvitePayload) -> String {
    format!(
        "dpp://invite/{}",
        crypto::b64url_encode(serde_json::to_vec(payload).expect("invite serializes").as_slice())
    )
}

pub fn decode_invite(code: &str) -> AppResult<(InvitePayload, Option<String>)> {
    // Ключ E2EE может быть добавлен после точки: dpp://invite/<b64>.<network_key>
    let (code_part, network_key) = match code.rsplit_once('.') {
        Some((left, tail)) if tail.len() >= 16 && !left.contains('.') => (left, Some(tail.to_string())),
        _ => (code, None),
    };
    let raw = code_part
        .strip_prefix("dpp://invite/")
        .ok_or_else(|| AppError::bad_request("invalid invite code format"))?;
    let bytes = crypto::b64url_decode(raw)?;
    let payload: InvitePayload = serde_json::from_slice(&bytes)?;
    if payload.network_id.is_empty() || payload.invite_secret.is_empty() || payload.url.is_empty() {
        return Err(AppError::bad_request("invite payload is incomplete"));
    }
    if payload.expires_at <= crypto::now_unix() {
        return Err(AppError::bad_request("invite code has expired"));
    }
    Ok((payload, network_key))
}

/// Atomically record a request nonce in SQLite; rejects replays even across node restarts.
pub fn consume_nonce(node: &Node, nonce: &str, now: i64) -> AppResult<()> {
    let conn = node.db.lock().expect("db lock");
    conn.execute("DELETE FROM used_nonces WHERE expires_at < ?1", params![now])?;
    let inserted = conn.execute(
        "INSERT OR IGNORE INTO used_nonces(nonce, expires_at) VALUES(?1, ?2)",
        params![nonce, now + NONCE_TTL_SECS],
    )?;
    if inserted == 0 {
        return Err(AppError::unauthorized("replayed nonce"));
    }
    Ok(())
}

/// Verify signature, timestamp, nonce and active-device registration for peer API calls.
pub fn verify_peer_request(
    node: &Node,
    headers: &HeaderMap,
    method: &str,
    path: &str,
    body: &[u8],
) -> AppResult<AuthenticatedDevice> {
    let device_id = header(headers, HEADER_DEVICE)
        .ok_or_else(|| AppError::unauthorized("missing device header"))?;
    let timestamp = header(headers, HEADER_TIMESTAMP)
        .ok_or_else(|| AppError::unauthorized("missing timestamp header"))?
        .parse::<i64>()
        .map_err(|_| AppError::unauthorized("invalid timestamp header"))?;
    let nonce = header(headers, HEADER_NONCE)
        .ok_or_else(|| AppError::unauthorized("missing nonce header"))?;
    let signature = header(headers, HEADER_SIGNATURE)
        .ok_or_else(|| AppError::unauthorized("missing signature header"))?;

    let now = crypto::now_unix();
    if (now - timestamp).abs() > TIMESTAMP_TOLERANCE_SECS {
        return Err(AppError::unauthorized("request timestamp is outside the allowed window"));
    }

    consume_nonce(node, &nonce, now)?;

    let conn = node.db.lock().expect("db lock");
    let row: Option<(String, String, String, String)> = conn
        .query_row(
            "SELECT network_id, name, public_key, status FROM devices WHERE device_id=?1",
            params![device_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((network_id, name, public_key, status)) = row else {
        return Err(AppError::unauthorized("device is not registered in this network"));
    };
    if status != "active" {
        return Err(AppError::forbidden("device access has been revoked"));
    }
    let signing_input = crypto::request_signing_input(method, path, timestamp, &nonce, body);
    if !crypto::verify(&public_key, signing_input.as_bytes(), &signature) {
        return Err(AppError::unauthorized("invalid request signature"));
    }
    Ok(AuthenticatedDevice { device_id, network_id, name, public_key })
}

fn header(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

pub async fn signed_post_json(
    node: &Node,
    url: &str,
    body: Value,
) -> AppResult<reqwest::Response> {
    let identity = node.identity();
    let sk = signing_key(&identity)?;
    let path = reqwest::Url::parse(url)
        .map_err(|e| AppError::bad_request(format!("invalid peer url: {e}")))?
        .path()
        .to_string();
    let bytes = serde_json::to_vec(&body)?;
    let timestamp = crypto::now_unix();
    let nonce = uuid::Uuid::new_v4().to_string();
    let signing_input = crypto::request_signing_input("POST", &path, timestamp, &nonce, &bytes);
    let signature = crypto::sign(&sk, signing_input.as_bytes());
    Ok(node
        .http
        .post(url)
        .header(HEADER_DEVICE, &identity.device_id)
        .header(HEADER_TIMESTAMP, timestamp)
        .header(HEADER_NONCE, nonce)
        .header(HEADER_SIGNATURE, signature)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(bytes)
        .send()
        .await?)
}

pub async fn signed_get(node: &Node, url: &str) -> AppResult<reqwest::Response> {
    let identity = node.identity();
    let sk = signing_key(&identity)?;
    let path = reqwest::Url::parse(url)
        .map_err(|e| AppError::bad_request(format!("invalid peer url: {e}")))?
        .path()
        .to_string();
    let timestamp = crypto::now_unix();
    let nonce = uuid::Uuid::new_v4().to_string();
    let signing_input = crypto::request_signing_input("GET", &path, timestamp, &nonce, &[]);
    let signature = crypto::sign(&sk, signing_input.as_bytes());
    Ok(node
        .http
        .get(url)
        .header(HEADER_DEVICE, &identity.device_id)
        .header(HEADER_TIMESTAMP, timestamp)
        .header(HEADER_NONCE, nonce)
        .header(HEADER_SIGNATURE, signature)
        .send()
        .await?)
}

pub fn create_network(node: &Node, name: &str) -> AppResult<Value> {
    if node.network_id().is_some() {
        return Err(AppError::conflict("node already belongs to a network"));
    }
    let identity = node.identity();
    let network_id = uuid::Uuid::new_v4().to_string();
    let invite_secret = crypto::random_token();
    let now = crypto::now_rfc3339();
    let mut conn = node.db.lock().expect("db lock");
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO networks(network_id, name, invite_secret, owner_device_id, created_at)
         VALUES(?1, ?2, ?3, ?4, ?5)",
        params![network_id, name, invite_secret, identity.device_id, now],
    )?;
    tx.execute(
        "INSERT INTO settings(key, value) VALUES('network_id', ?1)",
        params![network_id],
    )?;
    // Сетевой ключ для E2EE: генерируется в той же транзакции, чтобы не блокировать node.db повторно (иначе дедлок).
    let existing_key: Option<String> = tx
        .query_row("SELECT value FROM settings WHERE key='network_key'", [], |r| r.get(0))
        .optional()?;
    let _network_key = match existing_key {
        Some(k) if !k.is_empty() => k,
        _ => {
            let rng = ring::rand::SystemRandom::new();
            let mut raw = [0u8; 32];
            use ring::rand::SecureRandom;
            rng.fill(&mut raw).map_err(|_| AppError::internal("rng failure"))?;
            let key = crypto::b64_encode(&raw);
            tx.execute(
                "INSERT INTO settings(key, value) VALUES('network_key', ?1)",
                params![key],
            )?;
            key
        }
    };
    let event = crate::events::create_local_event_tx(
        node,
        &tx,
        "device",
        "add",
        &identity.device_id,
        json!({
            "device_id": identity.device_id,
            "name": identity.name,
            "public_key": identity.public_key,
            "address": node.advertise_url,
            "joined_at": now,
        }),
    )?;
    tx.commit()?;
    let _ = event;
    Ok(json!({ "network_id": network_id, "name": name }))
}

pub fn create_invite(node: &Node) -> AppResult<Value> {
    let network_id = node
        .network_id()
        .ok_or_else(|| AppError::bad_request("node is not joined to a network"))?;
    let identity = node.identity();
    let (name, invite_secret, owner_device_id): (String, String, String) = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT name, invite_secret, owner_device_id FROM networks WHERE network_id=?1",
            params![network_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?
    };
    if owner_device_id != identity.device_id {
        return Err(AppError::forbidden("only the network owner can create invites"));
    }
    let invite = build_invite(node, network_id, name, invite_secret)?;
    let mut code = encode_invite(&invite);
    // Ключ E2EE добавляется в код приглашения, чтобы новый узел мог расшифровать события.
    let network_key = crate::e2ee::network_key(node)?.unwrap_or_default();
    if !network_key.is_empty() {
        code = format!("{code}.{network_key}");
    }
    Ok(json!({ "invite_code": code, "url": invite.url, "expires_at": invite.expires_at }))
}

#[derive(Debug, Deserialize)]
pub struct JoinRemoteRequest {
    pub network_id: String,
    pub invite_secret: String,
    pub device_name: String,
    pub listen_url: String,
}

#[derive(Debug, Deserialize)]
pub struct JoinLocalRequest {
    pub invite_code: String,
}

pub async fn join_network(node: Arc<Node>, invite_code: &str) -> AppResult<Value> {
    let (invite, network_key) = decode_invite(invite_code)?;
    let identity = node.identity();
    let body = json!({
        "network_id": invite.network_id,
        "invite_secret": invite.invite_secret,
        "expires_at": invite.expires_at,
        "invite_signature": invite.invite_signature,
        "invite_url": invite.url,
        "device_id": identity.device_id,
        "device_name": identity.name,
        "public_key": identity.public_key,
        "listen_url": node.advertise_url,
    });
    let response = signed_join_request(node.as_ref(), &invite.url, body).await?;
    let network_name = response
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("network")
        .to_string();
    if response.get("status").and_then(Value::as_str) == Some("pending") {
        return Ok(json!({
            "network_id": invite.network_id,
            "network_name": network_name,
            "joined": false,
            "pending": true,
            "message": "waiting for the network owner to approve this device",
        }));
    }
    let proof = response
        .get("proof")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::bad_request("join response is missing proof"))?
        .to_string();
    let expected = crypto::invite_proof(&invite.invite_secret, &invite.network_id, &identity.device_id);
    if !crypto::constant_time_eq(proof.as_bytes(), expected.as_bytes()) {
        return Err(AppError::unauthorized("join proof failed"));
    }
    // Сохраняем ключ E2EE до синхронизации, чтобы расшифровать входящие события.
    if let Some(key) = &network_key {
        crate::e2ee::set_network_key(&node, key)?;
    }
    let peers: Vec<PeerInfo> = response
        .get("peers")
        .cloned()
        .map(serde_json::from_value::<Vec<PeerInfo>>)
        .transpose()?
        .unwrap_or_default();
    let now = crypto::now_rfc3339();
    {
        let mut conn = node.db.lock().expect("db lock");
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO networks(network_id, name, invite_secret, owner_device_id, created_at)
             VALUES(?1, ?2, ?3, ?4, ?5)",
            params![
                invite.network_id,
                network_name,
                invite.invite_secret,
                response
                    .get("owner_device_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
                now
            ],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO settings(key, value) VALUES('network_id', ?1)",
            params![invite.network_id],
        )?;
        tx.execute(
            "INSERT INTO devices(device_id, network_id, name, public_key, status, address, joined_at)
             VALUES(?1, ?2, ?3, ?4, 'active', ?5, ?6)
             ON CONFLICT(device_id) DO UPDATE SET name=excluded.name, address=excluded.address,
               status='active', revoked_at=NULL",
            params![
                identity.device_id,
                invite.network_id,
                identity.name,
                identity.public_key,
                node.advertise_url,
                now
            ],
        )?;
        for peer in peers {
            tx.execute(
                "INSERT OR IGNORE INTO devices(device_id, network_id, name, public_key, status, address, joined_at)
                 VALUES(?1, ?2, ?3, ?4, 'active', NULLIF(?5, ''), ?6)",
                params![peer.device_id, invite.network_id, peer.name, peer.public_key, peer.address, now],
            )?;
        }
        tx.commit()?;
    }
    Ok(json!({
        "network_id": invite.network_id,
        "network_name": network_name,
        "joined": true,
    }))
}

async fn signed_join_request(node: &Node, base_url: &str, body: Value) -> AppResult<Value> {
    let response = signed_post_json(node, &format!("{base_url}/api/peer/join"), body).await?;
    let status = response.status();
    let payload: Value = response.json().await?;
    if !status.is_success() {
        let message = payload
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("join request failed")
            .to_string();
        return Err(AppError::new(StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::BAD_GATEWAY), message));
    }
    Ok(payload)
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncPeerResult {
    pub peer_device_id: String,
    pub pulled: u64,
    pub pushed: u64,
    pub success: bool,
    pub error: Option<String>,
}

pub async fn sync_all(node: &Node) -> AppResult<Vec<SyncPeerResult>> {
    let network_id = node
        .network_id()
        .ok_or_else(|| AppError::bad_request("node is not joined to a network"))?;
    let peers: Vec<(String, String)> = {
        let conn = node.db.lock().expect("db lock");
        let mut stmt = conn.prepare(
            "SELECT device_id, address FROM devices
             WHERE network_id=?1 AND status='active' AND device_id<>?2 AND address IS NOT NULL
                   AND address<>''",
            )?;
        let rows = stmt.query_map(params![network_id, node.identity().device_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let mut results = Vec::new();
    for (peer_device_id, address) in peers {
        results.push(sync_peer(node, &network_id, &peer_device_id, &address).await);
    }
    Ok(results)
}

pub async fn sync_peer(node: &Node, network_id: &str, peer_device_id: &str, address: &str) -> SyncPeerResult {
    match sync_peer_inner(node, network_id, peer_device_id, address).await {
        Ok((pulled, pushed)) => {
            mark_peer_sync(node, peer_device_id, None);
            SyncPeerResult { peer_device_id: peer_device_id.to_string(), pulled, pushed, success: true, error: None }
        }
        Err(e) => {
            mark_peer_sync(node, peer_device_id, Some(&e.message));
            SyncPeerResult {
                peer_device_id: peer_device_id.to_string(),
                pulled: 0,
                pushed: 0,
                success: false,
                error: Some(e.message),
            }
        }
    }
}

fn mark_peer_sync(node: &Node, peer_device_id: &str, error: Option<&str>) {
    let now = crypto::now_rfc3339();
    if let Ok(conn) = node.db.lock() {
        let _ = conn.execute(
            "INSERT INTO peer_sync(peer_device_id, last_attempt_at, last_success_at, last_error)
             VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(peer_device_id) DO UPDATE SET last_attempt_at=excluded.last_attempt_at,
               last_success_at=COALESCE(?3, peer_sync.last_success_at),
               last_error=?4",
            params![peer_device_id, now, if error.is_none() { Some(now.clone()) } else { None }, error],
        );
    }
}

async fn sync_peer_inner(
    node: &Node,
    network_id: &str,
    peer_device_id: &str,
    address: &str,
) -> AppResult<(u64, u64)> {
    let mut pulled_total = 0u64;
    let mut pushed_total = 0u64;
    let mut peer_have: BTreeMap<String, u64> = BTreeMap::new();
    let mut peer_redacted_ok = false;
    for _round in 0..100 {
        let have = {
            let conn = node.db.lock().expect("db lock");
            state_vector(&conn)?
        };
        let response = peer_json(
            signed_post_json(
                node,
                &format!("{address}/api/peer/sync/pull"),
                json!({
                    "network_id": network_id,
                    "have": have,
                    "limit": 200,
                    "listen_url": node.advertise_url,
                    "caps": [crate::events::CAP_REDACTED],
                }),
            )
            .await?,
        )
        .await?;
        let response: PullResponse = serde_json::from_value(response)?;
        let events = response.events.clone();
        let more = response.more;
        peer_redacted_ok = response.caps.iter().any(|c| c == crate::events::CAP_REDACTED);
        peer_have = response.have.clone();
        remember_peer_have(node, peer_device_id, &peer_have);
        remember_peers(node, &response.peers);
        let applied = events.iter().try_for_each(|event| apply_one(node, event));
        // Вычищенное при применении (удалено у всех): вложения и WAL.
        crate::chat::flush_redactions(node);
        applied?;
        pulled_total += events.len() as u64;
        if !more {
            break;
        }
    }

    let local_device_id = node.identity().device_id;
    let _ = peer_device_id;
    for _round in 0..100 {
        let known_seq = peer_have.get(&local_device_id).copied().unwrap_or(0);
        let events: Vec<Event> = {
            let conn = node.db.lock().expect("db lock");
            let mut stmt = conn.prepare(&format!(
                "SELECT {EVENT_COLUMNS} FROM events WHERE device_id=?1 AND seq>?2 ORDER BY seq LIMIT 500"
            ))?;
            let rows = stmt.query_map(params![local_device_id, known_seq as i64], event_from_row)?;
            let mut events = rows.collect::<Result<Vec<_>, _>>()?;
            // Старая версия не примет вычищенное событие (подпись v1 не сходится): отдаём только то, что до него.
            // Она догонит после обновления; ошибок и обрыва синхронизации нет.
            if !peer_redacted_ok {
                if let Some(pos) = events.iter().position(|e| e.redacted) {
                    events.truncate(pos);
                }
            }
            events
        };
        if events.is_empty() {
            break;
        }
        let last_seq = events.last().map(|e| e.seq).unwrap_or(known_seq);
        let response = peer_json(
            signed_post_json(
                node,
                &format!("{address}/api/peer/sync/push"),
                json!({ "network_id": network_id, "events": events.iter().map(json_event).collect::<Vec<_>>() }),
            )
            .await?,
        )
        .await?;
        let response: PushResponse = serde_json::from_value(response)?;
        let accepted = response.accepted;
        let duplicates = response.duplicates;
        let errors = response.errors.clone();
        if !errors.is_empty() {
            return Err(AppError::conflict(format!("peer rejected events: {}", errors.join("; "))));
        }
        pushed_total += accepted;
        if accepted + duplicates < events.len() as u64 {
            return Err(AppError::conflict("peer did not accept all pushed events"));
        }
        peer_have.insert(local_device_id.clone(), last_seq);
        remember_peer_have(node, peer_device_id, &peer_have);
        if (events.len() as u64) < 500 {
            break;
        }
    }
    Ok((pulled_total, pushed_total))
}

async fn peer_json(response: reqwest::Response) -> AppResult<Value> {
    let status = response.status();
    let payload: Value = response.json().await?;
    if !status.is_success() {
        let message = payload
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("peer request failed")
            .to_string();
        return Err(AppError::new(
            StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::BAD_GATEWAY),
            message,
        ));
    }
    Ok(payload)
}

fn apply_one(node: &Node, event: &Event) -> AppResult<()> {
    // Ключ читается до захвата node.db, иначе deadlock (network_key сам берёт ту же блокировку).
    let key = crate::e2ee::network_key(node)?.map(std::string::String::into_boxed_str);
    let mut conn = node.db.lock().expect("db lock");
    let tx = conn.transaction()?;
    let local_device_id = node.identity().device_id;
    match apply_remote_event_tx(&tx, event, &local_device_id, key.as_deref()) {
        Ok(_) => tx.commit().map_err(AppError::from),
        Err(AppError { status, .. }) if status == StatusCode::CONFLICT => {
            tx.rollback()?;
            Err(AppError::conflict("event could not be applied"))
        }
        Err(e) => {
            tx.rollback()?;
            Err(e)
        }
    }
}

fn remember_peer_have(node: &Node, peer_device_id: &str, have: &BTreeMap<String, u64>) {
    let Ok(conn) = node.db.lock() else { return };
    for (device_id, seq) in have {
        let _ = conn.execute(
            "INSERT INTO peer_have(peer_device_id, device_id, max_seq) VALUES(?1, ?2, ?3)
             ON CONFLICT(peer_device_id, device_id) DO UPDATE SET
               max_seq=MAX(peer_have.max_seq, excluded.max_seq)",
            params![peer_device_id, device_id, *seq as i64],
        );
    }
}

fn remember_peers(node: &Node, peers: &[PeerInfo]) {
    let Ok(conn) = node.db.lock() else { return };
    for peer in peers {
        if peer.address.is_empty() {
            continue;
        }
        let _ = conn.execute(
            "UPDATE devices SET address=?2 WHERE device_id=?1",
            params![peer.device_id, peer.address],
        );
    }
}

/// События, которых нет у запрашивающего. `redacted_ok=false` (старая версия без [`crate::events::CAP_REDACTED`]):
/// вычищенное событие и всё после него от того же устройства не отдаются — старая версия отвергла бы его
/// подпись и остановила бы синхронизацию; остальное идёт как обычно.
pub fn missing_events_for_pull(
    conn: &Connection,
    network_id: &str,
    have: &BTreeMap<String, u64>,
    limit: u64,
    redacted_ok: bool,
) -> AppResult<(Vec<Event>, bool)> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {EVENT_COLUMNS} FROM events WHERE network_id=?1 ORDER BY rowid"
    ))?;
    let rows = stmt.query_map(params![network_id], event_from_row)?;
    let mut events = Vec::new();
    let mut held_back: std::collections::HashSet<String> = std::collections::HashSet::new();
    for row in rows {
        let event = row?;
        let known = have.get(&event.device_id).copied().unwrap_or(0);
        if !redacted_ok && (event.redacted || held_back.contains(&event.device_id)) {
            if event.seq > known {
                held_back.insert(event.device_id.clone());
            }
            continue;
        }
        if event.seq > known {
            events.push(event);
            if events.len() as u64 >= limit {
                break;
            }
        }
    }
    let more = events.len() as u64 == limit;
    Ok((events, more))
}

// ---------- Фоновая синхронизация семьи ----------

pub const SYNC_INTERVAL_SETTING: &str = "sync_interval_secs";
pub const DEFAULT_SYNC_INTERVAL_SECS: u64 = 300;
pub const MIN_SYNC_INTERVAL_SECS: u64 = 30;
pub const MAX_SYNC_INTERVAL_SECS: u64 = 86_400;
/// После стольких неудач подряд с одним устройством в журнал пишется предупреждение (один раз до восстановления связи).
const BG_SYNC_FAILURES_BEFORE_WARNING: u32 = 3;

/// Состояние фоновой синхронизации узла.
#[derive(Default)]
pub struct BgSyncState {
    busy: std::sync::atomic::AtomicBool,
    /// Неудачи подряд по устройствам семьи.
    failures: std::sync::Mutex<HashMap<String, u32>>,
}

/// Метка занятости: пока жива, фоновая синхронизация не стартует. Ручной запуск тоже берёт её,
/// чтобы два прохода не шли одновременно; если метка уже занята фоновым проходом, ручной запуск продолжается без неё.
pub struct BgSyncGuard<'a> {
    state: &'a BgSyncState,
    owned: bool,
}

impl<'a> BgSyncGuard<'a> {
    pub fn acquire(state: &'a BgSyncState) -> Option<BgSyncGuard<'a>> {
        use std::sync::atomic::Ordering;
        state
            .busy
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| BgSyncGuard { state, owned: true })
    }

    /// Для ручного запуска: метка берётся, если свободна; занятая не мешает.
    pub fn acquire_or_share(state: &'a BgSyncState) -> BgSyncGuard<'a> {
        Self::acquire(state).unwrap_or(BgSyncGuard { state, owned: false })
    }
}

impl Drop for BgSyncGuard<'_> {
    fn drop(&mut self) {
        if self.owned {
            self.state.busy.store(false, std::sync::atomic::Ordering::Release);
        }
    }
}

/// Интервал фоновой синхронизации в секундах: 0 — выключено; по умолчанию 300, не меньше 30.
pub fn sync_interval_secs(node: &Node) -> u64 {
    match node.get_setting(SYNC_INTERVAL_SETTING).ok().flatten().and_then(|v| v.trim().parse::<u64>().ok()) {
        None => DEFAULT_SYNC_INTERVAL_SECS,
        Some(0) => 0,
        Some(v) => v.clamp(MIN_SYNC_INTERVAL_SECS, MAX_SYNC_INTERVAL_SECS),
    }
}

/// Пора ли запускать очередной проход: выключено при интервале 0.
pub fn background_due(interval_secs: u64, last_run: i64, now: i64) -> bool {
    interval_secs > 0 && now.saturating_sub(last_run) >= interval_secs as i64
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BgSyncOutcome {
    Disabled,
    NoNetwork,
    Busy,
    Done { peers: usize, failed: usize, pulled: u64, pushed: u64 },
}

/// Один проход фоновой синхронизации со всеми активными устройствами семьи. Блокировка БД во время сети не держится
/// (её берёт только `sync_all` на короткие запросы). Журнал: успех без изменений молчит, ошибки важны после серии неудач.
pub async fn background_sync_once(node: &Node) -> BgSyncOutcome {
    if sync_interval_secs(node) == 0 {
        return BgSyncOutcome::Disabled;
    }
    if node.network_id().is_none() {
        return BgSyncOutcome::NoNetwork;
    }
    let Some(_guard) = BgSyncGuard::acquire(&node.bg_sync) else { return BgSyncOutcome::Busy };
    let results = match sync_all(node).await {
        Ok(r) => r,
        Err(e) => {
            crate::applog::temp(node, "sync", "Фоновая синхронизация не запустилась", &e.message);
            return BgSyncOutcome::NoNetwork;
        }
    };
    let (mut failed, mut pulled, mut pushed) = (0usize, 0u64, 0u64);
    for r in &results {
        pulled += r.pulled;
        pushed += r.pushed;
        let short: String = r.peer_device_id.chars().take(8).collect();
        let streak = {
            let mut map = node.bg_sync.failures.lock().expect("bg sync lock");
            if r.success {
                map.remove(&r.peer_device_id).unwrap_or(0)
            } else {
                let c = map.entry(r.peer_device_id.clone()).or_insert(0);
                *c += 1;
                *c
            }
        };
        if r.success {
            if streak >= BG_SYNC_FAILURES_BEFORE_WARNING {
                crate::applog::important(node, "info", "sync", "Связь с устройством семьи восстановлена", &short);
            }
        } else {
            failed += 1;
            let err = r.error.clone().unwrap_or_default();
            if streak == BG_SYNC_FAILURES_BEFORE_WARNING {
                crate::applog::important(node, "warn", "sync", "Устройство семьи не отвечает на синхронизацию", &format!("{short}: {err}"));
            } else {
                crate::applog::temp(node, "sync", "Синхронизация с устройством не удалась", &format!("{short}: {err}"));
            }
        }
    }
    if pulled + pushed > 0 {
        crate::applog::temp(node, "sync", "Фоновая синхронизация", &format!("получено {pulled}, отправлено {pushed}"));
    }
    BgSyncOutcome::Done { peers: results.len(), failed, pulled, pushed }
}

fn require_adult_sync(node: &Arc<Node>) -> AppResult<()> {
    if crate::location::current_role(node) != "adult" {
        return Err(AppError::forbidden("sync settings can be changed only by an adult"));
    }
    Ok(())
}

fn sync_settings_json(node: &Node) -> Value {
    let v = sync_interval_secs(node);
    json!({
        "sync_interval_secs": v, "enabled": v > 0,
        "default_secs": DEFAULT_SYNC_INTERVAL_SECS, "min_secs": MIN_SYNC_INTERVAL_SECS,
    })
}

/// GET /api/sync/settings — интервал фоновой синхронизации.
pub async fn sync_settings_get(axum::extract::State(node): axum::extract::State<Arc<Node>>) -> AppResult<axum::Json<Value>> {
    require_adult_sync(&node)?;
    Ok(axum::Json(sync_settings_json(&node)))
}

/// POST/PUT /api/sync/settings {"sync_interval_secs": 300} — 0 выключает, значения 1..29 поднимаются до 30.
pub async fn sync_settings_put(
    axum::extract::State(node): axum::extract::State<Arc<Node>>,
    axum::Json(body): axum::Json<Value>,
) -> AppResult<axum::Json<Value>> {
    require_adult_sync(&node)?;
    let secs = body["sync_interval_secs"]
        .as_u64()
        .ok_or_else(|| AppError::bad_request("sync_interval_secs must be a non-negative integer"))?;
    let stored = if secs == 0 { 0 } else { secs.clamp(MIN_SYNC_INTERVAL_SECS, MAX_SYNC_INTERVAL_SECS) };
    node.set_setting(SYNC_INTERVAL_SETTING, &stored.to_string())?;
    crate::applog::important(&node, "info", "sync", "Изменён интервал фоновой синхронизации", &format!("{stored} с"));
    Ok(axum::Json(sync_settings_json(&node)))
}

pub fn _unused_map(_: &HashMap<String, String>) {}
