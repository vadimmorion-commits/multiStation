//! Контакты между разными семьями: гость → испытательный срок → друг или сосед.
//! Ключ семейной сети контакту не передаётся: общение идёт отдельным каналом
//! (подписанные запросы между узлами), права на папки выдаются через grants.
//! Принимать, переводить и блокировать контакты может только взрослое устройство.

use crate::crypto;
use crate::db::Node;
use crate::error::{AppError, AppResult};
use crate::sync::{HEADER_NONCE, HEADER_SIGNATURE, HEADER_TIMESTAMP};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::sync::Arc;

pub const TRIAL_DAYS_SETTING: &str = "contacts_trial_days";
const SECRET_SETTING: &str = "contacts_secret";
const DEFAULT_TRIAL_DAYS: i64 = 14;
const MAX_PENDING_GUESTS: i64 = 20;
const MAX_INTRO: usize = 500;
const MAX_MESSAGE: usize = 4000;

fn require_adult(node: &Arc<Node>) -> AppResult<()> {
    if crate::location::current_role(node) != "adult" {
        return Err(AppError::forbidden("contacts can be managed only by an adult"));
    }
    Ok(())
}

fn now() -> i64 {
    crypto::now_unix()
}

pub fn trial_days(node: &Node) -> i64 {
    node.get_setting(TRIAL_DAYS_SETTING)
        .ok()
        .flatten()
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| (1..=90).contains(v))
        .unwrap_or(DEFAULT_TRIAL_DAYS)
}

fn secret(node: &Node) -> AppResult<String> {
    if let Some(s) = node.get_setting(SECRET_SETTING)? {
        return Ok(s);
    }
    let s = crypto::b64_encode(&crypto::random_bytes(18));
    node.set_setting(SECRET_SETTING, &s)?;
    Ok(s)
}

/// Код для гостя: адрес узла, ключ узла и секрет. Раздаёт взрослый.
fn build_code(node: &Node) -> AppResult<String> {
    let id = node.identity();
    let body = json!({ "v": 1, "url": node.advertise_url, "device_id": id.device_id, "public_key": id.public_key, "secret": secret(node)? });
    Ok(format!("dppc1.{}", crypto::b64_encode(body.to_string().as_bytes())))
}

fn parse_code(code: &str) -> AppResult<Value> {
    let raw = code.trim().strip_prefix("dppc1.").ok_or_else(|| AppError::bad_request("invalid contact code"))?;
    let bytes = crypto::b64_decode(raw).map_err(|_| AppError::bad_request("invalid contact code"))?;
    let v: Value = serde_json::from_slice(&bytes).map_err(|_| AppError::bad_request("invalid contact code"))?;
    for k in ["url", "device_id", "public_key", "secret"] {
        if v[k].as_str().unwrap_or("").is_empty() {
            return Err(AppError::bad_request("invalid contact code"));
        }
    }
    Ok(v)
}

/// Проверяет подпись входящего запроса ключом `public_key`.
fn verify_request(node: &Node, headers: &HeaderMap, path: &str, body: &[u8], public_key: &str) -> AppResult<()> {
    let h = |n: &str| headers.get(n).and_then(|v| v.to_str().ok()).map(str::to_string);
    let timestamp = h(HEADER_TIMESTAMP).ok_or_else(|| AppError::unauthorized("missing timestamp"))?.parse::<i64>().map_err(|_| AppError::unauthorized("bad timestamp"))?;
    let nonce = h(HEADER_NONCE).ok_or_else(|| AppError::unauthorized("missing nonce"))?;
    let signature = h(HEADER_SIGNATURE).ok_or_else(|| AppError::unauthorized("missing signature"))?;
    let t = now();
    if (t - timestamp).abs() > 300 {
        return Err(AppError::unauthorized("timestamp outside the allowed window"));
    }
    let input = crypto::request_signing_input("POST", path, timestamp, &nonce, body);
    if !crypto::verify(public_key, input.as_bytes(), &signature) {
        return Err(AppError::unauthorized("invalid signature"));
    }
    crate::sync::consume_nonce(node, &nonce, t)?;
    Ok(())
}

struct Contact {
    id: String,
    name: String,
    public_key: String,
    address: String,
    direction: String,
    status: String,
    trial_until: Option<i64>,
}

fn load(node: &Node, id: &str) -> AppResult<Option<Contact>> {
    let conn = node.db.lock().expect("db lock");
    Ok(conn
        .query_row(
            "SELECT contact_id, name, public_key, address, direction, status, trial_until FROM contacts WHERE contact_id=?1",
            params![id],
            |r| Ok(Contact { id: r.get(0)?, name: r.get(1)?, public_key: r.get(2)?, address: r.get(3)?, direction: r.get(4)?, status: r.get(5)?, trial_until: r.get(6)? }),
        )
        .optional()?)
}

/// Эффективный статус: испытательный срок мог истечь.
fn effective(c: &Contact) -> String {
    match (c.status.as_str(), c.trial_until) {
        ("trial", Some(t)) if t < now() => "trial_expired".to_string(),
        (s, _) => s.to_string(),
    }
}

fn can_message(c: &Contact) -> bool {
    matches!(effective(c).as_str(), "trial" | "friend" | "neighbor")
}

fn contact_json(c: &Contact) -> Value {
    json!({
        "contact_id": c.id, "name": c.name, "address": c.address, "direction": c.direction,
        "status": effective(c), "trial_until": c.trial_until, "can_message": can_message(c),
    })
}

// ---------- Локальный API (только взрослый) ----------

pub async fn code_get(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    Ok(Json(json!({ "code": build_code(&node)? })))
}

pub async fn code_rotate(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    node.set_setting(SECRET_SETTING, &crypto::b64_encode(&crypto::random_bytes(18)))?;
    crate::applog::important(&node, "info", "contacts", "Код для гостей заменён", "");
    Ok(Json(json!({ "code": build_code(&node)? })))
}

pub async fn settings_get(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(json!({ "trial_days": trial_days(&node) }))
}

pub async fn settings_put(State(node): State<Arc<Node>>, Json(body): Json<Value>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let d = body["trial_days"].as_i64().filter(|d| (1..=90).contains(d)).ok_or_else(|| AppError::bad_request("trial_days must be 1..90"))?;
    node.set_setting(TRIAL_DAYS_SETTING, &d.to_string())?;
    Ok(Json(json!({ "trial_days": d })))
}

/// Гость отправляет запрос по коду, который ему дал взрослый.
pub async fn request_send(State(node): State<Arc<Node>>, Json(body): Json<Value>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let code = parse_code(body["code"].as_str().unwrap_or(""))?;
    let intro: String = body["intro"].as_str().unwrap_or("").trim().chars().take(MAX_INTRO).collect();
    if intro.is_empty() {
        return Err(AppError::bad_request("write who you are and why you want to connect"));
    }
    let host_id = code["device_id"].as_str().unwrap_or_default().to_string();
    let url = code["url"].as_str().unwrap_or_default().trim_end_matches('/').to_string();
    if host_id == node.identity().device_id {
        return Err(AppError::bad_request("this is your own contact code"));
    }
    let me = node.identity();
    let payload = json!({
        "device_id": me.device_id, "name": me.name, "public_key": me.public_key,
        "address": node.advertise_url, "secret": code["secret"], "intro": intro,
    });
    let resp = crate::sync::signed_post_json(&node, &format!("{url}/api/peer/contact/request"), payload).await?;
    let status = resp.status();
    let reply: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        let msg = reply["error"].as_str().unwrap_or("contact request failed").to_string();
        return Err(AppError::new(axum::http::StatusCode::from_u16(status.as_u16()).unwrap_or(axum::http::StatusCode::BAD_GATEWAY), msg));
    }
    let host_name = reply["name"].as_str().unwrap_or("contact").to_string();
    {
        let conn = node.db.lock().expect("db lock");
        conn.execute(
            "INSERT INTO contacts(contact_id, name, public_key, address, direction, status, intro, requested_at, updated_at)
             VALUES(?1, ?2, ?3, ?4, 'outgoing', 'requested', ?5, ?6, ?6)
             ON CONFLICT(contact_id) DO UPDATE SET status='requested', intro=excluded.intro, address=excluded.address, updated_at=excluded.updated_at",
            params![host_id, host_name, code["public_key"].as_str().unwrap_or_default(), url, intro, now()],
        )?;
    }
    crate::applog::important(&node, "info", "contacts", "Отправлен запрос на контакт", &host_name);
    Ok(Json(json!({ "requested": true, "contact_id": host_id })))
}

pub async fn list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let days = trial_days(&node);
    let conn = node.db.lock().expect("db lock");
    let mut stmt = conn.prepare(
        "SELECT contact_id, name, public_key, address, direction, status, trial_until, intro, requested_at FROM contacts ORDER BY updated_at DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        let c = Contact { id: r.get(0)?, name: r.get(1)?, public_key: r.get(2)?, address: r.get(3)?, direction: r.get(4)?, status: r.get(5)?, trial_until: r.get(6)? };
        let mut v = contact_json(&c);
        v["intro"] = json!(r.get::<_, String>(7)?);
        v["requested_at"] = json!(r.get::<_, i64>(8)?);
        Ok(v)
    })?;
    let items: Vec<Value> = rows.collect::<Result<_, _>>()?;
    Ok(Json(json!({ "contacts": items, "trial_days": days })))
}

fn incoming(node: &Node, id: &str) -> AppResult<Contact> {
    let c = load(node, id)?.ok_or_else(|| AppError::not_found("contact not found"))?;
    if c.direction != "incoming" {
        return Err(AppError::bad_request("this contact is outgoing: the other side decides"));
    }
    Ok(c)
}

fn set_status(node: &Node, id: &str, status: &str, trial_until: Option<i64>) -> AppResult<()> {
    let conn = node.db.lock().expect("db lock");
    conn.execute(
        "UPDATE contacts SET status=?1, trial_until=?2, accepted_at=CASE WHEN ?1 IN ('trial','friend','neighbor') AND accepted_at IS NULL THEN ?3 ELSE accepted_at END, updated_at=?3 WHERE contact_id=?4",
        params![status, trial_until, now(), id],
    )?;
    Ok(())
}

/// Сообщаем гостю о решении; если он недоступен, он узнает сам через «обновить».
async fn notify_decision(node: &Arc<Node>, c: &Contact, status: &str, trial_until: Option<i64>) {
    let url = format!("{}/api/peer/contact/decision", c.address.trim_end_matches('/'));
    let _ = crate::sync::signed_post_json(node, &url, json!({ "device_id": node.identity().device_id, "status": status, "trial_until": trial_until })).await;
}

pub async fn accept(State(node): State<Arc<Node>>, Path(id): Path<String>, body: Option<Json<Value>>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let c = incoming(&node, &id)?;
    if c.status != "guest" {
        return Err(AppError::conflict("only a guest request can be accepted"));
    }
    let days = body.as_ref().and_then(|b| b["trial_days"].as_i64()).filter(|d| (1..=90).contains(d)).unwrap_or_else(|| trial_days(&node));
    let until = now() + days * 86400;
    set_status(&node, &id, "trial", Some(until))?;
    crate::applog::important(&node, "info", "contacts", "Гость принят, испытательный срок", &format!("{} · {days} дн.", c.name));
    notify_decision(&node, &c, "trial", Some(until)).await;
    Ok(Json(json!({ "status": "trial", "trial_until": until })))
}

/// Перевод в друзья или соседи. Доступен в любой момент, в том числе раньше срока.
pub async fn promote(State(node): State<Arc<Node>>, Path(id): Path<String>, Json(body): Json<Value>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let relation = body["relation"].as_str().unwrap_or("");
    if !matches!(relation, "friend" | "neighbor") {
        return Err(AppError::bad_request("relation must be friend or neighbor"));
    }
    let c = incoming(&node, &id)?;
    if !matches!(c.status.as_str(), "trial" | "friend" | "neighbor") {
        return Err(AppError::conflict("accept the guest first"));
    }
    set_status(&node, &id, relation, None)?;
    crate::applog::important(&node, "info", "contacts", &format!("Контакт переведён: {relation}"), &c.name);
    notify_decision(&node, &c, relation, None).await;
    Ok(Json(json!({ "status": relation })))
}

pub async fn reject(State(node): State<Arc<Node>>, Path(id): Path<String>, body: Option<Json<Value>>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let c = incoming(&node, &id)?;
    let block = body.as_ref().map(|b| b["block"] == true).unwrap_or(false);
    let status = if block { "blocked" } else { "rejected" };
    set_status(&node, &id, status, None)?;
    crate::applog::important(&node, "warn", "contacts", if block { "Контакт заблокирован" } else { "Запрос отклонён" }, &c.name);
    notify_decision(&node, &c, status, None).await;
    Ok(Json(json!({ "status": status })))
}

/// Гость спрашивает у узла, что решено по его запросу.
pub async fn refresh(State(node): State<Arc<Node>>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let c = load(&node, &id)?.ok_or_else(|| AppError::not_found("contact not found"))?;
    if c.direction != "outgoing" {
        return Err(AppError::bad_request("only outgoing requests are refreshed"));
    }
    let url = format!("{}/api/peer/contact/status", c.address.trim_end_matches('/'));
    let resp = crate::sync::signed_post_json(&node, &url, json!({ "device_id": node.identity().device_id })).await?;
    let reply: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if let Some(status) = reply["status"].as_str() {
        apply_decision(&node, &c, status, reply["trial_until"].as_i64());
    }
    Ok(Json(contact_json(&load(&node, &id)?.unwrap_or(c))))
}

fn apply_decision(node: &Node, c: &Contact, status: &str, trial_until: Option<i64>) {
    let mapped = match status {
        "guest" => "requested",
        "trial" | "friend" | "neighbor" | "rejected" | "blocked" => status,
        _ => return,
    };
    let _ = set_status(node, &c.id, mapped, trial_until);
    crate::applog::important(node, "info", "contacts", &format!("Решение по запросу: {mapped}"), &c.name);
}

// ---------- Сообщения ----------

pub async fn messages_list(State(node): State<Arc<Node>>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    load(&node, &id)?.ok_or_else(|| AppError::not_found("contact not found"))?;
    let conn = node.db.lock().expect("db lock");
    let mut stmt = conn.prepare("SELECT id, direction, body, ts, delivered FROM contact_messages WHERE contact_id=?1 ORDER BY id DESC LIMIT 200")?;
    let rows = stmt.query_map(params![id], |r| {
        Ok(json!({ "id": r.get::<_, i64>(0)?, "direction": r.get::<_, String>(1)?, "body": r.get::<_, String>(2)?, "ts": r.get::<_, i64>(3)?, "delivered": r.get::<_, i64>(4)? == 1 }))
    })?;
    let mut items: Vec<Value> = rows.collect::<Result<_, _>>()?;
    items.reverse();
    Ok(Json(json!({ "messages": items })))
}

pub async fn message_send(State(node): State<Arc<Node>>, Path(id): Path<String>, Json(body): Json<Value>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let c = load(&node, &id)?.ok_or_else(|| AppError::not_found("contact not found"))?;
    if !can_message(&c) {
        return Err(AppError::forbidden("messages are allowed only during the trial or for friends and neighbors"));
    }
    let text: String = body["body"].as_str().unwrap_or("").trim().chars().take(MAX_MESSAGE).collect();
    if text.is_empty() {
        return Err(AppError::bad_request("message is empty"));
    }
    let url = format!("{}/api/peer/contact/message", c.address.trim_end_matches('/'));
    let sent = crate::sync::signed_post_json(&node, &url, json!({ "device_id": node.identity().device_id, "body": text })).await;
    let delivered = matches!(&sent, Ok(r) if r.status().is_success());
    let conn = node.db.lock().expect("db lock");
    conn.execute("INSERT INTO contact_messages(contact_id, direction, body, ts, delivered) VALUES(?1,'out',?2,?3,?4)", params![id, text, now(), delivered as i64])?;
    Ok(Json(json!({ "delivered": delivered })))
}

// ---------- Peer API (подписанные запросы другого узла) ----------

fn field(body: &Value, k: &str) -> AppResult<String> {
    body[k].as_str().filter(|s| !s.is_empty()).map(str::to_string).ok_or_else(|| AppError::bad_request(format!("missing {k}")))
}

pub async fn peer_request(State(node): State<Arc<Node>>, headers: HeaderMap, body: Bytes) -> AppResult<Json<Value>> {
    let v: Value = serde_json::from_slice(&body)?;
    let (id, name, pk, address) = (field(&v, "device_id")?, field(&v, "name")?, field(&v, "public_key")?, field(&v, "address")?);
    verify_request(&node, &headers, "/api/peer/contact/request", &body, &pk)?;
    if v["secret"].as_str() != Some(secret(&node)?.as_str()) {
        return Err(AppError::forbidden("invalid contact code"));
    }
    let intro: String = v["intro"].as_str().unwrap_or("").trim().chars().take(MAX_INTRO).collect();
    let name: String = name.chars().take(80).collect();
    {
        let conn = node.db.lock().expect("db lock");
        let existing: Option<(String, String)> = conn
            .query_row("SELECT status, public_key FROM contacts WHERE contact_id=?1", params![id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        match existing {
            Some((_, key)) if key != pk => return Err(AppError::forbidden("contact key mismatch")),
            Some((s, _)) if s == "blocked" => return Err(AppError::forbidden("source is blocked")),
            Some((s, _)) if matches!(s.as_str(), "trial" | "friend" | "neighbor") => return Err(AppError::conflict("already a contact")),
            _ => {}
        }
        let pending: i64 = conn.query_row("SELECT COUNT(*) FROM contacts WHERE status='guest'", [], |r| r.get(0))?;
        if pending >= MAX_PENDING_GUESTS && existing.is_none() {
            return Err(AppError::new(axum::http::StatusCode::TOO_MANY_REQUESTS, "too many pending requests"));
        }
        conn.execute(
            "INSERT INTO contacts(contact_id, name, public_key, address, direction, status, intro, requested_at, updated_at)
             VALUES(?1, ?2, ?3, ?4, 'incoming', 'guest', ?5, ?6, ?6)
             ON CONFLICT(contact_id) DO UPDATE SET name=excluded.name, address=excluded.address, status='guest', intro=excluded.intro, updated_at=excluded.updated_at",
            params![id, name, pk, address, intro, now()],
        )?;
    }
    crate::applog::important(&node, "info", "contacts", "Запрос на контакт", &name);
    let _ = crate::notifications::emit(&node, "security", "Запрос на контакт", &format!("{name}: {intro}"), Some(&id));
    Ok(Json(json!({ "status": "guest", "name": node.identity().name })))
}

fn known_contact(node: &Node, headers: &HeaderMap, path: &str, body: &Bytes) -> AppResult<(Contact, Value)> {
    let v: Value = serde_json::from_slice(body)?;
    let id = field(&v, "device_id")?;
    let c = load(node, &id)?.ok_or_else(|| AppError::forbidden("unknown contact"))?;
    verify_request(node, headers, path, body, &c.public_key)?;
    Ok((c, v))
}

pub async fn peer_status(State(node): State<Arc<Node>>, headers: HeaderMap, body: Bytes) -> AppResult<Json<Value>> {
    let (c, _) = known_contact(&node, &headers, "/api/peer/contact/status", &body)?;
    if c.direction != "incoming" {
        return Err(AppError::forbidden("unknown contact"));
    }
    Ok(Json(json!({ "status": effective_for_peer(&c), "trial_until": c.trial_until })))
}

fn effective_for_peer(c: &Contact) -> String {
    match effective(c).as_str() {
        "trial_expired" => "trial".to_string(),
        s => s.to_string(),
    }
}

pub async fn peer_decision(State(node): State<Arc<Node>>, headers: HeaderMap, body: Bytes) -> AppResult<Json<Value>> {
    let (c, v) = known_contact(&node, &headers, "/api/peer/contact/decision", &body)?;
    if c.direction != "outgoing" {
        return Err(AppError::forbidden("unknown contact"));
    }
    apply_decision(&node, &c, v["status"].as_str().unwrap_or(""), v["trial_until"].as_i64());
    Ok(Json(json!({ "ok": true })))
}

pub async fn peer_message(State(node): State<Arc<Node>>, headers: HeaderMap, body: Bytes) -> AppResult<Json<Value>> {
    let (c, v) = known_contact(&node, &headers, "/api/peer/contact/message", &body)?;
    if !can_message(&c) {
        return Err(AppError::forbidden("messages are not allowed for this contact"));
    }
    let text: String = v["body"].as_str().unwrap_or("").trim().chars().take(MAX_MESSAGE).collect();
    if text.is_empty() {
        return Err(AppError::bad_request("message is empty"));
    }
    {
        let conn = node.db.lock().expect("db lock");
        conn.execute("INSERT INTO contact_messages(contact_id, direction, body, ts, delivered) VALUES(?1,'in',?2,?3,1)", params![c.id, text, now()])?;
    }
    let _ = crate::notifications::emit(&node, "messages", &c.name, &text, Some(&c.id));
    Ok(Json(json!({ "ok": true })))
}
