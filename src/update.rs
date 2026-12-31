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

fn asset_matches_for(name: &str, android: bool, windows: bool) -> bool {
    if android {
        name.ends_with("-android.apk")
    } else if windows {
        name == OFFLINE_ASSET
    } else {
        name == "dpp-linux-x64"
    }
}

/// Нужный файл релиза для этого режима: установленной в Program Files программе — установщик
/// (`MultiStation-Setup-<версия>.exe`), остальным — как раньше.
fn asset_matches_mode(name: &str, installed: bool) -> bool {
    if installed {
        crate::install_mode::is_setup_asset(name)
    } else {
        asset_matches_for(name, cfg!(target_os = "android"), cfg!(windows))
    }
}

pub(crate) fn installed_mode() -> bool {
    crate::install_mode::current() == crate::install_mode::InstallMode::Installed
}

/// Установщик Windows в подписанном манифесте (`MultiStation-Setup-<версия>.exe`).
pub fn setup_asset_in(manifest: &Value) -> Option<String> {
    let assets = manifest.get("assets")?.as_object()?;
    assets
        .keys()
        .find(|k| crate::install_mode::is_setup_asset(k))
        .cloned()
}

/// Имя файла программы этой платформы в подписанном манифесте.
/// На Android APK носит версию в имени (`MultiStation-<версия>-android.apk`).
pub fn platform_asset_in(manifest: &Value, android: bool) -> Option<String> {
    let assets = manifest.get("assets")?.as_object()?;
    if android {
        assets.keys().find(|k| k.ends_with("-android.apk")).cloned()
    } else if assets.contains_key(OFFLINE_ASSET) {
        Some(OFFLINE_ASSET.to_string())
    } else {
        None
    }
}

/// Файл, который этот узел скачивает и ставит: установленной программе — установщик, остальным — программа платформы.
pub fn platform_asset_name(manifest: &Value) -> Option<String> {
    if installed_mode() {
        setup_asset_in(manifest)
    } else {
        platform_asset_in(manifest, cfg!(target_os = "android"))
    }
}

fn pick_asset_for(assets: &[Value], installed: bool) -> Option<(String, String, Option<String>)> {
    let asset = assets.iter().find(|a| {
        a.get("name")
            .and_then(|n| n.as_str())
            .map(|n| asset_matches_mode(n, installed))
            .unwrap_or(false)
    })?;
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
    Ok(Json(check_latest(installed_mode()).await?))
}

/// Последний релиз на GitHub: версия, заметки и адреса нужного файла (`installed` — установщик), манифеста и подписи.
async fn check_latest(installed: bool) -> AppResult<Value> {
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
    let asset = pick_asset_for(&assets, installed);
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
    Ok(json!({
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
        "via_installer": installed,
    }))
}

fn update_dir(node: &Node) -> PathBuf {
    PathBuf::from(&node.data_dir).join("update")
}

/// Общая часть установки: подпись уже проверена. Сохраняет манифест, подменяет файл и перезапускает приложение.
fn install_verified(
    node: &Node,
    dir: &std::path::Path,
    new_path: &std::path::Path,
    bytes: &[u8],
    manifest: &[u8],
    signatures: &Value,
    asset_name: &str,
) -> AppResult<()> {
    crate::applog::important(
        node,
        "info",
        "update",
        "Обновление проверено и устанавливается",
        asset_name,
    );
    // Проверенный манифест хранится для самопроверки после обновления.
    save_trusted(dir, manifest, signatures)?;
    #[cfg(target_os = "android")]
    {
        let _ = new_path;
        let install_dir = dir.join("install");
        std::fs::create_dir_all(&install_dir)
            .map_err(|e| AppError::internal(format!("install dir: {e}")))?;
        let apk = install_dir.join(asset_name);
        std::fs::write(&apk, bytes)
            .map_err(|e| AppError::internal(format!("write update: {e}")))?;
        crate::android::install_apk(&apk)?;
        return Ok(());
    }
    #[cfg(not(target_os = "android"))]
    {
        std::fs::write(new_path, bytes)
            .map_err(|e| AppError::internal(format!("write update: {e}")))?;

        let current_exe =
            std::env::current_exe().map_err(|e| AppError::internal(format!("exe path: {e}")))?;
        let args: Vec<String> = std::env::args().skip(1).collect();
        let script = dir.join("apply.cmd");
        let mut cmd = String::new();
        cmd.push_str("@echo off\r\n");
        cmd.push_str("timeout /t 2 /nobreak >nul\r\n");
        cmd.push_str(&format!(
            "move /Y \"{}\" \"{}.old\" >nul\r\n",
            current_exe.display(),
            current_exe.display()
        ));
        cmd.push_str(&format!(
            "move /Y \"{}\" \"{}\" >nul\r\n",
            new_path.display(),
            current_exe.display()
        ));
        let mut launch = format!("\"{}\"", current_exe.display());
        for a in &args {
            launch.push_str(&format!(" \"{}\"", a.replace('"', "")));
        }
        cmd.push_str(&format!("start \"\" {}\r\n", launch));
        std::fs::write(&script, cmd)
            .map_err(|e| AppError::internal(format!("write script: {e}")))?;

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

        let data_dir = std::path::PathBuf::from(&node.data_dir);
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            let _ = tokio::task::spawn_blocking(move || {
                crate::desktop::close_ui_windows(&data_dir);
                // Значок убирается до выхода (иначе в трее остаётся «призрачный» до наведения мыши).
                let _ = crate::tray::hide_and_wait(std::time::Duration::from_secs(2));
            })
            .await;
            std::process::exit(0);
        });
        Ok(())
    }
}

/// Проверенный скачанный релиз: файл, манифест и подпись.
pub struct Downloaded {
    pub version: String,
    pub asset_name: String,
    pub bytes: Vec<u8>,
    pub manifest: Vec<u8>,
    pub signatures: Value,
}

/// Скачать с GitHub файл релиза (`installed` — установщик), манифест и подпись и проверить подпись владельца, хеш и
/// версию (`allow_same` — та же версия допускается: установка из portable; более старая — никогда).
async fn download_verified(installed: bool, allow_same: bool) -> AppResult<Downloaded> {
    let check = check_latest(installed).await?;
    let latest = check["latest"].as_str().unwrap_or_default();
    let wanted = !latest.is_empty()
        && (is_newer(latest, CURRENT_VERSION) || (allow_same && latest == CURRENT_VERSION));
    if !wanted {
        return Err(AppError::bad_request("no newer version available"));
    }
    let url = check
        .get("asset_url")
        .and_then(|v| v.as_str())
        .ok_or_else(|| {
            if installed {
                AppError::bad_request(
                    "the latest release has no installer (MultiStation-Setup-*.exe)",
                )
                .with_code("no_installer")
            } else {
                AppError::internal("release has no suitable asset")
            }
        })?;
    // Обновление принимается только с подписанным манифестом владельца.
    let (Some(manifest_url), Some(signature_url)) = (
        check
            .get("manifest_url")
            .and_then(|v| v.as_str())
            .map(str::to_string),
        check
            .get("signature_url")
            .and_then(|v| v.as_str())
            .map(str::to_string),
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
    let parsed = crate::release::verify_release_asset(
        &manifest,
        &signatures,
        &asset_name,
        &bytes,
        CURRENT_VERSION,
        crate::release::OFFICIAL_PUBLIC_KEYS,
        crate::release::REQUIRED_SIGNATURES,
        allow_same,
    )?;
    Ok(Downloaded {
        version: parsed["version"].as_str().unwrap_or_default().to_string(),
        asset_name,
        bytes: bytes.to_vec(),
        manifest: manifest.to_vec(),
        signatures,
    })
}

/// Последний подписанный установщик Windows (кнопка «Установить программу» в portable и прежней установке).
pub async fn download_setup(allow_same: bool) -> AppResult<Downloaded> {
    download_verified(true, allow_same).await
}

/// Сохраняет проверенный манифест (самопроверка после обновления) в `update/trusted`.
fn save_trusted(dir: &std::path::Path, manifest: &[u8], signatures: &Value) -> AppResult<()> {
    let trusted = dir.join("trusted");
    std::fs::create_dir_all(&trusted)
        .map_err(|e| AppError::internal(format!("trusted dir: {e}")))?;
    std::fs::write(trusted.join(crate::release::MANIFEST_FILE), manifest)
        .and_then(|_| {
            std::fs::write(
                trusted.join(crate::release::SIGNATURE_FILE),
                signatures.to_string(),
            )
        })
        .map_err(|e| AppError::internal(format!("save manifest: {e}")))
}

/// POST /api/update/apply — скачать новую версию и установить: установленной в Program Files программе — через
/// подписанный установщик (окно UAC, потом перезапуск), остальным — подменой файла и перезапуском.
pub async fn apply_update(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    // Установка новой версии — действие взрослого, как и обновление из файла и через семью (до скачивания).
    require_adult_for_update(&node)?;
    let installed = installed_mode();
    let rel = download_verified(installed, false).await?;
    crate::status::check_not_revoked(&node, &rel.version)?;
    let dir = update_dir(&node);
    std::fs::create_dir_all(&dir).map_err(|e| AppError::internal(format!("update dir: {e}")))?;
    if installed {
        save_trusted(&dir, &rel.manifest, &rel.signatures)?;
        crate::install_mode::run_installer(&node, &rel.bytes, &rel.asset_name, &rel.version, true)?;
        return Ok(Json(json!({
            "ok": true,
            "restarting": false,
            "installing": false,
            "installer": true,
            "version": rel.version,
        })));
    }
    let new_path = dir.join("dpp-new.exe");
    install_verified(
        &node,
        &dir,
        &new_path,
        &rel.bytes,
        &rel.manifest,
        &rel.signatures,
        &rel.asset_name,
    )?;

    Ok(Json(json!({
        "ok": true,
        "restarting": !cfg!(target_os = "android"),
        "installing": cfg!(target_os = "android"),
        "version": rel.version,
    })))
}

// ---------- Обновление из файла (без интернета) ----------
// Пользователь приносит три файла любым путём (флешка, мессенджер, почта): программу,
// манифест и подпись. Подлинность определяет только подпись владельца, путь доставки не важен.

/// Имя переносимой сборки Windows; на Android имя APK берётся из манифеста (`*-android.apk`).
pub const OFFLINE_ASSET: &str = "dpp-windows-x64.exe";
const STAGED_KINDS: [&str; 3] = ["asset", "manifest", "signature"];

pub(crate) fn staged_dir(node: &Node) -> PathBuf {
    update_dir(node).join("staged")
}

pub(crate) fn require_adult_for_update(node: &Arc<Node>) -> AppResult<()> {
    if crate::location::current_role(node) != "adult" {
        return Err(AppError::forbidden(
            "updates can be installed only by an adult",
        ));
    }
    Ok(())
}

pub struct StagedRelease {
    pub version: String,
    pub asset_name: String,
    pub bytes: Vec<u8>,
    pub manifest: Vec<u8>,
    pub signatures: Value,
}

fn verify_staged_for(
    dir: &std::path::Path,
    current: &str,
    trusted: &[&str],
    required: usize,
    android: bool,
) -> AppResult<StagedRelease> {
    let read = |k: &str| {
        std::fs::read(dir.join(k)).map_err(|_| {
            AppError::bad_request("upload the program file, the manifest and the signature first")
        })
    };
    let (bytes, manifest, sig_raw) = (read("asset")?, read("manifest")?, read("signature")?);
    let signatures: Value = serde_json::from_slice(&sig_raw)
        .map_err(|_| AppError::forbidden("signature file is malformed"))?;
    let manifest_value: Value = serde_json::from_slice(&manifest)
        .map_err(|_| AppError::forbidden("release manifest is malformed"))?;
    // На ПК принесённым файлом может быть и программа, и установщик: какой это, решает хеш из манифеста.
    let default_name =
        platform_asset_in(&manifest_value, android).unwrap_or_else(|| OFFLINE_ASSET.to_string());
    let asset_name = if android {
        default_name
    } else {
        let hash = crate::crypto::sha256_hex(&bytes);
        setup_asset_in(&manifest_value)
            .filter(|n| {
                manifest_value["assets"][n.as_str()]
                    .as_str()
                    .is_some_and(|h| h.eq_ignore_ascii_case(&hash))
            })
            .unwrap_or(default_name)
    };
    let parsed = crate::release::verify_update(
        &manifest,
        &signatures,
        &asset_name,
        &bytes,
        current,
        trusted,
        required,
    )?;
    Ok(StagedRelease {
        version: parsed["version"].as_str().unwrap_or_default().to_string(),
        asset_name,
        bytes,
        manifest,
        signatures,
    })
}

/// Проверяет три файла из каталога: подпись, версия новее, хэш программы совпадает с манифестом.
/// На Android программа — APK из манифеста (`*-android.apk`), на ПК — переносимая сборка.
pub fn verify_staged_with(
    dir: &std::path::Path,
    current: &str,
    trusted: &[&str],
    required: usize,
) -> AppResult<StagedRelease> {
    verify_staged_for(dir, current, trusted, required, cfg!(target_os = "android"))
}

/// POST /api/update/stage?kind=asset|manifest|signature — принять один файл (сырые байты).
pub async fn stage_file(
    State(node): State<Arc<Node>>,
    axum::extract::Query(q): axum::extract::Query<std::collections::HashMap<String, String>>,
    body: axum::body::Bytes,
) -> AppResult<Json<Value>> {
    require_adult_for_update(&node)?;
    let kind = q.get("kind").map(String::as_str).unwrap_or("");
    if !STAGED_KINDS.contains(&kind) {
        return Err(AppError::bad_request(
            "kind must be asset, manifest or signature",
        ));
    }
    if body.is_empty() {
        return Err(AppError::bad_request("empty file"));
    }
    if kind != "asset" && body.len() > 1024 * 1024 {
        return Err(AppError::bad_request(
            "manifest and signature files must be small",
        ));
    }
    let dir = staged_dir(&node);
    std::fs::create_dir_all(&dir).map_err(|e| AppError::internal(format!("staging dir: {e}")))?;
    std::fs::write(dir.join(kind), &body)
        .map_err(|e| AppError::internal(format!("stage file: {e}")))?;
    Ok(Json(json!({ "staged": kind, "size": body.len() })))
}

/// POST /api/update/verify-staged — проверить загруженные файлы, ничего не устанавливая.
pub async fn verify_staged(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    require_adult_for_update(&node)?;
    let keys = crate::update_share::trusted_keys();
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    let r = verify_staged_with(
        &staged_dir(&node),
        CURRENT_VERSION,
        &refs,
        crate::release::REQUIRED_SIGNATURES,
    );
    let r = r.and_then(|rel| crate::status::check_not_revoked(&node, &rel.version).map(|_| rel));
    match r {
        Ok(rel) => Ok(Json(
            json!({ "ok": true, "version": rel.version, "current": CURRENT_VERSION }),
        )),
        Err(e) => {
            crate::applog::important(
                &node,
                "warn",
                "update",
                "Файл обновления не прошёл проверку",
                &e.message,
            );
            Err(e)
        }
    }
}

/// POST /api/update/install-staged — проверить ещё раз и установить (на ПК — с перезапуском, на Android — установщик APK).
pub async fn install_staged(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    require_adult_for_update(&node)?;
    if !cfg!(windows) && !cfg!(target_os = "android") {
        return Err(AppError::bad_request(
            "installing from a file is supported on Windows and Android only",
        ));
    }
    let dir = update_dir(&node);
    let keys = crate::update_share::trusted_keys();
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    let rel = match verify_staged_with(
        &staged_dir(&node),
        CURRENT_VERSION,
        &refs,
        crate::release::REQUIRED_SIGNATURES,
    ) {
        Ok(r) => r,
        Err(e) => {
            crate::applog::important(
                &node,
                "warn",
                "update",
                "Установка из файла отклонена",
                &e.message,
            );
            return Err(e);
        }
    };
    crate::status::check_not_revoked(&node, &rel.version)?;
    let setup = crate::install_mode::is_setup_asset(&rel.asset_name);
    if installed_mode() && !setup {
        return Err(AppError::bad_request(
            "the program is installed in Program Files: bring the installer MultiStation-Setup-<version>.exe instead of the program file",
        )
        .with_code("installer_required"));
    }
    if setup {
        // Установленная — тихое обновление установщиком; portable и прежняя — обычный мастер установки.
        std::fs::create_dir_all(&dir)
            .map_err(|e| AppError::internal(format!("update dir: {e}")))?;
        // Только установленной: у portable и прежней манифест новой версии вытеснил бы манифест работающего exe, и
        // после отмены установки самопроверка сочла бы программу изменённой.
        if installed_mode() {
            save_trusted(&dir, &rel.manifest, &rel.signatures)?;
        }
        crate::install_mode::run_installer(
            &node,
            &rel.bytes,
            &rel.asset_name,
            &rel.version,
            installed_mode(),
        )?;
        let _ = std::fs::remove_dir_all(staged_dir(&node));
        return Ok(Json(json!({
            "ok": true,
            "restarting": false,
            "installing": false,
            "installer": true,
            "version": rel.version,
        })));
    }
    let new_path = dir.join("dpp-new.exe");
    install_verified(
        &node,
        &dir,
        &new_path,
        &rel.bytes,
        &rel.manifest,
        &rel.signatures,
        &rel.asset_name,
    )?;
    let _ = std::fs::remove_dir_all(staged_dir(&node));
    Ok(Json(json!({
        "ok": true,
        "restarting": !cfg!(target_os = "android"),
        "installing": cfg!(target_os = "android"),
        "version": rel.version,
    })))
}

/// DELETE /api/update/staged — удалить загруженные файлы.
pub async fn clear_staged(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    require_adult_for_update(&node)?;
    let _ = std::fs::remove_dir_all(staged_dir(&node));
    Ok(Json(json!({ "cleared": true })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stage(dir: &std::path::Path, asset: &[u8], manifest: &[u8], sigs: &Value) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("asset"), asset).unwrap();
        std::fs::write(dir.join("manifest"), manifest).unwrap();
        std::fs::write(dir.join("signature"), sigs.to_string()).unwrap();
    }

    fn signed(version: &str, asset: &[u8]) -> (Vec<u8>, Value, String) {
        let sk = crate::crypto::generate_signing_key();
        let seed = crate::crypto::b64_encode(&sk.to_bytes());
        let manifest = serde_json::to_vec(&json!({
            "version": version,
            "assets": { OFFLINE_ASSET: crate::crypto::sha256_hex(asset) },
        }))
        .unwrap();
        let sigs =
            json!({ "signatures": [crate::release::sign_manifest(&manifest, &seed).unwrap()] });
        (manifest, sigs, crate::crypto::public_key_b64(&sk))
    }

    #[test]
    fn staged_release_accepts_only_signed_newer_matching_files() {
        let dir = tempfile::tempdir().unwrap();
        let asset = b"new program bytes";
        let (manifest, sigs, pk) = signed("9.9.9", asset);
        stage(dir.path(), asset, &manifest, &sigs);
        let ok = verify_staged_with(dir.path(), "0.2.3", &[pk.as_str()], 1).unwrap();
        assert_eq!(ok.version, "9.9.9");

        // Подменённая программа не совпадает с хэшем из манифеста.
        stage(dir.path(), b"tampered", &manifest, &sigs);
        assert!(verify_staged_with(dir.path(), "0.2.3", &[pk.as_str()], 1).is_err());

        // Подпись чужого ключа не принимается.
        stage(dir.path(), asset, &manifest, &sigs);
        let other = crate::crypto::public_key_b64(&crate::crypto::generate_signing_key());
        assert!(verify_staged_with(dir.path(), "0.2.3", &[other.as_str()], 1).is_err());

        // Старая или та же версия отклоняется (защита от отката).
        assert!(verify_staged_with(dir.path(), "9.9.9", &[pk.as_str()], 1).is_err());
        assert!(verify_staged_with(dir.path(), "10.0.0", &[pk.as_str()], 1).is_err());

        // Не хватает файлов.
        std::fs::remove_file(dir.path().join("signature")).unwrap();
        assert!(verify_staged_with(dir.path(), "0.2.3", &[pk.as_str()], 1).is_err());
    }

    #[test]
    fn android_staged_release_uses_apk_asset_from_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let apk = b"fake apk bytes";
        let exe = b"windows exe bytes";
        let sk = crate::crypto::generate_signing_key();
        let seed = crate::crypto::b64_encode(&sk.to_bytes());
        let pk = crate::crypto::public_key_b64(&sk);
        let manifest = serde_json::to_vec(&json!({
            "version": "9.9.9",
            "assets": {
                OFFLINE_ASSET: crate::crypto::sha256_hex(exe),
                "MultiStation-9.9.9-android.apk": crate::crypto::sha256_hex(apk),
            },
        }))
        .unwrap();
        let sigs =
            json!({ "signatures": [crate::release::sign_manifest(&manifest, &seed).unwrap()] });
        stage(dir.path(), apk, &manifest, &sigs);
        let ok = verify_staged_for(dir.path(), "0.2.3", &[pk.as_str()], 1, true).unwrap();
        assert_eq!(ok.asset_name, "MultiStation-9.9.9-android.apk");
        assert_eq!(ok.version, "9.9.9");
        // Подмена APK отклоняется.
        stage(dir.path(), exe, &manifest, &sigs);
        assert!(verify_staged_for(dir.path(), "0.2.3", &[pk.as_str()], 1, true).is_err());
        // Ветка ПК берёт exe из того же манифеста.
        let win = verify_staged_for(dir.path(), "0.2.3", &[pk.as_str()], 1, false).unwrap();
        assert_eq!(win.asset_name, OFFLINE_ASSET);
    }

    #[test]
    fn android_asset_is_picked_by_suffix() {
        let manifest =
            json!({ "assets": { OFFLINE_ASSET: "aa", "MultiStation-0.2.4-android.apk": "bb" } });
        assert_eq!(
            platform_asset_in(&manifest, true).as_deref(),
            Some("MultiStation-0.2.4-android.apk")
        );
        assert_eq!(
            platform_asset_in(&manifest, false).as_deref(),
            Some(OFFLINE_ASSET)
        );
        assert!(asset_matches_for(
            "MultiStation-0.2.4-android.apk",
            true,
            false
        ));
        assert!(!asset_matches_for("dpp-windows-x64.exe", true, false));
        assert!(asset_matches_for("dpp-linux-x64", false, false));
    }

    #[test]
    fn staged_installer_is_recognised_by_its_hash_in_the_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let (exe, setup) = (b"program bytes".as_slice(), b"installer bytes".as_slice());
        let sk = crate::crypto::generate_signing_key();
        let seed = crate::crypto::b64_encode(&sk.to_bytes());
        let pk = crate::crypto::public_key_b64(&sk);
        let manifest = serde_json::to_vec(&json!({
            "version": "9.9.9",
            "assets": {
                OFFLINE_ASSET: crate::crypto::sha256_hex(exe),
                "MultiStation-Setup-9.9.9.exe": crate::crypto::sha256_hex(setup),
            },
        }))
        .unwrap();
        let sigs =
            json!({ "signatures": [crate::release::sign_manifest(&manifest, &seed).unwrap()] });
        stage(dir.path(), setup, &manifest, &sigs);
        let rel = verify_staged_for(dir.path(), "0.2.9", &[pk.as_str()], 1, false).unwrap();
        assert_eq!(rel.asset_name, "MultiStation-Setup-9.9.9.exe");
        stage(dir.path(), exe, &manifest, &sigs);
        let rel = verify_staged_for(dir.path(), "0.2.9", &[pk.as_str()], 1, false).unwrap();
        assert_eq!(rel.asset_name, OFFLINE_ASSET);
        // Чужой файл не подходит ни под один хеш.
        stage(dir.path(), b"other", &manifest, &sigs);
        assert!(verify_staged_for(dir.path(), "0.2.9", &[pk.as_str()], 1, false).is_err());
        assert_eq!(
            setup_asset_in(&serde_json::from_slice(&manifest).unwrap()).as_deref(),
            Some("MultiStation-Setup-9.9.9.exe")
        );
    }

    #[test]
    fn installed_program_downloads_the_installer_and_old_versions_still_find_the_exe() {
        let assets = vec![
            json!({ "name": "MultiStation-Setup-0.3.0.exe", "browser_download_url": "https://x/s.exe" }),
            json!({ "name": OFFLINE_ASSET, "browser_download_url": "https://x/p.exe" }),
            json!({ "name": "MultiStation-0.3.0-android.apk", "browser_download_url": "https://x/a.apk" }),
        ];
        let setup = pick_asset_for(&assets, true).unwrap();
        assert_eq!(setup.0, "MultiStation-Setup-0.3.0.exe");
        // Версии 0.2.x ищут именно dpp-windows-x64.exe: он остаётся в релизе.
        assert!(asset_matches_for(OFFLINE_ASSET, false, true));
        assert!(!asset_matches_for(
            "MultiStation-Setup-0.3.0.exe",
            false,
            true
        ));
        // Без установщика в релизе установленная программа обновление не предлагает.
        assert!(pick_asset_for(&assets[1..], true).is_none());
    }

    #[test]
    fn version_compare() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("v1.10.0", "1.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
    }
}
