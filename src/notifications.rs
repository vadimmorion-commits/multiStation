//! Шина уведомлений с режимами беспокойства, правилами и раскладками «Обзора».

use crate::db::Node;
use crate::error::{AppError, AppResult};
use serde_json::{json, Value};
use std::sync::Arc;

pub const RULES_SETTING: &str = "notification_rules";

/// Правила по умолчанию: все типы включены, тихие часы выключены.
pub fn default_rules() -> Value {
    json!({
        "mode": "all",
        "quiet_hours": { "enabled": false, "start": 23, "end": 7 },
        "types": {
            "messages": true,
            "files": true,
            "devices": true,
            "backups": true,
            "security": true,
        },
    })
}

pub fn get_rules(node: &Arc<Node>) -> Value {
    node.get_setting(RULES_SETTING)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .map(|v| merge_with_defaults(&v))
        .unwrap_or_else(default_rules)
}

fn merge_with_defaults(input: &Value) -> Value {
    let mut out = default_rules();
    let mode = input.get("mode").and_then(|v| v.as_str()).unwrap_or("all");
    out["mode"] = json!(mode);
    if let Some(q) = input.get("quiet_hours") {
        for k in ["enabled", "start", "end"] {
            if let Some(v) = q.get(k) {
                out["quiet_hours"][k] = v.clone();
            }
        }
    }
    if let Some(t) = input.get("types") {
        for k in ["messages", "files", "devices", "backups", "security"] {
            if let Some(v) = t.get(k).and_then(|v| v.as_bool()) {
                out["types"][k] = json!(v);
            }
        }
    }
    out
}

pub fn validate_rules(input: &Value) -> AppResult<Value> {
    let mode = input.get("mode").and_then(|v| v.as_str()).unwrap_or("all");
    if !["all", "important", "silent"].contains(&mode) {
        return Err(AppError::bad_request(
            "mode must be all, important or silent",
        ));
    }
    for k in ["start", "end"] {
        if let Some(v) = input
            .get("quiet_hours")
            .and_then(|q| q.get(k))
            .and_then(|v| v.as_i64())
        {
            if !(0..=23).contains(&v) {
                return Err(AppError::bad_request(format!(
                    "quiet_hours.{k} must be 0..23"
                )));
            }
        }
    }
    Ok(merge_with_defaults(input))
}

pub fn set_rules(node: &Arc<Node>, input: &Value) -> AppResult<Value> {
    let rules = validate_rules(input)?;
    node.set_setting(RULES_SETTING, &rules.to_string())?;
    Ok(rules)
}

fn quiet_now(rules: &Value) -> bool {
    let q = &rules["quiet_hours"];
    if q["enabled"].as_bool() != Some(true) {
        return false;
    }
    let hour = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        / 3600
        % 24) as i64;
    let start = q["start"].as_i64().unwrap_or(23);
    let end = q["end"].as_i64().unwrap_or(7);
    if start <= end {
        hour >= start && hour < end
    } else {
        hour >= start || hour < end
    }
}

/// Доставляет уведомление с учётом правил; `Ok(false)` — подавлено режимом или тихими часами.
pub fn emit(
    node: &Arc<Node>,
    kind: &str,
    title: &str,
    body: &str,
    entity_id: Option<&str>,
) -> AppResult<bool> {
    let rules = get_rules(node);
    let mode = rules["mode"].as_str().unwrap_or("all");
    if mode == "silent" {
        return Ok(false);
    }
    if rules["types"].get(kind).and_then(|v| v.as_bool()) == Some(false) {
        return Ok(false);
    }
    // В режиме «важные» приходят только сообщения и безопасность.
    if mode == "important" && !matches!(kind, "messages" | "security") {
        return Ok(false);
    }
    if kind != "security" && quiet_now(&rules) {
        return Ok(false);
    }
    let id = format!("ntf-{}", uuid::Uuid::new_v4());
    let now = crate::crypto::now_rfc3339();
    {
        let conn = node.db.lock().expect("db lock");
        conn.execute(
            "INSERT INTO notifications(notification_id, kind, title, body, entity_id, created_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![id, kind, title, body, entity_id, now],
        )?;
    }
    crate::applog::temp(node, "notification", title, body);
    Ok(true)
}

/// Каталог виджетов «Обзора».
pub fn widget_catalog() -> Value {
    json!([
        { "id": "network", "title": "Канал связи", "min_w": 6, "min_h": 1, "default_size": { "w": 12, "h": 1 } },
        { "id": "media", "title": "Продолжить просмотр", "min_w": 4, "min_h": 2, "default_size": { "w": 7, "h": 3 } },
        { "id": "access_requests", "title": "Запросы доступа", "min_w": 3, "min_h": 2, "default_size": { "w": 5, "h": 3 } },
        { "id": "devices", "title": "Устройства семьи", "min_w": 3, "min_h": 2, "default_size": { "w": 5, "h": 2 } },
        { "id": "messages", "title": "Сообщения", "min_w": 3, "min_h": 2, "default_size": { "w": 4, "h": 2 } },
        { "id": "files", "title": "Файлы и фото", "min_w": 3, "min_h": 1, "default_size": { "w": 4, "h": 1 } },
        { "id": "backups", "title": "Резервные копии", "min_w": 3, "min_h": 1, "default_size": { "w": 4, "h": 1 } },
    ])
}

/// Раскладка по умолчанию: основные блоки «Обзора» в привычном порядке
/// (канал связи, медиа и запросы, устройства); остальные виджеты — по желанию.
pub fn default_layout(device_id: &str, role: &str) -> Value {
    let order = ["network", "media", "access_requests", "devices"];
    let catalog = widget_catalog();
    let widgets: Vec<Value> = order
        .iter()
        .enumerate()
        .filter_map(|(i, id)| {
            let meta = catalog.as_array()?.iter().find(|m| m["id"] == *id)?;
            Some(json!({ "id": id, "col": 0, "row": i, "w": meta["default_size"]["w"], "h": meta["default_size"]["h"] }))
        })
        .collect();
    json!({ "device_id": device_id, "role": role, "columns": 12, "widgets": widgets, "template": "default" })
}

/// Проверяет раскладку: только известные виджеты, размеры не меньше минимальных.
pub fn validate_layout(input: &Value) -> AppResult<Value> {
    let catalog = widget_catalog();
    let widgets_in = input
        .get("widgets")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for w in widgets_in {
        let id = w.get("id").and_then(|v| v.as_str()).unwrap_or_default();
        let Some(meta) = catalog
            .as_array()
            .and_then(|a| a.iter().find(|m| m["id"] == id))
        else {
            return Err(AppError::bad_request(format!("unknown widget: {id}")));
        };
        let min_w = meta["min_w"].as_i64().unwrap_or(1);
        let min_h = meta["min_h"].as_i64().unwrap_or(1);
        let width = w.get("w").and_then(|v| v.as_i64()).unwrap_or(min_w);
        let height = w.get("h").and_then(|v| v.as_i64()).unwrap_or(min_h);
        if width < min_w || height < min_h || width > 12 {
            return Err(AppError::bad_request(format!(
                "invalid size for widget: {id}"
            )));
        }
        out.push(json!({
            "id": id,
            "col": w.get("col").and_then(|v| v.as_i64()).unwrap_or(0),
            "row": w.get("row").and_then(|v| v.as_i64()).unwrap_or(0),
            "w": width,
            "h": height,
        }));
    }
    let scope = input
        .get("scope")
        .and_then(|v| v.as_str())
        .unwrap_or("default");
    Ok(json!({
        "scope": scope,
        "role": input.get("role").and_then(|v| v.as_str()).unwrap_or("adult"),
        "columns": 12,
        "template": input.get("template").and_then(|v| v.as_str()).unwrap_or("custom"),
        "widgets": out,
    }))
}

pub fn list_layouts(node: &Arc<Node>) -> AppResult<Value> {
    let conn = node.db.lock().expect("db lock");
    let mut stmt = conn.prepare(
        "SELECT scope, layout, updated_at FROM dashboard_layouts ORDER BY updated_at DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        let layout: String = r.get(1)?;
        Ok(json!({
            "scope": r.get::<_, String>(0)?,
            "layout": serde_json::from_str::<Value>(&layout).unwrap_or_else(|_| json!({})),
            "updated_at": r.get::<_, String>(2)?,
        }))
    })?;
    Ok(json!({
        "catalog": widget_catalog(),
        "default": default_layout("default", "adult"),
        "layouts": rows.collect::<Result<Vec<_>, _>>()?,
    }))
}

pub fn save_layout(node: &Arc<Node>, input: &Value) -> AppResult<Value> {
    let layout = validate_layout(input)?;
    let scope = layout["scope"].as_str().unwrap_or("default").to_string();
    let now = crate::crypto::now_rfc3339();
    let conn = node.db.lock().expect("db lock");
    conn.execute(
        "INSERT INTO dashboard_layouts(scope, layout, updated_at) VALUES(?1, ?2, ?3)
         ON CONFLICT(scope) DO UPDATE SET layout = excluded.layout, updated_at = excluded.updated_at",
        rusqlite::params![scope, layout.to_string(), now],
    )?;
    Ok(layout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_validation() {
        assert!(validate_rules(&json!({"mode": "silent"})).is_ok());
        assert!(validate_rules(&json!({"mode": "loud"})).is_err());
        assert!(validate_rules(&json!({"quiet_hours": {"start": 24}})).is_err());
        let merged =
            validate_rules(&json!({"mode": "important", "types": {"files": false}})).unwrap();
        assert_eq!(merged["mode"], "important");
        assert_eq!(merged["types"]["files"], false);
        assert_eq!(merged["types"]["messages"], true);
    }

    #[test]
    fn layout_validation_checks_catalog_and_sizes() {
        assert!(validate_layout(&json!({"widgets": [{"id": "unknown"}]})).is_err());
        assert!(
            validate_layout(&json!({"widgets": [{"id": "messages", "w": 1, "h": 1}]})).is_err()
        );
        let ok = validate_layout(
            &json!({"scope": "device-1", "widgets": [{"id": "messages", "w": 4, "h": 3}]}),
        )
        .unwrap();
        assert_eq!(ok["scope"], "device-1");
        assert_eq!(ok["widgets"][0]["w"], 4);
    }

    #[test]
    fn default_layout_uses_only_catalog_widgets() {
        let layout = default_layout("dev-1", "child");
        let widgets = layout["widgets"].as_array().unwrap();
        assert_eq!(widgets.len(), 4);
        assert!(validate_layout(&layout).is_ok());
    }
}
