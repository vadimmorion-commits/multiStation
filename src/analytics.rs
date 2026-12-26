//! Обезличенная ежемесячная аналитика (2.10 плана): установка и семья
//! учитываются по идентификатору, меняющемуся каждый месяц (хэш от
//! случайного зерна и номера месяца). Отправляются только число устройств и
//! участников, версия, ОС и подсказка страны из региональных настроек.
//! Регион по IP определяется на принимающей стороне и в базу не пишется;
//! имена, сообщения, файлы, пути, контакты и координаты не передаются.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use serde_json::{json, Value};
use std::sync::Arc;

pub const ENABLED_SETTING: &str = "analytics.enabled";
pub const NOTICE_SETTING: &str = "analytics.notice_seen";
pub const SEED_SETTING: &str = "analytics.install_seed";
pub const FAMILY_SEED_SETTING: &str = "analytics.family_seed";
pub const LAST_SENT_SETTING: &str = "analytics.last_sent_month";
pub const ENDPOINT_SETTING: &str = "analytics.endpoint";
/// Порог приватности в админке: регионы с меньшим числом установок
/// объединяются в «other».
pub const REGION_THRESHOLD: i64 = 5;

pub const NOTICE_TEXT: &str = "MultiStation отправляет обезличенную статистику раз в месяц: число устройств и участников семьи, версию программы, ОС и примерный регион (страна). Идентификатор установки меняется каждый месяц; имена, сообщения, файлы, пути и координаты не передаются. Отправку можно отключить в настройках.";

pub const WHAT_IS_SENT: &[&str] = &[
    "идентификатор установки, меняющийся каждый месяц",
    "идентификатор семьи, меняющийся каждый месяц",
    "число устройств и участников семьи",
    "версия программы и операционная система",
    "страна/регион (примерно, по региональным настройкам; на сервере уточняется по IP без его записи)",
];

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Гражданская дата (год, месяц) из секунд UTC.
fn year_month(secs: i64) -> (i64, i64) {
    let days = secs.div_euclid(86400);
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m)
}

pub fn current_month(now: i64) -> String {
    let (y, m) = year_month(now);
    format!("{y:04}-{m:02}")
}

/// Идентификатор, одинаковый весь месяц и не связанный с другими месяцами.
pub fn rotating_id(seed: &str, month: &str) -> String {
    let hash = crate::crypto::sha256_hex(format!("{seed}:{month}").as_bytes());
    hash[..32].to_string()
}

fn secret_setting(node: &Arc<Node>, key: &str) -> AppResult<String> {
    if let Some(v) = node.get_setting(key)? {
        if !v.is_empty() {
            return Ok(v);
        }
    }
    let seed = format!(
        "{}{}",
        crate::crypto::random_token(),
        crate::crypto::random_token()
    );
    node.set_setting(key, &seed)?;
    Ok(seed)
}

pub fn install_id(node: &Arc<Node>, month: &str) -> AppResult<String> {
    let seed = secret_setting(node, SEED_SETTING)?;
    Ok(rotating_id(&seed, month))
}

pub fn family_id(node: &Arc<Node>, month: &str) -> AppResult<String> {
    let seed = secret_setting(node, FAMILY_SEED_SETTING)?;
    Ok(rotating_id(&seed, month))
}

pub fn enabled(node: &Arc<Node>) -> bool {
    node.get_setting(ENABLED_SETTING)
        .ok()
        .flatten()
        .map(|v| v != "off")
        .unwrap_or(true)
}

pub fn notice_seen(node: &Arc<Node>) -> bool {
    node.get_setting(NOTICE_SETTING)
        .ok()
        .flatten()
        .map(|v| v == "1")
        .unwrap_or(false)
}

/// Подсказка страны из региональных настроек (LANG/LC_ALL), без сети и без
/// координат: например, uk_UA.UTF-8 → UA.
pub fn locale_country_hint() -> String {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(v) = std::env::var(key) {
            let v = v.trim();
            if let Some((_, region)) = v.split_once('_') {
                let code: String = region.chars().take(2).collect::<String>().to_uppercase();
                if code.len() == 2 && code.chars().all(|c| c.is_ascii_uppercase()) {
                    return code;
                }
            }
        }
    }
    String::new()
}

pub fn status(node: &Arc<Node>) -> AppResult<Value> {
    let month = current_month(now_secs());
    let endpoint_set = node
        .get_setting(ENDPOINT_SETTING)
        .ok()
        .flatten()
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);
    Ok(json!({
        "enabled": enabled(node),
        "notice_required": !notice_seen(node),
        "notice_text": NOTICE_TEXT,
        "what_is_sent": WHAT_IS_SENT,
        "month": month,
        "install_id": install_id(node, &month)?,
        "family_id": family_id(node, &month)?,
        "last_sent_month": node.get_setting(LAST_SENT_SETTING).ok().flatten(),
        "endpoint_configured": endpoint_set,
        "region_threshold": REGION_THRESHOLD,
    }))
}

pub fn set_enabled(node: &Arc<Node>, on: bool) -> AppResult<Value> {
    node.set_setting(ENABLED_SETTING, if on { "on" } else { "off" })?;
    status(node)
}

pub fn mark_notice_seen(node: &Arc<Node>) -> AppResult<Value> {
    node.set_setting(NOTICE_SETTING, "1")?;
    status(node)
}

pub fn set_endpoint(node: &Arc<Node>, endpoint: &str) -> AppResult<Value> {
    let e = endpoint.trim();
    if !e.is_empty() {
        let url =
            reqwest::Url::parse(e).map_err(|_| AppError::bad_request("invalid endpoint URL"))?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(AppError::bad_request("endpoint must be http or https"));
        }
    }
    node.set_setting(ENDPOINT_SETTING, e)?;
    status(node)
}

/// Пакет ежемесячной статистики: только обезличенные поля из плана.
pub fn build_payload(node: &Arc<Node>, now: i64) -> AppResult<Value> {
    let month = current_month(now);
    let (devices, members) = {
        let conn = node.db.lock().expect("db lock");
        let devices: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM devices WHERE status != 'revoked'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let members: i64 = conn
            .query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0))
            .unwrap_or(0);
        (devices.max(1), members.max(1))
    };
    Ok(json!({
        "month": month,
        "install_id": install_id(node, &month)?,
        "family_id": family_id(node, &month)?,
        "devices": devices,
        "members": members,
        "version": env!("CARGO_PKG_VERSION"),
        "os": crate::platform::info()["os"],
        "country": locale_country_hint(),
    }))
}

/// Отправлять нужно при первом запуске в месяце (если отправка включена).
pub fn should_send(node: &Arc<Node>, now: i64) -> bool {
    if !enabled(node) {
        return false;
    }
    let month = current_month(now);
    node.get_setting(LAST_SENT_SETTING)
        .ok()
        .flatten()
        .as_deref()
        != Some(month.as_str())
}

/// Отправляет пакет на сервер админки. Без настроенного адреса ничего не
/// происходит. Сбой сети не ошибка для узла: возвращается `sent: false`.
pub async fn send_monthly(node: &Arc<Node>, force: bool) -> AppResult<Value> {
    let now = now_secs();
    let month = current_month(now);
    if !enabled(node) {
        return Ok(json!({ "sent": false, "reason": "disabled" }));
    }
    let last = node.get_setting(LAST_SENT_SETTING).ok().flatten();
    if !force && last.as_deref() == Some(month.as_str()) {
        return Ok(json!({ "sent": false, "reason": "already_sent_this_month", "month": month }));
    }
    let endpoint = node
        .get_setting(ENDPOINT_SETTING)
        .ok()
        .flatten()
        .unwrap_or_default();
    let endpoint = endpoint.trim().to_string();
    if endpoint.is_empty() {
        return Ok(json!({ "sent": false, "reason": "no_endpoint", "month": month }));
    }
    let payload = build_payload(node, now)?;
    let resp = node
        .http
        .post(&endpoint)
        .timeout(std::time::Duration::from_secs(10))
        .json(&payload)
        .send()
        .await;
    match resp {
        Ok(r) if r.status().is_success() => {
            node.set_setting(LAST_SENT_SETTING, &month)?;
            Ok(json!({ "sent": true, "month": month }))
        }
        Ok(r) => Ok(
            json!({ "sent": false, "reason": format!("server status {}", r.status().as_u16()), "month": month }),
        ),
        Err(e) => {
            Ok(json!({ "sent": false, "reason": format!("network error: {e}"), "month": month }))
        }
    }
}

fn valid_id(v: &str) -> bool {
    (8..=64).contains(&v.len()) && v.chars().all(|c| c.is_ascii_hexdigit())
}

fn clean(s: &str, max: usize) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect::<String>()
        .trim()
        .to_string()
}

fn country_code(s: &str) -> String {
    let c = s.trim().to_uppercase();
    if c.len() == 2 && c.chars().all(|x| x.is_ascii_uppercase()) {
        c
    } else {
        String::new()
    }
}

const MAX_MONTHLY_ROWS: i64 = 100_000;

/// Приём ежемесячного пакета на стороне сервера админки. IP не принимается и
/// не сохраняется: страна/регион по IP передаются вызывающим кодом из
/// заголовков обратного прокси, если он есть; иначе используется подсказка
/// клиента из региональных настроек.
pub fn ingest_monthly(
    node: &Arc<Node>,
    body: &Value,
    geo_country: Option<&str>,
    geo_region: Option<&str>,
    now: i64,
) -> AppResult<Value> {
    let month = body.get("month").and_then(Value::as_str).unwrap_or("");
    let expected = current_month(now);
    if month != expected {
        return Err(AppError::bad_request("month must be the current month"));
    }
    let install_id = body.get("install_id").and_then(Value::as_str).unwrap_or("");
    let family_id = body.get("family_id").and_then(Value::as_str).unwrap_or("");
    if !valid_id(install_id) || !valid_id(family_id) {
        return Err(AppError::bad_request(
            "install_id and family_id must be hex ids",
        ));
    }
    let devices = body.get("devices").and_then(Value::as_i64).unwrap_or(0);
    let members = body.get("members").and_then(Value::as_i64).unwrap_or(0);
    if !(1..=10_000).contains(&devices) || !(0..=10_000).contains(&members) {
        return Err(AppError::bad_request(
            "devices and members are out of range",
        ));
    }
    let version = clean(
        body.get("version").and_then(Value::as_str).unwrap_or(""),
        32,
    );
    let os = clean(body.get("os").and_then(Value::as_str).unwrap_or(""), 32);
    if version.is_empty() || os.is_empty() {
        return Err(AppError::bad_request("version and os are required"));
    }
    let server_country = geo_country.map(country_code).unwrap_or_default();
    let (country, region, source) = if !server_country.is_empty() {
        (
            server_country,
            clean(geo_region.unwrap_or(""), 64),
            "server",
        )
    } else {
        (
            country_code(body.get("country").and_then(Value::as_str).unwrap_or("")),
            String::new(),
            "client",
        )
    };
    let conn = node.db.lock().expect("db lock");
    // Приём без авторизации: число записей за месяц ограничено, уже известная установка обновляется всегда.
    let full: bool = conn.query_row(
        "SELECT (SELECT COUNT(*) FROM analytics_monthly WHERE month=?1) >= ?3
            AND NOT EXISTS(SELECT 1 FROM analytics_monthly WHERE month=?1 AND install_hash=?2)",
        rusqlite::params![month, install_id, MAX_MONTHLY_ROWS],
        |r| r.get(0),
    )?;
    if full {
        return Err(AppError::new(
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            "monthly intake is full",
        ));
    }
    conn.execute(
        "INSERT INTO analytics_monthly(month, install_hash, family_hash, devices, members, version, os, country, region, region_source, received_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT(month, install_hash) DO UPDATE SET
             family_hash = excluded.family_hash, devices = excluded.devices, members = excluded.members,
             version = excluded.version, os = excluded.os, country = excluded.country,
             region = excluded.region, region_source = excluded.region_source, received_at = excluded.received_at",
        rusqlite::params![month, install_id, family_id, devices, members, version, os, country, region, source, now],
    )?;
    drop(conn);
    Ok(json!({ "ok": true, "month": month }))
}

/// Агрегаты для админки за текущий месяц. Регионы с числом установок меньше
/// порога объединяются в «other»; при общем числе установок меньше порога
/// срезы скрываются.
pub fn monthly_summary(node: &Arc<Node>, now: i64) -> Value {
    let month = current_month(now);
    let conn = node.db.lock().expect("db lock");
    let installations: i64 = conn
        .query_row(
            "SELECT COUNT(DISTINCT install_hash) FROM analytics_monthly WHERE month = ?1",
            rusqlite::params![month],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let families: i64 = conn
        .query_row(
            "SELECT COUNT(DISTINCT family_hash) FROM analytics_monthly WHERE month = ?1",
            rusqlite::params![month],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let (devices, members): (i64, i64) = conn
        .query_row("SELECT COALESCE(SUM(devices), 0), COALESCE(SUM(members), 0) FROM analytics_monthly WHERE month = ?1", rusqlite::params![month], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap_or((0, 0));
    let suppressed = installations < REGION_THRESHOLD;
    let mut by_version = Vec::new();
    let mut by_os = Vec::new();
    let mut by_region = Vec::new();
    if !suppressed {
        if let Ok(mut stmt) = conn.prepare("SELECT version, COUNT(DISTINCT install_hash) AS n FROM analytics_monthly WHERE month = ?1 GROUP BY version ORDER BY n DESC") {
            if let Ok(rows) = stmt.query_map(rusqlite::params![month], |r| Ok(json!({"version": r.get::<_, String>(0)?, "installs": r.get::<_, i64>(1)?}))) {
                by_version.extend(rows.flatten());
            }
        }
        if let Ok(mut stmt) = conn.prepare("SELECT os, COUNT(DISTINCT install_hash) AS n FROM analytics_monthly WHERE month = ?1 GROUP BY os ORDER BY n DESC") {
            if let Ok(rows) = stmt.query_map(rusqlite::params![month], |r| Ok(json!({"os": r.get::<_, String>(0)?, "installs": r.get::<_, i64>(1)?}))) {
                by_os.extend(rows.flatten());
            }
        }
        let mut other_installs = 0i64;
        let mut other_devices = 0i64;
        if let Ok(mut stmt) = conn.prepare(
            "SELECT country, region, COUNT(DISTINCT install_hash) AS installs, COALESCE(SUM(devices), 0) AS devices
             FROM analytics_monthly WHERE month = ?1 GROUP BY country, region ORDER BY installs DESC",
        ) {
            if let Ok(rows) = stmt.query_map(rusqlite::params![month], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
            }) {
                for (country, region, installs, devs) in rows.flatten() {
                    if installs < REGION_THRESHOLD {
                        other_installs += installs;
                        other_devices += devs;
                    } else {
                        by_region.push(json!({
                            "country": if country.is_empty() { "—" } else { &country },
                            "region": region,
                            "installs": installs,
                            "devices": devs,
                        }));
                    }
                }
            }
        }
        if other_installs > 0 {
            by_region.push(json!({
                "country": "other",
                "region": "",
                "installs": other_installs,
                "devices": other_devices,
                "combined": true,
            }));
        }
    }
    Value::Object(
        json!({
            "month": month,
            "installations": installations,
            "families": families,
            "devices": devices,
            "members": members,
            "by_version": by_version,
            "by_os": by_os,
            "by_region": by_region,
            "threshold": REGION_THRESHOLD,
            "suppressed": suppressed,
        })
        .as_object()
        .cloned()
        .unwrap_or_default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_and_rotating_ids() {
        // 2026-12-19 12:00:00 UTC
        assert_eq!(current_month(1_797_681_600), "2026-12");
        assert_eq!(current_month(0), "1970-01");
        let a = rotating_id("seed1", "2026-11");
        let b = rotating_id("seed1", "2026-12");
        assert_eq!(a.len(), 32);
        assert_eq!(a, rotating_id("seed1", "2026-11"));
        assert_ne!(a, b, "id must rotate every month");
        assert_ne!(a, rotating_id("seed2", "2026-11"));
    }

    fn test_node(dir: &std::path::Path) -> std::sync::Arc<crate::db::Node> {
        crate::db::Node::open(crate::NodeConfig {
            data_dir: dir.to_path_buf(),
            node_name: "T".into(),
            local_port: 0,
            peer_port: 4061,
            advertise_url: Some("http://192.168.1.5:4061".into()),
        })
        .unwrap()
    }

    #[test]
    fn unauthenticated_intake_is_bounded_per_month() {
        let dir = tempfile::tempdir().unwrap();
        let node = test_node(dir.path());
        let now = 1_797_681_600;
        node.db
            .lock()
            .unwrap()
            .execute(
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i < ?1)
                 INSERT INTO analytics_monthly(month, install_hash, family_hash, devices, members, version, os, country, region, region_source, received_at)
                 SELECT ?2, printf('%016x', i), 'f', 1, 0, 'v', 'o', '', '', 'client', 0 FROM n",
                rusqlite::params![MAX_MONTHLY_ROWS, current_month(now)],
            )
            .unwrap();
        let body = |id: &str| {
            json!({"month": current_month(now), "install_id": id, "family_id": "abcdef0123456789",
                   "devices": 1, "members": 0, "version": "1", "os": "w"})
        };
        assert!(ingest_monthly(&node, &body("ffffffffffffffff"), None, None, now).is_err());
        assert!(ingest_monthly(&node, &body("0000000000000001"), None, None, now).is_ok());
    }

    #[test]
    fn validation_helpers() {
        assert!(valid_id("0123456789abcdef"));
        assert!(!valid_id("short"));
        assert!(!valid_id("zzzzzzzzzzzz"));
        assert_eq!(country_code("ua"), "UA");
        assert_eq!(country_code("Украина"), "");
        assert_eq!(clean("a\nb\u{0007}c", 32), "abc");
        assert_eq!(clean("123456", 3), "123");
    }
}
