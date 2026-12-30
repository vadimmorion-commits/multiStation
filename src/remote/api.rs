//! Маршруты удалённого управления: локальные (своё окно, за проверкой входа и слоем детского профиля) и
//! peer-маршруты управляемого компьютера.

use super::host::{self, Change, FrameRequest, InputRequest};
use super::{client, internet, store};
use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

pub fn local_routes() -> Router<Arc<Node>> {
    Router::new()
        .route("/api/remote/status", get(status))
        .route("/api/remote/settings", put(settings))
        .route("/api/remote/internet", put(internet_settings))
        .route("/api/remote/disconnect", post(disconnect))
        .route("/api/remote/connect", post(connect))
        .route("/api/remote/view/{id}/frame", post(frame))
        .route("/api/remote/view/{id}/input", post(input))
        .route("/api/remote/view/{id}/close", post(close))
        .route("/api/remote/view/{id}/path", get(path))
        .route("/api/remote/saved/{device_id}", delete(forget))
}

pub fn peer_routes() -> Router<Arc<Node>> {
    Router::new()
        .route("/api/peer/remote/hello", post(host::hello))
        .route("/api/peer/remote/open", post(host::open))
        .route("/api/peer/remote/s/{sid}/frame", post(host::frame))
        .route("/api/peer/remote/s/{sid}/input", post(host::input))
        .route("/api/peer/remote/s/{sid}/bye", post(host::bye))
}

/// Настройка, идущий сеанс, журнал и устройства с сохранённым паролем. Паролей и хеша в ответе нет.
async fn status(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let config = store::host(&node)?;
    Ok(Json(json!({
        "supported": node.remote.can_host(),
        "control": node.remote.can_control(),
        "remember": node.remote.can_remember(),
        "enabled": config.enabled,
        "has_password": config.password_hash.is_some(),
        "session": host::current(&node),
        "phone": node.remote.backend().phone().then(|| json!({ "missing": node.remote.backend().missing() })),
        "journal": store::journal(&node, 30)?,
        "saved": store::saved_devices(&node)?,
        "internet": internet::status(&node)?,
    })))
}

#[derive(Deserialize)]
struct Settings {
    enabled: bool,
    #[serde(default)]
    access_password: Option<String>,
    /// Подтверждение опасного действия: пароль программы и второй фактор.
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    totp_code: Option<String>,
    #[serde(default)]
    recovery_code: Option<String>,
}

async fn settings(
    State(node): State<Arc<Node>>,
    Json(body): Json<Settings>,
) -> AppResult<Json<Value>> {
    let owner = Arc::clone(&node);
    // Хеширование пароля — не в цикле запросов.
    tokio::task::spawn_blocking(move || {
        host::configure(
            &owner,
            Change {
                enabled: body.enabled,
                password: body.access_password.as_deref().filter(|p| !p.is_empty()),
            },
            &crate::security::Proof {
                password: body.password.as_deref(),
                totp_code: body.totp_code.as_deref(),
                recovery_code: body.recovery_code.as_deref(),
            },
        )
    })
    .await
    .map_err(|_| AppError::internal("settings failed"))??;
    // Приём из интернета зависит и от этой настройки.
    internet::apply(&node).await;
    status(State(node)).await
}

#[derive(Deserialize)]
struct InternetSettings {
    /// Управление экраном; без поля — не менять.
    #[serde(default)]
    enabled: Option<bool>,
    /// Файлы (проводник); без поля — не менять.
    #[serde(default)]
    files: Option<bool>,
    /// Свой сервер-посредник; пустая строка — общедоступные, без поля — не менять.
    #[serde(default)]
    relay: Option<String>,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    totp_code: Option<String>,
    #[serde(default)]
    recovery_code: Option<String>,
}

async fn internet_settings(
    State(node): State<Arc<Node>>,
    Json(body): Json<InternetSettings>,
) -> AppResult<Json<Value>> {
    let owner = Arc::clone(&node);
    // Проверка пароля программы — не в цикле запросов.
    tokio::task::spawn_blocking(move || {
        internet::configure(
            &owner,
            internet::Change {
                screen: body.enabled,
                files: body.files,
                relay: body.relay.as_deref(),
            },
            &crate::security::Proof {
                password: body.password.as_deref(),
                totp_code: body.totp_code.as_deref(),
                recovery_code: body.recovery_code.as_deref(),
            },
        )
    })
    .await
    .map_err(|_| AppError::internal("settings failed"))??;
    internet::apply(&node).await;
    status(State(node)).await
}

/// Каким путём идёт сеанс (для окна управления).
async fn path(State(node): State<Arc<Node>>, Path(view): Path<String>) -> AppResult<Json<Value>> {
    Ok(Json(json!({ "path": client::path(&node, &view)? })))
}

/// «Отключить» из интерфейса этого компьютера (то же, что кнопка на плашке).
async fn disconnect(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    // Конец сеанса пишет в базу и отпускает ввод: не в цикле запросов.
    let ended = tokio::task::spawn_blocking(move || host::end(&node, None, "local"))
        .await
        .map_err(|_| AppError::internal("disconnect failed"))?;
    Ok(Json(json!({ "ended": ended })))
}

#[derive(Deserialize)]
struct Connect {
    device_id: String,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    remember: bool,
    #[serde(default)]
    monitor: usize,
}

async fn connect(
    State(node): State<Arc<Node>>,
    Json(body): Json<Connect>,
) -> AppResult<Json<Value>> {
    let request = client::Connect {
        device_id: body.device_id,
        password: body.password,
        remember: body.remember,
        monitor: body.monitor,
    };
    Ok(Json(client::connect(&node, request).await?))
}

async fn frame(
    State(node): State<Arc<Node>>,
    Path(view): Path<String>,
    Json(body): Json<FrameRequest>,
) -> AppResult<Response> {
    let packet = client::frame(&node, &view, body).await?;
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, "application/octet-stream"),
            (axum::http::header::CACHE_CONTROL, "no-store"),
        ],
        Bytes::from(packet),
    )
        .into_response())
}

async fn input(
    State(node): State<Arc<Node>>,
    Path(view): Path<String>,
    Json(body): Json<InputRequest>,
) -> AppResult<Json<Value>> {
    client::input(&node, &view, body.events).await?;
    Ok(Json(json!({ "ok": true })))
}

async fn close(State(node): State<Arc<Node>>, Path(view): Path<String>) -> Json<Value> {
    client::close(&node, &view).await;
    Json(json!({ "ok": true }))
}

async fn forget(
    State(node): State<Arc<Node>>,
    Path(device_id): Path<String>,
) -> AppResult<Json<Value>> {
    store::forget_secret(&node, &device_id)?;
    Ok(Json(json!({ "ok": true })))
}
