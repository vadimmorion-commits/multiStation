//! Показывающий компьютер: начать и остановить показ, принять зрителя и отдавать ему кадры.

use super::{ended, error, home_base, member, refused, transcript};
use crate::crypto;
use crate::db::Node;
use crate::error::{AppError, AppResult};
use crate::remote::backend::{Backend, Banner, Monitor};
use crate::remote::{frame, host, source_allowed, wire};
use crate::sync::AuthenticatedDevice;
use axum::extract::{ConnectInfo, Path, Request, State as Shared};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_BODY: usize = 16 * 1024;
/// Как часто приглашение повторяется, пока зритель не подключился (его программа могла быть закрыта).
pub(crate) const INVITE_EVERY: Duration = Duration::from_secs(5);
/// Свой ограничитель показа.
const SESSION_RPS: u32 = 100;
/// Сколько окно напоминает, чем закончился показ.
const LAST_KEPT: Duration = Duration::from_secs(120);
/// Сколько начало показа ждёт ответа на приглашение; дальше оно доходит в фоне.
const INVITE_WAIT: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct State {
    current: Mutex<Option<Share>>,
    /// Последний закончившийся показ: окно объясняет, почему он прекратился.
    last: Mutex<Option<(Instant, Value)>>,
    /// Начинается по одному: пока создаётся плашка, второй запрос ждёт.
    starting: tokio::sync::Mutex<()>,
}

struct Share {
    id: String,
    device_id: String,
    device_name: String,
    base: String,
    /// Монитор, на который показывающий согласился. Пропал — другой вместо него не показывается.
    monitor: Monitor,
    started: Instant,
    started_at: i64,
    /// Последнее приглашение дошло.
    delivered: bool,
    invited: Instant,
    viewer: Option<Viewer>,
    capture: Arc<tokio::sync::Mutex<Capture>>,
    /// Плашка на экране; снимается вместе с показом.
    banner: Box<dyn Banner>,
    window: (Instant, u32),
    runtime: tokio::runtime::Handle,
}

/// Подключившийся зритель.
struct Viewer {
    ip: IpAddr,
    keys: Arc<wire::Keys>,
    last_seen: Instant,
    frame_seq: u64,
    bye_seq: u64,
}

#[derive(Default)]
struct Capture {
    eco: bool,
    previous: Option<frame::Image>,
    taken: Option<Instant>,
}

impl State {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Share>> {
        self.current.lock().expect("screen share lock")
    }

    pub(crate) fn is_session(&self, id: &str, ip: IpAddr) -> bool {
        self.lock().as_ref().is_some_and(|s| {
            s.id == id && s.viewer.as_ref().is_some_and(|v| v.ip == ip.to_canonical())
        })
    }
}

/// Идущий показ для интерфейса этого компьютера.
pub fn current(node: &Node) -> Option<Value> {
    node.screen_share.sharer.lock().as_ref().map(|s| {
        json!({
            "id": s.id,
            "device_id": s.device_id,
            "device_name": s.device_name,
            "started_at": s.started_at,
            "delivered": s.delivered,
            "watching": s.viewer.is_some(),
        })
    })
}

/// Чем закончился последний показ.
pub fn last(node: &Node) -> Option<Value> {
    node.screen_share
        .sharer
        .last
        .lock()
        .expect("screen share lock")
        .as_ref()
        .filter(|(at, _)| at.elapsed() < LAST_KEPT)
        .map(|(_, v)| v.clone())
}

/// Начать показ монитора `monitor` устройству `device_id`. Сначала плашка: без неё показа нет.
pub async fn start(node: &Arc<Node>, device_id: &str, monitor: usize) -> AppResult<Value> {
    crate::child_mode::require_adult(node, "screen share")?;
    if !node.remote.can_host() {
        return Err(refused("share_unsupported"));
    }
    let _one_at_a_time = node.screen_share.sharer.starting.lock().await;
    if node.screen_share.sharer.lock().is_some() {
        return Err(refused("share_busy"));
    }
    let target = member(node, device_id)?.ok_or_else(|| refused("share_blocked"))?;
    let base = home_base(node, &target)?;

    let id = uuid::Uuid::new_v4().simple().to_string();
    let stopped = Arc::new(AtomicBool::new(false));
    let on_stop = {
        let node = Arc::downgrade(node);
        let id = id.clone();
        let stopped = Arc::clone(&stopped);
        Box::new(move || {
            stopped.store(true, Ordering::SeqCst);
            if let Some(node) = node.upgrade() {
                end(&node, Some(&id), "local");
            }
        })
    };
    let backend = node.remote.backend();
    let name = target.name.clone();
    let (chosen, banner) = tokio::task::spawn_blocking(move || {
        let monitors = backend.monitors();
        let chosen = monitors.get(monitor).or(monitors.first()).copied();
        let banner = chosen.and_then(|_| backend.share_banner(&name, on_stop));
        (chosen, banner)
    })
    .await
    .map_err(|_| AppError::internal("screen share failed"))?;
    let chosen = chosen.ok_or_else(|| refused("share_screen"))?;
    let banner = banner.ok_or_else(|| refused("share_banner"))?;
    {
        let mut slot = node.screen_share.sharer.lock();
        if stopped.load(Ordering::SeqCst) {
            return Err(refused("share_ended"));
        }
        let now = Instant::now();
        *slot = Some(Share {
            id: id.clone(),
            device_id: device_id.to_string(),
            device_name: target.name.clone(),
            base,
            monitor: chosen,
            started: now,
            started_at: crypto::now_unix(),
            delivered: false,
            invited: now,
            viewer: None,
            capture: Default::default(),
            banner,
            window: (now, 0),
            runtime: tokio::runtime::Handle::current(),
        });
    }
    *node
        .screen_share
        .sharer
        .last
        .lock()
        .expect("screen share lock") = None;
    crate::applog::important(
        node,
        "warn",
        "security",
        "Начат показ экрана",
        &format!("{} ({device_id})", target.name),
    );
    let _ =
        crate::notifications::emit(node, "security", "Вы показываете экран", &target.name, None);
    // Зритель может быть выключен: показывающий не ждёт, пока истечёт соединение.
    let sending = {
        let node = Arc::clone(node);
        let id = id.clone();
        tokio::spawn(async move { invite(&node, &id).await })
    };
    let _ = tokio::time::timeout(INVITE_WAIT, sending).await;
    spawn_watchdog(Arc::clone(node), id);
    Ok(current(node).map_or_else(
        || json!({ "ok": false, "error": last(node).map(|l| l["reason"].clone()) }),
        |sharing| json!({ "ok": true, "sharing": sharing }),
    ))
}

/// Отправить приглашение. Явный отказ зрителя заканчивает показ; молчание — нет, приглашение повторится.
async fn invite(node: &Arc<Node>, id: &str) {
    let Some((base, device_id)) = node
        .screen_share
        .sharer
        .lock()
        .as_mut()
        .filter(|s| s.id == id && s.viewer.is_none())
        .map(|s| {
            s.invited = Instant::now();
            (s.base.clone(), s.device_id.clone())
        })
    else {
        return;
    };
    let sent = crate::sync::signed_post_json(
        node,
        &format!("{base}/api/peer/screen-share/invite"),
        json!({ "v": 1, "to": device_id, "id": id }),
    )
    .await;
    let status = sent.ok().map(|r| r.status());
    match status {
        // Старая версия не знает этих маршрутов.
        Some(StatusCode::NOT_FOUND) => {
            end(node, Some(id), "unsupported");
        }
        Some(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) => {
            end(node, Some(id), "refused");
        }
        _ => {
            if let Some(s) = node
                .screen_share
                .sharer
                .lock()
                .as_mut()
                .filter(|s| s.id == id)
            {
                s.delivered = status.is_some_and(|s| s.is_success());
            }
        }
    }
}

/// Заканчивает показ (`id` — только этот): снимает плашку, пишет журнал, сообщает зрителю.
pub fn end(node: &Arc<Node>, id: Option<&str>, reason: &str) -> bool {
    let share = {
        let mut slot = node.screen_share.sharer.lock();
        if !slot
            .as_ref()
            .is_some_and(|s| id.is_none_or(|id| s.id == id))
        {
            return false;
        }
        let Some(share) = slot.take() else {
            return false;
        };
        share
    };
    let Share {
        id,
        device_id,
        device_name,
        base,
        started,
        banner,
        runtime,
        ..
    } = share;
    drop(banner);
    let seconds = started.elapsed().as_secs();
    *node
        .screen_share
        .sharer
        .last
        .lock()
        .expect("screen share lock") = Some((
        Instant::now(),
        json!({ "id": id, "device_name": device_name, "reason": reason }),
    ));
    crate::applog::important(
        node,
        "info",
        "security",
        "Показ экрана закончен",
        &format!("{device_name} ({device_id}), {seconds} с, причина: {reason}"),
    );
    let _ = crate::notifications::emit(
        node,
        "security",
        "Показ экрана закончен",
        &format!("{device_name}: {seconds} с"),
        None,
    );
    // Убрать приглашение у зрителя, если закончил не он. Не дошло — приглашение истечёт само.
    if !matches!(reason, "viewer" | "declined" | "shutdown") {
        let node = Arc::clone(node);
        runtime.spawn(async move {
            let url = format!("{base}/api/peer/screen-share/cancel");
            let _ = crate::sync::signed_post_json(&node, &url, json!({ "id": id })).await;
        });
    }
    true
}

/// Следит за показом, пока он идёт: зритель не пришёл или пропал, устройство отключили, плашки нет.
fn spawn_watchdog(node: Arc<Node>, id: String) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(250)).await;
            if !watch(&node, &id) {
                break;
            }
        }
    });
}

/// `false` — этого показа больше нет.
fn watch(node: &Arc<Node>, id: &str) -> bool {
    let (device_id, banner, waiting, idle, again) = {
        let slot = node.screen_share.sharer.lock();
        let Some(s) = slot.as_ref().filter(|s| s.id == id) else {
            return false;
        };
        (
            s.device_id.clone(),
            s.banner.alive(),
            s.viewer.is_none().then(|| s.started.elapsed()),
            s.viewer.as_ref().map(|v| v.last_seen.elapsed()),
            s.viewer.is_none() && s.invited.elapsed() >= INVITE_EVERY,
        )
    };
    let reason = if node.shutdown_requested() {
        Some("shutdown")
    } else if !banner {
        Some("banner")
    } else if waiting.is_some_and(|w| w > node.screen_share.join_wait()) {
        Some("no_answer")
    } else if idle.is_some_and(|i| i > node.screen_share.silence()) {
        Some("lost")
    } else if crate::child_mode::is_child(node) {
        Some("child")
    } else if !matches!(member(node, &device_id), Ok(Some(_))) {
        Some("blocked")
    } else {
        None
    };
    if let Some(reason) = reason {
        end(node, Some(id), reason);
        return false;
    }
    if again {
        let node = Arc::clone(node);
        let id = id.to_string();
        tokio::spawn(async move { invite(&node, &id).await });
    }
    true
}

/// Общие проверки каждого запроса зрителя: домашняя сеть, подпись устройства семьи, не заблокированное.
/// `handshake` — одноразовый номер подписи тратится; внутри показа повтор отсекают счётчики канала.
pub(super) async fn admit(
    node: &Arc<Node>,
    req: Request,
    handshake: bool,
) -> AppResult<(AuthenticatedDevice, IpAddr, Vec<u8>)> {
    let (parts, body) = req.into_parts();
    let ip = parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip().to_canonical())
        .filter(|ip| source_allowed(node, ip))
        .ok_or_else(|| error(StatusCode::FORBIDDEN, "share_not_home"))?;
    let body = axum::body::to_bytes(body, MAX_BODY)
        .await
        .map_err(|_| AppError::new(StatusCode::PAYLOAD_TOO_LARGE, "body is too large"))?;
    let path = parts.uri.path();
    let device = if handshake {
        crate::sync::verify_peer_request(node, &parts.headers, "POST", path, &body)?
    } else {
        crate::sync::verify_peer_signature(node, &parts.headers, "POST", path, &body)?.0
    };
    if member(node, &device.device_id)?.is_none()
        || crate::knocks::is_blacklisted(node, &ip.to_string())
    {
        return Err(error(StatusCode::FORBIDDEN, "share_blocked"));
    }
    Ok((device, ip, body.to_vec()))
}

#[derive(Deserialize)]
struct Hello {
    v: u32,
    to: String,
    id: String,
    eph: String,
}

/// Зритель подключается: только тот, кому показ предназначен.
pub async fn hello(Shared(node): Shared<Arc<Node>>, req: Request) -> AppResult<Json<Value>> {
    let (device, ip, body) = admit(&node, req, true).await?;
    let hello: Hello = serde_json::from_slice(&body)?;
    let identity = node.identity();
    if hello.v != 1 || hello.to != identity.device_id {
        return Err(AppError::bad_request("unexpected hello"));
    }
    let mine = wire::ephemeral()?;
    let public = mine.public.clone();
    let transcript = transcript(
        &device.network_id,
        &device.device_id,
        &identity.device_id,
        &hello.id,
        &hello.eph,
        &public,
    );
    let signature = crypto::sign(&crate::db::signing_key(&identity)?, transcript.as_bytes());
    let keys = wire::derive(mine, &hello.eph, &hello.id, &transcript)?;
    {
        let mut slot = node.screen_share.sharer.lock();
        let share = slot
            .as_mut()
            .filter(|s| s.id == hello.id && s.device_id == device.device_id)
            .ok_or_else(ended)?;
        // Повторное подключение того же устройства — новые ключи и весь экран заново.
        share.viewer = Some(Viewer {
            ip,
            keys: Arc::new(keys),
            last_seen: Instant::now(),
            frame_seq: 0,
            bye_seq: 0,
        });
        share.capture = Default::default();
    }
    Ok(Json(json!({ "eph": public, "sig": signature })))
}

#[derive(Deserialize)]
struct Sealed {
    seq: u64,
    r#box: String,
}

#[derive(Serialize, Deserialize, Default)]
pub struct FrameRequest {
    /// Нужен весь экран.
    #[serde(default)]
    pub full: bool,
    /// Экономный режим.
    #[serde(default)]
    pub eco: bool,
}

struct Turn {
    plain: Vec<u8>,
    seq: u64,
    keys: Arc<wire::Keys>,
    monitor: Monitor,
    capture: Arc<tokio::sync::Mutex<Capture>>,
}

/// Сообщение идущего показа: то же устройство и адрес, номер только растёт, шифр сходится.
fn with_share(
    node: &Node,
    id: &str,
    device: &AuthenticatedDevice,
    ip: IpAddr,
    channel: u8,
    body: &[u8],
) -> AppResult<Turn> {
    let message: Sealed = serde_json::from_slice(body)?;
    let sealed = crypto::b64_decode(&message.r#box)?;
    let mut slot = node.screen_share.sharer.lock();
    let share = slot
        .as_mut()
        .filter(|s| s.id == id && s.device_id == device.device_id)
        .ok_or_else(ended)?;
    if share.window.0.elapsed() >= Duration::from_secs(1) {
        share.window = (Instant::now(), 0);
    }
    share.window.1 += 1;
    if share.window.1 > SESSION_RPS {
        return Err(error(StatusCode::TOO_MANY_REQUESTS, "share_busy"));
    }
    let viewer = share
        .viewer
        .as_mut()
        .filter(|v| v.ip == ip)
        .ok_or_else(ended)?;
    let last = if channel == wire::FRAME {
        viewer.frame_seq
    } else {
        viewer.bye_seq
    };
    if message.seq <= last {
        return Err(refused("share_replay"));
    }
    let plain = viewer
        .keys
        .open_from_controller(channel, message.seq, &sealed)?;
    if channel == wire::FRAME {
        viewer.frame_seq = message.seq;
    } else {
        viewer.bye_seq = message.seq;
    }
    viewer.last_seen = Instant::now();
    Ok(Turn {
        plain,
        seq: message.seq,
        keys: Arc::clone(&viewer.keys),
        monitor: share.monitor,
        capture: Arc::clone(&share.capture),
    })
}

fn alive(node: &Node, id: &str) -> bool {
    node.screen_share
        .sharer
        .lock()
        .as_ref()
        .is_some_and(|s| s.id == id)
}

/// Следующий кадр: сразу, если экран изменился; иначе ждём изменения недолго.
pub async fn frame(
    Shared(node): Shared<Arc<Node>>,
    Path(id): Path<String>,
    req: Request,
) -> AppResult<Response> {
    let (device, ip, body) = admit(&node, req, false).await?;
    let turn = with_share(&node, &id, &device, ip, wire::FRAME, &body)?;
    let request: FrameRequest = serde_json::from_slice(&turn.plain)?;
    let mut capture = turn.capture.lock().await;
    let backend: Arc<dyn Backend> = node.remote.backend();
    if request.full || request.eco != capture.eco {
        capture.previous = None;
        capture.eco = request.eco;
    }
    let eco = request.eco;
    let interval = if eco {
        host::ECONOMY_INTERVAL
    } else {
        host::FRAME_INTERVAL
    };
    let deadline = Instant::now() + host::FRAME_WAIT;
    let packet = loop {
        if let Some(taken) = capture.taken {
            tokio::time::sleep_until((taken + interval).into()).await;
        }
        if !alive(&node, &id) {
            return Err(ended());
        }
        capture.taken = Some(Instant::now());
        let previous = capture.previous.take();
        let shooter = Arc::clone(&backend);
        let monitor = turn.monitor;
        let (image, shot) = tokio::task::spawn_blocking(move || {
            // Только тот монитор, на который согласились: сменился — не показываем ничего.
            if !shooter.monitors().contains(&monitor) {
                return (None, None);
            }
            host::shoot(shooter.as_ref(), &monitor, previous, eco)
        })
        .await
        .map_err(|_| AppError::internal("capture failed"))?;
        capture.previous = image;
        let late = Instant::now() >= deadline;
        match shot {
            Some(shot) if !shot.tiles.is_empty() || late => {
                break frame::pack(shot.width, shot.height, 0, shot.full, true, &shot.tiles);
            }
            None if late => {
                break frame::pack(monitor.w as u32, monitor.h as u32, 0, false, false, &[]);
            }
            _ => {}
        }
    };
    // Пока снимали, показ могли остановить: снимок не отдаётся.
    if !alive(&node, &id) {
        return Err(ended());
    }
    let sealed = turn
        .keys
        .seal_to_controller(wire::FRAME, turn.seq, packet)?;
    Ok((
        [(axum::http::header::CONTENT_TYPE, "application/octet-stream")],
        sealed,
    )
        .into_response())
}

/// Зритель закрыл окно.
pub async fn bye(
    Shared(node): Shared<Arc<Node>>,
    Path(id): Path<String>,
    req: Request,
) -> AppResult<Json<Value>> {
    let (device, ip, body) = admit(&node, req, false).await?;
    with_share(&node, &id, &device, ip, wire::BYE, &body)?;
    end(&node, Some(&id), "viewer");
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct Decline {
    id: String,
}

/// Зритель отказался смотреть.
pub async fn decline(Shared(node): Shared<Arc<Node>>, req: Request) -> AppResult<Json<Value>> {
    let (device, _, body) = admit(&node, req, true).await?;
    let decline: Decline = serde_json::from_slice(&body)?;
    let mine = node
        .screen_share
        .sharer
        .lock()
        .as_ref()
        .is_some_and(|s| s.id == decline.id && s.device_id == device.device_id);
    if mine {
        end(&node, Some(&decline.id), "declined");
    }
    Ok(Json(json!({ "ok": true })))
}
