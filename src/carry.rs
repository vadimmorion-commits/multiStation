//! Обновление «для других»: телефон берёт с собой программу для компьютеров, компьютер — для телефонов, и отдаёт
//! своим устройствам по локальной сети, где интернета может не быть.
//!
//! Только по кнопке взрослого. Всё, что лежит в папке, проверено подписью владельца и хешами из манифеста; получатель
//! проверяет то же самое ещё раз, поэтому доверять хранителю не нужно.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use crate::update::{is_newer, CURRENT_VERSION};
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

const MANIFEST_LIMIT: usize = 1024 * 1024;
const ASSET_LIMIT: usize = 256 * 1024 * 1024;
const MANIFEST_TIMEOUT_SECS: u64 = 10;
const ASSET_TIMEOUT_SECS: u64 = 600;
const MANIFEST: &str = "manifest";
const SIGNATURE: &str = "signature";
/// Программа платформы: переносимый exe или APK.
const ASSET: &str = "asset";
/// Установщик Windows: нужен компьютерам, где программа стоит в Program Files.
const SETUP: &str = "setup";

/// Для кого это устройство берёт обновление: телефон — для компьютеров, компьютер — для телефонов.
pub fn target() -> &'static str {
    if cfg!(target_os = "android") {
        "windows"
    } else {
        "android"
    }
}

fn dir(node: &Node) -> PathBuf {
    PathBuf::from(&node.data_dir).join("update").join("carry")
}

/// Файлы этой платформы в манифесте: (часть, имя файла).
fn wanted(manifest: &Value, target: &str) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    if let Some(name) = crate::update::platform_asset_in(manifest, target == "android") {
        out.push((ASSET, name));
    }
    if target == "windows" {
        if let Some(name) = crate::update::setup_asset_in(manifest) {
            out.push((SETUP, name));
        }
    }
    out
}

/// Манифест, подписанный владельцем, с версией не старше этой программы.
fn trusted_manifest(manifest: &[u8], signature: &[u8]) -> AppResult<Value> {
    let keys = crate::update_share::trusted_keys();
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    let valid = serde_json::from_slice::<Value>(signature)
        .map(|s| {
            crate::release::verify_manifest(
                manifest,
                &s,
                &refs,
                crate::release::REQUIRED_SIGNATURES,
            )
        })
        .unwrap_or(false);
    if !valid {
        return Err(AppError::forbidden(
            "release manifest signature is not valid",
        ));
    }
    let parsed: Value = serde_json::from_slice(manifest)
        .map_err(|_| AppError::forbidden("release manifest is malformed"))?;
    let version = parsed["version"].as_str().unwrap_or_default();
    if version.is_empty() || is_newer(CURRENT_VERSION, version) {
        return Err(AppError::forbidden(
            "signed release is older than the installed version",
        ));
    }
    Ok(parsed)
}

fn matches(parsed: &Value, name: &str, bytes: &[u8]) -> bool {
    parsed["assets"][name]
        .as_str()
        .is_some_and(|h| h.eq_ignore_ascii_case(&crate::crypto::sha256_hex(bytes)))
}

struct Carried {
    version: String,
    /// (часть, имя в манифесте, размер)
    files: Vec<(&'static str, String, u64)>,
}

/// Что лежит в папке: подпись проверяется заново при каждом обращении, хеш файла — при отдаче.
fn carried(node: &Node) -> Option<Carried> {
    let d = dir(node);
    let manifest = std::fs::read(d.join(MANIFEST)).ok()?;
    let signature = std::fs::read(d.join(SIGNATURE)).ok()?;
    let parsed = trusted_manifest(&manifest, &signature).ok()?;
    let mut files = Vec::new();
    for target in ["windows", "android"] {
        for (part, name) in wanted(&parsed, target) {
            if files.iter().any(|(p, _, _)| *p == part) {
                continue;
            }
            if let Ok(meta) = std::fs::metadata(d.join(part)) {
                // APK и exe лежат под одним именем части: чей он, решает хеш из манифеста.
                let bytes = std::fs::read(d.join(part)).ok()?;
                if matches(&parsed, &name, &bytes) {
                    files.push((part, name, meta.len()));
                }
            }
        }
    }
    if files.is_empty() {
        return None;
    }
    Some(Carried {
        version: parsed["version"].as_str()?.to_string(),
        files,
    })
}

fn describe(c: &Carried) -> Value {
    json!({
        "version": c.version,
        "platform": if c.files.iter().any(|(_, n, _)| n.ends_with("-android.apk")) { "android" } else { "windows" },
        "size": c.files.iter().map(|f| f.2).sum::<u64>(),
        "files": c.files.iter().map(|(part, name, size)| json!({ "part": part, "name": name, "size": size })).collect::<Vec<_>>(),
    })
}

// ---------- Отдача своим устройствам ----------

pub async fn peer_offer(
    State(node): State<Arc<Node>>,
    headers: HeaderMap,
) -> AppResult<Json<Value>> {
    crate::sync::verify_peer_request(
        &node,
        &headers,
        "GET",
        "/api/peer/update/carried/offer",
        &[],
    )?;
    if !crate::update_share::family_enabled(&node) {
        return Err(AppError::forbidden("this device does not share updates"));
    }
    Ok(Json(match carried(&node) {
        Some(c) => {
            let mut v = describe(&c);
            v["available"] = json!(true);
            v
        }
        None => json!({ "available": false }),
    }))
}

pub async fn peer_file(
    State(node): State<Arc<Node>>,
    Path(part): Path<String>,
    headers: HeaderMap,
) -> AppResult<Response> {
    crate::sync::verify_peer_request(
        &node,
        &headers,
        "GET",
        &format!("/api/peer/update/carried/file/{part}"),
        &[],
    )?;
    if !crate::update_share::family_enabled(&node) {
        return Err(AppError::forbidden("this device does not share updates"));
    }
    let c = carried(&node).ok_or_else(|| AppError::not_found("nothing to share"))?;
    let known = part == MANIFEST
        || part == SIGNATURE
        || c.files.iter().any(|(p, _, _)| *p == part.as_str());
    if !known {
        return Err(AppError::not_found("no such file"));
    }
    let bytes = std::fs::read(dir(&node).join(&part))?;
    Ok((
        [(axum::http::header::CONTENT_TYPE, "application/octet-stream")],
        bytes,
    )
        .into_response())
}

/// Годится ли предложение `carried/offer` этому устройству: есть ли в нём файл, который оно сможет поставить.
pub(crate) fn part_for_me(offer: &Value, android: bool, installed: bool) -> Option<&'static str> {
    let files = offer["files"].as_array()?;
    let has = |part: &str, ok: &dyn Fn(&str) -> bool| {
        files
            .iter()
            .any(|f| f["part"] == part && f["name"].as_str().is_some_and(ok))
    };
    if android {
        has(ASSET, &|n| n.ends_with("-android.apk")).then_some(ASSET)
    } else if installed {
        has(SETUP, &crate::install_mode::is_setup_asset).then_some(SETUP)
    } else {
        has(ASSET, &|n| n == crate::update::OFFLINE_ASSET).then_some(ASSET)
    }
}

// ---------- Взять с собой ----------

#[derive(Clone)]
enum Source {
    /// Зеркало или GitHub: файлы лежат по именам из манифеста.
    Mirror(String),
    /// Своё устройство: отдаёт только программу, которая на нём работает.
    Device(String),
}

struct Found {
    source: Source,
    version: String,
    manifest: Vec<u8>,
    signature: Vec<u8>,
    parsed: Value,
}

async fn fetch_bytes(
    node: &Arc<Node>,
    source: &Source,
    part: &str,
    name: &str,
) -> Result<Vec<u8>, String> {
    let (limit, timeout) = if part == ASSET || part == SETUP {
        (ASSET_LIMIT, ASSET_TIMEOUT_SECS)
    } else {
        (MANIFEST_LIMIT, MANIFEST_TIMEOUT_SECS)
    };
    match source {
        Source::Mirror(base) => {
            crate::mirrors::get_limited(&node.http, format!("{base}/{name}"), limit, timeout).await
        }
        Source::Device(addr) => {
            let resp = crate::update_share::device_get(
                node,
                addr,
                &format!("/api/peer/update/file/{part}"),
            )
            .await
            .map_err(|e| e.message)?;
            Ok(resp.bytes().await.map_err(|e| e.to_string())?.to_vec())
        }
    }
}

async fn probe(node: &Arc<Node>, source: Source, target: &str) -> Option<Found> {
    let manifest = fetch_bytes(node, &source, MANIFEST, crate::release::MANIFEST_FILE)
        .await
        .ok()?;
    let signature = fetch_bytes(node, &source, SIGNATURE, crate::release::SIGNATURE_FILE)
        .await
        .ok()?;
    let parsed = trusted_manifest(&manifest, &signature).ok()?;
    if wanted(&parsed, target).is_empty() {
        return None;
    }
    Some(Found {
        version: parsed["version"].as_str()?.to_string(),
        source,
        manifest,
        signature,
        parsed,
    })
}

/// Скачивает файлы нужной платформы во временную папку; `Err` — из этого источника не вышло ничего.
async fn download(node: &Arc<Node>, f: &Found, target: &str) -> AppResult<()> {
    let tmp = dir(node).with_extension("tmp");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| AppError::internal(format!("carry dir: {e}")))?;
    let mut got = 0;
    for (part, name) in wanted(&f.parsed, target) {
        let Ok(bytes) = fetch_bytes(node, &f.source, part, &name).await else {
            continue;
        };
        if !matches(&f.parsed, &name, &bytes) {
            continue;
        }
        std::fs::write(tmp.join(part), &bytes)?;
        got += 1;
    }
    if got == 0 {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(AppError::forbidden(
            "downloaded file does not match the signed manifest",
        ));
    }
    std::fs::write(tmp.join(MANIFEST), &f.manifest)?;
    std::fs::write(tmp.join(SIGNATURE), &f.signature)?;
    // Прежнее содержимое убирается только когда новое уже проверено.
    let d = dir(node);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::rename(&tmp, &d).map_err(|e| AppError::internal(format!("carry dir: {e}")))?;
    Ok(())
}

fn status_value(node: &Node) -> Value {
    json!({ "target": target(), "have": carried(node).as_ref().map(describe) })
}

/// GET /api/update/carry — для кого берём и что уже лежит.
pub async fn status(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(status_value(&node))
}

/// POST /api/update/carry/fetch — взять самую новую подписанную версию для другой платформы: из интернета
/// (зеркала и GitHub) или у своего устройства этой платформы.
pub async fn fetch(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    crate::update::require_adult_for_update(&node)?;
    let target = target();
    let mut sources: Vec<Source> = crate::mirrors::sources(&node)
        .into_iter()
        .map(Source::Mirror)
        .collect();
    sources.extend(
        crate::update_share::family_addresses(&node)
            .into_iter()
            .map(|(addr, _)| Source::Device(addr)),
    );
    let mut found: Vec<Found> =
        futures_util::future::join_all(sources.into_iter().map(|s| probe(&node, s, target)))
            .await
            .into_iter()
            .flatten()
            .collect();
    // Новые версии первыми; не вышло у одного источника — пробуется следующий.
    found.sort_by(|a, b| {
        if is_newer(&a.version, &b.version) {
            std::cmp::Ordering::Less
        } else if is_newer(&b.version, &a.version) {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
    let mut last = AppError::not_found("no signed release found for the other platform");
    for f in &found {
        if let Err(e) = crate::status::check_not_revoked(&node, &f.version) {
            last = e;
            continue;
        }
        match download(&node, f, target).await {
            Ok(()) => {
                crate::applog::important(
                    &node,
                    "info",
                    "update",
                    "Взято обновление для других устройств",
                    &f.version,
                );
                return Ok(Json(status_value(&node)));
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// DELETE /api/update/carry — убрать взятое.
pub async fn remove(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    crate::update::require_adult_for_update(&node)?;
    let d = dir(&node);
    let _ = std::fs::remove_dir_all(d.with_extension("tmp"));
    if d.exists() {
        std::fs::remove_dir_all(&d)?;
    }
    Ok(Json(status_value(&node)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receiver_takes_only_the_file_it_can_install() {
        let windows = json!({ "files": [
            { "part": "asset", "name": "dpp-windows-x64.exe" },
            { "part": "setup", "name": "MultiStation-Setup-9.9.9.exe" },
        ]});
        let android =
            json!({ "files": [{ "part": "asset", "name": "MultiStation-9.9.9-android.apk" }] });
        assert_eq!(part_for_me(&windows, false, false), Some("asset"));
        assert_eq!(part_for_me(&windows, false, true), Some("setup"));
        assert_eq!(part_for_me(&windows, true, false), None);
        assert_eq!(part_for_me(&android, true, false), Some("asset"));
        assert_eq!(part_for_me(&android, false, false), None);
        assert_eq!(part_for_me(&android, false, true), None);
    }
}
