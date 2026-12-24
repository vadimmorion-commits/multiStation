//! Журнал приложения: один локальный журнал на устройство (не синхронизируется).
//! Записи двух видов: важные хранятся долго (по умолчанию 30 дней),
//! временные — несколько часов (по умолчанию 6).

use crate::db::Node;
use crate::error::{AppError, AppResult};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicI64, Ordering};

pub const IMPORTANT_DAYS_SETTING: &str = "applog_important_days";
pub const TEMP_HOURS_SETTING: &str = "applog_temp_hours";
const DEFAULT_IMPORTANT_DAYS: i64 = 30;
const DEFAULT_TEMP_HOURS: i64 = 6;
/// Не чаще раза в 10 минут чистим журнал при записи.
const PRUNE_EVERY_SECS: i64 = 600;
static LAST_PRUNE: AtomicI64 = AtomicI64::new(0);

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn setting_i64(node: &Node, key: &str, default: i64) -> i64 {
    node.get_setting(key)
        .ok()
        .flatten()
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(default)
}

/// Записывает событие. Не должен вызываться, пока держится блокировка БД.
/// Ошибки журнала никогда не ломают основное действие.
pub fn log(
    node: &Node,
    level: &str,
    category: &str,
    message: &str,
    details: &str,
    important: bool,
) {
    let level = match level {
        "warn" | "error" => level,
        _ => "info",
    };
    let now = now_secs();
    {
        let Ok(conn) = node.db.lock() else { return };
        let _ = conn.execute(
            "INSERT INTO app_log(ts, level, category, message, details, important) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![now, level, category, message, details, important as i64],
        );
    }
    let last = LAST_PRUNE.load(Ordering::Relaxed);
    if now - last >= PRUNE_EVERY_SECS
        && LAST_PRUNE
            .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
    {
        let _ = prune(node);
    }
}

/// Важная запись (долгое хранение).
pub fn important(node: &Node, level: &str, category: &str, message: &str, details: &str) {
    log(node, level, category, message, details, true);
}

/// Временная запись (хранится часы).
pub fn temp(node: &Node, category: &str, message: &str, details: &str) {
    log(node, "info", category, message, details, false);
}

/// Удаляет просроченные записи; возвращает число удалённых.
pub fn prune(node: &Node) -> AppResult<usize> {
    let now = now_secs();
    let imp_cut = now - setting_i64(node, IMPORTANT_DAYS_SETTING, DEFAULT_IMPORTANT_DAYS) * 86400;
    let tmp_cut = now - setting_i64(node, TEMP_HOURS_SETTING, DEFAULT_TEMP_HOURS) * 3600;
    let conn = node.db.lock().expect("db lock");
    let n = conn.execute(
        "DELETE FROM app_log WHERE (important = 1 AND ts < ?1) OR (important = 0 AND ts < ?2)",
        rusqlite::params![imp_cut, tmp_cut],
    )?;
    Ok(n)
}

pub fn settings(node: &Node) -> Value {
    json!({
        "important_days": setting_i64(node, IMPORTANT_DAYS_SETTING, DEFAULT_IMPORTANT_DAYS),
        "temp_hours": setting_i64(node, TEMP_HOURS_SETTING, DEFAULT_TEMP_HOURS),
    })
}

pub fn set_settings(node: &Node, body: &Value) -> AppResult<Value> {
    if let Some(d) = body.get("important_days") {
        let d = d
            .as_i64()
            .ok_or_else(|| AppError::bad_request("important_days must be a number"))?;
        if !(1..=365).contains(&d) {
            return Err(AppError::bad_request("important_days must be 1..365"));
        }
        node.set_setting(IMPORTANT_DAYS_SETTING, &d.to_string())?;
    }
    if let Some(h) = body.get("temp_hours") {
        let h = h
            .as_i64()
            .ok_or_else(|| AppError::bad_request("temp_hours must be a number"))?;
        if !(1..=168).contains(&h) {
            return Err(AppError::bad_request("temp_hours must be 1..168"));
        }
        node.set_setting(TEMP_HOURS_SETTING, &h.to_string())?;
    }
    let _ = prune(node);
    Ok(settings(node))
}

/// Список записей: новые сверху. Фильтры: `important` (только важные), `level`, `category`.
pub fn list(
    node: &Node,
    limit: i64,
    only_important: bool,
    level: Option<&str>,
    category: Option<&str>,
) -> AppResult<Value> {
    let limit = limit.clamp(1, 500);
    let conn = node.db.lock().expect("db lock");
    let mut stmt = conn.prepare(
        "SELECT id, ts, level, category, message, details, important FROM app_log
         WHERE (?1 = 0 OR important = 1) AND (?2 IS NULL OR level = ?2) AND (?3 IS NULL OR category = ?3)
         ORDER BY id DESC LIMIT ?4",
    )?;
    let rows = stmt.query_map(
        rusqlite::params![only_important as i64, level, category, limit],
        |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "ts": r.get::<_, i64>(1)?,
                "level": r.get::<_, String>(2)?,
                "category": r.get::<_, String>(3)?,
                "message": r.get::<_, String>(4)?,
                "details": r.get::<_, String>(5)?,
                "important": r.get::<_, i64>(6)? == 1,
            }))
        },
    )?;
    let items: Vec<Value> = rows.collect::<Result<_, _>>()?;
    Ok(json!({ "entries": items, "settings": settings_locked(&conn) }))
}

fn settings_locked(conn: &rusqlite::Connection) -> Value {
    let get = |k: &str, d: i64| -> i64 {
        conn.query_row("SELECT value FROM settings WHERE key=?1", [k], |r| {
            r.get::<_, String>(0)
        })
        .ok()
        .and_then(|v| v.parse().ok())
        .filter(|v: &i64| *v > 0)
        .unwrap_or(d)
    };
    json!({
        "important_days": get(IMPORTANT_DAYS_SETTING, DEFAULT_IMPORTANT_DAYS),
        "temp_hours": get(TEMP_HOURS_SETTING, DEFAULT_TEMP_HOURS),
    })
}

/// Запись при старте узла: версия и состояние сборки; предупреждение, если сборка не официальная.
pub fn log_startup(node: &Node) {
    let check = crate::release::self_check(&node.data_dir);
    let state = check["state"].as_str().unwrap_or("unofficial");
    important(
        node,
        "info",
        "system",
        &format!("Запуск узла, версия {}", crate::update::CURRENT_VERSION),
        "",
    );
    if state != "official" {
        let reason = check["reason"].as_str().unwrap_or("");
        important(
            node,
            "warn",
            "release",
            if state == "modified" {
                "Файлы программы изменены"
            } else {
                "Неофициальная сборка"
            },
            reason,
        );
    }
}
