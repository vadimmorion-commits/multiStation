//! Избранное медиатеки на сервере (раньше жило только в `localStorage` браузера, ключ `multistation_media_favorites_v1`).
//!
//! Права как у позиций воспроизведения (`media_positions`): доступ к локальному API узла, отдельной проверки роли нет,
//! ребёнок ведёт своё избранное на своём устройстве. Идентификаторы не сверяются с `local_media`: в избранном могут быть
//! внешние источники и элементы семейной библиотеки, которых сейчас нет в списке.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::extract::{Path, State};
use axum::Json;
use rusqlite::params;
use serde_json::{json, Value};
use std::sync::Arc;

/// Предел полной замены: избранное больше этого — явно не ручной выбор.
pub const MAX_FAVORITES: usize = 20_000;
const MAX_ID_LEN: usize = 512;

fn valid_id(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= MAX_ID_LEN && !id.chars().any(char::is_control)
}

fn list_ids(node: &Node) -> AppResult<Vec<String>> {
    let conn = node.db.lock().expect("db lock");
    let mut stmt =
        conn.prepare("SELECT media_id FROM media_favorites ORDER BY created_at, rowid")?;
    let ids = stmt
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ids)
}

/// GET /api/media/favorites → `{ids: [...], count}` в порядке добавления.
pub async fn list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let ids = list_ids(&node)?;
    Ok(Json(json!({ "count": ids.len(), "ids": ids })))
}

/// PUT /api/media/favorites `{ids: [...]}` — полная замена (для переноса из браузера и синхронизации списка).
/// Повторы убираются; у уже отмеченных элементов сохраняется время добавления.
pub async fn replace(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let raw = body["ids"]
        .as_array()
        .ok_or_else(|| AppError::bad_request("ids must be a list"))?;
    if raw.len() > MAX_FAVORITES {
        return Err(AppError::bad_request(format!(
            "too many favorites (limit {MAX_FAVORITES})"
        )));
    }
    let mut ids: Vec<String> = Vec::with_capacity(raw.len());
    let mut seen = std::collections::HashSet::new();
    for v in raw {
        let id = v
            .as_str()
            .ok_or_else(|| AppError::bad_request("every id must be a string"))?;
        if !valid_id(id) {
            return Err(AppError::bad_request("invalid media id"));
        }
        if seen.insert(id.to_string()) {
            ids.push(id.to_string());
        }
    }
    {
        let mut conn = node.db.lock().expect("db lock");
        let tx = conn.transaction()?;
        let existing: Vec<String> = {
            let mut stmt = tx.prepare("SELECT media_id FROM media_favorites")?;
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            rows
        };
        for old in existing.iter().filter(|id| !seen.contains(id.as_str())) {
            tx.execute(
                "DELETE FROM media_favorites WHERE media_id=?1",
                params![old],
            )?;
        }
        let now = crate::crypto::now_rfc3339();
        for id in &ids {
            tx.execute(
                "INSERT OR IGNORE INTO media_favorites(media_id, created_at) VALUES(?1, ?2)",
                params![id, now],
            )?;
        }
        tx.commit()?;
    }
    let ids = list_ids(&node)?;
    Ok(Json(json!({ "count": ids.len(), "ids": ids })))
}

/// POST /api/media/favorites/{id} — отметить (повторный вызов ничего не меняет).
pub async fn add(State(node): State<Arc<Node>>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    if !valid_id(&id) {
        return Err(AppError::bad_request("invalid media id"));
    }
    {
        let conn = node.db.lock().expect("db lock");
        let count: i64 =
            conn.query_row("SELECT COUNT(*) FROM media_favorites", [], |r| r.get(0))?;
        if count as usize >= MAX_FAVORITES {
            let exists: i64 = conn.query_row(
                "SELECT COUNT(*) FROM media_favorites WHERE media_id=?1",
                params![id],
                |r| r.get(0),
            )?;
            if exists == 0 {
                return Err(AppError::bad_request(format!(
                    "too many favorites (limit {MAX_FAVORITES})"
                )));
            }
        }
        conn.execute(
            "INSERT OR IGNORE INTO media_favorites(media_id, created_at) VALUES(?1, ?2)",
            params![id, crate::crypto::now_rfc3339()],
        )?;
    }
    Ok(Json(json!({ "id": id, "favorite": true })))
}

/// DELETE /api/media/favorites/{id} — снять отметку (если отметки не было, тоже успех).
pub async fn remove(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    let conn = node.db.lock().expect("db lock");
    conn.execute("DELETE FROM media_favorites WHERE media_id=?1", params![id])?;
    Ok(Json(json!({ "id": id, "favorite": false })))
}
