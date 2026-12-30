//! Управляемое устройство: кого принять, проверка пароля, единственный сеанс, кадры, ввод и конец сеанса. Телефон
//! сверх пароля спрашивает согласие на месте: пока его нет, сеанс «ждёт» — ни кадров, ни ввода.

use super::backend::{Backend, Banner, Consent, Monitor};
use super::frame::{self, Image};
use super::input::{Held, InputEvent, MAX_EVENTS};
use super::{files, internet, source_allowed, store, wire, Origin};
use crate::crypto;
use crate::db::Node;
use crate::error::{AppError, AppResult};
use crate::sync::AuthenticatedDevice;
use axum::extract::{ConnectInfo, Path, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const MIN_PASSWORD: usize = 8;
pub const MAX_PASSWORD: usize = 256;
/// Ошибок подряд до долгой паузы и её длительность.
pub const LOCKOUT_AFTER: u32 = 5;
pub const LOCKOUT_SECS: i64 = 900;
pub(super) const HANDSHAKE_TTL: Duration = Duration::from_secs(60);
pub(super) const MAX_PENDING: usize = 16;
/// Тело запроса сеанса не больше.
const MAX_BODY: usize = 64 * 1024;
/// Не чаще 15 кадров в секунду; без изменений ответ ждёт не дольше [`FRAME_WAIT`].
pub(crate) const FRAME_INTERVAL: Duration = Duration::from_millis(33);
/// Экономный режим для слабой сети: реже, меньше и грубее.
pub(crate) const ECONOMY_INTERVAL: Duration = Duration::from_millis(150);
const QUALITY: i32 = 60;
const ECONOMY_QUALITY: i32 = 35;
pub(crate) const FRAME_WAIT: Duration = Duration::from_millis(800);
/// Свой ограничитель сеанса (общий peer-ограничитель его запросы не считает).
const SESSION_RPS: u32 = 150;
const HASH_PREFIX: &str = "argon2id";
/// Отказов подряд до паузы на новые запросы.
const DECLINES_BEFORE_PAUSE: u32 = 2;

#[derive(Default)]
pub struct HostState {
    pending: Mutex<HashMap<String, Pending>>,
    session: Mutex<Option<Session>>,
    /// Пароли проверяются по одному, и сеанс открывается по одному.
    auth: tokio::sync::Mutex<()>,
    /// Растёт при каждой смене настройки: открываемый в этот момент сеанс не начинается.
    generation: AtomicU64,
    /// Запись настройки и чтение её вместе со счётчиком попыток не перемежаются.
    settings: Mutex<()>,
    /// Отказы на телефоне подряд и до какого времени новые запросы не принимаются.
    declines: Mutex<(u32, Option<Instant>)>,
    /// Последний сеанс, о конце которого управляющему отвечают не просто «завершён» (номер, устройство, код):
    /// запрос не подтвердили на телефоне или сеанс закрыт без действий.
    closed: Mutex<Option<(String, String, &'static str)>>,
}

struct Pending {
    device_id: String,
    origin: Origin,
    keys: wire::Keys,
    created: Instant,
}

struct Session {
    sid: String,
    device_id: String,
    device_name: String,
    origin: Origin,
    keys: Arc<wire::Keys>,
    journal: Option<i64>,
    started: Instant,
    started_at: i64,
    last_seen: Instant,
    /// Последнее действие управляющего (телефон без них отпускается).
    last_input: Instant,
    frame_seq: u64,
    input_seq: u64,
    bye_seq: u64,
    held: Held,
    /// Показываемый монитор: в его координатах приходит мышь.
    monitor: Monitor,
    capture: Arc<tokio::sync::Mutex<Capture>>,
    /// Плашка на экране (на телефоне — вопрос, захват и знак); снимается вместе с сеансом.
    banner: Box<dyn Banner>,
    /// Ещё не объявлен начавшимся: ждём согласия на телефоне.
    waiting: bool,
    window: (Instant, u32),
}

#[derive(Default)]
struct Capture {
    monitor: usize,
    eco: bool,
    previous: Option<Image>,
    taken: Option<Instant>,
}

impl HostState {
    /// Пароли проверяются по одному, для экрана и для файлов вместе.
    pub(super) async fn one_check(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.auth.lock().await
    }

    pub(crate) fn is_session(&self, sid: &str, ip: IpAddr) -> bool {
        self.session
            .lock()
            .expect("remote session lock")
            .as_ref()
            .is_some_and(|s| s.sid == sid && s.origin == Origin::Home(ip.to_canonical()))
    }
}

/// Идущий сеанс для интерфейса этого компьютера.
pub fn current(node: &Node) -> Option<Value> {
    node.remote
        .host
        .session
        .lock()
        .expect("remote session lock")
        .as_ref()
        .map(|s| {
            json!({
                "device_id": s.device_id,
                "device_name": s.device_name,
                "started_at": s.started_at,
                "internet": s.origin == Origin::Internet,
                "waiting": s.banner.consent() != Consent::Granted,
            })
        })
}

/// Заканчивает сеанс (`sid` — только этот): отпускает зажатое, снимает плашку, пишет журнал и уведомление.
pub fn end(node: &Arc<Node>, sid: Option<&str>, reason: &str) -> bool {
    let session = {
        let mut slot = node
            .remote
            .host
            .session
            .lock()
            .expect("remote session lock");
        if !slot
            .as_ref()
            .is_some_and(|s| sid.is_none_or(|sid| s.sid == sid))
        {
            return false;
        }
        let Some(mut session) = slot.take() else {
            return false;
        };
        // Неподтверждённому запросу отвечают «отклонено»: запоминаем до того, как сеанс исчезнет из виду.
        let code = match reason {
            "declined" | "unanswered" | "local" | "controller" | "lost" | "replaced"
                if never_confirmed(&session) =>
            {
                Some("remote_declined")
            }
            "idle" => Some("remote_idle"),
            _ => None,
        };
        if let Some(code) = code {
            *node.remote.host.closed.lock().expect("closed lock") =
                Some((session.sid.clone(), session.device_id.clone(), code));
        }
        // Под замком: после этого ввод этого сеанса уже не подаётся, а следующий сеанс ещё не начался.
        let up = session.held.release();
        if !up.is_empty() {
            node.remote.backend().input(&up);
        }
        session
    };
    let never = never_confirmed(&session);
    let Session {
        banner,
        journal,
        device_name,
        device_id,
        started,
        started_at,
        origin,
        ..
    } = session;
    let device_name = shown_name(&device_name, origin);
    drop(banner);
    if never {
        refused_on_the_device(node, journal, &device_name, &device_id, started_at, reason);
        return true;
    }
    node.remote.host.declines.lock().expect("declines lock").0 = 0;
    let seconds = started.elapsed().as_secs();
    if let Some(id) = journal {
        let _ = store::session_ended(node, id, crypto::now_unix(), reason);
    }
    crate::applog::important(
        node,
        "info",
        "security",
        "Сеанс управления экраном закончен",
        &format!("{device_name} ({device_id}), {seconds} с, причина: {reason}"),
    );
    let _ = crate::notifications::emit(
        node,
        "security",
        "Управление экраном закончено",
        &if reason == "idle" {
            format!("{device_name}: {seconds} с. Долго не было действий, сеанс закрыт сам")
        } else {
            format!("{device_name}: {seconds} с")
        },
        None,
    );
    true
}

/// Заканчивает сеанс, если он идёт через интернет, и забывает начатые так рукопожатия.
pub fn end_internet(node: &Arc<Node>, reason: &str) {
    node.remote
        .host
        .pending
        .lock()
        .expect("pending lock")
        .retain(|_, p| p.origin != Origin::Internet);
    let sid = node
        .remote
        .host
        .session
        .lock()
        .expect("remote session lock")
        .as_ref()
        .filter(|s| s.origin == Origin::Internet)
        .map(|s| s.sid.clone());
    if let Some(sid) = sid {
        end(node, Some(&sid), reason);
    }
}

fn never_confirmed(session: &Session) -> bool {
    session.waiting && session.banner.consent() != Consent::Granted
}

/// Запрос закончился, так и не подтверждённый: отклонили, промолчали или управляющий не дождался. Всё это —
/// отказ: после двух подряд новые запросы ждут паузу.
fn refused_on_the_device(
    node: &Arc<Node>,
    journal: Option<i64>,
    device_name: &str,
    device_id: &str,
    started_at: i64,
    reason: &str,
) {
    let reason = match reason {
        "declined" | "local" => "declined",
        "controller" | "lost" | "replaced" | "unanswered" => "unanswered",
        // Выключили управление, сменили пароль, заблокировали: это не ответ на вопрос.
        other => other,
    };
    if matches!(reason, "declined" | "unanswered") {
        let mut declines = node.remote.host.declines.lock().expect("declines lock");
        declines.0 = declines.0.saturating_add(1);
        if declines.0 >= DECLINES_BEFORE_PAUSE {
            declines.1 = Some(Instant::now() + node.remote.decline_pause());
        }
    }
    if let Some(id) = journal {
        let _ = store::session_ended(node, id, started_at, reason);
    }
    crate::applog::important(
        node,
        "warn",
        "security",
        "Управление экраном не подтверждено",
        &format!("{device_name} ({device_id}), причина: {reason}"),
    );
    let _ = crate::notifications::emit(
        node,
        "security",
        "Управление экраном не подтверждено",
        device_name,
        None,
    );
}

/// Сколько секунд ещё не принимаются новые запросы после отказов.
fn pause_left(node: &Node) -> Option<i64> {
    let until = node.remote.host.declines.lock().expect("declines lock").1?;
    let left = until.saturating_duration_since(Instant::now());
    (!left.is_zero()).then(|| left.as_secs_f64().ceil() as i64)
}

/// Сеанс начался на самом деле: запись в журнале программы и уведомление.
fn announce_start(node: &Arc<Node>, device_name: &str, device_id: &str) {
    node.remote.host.declines.lock().expect("declines lock").0 = 0;
    crate::applog::important(
        node,
        "warn",
        "security",
        "Начат сеанс управления экраном",
        &format!("{device_name} ({device_id})"),
    );
    let _ = crate::notifications::emit(
        node,
        "security",
        "Вашим экраном управляют",
        device_name,
        None,
    );
}

/// Имя управляющего для человека у экрана, журнала и уведомлений. Что управляют не из дома — в начале: конец
/// длинного имени на плашке и в вопросе на телефоне не виден.
fn shown_name(name: &str, origin: Origin) -> String {
    match origin {
        Origin::Internet => format!("Через интернет: {name}"),
        Origin::Home(_) => name.to_string(),
    }
}

/// Почему этому устройству семьи нельзя управлять (кроме подписи: она проверяется на каждом запросе).
/// Блокировки устройства (блок 27) в программе ещё нет; когда появится, её проверка должна быть здесь.
pub fn refusal(node: &Arc<Node>, device_id: &str, origin: Origin) -> Option<&'static str> {
    if crate::knocks::is_blacklisted(node, device_id)
        || matches!(origin, Origin::Home(ip) if crate::knocks::is_blacklisted(node, &ip.to_string()))
    {
        return Some("remote_blocked");
    }
    let network = node.network_id().unwrap_or_default();
    let conn = node.db.lock().expect("db lock");
    let active = conn
        .query_row(
            "SELECT 1 FROM devices WHERE device_id=?1 AND network_id=?2 AND status='active'",
            params![device_id, network],
            |_| Ok(()),
        )
        .optional()
        .ok()
        .flatten()
        .is_some();
    if !active || crate::family_keys::is_revoked(&conn, device_id) {
        return Some("remote_blocked");
    }
    match crate::child_mode::trusted_adult(&conn, device_id) {
        Ok(true) => None,
        _ => Some("remote_child"),
    }
}

fn error(status: StatusCode, code: &'static str) -> AppError {
    AppError::new(status, format!("remote control: {code}")).with_code(code)
}

fn refused(code: &'static str) -> AppError {
    let status = if code == "remote_blocked" {
        StatusCode::FORBIDDEN
    } else {
        StatusCode::CONFLICT
    };
    error(status, code)
}

fn ended() -> AppError {
    error(StatusCode::GONE, "remote_ended")
}

/// Откуда запрос: из домашней сети или по проверенному соединению через интернет, пока оно разрешено. Остальное — отказ.
fn origin(node: &Node, extensions: &axum::http::Extensions) -> Option<Origin> {
    if extensions.get::<internet::Caller>().is_some() {
        return internet::accepting(node).then_some(Origin::Internet);
    }
    // Без адреса соединения запрос не принимается (а не считается «своим»).
    extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip().to_canonical())
        .filter(|ip| source_allowed(node, ip))
        .map(Origin::Home)
}

/// Почему сеанса нет: запрос не подтвердили на телефоне, долго не было действий или он просто закончился.
fn gone(node: &Node, sid: &str, device_id: &str) -> AppError {
    let code = node
        .remote
        .host
        .closed
        .lock()
        .expect("closed lock")
        .as_ref()
        .filter(|(s, d, _)| s == sid && d == device_id)
        .map(|(_, _, code)| *code);
    code.map_or_else(ended, |code| error(StatusCode::GONE, code))
}

/// Общие проверки каждого запроса: откуда он, подпись устройства семьи, не своё, не заблокированное, не детское.
/// `handshake` — одноразовый номер подписи тратится; внутри сеанса повтор отсекают счётчики канала.
async fn admit(
    node: &Arc<Node>,
    req: Request,
    handshake: bool,
) -> AppResult<(AuthenticatedDevice, Origin, Vec<u8>)> {
    let (parts, body) = req.into_parts();
    let origin = origin(node, &parts.extensions).ok_or_else(|| {
        if parts.extensions.get::<internet::Caller>().is_none() {
            error(StatusCode::FORBIDDEN, "remote_not_home")
        } else if parts.uri.path().starts_with("/api/peer/remote/s/") {
            ended()
        } else {
            // Соединение держится ради файлов, а управление экраном через интернет здесь не разрешено.
            refused("remote_internet_off_there")
        }
    })?;
    let body = axum::body::to_bytes(body, MAX_BODY)
        .await
        .map_err(|_| AppError::new(StatusCode::PAYLOAD_TOO_LARGE, "body is too large"))?;
    let path = parts.uri.path();
    let device = if handshake {
        crate::sync::verify_peer_request(node, &parts.headers, "POST", path, &body)?
    } else {
        crate::sync::verify_peer_signature(node, &parts.headers, "POST", path, &body)?.0
    };
    if device.device_id == node.identity().device_id {
        return Err(refused("remote_blocked"));
    }
    // Подписал то же устройство, чей ключ доказан соединением: чужой подписанный запрос через него не передать.
    if let Some(caller) = parts.extensions.get::<internet::Caller>() {
        if caller.device_id() != device.device_id {
            return Err(refused("remote_blocked"));
        }
    }
    if let Some(code) = refusal(node, &device.device_id, origin) {
        return Err(refused(code));
    }
    Ok((device, origin, body.to_vec()))
}

#[derive(Deserialize)]
struct Hello {
    v: u32,
    to: String,
    eph: String,
}

/// Первый шаг: одноразовые ключи. Пароль ещё не передаётся.
pub async fn hello(State(node): State<Arc<Node>>, req: Request) -> AppResult<Json<Value>> {
    let (device, origin, body) = admit(&node, req, true).await?;
    let hello: Hello = serde_json::from_slice(&body)?;
    let identity = node.identity();
    if hello.v != 1 || hello.to != identity.device_id {
        return Err(AppError::bad_request("unexpected hello"));
    }
    if !node.remote.can_host() {
        return Err(refused("remote_unsupported"));
    }
    if !store::enabled(&node) {
        return Err(refused("remote_off"));
    }
    let mine = wire::ephemeral()?;
    let public = mine.public.clone();
    let sid = uuid::Uuid::new_v4().simple().to_string();
    let transcript = wire::transcript(
        &device.network_id,
        &device.device_id,
        &identity.device_id,
        &sid,
        &hello.eph,
        &public,
    );
    let keys = wire::derive(mine, &hello.eph, &sid, &transcript)?;
    let signature = crypto::sign(&crate::db::signing_key(&identity)?, transcript.as_bytes());
    {
        let mut pending = node.remote.host.pending.lock().expect("pending lock");
        pending
            .retain(|_, p| p.created.elapsed() < HANDSHAKE_TTL && p.device_id != device.device_id);
        if pending.len() >= MAX_PENDING {
            return Err(error(StatusCode::TOO_MANY_REQUESTS, "remote_busy"));
        }
        pending.insert(
            sid.clone(),
            Pending {
                device_id: device.device_id,
                origin,
                keys,
                created: Instant::now(),
            },
        );
    }
    Ok(Json(json!({ "sid": sid, "eph": public, "sig": signature })))
}

#[derive(Deserialize)]
struct OpenBody {
    sid: String,
    r#box: String,
}

#[derive(Serialize, Deserialize)]
pub struct OpenRequest {
    pub password: String,
    #[serde(default)]
    pub monitor: usize,
}

/// Ответ на пароль (внутри зашифрованного канала).
#[derive(Serialize, Deserialize, Default)]
pub struct OpenReply {
    pub ok: bool,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub retry_after: i64,
    #[serde(default)]
    pub monitors: Vec<Monitor>,
    #[serde(default)]
    pub monitor: usize,
    /// Управляемый — телефон: касания и текст вместо мыши и клавиш.
    #[serde(default)]
    pub phone: bool,
    /// На телефоне ещё должны подтвердить.
    #[serde(default)]
    pub confirm: bool,
}

/// Второй шаг: пароль. На одну пару ключей — одна попытка.
pub async fn open(State(node): State<Arc<Node>>, req: Request) -> AppResult<Json<Value>> {
    let (device, origin, body) = admit(&node, req, true).await?;
    let body: OpenBody = serde_json::from_slice(&body)?;
    let pending = {
        let mut pending = node.remote.host.pending.lock().expect("pending lock");
        let fits = pending.get(&body.sid).is_some_and(|p| {
            p.device_id == device.device_id
                && p.origin == origin
                && p.created.elapsed() < HANDSHAKE_TTL
        });
        fits.then(|| pending.remove(&body.sid)).flatten()
    }
    .ok_or_else(|| refused("remote_handshake"))?;
    let sealed = crypto::b64_decode(&body.r#box)?;
    let plain = pending.keys.open_from_controller(wire::OPEN, 1, &sealed)?;
    let request: OpenRequest = serde_json::from_slice(&plain)?;
    let keys = Arc::new(pending.keys);
    let attempt = Start {
        sid: body.sid,
        device,
        origin,
        keys: Arc::clone(&keys),
        generation: 0,
        monitor: request.monitor,
    };
    // Отдельной задачей: если соединение оборвётся (или истечёт время запроса) и обработчик будет отброшен,
    // начатое доводится до конца и открытый сеанс не остаётся без сторожа.
    let reply = tokio::spawn(authorize(Arc::clone(&node), attempt, request.password))
        .await
        .map_err(|_| AppError::internal("session start failed"))??;
    let sealed = keys.seal_to_controller(wire::OPEN, 1, serde_json::to_vec(&reply)?)?;
    Ok(Json(json!({ "box": crypto::b64_encode(&sealed) })))
}

/// Пароль, сеанс и сторож. Выполняется целиком, даже если запроса уже никто не ждёт.
async fn authorize(node: Arc<Node>, mut start: Start, password: String) -> AppResult<OpenReply> {
    let _one_at_a_time = node.remote.host.auth.lock().await;
    start.generation = match check_password(&node, &start.device, password, Purpose::Screen).await?
    {
        Ok(generation) => generation,
        Err((code, retry_after)) => {
            return Ok(OpenReply {
                error: code.to_string(),
                retry_after,
                ..Default::default()
            })
        }
    };
    let sid = start.sid.clone();
    let owner = Arc::clone(&node);
    let reply = tokio::task::spawn_blocking(move || start_session(&owner, start))
        .await
        .map_err(|_| AppError::internal("session start failed"))?;
    if reply.ok {
        spawn_watchdog(Arc::clone(&node), sid);
    }
    Ok(reply)
}

pub fn hash_password(password: &str) -> String {
    let salt = crypto::random_bytes(16);
    let hash = crate::vault::derive_argon2id(password, &salt);
    format!(
        "{HASH_PREFIX}${}${}",
        crypto::b64_encode(&salt),
        crypto::b64_encode(&hash)
    )
}

fn password_matches(stored: &str, password: &str) -> bool {
    let mut parts = stored.split('$');
    let (Some(HASH_PREFIX), Some(salt), Some(hash)) = (parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    let (Ok(salt), Ok(hash)) = (crypto::b64_decode(salt), crypto::b64_decode(hash)) else {
        return false;
    };
    crypto::constant_time_eq(&crate::vault::derive_argon2id(password, &salt), &hash)
}

/// Пауза после `failures`-й ошибки подряд: 2, 4, 8, 16 секунд, с пятой — 15 минут.
fn delay_after(failures: u32) -> i64 {
    if failures >= LOCKOUT_AFTER {
        LOCKOUT_SECS
    } else {
        1 << failures
    }
}

/// Для чего спрашивают пароль. Пароль и счётчик ошибок одни и те же.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Purpose {
    Screen,
    /// Файлы через интернет: управление экраном может быть и выключено.
    Files,
}

/// Выполняет `work`, если настройки с проверки пароля не менялись. Под замком: смена пароля идёт либо до, либо после.
pub(super) fn settings_still<T>(
    node: &Node,
    generation: u64,
    work: impl FnOnce() -> T,
) -> Option<T> {
    let _settings = node.remote.host.settings.lock().expect("settings lock");
    (node.remote.host.generation.load(Ordering::SeqCst) == generation).then(work)
}

/// Настройка связи записана: начатые проверки пароля, которые видели прежнюю, доступа уже не дадут.
pub(super) fn settings_changed(node: &Node) {
    drop(node.remote.host.settings.lock().expect("settings lock"));
}

/// Проверка пароля с тормозом подбора. Счётчик общий для всех устройств: перебор с нескольких не быстрее.
/// `Ok(Ok(n))` — пароль верен, `n` — номер настроек на момент проверки.
pub(super) async fn check_password(
    node: &Arc<Node>,
    device: &AuthenticatedDevice,
    password: String,
    purpose: Purpose,
) -> AppResult<Result<u64, (&'static str, i64)>> {
    let Attempt {
        generation,
        hash,
        failures,
    } = match reserve_attempt(node, purpose)? {
        Ok(attempt) => attempt,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let delay = delay_after(failures);
    let locked = failures >= LOCKOUT_AFTER;
    let right = password.chars().count() <= MAX_PASSWORD
        && tokio::task::spawn_blocking(move || password_matches(&hash, &password))
            .await
            .map_err(|_| AppError::internal("password check failed"))?;
    if right {
        let _settings = node.remote.host.settings.lock().expect("settings lock");
        // Пока проверяли, пароль сменили или управление выключили: по прежнему паролю не пускаем.
        if node.remote.host.generation.load(Ordering::SeqCst) != generation {
            return Ok(Err((outdated(node), 0)));
        }
        store::set_attempts(node, 0, 0)?;
        return Ok(Ok(generation));
    }
    let what = match purpose {
        Purpose::Screen => "Неверный пароль управления экраном",
        Purpose::Files => "Неверный пароль доступа к файлам через интернет",
    };
    let who = format!("{} ({})", device.name, device.device_id);
    crate::applog::important(
        node,
        "warn",
        "security",
        what,
        &format!("{who}, подряд ошибок: {failures}"),
    );
    let _ = crate::notifications::emit(
        node,
        "security",
        what,
        &if locked {
            format!("{}: вход по паролю закрыт на 15 минут", device.name)
        } else {
            device.name.clone()
        },
        None,
    );
    Ok(Err((
        if locked {
            "remote_locked"
        } else {
            "remote_password_wrong"
        },
        delay,
    )))
}

/// Занятая попытка: по какой настройке проверять.
struct Attempt {
    generation: u64,
    hash: String,
    /// Какая это ошибка подряд, если пароль не подойдёт.
    failures: u32,
}

/// Читает настройку и занимает попытку разом. Попытка занимается до дорогой проверки и переживает перезапуск.
fn reserve_attempt(
    node: &Node,
    purpose: Purpose,
) -> AppResult<Result<Attempt, (&'static str, i64)>> {
    let _settings = node.remote.host.settings.lock().expect("settings lock");
    let generation = node.remote.host.generation.load(Ordering::SeqCst);
    let config = store::host(node)?;
    let open = config.enabled || purpose == Purpose::Files;
    let Some(hash) = config.password_hash.filter(|_| open) else {
        return Ok(Err(("remote_off", 0)));
    };
    let now = crypto::now_unix();
    let left = config.next_attempt_at - now;
    if left > 0 {
        let code = if left > delay_after(LOCKOUT_AFTER - 1) {
            "remote_locked"
        } else {
            "remote_wait"
        };
        return Ok(Err((code, left)));
    }
    let failures = config.failures + 1;
    let kept = if failures >= LOCKOUT_AFTER {
        0
    } else {
        failures
    };
    store::set_attempts(node, kept, now + delay_after(failures))?;
    Ok(Ok(Attempt {
        generation,
        hash,
        failures,
    }))
}

/// Записывает настройку: номер, хеш и «разрешено» для проверки пароля меняются разом.
fn apply_settings(node: &Node, hash: Option<&str>, enabled: bool) -> AppResult<()> {
    let _settings = node.remote.host.settings.lock().expect("settings lock");
    // Сначала номер: открываемый прямо сейчас сеанс уже не начнётся, а начатый вызывающий закончит после.
    node.remote.host.generation.fetch_add(1, Ordering::SeqCst);
    if let Some(hash) = hash {
        store::set_password_hash(node, hash)?;
    }
    store::set_enabled(node, enabled)
}

/// Почему не открыть сеанс, если настройка изменилась по дороге.
fn outdated(node: &Node) -> &'static str {
    if store::enabled(node) {
        "remote_refused"
    } else {
        "remote_off"
    }
}

struct Start {
    sid: String,
    device: AuthenticatedDevice,
    origin: Origin,
    keys: Arc<wire::Keys>,
    generation: u64,
    monitor: usize,
}

fn failed(code: &str) -> OpenReply {
    OpenReply {
        error: code.to_string(),
        ..Default::default()
    }
}

/// Открывает сеанс (вызывающий держит `auth`): сначала плашка — без неё сеанса нет.
fn start_session(node: &Arc<Node>, start: Start) -> OpenReply {
    let backend = node.remote.backend();
    let monitors = backend.monitors();
    if monitors.is_empty() {
        return failed("remote_screen");
    }
    let index = start.monitor.min(monitors.len() - 1);
    let previous = {
        let slot = node
            .remote
            .host
            .session
            .lock()
            .expect("remote session lock");
        match slot.as_ref() {
            // Один сеанс: другое устройство ждёт, то же самое переподключается.
            Some(s)
                if s.device_id != start.device.device_id
                    && s.last_seen.elapsed() < node.remote.end_after() =>
            {
                return failed("remote_busy")
            }
            other => other.map(|s| s.sid.clone()),
        }
    };
    if let Some(sid) = previous {
        end(node, Some(&sid), "replaced");
    }
    if let Some(code) = backend.missing() {
        return failed(code);
    }
    if let Some(left) = pause_left(node) {
        return OpenReply {
            retry_after: left,
            ..failed("remote_declined_wait")
        };
    }
    let cancelled = Arc::new(AtomicBool::new(false));
    let on_disconnect = {
        let node = Arc::downgrade(node);
        let sid = start.sid.clone();
        let cancelled = Arc::clone(&cancelled);
        Box::new(move || {
            cancelled.store(true, Ordering::SeqCst);
            if let Some(node) = node.upgrade() {
                end(&node, Some(&sid), "local");
            }
        })
    };
    let remote = start.origin == Origin::Internet;
    let shown = shown_name(&start.device.name, start.origin);
    let Some(banner) = backend.banner(&shown, on_disconnect) else {
        return failed("remote_banner");
    };
    let waiting = match banner.consent() {
        Consent::Granted => false,
        Consent::Waiting => true,
        Consent::Declined => return failed("remote_banner"),
    };
    let started_at = crypto::now_unix();
    {
        let mut slot = node
            .remote
            .host
            .session
            .lock()
            .expect("remote session lock");
        if node.remote.host.generation.load(Ordering::SeqCst) != start.generation {
            return failed(outdated(node));
        }
        if cancelled.load(Ordering::SeqCst) {
            return failed("remote_refused");
        }
        // Связь через интернет выключили, пока проверялся пароль.
        if remote && !internet::accepting(node) {
            return failed("remote_refused");
        }
        if slot.is_some() {
            return failed("remote_busy");
        }
        let journal = store::session_started(
            node,
            &start.device.device_id,
            &start.device.name,
            started_at,
            remote,
            store::SCREEN,
        )
        .ok();
        let now = Instant::now();
        *slot = Some(Session {
            sid: start.sid,
            device_id: start.device.device_id.clone(),
            device_name: start.device.name.clone(),
            origin: start.origin,
            keys: start.keys,
            journal,
            started: now,
            started_at,
            last_seen: now,
            last_input: now,
            frame_seq: 0,
            input_seq: 0,
            bye_seq: 0,
            held: Held::default(),
            monitor: monitors[index],
            capture: Arc::new(tokio::sync::Mutex::new(Capture {
                monitor: index,
                ..Default::default()
            })),
            banner,
            waiting,
            window: (now, 0),
        });
    }
    if waiting {
        crate::applog::important(
            node,
            "info",
            "security",
            "Запрошено управление экраном, ждём подтверждения",
            &format!("{shown} ({})", start.device.device_id),
        );
    } else {
        announce_start(node, &shown, &start.device.device_id);
    }
    OpenReply {
        ok: true,
        monitors,
        monitor: index,
        phone: backend.phone(),
        confirm: waiting,
        ..Default::default()
    }
}

/// Следит за сеансом, пока он идёт: тишина, выключение настройки, блокировка устройства, пропавшая плашка.
fn spawn_watchdog(node: Arc<Node>, sid: String) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(250)).await;
            if !watch(&node, &sid) {
                break;
            }
        }
    });
}

/// `false` — этого сеанса больше нет.
fn watch(node: &Arc<Node>, sid: &str) -> bool {
    let (device_id, origin, idle, untouched, banner, consent, waiting_for) = {
        let slot = node
            .remote
            .host
            .session
            .lock()
            .expect("remote session lock");
        let Some(s) = slot.as_ref().filter(|s| s.sid == sid) else {
            return false;
        };
        (
            s.device_id.clone(),
            s.origin,
            s.last_seen.elapsed(),
            s.last_input.elapsed(),
            s.banner.alive(),
            s.banner.consent(),
            s.waiting.then(|| s.started.elapsed()),
        )
    };
    let reason = if node.shutdown_requested() {
        Some("shutdown")
    } else if consent == Consent::Declined {
        Some("declined")
    } else if consent == Consent::Waiting
        && waiting_for.is_some_and(|t| t > node.remote.confirm_within())
    {
        Some("unanswered")
    } else if !banner {
        // На телефоне это система прекратила захват экрана (или выключили службу ввода).
        Some(if node.remote.backend().phone() {
            "capture"
        } else {
            "banner"
        })
    } else if idle > node.remote.end_after() {
        Some("lost")
    } else if waiting_for.is_none()
        && node.remote.backend().phone()
        && untouched > node.remote.idle_input_after()
    {
        Some("idle")
    } else if !store::enabled(node) {
        Some("disabled")
    } else if origin == Origin::Internet && !internet::accepting(node) {
        Some("internet")
    } else if refusal(node, &device_id, origin).is_some() {
        Some("blocked")
    } else {
        None
    };
    if let Some(reason) = reason {
        end(node, Some(sid), reason);
        return false;
    }
    if waiting_for.is_some() && consent == Consent::Granted {
        let confirmed = node
            .remote
            .host
            .session
            .lock()
            .expect("remote session lock")
            .as_mut()
            .filter(|s| s.sid == sid && s.waiting)
            .map(|s| {
                s.waiting = false;
                // Длительность — с согласия, а не с вопроса.
                s.started = Instant::now();
                s.last_input = s.started;
                (shown_name(&s.device_name, s.origin), s.device_id.clone())
            });
        if let Some((name, id)) = confirmed {
            announce_start(node, &name, &id);
        }
    }
    if idle > node.remote.release_after() {
        let mut slot = node
            .remote
            .host
            .session
            .lock()
            .expect("remote session lock");
        if let Some(s) = slot.as_mut().filter(|s| s.sid == sid) {
            let up = s.held.release();
            if !up.is_empty() {
                node.remote.backend().input(&up);
            }
        }
    }
    true
}

#[derive(Deserialize)]
struct Sealed {
    seq: u64,
    r#box: String,
}

/// Сообщение идущего сеанса: то же устройство и адрес, номер только растёт, шифр сходится. `run` выполняется под
/// замком сеанса: конец сеанса не вклинится между проверкой и действием.
fn with_session<T>(
    node: &Node,
    sid: &str,
    device: &AuthenticatedDevice,
    origin: Origin,
    channel: u8,
    body: &[u8],
    run: impl FnOnce(&mut Session, Message) -> AppResult<T>,
) -> AppResult<T> {
    let message: Sealed = serde_json::from_slice(body)?;
    let sealed = crypto::b64_decode(&message.r#box)?;
    let mut slot = node
        .remote
        .host
        .session
        .lock()
        .expect("remote session lock");
    let session = slot
        .as_mut()
        .filter(|s| s.sid == sid && s.device_id == device.device_id && s.origin == origin)
        .ok_or_else(|| gone(node, sid, &device.device_id))?;
    if session.window.0.elapsed() >= Duration::from_secs(1) {
        session.window = (Instant::now(), 0);
    }
    session.window.1 += 1;
    if session.window.1 > SESSION_RPS {
        return Err(error(StatusCode::TOO_MANY_REQUESTS, "remote_busy"));
    }
    let last = match channel {
        wire::FRAME => session.frame_seq,
        wire::INPUT => session.input_seq,
        _ => session.bye_seq,
    };
    if message.seq <= last {
        return Err(error(StatusCode::CONFLICT, "remote_replay"));
    }
    let plain = session
        .keys
        .open_from_controller(channel, message.seq, &sealed)?;
    match channel {
        wire::FRAME => session.frame_seq = message.seq,
        wire::INPUT => session.input_seq = message.seq,
        _ => session.bye_seq = message.seq,
    }
    session.last_seen = Instant::now();
    run(
        session,
        Message {
            seq: message.seq,
            plain,
            skipped: message.seq > last + 1,
        },
    )
}

/// Принятое и расшифрованное сообщение сеанса.
struct Message {
    seq: u64,
    plain: Vec<u8>,
    /// Перед ним посылка этого вида пропала.
    skipped: bool,
}

#[derive(Serialize, Deserialize, Default)]
pub struct FrameRequest {
    #[serde(default)]
    pub full: bool,
    #[serde(default)]
    pub monitor: usize,
    /// Экономный режим.
    #[serde(default)]
    pub eco: bool,
}

fn alive(node: &Node, sid: &str) -> bool {
    node.remote
        .host
        .session
        .lock()
        .expect("remote session lock")
        .as_ref()
        .is_some_and(|s| s.sid == sid)
}

pub(crate) struct Shot {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) full: bool,
    pub(crate) tiles: Vec<(frame::Rect, Vec<u8>)>,
}

/// Снимок и изменившиеся плитки относительно прежнего. `None` вместо снимка — экран сейчас не снять.
pub(crate) fn shoot(
    backend: &dyn Backend,
    monitor: &Monitor,
    previous: Option<Image>,
    eco: bool,
) -> (Option<Image>, Option<Shot>) {
    let Some(mut image) = backend.capture(monitor) else {
        return (None, None);
    };
    let quality = if eco {
        image = frame::economy(&image);
        ECONOMY_QUALITY
    } else {
        QUALITY
    };
    let full = previous
        .as_ref()
        .is_none_or(|p| p.width != image.width || p.height != image.height);
    let mut tiles = Vec::new();
    for rect in frame::changed(previous.as_ref(), &image) {
        match backend.encode_jpeg(&image, rect, quality) {
            Some(jpeg) => tiles.push((rect, jpeg)),
            None => return (None, None),
        }
    }
    let shot = Shot {
        width: image.width,
        height: image.height,
        full,
        tiles,
    };
    (Some(image), Some(shot))
}

/// Следующий кадр: сразу, если экран изменился; иначе ждём изменения недолго.
pub async fn frame(
    State(node): State<Arc<Node>>,
    Path(sid): Path<String>,
    req: Request,
) -> AppResult<Response> {
    let (device, origin, body) = admit(&node, req, false).await?;
    let (request, seq, keys, capture) = with_session(
        &node,
        &sid,
        &device,
        origin,
        wire::FRAME,
        &body,
        |session, message| {
            Ok((
                serde_json::from_slice::<FrameRequest>(&message.plain)?,
                message.seq,
                Arc::clone(&session.keys),
                Arc::clone(&session.capture),
            ))
        },
    )?;
    // Пока на телефоне не подтвердили, ничего не снимается: ждём недолго и отвечаем «ждём».
    let asked = Instant::now();
    loop {
        let consent = node
            .remote
            .host
            .session
            .lock()
            .expect("remote session lock")
            .as_mut()
            .filter(|s| s.sid == sid)
            .map(|s| {
                s.last_seen = Instant::now();
                s.banner.consent()
            })
            .ok_or_else(|| gone(&node, &sid, &device.device_id))?;
        if consent == Consent::Granted {
            break;
        }
        if asked.elapsed() >= FRAME_WAIT {
            let sealed = keys.seal_to_controller(wire::FRAME, seq, frame::waiting(0))?;
            return Ok(octets(sealed));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let mut capture = capture.lock().await;
    let backend = node.remote.backend();
    let monitors = backend.monitors();
    if monitors.is_empty() {
        return Err(refused("remote_screen"));
    }
    let index = request.monitor.min(monitors.len() - 1);
    let monitor = monitors[index];
    if request.full || index != capture.monitor || request.eco != capture.eco {
        capture.previous = None;
        capture.monitor = index;
        capture.eco = request.eco;
    }
    let eco = request.eco;
    let interval = if eco {
        ECONOMY_INTERVAL
    } else {
        FRAME_INTERVAL
    };
    if let Some(s) = node
        .remote
        .host
        .session
        .lock()
        .expect("remote session lock")
        .as_mut()
        .filter(|s| s.sid == sid)
    {
        s.monitor = monitor;
    }
    let deadline = Instant::now() + FRAME_WAIT;
    let packet = loop {
        if let Some(taken) = capture.taken {
            tokio::time::sleep_until((taken + interval).into()).await;
        }
        if !alive(&node, &sid) {
            return Err(gone(&node, &sid, &device.device_id));
        }
        capture.taken = Some(Instant::now());
        let previous = capture.previous.take();
        let shooter = Arc::clone(&backend);
        let (image, shot) =
            tokio::task::spawn_blocking(move || shoot(shooter.as_ref(), &monitor, previous, eco))
                .await
                .map_err(|_| AppError::internal("capture failed"))?;
        capture.previous = image;
        let late = Instant::now() >= deadline;
        match shot {
            Some(shot) if !shot.tiles.is_empty() || late => {
                break frame::pack(shot.width, shot.height, index, shot.full, true, &shot.tiles);
            }
            None if late => {
                break frame::pack(monitor.w as u32, monitor.h as u32, index, false, false, &[]);
            }
            _ => {}
        }
    };
    // Пока снимали, сеанс могли закончить: снимок не отдаётся.
    {
        let mut slot = node
            .remote
            .host
            .session
            .lock()
            .expect("remote session lock");
        let session = slot
            .as_mut()
            .filter(|s| s.sid == sid)
            .ok_or_else(|| gone(&node, &sid, &device.device_id))?;
        session.last_seen = Instant::now();
    }
    let sealed = keys.seal_to_controller(wire::FRAME, seq, packet)?;
    Ok(octets(sealed))
}

fn octets(body: Vec<u8>) -> Response {
    (
        [(axum::http::header::CONTENT_TYPE, "application/octet-stream")],
        body,
    )
        .into_response()
}

#[derive(Serialize, Deserialize)]
pub struct InputRequest {
    pub events: Vec<InputEvent>,
}

pub async fn input(
    State(node): State<Arc<Node>>,
    Path(sid): Path<String>,
    req: Request,
) -> AppResult<Json<Value>> {
    let (device, origin, body) = admit(&node, req, false).await?;
    let backend = node.remote.backend();
    let sealed = with_session(
        &node,
        &sid,
        &device,
        origin,
        wire::INPUT,
        &body,
        |session, message| {
            let request: InputRequest = serde_json::from_slice(&message.plain)?;
            if request.events.len() > MAX_EVENTS {
                return Err(AppError::bad_request("too many events"));
            }
            // Ещё не подтвердили: ввод отбрасывается и не копится.
            if session.banner.consent() != Consent::Granted {
                return session.keys.seal_to_controller(
                    wire::INPUT,
                    message.seq,
                    b"{\"ok\":true}".to_vec(),
                );
            }
            // «Отпустить всё» окно шлёт само, это не действие человека.
            if request
                .events
                .iter()
                .any(|e| !matches!(e, InputEvent::Release))
            {
                session.last_input = Instant::now();
            }
            let monitor = session.monitor;
            // Пропавшая посылка могла нести отпускание клавиши: сначала отпускаем всё.
            let mut actions = if message.skipped {
                session.held.release()
            } else {
                Vec::new()
            };
            actions.extend(
                request
                    .events
                    .iter()
                    .flat_map(|e| session.held.apply(e, &monitor)),
            );
            backend.input(&actions);
            session
                .keys
                .seal_to_controller(wire::INPUT, message.seq, b"{\"ok\":true}".to_vec())
        },
    )?;
    Ok(Json(json!({ "box": crypto::b64_encode(&sealed) })))
}

/// Управляющий отключился.
pub async fn bye(
    State(node): State<Arc<Node>>,
    Path(sid): Path<String>,
    req: Request,
) -> AppResult<Json<Value>> {
    let (device, origin, body) = admit(&node, req, false).await?;
    with_session(
        &node,
        &sid,
        &device,
        origin,
        wire::BYE,
        &body,
        |_, _| Ok(()),
    )?;
    let owner = Arc::clone(&node);
    let _ = tokio::task::spawn_blocking(move || end(&owner, Some(&sid), "controller")).await;
    Ok(Json(json!({ "ok": true })))
}

/// Изменение настройки на этом компьютере.
pub struct Change<'a> {
    pub enabled: bool,
    /// Новый пароль доступа.
    pub password: Option<&'a str>,
}

/// Включить, выключить или сменить пароль. Только взрослый; включение и смена пароля — опасное действие (пароль
/// и второй фактор программы, если они включены). Любое выключение и смена пароля обрывают идущий сеанс.
pub fn configure(
    node: &Arc<Node>,
    change: Change<'_>,
    proof: &crate::security::Proof<'_>,
) -> AppResult<()> {
    crate::child_mode::require_adult(node, "remote control settings")?;
    let config = store::host(node)?;
    if change.enabled && !node.remote.can_host() {
        return Err(refused("remote_unsupported"));
    }
    if let Some(password) = change.password {
        let length = password.chars().count();
        if !(MIN_PASSWORD..=MAX_PASSWORD).contains(&length) {
            return Err(error(StatusCode::BAD_REQUEST, "remote_password_short"));
        }
    } else if change.enabled && config.password_hash.is_none() {
        return Err(error(StatusCode::BAD_REQUEST, "remote_password_needed"));
    }
    if change.password.is_some() || (change.enabled && !config.enabled) {
        crate::security::confirm(node, proof)?;
    }
    // Только после подтверждения: иначе по этому отказу можно было бы подбирать пароль программы.
    if let Some(password) = change.password {
        if crate::vault::verify_password(node, password)
            || crate::security::is_app_password(node, password)?
        {
            return Err(error(StatusCode::BAD_REQUEST, "remote_password_reused"));
        }
    }
    let hash = change.password.map(hash_password);
    apply_settings(node, hash.as_deref(), change.enabled)?;
    node.remote
        .host
        .pending
        .lock()
        .expect("pending lock")
        .clear();
    if !change.enabled {
        end(node, None, "disabled");
    } else if hash.is_some() {
        end(node, None, "password");
    }
    if hash.is_some() {
        files::end_all(node, "password");
    }
    let what = match (config.enabled, change.enabled, hash.is_some()) {
        (false, true, _) => Some("Управление этим компьютером разрешено"),
        (true, false, _) => Some("Управление этим компьютером запрещено"),
        (_, _, true) => Some("Изменён пароль доступа к этому устройству"),
        _ => None,
    };
    if let Some(what) = what {
        crate::applog::important(node, "warn", "security", what, "");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::backend::Fake;
    use std::collections::HashMap;

    fn node() -> (Arc<Node>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let node = Node::open(crate::db::NodeConfig {
            data_dir: dir.path().to_path_buf(),
            node_name: "host".into(),
            local_port: 0,
            peer_port: 4000,
            advertise_url: None,
        })
        .unwrap();
        node.remote.use_fake_for_tests(Arc::new(Fake::new(None)));
        (node, dir)
    }

    /// Пароль сменили, пока проверялся прежний: сеанс не открывается, сброшенный счётчик не затирается.
    #[test]
    fn a_session_does_not_start_after_the_password_changed_during_the_check() {
        let (node, _dir) = node();
        apply_settings(&node, Some("old"), true).unwrap();
        let attempt = reserve_attempt(&node, Purpose::Screen)
            .unwrap()
            .ok()
            .unwrap();
        assert_eq!((attempt.hash.as_str(), attempt.failures), ("old", 1));
        apply_settings(&node, Some("new"), true).unwrap();
        let config = store::host(&node).unwrap();
        assert_eq!((config.failures, config.next_attempt_at), (0, 0));

        let (mine, theirs) = (wire::ephemeral().unwrap(), wire::ephemeral().unwrap());
        let public = theirs.public.clone();
        let keys = Arc::new(wire::derive(mine, &public, "sid", "transcript").unwrap());
        let device = AuthenticatedDevice {
            device_id: "other".into(),
            network_id: "n".into(),
            name: "Other".into(),
            public_key: String::new(),
        };
        let reply = start_session(
            &node,
            Start {
                sid: "sid".into(),
                device,
                origin: Origin::Home("192.168.1.2".parse().unwrap()),
                keys,
                generation: attempt.generation,
                monitor: 0,
            },
        );
        assert!(!reply.ok);
        assert_eq!(reply.error, "remote_refused");
        assert!(current(&node).is_none());
    }

    /// Номер настройки и хеш читаются только согласованной парой, даже если пароль меняют в это же время.
    #[test]
    fn the_checked_hash_always_matches_its_settings_number() {
        let (node, _dir) = node();
        apply_settings(&node, Some("h1"), true).unwrap();
        let done = AtomicBool::new(false);
        let mut seen: HashMap<u64, String> = HashMap::new();
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for number in 2..150u64 {
                    apply_settings(&node, Some(&format!("h{number}")), true).unwrap();
                }
                done.store(true, Ordering::SeqCst);
            });
            while !done.load(Ordering::SeqCst) {
                if let Ok(attempt) = reserve_attempt(&node, Purpose::Screen).unwrap() {
                    seen.insert(attempt.generation, attempt.hash);
                }
            }
        });
        assert!(!seen.is_empty());
        for (number, hash) in seen {
            assert_eq!(hash, format!("h{number}"));
        }
    }

    #[test]
    fn only_a_salted_hash_is_stored_and_delays_grow() {
        let a = hash_password("correct horse");
        assert!(a.starts_with("argon2id$") && !a.contains("correct"));
        assert_ne!(a, hash_password("correct horse"));
        assert!(password_matches(&a, "correct horse"));
        assert!(!password_matches(&a, "correct horsf"));
        assert!(!password_matches("plain", "plain"));
        assert_eq!(
            (1..=6).map(delay_after).collect::<Vec<_>>(),
            vec![2, 4, 8, 16, LOCKOUT_SECS, LOCKOUT_SECS]
        );
    }
}
