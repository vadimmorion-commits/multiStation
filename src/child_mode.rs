//! Детский профиль на сервере.
//!
//! Роль — свойство устройства: подписанная политика `role_policy` ([`crate::roles::effective_policy`]). Здесь:
//! - одна таблица маршрутов локального API, закрытых ребёнку ([`RULES`]); слой [`middleware`] проверяет её до
//!   обработчика, поэтому прямой запрос в обход интерфейса не проходит. Разделы, которые закрывали раньше сами
//!   (`require_adult` в «Моём ПК», упорядочивании, контактах, положении, обновлениях, автозапуске, синхронизации,
//!   восстановлении), остаются закрытыми и там; таблица добавляет то, что было открыто;
//! - запрещённые родителем папки (`blocked_paths`) для файлов медиатеки и фото: просмотр, скачивание, обложка,
//!   «показать в папке» и списки;
//! - журнал отказов `role_blocks` (только факт: что, когда, какой путь; без содержимого);
//! - роль устройства в журнале событий (`device_role/set`): другие устройства семьи не применяют закрепление,
//!   очистку и удаление чата «у всех» от устройства, которое на момент события было детским.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::sync::Arc;

/// Условие, при котором маршрут открыт детскому профилю.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    /// Только взрослому.
    Adult,
    /// Ребёнку — если родитель разрешил подключать новые устройства (`allow_new_devices`).
    NewDevices,
    /// Ребёнку — если родитель разрешил удалять файлы (`allow_file_delete`).
    FileDelete,
}

/// Закрытые ребёнку маршруты: (метод, шаблон пути, условие). `*` — ровно один сегмент пути.
pub const RULES: &[(&str, &str, Gate)] = &[
    // Семья и сеть: создать, вступить в другую сеть, приглашать и подключать, отзывать, менять адреса и права.
    ("POST", "/api/network/create", Gate::Adult),
    ("POST", "/api/network/join", Gate::Adult),
    ("POST", "/api/network/invite", Gate::NewDevices),
    ("POST", "/api/network/firewall/helper", Gate::Adult),
    ("POST", "/api/network/firewall/elevated", Gate::Adult),
    ("POST", "/api/devices/*/approve", Gate::NewDevices),
    ("POST", "/api/devices/*/reject", Gate::NewDevices),
    ("POST", "/api/devices/*/revoke", Gate::Adult),
    ("POST", "/api/devices/*/address", Gate::Adult),
    ("POST", "/api/grants", Gate::Adult),
    ("POST", "/api/grants/*/revoke", Gate::Adult),
    // Настройки программы.
    ("POST", "/api/sync/settings", Gate::Adult),
    ("PUT", "/api/sync/settings", Gate::Adult),
    ("POST", "/api/app/desktop-shortcuts", Gate::Adult),
    ("POST", "/api/autostart", Gate::Adult),
    ("PUT", "/api/autostart", Gate::Adult),
    ("PUT", "/api/app/background", Gate::Adult),
    ("POST", "/api/app/keep-running", Gate::Adult),
    ("PUT", "/api/app/keep-running", Gate::Adult),
    ("POST", "/api/admin/groups", Gate::Adult),
    ("POST", "/api/admin/ads/global", Gate::Adult),
    ("POST", "/api/admin/ads/exempt", Gate::Adult),
    ("POST", "/api/admin/feedback", Gate::Adult),
    ("POST", "/api/admin/settings", Gate::Adult),
    ("POST", "/api/analytics/region", Gate::Adult),
    ("POST", "/api/analytics/telemetry", Gate::Adult),
    ("POST", "/api/analytics/telemetry/endpoint", Gate::Adult),
    ("POST", "/api/analytics/telemetry/send", Gate::Adult),
    ("POST", "/api/plugins/install", Gate::Adult),
    ("DELETE", "/api/plugins/*", Gate::Adult),
    ("POST", "/api/plugins/*/toggle", Gate::Adult),
    ("POST", "/api/integrations", Gate::Adult),
    ("POST", "/api/entitlements", Gate::Adult),
    ("POST", "/api/transport/settings", Gate::Adult),
    ("POST", "/api/proxy", Gate::Adult),
    // Tor, Yggdrasil и маршрут контакта: куда и через чьи сети ходит семья, решает взрослый.
    ("GET", "/api/tor", Gate::Adult),
    ("POST", "/api/tor", Gate::Adult),
    ("POST", "/api/tor/check", Gate::Adult),
    ("GET", "/api/ygg", Gate::Adult),
    ("POST", "/api/ygg", Gate::Adult),
    ("PUT", "/api/contacts/*/route", Gate::Adult),
    ("POST", "/api/transfer/settings", Gate::Adult),
    ("PUT", "/api/applog/settings", Gate::Adult),
    ("PUT", "/api/syshelp/settings", Gate::Adult),
    ("PUT", "/api/app/window-open", Gate::Adult),
    ("PUT", "/api/location/settings", Gate::Adult),
    // Свои источники видео: ребёнок их не видит и не меняет (в адресах бывают ключи доступа).
    ("GET", "/api/video-sources", Gate::Adult),
    ("POST", "/api/video-sources", Gate::Adult),
    ("POST", "/api/video-sources/*", Gate::Adult),
    ("POST", "/api/video-sources/*/launch", Gate::Adult),
    ("PUT", "/api/video-sources/*", Gate::Adult),
    ("DELETE", "/api/video-sources/*", Gate::Adult),
    // IPTV: плейлисты и отметки каналов — только взрослому; список и поток ребёнку фильтрует `iptv.rs`.
    ("GET", "/api/iptv/share", Gate::Adult),
    ("PUT", "/api/iptv/share", Gate::Adult),
    ("POST", "/api/iptv/share/*", Gate::Adult),
    ("GET", "/api/iptv/export", Gate::Adult),
    ("POST", "/api/iptv/import", Gate::Adult),
    ("GET", "/api/iptv/playlists", Gate::Adult),
    ("POST", "/api/iptv/playlists", Gate::Adult),
    ("POST", "/api/iptv/playlists/*/refresh", Gate::Adult),
    ("DELETE", "/api/iptv/playlists/*", Gate::Adult),
    ("PUT", "/api/iptv/channels/*", Gate::Adult),
    ("GET", "/api/iptv/channels/*/address", Gate::Adult),
    ("DELETE", "/api/iptv/history", Gate::Adult),
    // Внешний торрент-движок: детскому профилю закрыт целиком.
    ("GET", "/api/engine", Gate::Adult),
    ("PUT", "/api/engine", Gate::Adult),
    ("POST", "/api/engine/check", Gate::Adult),
    ("POST", "/api/engine/open", Gate::Adult),
    ("GET", "/api/engine/session/*", Gate::Adult),
    ("DELETE", "/api/engine/session/*", Gate::Adult),
    ("GET", "/api/engine/session/*/address", Gate::Adult),
    ("GET", "/api/engine/stream/*", Gate::Adult),
    // Безопасность: пароль входа, второй фактор, чёрный список, TLS.
    ("GET", "/api/security/attempts", Gate::Adult),
    ("POST", "/api/security/password", Gate::Adult),
    ("POST", "/api/security/password/disable", Gate::Adult),
    ("POST", "/api/security/totp/setup", Gate::Adult),
    ("POST", "/api/security/totp/enable", Gate::Adult),
    ("POST", "/api/security/totp/disable", Gate::Adult),
    ("POST", "/api/security/recovery/regenerate", Gate::Adult),
    ("POST", "/api/security/blacklist", Gate::Adult),
    ("DELETE", "/api/security/blacklist/*", Gate::Adult),
    ("POST", "/api/security/knocks", Gate::Adult),
    ("PUT", "/api/security/knock-limit", Gate::Adult),
    ("POST", "/api/security/tls", Gate::Adult),
    // Резервные копии: создать, проверить, восстановить (старая копия вернула бы взрослую роль), расписание.
    ("POST", "/api/backups", Gate::Adult),
    ("POST", "/api/backups/*/verify", Gate::Adult),
    ("POST", "/api/backups/*/restore", Gate::Adult),
    ("POST", "/api/backups/schedule", Gate::Adult),
    // Выгрузка и загрузка всего журнала событий.
    ("GET", "/api/bundle/export", Gate::Adult),
    ("POST", "/api/bundle/import", Gate::Adult),
    // Обновление программы.
    ("POST", "/api/update/apply", Gate::Adult),
    // Сканирование: поиск папок, добавление папок, скан медиатеки.
    ("GET", "/api/photos/scan-suggest", Gate::Adult),
    ("POST", "/api/photos/folders", Gate::Adult),
    ("POST", "/api/media/local/scan", Gate::Adult),
    ("POST", "/api/media/local/scan/cancel", Gate::Adult),
    // Исключённые из медиатеки папки: убирать и возвращать папки может только взрослый.
    ("GET", "/api/media/excluded", Gate::Adult),
    ("POST", "/api/media/excluded", Gate::Adult),
    ("POST", "/api/media/excluded/restore", Gate::Adult),
    ("POST", "/api/docs/scan", Gate::Adult),
    // Порядок на рабочем столе: и список файлов стола, и перенос — только взрослому.
    ("GET", "/api/desktop-tidy", Gate::Adult),
    ("POST", "/api/desktop-tidy/preview", Gate::Adult),
    ("POST", "/api/desktop-tidy/apply", Gate::Adult),
    ("POST", "/api/desktop-tidy/undo", Gate::Adult),
    // Удаление: записи медиатеки и потоков, очистка, «хранить только по запросу» (удаляет локальную копию).
    ("POST", "/api/media/local/cleanup", Gate::FileDelete),
    ("DELETE", "/api/media/local/*", Gate::FileDelete),
    ("DELETE", "/api/media/*", Gate::FileDelete),
    ("POST", "/api/files/*/policy", Gate::FileDelete),
    // Удалённое управление: детский профиль не подключается к другим и не меняет настройку и пароль доступа.
    // «Отключить» идущий сеанс и закрыть своё окно можно всем.
    ("PUT", "/api/remote/settings", Gate::Adult),
    ("PUT", "/api/remote/internet", Gate::Adult),
    ("POST", "/api/remote/connect", Gate::Adult),
    ("POST", "/api/remote/view/*/frame", Gate::Adult),
    ("POST", "/api/remote/view/*/input", Gate::Adult),
    ("GET", "/api/remote/view/*/path", Gate::Adult),
    ("DELETE", "/api/remote/saved/*", Gate::Adult),
    // Демонстрация экрана: детский профиль свой экран не показывает. Смотреть и останавливать можно всем.
    ("POST", "/api/screen-share/start", Gate::Adult),
    // Проводник по сети: детский профиль не видит файлы этого и других устройств и не меняет доступ.
    ("GET", "/api/explorer/devices", Gate::Adult),
    ("POST", "/api/explorer/roots", Gate::Adult),
    ("POST", "/api/explorer/unlock", Gate::Adult),
    ("POST", "/api/explorer/list", Gate::Adult),
    ("POST", "/api/explorer/thumb", Gate::Adult),
    ("POST", "/api/explorer/mkdir", Gate::Adult),
    ("POST", "/api/explorer/plan", Gate::Adult),
    ("POST", "/api/explorer/copy", Gate::Adult),
    ("GET", "/api/explorer/jobs", Gate::Adult),
    ("POST", "/api/explorer/jobs/*/cancel", Gate::Adult),
    ("POST", "/api/explorer/trash", Gate::Adult),
    ("GET", "/api/explorer/access", Gate::Adult),
    ("PUT", "/api/explorer/access", Gate::Adult),
];

/// Маршруты с путём файла на диске, который проверяется по запрещённым папкам.
fn path_route(method: &str, path: &str) -> Option<PathTarget> {
    let segs: Vec<&str> = path.trim_end_matches('/').split('/').collect();
    match (method, segs.as_slice()) {
        ("GET", ["", "api", "media", "local", id, "stream" | "download" | "cover"])
        | ("POST", ["", "api", "media", "local", id, "reveal"]) => {
            Some(PathTarget::LocalMedia(id.to_string()))
        }
        ("GET", ["", "api", "photos", "raw"]) => Some(PathTarget::Query("path")),
        _ => None,
    }
}

enum PathTarget {
    LocalMedia(String),
    Query(&'static str),
}

/// Раскодирует `%XX` в сегменте пути, как это делает axum для параметров пути (`%` без двух шестнадцатеричных цифр
/// остаётся как есть). `None` — результат не UTF-8 (такой параметр axum не принимает).
fn percent_decode(segment: &str) -> Option<String> {
    let bytes = segment.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes.get(i + 1..i + 3);
        match hex {
            Some([h, l]) if bytes[i] == b'%' && h.is_ascii_hexdigit() && l.is_ascii_hexdigit() => {
                let digit = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
                out.push(digit(*h) * 16 + digit(*l));
                i += 3;
            }
            _ => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn pattern_matches(pattern: &str, path: &str) -> bool {
    let p: Vec<&str> = pattern.split('/').collect();
    let s: Vec<&str> = path.trim_end_matches('/').split('/').collect();
    p.len() == s.len()
        && p.iter()
            .zip(s.iter())
            .all(|(a, b)| *a == *b || (*a == "*" && !b.is_empty()))
}

/// Условие для маршрута или `None`, если маршрут ребёнку открыт.
pub fn gate_for(method: &str, path: &str) -> Option<Gate> {
    RULES
        .iter()
        .find(|(m, pat, _)| m.eq_ignore_ascii_case(method) && pattern_matches(pat, path))
        .map(|(_, _, g)| *g)
}

fn restriction(policy: &Value, key: &str) -> bool {
    policy["restrictions"][key].as_bool().unwrap_or(false)
}

/// Открыт ли маршрут с условием `gate` устройству с политикой `policy`.
pub fn gate_open(policy: &Value, gate: Gate) -> bool {
    if policy["role"].as_str() == Some(crate::roles::ROLE_ADULT) {
        return true;
    }
    match gate {
        Gate::Adult => false,
        Gate::NewDevices => restriction(policy, "allow_new_devices"),
        Gate::FileDelete => restriction(policy, "allow_file_delete"),
    }
}

/// Детский ли сейчас профиль устройства (неподтверждённая политика тоже детская).
pub fn is_child(node: &Node) -> bool {
    crate::roles::effective_role(node) != crate::roles::ROLE_ADULT
}

/// Действующая политика, если профиль детский; `None` для взрослого.
pub fn child_policy(node: &Node) -> Option<Value> {
    let (policy, _) = crate::roles::effective_policy(node);
    (policy["role"].as_str() != Some(crate::roles::ROLE_ADULT)).then_some(policy)
}

/// Виден ли файл детскому профилю (для фильтрации списков). Для взрослого `policy` — `None`, видно всё.
pub fn path_visible(policy: Option<&Value>, path: &str) -> bool {
    match policy {
        None => true,
        // Android: у `content://` нет пути, папку сообщает MediaStore; неизвестный элемент при запретах закрыт.
        Some(policy) if path.starts_with("content:") => {
            let blocked = crate::roles::BlockedPaths::from_policy(policy);
            blocked.is_empty()
                || crate::media_bridge::dir_of(path)
                    .is_some_and(|dir| blocked.allows_store_folder(&dir))
        }
        Some(policy) => crate::roles::path_allowed(policy, path),
    }
}

/// Записи журнала отказов, которые хранятся (новые вытесняют старые).
const MAX_BLOCK_LOG: i64 = 1000;
/// Одинаковый отказ (действие и цель) пишется не чаще раза в эту паузу: просмотр видео идёт кусками.
const BLOCK_LOG_PAUSE_SECS: i64 = 60;

/// Записывает факт отказа в журнал блокировок (без содержимого).
pub fn log_block(node: &Node, action: &str, target: &str, reason: &str) {
    let Ok(conn) = node.db.lock() else { return };
    let _ = log_block_conn(&conn, action, target, reason, chrono::Utc::now());
}

fn log_block_conn(
    conn: &Connection,
    action: &str,
    target: &str,
    reason: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> rusqlite::Result<bool> {
    let since = (now - chrono::Duration::seconds(BLOCK_LOG_PAUSE_SECS))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let recent: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM role_blocks WHERE action=?1 AND target=?2 AND created_at>=?3 LIMIT 1",
            params![action, target, since],
            |r| r.get(0),
        )
        .optional()?;
    if recent.is_some() {
        return Ok(false);
    }
    conn.execute(
        "INSERT INTO role_blocks(actor, action, target, reason, created_at) VALUES('child', ?1, ?2, ?3, ?4)",
        params![
            action,
            target,
            reason,
            now.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        ],
    )?;
    conn.execute(
        "DELETE FROM role_blocks WHERE id NOT IN (SELECT id FROM role_blocks ORDER BY id DESC LIMIT ?1)",
        params![MAX_BLOCK_LOG],
    )?;
    Ok(true)
}

/// Отказ детскому профилю: 403 с кодом `child_forbidden` (интерфейс показывает спокойный текст).
pub fn forbidden(message: &str) -> AppError {
    AppError::forbidden(message.to_string()).with_code("child_forbidden")
}

/// Проверка «только взрослый» для обработчиков: отказ пишется в журнал.
pub fn require_adult(node: &Node, action: &str) -> AppResult<()> {
    if is_child(node) {
        log_block(node, action, "", "adult_only");
        return Err(forbidden(
            "only an adult can do this; it is closed in the child profile",
        ));
    }
    Ok(())
}

fn gate_reason(gate: Gate) -> &'static str {
    match gate {
        Gate::Adult => "adult_only",
        Gate::NewDevices => "new_devices",
        Gate::FileDelete => "file_delete",
    }
}

/// Слой локального API: закрытые маршруты и запрещённые папки для детского профиля. Стоит после проверки входа.
pub async fn middleware(
    State(node): State<Arc<Node>>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let path = req.uri().path().to_string();
    if !path.starts_with("/api/") {
        return next.run(req).await;
    }
    // HEAD axum отдаёт обработчику GET: проверяется так же, как GET (иначе обработчик выполняется без проверки).
    let method = if req.method() == axum::http::Method::HEAD {
        "GET".to_string()
    } else {
        req.method().as_str().to_string()
    };
    let gate = gate_for(&method, &path);
    let target = path_route(&method, &path);
    if gate.is_none() && target.is_none() {
        return next.run(req).await;
    }
    let Some(policy) = child_policy(&node) else {
        return next.run(req).await;
    };
    let action = format!("{method} {path}");
    if let Some(g) = gate {
        if !gate_open(&policy, g) {
            log_block(&node, &action, "", gate_reason(g));
            let message = match g {
                Gate::FileDelete => "deleting files is closed in the child profile",
                Gate::NewDevices => "connecting new devices is closed in the child profile",
                Gate::Adult => "only an adult can do this; it is closed in the child profile",
            };
            return forbidden(message).into_response();
        }
    }
    let file = match target {
        None => None,
        Some(PathTarget::LocalMedia(raw_id)) => {
            // Обработчик получает id из пути уже раскодированным (`%6Cm-1` → `lm-1`): ищем так же. Не раскодировать
            // нельзя — иначе запись не найдётся и файл из закрытой папки откроется.
            let Some(id) = percent_decode(&raw_id) else {
                log_block(&node, &action, &raw_id, "blocked_path");
                return forbidden("this folder is closed by a parent").into_response();
            };
            let row = {
                let conn = node.db.lock().expect("db lock");
                conn.query_row(
                    "SELECT path, folder FROM local_media WHERE id=?1",
                    params![id],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )
                .optional()
                .ok()
                .flatten()
            };
            match row {
                // Файл Android: запрет проверяется по папке из базы (снимок MediaStore мог ещё не прийти).
                Some((path, folder)) if path.starts_with("content:") => {
                    if !crate::roles::BlockedPaths::from_policy(&policy)
                        .allows_store_folder(&folder)
                    {
                        log_block(&node, &action, &folder, "blocked_path");
                        return forbidden("this folder is closed by a parent").into_response();
                    }
                    None
                }
                other => other.map(|(path, _)| path),
            }
        }
        Some(PathTarget::Query(key)) => axum::extract::Query::<
            std::collections::HashMap<String, String>,
        >::try_from_uri(req.uri())
        .ok()
        .and_then(|q| q.0.get(key).cloned()),
    };
    if let Some(file) = file {
        if !path_visible(Some(&policy), &file) {
            log_block(&node, &action, &file, "blocked_path");
            return forbidden("this folder is closed by a parent").into_response();
        }
    }
    next.run(req).await
}

// ---------- Роль устройства в журнале событий ----------

/// Роль устройства `device_id` на момент его события с номером `seq` по журналу; записей нет — взрослое.
pub fn was_child(conn: &Connection, device_id: &str, seq: u64) -> rusqlite::Result<bool> {
    let role: Option<String> = conn
        .query_row(
            "SELECT role FROM device_role_history WHERE device_id=?1 AND seq<?2 ORDER BY seq DESC LIMIT 1",
            params![device_id, seq as i64],
            |r| r.get(0),
        )
        .optional()?;
    Ok(role.as_deref() == Some(crate::roles::ROLE_CHILD))
}

/// Может ли это событие уничтожать общее для семьи (очистить или удалить чат у всех). Детское устройство —
/// нет. Бывшее детское, само объявившее себя взрослым, — только когда главное это подтвердило и автор подтверждение
/// уже видел (`deps`): так все устройства решают одинаково, в каком бы порядке ни пришли события. Главному
/// подтверждать себя некому.
pub fn may_change_for_family(
    conn: &Connection,
    event: &crate::events::Event,
) -> rusqlite::Result<bool> {
    if was_child(conn, &event.device_id, event.seq)? {
        return Ok(false);
    }
    let child_seq: Option<i64> = conn.query_row(
        "SELECT MAX(seq) FROM device_role_history WHERE device_id=?1 AND role=?2 AND seq<?3",
        params![event.device_id, crate::roles::ROLE_CHILD, event.seq as i64],
        |r| r.get(0),
    )?;
    let Some(child_seq) = child_seq else {
        return Ok(true);
    };
    if crate::ownership::was_owner(conn, &event.network_id, &event.device_id, event.seq)? {
        return Ok(true);
    }
    let confirmed: Option<(Option<String>, Option<i64>)> = conn
        .query_row(
            "SELECT by_device, by_seq FROM device_role_confirmed WHERE device_id=?1 AND upto>=?2",
            params![event.device_id, child_seq],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(confirmed.is_some_and(|(by, seq)| match (by, seq) {
        (Some(by), Some(seq)) => event.deps.get(&by).copied().unwrap_or(0) >= seq as u64,
        // Подтверждение прежней версии: номера не записаны.
        _ => true,
    }))
}

/// Можно ли считать устройство взрослым там, где решается судьба семьи (голоса, выборы, запасное главное).
/// Свою роль устройство объявляет само, поэтому слову «я снова взрослое» после детского профиля здесь не верят:
/// нужно подтверждение главного устройства (`device_role/confirm`).
pub fn trusted_adult(conn: &Connection, device_id: &str) -> rusqlite::Result<bool> {
    let last: Option<(i64, String)> = conn
        .query_row(
            "SELECT seq, role FROM device_role_history WHERE device_id=?1 ORDER BY seq DESC LIMIT 1",
            params![device_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let child_seq: Option<i64> = conn.query_row(
        "SELECT MAX(seq) FROM device_role_history WHERE device_id=?1 AND role=?2",
        params![device_id, crate::roles::ROLE_CHILD],
        |r| r.get(0),
    )?;
    let Some(child_seq) = child_seq else {
        return Ok(true);
    };
    if last.is_some_and(|(_, role)| role == crate::roles::ROLE_CHILD) {
        return Ok(false);
    }
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM device_role_confirmed WHERE device_id=?1 AND upto>=?2)",
        params![device_id, child_seq],
        |r| r.get(0),
    )
}

/// Проекция `device_role/confirm`: главное устройство подтверждает, что бывшее детское снова взрослое
/// (до номера `upto` объявления о детском профиле — более позднее объявление подтверждение отменяет).
pub fn project_confirm(conn: &Connection, event: &crate::events::Event) -> AppResult<()> {
    let device = event.payload["device_id"].as_str().unwrap_or_default();
    let upto = event.payload["upto"].as_i64().unwrap_or_default();
    if device == event.device_id
        || !crate::ownership::was_owner(conn, &event.network_id, &event.device_id, event.seq)?
    {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO device_role_confirmed(device_id, upto, by_device, by_seq) VALUES(?1, ?2, ?3, ?4)
         ON CONFLICT(device_id) DO UPDATE SET upto=excluded.upto, by_device=excluded.by_device, by_seq=excluded.by_seq
          WHERE excluded.upto > device_role_confirmed.upto",
        params![device, upto, event.device_id, event.seq as i64],
    )?;
    // Действия, сделанные уже с этим подтверждением, могли прийти раньше него.
    crate::chat::replay_confirmed(conn, device, &event.device_id, event.seq)?;
    Ok(())
}

/// Главное устройство подтверждает, что устройством снова пользуется взрослый.
pub fn confirm_adult(node: &Node, device_id: &str) -> AppResult<()> {
    let upto: Option<i64> = {
        // До блокировки базы: `network_id` берёт ту же блокировку.
        let network_id = node.network_id().unwrap_or_default();
        let conn = node.db.lock().expect("db lock");
        if crate::ownership::owner_of(&conn, &network_id)?.as_deref()
            != Some(node.identity().device_id.as_str())
        {
            return Err(crate::error::AppError::forbidden(
                "only the main device can do this",
            ));
        }
        conn.query_row(
            "SELECT MAX(seq) FROM device_role_history WHERE device_id=?1 AND role=?2",
            params![device_id, crate::roles::ROLE_CHILD],
            |r| r.get(0),
        )?
    };
    let upto = upto.ok_or_else(|| {
        crate::error::AppError::bad_request("this device has never been a child one")
    })?;
    crate::events::create_local_event(
        node,
        "device_role",
        "confirm",
        device_id,
        json!({ "device_id": device_id, "upto": upto }),
    )?;
    Ok(())
}

/// Проекция `device_role/set`: устройство объявляет свою роль само (подпись проверена журналом).
pub fn project_role(conn: &Connection, event: &crate::events::Event) -> AppResult<()> {
    let device = event.payload["device_id"].as_str().unwrap_or_default();
    let role = event.payload["role"].as_str().unwrap_or_default();
    if device != event.device_id
        || (role != crate::roles::ROLE_ADULT && role != crate::roles::ROLE_CHILD)
    {
        return Ok(());
    }
    conn.execute(
        "INSERT OR IGNORE INTO device_role_history(device_id, seq, role, created_at) VALUES(?1, ?2, ?3, ?4)",
        params![event.device_id, event.seq as i64, role, event.created_at],
    )?;
    Ok(())
}

/// Публикует роль этого устройства в журнал, если она изменилась с прошлой публикации (или ещё не публиковалась
/// и устройство детское). Без сети ничего не делает. Возвращает, было ли новое событие.
pub fn publish_role(node: &Node) -> AppResult<bool> {
    if node.network_id().is_none() {
        return Ok(false);
    }
    let role = crate::roles::effective_role(node);
    let me = node.identity().device_id;
    let last: Option<String> = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT role FROM device_role_history WHERE device_id=?1 ORDER BY seq DESC LIMIT 1",
            params![me],
            |r| r.get(0),
        )
        .optional()?
    };
    if last.as_deref().unwrap_or(crate::roles::ROLE_ADULT) == role {
        return Ok(false);
    }
    crate::events::create_local_event(
        node,
        "device_role",
        "set",
        &me,
        json!({ "device_id": me, "role": role }),
    )?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    #[test]
    fn child_cannot_reach_launch_bundle_docs_scan() {
        for (method, path) in [
            ("POST", "/api/video-sources/abc/launch"),
            ("GET", "/api/bundle/export"),
            ("POST", "/api/bundle/import"),
            ("POST", "/api/docs/scan"),
            ("GET", "/api/desktop-tidy"),
            ("POST", "/api/desktop-tidy/preview"),
            ("POST", "/api/desktop-tidy/apply"),
            ("POST", "/api/desktop-tidy/undo"),
        ] {
            assert_eq!(
                super::gate_for(method, path),
                Some(super::Gate::Adult),
                "{method} {path}"
            );
        }
    }

    #[test]
    fn blocked_folders_apply_to_android_content_uris() {
        let policy = serde_json::json!({ "role": "child", "restrictions": {
            "blocked_paths": ["/storage/emulated/0/DCIM/Private", "Movies/Adult"] } });
        let blocked = crate::roles::BlockedPaths::from_policy(&policy);
        assert!(!blocked.allows_store_folder("DCIM/Private"));
        assert!(!blocked.allows_store_folder("dcim/private/2026"));
        assert!(!blocked.allows_store_folder("Movies/Adult"));
        assert!(blocked.allows_store_folder("DCIM/Private2"));
        assert!(blocked.allows_store_folder("DCIM/Camera"));
        // Неизвестный content:// при запретах закрыт, без запретов открыт.
        let uri = "content://media/external/images/media/424242";
        assert!(!super::path_visible(Some(&policy), uri));
        let free = serde_json::json!({ "role": "child", "restrictions": {} });
        assert!(super::path_visible(Some(&free), uri));
    }

    use super::*;

    #[test]
    fn route_table_matches_whole_segments() {
        assert_eq!(
            gate_for("POST", "/api/backups/abc/restore"),
            Some(Gate::Adult)
        );
        assert_eq!(gate_for("POST", "/api/backups"), Some(Gate::Adult));
        assert_eq!(gate_for("GET", "/api/backups"), None, "список копий открыт");
        assert_eq!(gate_for("DELETE", "/api/media/x1"), Some(Gate::FileDelete));
        assert_eq!(
            gate_for("DELETE", "/api/media/local/x1"),
            Some(Gate::FileDelete)
        );
        assert_eq!(
            gate_for("DELETE", "/api/media/favorites/x1"),
            None,
            "избранное — не удаление файла"
        );
        assert_eq!(gate_for("POST", "/api/update/apply"), Some(Gate::Adult));
        assert_eq!(
            gate_for("post", "/api/network/invite"),
            Some(Gate::NewDevices)
        );
        assert_eq!(gate_for("GET", "/api/network"), None);
        assert_eq!(gate_for("POST", "/api/devices//revoke"), None);
        assert_eq!(gate_for("POST", "/api/chats/c1/messages"), None);
    }

    #[test]
    fn path_routes_cover_media_files_and_photos() {
        assert!(matches!(
            path_route("GET", "/api/media/local/lm-1/stream"),
            Some(PathTarget::LocalMedia(id)) if id == "lm-1"
        ));
        assert!(path_route("GET", "/api/media/local/lm-1/download").is_some());
        assert!(path_route("GET", "/api/media/local/lm-1/cover").is_some());
        assert!(path_route("POST", "/api/media/local/lm-1/reveal").is_some());
        assert!(matches!(
            path_route("GET", "/api/photos/raw"),
            Some(PathTarget::Query("path"))
        ));
        assert!(path_route("GET", "/api/media/local").is_none());
        assert!(path_route("DELETE", "/api/media/local/lm-1").is_none());
    }

    #[test]
    fn media_id_is_decoded_like_axum_path_params() {
        assert_eq!(percent_decode("lm-1").as_deref(), Some("lm-1"));
        assert_eq!(percent_decode("%6Cm-1").as_deref(), Some("lm-1"));
        assert_eq!(percent_decode("%6cm%2D1").as_deref(), Some("lm-1"));
        // Неполная или не шестнадцатеричная запись остаётся как есть (как у axum).
        assert_eq!(percent_decode("a%+1").as_deref(), Some("a%+1"));
        assert_eq!(percent_decode("a%4").as_deref(), Some("a%4"));
        assert_eq!(percent_decode("%D0%B9").as_deref(), Some("й"));
        assert_eq!(percent_decode("%FF"), None, "не UTF-8");
    }

    #[test]
    fn gates_follow_policy_flags() {
        let adult = json!({"role": "adult", "restrictions": {}});
        let child = json!({"role": "child", "restrictions": {"allow_new_devices": false, "allow_file_delete": true}});
        assert!(gate_open(&adult, Gate::Adult));
        assert!(!gate_open(&child, Gate::Adult));
        assert!(!gate_open(&child, Gate::NewDevices));
        assert!(gate_open(&child, Gate::FileDelete));
        // Политика без роли (повреждённая) — как детская.
        assert!(!gate_open(&json!({}), Gate::Adult));
    }

    #[test]
    fn block_log_skips_repeats_and_is_capped() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(crate::db::SCHEMA).unwrap();
        let t0 = chrono::Utc::now();
        assert!(log_block_conn(&conn, "GET /api/x", "/f", "blocked_path", t0).unwrap());
        assert!(!log_block_conn(&conn, "GET /api/x", "/f", "blocked_path", t0).unwrap());
        assert!(log_block_conn(
            &conn,
            "GET /api/x",
            "/f",
            "blocked_path",
            t0 + chrono::Duration::seconds(BLOCK_LOG_PAUSE_SECS + 1)
        )
        .unwrap());
        for i in 0..(MAX_BLOCK_LOG + 5) {
            log_block_conn(&conn, "POST /api/y", &format!("t{i}"), "adult_only", t0).unwrap();
        }
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM role_blocks", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, MAX_BLOCK_LOG);
    }

    #[test]
    fn role_history_answers_by_sequence() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(crate::db::SCHEMA).unwrap();
        assert!(
            !was_child(&conn, "d1", 5).unwrap(),
            "без записей — взрослое"
        );
        conn.execute(
            "INSERT INTO device_role_history(device_id, seq, role, created_at) VALUES('d1', 3, 'child', 'x'), ('d1', 7, 'adult', 'y')",
            [],
        )
        .unwrap();
        assert!(!was_child(&conn, "d1", 3).unwrap(), "событие до объявления");
        assert!(was_child(&conn, "d1", 4).unwrap());
        assert!(was_child(&conn, "d1", 7).unwrap());
        assert!(!was_child(&conn, "d1", 8).unwrap());
        assert!(!was_child(&conn, "d2", 8).unwrap());
    }
}

#[cfg(test)]
mod attempts_gate_tests {
    use super::*;

    #[test]
    fn login_log_is_closed_to_child() {
        assert_eq!(gate_for("GET", "/api/security/attempts"), Some(Gate::Adult));
    }
}
