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

/// Запрещённые родителем папки из политики (пустые строки отброшены).
pub fn blocked_paths(policy: &Value) -> Vec<String> {
    policy["restrictions"]["blocked_paths"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Путь для сравнения: прямые косые черты, без префиксов `\\?\` и `\\?\UNC\`, без завершающей черты, в нижнем
/// регистре (на Windows регистр не различается; на других системах это лишь расширяет запрет, а не ослабляет).
fn normalize_path(p: &str) -> String {
    let s = p.replace('\\', "/");
    let s = match s.strip_prefix("//?/UNC/") {
        Some(rest) => format!("//{rest}"),
        None => s.strip_prefix("//?/").map(str::to_string).unwrap_or(s),
    };
    let trimmed = s.trim_end_matches('/');
    if trimmed.is_empty() && s.starts_with('/') {
        return "/".to_string();
    }
    trimmed.to_lowercase()
}

/// Настоящий путь: канонизируется ближайший существующий предок (симлинки, точки соединения, короткие имена 8.3),
/// несуществующий хвост дописывается как есть. `None` — в хвосте есть `..` (такой путь не проверить).
fn resolve_path(path: &str) -> Option<String> {
    use std::path::Component;
    let fs = crate::platform::current();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut cur = Path::new(path);
    loop {
        if let Ok(real) = fs.canonicalize(cur) {
            let mut out = real;
            for name in tail.iter().rev() {
                out.push(name);
            }
            return Some(normalize_path(&out.to_string_lossy()));
        }
        match cur.components().next_back() {
            Some(Component::ParentDir) => return None,
            Some(Component::Normal(name)) => {
                tail.push(name.to_os_string());
                match cur.parent() {
                    Some(parent) if !parent.as_os_str().is_empty() => cur = parent,
                    _ => break,
                }
            }
            Some(Component::CurDir) => match cur.parent() {
                Some(parent) if !parent.as_os_str().is_empty() => cur = parent,
                _ => break,
            },
            _ => break,
        }
    }
    if Path::new(path)
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return None;
    }
    Some(normalize_path(path))
}

/// Путь в памяти телефона без корня (`storage/emulated/N`, `sdcard`, `storage/XXXX-XXXX`) и крайних косых черт.
fn store_relative(path: &str) -> String {
    let p = path.trim_matches('/');
    let parts: Vec<&str> = p.split('/').collect();
    let skip = match parts.as_slice() {
        ["storage", "emulated", _, ..] => 3,
        ["storage", "self", "primary", ..] => 3,
        ["storage", _, ..] => 2,
        ["sdcard", ..] => 1,
        _ => 0,
    };
    parts[skip..].join("/")
}

/// `path` лежит в папке `dir` (или совпадает с ней): сравнение по границе имени, `games2` не входит в `games`.
fn path_under(path: &str, dir: &str) -> bool {
    if dir.is_empty() {
        return false;
    }
    if dir == "/" {
        return path.starts_with('/');
    }
    path == dir
        || path
            .strip_prefix(dir)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Разрешён ли доступ к пути: путь не лежит ни в одной запрещённой папке политики. Обе стороны канонизируются
/// (симлинки, точки соединения, `\\?\`, регистр); путь с `..`, который нельзя разрешить, при непустом списке
/// запрещён (безопасная сторона).
pub fn path_allowed(policy: &Value, path: &str) -> bool {
    BlockedPaths::from_policy(policy).allows(path)
}

/// Запрещённые папки, канонизированные один раз (для проверки длинных списков файлов), и они же как записаны
/// (для папок MediaStore, у которых нет пути на диске).
pub struct BlockedPaths(Vec<String>, Vec<String>);

impl BlockedPaths {
    pub fn from_policy(policy: &Value) -> Self {
        let entries = blocked_paths(policy);
        Self(
            entries
                .iter()
                .map(|b| resolve_path(b).unwrap_or_else(|| normalize_path(b)))
                .collect(),
            entries.iter().map(|b| normalize_path(b)).collect(),
        )
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Папка MediaStore (`DCIM/Camera`, от корня памяти телефона) не лежит ни в одной запрещённой. Запрет можно
    /// записать и так, и полным путём (`/storage/emulated/0/DCIM`, `/sdcard/DCIM`).
    pub fn allows_store_folder(&self, folder: &str) -> bool {
        let folder = store_relative(&normalize_path(folder));
        !self.0.iter().chain(&self.1).any(|b| {
            let b = store_relative(b);
            // Пустая строка — корень памяти: закрыто всё.
            b.is_empty() || path_under(&folder, &b)
        })
    }

    pub fn allows(&self, path: &str) -> bool {
        if self.0.is_empty() {
            return true;
        }
        let Some(real) = resolve_path(path) else {
            return false;
        };
        !self.0.iter().any(|b| path_under(&real, b))
    }
}

/// Действующая политика узла и её состояние: подписанная политика (`policy_ok`); подпись не сходится или базу не
/// прочитать — детская политика по умолчанию (`policy_not_received`, безопасная сторона); записи нет — взрослая без
/// ограничений (`not_configured`, решение владельца).
pub fn effective_policy(node: &crate::db::Node) -> (Value, &'static str) {
    let key = node.identity().private_key_b64;
    let stored: Result<Option<(String, String)>, rusqlite::Error> = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT policy, signature FROM role_policy WHERE id = 1",
            [],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .map(Some)
        .or_else(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Ok(None),
            other => Err(other),
        })
    };
    match stored {
        Ok(None) => (unconfigured_policy(), "not_configured"),
        Ok(Some((policy, signature))) if verify_policy(&key, &policy, &signature) => {
            match serde_json::from_str::<Value>(&policy) {
                Ok(v) if v.get("role").and_then(Value::as_str).is_some() => (v, "policy_ok"),
                _ => (default_policy(), "policy_not_received"),
            }
        }
        _ => (default_policy(), "policy_not_received"),
    }
}

/// Действующая роль узла (`adult` или `child`).
pub fn effective_role(node: &crate::db::Node) -> String {
    effective_policy(node).0["role"]
        .as_str()
        .unwrap_or(ROLE_CHILD)
        .to_string()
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

    #[test]
    fn blocked_paths_compare_by_component_and_resolve_missing_tails() {
        let dir = std::env::temp_dir().join(format!("dpp-roles-boundary-{}", std::process::id()));
        let games = dir.join("games");
        let games2 = dir.join("games2");
        std::fs::create_dir_all(&games).unwrap();
        std::fs::create_dir_all(&games2).unwrap();
        let policy = json!({"restrictions": {"blocked_paths": [games.to_string_lossy()]}});
        // Соседняя папка с тем же началом имени не запрещена.
        assert!(path_allowed(
            &policy,
            &games2.join("a.mp4").to_string_lossy()
        ));
        // Файл, которого ещё нет, внутри запрещённой папки — запрещён (канонизируется существующий предок).
        assert!(!path_allowed(
            &policy,
            &games.join("new").join("b.mp4").to_string_lossy()
        ));
        // Сама папка и разный регистр / обратные черты — тоже.
        assert!(!path_allowed(&policy, &games.to_string_lossy()));
        let upper = games.to_string_lossy().replace('/', "\\").to_uppercase();
        if cfg!(windows) {
            assert!(!path_allowed(&policy, &upper));
        }
        // `..` в несуществующем хвосте разрешить нельзя: при непустом списке путь закрыт.
        let sneaky = format!(
            "{}/missing/../../games/c.mp4",
            games2.to_string_lossy().replace('\\', "/")
        );
        assert!(!path_allowed(&policy, &sneaky));
        // Пустой список ничего не запрещает.
        assert!(path_allowed(
            &json!({"restrictions": {"blocked_paths": []}}),
            &sneaky
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_into_blocked_folder_is_blocked_even_for_new_files() {
        let dir = std::env::temp_dir().join(format!("dpp-roles-link-{}", std::process::id()));
        let games = dir.join("games");
        let open = dir.join("open");
        std::fs::create_dir_all(&games).unwrap();
        std::fs::create_dir_all(&open).unwrap();
        std::os::unix::fs::symlink(&games, open.join("door")).unwrap();
        let policy = json!({"restrictions": {"blocked_paths": [games.to_string_lossy()]}});
        assert!(!path_allowed(
            &policy,
            &open.join("door").join("not-yet.mp4").to_string_lossy()
        ));
        assert!(path_allowed(&policy, &open.join("x.mp4").to_string_lossy()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn normalize_strips_verbatim_prefix_and_trailing_slash() {
        assert_eq!(normalize_path(r"\\?\C:\Games\"), "c:/games");
        assert_eq!(normalize_path(r"\\?\UNC\srv\share\x"), "//srv/share/x");
        assert_eq!(normalize_path("/"), "/");
        assert!(path_under("/home/a", "/"));
        assert!(path_under("c:/games/x", "c:/games"));
        assert!(!path_under("c:/games2/x", "c:/games"));
        assert!(!path_under("c:/x", ""));
    }
}
