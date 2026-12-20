//! Защита входа: учёт попыток подключения («стуков») и чёрный список источников.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use serde_json::{json, Value};
use std::sync::Arc;

pub const MAX_ATTEMPTS_SETTING: &str = "security_max_knock_attempts";
pub const DEFAULT_MAX_KNOCK_ATTEMPTS: i64 = 5;
/// Окно, в котором считаются попытки подключения.
pub const KNOCK_WINDOW_SECS: i64 = 600;

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn should_autoblock(attempts: i64, limit: i64) -> bool {
    limit > 0 && attempts >= limit
}

pub fn max_attempts(node: &Arc<Node>) -> i64 {
    node.get_setting(MAX_ATTEMPTS_SETTING)
        .ok()
        .flatten()
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| (1..=100).contains(v))
        .unwrap_or(DEFAULT_MAX_KNOCK_ATTEMPTS)
}

pub fn set_max_attempts(node: &Arc<Node>, limit: i64) -> AppResult<i64> {
    if !(1..=100).contains(&limit) {
        return Err(AppError::bad_request("max_knock_attempts must be 1..100"));
    }
    node.set_setting(MAX_ATTEMPTS_SETTING, &limit.to_string())?;
    Ok(limit)
}

pub fn is_blacklisted(node: &Arc<Node>, source: &str) -> bool {
    let conn = node.db.lock().expect("db lock");
    conn.query_row(
        "SELECT 1 FROM peer_blacklist WHERE source = ?1",
        rusqlite::params![source],
        |r| r.get::<_, i64>(0),
    )
    .is_ok()
}

pub fn blacklist(node: &Arc<Node>, source: &str, reason: &str) -> AppResult<()> {
    if source.trim().is_empty() {
        return Err(AppError::bad_request("source is required"));
    }
    let conn = node.db.lock().expect("db lock");
    conn.execute(
        "INSERT INTO peer_blacklist(source, reason, created_at) VALUES(?1, ?2, ?3)
         ON CONFLICT(source) DO UPDATE SET reason = excluded.reason, created_at = excluded.created_at",
        rusqlite::params![source.trim(), reason, now_secs()],
    )?;
    Ok(())
}

pub fn unblacklist(node: &Arc<Node>, source: &str) -> AppResult<bool> {
    let conn = node.db.lock().expect("db lock");
    let n = conn.execute("DELETE FROM peer_blacklist WHERE source = ?1", rusqlite::params![source])?;
    Ok(n > 0)
}

pub fn list_blacklist(node: &Arc<Node>) -> AppResult<Vec<Value>> {
    let conn = node.db.lock().expect("db lock");
    let mut stmt = conn.prepare("SELECT source, reason, created_at FROM peer_blacklist ORDER BY created_at DESC")?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "source": r.get::<_, String>(0)?,
            "reason": r.get::<_, String>(1)?,
            "created_at": r.get::<_, i64>(2)?,
        }))
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

pub fn list_knocks(node: &Arc<Node>, limit: i64) -> AppResult<Vec<Value>> {
    let conn = node.db.lock().expect("db lock");
    let mut stmt = conn.prepare("SELECT source, action, created_at FROM knock_attempts ORDER BY id DESC LIMIT ?1")?;
    let rows = stmt.query_map(rusqlite::params![limit.clamp(1, 500)], |r| {
        Ok(json!({
            "source": r.get::<_, String>(0)?,
            "action": r.get::<_, String>(1)?,
            "created_at": r.get::<_, i64>(2)?,
        }))
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// Фиксирует попытку; по достижении лимита за окно источник попадает в чёрный список.
pub fn record_knock(node: &Arc<Node>, source: &str, action: &str) -> AppResult<Value> {
    let source = source.trim();
    if source.is_empty() {
        return Err(AppError::bad_request("source is required"));
    }
    let limit = max_attempts(node);
    if is_blacklisted(node, source) {
        return Ok(json!({ "blocked": true, "blacklisted": true, "attempts": 0, "limit": limit }));
    }
    let now = now_secs();
    let attempts: i64;
    {
        let conn = node.db.lock().expect("db lock");
        conn.execute(
            "INSERT INTO knock_attempts(source, action, created_at) VALUES(?1, ?2, ?3)",
            rusqlite::params![source, action, now],
        )?;
        attempts = conn.query_row(
            "SELECT COUNT(*) FROM knock_attempts WHERE source = ?1 AND created_at >= ?2",
            rusqlite::params![source, now - KNOCK_WINDOW_SECS],
            |r| r.get(0),
        )?;
        if should_autoblock(attempts, limit) {
            conn.execute(
                "INSERT INTO peer_blacklist(source, reason, created_at) VALUES(?1, 'auto: knock limit', ?2)
                 ON CONFLICT(source) DO UPDATE SET reason = excluded.reason, created_at = excluded.created_at",
                rusqlite::params![source, now],
            )?;
        }
    }
    let blocked = should_autoblock(attempts, limit);
    if blocked {
        crate::applog::important(node, "warn", "security", "Источник заблокирован после неудачных попыток", source);
    }
    Ok(json!({
        "blocked": blocked,
        "blacklisted": blocked,
        "attempts": attempts,
        "limit": limit,
        "window_secs": KNOCK_WINDOW_SECS,
    }))
}

/// Локальные и loopback-адреса никогда не попадают в автоблокировку.
pub fn is_exempt(ip: &std::net::IpAddr) -> bool {
    ip.is_loopback() || ip.is_unspecified()
}

/// Разрешила бы текущая политика запрос от источника (для фильтра на входе).
pub fn allow_request(node: &Arc<Node>, source: &str) -> bool {
    !is_blacklisted(node, source)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autoblock_threshold() {
        assert!(!should_autoblock(4, 5));
        assert!(should_autoblock(5, 5));
        assert!(should_autoblock(6, 5));
        assert!(!should_autoblock(10, 0));
    }

    #[test]
    fn loopback_is_exempt() {
        assert!(is_exempt(&"127.0.0.1".parse().unwrap()));
        assert!(is_exempt(&"::1".parse().unwrap()));
        assert!(!is_exempt(&"203.0.113.9".parse().unwrap()));
    }
}
