//! Раздача обновлений между узлами: узел, у которого есть проверенный релиз, отдаёт
//! программу, манифест и подпись устройствам своей семьи и контактам-друзьям.
//! Получатель сам проверяет подпись владельца, поэтому узел-источник не обязан
//! быть доверенным: подделать релиз он не может, максимум не отдать его.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use crate::update::{staged_dir, verify_staged_with, CURRENT_VERSION};
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::params;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

pub const SHARE_FAMILY_SETTING: &str = "update_share_family";
pub const SHARE_CONTACTS_SETTING: &str = "update_share_contacts";
const KINDS: [&str; 3] = ["manifest", "signature", "asset"];
const PEER_TIMEOUT_SECS: u64 = 6;

#[cfg(debug_assertions)]
static EXTRA_TRUSTED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Только для тестов и отладочных сборок: дополнительный доверенный ключ (в релизной сборке недоступен).
#[cfg(debug_assertions)]
pub fn add_test_trusted_key(public_key: &str) {
    EXTRA_TRUSTED
        .lock()
        .expect("trusted lock")
        .push(public_key.to_string());
}

/// Ключи, которым доверяет проверка релиза: официальные (и тестовые в отладочной сборке).
pub fn trusted_keys() -> Vec<String> {
    #[allow(unused_mut)] // дописываются только в dev-unofficial
    let mut keys: Vec<String> = crate::release::OFFICIAL_PUBLIC_KEYS
        .iter()
        .map(|k| k.to_string())
        .collect();
    #[cfg(debug_assertions)]
    keys.extend(EXTRA_TRUSTED.lock().expect("trusted lock").iter().cloned());
    keys
}

fn verify_staged_trusted(dir: &std::path::Path) -> AppResult<crate::update::StagedRelease> {
    let keys = trusted_keys();
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    verify_staged_with(
        dir,
        CURRENT_VERSION,
        &refs,
        crate::release::REQUIRED_SIGNATURES,
    )
}

fn setting_on(node: &Node, key: &str) -> bool {
    node.get_setting(key).ok().flatten().as_deref() != Some("false")
}

pub fn family_enabled(node: &Node) -> bool {
    setting_on(node, SHARE_FAMILY_SETTING)
}

pub fn contacts_enabled(node: &Node) -> bool {
    setting_on(node, SHARE_CONTACTS_SETTING)
}

// ---------- Что узел может отдать ----------

pub struct Bundle {
    pub version: String,
    pub asset_name: String,
    pub asset: Vec<u8>,
    pub manifest: Vec<u8>,
    pub signature: Vec<u8>,
}

impl Bundle {
    fn part(&self, kind: &str) -> Option<&Vec<u8>> {
        match kind {
            "asset" => Some(&self.asset),
            "manifest" => Some(&self.manifest),
            "signature" => Some(&self.signature),
            _ => None,
        }
    }
}

/// Релиз, который узел может раздавать: уже полученный и проверенный (ждёт установки) либо установленный
/// официальный. Узел без подписанного релиза (сборка из исходников) ничего не отдаёт.
pub fn available_bundle(node: &Node) -> Option<Bundle> {
    let dir = staged_dir(node);
    if let Ok(rel) = verify_staged_trusted(&dir) {
        return Some(Bundle {
            version: rel.version,
            asset_name: rel.asset_name,
            asset: rel.bytes,
            manifest: rel.manifest,
            signature: std::fs::read(dir.join("signature")).ok()?,
        });
    }
    installed_bundle(node)
}

fn installed_bundle(node: &Node) -> Option<Bundle> {
    #[cfg(target_os = "android")]
    let exe = PathBuf::from(crate::android::apk_path()?);
    #[cfg(not(target_os = "android"))]
    let exe = std::env::current_exe().ok()?;
    let mut dirs: Vec<PathBuf> = exe
        .parent()
        .map(|p| vec![p.to_path_buf()])
        .unwrap_or_default();
    dirs.push(node.data_dir.join("update").join("trusted"));
    let keys = trusted_keys();
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    for d in dirs {
        let (Ok(manifest), Ok(sig_raw)) = (
            std::fs::read(d.join(crate::release::MANIFEST_FILE)),
            std::fs::read(d.join(crate::release::SIGNATURE_FILE)),
        ) else {
            continue;
        };
        let Ok(sigs) = serde_json::from_slice::<Value>(&sig_raw) else {
            continue;
        };
        if !crate::release::verify_manifest(
            &manifest,
            &sigs,
            &refs,
            crate::release::REQUIRED_SIGNATURES,
        ) {
            continue;
        }
        let parsed: Value = serde_json::from_slice(&manifest).ok()?;
        let asset = std::fs::read(&exe).ok()?;
        // Отдаётся работающая программа (`dpp-windows-x64.exe` / APK), а не установщик — в любом режиме установки.
        let asset_name = crate::update::platform_asset_in(&parsed, cfg!(target_os = "android"))?;
        let expected = parsed["assets"][asset_name.as_str()].as_str()?;
        if !expected.eq_ignore_ascii_case(&crate::crypto::sha256_hex(&asset)) {
            return None;
        }
        return Some(Bundle {
            version: parsed["version"].as_str()?.to_string(),
            asset_name,
            asset,
            manifest,
            signature: sig_raw,
        });
    }
    None
}

fn offer_json(b: &Bundle) -> Value {
    json!({ "available": true, "version": b.version, "asset": b.asset_name, "size": b.asset.len() })
}

// ---------- Отдача: устройствам семьи ----------

pub async fn peer_offer(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    crate::sync::verify_peer_request(&node, &headers, "GET", "/api/peer/update/offer", &[])?;
    if !family_enabled(&node) {
        return Err(AppError::forbidden("this device does not share updates"));
    }
    Ok(Json(
        available_bundle(&node)
            .map(|b| offer_json(&b))
            .unwrap_or_else(|| json!({ "available": false })),
    ))
}

pub async fn peer_file(
    State(node): State<Arc<Node>>,
    Path(kind): Path<String>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::sync::verify_peer_request(
        &node,
        &headers,
        "GET",
        &format!("/api/peer/update/file/{kind}"),
        &[],
    )?;
    if !family_enabled(&node) {
        return Err(AppError::forbidden("this device does not share updates"));
    }
    let bundle = available_bundle(&node)
        .ok_or_else(|| AppError::not_found("no verified release to share"))?;
    let bytes = bundle
        .part(&kind)
        .ok_or_else(|| AppError::bad_request("unknown file kind"))?
        .clone();
    Ok((
        [(axum::http::header::CONTENT_TYPE, "application/octet-stream")],
        bytes,
    )
        .into_response())
}

// ---------- Поиск и получение ----------

#[derive(Clone)]
struct Source {
    kind: &'static str, // "device" | "contact"
    id: String,
    name: String,
}

fn family_sources(node: &Node) -> Vec<(Source, String)> {
    // Свои устройства спрашиваем всегда: настройка управляет только тем, что отдаём другим.
    let me = node.identity().device_id;
    let conn = node.db.lock().expect("db lock");
    let Ok(mut stmt) = conn.prepare("SELECT device_id, name, address FROM devices WHERE status='active' AND address IS NOT NULL AND address<>'' AND device_id<>?1") else {
        return Vec::new();
    };
    let rows = stmt.query_map(params![me], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    });
    let out: Vec<(Source, String)> = match rows {
        Ok(r) => r
            .flatten()
            .map(|(id, name, addr)| {
                (
                    Source {
                        kind: "device",
                        id,
                        name,
                    },
                    addr,
                )
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    out
}

pub(crate) async fn device_get(
    node: &Arc<Node>,
    addr: &str,
    path: &str,
) -> AppResult<reqwest::Response> {
    let url = format!("{}{}", addr.trim_end_matches('/'), path);
    let fut = crate::sync::signed_get(node, &url);
    let resp = tokio::time::timeout(std::time::Duration::from_secs(PEER_TIMEOUT_SECS), fut)
        .await
        .map_err(|_| {
            AppError::new(
                axum::http::StatusCode::GATEWAY_TIMEOUT,
                "device did not answer",
            )
        })??;
    if !resp.status().is_success() {
        return Err(AppError::new(
            axum::http::StatusCode::BAD_GATEWAY,
            "device refused the request",
        ));
    }
    Ok(resp)
}

/// Адреса активных устройств семьи (без этого): (адрес, имя).
pub(crate) fn family_addresses(node: &Node) -> Vec<(String, String)> {
    family_sources(node)
        .into_iter()
        .map(|(s, addr)| (addr, s.name))
        .collect()
}

fn android() -> bool {
    cfg!(target_os = "android")
}

/// Файл этой платформы (а не соседней).
fn mine(asset: &str) -> bool {
    if android() {
        asset.ends_with("-android.apk")
    } else {
        asset == crate::update::OFFLINE_ASSET
    }
}

fn newer(version: &str) -> bool {
    crate::update::is_newer(version, CURRENT_VERSION)
}

/// POST /api/update/peers/check — спросить свои устройства и контакты, у кого есть более новый релиз.
pub async fn peers_check(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    crate::update::require_adult_for_update(&node)?;
    let mut offers: Vec<Value> = Vec::new();
    for (src, addr) in family_sources(&node) {
        if let Ok(resp) = device_get(&node, &addr, "/api/peer/update/offer").await {
            let o: Value = resp.json().await.unwrap_or_else(|_| json!({}));
            // Телефон отдаёт свой APK, компьютер — свой exe: чужая платформа не предлагается.
            if o["available"] == true
                && o["version"].as_str().map(newer).unwrap_or(false)
                && o["asset"].as_str().is_some_and(mine)
            {
                offers.push(json!({ "kind": src.kind, "id": src.id, "name": src.name, "version": o["version"], "size": o["size"] }));
            }
        }
        // И то, что устройство взяло специально для нашей платформы.
        if let Ok(resp) = device_get(&node, &addr, "/api/peer/update/carried/offer").await {
            let o: Value = resp.json().await.unwrap_or_else(|_| json!({}));
            if o["version"].as_str().map(newer).unwrap_or(false)
                && crate::carry::part_for_me(&o, android(), crate::update::installed_mode())
                    .is_some()
            {
                offers.push(json!({ "kind": "carried", "id": src.id, "name": src.name, "version": o["version"], "size": o["size"] }));
            }
        }
    }
    for o in crate::contacts::update_offers(&node).await {
        if o["version"].as_str().map(newer).unwrap_or(false) {
            offers.push(o);
        }
    }
    Ok(Json(
        json!({ "current": CURRENT_VERSION, "offers": offers }),
    ))
}

async fn fetch_part(node: &Arc<Node>, kind: &str, id: &str, part: &str) -> AppResult<Vec<u8>> {
    if kind == "contact" {
        return crate::contacts::update_file(node, id, part).await;
    }
    let addr: String = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row("SELECT address FROM devices WHERE device_id=?1 AND status='active' AND address IS NOT NULL", params![id], |r| r.get(0))
            .map_err(|_| AppError::not_found("device not found"))?
    };
    let path = if kind == "carried" {
        // Установленной в Program Files программе нужен установщик, остальным — сама программа.
        let part = if part == "asset" && crate::update::installed_mode() {
            "setup"
        } else {
            part
        };
        format!("/api/peer/update/carried/file/{part}")
    } else {
        format!("/api/peer/update/file/{part}")
    };
    let resp = device_get(node, &addr, &path).await?;
    Ok(resp
        .bytes()
        .await
        .map_err(|e| AppError::internal(format!("download failed: {e}")))?
        .to_vec())
}

/// POST /api/update/peers/fetch {kind, id} — скачать релиз у выбранного источника и проверить подпись.
/// Установка остаётся отдельным шагом (`/api/update/install-staged`).
pub async fn peers_fetch(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    crate::update::require_adult_for_update(&node)?;
    let kind = body["kind"].as_str().unwrap_or("");
    let id = body["id"].as_str().unwrap_or("");
    if !matches!(kind, "device" | "contact" | "carried") || id.is_empty() {
        return Err(AppError::bad_request(
            "kind must be device, carried or contact, id is required",
        ));
    }
    let dir = staged_dir(&node);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| AppError::internal(format!("staging dir: {e}")))?;
    let result = async {
        for part in KINDS {
            let bytes = fetch_part(&node, kind, id, part).await?;
            std::fs::write(dir.join(part), bytes)
                .map_err(|e| AppError::internal(format!("stage file: {e}")))?;
        }
        verify_staged_trusted(&dir)
    }
    .await;
    match result {
        Ok(rel) => {
            crate::applog::important(
                &node,
                "info",
                "update",
                "Обновление получено от другого узла и проверено",
                &rel.version,
            );
            Ok(Json(
                json!({ "ok": true, "version": rel.version, "current": CURRENT_VERSION }),
            ))
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&dir);
            crate::applog::important(
                &node,
                "warn",
                "update",
                "Обновление от другого узла отклонено",
                &e.message,
            );
            Err(e)
        }
    }
}

// ---------- Настройки раздачи ----------

pub async fn share_settings_get(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(json!({ "family": family_enabled(&node), "contacts": contacts_enabled(&node) }))
}

pub async fn share_settings_put(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    crate::update::require_adult_for_update(&node)?;
    for (field, key) in [
        ("family", SHARE_FAMILY_SETTING),
        ("contacts", SHARE_CONTACTS_SETTING),
    ] {
        if let Some(v) = body[field].as_bool() {
            node.set_setting(key, if v { "true" } else { "false" })?;
        }
    }
    Ok(Json(
        json!({ "family": family_enabled(&node), "contacts": contacts_enabled(&node) }),
    ))
}
