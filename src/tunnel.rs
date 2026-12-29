//! Посредник внутри семьи: ступень 3 «лесенки связи» (docs/plans/work-split-2026-12-21.md).
//!
//! Устройство семьи с достижимым адресом (например, VPS или ПК с пробросом порта) может быть «хабом».
//! Устройства за NAT сами подключаются к хабу исходящим запросом (долгий опрос) и забирают у него
//! запросы контактов, которые хаб получил на адрес `http://хаб/t/<id устройства>/…`.
//! Контакт ничего не знает про туннель: этот адрес просто лежит в его списке адресов семьи.
//!
//! Что видит хаб: запросы контактов (подписаны ключом семьи, но не зашифрованы; при включённом TLS между
//! узлами канал закрыт). Хаб — устройство вашей семьи, поэтому доверенное. Через туннель идут только
//! пути `/api/peer/contact/…`: синхронизация между устройствами всегда прямая.
//! Обе стороны выключены по умолчанию (`tunnel_hub`, `tunnel_client`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{oneshot, Notify};
use tower::ServiceExt;

use crate::db::Node;
use crate::error::{AppError, AppResult};
use crate::sync::{
    signed_post_json, signed_post_json_to, verify_peer_request, HEADER_DEVICE, HEADER_NONCE,
    HEADER_SIGNATURE, HEADER_TIMESTAMP,
};

const HUB_SETTING: &str = "tunnel_hub";
const CLIENT_SETTING: &str = "tunnel_client";
const HUB_CONTACTS_SETTING: &str = "tunnel_hub_contacts";
const ALLOWED_PREFIX: &str = "/api/peer/contact/";
const POLL_WAIT_SECS: u64 = 20;
const SLOT_FRESH_SECS: u64 = 45;
const JOB_WAIT_SECS: u64 = 25;
const MAX_BODY: usize = 16 * 1024 * 1024;
const FORWARDED_HEADERS: [&str; 7] = [
    HEADER_DEVICE,
    HEADER_TIMESTAMP,
    HEADER_NONCE,
    HEADER_SIGNATURE,
    "content-type",
    crate::contact_enc::HEADER_ENC,
    crate::contact_enc::HEADER_RECIPIENT,
];

#[derive(Default)]
pub struct TunnelState {
    hub: Mutex<Hub>,
    client: Mutex<Client>,
}

#[derive(Default)]
struct Hub {
    slots: HashMap<String, Slot>,
    waiting: HashMap<String, (String, oneshot::Sender<Reply>)>,
}

struct Slot {
    name: String,
    jobs: VecDeque<Job>,
    last_seen: Instant,
    notify: Arc<Notify>,
}

/// Сколько пересылаемых запросов может ждать одно устройство.
const MAX_QUEUED_JOBS: usize = 32;

#[derive(Default)]
struct Client {
    running: HashSet<String>,
    /// id хаба -> (адрес хаба, когда последний раз отвечал).
    connected: HashMap<String, (String, Instant)>,
    /// Посредники из друзей и соседей: id контакта -> (наш адрес на нём, когда последний раз отвечал).
    contact_hubs: HashMap<String, (String, Instant)>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Job {
    id: String,
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: String,
}

#[derive(Serialize, Deserialize)]
struct Reply {
    status: u16,
    content_type: String,
    body: String,
    /// Ответ зашифрован ключом двух семей (посредник его не читает).
    #[serde(default)]
    enc: bool,
}

fn flag(node: &Node, key: &str) -> bool {
    matches!(node.get_setting(key), Ok(Some(v)) if v == "1")
}

pub fn hub_enabled(node: &Node) -> bool {
    flag(node, HUB_SETTING)
}

pub fn hub_contacts_enabled(node: &Node) -> bool {
    flag(node, HUB_CONTACTS_SETTING)
}

pub fn client_enabled(node: &Node) -> bool {
    flag(node, CLIENT_SETTING)
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn unb64(s: &str) -> AppResult<Vec<u8>> {
    base64::engine::general_purpose::STANDARD
        .decode(s)
        .map_err(|_| AppError::bad_request("bad base64"))
}

// ---------- Адреса для контактов ----------

/// Дополнительные адреса семьи через туннель (после прямых адресов).
pub fn addresses(node: &Node) -> Vec<String> {
    let mut out = Vec::new();
    // Мы за NAT и подключены к хабу: хаб отвечает контактам за нас.
    {
        let me = node.identity().device_id;
        let client = node.tunnel.client.lock().expect("tunnel lock");
        for (addr, seen) in client.connected.values() {
            if seen.elapsed() < Duration::from_secs(SLOT_FRESH_SECS + 30) {
                out.push(format!("{}/t/{me}", addr.trim_end_matches('/')));
            }
        }
    }
    // Подключены к посреднику из друзей или соседей.
    {
        let client = node.tunnel.client.lock().expect("tunnel lock");
        for (addr, seen) in client.contact_hubs.values() {
            if seen.elapsed() < Duration::from_secs(SLOT_FRESH_SECS + 30) {
                out.push(addr.clone());
            }
        }
    }
    // Мы хаб: отвечаем за подключённых к нам устройства по своим внешним адресам.
    if hub_enabled(node) || hub_contacts_enabled(node) {
        let mut bases = vec![node.advertise_url().trim_end_matches('/').to_string()];
        bases.extend(crate::reach::extra_addresses(node));
        let hub = node.tunnel.hub.lock().expect("tunnel lock");
        for (id, slot) in &hub.slots {
            if slot.last_seen.elapsed() < Duration::from_secs(SLOT_FRESH_SECS) {
                for b in &bases {
                    out.push(format!("{b}/t/{id}"));
                }
            }
        }
    }
    out
}

/// Живые связи через посредника с давностью последнего ответа в секундах (для карты сети; адреса не отдаются).
#[derive(Clone, Debug, Default)]
pub struct Links {
    /// Этот узел — посредник: кто сейчас забирает у него запросы. Ключ — device_id устройства семьи или
    /// `c-<contact_id>` для друга/соседа.
    pub hub_slots: Vec<(String, i64)>,
    /// Посредники семьи, к которым подключён этот узел: device_id.
    pub hubs: Vec<(String, i64)>,
    /// Посредники из друзей и соседей, к которым подключён этот узел: contact_id.
    pub contact_hubs: Vec<(String, i64)>,
}

/// Связи через посредника, свежие по тем же правилам, что и [`status`].
pub fn links(node: &Node) -> Links {
    let hub = node.tunnel.hub.lock().expect("tunnel lock");
    let client = node.tunnel.client.lock().expect("tunnel lock");
    let fresh = |seen: &Instant, limit: u64| {
        (seen.elapsed() < Duration::from_secs(limit)).then(|| seen.elapsed().as_secs() as i64)
    };
    Links {
        hub_slots: hub
            .slots
            .iter()
            .filter_map(|(id, s)| Some((id.clone(), fresh(&s.last_seen, SLOT_FRESH_SECS)?)))
            .collect(),
        hubs: client
            .connected
            .iter()
            .filter_map(|(id, (_, seen))| Some((id.clone(), fresh(seen, SLOT_FRESH_SECS + 30)?)))
            .collect(),
        contact_hubs: client
            .contact_hubs
            .iter()
            .filter_map(|(id, (_, seen))| Some((id.clone(), fresh(seen, SLOT_FRESH_SECS + 30)?)))
            .collect(),
    }
}

/// Только для тестов: отметить живые связи через посредника (без настоящего долгого опроса).
#[cfg(test)]
pub(crate) fn test_mark_links(
    node: &Node,
    hub_slot: Option<(&str, &str)>,
    hub: Option<&str>,
    contact_hub: Option<&str>,
) {
    if let Some((key, name)) = hub_slot {
        node.tunnel.hub.lock().unwrap().slots.insert(
            key.to_string(),
            Slot {
                name: name.to_string(),
                jobs: VecDeque::new(),
                last_seen: Instant::now(),
                notify: Arc::new(Notify::new()),
            },
        );
    }
    let mut c = node.tunnel.client.lock().unwrap();
    if let Some(id) = hub {
        c.connected.insert(
            id.to_string(),
            ("http://192.168.1.77:4000".into(), Instant::now()),
        );
    }
    if let Some(id) = contact_hub {
        c.contact_hubs.insert(
            id.to_string(),
            ("http://203.0.113.9:4000/t/slot".into(), Instant::now()),
        );
    }
}

pub fn status(node: &Node) -> Value {
    let hub = node.tunnel.hub.lock().expect("tunnel lock");
    let client = node.tunnel.client.lock().expect("tunnel lock");
    let devices: Vec<Value> = hub
        .slots
        .iter()
        .filter(|(_, s)| s.last_seen.elapsed() < Duration::from_secs(SLOT_FRESH_SECS))
        .map(|(id, s)| json!({ "device_id": id, "name": s.name }))
        .collect();
    let contact_hubs: Vec<String> = client
        .contact_hubs
        .iter()
        .filter(|(_, (_, seen))| seen.elapsed() < Duration::from_secs(SLOT_FRESH_SECS + 30))
        .map(|(id, _)| id.clone())
        .collect();
    let hubs: Vec<Value> = client
        .connected
        .iter()
        .filter(|(_, (_, seen))| seen.elapsed() < Duration::from_secs(SLOT_FRESH_SECS + 30))
        .map(|(id, (addr, _))| json!({ "device_id": id, "address": addr }))
        .collect();
    json!({
        "hub_enabled": hub_enabled(node),
        "client_enabled": client_enabled(node),
        "hub_devices": devices,
        "connected_hubs": hubs,
        "hub_contacts_enabled": hub_contacts_enabled(node),
        "connected_contact_hubs": contact_hubs,
    })
}

pub async fn set_enabled(
    node: &Arc<Node>,
    hub: Option<bool>,
    hub_contacts: Option<bool>,
    client: Option<bool>,
) -> AppResult<Value> {
    if let Some(h) = hub_contacts {
        node.set_setting(HUB_CONTACTS_SETTING, if h { "1" } else { "0" })?;
    }
    if let Some(h) = hub {
        node.set_setting(HUB_SETTING, if h { "1" } else { "0" })?;
    }
    if matches!(hub, Some(false)) || matches!(hub_contacts, Some(false)) {
        // Отключённая роль отпускает своих подопечных; оставшаяся подключится заново за минуту.
        let mut st = node.tunnel.hub.lock().expect("tunnel lock");
        st.slots.clear();
        st.waiting.clear();
    }
    if let Some(c) = client {
        node.set_setting(CLIENT_SETTING, if c { "1" } else { "0" })?;
        if c {
            maintenance(node).await;
        } else {
            let mut c = node.tunnel.client.lock().expect("tunnel lock");
            c.connected.clear();
            c.contact_hubs.clear();
        }
    }
    Ok(status(node))
}

// ---------- Хаб ----------

/// Устройство семьи забирает у хаба очередной запрос контакта (долгий опрос).
pub async fn peer_poll(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let auth = verify_peer_request(&node, &headers, "POST", "/api/peer/tunnel/poll", &body)?;
    if !hub_enabled(&node) {
        return Err(AppError::forbidden("this device is not a family relay"));
    }
    Ok(do_poll(&node, auth.device_id, auth.name).await)
}

/// Друг или сосед забирает запросы контактов своей семьи (общий ключ семьи, поэтому очередь одна на семью).
pub async fn contact_poll(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let (id, name) = crate::contacts::authenticate_relay_user(
        &node,
        &headers,
        "/api/peer/tunnel/contact/poll",
        &body,
    )?;
    if !hub_contacts_enabled(&node) {
        return Err(AppError::forbidden(
            "this device does not relay for friends and neighbors",
        ));
    }
    Ok(do_poll(&node, format!("c-{id}"), name).await)
}

async fn do_poll(node: &Arc<Node>, slot_key: String, name: String) -> Json<Value> {
    let (notify, fresh) = {
        let mut hub = node.tunnel.hub.lock().expect("tunnel lock");
        let fresh = !hub.slots.contains_key(&slot_key);
        let slot = hub.slots.entry(slot_key.clone()).or_insert_with(|| Slot {
            name,
            jobs: VecDeque::new(),
            last_seen: Instant::now(),
            notify: Arc::new(Notify::new()),
        });
        slot.last_seen = Instant::now();
        (Arc::clone(&slot.notify), fresh)
    };
    // Первое подключение подтверждаем сразу, чтобы устройство увидело, что хаб его принял.
    if fresh {
        return Json(json!({ "job": null, "slot": slot_key }));
    }
    let deadline = Instant::now() + Duration::from_secs(POLL_WAIT_SECS);
    loop {
        {
            let mut hub = node.tunnel.hub.lock().expect("tunnel lock");
            if let Some(slot) = hub.slots.get_mut(&slot_key) {
                slot.last_seen = Instant::now();
                if let Some(job) = slot.jobs.pop_front() {
                    return Json(json!({ "job": job, "slot": slot_key }));
                }
            }
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || tokio::time::timeout(left, notify.notified()).await.is_err() {
            return Json(json!({ "job": null, "slot": slot_key }));
        }
    }
}

/// Устройство возвращает ответ на запрос контакта.
pub async fn peer_reply(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let auth = verify_peer_request(&node, &headers, "POST", "/api/peer/tunnel/reply", &body)?;
    accept_reply(&node, &auth.device_id, &body)
}

pub async fn contact_reply(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
    body: Bytes,
) -> AppResult<Json<Value>> {
    let (id, _) = crate::contacts::authenticate_relay_user(
        &node,
        &headers,
        "/api/peer/tunnel/contact/reply",
        &body,
    )?;
    accept_reply(&node, &format!("c-{id}"), &body)
}

fn accept_reply(node: &Arc<Node>, owner_key: &str, body: &[u8]) -> AppResult<Json<Value>> {
    #[derive(Deserialize)]
    struct In {
        id: String,
        #[serde(flatten)]
        reply: Reply,
    }
    let input: In = serde_json::from_slice(body)?;
    let sender = {
        let mut hub = node.tunnel.hub.lock().expect("tunnel lock");
        match hub.waiting.get(&input.id) {
            Some((owner, _)) if owner == owner_key => {
                hub.waiting.remove(&input.id).map(|(_, tx)| tx)
            }
            _ => None,
        }
    };
    if let Some(tx) = sender {
        let _ = tx.send(input.reply);
    }
    Ok(Json(json!({ "ok": true })))
}

/// Входящий запрос контакта на адрес `/t/<id устройства>/…`: передаём устройству и ждём ответ.
pub async fn forward(
    State(node): State<Arc<Node>>,
    Path((device_id, rest)): Path<(String, String)>,
    req: Request,
) -> Response {
    if !hub_enabled(&node) && !hub_contacts_enabled(&node) {
        return AppError::not_found("not found").into_response();
    }
    let path = format!("/{rest}");
    if !path.starts_with(ALLOWED_PREFIX) {
        return AppError::forbidden("this path is not available through the relay").into_response();
    }
    let method = req.method().to_string();
    let query = req
        .uri()
        .query()
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    let mut fwd_headers = Vec::new();
    for name in FORWARDED_HEADERS {
        if let Some(v) = req.headers().get(name).and_then(|v| v.to_str().ok()) {
            fwd_headers.push((name.to_string(), v.to_string()));
        }
    }
    let body = match axum::body::to_bytes(req.into_body(), MAX_BODY).await {
        Ok(b) => b,
        Err(_) => return AppError::bad_request("body is too large").into_response(),
    };
    let job_id = uuid::Uuid::new_v4().to_string();
    let (tx, rx) = oneshot::channel();
    {
        let mut hub = node.tunnel.hub.lock().expect("tunnel lock");
        let Some(slot) = hub.slots.get_mut(&device_id) else {
            return AppError::new(
                StatusCode::BAD_GATEWAY,
                "device is not connected to this relay",
            )
            .into_response();
        };
        if slot.last_seen.elapsed() > Duration::from_secs(SLOT_FRESH_SECS) {
            return AppError::new(
                StatusCode::BAD_GATEWAY,
                "device is not connected to this relay",
            )
            .into_response();
        }
        if slot.jobs.len() >= MAX_QUEUED_JOBS {
            return AppError::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "relay queue for this device is full",
            )
            .into_response();
        }
        slot.jobs.push_back(Job {
            id: job_id.clone(),
            method,
            path: format!("{path}{query}"),
            headers: fwd_headers,
            body: b64(&body),
        });
        slot.notify.notify_one();
        hub.waiting.insert(job_id.clone(), (device_id, tx));
    }
    let result = tokio::time::timeout(Duration::from_secs(JOB_WAIT_SECS), rx).await;
    node.tunnel
        .hub
        .lock()
        .expect("tunnel lock")
        .waiting
        .remove(&job_id);
    match result {
        Ok(Ok(reply)) => {
            let bytes = unb64(&reply.body).unwrap_or_default();
            let status = StatusCode::from_u16(reply.status).unwrap_or(StatusCode::BAD_GATEWAY);
            let mut res = (status, bytes).into_response();
            if let Ok(v) = reply.content_type.parse() {
                res.headers_mut()
                    .insert(axum::http::header::CONTENT_TYPE, v);
            }
            if reply.enc {
                res.headers_mut().insert(
                    crate::contact_enc::HEADER_ENC,
                    axum::http::HeaderValue::from_static("1"),
                );
            }
            res
        }
        _ => AppError::new(
            StatusCode::GATEWAY_TIMEOUT,
            "device did not answer through the relay",
        )
        .into_response(),
    }
}

// ---------- Устройство за NAT ----------

/// Раз в минуту: подключиться ко всем семейным устройствам, которые могут быть хабами.
pub async fn maintenance(node: &Arc<Node>) {
    if !client_enabled(node) {
        return;
    }
    for (cid, addrs) in crate::contacts::relay_candidates(node) {
        let key = format!("contact:{cid}");
        let start = node
            .tunnel
            .client
            .lock()
            .expect("tunnel lock")
            .running
            .insert(key.clone());
        if start {
            let node = Arc::clone(node);
            tokio::spawn(async move {
                poll_contact_hub(&node, &cid, &addrs).await;
                let mut c = node.tunnel.client.lock().expect("tunnel lock");
                c.running.remove(&key);
                c.contact_hubs.remove(&cid);
            });
        }
    }
    let me = node.identity().device_id;
    let hubs: Vec<(String, String)> = {
        let conn = node.db.lock().expect("db lock");
        let Ok(mut stmt) = conn.prepare(
            "SELECT device_id, address FROM devices WHERE status='active' AND device_id<>?1 AND address IS NOT NULL AND address<>''",
        ) else {
            return;
        };
        let rows = stmt.query_map([&me], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        });
        match rows {
            Ok(r) => r.flatten().collect(),
            Err(_) => return,
        }
    };
    for (id, addr) in hubs {
        let start = node
            .tunnel
            .client
            .lock()
            .expect("tunnel lock")
            .running
            .insert(id.clone());
        if start {
            let node = Arc::clone(node);
            tokio::spawn(async move {
                poll_hub(&node, &id, &addr).await;
                let mut c = node.tunnel.client.lock().expect("tunnel lock");
                c.running.remove(&id);
                c.connected.remove(&id);
            });
        }
    }
}

async fn poll_hub(node: &Arc<Node>, hub_id: &str, hub_addr: &str) {
    let base = hub_addr.trim_end_matches('/').to_string();
    let mut pause = Duration::from_millis(500);
    while client_enabled(node) {
        // Получатель в подписи: другое устройство семьи, получившее этот опрос, не заберёт им запросы у третьего.
        let url = format!("{base}/api/peer/tunnel/poll");
        let resp = match signed_post_json_to(node, &url, hub_id, json!({})).await {
            Ok(r) if r.status().is_success() => {
                pause = Duration::from_millis(500);
                r
            }
            // Временный сбой (сеть, рестарт хаба): подождать и попробовать снова.
            _ => {
                tokio::time::sleep(pause).await;
                pause = (pause * 2).min(Duration::from_secs(30));
                continue;
            }
        };
        node.tunnel
            .client
            .lock()
            .expect("tunnel lock")
            .connected
            .insert(hub_id.to_string(), (base.clone(), Instant::now()));
        let Ok(v) = resp.json::<Value>().await else {
            return;
        };
        if v["job"].is_null() {
            continue;
        }
        let Ok(job) = serde_json::from_value::<Job>(v["job"].clone()) else {
            continue;
        };
        let node2 = Arc::clone(node);
        let base2 = base.clone();
        tokio::spawn(async move {
            let reply = run_job(&node2, &job).await;
            let body = json!({ "id": job.id, "status": reply.status, "content_type": reply.content_type, "body": reply.body, "enc": reply.enc });
            let _ = signed_post_json(&node2, &format!("{base2}/api/peer/tunnel/reply"), body).await;
        });
    }
}

/// Опрос посредника из друзей или соседей: пробуем его адреса по очереди, остаёмся на первом ответившем.
async fn poll_contact_hub(node: &Arc<Node>, contact_id: &str, addresses: &[String]) {
    for base in addresses {
        let base = base.trim_end_matches('/').to_string();
        let mut connected_once = false;
        while client_enabled(node) {
            let poll = crate::contacts::post_to(
                node,
                contact_id,
                &base,
                "/api/peer/tunnel/contact/poll",
                json!({}),
                Some(POLL_WAIT_SECS + 10),
            )
            .await;
            let resp = match poll {
                Ok(r) if r.status().is_success() => r,
                _ => break,
            };
            let Ok(v) = resp.json::<Value>().await else {
                return;
            };
            connected_once = true;
            if let Some(slot) = v["slot"].as_str() {
                node.tunnel
                    .client
                    .lock()
                    .expect("tunnel lock")
                    .contact_hubs
                    .insert(
                        contact_id.to_string(),
                        (format!("{base}/t/{slot}"), Instant::now()),
                    );
            }
            if v["job"].is_null() {
                continue;
            }
            let Ok(job) = serde_json::from_value::<Job>(v["job"].clone()) else {
                continue;
            };
            let node2 = Arc::clone(node);
            let base2 = base.clone();
            let cid = contact_id.to_string();
            tokio::spawn(async move {
                let reply = run_job(&node2, &job).await;
                let body = json!({ "id": job.id, "status": reply.status, "content_type": reply.content_type, "body": reply.body, "enc": reply.enc });
                let _ = crate::contacts::post_to(
                    &node2,
                    &cid,
                    &base2,
                    "/api/peer/tunnel/contact/reply",
                    body,
                    None,
                )
                .await;
            });
        }
        if connected_once {
            return; // был подключён и потерял связь: переподключится при следующей проверке
        }
    }
}

/// Выполняет запрос контакта своим же peer API (без сети), только по разрешённым путям.
async fn run_job(node: &Arc<Node>, job: &Job) -> Reply {
    let fail = |status: u16, msg: &str| Reply {
        status,
        content_type: "application/json".into(),
        body: b64(json!({ "error": msg }).to_string().as_bytes()),
        enc: false,
    };
    let path_only = job.path.split('?').next().unwrap_or("");
    if !path_only.starts_with(ALLOWED_PREFIX) || job.method != "POST" {
        return fail(403, "this path is not available through the relay");
    }
    let Ok(body) = unb64(&job.body) else {
        return fail(400, "bad body");
    };
    let mut builder = axum::http::Request::builder()
        .method(job.method.as_str())
        .uri(&job.path);
    for (k, v) in &job.headers {
        if FORWARDED_HEADERS.contains(&k.as_str()) {
            builder = builder.header(k.as_str(), v.as_str());
        }
    }
    let Ok(req) = builder.body(axum::body::Body::from(body)) else {
        return fail(400, "bad request");
    };
    let resp = match crate::api::peer_router(Arc::clone(node)).oneshot(req).await {
        Ok(r) => r,
        Err(never) => match never {},
    };
    let status = resp.status().as_u16();
    let enc = resp
        .headers()
        .get(crate::contact_enc::HEADER_ENC)
        .and_then(|v| v.to_str().ok())
        == Some("1");
    let content_type = resp
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_string();
    match axum::body::to_bytes(resp.into_body(), MAX_BODY * 2).await {
        Ok(bytes) => Reply {
            status,
            content_type,
            body: b64(&bytes),
            enc,
        },
        Err(_) => fail(502, "answer is too large"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trip_and_bad_input() {
        assert_eq!(unb64(&b64(b"hello")).unwrap(), b"hello");
        assert!(unb64("***").is_err());
    }

    fn test_node(dir: &std::path::Path) -> std::sync::Arc<crate::db::Node> {
        crate::db::Node::open(crate::NodeConfig {
            data_dir: dir.to_path_buf(),
            node_name: "T".into(),
            local_port: 0,
            peer_port: 4061,
            advertise_url: Some("http://192.168.1.5:4061".into()),
        })
        .unwrap()
    }

    #[tokio::test]
    async fn relay_queue_is_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let node = test_node(dir.path());
        node.set_setting(HUB_SETTING, "1").unwrap();
        assert!(hub_enabled(&node));
        let job = || Job {
            id: "j".into(),
            method: "POST".into(),
            path: "/api/peer/contact/file".into(),
            headers: Vec::new(),
            body: String::new(),
        };
        node.tunnel.hub.lock().unwrap().slots.insert(
            "d".into(),
            Slot {
                name: "d".into(),
                jobs: (0..MAX_QUEUED_JOBS).map(|_| job()).collect(),
                last_seen: Instant::now(),
                notify: Arc::new(Notify::new()),
            },
        );
        let request = Request::builder()
            .method("POST")
            .body(axum::body::Body::empty())
            .unwrap();
        let response = forward(
            State(Arc::clone(&node)),
            Path(("d".to_string(), "api/peer/contact/file".to_string())),
            request,
        )
        .await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[test]
    fn only_contact_paths_are_allowed() {
        assert!("/api/peer/contact/file".starts_with(ALLOWED_PREFIX));
        assert!(!"/api/peer/sync/pull".starts_with(ALLOWED_PREFIX));
    }
}
