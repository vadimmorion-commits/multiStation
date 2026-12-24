//! Защита входа: учёт попыток подключения («стуков») и чёрный список источников.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use serde_json::{json, Value};
use std::net::IpAddr;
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

/// Попытки старше этого срока удаляются (`prune_attempts`).
pub const KNOCK_RETENTION_SECS: i64 = 7 * 86400;
/// Предел автоматических записей чёрного списка: при превышении вытесняются самые старые автозаписи,
/// ручные записи владельца не трогаются.
pub const MAX_AUTO_BLACKLIST: i64 = 5000;
/// Срок автоматической блокировки: потом источник снова может подключаться (своё устройство со старым ключом
/// не остаётся отрезанным навсегда). Ручные записи владельца бессрочны.
pub const AUTO_BLOCK_SECS: i64 = 86_400;

/// Ключ источника для IP: IPv4 (в том числе `::ffff:a.b.c.d` из dual-stack сокета) — сам адрес; глобальный
/// IPv6 — его сеть в читаемом виде `2001:db8:1:2::/64` (смена адреса внутри /64 не обходит счёт и блок);
/// loopback, link-local и ULA IPv6 — полный адрес.
pub fn source_key(ip: IpAddr) -> String {
    match crate::dos::rate_key(ip) {
        IpAddr::V6(net) if !crate::reach::is_local_source(&IpAddr::V6(net)) => format!("{net}/64"),
        other => other.to_string(),
    }
}

/// Источник в каноническом виде: IP-адрес (в том числе в скобках `[...]`) — по [`source_key`]; запись сети
/// `x:x:x:x::/64` нормализуется; не-IP строки — без пробелов по краям.
pub fn canonical_source(source: &str) -> String {
    let s = source.trim();
    let bare = s
        .strip_prefix('[')
        .and_then(|x| x.strip_suffix(']'))
        .unwrap_or(s);
    if let Some(net) = bare.strip_suffix("/64") {
        if let Ok(IpAddr::V6(v6)) = net.parse::<IpAddr>() {
            return format!("{}/64", crate::dos::v6_prefix64(&v6));
        }
    }
    match bare.parse::<IpAddr>() {
        Ok(ip) => source_key(ip),
        Err(_) => s.to_string(),
    }
}

/// Все записи чёрного списка, которые ловят источник: канонический ключ, точный адрес (записи IPv6 до
/// перехода на /64 и ручные записи) и сеть /64 для любого IPv6 (ручная запись сети ULA).
fn blacklist_candidates(source: &str) -> [String; 3] {
    let canonical = canonical_source(source);
    let s = source.trim();
    let bare = s
        .strip_prefix('[')
        .and_then(|x| x.strip_suffix(']'))
        .unwrap_or(s);
    match bare.parse::<IpAddr>().map(|ip| ip.to_canonical()) {
        Ok(ip) => {
            let net = match ip {
                IpAddr::V6(v6) => format!("{}/64", crate::dos::v6_prefix64(&v6)),
                IpAddr::V4(_) => canonical.clone(),
            };
            [canonical, ip.to_string(), net]
        }
        Err(_) => [canonical.clone(), canonical.clone(), canonical],
    }
}

pub fn is_blacklisted(node: &Arc<Node>, source: &str) -> bool {
    let conn = node.db.lock().expect("db lock");
    is_blacklisted_conn(&conn, source, now_secs())
}

/// Действующая запись чёрного списка: ручная — всегда, автоматическая — пока не истёк [`AUTO_BLOCK_SECS`].
fn is_blacklisted_conn(conn: &rusqlite::Connection, source: &str, now: i64) -> bool {
    let [a, b, c] = blacklist_candidates(source);
    conn.query_row(
        "SELECT 1 FROM peer_blacklist WHERE source IN (?1, ?2, ?3)
           AND (reason NOT LIKE 'auto:%' OR created_at > ?4) LIMIT 1",
        rusqlite::params![a, b, c, now - AUTO_BLOCK_SECS],
        |r| r.get::<_, i64>(0),
    )
    .is_ok()
}

/// Удаляет попытки подключения старше [`KNOCK_RETENTION_SECS`]. Возвращает число удалённых.
pub fn prune_attempts(node: &Arc<Node>, now: i64) -> AppResult<usize> {
    let conn = node.db.lock().expect("db lock");
    prune_attempts_conn(&conn, now)
}

fn prune_attempts_conn(conn: &rusqlite::Connection, now: i64) -> AppResult<usize> {
    // Истёкшие автоматические блокировки убираются вместе со старыми попытками.
    conn.execute(
        "DELETE FROM peer_blacklist WHERE reason LIKE 'auto:%' AND created_at <= ?1",
        rusqlite::params![now - AUTO_BLOCK_SECS],
    )?;
    Ok(conn.execute(
        "DELETE FROM knock_attempts WHERE created_at < ?1",
        rusqlite::params![now - KNOCK_RETENTION_SECS],
    )?)
}

/// Оставляет не больше `max` автоматических записей чёрного списка (самые новые); ручные не трогает.
fn trim_auto_blacklist(conn: &rusqlite::Connection, max: i64) -> AppResult<usize> {
    Ok(conn.execute(
        "DELETE FROM peer_blacklist WHERE rowid IN (
             SELECT rowid FROM peer_blacklist WHERE reason LIKE 'auto:%'
             ORDER BY created_at DESC, rowid DESC LIMIT -1 OFFSET ?1)",
        rusqlite::params![max.max(0)],
    )?)
}

pub fn blacklist(node: &Arc<Node>, source: &str, reason: &str) -> AppResult<()> {
    if source.trim().is_empty() {
        return Err(AppError::bad_request("source is required"));
    }
    let source = canonical_source(source);
    let conn = node.db.lock().expect("db lock");
    conn.execute(
        "INSERT INTO peer_blacklist(source, reason, created_at) VALUES(?1, ?2, ?3)
         ON CONFLICT(source) DO UPDATE SET reason = excluded.reason, created_at = excluded.created_at",
        rusqlite::params![source, reason, now_secs()],
    )?;
    Ok(())
}

pub fn unblacklist(node: &Arc<Node>, source: &str) -> AppResult<bool> {
    // Ключ /64 и точный адрес: снимается и запись сети, и запись адреса, сделанная до перехода на /64.
    let canonical = canonical_source(source);
    let exact = {
        let s = source.trim();
        let bare = s
            .strip_prefix('[')
            .and_then(|x| x.strip_suffix(']'))
            .unwrap_or(s);
        bare.parse::<IpAddr>()
            .map(|ip| ip.to_canonical().to_string())
            .unwrap_or_else(|_| canonical.clone())
    };
    let conn = node.db.lock().expect("db lock");
    let n = conn.execute(
        "DELETE FROM peer_blacklist WHERE source IN (?1, ?2, ?3)",
        rusqlite::params![source, canonical, exact],
    )?;
    Ok(n > 0)
}

pub fn list_blacklist(node: &Arc<Node>) -> AppResult<Vec<Value>> {
    let conn = node.db.lock().expect("db lock");
    let mut stmt = conn.prepare(
        "SELECT source, reason, created_at FROM peer_blacklist
         WHERE reason NOT LIKE 'auto:%' OR created_at > ?1 ORDER BY created_at DESC",
    )?;
    let rows = stmt.query_map([now_secs() - AUTO_BLOCK_SECS], |r| {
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
    let mut stmt = conn.prepare(
        "SELECT source, action, created_at FROM knock_attempts ORDER BY id DESC LIMIT ?1",
    )?;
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
    if source.trim().is_empty() {
        return Err(AppError::bad_request("source is required"));
    }
    let canonical = canonical_source(source);
    let source = canonical.as_str();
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
            trim_auto_blacklist(&conn, MAX_AUTO_BLACKLIST)?;
        }
    }
    let blocked = should_autoblock(attempts, limit);
    if blocked {
        crate::applog::important(
            node,
            "warn",
            "security",
            "Источник заблокирован после неудачных попыток",
            source,
        );
    }
    Ok(json!({
        "blocked": blocked,
        "blacklisted": blocked,
        "attempts": attempts,
        "limit": limit,
        "window_secs": KNOCK_WINDOW_SECS,
    }))
}

/// Освобождён от учёта попыток и чёрного списка только сам компьютер (loopback, в том числе `::ffff:127.0.0.1`).
/// Адреса своей сети (LAN, link-local, ULA) не освобождаются: в общей сети (гостиница, кафе, гостевой Wi‑Fi,
/// заражённое устройство дома) перебор идёт именно из «локальных» адресов, а при выключенном «Доступе снаружи»
/// других источников у peer API и нет. Чтобы своё устройство (например, после смены ключа) не оставалось
/// отрезанным, автоматическая блокировка действует [`AUTO_BLOCK_SECS`] и снимается вручную в любой момент.
pub fn is_exempt(ip: &std::net::IpAddr) -> bool {
    let ip = ip.to_canonical();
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
        // Dual-stack: IPv4 loopback, пришедший как IPv4-mapped IPv6, тоже освобождён; внешний — нет.
        assert!(is_exempt(&"::ffff:127.0.0.1".parse().unwrap()));
        assert!(!is_exempt(&"::ffff:203.0.113.9".parse().unwrap()));
        // Адреса своей сети учитываются (блокировка у них временная, см. `auto_block_expires`).
        assert!(!is_exempt(&"192.168.1.20".parse().unwrap()));
        assert!(!is_exempt(&"fe80::1".parse().unwrap()));
        assert!(!is_exempt(&"fd00::5".parse().unwrap()));
    }

    #[test]
    fn auto_block_expires_and_manual_block_stays() {
        let conn = mem_db();
        let now = 50_000_000;
        conn.execute(
            "INSERT INTO peer_blacklist(source, reason, created_at) VALUES('192.168.1.20', 'auto: knock limit', ?1),
                                                                         ('192.168.1.21', 'owner', ?2)",
            rusqlite::params![now - 10, now - AUTO_BLOCK_SECS - 10],
        )
        .unwrap();
        assert!(is_blacklisted_conn(&conn, "192.168.1.20", now));
        assert!(!is_blacklisted_conn(
            &conn,
            "192.168.1.20",
            now + AUTO_BLOCK_SECS
        ));
        assert!(is_blacklisted_conn(
            &conn,
            "192.168.1.21",
            now + 10 * AUTO_BLOCK_SECS
        ));
        prune_attempts_conn(&conn, now + AUTO_BLOCK_SECS).unwrap();
        let left: i64 = conn
            .query_row("SELECT COUNT(*) FROM peer_blacklist", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 1, "истёкшая автоблокировка убрана, ручная осталась");
    }

    #[test]
    fn mapped_ipv6_sources_match_ipv4_entries() {
        assert_eq!(canonical_source("::ffff:203.0.113.9"), "203.0.113.9");
        assert_eq!(canonical_source(" [::ffff:203.0.113.9] "), "203.0.113.9");
        assert_eq!(canonical_source("203.0.113.9"), "203.0.113.9");
        assert_eq!(canonical_source(" peer-node "), "peer-node");
    }

    #[test]
    fn global_ipv6_sources_are_keyed_by_readable_64() {
        assert_eq!(canonical_source("2001:db8::1"), "2001:db8::/64");
        assert_eq!(
            canonical_source("2001:db8:1:2:aaaa::5"),
            "2001:db8:1:2::/64"
        );
        assert_eq!(canonical_source("[2001:db8:1:2::9]"), "2001:db8:1:2::/64");
        assert_eq!(
            canonical_source("2001:db8:1:2::/64"),
            "2001:db8:1:2::/64",
            "ключ из списка не меняется"
        );
        assert_eq!(
            canonical_source("2001:0db8:0001:0002:0000::/64"),
            "2001:db8:1:2::/64"
        );
        // Своя сеть IPv6 — полный адрес: устройства дома не делят один счётчик.
        assert_eq!(canonical_source("fe80::1"), "fe80::1");
        assert_eq!(canonical_source("fd00::1:2"), "fd00::1:2");
        assert_eq!(
            source_key("2001:db8:5:6::7".parse().unwrap()),
            "2001:db8:5:6::/64"
        );
        assert_eq!(
            source_key("::ffff:198.51.100.7".parse().unwrap()),
            "198.51.100.7"
        );
        let [a, b, c] = blacklist_candidates("2001:db8:1:2::9");
        assert_eq!(
            (a.as_str(), b.as_str(), c.as_str()),
            ("2001:db8:1:2::/64", "2001:db8:1:2::9", "2001:db8:1:2::/64")
        );
        let [a, b, c] = blacklist_candidates("fd00::1");
        assert_eq!(
            (a.as_str(), b.as_str(), c.as_str()),
            ("fd00::1", "fd00::1", "fd00::/64")
        );
    }

    fn mem_db() -> rusqlite::Connection {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        conn.execute_batch(crate::db::SCHEMA).unwrap();
        conn
    }

    #[test]
    fn old_attempts_are_pruned_after_a_week() {
        let conn = mem_db();
        let now = 10_000_000;
        for (src, at) in [
            ("a", now - KNOCK_RETENTION_SECS - 1),
            ("b", now - KNOCK_RETENTION_SECS + 1),
            ("c", now),
        ] {
            conn.execute(
                "INSERT INTO knock_attempts(source, action, created_at) VALUES(?1, 'x', ?2)",
                rusqlite::params![src, at],
            )
            .unwrap();
        }
        assert_eq!(prune_attempts_conn(&conn, now).unwrap(), 1);
        let left: Vec<String> = conn
            .prepare("SELECT source FROM knock_attempts ORDER BY source")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(left, vec!["b".to_string(), "c".to_string()]);
    }

    #[test]
    fn auto_blacklist_is_capped_and_manual_entries_stay() {
        let conn = mem_db();
        conn.execute("INSERT INTO peer_blacklist(source, reason, created_at) VALUES('manual-old', 'owner', 1)", []).unwrap();
        for i in 0..12i64 {
            conn.execute(
                "INSERT INTO peer_blacklist(source, reason, created_at) VALUES(?1, 'auto: knock limit', ?2)",
                rusqlite::params![format!("198.51.100.{i}"), 100 + i],
            )
            .unwrap();
        }
        assert_eq!(trim_auto_blacklist(&conn, 10).unwrap(), 2);
        let count = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(
            count("SELECT COUNT(*) FROM peer_blacklist WHERE reason LIKE 'auto:%'"),
            10
        );
        assert_eq!(count("SELECT COUNT(*) FROM peer_blacklist WHERE source IN ('198.51.100.0', '198.51.100.1')"), 0, "вытеснены самые старые");
        assert_eq!(
            count("SELECT COUNT(*) FROM peer_blacklist WHERE source = 'manual-old'"),
            1,
            "ручная запись не тронута"
        );
        assert_eq!(trim_auto_blacklist(&conn, 10).unwrap(), 0);
    }
}
