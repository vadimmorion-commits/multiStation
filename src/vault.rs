//! Хранилище секретов родителя: пароль и сессия разблокировки лежат отдельно
//! от основной базы (`<data_dir>/vault.json`). Пароль хранится только как
//! PBKDF2-HMAC-SHA256 (210 000 итераций, соль на установку); Argon2id
//! запланирован после появления крейта в `vendor/`.
//!
//! Сессия родителя живёт в памяти узла до явного «выйти» или перезапуска
//! (решение владельца: сессия действует, пока родитель не вышел).

use crate::db::Node;
use crate::error::{AppError, AppResult};
use ring::pbkdf2;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Mutex;

/// Параметры PBKDF2 для старых записей (до перехода на Argon2id).
const ITERATIONS: u32 = 210_000;
/// Argon2id: память 19 МиБ, 2 прохода, 1 поток (рекомендация OWASP для интерактивного входа).
const ARGON_MEM_KIB: u32 = 19 * 1024;
const ARGON_PASSES: u32 = 2;
const ARGON_LANES: u32 = 1;
const MIN_PASSWORD_LEN: usize = 6;
/// Неудачных попыток подряд до паузы и длительность паузы.
const MAX_FAILURES: u32 = 5;
const LOCKOUT_SECS: i64 = 300;
pub const PROTECTED_SETTING: &str = "parent_protected";

#[derive(Default)]
pub struct ParentSession {
    unlocked: Mutex<bool>,
    failures: Mutex<(u32, i64)>,
}

impl ParentSession {
    pub fn is_unlocked(&self) -> bool {
        *self.unlocked.lock().expect("parent lock")
    }
    pub fn set_unlocked(&self, value: bool) {
        *self.unlocked.lock().expect("parent lock") = value;
    }
}

fn now_secs() -> i64 {
    crate::crypto::now_unix()
}

fn vault_path(node: &Node) -> PathBuf {
    node.data_dir.join("vault.json")
}

fn read_vault(node: &Node) -> Value {
    std::fs::read_to_string(vault_path(node))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_else(|| json!({}))
}

fn write_vault(node: &Node, vault: &Value) -> AppResult<()> {
    let tmp = vault_path(node).with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(vault).unwrap_or_default())?;
    std::fs::rename(&tmp, vault_path(node))?;
    Ok(())
}

fn derive(password: &str, salt: &[u8], iterations: u32) -> Vec<u8> {
    let mut out = vec![0u8; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        std::num::NonZeroU32::new(iterations.max(1)).expect("iterations > 0"),
        salt,
        password.as_bytes(),
        &mut out,
    );
    out
}

pub(crate) fn derive_argon2id(password: &str, salt: &[u8]) -> Vec<u8> {
    let params = argon2::Params::new(ARGON_MEM_KIB, ARGON_PASSES, ARGON_LANES, Some(32))
        .expect("argon2 params");
    let a = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut out = vec![0u8; 32];
    a.hash_password_into(password.as_bytes(), salt, &mut out)
        .expect("argon2 hash");
    out
}

fn write_parent_hash(node: &Node, password: &str) -> AppResult<()> {
    let salt = crate::crypto::random_bytes(16);
    let hash = derive_argon2id(password, &salt);
    let mut vault = read_vault(node);
    vault["parent"] = json!({
        "algo": "argon2id",
        "salt": crate::crypto::b64_encode(&salt),
        "m_kib": ARGON_MEM_KIB,
        "t": ARGON_PASSES,
        "p": ARGON_LANES,
        "hash": crate::crypto::b64_encode(&hash),
        "changed_at": now_secs(),
    });
    write_vault(node, &vault)
}

pub fn has_password(node: &Node) -> bool {
    read_vault(node)["parent"]["hash"].as_str().is_some()
}

/// Пароль был задан, но файл хранилища пропал (удалён или не восстановлен).
pub fn vault_missing(node: &Node) -> bool {
    node.get_setting(PROTECTED_SETTING)
        .ok()
        .flatten()
        .as_deref()
        == Some("true")
        && !has_password(node)
}

pub fn verify_password(node: &Node, password: &str) -> bool {
    let vault = read_vault(node);
    let parent = &vault["parent"];
    let (Some(salt), Some(hash)) = (parent["salt"].as_str(), parent["hash"].as_str()) else {
        return false;
    };
    let (Ok(salt), Ok(hash)) = (
        crate::crypto::b64_decode(salt),
        crate::crypto::b64_decode(hash),
    ) else {
        return false;
    };
    let computed = if parent["algo"].as_str() == Some("argon2id") {
        derive_argon2id(password, &salt)
    } else {
        let iterations = parent["iterations"].as_u64().unwrap_or(ITERATIONS as u64) as u32;
        derive(password, &salt, iterations)
    };
    crate::crypto::constant_time_eq(&computed, &hash)
}

/// Запись в старом формате (PBKDF2), которую нужно перехешировать при входе.
fn needs_upgrade(node: &Node) -> bool {
    read_vault(node)["parent"]["algo"].as_str() != Some("argon2id")
}

pub fn set_password(
    node: &Node,
    new_password: &str,
    old_password: Option<&str>,
) -> AppResult<Value> {
    if new_password.chars().count() < MIN_PASSWORD_LEN {
        return Err(AppError::bad_request(
            "password must be at least 6 characters",
        ));
    }
    if vault_missing(node) {
        return Err(AppError::conflict(
            "parent vault is missing: restore it before setting a new password",
        ));
    }
    if has_password(node) && !node.parent.is_unlocked() {
        let old = old_password.unwrap_or_default();
        reserve_attempt(node)?;
        if !verify_password(node, old) {
            log_failure(node);
            return Err(AppError::forbidden("current parent password is wrong"));
        }
    }
    write_parent_hash(node, new_password)?;
    node.set_setting(PROTECTED_SETTING, "true")?;
    node.parent.set_unlocked(true);
    reset_failures(node);
    crate::applog::important(
        node,
        "info",
        "security",
        "Задан или изменён пароль родителя",
        "",
    );
    Ok(status(node))
}

/// Занимает попытку ввода пароля до дорогой проверки Argon2: параллельные запросы не обходят предел и не
/// запускают больше [`MAX_FAILURES`] проверок сразу. Верный пароль счётчик сбрасывает.
fn reserve_attempt(node: &Node) -> AppResult<()> {
    let mut f = node.parent.failures.lock().expect("parent lock");
    if f.0 >= MAX_FAILURES {
        if now_secs() - f.1 < LOCKOUT_SECS {
            return Err(AppError::new(
                axum::http::StatusCode::TOO_MANY_REQUESTS,
                "too many wrong attempts, try again in a few minutes",
            ));
        }
        f.0 = 0;
    }
    f.0 += 1;
    f.1 = now_secs();
    Ok(())
}

fn log_failure(node: &Node) {
    let count = node.parent.failures.lock().expect("parent lock").0;
    crate::applog::important(
        node,
        "warn",
        "security",
        "Неверный пароль родителя",
        &format!("подряд ошибок: {count}"),
    );
}

fn reset_failures(node: &Node) {
    *node.parent.failures.lock().expect("parent lock") = (0, 0);
}

pub fn unlock(node: &Node, password: &str) -> AppResult<Value> {
    if vault_missing(node) {
        return Err(AppError::conflict(
            "parent vault is missing: restore it from another device",
        ));
    }
    if !has_password(node) {
        return Err(AppError::bad_request("parent password is not set"));
    }
    reserve_attempt(node)?;
    if !verify_password(node, password) {
        log_failure(node);
        return Err(AppError::forbidden("wrong parent password"));
    }
    reset_failures(node);
    node.parent.set_unlocked(true);
    if needs_upgrade(node) {
        // Пароль только что подтверждён: заменяем старый хэш на Argon2id.
        if write_parent_hash(node, password).is_ok() {
            crate::applog::important(
                node,
                "info",
                "security",
                "Хэш пароля родителя обновлён до Argon2id",
                "",
            );
        }
    }
    crate::applog::important(node, "info", "security", "Родитель вошёл", "");
    Ok(status(node))
}

pub fn lock(node: &Node) -> Value {
    node.parent.set_unlocked(false);
    crate::applog::important(node, "info", "security", "Родитель вышел", "");
    status(node)
}

pub fn status(node: &Node) -> Value {
    json!({
        "has_password": has_password(node),
        "unlocked": node.parent.is_unlocked(),
        "vault_missing": vault_missing(node),
    })
}

/// Можно ли менять роль и политику: пароль не задан (обычное взрослое
/// устройство) или родитель разблокирован.
pub fn require_parent(node: &Node) -> AppResult<()> {
    if vault_missing(node) {
        return Err(AppError::forbidden(
            "parent vault is missing: restore it before changing roles",
        ));
    }
    if has_password(node) && !node.parent.is_unlocked() {
        return Err(AppError::forbidden("parent unlock required"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derive_is_deterministic_and_salted() {
        let a = derive("secret", b"salt-one", 1000);
        assert_eq!(a, derive("secret", b"salt-one", 1000));
        assert_ne!(a, derive("secret", b"salt-two", 1000));
        assert_ne!(a, derive("other", b"salt-one", 1000));
    }

    #[test]
    fn argon2id_is_deterministic_salted_and_differs_from_pbkdf2() {
        let a = derive_argon2id("secret", b"salt-one-16bytes");
        assert_eq!(a.len(), 32);
        assert_eq!(a, derive_argon2id("secret", b"salt-one-16bytes"));
        assert_ne!(a, derive_argon2id("secret", b"salt-two-16bytes"));
        assert_ne!(a, derive_argon2id("other", b"salt-one-16bytes"));
        assert_ne!(a, derive("secret", b"salt-one-16bytes", 1000));
    }
}
