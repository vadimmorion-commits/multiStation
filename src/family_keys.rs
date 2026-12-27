//! Связка сетевых ключей семьи. При отзыве устройства владелец выпускает новый ключ и передаёт связку
//! оставшимся только поверх TLS; прежние ключи остаются для чтения старых событий и чанков.
//! Каждую запись подписывает владелец: передать её может любое устройство семьи.

use crate::crypto;
use crate::db::{signing_key, Node};
use crate::error::{AppError, AppResult};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const RING: &str = "network_keyring";
const MAX_ENTRIES: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub generation: u64,
    pub key: String,
    /// Все устройства, отозванные к моменту выпуска ключа.
    #[serde(default)]
    pub revoked: Vec<String>,
    pub sig: String,
}

fn signing_input(network_id: &str, e: &Entry) -> String {
    format!(
        "dpp-netkey-v1|{network_id}|{}|{}|{}",
        e.generation,
        crypto::sha256_hex(e.key.as_bytes()),
        e.revoked.join(",")
    )
}

fn setting(conn: &Connection, key: &str) -> Option<String> {
    conn.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| {
        r.get(0)
    })
    .optional()
    .ok()
    .flatten()
}

fn put(conn: &Connection, key: &str, value: &str) -> AppResult<()> {
    conn.execute(
        "INSERT INTO settings(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![key, value],
    )?;
    Ok(())
}

pub fn load(conn: &Connection) -> Vec<Entry> {
    setting(conn, RING)
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

pub fn is_revoked(conn: &Connection, device_id: &str) -> bool {
    load(conn)
        .iter()
        .any(|e| e.revoked.iter().any(|d| d == device_id))
}

/// Очистить связку и метки TLS (вступление в сеть).
pub fn forget(node: &Node) -> AppResult<()> {
    let conn = node.db.lock().expect("db lock");
    conn.execute(
        "DELETE FROM settings WHERE key=?1 OR key LIKE 'tls_peer:%'",
        [RING],
    )?;
    crate::ownership::forget(&conn)?;
    Ok(())
}

/// Выпустить новый ключ и секрет приглашений (вызывает владелец после отзыва устройства).
pub fn rotate(node: &Node) -> AppResult<()> {
    let network_id = node
        .network_id()
        .ok_or_else(|| AppError::bad_request("node is not joined to a network"))?;
    let sk = signing_key(&node.identity())?;
    let mut conn = node.db.lock().expect("db lock");
    let tx = conn.transaction()?;
    let sign = |mut e: Entry| {
        e.sig = crypto::sign(&sk, signing_input(&network_id, &e).as_bytes());
        e
    };
    let mut ring = load(&tx);
    if ring.is_empty() {
        if let Some(key) = setting(&tx, "network_key") {
            ring.push(sign(Entry {
                generation: 0,
                key,
                revoked: Vec::new(),
                sig: String::new(),
            }));
        }
    }
    let revoked: Vec<String> = {
        let mut stmt = tx.prepare(
            "SELECT device_id FROM devices WHERE network_id=?1 AND status='revoked' ORDER BY device_id",
        )?;
        let rows = stmt.query_map([&network_id], |r| r.get(0))?;
        rows.collect::<Result<_, _>>()?
    };
    // Не меньше текущего времени: после восстановления старой копии номер не повторится.
    let last = ring.iter().map(|e| e.generation).max().unwrap_or(0);
    let key = crypto::b64_encode(&crypto::random_bytes(32));
    ring.push(sign(Entry {
        generation: (last + 1).max(crypto::now_unix().max(0) as u64),
        key: key.clone(),
        revoked,
        sig: String::new(),
    }));
    put(&tx, RING, &serde_json::to_string(&ring)?)?;
    put(&tx, "network_key", &key)?;
    tx.execute(
        "UPDATE networks SET invite_secret=?2 WHERE network_id=?1",
        params![network_id, crypto::random_token()],
    )?;
    tx.commit()?;
    Ok(())
}

/// Принять чужую связку: только записи с подписью владельца. Действующим становится самый новый ключ.
pub fn merge(node: &Node, incoming: &[Entry]) -> AppResult<()> {
    let Some(network_id) = node.network_id() else {
        return Ok(());
    };
    if incoming.is_empty() {
        return Ok(());
    }
    let me = node.identity().device_id;
    let mut conn = node.db.lock().expect("db lock");
    let tx = conn.transaction()?;
    let owner: Option<(String, String)> = tx
        .query_row(
            "SELECT d.device_id, d.public_key FROM networks n JOIN devices d
             ON d.device_id=n.owner_device_id AND d.network_id=n.network_id WHERE n.network_id=?1",
            [&network_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    // Владелец ключи только выпускает.
    let Some((owner_id, owner_key)) = owner.filter(|(id, _)| *id != me) else {
        return Ok(());
    };
    // Прежние главные: их записи действуют только до момента смены.
    let past = crate::ownership::past_owner_keys(&tx, &network_id);
    let mut ring = load(&tx);
    let before = ring.len();
    for e in incoming.iter().take(MAX_ENTRIES) {
        if ring.len() < MAX_ENTRIES
            && !ring.iter().any(|known| known.generation == e.generation)
            && !e.revoked.contains(&owner_id)
            && (crypto::verify(&owner_key, signing_input(&network_id, e).as_bytes(), &e.sig)
                || past.iter().any(|(key, until)| {
                    e.generation <= (*until).max(0) as u64
                        && crypto::verify(key, signing_input(&network_id, e).as_bytes(), &e.sig)
                }))
        {
            ring.push(e.clone());
        }
    }
    if ring.len() != before {
        put(&tx, RING, &serde_json::to_string(&ring)?)?;
        if let Some(newest) = ring.iter().max_by_key(|e| e.generation) {
            put(&tx, "network_key", &newest.key)?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Обменяться связками с устройством семьи. Без TLS ничего не отправляется.
pub async fn exchange(
    node: &Node,
    network_id: &str,
    peer_device_id: &str,
    address: &str,
) -> AppResult<()> {
    let (ring, ownership) = {
        let conn = node.db.lock().expect("db lock");
        if is_revoked(&conn, peer_device_id) {
            return Ok(());
        }
        (load(&conn), crate::ownership::bundle(&conn))
    };
    let Some(response) = crate::sync::signed_post_tls(
        node,
        &format!("{address}/api/peer/keys"),
        json!({ "network_id": network_id, "keys": ring, "ownership": ownership }),
    )
    .await?
    else {
        return Ok(());
    };
    // Прежняя версия не знает этого адреса.
    if !response.status().is_success() {
        return Ok(());
    }
    let body: Value = response.json().await?;
    // Сначала смена главного: новые ключи подписаны уже им.
    if body.get("ownership").is_some() {
        let incoming: crate::ownership::Bundle = serde_json::from_value(body["ownership"].clone())?;
        crate::ownership::merge(node, &incoming)?;
        crate::ownership::note_capable(node, peer_device_id);
    }
    let keys: Vec<Entry> = serde_json::from_value(body["keys"].clone())?;
    merge(node, &keys)
}
