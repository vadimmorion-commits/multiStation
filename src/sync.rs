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
    /// Открытый ключ владельца: вход сразу проверяет его TLS-сертификат. Старые версии поле не шлют.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_key: Option<String>,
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
        url: node.advertise_url(),
        expires_at: crypto::now_unix() + INVITE_TTL_SECS,
        invite_signature: String::new(),
        owner_key: Some(identity.public_key.clone()),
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
    crypto::verify(
        owner_public_key,
        input.as_bytes(),
        &payload.invite_signature,
    )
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
    /// Исходные события, которые узел просит вместо неподтверждённых заглушек
    /// ([`crate::events::wanted_originals`]). Старые версии поле не шлют и не читают.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub want: Vec<String>,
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
    /// Исходные (невычищенные) события по списку `want` запроса, если они есть у отвечающего.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub full: Vec<Event>,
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

/// Адрес узла, на который можно слать подписанные запросы: `http(s)://хост[:порт][/префикс]` без логина, `?` и `#`.
/// Без них к адресу нельзя приписать произвольный путь: запрос всегда идёт на `.../api/peer/...`.
pub fn peer_url_ok(url: &str) -> bool {
    if url.len() > 512 || url.contains(['?', '#']) {
        return false;
    }
    reqwest::Url::parse(url).is_ok_and(|u| {
        matches!(u.scheme(), "http" | "https")
            && u.host_str().is_some_and(|h| !h.is_empty())
            && u.username().is_empty()
            && u.password().is_none()
    })
}

pub fn encode_invite(payload: &InvitePayload) -> String {
    format!(
        "dpp://invite/{}",
        crypto::b64url_encode(
            serde_json::to_vec(payload)
                .expect("invite serializes")
                .as_slice()
        )
    )
}

pub fn decode_invite(code: &str) -> AppResult<(InvitePayload, Option<String>)> {
    // Ключ E2EE может быть добавлен после точки: dpp://invite/<b64>.<network_key>
    let (code_part, network_key) = match code.rsplit_once('.') {
        Some((left, tail)) if tail.len() >= 16 && !left.contains('.') => {
            (left, Some(tail.to_string()))
        }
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
    if !peer_url_ok(&payload.url) {
        return Err(AppError::bad_request(
            "invite address is not a valid node address",
        ));
    }
    if payload.expires_at <= crypto::now_unix() {
        return Err(AppError::bad_request("invite code has expired"));
    }
    Ok((payload, network_key))
}

const MAX_NONCE_LEN: usize = 128;
/// Номер запроса может называть получателя (`<номер>.to.<устройство>`): другое устройство такой запрос не примет, и
/// переслать его туда, где отправителю открыто больше, нельзя. Номер подписан; прежние версии его не разбирают, и
/// запросы без получателя принимаются как раньше.
const NONCE_TO: &str = ".to.";

/// Atomically record a request nonce in SQLite; rejects replays even across node restarts.
pub fn consume_nonce(node: &Node, nonce: &str, now: i64) -> AppResult<()> {
    if nonce.is_empty() || nonce.len() > MAX_NONCE_LEN {
        return Err(AppError::unauthorized("invalid nonce"));
    }
    let conn = node.db.lock().expect("db lock");
    conn.execute(
        "DELETE FROM used_nonces WHERE expires_at < ?1",
        params![now],
    )?;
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
    let (device, nonce) = verify_peer_signature(node, headers, method, path, body)?;
    // Номер тратится только после проверки подписи: чужой запрос не «сжигает» номер настоящего.
    consume_nonce(node, &nonce, crypto::now_unix())?;
    Ok(device)
}

/// То же без траты одноразового номера: только для сообщений, у которых своя защита от повтора (сеанс удалённого
/// управления: номера внутри шифрованного канала). Второе значение — номер из запроса.
pub(crate) fn verify_peer_signature(
    node: &Node,
    headers: &HeaderMap,
    method: &str,
    path: &str,
    body: &[u8],
) -> AppResult<(AuthenticatedDevice, String)> {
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
        return Err(AppError::unauthorized(
            "request timestamp is outside the allowed window",
        ));
    }

    let row: Option<(String, String, String, String)> = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT network_id, name, public_key, status FROM devices WHERE device_id=?1",
            params![device_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
    };
    let Some((network_id, name, public_key, status)) = row else {
        return Err(AppError::unauthorized(
            "device is not registered in this network",
        ));
    };
    let blocked = {
        let conn = node.db.lock().expect("db lock");
        crate::family_keys::is_revoked(&conn, &device_id)
    };
    if status != "active" || blocked {
        return Err(AppError::forbidden("device access has been revoked"));
    }
    let signing_input = crypto::request_signing_input(method, path, timestamp, &nonce, body);
    if !crypto::verify(&public_key, signing_input.as_bytes(), &signature) {
        return Err(AppError::unauthorized("invalid request signature"));
    }
    if nonce
        .split_once(NONCE_TO)
        .is_some_and(|(_, to)| to != node.identity().device_id)
    {
        return Err(AppError::unauthorized(
            "the request is addressed to another device",
        ));
    }
    // Устройство прежней сети (узел вступил в другую) доступа не имеет.
    if node.network_id().as_deref() != Some(network_id.as_str()) {
        return Err(AppError::unauthorized(
            "device is not registered in this network",
        ));
    }
    let device = AuthenticatedDevice {
        device_id,
        network_id,
        name,
        public_key,
    };
    Ok((device, nonce))
}

fn header(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

/// Заголовки подписанного запроса этого устройства: устройство, время, одноразовый номер (с получателем `to`), подпись.
pub(crate) fn signed_headers(
    node: &Node,
    method: &str,
    path: &str,
    body: &[u8],
    to: Option<&str>,
) -> AppResult<[(&'static str, String); 4]> {
    let identity = node.identity();
    let sk = signing_key(&identity)?;
    let timestamp = crypto::now_unix();
    let mut nonce = uuid::Uuid::new_v4().to_string();
    if let Some(to) = to {
        nonce = format!("{nonce}{NONCE_TO}{to}");
    }
    let signing_input = crypto::request_signing_input(method, path, timestamp, &nonce, body);
    let signature = crypto::sign(&sk, signing_input.as_bytes());
    Ok([
        (HEADER_DEVICE, identity.device_id),
        (HEADER_TIMESTAMP, timestamp.to_string()),
        (HEADER_NONCE, nonce),
        (HEADER_SIGNATURE, signature),
    ])
}

fn signed_request(
    node: &Node,
    method: &str,
    url: &str,
    bytes: Vec<u8>,
    to: Option<&str>,
) -> AppResult<impl Fn(&reqwest::Client, &str) -> reqwest::RequestBuilder> {
    let path = reqwest::Url::parse(url)
        .map_err(|e| AppError::bad_request(format!("invalid peer url: {e}")))?
        .path()
        .to_string();
    let headers = signed_headers(node, method, &path, &bytes, to)?;
    let get = method == "GET";
    Ok(move |client: &reqwest::Client, url: &str| {
        let request = if get {
            client.get(url)
        } else {
            client
                .post(url)
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(bytes.clone())
        };
        headers.iter().fold(request, |request, (name, value)| {
            request.header(*name, value)
        })
    })
}

async fn sent(
    node: &Node,
    method: &str,
    url: &str,
    bytes: Vec<u8>,
    owner_key: Option<&str>,
    to: Option<&str>,
) -> AppResult<reqwest::Response> {
    let build = signed_request(node, method, url, bytes, to)?;
    crate::peer_link::send(node, url, owner_key, false, build)
        .await?
        .map(|s| s.response)
        .ok_or_else(|| AppError::internal("request was not sent"))
}

pub async fn signed_post_json(node: &Node, url: &str, body: Value) -> AppResult<reqwest::Response> {
    sent(node, "POST", url, serde_json::to_vec(&body)?, None, None).await
}

/// То же, с получателем в подписи: для запросов, пересылка которых другому устройству дала бы лишнее.
pub async fn signed_post_json_to(
    node: &Node,
    url: &str,
    to: &str,
    body: Value,
) -> AppResult<reqwest::Response> {
    sent(
        node,
        "POST",
        url,
        serde_json::to_vec(&body)?,
        None,
        Some(to),
    )
    .await
}

pub async fn signed_get_to(node: &Node, url: &str, to: &str) -> AppResult<reqwest::Response> {
    sent(node, "GET", url, Vec::new(), None, Some(to)).await
}

/// POST только по TLS; `None` — зашифрованного соединения нет, ничего не отправлено открытым текстом.
pub async fn signed_post_tls(
    node: &Node,
    url: &str,
    body: Value,
) -> AppResult<Option<reqwest::Response>> {
    signed_post_tls_bytes(node, url, serde_json::to_vec(&body)?).await
}

/// То же с готовым телом (JSON или кусок файла: подпись покрывает тело целиком).
pub async fn signed_post_tls_bytes(
    node: &Node,
    url: &str,
    body: Vec<u8>,
) -> AppResult<Option<reqwest::Response>> {
    let build = signed_request(node, "POST", url, body, None)?;
    Ok(crate::peer_link::send(node, url, None, true, build)
        .await?
        .filter(|s| s.tls)
        .map(|s| s.response))
}

pub async fn signed_get(node: &Node, url: &str) -> AppResult<reqwest::Response> {
    sent(node, "GET", url, Vec::new(), None, None).await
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
        .query_row(
            "SELECT value FROM settings WHERE key='network_key'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let _network_key = match existing_key {
        Some(k) if !k.is_empty() => k,
        _ => {
            let rng = ring::rand::SystemRandom::new();
            let mut raw = [0u8; 32];
            use ring::rand::SecureRandom;
            rng.fill(&mut raw)
                .map_err(|_| AppError::internal("rng failure"))?;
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
            "address": node.advertise_url(),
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
        return Err(AppError::forbidden(
            "only the network owner can create invites",
        ));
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

/// Отпечаток сетевого ключа.
pub fn network_key_fingerprint(key: &str) -> String {
    crypto::sha256_hex(key.as_bytes())
}

pub async fn join_network(node: Arc<Node>, invite_code: &str) -> AppResult<Value> {
    let (invite, network_key) = decode_invite(invite_code)?;
    let identity = node.identity();
    let mut body = json!({
        "network_id": invite.network_id,
        "invite_secret": invite.invite_secret,
        "expires_at": invite.expires_at,
        "invite_signature": invite.invite_signature,
        "invite_url": invite.url,
        "device_id": identity.device_id,
        "device_name": identity.name,
        "public_key": identity.public_key,
        "listen_url": node.advertise_url(),
    });
    // Отпечаток ключа из кода: владелец отклонит вход, если ключ в коде подменили. Код без ключа (так его отдаёт
    // `GET /api/network`) отпечатка не несёт.
    if let Some(key) = &network_key {
        body["network_key_sha256"] = json!(network_key_fingerprint(key));
    }
    let response = signed_join_request(
        node.as_ref(),
        &invite.url,
        body,
        invite.owner_key.as_deref(),
    )
    .await?;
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
    let expected = crypto::invite_proof(
        &invite.invite_secret,
        &invite.network_id,
        &identity.device_id,
    );
    if !crypto::constant_time_eq(proof.as_bytes(), expected.as_bytes()) {
        return Err(AppError::unauthorized("join proof failed"));
    }
    // Связка ключей и метки TLS прежней сети к новой не относятся.
    crate::family_keys::forget(&node)?;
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
                node.advertise_url(),
                now
            ],
        )?;
        for peer in peers {
            tx.execute(
                "INSERT OR IGNORE INTO devices(device_id, network_id, name, public_key, status, address, joined_at)
                 VALUES(?1, ?2, ?3, ?4, 'active', NULLIF(?5, ''), ?6)",
                params![
                    peer.device_id,
                    invite.network_id,
                    peer.name,
                    peer.public_key,
                    if peer_url_ok(&peer.address) { peer.address.as_str() } else { "" },
                    now
                ],
            )?;
        }
        if let Some(history) = response.get("ownership") {
            crate::ownership::adopt(&tx, &serde_json::from_value(history.clone())?)?;
        }
        tx.commit()?;
    }
    // Вход шёл с проверкой сертификата владельца по ключу из приглашения: простой HTTP с ним больше не нужен.
    if invite.owner_key.is_some() {
        if let Some(owner) = response.get("owner_device_id").and_then(Value::as_str) {
            crate::peer_link::require_tls(&node, owner);
        }
    }
    Ok(json!({
        "network_id": invite.network_id,
        "network_name": network_name,
        "joined": true,
    }))
}

async fn signed_join_request(
    node: &Node,
    base_url: &str,
    body: Value,
    owner_key: Option<&str>,
) -> AppResult<Value> {
    let response = sent(
        node,
        "POST",
        &format!("{base_url}/api/peer/join"),
        serde_json::to_vec(&body)?,
        owner_key,
        None,
    )
    .await?;
    let status = response.status();
    let payload: Value = response.json().await?;
    if !status.is_success() {
        let message = payload
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("join request failed")
            .to_string();
        return Err(AppError::new(
            StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::BAD_GATEWAY),
            message,
        ));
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
    // Роль устройства (взрослое/детское) уходит семье событием журнала, если изменилась.
    if let Err(e) = crate::child_mode::publish_role(node) {
        crate::applog::temp(
            node,
            "sync",
            "Роль устройства не записана в журнал",
            &e.message,
        );
    }
    let peers: Vec<(String, String)> = {
        let conn = node.db.lock().expect("db lock");
        let mut stmt = conn.prepare(
            "SELECT d.device_id, d.address FROM devices d
             LEFT JOIN peer_sync s ON s.peer_device_id=d.device_id
             WHERE d.network_id=?1 AND d.status='active' AND d.device_id<>?2 AND d.address IS NOT NULL
                   AND d.address<>''
             ORDER BY s.last_error IS NOT NULL, s.last_success_at DESC",
        )?;
        let rows = stmt.query_map(params![network_id, node.identity().device_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut peers = rows.collect::<Result<Vec<_>, _>>()?;
        peers.retain(|(id, _)| !crate::family_keys::is_revoked(&conn, id));
        peers
    };
    let mut results = Vec::new();
    for (peer_device_id, address) in peers {
        results.push(sync_peer(node, &network_id, &peer_device_id, &address).await);
    }
    Ok(results)
}

pub async fn sync_peer(
    node: &Node,
    network_id: &str,
    peer_device_id: &str,
    address: &str,
) -> SyncPeerResult {
    match sync_peer_inner(node, network_id, peer_device_id, address).await {
        Ok((pulled, pushed)) => {
            mark_peer_sync(node, peer_device_id, None);
            SyncPeerResult {
                peer_device_id: peer_device_id.to_string(),
                pulled,
                pushed,
                success: true,
                error: None,
            }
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
            params![
                peer_device_id,
                now,
                if error.is_none() {
                    Some(now.clone())
                } else {
                    None
                },
                error
            ],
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
    let owner_device_id: String = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT owner_device_id FROM networks WHERE network_id=?1",
            params![network_id],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_default()
    };
    // Ключи семьи раньше событий: после отзыва новые события запечатаны новым ключом.
    if let Err(e) = crate::family_keys::exchange(node, network_id, peer_device_id, address).await {
        crate::applog::temp(node, "sync", "Обмен ключами семьи не удался", &e.message);
    }
    for _round in 0..100 {
        let (have, want) = {
            let conn = node.db.lock().expect("db lock");
            (
                state_vector(&conn)?,
                crate::events::wanted_originals(&conn)?,
            )
        };
        let response = peer_json(
            signed_post_json(
                node,
                &format!("{address}/api/peer/sync/pull"),
                json!({
                    "network_id": network_id,
                    "have": have,
                    "limit": 200,
                    "listen_url": node.advertise_url(),
                    "caps": [crate::events::CAP_REDACTED],
                    "want": want,
                }),
            )
            .await?,
        )
        .await?;
        let response: PullResponse = serde_json::from_value(response)?;
        let events = response.events.clone();
        let more = response.more;
        peer_redacted_ok = response
            .caps
            .iter()
            .any(|c| c == crate::events::CAP_REDACTED);
        peer_have = response.have.clone();
        remember_peer_have(node, peer_device_id, &peer_have);
        // Устройство ответило по своему адресу из `devices` (оба вызова `sync_peer` берут его оттуда): адрес верный,
        // и его ответный список `peers` (где есть и его строка) не должен его затирать.
        note_direct_address(node, peer_device_id);
        remember_peers(node, &response.peers);
        let (accepted, held) = split_unsigned_stubs(&events, peer_device_id, &owner_device_id);
        if held > 0 {
            crate::applog::important(
                node,
                "warn",
                "security",
                "Не приняты записи об удалении без подписи от стороннего устройства",
                &format!("записей: {held}, устройство: {peer_device_id}"),
            );
        }
        let applied = accepted.iter().try_for_each(|event| apply_one(node, event));
        // Исходные события вместо неподтверждённых заглушек: ошибка одного не мешает остальным.
        for original in &response.full {
            restore_one(node, original);
        }
        // Вычищенное при применении (удалено у всех): вложения и WAL.
        crate::chat::flush_redactions(node);
        applied?;
        pulled_total += accepted.len() as u64;
        if !more || accepted.is_empty() {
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
            let rows =
                stmt.query_map(params![local_device_id, known_seq as i64], event_from_row)?;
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
            return Err(AppError::conflict(format!(
                "peer rejected events: {}",
                errors.join("; ")
            )));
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

/// Заглушку старого формата (без подписи v2) проверить нечем, поэтому она принимается только от самого автора или
/// от владельца сети. Иначе любое устройство могло бы занять чужой номер `seq` и остановить синхронизацию автора.
/// Отложенное и всё следующее за ним от того же автора придёт от автора или владельца; второе значение — сколько
/// записей отложено.
fn split_unsigned_stubs<'a>(
    events: &'a [Event],
    peer_device_id: &str,
    owner_device_id: &str,
) -> (Vec<&'a Event>, usize) {
    let mut held_authors = std::collections::HashSet::new();
    let mut accepted = Vec::with_capacity(events.len());
    for event in events {
        let unsigned = event.redacted && (event.payload_hash.is_none() || event.sig2.is_none());
        if unsigned && peer_device_id != event.device_id && peer_device_id != owner_device_id {
            held_authors.insert(event.device_id.as_str());
        }
        if !held_authors.contains(event.device_id.as_str()) {
            accepted.push(event);
        }
    }
    let held = events.len() - accepted.len();
    (accepted, held)
}

fn apply_one(node: &Node, event: &Event) -> AppResult<()> {
    // Ключ читается до захвата node.db, иначе deadlock (network_key сам берёт ту же блокировку).
    let key = crate::e2ee::network_key(node)?.map(std::string::String::into_boxed_str);
    // Хэш удаляемого файла — до применения: после удаления записи его уже не найти, а куски с диска убрать надо.
    let deleted_file_hash: Option<String> = if event.entity_type == "file" && event.op == "delete" {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT hash FROM files WHERE file_id=?1",
            params![event.entity_id],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten()
    } else {
        None
    };
    // Транзакция и блокировка базы: блок отпускаем до уборки кусков на диске (cleanup сам берёт блокировку).
    let applied = {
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
    };
    applied?;
    if let Some(hash) = deleted_file_hash {
        let _ = crate::files::cleanup_orphan_chunks(node, &hash);
    }
    Ok(())
}

fn restore_one(node: &Node, event: &Event) {
    let Ok(key) = crate::e2ee::network_key(node) else {
        return;
    };
    let mut conn = node.db.lock().expect("db lock");
    let Ok(tx) = conn.transaction() else { return };
    match crate::events::restore_original(&tx, event, key.as_deref()) {
        Ok(true) => {
            let _ = tx.commit();
        }
        _ => {
            let _ = tx.rollback();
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

/// Адреса устройств из списка `peers` ответа другого устройства. Не перезаписываются строки, которые этот узел знает
/// точнее: своя (её адрес — свой `advertise_url`, его ведёт сам узел) и устройства, чей адрес недавно подтверждён
/// напрямую ([`PeerSeen::address_at`]): чужой список мог устареть (устройство сменило сеть и сообщило новый адрес
/// только нам).
fn remember_peers(node: &Node, peers: &[PeerInfo]) {
    let me = node.identity().device_id;
    let now = crypto::now_unix();
    let fresh = direct_address_fresh_secs(node);
    let seen = peers_seen(node);
    let Some(network_id) = node.network_id() else {
        return;
    };
    let Ok(conn) = node.db.lock() else { return };
    for peer in peers {
        if !peer_url_ok(&peer.address) || peer.device_id == me {
            continue;
        }
        if seen
            .get(&peer.device_id)
            .and_then(|s| s.address_at)
            .is_some_and(|at| now - at <= fresh)
        {
            continue;
        }
        let _ = conn.execute(
            "UPDATE devices SET address=?2 WHERE device_id=?1 AND network_id=?3",
            params![peer.device_id, peer.address, network_id],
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
    /// Связь с устройствами семьи из первых рук (в памяти, до перезапуска): [`PeerSeen`] по device_id.
    seen: std::sync::Mutex<HashMap<String, PeerSeen>>,
}

/// Что узел знает о связи с устройством семьи из первых рук (без записи в базу; после перезапуска — пусто).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PeerSeen {
    /// Последний входящий подписанный запрос синхронизации от устройства (`/api/peer/sync/pull|push`), unix-секунды.
    /// Устройство за CGNAT само тянет данные: исходящая синхронизация к нему не проходит, а связь есть.
    pub inbound_at: Option<i64>,
    /// Когда адрес устройства подтверждён напрямую: устройство само сообщило его (`listen_url` во входящем запросе)
    /// или исходящая синхронизация по нему получила ответ. Пока подтверждение свежее
    /// ([`direct_address_fresh_secs`]), адрес из чужого списка `peers` его не затирает.
    pub address_at: Option<i64>,
}

/// Отметить входящий подписанный запрос синхронизации от устройства семьи; `with_address` — оно сообщило свой адрес.
pub fn note_inbound(node: &Node, device_id: &str, with_address: bool) {
    let now = crypto::now_unix();
    let mut seen = node.bg_sync.seen.lock().expect("sync seen lock");
    let entry = seen.entry(device_id.to_string()).or_default();
    entry.inbound_at = Some(now);
    if with_address {
        entry.address_at = Some(now);
    }
}

/// Отметить, что адрес устройства подтверждён напрямую (исходящая синхронизация по нему получила ответ).
pub fn note_direct_address(node: &Node, device_id: &str) {
    let now = crypto::now_unix();
    node.bg_sync
        .seen
        .lock()
        .expect("sync seen lock")
        .entry(device_id.to_string())
        .or_default()
        .address_at = Some(now);
}

/// Только для тестов: подставить время входящего запроса.
#[cfg(test)]
pub(crate) fn test_set_inbound_at(node: &Node, device_id: &str, at: i64) {
    node.bg_sync
        .seen
        .lock()
        .unwrap()
        .entry(device_id.to_string())
        .or_default()
        .inbound_at = Some(at);
}

/// Связь из первых рук со всеми устройствами (копия; замок отпускается сразу).
pub fn peers_seen(node: &Node) -> HashMap<String, PeerSeen> {
    node.bg_sync.seen.lock().expect("sync seen lock").clone()
}

/// Сколько секунд напрямую подтверждённый адрес считается свежим: не меньше 15 минут и двух интервалов фоновой
/// синхронизации (как свежесть связи на карте сети).
pub fn direct_address_fresh_secs(node: &Node) -> i64 {
    900.max((sync_interval_secs(node) as i64).saturating_mul(2))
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
        Self::acquire(state).unwrap_or(BgSyncGuard {
            state,
            owned: false,
        })
    }
}

impl Drop for BgSyncGuard<'_> {
    fn drop(&mut self) {
        if self.owned {
            self.state
                .busy
                .store(false, std::sync::atomic::Ordering::Release);
        }
    }
}

/// Интервал фоновой синхронизации в секундах: 0 — выключено; по умолчанию 300, не меньше 30.
pub fn sync_interval_secs(node: &Node) -> u64 {
    match node
        .get_setting(SYNC_INTERVAL_SETTING)
        .ok()
        .flatten()
        .and_then(|v| v.trim().parse::<u64>().ok())
    {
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
    Done {
        peers: usize,
        failed: usize,
        pulled: u64,
        pushed: u64,
    },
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
    let Some(_guard) = BgSyncGuard::acquire(&node.bg_sync) else {
        return BgSyncOutcome::Busy;
    };
    let results = match sync_all(node).await {
        Ok(r) => r,
        Err(e) => {
            crate::applog::temp(
                node,
                "sync",
                "Фоновая синхронизация не запустилась",
                &e.message,
            );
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
                crate::applog::important(
                    node,
                    "info",
                    "sync",
                    "Связь с устройством семьи восстановлена",
                    &short,
                );
            }
        } else {
            failed += 1;
            let err = r.error.clone().unwrap_or_default();
            if streak == BG_SYNC_FAILURES_BEFORE_WARNING {
                crate::applog::important(
                    node,
                    "warn",
                    "sync",
                    "Устройство семьи не отвечает на синхронизацию",
                    &format!("{short}: {err}"),
                );
            } else {
                crate::applog::temp(
                    node,
                    "sync",
                    "Синхронизация с устройством не удалась",
                    &format!("{short}: {err}"),
                );
            }
        }
    }
    if pulled + pushed > 0 {
        crate::applog::temp(
            node,
            "sync",
            "Фоновая синхронизация",
            &format!("получено {pulled}, отправлено {pushed}"),
        );
    }
    BgSyncOutcome::Done {
        peers: results.len(),
        failed,
        pulled,
        pushed,
    }
}

/// Пауза перед отправкой: несколько изменений подряд уходят одним проходом.
const PUSH_DEBOUNCE_MS: u64 = 500;
/// Повторы, если устройство не ответило; дальше доберёт обычный интервал.
const PUSH_RETRY_SECS: [u64; 3] = [3, 15, 45];

/// Отправка по толчку (`Node::sync_nudge`): своё изменение или возврат приложения на экран.
pub async fn push_loop(node: &Node) {
    loop {
        node.sync_nudge.notified().await;
        tokio::time::sleep(std::time::Duration::from_millis(PUSH_DEBOUNCE_MS)).await;
        let mut retries = PUSH_RETRY_SECS.iter();
        loop {
            let again = matches!(
                background_sync_once(node).await,
                BgSyncOutcome::Busy | BgSyncOutcome::Done { failed: 1.., .. }
            );
            let Some(secs) = retries.next().filter(|_| again) else {
                break;
            };
            // Новое изменение прерывает ожидание.
            tokio::select! {
                _ = node.sync_nudge.notified() => {}
                _ = tokio::time::sleep(std::time::Duration::from_secs(*secs)) => {}
            }
        }
    }
}

fn require_adult_sync(node: &Arc<Node>) -> AppResult<()> {
    if crate::location::current_role(node) != "adult" {
        return Err(AppError::forbidden(
            "sync settings can be changed only by an adult",
        ));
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
pub async fn sync_settings_get(
    axum::extract::State(node): axum::extract::State<Arc<Node>>,
) -> AppResult<axum::Json<Value>> {
    require_adult_sync(&node)?;
    Ok(axum::Json(sync_settings_json(&node)))
}

/// POST/PUT /api/sync/settings {"sync_interval_secs": 300} — 0 выключает, значения 1..29 поднимаются до 30.
pub async fn sync_settings_put(
    axum::extract::State(node): axum::extract::State<Arc<Node>>,
    axum::Json(body): axum::Json<Value>,
) -> AppResult<axum::Json<Value>> {
    require_adult_sync(&node)?;
    let secs = body["sync_interval_secs"].as_u64().ok_or_else(|| {
        AppError::bad_request("sync_interval_secs must be a non-negative integer")
    })?;
    let stored = if secs == 0 {
        0
    } else {
        secs.clamp(MIN_SYNC_INTERVAL_SECS, MAX_SYNC_INTERVAL_SECS)
    };
    node.set_setting(SYNC_INTERVAL_SETTING, &stored.to_string())?;
    crate::applog::important(
        &node,
        "info",
        "sync",
        "Изменён интервал фоновой синхронизации",
        &format!("{stored} с"),
    );
    Ok(axum::Json(sync_settings_json(&node)))
}

pub fn _unused_map(_: &HashMap<String, String>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forged_request_does_not_burn_nonce_and_old_network_device_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        create_network(&node, "n").unwrap();
        let key = crypto::generate_signing_key();
        let public = crypto::public_key_b64(&key);
        let add = |id: &str, network: &str| {
            node.db
                .lock()
                .unwrap()
                .execute(
                    "INSERT INTO devices(device_id, network_id, name, public_key, status, joined_at)
                     VALUES(?1, ?2, 'd', ?3, 'active', 'x')",
                    params![id, network, public],
                )
                .unwrap();
        };
        add("here", &node.network_id().unwrap());
        add("old", "previous-network");
        let call = |device: &str, nonce: &str, sign_path: &str| {
            let now = crypto::now_unix();
            let input = crypto::request_signing_input("POST", sign_path, now, nonce, b"{}");
            let mut headers = HeaderMap::new();
            headers.insert(HEADER_DEVICE, device.parse().unwrap());
            headers.insert(HEADER_TIMESTAMP, now.to_string().parse().unwrap());
            headers.insert(HEADER_NONCE, nonce.parse().unwrap());
            headers.insert(
                HEADER_SIGNATURE,
                crypto::sign(&key, input.as_bytes()).parse().unwrap(),
            );
            verify_peer_request(&node, &headers, "POST", "/p", b"{}")
        };
        assert!(call("here", "n1", "/forged").is_err());
        assert!(call("here", "n1", "/p").is_ok());
        assert!(call("here", "n1", "/p").is_err(), "replay");
        assert!(call("here", &"x".repeat(129), "/p").is_err());
        assert!(call("old", "n2", "/p").is_err());
        // Запрос с получателем в подписи принимает только он.
        let me = node.identity().device_id;
        assert!(call("here", "n3.to.someone-else", "/p").is_err());
        assert!(call("here", &format!("n4.to.{me}"), "/p").is_ok());
    }

    #[test]
    fn peer_list_cannot_set_bad_or_foreign_addresses() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        create_network(&node, "n").unwrap();
        let network = node.network_id().unwrap();
        for (id, net) in [("b", network.as_str()), ("z", "other-network")] {
            node.db
                .lock()
                .unwrap()
                .execute(
                    "INSERT INTO devices(device_id, network_id, name, public_key, status, address, joined_at)
                     VALUES(?1, ?2, 'd', 'pk', 'active', 'http://10.0.0.1:1', 'x')",
                    params![id, net],
                )
                .unwrap();
        }
        remember_peers(
            &node,
            &[
                peer("b", "http://127.0.0.1:80/x?y="),
                peer("z", "http://10.0.0.9:1"),
            ],
        );
        assert_eq!(address_of(&node, "b").as_deref(), Some("http://10.0.0.1:1"));
        assert_eq!(address_of(&node, "z").as_deref(), Some("http://10.0.0.1:1"));
    }

    #[test]
    fn unsigned_deletion_stub_is_taken_only_from_author_or_owner() {
        let event = |device: &str, seq: u64, redacted: bool, sig2: Option<&str>| Event {
            event_id: format!("{device}-{seq}"),
            network_id: "n".into(),
            device_id: device.into(),
            seq,
            entity_type: "message".into(),
            op: "create".into(),
            entity_id: "m".into(),
            payload: json!({}),
            created_at: "x".into(),
            deps: BTreeMap::new(),
            signature: String::new(),
            payload_hash: sig2.map(|_| "h".into()),
            sig2: sig2.map(String::from),
            redacted,
        };
        let events = [
            event("b", 1, false, None),
            event("b", 2, true, None),
            event("b", 3, false, None),
            event("c", 1, true, Some("s")),
        ];
        let ids = |peer: &str| {
            split_unsigned_stubs(&events, peer, "owner")
                .0
                .iter()
                .map(|e| e.event_id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("a"), ["b-1", "c-1"]);
        assert_eq!(ids("b"), ["b-1", "b-2", "b-3", "c-1"]);
        assert_eq!(ids("owner"), ["b-1", "b-2", "b-3", "c-1"]);
    }

    #[test]
    fn peer_addresses_cannot_carry_their_own_path_or_query() {
        for ok in [
            "http://192.168.1.5:4061",
            "https://home.example.org/dpp",
            "http://[fd00::5]:4000",
        ] {
            assert!(peer_url_ok(ok), "{ok}");
        }
        for bad in [
            "",
            "192.168.1.5:4061",
            "ftp://host",
            "http://user:pw@host",
            "http://127.0.0.1:80/admin?x=",
            "http://127.0.0.1:80/admin#",
        ] {
            assert!(!peer_url_ok(bad), "{bad}");
        }
    }

    fn open_node(dir: &std::path::Path) -> Arc<Node> {
        Node::open(crate::NodeConfig {
            data_dir: dir.to_path_buf(),
            node_name: "Я".into(),
            local_port: 0,
            peer_port: 4061,
            advertise_url: Some("http://192.168.1.5:4061".into()),
        })
        .unwrap()
    }

    fn address_of(node: &Node, id: &str) -> Option<String> {
        node.db
            .lock()
            .unwrap()
            .query_row(
                "SELECT address FROM devices WHERE device_id=?1",
                [id],
                |r| r.get(0),
            )
            .unwrap()
    }

    fn peer(id: &str, address: &str) -> PeerInfo {
        PeerInfo {
            device_id: id.into(),
            name: id.into(),
            public_key: "pk".into(),
            address: address.into(),
        }
    }

    /// Чужой список `peers` не затирает свою строку и адрес, недавно подтверждённый напрямую; остальные адреса
    /// обновляются; устаревшее подтверждение больше не защищает.
    #[test]
    fn remember_peers_keeps_rows_known_first_hand() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        create_network(&node, "Семья").unwrap();
        let net = node.network_id().unwrap();
        let me = node.identity().device_id;
        for (id, addr) in [
            ("dev-direct", "http://192.168.1.20:4061"),
            ("dev-other", "http://192.168.1.30:4061"),
        ] {
            node.db
                .lock()
                .unwrap()
                .execute(
                    "INSERT INTO devices(device_id, network_id, name, public_key, status, address, joined_at)
                     VALUES(?1, ?2, ?1, 'pk', 'active', ?3, '2026-12-01T00:00:00Z')",
                    rusqlite::params![id, net, addr],
                )
                .unwrap();
        }
        // dev-direct сам сообщил свой адрес (входящая синхронизация с listen_url).
        note_inbound(&node, "dev-direct", true);
        remember_peers(
            &node,
            &[
                peer(&me, "http://10.0.0.1:4061"),
                peer("dev-direct", "http://10.0.0.2:4061"),
                peer("dev-other", "http://10.0.0.3:4061"),
                peer("dev-empty", ""),
            ],
        );
        assert_eq!(
            address_of(&node, &me).as_deref(),
            Some("http://192.168.1.5:4061"),
            "своя строка — только свой адрес"
        );
        assert_eq!(
            address_of(&node, "dev-direct").as_deref(),
            Some("http://192.168.1.20:4061"),
            "подтверждён напрямую"
        );
        assert_eq!(
            address_of(&node, "dev-other").as_deref(),
            Some("http://10.0.0.3:4061"),
            "из чужого списка — можно"
        );

        // Исходящая синхронизация получила ответ — тоже прямое подтверждение.
        note_direct_address(&node, "dev-other");
        remember_peers(&node, &[peer("dev-other", "http://10.0.0.99:4061")]);
        assert_eq!(
            address_of(&node, "dev-other").as_deref(),
            Some("http://10.0.0.3:4061")
        );

        // Подтверждение устарело — чужой список снова может обновить адрес.
        let old = crypto::now_unix() - direct_address_fresh_secs(&node) - 5;
        node.bg_sync
            .seen
            .lock()
            .unwrap()
            .get_mut("dev-direct")
            .unwrap()
            .address_at = Some(old);
        remember_peers(&node, &[peer("dev-direct", "http://10.0.0.2:4061")]);
        assert_eq!(
            address_of(&node, "dev-direct").as_deref(),
            Some("http://10.0.0.2:4061")
        );

        let seen = peers_seen(&node);
        assert!(seen["dev-direct"].inbound_at.is_some());
        assert_eq!(
            seen["dev-other"].inbound_at, None,
            "исходящая синхронизация — не входящий запрос"
        );
        assert!(direct_address_fresh_secs(&node) >= 900);
    }
}
