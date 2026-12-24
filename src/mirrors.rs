//! Зеркала обновлений: релиз можно получить не только с GitHub, но и с любого адреса, где лежат
//! те же три файла (манифест, подпись, программа). Подлинность определяет подпись владельца,
//! поэтому зеркало не обязано быть доверенным: подделать релиз оно не может, только не отдать.
//!
//! Устройство зеркала: `<адрес>/release-manifest.json`, `<адрес>/release-manifest.sig.json`,
//! `<адрес>/dpp-windows-x64.exe` (файлы последнего релиза).
//! Источники по порядку: свои зеркала пользователя, зеркала из подписанного манифеста, GitHub.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use crate::update::{staged_dir, verify_staged_with, CURRENT_VERSION};
use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

pub const CUSTOM_SETTING: &str = "update_mirrors";
/// Последний релиз GitHub по постоянному адресу (отдаёт файлы по имени).
pub const GITHUB_MIRROR: &str =
    "https://github.com/vadimmorion-commits/multiStation/releases/latest/download";
const MAX_CUSTOM: usize = 10;
const MAX_SOURCES: usize = 16;
const MANIFEST_LIMIT: usize = 1024 * 1024;
const ASSET_LIMIT: usize = 256 * 1024 * 1024;
const MANIFEST_TIMEOUT_SECS: u64 = 10;
const ASSET_TIMEOUT_SECS: u64 = 600;

/// Нормализует и проверяет адрес зеркала: только http(s), без логина и пароля.
pub fn normalize_url(raw: &str) -> AppResult<String> {
    let t = raw.trim().trim_end_matches('/');
    if t.is_empty() || t.len() > 300 {
        return Err(AppError::bad_request("mirror address is empty or too long"));
    }
    let u = reqwest::Url::parse(t)
        .map_err(|_| AppError::bad_request("mirror address is not a valid URL"))?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        return Err(AppError::bad_request(
            "mirror address must start with http:// or https://",
        ));
    }
    if !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
    {
        return Err(AppError::bad_request(
            "mirror address must not contain credentials, query or fragment",
        ));
    }
    Ok(t.to_string())
}

pub fn custom_mirrors(node: &Node) -> Vec<String> {
    node.get_setting(CUSTOM_SETTING)
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_str::<Vec<String>>(&v).ok())
        .unwrap_or_default()
}

/// Зеркала, перечисленные в подписанном манифесте установленной версии (приходят вместе с каждым релизом).
pub fn learned_mirrors(node: &Node) -> Vec<String> {
    let mut dirs: Vec<PathBuf> = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| vec![d.to_path_buf()]))
        .unwrap_or_default();
    dirs.push(node.data_dir.join("update").join("trusted"));
    let keys = crate::update_share::trusted_keys();
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    for d in dirs {
        let (Ok(manifest), Ok(sig)) = (
            std::fs::read(d.join(crate::release::MANIFEST_FILE)),
            std::fs::read(d.join(crate::release::SIGNATURE_FILE)),
        ) else {
            continue;
        };
        let Ok(sigs) = serde_json::from_slice::<Value>(&sig) else {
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
        let parsed: Value = serde_json::from_slice(&manifest).unwrap_or_else(|_| json!({}));
        return parsed["mirrors"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str())
                    .filter_map(|u| normalize_url(u).ok())
                    .collect()
            })
            .unwrap_or_default();
    }
    Vec::new()
}

/// Порядок: свои, из манифеста, встроенные; без повторов.
pub fn merge_sources(custom: &[String], learned: &[String], builtin: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for u in custom.iter().chain(learned).chain(builtin) {
        if !out.contains(u) && out.len() < MAX_SOURCES {
            out.push(u.clone());
        }
    }
    out
}

fn builtin_mirrors() -> Vec<String> {
    // В отладочных сборках (тесты, разработка) интернет не трогаем, пока явно не включено.
    if cfg!(debug_assertions)
        && std::env::var("DPP_BUILTIN_MIRRORS")
            .map(|v| v != "1")
            .unwrap_or(true)
    {
        return Vec::new();
    }
    vec![GITHUB_MIRROR.to_string()]
}

pub fn sources(node: &Node) -> Vec<String> {
    merge_sources(
        &custom_mirrors(node),
        &learned_mirrors(node),
        &builtin_mirrors(),
    )
}

pub(crate) async fn get_limited(
    client: &reqwest::Client,
    url: String,
    limit: usize,
    timeout_secs: u64,
) -> Result<Vec<u8>, String> {
    let mut resp = client
        .get(&url)
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .send()
        .await
        .map_err(|e| format!("unreachable: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("unavailable: HTTP {}", resp.status().as_u16()));
    }
    if resp
        .content_length()
        .map(|n| n as usize > limit)
        .unwrap_or(false)
    {
        return Err("too large".into());
    }
    let mut out = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("download failed: {e}"))?
    {
        out.extend_from_slice(&chunk);
        if out.len() > limit {
            return Err("too large".into());
        }
    }
    Ok(out)
}

struct Probe {
    source: String,
    status: &'static str,
    version: Option<String>,
    detail: String,
}

/// Спрашивает один источник: манифест и подпись, проверка подписи и версии.
async fn probe(client: &reqwest::Client, base: &str) -> Probe {
    let get = |name: &str| {
        get_limited(
            client,
            format!("{base}/{name}"),
            MANIFEST_LIMIT,
            MANIFEST_TIMEOUT_SECS,
        )
    };
    let (m, s) = tokio::join!(
        get(crate::release::MANIFEST_FILE),
        get(crate::release::SIGNATURE_FILE)
    );
    let (manifest, sig) = match (m, s) {
        (Ok(m), Ok(s)) => (m, s),
        (Err(e), _) | (_, Err(e)) => {
            return Probe {
                source: base.to_string(),
                status: "unavailable",
                version: None,
                detail: e,
            };
        }
    };
    let keys = crate::update_share::trusted_keys();
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    let valid = serde_json::from_slice::<Value>(&sig)
        .map(|sigs| {
            crate::release::verify_manifest(
                &manifest,
                &sigs,
                &refs,
                crate::release::REQUIRED_SIGNATURES,
            )
        })
        .unwrap_or(false);
    if !valid {
        return Probe {
            source: base.to_string(),
            status: "invalid_signature",
            version: None,
            detail: "manifest signature is not valid".into(),
        };
    }
    let parsed: Value = serde_json::from_slice(&manifest).unwrap_or_else(|_| json!({}));
    let version = parsed["version"].as_str().unwrap_or_default().to_string();
    let status = if crate::update::is_newer(&version, CURRENT_VERSION) {
        "ok"
    } else {
        "not_newer"
    };
    Probe {
        source: base.to_string(),
        status,
        version: Some(version),
        detail: String::new(),
    }
}

// ---------- API ----------

pub async fn mirrors_get(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(json!({
        "custom": custom_mirrors(&node),
        "from_manifest": learned_mirrors(&node),
        "builtin": builtin_mirrors(),
    }))
}

pub async fn mirrors_put(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    crate::update::require_adult_for_update(&node)?;
    let list = body["custom"]
        .as_array()
        .ok_or_else(|| AppError::bad_request("custom must be a list of addresses"))?;
    if list.len() > MAX_CUSTOM {
        return Err(AppError::bad_request("too many mirrors"));
    }
    let mut out: Vec<String> = Vec::new();
    for v in list {
        let u = normalize_url(v.as_str().unwrap_or(""))?;
        if !out.contains(&u) {
            out.push(u);
        }
    }
    node.set_setting(
        CUSTOM_SETTING,
        &serde_json::to_string(&out).unwrap_or_else(|_| "[]".into()),
    )?;
    crate::applog::important(
        &node,
        "info",
        "update",
        "Список зеркал обновлений изменён",
        &format!("{} шт.", out.len()),
    );
    Ok(Json(json!({ "custom": out })))
}

/// POST /api/update/mirrors/check — опросить все источники; вернуть статус каждого и лучший вариант.
pub async fn mirrors_check(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    crate::update::require_adult_for_update(&node)?;
    let list = sources(&node);
    let client = node.http.clone();
    let probes = futures_util::future::join_all(list.iter().map(|b| probe(&client, b))).await;
    let mut best: Option<&Probe> = None;
    for p in &probes {
        if p.status == "ok"
            && best
                .map(|b| {
                    crate::update::is_newer(
                        p.version.as_deref().unwrap_or(""),
                        b.version.as_deref().unwrap_or(""),
                    )
                })
                .unwrap_or(true)
        {
            best = Some(p);
        }
    }
    Ok(Json(json!({
        "current": CURRENT_VERSION,
        "sources": probes.iter().map(|p| json!({ "source": p.source, "status": p.status, "version": p.version, "detail": p.detail })).collect::<Vec<_>>(),
        "best": best.map(|p| json!({ "source": p.source, "version": p.version })),
    })))
}

/// POST /api/update/mirrors/fetch {source} — скачать три файла с выбранного источника и проверить подпись.
/// Установка остаётся отдельным шагом (`/api/update/install-staged`).
pub async fn mirrors_fetch(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    crate::update::require_adult_for_update(&node)?;
    let source = body["source"]
        .as_str()
        .unwrap_or("")
        .trim_end_matches('/')
        .to_string();
    if !sources(&node).contains(&source) {
        return Err(AppError::bad_request(
            "unknown update source: add it to the mirror list first",
        ));
    }
    let dir = staged_dir(&node);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| AppError::internal(format!("staging dir: {e}")))?;
    let client = node.http.clone();
    let result: AppResult<crate::update::StagedRelease> = async {
        for (file, kind, limit, timeout) in [
            (
                crate::release::MANIFEST_FILE,
                "manifest",
                MANIFEST_LIMIT,
                MANIFEST_TIMEOUT_SECS,
            ),
            (
                crate::release::SIGNATURE_FILE,
                "signature",
                MANIFEST_LIMIT,
                MANIFEST_TIMEOUT_SECS,
            ),
        ] {
            let bytes = get_limited(&client, format!("{source}/{file}"), limit, timeout)
                .await
                .map_err(|e| {
                    AppError::new(axum::http::StatusCode::BAD_GATEWAY, format!("mirror: {e}"))
                })?;
            std::fs::write(dir.join(kind), bytes)
                .map_err(|e| AppError::internal(format!("stage file: {e}")))?;
        }
        let manifest_bytes = std::fs::read(dir.join("manifest"))
            .map_err(|e| AppError::internal(format!("read manifest: {e}")))?;
        let manifest_value: Value = serde_json::from_slice(&manifest_bytes)
            .map_err(|_| AppError::forbidden("release manifest is malformed"))?;
        let asset_file = crate::update::platform_asset_name(&manifest_value)
            .ok_or_else(|| AppError::forbidden("release manifest has no file for this platform"))?;
        let bytes = get_limited(
            &client,
            format!("{source}/{asset_file}"),
            ASSET_LIMIT,
            ASSET_TIMEOUT_SECS,
        )
        .await
        .map_err(|e| AppError::new(axum::http::StatusCode::BAD_GATEWAY, format!("mirror: {e}")))?;
        std::fs::write(dir.join("asset"), bytes)
            .map_err(|e| AppError::internal(format!("stage file: {e}")))?;
        let keys = crate::update_share::trusted_keys();
        let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
        verify_staged_with(
            &dir,
            CURRENT_VERSION,
            &refs,
            crate::release::REQUIRED_SIGNATURES,
        )
    }
    .await;
    match result {
        Ok(rel) => {
            crate::applog::important(
                &node,
                "info",
                "update",
                "Обновление получено с зеркала и проверено",
                &format!("{} · {source}", rel.version),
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
                "Обновление с зеркала отклонено",
                &format!("{source}: {}", e.message),
            );
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirror_addresses_are_validated_and_normalized() {
        assert_eq!(
            normalize_url(" https://example.org/dpp/ ").unwrap(),
            "https://example.org/dpp"
        );
        assert_eq!(
            normalize_url("http://192.168.1.5:8080").unwrap(),
            "http://192.168.1.5:8080"
        );
        for bad in [
            "",
            "ftp://x.org",
            "file:///c:/x",
            "javascript:alert(1)",
            "https://user:pw@x.org",
            "https://x.org/?a=1",
            "not a url",
        ] {
            assert!(normalize_url(bad).is_err(), "{bad} must be rejected");
        }
    }

    #[test]
    fn sources_order_is_custom_then_manifest_then_builtin_without_duplicates() {
        let s = merge_sources(
            &["https://mine.org".to_string(), "https://a.org".to_string()],
            &["https://a.org".to_string(), "https://b.org".to_string()],
            &[
                "https://github.com/x".to_string(),
                "https://b.org".to_string(),
            ],
        );
        assert_eq!(
            s,
            vec![
                "https://mine.org",
                "https://a.org",
                "https://b.org",
                "https://github.com/x"
            ]
        );
    }
}
