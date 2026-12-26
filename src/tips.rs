//! Рекомендации по программе в списке уведомлений: по умолчанию выключены, только по настоящему состоянию,
//! без системных всплывающих окон (в таблицу `notifications` не пишутся). Тексты — в интерфейсе по `id`.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};
use std::sync::Arc;

const ENABLED: &str = "tips_enabled";
const DISMISSED: &str = "tips_dismissed";
const BATTERY: &str = "tips_battery_optimized";

fn flag(node: &Node, key: &str) -> AppResult<bool> {
    Ok(node.get_setting(key)?.as_deref() == Some("1"))
}

fn dismissed(node: &Node) -> AppResult<Vec<String>> {
    Ok(node
        .get_setting(DISMISSED)?
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default())
}

pub fn list(node: &Arc<Node>) -> AppResult<Value> {
    let enabled = flag(node, ENABLED)?;
    let mut tips: Vec<&str> = Vec::new();
    if enabled && crate::location::current_role(node) == "adult" {
        // На телефоне вход уже защищён блокировкой экрана.
        if !cfg!(target_os = "android") && !crate::security::password_enabled(node)? {
            tips.push("no_password");
        }
        let hours: i64 = node
            .get_setting("backup_interval_hours")?
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        if hours == 0 {
            tips.push("no_backup");
        }
        if node.network_id().is_some() && crate::sync::sync_interval_secs(node) == 0 {
            tips.push("sync_off");
        }
        if crate::security::totp_enabled(node)? {
            let status = crate::security::status(node)?;
            if status["recovery_codes_left"].as_i64().unwrap_or(0) < 3 {
                tips.push("few_recovery_codes");
            }
        }
        if flag(node, BATTERY)? {
            tips.push("battery");
        }
        let gone = dismissed(node)?;
        tips.retain(|t| !gone.iter().any(|g| g == t));
    }
    Ok(json!({ "enabled": enabled, "tips": tips }))
}

pub async fn get(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    Ok(Json(list(&node)?))
}

/// `{"enabled": bool}` — переключатель, `{"dismiss": id}` — больше не показывать, `{"battery_optimized": bool}` —
/// сообщает приложение Android.
pub async fn post(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let bit = |v: bool| if v { "1" } else { "0" };
    if let Some(v) = body["enabled"].as_bool() {
        node.set_setting(ENABLED, bit(v))?;
    } else if let Some(v) = body["battery_optimized"].as_bool() {
        node.set_setting(BATTERY, bit(v))?;
    } else if let Some(id) = body["dismiss"].as_str() {
        let mut gone = dismissed(&node)?;
        if id.len() > 64 || gone.len() >= 64 {
            return Err(AppError::bad_request("unknown tip"));
        }
        if !gone.iter().any(|g| g == id) {
            gone.push(id.to_string());
        }
        node.set_setting(DISMISSED, &serde_json::to_string(&gone)?)?;
    } else {
        return Err(AppError::bad_request("nothing to change"));
    }
    Ok(Json(list(&node)?))
}
