use crate::crypto;
use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::extract::{Path, Query, State};
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

fn now() -> String {
    crypto::now_rfc3339()
}

fn conn(node: &Node) -> std::sync::MutexGuard<'_, rusqlite::Connection> {
    node.db.lock().expect("db lock")
}

// ---------- proxy & bundle ----------

#[derive(Deserialize)]
pub struct ProxyRequest {
    url: Option<String>,
}

pub async fn proxy_get(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let url = node.get_setting("proxy_url")?;
    Ok(Json(json!({ "proxy_url": url })))
}

pub async fn proxy_set(
    State(node): State<Arc<Node>>,
    Json(body): Json<ProxyRequest>,
) -> AppResult<Json<Value>> {
    let url = body.url.unwrap_or_default().trim().to_string();
    if !url.is_empty() {
        let valid = ["socks5://", "socks5h://", "http://", "https://"]
            .iter()
            .any(|p| url.starts_with(p));
        if !valid || url.len() > 300 {
            return Err(AppError::bad_request(
                "proxy url must start with socks5://, socks5h://, http:// or https://",
            ));
        }
    }
    node.set_setting("proxy_url", &url)?;
    Ok(Json(json!({ "proxy_url": url })))
}

pub async fn bundle_export(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = conn(&node);
    // Вычищенные события (удалено у всех) идут с заглушкой вместо тела и `payload_hash`.
    let mut stmt = conn.prepare(&format!(
        "SELECT {} FROM events ORDER BY seq",
        crate::events::EVENT_COLUMNS
    ))?;
    let rows: Vec<Value> = stmt
        .query_map([], |row| {
            crate::events::event_from_row(row).map(|e| crate::events::json_event(&e))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(
        json!({ "format": "dpp-bundle-v1", "exported_at": now(), "events": rows }),
    ))
}

#[derive(Deserialize)]
pub struct BundleImport {
    events: Vec<crate::events::Event>,
}

pub async fn bundle_import(
    State(node): State<Arc<Node>>,
    Json(body): Json<BundleImport>,
) -> AppResult<Json<Value>> {
    let mut accepted = 0u64;
    let mut duplicates = 0u64;
    let mut errors = Vec::new();
    let local_device_id = node.identity().device_id;
    for event in &body.events {
        // Вычищенное событие без подписи проверить нечем: из файла оно не принимается, иначе любой мог бы занять
        // номер (seq) чужого устройства. Синхронизация с устройствами семьи идёт другим путём.
        if event.redacted && (event.payload_hash.is_none() || event.sig2.is_none()) {
            errors.push(format!("{}: unsigned redacted event", event.event_id));
            continue;
        }
        let mut conn = conn(&node);
        let tx = conn.transaction()?;
        let key: Option<String> = tx
            .query_row(
                "SELECT value FROM settings WHERE key='network_key'",
                [],
                |r| r.get(0),
            )
            .optional()
            .unwrap_or(None);
        match crate::events::apply_remote_event_tx(&tx, event, &local_device_id, key.as_deref()) {
            Ok(outcome) => {
                tx.commit()?;
                match outcome {
                    crate::events::ApplyOutcome::Applied => accepted += 1,
                    crate::events::ApplyOutcome::Duplicate => duplicates += 1,
                }
            }
            Err(e) => {
                let _ = tx.rollback();
                errors.push(format!("{}: {}", event.event_id, e.message));
            }
        }
    }
    crate::chat::flush_redactions(&node);
    Ok(Json(
        json!({ "accepted": accepted, "duplicates": duplicates, "errors": errors }),
    ))
}

// ---------- chat search ----------

#[derive(Deserialize)]
pub struct SearchQuery {
    q: String,
    #[serde(default)]
    conversation_id: Option<String>,
}

pub async fn chat_search(
    State(node): State<Arc<Node>>,
    Query(q): Query<SearchQuery>,
) -> AppResult<Json<Value>> {
    let needle = q.q.trim();
    if needle.is_empty() {
        return Ok(Json(json!({ "messages": [] })));
    }
    let pattern = format!("%{}%", needle.replace('%', "\\%").replace('_', "\\_"));
    let me = node.identity().device_id;
    let conn = conn(&node);
    let rows: Vec<Value> = {
        let mut stmt = conn.prepare(
            "SELECT message_id, conversation_id, sender_device_id, sender_name, body, created_at, reply_to \
             FROM messages WHERE body LIKE ?1 ESCAPE '\\' AND (?2 IS NULL OR conversation_id = ?2) \
             AND deleted_at IS NULL AND message_id NOT IN (SELECT message_id FROM chat_hidden_local) \
             AND conversation_id NOT IN (SELECT conversation_id FROM conversations \
                 WHERE members <> '[]' AND created_by IS NOT ?3 AND instr(members, ?3) = 0) \
             ORDER BY created_at DESC LIMIT 100",
        )?;
        let mapped = stmt.query_map(params![pattern, q.conversation_id, me], |r| {
            Ok(json!({
                "message_id": r.get::<_, String>(0)?,
                "conversation_id": r.get::<_, String>(1)?,
                "sender_device_id": r.get::<_, String>(2)?,
                "sender_name": r.get::<_, String>(3)?,
                "body": r.get::<_, String>(4)?,
                "created_at": r.get::<_, String>(5)?,
                "reply_to": r.get::<_, Option<String>>(6)?,
            }))
        })?;
        mapped.collect::<Result<Vec<_>, _>>()?
    };
    Ok(Json(json!({ "messages": rows })))
}

// ---------- media positions & playlists ----------

#[derive(Deserialize)]
pub struct PositionRequest {
    position: f64,
}

pub async fn media_position_get(
    State(node): State<Arc<Node>>,
    Path(media_id): Path<String>,
) -> AppResult<Json<Value>> {
    let conn = conn(&node);
    let pos: Option<f64> = conn
        .query_row(
            "SELECT position FROM media_positions WHERE media_id=?1",
            params![media_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(Json(
        json!({ "media_id": media_id, "position": pos.unwrap_or(0.0) }),
    ))
}

pub async fn media_position_set(
    State(node): State<Arc<Node>>,
    Path(media_id): Path<String>,
    Json(body): Json<PositionRequest>,
) -> AppResult<Json<Value>> {
    if !body.position.is_finite() || body.position < 0.0 {
        return Err(AppError::bad_request(
            "position must be a non-negative number",
        ));
    }
    let conn = conn(&node);
    conn.execute(
        "INSERT INTO media_positions(media_id, position, updated_at) VALUES(?1, ?2, ?3) \
         ON CONFLICT(media_id) DO UPDATE SET position=excluded.position, updated_at=excluded.updated_at",
        params![media_id, body.position, now()],
    )?;
    Ok(Json(
        json!({ "media_id": media_id, "position": body.position }),
    ))
}

pub async fn playlists_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = conn(&node);
    let rows: Vec<Value> = {
        let mut stmt = conn.prepare(
            "SELECT p.playlist_id, p.name, p.created_at, (SELECT COUNT(*) FROM playlist_items i WHERE i.playlist_id = p.playlist_id) \
             FROM playlists p ORDER BY p.created_at DESC",
        )?;
        let mapped = stmt.query_map([], |r| {
            Ok(json!({
                "playlist_id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "created_at": r.get::<_, String>(2)?,
                "count": r.get::<_, i64>(3)?,
            }))
        })?;
        mapped.collect::<Result<Vec<_>, _>>()?
    };
    Ok(Json(json!({ "playlists": rows })))
}

#[derive(Deserialize)]
pub struct PlaylistCreate {
    name: String,
}

pub async fn playlist_create(
    State(node): State<Arc<Node>>,
    Json(body): Json<PlaylistCreate>,
) -> AppResult<Json<Value>> {
    let name = body.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(AppError::bad_request(
            "playlist name is required and must be short",
        ));
    }
    let id = format!("pl_{}", crypto::random_token());
    let conn = conn(&node);
    conn.execute(
        "INSERT INTO playlists(playlist_id, name, created_at) VALUES(?1, ?2, ?3)",
        params![id, name, now()],
    )?;
    Ok(Json(json!({ "playlist_id": id, "name": name })))
}

pub async fn playlist_get(
    State(node): State<Arc<Node>>,
    Path(playlist_id): Path<String>,
) -> AppResult<Json<Value>> {
    let conn = conn(&node);
    let name: Option<String> = conn
        .query_row(
            "SELECT name FROM playlists WHERE playlist_id=?1",
            params![playlist_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(name) = name else {
        return Err(AppError::not_found("playlist not found"));
    };
    let rows: Vec<Value> = {
        let mut stmt = conn.prepare(
            "SELECT i.media_id, i.position, COALESCE(m.title, ''), COALESCE(m.url, '') \
             FROM playlist_items i LEFT JOIN media_sources m ON m.source_id = i.media_id \
             WHERE i.playlist_id=?1 ORDER BY i.position",
        )?;
        let mapped = stmt.query_map(params![playlist_id], |r| {
            Ok(json!({
                "media_id": r.get::<_, String>(0)?,
                "position": r.get::<_, i64>(1)?,
                "title": r.get::<_, String>(2)?,
                "url": r.get::<_, String>(3)?,
            }))
        })?;
        mapped.collect::<Result<Vec<_>, _>>()?
    };
    Ok(Json(
        json!({ "playlist_id": playlist_id, "name": name, "items": rows }),
    ))
}

#[derive(Deserialize)]
pub struct PlaylistItemRequest {
    media_id: String,
}

pub async fn playlist_add_item(
    State(node): State<Arc<Node>>,
    Path(playlist_id): Path<String>,
    Json(body): Json<PlaylistItemRequest>,
) -> AppResult<Json<Value>> {
    let conn = conn(&node);
    let next: i64 = conn.query_row(
        "SELECT COALESCE(MAX(position), -1) + 1 FROM playlist_items WHERE playlist_id=?1",
        params![playlist_id],
        |r| r.get(0),
    )?;
    conn.execute(
        "INSERT OR REPLACE INTO playlist_items(playlist_id, media_id, position) VALUES(?1, ?2, ?3)",
        params![playlist_id, body.media_id, next],
    )?;
    Ok(Json(
        json!({ "playlist_id": playlist_id, "media_id": body.media_id, "position": next }),
    ))
}

pub async fn playlist_remove_item(
    State(node): State<Arc<Node>>,
    Path((playlist_id, media_id)): Path<(String, String)>,
) -> AppResult<Json<Value>> {
    let conn = conn(&node);
    conn.execute(
        "DELETE FROM playlist_items WHERE playlist_id=?1 AND media_id=?2",
        params![playlist_id, media_id],
    )?;
    Ok(Json(json!({ "removed": true })))
}

// ---------- calendar / reminders ----------

pub async fn calendar_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = conn(&node);
    let rows: Vec<Value> = {
        let mut stmt = conn.prepare(
            "SELECT event_id, title, starts_at, remind_minutes, notes, done, created_at FROM calendar_events ORDER BY starts_at",
        )?;
        let mapped = stmt.query_map([], |r| {
            Ok(json!({
                "event_id": r.get::<_, String>(0)?,
                "title": r.get::<_, String>(1)?,
                "starts_at": r.get::<_, String>(2)?,
                "remind_minutes": r.get::<_, i64>(3)?,
                "notes": r.get::<_, String>(4)?,
                "done": r.get::<_, i64>(5)? != 0,
                "created_at": r.get::<_, String>(6)?,
            }))
        })?;
        mapped.collect::<Result<Vec<_>, _>>()?
    };
    Ok(Json(json!({ "events": rows })))
}

#[derive(Deserialize)]
pub struct CalendarCreate {
    title: String,
    starts_at: String,
    #[serde(default)]
    remind_minutes: Option<i64>,
    #[serde(default)]
    notes: Option<String>,
}

pub async fn calendar_create(
    State(node): State<Arc<Node>>,
    Json(body): Json<CalendarCreate>,
) -> AppResult<Json<Value>> {
    let title = body.title.trim().to_string();
    let starts_at = body.starts_at.trim().to_string();
    if title.is_empty() || starts_at.is_empty() {
        return Err(AppError::bad_request("title and starts_at are required"));
    }
    let id = format!("cal_{}", crypto::random_token());
    let conn = conn(&node);
    conn.execute(
        "INSERT INTO calendar_events(event_id, title, starts_at, remind_minutes, notes, done, created_at) VALUES(?1, ?2, ?3, ?4, ?5, 0, ?6)",
        params![id, title, starts_at, body.remind_minutes.unwrap_or(15), body.notes.unwrap_or_default(), now()],
    )?;
    Ok(Json(json!({ "event_id": id })))
}

#[derive(Deserialize)]
pub struct CalendarPatch {
    #[serde(default)]
    done: Option<bool>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    starts_at: Option<String>,
}

pub async fn calendar_update(
    State(node): State<Arc<Node>>,
    Path(event_id): Path<String>,
    Json(body): Json<CalendarPatch>,
) -> AppResult<Json<Value>> {
    let conn = conn(&node);
    let exists: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM calendar_events WHERE event_id=?1",
            params![event_id],
            |r| r.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Err(AppError::not_found("event not found"));
    }
    if let Some(done) = body.done {
        conn.execute(
            "UPDATE calendar_events SET done=?1 WHERE event_id=?2",
            params![done as i64, event_id],
        )?;
    }
    if let Some(title) = body.title {
        conn.execute(
            "UPDATE calendar_events SET title=?1 WHERE event_id=?2",
            params![title.trim(), event_id],
        )?;
    }
    if let Some(starts_at) = body.starts_at {
        conn.execute(
            "UPDATE calendar_events SET starts_at=?1 WHERE event_id=?2",
            params![starts_at.trim(), event_id],
        )?;
    }
    Ok(Json(json!({ "event_id": event_id, "updated": true })))
}

pub async fn calendar_delete(
    State(node): State<Arc<Node>>,
    Path(event_id): Path<String>,
) -> AppResult<Json<Value>> {
    let conn = conn(&node);
    conn.execute(
        "DELETE FROM calendar_events WHERE event_id=?1",
        params![event_id],
    )?;
    Ok(Json(json!({ "deleted": true })))
}

// ---------- projects / documents ----------

pub async fn projects_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = conn(&node);
    let rows: Vec<Value> = {
        let mut stmt = conn.prepare(
            "SELECT p.project_id, p.name, p.description, p.created_at, \
                    (SELECT COUNT(*) FROM project_docs d WHERE d.project_id = p.project_id) \
             FROM projects p ORDER BY p.created_at DESC",
        )?;
        let mapped = stmt.query_map([], |r| {
            Ok(json!({
                "project_id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "description": r.get::<_, String>(2)?,
                "created_at": r.get::<_, String>(3)?,
                "docs": r.get::<_, i64>(4)?,
            }))
        })?;
        mapped.collect::<Result<Vec<_>, _>>()?
    };
    Ok(Json(json!({ "projects": rows })))
}

#[derive(Deserialize)]
pub struct ProjectCreate {
    name: String,
    #[serde(default)]
    description: Option<String>,
}

pub async fn project_create(
    State(node): State<Arc<Node>>,
    Json(body): Json<ProjectCreate>,
) -> AppResult<Json<Value>> {
    let name = body.name.trim().to_string();
    if name.is_empty() {
        return Err(AppError::bad_request("project name is required"));
    }
    let id = format!("prj_{}", crypto::random_token());
    let conn = conn(&node);
    conn.execute(
        "INSERT INTO projects(project_id, name, description, created_at) VALUES(?1, ?2, ?3, ?4)",
        params![id, name, body.description.unwrap_or_default(), now()],
    )?;
    Ok(Json(json!({ "project_id": id })))
}

pub async fn project_docs_list(
    State(node): State<Arc<Node>>,
    Path(project_id): Path<String>,
) -> AppResult<Json<Value>> {
    let conn = conn(&node);
    let rows: Vec<Value> = {
        let mut stmt = conn.prepare(
            "SELECT doc_id, title, body, updated_at FROM project_docs WHERE project_id=?1 ORDER BY updated_at DESC",
        )?;
        let mapped = stmt.query_map(params![project_id], |r| {
            Ok(json!({
                "doc_id": r.get::<_, String>(0)?,
                "title": r.get::<_, String>(1)?,
                "body": r.get::<_, String>(2)?,
                "updated_at": r.get::<_, String>(3)?,
            }))
        })?;
        mapped.collect::<Result<Vec<_>, _>>()?
    };
    Ok(Json(json!({ "project_id": project_id, "docs": rows })))
}

#[derive(Deserialize)]
pub struct DocCreate {
    title: String,
    #[serde(default)]
    body: Option<String>,
}

pub async fn project_doc_create(
    State(node): State<Arc<Node>>,
    Path(project_id): Path<String>,
    Json(body): Json<DocCreate>,
) -> AppResult<Json<Value>> {
    let title = body.title.trim().to_string();
    if title.is_empty() {
        return Err(AppError::bad_request("document title is required"));
    }
    let conn = conn(&node);
    let exists: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM projects WHERE project_id=?1",
            params![project_id],
            |r| r.get(0),
        )
        .optional()?;
    if exists.is_none() {
        return Err(AppError::not_found("project not found"));
    }
    let id = format!("doc_{}", crypto::random_token());
    conn.execute(
        "INSERT INTO project_docs(doc_id, project_id, title, body, updated_at) VALUES(?1, ?2, ?3, ?4, ?5)",
        params![id, project_id, title, body.body.unwrap_or_default(), now()],
    )?;
    Ok(Json(json!({ "doc_id": id })))
}

// ---------- backup schedule ----------

#[derive(Deserialize)]
pub struct ScheduleRequest {
    interval_hours: Option<i64>,
}

pub async fn backup_schedule_get(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let value = node.get_setting("backup_interval_hours")?;
    let hours: i64 = value.and_then(|v| v.parse().ok()).unwrap_or(0);
    Ok(Json(json!({ "interval_hours": hours })))
}

pub async fn backup_schedule_set(
    State(node): State<Arc<Node>>,
    Json(body): Json<ScheduleRequest>,
) -> AppResult<Json<Value>> {
    let hours = body.interval_hours.unwrap_or(0);
    if !(0..=24 * 30).contains(&hours) {
        return Err(AppError::bad_request(
            "interval_hours must be between 0 and 720",
        ));
    }
    node.set_setting("backup_interval_hours", &hours.to_string())?;
    Ok(Json(json!({ "interval_hours": hours })))
}

/// Создаёт резервную копию, если с прошлой прошло достаточно времени.
pub fn maybe_scheduled_backup(node: &Arc<Node>) -> AppResult<bool> {
    let hours: i64 = node
        .get_setting("backup_interval_hours")?
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if hours <= 0 {
        return Ok(false);
    }
    let last: Option<String> = node.get_setting("backup_last_at")?;
    let now_ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let last_ts: i64 = last.and_then(|v| v.parse().ok()).unwrap_or(0);
    if now_ts - last_ts < hours * 3600 {
        return Ok(false);
    }
    crate::backup::create_verified_backup(node, "scheduled", None)?;
    node.set_setting("backup_last_at", &now_ts.to_string())?;
    Ok(true)
}
