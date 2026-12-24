use crate::crypto;
use crate::error::{AppError, AppResult};
use rusqlite::{params, Connection};
use serde_json::json;

pub const SCOPES: &[&str] = &["messenger", "media", "disks", "remote_control"];

fn is_member(conn: &Connection, network_id: &str, device_id: &str) -> bool {
    let by_membership: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM group_members WHERE group_id = ?1 AND device_id = ?2 AND status = 'active'",
            params![network_id, device_id],
            |r| r.get(0),
        )
        .ok();
    if by_membership.is_some() {
        return true;
    }
    let by_device: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM devices WHERE network_id = ?1 AND device_id = ?2 AND status = 'active'",
            params![network_id, device_id],
            |r| r.get(0),
        )
        .ok();
    by_device.is_some()
}

/// Может ли `peer_device` выполнять `action` в области `scope` на этом узле.
/// Участник группы имеет права по умолчанию; удалённое управление — только по явной выдаче.
pub fn check_grant(
    conn: &Connection,
    network_id: &str,
    grantee_device: &str,
    scope: &str,
    action: &str,
) -> bool {
    if scope != "remote_control" && is_member(conn, network_id, grantee_device) {
        return true;
    }
    let now = crypto::now_rfc3339();
    let sql = "SELECT perms, expires_at FROM grants \
               WHERE network_id = ?1 AND status = 'active' AND scope = ?2 \
                 AND (grantee_device = ?3 OR grantee_group IN \
                      (SELECT group_id FROM group_members WHERE device_id = ?3 AND status = 'active'))";
    let stmt_perms = conn
        .query_row(sql, params![network_id, scope, grantee_device], |row| {
            let perms: String = row.get(0)?;
            let expires: Option<String> = row.get(1)?;
            Ok((perms, expires))
        })
        .ok();
    match stmt_perms {
        Some((perms, expires_at)) => {
            if let Some(exp) = expires_at {
                if exp <= now {
                    return false;
                }
            }
            perms
                .split(',')
                .any(|p| p.trim() == action || p.trim() == "admin")
        }
        None => false,
    }
}

pub fn require_grant(
    conn: &Connection,
    network_id: &str,
    grantee_device: &str,
    scope: &str,
    action: &str,
) -> AppResult<()> {
    if check_grant(conn, network_id, grantee_device, scope, action) {
        Ok(())
    } else {
        Err(AppError::forbidden("нет выданного права на эту операцию"))
    }
}

/// Локальный псевдоним устройства (виден только владельцу записи).
pub fn set_alias(conn: &Connection, owner: &str, device: &str, alias: &str) -> AppResult<()> {
    conn.execute(
        "INSERT INTO device_aliases (owner_device_id, device_id, alias) VALUES (?1, ?2, ?3) \
         ON CONFLICT(owner_device_id, device_id) DO UPDATE SET alias = excluded.alias",
        params![owner, device, alias],
    )?;
    Ok(())
}

pub fn list_aliases(conn: &Connection, owner: &str) -> AppResult<Vec<(String, String)>> {
    let mut stmt = conn.prepare(
        "SELECT device_id, alias FROM device_aliases WHERE owner_device_id = ?1 ORDER BY alias",
    )?;
    let rows = stmt
        .query_map(params![owner], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[allow(clippy::too_many_arguments)]
pub fn create_grant(
    conn: &Connection,
    network_id: &str,
    granted_by: &str,
    grantee_device: Option<&str>,
    grantee_group: Option<&str>,
    scope: &str,
    perms: &str,
    expires_at: Option<&str>,
) -> AppResult<serde_json::Value> {
    if !SCOPES.contains(&scope) {
        return Err(AppError::bad_request(format!(
            "неизвестная область доступа: {scope}"
        )));
    }
    if grantee_device.is_none() && grantee_group.is_none() {
        return Err(AppError::bad_request(
            "нужен получатель: устройство или группа",
        ));
    }
    let grant_id = format!("grant_{}", crypto::random_token());
    conn.execute(
        "INSERT INTO grants (grant_id, network_id, granted_by, grantee_device, grantee_group, \
         scope, perms, expires_at, status, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'active', ?9)",
        params![
            grant_id,
            network_id,
            granted_by,
            grantee_device,
            grantee_group,
            scope,
            perms,
            expires_at,
            crypto::now_rfc3339()
        ],
    )?;
    Ok(json!({ "grant_id": grant_id }))
}

pub fn revoke_grant(conn: &Connection, grant_id: &str, by_device: &str) -> AppResult<()> {
    let n = conn.execute(
        "UPDATE grants SET status = 'revoked' WHERE grant_id = ?1 AND granted_by = ?2",
        params![grant_id, by_device],
    )?;
    if n == 0 {
        return Err(AppError::not_found("выдача не найдена или не ваша"));
    }
    Ok(())
}

pub fn list_grants(conn: &Connection, network_id: &str) -> AppResult<Vec<serde_json::Value>> {
    let mut stmt = conn.prepare(
        "SELECT grant_id, granted_by, grantee_device, grantee_group, scope, perms, expires_at, status, created_at \
         FROM grants WHERE network_id = ?1 ORDER BY created_at DESC",
    )?;
    let rows = stmt
        .query_map(params![network_id], |r| {
            Ok(json!({
                "grant_id": r.get::<_, String>(0)?,
                "granted_by": r.get::<_, String>(1)?,
                "grantee_device": r.get::<_, Option<String>>(2)?,
                "grantee_group": r.get::<_, Option<String>>(3)?,
                "scope": r.get::<_, String>(4)?,
                "perms": r.get::<_, String>(5)?,
                "expires_at": r.get::<_, Option<String>>(6)?,
                "status": r.get::<_, String>(7)?,
                "created_at": r.get::<_, String>(8)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}
