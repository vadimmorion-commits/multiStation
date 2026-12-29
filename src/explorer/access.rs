//! Кому что открыто на этом устройстве. Настройка лежит только здесь и не синхронизируется: другое устройство не
//! может выдать права само себе. По умолчанию не открыто ничего.

use crate::db::Node;
use crate::error::AppResult;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

const KEY: &str = "explorer.access";
pub const MAX_SHARES: usize = 64;

/// Устройство, отмеченное владельцем как своё. Вместе с ключом: другое устройство под тем же номером прав не получит.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OwnDevice {
    pub device_id: String,
    pub public_key: String,
}

/// Открытая для семьи папка.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Share {
    pub id: String,
    pub name: String,
    /// Раскрытый путь на этом устройстве; по сети не передаётся.
    pub path: String,
    #[serde(default)]
    pub everyone: bool,
    #[serde(default)]
    pub devices: Vec<String>,
    /// Можно добавлять файлы и папки (без замены существующих).
    #[serde(default)]
    pub write: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Config {
    /// Сеть, в которой настройка сделана: после перехода в другую семью она не действует.
    #[serde(default)]
    pub network_id: String,
    #[serde(default)]
    pub own: Vec<OwnDevice>,
    #[serde(default)]
    pub shares: Vec<Share>,
}

#[derive(Debug, Clone)]
pub enum Level {
    /// Своё устройство: все разрешённые корни.
    Full,
    /// Только перечисленные открытые папки (пусто — ничего).
    Shares(Vec<Share>),
}

pub fn load(node: &Node) -> AppResult<Config> {
    let network = node.network_id().unwrap_or_default();
    let config: Config = match node.get_setting(KEY)? {
        Some(text) => serde_json::from_str(&text).unwrap_or_default(),
        None => Config::default(),
    };
    Ok(if config.network_id == network {
        config
    } else {
        Config {
            network_id: network,
            ..Config::default()
        }
    })
}

pub fn save(node: &Node, config: &Config) -> AppResult<()> {
    node.set_setting(KEY, &serde_json::to_string(config)?)
}

/// Открытый ключ действующего устройства семьи.
pub fn active_key(node: &Node, device_id: &str) -> AppResult<Option<String>> {
    let network = node.network_id().unwrap_or_default();
    let conn = node.db.lock().expect("db lock");
    let key: Option<String> = conn
        .query_row(
            "SELECT public_key FROM devices WHERE device_id=?1 AND network_id=?2 AND status='active'",
            params![device_id, network],
            |r| r.get(0),
        )
        .optional()?;
    Ok(key.filter(|_| !crate::family_keys::is_revoked(&conn, device_id)))
}

/// Детское устройство (или бывшее детское без подтверждения) ничего не получает.
pub fn trusted_adult(node: &Node, device_id: &str) -> bool {
    let conn = node.db.lock().expect("db lock");
    matches!(crate::child_mode::trusted_adult(&conn, device_id), Ok(true))
}

/// Что открыто устройству `device_id` с ключом `public_key`. Подпись, статус и роль проверяет вызывающий.
pub fn level(node: &Node, device_id: &str, public_key: &str) -> AppResult<Level> {
    let config = load(node)?;
    if config
        .own
        .iter()
        .any(|o| o.device_id == device_id && o.public_key == public_key)
    {
        return Ok(Level::Full);
    }
    Ok(Level::Shares(
        config
            .shares
            .into_iter()
            .filter(|s| s.everyone || s.devices.iter().any(|d| d == device_id))
            .collect(),
    ))
}
