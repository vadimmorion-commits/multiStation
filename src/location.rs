//! Положение устройств: передача только с согласия владельца (для детского
//! устройства — с согласия родителя), просмотр только взрослыми, отдельная
//! таблица точек с коротким сроком хранения, история по настройке и
//! обобщённые места («был N раз»). Координаты не пишутся в журнал событий.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use serde_json::{json, Value};
use std::sync::Arc;

pub const HISTORY_SETTING: &str = "location_history";
pub const RETENTION_SETTING: &str = "location_retention_hours";
pub const DEFAULT_HISTORY: &str = "off";
pub const DEFAULT_RETENTION_HOURS: i64 = 24;
pub const MIN_RETENTION_HOURS: i64 = 1;
pub const MAX_RETENTION_HOURS: i64 = 168;
/// Интервал, после которого возврат в ячейку считается новым посещением.
pub const VISIT_GAP_SECS: i64 = 1800;

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Окно истории в секундах; 0 — история выключена.
pub fn history_window_secs(period: &str) -> i64 {
    match period {
        "week" => 7 * 86400,
        "month" => 30 * 86400,
        _ => 0,
    }
}

pub fn validate_period(period: &str) -> AppResult<&'static str> {
    match period {
        "off" => Ok("off"),
        "week" => Ok("week"),
        "month" => Ok("month"),
        _ => Err(AppError::bad_request(
            "history must be 'off', 'week' or 'month'",
        )),
    }
}

pub fn validate_retention_hours(hours: i64) -> AppResult<i64> {
    if !(MIN_RETENTION_HOURS..=MAX_RETENTION_HOURS).contains(&hours) {
        return Err(AppError::bad_request("retention_hours must be 1..168"));
    }
    Ok(hours)
}

pub fn history_period(node: &Arc<Node>) -> String {
    node.get_setting(HISTORY_SETTING)
        .ok()
        .flatten()
        .and_then(|v| validate_period(&v).ok())
        .unwrap_or(DEFAULT_HISTORY)
        .to_string()
}

pub fn retention_hours(node: &Arc<Node>) -> i64 {
    node.get_setting(RETENTION_SETTING)
        .ok()
        .flatten()
        .and_then(|v| v.parse::<i64>().ok())
        .and_then(|v| validate_retention_hours(v).ok())
        .unwrap_or(DEFAULT_RETENTION_HOURS)
}

/// Ячейка обобщённого места: округление до 0.01° (примерно 1 км).
pub fn place_cell(lat: f64, lon: f64) -> String {
    format!("{lat:.2},{lon:.2}")
}

pub fn validate_point(lat: f64, lon: f64, accuracy_m: Option<f64>) -> AppResult<()> {
    if !lat.is_finite() || !(-90.0..=90.0).contains(&lat) {
        return Err(AppError::bad_request("lat must be -90..90"));
    }
    if !lon.is_finite() || !(-180.0..=180.0).contains(&lon) {
        return Err(AppError::bad_request("lon must be -180..180"));
    }
    if let Some(acc) = accuracy_m {
        if !acc.is_finite() || !(0.0..=100_000.0).contains(&acc) {
            return Err(AppError::bad_request("accuracy_m must be 0..100000"));
        }
    }
    Ok(())
}

/// Действующая роль узла по подписанной политике; неподтверждённая политика
/// считается детской (безопасное ограничение).
pub fn current_role(node: &Arc<Node>) -> String {
    let key = node.identity().private_key_b64;
    let stored: Option<(String, String)> = {
        let conn = node.db.lock().expect("db lock");
        let mut stmt = match conn.prepare("SELECT policy, signature FROM role_policy WHERE id = 1")
        {
            Ok(s) => s,
            Err(_) => return "child".to_string(),
        };
        let mut rows =
            match stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
                Ok(rows) => rows,
                Err(_) => return "child".to_string(),
            };
        match rows.next() {
            Some(Ok(row)) => Some(row),
            _ => None,
        }
    };
    match stored {
        None => crate::roles::unconfigured_policy()
            .get("role")
            .and_then(|v| v.as_str())
            .unwrap_or("adult")
            .to_string(),
        Some((policy, signature)) => {
            if !crate::roles::verify_policy(&key, &policy, &signature) {
                return crate::roles::default_policy()
                    .get("role")
                    .and_then(|v| v.as_str())
                    .unwrap_or("child")
                    .to_string();
            }
            serde_json::from_str::<Value>(&policy)
                .ok()
                .and_then(|v| v.get("role").and_then(|r| r.as_str()).map(str::to_string))
                .unwrap_or_else(|| "child".to_string())
        }
    }
}

fn require_adult(node: &Arc<Node>) -> AppResult<()> {
    if current_role(node) != "adult" {
        return Err(AppError::forbidden(
            "only an adult device can view location",
        ));
    }
    Ok(())
}

#[allow(clippy::type_complexity)]
fn share_row(
    conn: &rusqlite::Connection,
    device_id: &str,
) -> AppResult<Option<(bool, String, i64, Option<i64>)>> {
    let mut stmt = conn.prepare(
        "SELECT enabled, consent_by, updated_at, find_requested_at FROM location_shares WHERE device_id = ?1",
    )?;
    let mut rows = stmt.query_map(rusqlite::params![device_id], |r| {
        Ok((
            r.get::<_, i64>(0)? != 0,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, Option<i64>>(3)?,
        ))
    })?;
    match rows.next() {
        Some(row) => Ok(Some(row?)),
        None => Ok(None),
    }
}

pub fn share_status(node: &Arc<Node>) -> AppResult<Value> {
    let device_id = node.identity().device_id;
    let role = current_role(node);
    let conn = node.db.lock().expect("db lock");
    let row = share_row(&conn, &device_id)?;
    let (enabled, consent_by, updated_at, find_requested_at) =
        row.unwrap_or((false, String::new(), 0, None));
    drop(conn);
    Ok(json!({
        "device_id": device_id,
        "role": role,
        "enabled": enabled,
        "consent_by": consent_by,
        "updated_at": updated_at,
        "find_requested_at": find_requested_at,
        "tls_enabled": crate::tls::is_enabled(node),
    }))
}

/// Включает или выключает передачу положения. Взрослому нужно собственное
/// согласие (`consent`), детскому устройству — согласие родителя
/// (`guardian_consent`). Перед включением должен работать TLS между узлами.
pub fn set_share(
    node: &Arc<Node>,
    enabled: bool,
    consent: bool,
    guardian_consent: bool,
) -> AppResult<Value> {
    let device_id = node.identity().device_id;
    let role = current_role(node);
    let consent_by = if enabled {
        let consent_by = if role == "child" {
            if !guardian_consent {
                return Err(AppError::forbidden(
                    "a child device needs a parent's consent",
                ));
            }
            "guardian"
        } else {
            if !consent {
                return Err(AppError::bad_request(
                    "owner consent is required to share location",
                ));
            }
            "owner"
        };
        if !crate::tls::is_enabled(node) {
            return Err(AppError::conflict(
                "enable TLS between nodes before sharing location",
            ));
        }
        consent_by
    } else {
        ""
    };
    let now = now_secs();
    let conn = node.db.lock().expect("db lock");
    conn.execute(
        "INSERT INTO location_shares(device_id, enabled, consent_by, updated_at, find_requested_at)
         VALUES(?1, ?2, ?3, ?4, NULL)
         ON CONFLICT(device_id) DO UPDATE SET enabled = excluded.enabled,
             consent_by = excluded.consent_by, updated_at = excluded.updated_at",
        rusqlite::params![device_id, if enabled { 1 } else { 0 }, consent_by, now],
    )?;
    if !enabled {
        conn.execute(
            "DELETE FROM location_points WHERE device_id = ?1",
            rusqlite::params![device_id],
        )?;
    }
    drop(conn);
    share_status(node)
}

fn purge_expired(conn: &rusqlite::Connection, now: i64) -> AppResult<()> {
    conn.execute(
        "DELETE FROM location_points WHERE expires_at <= ?1",
        rusqlite::params![now],
    )?;
    Ok(())
}

/// Принимает точку положения от этого устройства (только при включённой передаче).
pub fn report(
    node: &Arc<Node>,
    lat: f64,
    lon: f64,
    accuracy_m: Option<f64>,
    recorded_at: Option<i64>,
) -> AppResult<Value> {
    validate_point(lat, lon, accuracy_m)?;
    let device_id = node.identity().device_id;
    let retention = retention_hours(node);
    let period = history_period(node);
    let conn = node.db.lock().expect("db lock");
    let Some((enabled, _, _, _)) = share_row(&conn, &device_id)? else {
        return Err(AppError::forbidden("location sharing is disabled"));
    };
    if !enabled {
        return Err(AppError::forbidden("location sharing is disabled"));
    }
    let now = now_secs();
    let recorded_at = recorded_at.unwrap_or(now).clamp(0, now + 60);
    let expires_at = recorded_at + retention * 3600;
    purge_expired(&conn, now)?;
    conn.execute(
        "INSERT INTO location_points(device_id, lat, lon, accuracy_m, recorded_at, expires_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
        rusqlite::params![device_id, lat, lon, accuracy_m, recorded_at, expires_at],
    )?;
    if history_window_secs(&period) == 0 {
        conn.execute(
            "DELETE FROM location_points WHERE device_id = ?1 AND id NOT IN
             (SELECT id FROM location_points WHERE device_id = ?1 ORDER BY recorded_at DESC, id DESC LIMIT 1)",
            rusqlite::params![device_id],
        )?;
    }
    let cell = place_cell(lat, lon);
    let cell_lat: f64 = cell
        .split(',')
        .next()
        .and_then(|v| v.parse().ok())
        .unwrap_or(lat);
    let cell_lon: f64 = cell
        .split(',')
        .nth(1)
        .and_then(|v| v.parse().ok())
        .unwrap_or(lon);
    let existing: Option<(i64, i64, i64)> = conn
        .query_row(
            "SELECT id, visits, last_seen FROM location_places WHERE device_id = ?1 AND cell = ?2",
            rusqlite::params![device_id, cell],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();
    match existing {
        Some((id, visits, last_seen)) => {
            let visits = if recorded_at - last_seen >= VISIT_GAP_SECS {
                visits + 1
            } else {
                visits
            };
            conn.execute(
                "UPDATE location_places SET visits = ?1, last_seen = MAX(last_seen, ?2) WHERE id = ?3",
                rusqlite::params![visits, recorded_at, id],
            )?;
        }
        None => {
            conn.execute(
                "INSERT INTO location_places(device_id, cell, lat, lon, visits, first_seen, last_seen)
                 VALUES(?1, ?2, ?3, ?4, 1, ?5, ?5)",
                rusqlite::params![device_id, cell, cell_lat, cell_lon, recorded_at],
            )?;
        }
    }
    conn.execute(
        "UPDATE location_shares SET find_requested_at = NULL WHERE device_id = ?1",
        rusqlite::params![device_id],
    )?;
    Ok(json!({
        "stored": true,
        "device_id": device_id,
        "cell": cell,
        "history": period,
        "retention_hours": retention,
    }))
}

/// Последние известные точки всех устройств с включённой передачей (для взрослых).
pub fn latest_positions(node: &Arc<Node>) -> AppResult<Vec<Value>> {
    require_adult(node)?;
    let now = now_secs();
    let own = node.identity();
    let conn = node.db.lock().expect("db lock");
    purge_expired(&conn, now)?;
    let mut stmt = conn.prepare(
        "SELECT s.device_id, s.updated_at, s.find_requested_at,
                p.lat, p.lon, p.accuracy_m, p.recorded_at
         FROM location_shares s
         LEFT JOIN location_points p ON p.id = (
             SELECT id FROM location_points WHERE device_id = s.device_id
             ORDER BY recorded_at DESC, id DESC LIMIT 1
         )
         WHERE s.enabled = 1
         ORDER BY s.updated_at DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        let device_id: String = r.get(0)?;
        let updated_at: i64 = r.get(1)?;
        let find_requested_at: Option<i64> = r.get(2)?;
        let lat: Option<f64> = r.get(3)?;
        let lon: Option<f64> = r.get(4)?;
        let accuracy_m: Option<f64> = r.get(5)?;
        let recorded_at: Option<i64> = r.get(6)?;
        Ok(json!({
            "device_id": device_id,
            "name": if device_id == own.device_id { own.name.clone() } else { device_id.clone() },
            "lat": lat,
            "lon": lon,
            "accuracy_m": accuracy_m,
            "recorded_at": recorded_at,
            "age_secs": recorded_at.map(|t| (now - t).max(0)),
            "find_requested": find_requested_at.is_some(),
            "shared_since": updated_at,
        }))
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// История точек устройства в пределах настроенного срока (выключенная
/// история возвращает пустой список).
pub fn history(node: &Arc<Node>, device_id: &str, limit: i64) -> AppResult<Value> {
    require_adult(node)?;
    if device_id.trim().is_empty() {
        return Err(AppError::bad_request("device_id is required"));
    }
    let now = now_secs();
    let period = history_period(node);
    let window = history_window_secs(&period);
    let retention = retention_hours(node) * 3600;
    let conn = node.db.lock().expect("db lock");
    purge_expired(&conn, now)?;
    let since = now - window.min(retention);
    let mut stmt = conn.prepare(
        "SELECT lat, lon, accuracy_m, recorded_at FROM location_points
         WHERE device_id = ?1 AND recorded_at >= ?2
         ORDER BY recorded_at DESC, id DESC LIMIT ?3",
    )?;
    let items = if window == 0 {
        Vec::new()
    } else {
        let rows = stmt.query_map(
            rusqlite::params![device_id, since, limit.clamp(1, 1000)],
            |r| {
                Ok(json!({
                    "lat": r.get::<_, f64>(0)?,
                    "lon": r.get::<_, f64>(1)?,
                    "accuracy_m": r.get::<_, Option<f64>>(2)?,
                    "recorded_at": r.get::<_, i64>(3)?,
                }))
            },
        )?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    Ok(
        json!({ "device_id": device_id, "history": period, "retention_hours": retention / 3600, "items": items }),
    )
}

/// Обобщённые места: ячейки с числом посещений (хранятся долго, без маршрута).
pub fn places(node: &Arc<Node>, device_id: &str) -> AppResult<Value> {
    require_adult(node)?;
    if device_id.trim().is_empty() {
        return Err(AppError::bad_request("device_id is required"));
    }
    let conn = node.db.lock().expect("db lock");
    let mut stmt = conn.prepare(
        "SELECT cell, lat, lon, visits, first_seen, last_seen FROM location_places
         WHERE device_id = ?1 ORDER BY visits DESC, last_seen DESC LIMIT 100",
    )?;
    let rows = stmt.query_map(rusqlite::params![device_id], |r| {
        Ok(json!({
            "cell": r.get::<_, String>(0)?,
            "lat": r.get::<_, f64>(1)?,
            "lon": r.get::<_, f64>(2)?,
            "visits": r.get::<_, i64>(3)?,
            "first_seen": r.get::<_, i64>(4)?,
            "last_seen": r.get::<_, i64>(5)?,
        }))
    })?;
    let items = rows.collect::<Result<Vec<_>, _>>()?;
    Ok(json!({ "device_id": device_id, "items": items }))
}

/// «Найти устройство»: помечает запрос и отдаёт последнюю известную точку.
pub fn find_device(node: &Arc<Node>, device_id: &str) -> AppResult<Value> {
    require_adult(node)?;
    if device_id.trim().is_empty() {
        return Err(AppError::bad_request("device_id is required"));
    }
    let now = now_secs();
    let conn = node.db.lock().expect("db lock");
    let Some((enabled, _, _, _)) = share_row(&conn, device_id)? else {
        return Err(AppError::not_found("device does not share location"));
    };
    if !enabled {
        return Err(AppError::not_found("device does not share location"));
    }
    conn.execute(
        "UPDATE location_shares SET find_requested_at = ?1 WHERE device_id = ?2",
        rusqlite::params![now, device_id],
    )?;
    purge_expired(&conn, now)?;
    let point: Option<(f64, f64, Option<f64>, i64)> = conn
        .query_row(
            "SELECT lat, lon, accuracy_m, recorded_at FROM location_points
             WHERE device_id = ?1 ORDER BY recorded_at DESC, id DESC LIMIT 1",
            rusqlite::params![device_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .ok();
    Ok(json!({
        "device_id": device_id,
        "requested": true,
        "requested_at": now,
        "point": point.map(|(lat, lon, accuracy_m, recorded_at)| json!({
            "lat": lat, "lon": lon, "accuracy_m": accuracy_m, "recorded_at": recorded_at,
            "age_secs": (now - recorded_at).max(0),
        })),
    }))
}

pub fn settings(node: &Arc<Node>) -> Value {
    json!({
        "history": history_period(node),
        "retention_hours": retention_hours(node),
        "tls_enabled": crate::tls::is_enabled(node),
    })
}

pub fn set_settings(
    node: &Arc<Node>,
    history: Option<&str>,
    retention_hours_value: Option<i64>,
) -> AppResult<Value> {
    if let Some(h) = history {
        let h = validate_period(h)?;
        node.set_setting(HISTORY_SETTING, h)?;
    }
    if let Some(r) = retention_hours_value {
        let r = validate_retention_hours(r)?;
        node.set_setting(RETENTION_SETTING, &r.to_string())?;
    }
    let now = now_secs();
    let window = history_window_secs(&history_period(node));
    let device_id = node.identity().device_id;
    {
        let conn = node.db.lock().expect("db lock");
        purge_expired(&conn, now)?;
        if window == 0 {
            conn.execute(
                "DELETE FROM location_points WHERE device_id = ?1 AND id NOT IN
                 (SELECT id FROM location_points WHERE device_id = ?1 ORDER BY recorded_at DESC, id DESC LIMIT 1)",
                rusqlite::params![device_id],
            )?;
        } else {
            conn.execute(
                "DELETE FROM location_points WHERE device_id = ?1 AND recorded_at < ?2",
                rusqlite::params![device_id, now - window],
            )?;
        }
    }
    Ok(settings(node))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_windows_and_validation() {
        assert_eq!(history_window_secs("off"), 0);
        assert_eq!(history_window_secs("week"), 7 * 86400);
        assert_eq!(history_window_secs("month"), 30 * 86400);
        assert!(validate_period("day").is_err());
        assert_eq!(validate_retention_hours(1).unwrap(), 1);
        assert!(validate_retention_hours(0).is_err());
        assert!(validate_retention_hours(169).is_err());
    }

    #[test]
    fn point_and_cell_validation() {
        assert!(validate_point(50.45, 30.52, Some(15.0)).is_ok());
        assert!(validate_point(91.0, 30.0, None).is_err());
        assert!(validate_point(50.0, 181.0, None).is_err());
        assert!(validate_point(50.0, 30.0, Some(-1.0)).is_err());
        assert!(validate_point(f64::NAN, 30.0, None).is_err());
        assert_eq!(place_cell(50.4547, 30.5234), "50.45,30.52");
        assert_eq!(place_cell(50.456, 30.524), "50.46,30.52");
    }
}
