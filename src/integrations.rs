use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::{json, Value};
use std::sync::Arc;

use crate::db::Node;

pub const FEATURE_FLAGS: [&str; 3] = ["ads", "analytics", "ai"];

fn flag_key(flag: &str) -> String {
    format!("integrations.{flag}")
}

fn flag_enabled(node: &Node, flag: &str) -> bool {
    node.get_setting(&flag_key(flag))
        .ok()
        .flatten()
        .map(|v| v == "on")
        .unwrap_or(false)
}

fn set_flag(node: &Node, flag: &str, enabled: bool) -> crate::error::AppResult<()> {
    node.set_setting(&flag_key(flag), if enabled { "on" } else { "off" })
}

/// Entitlement — право уровня аккаунта или семейной группы.
/// Сейчас хранится локально (например `ads_disabled`), позднее может
/// приходить подписанным токеном от внешнего сервиса прав.
#[derive(Debug, Clone)]
pub struct Entitlement {
    pub subject: String, // account id или group id
    pub kind: String,    // например `ads_disabled`
    pub source: String,  // `local` | `remote`
}

pub fn entitlements(node: &Node) -> Vec<Entitlement> {
    let conn = node.db.lock().expect("db lock");
    let mut out = Vec::new();
    if let Ok(mut stmt) = conn.prepare("SELECT subject, kind, source FROM entitlements") {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        }) {
            for row in rows.flatten() {
                out.push(Entitlement {
                    subject: row.0,
                    kind: row.1,
                    source: row.2,
                });
            }
        }
    }
    out
}

pub fn entitlements_json(node: &Node) -> Vec<Value> {
    entitlements(node)
        .into_iter()
        .map(|e| json!({"subject": e.subject, "kind": e.kind, "source": e.source}))
        .collect()
}

pub fn set_entitlement(
    node: &Node,
    subject: &str,
    kind: &str,
    source: &str,
) -> crate::error::AppResult<()> {
    let conn = node.db.lock().expect("db lock");
    conn.execute(
        "INSERT INTO entitlements (subject, kind, source) VALUES (?1, ?2, ?3)
         ON CONFLICT(subject, kind) DO UPDATE SET source=excluded.source",
        rusqlite::params![subject, kind, source],
    )?;
    Ok(())
}

/// Ad Provider Interface — точка расширения для будущего рекламного модуля.
/// Ядро знает только этот интерфейс; реализация и SDK не входят в ядро.
pub trait AdProvider: Send + Sync {
    fn name(&self) -> &str;
    /// Возвращает рекламный материал или ошибку. Не блокирует запуск
    /// и не имеет доступа к личным данным.
    fn fetch(&self, slot: &str) -> Result<Option<Value>, String>;
}

/// Нет встроенного провайдера: реклама по умолчанию выключена и
/// отсутствует в сборке. Заглушка фиксирует границу, не тянет сеть.
pub struct NoAdProvider;

impl AdProvider for NoAdProvider {
    fn name(&self) -> &str {
        "none"
    }
    fn fetch(&self, _slot: &str) -> Result<Option<Value>, String> {
        Ok(None)
    }
}

/// Privacy-safe analytics: только агрегированные счётчики, без содержимого
/// личных данных. Сейчас — локальный счётчик событий, отправка никуда не идёт.
pub fn analytics_enabled(node: &Node) -> bool {
    flag_enabled(node, "analytics")
}

pub fn integration_status(node: &Node) -> Value {
    json!({
        "flags": {
            "ads": flag_enabled(node, "ads"),
            "analytics": flag_enabled(node, "analytics"),
            "ai": flag_enabled(node, "ai"),
        },
        "ad_provider": NoAdProvider.name(),
        "entitlements": entitlements_json(node),
        "core_independent": true,
    })
}

pub async fn integrations_get(State(node): State<Arc<Node>>) -> impl IntoResponse {
    Json(integration_status(&node))
}

pub async fn entitlements_get(State(node): State<Arc<Node>>) -> impl IntoResponse {
    Json(json!({"entitlements": entitlements_json(&node)}))
}

pub async fn integrations_set(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> Result<impl IntoResponse, (StatusCode, Json<Value>)> {
    let flag = body.get("flag").and_then(Value::as_str).unwrap_or_default();
    let enabled = body
        .get("enabled")
        .and_then(Value::as_bool)
        .ok_or((StatusCode::BAD_REQUEST, Json(json!("missing enabled"))))?;
    if !FEATURE_FLAGS.contains(&flag) {
        return Err((StatusCode::BAD_REQUEST, Json(json!("unknown flag"))));
    }
    set_flag(&node, flag, enabled).map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!(e.to_string())),
        )
    })?;
    Ok(Json(integration_status(&node)))
}

pub async fn entitlements_post(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> Result<impl IntoResponse, (StatusCode, Json<Value>)> {
    let subject = body
        .get("subject")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let kind = body.get("kind").and_then(Value::as_str).unwrap_or_default();
    if subject.is_empty() || kind.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!("subject and kind required")),
        ));
    }
    set_entitlement(&node, subject, kind, "local").map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!(e.to_string())),
        )
    })?;
    Ok(Json(json!({"ok": true})))
}
