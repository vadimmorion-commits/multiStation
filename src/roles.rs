//! Роли устройства и подписанная политика ограничений.
//! Политика хранится в базе вместе с подписью ключом узла: при несовпадении
//! подписи действует режим «политика не получена» (безопасные ограничения).

use crate::error::{AppError, AppResult};
use crate::platform::FsProvider;
use serde_json::{json, Value};
use std::path::Path;

pub const ROLE_ADULT: &str = "adult";
pub const ROLE_CHILD: &str = "child";

/// Подпись политики ключом узла (SHA-256 от ключа и канонического текста).
pub fn sign_policy(key: &str, canonical: &str) -> String {
    crate::crypto::sha256_hex(format!("{key}|{canonical}").as_bytes())
}

pub fn verify_policy(key: &str, canonical: &str, signature: &str) -> bool {
    sign_policy(key, canonical) == signature
}

fn normalize_role(value: &Value) -> AppResult<String> {
    let role = value
        .get("role")
        .and_then(|r| r.as_str())
        .unwrap_or(ROLE_ADULT);
    if role != ROLE_ADULT && role != ROLE_CHILD {
        return Err(AppError::bad_request("role must be 'adult' or 'child'"));
    }
    Ok(role.to_string())
}

/// Каноническое представление политики: фиксированный порядок полей.
fn canonical_policy(role: &str, input: &Value) -> String {
    let r = input
        .get("restrictions")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let get_bool = |k: &str, d: bool| r.get(k).and_then(|v| v.as_bool()).unwrap_or(d);
    let get_str = |k: &str, d: &str| r.get(k).and_then(|v| v.as_str()).unwrap_or(d).to_string();
    serde_json::to_string(&json!({
        "role": role,
        "restrictions": {
            "blocked_categories": r.get("blocked_categories").cloned().unwrap_or_else(|| json!(["adult", "gambling", "violence"])),
            "blocked_paths": r.get("blocked_paths").cloned().unwrap_or_else(|| json!([])),
            "allow_new_devices": get_bool("allow_new_devices", role != ROLE_CHILD),
            "allow_file_delete": get_bool("allow_file_delete", role != ROLE_CHILD),
            "allow_settings": get_bool("allow_settings", false),
            "time_limit": get_str("time_limit", ""),
        }
    }))
    .unwrap_or_default()
}

/// Проверяет, разрешён ли доступ к пути с учётом канонизации и симлинков.
pub fn path_allowed(policy: &Value, path: &str) -> bool {
    let blocked: Vec<String> = policy["restrictions"]["blocked_paths"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str())
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default();
    if blocked.is_empty() {
        return true;
    }
    let fs = crate::platform::current();
    let real = fs
        .canonicalize(Path::new(path))
        .unwrap_or_else(|_| std::path::PathBuf::from(path));
    let real_str = real.to_string_lossy().replace('\\', "/").to_lowercase();
    !blocked.iter().any(|b| {
        let b_real = fs
            .canonicalize(Path::new(b))
            .map(|p| p.to_string_lossy().replace('\\', "/").to_lowercase())
            .unwrap_or_else(|_| b.replace('\\', "/").to_lowercase());
        !b_real.is_empty() && real_str.starts_with(&b_real)
    })
}

pub fn build_policy(role: &str, input: &Value) -> String {
    canonical_policy(role, input)
}

pub fn parse_role(input: &Value) -> AppResult<String> {
    normalize_role(input)
}

/// Публичное представление ограничений по умолчанию для режима «политика не получена».
/// Политика устройства, которое никто не настраивал: взрослое, без ограничений
/// (решение владельца: без детской настройки устройство взрослое).
pub fn unconfigured_policy() -> Value {
    let canonical = canonical_policy(ROLE_ADULT, &json!({}));
    serde_json::from_str(&canonical).unwrap_or_else(|_| json!({}))
}

/// Политика при подменённой подписи: ограничения ребёнка.
pub fn default_policy() -> Value {
    let canonical = canonical_policy(ROLE_CHILD, &json!({}));
    serde_json::from_str(&canonical).unwrap_or_else(|_| json!({}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_signature_roundtrip_and_tamper() {
        let key = "node-secret";
        let canonical = build_policy(
            ROLE_CHILD,
            &json!({"restrictions": {"allow_settings": false}}),
        );
        let sig = sign_policy(key, &canonical);
        assert!(verify_policy(key, &canonical, &sig));
        assert!(!verify_policy(
            key,
            &canonical.replace("child", "adult"),
            &sig
        ));
        assert!(!verify_policy("other", &canonical, &sig));
    }

    #[test]
    fn role_validation() {
        assert_eq!(parse_role(&json!({"role": "child"})).unwrap(), "child");
        assert_eq!(parse_role(&json!({"role": "adult"})).unwrap(), "adult");
        assert!(parse_role(&json!({"role": "admin"})).is_err());
    }

    #[test]
    fn blocked_paths_respect_canonicalization() {
        let dir = std::env::temp_dir().join(format!("dpp-roles-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let blocked = dir.join("games");
        std::fs::create_dir_all(&blocked).unwrap();
        let file = blocked.join("secret.txt");
        std::fs::write(&file, b"x").unwrap();
        let policy = json!({"restrictions": {"blocked_paths": [blocked.to_string_lossy()]}});
        assert!(!path_allowed(&policy, &file.to_string_lossy()));
        assert!(path_allowed(&policy, &dir.to_string_lossy()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
