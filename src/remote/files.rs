//! Пароль доступа для файлов через интернет: тот же пароль, тот же счётчик ошибок и тот же журнал, что у управления
//! экраном. Дома проводник пароля не спрашивает, а запрос через интернет без него дальше этого модуля не проходит.
//!
//! Пароль передаётся как при открытии сеанса экрана: одноразовые ключи, подпись хозяина файлов по всему обмену
//! ([`wire`]), одна попытка на пару ключей. Верный пароль открывает доступ одному устройству на время: он кончается сам,
//! если к файлам долго не обращались, и сразу — при смене пароля, выключении файлов через интернет, отзыве или
//! блокировке устройства и закрытии программы. Обрыв связи его не отнимает: копирование продолжается без вопроса.

use super::host::{check_password, refusal, settings_still, Purpose, HANDSHAKE_TTL, MAX_PENDING};
use super::{internet, store, wire, Origin};
use crate::crypto;
use crate::db::Node;
use crate::error::{AppError, AppResult};
use crate::sync::AuthenticatedDevice;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Столько без единого обращения к файлам — и пароль нужен снова.
const IDLE_MS: u64 = 15 * 60_000;

pub(crate) struct FilesState {
    pending: Mutex<HashMap<String, Pending>>,
    /// Кому сейчас открыто: номер устройства → доступ.
    grants: Mutex<HashMap<String, Grant>>,
    idle_ms: AtomicU64,
}

impl Default for FilesState {
    fn default() -> Self {
        FilesState {
            pending: Mutex::default(),
            grants: Mutex::default(),
            idle_ms: AtomicU64::new(IDLE_MS),
        }
    }
}

struct Pending {
    device_id: String,
    keys: wire::Keys,
    created: Instant,
}

struct Grant {
    /// Ключ, которым устройство тогда подписалось: с другим ключом это уже другое устройство.
    public_key: String,
    name: String,
    journal: Option<i64>,
    used: Instant,
    used_at: i64,
}

#[derive(Serialize, Deserialize)]
pub struct Hello {
    pub v: u32,
    pub eph: String,
}

#[derive(Serialize, Deserialize)]
pub struct Unlock {
    pub sid: String,
    pub r#box: String,
}

/// Ответ на пароль (внутри зашифрованного канала).
#[derive(Serialize, Deserialize, Default)]
pub struct Reply {
    pub ok: bool,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub retry_after: i64,
}

fn idle(node: &Node) -> Duration {
    Duration::from_millis(node.remote.files.idle_ms.load(Ordering::SeqCst))
}

/// Только для тестов: короче срок «к файлам не обращались».
pub fn set_idle_for_tests(node: &Node, after_ms: u64) {
    let idle = &node.remote.files.idle_ms;
    idle.store(after_ms, Ordering::SeqCst);
}

/// Вводило ли это устройство пароль недавно. Обращение продлевает срок.
pub(crate) fn allowed(node: &Node, device: &AuthenticatedDevice) -> bool {
    let idle = idle(node);
    let mut grants = node.remote.files.grants.lock().expect("grants lock");
    match grants.get_mut(&device.device_id) {
        Some(g) if g.public_key == device.public_key && g.used.elapsed() < idle => {
            g.used = Instant::now();
            g.used_at = crypto::now_unix();
            true
        }
        _ => false,
    }
}

/// Что ответить тому, кому не открыто: ввести пароль или что его здесь ещё не задали.
pub(crate) fn why(node: &Node) -> AppResult<&'static str> {
    let set = store::host(node)?.password_hash.is_some();
    Ok(if set {
        "explorer_password"
    } else {
        "explorer_no_password_there"
    })
}

/// Первый шаг: одноразовые ключи. Пароль ещё не передаётся. Кто спрашивает, уже проверено проводником.
pub(crate) fn hello(node: &Node, device: &AuthenticatedDevice, body: &[u8]) -> AppResult<Value> {
    let hello: Hello = serde_json::from_slice(body)?;
    if hello.v != 1 {
        return Err(AppError::bad_request("unexpected hello"));
    }
    if store::host(node)?.password_hash.is_none() {
        return Err(refused("explorer_no_password_there"));
    }
    let identity = node.identity();
    let mine = wire::ephemeral()?;
    let public = mine.public.clone();
    let sid = uuid::Uuid::new_v4().simple().to_string();
    let transcript = wire::files_transcript(
        &device.network_id,
        &device.device_id,
        &identity.device_id,
        &sid,
        &hello.eph,
        &public,
    );
    let keys = wire::derive(mine, &hello.eph, &sid, &transcript)?;
    let signature = crypto::sign(&crate::db::signing_key(&identity)?, transcript.as_bytes());
    let mut pending = node.remote.files.pending.lock().expect("pending lock");
    pending.retain(|_, p| p.created.elapsed() < HANDSHAKE_TTL && p.device_id != device.device_id);
    if pending.len() >= MAX_PENDING {
        return Err(refused("explorer_busy"));
    }
    pending.insert(
        sid.clone(),
        Pending {
            device_id: device.device_id.clone(),
            keys,
            created: Instant::now(),
        },
    );
    Ok(json!({ "sid": sid, "eph": public, "sig": signature }))
}

/// Второй шаг: пароль. На одну пару ключей — одна попытка.
pub(crate) async fn unlock(
    node: &Arc<Node>,
    device: AuthenticatedDevice,
    body: &[u8],
) -> AppResult<Value> {
    let body: Unlock = serde_json::from_slice(body)?;
    let pending = {
        let mut pending = node.remote.files.pending.lock().expect("pending lock");
        let fits = pending.get(&body.sid).is_some_and(|p| {
            p.device_id == device.device_id && p.created.elapsed() < HANDSHAKE_TTL
        });
        fits.then(|| pending.remove(&body.sid)).flatten()
    }
    .ok_or_else(|| refused("explorer_busy"))?;
    let sealed = crypto::b64_decode(&body.r#box)?;
    let plain = pending.keys.open_from_controller(wire::OPEN, 1, &sealed)?;
    let password = String::from_utf8(plain).map_err(|_| AppError::bad_request("bad password"))?;
    // Отдельной задачей: занятая попытка доводится до конца, даже если соединение оборвалось.
    let owner = Arc::clone(node);
    let reply = tokio::spawn(async move { authorize(&owner, device, password).await })
        .await
        .map_err(|_| AppError::internal("password check failed"))??;
    let sealed = pending
        .keys
        .seal_to_controller(wire::OPEN, 1, serde_json::to_vec(&reply)?)?;
    Ok(json!({ "box": crypto::b64_encode(&sealed) }))
}

async fn authorize(
    node: &Arc<Node>,
    device: AuthenticatedDevice,
    password: String,
) -> AppResult<Reply> {
    let generation = {
        let _one_at_a_time = node.remote.host.one_check().await;
        match check_password(node, &device, password, Purpose::Files).await? {
            Ok(generation) => generation,
            Err((code, retry_after)) => {
                return Ok(Reply {
                    error: code.to_string(),
                    retry_after,
                    ..Default::default()
                })
            }
        }
    };
    // Замок настроек: пароль, сменённый в эту минуту, и выключенные файлы доступа уже не дают.
    let opened = settings_still(node, generation, || {
        internet::files_enabled(node) && {
            open(node, &device);
            true
        }
    });
    if opened != Some(true) {
        return Ok(Reply {
            error: "remote_refused".into(),
            ..Default::default()
        });
    }
    Ok(Reply {
        ok: true,
        ..Default::default()
    })
}

/// Открывает доступ. Уже открытый этому устройству продлевается, вторая запись в журнале не нужна.
fn open(node: &Arc<Node>, device: &AuthenticatedDevice) {
    if allowed(node, device) {
        return;
    }
    end_where(node, "idle", |id, _| id == device.device_id);
    let now = crypto::now_unix();
    let journal = store::session_started(
        node,
        &device.device_id,
        &device.name,
        now,
        true,
        store::FILES,
    );
    node.remote
        .files
        .grants
        .lock()
        .expect("grants lock")
        .insert(
            device.device_id.clone(),
            Grant {
                public_key: device.public_key.clone(),
                name: device.name.clone(),
                journal: journal.ok(),
                used: Instant::now(),
                used_at: now,
            },
        );
    crate::applog::important(
        node,
        "warn",
        "security",
        "Файлы через интернет открыты по паролю доступа",
        &format!("{} ({})", device.name, device.device_id),
    );
    let _ = crate::notifications::emit(
        node,
        "security",
        "К файлам этого устройства подключились через интернет",
        &device.name,
        None,
    );
}

fn end_where(node: &Node, reason: &str, which: impl Fn(&str, &Grant) -> bool) {
    let ended: Vec<(String, Grant)> = {
        let mut grants = node.remote.files.grants.lock().expect("grants lock");
        let ids: Vec<String> = grants
            .iter()
            .filter(|(id, g)| which(id, g))
            .map(|(id, _)| id.clone())
            .collect();
        ids.into_iter()
            .filter_map(|id| grants.remove(&id).map(|g| (id, g)))
            .collect()
    };
    for (id, grant) in ended {
        if let Some(journal) = grant.journal {
            // Закончилось по тишине — значит, тогда, когда обращались в последний раз.
            let at = if reason == "idle" {
                grant.used_at
            } else {
                crypto::now_unix()
            };
            let _ = store::session_ended(node, journal, at, reason);
        }
        crate::applog::important(
            node,
            "info",
            "security",
            "Доступ к файлам через интернет закончен",
            &format!("{} ({id}), причина: {reason}", grant.name),
        );
    }
}

/// Доступ заканчивается у всех, начатые вводы пароля забываются.
pub(crate) fn end_all(node: &Node, reason: &str) {
    node.remote
        .files
        .pending
        .lock()
        .expect("pending lock")
        .clear();
    end_where(node, reason, |_, _| true);
}

/// Уборка: кто давно не обращался и кого отключили от семьи, заблокировали или сделали детским.
pub(crate) fn sweep(node: &Arc<Node>) {
    let idle = idle(node);
    end_where(node, "idle", |_, g| g.used.elapsed() >= idle);
    let ids: Vec<String> = {
        let grants = node.remote.files.grants.lock().expect("grants lock");
        grants.keys().cloned().collect()
    };
    for id in ids {
        if refusal(node, &id, Origin::Internet).is_some() {
            end_where(node, "blocked", |other, _| other == id);
        }
    }
}

fn refused(code: &'static str) -> AppError {
    crate::explorer::fsops::refused(code)
}
