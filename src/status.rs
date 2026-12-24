//! Статус релизов: подписанный владельцем файл «какая версия последняя и какие отозваны».
//! Подпись та же, что у релиза; узел хранит последний проверенный статус в кэше и передаёт его
//! другим узлам, поэтому блокировка одного канала (Cloudflare, GitHub) отзыв не останавливает.
//! Недоступность статуса или устаревший кэш НИЧЕГО не блокируют: показывается «статус неизвестен».
//! Отозванную версию программа предупреждает и не позволяет установить заново.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use crate::update::CURRENT_VERSION;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

pub const STATUS_FILE: &str = "release-status.json";
pub const STATUS_SIG_FILE: &str = "release-status.sig.json";
const LIMIT: usize = 64 * 1024;
const REFRESH_EVERY_SECS: i64 = 6 * 3600;
const LAST_REFRESH_SETTING: &str = "release_status_checked_at";
const SOURCE_SETTING: &str = "release_status_source";

fn now() -> i64 {
    crate::crypto::now_unix()
}

#[derive(Clone, Debug)]
pub struct Status {
    pub issued_at: i64,
    pub valid_until: i64,
    pub latest: String,
    pub revoked: Vec<String>,
    pub message: String,
}

fn norm(v: &str) -> String {
    v.trim().trim_start_matches('v').to_string()
}

fn cache_dir(node: &Node) -> PathBuf {
    node.data_dir.join("update").join("status")
}

/// Проверяет подпись и разбирает статус. Статус из будущего (больше суток) отклоняется.
pub fn parse_verified(bytes: &[u8], sig: &[u8]) -> AppResult<Status> {
    if bytes.len() > LIMIT || sig.len() > LIMIT {
        return Err(AppError::bad_request("status file is too large"));
    }
    let sigs: Value = serde_json::from_slice(sig)
        .map_err(|_| AppError::forbidden("status signature is malformed"))?;
    let keys = crate::update_share::trusted_keys();
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    if !crate::release::verify_manifest(bytes, &sigs, &refs, crate::release::REQUIRED_SIGNATURES) {
        return Err(AppError::forbidden("status signature is not valid"));
    }
    let v: Value = serde_json::from_slice(bytes)
        .map_err(|_| AppError::forbidden("status file is malformed"))?;
    let issued_at = v["issued_at"]
        .as_i64()
        .ok_or_else(|| AppError::forbidden("status has no issue time"))?;
    let valid_until = v["valid_until"].as_i64().unwrap_or(0);
    if issued_at > now() + 86400 {
        return Err(AppError::forbidden("status is dated in the future"));
    }
    Ok(Status {
        issued_at,
        valid_until,
        latest: norm(v["latest"].as_str().unwrap_or("")),
        revoked: v["revoked"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str()).map(norm).collect())
            .unwrap_or_default(),
        message: v["message"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(300)
            .collect(),
    })
}

fn load_cached(node: &Node) -> Option<(Status, Vec<u8>, Vec<u8>)> {
    let d = cache_dir(node);
    let (b, s) = (
        std::fs::read(d.join(STATUS_FILE)).ok()?,
        std::fs::read(d.join(STATUS_SIG_FILE)).ok()?,
    );
    let st = parse_verified(&b, &s).ok()?;
    Some((st, b, s))
}

/// Принимает статус, если подпись верна и он свежее сохранённого. `Ok(true)` — принят.
pub fn adopt(node: &Arc<Node>, bytes: &[u8], sig: &[u8], source: &str) -> AppResult<bool> {
    let st = parse_verified(bytes, sig)?;
    let was_revoked = is_revoked_in(load_cached(node).as_ref().map(|c| &c.0), CURRENT_VERSION);
    if let Some((old, _, _)) = load_cached(node) {
        if old.issued_at >= st.issued_at {
            return Ok(false);
        }
    }
    let d = cache_dir(node);
    std::fs::create_dir_all(&d).map_err(|e| AppError::internal(format!("status dir: {e}")))?;
    std::fs::write(d.join(STATUS_FILE), bytes)
        .map_err(|e| AppError::internal(format!("status write: {e}")))?;
    std::fs::write(d.join(STATUS_SIG_FILE), sig)
        .map_err(|e| AppError::internal(format!("status write: {e}")))?;
    let _ = node.set_setting(SOURCE_SETTING, source);
    if is_revoked_in(Some(&st), CURRENT_VERSION) && !was_revoked {
        crate::applog::important(
            node,
            "warn",
            "release",
            "Установленная версия отозвана владельцем",
            &st.message,
        );
        let _ = crate::notifications::emit(
            node,
            "security",
            "Эта версия программы отозвана",
            &st.message,
            None,
        );
    }
    Ok(true)
}

fn is_revoked_in(st: Option<&Status>, version: &str) -> bool {
    let v = norm(version);
    st.map(|s| s.revoked.contains(&v)).unwrap_or(false)
}

/// Подписанная версия, которую владелец отозвал, не устанавливается, даже если подпись верна.
pub fn check_not_revoked(node: &Node, version: &str) -> AppResult<()> {
    if is_revoked_in(load_cached(node).as_ref().map(|c| &c.0), version) {
        return Err(AppError::forbidden(
            "this release was revoked by its owner and cannot be installed",
        ));
    }
    Ok(())
}

/// Текущее состояние: ok / revoked / stale (кэш устарел) / unknown (не проверялся).
pub fn current(node: &Node) -> Value {
    let checked: Option<i64> = node
        .get_setting(LAST_REFRESH_SETTING)
        .ok()
        .flatten()
        .and_then(|v| v.parse().ok());
    let source = node.get_setting(SOURCE_SETTING).ok().flatten();
    let Some((st, _, _)) = load_cached(node) else {
        return json!({ "state": "unknown", "current": CURRENT_VERSION, "checked_at": checked });
    };
    let revoked = is_revoked_in(Some(&st), CURRENT_VERSION);
    let stale = st.valid_until > 0 && st.valid_until < now();
    let state = if revoked {
        "revoked"
    } else if stale {
        "stale"
    } else {
        "ok"
    };
    json!({
        "state": state, "current": CURRENT_VERSION, "latest": st.latest, "revoked_versions": st.revoked,
        "message": st.message, "issued_at": st.issued_at, "valid_until": st.valid_until,
        "update_available": !st.latest.is_empty() && crate::update::is_newer(&st.latest, CURRENT_VERSION),
        "checked_at": checked, "source": source,
    })
}

/// Опрашивает зеркала, устройства семьи и контакты; принимает самый свежий проверенный статус.
pub async fn refresh(node: &Arc<Node>) -> Value {
    let _ = node.set_setting(LAST_REFRESH_SETTING, &now().to_string());
    let mut found: Vec<(Vec<u8>, Vec<u8>, String)> = Vec::new();
    // 1. Зеркала (и GitHub): файлы статуса лежат рядом с релизом.
    let client = node.http.clone();
    let list = crate::mirrors::sources(node);
    let fetched = futures_util::future::join_all(list.iter().map(|base| {
        let client = client.clone();
        let base = base.clone();
        async move {
            let b =
                crate::mirrors::get_limited(&client, format!("{base}/{STATUS_FILE}"), LIMIT, 10)
                    .await;
            let s = crate::mirrors::get_limited(
                &client,
                format!("{base}/{STATUS_SIG_FILE}"),
                LIMIT,
                10,
            )
            .await;
            match (b, s) {
                (Ok(b), Ok(s)) => Some((b, s, base)),
                _ => None,
            }
        }
    }))
    .await;
    found.extend(fetched.into_iter().flatten());
    // 2. Устройства семьи.
    for (addr, name) in crate::update_share::family_addresses(node) {
        if let Ok(resp) =
            crate::update_share::device_get(node, &addr, "/api/peer/update/status").await
        {
            let v: Value = resp.json().await.unwrap_or_else(|_| json!({}));
            if let (Some(b), Some(s)) = (v["status"].as_str(), v["signature"].as_str()) {
                found.push((
                    b.as_bytes().to_vec(),
                    s.as_bytes().to_vec(),
                    format!("device:{name}"),
                ));
            }
        }
    }
    // 3. Контакты-друзья.
    found.extend(crate::contacts::status_from_contacts(node).await);
    let mut adopted = 0;
    for (b, s, src) in found {
        if let Ok(true) = adopt(node, &b, &s, &src) {
            adopted += 1;
        }
    }
    let mut out = current(node);
    out["adopted"] = json!(adopted);
    out
}

/// Фоновая проверка: не чаще раза в 6 часов; ошибки и недоступность ничего не ломают.
pub async fn refresh_if_due(node: &Arc<Node>) {
    let last: i64 = node
        .get_setting(LAST_REFRESH_SETTING)
        .ok()
        .flatten()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if now() - last >= REFRESH_EVERY_SECS {
        let _ = refresh(node).await;
    }
}

/// Файлы статуса для передачи другим узлам (если они разрешены настройкой раздачи).
pub fn cached_pair(node: &Node) -> Option<(String, String)> {
    let (_, b, s) = load_cached(node)?;
    Some((String::from_utf8(b).ok()?, String::from_utf8(s).ok()?))
}

// ---------- API ----------

pub async fn status_get(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(current(&node))
}

pub async fn status_refresh(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    crate::update::require_adult_for_update(&node)?;
    Ok(Json(refresh(&node).await))
}

pub async fn peer_status(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    crate::sync::verify_peer_request(&node, &headers, "GET", "/api/peer/update/status", &[])?;
    if !crate::update_share::family_enabled(&node) {
        return Err(AppError::forbidden("this device does not share updates"));
    }
    let (b, s) = cached_pair(&node).ok_or_else(|| AppError::not_found("no release status yet"))?;
    Ok(Json(json!({ "status": b, "signature": s })))
}

// ---------- Подпись статуса (для владельца) ----------

/// Команда `dpp release-status`: подписанный файл статуса для публикации рядом с релизом.
pub fn sign_status(
    latest: &str,
    revoked: &[String],
    valid_days: i64,
    message: &str,
    key_file: &std::path::Path,
    out_dir: &std::path::Path,
) -> AppResult<()> {
    if !(1..=365).contains(&valid_days) {
        return Err(AppError::bad_request("valid-days must be 1..365"));
    }
    let seed = std::fs::read_to_string(key_file)?;
    let t = now();
    let body = serde_json::to_vec_pretty(&json!({
        "issued_at": t,
        "valid_until": t + valid_days * 86400,
        "latest": norm(latest),
        "revoked": revoked.iter().map(|v| norm(v)).collect::<Vec<_>>(),
        "message": message,
    }))
    .map_err(|e| AppError::internal(e.to_string()))?;
    let sig = crate::release::sign_manifest(&body, &seed)?;
    std::fs::write(out_dir.join(STATUS_FILE), &body)?;
    std::fs::write(
        out_dir.join(STATUS_SIG_FILE),
        serde_json::to_vec_pretty(&json!({ "signatures": [sig] })).unwrap_or_default(),
    )?;
    Ok(())
}
