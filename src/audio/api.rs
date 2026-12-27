//! Локальное API проигрывателя. Только локальный интерфейс (вход как у остальных `/api/`), соседним узлам не видно.

use super::{decode, devices, player, Request};
use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::extract::{Query, State};
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

pub async fn info() -> AppResult<Json<Value>> {
    let supported = cfg!(windows);
    let list = tokio::task::spawn_blocking(devices)
        .await
        .map_err(|e| AppError::internal(format!("audio task: {e}")))?
        .unwrap_or_default();
    Ok(Json(json!({
        "supported": supported,
        "devices": list,
        "ffmpeg": decode::find_tool("ffmpeg").is_some() && decode::find_tool("ffprobe").is_some(),
    })))
}

#[derive(Deserialize)]
pub struct StatusQuery {
    #[serde(default)]
    wait: bool,
}

/// С `wait=1` отвечает через полсекунды: страница опрашивает без своих таймеров (свёрнутые окна их тормозят).
pub async fn status(Query(q): Query<StatusQuery>) -> Json<Value> {
    if q.wait {
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    }
    Json(json!(player().status()))
}

#[derive(Deserialize)]
pub struct Play {
    media_id: String,
    #[serde(default)]
    device_id: String,
    #[serde(default)]
    exclusive: bool,
    #[serde(default)]
    position: f64,
    volume: Option<u32>,
}

pub async fn play(State(node): State<Arc<Node>>, Json(body): Json<Play>) -> AppResult<Json<Value>> {
    let path: Option<String> = node
        .db
        .lock()
        .map_err(|_| AppError::internal("db lock"))?
        .query_row(
            "SELECT path FROM local_media WHERE id=?1",
            params![body.media_id],
            |r| r.get(0),
        )
        .optional()?;
    let path = path.ok_or_else(|| AppError::not_found("local media not found"))?;
    if !cfg!(windows) || crate::media_bridge::is_content_uri(&path) {
        return Err(AppError::bad_request("native audio is not available here"));
    }
    // Закрытые родителем папки закрыты и для этого проигрывателя.
    if !crate::child_mode::path_visible(crate::child_mode::child_policy(&node).as_ref(), &path) {
        crate::child_mode::log_block(&node, "POST /api/audio/play", &path, "blocked_path");
        return Err(crate::child_mode::forbidden(
            "this folder is closed by a parent",
        ));
    }
    if let Some(v) = body.volume {
        player().set_volume(v);
    }
    let request = Request {
        media_id: body.media_id,
        path: path.into(),
        device: body.device_id,
        exclusive: body.exclusive,
        position: if body.position.is_finite() {
            body.position.max(0.0)
        } else {
            0.0
        },
    };
    let status = tokio::task::spawn_blocking(move || player().play(request))
        .await
        .map_err(|e| AppError::internal(format!("audio task: {e}")))?;
    Ok(Json(json!(status)))
}

pub async fn stop() -> AppResult<Json<Value>> {
    tokio::task::spawn_blocking(|| player().stop())
        .await
        .map_err(|e| AppError::internal(format!("audio task: {e}")))?;
    Ok(Json(json!(player().status())))
}

#[derive(Deserialize)]
pub struct Volume {
    volume: u32,
}

pub async fn volume(Json(body): Json<Volume>) -> Json<Value> {
    player().set_volume(body.volume);
    Json(json!({ "volume": body.volume.min(100) }))
}
