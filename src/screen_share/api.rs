//! Маршруты демонстрации экрана: локальные (своё окно) и peer-маршруты обеих сторон.

use super::sharer::{self, FrameRequest};
use super::viewer;
use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

pub fn local_routes() -> Router<Arc<Node>> {
    Router::new()
        .route("/api/screen-share/status", get(status))
        .route("/api/screen-share/start", post(start))
        .route("/api/screen-share/stop", post(stop))
        .route("/api/screen-share/watch", post(watch))
        .route("/api/screen-share/dismiss", post(dismiss))
        .route("/api/screen-share/view/{id}/frame", post(frame))
        .route("/api/screen-share/view/{id}/close", post(close))
}

pub fn peer_routes() -> Router<Arc<Node>> {
    Router::new()
        // Зритель → показывающий.
        .route("/api/peer/screen-share/hello", post(sharer::hello))
        .route("/api/peer/screen-share/decline", post(sharer::decline))
        .route("/api/peer/screen-share/s/{id}/frame", post(sharer::frame))
        .route("/api/peer/screen-share/s/{id}/bye", post(sharer::bye))
        // Показывающий → зритель.
        .route("/api/peer/screen-share/invite", post(viewer::invite))
        .route("/api/peer/screen-share/cancel", post(viewer::cancel))
}

/// Что сейчас происходит: свой показ, приглашения посмотреть, можно ли показывать с этого компьютера.
async fn status(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let supported = node.remote.can_host() && !crate::child_mode::is_child(&node);
    let monitors = if supported {
        node.remote.backend().monitors()
    } else {
        Vec::new()
    };
    Ok(Json(json!({
        "supported": supported,
        "monitors": monitors,
        "sharing": sharer::current(&node),
        "ended": sharer::last(&node),
        "invites": viewer::invites(&node),
    })))
}

#[derive(Deserialize)]
struct Start {
    device_id: String,
    #[serde(default)]
    monitor: usize,
}

async fn start(State(node): State<Arc<Node>>, Json(body): Json<Start>) -> AppResult<Json<Value>> {
    Ok(Json(
        sharer::start(&node, &body.device_id, body.monitor).await?,
    ))
}

/// «Остановить показ»: можно всем и всегда.
async fn stop(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(json!({ "ended": sharer::end(&node, None, "local") }))
}

#[derive(Deserialize)]
struct Invite {
    id: String,
}

async fn watch(State(node): State<Arc<Node>>, Json(body): Json<Invite>) -> AppResult<Json<Value>> {
    Ok(Json(viewer::watch(&node, &body.id).await?))
}

async fn dismiss(
    State(node): State<Arc<Node>>,
    Json(body): Json<Invite>,
) -> AppResult<Json<Value>> {
    viewer::dismiss(&node, &body.id).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn frame(
    State(node): State<Arc<Node>>,
    Path(view): Path<String>,
    Json(body): Json<FrameRequest>,
) -> Result<Response, AppError> {
    let packet = viewer::frame(&node, &view, body).await?;
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, "application/octet-stream"),
            (axum::http::header::CACHE_CONTROL, "no-store"),
        ],
        Bytes::from(packet),
    )
        .into_response())
}

async fn close(State(node): State<Arc<Node>>, Path(view): Path<String>) -> Json<Value> {
    viewer::close(&node, &view).await;
    Json(json!({ "ok": true }))
}
