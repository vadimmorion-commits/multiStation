//! Контакты между разными семьями: гость → испытательный срок → друг или сосед.
//!
//! Контакт общается с семьёй целиком, а не с одним устройством. У семьи есть общий
//! «ключ контактов» (Ed25519): им подписываются все запросы к другим семьям. Ключ,
//! список контактов, сообщения и открытые файлы лежат в журнале событий сети
//! (запечатаны сетевым ключом), поэтому любое устройство семьи может ответить
//! контакту, а список у всех устройств одинаковый.
//!
//! Когда владелец отключает устройство семьи, ключ контактов заменяется: новый ключ
//! получают только оставшиеся устройства, а контакты уведомляются подписью старого
//! ключа (см. `rotate_after_revoke`). Ключ семейной сети контакту не передаётся.
//! Принимать, переводить и блокировать контакты может только взрослое устройство.

use crate::crypto;
use crate::db::Node;
use crate::error::{AppError, AppResult};
use crate::events::Event;
use crate::sync::{HEADER_DEVICE, HEADER_NONCE, HEADER_SIGNATURE, HEADER_TIMESTAMP};
use axum::body::Bytes;
use axum::extract::{Extension, Path, State};
use axum::http::HeaderMap;
use axum::Json;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::sync::Arc;

pub const TRIAL_DAYS_SETTING: &str = "contacts_trial_days";
const DEFAULT_TRIAL_DAYS: i64 = 14;
const MAX_PENDING_GUESTS: i64 = 20;
const MAX_INTRO: usize = 500;
const MAX_MESSAGE: usize = 4000;
const MAX_SHARED_DOWNLOAD: u64 = 256 * 1024 * 1024;
/// Через Tor — только небольшие файлы.
const MAX_TOR_DOWNLOAD: u64 = 10 * 1024 * 1024;
const REQUEST_TIMEOUT_SECS: u64 = 8;

fn now() -> i64 {
    crypto::now_unix()
}

/// Текст уведомления о контакте на детском устройстве: без имени и текста постороннего.
const CHILD_CONTACT_NOTICE: &str = "Открыть его может взрослый";

fn require_adult(node: &Arc<Node>) -> AppResult<()> {
    if crate::location::current_role(node) != "adult" {
        return Err(AppError::forbidden(
            "contacts can be managed only by an adult",
        ));
    }
    Ok(())
}

pub fn trial_days(node: &Node) -> i64 {
    node.get_setting(TRIAL_DAYS_SETTING)
        .ok()
        .flatten()
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| (1..=90).contains(v))
        .unwrap_or(DEFAULT_TRIAL_DAYS)
}

/// Короткий стабильный идентификатор контакта: отпечаток его первого ключа.
fn fingerprint(public_key: &str) -> String {
    crypto::sha256_hex(public_key.as_bytes())[..32].to_string()
}

// ---------- Проекции событий (применяются на всех устройствах семьи) ----------

/// Заглушка вместо тела скрытого или очищенного сообщения контакта (в журнале событий).
fn contact_stub(message_id: &str, contact_id: &str) -> Value {
    json!({ "redacted": "hidden", "message_id": message_id, "contact_id": contact_id })
}

/// Применяет событие контактов к локальным таблицам. Вызывается из `events.rs`.
pub fn project(conn: &Connection, event: &Event) -> AppResult<()> {
    if event.entity_type == "contact_route" {
        return crate::contact_route::project(conn, event);
    }
    let p = &event.payload;
    let s = |k: &str| p[k].as_str().unwrap_or_default().to_string();
    let i = |k: &str| p[k].as_i64().unwrap_or(0);
    match (event.entity_type.as_str(), event.op.as_str()) {
        ("contact_key", "set") => {
            conn.execute(
                "INSERT INTO family_contact_keys(public_key, private_key, secret, created_at, updated_at, retired)
                 VALUES(?1, ?2, ?3, ?4, ?5, 0)
                 ON CONFLICT(public_key) DO UPDATE SET secret=excluded.secret, updated_at=excluded.updated_at
                 WHERE excluded.updated_at >= family_contact_keys.updated_at",
                params![s("public_key"), s("private_key"), s("secret"), i("created_at"), i("updated_at")],
            )?;
            if let Some(old) = p["retires"].as_str().filter(|v| !v.is_empty()) {
                conn.execute(
                    "UPDATE family_contact_keys SET retired=1 WHERE public_key=?1",
                    params![old],
                )?;
            }
        }
        ("contact_key", "purge") => {
            conn.execute(
                "UPDATE family_contact_keys SET private_key='' WHERE public_key=?1 AND retired=1",
                params![s("public_key")],
            )?;
        }
        ("contact", "upsert") => {
            conn.execute(
                "INSERT INTO family_contacts(contact_id, name, their_key, addresses, direction, status, intro, trial_until,
                                             requested_at, accepted_at, updated_at, rotation_pending, rotation_from)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
                 ON CONFLICT(contact_id) DO UPDATE SET
                   name=excluded.name, their_key=excluded.their_key, addresses=excluded.addresses,
                   direction=excluded.direction, status=excluded.status, intro=excluded.intro,
                   trial_until=excluded.trial_until, accepted_at=excluded.accepted_at,
                   updated_at=excluded.updated_at, rotation_pending=excluded.rotation_pending,
                   rotation_from=excluded.rotation_from
                 WHERE excluded.updated_at >= family_contacts.updated_at",
                params![
                    s("contact_id"),
                    s("name"),
                    s("their_key"),
                    p["addresses"].to_string(),
                    s("direction"),
                    s("status"),
                    s("intro"),
                    p["trial_until"].as_i64(),
                    i("requested_at"),
                    p["accepted_at"].as_i64(),
                    i("updated_at"),
                    i("rotation_pending"),
                    s("rotation_from"),
                ],
            )?;
        }
        ("contact_message", "add") => {
            // Удалённое «у меня» (у всей семьи) не возвращается, даже если событие пришло позже удаления;
            // текст такого события не остаётся и в журнале.
            if crate::db::tombstone_of(conn, "contact_message", &s("message_id"))?.is_some() {
                crate::events::redact_event_id(
                    conn,
                    &event.event_id,
                    &contact_stub(&s("message_id"), &s("contact_id")),
                )?;
                return Ok(());
            }
            let cleared: Option<i64> = conn
                .query_row(
                    "SELECT upto FROM family_contact_cleared WHERE contact_id=?1",
                    params![s("contact_id")],
                    |r| r.get(0),
                )
                .optional()?;
            if cleared.map(|upto| i("ts") <= upto).unwrap_or(false) {
                crate::events::redact_event_id(
                    conn,
                    &event.event_id,
                    &contact_stub(&s("message_id"), &s("contact_id")),
                )?;
                return Ok(());
            }
            // События прежних версий без `status`: доставленное остаётся доставленным, недоставленное считается неудачным.
            let status = p["status"].as_str().map(str::to_string).unwrap_or_else(|| {
                if i("delivered") == 1 {
                    "delivered".to_string()
                } else {
                    "failed".to_string()
                }
            });
            conn.execute(
                "INSERT OR IGNORE INTO family_contact_messages(message_id, contact_id, direction, body, ts, delivered,
                                                              status, attempts, next_retry_at, last_error, deadline_at, origin_device, status_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![
                    s("message_id"), s("contact_id"), s("direction"), s("body"), i("ts"), i("delivered"),
                    status, i("attempts"), i("next_retry_at"), s("last_error"), i("deadline_at"), s("origin"), i("status_at"),
                ],
            )?;
        }
        ("contact_message", "state") => {
            // Итог доставки (доставлено, не удалось, ручной повтор) доходит до остальных устройств семьи;
            // счётчик попыток и время ближайшего повтора внутри очереди каждое устройство ведёт у себя.
            conn.execute(
                "UPDATE family_contact_messages SET status=?2, delivered=?3, attempts=?4, last_error=?5, next_retry_at=?6,
                        deadline_at=?7, origin_device=?8, status_at=?9
                 WHERE message_id=?1 AND status_at<=?9",
                params![
                    s("message_id"), s("status"), (s("status") == "delivered") as i64, i("attempts"), s("last_error"),
                    i("next_retry_at"), i("deadline_at"), s("origin"), i("status_at"),
                ],
            )?;
        }
        // «Удалить у меня»: убирается на всех устройствах своей семьи; у собеседника остаётся.
        ("contact_message", "hide") => {
            crate::db::upsert_tombstone(
                conn,
                "contact_message",
                &s("message_id"),
                event,
                &event.created_at,
            )?;
            conn.execute(
                "DELETE FROM family_contact_messages WHERE message_id=?1",
                params![s("message_id")],
            )?;
            let stub = contact_stub(&s("message_id"), &s("contact_id"));
            crate::events::redact_events(
                conn,
                "contact_message",
                &["add"],
                &s("message_id"),
                None,
                &stub,
                false,
            )?;
        }
        ("contact_message", "clear") => {
            // Тела очищенных сообщений вычищаются из журнала (события add с entity_id = message_id).
            let ids: Vec<String> = {
                let mut stmt = conn.prepare(
                    "SELECT message_id FROM family_contact_messages WHERE contact_id=?1 AND ts<=?2",
                )?;
                let mapped = stmt.query_map(params![s("contact_id"), i("upto")], |r| {
                    r.get::<_, String>(0)
                })?;
                mapped.collect::<Result<_, _>>()?
            };
            for mid in ids {
                crate::events::redact_events(
                    conn,
                    "contact_message",
                    &["add"],
                    &mid,
                    None,
                    &contact_stub(&mid, &s("contact_id")),
                    false,
                )?;
            }
            conn.execute(
                "INSERT INTO family_contact_cleared(contact_id, upto) VALUES(?1, ?2)
                 ON CONFLICT(contact_id) DO UPDATE SET upto=MAX(upto, excluded.upto)",
                params![s("contact_id"), i("upto")],
            )?;
            conn.execute(
                "DELETE FROM family_contact_messages WHERE contact_id=?1 AND ts<=?2",
                params![s("contact_id"), i("upto")],
            )?;
        }
        ("contact_share", "set") => {
            conn.execute(
                "INSERT INTO family_contact_shares(contact_id, file_id, enabled, updated_at, created_at)
                 VALUES(?1, ?2, ?3, ?4, ?4)
                 ON CONFLICT(contact_id, file_id) DO UPDATE SET enabled=excluded.enabled, updated_at=excluded.updated_at
                 WHERE excluded.updated_at >= family_contact_shares.updated_at",
                params![s("contact_id"), s("file_id"), i("enabled"), i("updated_at")],
            )?;
        }
        _ => {}
    }
    Ok(())
}

fn emit(node: &Node, entity: &str, op: &str, id: &str, payload: Value) -> AppResult<()> {
    crate::events::create_local_event(node, entity, op, id, payload)?;
    Ok(())
}

// ---------- Ключ контактов семьи ----------

#[derive(Clone)]
struct FamKey {
    public_key: String,
    private_key: String,
    secret: String,
}

fn row_key(r: &rusqlite::Row) -> rusqlite::Result<FamKey> {
    Ok(FamKey {
        public_key: r.get(0)?,
        private_key: r.get(1)?,
        secret: r.get(2)?,
    })
}

fn active_key(node: &Node) -> Option<FamKey> {
    let conn = node.db.lock().expect("db lock");
    conn.query_row(
        "SELECT public_key, private_key, secret FROM family_contact_keys WHERE retired=0
         ORDER BY created_at DESC, public_key DESC LIMIT 1",
        [],
        row_key,
    )
    .optional()
    .ok()
    .flatten()
}

fn key_by_public(node: &Node, public_key: &str) -> Option<FamKey> {
    let conn = node.db.lock().expect("db lock");
    conn.query_row(
        "SELECT public_key, private_key, secret FROM family_contact_keys WHERE public_key=?1 AND private_key<>''",
        params![public_key],
        row_key,
    )
    .optional()
    .ok()
    .flatten()
}

fn new_key_event(node: &Node, retires: Option<&str>) -> AppResult<FamKey> {
    let sk = crypto::generate_signing_key();
    let key = FamKey {
        public_key: crypto::public_key_b64(&sk),
        private_key: crypto::b64_encode(&sk.to_bytes()),
        secret: crypto::b64_encode(&crypto::random_bytes(18)),
    };
    let t = now();
    emit(
        node,
        "contact_key",
        "set",
        &key.public_key,
        json!({
            "public_key": key.public_key, "private_key": key.private_key, "secret": key.secret,
            "created_at": t, "updated_at": t, "retires": retires.unwrap_or(""),
        }),
    )?;
    Ok(key)
}

/// Ключ контактов семьи; при первом обращении создаётся и попадает всем устройствам сети.
fn ensure_key(node: &Arc<Node>) -> AppResult<FamKey> {
    if node.network_id().is_none() {
        return Err(AppError::conflict(
            "create or join a family network before using contacts",
        ));
    }
    if let Some(k) = active_key(node) {
        return Ok(k);
    }
    new_key_event(node, None)?;
    active_key(node).ok_or_else(|| AppError::internal("contact key was not created"))
}

fn signing_key_of(key: &FamKey) -> AppResult<ed25519_dalek::SigningKey> {
    let seed = crypto::b64_decode(&key.private_key)?;
    let seed: [u8; 32] = seed
        .as_slice()
        .try_into()
        .map_err(|_| AppError::internal("bad contact key"))?;
    Ok(ed25519_dalek::SigningKey::from_bytes(&seed))
}

/// Адреса всех активных устройств семьи: любое из них может ответить контакту. Сюда же — Yggdrasil и onion, если
/// пользователь включил их для всех контактов.
fn family_addresses(node: &Node) -> Vec<String> {
    let mut out = vec![node.advertise_url().trim_end_matches('/').to_string()];
    for a in crate::reach::extra_addresses(node)
        .into_iter()
        .chain(crate::tunnel::addresses(node))
        .chain(crate::ygg::address(node))
    {
        if !out.contains(&a) {
            out.push(a);
        }
    }
    let conn = node.db.lock().expect("db lock");
    if let Ok(mut stmt) = conn.prepare(
        "SELECT address FROM devices WHERE status='active' AND address IS NOT NULL AND address<>''",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
            for a in rows.flatten() {
                let a = a.trim_end_matches('/').to_string();
                if !out.contains(&a) {
                    out.push(a);
                }
            }
        }
    }
    drop(conn);
    if crate::tor::config(node).share_onion {
        if let Some(onion) = crate::tor::onion_address(node) {
            // Получатель берёт не больше 16 адресов: onion не должен потеряться в конце списка.
            out.retain(|a| a != &onion);
            out.truncate(15);
            out.push(onion);
        }
    }
    out
}

fn family_name(node: &Node) -> String {
    let conn = node.db.lock().expect("db lock");
    conn.query_row("SELECT name FROM networks LIMIT 1", [], |r| {
        r.get::<_, String>(0)
    })
    .ok()
    .filter(|n| !n.is_empty())
    .unwrap_or_else(|| node.identity().name)
}

// ---------- Контакты ----------

#[derive(Clone)]
struct Contact {
    id: String,
    name: String,
    their_key: String,
    addresses: Vec<String>,
    direction: String,
    status: String,
    intro: String,
    trial_until: Option<i64>,
    requested_at: i64,
    accepted_at: Option<i64>,
    rotation_pending: bool,
    rotation_from: String,
}

const CONTACT_COLS: &str = "contact_id, name, their_key, addresses, direction, status, intro, trial_until, requested_at, accepted_at, rotation_pending, rotation_from";

fn row_contact(r: &rusqlite::Row) -> rusqlite::Result<Contact> {
    let addresses: String = r.get(3)?;
    Ok(Contact {
        id: r.get(0)?,
        name: r.get(1)?,
        their_key: r.get(2)?,
        addresses: serde_json::from_str(&addresses).unwrap_or_default(),
        direction: r.get(4)?,
        status: r.get(5)?,
        intro: r.get(6)?,
        trial_until: r.get(7)?,
        requested_at: r.get(8)?,
        accepted_at: r.get(9)?,
        rotation_pending: r.get::<_, i64>(10)? == 1,
        rotation_from: r.get(11)?,
    })
}

fn load(node: &Node, id: &str) -> AppResult<Option<Contact>> {
    let conn = node.db.lock().expect("db lock");
    Ok(conn
        .query_row(
            &format!("SELECT {CONTACT_COLS} FROM family_contacts WHERE contact_id=?1"),
            params![id],
            row_contact,
        )
        .optional()?)
}

fn load_by_key(node: &Node, key: &str) -> AppResult<Option<Contact>> {
    let conn = node.db.lock().expect("db lock");
    Ok(conn
        .query_row(
            &format!("SELECT {CONTACT_COLS} FROM family_contacts WHERE their_key=?1"),
            params![key],
            row_contact,
        )
        .optional()?)
}

fn save(node: &Node, c: &Contact) -> AppResult<()> {
    emit(
        node,
        "contact",
        "upsert",
        &c.id,
        json!({
            "contact_id": c.id, "name": c.name, "their_key": c.their_key, "addresses": c.addresses,
            "direction": c.direction, "status": c.status, "intro": c.intro, "trial_until": c.trial_until,
            "requested_at": c.requested_at, "accepted_at": c.accepted_at, "updated_at": now(),
            "rotation_pending": c.rotation_pending as i64, "rotation_from": c.rotation_from,
        }),
    )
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

fn can_share(c: &Contact) -> bool {
    c.direction == "incoming" && matches!(c.status.as_str(), "friend" | "neighbor")
}

fn contact_json(c: &Contact) -> Value {
    json!({
        "contact_id": c.id, "name": c.name, "direction": c.direction, "status": effective(c),
        "intro": c.intro, "requested_at": c.requested_at, "trial_until": c.trial_until,
        "can_message": can_message(c), "rotation_pending": c.rotation_pending,
    })
}

/// Пойдёт ли обращение к контакту через Tor.
fn uses_tor(node: &Node, c: &Contact) -> bool {
    crate::contact_route::hops_for(node, &c.id, &c.addresses, false)
        .is_ok_and(|hops| hops.iter().any(crate::contact_route::Hop::is_tor))
}

/// Контакт для интерфейса вместе с маршрутом и тем, какие особые адреса у него известны.
fn contact_view(node: &Node, c: &Contact) -> AppResult<Value> {
    let route = crate::contact_route::of(node, &c.id)?;
    let has = |is: fn(&str) -> bool| {
        std::iter::once(route.address.as_str())
            .chain(c.addresses.iter().map(String::as_str))
            .any(is)
    };
    let mut out = contact_json(c);
    out["route"] = json!({
        "mode": route.mode.map(|m| m.name()).unwrap_or("unknown"),
        "address": route.address,
        "has_onion": has(crate::contact_route::is_onion),
        "has_ygg": has(crate::contact_route::is_ygg),
    });
    Ok(out)
}

fn incoming(node: &Node, id: &str) -> AppResult<Contact> {
    let c = load(node, id)?.ok_or_else(|| AppError::not_found("contact not found"))?;
    if c.direction != "incoming" {
        return Err(AppError::bad_request(
            "this contact is outgoing: the other side decides",
        ));
    }
    Ok(c)
}

fn outgoing(node: &Node, id: &str) -> AppResult<Contact> {
    let c = load(node, id)?.ok_or_else(|| AppError::not_found("contact not found"))?;
    if c.direction != "outgoing" {
        return Err(AppError::bad_request(
            "this is a contact who asked you, not one you asked",
        ));
    }
    Ok(c)
}

// ---------- Подписанные запросы между семьями ----------

/// Ответ контакта: уже расшифрованный, если он был зашифрован.
pub(crate) struct FamResponse {
    status: reqwest::StatusCode,
    body: Vec<u8>,
}

impl FamResponse {
    pub(crate) fn status(&self) -> reqwest::StatusCode {
        self.status
    }

    pub(crate) async fn json<T: serde::de::DeserializeOwned>(
        &self,
    ) -> Result<T, serde_json::Error> {
        serde_json::from_slice(&self.body)
    }

    pub(crate) async fn bytes(self) -> Result<Vec<u8>, String> {
        Ok(self.body)
    }
}

/// Подписывает запрос ключом контактов, шифрует его ключом двух семей и пробует по очереди адреса, разрешённые
/// маршрутом контакта ([`crate::contact_route`]), до первого успеха. Других исходящих запросов к контактам нет.
async fn fam_post(
    node: &Arc<Node>,
    key: &FamKey,
    to: &Contact,
    path: &str,
    body: Value,
) -> AppResult<FamResponse> {
    fam_post_timeout(node, key, to, path, body, None, false).await
}

/// `pinned` — адрес в `to.addresses` выбран вызывающим (опрос посредника): вписанный вручную не добавляется.
async fn fam_post_timeout(
    node: &Arc<Node>,
    key: &FamKey,
    to: &Contact,
    path: &str,
    mut body: Value,
    timeout_secs: Option<u64>,
    pinned: bool,
) -> AppResult<FamResponse> {
    let their_key = to.their_key.as_str();
    let hops = crate::contact_route::hops_for(node, &to.id, &to.addresses, pinned)?;
    if hops.iter().any(crate::contact_route::Hop::is_tor) {
        // Через Tor свои прямые адреса не сообщаются: только свой onion, если он есть.
        body["addresses"] = json!(crate::tor::onion_address(node)
            .into_iter()
            .collect::<Vec<_>>());
    } else if body.get("addresses").is_none() {
        body["addresses"] = json!(family_addresses(node));
    }
    let bytes = serde_json::to_vec(&body)?;
    let sk = signing_key_of(key)?;
    let shared = crate::contact_enc::shared_key(&key.private_key, &key.public_key, their_key).ok();
    let mut last: Option<FamResponse> = None;
    let mut last_err: Option<AppError> = None;
    for hop in &hops {
        if timeout_secs.is_none() && hops.len() > 1 && !hop.reachable_quickly().await {
            last_err = Some(AppError::new(
                axum::http::StatusCode::BAD_GATEWAY,
                format!("contact is unreachable: {}", hop.url()),
            ));
            continue;
        }
        // Сначала шифрованно; старой версии контакта (она не знает шифрования) один раз повторяем открыто.
        let attempts: &[bool] = match (&shared, crate::contact_enc::peer_supports(node, their_key))
        {
            (Some(_), true) => &[true],
            (Some(_), false) => &[true, false],
            (None, _) => &[false],
        };
        for &encrypt in attempts {
            let timestamp = crypto::now_unix();
            let nonce = uuid::Uuid::new_v4().to_string();
            let input = crypto::request_signing_input("POST", path, timestamp, &nonce, &bytes);
            let signature = crypto::sign(&sk, input.as_bytes());
            let mut request_nonce = Vec::new();
            let payload = match (&shared, encrypt) {
                (Some(k), true) => {
                    let sealed = crate::contact_enc::seal(
                        k,
                        &crate::contact_enc::request_aad(path, &key.public_key, their_key),
                        &bytes,
                    )?;
                    request_nonce = sealed[..12].to_vec();
                    sealed
                }
                _ => bytes.clone(),
            };
            let mut headers = vec![
                (HEADER_DEVICE, key.public_key.clone()),
                (HEADER_TIMESTAMP, timestamp.to_string()),
                (HEADER_NONCE, nonce),
                (HEADER_SIGNATURE, signature),
            ];
            if encrypt {
                headers.push((crate::contact_enc::HEADER_ENC, "1".into()));
                headers.push((crate::contact_enc::HEADER_RECIPIENT, their_key.to_string()));
                headers.push(("content-type", "application/octet-stream".into()));
            } else {
                headers.push(("content-type", "application/json".into()));
            }
            let timeout =
                std::time::Duration::from_secs(timeout_secs.unwrap_or(REQUEST_TIMEOUT_SECS));
            let reply = match hop.post(node, path, &headers, payload, timeout).await {
                Ok(r) => r,
                Err(e) => {
                    last_err = Some(e);
                    break;
                }
            };
            let status = reply.status;
            let answered_encrypted = reply.encrypted;
            let raw = reply.body;
            if encrypt
                && !answered_encrypted
                && status == reqwest::StatusCode::BAD_REQUEST
                && attempts.len() > 1
            {
                continue; // контакт не понял шифрованный запрос: он на старой версии
            }
            let body = if answered_encrypted {
                let Some(k) = &shared else { break };
                match crate::contact_enc::open(
                    k,
                    &crate::contact_enc::response_aad(path, &request_nonce),
                    &raw,
                ) {
                    Ok(p) => {
                        crate::contact_enc::mark_supported(node, their_key);
                        p
                    }
                    Err(_) => {
                        last_err = Some(AppError::new(
                            axum::http::StatusCode::BAD_GATEWAY,
                            "contact answer cannot be decrypted",
                        ));
                        break;
                    }
                }
            } else {
                raw
            };
            let out = FamResponse { status, body };
            if status.is_success() {
                return Ok(out);
            }
            last = Some(out);
            break;
        }
    }
    match (last, last_err) {
        (Some(resp), _) => Ok(resp),
        (None, Some(e)) => Err(e),
        (None, None) => Err(crate::contact_route::RouteError::NoAddress.into()),
    }
}

/// Ключ, которым подписывать запросы к контакту: пока он не принял смену ключа, остаётся старый.
fn key_for(node: &Arc<Node>, c: &Contact) -> AppResult<FamKey> {
    if c.rotation_pending {
        if let Some(k) = key_by_public(node, &c.rotation_from) {
            return Ok(k);
        }
    }
    ensure_key(node)
}

async fn json_reply(resp: FamResponse) -> AppResult<Value> {
    let status = resp.status();
    let reply: Value = resp.json().await.unwrap_or_else(|_| json!({}));
    if !status.is_success() {
        let msg = reply["error"]
            .as_str()
            .unwrap_or("request failed")
            .to_string();
        return Err(AppError::new(
            axum::http::StatusCode::from_u16(status.as_u16())
                .unwrap_or(axum::http::StatusCode::BAD_GATEWAY),
            msg,
        ));
    }
    Ok(reply)
}

async fn remote_json(node: &Arc<Node>, c: &Contact, path: &str, body: Value) -> AppResult<Value> {
    let key = key_for(node, c)?;
    json_reply(fam_post(node, &key, c, path, body).await?).await
}

/// Проверяет подпись входящего запроса ключом `public_key`.
fn verify_request(
    node: &Node,
    headers: &HeaderMap,
    path: &str,
    body: &[u8],
    public_key: &str,
) -> AppResult<()> {
    let h = |n: &str| {
        headers
            .get(n)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
    };
    let timestamp = h(HEADER_TIMESTAMP)
        .ok_or_else(|| AppError::unauthorized("missing timestamp"))?
        .parse::<i64>()
        .map_err(|_| AppError::unauthorized("bad timestamp"))?;
    let nonce = h(HEADER_NONCE).ok_or_else(|| AppError::unauthorized("missing nonce"))?;
    let signature =
        h(HEADER_SIGNATURE).ok_or_else(|| AppError::unauthorized("missing signature"))?;
    let t = now();
    if (t - timestamp).abs() > 300 {
        return Err(AppError::unauthorized(
            "timestamp outside the allowed window",
        ));
    }
    let input = crypto::request_signing_input("POST", path, timestamp, &nonce, body);
    if !crypto::verify(public_key, input.as_bytes(), &signature) {
        return Err(AppError::unauthorized("invalid signature"));
    }
    crate::sync::consume_nonce(node, &nonce, t)?;
    Ok(())
}

fn sender_key(headers: &HeaderMap) -> AppResult<String> {
    headers
        .get(HEADER_DEVICE)
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| AppError::unauthorized("missing sender key"))
}

fn addresses_of(v: &Value) -> Vec<String> {
    v["addresses"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str())
                .filter(|s| crate::sync::peer_url_ok(s))
                .take(16)
                .map(|s| s.trim_end_matches('/').to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn field(body: &Value, k: &str) -> AppResult<String> {
    body[k]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| AppError::bad_request(format!("missing {k}")))
}

/// Пара ключей нашей семьи по открытому ключу (для расшифровки входящего запроса): (закрытый, открытый).
pub(crate) fn own_key_pair(node: &Node, public_key: &str) -> Option<(String, String)> {
    key_by_public(node, public_key).map(|k| (k.private_key, k.public_key))
}

/// Свежие адреса из запроса контакта. Пустой список ничего не меняет. Одни onion (другая семья выбрала «только Tor»
/// или запрос пришёл через Tor) заменяют только onion: прежние прямые адреса остаются — чужой выбор пути не лишает
/// нашу семью своих путей. Если onion в новом списке нет, прежний сохраняется.
fn merged_addresses(old: &[String], mut fresh: Vec<String>) -> Vec<String> {
    let is_onion = |a: &String| crate::contact_route::is_onion(a);
    if fresh.is_empty() {
        return old.to_vec();
    }
    if fresh.iter().all(is_onion) {
        fresh.extend(old.iter().filter(|a| !is_onion(a)).cloned());
        fresh.truncate(16);
    } else if !fresh.iter().any(is_onion) {
        fresh.truncate(15);
        fresh.extend(old.iter().filter(|a| is_onion(a)).take(1).cloned());
    }
    fresh
}

/// Адреса из запроса известного контакта. Пришедшему через Tor прямые адреса не верим: иначе ответ ушёл бы
/// напрямую и показал бы отправителю наш настоящий адрес.
fn request_addresses(v: &Value, via_onion: bool) -> Vec<String> {
    let mut addresses = addresses_of(v);
    if via_onion {
        addresses.retain(|a| crate::contact_route::is_onion(a));
    }
    addresses
}

/// Известный контакт отправил подписанный запрос.
fn known_contact(
    node: &Arc<Node>,
    headers: &HeaderMap,
    path: &str,
    body: &Bytes,
    via_onion: bool,
) -> AppResult<(Contact, Value)> {
    let v: Value = serde_json::from_slice(body)?;
    let key = sender_key(headers)?;
    let mut c = load_by_key(node, &key)?.ok_or_else(|| AppError::forbidden("unknown contact"))?;
    verify_request(node, headers, path, body, &key)?;
    let fresh = merged_addresses(&c.addresses, request_addresses(&v, via_onion));
    if fresh != c.addresses {
        c.addresses = fresh;
        save(node, &c)?;
    }
    Ok((c, v))
}

// ---------- Посредник из друзей и соседей ----------

/// Подписанный запрос от контакта, которому можно доверить пользование посредником (друг или сосед).
pub(crate) fn authenticate_relay_user(
    node: &Arc<Node>,
    headers: &HeaderMap,
    path: &str,
    body: &Bytes,
) -> AppResult<(String, String)> {
    let (c, _) = known_contact(node, headers, path, body, false)?;
    if !trusted_for_updates(&c) {
        return Err(AppError::forbidden(
            "only friends and neighbors can use this relay",
        ));
    }
    Ok((c.id, c.name))
}

/// Друзья и соседи, у которых можно искать посредника: (id контакта, их основные адреса без туннельных). Адреса — по
/// маршруту контакта; через Tor посредник не ищется: выданный им адрес раскрыл бы другим onion друга.
pub(crate) fn relay_candidates(node: &Node) -> Vec<(String, Vec<String>)> {
    contacts_where(node, "status IN ('friend','neighbor')")
        .into_iter()
        .filter_map(|c| {
            let hops = crate::contact_route::hops_for(node, &c.id, &c.addresses, false).ok()?;
            let addresses: Vec<String> = hops
                .iter()
                .filter(|h| !h.is_tor() && !crate::contact_route::is_relay(h.url()))
                .map(|h| h.url().to_string())
                .collect();
            (!addresses.is_empty()).then_some((c.id, addresses))
        })
        .collect()
}

/// Подписанный запрос ключом нашей семьи к одному адресу контакта.
pub(crate) async fn post_to(
    node: &Arc<Node>,
    contact_id: &str,
    base: &str,
    path: &str,
    body: Value,
    timeout_secs: Option<u64>,
) -> AppResult<FamResponse> {
    let mut c = load(node, contact_id)?.ok_or_else(|| AppError::not_found("contact not found"))?;
    let key = key_for(node, &c)?;
    c.addresses = vec![base.to_string()];
    fam_post_timeout(node, &key, &c, path, body, timeout_secs, true).await
}

// ---------- Локальный API (только взрослый) ----------

/// Код для гостя: адреса семьи, ключ контактов и секрет. Раздаёт взрослый.
fn build_code(node: &Arc<Node>) -> AppResult<String> {
    let key = ensure_key(node)?;
    let body = json!({ "v": 2, "addresses": family_addresses(node), "public_key": key.public_key, "secret": key.secret });
    Ok(format!(
        "dppc2.{}",
        crypto::b64_encode(body.to_string().as_bytes())
    ))
}

fn parse_code(code: &str) -> AppResult<Value> {
    let raw = code
        .trim()
        .strip_prefix("dppc2.")
        .ok_or_else(|| AppError::bad_request("invalid contact code"))?;
    let bytes =
        crypto::b64_decode(raw).map_err(|_| AppError::bad_request("invalid contact code"))?;
    let v: Value = serde_json::from_slice(&bytes)
        .map_err(|_| AppError::bad_request("invalid contact code"))?;
    if addresses_of(&v).is_empty()
        || v["public_key"].as_str().unwrap_or("").is_empty()
        || v["secret"].as_str().unwrap_or("").is_empty()
    {
        return Err(AppError::bad_request("invalid contact code"));
    }
    Ok(v)
}

pub async fn code_get(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    Ok(Json(json!({ "code": build_code(&node)? })))
}

pub async fn code_rotate(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let key = ensure_key(&node)?;
    let t = now();
    emit(
        &node,
        "contact_key",
        "set",
        &key.public_key,
        json!({
            "public_key": key.public_key, "private_key": key.private_key,
            "secret": crypto::b64_encode(&crypto::random_bytes(18)),
            "created_at": t, "updated_at": t + 1, "retires": "",
        }),
    )?;
    crate::applog::important(&node, "info", "contacts", "Код для гостей заменён", "");
    Ok(Json(json!({ "code": build_code(&node)? })))
}

pub async fn settings_get(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(json!({ "trial_days": trial_days(&node) }))
}

pub async fn settings_put(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let d = body["trial_days"]
        .as_i64()
        .filter(|d| (1..=90).contains(d))
        .ok_or_else(|| AppError::bad_request("trial_days must be 1..90"))?;
    node.set_setting(TRIAL_DAYS_SETTING, &d.to_string())?;
    Ok(Json(json!({ "trial_days": d })))
}

/// Гость отправляет запрос по коду, который ему дал взрослый.
pub async fn request_send(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let code = parse_code(body["code"].as_str().unwrap_or(""))?;
    let intro: String = body["intro"]
        .as_str()
        .unwrap_or("")
        .trim()
        .chars()
        .take(MAX_INTRO)
        .collect();
    if intro.is_empty() {
        return Err(AppError::bad_request(
            "write who you are and why you want to connect",
        ));
    }
    let key = ensure_key(&node)?;
    let their_key = code["public_key"].as_str().unwrap_or_default().to_string();
    if their_key == key.public_key {
        return Err(AppError::bad_request("this is your own contact code"));
    }
    let addresses = addresses_of(&code);
    let existing = load_by_key(&node, &their_key)?;
    let known = existing.is_some();
    let id = existing
        .map(|c| c.id)
        .unwrap_or_else(|| fingerprint(&their_key));
    // Маршрут этого запроса: названный в нём; иначе у знакомого контакта прежний, у нового — обычный (неудачная
    // попытка «через Tor» не должна молча действовать на следующую, где выбор сняли).
    let stored = crate::contact_route::of(&node, &id)?;
    let mode = match body["route"].as_str() {
        Some(name) => Some(
            crate::contact_route::Mode::parse(name)
                .ok_or_else(|| AppError::bad_request("unknown route"))?,
        ),
        None if known => stored.mode,
        None => Some(crate::contact_route::Mode::Auto),
    };
    let through_tor = crate::contact_route::plan(
        &crate::contact_route::Route {
            mode,
            address: stored.address.clone(),
        },
        &addresses,
        crate::tor::config(&node).enabled,
    )?
    .iter()
    .any(crate::contact_route::Hop::is_tor);
    if through_tor && crate::tor::onion_address(&node).is_none() {
        // Без обратного адреса другая семья запрос не примет и ответить не сможет.
        return Err(AppError::conflict(
            "to send a request through Tor this computer needs its own onion address",
        )
        .with_code("tor_onion_required"));
    }
    // Запрос ушёл через Tor — путь контакта закрепляется: иначе другая семья, прислав прямой адрес, перевела бы
    // нас на прямое соединение и узнала бы наш адрес.
    let mode = if through_tor {
        Some(crate::contact_route::Mode::Tor)
    } else {
        mode
    };
    // Маршрут сохраняется до первого обращения: «только через Tor» действует уже на сам запрос.
    if let Some(mode) = mode.filter(|m| stored.mode != Some(*m)) {
        crate::contact_route::set(&node, &id, mode, &stored.address)?;
    }
    let mut contact = Contact {
        id: id.clone(),
        name: "contact".into(),
        their_key,
        addresses,
        direction: "outgoing".into(),
        status: "requested".into(),
        intro,
        trial_until: None,
        requested_at: now(),
        accepted_at: None,
        rotation_pending: false,
        rotation_from: String::new(),
    };
    let payload = json!({
        "public_key": key.public_key, "name": family_name(&node), "secret": code["secret"], "intro": contact.intro,
    });
    let reply =
        json_reply(fam_post(&node, &key, &contact, "/api/peer/contact/request", payload).await?)
            .await?;
    let host_name = reply["name"].as_str().unwrap_or("contact").to_string();
    contact.name = host_name.clone();
    save(&node, &contact)?;
    crate::applog::important(
        &node,
        "info",
        "contacts",
        "Отправлен запрос на контакт",
        &host_name,
    );
    Ok(Json(json!({ "requested": true, "contact_id": id })))
}

pub async fn list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let days = trial_days(&node);
    let items: Vec<Contact> = {
        let conn = node.db.lock().expect("db lock");
        let mut stmt = conn.prepare(&format!(
            "SELECT {CONTACT_COLS} FROM family_contacts ORDER BY updated_at DESC"
        ))?;
        let rows = stmt.query_map([], row_contact)?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let items: Vec<Value> = items
        .iter()
        .map(|c| contact_view(&node, c))
        .collect::<AppResult<_>>()?;
    Ok(Json(json!({ "contacts": items, "trial_days": days })))
}

/// Сообщаем контакту о решении; если он недоступен, он узнает сам через «обновить».
async fn notify_decision(node: &Arc<Node>, c: &Contact, status: &str, trial_until: Option<i64>) {
    if let Ok(key) = key_for(node, c) {
        let _ = fam_post(
            node,
            &key,
            c,
            "/api/peer/contact/decision",
            json!({ "status": status, "trial_until": trial_until }),
        )
        .await;
    }
}

pub async fn accept(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
    body: Option<Json<Value>>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let mut c = incoming(&node, &id)?;
    if c.status != "guest" {
        return Err(AppError::conflict("only a guest request can be accepted"));
    }
    let days = body
        .as_ref()
        .and_then(|b| b["trial_days"].as_i64())
        .filter(|d| (1..=90).contains(d))
        .unwrap_or_else(|| trial_days(&node));
    let until = now() + days * 86400;
    c.status = "trial".into();
    c.trial_until = Some(until);
    c.accepted_at.get_or_insert(now());
    save(&node, &c)?;
    crate::applog::important(
        &node,
        "info",
        "contacts",
        "Гость принят, испытательный срок",
        &format!("{} · {days} дн.", c.name),
    );
    notify_decision(&node, &c, "trial", Some(until)).await;
    Ok(Json(json!({ "status": "trial", "trial_until": until })))
}

/// Перевод в друзья или соседи. Доступен в любой момент, в том числе раньше срока.
pub async fn promote(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let relation = body["relation"].as_str().unwrap_or("");
    if !matches!(relation, "friend" | "neighbor") {
        return Err(AppError::bad_request("relation must be friend or neighbor"));
    }
    let mut c = incoming(&node, &id)?;
    if !matches!(c.status.as_str(), "trial" | "friend" | "neighbor") {
        return Err(AppError::conflict("accept the guest first"));
    }
    c.status = relation.to_string();
    c.trial_until = None;
    save(&node, &c)?;
    crate::applog::important(
        &node,
        "info",
        "contacts",
        &format!("Контакт переведён: {relation}"),
        &c.name,
    );
    notify_decision(&node, &c, relation, None).await;
    Ok(Json(json!({ "status": relation })))
}

pub async fn reject(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
    body: Option<Json<Value>>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let mut c = incoming(&node, &id)?;
    let block = body.as_ref().map(|b| b["block"] == true).unwrap_or(false);
    let status = if block { "blocked" } else { "rejected" };
    c.status = status.into();
    c.trial_until = None;
    save(&node, &c)?;
    crate::applog::important(
        &node,
        "warn",
        "contacts",
        if block {
            "Контакт заблокирован"
        } else {
            "Запрос отклонён"
        },
        &c.name,
    );
    notify_decision(&node, &c, status, None).await;
    Ok(Json(json!({ "status": status })))
}

fn apply_decision(
    node: &Arc<Node>,
    c: &Contact,
    status: &str,
    trial_until: Option<i64>,
) -> AppResult<()> {
    let mapped = match status {
        "guest" => "requested",
        "trial" | "friend" | "neighbor" | "rejected" | "blocked" => status,
        _ => return Ok(()),
    };
    let mut c = c.clone();
    c.status = mapped.to_string();
    c.trial_until = trial_until;
    c.accepted_at.get_or_insert(now());
    save(node, &c)?;
    crate::applog::important(
        node,
        "info",
        "contacts",
        &format!("Решение по запросу: {mapped}"),
        &c.name,
    );
    Ok(())
}

/// Гость спрашивает у семьи, что решено по его запросу.
pub async fn refresh(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let c = outgoing(&node, &id)?;
    let reply = remote_json(&node, &c, "/api/peer/contact/status", json!({})).await?;
    if let Some(status) = reply["status"].as_str() {
        apply_decision(&node, &c, status, reply["trial_until"].as_i64())?;
    }
    let fresh = load(&node, &id)?.unwrap_or(c);
    Ok(Json(contact_view(&node, &fresh)?))
}

#[derive(serde::Deserialize)]
pub struct RouteBody {
    mode: String,
    /// Адрес контакта, вписанный вручную; поля нет — не менять, пустая строка — убрать.
    address: Option<String>,
}

/// PUT /api/contacts/{id}/route — каким путём обращаться к этому контакту.
pub async fn route_put(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
    Json(body): Json<RouteBody>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let c = load(&node, &id)?.ok_or_else(|| AppError::not_found("contact not found"))?;
    let mode = crate::contact_route::Mode::parse(&body.mode)
        .ok_or_else(|| AppError::bad_request("unknown route"))?;
    let address = match &body.address {
        Some(raw) => crate::contact_route::manual_address(raw).ok_or_else(|| {
            AppError::bad_request("enter an onion or Yggdrasil address")
                .with_code("route_bad_address")
        })?,
        None => crate::contact_route::of(&node, &id)?.address,
    };
    crate::contact_route::set(&node, &id, mode, &address)?;
    Ok(Json(contact_view(&node, &c)?))
}

// ---------- Сообщения ----------

/// Сообщение хранится 7 дней в очереди повторов, потом получает статус «не удалось».
pub const MESSAGE_TTL_SECS: i64 = 7 * 24 * 3600;
/// Паузы между повторами: 1, 2, 5, 15 минут, дальше раз в час.
const RETRY_DELAYS_SECS: [i64; 5] = [60, 120, 300, 900, 3600];
/// Пока идёт попытка, сообщение «занято»: второй проход его не берёт.
const RETRY_LEASE_SECS: i64 = 120;
/// За один проход очереди не больше стольких попыток отправки.
const MAX_ATTEMPTS_PER_PASS: usize = 20;

fn retry_delay(attempts: i64) -> i64 {
    let idx = (attempts.max(1) as usize - 1).min(RETRY_DELAYS_SECS.len() - 1);
    RETRY_DELAYS_SECS[idx]
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn short_error(msg: &str) -> String {
    msg.chars().take(200).collect()
}

/// Идентификатор сообщения от другой семьи: короткий, из букв, цифр и дефиса (UUID).
fn valid_client_msg_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn record_incoming(node: &Node, message_id: &str, contact_id: &str, body: &str) -> AppResult<()> {
    let t = now();
    emit(
        node,
        "contact_message",
        "add",
        message_id,
        json!({
            "message_id": message_id, "contact_id": contact_id, "direction": "in", "body": body, "ts": t, "delivered": 1,
            "status": "delivered", "attempts": 0, "next_retry_at": 0, "last_error": "", "deadline_at": 0, "origin": "", "status_at": now_ms(),
        }),
    )
}

/// Исходящее сообщение: доставленное сразу или поставленное в очередь повторов (первая попытка уже была).
fn record_outgoing(
    node: &Node,
    id: &str,
    contact_id: &str,
    body: &str,
    delivered: bool,
    error: &str,
) -> AppResult<()> {
    let t = now();
    emit(
        node,
        "contact_message",
        "add",
        id,
        json!({
            "message_id": id, "contact_id": contact_id, "direction": "out", "body": body, "ts": t, "delivered": delivered as i64,
            "status": if delivered { "delivered" } else { "queued" }, "attempts": 1,
            "next_retry_at": if delivered { 0 } else { t + retry_delay(1) },
            "last_error": error, "deadline_at": t + MESSAGE_TTL_SECS, "origin": node.identity().device_id, "status_at": now_ms(),
        }),
    )
}

struct OutMessage {
    id: String,
    contact_id: String,
    body: String,
    status: String,
    attempts: i64,
    deadline_at: i64,
}

fn load_out_message(
    node: &Node,
    contact_id: &str,
    message_id: &str,
) -> AppResult<Option<OutMessage>> {
    let conn = node.db.lock().expect("db lock");
    Ok(conn
        .query_row(
            "SELECT message_id, contact_id, body, status, attempts, deadline_at FROM family_contact_messages
             WHERE message_id=?1 AND contact_id=?2 AND direction='out'",
            params![message_id, contact_id],
            |r| Ok(OutMessage { id: r.get(0)?, contact_id: r.get(1)?, body: r.get(2)?, status: r.get(3)?, attempts: r.get(4)?, deadline_at: r.get(5)? }),
        )
        .optional()?)
}

/// Итог доставки уходит событием всем устройствам семьи.
#[allow(clippy::too_many_arguments)]
fn emit_state(
    node: &Node,
    message_id: &str,
    status: &str,
    attempts: i64,
    error: &str,
    next_retry_at: i64,
    deadline_at: i64,
) -> AppResult<()> {
    emit(
        node,
        "contact_message",
        "state",
        message_id,
        json!({
            "message_id": message_id, "status": status, "attempts": attempts, "last_error": error,
            "next_retry_at": next_retry_at, "deadline_at": deadline_at, "origin": node.identity().device_id, "status_at": now_ms(),
        }),
    )
}

/// Неудачная попытка: счётчик, причина и время следующего повтора (только на этом устройстве).
fn note_failed_attempt(node: &Node, message_id: &str, attempts: i64, error: &str, at: i64) {
    let conn = node.db.lock().expect("db lock");
    let _ = conn.execute(
        "UPDATE family_contact_messages SET attempts=?2, last_error=?3, next_retry_at=?4 WHERE message_id=?1 AND status='queued'",
        params![message_id, attempts, short_error(error), at + retry_delay(attempts)],
    );
}

/// Одна попытка отправить сообщение тем же путём, что и первая (подпись и шифрование ключом двух семей).
/// Возвращает `Ok(())`, если контакт принял сообщение (повторная доставка того же `client_msg_id` им отбрасывается).
async fn attempt_delivery(
    node: &Arc<Node>,
    c: &Contact,
    m: &OutMessage,
    at: i64,
) -> Result<(), String> {
    match remote_json(
        node,
        c,
        "/api/peer/contact/message",
        json!({ "body": m.body, "client_msg_id": m.id }),
    )
    .await
    {
        Ok(_) => {
            let _ = emit_state(
                node,
                &m.id,
                "delivered",
                m.attempts + 1,
                "",
                0,
                m.deadline_at,
            );
            Ok(())
        }
        Err(e) => {
            note_failed_attempt(node, &m.id, m.attempts + 1, &e.message, at);
            Err(short_error(&e.message))
        }
    }
}

fn mark_failed(node: &Arc<Node>, m: &OutMessage, why: &str) {
    let _ = emit_state(node, &m.id, "failed", m.attempts, why, 0, m.deadline_at);
    let name = load(node, &m.contact_id)
        .ok()
        .flatten()
        .map(|c| c.name)
        .unwrap_or_default();
    let snippet: String = m.body.chars().take(60).collect();
    crate::applog::important(
        node,
        "warn",
        "contacts",
        "Сообщение контакту не доставлено",
        &name,
    );
    let _ = crate::notifications::emit(
        node,
        "messages",
        "Сообщение не доставлено",
        &format!("{name}: {snippet}"),
        Some(&m.contact_id),
    );
}

/// Исходящая очередь: сообщения этого устройства со статусом «в очереди», у которых подошёл срок повтора.
/// Срок вышел (7 дней) — «не удалось». `at` — текущее время (параметром для проверки сроков в тестах).
pub async fn process_queue(node: &Arc<Node>, at: i64) {
    let me = node.identity().device_id;
    let due: Vec<(String, String)> = {
        let conn = node.db.lock().expect("db lock");
        let Ok(mut stmt) = conn.prepare(
            "SELECT message_id, contact_id FROM family_contact_messages
             WHERE direction='out' AND status='queued' AND origin_device=?1 AND next_retry_at<=?2
             ORDER BY ts LIMIT 200",
        ) else {
            return;
        };
        let Ok(rows) = stmt.query_map(params![me, at], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        }) else {
            return;
        };
        rows.flatten().collect()
    };
    let mut tried = 0usize;
    // Контакт, который не ответил в этом проходе: остальным его сообщениям засчитывается та же неудача без новой отправки.
    let mut unreachable: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    for (mid, cid) in due {
        let Ok(Some(m)) = load_out_message(node, &cid, &mid) else {
            continue;
        };
        if m.status != "queued" {
            continue;
        }
        if m.deadline_at > 0 && m.deadline_at <= at {
            mark_failed(node, &m, "delivery period of 7 days expired");
            continue;
        }
        let contact = load(node, &cid).ok().flatten();
        let Some(c) = contact.filter(|c| !matches!(c.status.as_str(), "rejected" | "blocked"))
        else {
            mark_failed(node, &m, "contact is blocked or removed");
            continue;
        };
        if let Some(err) = unreachable.get(&cid) {
            note_failed_attempt(node, &m.id, m.attempts + 1, err, at);
            continue;
        }
        if tried >= MAX_ATTEMPTS_PER_PASS {
            break;
        }
        if !can_message(&c) {
            // Пробный срок истёк: ждём решения взрослого, срок доставки при этом идёт.
            note_failed_attempt(
                node,
                &m.id,
                m.attempts + 1,
                "messages are not allowed for this contact now",
                at,
            );
            continue;
        }
        // Занимаем сообщение на время попытки.
        let claimed = {
            let conn = node.db.lock().expect("db lock");
            conn.execute(
                "UPDATE family_contact_messages SET next_retry_at=?3 WHERE message_id=?1 AND status='queued' AND next_retry_at<=?2",
                params![m.id, at, at + RETRY_LEASE_SECS],
            )
            .unwrap_or(0)
        };
        if claimed != 1 {
            continue;
        }
        tried += 1;
        if let Err(e) = attempt_delivery(node, &c, &m, at).await {
            unreachable.insert(cid, e);
        }
    }
}

/// POST /api/contacts/{id}/messages/{message_id}/retry — ручной повтор отправки (недоставленное или «не удалось»).
pub async fn message_retry(
    State(node): State<Arc<Node>>,
    Path((id, message_id)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let c = load(&node, &id)?.ok_or_else(|| AppError::not_found("contact not found"))?;
    let m = load_out_message(&node, &id, &message_id)?
        .ok_or_else(|| AppError::not_found("message not found"))?;
    if m.status == "delivered" {
        return Err(AppError::conflict("message is already delivered"));
    }
    if !can_message(&c) {
        return Err(AppError::forbidden(
            "messages are allowed only during the trial or for friends and neighbors",
        ));
    }
    let t = now();
    // Сообщение переходит к этому устройству и получает новый срок доставки.
    let deadline = t + MESSAGE_TTL_SECS;
    emit_state(
        &node,
        &m.id,
        "queued",
        m.attempts,
        "",
        t + RETRY_LEASE_SECS,
        deadline,
    )?;
    let fresh = OutMessage {
        deadline_at: deadline,
        status: "queued".into(),
        ..m
    };
    let result = attempt_delivery(&node, &c, &fresh, t).await;
    let after = load_out_message(&node, &id, &message_id)?
        .ok_or_else(|| AppError::not_found("message not found"))?;
    Ok(Json(json!({
        "id": after.id, "delivered": result.is_ok(), "status": after.status, "attempts": after.attempts,
        "last_error": result.err().unwrap_or_default(),
    })))
}

pub async fn messages_list(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    load(&node, &id)?.ok_or_else(|| AppError::not_found("contact not found"))?;
    let conn = node.db.lock().expect("db lock");
    let mut stmt = conn.prepare(
        "SELECT message_id, direction, body, ts, delivered, status, attempts, last_error, next_retry_at, deadline_at
         FROM family_contact_messages WHERE contact_id=?1 ORDER BY ts DESC, rowid DESC LIMIT 200",
    )?;
    let rows = stmt.query_map(params![id], |r| {
        let status: String = r.get(5)?;
        let next: i64 = r.get(8)?;
        Ok(json!({
            "id": r.get::<_, String>(0)?, "direction": r.get::<_, String>(1)?, "body": r.get::<_, String>(2)?,
            "ts": r.get::<_, i64>(3)?, "delivered": r.get::<_, i64>(4)? == 1,
            "status": status, "attempts": r.get::<_, i64>(6)?, "last_error": r.get::<_, String>(7)?,
            "next_retry_at": if status == "queued" { Some(next) } else { None },
            "deadline_at": r.get::<_, i64>(9)?,
        }))
    })?;
    let mut items: Vec<Value> = rows.collect::<Result<_, _>>()?;
    items.reverse();
    Ok(Json(json!({ "messages": items })))
}

pub async fn message_send(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let c = load(&node, &id)?.ok_or_else(|| AppError::not_found("contact not found"))?;
    if !can_message(&c) {
        return Err(AppError::forbidden(
            "messages are allowed only during the trial or for friends and neighbors",
        ));
    }
    let text: String = body["body"]
        .as_str()
        .unwrap_or("")
        .trim()
        .chars()
        .take(MAX_MESSAGE)
        .collect();
    if text.is_empty() {
        return Err(AppError::bad_request("message is empty"));
    }
    // Идентификатор сообщения уходит получателю: повторная доставка того же сообщения им отбрасывается.
    let message_id = uuid::Uuid::new_v4().to_string();
    let attempt = remote_json(
        &node,
        &c,
        "/api/peer/contact/message",
        json!({ "body": text, "client_msg_id": message_id }),
    )
    .await;
    let delivered = attempt.is_ok();
    // Код причины («Tor не запущен» и т. п.) — чтобы интерфейс сказал её понятными словами.
    let code = attempt.as_ref().err().and_then(|e| e.code);
    let error = attempt
        .err()
        .map(|e| short_error(&e.message))
        .unwrap_or_default();
    // Не дошло: остаётся в очереди и переотправляется (1, 2, 5, 15, 60 минут, до 7 дней), см. `process_queue`.
    record_outgoing(&node, &message_id, &id, &text, delivered, &error)?;
    Ok(Json(json!({
        "id": message_id, "delivered": delivered, "status": if delivered { "delivered" } else { "queued" },
        "attempts": 1, "last_error": error, "code": code,
    })))
}

/// `DELETE /api/contacts/{id}/messages/{message_id}`: удалить сообщение у себя (на всех устройствах своей семьи).
/// Собеседнику запрос на удаление пока не отправляется (`remote: false`), это отдельная волна.
/// Сообщение, которое ещё стояло в очереди, больше не переотправляется.
pub async fn message_hide(
    State(node): State<Arc<Node>>,
    Path((id, message_id)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    load(&node, &id)?.ok_or_else(|| AppError::not_found("contact not found"))?;
    let exists: i64 = node.db.lock().expect("db lock").query_row(
        "SELECT COUNT(*) FROM family_contact_messages WHERE message_id=?1 AND contact_id=?2",
        params![message_id, id],
        |r| r.get(0),
    )?;
    if exists == 0 {
        return Ok(Json(
            json!({ "id": message_id, "deleted": true, "scope": "me", "remote": false, "already": true }),
        ));
    }
    emit(
        &node,
        "contact_message",
        "hide",
        &message_id,
        json!({ "message_id": message_id, "contact_id": id }),
    )?;
    crate::chat::flush_redactions(&node);
    Ok(Json(
        json!({ "id": message_id, "deleted": true, "scope": "me", "remote": false }),
    ))
}

/// `POST /api/contacts/{id}/clear`: очистить переписку с контактом у себя (на всех устройствах своей семьи).
pub async fn messages_clear(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    load(&node, &id)?.ok_or_else(|| AppError::not_found("contact not found"))?;
    let (count, upto): (i64, Option<i64>) = node.db.lock().expect("db lock").query_row(
        "SELECT COUNT(*), MAX(ts) FROM family_contact_messages WHERE contact_id=?1",
        params![id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let Some(upto) = upto else {
        return Ok(Json(
            json!({ "contact_id": id, "cleared": 0, "scope": "me", "remote": false }),
        ));
    };
    emit(
        &node,
        "contact_message",
        "clear",
        &id,
        json!({ "contact_id": id, "upto": upto }),
    )?;
    crate::chat::flush_redactions(&node);
    Ok(Json(
        json!({ "contact_id": id, "cleared": count, "scope": "me", "remote": false }),
    ))
}

// ---------- Peer API (подписанные запросы другой семьи) ----------

pub async fn peer_request(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
    via_onion: Option<Extension<crate::tor::ViaOnion>>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let v: Value = serde_json::from_slice(&body)?;
    let (pk, name) = (field(&v, "public_key")?, field(&v, "name")?);
    if sender_key(&headers)? != pk {
        return Err(AppError::unauthorized("sender key mismatch"));
    }
    verify_request(&node, &headers, "/api/peer/contact/request", &body, &pk)?;
    let mine = active_key(&node).ok_or_else(|| AppError::forbidden("invalid contact code"))?;
    if !v["secret"]
        .as_str()
        .is_some_and(|s| crypto::constant_time_eq(s.as_bytes(), mine.secret.as_bytes()))
    {
        return Err(AppError::forbidden("invalid contact code"));
    }
    let mut addresses = addresses_of(&v);
    // Запрос пришёл через Tor: отвечать можно только туда же. Иначе посторонний, знающий один onion, вписал бы в
    // запрос свой сервер и получил бы на него прямое соединение с нашим настоящим адресом.
    if via_onion.is_some() {
        addresses.retain(|a| crate::contact_route::is_onion(a));
    }
    if addresses.is_empty() {
        return Err(AppError::bad_request("missing addresses"));
    }
    let intro: String = v["intro"]
        .as_str()
        .unwrap_or("")
        .trim()
        .chars()
        .take(MAX_INTRO)
        .collect();
    let name: String = name.chars().take(80).collect();
    let id = fingerprint(&pk);
    let existing = load_by_key(&node, &pk)?;
    match &existing {
        Some(c) if c.status == "blocked" => return Err(AppError::forbidden("source is blocked")),
        Some(c) if matches!(c.status.as_str(), "trial" | "friend" | "neighbor") => {
            return Err(AppError::conflict("already a contact"))
        }
        _ => {}
    }
    if existing.is_none() {
        let pending: i64 = node.db.lock().expect("db lock").query_row(
            "SELECT COUNT(*) FROM family_contacts WHERE status='guest'",
            [],
            |r| r.get(0),
        )?;
        if pending >= MAX_PENDING_GUESTS {
            return Err(AppError::new(
                axum::http::StatusCode::TOO_MANY_REQUESTS,
                "too many pending requests",
            ));
        }
    }
    // Повторный запрос знакомой семьи не стирает прежние прямые адреса (см. `merged_addresses`).
    let addresses = match &existing {
        Some(c) => merged_addresses(&c.addresses, addresses),
        None => addresses,
    };
    let t = now();
    if via_onion.is_some() {
        // Маршрут раньше контакта: ни на этом, ни на другом устройстве семьи не будет мгновения с прямым путём.
        let id = existing.as_ref().map(|c| c.id.as_str()).unwrap_or(&id);
        let previous = crate::contact_route::of(&node, id)?;
        if previous.mode != Some(crate::contact_route::Mode::Tor) {
            crate::contact_route::set(
                &node,
                id,
                crate::contact_route::Mode::Tor,
                &previous.address,
            )?;
        }
    }
    save(
        &node,
        &Contact {
            id: existing
                .as_ref()
                .map(|c| c.id.clone())
                .unwrap_or(id.clone()),
            name: name.clone(),
            their_key: pk,
            addresses,
            direction: "incoming".into(),
            status: "guest".into(),
            intro: intro.clone(),
            trial_until: None,
            requested_at: t,
            accepted_at: None,
            rotation_pending: false,
            rotation_from: String::new(),
        },
    )?;
    crate::applog::important(&node, "info", "contacts", "Запрос на контакт", &name);
    // На детском устройстве имя и текст постороннего не показываются: запрос разбирает взрослый.
    let preview = if crate::child_mode::is_child(&node) {
        CHILD_CONTACT_NOTICE.to_string()
    } else {
        format!("{name}: {intro}")
    };
    let _ = crate::notifications::emit(&node, "security", "Запрос на контакт", &preview, Some(&id));
    Ok(Json(
        json!({ "status": "guest", "name": family_name(&node) }),
    ))
}

pub async fn peer_status(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
    via_onion: Option<Extension<crate::tor::ViaOnion>>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let (c, _) = known_contact(
        &node,
        &headers,
        "/api/peer/contact/status",
        &body,
        via_onion.is_some(),
    )?;
    if c.direction != "incoming" {
        return Err(AppError::forbidden("unknown contact"));
    }
    let status = match effective(&c).as_str() {
        "trial_expired" => "trial".to_string(),
        s => s.to_string(),
    };
    Ok(Json(
        json!({ "status": status, "trial_until": c.trial_until }),
    ))
}

pub async fn peer_decision(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
    via_onion: Option<Extension<crate::tor::ViaOnion>>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let (c, v) = known_contact(
        &node,
        &headers,
        "/api/peer/contact/decision",
        &body,
        via_onion.is_some(),
    )?;
    if c.direction != "outgoing" {
        return Err(AppError::forbidden("unknown contact"));
    }
    apply_decision(
        &node,
        &c,
        v["status"].as_str().unwrap_or(""),
        v["trial_until"].as_i64(),
    )?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn peer_message(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
    via_onion: Option<Extension<crate::tor::ViaOnion>>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let (c, v) = known_contact(
        &node,
        &headers,
        "/api/peer/contact/message",
        &body,
        via_onion.is_some(),
    )?;
    if !can_message(&c) {
        return Err(AppError::forbidden(
            "messages are not allowed for this contact",
        ));
    }
    let text: String = v["body"]
        .as_str()
        .unwrap_or("")
        .trim()
        .chars()
        .take(MAX_MESSAGE)
        .collect();
    if text.is_empty() {
        return Err(AppError::bad_request("message is empty"));
    }
    // Повтор того же сообщения (ответ не дошёл до отправителя) отбрасывается: у старых версий поля нет, тогда принимается как раньше.
    let client_id = v["client_msg_id"]
        .as_str()
        .filter(|s| valid_client_msg_id(s));
    let message_id = match client_id {
        Some(cid) => format!("in:{}:{}", c.id, cid),
        None => uuid::Uuid::new_v4().to_string(),
    };
    if client_id.is_some() {
        let seen: i64 = node.db.lock().expect("db lock").query_row(
            "SELECT COUNT(*) FROM family_contact_messages WHERE message_id=?1",
            params![message_id],
            |r| r.get(0),
        )?;
        if seen > 0 {
            return Ok(Json(json!({ "ok": true, "duplicate": true })));
        }
    }
    record_incoming(&node, &message_id, &c.id, &text)?;
    if crate::child_mode::is_child(&node) {
        let _ = crate::notifications::emit(
            &node,
            "messages",
            "Сообщение контакту семьи",
            CHILD_CONTACT_NOTICE,
            Some(&c.id),
        );
    } else {
        let _ = crate::notifications::emit(&node, "messages", &c.name, &text, Some(&c.id));
    }
    Ok(Json(json!({ "ok": true })))
}

/// Контакт сообщает о смене ключа своей семьи: подписано старым ключом, владение новым доказано.
pub async fn peer_rotate(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
    via_onion: Option<Extension<crate::tor::ViaOnion>>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let v: Value = serde_json::from_slice(&body)?;
    let old = sender_key(&headers)?;
    let mut c = load_by_key(&node, &old)?.ok_or_else(|| AppError::forbidden("unknown contact"))?;
    verify_request(&node, &headers, "/api/peer/contact/rotate", &body, &old)?;
    let new = field(&v, "new_public_key")?;
    let proof = field(&v, "proof")?;
    if !crypto::verify(
        &new,
        format!("dpp-contact-rotate:{old}:{new}").as_bytes(),
        &proof,
    ) {
        return Err(AppError::forbidden("new key ownership is not proven"));
    }
    c.their_key = new;
    c.addresses = merged_addresses(&c.addresses, request_addresses(&v, via_onion.is_some()));
    save(&node, &c)?;
    crate::applog::important(
        &node,
        "info",
        "contacts",
        "Контакт сменил ключ семьи",
        &c.name,
    );
    Ok(Json(json!({ "ok": true })))
}

// ---------- Смена ключа при отключении устройства ----------

/// После отключения устройства: новый ключ контактов, старый только для уведомления контактов.
/// Отключённое устройство знает старый ключ, но нового не получит: события ему больше не отдаются.
pub async fn rotate_after_revoke(node: &Arc<Node>) {
    let Some(old) = active_key(node) else { return };
    if new_key_event(node, Some(&old.public_key)).is_err() {
        return;
    }
    for mut c in contacts_where(node, "1=1") {
        if matches!(c.status.as_str(), "rejected" | "blocked") {
            continue;
        }
        if !c.rotation_pending {
            c.rotation_pending = true;
            c.rotation_from = old.public_key.clone();
        }
        let _ = save(node, &c);
    }
    crate::applog::important(
        node,
        "warn",
        "contacts",
        "Ключ контактов семьи заменён после отключения устройства",
        "",
    );
    maintenance(node).await;
}

fn contacts_where(node: &Node, clause: &str) -> Vec<Contact> {
    let conn = node.db.lock().expect("db lock");
    let Ok(mut stmt) = conn.prepare(&format!(
        "SELECT {CONTACT_COLS} FROM family_contacts WHERE {clause}"
    )) else {
        return Vec::new();
    };
    let rows = stmt.query_map([], row_contact);
    let out: Vec<Contact> = match rows {
        Ok(r) => r.flatten().collect(),
        Err(_) => Vec::new(),
    };
    out
}

fn stale_keys(node: &Node) -> Vec<String> {
    let conn = node.db.lock().expect("db lock");
    let Ok(mut stmt) = conn.prepare(
        "SELECT public_key FROM family_contact_keys WHERE retired=1 AND private_key<>''
         AND public_key NOT IN (SELECT rotation_from FROM family_contacts WHERE rotation_pending=1)",
    ) else {
        return Vec::new();
    };
    let rows = stmt.query_map([], |r| r.get::<_, String>(0));
    let out: Vec<String> = match rows {
        Ok(r) => r.flatten().collect(),
        Err(_) => Vec::new(),
    };
    out
}

/// Досылает контактам смену ключа и стирает старые закрытые ключи, когда они больше не нужны.
pub async fn maintenance(node: &Arc<Node>) {
    process_queue(node, now()).await;
    let pending = contacts_where(node, "rotation_pending=1");
    if !pending.is_empty() {
        let Some(newest) = active_key(node) else {
            return;
        };
        let Ok(new_sk) = signing_key_of(&newest) else {
            return;
        };
        for mut c in pending {
            let Some(from) = key_by_public(node, &c.rotation_from) else {
                continue;
            };
            let proof = crypto::sign(
                &new_sk,
                format!(
                    "dpp-contact-rotate:{}:{}",
                    from.public_key, newest.public_key
                )
                .as_bytes(),
            );
            let body = json!({ "new_public_key": newest.public_key, "proof": proof });
            if let Ok(resp) = fam_post(node, &from, &c, "/api/peer/contact/rotate", body).await {
                if resp.status().is_success() {
                    c.rotation_pending = false;
                    c.rotation_from = String::new();
                    let _ = save(node, &c);
                }
            }
        }
    }
    // Закрытые части старых ключей нужны, только пока кому-то из контактов ещё не сообщили о смене.
    let stale = stale_keys(node);
    for pk in stale {
        let _ = emit(
            node,
            "contact_key",
            "purge",
            &pk,
            json!({ "public_key": pk }),
        );
    }
}

// ---------- Файлы для друзей и соседей ----------
// Делятся отдельные файлы (папок в сетевом хранилище пока нет). Доступ только у
// контактов со статусом «друг» или «сосед»: на испытательном сроке файлы закрыты.

fn shared_files(node: &Node, contact_id: &str) -> AppResult<Vec<Value>> {
    let conn = node.db.lock().expect("db lock");
    let mut stmt = conn.prepare(
        "SELECT f.file_id, f.hash, f.name, f.mime, f.size, f.chunks FROM family_contact_shares s
         JOIN files f ON f.file_id = s.file_id WHERE s.contact_id = ?1 AND s.enabled = 1 ORDER BY s.created_at DESC",
    )?;
    let rows = stmt.query_map(params![contact_id], |r| {
        Ok(json!({
            "file_id": r.get::<_, String>(0)?, "hash": r.get::<_, String>(1)?, "name": r.get::<_, String>(2)?,
            "mime": r.get::<_, String>(3)?, "size": r.get::<_, i64>(4)?, "chunks": r.get::<_, i64>(5)?,
        }))
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub async fn shares_list(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let c = incoming(&node, &id)?;
    Ok(Json(
        json!({ "shares": shared_files(&node, &c.id)?, "can_share": can_share(&c) }),
    ))
}

fn set_share(node: &Node, contact_id: &str, file_id: &str, enabled: bool) -> AppResult<()> {
    emit(
        node,
        "contact_share",
        "set",
        &format!("{contact_id}:{file_id}"),
        json!({ "contact_id": contact_id, "file_id": file_id, "enabled": enabled as i64, "updated_at": now() }),
    )
}

pub async fn share_add(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let c = incoming(&node, &id)?;
    if !can_share(&c) {
        return Err(AppError::forbidden(
            "files can be shared only with friends and neighbors",
        ));
    }
    let file_id = body["file_id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::bad_request("file_id is required"))?
        .to_string();
    let exists: Option<i64> = node
        .db
        .lock()
        .expect("db lock")
        .query_row(
            "SELECT 1 FROM files WHERE file_id=?1",
            params![file_id],
            |r| r.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Err(AppError::not_found("file not found"));
    }
    set_share(&node, &id, &file_id, true)?;
    crate::applog::important(
        &node,
        "info",
        "contacts",
        "Файл открыт контакту",
        &format!("{} · {file_id}", c.name),
    );
    Ok(Json(json!({ "shared": true })))
}

pub async fn share_remove(
    State(node): State<Arc<Node>>,
    Path((id, file_id)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    incoming(&node, &id)?;
    set_share(&node, &id, &file_id, false)?;
    Ok(Json(json!({ "removed": true })))
}

/// Что открыла семья-хозяин для нас.
pub async fn remote_shared(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let c = outgoing(&node, &id)?;
    Ok(Json(
        remote_json(&node, &c, "/api/peer/contact/shares", json!({})).await?,
    ))
}

/// Скачивание файла: куски берутся у любого устройства семьи, где они есть, и проверяются хэш-суммой.
pub async fn remote_download(
    State(node): State<Arc<Node>>,
    Path((id, file_id)): Path<(String, String)>,
) -> AppResult<axum::response::Response> {
    use axum::response::IntoResponse;
    use sha2::{Digest, Sha256};
    require_adult(&node)?;
    let c = outgoing(&node, &id)?;
    let list = remote_json(&node, &c, "/api/peer/contact/shares", json!({})).await?;
    let meta = list["shares"]
        .as_array()
        .and_then(|a| a.iter().find(|f| f["file_id"] == file_id.as_str()))
        .cloned()
        .ok_or_else(|| AppError::not_found("file is not shared with you"))?;
    let size = meta["size"].as_u64().unwrap_or(0);
    if size > MAX_SHARED_DOWNLOAD {
        return Err(AppError::bad_request(
            "file is too large to download through the contact channel",
        ));
    }
    if size > MAX_TOR_DOWNLOAD
        && crate::contact_route::hops_for(&node, &c.id, &c.addresses, false)?
            .iter()
            .any(crate::contact_route::Hop::is_tor)
    {
        return Err(
            AppError::bad_request("file is too large to download through Tor")
                .with_code("tor_file_too_big"),
        );
    }
    let key = key_for(&node, &c)?;
    let chunks = meta["chunks"].as_u64().unwrap_or(0);
    let mut hasher = Sha256::new();
    let mut out: Vec<u8> = Vec::with_capacity(size as usize);
    for idx in 0..chunks {
        let resp = fam_post(
            &node,
            &key,
            &c,
            "/api/peer/contact/file",
            json!({ "file_id": file_id, "idx": idx }),
        )
        .await?;
        if !resp.status().is_success() {
            return Err(AppError::new(
                axum::http::StatusCode::BAD_GATEWAY,
                "host refused or could not read a file chunk",
            ));
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| AppError::internal(format!("download failed: {e}")))?;
        hasher.update(&bytes);
        out.extend_from_slice(&bytes);
        if out.len() as u64 > MAX_SHARED_DOWNLOAD {
            return Err(AppError::bad_request("file is larger than announced"));
        }
    }
    if crypto::hex(&hasher.finalize()) != meta["hash"].as_str().unwrap_or("") {
        return Err(AppError::conflict("downloaded file failed integrity check"));
    }
    let name = meta["name"].as_str().unwrap_or("file");
    let mut encoded = String::new();
    for b in name.as_bytes() {
        if b.is_ascii_alphanumeric() || b".-_~".contains(b) {
            encoded.push(*b as char);
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    let disp = format!("attachment; filename=\"download\"; filename*=UTF-8''{encoded}");
    Ok((
        [
            (
                axum::http::header::CONTENT_TYPE,
                "application/octet-stream".to_string(),
            ),
            (axum::http::header::CONTENT_DISPOSITION, disp),
        ],
        out,
    )
        .into_response())
}

pub async fn peer_shares(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
    via_onion: Option<Extension<crate::tor::ViaOnion>>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let (c, _) = known_contact(
        &node,
        &headers,
        "/api/peer/contact/shares",
        &body,
        via_onion.is_some(),
    )?;
    if !can_share(&c) {
        return Err(AppError::forbidden("no files are open for this contact"));
    }
    Ok(Json(json!({ "shares": shared_files(&node, &c.id)? })))
}

pub async fn peer_file(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
    via_onion: Option<Extension<crate::tor::ViaOnion>>,
    body: Bytes,
) -> AppResult<axum::response::Response> {
    use axum::response::IntoResponse;
    let (c, v) = known_contact(
        &node,
        &headers,
        "/api/peer/contact/file",
        &body,
        via_onion.is_some(),
    )?;
    if !can_share(&c) {
        return Err(AppError::forbidden("no files are open for this contact"));
    }
    let file_id = field(&v, "file_id")?;
    let idx = v["idx"]
        .as_u64()
        .ok_or_else(|| AppError::bad_request("missing idx"))?;
    let hash: String = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT f.hash FROM family_contact_shares s JOIN files f ON f.file_id = s.file_id
             WHERE s.contact_id=?1 AND s.file_id=?2 AND s.enabled=1",
            params![c.id, file_id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| AppError::forbidden("this file is not open for you"))?
    };
    let bytes = crate::files::local_chunk(&node, &hash, idx)?;
    Ok((
        [(axum::http::header::CONTENT_TYPE, "application/octet-stream")],
        bytes,
    )
        .into_response())
}

// ---------- Раздача обновлений контактам ----------
// Релиз публичный и подписан владельцем проекта; контакту-другу или соседу его можно отдать.

fn trusted_for_updates(c: &Contact) -> bool {
    matches!(c.status.as_str(), "friend" | "neighbor")
}

pub async fn peer_update_offer(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
    via_onion: Option<Extension<crate::tor::ViaOnion>>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let (c, _) = known_contact(
        &node,
        &headers,
        "/api/peer/contact/update/offer",
        &body,
        via_onion.is_some(),
    )?;
    if !trusted_for_updates(&c) || !crate::update_share::contacts_enabled(&node) {
        return Err(AppError::forbidden(
            "updates are not shared with this contact",
        ));
    }
    Ok(Json(match crate::update_share::available_bundle(&node) {
        Some(b) => json!({ "available": true, "version": b.version, "size": b.asset.len() }),
        None => json!({ "available": false }),
    }))
}

pub async fn peer_update_file(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
    via_onion: Option<Extension<crate::tor::ViaOnion>>,
    body: Bytes,
) -> AppResult<axum::response::Response> {
    use axum::response::IntoResponse;
    let (c, v) = known_contact(
        &node,
        &headers,
        "/api/peer/contact/update/file",
        &body,
        via_onion.is_some(),
    )?;
    if !trusted_for_updates(&c) || !crate::update_share::contacts_enabled(&node) {
        return Err(AppError::forbidden(
            "updates are not shared with this contact",
        ));
    }
    let bundle = crate::update_share::available_bundle(&node)
        .ok_or_else(|| AppError::not_found("no verified release to share"))?;
    let bytes = match v["part"].as_str().unwrap_or("") {
        "asset" => bundle.asset,
        "manifest" => bundle.manifest,
        "signature" => bundle.signature,
        _ => return Err(AppError::bad_request("unknown file kind")),
    };
    Ok((
        [(axum::http::header::CONTENT_TYPE, "application/octet-stream")],
        bytes,
    )
        .into_response())
}

/// Предложения от контактов-друзей и соседей (для поиска обновления).
pub(crate) async fn update_offers(node: &Arc<Node>) -> Vec<Value> {
    let mut out = Vec::new();
    for c in contacts_where(node, "status IN ('friend','neighbor')") {
        // Обновление — большой файл: через Tor его не предлагаем.
        if uses_tor(node, &c) {
            continue;
        }
        let Ok(key) = key_for(node, &c) else { continue };
        let Ok(resp) = fam_post(node, &key, &c, "/api/peer/contact/update/offer", json!({})).await
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let o: Value = resp.json().await.unwrap_or_else(|_| json!({}));
        if o["available"] == true {
            out.push(json!({ "kind": "contact", "id": c.id, "name": c.name, "version": o["version"], "size": o["size"] }));
        }
    }
    out
}

pub(crate) async fn update_file(
    node: &Arc<Node>,
    contact_id: &str,
    part: &str,
) -> AppResult<Vec<u8>> {
    let c = load(node, contact_id)?.ok_or_else(|| AppError::not_found("contact not found"))?;
    if !trusted_for_updates(&c) {
        return Err(AppError::forbidden(
            "only friends and neighbors can share updates",
        ));
    }
    if uses_tor(node, &c) {
        return Err(AppError::conflict("updates are not downloaded through Tor")
            .with_code("tor_file_too_big"));
    }
    let key = key_for(node, &c)?;
    let resp = fam_post(
        node,
        &key,
        &c,
        "/api/peer/contact/update/file",
        json!({ "part": part }),
    )
    .await?;
    if !resp.status().is_success() {
        return Err(AppError::new(
            axum::http::StatusCode::BAD_GATEWAY,
            "contact refused or has no release to share",
        ));
    }
    Ok(resp
        .bytes()
        .await
        .map_err(|e| AppError::internal(format!("download failed: {e}")))?
        .to_vec())
}

/// Подписанный статус релизов: контакту-другу отдаём то, что проверено и сохранено у нас.
pub async fn peer_update_status(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
    via_onion: Option<Extension<crate::tor::ViaOnion>>,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let (c, _) = known_contact(
        &node,
        &headers,
        "/api/peer/contact/update/status",
        &body,
        via_onion.is_some(),
    )?;
    if !trusted_for_updates(&c) || !crate::update_share::contacts_enabled(&node) {
        return Err(AppError::forbidden(
            "updates are not shared with this contact",
        ));
    }
    let (b, s) = crate::status::cached_pair(&node)
        .ok_or_else(|| AppError::not_found("no release status yet"))?;
    Ok(Json(json!({ "status": b, "signature": s })))
}

/// Статусы релизов от контактов-друзей: (файл, подпись, источник). Подпись проверяется при приёме.
pub(crate) async fn status_from_contacts(node: &Arc<Node>) -> Vec<(Vec<u8>, Vec<u8>, String)> {
    let mut out = Vec::new();
    for c in contacts_where(node, "status IN ('friend','neighbor')") {
        let Ok(key) = key_for(node, &c) else { continue };
        let Ok(resp) = fam_post(node, &key, &c, "/api/peer/contact/update/status", json!({})).await
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let v: Value = resp.json().await.unwrap_or_else(|_| json!({}));
        if let (Some(b), Some(s)) = (v["status"].as_str(), v["signature"].as_str()) {
            out.push((
                b.as_bytes().to_vec(),
                s.as_bytes().to_vec(),
                format!("contact:{}", c.name),
            ));
        }
    }
    out
}

#[cfg(test)]
mod address_tests {
    #[test]
    fn contact_addresses_must_be_plain_node_urls() {
        let v = serde_json::json!({"addresses": [
            "http://192.168.1.2:4061/", "httpfoo", "http://u@h", "http://127.0.0.1/a?b="
        ]});
        assert_eq!(super::addresses_of(&v), ["http://192.168.1.2:4061"]);
    }
}

#[cfg(test)]
#[path = "contact_route_tests.rs"]
mod route_tests;
