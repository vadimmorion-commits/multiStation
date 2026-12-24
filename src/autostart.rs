//! Автозапуск узла после входа в систему (включает взрослый; по умолчанию выключен).
//!
//! В автозапуск записывается запуск без окна: `dpp ui --no-window --data-dir <папка данных>`. Узел поднимается
//! в фоне (синхронизация, контакты, обновления), окно открывается ярлыком. Состояние берётся из системы
//! (на Windows это значение `MultiStation` в `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`), а не из настройки.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use crate::platform::{self, Autostart};
use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};
use std::sync::Arc;

pub const AUTOSTART_SETTING: &str = "autostart_enabled";

fn require_adult(node: &Arc<Node>) -> AppResult<()> {
    if crate::location::current_role(node) != "adult" {
        return Err(AppError::forbidden(
            "autostart can be changed only by an adult",
        ));
    }
    Ok(())
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('"', ""))
}

/// Команда автозапуска: тот же exe, что работает сейчас, и та же папка данных (абсолютный путь: у автозапуска другая рабочая папка).
pub fn desired_command(node: &Node) -> AppResult<String> {
    let exe =
        std::env::current_exe().map_err(|e| AppError::internal(format!("current exe: {e}")))?;
    let dir = std::path::absolute(&node.data_dir).unwrap_or_else(|_| node.data_dir.clone());
    let mut cmd = format!(
        "{} ui --no-window --data-dir {}",
        quote(&exe.display().to_string()),
        quote(&dir.display().to_string())
    );
    if node.local_port != 0 {
        cmd.push_str(&format!(" --port {}", node.local_port));
    }
    if node.peer_port != 0 {
        cmd.push_str(&format!(" --peer-port {}", node.peer_port));
    }
    Ok(cmd)
}

pub fn wanted(node: &Node) -> bool {
    node.get_setting(AUTOSTART_SETTING)
        .ok()
        .flatten()
        .as_deref()
        == Some("true")
}

fn status_json(node: &Node) -> Value {
    let p = platform::current();
    json!({
        "supported": Autostart::supported(&p),
        // Реальное состояние системы, не настройка.
        "enabled": Autostart::enabled(&p),
        "autostart_enabled": wanted(node),
    })
}

/// При запуске узла: если автозапуск включён, обновляет команду (путь к exe мог измениться после обновления или переустановки).
pub fn refresh_on_start(node: &Node) {
    let p = platform::current();
    if !wanted(node) || !Autostart::supported(&p) {
        return;
    }
    if let Ok(cmd) = desired_command(node) {
        if let Err(e) = Autostart::set_enabled(&p, true, &cmd) {
            crate::applog::important(
                node,
                "warn",
                "app",
                "Не удалось обновить автозапуск",
                &e.to_string(),
            );
        }
    }
}

/// GET /api/autostart → `{ supported, enabled, autostart_enabled }`.
pub async fn get(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    Ok(Json(status_json(&node)))
}

/// POST/PUT /api/autostart `{ "enabled": bool }`.
pub async fn set(State(node): State<Arc<Node>>, Json(body): Json<Value>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let on = body["enabled"]
        .as_bool()
        .ok_or_else(|| AppError::bad_request("enabled must be true or false"))?;
    let p = platform::current();
    if !Autostart::supported(&p) {
        return Err(AppError::bad_request(
            "autostart is not supported on this system",
        ));
    }
    let cmd = if on {
        desired_command(&node)?
    } else {
        String::new()
    };
    Autostart::set_enabled(&p, on, &cmd)
        .map_err(|e| AppError::internal(format!("autostart: {e}")))?;
    node.set_setting(AUTOSTART_SETTING, if on { "true" } else { "false" })?;
    crate::applog::important(
        &node,
        "info",
        "app",
        if on {
            "Автозапуск включён"
        } else {
            "Автозапуск выключен"
        },
        "",
    );
    Ok(Json(status_json(&node)))
}
