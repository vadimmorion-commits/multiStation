use crate::crypto;
use crate::db::{
    self, db_path, index_for_search, remove_from_search, signing_key, state_vector, tombstone_blocks,
    upsert_tombstone, Node,
};
use crate::error::{AppError, AppResult};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    pub event_id: String,
    pub network_id: String,
    pub device_id: String,
    pub seq: u64,
    pub entity_type: String,
    pub op: String,
    pub entity_id: String,
    pub payload: Value,
    pub created_at: String,
    pub deps: BTreeMap<String, u64>,
    pub signature: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyOutcome {
    Applied,
    Duplicate,
}

pub fn event_signing_bytes(event: &Event) -> String {
    let payload = serde_json::to_string(&event.payload).expect("payload serializes");
    let deps = serde_json::to_string(&event.deps).expect("deps serialize");
    format!(
        "event\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
        event.event_id,
        event.network_id,
        event.device_id,
        event.seq,
        event.entity_type,
        event.op,
        event.entity_id,
        payload,
        event.created_at,
        deps
    )
}

pub fn verify_event(event: &Event, public_key: &str) -> bool {
    crypto::verify(public_key, event_signing_bytes(event).as_bytes(), &event.signature)
}

pub fn create_local_event_tx(
    node: &Node,
    tx: &Transaction,
    entity_type: &str,
    op: &str,
    entity_id: &str,
    payload: Value,
) -> AppResult<Event> {
    let network_id: Option<String> = tx
        .query_row("SELECT value FROM settings WHERE key='network_id'", [], |r| r.get(0))
        .optional()?;
    let network_id =
        network_id.ok_or_else(|| AppError::bad_request("node is not joined to a network"))?;
    let network_key: Option<String> = tx
        .query_row("SELECT value FROM settings WHERE key='network_key'", [], |r| r.get(0))
        .optional()?;
    let stored_payload = match &network_key {
        Some(key) => json!({ "sealed": crate::e2ee::seal_payload(&payload, key)? }),
        None => payload.clone(),
    };
    let identity = node.identity();
    let sk = signing_key(&identity)?;
    let seq = tx
        .query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM events WHERE device_id=?1",
            params![identity.device_id],
            |r| r.get::<_, u64>(0),
        )?;
    let mut deps = state_vector(tx)?;
    deps.insert(identity.device_id.clone(), seq - 1);
    let event = Event {
        event_id: uuid::Uuid::new_v4().to_string(),
        network_id: network_id.clone(),
        device_id: identity.device_id.clone(),
        seq,
        entity_type: entity_type.to_string(),
        op: op.to_string(),
        entity_id: entity_id.to_string(),
        payload: stored_payload,
        created_at: crypto::now_rfc3339(),
        deps,
        signature: String::new(),
    };
    let mut signed = event;
    signed.signature = crypto::sign(&sk, event_signing_bytes(&signed).as_bytes());
    insert_event_tx(tx, &signed)?;
    // Локальная проекция применяет расшифрованную полезную нагрузку.
    let mut decoded = signed.clone();
    decoded.payload = payload;
    apply_projection_tx(tx, &decoded)?;
    tx.execute(
        "INSERT INTO sync_state(device_id, max_seq) VALUES(?1, ?2)
         ON CONFLICT(device_id) DO UPDATE SET max_seq=excluded.max_seq",
        params![identity.device_id, signed.seq],
    )?;
    Ok(signed)
}

pub fn create_local_event(
    node: &Node,
    entity_type: &str,
    op: &str,
    entity_id: &str,
    payload: Value,
) -> AppResult<Event> {
    let mut conn = node.db.lock().expect("db lock");
    let tx = conn.transaction()?;
    let event = create_local_event_tx(node, &tx, entity_type, op, entity_id, payload)?;
    tx.commit()?;
    Ok(event)
}

fn insert_event_tx(tx: &Transaction, event: &Event) -> AppResult<()> {
    tx.execute(
        "INSERT INTO events(event_id, network_id, device_id, seq, entity_type, op, entity_id,
                            payload, created_at, deps, signature)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            event.event_id,
            event.network_id,
            event.device_id,
            event.seq as i64,
            event.entity_type,
            event.op,
            event.entity_id,
            serde_json::to_string(&event.payload)?,
            event.created_at,
            serde_json::to_string(&event.deps)?,
            event.signature
        ],
    )?;
    Ok(())
}

/// Validate and apply a signed remote event. Must run inside a transaction.
pub fn apply_remote_event_tx(
    conn: &Connection,
    event: &Event,
    local_device_id: &str,
    network_key: Option<&str>,
) -> AppResult<ApplyOutcome> {
    let network_id = local_network_id(conn)?;
    if event.network_id != network_id {
        return Err(AppError::forbidden("event belongs to another network"));
    }
    // E2EE: расшифровываем полезную нагрузку сетевым ключом (если событие запечатано).
    let sealed = event.payload.get("sealed").and_then(Value::as_str).map(str::to_string);
    let decoded_payload = match &sealed {
        Some(sealed) => {
            let key = network_key
                .ok_or_else(|| AppError::forbidden("event is sealed but this node has no network key"))?;
            crate::e2ee::open_payload(sealed, key)?
                .ok_or_else(|| AppError::internal("sealed payload without magic"))?
        }
        None => event.payload.clone(),
    };
    let mut decoded = event.clone();
    decoded.payload = decoded_payload;

    let existing_by_id: Option<String> = conn
        .query_row("SELECT event_id FROM events WHERE event_id=?1", params![event.event_id], |r| r.get(0))
        .optional()?;
    if existing_by_id.is_some() {
        return Ok(ApplyOutcome::Duplicate);
    }
    let existing_by_seq: Option<String> = conn
        .query_row(
            "SELECT event_id FROM events WHERE device_id=?1 AND seq=?2",
            params![event.device_id, event.seq as i64],
            |r| r.get(0),
        )
        .optional()?;
    if existing_by_seq.is_some() {
        return Err(AppError::conflict("device/seq already used by another event"));
    }
    let max_seq: u64 = conn
        .query_row(
            "SELECT COALESCE(MAX(seq), 0) FROM events WHERE device_id=?1",
            params![event.device_id],
            |r| r.get::<_, i64>(0),
        )
        .map(|v| v as u64)?;
    if event.seq != max_seq + 1 {
        if event.seq <= max_seq {
            return Ok(ApplyOutcome::Duplicate);
        }
        return Err(AppError::conflict(format!(
            "event gap: expected seq {}, got {}",
            max_seq + 1,
            event.seq
        )));
    }

    let owner_device_id: String = conn.query_row(
        "SELECT owner_device_id FROM networks WHERE network_id=?1",
        params![network_id],
        |r| r.get(0),
    )?;

    if event.entity_type == "device" && event.op == "add" {
        if event.device_id != owner_device_id {
            return Err(AppError::forbidden("device.add must be signed by the network owner"));
        }
        let payload: DeviceAddPayload = serde_json::from_value(decoded.payload.clone())?;
        if payload.device_id != event.entity_id {
            return Err(AppError::forbidden("device.add payload does not match entity_id"));
        }
        let owner_key: Option<(String, String)> = conn
            .query_row(
                "SELECT public_key, status FROM devices WHERE device_id=?1 AND network_id=?2",
                params![owner_device_id, network_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((owner_key, status)) = owner_key else {
            return Err(AppError::forbidden("owner device is not known on this node"));
        };
        if status != "active" {
            return Err(AppError::forbidden("owner device is revoked"));
        }
        if !verify_event(event, &owner_key) {
            return Err(AppError::unauthorized("invalid device.add signature"));
        }
    } else {
        let device: Option<(String, String)> = conn
            .query_row(
                "SELECT public_key, status FROM devices WHERE device_id=?1 AND network_id=?2",
                params![event.device_id, network_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((public_key, status)) = device else {
            return Err(AppError::forbidden("unknown event origin device"));
        };
        if status != "active" {
            return Err(AppError::forbidden("device is revoked"));
        }
        if !verify_event(event, &public_key) {
            return Err(AppError::unauthorized("invalid event signature"));
        }
        if event.entity_type == "device" && event.op == "revoke" {
            if event.device_id != owner_device_id {
                return Err(AppError::forbidden("only the network owner can revoke devices"));
            }
            let payload: DeviceRevokePayload = serde_json::from_value(decoded.payload.clone())?;
            if payload.device_id == owner_device_id {
                return Err(AppError::forbidden("the owner device cannot be revoked"));
            }
        }
    }

    insert_event_tx_conn(conn, event)?;
    apply_projection_tx_conn(conn, &decoded, local_device_id)?;
    conn.execute(
        "INSERT INTO sync_state(device_id, max_seq) VALUES(?1, ?2)
         ON CONFLICT(device_id) DO UPDATE SET max_seq=excluded.max_seq",
        params![event.device_id, event.seq as i64],
    )?;
    Ok(ApplyOutcome::Applied)
}

// Transaction and Connection variants of the same helpers: rusqlite Transaction
// derefs to Connection, but the borrow checker wants a plain &Connection path too.
fn insert_event_tx_conn(conn: &Connection, event: &Event) -> AppResult<()> {
    conn.execute(
        "INSERT INTO events(event_id, network_id, device_id, seq, entity_type, op, entity_id,
                            payload, created_at, deps, signature)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            event.event_id,
            event.network_id,
            event.device_id,
            event.seq as i64,
            event.entity_type,
            event.op,
            event.entity_id,
            serde_json::to_string(&event.payload)?,
            event.created_at,
            serde_json::to_string(&event.deps)?,
            event.signature
        ],
    )?;
    Ok(())
}

pub fn apply_projection_tx(tx: &Transaction, event: &Event) -> AppResult<()> {
    apply_projection_tx_conn(tx, event, "")
}
fn apply_projection_tx_conn(conn: &Connection, event: &Event, _local_device_id: &str) -> AppResult<()> {
    match (event.entity_type.as_str(), event.op.as_str()) {
        ("contact_key", _) | ("contact", _) | ("contact_message", _) | ("contact_share", _) => {
            crate::contacts::project(conn, event)?;
        }
        ("device", "add") => {
            let payload: DeviceAddPayload = serde_json::from_value(event.payload.clone())?;
            conn.execute(
                "INSERT INTO devices(device_id, network_id, name, public_key, status, address, joined_at, transport, lan_ip)
                 VALUES(?1, ?2, ?3, ?4, 'active', NULLIF(?5, ''), ?6, ?7, ?8)
                 ON CONFLICT(device_id) DO UPDATE SET
                   name=excluded.name,
                   public_key=excluded.public_key,
                   address=COALESCE(excluded.address, devices.address),
                   transport=excluded.transport,
                   lan_ip=COALESCE(excluded.lan_ip, devices.lan_ip)",
                params![
                    payload.device_id,
                    event.network_id,
                    payload.name,
                    payload.public_key,
                    payload.address.unwrap_or_default(),
                    payload.joined_at,
                    payload.transport.unwrap_or_else(|| "remote".to_string()),
                    payload.lan_ip
                ],
            )?;
        }
        ("device", "revoke") => {
            let payload: DeviceRevokePayload = serde_json::from_value(event.payload.clone())?;
            conn.execute(
                "UPDATE devices SET status='revoked', revoked_at=?2 WHERE device_id=?1",
                params![payload.device_id, payload.revoked_at],
            )?;
        }
        ("note", "upsert") => apply_note_upsert(conn, event)?,
        ("note", "delete") => {
            if tombstone_blocks(conn, "note", &event.entity_id, event)? {
                return Ok(());
            }
            upsert_tombstone(conn, "note", &event.entity_id, event, &event.created_at)?;
            conn.execute("DELETE FROM notes WHERE note_id=?1", params![event.entity_id])?;
            remove_from_search(conn, "note", &event.entity_id)?;
        }
        ("task", "upsert") => apply_generic_lww(conn, event, "task")?,
        ("task", "delete") => {
            if tombstone_blocks(conn, "task", &event.entity_id, event)? {
                return Ok(());
            }
            upsert_tombstone(conn, "task", &event.entity_id, event, &event.created_at)?;
            conn.execute("DELETE FROM tasks WHERE task_id=?1", params![event.entity_id])?;
            remove_from_search(conn, "task", &event.entity_id)?;
        }
        ("library", "upsert") => apply_generic_lww(conn, event, "library")?,
        ("library", "delete") => {
            if tombstone_blocks(conn, "library", &event.entity_id, event)? {
                return Ok(());
            }
            upsert_tombstone(conn, "library", &event.entity_id, event, &event.created_at)?;
            conn.execute("DELETE FROM library_items WHERE item_id=?1", params![event.entity_id])?;
            remove_from_search(conn, "library", &event.entity_id)?;
        }
        ("conversation", "upsert") => {
            let payload: ConversationPayload = serde_json::from_value(event.payload.clone())?;
            conn.execute(
                "INSERT INTO conversations(conversation_id, title, kind, members, created_at)
                 VALUES(?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(conversation_id) DO UPDATE SET title=excluded.title, members=excluded.members",
                params![
                    payload.conversation_id,
                    payload.title,
                    payload.kind,
                    serde_json::to_string(&payload.members)?,
                    payload.created_at
                ],
            )?;
            index_for_search(conn, "conversation", &payload.conversation_id, &payload.title, "")?;
        }
        ("message", "create") => {
            let payload: MessagePayload = serde_json::from_value(event.payload.clone())?;
            conn.execute(
                "INSERT OR IGNORE INTO messages(message_id, conversation_id, sender_device_id,
                                                sender_name, body, created_at, reply_to,
                                                forwarded_from, attachment_hash, attachment_kind)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    payload.message_id,
                    payload.conversation_id,
                    payload.sender_device_id,
                    payload.sender_name,
                    payload.body,
                    payload.created_at,
                    payload.reply_to,
                    payload.forwarded_from,
                    payload.attachment_hash,
                    payload.attachment_kind
                ],
            )?;
            index_for_search(conn, "message", &payload.message_id, "", &payload.body)?;
            let local_device: Option<String> = conn
                .query_row("SELECT value FROM settings WHERE key='identity'", [], |r| r.get::<_, String>(0))
                .optional()
                .ok()
                .flatten()
                .and_then(|v| serde_json::from_str::<serde_json::Value>(&v).ok())
                .and_then(|v| v.get("device_id").and_then(|d| d.as_str()).map(|s| s.to_string()));
            if let Some(local) = local_device {
                if event.device_id != local && event.device_id == payload.sender_device_id {
                    let notif_id = format!("msg:{}", payload.message_id);
                    let title = if payload.body.trim().is_empty() {
                        payload.attachment_kind.clone().unwrap_or_else(|| "message".to_string())
                    } else {
                        payload.body.chars().take(120).collect()
                    };
                    conn.execute(
                        "INSERT OR IGNORE INTO notifications(notification_id, kind, title, body, entity_id, created_at)
                         VALUES(?1, 'message', ?2, ?3, ?4, ?5)",
                        params![notif_id, payload.sender_name, title, payload.conversation_id, payload.created_at],
                    )?;
                }
            }
        }
        ("message_status", "read") => {
            let payload: MessageStatusPayload = serde_json::from_value(event.payload.clone())?;
            conn.execute(
                "INSERT INTO message_status(message_id, device_id, read_at) VALUES(?1, ?2, ?3)
                 ON CONFLICT(message_id, device_id) DO UPDATE SET read_at=COALESCE(read_at, excluded.read_at)",
                params![payload.message_id, payload.device_id, payload.read_at],
            )?;
        }
        ("reaction", "add") => {
            let payload: ReactionPayload = serde_json::from_value(event.payload.clone())?;
            conn.execute(
                "INSERT INTO message_reactions(message_id, device_id, emoji, created_at)
                 VALUES(?1, ?2, ?3, ?4)
                 ON CONFLICT(message_id, device_id) DO UPDATE SET emoji=excluded.emoji",
                params![payload.message_id, event.device_id, payload.emoji, event.created_at],
            )?;
        }
        ("file", "upsert") => {
            let payload: FileMetaPayload = serde_json::from_value(event.payload.clone())?;
            conn.execute(
                "INSERT OR IGNORE INTO file_objects(hash, size, created_at) VALUES(?1, ?2, ?3)",
                params![payload.hash, payload.size as i64, payload.created_at],
            )?;
            conn.execute(
                "INSERT INTO files(file_id, hash, name, mime, size, owner_device_id, share_mode,
                                   chunks, created_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(file_id) DO UPDATE SET
                   hash=excluded.hash, name=excluded.name, mime=excluded.mime, size=excluded.size,
                   share_mode=excluded.share_mode, chunks=excluded.chunks",
                params![
                    payload.file_id,
                    payload.hash,
                    payload.name,
                    payload.mime,
                    payload.size as i64,
                    payload.owner_device_id,
                    payload.share_mode,
                    payload.chunks as i64,
                    payload.created_at
                ],
            )?;
            conn.execute(
                "INSERT OR IGNORE INTO file_locations(hash, device_id, verified, added_at)
                 VALUES(?1, ?2, 1, ?3)",
                params![payload.hash, payload.owner_device_id, event.created_at],
            )?;
            index_for_search(conn, "file", &payload.file_id, &payload.name, "")?;
        }
        ("call", kind) => {
            let call_id = event.entity_id.as_str();
            let to_device = event
                .payload
                .get("to_device")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let data = event.payload.get("data").cloned().unwrap_or(Value::Null);
            if !to_device.is_empty() {
                conn.execute(
                    "INSERT OR IGNORE INTO call_signals(signal_id, call_id, from_device, to_device, kind, data, created_at)
                     VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![
                        event.event_id,
                        call_id,
                        event.device_id,
                        to_device,
                        kind,
                        data.to_string(),
                        event.created_at
                    ],
                )?;
            }
        }
        // Unknown future event types are stored but left to projections of newer versions.
        _ => {}
    }
    Ok(())
}

fn local_network_id(conn: &Connection) -> AppResult<String> {
    conn.query_row("SELECT value FROM settings WHERE key='network_id'", [], |r| r.get(0))
        .optional()?
        .ok_or_else(|| AppError::bad_request("node has no network"))
}

fn note_row(conn: &Connection, note_id: &str) -> AppResult<Option<NoteRow>> {
    Ok(conn
        .query_row(
            "SELECT note_id, title, body, updated_at, updated_by, last_device_id, last_seq
             FROM notes WHERE note_id=?1",
            params![note_id],
            |r| {
                Ok(NoteRow {
                    note_id: r.get(0)?,
                    title: r.get(1)?,
                    body: r.get(2)?,
                    updated_at: r.get(3)?,
                    updated_by: r.get(4)?,
                    last_device_id: r.get(5)?,
                    last_seq: r.get::<_, i64>(6)? as u64,
                })
            },
        )
        .optional()?)
}

fn save_note(conn: &Connection, row: &NoteRow) -> AppResult<()> {
    conn.execute(
        "INSERT INTO notes(note_id, title, body, updated_at, updated_by, last_device_id, last_seq)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(note_id) DO UPDATE SET title=excluded.title, body=excluded.body,
           updated_at=excluded.updated_at, updated_by=excluded.updated_by,
           last_device_id=excluded.last_device_id, last_seq=excluded.last_seq",
        params![
            row.note_id,
            row.title,
            row.body,
            row.updated_at,
            row.updated_by,
            row.last_device_id,
            row.last_seq as i64
        ],
    )?;
    index_for_search(conn, "note", &row.note_id, &row.title, &row.body)?;
    Ok(())
}

fn save_note_conflict(
    conn: &Connection,
    event: &Event,
    note_id: &str,
    losing: &NoteRow,
    winning: &NoteRow,
) -> AppResult<()> {
    conn.execute(
        "INSERT OR IGNORE INTO note_conflicts(note_id, event_id, incoming_device_id, incoming_title,
            incoming_body, incoming_updated_at, kept_device_id, kept_title, kept_body,
            kept_updated_at, detected_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            note_id,
            event.event_id,
            losing.last_device_id,
            losing.title,
            losing.body,
            losing.updated_at,
            winning.last_device_id,
            winning.title,
            winning.body,
            winning.updated_at,
            event.created_at
        ],
    )?;
    Ok(())
}

fn apply_note_upsert(conn: &Connection, event: &Event) -> AppResult<()> {
    let payload: NotePayload = serde_json::from_value(event.payload.clone())?;
    if db::tombstone_blocks(conn, "note", &payload.note_id, event)? {
        return Ok(());
    }
    let incoming = NoteRow {
        note_id: payload.note_id.clone(),
        title: payload.title,
        body: payload.body,
        updated_at: payload.updated_at,
        updated_by: payload.updated_by,
        last_device_id: event.device_id.clone(),
        last_seq: event.seq,
    };
    let Some(current) = note_row(conn, &payload.note_id)? else {
        save_note(conn, &incoming)?;
        return Ok(());
    };
    let causally_after = event
        .deps
        .get(&current.last_device_id)
        .copied()
        .unwrap_or(0)
        >= current.last_seq;
    if causally_after {
        save_note(conn, &incoming)?;
        return Ok(());
    }
    // Concurrent edit: deterministic LWW winner, the losing version is preserved.
    let incoming_key = (incoming.updated_at.clone(), incoming.last_device_id.clone());
    let current_key = (current.updated_at.clone(), current.last_device_id.clone());
    let (winning, losing) = if incoming_key > current_key {
        (incoming, current)
    } else {
        (current, incoming)
    };
    save_note_conflict(conn, event, &winning.note_id, &losing, &winning)?;
    save_note(conn, &winning)?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotePayload {
    pub note_id: String,
    pub title: String,
    pub body: String,
    pub updated_at: String,
    pub updated_by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceAddPayload {
    pub device_id: String,
    pub name: String,
    pub public_key: String,
    pub address: Option<String>,
    pub joined_at: String,
    #[serde(default)]
    pub transport: Option<String>,
    #[serde(default)]
    pub lan_ip: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceRevokePayload {
    pub device_id: String,
    pub revoked_at: String,
    #[serde(default)]
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationPayload {
    pub conversation_id: String,
    pub title: String,
    pub kind: String,
    pub members: Vec<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessagePayload {
    pub message_id: String,
    pub conversation_id: String,
    pub sender_device_id: String,
    pub sender_name: String,
    pub body: String,
    pub created_at: String,
    pub reply_to: Option<String>,
    pub forwarded_from: Option<String>,
    pub attachment_hash: Option<String>,
    #[serde(default)]
    pub attachment_kind: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageStatusPayload {
    pub message_id: String,
    pub device_id: String,
    pub read_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReactionPayload {
    pub message_id: String,
    pub emoji: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileMetaPayload {
    pub file_id: String,
    pub hash: String,
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub owner_device_id: String,
    pub share_mode: String,
    pub chunks: u64,
    pub created_at: String,
}

#[derive(Debug, Clone)]
struct NoteRow {
    note_id: String,
    title: String,
    body: String,
    updated_at: String,
    updated_by: String,
    last_device_id: String,
    last_seq: u64,
}

fn apply_generic_lww(conn: &Connection, event: &Event, kind: &str) -> AppResult<()> {
    let (table, id_col): (&str, &str) = match kind {
        "task" => ("tasks", "task_id"),
        "library" => ("library_items", "item_id"),
        _ => return Err(AppError::internal("unsupported LWW kind")),
    };
    if db::tombstone_blocks(conn, kind, &event.entity_id, event)? {
        return Ok(());
    }
    let exists: Option<i64> = conn
        .query_row(
            &format!("SELECT 1 FROM {table} WHERE {id_col}=?1"),
            params![event.entity_id],
            |r| r.get(0),
        )
        .optional()?;
    if exists.is_none() {
        insert_generic(conn, event, kind, table, id_col)?;
        return Ok(());
    }
    let (current_updated, current_device): (String, String) = conn.query_row(
        &format!("SELECT updated_at, last_device_id FROM {table} WHERE {id_col}=?1"),
        params![event.entity_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let payload_updated = event
        .payload
        .get("updated_at")
        .and_then(Value::as_str)
        .unwrap_or(&event.created_at)
        .to_string();
    let incoming_key = (payload_updated.clone(), event.device_id.clone());
    let current_key = (current_updated, current_device);
    let causally_after = event
        .deps
        .get(&current_key.1)
        .copied()
        .unwrap_or(0)
        >= conn
            .query_row(
                &format!("SELECT last_seq FROM {table} WHERE {id_col}=?1"),
                params![event.entity_id],
                |r| r.get::<_, i64>(0),
            )
            .map(|v| v as u64)?;
    if causally_after || incoming_key >= current_key {
        insert_generic(conn, event, kind, table, id_col)?;
    }
    Ok(())
}

fn insert_generic(
    conn: &Connection,
    event: &Event,
    kind: &str,
    table: &str,
    id_col: &str,
) -> AppResult<()> {
    match kind {
        "task" => {
            let payload: TaskPayload = serde_json::from_value(event.payload.clone())?;
            conn.execute(
                &format!(
                    "INSERT INTO {table}({id_col}, title, done, due_date, notes, updated_at,
                                        updated_by, last_device_id, last_seq)
                     VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                     ON CONFLICT({id_col}) DO UPDATE SET title=excluded.title, done=excluded.done,
                       due_date=excluded.due_date, notes=excluded.notes,
                       updated_at=excluded.updated_at, updated_by=excluded.updated_by,
                       last_device_id=excluded.last_device_id, last_seq=excluded.last_seq"
                ),
                params![
                    payload.task_id,
                    payload.title,
                    payload.done as i64,
                    payload.due_date,
                    payload.notes,
                    payload.updated_at,
                    payload.updated_by,
                    event.device_id,
                    event.seq as i64
                ],
            )?;
            index_for_search(conn, "task", &payload.task_id, &payload.title, &payload.notes)?;
        }
        "library" => {
            let payload: LibraryPayload = serde_json::from_value(event.payload.clone())?;
            conn.execute(
                &format!(
                    "INSERT INTO {table}({id_col}, title, kind, status, priority, rating, notes,
                                        cover_url, updated_at, updated_by, last_device_id, last_seq)
                     VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                     ON CONFLICT({id_col}) DO UPDATE SET title=excluded.title, kind=excluded.kind,
                       status=excluded.status, priority=excluded.priority, rating=excluded.rating,
                       notes=excluded.notes, cover_url=excluded.cover_url,
                       updated_at=excluded.updated_at, updated_by=excluded.updated_by,
                       last_device_id=excluded.last_device_id, last_seq=excluded.last_seq"
                ),
                params![
                    payload.item_id,
                    payload.title,
                    payload.kind,
                    payload.status,
                    payload.priority,
                    payload.rating,
                    payload.notes,
                    payload.cover_url,
                    payload.updated_at,
                    payload.updated_by,
                    event.device_id,
                    event.seq as i64
                ],
            )?;
            index_for_search(conn, "library", &payload.item_id, &payload.title, &payload.notes)?;
        }
        _ => {}
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskPayload {
    pub task_id: String,
    pub title: String,
    pub done: bool,
    pub due_date: Option<String>,
    pub notes: String,
    pub updated_at: String,
    pub updated_by: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryPayload {
    pub item_id: String,
    pub title: String,
    pub kind: String,
    pub status: String,
    pub priority: String,
    pub rating: Option<i64>,
    pub notes: String,
    pub cover_url: Option<String>,
    pub updated_at: String,
    pub updated_by: String,
}

pub fn event_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Event> {
    let payload: String = row.get(7)?;
    let deps: String = row.get(9)?;
    Ok(Event {
        event_id: row.get(0)?,
        network_id: row.get(1)?,
        device_id: row.get(2)?,
        seq: row.get::<_, i64>(3)? as u64,
        entity_type: row.get(4)?,
        op: row.get(5)?,
        entity_id: row.get(6)?,
        payload: serde_json::from_str(&payload).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(7, rusqlite::types::Type::Text, e.into())
        })?,
        created_at: row.get(8)?,
        deps: serde_json::from_str(&deps).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(9, rusqlite::types::Type::Text, e.into())
        })?,
        signature: row.get(10)?,
    })
}

pub const EVENT_COLUMNS: &str = "event_id, network_id, device_id, seq, entity_type, op, entity_id, payload, created_at, deps, signature";

pub fn json_event(event: &Event) -> Value {
    json!({
        "event_id": event.event_id,
        "network_id": event.network_id,
        "device_id": event.device_id,
        "seq": event.seq,
        "entity_type": event.entity_type,
        "op": event.op,
        "entity_id": event.entity_id,
        "payload": event.payload,
        "created_at": event.created_at,
        "deps": event.deps,
        "signature": event.signature,
    })
}

pub fn _touch_conn(_: &Connection) {}

pub fn db_file(data_dir: &std::path::Path) -> std::path::PathBuf {
    db_path(data_dir)
}
