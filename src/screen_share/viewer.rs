//! Смотрящий компьютер или телефон: принять приглашение, подключиться и расшифровывать кадры для своего окна.

use super::sharer::{self, FrameRequest, INVITE_EVERY};
use super::{ended, error, home_base, member, refused, transcript};
use crate::crypto;
use crate::db::Node;
use crate::error::{AppError, AppResult};
use crate::remote::wire;
use axum::extract::{Request, State as Shared};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Приглашение, которое перестали повторять, исчезает.
const INVITE_TTL: Duration = Duration::from_secs(4 * INVITE_EVERY.as_secs());
const VIEW_IDLE: Duration = Duration::from_secs(120);
const MAX_INVITES: usize = 8;
const MAX_HANDLED: usize = 32;

#[derive(Default)]
pub struct State {
    /// По устройству-показывающему: у каждого не больше одного приглашения.
    invites: Mutex<HashMap<String, Invite>>,
    /// Принятые и отклонённые номера: повтор приглашения в пути их не возвращает.
    handled: Mutex<VecDeque<String>>,
    views: Mutex<HashMap<String, Arc<View>>>,
}

#[derive(Clone)]
struct Invite {
    id: String,
    device_name: String,
    seen: Instant,
}

struct View {
    device_id: String,
    base: String,
    id: String,
    keys: wire::Keys,
    frame: tokio::sync::Mutex<u64>,
    used: Mutex<Instant>,
}

impl State {
    fn invites(&self) -> std::sync::MutexGuard<'_, HashMap<String, Invite>> {
        let mut invites = self.invites.lock().expect("invites lock");
        invites.retain(|_, i| i.seen.elapsed() < INVITE_TTL);
        invites
    }

    pub(crate) fn forget_invites(&self) {
        self.invites.lock().expect("invites lock").clear();
    }

    fn handle(&self, id: &str) {
        let mut handled = self.handled.lock().expect("handled lock");
        handled.push_back(id.to_string());
        if handled.len() > MAX_HANDLED {
            handled.pop_front();
        }
    }

    fn is_handled(&self, id: &str) -> bool {
        self.handled
            .lock()
            .expect("handled lock")
            .iter()
            .any(|h| h == id)
    }
}

/// Ожидающие приглашения для интерфейса.
pub fn invites(node: &Node) -> Vec<Value> {
    node.screen_share
        .viewer
        .invites()
        .iter()
        .map(|(device_id, i)| {
            json!({ "id": i.id, "device_id": device_id, "device_name": i.device_name })
        })
        .collect()
}

#[derive(Deserialize)]
struct InviteBody {
    v: u32,
    to: String,
    id: String,
}

/// Номер идёт в адрес запросов: только буквы и цифры.
fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Приглашение от показывающего. Принимается только от взрослого устройства своей семьи из домашней сети.
pub async fn invite(Shared(node): Shared<Arc<Node>>, req: Request) -> AppResult<Json<Value>> {
    let (device, _, body) = sharer::admit(&node, req, true).await?;
    let body: InviteBody = serde_json::from_slice(&body)?;
    if body.v != 1 || body.to != node.identity().device_id || !id_ok(&body.id) {
        return Err(AppError::bad_request("unexpected invite"));
    }
    let adult = {
        let conn = node.db.lock().expect("db lock");
        crate::child_mode::trusted_adult(&conn, &device.device_id)?
    };
    if !adult {
        return Err(error(StatusCode::FORBIDDEN, "share_child"));
    }
    let state = &node.screen_share.viewer;
    if state.is_handled(&body.id) {
        return Ok(Json(json!({ "ok": true })));
    }
    let new = {
        let mut invites = state.invites();
        if invites.len() >= MAX_INVITES && !invites.contains_key(&device.device_id) {
            return Err(error(StatusCode::TOO_MANY_REQUESTS, "share_busy"));
        }
        let old = invites.insert(
            device.device_id.clone(),
            Invite {
                id: body.id.clone(),
                device_name: device.name.clone(),
                seen: Instant::now(),
            },
        );
        old.is_none_or(|o| o.id != body.id)
    };
    if new {
        let _ = crate::notifications::emit(
            &node,
            "security",
            "Вам показывают экран",
            &device.name,
            None,
        );
    }
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct Cancel {
    id: String,
}

/// Показывающий остановил показ раньше, чем приглашение приняли.
pub async fn cancel(Shared(node): Shared<Arc<Node>>, req: Request) -> AppResult<Json<Value>> {
    let (device, _, body) = sharer::admit(&node, req, true).await?;
    let cancel: Cancel = serde_json::from_slice(&body)?;
    let mut invites = node.screen_share.viewer.invites();
    if invites
        .get(&device.device_id)
        .is_some_and(|i| i.id == cancel.id)
    {
        invites.remove(&device.device_id);
    }
    Ok(Json(json!({ "ok": true })))
}

fn pending(node: &Node, id: &str) -> Option<(String, Invite)> {
    node.screen_share
        .viewer
        .invites()
        .iter()
        .find(|(_, i)| i.id == id)
        .map(|(d, i)| (d.clone(), i.clone()))
}

async fn post(node: &Node, url: &str, body: Value) -> AppResult<Vec<u8>> {
    let unreachable = || error(StatusCode::BAD_GATEWAY, "share_unreachable");
    let response = crate::sync::signed_post_json(node, url, body)
        .await
        .map_err(|_| unreachable())?;
    let status = response.status();
    let bytes = response.bytes().await.map_err(|_| unreachable())?;
    match status {
        s if s.is_success() => Ok(bytes.to_vec()),
        StatusCode::GONE => Err(ended()),
        // 401 и 403 своему окну не передаются: свой узел счёл бы их неудачным входом.
        _ => Err(refused("share_refused")),
    }
}

/// «Смотреть»: договориться о ключах с показывающим. Смотреть можно и из детского профиля.
pub async fn watch(node: &Arc<Node>, id: &str) -> AppResult<Value> {
    let (device_id, invite) = pending(node, id).ok_or_else(ended)?;
    let sharer = member(node, &device_id)?.ok_or_else(ended)?;
    let base = home_base(node, &sharer)?;
    let me = node.identity().device_id;
    let network = node.network_id().unwrap_or_default();
    let mine = wire::ephemeral()?;
    let public = mine.public.clone();
    let hello: Value = serde_json::from_slice(
        &post(
            node,
            &format!("{base}/api/peer/screen-share/hello"),
            json!({ "v": 1, "to": device_id, "id": id, "eph": public }),
        )
        .await?,
    )?;
    let field = |name: &str| hello[name].as_str().unwrap_or_default();
    let theirs = field("eph").to_string();
    let transcript = transcript(&network, &me, &device_id, id, &public, &theirs);
    // Подпись ключом именно этого устройства: чужой экран за него не выдаётся.
    if !crypto::verify(&sharer.public_key, transcript.as_bytes(), field("sig")) {
        return Err(refused("share_refused"));
    }
    let keys = wire::derive(mine, &theirs, id, &transcript)?;
    let view = uuid::Uuid::new_v4().simple().to_string();
    let state = &node.screen_share.viewer;
    state.handle(id);
    state.invites().remove(&device_id);
    {
        let mut views = state.views.lock().expect("views lock");
        views.retain(|_, v| v.used.lock().expect("view lock").elapsed() < VIEW_IDLE);
        views.insert(
            view.clone(),
            Arc::new(View {
                device_id,
                base,
                id: id.to_string(),
                keys,
                frame: Default::default(),
                used: Mutex::new(Instant::now()),
            }),
        );
    }
    crate::applog::important(
        node,
        "info",
        "security",
        "Открыт просмотр чужого экрана",
        &invite.device_name,
    );
    Ok(json!({ "ok": true, "view": view, "device_name": invite.device_name }))
}

/// «Не сейчас».
pub async fn dismiss(node: &Arc<Node>, id: &str) -> AppResult<()> {
    let Some((device_id, _)) = pending(node, id) else {
        return Ok(());
    };
    node.screen_share.viewer.handle(id);
    node.screen_share.viewer.invites().remove(&device_id);
    // Не дошло — показывающий сам закончит по сроку ожидания.
    if let Some(sharer) = member(node, &device_id)? {
        if let Ok(base) = home_base(node, &sharer) {
            let url = format!("{base}/api/peer/screen-share/decline");
            let _ = post(node, &url, json!({ "id": id })).await;
        }
    }
    Ok(())
}

fn forget(node: &Node, view_id: &str) -> Option<Arc<View>> {
    node.screen_share
        .viewer
        .views
        .lock()
        .expect("views lock")
        .remove(view_id)
}

/// Следующий кадр: пакет [`crate::remote::frame::pack`].
pub async fn frame(node: &Arc<Node>, view_id: &str, request: FrameRequest) -> AppResult<Vec<u8>> {
    let view = node
        .screen_share
        .viewer
        .views
        .lock()
        .expect("views lock")
        .get(view_id)
        .cloned()
        .ok_or_else(ended)?;
    // Показывающего отключили от семьи — своё окно тоже закрывается.
    if member(node, &view.device_id)?.is_none() {
        forget(node, view_id);
        return Err(ended());
    }
    *view.used.lock().expect("view lock") = Instant::now();
    let mut seq = view.frame.lock().await;
    *seq += 1;
    let sealed = view
        .keys
        .seal_to_host(wire::FRAME, *seq, serde_json::to_vec(&request)?)?;
    let answer = post(
        node,
        &format!("{}/api/peer/screen-share/s/{}/frame", view.base, view.id),
        json!({ "seq": *seq, "box": crypto::b64_encode(&sealed) }),
    )
    .await
    .inspect_err(|e| {
        if e.code == Some("share_ended") {
            forget(node, view_id);
        }
    })?;
    view.keys.open_from_host(wire::FRAME, *seq, &answer)
}

/// Закрыть окно просмотра: показывающий заканчивает показ.
pub async fn close(node: &Arc<Node>, view_id: &str) {
    let Some(view) = forget(node, view_id) else {
        return;
    };
    let Ok(sealed) = view.keys.seal_to_host(wire::BYE, 1, b"{}".to_vec()) else {
        return;
    };
    let url = format!("{}/api/peer/screen-share/s/{}/bye", view.base, view.id);
    let _ = post(
        node,
        &url,
        json!({ "seq": 1, "box": crypto::b64_encode(&sealed) }),
    )
    .await;
}
