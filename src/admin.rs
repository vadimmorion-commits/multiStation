use axum::extract::{Query, State};
use axum::Json;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

use crate::db::Node;
use crate::error::{AppError, AppResult};

fn admin_role(node: &Node) -> String {
    node.get_setting("admin.role")
        .ok()
        .flatten()
        .unwrap_or_else(|| "owner".to_string())
}

fn require_owner(node: &Node) -> AppResult<()> {
    if admin_role(node) == "owner" {
        Ok(())
    } else {
        Err(AppError::new(
            axum::http::StatusCode::FORBIDDEN,
            "требуется роль Owner",
        ))
    }
}

fn audit(node: &Node, action: &str, details: &str) {
    let role = admin_role(node);
    let conn = node.db.lock().expect("db lock");
    let _ = conn.execute(
        "INSERT INTO admin_audit(actor, action, details) VALUES(?1, ?2, ?3)",
        rusqlite::params![role, action, details],
    );
}

fn count(node: &Node, sql: &str) -> i64 {
    let conn = node.db.lock().expect("db lock");
    conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0)
}

fn flag(node: &Node, key: &str) -> bool {
    node.get_setting(key)
        .ok()
        .flatten()
        .map(|v| v == "on")
        .unwrap_or(false)
}

pub async fn overview(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let devices = count(&node, "SELECT COUNT(*) FROM devices");
    let active_devices = count(
        &node,
        "SELECT COUNT(*) FROM devices WHERE status != 'revoked'",
    );
    let accounts = count(&node, "SELECT COUNT(*) FROM accounts");
    let groups = count(&node, "SELECT COUNT(*) FROM groups");
    let chats = count(&node, "SELECT COUNT(*) FROM conversations");
    let messages = count(&node, "SELECT COUNT(*) FROM messages");
    let files = count(&node, "SELECT COUNT(*) FROM files");
    let feedback_new = count(&node, "SELECT COUNT(*) FROM feedback WHERE status='new'");
    let exempt = count(
        &node,
        "SELECT COUNT(*) FROM entitlements WHERE kind='ads_disabled'",
    );
    let ops = count(
        &node,
        "SELECT COALESCE(SUM(count), 0) FROM analytics_events",
    );
    Ok(Json(json!({
        "role": admin_role(&node),
        "service": {
            "node_name": node.node_name,
            "version": env!("CARGO_PKG_VERSION"),
            "maintenance_message": node.get_setting("public.maintenance_message").ok().flatten().unwrap_or_default(),
        },
        "counts": {
            "devices": devices,
            "active_devices": active_devices,
            "accounts": accounts,
            "groups": groups,
            "chats": chats,
            "messages": messages,
            "files": files,
            "feedback_new": feedback_new,
        },
        "ads": {
            "global_enabled": flag(&node, "ads.global_enabled"),
            "exemptions": exempt,
        },
        "analytics": {
            "enabled": flag(&node, "integrations.analytics"),
            "events_total": ops,
        },
        "modules": module_usage(&node),
    })))
}

fn module_usage(node: &Node) -> Vec<Value> {
    let conn = node.db.lock().expect("db lock");
    let mut out = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT module, SUM(count) AS total FROM analytics_events GROUP BY module ORDER BY total DESC",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        }) {
            for (module, total) in rows.flatten() {
                out.push(json!({"module": module, "count": total}));
            }
        }
    }
    out
}

pub async fn users(
    State(node): State<Arc<Node>>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let needle = q.get("q").cloned().unwrap_or_default();
    let like = format!("%{}%", needle);
    let conn = node.db.lock().expect("db lock");
    let mut out = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT d.device_id, d.name, d.status, d.network_id,
                EXISTS(SELECT 1 FROM entitlements e WHERE e.subject=d.device_id AND e.kind='ads_disabled')
         FROM devices d
         WHERE d.name LIKE ?1 OR d.device_id LIKE ?1
         ORDER BY d.name LIMIT 100",
    ) {
        if let Ok(rows) = stmt.query_map([&like], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, bool>(4)?,
            ))
        }) {
            for (device_id, name, status, network_id, ads_disabled) in rows.flatten() {
                out.push(json!({
                    "device_id": device_id,
                    "name": name,
                    "status": status,
                    "network_id": network_id,
                    "ads_disabled": ads_disabled,
                }));
            }
        }
    }
    Ok(Json(json!({"users": out})))
}

pub async fn groups(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = node.db.lock().expect("db lock");
    let mut out = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT g.group_id, g.name, g.created_at,
                (SELECT COUNT(*) FROM group_members m WHERE m.group_id=g.group_id),
                EXISTS(SELECT 1 FROM entitlements e WHERE e.subject=g.group_id AND e.kind='ads_disabled')
         FROM groups g ORDER BY g.created_at DESC",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, bool>(4)?,
            ))
        }) {
            for (group_id, name, created_at, members, ads_disabled) in rows.flatten() {
                out.push(json!({
                    "group_id": group_id,
                    "name": name,
                    "created_at": created_at,
                    "members": members,
                    "ads_disabled": ads_disabled,
                }));
            }
        }
    }
    Ok(Json(json!({"groups": out})))
}

pub async fn create_group(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_owner(&node)?;
    let name = body
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    if name.is_empty() {
        return Err(AppError::bad_request("укажите название группы"));
    }
    let group_id = format!("grp_{}", crate::crypto::random_token());
    {
        let conn = node.db.lock().expect("db lock");
        conn.execute(
            "INSERT INTO groups(group_id, name) VALUES(?1, ?2)",
            rusqlite::params![group_id, name],
        )?;
    }
    audit(&node, "group_create", &format!("{group_id} {name}"));
    Ok(Json(json!({"group_id": group_id})))
}

pub async fn ads_global(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_owner(&node)?;
    let enabled = body
        .get("enabled")
        .and_then(Value::as_bool)
        .ok_or_else(|| AppError::bad_request("нужно поле enabled"))?;
    node.set_setting("ads.global_enabled", if enabled { "on" } else { "off" })?;
    audit(&node, "ads_global", if enabled { "on" } else { "off" });
    Ok(Json(json!({"global_enabled": enabled})))
}

pub async fn ads_exempt(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_owner(&node)?;
    let subject = body
        .get("subject")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let disabled = body
        .get("disabled")
        .and_then(Value::as_bool)
        .ok_or_else(|| AppError::bad_request("нужно поле disabled"))?;
    if subject.is_empty() {
        return Err(AppError::bad_request("нужно поле subject"));
    }
    {
        let conn = node.db.lock().expect("db lock");
        if disabled {
            conn.execute(
                "INSERT INTO entitlements(subject, kind, source) VALUES(?1, 'ads_disabled', 'local')
                 ON CONFLICT(subject, kind) DO UPDATE SET source='local'",
                rusqlite::params![subject],
            )?;
        } else {
            conn.execute(
                "DELETE FROM entitlements WHERE subject=?1 AND kind='ads_disabled'",
                rusqlite::params![subject],
            )?;
        }
    }
    audit(
        &node,
        "ads_exempt",
        &format!("{subject} {}", if disabled { "on" } else { "off" }),
    );
    Ok(Json(json!({"subject": subject, "ads_disabled": disabled})))
}

pub async fn feedback_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = node.db.lock().expect("db lock");
    let mut out = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT id, category, body, contact, status, reply, created_at FROM feedback ORDER BY created_at DESC LIMIT 200",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "category": r.get::<_, String>(1)?,
                "body": r.get::<_, String>(2)?,
                "contact": r.get::<_, String>(3)?,
                "status": r.get::<_, String>(4)?,
                "reply": r.get::<_, String>(5)?,
                "created_at": r.get::<_, String>(6)?,
            }))
        }) {
            out.extend(rows.flatten());
        }
    }
    Ok(Json(json!({"feedback": out})))
}

pub async fn feedback_create(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let category = body
        .get("category")
        .and_then(Value::as_str)
        .unwrap_or("other")
        .to_string();
    let text = body
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();
    if text.is_empty() {
        return Err(AppError::bad_request("пустое сообщение"));
    }
    let contact = body
        .get("contact")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let id = format!("fb_{}", crate::crypto::random_token());
    {
        let conn = node.db.lock().expect("db lock");
        conn.execute(
            "INSERT INTO feedback(id, category, body, contact) VALUES(?1, ?2, ?3, ?4)",
            rusqlite::params![id, category, text, contact],
        )?;
    }
    Ok(Json(json!({"id": id})))
}

pub async fn feedback_update(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let id = body
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let status = body.get("status").and_then(Value::as_str);
    let reply = body.get("reply").and_then(Value::as_str);
    if id.is_empty() || (status.is_none() && reply.is_none()) {
        return Err(AppError::bad_request("нужны id и status или reply"));
    }
    {
        let conn = node.db.lock().expect("db lock");
        if let Some(status) = status {
            conn.execute(
                "UPDATE feedback SET status=?1, updated_at=datetime('now') WHERE id=?2",
                rusqlite::params![status, id],
            )?;
        }
        if let Some(reply) = reply {
            conn.execute(
                "UPDATE feedback SET reply=?1, status='answered', updated_at=datetime('now') WHERE id=?2",
                rusqlite::params![reply, id],
            )?;
        }
    }
    audit(
        &node,
        "feedback_update",
        &format!("{id} status={:?}", status),
    );
    Ok(Json(json!({"ok": true})))
}

pub async fn analytics_ingest(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let events = body
        .get("events")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let today = today_utc();
    {
        let conn = node.db.lock().expect("db lock");
        for ev in events {
            let module = ev.get("module").and_then(Value::as_str).unwrap_or("");
            let kind = ev.get("kind").and_then(Value::as_str).unwrap_or("open");
            // Только обезличенные имена модулей из фиксированного списка.
            if ![
                "chats", "files", "media", "projects", "calendar", "calls", "sync",
            ]
            .contains(&module)
            {
                continue;
            }
            conn.execute(
                "INSERT INTO analytics_events(event_day, module, kind, count) VALUES(?1, ?2, ?3, 1)
                 ON CONFLICT(event_day, module, kind) DO UPDATE SET count = count + 1",
                rusqlite::params![today, module, kind],
            )?;
        }
    }
    Ok(Json(json!({"ok": true})))
}

fn today_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = secs / 86400;
    // Гражданская дата из числа дней (алгоритм Говарда Хиннанта).
    let z = days as i64 + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

pub async fn analytics_summary(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = node.db.lock().expect("db lock");
    let mut daily = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT event_day, SUM(count) AS total FROM analytics_events GROUP BY event_day ORDER BY event_day DESC LIMIT 30",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok(json!({"day": r.get::<_, String>(0)?, "total": r.get::<_, i64>(1)?}))
        }) {
            daily.extend(rows.flatten());
        }
    }
    drop(conn);
    // Порог приватности: не показываем срезы меньше 10 установок.
    let active = count(&node, "SELECT COUNT(*) FROM devices");
    let suppressed = active < 10;
    let regions = if suppressed {
        Vec::new()
    } else {
        region_stats(&node)
    };
    let families = family_stats(&node);
    let ads = ad_stats(&node);
    Ok(Json(json!({
        "daily": if suppressed { Vec::new() } else { daily.clone() },
        "modules": if suppressed { Vec::new() } else { module_usage(&node) },
        "regions": regions,
        "families": families,
        "ads": if suppressed { json!(null) } else { ads },
        "suppressed": suppressed,
        "threshold": 10,
        "monthly": crate::analytics::monthly_summary(
            &node,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0),
        ),
    })))
}

fn region_stats(node: &Node) -> Vec<Value> {
    let conn = node.db.lock().expect("db lock");
    let mut out = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT r.country, r.region, COUNT(*) FROM device_regions r
         JOIN devices d ON d.device_id = r.device_id AND d.status != 'revoked'
         GROUP BY r.country, r.region ORDER BY COUNT(*) DESC",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok(json!({
                "country": r.get::<_, String>(0)?,
                "region": r.get::<_, String>(1)?,
                "devices": r.get::<_, i64>(2)?,
            }))
        }) {
            out.extend(rows.flatten());
        }
    }
    out
}

fn family_stats(node: &Node) -> Value {
    let conn = node.db.lock().expect("db lock");
    let mut groups = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT g.group_id, g.name,
                (SELECT COUNT(*) FROM group_members m WHERE m.group_id = g.group_id)
         FROM groups g ORDER BY g.created_at",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok(json!({
                "group_id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "members": r.get::<_, i64>(2)?,
            }))
        }) {
            groups.extend(rows.flatten());
        }
    }
    let devices = conn
        .query_row(
            "SELECT COUNT(*) FROM devices WHERE status != 'revoked'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0);
    let in_groups = conn
        .query_row(
            "SELECT COUNT(DISTINCT m.device_id) FROM group_members m
             JOIN groups g ON g.group_id = m.group_id
             JOIN devices d ON d.device_id = m.device_id AND d.status != 'revoked'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0);
    let grouped = groups.len();
    json!({
        "groups_total": grouped,
        "devices_total": devices,
        "devices_in_groups": in_groups,
        "devices_without_group": devices - in_groups,
        "groups": groups,
    })
}

fn ad_stats(node: &Node) -> Value {
    let conn = node.db.lock().expect("db lock");
    let mut by_campaign: Vec<Value> = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT campaign_id,
                COALESCE(SUM(CASE WHEN kind='impression' THEN count ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN kind='click' THEN count ELSE 0 END), 0)
         FROM ad_stats GROUP BY campaign_id ORDER BY campaign_id",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            let impressions: i64 = r.get(1)?;
            let clicks: i64 = r.get(2)?;
            let ctr = if impressions > 0 {
                clicks as f64 / impressions as f64
            } else {
                0.0
            };
            Ok(json!({
                "campaign_id": r.get::<_, String>(0)?,
                "impressions": impressions,
                "clicks": clicks,
                "ctr": ctr,
            }))
        }) {
            by_campaign.extend(rows.flatten());
        }
    }
    json!({"by_campaign": by_campaign})
}

pub async fn region_get(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let device_id = node.identity().device_id;
    let conn = node.db.lock().expect("db lock");
    let row = conn
        .query_row(
            "SELECT country, region FROM device_regions WHERE device_id=?1",
            rusqlite::params![device_id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .ok();
    Ok(Json(json!({
        "device_id": device_id,
        "country": row.as_ref().map(|r| r.0.clone()).unwrap_or_default(),
        "region": row.as_ref().map(|r| r.1.clone()).unwrap_or_default(),
    })))
}

pub async fn region_set(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let country = body
        .get("country")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_uppercase();
    let region = body
        .get("region")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if country.chars().count() > 2 && !country.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err(AppError::bad_request(
            "country: двухбуквенный код ISO 3166-1",
        ));
    }
    if country.len() > 2 || region.chars().count() > 64 {
        return Err(AppError::bad_request("слишком длинное значение"));
    }
    let device_id = node.identity().device_id;
    {
        let conn = node.db.lock().expect("db lock");
        conn.execute(
            "INSERT INTO device_regions(device_id, country, region) VALUES(?1, ?2, ?3)
             ON CONFLICT(device_id) DO UPDATE SET country=excluded.country, region=excluded.region, updated_at=datetime('now')",
            rusqlite::params![device_id, country, region],
        )?;
    }
    Ok(Json(
        json!({"device_id": device_id, "country": country, "region": region}),
    ))
}

pub async fn ad_event(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let campaign_id = body
        .get("campaign_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let kind = body.get("kind").and_then(Value::as_str).unwrap_or("");
    if campaign_id.is_empty() || campaign_id.len() > 64 {
        return Err(AppError::bad_request("нужно поле campaign_id"));
    }
    if !["impression", "click"].contains(&kind) {
        return Err(AppError::bad_request("kind: impression или click"));
    }
    let today = today_utc();
    {
        let conn = node.db.lock().expect("db lock");
        conn.execute(
            "INSERT INTO ad_stats(event_day, campaign_id, kind, count) VALUES(?1, ?2, ?3, 1)
             ON CONFLICT(event_day, campaign_id, kind) DO UPDATE SET count = count + 1",
            rusqlite::params![today, campaign_id, kind],
        )?;
    }
    Ok(Json(json!({"ok": true})))
}

pub async fn audit_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = node.db.lock().expect("db lock");
    let mut out = Vec::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT actor, action, details, created_at FROM admin_audit ORDER BY id DESC LIMIT 200",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok(json!({
                "actor": r.get::<_, String>(0)?,
                "action": r.get::<_, String>(1)?,
                "details": r.get::<_, String>(2)?,
                "created_at": r.get::<_, String>(3)?,
            }))
        }) {
            out.extend(rows.flatten());
        }
    }
    Ok(Json(json!({"audit": out})))
}

pub async fn settings_get(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    Ok(Json(json!({
        "role": admin_role(&node),
        "maintenance_message": node.get_setting("public.maintenance_message").ok().flatten().unwrap_or_default(),
        "min_client_version": node.get_setting("public.min_client_version").ok().flatten().unwrap_or_default(),
        "analytics_enabled": flag(&node, "integrations.analytics"),
        "allowed_origin": node.get_setting("admin.allowed_origin").ok().flatten().unwrap_or_default(),
    })))
}

pub async fn settings_set(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_owner(&node)?;
    if let Some(v) = body.get("maintenance_message").and_then(Value::as_str) {
        node.set_setting("public.maintenance_message", v)?;
    }
    if let Some(v) = body.get("min_client_version").and_then(Value::as_str) {
        node.set_setting("public.min_client_version", v)?;
    }
    if let Some(v) = body.get("analytics_enabled").and_then(Value::as_bool) {
        node.set_setting("integrations.analytics", if v { "on" } else { "off" })?;
    }
    if let Some(v) = body.get("allowed_origin").and_then(Value::as_str) {
        let v = v.trim();
        if !v.is_empty() && !v.starts_with("http://") && !v.starts_with("https://") {
            return Err(AppError::bad_request(
                "allowed_origin должен начинаться с http:// или https://",
            ));
        }
        node.set_setting("admin.allowed_origin", v)?;
    }
    if let Some(role) = body.get("role").and_then(Value::as_str) {
        if !["owner", "support"].contains(&role) {
            return Err(AppError::bad_request("роль: owner или support"));
        }
        node.set_setting("admin.role", role)?;
    }
    audit(&node, "settings_set", &body.to_string());
    settings_get(State(node)).await
}
