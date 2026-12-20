use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const RELEASES_API: &str =
    "https://api.github.com/repos/vadimmorion-commits/multiStation/releases/latest";

fn parse_version(v: &str) -> Vec<u64> {
    v.trim_start_matches('v')
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect()
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    let a = parse_version(latest);
    let b = parse_version(current);
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x != y {
            return x > y;
        }
    }
    false
}

fn pick_asset(assets: &[Value]) -> Option<(String, String, Option<String>)> {
    let target = if cfg!(windows) {
        "dpp-windows-x64.exe"
    } else {
        "dpp-linux-x64"
    };
    let asset = assets
        .iter()
        .find(|a| a.get("name").and_then(|n| n.as_str()) == Some(target))?;
    let name = asset.get("name")?.as_str()?.to_string();
    let url = asset.get("browser_download_url")?.as_str()?.to_string();
    let digest = asset
        .get("digest")
        .and_then(|d| d.as_str())
        .map(|s| s.trim_start_matches("sha256:").to_string());
    Some((name, url, digest))
}

/// GET /api/update/check — сравнить текущую версию с последним релизом на GitHub.
pub async fn check_update(State(_node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let client = reqwest::Client::builder()
        .user_agent(format!("multistation-dpp/{CURRENT_VERSION}"))
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| AppError::internal(format!("http client: {e}")))?;
    let resp = client
        .get(RELEASES_API)
        .send()
        .await
        .map_err(|e| AppError::internal(format!("cannot reach update server: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::internal(format!(
            "update server returned {}",
            resp.status()
        )));
    }
    let release: Value = resp
        .json()
        .await
        .map_err(|e| AppError::internal(format!("bad release response: {e}")))?;
    let latest = release
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim_start_matches('v')
        .to_string();
    let notes = release
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let assets = release
        .get("assets")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let asset = pick_asset(&assets);
    let find_url = |name: &str| {
        assets
            .iter()
            .find(|a| a.get("name").and_then(|n| n.as_str()) == Some(name))
            .and_then(|a| a.get("browser_download_url").and_then(|u| u.as_str()))
            .map(str::to_string)
    };
    let manifest_url = find_url(crate::release::MANIFEST_FILE);
    let signature_url = find_url(crate::release::SIGNATURE_FILE);
    let available = !latest.is_empty() && is_newer(&latest, CURRENT_VERSION) && asset.is_some();
    Ok(Json(json!({
        "current": CURRENT_VERSION,
        "latest": latest,
        "available": available,
        "notes": notes,
        "asset_url": asset.as_ref().map(|a| a.1.clone()),
        "asset_name": asset.as_ref().map(|a| a.0.clone()),
        "sha256": asset.as_ref().and_then(|a| a.2.clone()),
        "signed": manifest_url.is_some() && signature_url.is_some(),
        "manifest_url": manifest_url,
        "signature_url": signature_url,
    })))
}

fn update_dir(node: &Node) -> PathBuf {
    PathBuf::from(&node.data_dir).join("update")
}

/// POST /api/update/apply — скачать новый бинарник, подменить текущий и перезапустить приложение.
pub async fn apply_update(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let check = check_update(State(node.clone())).await?.0;
    if check.get("available").and_then(|v| v.as_bool()) != Some(true) {
        return Err(AppError::bad_request("no newer version available"));
    }
    let url = check
        .get("asset_url")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::internal("release has no suitable asset"))?;
    // Обновление принимается только с подписанным манифестом владельца.
    let (Some(manifest_url), Some(signature_url)) = (
        check.get("manifest_url").and_then(|v| v.as_str()).map(str::to_string),
        check.get("signature_url").and_then(|v| v.as_str()).map(str::to_string),
    ) else {
        return Err(AppError::forbidden(
            "this release has no signed manifest: update refused (download it manually only if you trust the source)",
        ));
    };
    let asset_name = check
        .get("asset_name")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();

    let dir = update_dir(&node);
    std::fs::create_dir_all(&dir).map_err(|e| AppError::internal(format!("update dir: {e}")))?;
    let new_path = dir.join("dpp-new.exe");
    let client = reqwest::Client::builder()
        .user_agent(format!("multistation-dpp/{CURRENT_VERSION}"))
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .map_err(|e| AppError::internal(format!("http client: {e}")))?;
    let bytes = client
        .get(url)
        .send()
        .await
        .map_err(|e| AppError::internal(format!("download failed: {e}")))?
        .bytes()
        .await
        .map_err(|e| AppError::internal(format!("download read failed: {e}")))?;
    let manifest = client
        .get(&manifest_url)
        .send()
        .await
        .map_err(|e| AppError::internal(format!("manifest download failed: {e}")))?
        .bytes()
        .await
        .map_err(|e| AppError::internal(format!("manifest read failed: {e}")))?;
    let signatures: Value = client
        .get(&signature_url)
        .send()
        .await
        .map_err(|e| AppError::internal(format!("signature download failed: {e}")))?
        .json()
        .await
        .map_err(|e| AppError::forbidden(format!("signature file is malformed: {e}")))?;
    crate::release::verify_update(
        &manifest,
        &signatures,
        &asset_name,
        &bytes,
        CURRENT_VERSION,
        crate::release::OFFICIAL_PUBLIC_KEYS,
        crate::release::REQUIRED_SIGNATURES,
    )?;
    crate::applog::important(&node, "info", "update", "Обновление проверено и устанавливается", &asset_name);
    // Проверенный манифест хранится для самопроверки после обновления.
    let trusted = dir.join("trusted");
    std::fs::create_dir_all(&trusted).map_err(|e| AppError::internal(format!("trusted dir: {e}")))?;
    std::fs::write(trusted.join(crate::release::MANIFEST_FILE), &manifest)
        .and_then(|_| std::fs::write(trusted.join(crate::release::SIGNATURE_FILE), signatures.to_string()))
        .map_err(|e| AppError::internal(format!("save manifest: {e}")))?;
    std::fs::write(&new_path, &bytes).map_err(|e| AppError::internal(format!("write update: {e}")))?;

    let current_exe = std::env::current_exe().map_err(|e| AppError::internal(format!("exe path: {e}")))?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let script = dir.join("apply.cmd");
    let mut cmd = String::new();
    cmd.push_str("@echo off\r\n");
    cmd.push_str("timeout /t 2 /nobreak >nul\r\n");
    cmd.push_str(&format!("move /Y \"{}\" \"{}.old\" >nul\r\n", current_exe.display(), current_exe.display()));
    cmd.push_str(&format!("move /Y \"{}\" \"{}\" >nul\r\n", new_path.display(), current_exe.display()));
    let mut launch = format!("\"{}\"", current_exe.display());
    for a in &args {
        launch.push_str(&format!(" \"{}\"", a.replace('"', "")));
    }
    cmd.push_str(&format!("start \"\" {}\r\n", launch));
    std::fs::write(&script, cmd).map_err(|e| AppError::internal(format!("write script: {e}")))?;

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("cmd")
            .args(["/C", &script.to_string_lossy()])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| AppError::internal(format!("spawn updater: {e}")))?;
    }

    tokio::spawn(async {
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        std::process::exit(0);
    });

    Ok(Json(json!({
        "ok": true,
        "restarting": true,
        "version": check.get("latest").cloned().unwrap_or(Value::Null),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_compare() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("v1.10.0", "1.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
    }
}
