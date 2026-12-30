//! Запросы проводника к другому устройству семьи: только подписанные, в домашней сети только по TLS. Если файлы через
//! интернет на этом устройстве разрешены, а дома устройство не нашлось — по соединению [`internet`].

use super::fsops::{refused, Chunk};
use super::host::{HEADER_MTIME, HEADER_SIZE};
use super::CHUNK;
use crate::crypto;
use crate::db::Node;
use crate::error::{AppError, AppResult};
use crate::remote::internet::{self, Service};
use crate::remote::{client as remote, files, store, wire};
use axum::http::StatusCode;
use rusqlite::{params, OptionalExtension};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Ответ JSON (список папки) не больше.
const MAX_JSON: usize = 24 * 1024 * 1024;
/// Паузы, когда отдающий отвечает «слишком часто».
const RETRY_MS: [u64; 6] = [100, 300, 700, 1500, 3000, 6000];

/// Сколько ждать ответа по домашнему адресу, если можно попробовать и через интернет.
const HOME_WAIT: Duration = Duration::from_secs(4);
/// Столько помнится, каким путём отвечает устройство.
const ROUTE_KEEP: Duration = Duration::from_secs(300);

/// Каким путём отвечает устройство.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Home,
    Internet,
}

#[derive(Debug, Clone)]
pub struct Peer {
    pub device_id: String,
    public_key: String,
    /// Адрес в домашней сети; `None` — его нет, остаётся интернет.
    base: Option<String>,
}

/// Устройство, к которому можно обратиться: действующее, не отозванное, с IP-адресом из домашней сети — или любое
/// действующее, если файлы через интернет разрешены.
pub fn peer(node: &Node, device_id: &str) -> AppResult<Peer> {
    let network = node.network_id().unwrap_or_default();
    let row: Option<(String, String)> = {
        let conn = node.db.lock().expect("db lock");
        let row = conn
            .query_row(
                "SELECT public_key, COALESCE(address, '') FROM devices
                 WHERE device_id=?1 AND network_id=?2 AND status='active'",
                params![device_id, network],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        row.filter(|_| !crate::family_keys::is_revoked(&conn, device_id))
    };
    let (public_key, address) = row.ok_or_else(|| AppError::not_found("device not found"))?;
    // Номер устройства идёт в адрес запроса: только буквы, цифры и дефис.
    if !device_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(refused("explorer_unreachable"));
    }
    let base = match home_base(node, &address) {
        Ok(base) => Some(base),
        Err(_) if internet::files_enabled(node) => None,
        Err(e) => return Err(e),
    };
    Ok(Peer {
        device_id: device_id.to_string(),
        public_key,
        base,
    })
}

/// Адрес устройства в домашней сети.
fn home_base(node: &Node, address: &str) -> AppResult<String> {
    let base = address.trim_end_matches('/').to_string();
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
    Ok(base)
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
        "explorer_internet_off_there",
        "explorer_password",
        "explorer_no_password_there",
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

/// Удачный ответ.
struct Reply {
    size: Option<i64>,
    mtime: Option<i64>,
    body: Vec<u8>,
}

/// Запрос. `again` — его можно выполнить дважды: после обрыва он повторяется.
struct Ask<'a> {
    op: &'a str,
    body: Vec<u8>,
    /// Ответ не больше.
    limit: usize,
    again: bool,
}

async fn at_home(node: &Node, base: &str, peer: &Peer, ask: &Ask<'_>) -> AppResult<Reply> {
    let url = format!("{base}{}{}/{}", super::PEER_PREFIX, peer.device_id, ask.op);
    let mut waits = RETRY_MS.iter();
    loop {
        let response = crate::sync::signed_post_tls_bytes(node, &url, ask.body.clone())
            .await
            .map_err(|_| refused("explorer_unreachable"))?
            .ok_or_else(|| refused("explorer_no_tls"))?;
        let status = response.status();
        if status.is_success() {
            let header = |name: &str| {
                response
                    .headers()
                    .get(name)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<i64>().ok())
            };
            let (size, mtime) = (header(HEADER_SIZE), header(HEADER_MTIME));
            let body = body_of(response, ask.limit).await?;
            return Ok(Reply { size, mtime, body });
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

/// Через интернет. Если там ждут пароль доступа, а он сохранён на этом компьютере, вводим его сами.
async fn online(node: &Arc<Node>, peer: &Peer, ask: &Ask<'_>) -> AppResult<Reply> {
    let asked = Instant::now();
    match ask_online(node, peer, ask).await {
        Err(e) if e.code == Some("explorer_password") => {
            if unlock_saved(node, peer, asked).await? {
                ask_online(node, peer, ask).await
            } else {
                Err(e)
            }
        }
        reply => reply,
    }
}

/// Сохранённый пароль. Несколько запросов сразу вводят его один раз; неверный забывается.
async fn unlock_saved(node: &Arc<Node>, peer: &Peer, asked: Instant) -> AppResult<bool> {
    let mut unlocked = node.explorer.unlocked.lock().await;
    if unlocked.get(&peer.device_id).is_some_and(|at| *at > asked) {
        return Ok(true);
    }
    let Some(password) = remote::saved_password(node, &peer.device_id, &peer.public_key)? else {
        return Ok(false);
    };
    let reply = enter(node, peer, &password).await?;
    if reply.ok {
        unlocked.insert(peer.device_id.clone(), Instant::now());
    } else if reply.error == "remote_password_wrong" {
        store::forget_secret(node, &peer.device_id)?;
    }
    Ok(reply.ok)
}

/// Набранный пароль доступа того устройства. Отказ по паролю — `ok: false` с причиной и паузой.
pub async fn unlock(
    node: &Arc<Node>,
    peer: &Peer,
    password: &str,
    remember: bool,
) -> AppResult<files::Reply> {
    if password.chars().count() > crate::remote::host::MAX_PASSWORD {
        return Err(AppError::bad_request("password is too long"));
    }
    let mut unlocked = node.explorer.unlocked.lock().await;
    let reply = enter(node, peer, password).await?;
    if reply.ok {
        unlocked.insert(peer.device_id.clone(), Instant::now());
        remote::keep_password(node, &peer.device_id, &peer.public_key, password, remember)?;
    }
    Ok(reply)
}

/// Передаёт пароль по каналу, ключи которого подписало именно то устройство (как при открытии сеанса экрана).
async fn enter(node: &Arc<Node>, peer: &Peer, password: &str) -> AppResult<files::Reply> {
    let handshake = || refused("explorer_refused");
    let mine = wire::ephemeral()?;
    let public = mine.public.clone();
    let ask = |op, body, again| Ask {
        op,
        body,
        limit: 64 * 1024,
        again,
    };
    let hello = serde_json::to_vec(&json!({ "v": 1, "eph": public }))?;
    let hello = ask_online(node, peer, &ask("hello", hello, true)).await?;
    let hello: Value = serde_json::from_slice(&hello.body).map_err(|_| handshake())?;
    let field = |name: &str| hello[name].as_str().unwrap_or_default();
    let transcript = wire::files_transcript(
        &node.network_id().unwrap_or_default(),
        &node.identity().device_id,
        &peer.device_id,
        field("sid"),
        &public,
        field("eph"),
    );
    // Подпись ключом именно этого устройства: пароль никому другому не уйдёт.
    if !crypto::verify(&peer.public_key, transcript.as_bytes(), field("sig")) {
        return Err(handshake());
    }
    let keys = wire::derive(mine, field("eph"), field("sid"), &transcript)?;
    let sealed = keys.seal_to_host(wire::OPEN, 1, password.as_bytes().to_vec())?;
    let body = serde_json::to_vec(&files::Unlock {
        sid: field("sid").to_string(),
        r#box: crypto::b64_encode(&sealed),
    })?;
    // Не повторяется: каждая попытка на счету.
    let answer = ask_online(node, peer, &ask("unlock", body, false)).await?;
    let answer: Value = serde_json::from_slice(&answer.body).map_err(|_| handshake())?;
    let sealed = crypto::b64_decode(answer["box"].as_str().unwrap_or_default())?;
    let reply = keys.open_from_host(wire::OPEN, 1, &sealed)?;
    serde_json::from_slice(&reply).map_err(|_| handshake())
}

async fn ask_online(node: &Arc<Node>, peer: &Peer, ask: &Ask<'_>) -> AppResult<Reply> {
    if !internet::files_enabled(node) {
        return Err(refused("explorer_internet_off"));
    }
    let path = format!("{}{}/{}", super::PEER_PREFIX, peer.device_id, ask.op);
    let answer = internet::request(
        node,
        internet::Call {
            service: Service::Files,
            public_key: &peer.public_key,
            to: &peer.device_id,
            path: &path,
            body: &ask.body,
            again: ask.again,
        },
    )
    .await
    .map_err(|e| {
        refused(match e.code {
            Some("remote_internet_closed") => "explorer_internet_closed",
            Some("remote_internet_off") => "explorer_internet_off",
            Some("remote_internet_failed") => "explorer_internet_failed",
            _ => "explorer_internet_unreachable",
        })
    })?;
    if !answer.status.is_success() {
        return Err(remote_error(answer.status, &answer.body));
    }
    if answer.body.len() > ask.limit {
        return Err(refused("explorer_io"));
    }
    Ok(Reply {
        size: answer.size,
        mtime: answer.mtime,
        body: answer.body,
    })
}

/// По домашнему адресу не нашли само устройство: никто не ответил или ответил кто-то другой (в чужой сети этот адрес
/// бывает занят).
fn not_him(e: &AppError) -> bool {
    matches!(
        e.code,
        Some("explorer_unreachable" | "explorer_no_tls" | "explorer_old" | "explorer_refused")
    )
}

fn known(node: &Node, device_id: &str) -> Option<Link> {
    let routes = node.explorer.routes.lock().expect("explorer routes lock");
    routes
        .get(device_id)
        .filter(|(_, at)| at.elapsed() < ROUTE_KEEP)
        .map(|(link, _)| *link)
}

fn forget(node: &Node, device_id: &str) {
    let mut routes = node.explorer.routes.lock().expect("explorer routes lock");
    routes.remove(device_id);
}

/// Каким путём обращаться: дома, а если там устройство не нашлось и файлы через интернет разрешены — через интернет.
async fn route(node: &Arc<Node>, peer: &Peer) -> Link {
    if !internet::files_enabled(node) {
        return Link::Home;
    }
    let Some(base) = &peer.base else {
        return Link::Internet;
    };
    if let Some(link) = known(node, &peer.device_id) {
        return link;
    }
    // Маленьким запросом: большой мог бы не уложиться в срок и дома.
    let ask = Ask {
        op: "roots",
        body: b"{}".to_vec(),
        limit: MAX_JSON,
        again: true,
    };
    let link = match tokio::time::timeout(HOME_WAIT, at_home(node, base, peer, &ask)).await {
        Ok(Err(e)) if not_him(&e) => Link::Internet,
        Ok(_) => Link::Home,
        Err(_) => Link::Internet,
    };
    let mut routes = node.explorer.routes.lock().expect("explorer routes lock");
    routes.insert(peer.device_id.clone(), (link, Instant::now()));
    link
}

async fn send(node: &Arc<Node>, peer: &Peer, ask: Ask<'_>) -> AppResult<Reply> {
    let home = match (route(node, peer).await, &peer.base) {
        (Link::Home, Some(base)) => at_home(node, base, peer, &ask).await,
        _ => {
            let reply = online(node, peer, &ask).await;
            if let (Some(base), true) = (
                &peer.base,
                reply
                    .as_ref()
                    .is_err_and(|e| e.code == Some("explorer_password")),
            ) {
                // Путь через интернет ещё помнится, а устройства могли вернуться домой: там пароль не нужен.
                forget(node, &peer.device_id);
                if route(node, peer).await == Link::Home {
                    return at_home(node, base, peer, &ask).await;
                }
            }
            if reply
                .as_ref()
                .is_err_and(|e| e.code == Some("explorer_internet_unreachable"))
            {
                // Возможно, устройства снова в одной сети: в следующий раз сначала проверим это.
                forget(node, &peer.device_id);
            }
            return reply;
        }
    };
    match home {
        // Ушли из дома посреди дела: по домашнему адресу никого или кто-то другой.
        Err(e) if not_him(&e) && internet::files_enabled(node) => {
            forget(node, &peer.device_id);
            if ask.again && route(node, peer).await == Link::Internet {
                online(node, peer, &ask).await
            } else {
                Err(e)
            }
        }
        reply => reply,
    }
}

/// Как сейчас идёт связь с устройством: `home`, `direct`, `relay` или `unknown`.
pub fn link(node: &Node, peer: &Peer) -> &'static str {
    let online = internet::files_enabled(node)
        && (peer.base.is_none() || known(node, &peer.device_id) == Some(Link::Internet));
    if online {
        internet::call_path(node, &peer.public_key).unwrap_or("unknown")
    } else {
        "home"
    }
}

/// Запросы, которые нельзя выполнить дважды.
const ONCE: &[&str] = &["trash"];

pub async fn call<T: DeserializeOwned>(
    node: &Arc<Node>,
    peer: &Peer,
    op: &str,
    body: &Value,
) -> AppResult<T> {
    let ask = Ask {
        op,
        body: serde_json::to_vec(body)?,
        limit: MAX_JSON,
        again: !ONCE.contains(&op),
    };
    let reply = send(node, peer, ask).await?;
    serde_json::from_slice(&reply.body).map_err(|_| refused("explorer_io"))
}

pub async fn thumb(
    node: &Arc<Node>,
    peer: &Peer,
    root: &str,
    parts: &[String],
) -> AppResult<Vec<u8>> {
    // Через посредника каждый килобайт на счету: значки картинок подождут прямой связи.
    if link(node, peer) == "relay" {
        return Err(refused("explorer_slow"));
    }
    let ask = Ask {
        op: "thumb",
        body: serde_json::to_vec(&json!({ "root": root, "parts": parts }))?,
        limit: super::fsops::MAX_PREVIEW,
        again: true,
    };
    Ok(send(node, peer, ask).await?.body)
}

/// Кусок файла не больше `limit` (старая версия на том устройстве может прислать и целый [`CHUNK`]).
pub async fn read(
    node: &Arc<Node>,
    peer: &Peer,
    root: &str,
    parts: &[String],
    offset: u64,
    limit: usize,
) -> AppResult<Chunk> {
    let body = json!({ "root": root, "parts": parts, "offset": offset, "limit": limit });
    let ask = Ask {
        op: "read",
        body: serde_json::to_vec(&body)?,
        limit: CHUNK,
        again: true,
    };
    let reply = send(node, peer, ask).await?;
    let (Some(size), Some(mtime)) = (reply.size, reply.mtime) else {
        return Err(refused("explorer_io"));
    };
    let size = u64::try_from(size).map_err(|_| refused("explorer_io"))?;
    Ok(Chunk {
        data: reply.body,
        size,
        mtime,
    })
}

pub async fn write(
    node: &Arc<Node>,
    peer: &Peer,
    id: &str,
    offset: u64,
    data: Vec<u8>,
) -> AppResult<()> {
    // Номер приёма идёт в адрес запроса: только буквы и цифры.
    if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(refused("explorer_upload"));
    }
    let ask = Ask {
        op: &format!("chunk/{id}/{offset}"),
        body: data,
        limit: 64 * 1024,
        again: true,
    };
    send(node, peer, ask).await?;
    Ok(())
}
