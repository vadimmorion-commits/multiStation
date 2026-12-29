//! Чаты семьи: проекции событий журнала и HTTP-обработчики.
//!
//! События (entity_type/op):
//! - `conversation/upsert` создание чата (поле `created_by`), `conversation/clear` очистка у всех,
//!   `conversation/delete` удаление чата у всех, `conversation/pin` закрепление, `conversation/read_upto` прочитано;
//! - `message/create`, `message/edit` (только автор), `message/delete` (у всех: автор);
//! - `reaction/add` (совместимость) и `reaction/set` (эмодзи или снятие), `message_star/set` избранное;
//! - `message_status/read` старый формат «прочитано», по-прежнему принимается.
//!
//! «У меня» (скрыть сообщение, очистить или скрыть чат) хранится только в локальной БД устройства, без событий.
//! Права «у всех» проверяются и в API (с понятной ошибкой), и в проекции (чужое событие игнорируется).
//! Точка расширения для групп с ролями (шаг 4 плана): `may_delete_for_all` и `may_moderate`.
//!
//! Удалённое у всех вычищается и из журнала событий (см. [`crate::events::redact_events`]): тело события
//! `message/create` (и правок) заменяется заглушкой, подпись проверяется по хэшу тела (подпись v2).
//! Очистка чата у всех решает «сообщение было до очистки» по причинности (вектор `deps` события очистки),
//! а не по часам устройств; закрепление тоже упорядочивается по причинности.

use crate::crypto;
use crate::db::{index_for_search, remove_from_search, tombstone_of, Node};
use crate::error::AppError;
use crate::events::{
    create_local_event, event_from_row, redact_event_id, redact_events, ConversationPayload, Event,
    MessagePayload, MessageStatusPayload, EVENT_COLUMNS,
};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

/// Наибольшая длина тела сообщения (символы).
pub const MAX_BODY: usize = 4000;
const MAX_EMOJI_BYTES: usize = 32;

// ---------- Ошибки: спокойная фраза плюс стабильный код ----------

#[derive(Debug)]
pub struct ChatError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    pub detail: String,
}

impl ChatError {
    fn new(status: StatusCode, code: &'static str, message: &str) -> Self {
        Self {
            status,
            code,
            message: message.to_string(),
            detail: String::new(),
        }
    }
    fn not_author() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "not_author",
            "Изменить или удалить у всех можно только своё сообщение.",
        )
    }
    fn message_deleted() -> Self {
        Self::new(
            StatusCode::CONFLICT,
            "message_deleted",
            "Это сообщение уже удалено.",
        )
    }
    fn message_not_found() -> Self {
        Self::new(
            StatusCode::NOT_FOUND,
            "message_not_found",
            "Сообщение не найдено. Возможно, оно ещё не пришло на это устройство.",
        )
    }
    fn chat_not_found() -> Self {
        Self::new(
            StatusCode::NOT_FOUND,
            "chat_not_found",
            "Чат не найден. Возможно, он ещё не пришёл на это устройство.",
        )
    }
    fn chat_deleted() -> Self {
        Self::new(
            StatusCode::GONE,
            "chat_deleted",
            "Этот чат удалён, писать в него больше нельзя.",
        )
    }
    fn too_long() -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            "too_long",
            "Сообщение слишком длинное: можно до 4000 символов.",
        )
    }
    fn empty() -> Self {
        Self::new(StatusCode::BAD_REQUEST, "empty", "Сообщение пустое.")
    }
    fn not_owner() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "not_owner",
            "Очистить или удалить чат у всех может только тот, кто его создал.",
        )
    }
    fn bad_attachment() -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            "bad_attachment",
            "unknown attachment",
        )
    }
    fn attachment_not_found() -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            "attachment_not_found",
            "attachment is not on this device",
        )
    }
    fn adult_unconfirmed() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "adult_unconfirmed",
            "После детского профиля главное устройство семьи должно подтвердить, что этим устройством снова пользуется взрослый.",
        )
    }
    fn child_forbidden() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "child_forbidden",
            "В детском профиле это недоступно. Можно сделать это только у себя.",
        )
    }
    fn bad_scope() -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            "bad_scope",
            "Выберите, где удалить: только у себя или у всех.",
        )
    }
    fn bad_emoji() -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            "bad_emoji",
            "Такую реакцию поставить не получилось.",
        )
    }
    fn wrong_chat() -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            "wrong_chat",
            "Это сообщение из другого чата.",
        )
    }
    fn bad_until() -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            "bad_until",
            "Не получилось понять, до какого времени заглушить чат. Выберите время в будущем.",
        )
    }
    fn bad_upto() -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            "bad_upto",
            "Не получилось понять, до какого момента очистить. Обновите чат и попробуйте ещё раз.",
        )
    }
}

impl From<AppError> for ChatError {
    fn from(e: AppError) -> Self {
        let (code, message) = match e.status.as_u16() {
            400 => (
                "bad_request",
                "Запрос не получился. Проверьте данные и попробуйте ещё раз.",
            ),
            401 => ("unauthorized", "Нужно войти заново."),
            403 => ("forbidden", "Это действие недоступно."),
            404 => ("not_found", "Не найдено."),
            409 => (
                "conflict",
                "Данные изменились, обновите и попробуйте ещё раз.",
            ),
            _ => ("internal", "Не получилось, попробуйте ещё раз чуть позже."),
        };
        Self {
            status: e.status,
            code,
            message: message.to_string(),
            detail: e.message,
        }
    }
}

impl From<rusqlite::Error> for ChatError {
    fn from(e: rusqlite::Error) -> Self {
        AppError::from(e).into()
    }
}

impl From<serde_json::Error> for ChatError {
    fn from(e: serde_json::Error) -> Self {
        AppError::from(e).into()
    }
}

impl IntoResponse for ChatError {
    fn into_response(self) -> Response {
        let mut body = json!({ "error": self.message, "code": self.code });
        if !self.detail.is_empty() {
            body["detail"] = json!(self.detail);
        }
        let mut res = (self.status, Json(body)).into_response();
        crate::error::mark_child_refusal(Some(self.code), &mut res);
        res
    }
}

pub type ChatResult<T> = Result<T, ChatError>;

// ---------- Схема ----------

fn has_column(conn: &Connection, table: &str, column: &str) -> rusqlite::Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let names = stmt.query_map([], |r| r.get::<_, String>(1))?;
    for name in names {
        if name? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

fn add_column(conn: &Connection, table: &str, column: &str, decl: &str) -> rusqlite::Result<()> {
    if !has_column(conn, table, column)? {
        conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {column} {decl}"),
            [],
        )?;
    }
    Ok(())
}

/// Таблицы и колонки чатов. Безопасна для существующих БД: колонки добавляются только если их нет.
pub fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    add_column(conn, "messages", "deleted_at", "TEXT")?;
    add_column(conn, "messages", "edited_at", "TEXT")?;
    add_column(conn, "conversations", "created_by", "TEXT")?;
    add_column(conn, "conversations", "pinned_message_id", "TEXT")?;
    add_column(conn, "conversations", "pinned_by", "TEXT")?;
    add_column(conn, "conversations", "pinned_at", "TEXT")?;
    add_column(conn, "conversations", "cleared_upto", "TEXT")?;
    add_column(conn, "conversations", "deleted_at", "TEXT")?;
    // seq события создания: доставка и очистка по причинности без поиска по журналу.
    add_column(conn, "messages", "create_seq", "INTEGER")?;
    add_column(conn, "messages", "attachment_name", "TEXT")?;
    add_column(conn, "messages", "attachment_mime", "TEXT")?;
    add_column(conn, "messages", "attachment_size", "INTEGER")?;
    add_column(conn, "messages", "attachment_duration", "INTEGER")?;
    add_column(conn, "messages", "attachment_thumb", "TEXT")?;
    conn.execute_batch(crate::attachments::SCHEMA)?;
    // Закрепление по причинности: seq и вектор deps события, которое закрепило.
    add_column(conn, "conversations", "pinned_seq", "INTEGER")?;
    add_column(conn, "conversations", "pinned_deps", "TEXT")?;
    // Уведомление без звука и бейджа (сообщение пришло в заглушенный чат).
    add_column(
        conn,
        "notifications",
        "silent",
        "INTEGER NOT NULL DEFAULT 0",
    )?;
    conn.execute_batch(
        "
CREATE TABLE IF NOT EXISTS message_hidden (
    message_id TEXT NOT NULL,
    device_id  TEXT NOT NULL,
    hidden_at  TEXT NOT NULL,
    PRIMARY KEY(message_id, device_id)
);
CREATE TABLE IF NOT EXISTS conversation_local (
    conversation_id TEXT NOT NULL,
    device_id       TEXT NOT NULL,
    cleared_before  TEXT,
    hidden_at       TEXT,
    PRIMARY KEY(conversation_id, device_id)
);
CREATE TABLE IF NOT EXISTS message_stars (
    device_id  TEXT NOT NULL,
    message_id TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY(device_id, message_id)
);
CREATE TABLE IF NOT EXISTS conversation_reads (
    conversation_id TEXT NOT NULL,
    device_id       TEXT NOT NULL,
    read_upto       TEXT NOT NULL,
    message_id      TEXT,
    PRIMARY KEY(conversation_id, device_id)
);
CREATE TABLE IF NOT EXISTS chat_pending_deletes (
    kind       TEXT NOT NULL,
    entity_id  TEXT NOT NULL,
    device_id  TEXT NOT NULL,
    seq        INTEGER NOT NULL,
    deleted_at TEXT NOT NULL,
    PRIMARY KEY(kind, entity_id, device_id)
);
CREATE TABLE IF NOT EXISTS family_contact_cleared (
    contact_id TEXT PRIMARY KEY,
    upto       INTEGER NOT NULL
);
-- Очистки чата у всех: вектор deps события решает, какие сообщения были до очистки.
CREATE TABLE IF NOT EXISTS conversation_clears (
    conversation_id TEXT NOT NULL,
    device_id       TEXT NOT NULL,
    seq             INTEGER NOT NULL,
    deps            TEXT NOT NULL,
    upto            TEXT,
    PRIMARY KEY(conversation_id, device_id, seq)
);
-- Вложения удалённых сообщений, которые надо проверить и, если на них больше нет ссылок, удалить с диска.
CREATE TABLE IF NOT EXISTS chat_blob_gc (
    hash TEXT PRIMARY KEY
);
-- Настройка «заглушить чат»: только на этом устройстве, без событий в журнале (в семью не уходит).
CREATE TABLE IF NOT EXISTS chat_prefs (
    conversation_id TEXT PRIMARY KEY,
    muted           INTEGER NOT NULL DEFAULT 0,
    muted_until     TEXT
);
CREATE INDEX IF NOT EXISTS idx_messages_attachment ON messages(attachment_hash);
-- Чат в корзине: пишет только его создатель, порядок решает seq. `trashed=0` — восстановлен.
CREATE TABLE IF NOT EXISTS conversation_trash (
    conversation_id TEXT NOT NULL,
    device_id       TEXT NOT NULL,
    seq             INTEGER NOT NULL,
    trashed         INTEGER NOT NULL,
    at              TEXT NOT NULL,
    PRIMARY KEY(conversation_id, device_id)
);
-- Восстановление отменяет удаление устройства `device_id` до номера `seq`; `by_device` — кто восстановил.
CREATE TABLE IF NOT EXISTS conversation_untrash (
    conversation_id TEXT NOT NULL,
    device_id       TEXT NOT NULL,
    seq             INTEGER NOT NULL,
    by_device       TEXT NOT NULL,
    PRIMARY KEY(conversation_id, device_id, by_device)
);
-- Прежние главные устройства и последний номер их события, сделанного в этой роли.
CREATE TABLE IF NOT EXISTS owner_history (
    device_id TEXT PRIMARY KEY,
    until_seq INTEGER NOT NULL
);
-- Действуют удаление и восстановление от создателя чата или главного устройства семьи (в том числе прежнего,
-- до смены роли); удаление отключённого устройства не действует.
DROP VIEW IF EXISTS chat_hidden_local;
DROP VIEW IF EXISTS chat_trashed;
CREATE VIEW chat_trashed AS
    SELECT t.conversation_id, t.device_id, t.seq, t.at FROM conversation_trash t
      JOIN conversations c ON c.conversation_id = t.conversation_id
     WHERE t.trashed = 1 AND c.deleted_at IS NULL
       AND (t.device_id = c.created_by
            OR (IFNULL(c.created_by, '') = '' AND NOT EXISTS (SELECT 1 FROM networks))
            OR t.device_id IN (SELECT owner_device_id FROM networks)
            OR EXISTS (SELECT 1 FROM owner_history o WHERE o.device_id = t.device_id AND t.seq <= o.until_seq))
       AND NOT EXISTS (SELECT 1 FROM conversation_untrash u
                        WHERE u.conversation_id = t.conversation_id AND u.device_id = t.device_id AND u.seq >= t.seq
                          AND (u.by_device = c.created_by
                               OR (IFNULL(c.created_by, '') = '' AND NOT EXISTS (SELECT 1 FROM networks))
                               OR u.by_device IN (SELECT owner_device_id FROM networks)
                               OR u.by_device IN (SELECT device_id FROM owner_history)))
       AND NOT EXISTS (SELECT 1 FROM devices d WHERE d.device_id = t.device_id AND d.status = 'revoked');
CREATE VIEW chat_hidden_local AS
    SELECT message_id FROM message_hidden
    UNION
    SELECT m.message_id FROM messages m
      JOIN conversation_local cl ON cl.conversation_id = m.conversation_id
     WHERE cl.cleared_before IS NOT NULL AND m.created_at <= cl.cleared_before
    UNION
    SELECT m.message_id FROM messages m
      JOIN chat_trashed t ON t.conversation_id = m.conversation_id;
",
    )?;
    // Удаление из полнотекстового индекса сразу убирает слова из его страниц (FTS5 secure-delete).
    let _ = conn.execute(
        "INSERT INTO search_fts(search_fts, rank) VALUES('secure-delete', 1)",
        [],
    );
    Ok(())
}

// ---------- Права (точка расширения для групп) ----------

/// Кто может удалить сообщение у всех. Сейчас только автор; шаг 4 плана добавит админа чата.
pub fn may_delete_for_all(
    _conn: &Connection,
    _conversation_id: &str,
    actor: &str,
    sender: &str,
) -> bool {
    actor == sender
}

/// Кто может очистить или удалить чат у всех: создатель. У старых чатов без `created_by` — только главное
/// устройство семьи, а вне семьи само устройство (в API дополнительно требуется взрослый профиль). Шаг 4 плана добавит роли owner/admin.
pub fn may_moderate(
    conn: &Connection,
    conversation_id: &str,
    actor: &str,
) -> rusqlite::Result<bool> {
    let created_by: Option<Option<String>> = conn
        .query_row(
            "SELECT created_by FROM conversations WHERE conversation_id=?1",
            params![conversation_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(match created_by.flatten() {
        Some(c) if !c.is_empty() => c == actor,
        _ => conn
            .query_row("SELECT owner_device_id FROM networks LIMIT 1", [], |r| {
                r.get::<_, String>(0)
            })
            .optional()?
            .is_none_or(|owner| owner == actor),
    })
}

/// Может ли автор события распоряжаться корзиной чата: создатель или главное устройство (в том числе прежнее,
/// для того, что сделано до смены). Чат, которого здесь ещё нет, проверит представление `chat_trashed`.
fn may_trash(conn: &Connection, id: &str, event: &Event) -> rusqlite::Result<bool> {
    let known: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM conversations WHERE conversation_id=?1)",
        params![id],
        |r| r.get(0),
    )?;
    Ok(!known
        || may_moderate(conn, id, &event.device_id)?
        || crate::ownership::was_owner(conn, &event.network_id, &event.device_id, event.seq)?)
}

// ---------- Проекции ----------

/// Обрабатывает события чатов. Возвращает false, если событие не относится к чатам.
pub fn project(conn: &Connection, event: &Event) -> Result<bool, AppError> {
    match (event.entity_type.as_str(), event.op.as_str()) {
        ("conversation", "upsert") => conversation_upsert(conn, event)?,
        ("conversation", "clear") => conversation_clear(conn, event)?,
        ("conversation", "delete") => conversation_delete(conn, event)?,
        ("conversation", "trash") => conversation_trash(conn, event)?,
        ("conversation", "restore") => conversation_restore(conn, event)?,
        ("conversation", "pin") => conversation_pin(conn, event)?,
        ("conversation", "read_upto") => conversation_read_upto(conn, event)?,
        ("message", "create") => message_create(conn, event)?,
        ("message", "edit") => message_edit(conn, event)?,
        ("message", "delete") => message_delete(conn, event)?,
        ("message_status", "read") => {
            let payload: MessageStatusPayload = serde_json::from_value(event.payload.clone())?;
            conn.execute(
                "INSERT INTO message_status(message_id, device_id, read_at) VALUES(?1, ?2, ?3)
                 ON CONFLICT(message_id, device_id) DO UPDATE SET read_at=COALESCE(read_at, excluded.read_at)",
                params![payload.message_id, payload.device_id, payload.read_at],
            )?;
        }
        ("reaction", "add") | ("reaction", "set") => {
            let message_id =
                str_field(&event.payload, "message_id").unwrap_or_else(|| event.entity_id.clone());
            let emoji = str_field(&event.payload, "emoji").filter(|e| !e.trim().is_empty());
            match emoji {
                Some(emoji) => {
                    conn.execute(
                        "INSERT INTO message_reactions(message_id, device_id, emoji, created_at)
                         VALUES(?1, ?2, ?3, ?4)
                         ON CONFLICT(message_id, device_id) DO UPDATE SET emoji=excluded.emoji, created_at=excluded.created_at",
                        params![message_id, event.device_id, emoji, event.created_at],
                    )?;
                }
                None => {
                    conn.execute(
                        "DELETE FROM message_reactions WHERE message_id=?1 AND device_id=?2",
                        params![message_id, event.device_id],
                    )?;
                }
            }
        }
        ("message_star", "set") => {
            let Some(message_id) = str_field(&event.payload, "message_id") else {
                return Ok(true);
            };
            if event.payload["starred"].as_bool().unwrap_or(false) {
                conn.execute(
                    "INSERT OR IGNORE INTO message_stars(device_id, message_id, created_at) VALUES(?1, ?2, ?3)",
                    params![event.device_id, message_id, event.created_at],
                )?;
            } else {
                conn.execute(
                    "DELETE FROM message_stars WHERE device_id=?1 AND message_id=?2",
                    params![event.device_id, message_id],
                )?;
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn str_field(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_string)
}

fn tombstone_raw(
    conn: &Connection,
    kind: &str,
    id: &str,
    device: &str,
    seq: u64,
    at: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO tombstones(entity_type, entity_id, device_id, seq, deleted_at) VALUES(?1, ?2, ?3, ?4, ?5)",
        params![kind, id, device, seq as i64, at],
    )?;
    Ok(())
}

/// Заглушка вместо тела удалённого у всех сообщения (в журнале событий).
/// Без текста и вложения; имя отправителя и время нужны, чтобы новое устройство показало «сообщение удалено»
/// на своём месте.
fn deleted_stub(
    message_id: &str,
    conversation_id: &str,
    sender_name: &str,
    created_at: &str,
) -> Value {
    json!({
        "redacted": "deleted", "message_id": message_id, "conversation_id": conversation_id,
        "sender_name": sender_name, "created_at": created_at,
    })
}

/// Хэш вложения годится как имя папки в `blobs/` (защита от путей вида `..`).
pub(crate) fn valid_blob_hash(h: &str) -> bool {
    h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Затирает сообщение в проекции и журнале: тело, поиск, уведомление с текстом, закрепление, тела событий
/// `message/create` и `message/edit`. Вложение отправляется на проверку ссылок ([`flush_redactions`]).
fn wipe_message(conn: &Connection, message_id: &str, deleted_at: &str) -> Result<(), AppError> {
    let row: Option<(String, Option<String>, String, String)> = conn
        .query_row(
            "SELECT conversation_id, attachment_hash, sender_name, created_at FROM messages WHERE message_id=?1",
            params![message_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    conn.execute(
        "UPDATE messages SET body='', deleted_at=COALESCE(deleted_at, ?2), attachment_hash=NULL, attachment_kind=NULL,
                             attachment_name=NULL, attachment_mime=NULL, attachment_size=NULL,
                             attachment_duration=NULL, attachment_thumb=NULL, forwarded_from=NULL
         WHERE message_id=?1",
        params![message_id, deleted_at],
    )?;
    remove_from_search(conn, "message", message_id)?;
    conn.execute(
        "DELETE FROM notifications WHERE notification_id=?1",
        params![format!("msg:{message_id}")],
    )?;
    conn.execute(
        "UPDATE conversations SET pinned_message_id=NULL WHERE pinned_message_id=?1",
        params![message_id],
    )?;
    let stub = match &row {
        Some((conv, _, name, created)) => deleted_stub(message_id, conv, name, created),
        None => deleted_stub(message_id, "", "", ""),
    };
    redact_events(
        conn,
        "message",
        &["create", "edit"],
        message_id,
        None,
        &stub,
        false,
    )?;
    if let Some(hash) = row.and_then(|r| r.1).filter(|h| valid_blob_hash(h)) {
        conn.execute(
            "INSERT OR IGNORE INTO chat_blob_gc(hash) VALUES(?1)",
            params![hash],
        )?;
    }
    Ok(())
}

fn local_device(conn: &Connection) -> Option<String> {
    conn.query_row("SELECT value FROM settings WHERE key='identity'", [], |r| {
        r.get::<_, String>(0)
    })
    .optional()
    .ok()
    .flatten()
    .and_then(|v| serde_json::from_str::<Value>(&v).ok())
    .and_then(|v| {
        v.get("device_id")
            .and_then(Value::as_str)
            .map(str::to_string)
    })
}

/// Ожидающие удаления (событие пришло раньше самого объекта): первое разрешённое применяется.
fn take_pending(
    conn: &Connection,
    kind: &str,
    entity_id: &str,
    allowed: impl Fn(&str) -> bool,
) -> rusqlite::Result<Option<(String, u64, String)>> {
    let rows: Vec<(String, i64, String)> = {
        let mut stmt = conn.prepare(
            "SELECT device_id, seq, deleted_at FROM chat_pending_deletes WHERE kind=?1 AND entity_id=?2 ORDER BY deleted_at",
        )?;
        let mapped = stmt.query_map(params![kind, entity_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
        mapped.collect::<Result<_, _>>()?
    };
    let found = rows
        .into_iter()
        .find(|(d, _, _)| allowed(d))
        .map(|(d, s, a)| (d, s as u64, a));
    if found.is_some() {
        conn.execute(
            "DELETE FROM chat_pending_deletes WHERE kind=?1 AND entity_id=?2",
            params![kind, entity_id],
        )?;
    }
    Ok(found)
}

fn add_pending(
    conn: &Connection,
    kind: &str,
    entity_id: &str,
    event: &Event,
    at: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO chat_pending_deletes(kind, entity_id, device_id, seq, deleted_at) VALUES(?1, ?2, ?3, ?4, ?5)",
        params![kind, entity_id, event.device_id, event.seq as i64, at],
    )?;
    Ok(())
}

/// Время в формате RFC3339, приведённое к одному виду (UTC, миллисекунды). Не время — `None`.
pub fn normalize_ts(ts: &str) -> Option<String> {
    chrono::DateTime::parse_from_rfc3339(ts).ok().map(|t| {
        t.with_timezone(&chrono::Utc)
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    })
}

fn conversation_upsert(conn: &Connection, event: &Event) -> Result<(), AppError> {
    let payload: ConversationPayload = serde_json::from_value(event.payload.clone())?;
    let id = payload.conversation_id.clone();
    // Удалённый у всех чат не воскресает.
    if tombstone_of(conn, "conversation", &id)?.is_some() {
        return Ok(());
    }
    // Создатель назначается один раз, при первом создании строки: устройство, подписавшее это событие.
    // Последующие upsert (переименование, поддельное «я создатель») создателя не меняют.
    conn.execute(
        "INSERT INTO conversations(conversation_id, title, kind, members, created_at, created_by)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(conversation_id) DO UPDATE SET title=excluded.title, members=excluded.members",
        params![
            id,
            payload.title,
            payload.kind,
            serde_json::to_string(&payload.members)?,
            payload.created_at,
            event.device_id
        ],
    )?;
    index_for_search(conn, "conversation", &id, &payload.title, "")?;
    // Удаление чата, пришедшее раньше создания, применяется, если его автор имел право.
    let pending = take_pending(conn, "conversation", &id, |d| {
        may_moderate(conn, &id, d).unwrap_or(false)
    })?;
    if let Some((device, seq, at)) = pending {
        apply_conversation_delete(conn, &id, &device, seq, &at)?;
    }
    Ok(())
}

/// Очистка у всех, под которую попадает сообщение отправителя `sender` с номером `seq`.
/// Решает причинность: сообщение было до очистки, если устройство очистки уже видело его (`seq <= deps[sender]`).
/// Часы — только для событий очистки без `deps` или сообщений без известного seq. Возвращает время очистки.
fn covering_clear(
    conn: &Connection,
    conv: &str,
    sender: &str,
    seq: Option<u64>,
    created_at: &str,
) -> rusqlite::Result<Option<String>> {
    let clears: Vec<(String, i64, String, Option<String>)> = {
        let mut stmt = conn.prepare(
            "SELECT device_id, seq, deps, upto FROM conversation_clears WHERE conversation_id=?1",
        )?;
        let mapped = stmt.query_map(params![conv], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
        mapped.collect::<Result<_, _>>()?
    };
    for (device, clear_seq, deps, upto) in clears {
        if clear_covers(
            &device,
            clear_seq as u64,
            &deps,
            upto.as_deref(),
            sender,
            seq,
            created_at,
        ) {
            return Ok(Some(upto.unwrap_or_else(now)));
        }
    }
    Ok(None)
}

/// Было ли сообщение `(sender, seq)` до очистки `(clear_device, clear_seq, deps)`.
pub fn clear_covers(
    clear_device: &str,
    clear_seq: u64,
    deps_json: &str,
    upto: Option<&str>,
    sender: &str,
    seq: Option<u64>,
    created_at: &str,
) -> bool {
    let deps: BTreeMap<String, u64> = serde_json::from_str(deps_json).unwrap_or_default();
    if !deps.is_empty() {
        if let Some(s) = seq {
            if sender == clear_device {
                return s < clear_seq;
            }
            return deps.get(sender).copied().unwrap_or(0) >= s;
        }
    }
    // Запасной вариант: часы. Порог должен быть настоящим временем.
    match (upto.and_then(normalize_ts), normalize_ts(created_at)) {
        (Some(u), Some(c)) => c <= u,
        _ => false,
    }
}

fn conversation_clear(conn: &Connection, event: &Event) -> Result<(), AppError> {
    let id =
        str_field(&event.payload, "conversation_id").unwrap_or_else(|| event.entity_id.clone());
    let upto = str_field(&event.payload, "upto").and_then(|u| normalize_ts(&u));
    let deleted: Option<Option<String>> = conn
        .query_row(
            "SELECT deleted_at FROM conversations WHERE conversation_id=?1",
            params![id],
            |r| r.get(0),
        )
        .optional()?;
    // Неизвестный чат: очистку его создателя нельзя проверить, событие остаётся в журнале без проекции.
    let Some(None) = deleted else { return Ok(()) };
    // Детский профиль не модерирует: роль автора события — из журнала (`device_role/set`) на момент события.
    if !may_moderate(conn, &id, &event.device_id)?
        || !crate::child_mode::may_change_for_family(conn, event)?
    {
        return Ok(());
    }
    let deps = serde_json::to_string(&event.deps)?;
    conn.execute(
        "INSERT OR IGNORE INTO conversation_clears(conversation_id, device_id, seq, deps, upto) VALUES(?1, ?2, ?3, ?4, ?5)",
        params![id, event.device_id, event.seq as i64, deps, upto],
    )?;
    // Для показа: порог по часам устройства очистки (на решение «до/после» не влияет).
    let shown = upto
        .clone()
        .or_else(|| normalize_ts(&event.created_at))
        .unwrap_or_else(now);
    conn.execute(
        "UPDATE conversations SET cleared_upto=?2 WHERE conversation_id=?1 AND (cleared_upto IS NULL OR cleared_upto < ?2)",
        params![id, shown],
    )?;
    let rows: Vec<(String, String, Option<i64>, String)> = {
        let mut stmt = conn.prepare(
            "SELECT message_id, sender_device_id, create_seq, created_at FROM messages WHERE conversation_id=?1",
        )?;
        let mapped = stmt.query_map(params![id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
        mapped.collect::<Result<_, _>>()?
    };
    for (mid, sender, create_seq, created_at) in rows {
        let seq = create_seq.map(|s| s as u64);
        if clear_covers(
            &event.device_id,
            event.seq,
            &deps,
            upto.as_deref(),
            &sender,
            seq,
            &created_at,
        ) {
            tombstone_raw(conn, "message", &mid, &event.device_id, event.seq, &shown)?;
            wipe_message(conn, &mid, &event.created_at)?;
        }
    }
    Ok(())
}

fn apply_conversation_delete(
    conn: &Connection,
    id: &str,
    device: &str,
    seq: u64,
    at: &str,
) -> Result<(), AppError> {
    tombstone_raw(conn, "conversation", id, device, seq, at)?;
    conn.execute(
        "UPDATE conversations SET deleted_at=COALESCE(deleted_at, ?2), pinned_message_id=NULL WHERE conversation_id=?1",
        params![id, at],
    )?;
    remove_from_search(conn, "conversation", id)?;
    // Название чата тоже вычищается из журнала.
    redact_events(
        conn,
        "conversation",
        &["upsert"],
        id,
        None,
        &json!({ "redacted": "deleted", "conversation_id": id }),
        false,
    )?;
    let ids: Vec<String> = {
        let mut stmt = conn.prepare("SELECT message_id FROM messages WHERE conversation_id=?1")?;
        let mapped = stmt.query_map(params![id], |r| r.get::<_, String>(0))?;
        mapped.collect::<Result<_, _>>()?
    };
    for mid in ids {
        tombstone_raw(conn, "message", &mid, device, seq, at)?;
        wipe_message(conn, &mid, at)?;
    }
    Ok(())
}

fn conversation_delete(conn: &Connection, event: &Event) -> Result<(), AppError> {
    let id =
        str_field(&event.payload, "conversation_id").unwrap_or_else(|| event.entity_id.clone());
    let at = str_field(&event.payload, "deleted_at").unwrap_or_else(|| event.created_at.clone());
    // Удаление чата у всех от устройства, которое тогда было детским, не применяется (и не ждёт создания чата).
    if !crate::child_mode::may_change_for_family(conn, event)? {
        return Ok(());
    }
    let exists: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM conversations WHERE conversation_id=?1",
            params![id],
            |r| r.get(0),
        )
        .optional()?;
    if exists.is_none() {
        add_pending(conn, "conversation", &id, event, &at)?;
        return Ok(());
    }
    if !may_moderate(conn, &id, &event.device_id)? {
        return Ok(());
    }
    apply_conversation_delete(conn, &id, &event.device_id, event.seq, &at)
}

/// Сколько дней удалённый чат лежит в корзине, прежде чем каждое устройство сотрёт его само.
pub const TRASH_DAYS: i64 = 30;

/// Удаление чата в корзину. Права проверяются при чтении (`chat_trashed`), поэтому событие, пришедшее раньше
/// самого чата, не теряется; устройство в детском профиле корзиной не управляет.
fn conversation_trash(conn: &Connection, event: &Event) -> Result<(), AppError> {
    let id = event.entity_id.clone();
    if !crate::child_mode::may_change_for_family(conn, event)? || !may_trash(conn, &id, event)? {
        return Ok(());
    }
    let at = normalize_ts(&event.created_at).unwrap_or_else(now);
    conn.execute(
        "INSERT INTO conversation_trash(conversation_id, device_id, seq, trashed, at) VALUES(?1, ?2, ?3, 1, ?4)
         ON CONFLICT(conversation_id, device_id) DO UPDATE SET seq=excluded.seq, at=excluded.at
          WHERE excluded.seq > conversation_trash.seq",
        params![id, event.device_id, event.seq as i64, at],
    )?;
    if is_trashed(conn, &id)? {
        conn.execute(
            "DELETE FROM notifications WHERE kind='message' AND entity_id IN
                 (SELECT message_id FROM messages WHERE conversation_id=?1)",
            params![id],
        )?;
    }
    Ok(())
}

fn conversation_restore(conn: &Connection, event: &Event) -> Result<(), AppError> {
    if crate::child_mode::was_child(conn, &event.device_id, event.seq)?
        || !may_trash(conn, &event.entity_id, event)?
    {
        return Ok(());
    }
    let Some(cancels) = event.payload["cancels"].as_object() else {
        return Ok(());
    };
    for (device, seq) in cancels.iter().take(64) {
        conn.execute(
            "INSERT INTO conversation_untrash(conversation_id, device_id, seq, by_device) VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(conversation_id, device_id, by_device) DO UPDATE SET seq=MAX(seq, excluded.seq)",
            params![event.entity_id, device, seq.as_i64().unwrap_or(0), event.device_id],
        )?;
    }
    Ok(())
}

fn is_trashed(conn: &Connection, id: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM chat_trashed WHERE conversation_id=?1)",
        params![id],
        |r| r.get(0),
    )
}

/// Окончательно стирает чаты, пролежавшие в корзине [`TRASH_DAYS`] дней. Каждое устройство делает это само,
/// поэтому бывшие не в сети догоняют при запуске. Возвращает число стёртых чатов.
pub fn purge_trash(node: &Node, at: chrono::DateTime<chrono::Utc>) -> Result<usize, AppError> {
    let cutoff = (at - chrono::Duration::days(TRASH_DAYS))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let count = {
        let conn = node.db.lock().expect("db lock");
        let due: Vec<(String, String, i64, String)> = {
            let mut stmt = conn.prepare(
                "SELECT conversation_id, device_id, seq, at FROM chat_trashed WHERE at <= ?1",
            )?;
            let rows = stmt.query_map(params![cutoff], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?;
            rows.collect::<Result<_, _>>()?
        };
        for (id, device, seq, deleted_at) in &due {
            let tx = conn.unchecked_transaction()?;
            apply_conversation_delete(&tx, id, device, *seq as u64, deleted_at)?;
            tx.commit()?;
        }
        due.len()
    };
    if count > 0 {
        flush_redactions(node);
    }
    Ok(count)
}

/// Порядок закреплений без доверия к часам: новее то, что причинно после (видело предыдущее закрепление);
/// для одновременных — (время события, устройство). Время берётся из подписанного события и проверяется.
fn pin_wins(
    event: &Event,
    cur_by: Option<&str>,
    cur_seq: Option<u64>,
    cur_deps: Option<&str>,
    cur_at: Option<&str>,
) -> bool {
    let incoming_at = normalize_ts(&event.created_at).unwrap_or_default();
    let Some(by) = cur_by.filter(|b| !b.is_empty()) else {
        return true;
    };
    let cur_at = cur_at.and_then(normalize_ts).unwrap_or_default();
    let Some(seq) = cur_seq else {
        // Закрепление прежней версии без seq: только время.
        return (incoming_at.as_str(), event.device_id.as_str()) > (cur_at.as_str(), by);
    };
    if by == event.device_id {
        return event.seq > seq;
    }
    if event.deps.get(by).copied().unwrap_or(0) >= seq {
        return true;
    }
    let cur_deps: BTreeMap<String, u64> = cur_deps
        .and_then(|d| serde_json::from_str(d).ok())
        .unwrap_or_default();
    if cur_deps.get(&event.device_id).copied().unwrap_or(0) >= event.seq {
        return false;
    }
    (incoming_at.as_str(), event.device_id.as_str()) > (cur_at.as_str(), by)
}

type PinState = (
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<String>,
    Option<String>,
);

fn conversation_pin(conn: &Connection, event: &Event) -> Result<(), AppError> {
    // Закрепление видит вся семья: от устройства, которое на момент события было детским, оно не применяется.
    if crate::child_mode::was_child(conn, &event.device_id, event.seq)? {
        return Ok(());
    }
    let id =
        str_field(&event.payload, "conversation_id").unwrap_or_else(|| event.entity_id.clone());
    let message_id = str_field(&event.payload, "message_id").filter(|m| !m.is_empty());
    let current: Option<PinState> = conn
        .query_row(
            "SELECT pinned_at, pinned_by, pinned_seq, pinned_deps, deleted_at FROM conversations WHERE conversation_id=?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((cur_at, cur_by, cur_seq, cur_deps, deleted)) = current else {
        return Ok(());
    };
    if deleted.is_some() {
        return Ok(());
    }
    if !pin_wins(
        event,
        cur_by.as_deref(),
        cur_seq.map(|s| s as u64),
        cur_deps.as_deref(),
        cur_at.as_deref(),
    ) {
        return Ok(());
    }
    // Удалённое или чужое (из другого чата) сообщение закрепить нельзя.
    let message_id = match message_id {
        Some(mid) => {
            let row: Option<(String, Option<String>)> = conn
                .query_row(
                    "SELECT conversation_id, deleted_at FROM messages WHERE message_id=?1",
                    params![mid],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let wrong_chat = matches!(&row, Some((c, _)) if *c != id);
            if wrong_chat
                || matches!(row, Some((_, Some(_))))
                || tombstone_of(conn, "message", &mid)?.is_some()
            {
                None
            } else {
                Some(mid)
            }
        }
        None => None,
    };
    let at = normalize_ts(&event.created_at).unwrap_or_default();
    conn.execute(
        "UPDATE conversations SET pinned_message_id=?2, pinned_by=?3, pinned_at=?4, pinned_seq=?5, pinned_deps=?6
         WHERE conversation_id=?1",
        params![id, message_id, event.device_id, at, event.seq as i64, serde_json::to_string(&event.deps)?],
    )?;
    Ok(())
}

fn conversation_read_upto(conn: &Connection, event: &Event) -> Result<(), AppError> {
    let id = str_field(&event.payload, "conversation_id").unwrap_or_default();
    let Some(upto) = str_field(&event.payload, "read_upto") else {
        return Ok(());
    };
    if id.is_empty() {
        return Ok(());
    }
    // Порог только растёт; читателем считается устройство, подписавшее событие.
    conn.execute(
        "INSERT INTO conversation_reads(conversation_id, device_id, read_upto, message_id) VALUES(?1, ?2, ?3, ?4)
         ON CONFLICT(conversation_id, device_id) DO UPDATE SET read_upto=excluded.read_upto, message_id=excluded.message_id
         WHERE excluded.read_upto > conversation_reads.read_upto",
        params![id, event.device_id, upto, str_field(&event.payload, "message_id")],
    )?;
    Ok(())
}

fn message_create(conn: &Connection, event: &Event) -> Result<(), AppError> {
    let payload: MessagePayload = serde_json::from_value(event.payload.clone())?;
    message_create_with(conn, event, payload)
}

fn message_create_with(
    conn: &Connection,
    event: &Event,
    payload: MessagePayload,
) -> Result<(), AppError> {
    let mid = payload.message_id.clone();
    let conv = payload.conversation_id.clone();
    // Отправитель тот, кто подписал событие.
    let sender = event.device_id.clone();
    // Сообщения в удалённый у всех чат не принимаются (и их текст не остаётся в журнале).
    let conv_deleted: Option<Option<String>> = conn
        .query_row(
            "SELECT deleted_at FROM conversations WHERE conversation_id=?1",
            params![conv],
            |r| r.get(0),
        )
        .optional()?;
    if matches!(conv_deleted, Some(Some(_))) || tombstone_of(conn, "conversation", &conv)?.is_some()
    {
        if !event.redacted {
            redact_event_id(
                conn,
                &event.event_id,
                &deleted_stub(&mid, &conv, &payload.sender_name, &payload.created_at),
            )?;
        }
        return Ok(());
    }
    // Удалённое не воскресает: надгробие, разрешённое ожидающее удаление или очистка чата у всех.
    let mut deleted_at: Option<String> = tombstone_of(conn, "message", &mid)?.map(|(_, _, at)| at);
    if deleted_at.is_none() {
        if let Some((device, seq, at)) = take_pending(conn, "message", &mid, |d| {
            may_delete_for_all(conn, &conv, d, &sender)
        })? {
            tombstone_raw(conn, "message", &mid, &device, seq, &at)?;
            deleted_at = Some(at);
        }
    }
    if deleted_at.is_none() {
        deleted_at = covering_clear(conn, &conv, &sender, Some(event.seq), &payload.created_at)?;
    }
    let alive = deleted_at.is_none();
    let body: String = if alive {
        payload.body.chars().take(MAX_BODY).collect()
    } else {
        String::new()
    };
    // Сведения о вложении пришли из сети: проверяются тут, негодное не сохраняется.
    let attachment = if alive {
        crate::attachments::sanitize(
            payload.attachment_hash.as_deref(),
            payload.attachment_kind.as_deref(),
            crate::attachments::Meta {
                name: payload.attachment_name.clone(),
                mime: payload.attachment_mime.clone(),
                size: payload.attachment_size,
                duration: payload.attachment_duration,
                thumb: payload.attachment_thumb.clone(),
            },
        )
    } else {
        None
    };
    let (att_hash, att_kind, att) = match attachment {
        Some((hash, kind, meta)) => (Some(hash), Some(kind), meta),
        None => (None, None, crate::attachments::Meta::default()),
    };
    let att_name = att.name.clone();
    let inserted = conn.execute(
        "INSERT OR IGNORE INTO messages(message_id, conversation_id, sender_device_id, sender_name, body, created_at,
                                        reply_to, forwarded_from, attachment_hash, attachment_kind, deleted_at, create_seq,
                                        attachment_name, attachment_mime, attachment_size, attachment_duration,
                                        attachment_thumb)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
        params![
            mid,
            conv,
            sender,
            payload.sender_name,
            body,
            payload.created_at,
            payload.reply_to,
            if alive { payload.forwarded_from.clone() } else { None },
            att_hash,
            att_kind.clone(),
            deleted_at,
            event.seq as i64,
            att.name,
            att.mime,
            att.size,
            att.duration,
            att.thumb
        ],
    )?;
    if !alive {
        // Пришло уже удалённым: тело не остаётся и в журнале этого устройства.
        if !event.redacted {
            redact_event_id(
                conn,
                &event.event_id,
                &deleted_stub(&mid, &conv, &payload.sender_name, &payload.created_at),
            )?;
        }
        return Ok(());
    }
    if inserted == 0 {
        return Ok(());
    }
    index_for_search(conn, "message", &mid, "", &body)?;
    if replaying() {
        return Ok(());
    }
    if let Some(local) = local_device(conn) {
        // Уже очищенное у меня не должно всплывать уведомлением.
        let hidden_locally: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM conversation_local WHERE conversation_id=?1 AND device_id=?2
                                AND cleared_before IS NOT NULL AND ?3 <= cleared_before)",
            params![conv, local, payload.created_at],
            |r| r.get(0),
        )?;
        let addressed: bool = conn
            .query_row(
                "SELECT members, created_by FROM conversations WHERE conversation_id=?1",
                params![conv],
                |r| {
                    Ok(addressed_to(
                        &r.get::<_, String>(0)?,
                        r.get::<_, Option<String>>(1)?.as_deref(),
                        &local,
                    ))
                },
            )
            .optional()?
            .unwrap_or(true);
        if sender != local && !hidden_locally && addressed && !is_trashed(conn, &conv)? {
            let title = if body.trim().is_empty() {
                match &att_kind {
                    Some(kind) => crate::attachments::label(kind, att_name.as_deref()),
                    None => "Сообщение".to_string(),
                }
            } else {
                body.chars().take(120).collect()
            };
            // Заглушенный чат: запись остаётся в центре уведомлений, но без тоста, звука и бейджа.
            let silent = mute_state(conn, &conv).0;
            conn.execute(
                "INSERT OR IGNORE INTO notifications(notification_id, kind, title, body, entity_id, created_at, silent)
                 VALUES(?1, 'message', ?2, ?3, ?4, ?5, ?6)",
                params![format!("msg:{mid}"), payload.sender_name, title, conv, payload.created_at, silent],
            )?;
        }
    }
    Ok(())
}

struct MessageRow {
    conversation_id: String,
    sender: String,
    deleted_at: Option<String>,
    edited_at: Option<String>,
}

fn message_row(conn: &Connection, message_id: &str) -> rusqlite::Result<Option<MessageRow>> {
    conn.query_row(
        "SELECT conversation_id, sender_device_id, deleted_at, edited_at FROM messages WHERE message_id=?1",
        params![message_id],
        |r| Ok(MessageRow { conversation_id: r.get(0)?, sender: r.get(1)?, deleted_at: r.get(2)?, edited_at: r.get(3)? }),
    )
    .optional()
}

/// Заглушка правленого сообщения: прежнего текста нет, метаданные нужны, чтобы новое устройство создало
/// сообщение (текст ему придёт последней правкой).
fn edited_stub(conn: &Connection, message_id: &str) -> rusqlite::Result<Option<Value>> {
    conn.query_row(
        "SELECT conversation_id, sender_name, created_at, reply_to, forwarded_from, attachment_hash, attachment_kind,
                attachment_name, attachment_mime, attachment_size, attachment_duration, attachment_thumb
         FROM messages WHERE message_id=?1",
        params![message_id],
        |r| {
            Ok(json!({
                "redacted": "edited",
                "message_id": message_id,
                "conversation_id": r.get::<_, String>(0)?,
                "sender_name": r.get::<_, String>(1)?,
                "created_at": r.get::<_, String>(2)?,
                "reply_to": r.get::<_, Option<String>>(3)?,
                "forwarded_from": r.get::<_, Option<String>>(4)?,
                "attachment_hash": r.get::<_, Option<String>>(5)?,
                "attachment_kind": r.get::<_, Option<String>>(6)?,
                "attachment_name": r.get::<_, Option<String>>(7)?,
                "attachment_mime": r.get::<_, Option<String>>(8)?,
                "attachment_size": r.get::<_, Option<i64>>(9)?,
                "attachment_duration": r.get::<_, Option<i64>>(10)?,
                "attachment_thumb": r.get::<_, Option<String>>(11)?,
                "body": "",
            }))
        },
    )
    .optional()
}

fn message_edit(conn: &Connection, event: &Event) -> Result<(), AppError> {
    let mid = str_field(&event.payload, "message_id").unwrap_or_else(|| event.entity_id.clone());
    let Some(body) = str_field(&event.payload, "body") else {
        return Ok(());
    };
    let edited_at =
        str_field(&event.payload, "edited_at").unwrap_or_else(|| event.created_at.clone());
    let Some(row) = message_row(conn, &mid)? else {
        return Ok(());
    };
    // Чужая правка игнорируется.
    if row.sender != event.device_id {
        return Ok(());
    }
    let edit_stub = json!({ "redacted": "edited", "message_id": mid });
    // Правка удалённого не применяется, и её текст не остаётся в журнале.
    if row.deleted_at.is_some() || tombstone_of(conn, "message", &mid)?.is_some() {
        redact_event_id(
            conn,
            &event.event_id,
            &json!({ "redacted": "deleted", "message_id": mid }),
        )?;
        return Ok(());
    }
    // Последняя правка выигрывает по (edited_at, device_id); автор один, поэтому решает время.
    if let Some(current) = &row.edited_at {
        if edited_at <= *current {
            // Устаревшая правка: её текст в журнале больше не нужен.
            redact_event_id(conn, &event.event_id, &edit_stub)?;
            return Ok(());
        }
    }
    let body: String = body.chars().take(MAX_BODY).collect();
    conn.execute(
        "UPDATE messages SET body=?2, edited_at=?3 WHERE message_id=?1",
        params![mid, body, edited_at],
    )?;
    index_for_search(conn, "message", &mid, "", &body)?;
    // Уведомление не должно показывать старый текст.
    let preview: String = body.chars().take(120).collect();
    conn.execute(
        "UPDATE notifications SET body=?2 WHERE notification_id=?1",
        params![format!("msg:{mid}"), preview],
    )?;
    // Прежний текст уходит и из журнала: прошлые правки, а исходное создание — если у него есть подпись v2
    // (иначе получатель не смог бы создать сообщение из заглушки).
    redact_events(
        conn,
        "message",
        &["edit"],
        &mid,
        Some(&event.event_id),
        &edit_stub,
        false,
    )?;
    if let Some(stub) = edited_stub(conn, &mid)? {
        redact_events(conn, "message", &["create"], &mid, None, &stub, true)?;
    }
    Ok(())
}

fn message_delete(conn: &Connection, event: &Event) -> Result<(), AppError> {
    let mid = str_field(&event.payload, "message_id").unwrap_or_else(|| event.entity_id.clone());
    let at = str_field(&event.payload, "deleted_at").unwrap_or_else(|| event.created_at.clone());
    match message_row(conn, &mid)? {
        None => {
            // Создание ещё не пришло: право проверится, когда придёт само сообщение.
            add_pending(conn, "message", &mid, event, &at)?;
        }
        Some(row) => {
            if !may_delete_for_all(conn, &row.conversation_id, &event.device_id, &row.sender) {
                return Ok(());
            }
            tombstone_raw(conn, "message", &mid, &event.device_id, event.seq, &at)?;
            wipe_message(conn, &mid, &at)?;
        }
    }
    Ok(())
}

/// Вычищенное событие чата. Заглушка не подписана, поэтому из неё берётся только безопасное, и только если
/// подпись v2 события проверена (события старого формата без неё не применяются):
/// «удалено» — место «сообщение удалено» без текста; «правлено» — сообщение без текста (текст придёт
/// последней правкой).
pub fn project_redacted(conn: &Connection, event: &Event) -> Result<(), AppError> {
    if event.entity_type != "message" || event.op != "create" || event.sig2.is_none() {
        return Ok(());
    }
    let p = &event.payload;
    let Some(conversation_id) = str_field(p, "conversation_id").filter(|c| !c.is_empty()) else {
        return Ok(());
    };
    match str_field(p, "redacted").as_deref() {
        Some("edited") => {}
        Some("deleted") => {
            // Место «сообщение удалено»: без текста, вложения и надгробия (заглушка не подписана, а настоящее
            // удаление придёт своим событием и применится по правам).
            let gone: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM conversations WHERE conversation_id=?1 AND deleted_at IS NOT NULL)",
                params![conversation_id],
                |r| r.get(0),
            )?;
            if gone {
                return Ok(());
            }
            let created_at = str_field(p, "created_at")
                .filter(|c| normalize_ts(c).is_some())
                .unwrap_or_else(|| event.created_at.clone());
            conn.execute(
                "INSERT OR IGNORE INTO messages(message_id, conversation_id, sender_device_id, sender_name, body, created_at,
                                                deleted_at, create_seq)
                 VALUES(?1, ?2, ?3, ?4, '', ?5, ?6, ?7)",
                params![
                    event.entity_id,
                    conversation_id,
                    event.device_id,
                    str_field(p, "sender_name").unwrap_or_default(),
                    created_at,
                    event.created_at,
                    event.seq as i64
                ],
            )?;
            return Ok(());
        }
        _ => return Ok(()),
    }
    let payload = MessagePayload {
        message_id: event.entity_id.clone(),
        conversation_id,
        sender_device_id: event.device_id.clone(),
        sender_name: str_field(p, "sender_name").unwrap_or_default(),
        body: String::new(),
        created_at: str_field(p, "created_at").unwrap_or_else(|| event.created_at.clone()),
        reply_to: str_field(p, "reply_to"),
        forwarded_from: str_field(p, "forwarded_from"),
        attachment_hash: str_field(p, "attachment_hash"),
        attachment_kind: str_field(p, "attachment_kind"),
        attachment_name: str_field(p, "attachment_name"),
        attachment_mime: str_field(p, "attachment_mime"),
        attachment_size: p["attachment_size"].as_i64(),
        attachment_duration: p["attachment_duration"].as_i64(),
        attachment_thumb: str_field(p, "attachment_thumb"),
    };
    message_create_with(conn, event, payload)
}

// ---------- Перепроигрывание и уборка ----------

thread_local! {
    /// Идёт перепроигрывание журнала: уведомления о старых сообщениях не создаются.
    static REPLAYING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn replaying() -> bool {
    REPLAYING.with(|r| r.get())
}

/// Флаг в settings: события чатов перепроиграны после обновления.
pub const REPLAY_FLAG: &str = "chat_replay_v2";

/// Шаги после миграции схемы (вызывается при каждом открытии узла, тяжёлое — один раз):
/// - создатель старых чатов (`created_by` пуст) — устройство первого `conversation/upsert` в журнале;
/// - `create_seq` сообщений из журнала;
/// - один раз ([`REPLAY_FLAG`]): заново применить события чатов и сообщений контактам в порядке журнала. Версия 0.2.9
///   хранила, но пропускала неизвестные ей операции (правка, удаление у всех, очистка, закрепление); после
///   обновления они применяются, а тела удалённого вычищаются из журнала. Повторный прогон безопасен.
pub fn startup(conn: &Connection) -> Result<(), AppError> {
    conn.execute(
        "UPDATE conversations SET created_by=(
             SELECT e.device_id FROM events e
              WHERE e.entity_type='conversation' AND e.op='upsert' AND e.entity_id=conversations.conversation_id
              ORDER BY e.rowid LIMIT 1)
         WHERE created_by IS NULL OR created_by=''",
        [],
    )?;
    conn.execute(
        "UPDATE messages SET create_seq=(
             SELECT e.seq FROM events e
              WHERE e.entity_type='message' AND e.op='create' AND e.entity_id=messages.message_id
                AND e.device_id=messages.sender_device_id
              ORDER BY e.rowid LIMIT 1)
         WHERE create_seq IS NULL",
        [],
    )?;
    let done: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key=?1",
            params![REPLAY_FLAG],
            |r| r.get(0),
        )
        .optional()?;
    if done.is_none() {
        replay_chat_events(conn)?;
        conn.execute(
            "INSERT INTO settings(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![REPLAY_FLAG, now()],
        )?;
        // Слова, удалённые из поиска до включения secure-delete, ещё лежат в страницах индекса.
        let _ = conn.execute("INSERT INTO search_fts(search_fts) VALUES('optimize')", []);
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }
    Ok(())
}

/// Заново применяет события чатов (и сообщений контактам) из журнала в порядке их записи (для каждого
/// устройства это порядок seq). Проекции идемпотентны; уведомления о старых сообщениях не создаются.
/// Ошибка одного события не останавливает остальные. Возвращает число применённых событий.
pub fn replay_chat_events(conn: &Connection) -> Result<usize, AppError> {
    let key: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key='network_key'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let events: Vec<Event> = {
        let mut stmt = conn.prepare(&format!(
            "SELECT {EVENT_COLUMNS} FROM events
             WHERE entity_type IN ('conversation', 'message', 'message_status', 'reaction', 'message_star', 'contact_message')
             ORDER BY rowid"
        ))?;
        let rows = stmt.query_map([], event_from_row)?;
        rows.collect::<Result<_, _>>()?
    };
    if events.is_empty() {
        return Ok(0);
    }
    let tx = conn.unchecked_transaction()?;
    let applied = replay(&tx, events, key.as_deref())?;
    tx.commit()?;
    Ok(applied)
}

/// Действия устройства `device` с общими чатами, сделанные после того, как оно увидело подтверждение главного
/// (`by`, `seq`), но пришедшие раньше него: применяются теперь. Внутри транзакции вызывающего.
pub fn replay_confirmed(
    conn: &Connection,
    device: &str,
    by: &str,
    seq: u64,
) -> Result<usize, AppError> {
    let key: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key='network_key'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let mut events: Vec<Event> = {
        let mut stmt = conn.prepare(&format!(
            "SELECT {EVENT_COLUMNS} FROM events
             WHERE device_id=?1 AND entity_type='conversation' AND op IN ('clear', 'delete', 'trash')
             ORDER BY seq"
        ))?;
        let rows = stmt.query_map(params![device], event_from_row)?;
        rows.collect::<Result<_, _>>()?
    };
    events.retain(|e| e.deps.get(by).copied().unwrap_or(0) >= seq);
    replay(conn, events, key.as_deref())
}

/// Применяет события заново, без уведомлений; ошибка одного не останавливает остальные.
fn replay(conn: &Connection, events: Vec<Event>, key: Option<&str>) -> Result<usize, AppError> {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            REPLAYING.with(|r| r.set(false));
        }
    }
    REPLAYING.with(|r| r.set(true));
    let _reset = Reset;
    let mut applied = 0usize;
    for mut ev in events {
        if let Some(sealed) = ev
            .payload
            .get("sealed")
            .and_then(Value::as_str)
            .map(str::to_string)
        {
            match key.and_then(|k| {
                crate::e2ee::open_payload_any(conn, &sealed, k)
                    .ok()
                    .flatten()
            }) {
                Some(p) => ev.payload = p,
                None if ev.redacted => ev.payload = Value::Null,
                None => continue,
            }
        }
        conn.execute_batch("SAVEPOINT chat_replay")?;
        let result = if ev.redacted {
            project_redacted(conn, &ev)
        } else if ev.entity_type == "contact_message" {
            crate::contacts::project(conn, &ev)
        } else {
            project(conn, &ev).map(|_| ())
        };
        match result {
            Ok(()) => {
                conn.execute_batch("RELEASE chat_replay")?;
                applied += 1;
            }
            Err(_) => conn.execute_batch("ROLLBACK TO chat_replay; RELEASE chat_replay")?,
        }
    }
    Ok(applied)
}

/// После вычистки: удаляет с диска вложения, на которые больше никто не ссылается, и сбрасывает WAL, чтобы
/// прежние версии страниц с текстом не лежали в файле журнала SQLite. Файлы удаляются без блокировки БД.
pub fn flush_redactions(node: &Node) {
    let pending = crate::events::take_redaction_flag();
    let hashes: Vec<String> = {
        let Ok(conn) = node.db.lock() else { return };
        let mut out = Vec::new();
        if let Ok(mut stmt) = conn.prepare("SELECT hash FROM chat_blob_gc") {
            if let Ok(rows) = stmt.query_map([], |r| r.get::<_, String>(0)) {
                out = rows.filter_map(Result::ok).collect();
            }
        }
        out
    };
    for hash in hashes {
        let referenced = {
            let Ok(conn) = node.db.lock() else { return };
            let n: i64 = conn
                .query_row(
                    "SELECT (SELECT COUNT(*) FROM messages WHERE attachment_hash=?1 AND deleted_at IS NULL)
                          + (SELECT COUNT(*) FROM files WHERE hash=?1)
                          + (SELECT COUNT(*) FROM chat_uploads WHERE hash=?1)
                          + (SELECT COUNT(*) FROM file_objects WHERE hash=?1)",
                    params![hash],
                    |r| r.get(0),
                )
                .unwrap_or(1);
            n > 0
        };
        if !referenced && valid_blob_hash(&hash) {
            let dir = node.data_dir.join("blobs").join(&hash);
            if dir.is_dir() {
                let _ = std::fs::remove_dir_all(&dir);
            }
            if let Ok(conn) = node.db.lock() {
                let _ = conn.execute("DELETE FROM file_chunks WHERE hash=?1", params![hash]);
            }
        }
        if let Ok(conn) = node.db.lock() {
            let _ = conn.execute("DELETE FROM chat_blob_gc WHERE hash=?1", params![hash]);
        }
    }
    if pending {
        if let Ok(conn) = node.db.lock() {
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        }
    }
}

// ---------- HTTP ----------

fn now() -> String {
    crypto::now_rfc3339()
}

fn is_adult(node: &Arc<Node>) -> bool {
    crate::location::current_role(node) == "adult"
}

struct ChatRow {
    deleted: bool,
}

fn chat_row(conn: &Connection, id: &str) -> rusqlite::Result<Option<ChatRow>> {
    conn.query_row(
        "SELECT deleted_at IS NOT NULL OR conversation_id IN (SELECT conversation_id FROM chat_trashed)
         FROM conversations WHERE conversation_id=?1",
        params![id],
        |r| {
            Ok(ChatRow {
                deleted: r.get(0)?,
            })
        },
    )
    .optional()
}

/// Условие «сообщение видно этому устройству»: не скрыто у меня и новее локальной очистки.
/// Параметры: ?1 моё устройство, ?2 порог очистки (или '').
const VISIBLE: &str =
    "NOT EXISTS (SELECT 1 FROM message_hidden h WHERE h.message_id=m.message_id AND h.device_id=?1)
     AND m.created_at > ?2";

fn local_state(
    conn: &Connection,
    conv: &str,
    me: &str,
) -> rusqlite::Result<(String, Option<String>)> {
    let row: Option<(Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT cleared_before, hidden_at FROM conversation_local WHERE conversation_id=?1 AND device_id=?2",
            params![conv, me],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (cleared, hidden) = row.unwrap_or((None, None));
    Ok((cleared.unwrap_or_default(), hidden))
}

fn my_read_upto(conn: &Connection, conv: &str, me: &str) -> rusqlite::Result<String> {
    Ok(conn
        .query_row(
            "SELECT read_upto FROM conversation_reads WHERE conversation_id=?1 AND device_id=?2",
            params![conv, me],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .unwrap_or_default())
}

/// Непрочитанные: чужие неудалённые видимые сообщения новее моего `read_upto` и без старой отметки «прочитано».
fn unread_count(
    conn: &Connection,
    conv: &str,
    me: &str,
    cleared: &str,
    read_upto: &str,
) -> rusqlite::Result<i64> {
    conn.query_row(
        &format!(
            "SELECT COUNT(*) FROM messages m
             WHERE m.conversation_id=?3 AND {VISIBLE}
               AND m.deleted_at IS NULL AND m.sender_device_id<>?1 AND m.created_at > ?4
               AND NOT EXISTS (SELECT 1 FROM message_status ms
                               WHERE ms.message_id=m.message_id AND ms.device_id=?1 AND ms.read_at IS NOT NULL)"
        ),
        params![me, cleared, conv, read_upto],
        |r| r.get(0),
    )
}

/// Заглушен ли чат на этом устройстве: (действует ли сейчас, до какого времени). Истёкшая заглушка не действует.
fn mute_state(conn: &Connection, conv: &str) -> (bool, Option<String>) {
    let row: Option<(i64, Option<String>)> = conn
        .query_row(
            "SELECT muted, muted_until FROM chat_prefs WHERE conversation_id=?1",
            params![conv],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .ok()
        .flatten();
    let Some((muted, until)) = row else {
        return (false, None);
    };
    if muted == 0 {
        return (false, None);
    }
    match until {
        None => (true, None),
        Some(u) => match chrono::DateTime::parse_from_rfc3339(&u) {
            Ok(t) if t.with_timezone(&chrono::Utc) > chrono::Utc::now() => (true, Some(u)),
            Ok(_) => (false, None),
            // Непонятное время не должно заглушать навсегда.
            Err(_) => (false, None),
        },
    }
}

/// Курсоры доставки активных устройств семьи (кроме этого): `peer_have.max_seq`, 0 если ещё ничего не получено.
fn peer_seqs(conn: &Connection, me: &str) -> rusqlite::Result<Vec<i64>> {
    let mut stmt = conn.prepare(
        "SELECT COALESCE(ph.max_seq, 0) FROM devices d
         LEFT JOIN peer_have ph ON ph.peer_device_id=d.device_id AND ph.device_id=?1
         WHERE d.status='active' AND d.device_id<>?1",
    )?;
    let rows = stmt.query_map(params![me], |r| r.get::<_, i64>(0))?;
    rows.collect()
}

/// Адресный чат виден участникам и создателю; чат без участников — всей семье.
/// Это только показ: данные получает каждое устройство семьи (общий ключ).
pub(crate) fn addressed_to(members: &str, created_by: Option<&str>, me: &str) -> bool {
    let members: Vec<String> = serde_json::from_str(members).unwrap_or_default();
    members.is_empty() || created_by == Some(me) || members.iter().any(|m| m == me)
}

fn device_label(conn: &Connection, device_id: &str) -> Option<String> {
    conn.query_row(
        "SELECT COALESCE((SELECT NULLIF(alias,'') FROM device_aliases WHERE device_id=?1),
                         (SELECT name FROM devices WHERE device_id=?1))",
        params![device_id],
        |r| r.get(0),
    )
    .ok()
    .flatten()
}

pub async fn chats_list(State(node): State<Arc<Node>>) -> ChatResult<Json<Value>> {
    let me = node.identity().device_id;
    // Роль читается до блокировки БД (current_role сам берёт ту же блокировку).
    let adult = is_adult(&node);
    let conn = node.db.lock().expect("db lock");
    #[allow(clippy::type_complexity)]
    let chats: Vec<(
        String,
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
    )> = {
        let mut stmt = conn.prepare(
            "SELECT conversation_id, title, kind, members, created_at, created_by, pinned_message_id, pinned_by
             FROM conversations WHERE deleted_at IS NULL
               AND conversation_id NOT IN (SELECT conversation_id FROM chat_trashed) ORDER BY created_at",
        )?;
        let mapped = stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
            ))
        })?;
        mapped.collect::<Result<_, _>>()?
    };
    let mut out = Vec::new();
    for (id, title, kind, members, created_at, created_by, pinned, pinned_by) in chats {
        if !addressed_to(&members, created_by.as_deref(), &me) {
            continue;
        }
        let listed: Vec<String> = serde_json::from_str(&members).unwrap_or_default();
        let others: std::collections::BTreeSet<String> = if listed.is_empty() {
            Default::default()
        } else {
            listed
                .into_iter()
                .chain(created_by.clone())
                .filter(|d| *d != me)
                .collect()
        };
        let member_names: Vec<String> = others
            .iter()
            .filter_map(|d| device_label(&conn, d))
            .collect();
        // Переписку двоих каждый видит под именем собеседника.
        let title = match member_names.as_slice() {
            [other] if kind == "direct" => other.clone(),
            _ => title,
        };
        let (cleared, hidden_at) = local_state(&conn, &id, &me)?;
        let count: i64 = conn.query_row(
            &format!("SELECT COUNT(*) FROM messages m WHERE m.conversation_id=?3 AND {VISIBLE}"),
            params![me, cleared, id],
            |r| r.get(0),
        )?;
        // Скрытый у меня чат возвращается, когда в нём появляется новое сообщение.
        if hidden_at.is_some() && count == 0 {
            continue;
        }
        let last: Option<(String, String, Option<String>, String)> = conn
            .query_row(
                &format!(
                    "SELECT m.body, m.created_at, m.deleted_at, m.sender_name, m.attachment_kind, m.attachment_name
                     FROM messages m
                     WHERE m.conversation_id=?3 AND {VISIBLE} ORDER BY m.created_at DESC LIMIT 1"
                ),
                params![me, cleared, id],
                |r| {
                    let mut body: String = r.get(0)?;
                    // Сообщение без текста: в списке вместо пустой строки — что вложено.
                    if let Some(kind) = r.get::<_, Option<String>>(4)? {
                        if body.trim().is_empty() {
                            body = crate::attachments::label(
                                &kind,
                                r.get::<_, Option<String>>(5)?.as_deref(),
                            );
                        }
                    }
                    Ok((body, r.get(1)?, r.get(2)?, r.get(3)?))
                },
            )
            .optional()?;
        let read_upto = my_read_upto(&conn, &id, &me)?;
        let unread = unread_count(&conn, &id, &me, &cleared, &read_upto)?;
        let pinned_message_id = match pinned {
            Some(mid) => {
                let alive: Option<Option<String>> = conn
                    .query_row(
                        "SELECT deleted_at FROM messages WHERE message_id=?1",
                        params![mid],
                        |r| r.get(0),
                    )
                    .optional()?;
                match alive {
                    Some(None) => Some(mid),
                    _ => None,
                }
            }
            None => None,
        };
        let (muted, muted_until) = mute_state(&conn, &id);
        out.push(json!({
            "conversation_id": id,
            "title": title,
            "kind": kind,
            "members": members,
            "member_names": member_names,
            "created_at": created_at,
            "created_by": created_by,
            "message_count": count,
            "last_body": last.as_ref().map(|l| l.0.clone()),
            "last_at": last.as_ref().map(|l| l.1.clone()),
            "last_deleted": last.as_ref().map(|l| l.2.is_some()).unwrap_or(false),
            "last_sender_name": last.as_ref().map(|l| l.3.clone()),
            "unread": unread,
            "muted": muted,
            "muted_until": muted_until,
            "pinned_message_id": pinned_message_id,
            "pinned_by": if pinned_message_id.is_some() { pinned_by } else { None },
            // Детский профиль не модерирует никогда, даже свой чат (API всё равно ответит child_forbidden).
            "can_moderate": adult && may_moderate(&conn, &id, &me)?,
            "can_delete": adult && (may_moderate(&conn, &id, &me)? || is_main_device(&conn, &me)?),
        }));
    }
    Ok(Json(json!({ "chats": out })))
}

#[derive(Deserialize)]
pub struct ChatCreateRequest {
    title: String,
    #[serde(default = "default_chat_kind")]
    kind: String,
    #[serde(default)]
    members: Vec<String>,
}
fn default_chat_kind() -> String {
    "group".to_string()
}

pub async fn chat_create(
    State(node): State<Arc<Node>>,
    Json(body): Json<ChatCreateRequest>,
) -> ChatResult<Json<Value>> {
    let conversation_id = uuid::Uuid::new_v4().to_string();
    let me = node.identity().device_id;
    let event = create_local_event(
        &node,
        "conversation",
        "upsert",
        &conversation_id,
        json!({
            "conversation_id": conversation_id,
            "title": body.title,
            "kind": body.kind,
            "members": body.members,
            "created_at": now(),
            "created_by": me,
        }),
    )?;
    Ok(Json(
        json!({ "conversation_id": conversation_id, "event_id": event.event_id, "created_by": me }),
    ))
}

/// Сколько сообщений отдаётся без `?limit` (последние).
pub const DEFAULT_PAGE: i64 = 500;
const MAX_PAGE: i64 = 2000;

#[derive(Deserialize, Default)]
pub struct MessagesQuery {
    /// Сколько сообщений вернуть (1..2000, по умолчанию 500).
    #[serde(default)]
    limit: Option<i64>,
    /// Только сообщения строго раньше этого `created_at` (листание назад); отдаются последние `limit` из них.
    #[serde(default)]
    before: Option<String>,
    /// Только сообщения строго позже этого `created_at` (дозагрузка новых); отдаются первые `limit` из них.
    #[serde(default)]
    since: Option<String>,
}

pub async fn chat_messages(
    State(node): State<Arc<Node>>,
    Path(conversation_id): Path<String>,
    Query(q): Query<MessagesQuery>,
) -> ChatResult<Json<Value>> {
    let me = node.identity().device_id;
    let limit = q.limit.unwrap_or(DEFAULT_PAGE).clamp(1, MAX_PAGE);
    let before = q.before.unwrap_or_default();
    let since = q.since.unwrap_or_default();
    // С `since` без `before` листаем вперёд (старые первыми), иначе берём последние.
    let forward = !since.is_empty() && before.is_empty();
    let conn = node.db.lock().expect("db lock");
    let chat = chat_row(&conn, &conversation_id)?;
    if chat.as_ref().map(|c| c.deleted).unwrap_or(false) {
        return Ok(Json(
            json!({ "messages": [], "chat_deleted": true, "has_more": false }),
        ));
    }
    let (cleared, _) = local_state(&conn, &conversation_id, &me)?;
    let my_read = my_read_upto(&conn, &conversation_id, &me)?;
    let others_read: String = conn
        .query_row(
            "SELECT COALESCE(MAX(read_upto), '') FROM conversation_reads WHERE conversation_id=?1 AND device_id<>?2",
            params![conversation_id, me],
            |r| r.get(0),
        )?;
    let peers: Vec<i64> = peer_seqs(&conn, &me)?;
    // Реакции: emoji -> (count, mine) по каждому сообщению.
    let mut reactions: BTreeMap<String, BTreeMap<String, (i64, bool)>> = BTreeMap::new();
    {
        let mut stmt = conn.prepare(
            "SELECT r.message_id, r.emoji, r.device_id FROM message_reactions r
             JOIN messages m ON m.message_id=r.message_id
             WHERE m.conversation_id=?1 AND m.deleted_at IS NULL ORDER BY r.created_at",
        )?;
        let rows = stmt.query_map(params![conversation_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (mid, emoji, device) = row?;
            let entry = reactions
                .entry(mid)
                .or_default()
                .entry(emoji)
                .or_insert((0, false));
            entry.0 += 1;
            entry.1 |= device == me;
        }
    }
    let starred: HashSet<String> = {
        let mut stmt = conn.prepare(
            "SELECT s.message_id FROM message_stars s JOIN messages m ON m.message_id=s.message_id
             WHERE s.device_id=?1 AND m.conversation_id=?2",
        )?;
        let rows = stmt.query_map(params![me, conversation_id], |r| r.get::<_, String>(0))?;
        rows.collect::<Result<_, _>>()?
    };
    let mut stmt = conn.prepare(&format!(
        "SELECT m.message_id, m.conversation_id, m.sender_device_id, m.sender_name, m.body,
                m.created_at, m.reply_to, m.forwarded_from, m.attachment_hash, m.attachment_kind,
                m.edited_at, m.deleted_at,
                COALESCE(m.create_seq, (SELECT e.seq FROM events e WHERE e.entity_type='message' AND e.entity_id=m.message_id
                   AND e.device_id=m.sender_device_id AND e.op='create' LIMIT 1)),
                (SELECT COUNT(*) FROM message_status ms WHERE ms.message_id=m.message_id AND ms.device_id=?1 AND ms.read_at IS NOT NULL),
                (SELECT COUNT(*) FROM message_status ms WHERE ms.message_id=m.message_id AND ms.device_id<>?1 AND ms.read_at IS NOT NULL),
                m.attachment_name, m.attachment_size, m.attachment_duration, m.attachment_thumb
         FROM messages m
         WHERE m.conversation_id=?3 AND {VISIBLE}
           AND (?4 = '' OR m.created_at < ?4) AND (?5 = '' OR m.created_at > ?5)
         ORDER BY m.created_at {order}, m.message_id {order} LIMIT ?6",
        order = if forward { "ASC" } else { "DESC" }
    ))?;
    let rows = stmt.query_map(
        params![me, cleared, conversation_id, before, since, limit + 1],
        |r| {
            let message_id: String = r.get(0)?;
            let sender_device_id: String = r.get(2)?;
            let created_at: String = r.get(5)?;
            let deleted = r.get::<_, Option<String>>(11)?.is_some();
            let seq: Option<i64> = r.get(12)?;
            let is_mine = sender_device_id == me;
            let delivered = !is_mine
                || seq
                    .map(|seq| !peers.is_empty() && peers.iter().all(|p| *p >= seq))
                    .unwrap_or(false);
            let own_read =
                r.get::<_, i64>(13)? > 0 || (!my_read.is_empty() && my_read >= created_at);
            let other_read =
                r.get::<_, i64>(14)? > 0 || (!others_read.is_empty() && others_read >= created_at);
            let read = if is_mine { other_read } else { own_read };
            let message_reactions: Vec<Value> = if deleted {
                Vec::new()
            } else {
                reactions
                    .get(&message_id)
                    .map(|m| {
                        m.iter()
                            .map(|(e, (c, mine))| json!({ "emoji": e, "count": c, "mine": mine }))
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let is_starred = !deleted && starred.contains(&message_id);
            let att_size: Option<i64> = r.get(16)?;
            let att_local = match (r.get::<_, Option<String>>(8)?, att_size) {
                (Some(hash), Some(size)) if !deleted => {
                    crate::attachments::is_local(&node, &hash, size as u64)
                }
                _ => false,
            };
            Ok(json!({
                "attachment_name": r.get::<_, Option<String>>(15)?,
                "attachment_size": att_size,
                "attachment_duration": r.get::<_, Option<i64>>(17)?,
                "attachment_thumb": r.get::<_, Option<String>>(18)?,
                "attachment_local": att_local,
                "message_id": message_id,
                "conversation_id": r.get::<_, String>(1)?,
                "sender_device_id": sender_device_id,
                "sender_name": r.get::<_, String>(3)?,
                "body": if deleted { String::new() } else { r.get::<_, String>(4)? },
                "created_at": created_at,
                "reply_to": r.get::<_, Option<String>>(6)?,
                "forwarded_from": if deleted { None } else { r.get::<_, Option<String>>(7)? },
                "attachment_hash": if deleted { None } else { r.get::<_, Option<String>>(8)? },
                "attachment_kind": if deleted { None } else { r.get::<_, Option<String>>(9)? },
                "edited_at": if deleted { None } else { r.get::<_, Option<String>>(10)? },
                "deleted": deleted,
                "reactions": message_reactions,
                "starred": is_starred,
                "mine": is_mine,
                // Нет других активных устройств: сообщение пока только здесь, а не «в очереди».
                "delivery_status": if delivered {
                    "delivered"
                } else if peers.is_empty() {
                    "local"
                } else {
                    "queued"
                },
                "read": read,
            }))
        },
    )?;
    let mut messages = rows.collect::<Result<Vec<_>, _>>()?;
    let has_more = messages.len() as i64 > limit;
    messages.truncate(limit as usize);
    if !forward {
        messages.reverse();
    }
    Ok(Json(
        json!({ "messages": messages, "has_more": has_more, "limit": limit }),
    ))
}

/// Прочитано: одно событие `conversation/read_upto` до последнего видимого сообщения.
pub async fn chat_mark_read(
    State(node): State<Arc<Node>>,
    Path(conversation_id): Path<String>,
) -> ChatResult<Json<Value>> {
    let me = node.identity().device_id;
    let (unread, current, last) = {
        let conn = node.db.lock().expect("db lock");
        let (cleared, _) = local_state(&conn, &conversation_id, &me)?;
        let current = my_read_upto(&conn, &conversation_id, &me)?;
        let unread = unread_count(&conn, &conversation_id, &me, &cleared, &current)?;
        let last: Option<(String, String)> = conn
            .query_row(
                "SELECT message_id, created_at FROM messages WHERE conversation_id=?1 ORDER BY created_at DESC LIMIT 1",
                params![conversation_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        conn.execute(
            "UPDATE notifications SET read_at=?2 WHERE kind='message' AND entity_id=?1 AND read_at IS NULL",
            params![conversation_id, now()],
        )?;
        (unread, current, last)
    };
    let Some((last_id, last_at)) = last else {
        return Ok(Json(
            json!({ "conversation_id": conversation_id, "marked": 0, "read_upto": Value::Null }),
        ));
    };
    if last_at <= current {
        return Ok(Json(
            json!({ "conversation_id": conversation_id, "marked": 0, "read_upto": current }),
        ));
    }
    create_local_event(
        &node,
        "conversation",
        "read_upto",
        &format!("{conversation_id}:{me}"),
        json!({ "conversation_id": conversation_id, "device_id": me, "read_upto": last_at, "message_id": last_id }),
    )?;
    Ok(Json(
        json!({ "conversation_id": conversation_id, "marked": unread, "read_upto": last_at }),
    ))
}

#[derive(Deserialize)]
pub struct MessageCreateRequest {
    #[serde(default)]
    body: String,
    #[serde(default)]
    reply_to: Option<String>,
    #[serde(default)]
    attachment_hash: Option<String>,
    #[serde(default)]
    attachment_kind: Option<String>,
    #[serde(default)]
    attachment_thumb: Option<String>,
    #[serde(default)]
    forwarded_from: Option<String>,
}

/// Вложение исходящего сообщения: хэш должен быть загружен на это устройство или уже быть в семейной переписке.
fn outgoing_attachment(
    node: &Arc<Node>,
    body: &MessageCreateRequest,
) -> ChatResult<Option<(String, String, crate::attachments::Meta)>> {
    let Some(hash) = body.attachment_hash.as_deref().filter(|h| !h.is_empty()) else {
        return Ok(None);
    };
    let kind = body.attachment_kind.as_deref().unwrap_or("file");
    if !valid_blob_hash(hash) || !crate::attachments::KINDS.contains(&kind) {
        return Err(ChatError::bad_attachment());
    }
    if kind == "file" && !is_adult(node) {
        crate::child_mode::log_block(node, "POST /api/chats/messages", "", "child_file");
        return Err(ChatError::child_forbidden());
    }
    let found = {
        let conn = node.db.lock().expect("db lock");
        crate::attachments::find(&conn, hash, kind)?
    };
    let mut meta = found.ok_or_else(ChatError::attachment_not_found)?;
    if body.attachment_thumb.is_some() {
        meta.thumb = body.attachment_thumb.clone();
    }
    Ok(crate::attachments::sanitize(Some(hash), Some(kind), meta))
}

fn check_body(body: &str) -> ChatResult<()> {
    if body.chars().count() > MAX_BODY {
        return Err(ChatError::too_long());
    }
    Ok(())
}

pub async fn chat_message_create(
    State(node): State<Arc<Node>>,
    Path(conversation_id): Path<String>,
    Json(body): Json<MessageCreateRequest>,
) -> ChatResult<Json<Value>> {
    check_body(&body.body)?;
    if body.body.trim().is_empty() && body.attachment_hash.as_deref().unwrap_or("").is_empty() {
        return Err(ChatError::empty());
    }
    let attachment = outgoing_attachment(&node, &body)?;
    {
        let conn = node.db.lock().expect("db lock");
        match chat_row(&conn, &conversation_id)? {
            None => return Err(ChatError::chat_not_found()),
            Some(c) if c.deleted => return Err(ChatError::chat_deleted()),
            Some(_) => {}
        }
    }
    let message_id = uuid::Uuid::new_v4().to_string();
    let identity = node.identity();
    let delivery_status = {
        let conn = node.db.lock().expect("db lock");
        if peer_seqs(&conn, &identity.device_id)?.is_empty() {
            "local"
        } else {
            "queued"
        }
    };
    let mut payload = json!({
        "message_id": message_id,
        "conversation_id": conversation_id,
        "sender_device_id": identity.device_id,
        "sender_name": identity.name,
        "body": body.body,
        "created_at": now(),
        "reply_to": body.reply_to,
        "forwarded_from": body.forwarded_from,
        "attachment_hash": null,
        "attachment_kind": null,
    });
    if let Some((hash, kind, meta)) = &attachment {
        payload["attachment_hash"] = json!(hash);
        payload["attachment_kind"] = json!(kind);
        payload["attachment_name"] = json!(meta.name);
        payload["attachment_mime"] = json!(meta.mime);
        payload["attachment_size"] = json!(meta.size);
        payload["attachment_duration"] = json!(meta.duration);
        payload["attachment_thumb"] = json!(meta.thumb);
    }
    let event = create_local_event(&node, "message", "create", &message_id, payload)?;
    if let Some((hash, kind, _)) = &attachment {
        // Сообщение создано: ссылку держит оно, запись «загружено, но не отправлено» больше не нужна.
        let conn = node.db.lock().expect("db lock");
        conn.execute(
            "DELETE FROM chat_uploads WHERE hash=?1 AND kind=?2",
            params![hash, kind],
        )?;
    }
    Ok(Json(
        json!({ "message_id": message_id, "event_id": event.event_id, "delivery_status": delivery_status }),
    ))
}

/// Сообщение, с которым работает действие: существует, видно и (если нужно) не удалено.
fn load_message(node: &Arc<Node>, message_id: &str) -> ChatResult<MessageRow> {
    let conn = node.db.lock().expect("db lock");
    let row = message_row(&conn, message_id)?.ok_or_else(ChatError::message_not_found)?;
    if chat_row(&conn, &row.conversation_id)?
        .map(|c| c.deleted)
        .unwrap_or(false)
    {
        return Err(ChatError::chat_deleted());
    }
    Ok(row)
}

#[derive(Deserialize)]
pub struct MessageEditRequest {
    body: String,
}

pub async fn message_edit_handler(
    State(node): State<Arc<Node>>,
    Path(message_id): Path<String>,
    Json(body): Json<MessageEditRequest>,
) -> ChatResult<Json<Value>> {
    let me = node.identity().device_id;
    let row = load_message(&node, &message_id)?;
    if row.deleted_at.is_some() {
        return Err(ChatError::message_deleted());
    }
    if row.sender != me {
        return Err(ChatError::not_author());
    }
    check_body(&body.body)?;
    if body.body.trim().is_empty() {
        return Err(ChatError::empty());
    }
    let mut edited_at = now();
    // Часы устройства могли отстать: правка всё равно должна быть новее предыдущей.
    if let Some(prev) = &row.edited_at {
        if edited_at <= *prev {
            edited_at = bump(prev);
        }
    }
    let event = create_local_event(
        &node,
        "message",
        "edit",
        &message_id,
        json!({ "message_id": message_id, "conversation_id": row.conversation_id, "body": body.body, "edited_at": edited_at }),
    )?;
    flush_redactions(&node);
    Ok(Json(
        json!({ "message_id": message_id, "edited_at": edited_at, "event_id": event.event_id }),
    ))
}

fn bump(ts: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(ts)
        .map(|t| {
            (t.with_timezone(&chrono::Utc) + chrono::Duration::milliseconds(1))
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        })
        .unwrap_or_else(|_| format!("{ts}~"))
}

#[derive(Deserialize)]
pub struct ScopeQuery {
    #[serde(default)]
    scope: Option<String>,
}

fn parse_scope(scope: Option<&str>) -> ChatResult<&'static str> {
    match scope.unwrap_or("me") {
        "me" => Ok("me"),
        "all" => Ok("all"),
        _ => Err(ChatError::bad_scope()),
    }
}

pub async fn message_delete_handler(
    State(node): State<Arc<Node>>,
    Path(message_id): Path<String>,
    Query(q): Query<ScopeQuery>,
) -> ChatResult<Json<Value>> {
    let scope = parse_scope(q.scope.as_deref())?;
    let me = node.identity().device_id;
    let row = {
        let conn = node.db.lock().expect("db lock");
        message_row(&conn, &message_id)?.ok_or_else(ChatError::message_not_found)?
    };
    if scope == "me" {
        let conn = node.db.lock().expect("db lock");
        conn.execute(
            "INSERT OR IGNORE INTO message_hidden(message_id, device_id, hidden_at) VALUES(?1, ?2, ?3)",
            params![message_id, me, now()],
        )?;
        // Текст скрытого не должен оставаться в уведомлениях.
        conn.execute(
            "DELETE FROM notifications WHERE notification_id=?1",
            params![format!("msg:{message_id}")],
        )?;
        return Ok(Json(
            json!({ "message_id": message_id, "scope": "me", "deleted": true }),
        ));
    }
    if row.deleted_at.is_some() {
        return Ok(Json(
            json!({ "message_id": message_id, "scope": "all", "deleted": true, "already": true }),
        ));
    }
    let allowed = {
        let conn = node.db.lock().expect("db lock");
        may_delete_for_all(&conn, &row.conversation_id, &me, &row.sender)
    };
    if !allowed {
        return Err(ChatError::not_author());
    }
    let event = create_local_event(
        &node,
        "message",
        "delete",
        &message_id,
        json!({ "message_id": message_id, "conversation_id": row.conversation_id, "scope": "all", "deleted_at": now() }),
    )?;
    flush_redactions(&node);
    Ok(Json(
        json!({ "message_id": message_id, "scope": "all", "deleted": true, "event_id": event.event_id }),
    ))
}

#[derive(Deserialize)]
pub struct ClearRequest {
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    upto: Option<String>,
}

fn set_local(
    conn: &Connection,
    conv: &str,
    me: &str,
    cleared: &str,
    hidden: Option<&str>,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO conversation_local(conversation_id, device_id, cleared_before, hidden_at) VALUES(?1, ?2, ?3, ?4)
         ON CONFLICT(conversation_id, device_id) DO UPDATE SET
           cleared_before=CASE WHEN conversation_local.cleared_before IS NULL OR conversation_local.cleared_before < excluded.cleared_before
                               THEN excluded.cleared_before ELSE conversation_local.cleared_before END,
           hidden_at=COALESCE(excluded.hidden_at, conversation_local.hidden_at)",
        params![conv, me, cleared, hidden],
    )?;
    Ok(())
}

/// Уведомления о сообщениях чата не позже `upto` (после «очистить/скрыть у меня» текста в них быть не должно).
fn drop_chat_notifications(conn: &Connection, conv: &str, upto: &str) -> rusqlite::Result<()> {
    conn.execute(
        "DELETE FROM notifications WHERE kind='message' AND entity_id=?1
           AND notification_id IN (SELECT 'msg:' || message_id FROM messages WHERE conversation_id=?1 AND created_at<=?2)",
        params![conv, upto],
    )?;
    Ok(())
}

/// Порог очистки от клиента: время RFC3339 не позже «сейчас» (небольшое расхождение часов браузера
/// и узла, до минуты, приводится к «сейчас»). Иначе `bad_upto`: строка вроде "9" затёрла бы всё будущее.
pub fn validate_upto(
    upto: Option<&str>,
    now_ts: chrono::DateTime<chrono::Utc>,
) -> ChatResult<String> {
    let now_s = now_ts.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let Some(raw) = upto.map(str::trim).filter(|u| !u.is_empty()) else {
        return Ok(now_s);
    };
    let t = chrono::DateTime::parse_from_rfc3339(raw)
        .map_err(|_| ChatError::bad_upto())?
        .with_timezone(&chrono::Utc);
    if t > now_ts + chrono::Duration::seconds(60) {
        return Err(ChatError::bad_upto());
    }
    if t > now_ts {
        return Ok(now_s);
    }
    Ok(t.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
}

/// Бывшее детское устройство, ещё не подтверждённое главным: семья его действие не применит — говорим сразу.
fn require_confirmed_adult(conn: &Connection, me: &str) -> ChatResult<()> {
    if !is_main_device(conn, me)? && !crate::child_mode::trusted_adult(conn, me)? {
        return Err(ChatError::adult_unconfirmed());
    }
    Ok(())
}

/// Проверка «у всех» для чата: взрослый профиль и право модерации.
fn require_moderator(node: &Arc<Node>, conv: &str, me: &str) -> ChatResult<()> {
    if !is_adult(node) {
        return Err(ChatError::child_forbidden());
    }
    let conn = node.db.lock().expect("db lock");
    if !may_moderate(&conn, conv, me)? {
        return Err(ChatError::not_owner());
    }
    require_confirmed_adult(&conn, me)
}

pub async fn chat_clear(
    State(node): State<Arc<Node>>,
    Path(conversation_id): Path<String>,
    Json(body): Json<ClearRequest>,
) -> ChatResult<Json<Value>> {
    let scope = parse_scope(body.scope.as_deref())?;
    let me = node.identity().device_id;
    let upto = validate_upto(body.upto.as_deref(), chrono::Utc::now())?;
    {
        let conn = node.db.lock().expect("db lock");
        match chat_row(&conn, &conversation_id)? {
            None => return Err(ChatError::chat_not_found()),
            Some(c) if c.deleted => return Err(ChatError::chat_deleted()),
            Some(_) => {}
        }
        if scope == "me" {
            set_local(&conn, &conversation_id, &me, &upto, None)?;
            drop_chat_notifications(&conn, &conversation_id, &upto)?;
            return Ok(Json(
                json!({ "conversation_id": conversation_id, "scope": "me", "upto": upto }),
            ));
        }
    }
    require_moderator(&node, &conversation_id, &me)?;
    let event = create_local_event(
        &node,
        "conversation",
        "clear",
        &conversation_id,
        json!({ "conversation_id": conversation_id, "upto": upto }),
    )?;
    flush_redactions(&node);
    Ok(Json(
        json!({ "conversation_id": conversation_id, "scope": "all", "upto": upto, "event_id": event.event_id }),
    ))
}

pub async fn chat_delete(
    State(node): State<Arc<Node>>,
    Path(conversation_id): Path<String>,
    Query(q): Query<ScopeQuery>,
) -> ChatResult<Json<Value>> {
    let scope = parse_scope(q.scope.as_deref())?;
    let me = node.identity().device_id;
    let at = now();
    {
        let conn = node.db.lock().expect("db lock");
        match chat_row(&conn, &conversation_id)? {
            None => return Err(ChatError::chat_not_found()),
            Some(c) if c.deleted => {
                return Ok(Json(
                    json!({ "conversation_id": conversation_id, "scope": scope, "deleted": true, "already": true }),
                ))
            }
            Some(_) => {}
        }
        if scope == "me" {
            // Скрыть у себя: история очищается, чат вернётся с новым сообщением.
            set_local(&conn, &conversation_id, &me, &at, Some(&at))?;
            drop_chat_notifications(&conn, &conversation_id, &at)?;
            return Ok(Json(
                json!({ "conversation_id": conversation_id, "scope": "me", "deleted": true }),
            ));
        }
    }
    require_deleter(&node, &conversation_id, &me)?;
    require_confirmed_adult(&node.db.lock().expect("db lock"), &me)?;
    let event = create_local_event(
        &node,
        "conversation",
        "trash",
        &conversation_id,
        json!({ "conversation_id": conversation_id }),
    )?;
    Ok(Json(json!({
        "conversation_id": conversation_id, "scope": "all", "deleted": true, "event_id": event.event_id,
        "purge_at": purge_at(&event.created_at),
    })))
}

fn is_main_device(conn: &Connection, me: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM networks WHERE owner_device_id=?1)",
        params![me],
        |r| r.get(0),
    )
}

/// Удалять и восстанавливать чат у всех может взрослый: создатель или главное устройство семьи, не отключённые.
fn require_deleter(node: &Arc<Node>, conv: &str, me: &str) -> ChatResult<()> {
    if !is_adult(node) {
        return Err(ChatError::child_forbidden());
    }
    let conn = node.db.lock().expect("db lock");
    let status: Option<String> = conn
        .query_row(
            "SELECT status FROM devices WHERE device_id=?1",
            params![me],
            |r| r.get(0),
        )
        .optional()?;
    if status.as_deref() == Some("revoked")
        || crate::family_keys::is_revoked(&conn, me)
        || !(may_moderate(&conn, conv, me)? || is_main_device(&conn, me)?)
    {
        return Err(ChatError::not_owner());
    }
    Ok(())
}

fn purge_at(deleted_at: &str) -> Option<String> {
    chrono::DateTime::parse_from_rfc3339(deleted_at)
        .ok()
        .map(|t| {
            (t + chrono::Duration::days(TRASH_DAYS))
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
        })
}

/// Корзина: удалённые чаты, которые это устройство может восстановить.
pub async fn chat_trash_list(State(node): State<Arc<Node>>) -> ChatResult<Json<Value>> {
    if !is_adult(&node) {
        return Ok(Json(json!({ "chats": [] })));
    }
    let me = node.identity().device_id;
    let conn = node.db.lock().expect("db lock");
    // Свои чаты, а на главном устройстве — все.
    let mut stmt = conn.prepare(
        "SELECT c.conversation_id, c.title, MIN(t.at) FROM chat_trashed t
           JOIN conversations c ON c.conversation_id=t.conversation_id
          WHERE c.created_by=?1 OR IFNULL(c.created_by, '')=''
             OR EXISTS (SELECT 1 FROM networks WHERE owner_device_id=?1)
          GROUP BY c.conversation_id ORDER BY MIN(t.at) DESC",
    )?;
    let rows = stmt.query_map(params![me], |r| {
        let at: String = r.get(2)?;
        Ok(json!({
            "conversation_id": r.get::<_, String>(0)?, "title": r.get::<_, String>(1)?,
            "deleted_at": at, "purge_at": purge_at(&at),
        }))
    })?;
    let chats = rows.collect::<Result<Vec<_>, _>>()?;
    Ok(Json(json!({ "chats": chats })))
}

pub async fn chat_restore(
    State(node): State<Arc<Node>>,
    Path(conversation_id): Path<String>,
) -> ChatResult<Json<Value>> {
    // Просроченное стирается до проверки: восстановить после срока нельзя.
    let _ = purge_trash(&node, chrono::Utc::now());
    let me = node.identity().device_id;
    // Восстановление отменяет все действующие удаления этого чата.
    let cancels: serde_json::Map<String, Value> = {
        let conn = node.db.lock().expect("db lock");
        let mut stmt =
            conn.prepare("SELECT device_id, seq FROM chat_trashed WHERE conversation_id=?1")?;
        let rows = stmt.query_map(params![conversation_id], |r| {
            Ok((r.get::<_, String>(0)?, Value::from(r.get::<_, i64>(1)?)))
        })?;
        rows.collect::<Result<_, _>>()?
    };
    if cancels.is_empty() {
        return Err(ChatError::chat_not_found());
    }
    require_deleter(&node, &conversation_id, &me)?;
    let event = create_local_event(
        &node,
        "conversation",
        "restore",
        &conversation_id,
        json!({ "conversation_id": conversation_id, "cancels": cancels }),
    )?;
    Ok(Json(
        json!({ "conversation_id": conversation_id, "restored": true, "event_id": event.event_id }),
    ))
}

#[derive(Deserialize)]
pub struct PinRequest {
    #[serde(default)]
    message_id: Option<String>,
}

pub async fn chat_pin(
    State(node): State<Arc<Node>>,
    Path(conversation_id): Path<String>,
    Json(body): Json<PinRequest>,
) -> ChatResult<Json<Value>> {
    // Закрепление видят все устройства семьи, поэтому закрепить и открепить может только взрослый профиль.
    if !is_adult(&node) {
        return Err(ChatError::child_forbidden());
    }
    let message_id = body.message_id.filter(|m| !m.is_empty());
    {
        let conn = node.db.lock().expect("db lock");
        match chat_row(&conn, &conversation_id)? {
            None => return Err(ChatError::chat_not_found()),
            Some(c) if c.deleted => return Err(ChatError::chat_deleted()),
            Some(_) => {}
        }
        if let Some(mid) = &message_id {
            let row = message_row(&conn, mid)?.ok_or_else(ChatError::message_not_found)?;
            if row.conversation_id != conversation_id {
                return Err(ChatError::wrong_chat());
            }
            if row.deleted_at.is_some() {
                return Err(ChatError::message_deleted());
            }
        }
    }
    let pinned_at = now();
    let event = create_local_event(
        &node,
        "conversation",
        "pin",
        &conversation_id,
        json!({ "conversation_id": conversation_id, "message_id": message_id, "pinned_at": pinned_at }),
    )?;
    Ok(Json(json!({
        "conversation_id": conversation_id, "pinned_message_id": message_id, "pinned_at": pinned_at, "event_id": event.event_id,
    })))
}

#[derive(Deserialize)]
pub struct MuteRequest {
    muted: bool,
    /// До какого времени заглушить (RFC 3339, в будущем). Без него заглушка действует, пока её не снимут.
    #[serde(default)]
    until: Option<String>,
}

/// Заглушить или вернуть звук чата. Настройка только этого устройства: события в журнале нет, в семью не уходит.
/// Доступна любому профилю (в том числе детскому), потому что касается только этого устройства.
pub async fn chat_mute(
    State(node): State<Arc<Node>>,
    Path(conversation_id): Path<String>,
    Json(body): Json<MuteRequest>,
) -> ChatResult<Json<Value>> {
    let until = match body
        .until
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
    {
        Some(raw) if body.muted => {
            let t = chrono::DateTime::parse_from_rfc3339(raw)
                .map_err(|_| ChatError::bad_until())?
                .with_timezone(&chrono::Utc);
            if t <= chrono::Utc::now() {
                return Err(ChatError::bad_until());
            }
            Some(t.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        }
        _ => None,
    };
    let conn = node.db.lock().expect("db lock");
    match chat_row(&conn, &conversation_id)? {
        None => return Err(ChatError::chat_not_found()),
        Some(c) if c.deleted => return Err(ChatError::chat_deleted()),
        Some(_) => {}
    }
    if body.muted {
        conn.execute(
            "INSERT INTO chat_prefs(conversation_id, muted, muted_until) VALUES(?1, 1, ?2)
             ON CONFLICT(conversation_id) DO UPDATE SET muted=1, muted_until=excluded.muted_until",
            params![conversation_id, until],
        )?;
    } else {
        conn.execute(
            "DELETE FROM chat_prefs WHERE conversation_id=?1",
            params![conversation_id],
        )?;
    }
    Ok(Json(
        json!({ "conversation_id": conversation_id, "muted": body.muted, "muted_until": until }),
    ))
}

#[derive(Deserialize)]
pub struct StarRequest {
    starred: bool,
}

pub async fn message_star(
    State(node): State<Arc<Node>>,
    Path(message_id): Path<String>,
    Json(body): Json<StarRequest>,
) -> ChatResult<Json<Value>> {
    let me = node.identity().device_id;
    let row = load_message(&node, &message_id)?;
    if body.starred && row.deleted_at.is_some() {
        return Err(ChatError::message_deleted());
    }
    let event = create_local_event(
        &node,
        "message_star",
        "set",
        &format!("{me}:{message_id}"),
        json!({ "message_id": message_id, "starred": body.starred, "at": now() }),
    )?;
    Ok(Json(
        json!({ "message_id": message_id, "starred": body.starred, "event_id": event.event_id }),
    ))
}

/// Избранные сообщения этого устройства (видны только ему).
pub async fn starred_list(State(node): State<Arc<Node>>) -> ChatResult<Json<Value>> {
    let me = node.identity().device_id;
    let conn = node.db.lock().expect("db lock");
    let mut stmt = conn.prepare(
        "SELECT m.message_id, m.conversation_id, c.title, m.sender_device_id, m.sender_name, m.body, m.created_at,
                m.edited_at, m.attachment_hash, m.attachment_kind, s.created_at
         FROM message_stars s
         JOIN messages m ON m.message_id=s.message_id
         JOIN conversations c ON c.conversation_id=m.conversation_id
         WHERE s.device_id=?1 AND m.deleted_at IS NULL AND c.deleted_at IS NULL
           AND m.message_id NOT IN (SELECT message_id FROM chat_hidden_local)
         ORDER BY s.created_at DESC",
    )?;
    let rows = stmt.query_map(params![me], |r| {
        Ok(json!({
            "message_id": r.get::<_, String>(0)?,
            "conversation_id": r.get::<_, String>(1)?,
            "conversation_title": r.get::<_, String>(2)?,
            "sender_device_id": r.get::<_, String>(3)?,
            "sender_name": r.get::<_, String>(4)?,
            "body": r.get::<_, String>(5)?,
            "created_at": r.get::<_, String>(6)?,
            "edited_at": r.get::<_, Option<String>>(7)?,
            "attachment_hash": r.get::<_, Option<String>>(8)?,
            "attachment_kind": r.get::<_, Option<String>>(9)?,
            "starred_at": r.get::<_, String>(10)?,
        }))
    })?;
    Ok(Json(
        json!({ "messages": rows.collect::<Result<Vec<_>, _>>()? }),
    ))
}

#[derive(Deserialize)]
pub struct ReactionSetRequest {
    #[serde(default)]
    emoji: Option<String>,
}

fn reaction_event(
    node: &Arc<Node>,
    message_id: &str,
    op: &str,
    emoji: Option<String>,
) -> ChatResult<Value> {
    let emoji = emoji
        .map(|e| e.trim().to_string())
        .filter(|e| !e.is_empty());
    if let Some(e) = &emoji {
        if e.len() > MAX_EMOJI_BYTES {
            return Err(ChatError::bad_emoji());
        }
    }
    let row = load_message(node, message_id)?;
    if row.deleted_at.is_some() {
        return Err(ChatError::message_deleted());
    }
    let event = create_local_event(
        node,
        "reaction",
        op,
        message_id,
        json!({ "message_id": message_id, "emoji": emoji }),
    )?;
    Ok(json!({ "message_id": message_id, "emoji": emoji, "event_id": event.event_id }))
}

/// `PUT /api/messages/{id}/reaction {emoji|null}`: поставить, заменить или снять свою реакцию.
pub async fn message_reaction_set(
    State(node): State<Arc<Node>>,
    Path(message_id): Path<String>,
    Json(body): Json<ReactionSetRequest>,
) -> ChatResult<Json<Value>> {
    Ok(Json(reaction_event(&node, &message_id, "set", body.emoji)?))
}

#[derive(Deserialize)]
pub struct ReactionAddRequest {
    emoji: String,
}

/// Старый маршрут `POST /api/messages/{id}/reactions {emoji}` (совместимость).
pub async fn message_reaction_add(
    State(node): State<Arc<Node>>,
    Path(message_id): Path<String>,
    Json(body): Json<ReactionAddRequest>,
) -> ChatResult<Json<Value>> {
    if body.emoji.trim().is_empty() {
        return Err(ChatError::bad_emoji());
    }
    Ok(Json(reaction_event(
        &node,
        &message_id,
        "add",
        Some(body.emoji),
    )?))
}
