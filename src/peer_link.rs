//! Исходящие запросы к устройствам семьи: TLS с сертификатом, закреплённым за ключом устройства.
//! После первого успешного TLS с устройством простой HTTP с ним запрещён в обе стороны.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use rusqlite::params;
use std::sync::{Arc, Mutex};

/// Клиент для набора ключей устройств и ключ, чей сертификат он увидел.
#[derive(Clone)]
pub struct Pinned {
    client: reqwest::Client,
    matched: Arc<Mutex<Option<String>>>,
}

pub struct Sent {
    pub response: reqwest::Response,
    /// Запрос ушёл зашифрованным.
    pub tls: bool,
}

fn flag(device_id: &str) -> String {
    format!("tls_peer:{device_id}")
}

/// С этим устройством уже был TLS: простой HTTP запрещён.
pub fn tls_required(node: &Node, device_id: &str) -> bool {
    matches!(node.get_setting(&flag(device_id)), Ok(Some(v)) if v == "1")
}

pub fn require_tls(node: &Node, device_id: &str) {
    if !tls_required(node, device_id) {
        let _ = node.set_setting(&flag(device_id), "1");
    }
}

/// Устройство входит по приглашению заново (могли поставить прежнюю версию).
pub fn forget_tls(node: &Node, device_id: &str) {
    let _ = node.set_setting(&flag(device_id), "0");
}

struct Device {
    id: String,
    key: String,
    address: String,
}

fn family(node: &Node) -> AppResult<Vec<Device>> {
    let Some(network_id) = node.network_id() else {
        return Ok(Vec::new());
    };
    let me = node.identity().device_id;
    let conn = node.db.lock().expect("db lock");
    let mut stmt = conn.prepare(
        "SELECT device_id, public_key, COALESCE(address, '') FROM devices
         WHERE network_id=?1 AND status='active' AND device_id<>?2",
    )?;
    let rows = stmt.query_map(params![network_id, me], |r| {
        Ok(Device {
            id: r.get(0)?,
            key: r.get(1)?,
            address: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

fn pinned(node: &Node, keys: Vec<String>) -> AppResult<Pinned> {
    let id = keys.join(",");
    let mut cache = node.tls_clients.lock().expect("tls clients");
    if let Some(found) = cache.get(&id) {
        return Ok(found.clone());
    }
    let matched = Arc::new(Mutex::new(None));
    let config = crate::tls::pinned_client_config(keys, Arc::clone(&matched))?;
    let client = reqwest::Client::builder()
        .use_preconfigured_tls(config)
        .timeout(std::time::Duration::from_secs(30))
        .build()?;
    let made = Pinned { client, matched };
    if cache.len() >= 64 {
        cache.clear();
    }
    cache.insert(id, made.clone());
    Ok(made)
}

/// Отправить запрос на `url` (адрес из `devices` или из приглашения — тогда `owner_key`). `tls_only`: если
/// зашифровать нельзя, вернуть `Ok(None)` вместо простого HTTP.
pub async fn send(
    node: &Node,
    url: &str,
    owner_key: Option<&str>,
    tls_only: bool,
    build: impl Fn(&reqwest::Client, &str) -> reqwest::RequestBuilder,
) -> AppResult<Option<Sent>> {
    let mut parsed = reqwest::Url::parse(url)
        .map_err(|e| AppError::bad_request(format!("invalid peer url: {e}")))?;
    // https задан явно (обратный прокси с обычным сертификатом).
    if parsed.scheme() == "https" {
        let response = build(&node.http, url).send().await?;
        return Ok(Some(Sent {
            response,
            tls: true,
        }));
    }
    let origin = parsed.origin();
    let devices = family(node)?;
    let at_url: Vec<&Device> = devices
        .iter()
        .filter(|d| reqwest::Url::parse(&d.address).is_ok_and(|u| u.origin() == origin))
        .collect();
    let (mut keys, required) = match owner_key {
        Some(key) => (vec![key.to_string()], true),
        // Адрес не из списка (другой маршрут до того же устройства): подойдёт любой ключ семьи.
        None if at_url.is_empty() => (
            devices.iter().map(|d| d.key.clone()).collect::<Vec<_>>(),
            !devices.is_empty() && devices.iter().all(|d| tls_required(node, &d.id)),
        ),
        None => (
            at_url.iter().map(|d| d.key.clone()).collect(),
            at_url.iter().any(|d| tls_required(node, &d.id)),
        ),
    };
    keys.sort();
    keys.dedup();
    if !keys.is_empty() && parsed.set_scheme("https").is_ok() {
        let tls = pinned(node, keys)?;
        match build(&tls.client, parsed.as_str()).send().await {
            Ok(response) => {
                let seen = tls.matched.lock().ok().and_then(|m| m.clone());
                for d in &devices {
                    if seen.as_deref() == Some(d.key.as_str()) {
                        require_tls(node, &d.id);
                    }
                }
                return Ok(Some(Sent {
                    response,
                    tls: true,
                }));
            }
            Err(e) if required || e.is_timeout() => return Err(e.into()),
            Err(_) => {}
        }
    }
    if tls_only {
        return Ok(None);
    }
    let response = build(&node.http, url).send().await?;
    Ok(Some(Sent {
        response,
        tls: false,
    }))
}
