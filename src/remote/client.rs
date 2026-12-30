//! Управляющий компьютер: его узел договаривается с управляемым, шифрует пароль и ввод, расшифровывает кадры и
//! отдаёт их своему окну. Окно с управляемым компьютером напрямую не соединяется. Путь — домашняя сеть, а если он
//! разрешён и дома компьютер не нашёлся — интернет ([`internet`]).

use super::backend::Monitor;
use super::host::{FrameRequest, InputRequest, OpenReply, OpenRequest, MAX_PASSWORD};
use super::input::{InputEvent, MAX_EVENTS};
use super::{internet, source_allowed, store, wire};
use crate::crypto;
use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::http::StatusCode;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Окно, которое столько не обращалось, забывается (управляемый сам заканчивает сеанс гораздо раньше).
const VIEW_IDLE: Duration = Duration::from_secs(120);
/// Сколько ждать ответа по домашнему адресу, если можно попробовать ещё и через интернет.
const HOME_WAIT: Duration = Duration::from_secs(4);
/// Пока кадр долго идёт через интернет, управляемый слышит нас так часто: иначе он отпустил бы зажатые клавиши, а
/// потом счёл бы связь потерянной.
const KEEP_ALIVE: Duration = Duration::from_secs(1);
/// Столько без единого ответа через интернет — и сеанса у управляемого уже нет (он ждёт меньше): окно не должно
/// звонить снова и снова.
const SILENCE: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct ClientState {
    views: Mutex<HashMap<String, Arc<View>>>,
}

/// Одно открытое окно сеанса.
struct View {
    device_id: String,
    public_key: String,
    route: Route,
    sid: String,
    keys: wire::Keys,
    /// Номера сообщений; замок держится на время запроса, чтобы управляемый получал их по порядку.
    frame: tokio::sync::Mutex<u64>,
    input: tokio::sync::Mutex<u64>,
    used: Mutex<Instant>,
    /// Последний ответ управляемого.
    heard: Mutex<Instant>,
}

/// Каким путём идёт сеанс. Во время сеанса не меняется.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Route {
    /// Адрес в домашней сети.
    Home(String),
    /// Соединение по ключу устройства ([`internet`]).
    Internet,
}

struct Target {
    name: String,
    public_key: String,
    address: String,
}

fn error(status: StatusCode, code: &'static str) -> AppError {
    AppError::new(status, format!("remote control: {code}")).with_code(code)
}

fn refused(code: &'static str) -> AppError {
    error(StatusCode::CONFLICT, code)
}

fn ended() -> AppError {
    error(StatusCode::GONE, "remote_ended")
}

/// Отказ управляемого → код для интерфейса. 401 и 403 своему окну не передаются: свой узел счёл бы их неудачным
/// входом.
fn remote_code(status: StatusCode, body: &[u8]) -> &'static str {
    const KNOWN: &[&str] = &[
        "remote_off",
        "remote_unsupported",
        "remote_child",
        "remote_blocked",
        "remote_not_home",
        "remote_screen",
        "remote_busy",
        "remote_ended",
        "remote_declined",
        "remote_idle",
        "remote_internet_off_there",
        "remote_handshake",
        "remote_replay",
    ];
    let code = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|v| v["code"].as_str().map(str::to_string))
        .unwrap_or_default();
    if let Some(known) = KNOWN.iter().find(|k| **k == code) {
        return known;
    }
    match status {
        StatusCode::GONE => "remote_ended",
        // Старая версия не знает этих маршрутов.
        StatusCode::NOT_FOUND => "remote_unsupported",
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => "remote_refused",
        StatusCode::TOO_MANY_REQUESTS => "remote_busy",
        _ => "remote_refused",
    }
}

/// Сеанса на той стороне больше нет.
fn is_over(code: Option<&str>) -> bool {
    matches!(
        code,
        Some("remote_ended" | "remote_declined" | "remote_idle")
    )
}

/// Подписанный запрос управляемому (`peer` — его ключ и номер). `first` — первый шаг: его можно повторить по новому соединению.
async fn post(
    node: &Arc<Node>,
    route: &Route,
    peer: (&str, &str),
    path: &str,
    body: Value,
    first: bool,
) -> AppResult<Vec<u8>> {
    let (status, bytes) = match route {
        Route::Home(base) => {
            let unreachable = || error(StatusCode::BAD_GATEWAY, "remote_unreachable");
            let response = crate::sync::signed_post_json(node, &format!("{base}{path}"), body)
                .await
                .map_err(|_| unreachable())?;
            let status = response.status();
            let bytes = response.bytes().await.map_err(|_| unreachable())?;
            (status, bytes.to_vec())
        }
        Route::Internet => {
            let body = serde_json::to_vec(&body)?;
            internet::post(node, peer, path, &body, first).await?
        }
    };
    if status.is_success() {
        return Ok(bytes);
    }
    let code = remote_code(status, &bytes);
    let status = if is_over(Some(code)) {
        StatusCode::GONE
    } else {
        StatusCode::CONFLICT
    };
    Err(error(status, code))
}

fn target(node: &Node, device_id: &str) -> AppResult<Target> {
    if device_id == node.identity().device_id {
        return Err(AppError::bad_request("cannot control this computer itself"));
    }
    let network = node.network_id().unwrap_or_default();
    let row = {
        let conn = node.db.lock().expect("db lock");
        let row: Option<(String, String, String)> = conn
            .query_row(
                "SELECT name, public_key, COALESCE(address, '') FROM devices
                 WHERE device_id=?1 AND network_id=?2 AND status='active'",
                params![device_id, network],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        row.filter(|_| !crate::family_keys::is_revoked(&conn, device_id))
    };
    let (name, public_key, address) = row.ok_or_else(|| AppError::not_found("device not found"))?;
    Ok(Target {
        name,
        public_key,
        address,
    })
}

/// Адрес устройства в домашней сети.
fn home_base(node: &Node, address: &str) -> AppResult<String> {
    let base = address.trim_end_matches('/').to_string();
    if !crate::sync::peer_url_ok(&base) {
        return Err(refused("remote_unreachable"));
    }
    // Только домашняя сеть, и только по IP-адресу: имя могло бы разрешиться куда угодно, причём при отправке уже
    // иначе, чем при проверке.
    let ip = reqwest::Url::parse(&base)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .and_then(|h| {
            h.trim_start_matches('[')
                .trim_end_matches(']')
                .parse::<std::net::IpAddr>()
                .ok()
        });
    match ip {
        None => return Err(refused("remote_needs_ip")),
        Some(ip) if !source_allowed(node, &ip) => return Err(refused("remote_not_home")),
        Some(_) => {}
    }
    Ok(base)
}

/// Первый шаг одним путём: одноразовые ключи и подпись управляемого. Пароль ещё не передаётся.
async fn greet(
    node: &Arc<Node>,
    route: &Route,
    device_id: &str,
    public_key: &str,
) -> AppResult<(String, wire::Keys)> {
    let me = node.identity().device_id;
    let network = node.network_id().unwrap_or_default();
    let mine = wire::ephemeral()?;
    let public = mine.public.clone();
    let hello = post(
        node,
        route,
        (public_key, device_id),
        "/api/peer/remote/hello",
        json!({ "v": 1, "to": device_id, "eph": public }),
        true,
    )
    .await?;
    let hello: Value = serde_json::from_slice(&hello).map_err(|_| refused("remote_handshake"))?;
    let field = |name: &str| hello[name].as_str().unwrap_or_default();
    let (sid, theirs) = (field("sid").to_string(), field("eph").to_string());
    // Номер идёт в адрес запросов: только буквы и цифры.
    if sid.is_empty() || sid.len() > 64 || !sid.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(refused("remote_handshake"));
    }
    let transcript = wire::transcript(&network, &me, device_id, &sid, &public, &theirs);
    // Подпись ключом именно этого устройства: пароль никому другому не уйдёт.
    if !crypto::verify(public_key, transcript.as_bytes(), field("sig")) {
        return Err(refused("remote_handshake"));
    }
    let keys = wire::derive(mine, &theirs, &sid, &transcript)?;
    Ok((sid, keys))
}

/// Договориться с управляемым: сначала в домашней сети, а если там он не нашёлся и связь через интернет на этом
/// устройстве разрешена — через интернет.
async fn reach(
    node: &Arc<Node>,
    device_id: &str,
    target: &Target,
) -> AppResult<(Route, String, wire::Keys)> {
    let online = internet::enabled(node);
    let at_home = match home_base(node, &target.address) {
        Ok(base) => {
            let route = Route::Home(base);
            let attempt = greet(node, &route, device_id, &target.public_key);
            let answer = if online {
                tokio::time::timeout(HOME_WAIT, attempt)
                    .await
                    .unwrap_or_else(|_| Err(refused("remote_unreachable")))
            } else {
                attempt.await
            };
            answer.map(|(sid, keys)| (route, sid, keys))
        }
        Err(e) => Err(e),
    };
    let problem = match at_home {
        Err(e) if online && not_him(&e) => e,
        answer => return answer,
    };
    match greet(node, &Route::Internet, device_id, &target.public_key).await {
        Ok((sid, keys)) => Ok((Route::Internet, sid, keys)),
        // Дома кто-то ответил отказом: он понятнее, чем «не нашли через интернет».
        Err(e)
            if e.code == Some("remote_internet_unreachable")
                && matches!(
                    problem.code,
                    Some("remote_unsupported" | "remote_refused" | "remote_handshake")
                ) =>
        {
            Err(problem)
        }
        Err(e) => Err(e),
    }
}

/// По домашнему адресу не нашли само устройство: никто не ответил или ответил кто-то другой (в чужой сети этот адрес
/// бывает занят).
fn not_him(e: &AppError) -> bool {
    matches!(
        e.code,
        Some(
            "remote_unreachable"
                | "remote_needs_ip"
                | "remote_not_home"
                | "remote_unsupported"
                | "remote_refused"
                | "remote_handshake"
        )
    )
}

/// Привязка сохранённого пароля: к устройству и его ключу.
fn entropy(device_id: &str, public_key: &str) -> Vec<u8> {
    format!("dpp-remote|{device_id}|{public_key}").into_bytes()
}

/// Шифрование паролей средствами системы. Вне Windows пароли не запоминаются.
fn protect(data: &[u8], entropy: &[u8]) -> Option<Vec<u8>> {
    #[cfg(windows)]
    {
        super::win::protect(data, entropy)
    }
    #[cfg(not(windows))]
    {
        let _ = (data, entropy);
        None
    }
}

fn unprotect(data: &[u8], entropy: &[u8]) -> Option<Vec<u8>> {
    #[cfg(windows)]
    {
        super::win::unprotect(data, entropy)
    }
    #[cfg(not(windows))]
    {
        let _ = (data, entropy);
        None
    }
}

pub(crate) fn saved_password(
    node: &Node,
    device_id: &str,
    public_key: &str,
) -> AppResult<Option<String>> {
    Ok(store::secret(node, device_id, public_key)?
        .and_then(|secret| unprotect(&secret, &entropy(device_id, public_key)))
        .and_then(|bytes| String::from_utf8(bytes).ok()))
}

/// Верный набранный пароль: запомнить средствами системы (только Windows) или забыть прежний. `true` — запомнен.
pub(crate) fn keep_password(
    node: &Node,
    device_id: &str,
    public_key: &str,
    password: &str,
    remember: bool,
) -> AppResult<bool> {
    if !remember {
        store::forget_secret(node, device_id)?;
        return Ok(false);
    }
    let Some(secret) = protect(password.as_bytes(), &entropy(device_id, public_key)) else {
        return Ok(false);
    };
    store::save_secret(node, device_id, public_key, &secret)?;
    Ok(true)
}

pub struct Connect {
    pub device_id: String,
    /// `None` — взять сохранённый.
    pub password: Option<String>,
    pub remember: bool,
    pub monitor: usize,
}

/// Открыть сеанс. Отказ по паролю возвращается как `ok: false` с причиной и паузой.
pub async fn connect(node: &Arc<Node>, request: Connect) -> AppResult<Value> {
    crate::child_mode::require_adult(node, "remote control")?;
    if !node.remote.can_control() {
        return Err(refused("remote_unsupported_here"));
    }
    prune(node);
    let target = target(node, &request.device_id)?;
    let typed = request.password.filter(|p| !p.is_empty());
    let saved = typed.is_none();
    let password = match typed {
        Some(p) => p,
        None => saved_password(node, &request.device_id, &target.public_key)?
            .ok_or_else(|| refused("remote_password_needed"))?,
    };
    if password.chars().count() > MAX_PASSWORD {
        return Err(AppError::bad_request("password is too long"));
    }

    let (route, sid, keys) = reach(node, &request.device_id, &target).await?;
    let open = serde_json::to_vec(&OpenRequest {
        password: password.clone(),
        monitor: request.monitor,
    })?;
    let sealed = keys.seal_to_host(wire::OPEN, 1, open)?;
    let answer: Value = serde_json::from_slice(
        &post(
            node,
            &route,
            (&target.public_key, &request.device_id),
            "/api/peer/remote/open",
            json!({ "sid": sid, "box": crypto::b64_encode(&sealed) }),
            false,
        )
        .await?,
    )?;
    let sealed = crypto::b64_decode(answer["box"].as_str().unwrap_or_default())?;
    let reply: OpenReply = serde_json::from_slice(&keys.open_from_host(wire::OPEN, 1, &sealed)?)?;
    if !reply.ok {
        if saved && reply.error == "remote_password_wrong" {
            store::forget_secret(node, &request.device_id)?;
        }
        return Ok(json!({ "ok": false, "error": reply.error, "retry_after": reply.retry_after }));
    }

    let remembered = saved
        || keep_password(
            node,
            &request.device_id,
            &target.public_key,
            &password,
            request.remember,
        )?;
    let view = uuid::Uuid::new_v4().simple().to_string();
    let online = route == Route::Internet;
    node.remote.client.views.lock().expect("views lock").insert(
        view.clone(),
        Arc::new(View {
            device_id: request.device_id,
            public_key: target.public_key,
            route,
            sid,
            keys,
            frame: Default::default(),
            input: Default::default(),
            used: Mutex::new(Instant::now()),
            heard: Mutex::new(Instant::now()),
        }),
    );
    crate::applog::important(
        node,
        "info",
        "security",
        "Открыто управление другим компьютером",
        &if online {
            format!("{} (через интернет)", target.name)
        } else {
            target.name.clone()
        },
    );
    let monitors: Vec<Monitor> = reply.monitors;
    Ok(json!({
        "ok": true,
        "view": view,
        "device_name": target.name,
        "monitors": monitors,
        "monitor": reply.monitor,
        "phone": reply.phone,
        "confirm": reply.confirm,
        "remembered": remembered,
        "internet": online,
    }))
}

fn prune(node: &Node) {
    node.remote
        .client
        .views
        .lock()
        .expect("views lock")
        .retain(|_, v| v.used.lock().expect("view lock").elapsed() < VIEW_IDLE);
}

fn forget(node: &Node, view_id: &str) -> Option<Arc<View>> {
    node.remote
        .client
        .views
        .lock()
        .expect("views lock")
        .remove(view_id)
}

fn view(node: &Arc<Node>, view_id: &str) -> AppResult<Arc<View>> {
    crate::child_mode::require_adult(node, "remote control")?;
    let view = node
        .remote
        .client
        .views
        .lock()
        .expect("views lock")
        .get(view_id)
        .cloned()
        .ok_or_else(ended)?;
    // Устройство отключили от семьи, сменился его ключ или выключили связь через интернет — своё окно закрывается.
    let allowed = target(node, &view.device_id).is_ok_and(|t| {
        t.public_key == view.public_key
            && match view.route {
                Route::Home(_) => home_base(node, &t.address).is_ok(),
                Route::Internet => internet::enabled(node),
            }
    });
    if !allowed {
        forget(node, view_id);
        return Err(ended());
    }
    *view.used.lock().expect("view lock") = Instant::now();
    Ok(view)
}

/// Один запрос сеанса: шифрует, отправляет, расшифровывает ответ.
async fn exchange(
    node: &Arc<Node>,
    view_id: &str,
    view: &View,
    channel: u8,
    seq: u64,
    plain: Vec<u8>,
) -> AppResult<Vec<u8>> {
    let name = match channel {
        wire::FRAME => "frame",
        wire::INPUT => "input",
        _ => "bye",
    };
    let sealed = view.keys.seal_to_host(channel, seq, plain)?;
    let path = format!("/api/peer/remote/s/{}/{name}", view.sid);
    let body = json!({ "seq": seq, "box": crypto::b64_encode(&sealed) });
    let answer = post(
        node,
        &view.route,
        (&view.public_key, &view.device_id),
        &path,
        body,
        false,
    )
    .await
    .map_err(|e| {
        let silent = view.heard.lock().expect("view lock").elapsed() > SILENCE;
        if silent && e.code == Some("remote_internet_unreachable") {
            ended()
        } else {
            e
        }
    })
    .inspect_err(|e| {
        if is_over(e.code) {
            forget(node, view_id);
        }
    })?;
    *view.heard.lock().expect("view lock") = Instant::now();
    match channel {
        wire::FRAME => view.keys.open_from_host(channel, seq, &answer),
        wire::INPUT => {
            let value: Value = serde_json::from_slice(&answer)?;
            let sealed = crypto::b64_decode(value["box"].as_str().unwrap_or_default())?;
            view.keys.open_from_host(channel, seq, &sealed)
        }
        _ => Ok(Vec::new()),
    }
}

/// Следующий кадр (пакет [`super::frame::pack`]).
pub async fn frame(node: &Arc<Node>, view_id: &str, request: FrameRequest) -> AppResult<Vec<u8>> {
    let view = view(node, view_id)?;
    let mut seq = view.frame.lock().await;
    *seq += 1;
    let plain = serde_json::to_vec(&request)?;
    let frame = exchange(node, view_id, &view, wire::FRAME, *seq, plain);
    if view.route != Route::Internet {
        return frame.await;
    }
    // Живёт только вместе с запросом окна: закрылось окно — замолчали и мы.
    let keep_alive = async {
        loop {
            tokio::time::sleep(KEEP_ALIVE).await;
            let _ = input(node, view_id, Vec::new()).await;
        }
    };
    tokio::select! {
        frame = frame => frame,
        () = keep_alive => unreachable!("бесконечный цикл"),
    }
}

pub async fn input(node: &Arc<Node>, view_id: &str, events: Vec<InputEvent>) -> AppResult<()> {
    if events.len() > MAX_EVENTS {
        return Err(AppError::bad_request("too many events"));
    }
    let view = view(node, view_id)?;
    let mut seq = view.input.lock().await;
    *seq += 1;
    let plain = serde_json::to_vec(&InputRequest { events })?;
    exchange(node, view_id, &view, wire::INPUT, *seq, plain).await?;
    Ok(())
}

/// Каким путём идёт сеанс: `home`, а через интернет — `direct`, `relay` или `unknown`.
pub fn path(node: &Arc<Node>, view_id: &str) -> AppResult<&'static str> {
    let view = view(node, view_id)?;
    Ok(match view.route {
        Route::Home(_) => "home",
        Route::Internet => internet::call_path(node, &view.public_key).unwrap_or("unknown"),
    })
}

/// Отключиться. Если сообщение не дошло, управляемый сам закончит сеанс по тишине.
pub async fn close(node: &Arc<Node>, view_id: &str) {
    if let Some(view) = forget(node, view_id) {
        let _ = exchange(node, view_id, &view, wire::BYE, 1, b"{}".to_vec()).await;
    }
}
