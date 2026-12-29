//! Демонстрация экрана: этот компьютер показывает свой экран одному устройству семьи — только смотреть.
//!
//! Начинает всегда показывающий (взрослый, явным действием на каждый раз): выбирает устройство и монитор, на экране
//! появляется плашка «Остановить», зрителю уходит приглашение. Маршрутов мыши и клавиатуры здесь нет. Канал тот же,
//! что у удалённого управления ([`crate::remote::wire`]): подписи ключами устройств и свежие ключи на каждый показ;
//! пароль не нужен — показывающий сам назвал зрителя. Только домашняя сеть. Всё состояние — в памяти: после
//! перезапуска программы ничего не показывается.
//!
//! [`sharer`] — показывающая сторона, [`viewer`] — смотрящая, [`api`] — локальные и peer-маршруты.

pub mod api;
pub mod sharer;
pub mod viewer;

use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::http::StatusCode;
use rusqlite::{params, OptionalExtension};
use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Префикс peer-маршрутов.
pub const PEER_PREFIX: &str = "/api/peer/screen-share/";
/// Приглашение без ответа: столько показ ждёт зрителя.
const JOIN_WAIT_MS: u64 = 120_000;
/// Молчание зрителя, после которого показ заканчивается.
const SILENCE_MS: u64 = 15_000;

pub struct ScreenShare {
    pub(crate) sharer: sharer::State,
    pub(crate) viewer: viewer::State,
    join_wait_ms: AtomicU64,
    silence_ms: AtomicU64,
}

impl Default for ScreenShare {
    fn default() -> Self {
        ScreenShare {
            sharer: Default::default(),
            viewer: Default::default(),
            join_wait_ms: AtomicU64::new(JOIN_WAIT_MS),
            silence_ms: AtomicU64::new(SILENCE_MS),
        }
    }
}

impl ScreenShare {
    /// Только для тестов: короче сроки «никто не подключился» и «зритель пропал».
    pub fn set_timeouts_for_tests(&self, join_wait_ms: u64, silence_ms: u64) {
        self.join_wait_ms.store(join_wait_ms, Ordering::SeqCst);
        self.silence_ms.store(silence_ms, Ordering::SeqCst);
    }

    /// Только для тестов: как после перезапуска программы у зрителя.
    pub fn forget_invites_for_tests(&self) {
        self.viewer.forget_invites();
    }

    fn join_wait(&self) -> Duration {
        Duration::from_millis(self.join_wait_ms.load(Ordering::SeqCst))
    }

    fn silence(&self) -> Duration {
        Duration::from_millis(self.silence_ms.load(Ordering::SeqCst))
    }
}

/// Кто с кем договаривается: своя метка, чтобы ключи и подписи не годились для управления экраном.
fn transcript(
    network: &str,
    viewer: &str,
    sharer: &str,
    id: &str,
    eph_viewer: &str,
    eph_sharer: &str,
) -> String {
    format!("dpp-screen-share-v1|{network}|{viewer}|{sharer}|{id}|{eph_viewer}|{eph_sharer}")
}

pub(crate) fn error(status: StatusCode, code: &'static str) -> AppError {
    AppError::new(status, format!("screen share: {code}")).with_code(code)
}

pub(crate) fn refused(code: &'static str) -> AppError {
    error(StatusCode::CONFLICT, code)
}

fn ended() -> AppError {
    error(StatusCode::GONE, "share_ended")
}

/// Устройство своей семьи, с которым можно показывать и смотреть: активное, не отключённое, не в чёрном списке.
fn member(node: &Arc<Node>, device_id: &str) -> AppResult<Option<Member>> {
    if device_id == node.identity().device_id || crate::knocks::is_blacklisted(node, device_id) {
        return Ok(None);
    }
    let network = node.network_id().unwrap_or_default();
    let conn = node.db.lock().expect("db lock");
    let row = conn
        .query_row(
            "SELECT name, public_key, COALESCE(address, '') FROM devices
             WHERE device_id=?1 AND network_id=?2 AND status='active'",
            params![device_id, network],
            |r| {
                Ok(Member {
                    name: r.get(0)?,
                    public_key: r.get(1)?,
                    address: r.get(2)?,
                })
            },
        )
        .optional()?;
    Ok(row.filter(|_| !crate::family_keys::is_revoked(&conn, device_id)))
}

struct Member {
    name: String,
    public_key: String,
    address: String,
}

/// Адрес устройства в домашней сети. Только IP: имя могло бы разрешиться куда угодно.
fn home_base(node: &Node, member: &Member) -> AppResult<String> {
    let base = member.address.trim_end_matches('/').to_string();
    if !crate::sync::peer_url_ok(&base) {
        return Err(refused("share_unreachable"));
    }
    let ip = reqwest::Url::parse(&base)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .and_then(|h| {
            h.trim_start_matches('[')
                .trim_end_matches(']')
                .parse::<IpAddr>()
                .ok()
        });
    match ip {
        None => Err(refused("share_needs_ip")),
        Some(ip) if !crate::remote::source_allowed(node, &ip) => Err(refused("share_not_home")),
        Some(_) => Ok(base),
    }
}

/// Запрос идущего показа от адреса зрителя: общий ограничитель peer-порта его не считает, у показа свой.
pub fn is_session_request(node: &Node, path: &str, ip: IpAddr) -> bool {
    path.strip_prefix("/api/peer/screen-share/s/")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(id, _)| node.screen_share.sharer.is_session(id, ip))
}

/// Конец работы узла: показ заканчивается, плашка снимается.
pub fn shutdown(node: &Arc<Node>) {
    sharer::end(node, None, "shutdown");
}
