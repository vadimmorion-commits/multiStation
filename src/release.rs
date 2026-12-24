//! Подлинность релизов: подписанный манифест (Ed25519) и самопроверка.
//!
//! Манифест `release-manifest.json` перечисляет SHA-256 файлов релиза и
//! версию; `release-manifest.sig.json` содержит подписи ключами владельца.
//! Принимается манифест, подписанный не менее чем `REQUIRED_SIGNATURES`
//! разными ключами из `OFFICIAL_PUBLIC_KEYS`. Приватные ключи в репозитории
//! не хранятся.
//!
//! Ограничение (принято в модели угроз): открытый код нельзя защитить от того,
//! кто пересоберёт программу со своим набором ключей; проверка отличает
//! «официальную» сборку от изменённой и защищает цепочку обновления.

use crate::error::{AppError, AppResult};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Открытые ключи релизов (base64, Ed25519). Для ротации добавляйте новые.
pub const OFFICIAL_PUBLIC_KEYS: &[&str] = &["aCHoa0D84jyyoV2aZZdB+AsHiZlLtZkVesMlQPWN2Y4="];
/// Сколько разных ключей должно подписать манифест (план: 2 из 3).
pub const REQUIRED_SIGNATURES: usize = 1;
pub const MANIFEST_FILE: &str = "release-manifest.json";
pub const SIGNATURE_FILE: &str = "release-manifest.sig.json";

pub fn key_id(pk_b64: &str) -> String {
    pk_b64.chars().take(10).collect()
}

/// Подписывает манифест приватным ключом (base64 32 байта seed).
pub fn sign_manifest(manifest: &[u8], seed_b64: &str) -> AppResult<Value> {
    let seed = crate::crypto::b64_decode(seed_b64.trim())?;
    let seed: [u8; 32] = seed
        .as_slice()
        .try_into()
        .map_err(|_| AppError::bad_request("signing key must be 32 bytes (base64)"))?;
    let sk = ed25519_dalek::SigningKey::from_bytes(&seed);
    let pk = crate::crypto::public_key_b64(&sk);
    Ok(
        json!({ "key_id": key_id(&pk), "public_key": pk, "signature": crate::crypto::sign(&sk, manifest) }),
    )
}

/// Проверка подписей над точными байтами манифеста по списку доверенных ключей.
pub fn verify_manifest(
    manifest: &[u8],
    signatures: &Value,
    trusted: &[&str],
    required: usize,
) -> bool {
    let Some(list) = signatures.get("signatures").and_then(|v| v.as_array()) else {
        return false;
    };
    let mut good: Vec<&str> = Vec::new();
    for entry in list {
        let (Some(pk), Some(sig)) = (
            entry.get("public_key").and_then(|v| v.as_str()),
            entry.get("signature").and_then(|v| v.as_str()),
        ) else {
            continue;
        };
        if trusted.contains(&pk) && !good.contains(&pk) && crate::crypto::verify(pk, manifest, sig)
        {
            good.push(pk);
        }
    }
    required > 0 && good.len() >= required
}

pub fn sha256_file(path: &Path) -> AppResult<String> {
    let bytes = std::fs::read(path)?;
    Ok(crate::crypto::sha256_hex(&bytes))
}

/// Файлы манифеста рядом с программой или в каталоге данных (после обновления).
fn manifest_candidates(data_dir: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
    {
        dirs.push(dir);
    }
    dirs.push(data_dir.join("update").join("trusted"));
    dirs
}

/// Самопроверка запущенной программы: official / modified / unofficial.
pub fn self_check_with(exe: &Path, dirs: &[PathBuf], trusted: &[&str], required: usize) -> Value {
    // Рядом с программой может лежать манифест прежней версии (от установщика), а проверенный манифест
    // свежего обновления хранится в папке данных: достаточно, чтобы подошёл любой из них.
    let mut first: Option<Value> = None;
    for dir in dirs {
        let (m, s) = (dir.join(MANIFEST_FILE), dir.join(SIGNATURE_FILE));
        let (Ok(manifest), Ok(sig_text)) = (std::fs::read(&m), std::fs::read_to_string(&s)) else {
            continue;
        };
        let Ok(sigs) = serde_json::from_str::<Value>(&sig_text) else {
            continue;
        };
        if !verify_manifest(&manifest, &sigs, trusted, required) {
            first.get_or_insert(
                json!({ "state": "unofficial", "reason": "manifest signature is not valid" }),
            );
            continue;
        }
        let parsed: Value = serde_json::from_slice(&manifest).unwrap_or_else(|_| json!({}));
        let name = exe
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let expected = parsed["assets"]
            .as_object()
            .and_then(|a| a.get(&name).or_else(|| a.get("dpp-windows-x64.exe")))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let actual = sha256_file(exe).unwrap_or_default();
        let version = parsed["version"].clone();
        let result = match expected {
            Some(e) if e.eq_ignore_ascii_case(&actual) => {
                return json!({ "state": "official", "version": version })
            }
            Some(_) => {
                json!({ "state": "modified", "version": version, "reason": "program file differs from the signed release" })
            }
            None => json!({ "state": "unofficial", "reason": "manifest does not list this file" }),
        };
        first.get_or_insert(result);
    }
    first.unwrap_or_else(|| json!({ "state": "unofficial", "reason": "no signed manifest found (development or third-party build)" }))
}

pub fn self_check(data_dir: &Path) -> Value {
    // На Android подлинность определяет приложение: отпечаток сертификата APK
    // сверяется со вшитым OFFICIAL_CERT_SHA256 и передаётся в ядро через JNI.
    #[cfg(target_os = "android")]
    {
        let _ = data_dir;
        return if crate::android::official_build() {
            json!({
                "state": "official",
                "current_version": crate::update::CURRENT_VERSION,
                "signature": "android apk certificate",
            })
        } else {
            json!({
                "state": "unofficial",
                "reason": "APK certificate does not match the official fingerprint",
                "current_version": crate::update::CURRENT_VERSION,
            })
        };
    }
    #[cfg(not(target_os = "android"))]
    match std::env::current_exe() {
        Ok(exe) => {
            let mut v = self_check_with(
                &exe,
                &manifest_candidates(data_dir),
                OFFICIAL_PUBLIC_KEYS,
                REQUIRED_SIGNATURES,
            );
            v["current_version"] = json!(crate::update::CURRENT_VERSION);
            v
        }
        Err(e) => json!({ "state": "unofficial", "reason": format!("cannot locate program: {e}") }),
    }
}

/// Разрешено ли на этой сборке назначать ограниченные роли (детское устройство).
/// Только официальная сборка; для разработки: отладочная сборка или сборка с фичей `dev-unofficial`
/// и переменной `DPP_ALLOW_UNOFFICIAL=1`. В релизный exe этой переменной нет вообще.
pub fn require_official_for_restricted(data_dir: &Path) -> crate::error::AppResult<()> {
    if cfg!(debug_assertions) || dev_unofficial_override() {
        return Ok(());
    }
    restricted_allowed(
        self_check(data_dir)["state"]
            .as_str()
            .unwrap_or("unofficial"),
    )
}

#[cfg(feature = "dev-unofficial")]
fn dev_unofficial_override() -> bool {
    std::env::var("DPP_ALLOW_UNOFFICIAL")
        .map(|v| v == "1")
        .unwrap_or(false)
}

#[cfg(not(feature = "dev-unofficial"))]
fn dev_unofficial_override() -> bool {
    false
}

fn restricted_allowed(state: &str) -> crate::error::AppResult<()> {
    if state == "official" {
        Ok(())
    } else {
        Err(crate::error::AppError::forbidden(
            "child devices can only be set up on an official build: install the signed release",
        ))
    }
}

/// Проверка скачанного обновления: манифест подписан, версия новее, хэш файла совпал.
pub fn verify_update(
    manifest: &[u8],
    signatures: &Value,
    asset_name: &str,
    downloaded: &[u8],
    current_version: &str,
    trusted: &[&str],
    required: usize,
) -> AppResult<Value> {
    verify_release_asset(
        manifest,
        signatures,
        asset_name,
        downloaded,
        current_version,
        trusted,
        required,
        false,
    )
}

/// Как [`verify_update`]; `allow_same` допускает ту же версию (установка программы из portable той же версии).
/// Более старая версия не принимается никогда (защита от отката).
#[allow(clippy::too_many_arguments)]
pub fn verify_release_asset(
    manifest: &[u8],
    signatures: &Value,
    asset_name: &str,
    downloaded: &[u8],
    current_version: &str,
    trusted: &[&str],
    required: usize,
    allow_same: bool,
) -> AppResult<Value> {
    if !verify_manifest(manifest, signatures, trusted, required) {
        return Err(AppError::forbidden(
            "release manifest signature is not valid",
        ));
    }
    let parsed: Value = serde_json::from_slice(manifest)
        .map_err(|_| AppError::forbidden("release manifest is malformed"))?;
    let version = parsed["version"].as_str().unwrap_or_default().to_string();
    let same = allow_same
        && !version.is_empty()
        && !crate::update::is_newer(&version, current_version)
        && !crate::update::is_newer(current_version, &version);
    if !same && !crate::update::is_newer(&version, current_version) {
        return Err(AppError::forbidden(
            "signed release is not newer than the installed version",
        ));
    }
    let expected = parsed["assets"][asset_name].as_str().unwrap_or_default();
    if expected.is_empty() || !expected.eq_ignore_ascii_case(&crate::crypto::sha256_hex(downloaded))
    {
        return Err(AppError::forbidden(
            "downloaded file does not match the signed manifest",
        ));
    }
    Ok(parsed)
}

/// Команда `dpp release-keygen`: пара ключей (seed хранится у владельца вне репозитория).
pub fn keygen(out: &Path) -> AppResult<String> {
    let sk = crate::crypto::generate_signing_key();
    std::fs::write(out, crate::crypto::b64_encode(&sk.to_bytes()))?;
    Ok(crate::crypto::public_key_b64(&sk))
}

/// Команда `dpp release-sign`: манифест и подпись для набора файлов.
pub fn sign_release(
    version: &str,
    assets: &[PathBuf],
    key_file: &Path,
    out_dir: &Path,
) -> AppResult<()> {
    let seed = std::fs::read_to_string(key_file)?;
    let mut map = serde_json::Map::new();
    for a in assets {
        let name = a
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        map.insert(name, json!(sha256_file(a)?));
    }
    // Зеркала обновлений попадают в подписанный манифест (список через запятую в DPP_RELEASE_MIRRORS).
    let mirrors: Vec<String> = match std::env::var("DPP_RELEASE_MIRRORS") {
        Ok(v) => v
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(crate::mirrors::normalize_url)
            .collect::<AppResult<_>>()?,
        Err(_) => Vec::new(),
    };
    let manifest = serde_json::to_vec_pretty(&json!({
        "version": version.trim_start_matches('v'),
        "issued_at": crate::crypto::now_rfc3339(),
        "assets": map,
        "mirrors": mirrors,
    }))
    .map_err(|e| AppError::internal(e.to_string()))?;
    let sig = sign_manifest(&manifest, &seed)?;
    std::fs::write(out_dir.join(MANIFEST_FILE), &manifest)?;
    std::fs::write(
        out_dir.join(SIGNATURE_FILE),
        serde_json::to_vec_pretty(&json!({ "signatures": [sig] })).unwrap_or_default(),
    )?;
    Ok(())
}

/// Добавляет ещё одну подпись (вторым ключом) к уже подписанному файлу (манифест релиза или статус).
/// Повторная подпись тем же ключом не добавляется. Файл подписи переписывается целиком.
pub fn cosign(file: &Path, sig_file: &Path, key_file: &Path) -> AppResult<String> {
    let seed = std::fs::read_to_string(key_file)?;
    let data = std::fs::read(file)?;
    let mut sigs: Value = serde_json::from_slice(&std::fs::read(sig_file)?)
        .map_err(|e| AppError::bad_request(format!("signature file is not valid JSON: {e}")))?;
    let entry = sign_manifest(&data, &seed)?;
    let pk = entry["public_key"].as_str().unwrap_or_default().to_string();
    let list = sigs
        .get_mut("signatures")
        .and_then(|v| v.as_array_mut())
        .ok_or_else(|| AppError::bad_request("signature file has no `signatures` array"))?;
    if list
        .iter()
        .any(|e| e.get("public_key").and_then(|v| v.as_str()) == Some(pk.as_str()))
    {
        return Err(AppError::bad_request(
            "this key has already signed the file",
        ));
    }
    list.push(entry);
    std::fs::write(
        sig_file,
        serde_json::to_vec_pretty(&sigs).unwrap_or_default(),
    )?;
    Ok(pk)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cosign_adds_second_signature_once_and_threshold_two_works() {
        let dir =
            std::env::temp_dir().join(format!("dpp-cosign-{}", crate::crypto::random_token()));
        std::fs::create_dir_all(&dir).unwrap();
        let (k1, p1) = key();
        let (k2, p2) = key();
        let (_, p3) = key();
        let key1 = dir.join("k1");
        let key2 = dir.join("k2");
        std::fs::write(&key1, &k1).unwrap();
        std::fs::write(&key2, &k2).unwrap();
        let manifest = dir.join("release-manifest.json");
        std::fs::write(&manifest, br#"{"version":"9.9.9","assets":{}}"#).unwrap();
        let sig = dir.join("release-manifest.sig.json");
        let first = sign_manifest(&std::fs::read(&manifest).unwrap(), &k1).unwrap();
        std::fs::write(
            &sig,
            serde_json::to_vec(&json!({ "signatures": [first] })).unwrap(),
        )
        .unwrap();
        let trusted = [p1.as_str(), p2.as_str(), p3.as_str()];
        let check = |n: usize| {
            verify_manifest(
                &std::fs::read(&manifest).unwrap(),
                &serde_json::from_slice(&std::fs::read(&sig).unwrap()).unwrap(),
                &trusted,
                n,
            )
        };
        assert!(check(1) && !check(2), "одной подписи мало для порога 2");
        assert_eq!(cosign(&manifest, &sig, &key2).unwrap(), p2);
        assert!(check(2), "две разные подписи проходят порог 2");
        assert!(
            cosign(&manifest, &sig, &key2).is_err(),
            "повтор тем же ключом отклоняется"
        );
        assert!(cosign(&manifest, &sig, &key1).is_err());
        // подпись над другим содержимым не засчитывается
        std::fs::write(&manifest, br#"{"version":"9.9.9","assets":{"x":"y"}}"#).unwrap();
        assert!(!check(1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn restricted_roles_need_official_build() {
        assert!(restricted_allowed("official").is_ok());
        assert!(restricted_allowed("unofficial").is_err());
        assert!(restricted_allowed("modified").is_err());
    }

    fn key() -> (String, String) {
        let sk = crate::crypto::generate_signing_key();
        (
            crate::crypto::b64_encode(&sk.to_bytes()),
            crate::crypto::public_key_b64(&sk),
        )
    }

    #[test]
    fn manifest_signature_roundtrip_and_tamper() {
        let (seed, pk) = key();
        let manifest = br#"{"version":"9.9.9","assets":{}}"#;
        let sigs = json!({ "signatures": [sign_manifest(manifest, &seed).unwrap()] });
        assert!(verify_manifest(manifest, &sigs, &[pk.as_str()], 1));
        // подмена содержимого
        assert!(!verify_manifest(
            br#"{"version":"9.9.9","assets":{"x":"y"}}"#,
            &sigs,
            &[pk.as_str()],
            1
        ));
        // чужой ключ не доверенный
        let (_, other) = key();
        assert!(!verify_manifest(manifest, &sigs, &[other.as_str()], 1));
        // пустой список подписей и нулевой порог
        assert!(!verify_manifest(
            manifest,
            &json!({"signatures": []}),
            &[pk.as_str()],
            1
        ));
        assert!(!verify_manifest(manifest, &sigs, &[pk.as_str()], 0));
    }

    #[test]
    fn two_of_three_threshold_needs_distinct_keys() {
        let (s1, p1) = key();
        let (s2, p2) = key();
        let (_, p3) = key();
        let trusted = [p1.as_str(), p2.as_str(), p3.as_str()];
        let m = b"manifest";
        let one = sign_manifest(m, &s1).unwrap();
        // одна и та же подпись дважды не даёт двух ключей
        assert!(!verify_manifest(
            m,
            &json!({"signatures": [one.clone(), one.clone()]}),
            &trusted,
            2
        ));
        assert!(verify_manifest(
            m,
            &json!({"signatures": [one, sign_manifest(m, &s2).unwrap()]}),
            &trusted,
            2
        ));
    }

    #[test]
    fn update_requires_newer_version_and_matching_hash() {
        let (seed, pk) = key();
        let file = b"new-binary";
        let manifest = serde_json::to_vec(&json!({
            "version": "0.3.0",
            "assets": { "dpp-windows-x64.exe": crate::crypto::sha256_hex(file) }
        }))
        .unwrap();
        let sigs = json!({ "signatures": [sign_manifest(&manifest, &seed).unwrap()] });
        let t = [pk.as_str()];
        assert!(verify_update(
            &manifest,
            &sigs,
            "dpp-windows-x64.exe",
            file,
            "0.2.3",
            &t,
            1
        )
        .is_ok());
        assert!(verify_update(
            &manifest,
            &sigs,
            "dpp-windows-x64.exe",
            b"tampered",
            "0.2.3",
            &t,
            1
        )
        .is_err());
        assert!(
            verify_update(
                &manifest,
                &sigs,
                "dpp-windows-x64.exe",
                file,
                "0.3.0",
                &t,
                1
            )
            .is_err(),
            "no downgrade/replay"
        );
        assert!(verify_update(&manifest, &sigs, "other.exe", file, "0.2.3", &t, 1).is_err());
    }

    #[test]
    fn installing_the_same_version_is_allowed_only_explicitly_and_never_older() {
        let (seed, pk) = key();
        let file = b"setup-bytes";
        let manifest = serde_json::to_vec(&json!({
            "version": "0.3.0",
            "assets": { "MultiStation-Setup-0.3.0.exe": crate::crypto::sha256_hex(file) }
        }))
        .unwrap();
        let sigs = json!({ "signatures": [sign_manifest(&manifest, &seed).unwrap()] });
        let t = [pk.as_str()];
        let name = "MultiStation-Setup-0.3.0.exe";
        let check = |current: &str, allow_same: bool, bytes: &[u8]| {
            verify_release_asset(&manifest, &sigs, name, bytes, current, &t, 1, allow_same).is_ok()
        };
        // Установка из portable той же версии: только с allow_same.
        assert!(check("0.3.0", true, file));
        assert!(!check("0.3.0", false, file));
        // Более старая версия не ставится никогда (защита от отката), подменённый файл — тоже.
        assert!(!check("0.3.1", true, file));
        assert!(!check("0.3.0", true, b"tampered"));
        assert!(check("0.2.9", false, file));
    }

    #[test]
    fn signed_manifest_carries_the_mirror_list() {
        let dir =
            std::env::temp_dir().join(format!("dpp-release-m-{}", crate::crypto::random_token()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("dpp.exe");
        std::fs::write(&exe, b"binary").unwrap();
        let (seed, pk) = key();
        let key_file = dir.join("k");
        std::fs::write(&key_file, &seed).unwrap();
        std::env::set_var(
            "DPP_RELEASE_MIRRORS",
            "https://a.example/dpp/, https://b.example",
        );
        sign_release("0.2.5", std::slice::from_ref(&exe), &key_file, &dir).unwrap();
        std::env::remove_var("DPP_RELEASE_MIRRORS");
        let manifest = std::fs::read(dir.join(MANIFEST_FILE)).unwrap();
        let parsed: Value = serde_json::from_slice(&manifest).unwrap();
        assert_eq!(
            parsed["mirrors"],
            json!(["https://a.example/dpp", "https://b.example"])
        );
        // Список зеркал защищён подписью вместе со всем манифестом.
        let sigs: Value =
            serde_json::from_slice(&std::fs::read(dir.join(SIGNATURE_FILE)).unwrap()).unwrap();
        assert!(verify_manifest(&manifest, &sigs, &[pk.as_str()], 1));
        let mut forged = parsed.clone();
        forged["mirrors"] = json!(["https://evil.example"]);
        assert!(!verify_manifest(
            &serde_json::to_vec(&forged).unwrap(),
            &sigs,
            &[pk.as_str()],
            1
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn self_check_states() {
        let dir =
            std::env::temp_dir().join(format!("dpp-release-{}", crate::crypto::random_token()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("dpp.exe");
        std::fs::write(&exe, b"binary-v1").unwrap();
        let (seed, pk) = key();
        let t = [pk.as_str()];
        // без манифеста
        assert_eq!(
            self_check_with(&exe, std::slice::from_ref(&dir), &t, 1)["state"],
            "unofficial"
        );
        let key_file = dir.join("k");
        std::fs::write(&key_file, &seed).unwrap();
        sign_release("0.2.4", std::slice::from_ref(&exe), &key_file, &dir).unwrap();
        assert_eq!(
            self_check_with(&exe, std::slice::from_ref(&dir), &t, 1)["state"],
            "official"
        );
        // файл изменён после подписания
        std::fs::write(&exe, b"binary-patched").unwrap();
        assert_eq!(
            self_check_with(&exe, std::slice::from_ref(&dir), &t, 1)["state"],
            "modified"
        );
        // старый манифест рядом, свежий проверенный в другой папке: подходит второй
        let other = dir.join("trusted");
        std::fs::create_dir_all(&other).unwrap();
        let old_dir = dir.join("old");
        std::fs::create_dir_all(&old_dir).unwrap();
        std::fs::copy(dir.join(MANIFEST_FILE), other.join(MANIFEST_FILE)).unwrap();
        std::fs::copy(dir.join(SIGNATURE_FILE), other.join(SIGNATURE_FILE)).unwrap();
        std::fs::write(&exe, b"binary-v1").unwrap();
        let (m_old, s_old) = (old_dir.join(MANIFEST_FILE), old_dir.join(SIGNATURE_FILE));
        let old_exe = dir.join("old.exe");
        std::fs::write(&old_exe, b"binary-v0").unwrap();
        sign_release("0.2.3", std::slice::from_ref(&old_exe), &key_file, &old_dir).unwrap();
        assert!(m_old.exists() && s_old.exists());
        // exe от версии 0.2.4, рядом манифест 0.2.3 (старый), в trusted — манифест 0.2.4
        let renamed = dir.join("dpp.exe");
        assert_eq!(
            self_check_with(&renamed, &[old_dir.clone(), other.clone()], &t, 1)["state"],
            "official"
        );
        assert_eq!(
            self_check_with(&renamed, std::slice::from_ref(&old_dir), &t, 1)["state"],
            "unofficial"
        );
        std::fs::write(&exe, b"binary-patched").unwrap();
        // манифест подменён
        std::fs::write(
            dir.join(MANIFEST_FILE),
            b"{\"version\":\"0.2.4\",\"assets\":{}}",
        )
        .unwrap();
        assert_eq!(
            self_check_with(&exe, std::slice::from_ref(&dir), &t, 1)["state"],
            "unofficial"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
