use crate::crypto;
use crate::db::{
    self, db_path, index_for_search, remove_from_search, signing_key, state_vector,
    tombstone_blocks, upsert_tombstone, Node,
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
    /// SHA-256 (hex) строки полезной нагрузки в том виде, в каком она подписана (`serde_json::to_string(&payload)`).
    /// Старые версии поле не знают и пропускают.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_hash: Option<String>,
    /// Подпись v2: те же поля события, но вместо полезной нагрузки её хэш ([`event_signing_bytes_v2`]).
    /// По ней принимающая сторона проверяет вычищенное событие, у которого тела уже нет.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sig2: Option<String>,
    /// Тело вычищено (удалено у всех): `payload` заменена заглушкой без текста.
    #[serde(default, skip_serializing_if = "is_false")]
    pub redacted: bool,
}

fn is_false(v: &bool) -> bool {
    !*v
}

/// Возможность протокола «вычищенные события» (поле `caps` запросов и ответов синхронизации).
pub const CAP_REDACTED: &str = "redacted-v1";

/// Какие события можно вычищать: только те, что несут текст пользователя.
pub fn is_redactable(entity_type: &str, op: &str) -> bool {
    matches!(
        (entity_type, op),
        ("message", "create")
            | ("message", "edit")
            | ("conversation", "upsert")
            | ("contact_message", "add")
    )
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
    crypto::verify(
        public_key,
        event_signing_bytes(event).as_bytes(),
        &event.signature,
    )
}

/// Хэш полезной нагрузки ровно в том виде, в каком она входит в подпись v1.
pub fn payload_hash_of(payload: &Value) -> String {
    crypto::sha256_hex(
        serde_json::to_string(payload)
            .expect("payload serializes")
            .as_bytes(),
    )
}

/// Байты подписи v2: как v1, но вместо тела его хэш. Отдельная метка `event-v2`, чтобы подписи не путались.
pub fn event_signing_bytes_v2(event: &Event, payload_hash: &str) -> String {
    let deps = serde_json::to_string(&event.deps).expect("deps serialize");
    format!(
        "event-v2\n{}\n{}\n{}\n{}\n{}\n{}\n{}\nsha256:{}\n{}\n{}",
        event.event_id,
        event.network_id,
        event.device_id,
        event.seq,
        event.entity_type,
        event.op,
        event.entity_id,
        payload_hash,
        event.created_at,
        deps
    )
}

/// Проверка подписи с учётом вычищенных событий. Возвращает событие в том виде, в каком его надо записать:
/// у обычного события проставлен `payload_hash`, неверная `sig2` отброшена (подпись v1 при этом верна).
///
/// Вычищенное событие (тела нет) принимается только для типов из [`is_redactable`]:
/// - с `payload_hash` и `sig2` — по подписи v2 (заглушка вместо тела не подписана, но и смысла не несёт);
/// - событие старого формата без `sig2` проверить нечем: оно записывается, чтобы не рвать цепочку seq,
///   но проекция его не применяет (см. docs/chat-api.md, «Ограничения вычистки»).
fn verify_any(event: &Event, public_key: &str) -> AppResult<Event> {
    let mut stored = event.clone();
    if event.redacted {
        if !is_redactable(&event.entity_type, &event.op) {
            return Err(AppError::forbidden("this event type cannot be redacted"));
        }
        match (&event.payload_hash, &event.sig2) {
            (Some(h), Some(s)) => {
                if !crypto::verify(public_key, event_signing_bytes_v2(event, h).as_bytes(), s) {
                    return Err(AppError::unauthorized("invalid redacted event signature"));
                }
            }
            _ => stored.sig2 = None,
        }
        return Ok(stored);
    }
    if !verify_event(event, public_key) {
        return Err(AppError::unauthorized("invalid event signature"));
    }
    let h = payload_hash_of(&event.payload);
    let sig2_ok = event
        .sig2
        .as_ref()
        .map(|s| crypto::verify(public_key, event_signing_bytes_v2(event, &h).as_bytes(), s))
        .unwrap_or(false);
    stored.payload_hash = Some(h);
    if !sig2_ok {
        stored.sig2 = None;
    }
    Ok(stored)
}

/// Колонки журнала для вычистки (добавляются к существующей БД).
pub fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    for (col, decl) in [
        ("payload_hash", "TEXT"),
        ("sig2", "TEXT"),
        ("redacted", "INTEGER NOT NULL DEFAULT 0"),
    ] {
        let exists: bool = conn
            .prepare("PRAGMA table_info(events)")?
            .query_map([], |r| r.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?
            .iter()
            .any(|c| c == col);
        if !exists {
            conn.execute(&format!("ALTER TABLE events ADD COLUMN {col} {decl}"), [])?;
        }
    }
    // Поиск событий сущности (вычистка, доставка, перепроигрывание чатов).
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_events_entity ON events(entity_type, entity_id);",
    )?;
    Ok(())
}

/// Была ли вычистка с последнего [`take_redaction_flag`]: тогда стоит сбросить WAL и убрать вложения.
static REDACTED_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn take_redaction_flag() -> bool {
    REDACTED_PENDING.swap(false, std::sync::atomic::Ordering::AcqRel)
}

/// Вычищает тело событий `(entity_type, op ∈ ops, entity_id)` в локальном журнале: `payload` заменяется
/// заглушкой `stub` (запечатанной сетевым ключом, если было запечатано исходное), сохраняется `payload_hash`
/// исходного тела и подписи, ставится `redacted=1`. Событие `except` не трогается. `only_verifiable` — только
/// события с подписью v2 (иначе получатель не сможет применить заглушку, а она ещё нужна, как при правке).
/// Возвращает число вычищенных событий.
pub fn redact_events(
    conn: &Connection,
    entity_type: &str,
    ops: &[&str],
    entity_id: &str,
    except: Option<&str>,
    stub: &Value,
    only_verifiable: bool,
) -> AppResult<usize> {
    let rows: Vec<(String, String, String, Option<String>)> = {
        let mut stmt = conn.prepare(
            "SELECT event_id, op, payload, sig2 FROM events WHERE entity_type=?1 AND entity_id=?2 AND redacted=0",
        )?;
        let mapped = stmt.query_map(params![entity_type, entity_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?;
        mapped.collect::<Result<_, _>>()?
    };
    let mut done = 0;
    for (event_id, op, payload_text, sig2) in rows {
        if !ops.contains(&op.as_str())
            || Some(event_id.as_str()) == except
            || !is_redactable(entity_type, &op)
        {
            continue;
        }
        if only_verifiable && sig2.is_none() {
            continue;
        }
        redact_row(conn, &event_id, &payload_text, stub)?;
        done += 1;
    }
    Ok(done)
}

/// Вычищает одно событие по id (например, только что пришедшее уже удалённым).
pub fn redact_event_id(conn: &Connection, event_id: &str, stub: &Value) -> AppResult<bool> {
    let row: Option<(String, String, String)> = conn
        .query_row(
            "SELECT entity_type, op, payload FROM events WHERE event_id=?1 AND redacted=0",
            params![event_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((entity_type, op, payload_text)) = row else {
        return Ok(false);
    };
    if !is_redactable(&entity_type, &op) {
        return Ok(false);
    }
    redact_row(conn, event_id, &payload_text, stub)?;
    Ok(true)
}

fn redact_row(
    conn: &Connection,
    event_id: &str,
    payload_text: &str,
    stub: &Value,
) -> AppResult<()> {
    let original: Value = serde_json::from_str(payload_text).unwrap_or(Value::Null);
    let hash = payload_hash_of(&original);
    let key: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key='network_key'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    // Заглушка запечатывается, если было запечатано исходное: идентификаторы чата тоже не видны снаружи.
    let new_payload = match (original.get("sealed").is_some(), key.as_deref()) {
        (true, Some(k)) => crate::e2ee::seal_payload(stub, k)
            .map(|s| json!({ "sealed": s }))
            .unwrap_or_else(|_| stub.clone()),
        _ => stub.clone(),
    };
    // payload_hash уже мог быть записан при получении: он тот же, но COALESCE бережёт исходный.
    conn.execute(
        "UPDATE events SET payload=?2, payload_hash=COALESCE(payload_hash, ?3), redacted=1 WHERE event_id=?1",
        params![event_id, serde_json::to_string(&new_payload)?, hash],
    )?;
    REDACTED_PENDING.store(true, std::sync::atomic::Ordering::Release);
    Ok(())
}

pub fn create_local_event_tx(
    node: &Node,
    tx: &Transaction,
    entity_type: &str,
    op: &str,
    entity_id: &str,
    payload: Value,
) -> AppResult<Event> {
    // Разбуженная отправка ждёт чуть дольше, чем длится эта транзакция.
    node.sync_nudge.notify_one();
    let network_id: Option<String> = tx
        .query_row(
            "SELECT value FROM settings WHERE key='network_id'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let network_id =
        network_id.ok_or_else(|| AppError::bad_request("node is not joined to a network"))?;
    let network_key: Option<String> = tx
        .query_row(
            "SELECT value FROM settings WHERE key='network_key'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let stored_payload = match &network_key {
        Some(key) => json!({ "sealed": crate::e2ee::seal_payload(&payload, key)? }),
        None => payload.clone(),
    };
    let identity = node.identity();
    let sk = signing_key(&identity)?;
    let seq = tx.query_row(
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
        payload_hash: None,
        sig2: None,
        redacted: false,
    };
    let mut signed = event;
    signed.signature = crypto::sign(&sk, event_signing_bytes(&signed).as_bytes());
    // Подпись v2 (по хэшу тела): по ней получатель проверит событие и после того, как тело вычищено.
    let hash = payload_hash_of(&signed.payload);
    signed.sig2 = Some(crypto::sign(
        &sk,
        event_signing_bytes_v2(&signed, &hash).as_bytes(),
    ));
    signed.payload_hash = Some(hash);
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
    insert_event_tx_conn(tx, event)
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
    let sealed = event
        .payload
        .get("sealed")
        .and_then(Value::as_str)
        .map(str::to_string);
    let decoded_payload = match &sealed {
        // Заглушка вычищенного события не нужна для целостности: не открылась — значит пустая.
        Some(sealed) if event.redacted => network_key
            .and_then(|key| {
                crate::e2ee::open_payload_any(conn, sealed, key)
                    .ok()
                    .flatten()
            })
            .unwrap_or(Value::Null),
        Some(sealed) => {
            let key = network_key.ok_or_else(|| {
                AppError::forbidden("event is sealed but this node has no network key")
            })?;
            crate::e2ee::open_payload_any(conn, sealed, key)?
                .ok_or_else(|| AppError::internal("sealed payload without magic"))?
        }
        None => event.payload.clone(),
    };

    let existing_by_id: Option<String> = conn
        .query_row(
            "SELECT event_id FROM events WHERE event_id=?1",
            params![event.event_id],
            |r| r.get(0),
        )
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
        return Err(AppError::conflict(
            "device/seq already used by another event",
        ));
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

    // Что записать в журнал: после проверки подписи (`payload_hash`, годная `sig2`).
    let stored: Event;
    let owner_device_id: String = conn.query_row(
        "SELECT owner_device_id FROM networks WHERE network_id=?1",
        params![network_id],
        |r| r.get(0),
    )?;

    if event.entity_type == "device" && event.op == "add" {
        if !crate::ownership::was_owner(conn, &network_id, &event.device_id, event.seq)? {
            return Err(AppError::forbidden(
                "device.add must be signed by the network owner",
            ));
        }
        let payload: DeviceAddPayload = serde_json::from_value(decoded_payload.clone())?;
        if payload.device_id != event.entity_id {
            return Err(AppError::forbidden(
                "device.add payload does not match entity_id",
            ));
        }
        let owner_key: Option<(String, String)> = conn
            .query_row(
                "SELECT public_key, status FROM devices WHERE device_id=?1 AND network_id=?2",
                params![event.device_id, network_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((owner_key, status)) = owner_key else {
            return Err(AppError::forbidden(
                "owner device is not known on this node",
            ));
        };
        if status != "active" {
            return Err(AppError::forbidden("owner device is revoked"));
        }
        if event.redacted || !verify_event(event, &owner_key) {
            return Err(AppError::unauthorized("invalid device.add signature"));
        }
        stored = verify_any(event, &owner_key)?;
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
        stored = verify_any(event, &public_key)?;
        if event.entity_type == "device" && event.op == "revoke" {
            if !crate::ownership::was_owner(conn, &network_id, &event.device_id, event.seq)? {
                return Err(AppError::forbidden(
                    "only the network owner can revoke devices",
                ));
            }
            let payload: DeviceRevokePayload = serde_json::from_value(decoded_payload.clone())?;
            if payload.device_id == owner_device_id {
                return Err(AppError::forbidden("the owner device cannot be revoked"));
            }
        }
    }

    insert_event_tx_conn(conn, &stored)?;
    if stored.redacted && stored.payload_hash.is_some() && stored.sig2.is_some() {
        note_redaction_claim(conn, &stored, &decoded_payload)?;
    }
    let mut decoded = stored.clone();
    decoded.payload = decoded_payload;
    apply_projection_tx_conn(conn, &decoded, local_device_id)?;
    conn.execute(
        "INSERT INTO sync_state(device_id, max_seq) VALUES(?1, ?2)
         ON CONFLICT(device_id) DO UPDATE SET max_seq=excluded.max_seq",
        params![event.device_id, event.seq as i64],
    )?;
    Ok(ApplyOutcome::Applied)
}

// ---------- Неподтверждённые заглушки ----------
//
// Заглушка вычищенного события не подписана (подписан только хэш исходного тела, `sig2`), поэтому любое
// устройство семьи, видевшее событие, может переслать новому устройству заглушку «удалено» вместо чужого
// сообщения. Чтобы так нельзя было погасить сообщение, пришедшая заглушка записывается как «заявка»: она
// подтверждается своим подписанным событием (удаление или правка автором, удаление чата — для названия чата,
// скрытие контакта), а пока не подтверждена, узел при синхронизации просит у семьи исходное событие (`want`).
// Исходное принимается, только если его подпись v1 верна и хэш тела совпадает с записанным, и применяется обычной
// проекцией (она сама вычистит его снова, если причина к тому времени пришла). Заявка, которую за
// [`CLAIM_TTL_DAYS`] не подтвердило основание и не закрыло исходное, снимается: вычистка остаётся.

/// Сколько исходных событий узел просит и отдаёт за один запрос синхронизации.
pub const MAX_WANTED_ORIGINALS: usize = 100;

/// Срок заявки: столько дней узел просит у семьи исходное событие, потом заглушка остаётся как есть.
pub const CLAIM_TTL_DAYS: i64 = 30;

fn note_redaction_claim(conn: &Connection, event: &Event, decoded: &Value) -> AppResult<()> {
    let field = |k: &str| decoded.get(k).and_then(Value::as_str).unwrap_or_default();
    let scope = match event.entity_type.as_str() {
        "message" => field("conversation_id"),
        "contact_message" => field("contact_id"),
        _ => event.entity_id.as_str(),
    };
    conn.execute(
        "INSERT OR IGNORE INTO redaction_claims(event_id, entity_type, op, entity_id, device_id, seq, scope_id, kind,
                                                created_at, received_at)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            event.event_id,
            event.entity_type,
            event.op,
            event.entity_id,
            event.device_id,
            event.seq as i64,
            scope,
            field("redacted"),
            field("created_at"),
            crypto::now_rfc3339()
        ],
    )?;
    Ok(())
}

struct Claim {
    event_id: String,
    entity_type: String,
    op: String,
    kind: String,
    entity_id: String,
    device_id: String,
    seq: u64,
    scope_id: String,
}

/// Подтверждена ли вычистка своим событием (тогда исходное просить не нужно).
fn claim_justified(conn: &Connection, c: &Claim) -> AppResult<bool> {
    let exists = |sql: &str, p: &[&dyn rusqlite::ToSql]| -> AppResult<bool> {
        Ok(conn.query_row(sql, p, |_| Ok(())).optional()?.is_some())
    };
    Ok(match c.entity_type.as_str() {
        // Основание — только подписанное событие самого автора по этой же сущности: позже удалил сообщение, а
        // заглушку правки подтверждает и более поздняя правка (правка вычищает прежний текст). Удаление и очистка
        // чата основанием не считаются: чат сообщения известен только из неподписанной заглушки (её
        // `conversation_id` может указать на любой удалённый или очищенный чат), а надгробие сообщения ставится по
        // такому же месту из заглушки. Такие заявки ждут исходное от семьи (его проекция вычистит снова, если чат
        // удалён или очищен) и снимаются через [`CLAIM_TTL_DAYS`].
        "message" => exists(
            "SELECT 1 FROM events WHERE entity_type='message' AND entity_id=?1 AND device_id=?2 AND seq>?3
               AND (op='delete' OR (op='edit' AND (?4='edit' OR ?5='edited')))",
            &[&c.entity_id, &c.device_id, &(c.seq as i64), &c.op, &c.kind],
        )?,
        "conversation" => db::tombstone_of(conn, "conversation", &c.entity_id)?.is_some()
            || exists(
                "SELECT 1 FROM conversations WHERE conversation_id=?1 AND deleted_at IS NOT NULL",
                &[&c.entity_id],
            )?,
        // Скрыть или очистить переписку с контактом может любое устройство семьи своим событием, поэтому контакт из
        // заглушки не даёт подделке больше, чем подписанное скрытие.
        "contact_message" => {
            db::tombstone_of(conn, "contact_message", &c.entity_id)?.is_some()
                || exists(
                    "SELECT 1 FROM family_contact_cleared WHERE contact_id=?1",
                    &[&c.scope_id],
                )?
        }
        _ => true,
    })
}

fn load_claims(conn: &Connection, event_id: Option<&str>) -> AppResult<Vec<Claim>> {
    let mut stmt = conn.prepare(
        // Порядок случайный: если неподтверждённых заявок больше предела, каждая со временем попадёт в запрос.
        "SELECT event_id, entity_type, op, kind, entity_id, device_id, seq, scope_id FROM redaction_claims
         WHERE ?1 IS NULL OR event_id=?1 ORDER BY random() LIMIT 1000",
    )?;
    let rows = stmt.query_map(params![event_id], |r| {
        Ok(Claim {
            event_id: r.get(0)?,
            entity_type: r.get(1)?,
            op: r.get(2)?,
            kind: r.get(3)?,
            entity_id: r.get(4)?,
            device_id: r.get(5)?,
            seq: r.get::<_, i64>(6)? as u64,
            scope_id: r.get(7)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// Неподтверждённые заглушки, исходные события которых стоит попросить у семьи (до [`MAX_WANTED_ORIGINALS`]).
/// Подтвердившиеся и просроченные ([`CLAIM_TTL_DAYS`]) заявки удаляются.
pub fn wanted_originals(conn: &Connection) -> AppResult<Vec<String>> {
    let expired = (chrono::Utc::now() - chrono::Duration::days(CLAIM_TTL_DAYS))
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    conn.execute(
        "DELETE FROM redaction_claims WHERE received_at < ?1",
        params![expired],
    )?;
    let mut out = Vec::new();
    for claim in load_claims(conn, None)? {
        if claim_justified(conn, &claim)? {
            conn.execute(
                "DELETE FROM redaction_claims WHERE event_id=?1",
                params![claim.event_id],
            )?;
            continue;
        }
        if out.len() < MAX_WANTED_ORIGINALS {
            out.push(claim.event_id);
        }
    }
    Ok(out)
}

/// Исходные (невычищенные) события по списку `want` для другого устройства семьи.
pub fn originals_for(
    conn: &Connection,
    network_id: &str,
    want: &[String],
) -> AppResult<Vec<Event>> {
    let mut out = Vec::new();
    for id in want.iter().take(MAX_WANTED_ORIGINALS) {
        let row = conn
            .query_row(
                &format!(
                    "SELECT {EVENT_COLUMNS} FROM events WHERE event_id=?1 AND network_id=?2 AND redacted=0"
                ),
                params![id, network_id],
                event_from_row,
            )
            .optional()?;
        out.extend(row);
    }
    Ok(out)
}

/// Возвращает исходное событие вместо неподтверждённой заглушки. `Ok(true)` — заглушка заменена.
/// Принимается только событие с верной подписью v1 устройства-автора и тем же хэшем тела, что записан при
/// получении заглушки (хэш подтверждён подписью v2).
pub fn restore_original(
    conn: &Connection,
    event: &Event,
    network_key: Option<&str>,
) -> AppResult<bool> {
    let Some(claim) = load_claims(conn, Some(&event.event_id))?.into_iter().next() else {
        return Ok(false);
    };
    if event.redacted {
        return Ok(false);
    }
    // Та же запись журнала (автор, seq, сущность), сейчас вычищенная, с хэшем исходного тела.
    let stored_hash: Option<Option<String>> = conn
        .query_row(
            "SELECT payload_hash FROM events WHERE event_id=?1 AND device_id=?2 AND seq=?3 AND entity_type=?4
               AND op=?5 AND entity_id=?6 AND redacted=1",
            params![
                event.event_id,
                event.device_id,
                event.seq as i64,
                event.entity_type,
                event.op,
                event.entity_id
            ],
            |r| r.get(0),
        )
        .optional()?;
    let Some(Some(hash)) = stored_hash else {
        return Ok(false);
    };
    if local_network_id(conn)? != event.network_id {
        return Ok(false);
    }
    let (entity_type, op, entity_id) = (&event.entity_type, &event.op, &event.entity_id);
    let key: Option<String> = conn
        .query_row(
            "SELECT public_key FROM devices WHERE device_id=?1 AND network_id=?2",
            params![event.device_id, event.network_id],
            |r| r.get(0),
        )
        .optional()?;
    let Some(key) = key else { return Ok(false) };
    if !verify_event(event, &key) || payload_hash_of(&event.payload) != hash {
        return Ok(false);
    }
    if claim_justified(conn, &claim)? {
        conn.execute(
            "DELETE FROM redaction_claims WHERE event_id=?1",
            params![event.event_id],
        )?;
        return Ok(false);
    }
    let decoded_payload = match event.payload.get("sealed").and_then(Value::as_str) {
        Some(sealed) => {
            let Some(k) = network_key else {
                return Ok(false);
            };
            match crate::e2ee::open_payload_any(conn, sealed, k)? {
                Some(v) => v,
                None => return Ok(false),
            }
        }
        None => event.payload.clone(),
    };
    conn.execute(
        "UPDATE events SET payload=?2, redacted=0 WHERE event_id=?1",
        params![event.event_id, serde_json::to_string(&event.payload)?],
    )?;
    conn.execute(
        "DELETE FROM redaction_claims WHERE event_id=?1",
        params![event.event_id],
    )?;
    let mut decoded = event.clone();
    decoded.payload = decoded_payload;
    decoded.redacted = false;
    match (entity_type.as_str(), op.as_str()) {
        ("message", "create") => {
            // Место «сообщение удалено» или пустое сообщение из заглушки уступает настоящему.
            conn.execute(
                "DELETE FROM messages WHERE message_id=?1 AND body='' AND edited_at IS NULL",
                params![entity_id],
            )?;
        }
        ("conversation", "upsert") => {
            // Чат уже создан другим событием: более раннее переименование не должно затереть название.
            let exists: Option<i64> = conn
                .query_row(
                    "SELECT 1 FROM conversations WHERE conversation_id=?1",
                    params![entity_id],
                    |r| r.get(0),
                )
                .optional()?;
            if exists.is_some() {
                return Ok(true);
            }
        }
        _ => {}
    }
    apply_projection_tx_conn(conn, &decoded, "")?;
    Ok(true)
}

// Transaction and Connection variants of the same helpers: rusqlite Transaction
// derefs to Connection, but the borrow checker wants a plain &Connection path too.
fn insert_event_tx_conn(conn: &Connection, event: &Event) -> AppResult<()> {
    conn.execute(
        "INSERT INTO events(event_id, network_id, device_id, seq, entity_type, op, entity_id,
                            payload, created_at, deps, signature, payload_hash, sig2, redacted)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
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
            event.signature,
            event.payload_hash,
            event.sig2,
            event.redacted as i64
        ],
    )?;
    Ok(())
}

pub fn apply_projection_tx(tx: &Transaction, event: &Event) -> AppResult<()> {
    apply_projection_tx_conn(tx, event, "")
}
fn apply_projection_tx_conn(
    conn: &Connection,
    event: &Event,
    _local_device_id: &str,
) -> AppResult<()> {
    // Вычищенное событие: вместо тела заглушка; применяется только то, что из неё безопасно следует.
    if event.redacted {
        if matches!(event.entity_type.as_str(), "message" | "conversation") {
            crate::chat::project_redacted(conn, event)?;
        }
        return Ok(());
    }
    match (event.entity_type.as_str(), event.op.as_str()) {
        ("contact_key", _)
        | ("contact", _)
        | ("contact_message", _)
        | ("contact_share", _)
        | ("contact_route", _) => {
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
        ("device_role", "set") => crate::child_mode::project_role(conn, event)?,
        ("device_role", "confirm") => crate::child_mode::project_confirm(conn, event)?,
        ("note", "upsert") => apply_note_upsert(conn, event)?,
        ("note", "delete") => {
            if tombstone_blocks(conn, "note", &event.entity_id, event)? {
                return Ok(());
            }
            upsert_tombstone(conn, "note", &event.entity_id, event, &event.created_at)?;
            conn.execute(
                "DELETE FROM notes WHERE note_id=?1",
                params![event.entity_id],
            )?;
            remove_from_search(conn, "note", &event.entity_id)?;
        }
        ("task", "upsert") => apply_generic_lww(conn, event, "task")?,
        ("task", "delete") => {
            if tombstone_blocks(conn, "task", &event.entity_id, event)? {
                return Ok(());
            }
            upsert_tombstone(conn, "task", &event.entity_id, event, &event.created_at)?;
            conn.execute(
                "DELETE FROM tasks WHERE task_id=?1",
                params![event.entity_id],
            )?;
            remove_from_search(conn, "task", &event.entity_id)?;
        }
        ("library", "upsert") => apply_generic_lww(conn, event, "library")?,
        ("library", "delete") => {
            if tombstone_blocks(conn, "library", &event.entity_id, event)? {
                return Ok(());
            }
            upsert_tombstone(conn, "library", &event.entity_id, event, &event.created_at)?;
            conn.execute(
                "DELETE FROM library_items WHERE item_id=?1",
                params![event.entity_id],
            )?;
            remove_from_search(conn, "library", &event.entity_id)?;
        }
        // Чаты: создание, сообщения, правка, удаление, очистка, закрепление, реакции, избранное, прочитано.
        ("conversation", _)
        | ("message", _)
        | ("message_status", _)
        | ("reaction", _)
        | ("message_star", _) => {
            crate::chat::project(conn, event)?;
        }
        // Сообщение о пропавшем или чужом устройстве: срочное уведомление взрослым (и главному).
        ("device_report", "add") => {
            let me: Option<String> = conn
                .query_row("SELECT value FROM settings WHERE key='identity'", [], |r| {
                    r.get::<_, String>(0)
                })
                .optional()?
                .and_then(|v| serde_json::from_str::<serde_json::Value>(&v).ok())
                .and_then(|v| v["device_id"].as_str().map(str::to_string));
            let show = match &me {
                Some(id) => {
                    id != &event.device_id
                        && !crate::child_mode::was_child(conn, id, i64::MAX as u64)?
                }
                None => false,
            };
            if show {
                let text = |key: &str| {
                    let value = event.payload[key].as_str().unwrap_or_default();
                    value.chars().take(80).collect::<String>()
                };
                conn.execute(
                    "INSERT OR IGNORE INTO notifications(notification_id, kind, title, body, entity_id, created_at, silent)
                     VALUES(?1, 'devices', 'Срочно: проблема с устройством', ?2, ?3, ?4, 0)",
                    params![
                        format!("report:{}", event.event_id),
                        format!(
                            "«{}» сообщает: «{}» потеряно или чужое, отключите",
                            text("reporter"),
                            text("name")
                        ),
                        event.entity_id,
                        event.created_at
                    ],
                )?;
            }
        }
        ("file", "upsert") => {
            let payload: FileMetaPayload = serde_json::from_value(event.payload.clone())?;
            // Хэш идёт в путь на диске. Неверная запись не применяется, но остаётся в журнале: цепочка seq
            // автора не рвётся.
            if !file_meta_ok(&payload) {
                return Ok(());
            }
            // Удалённый файл надгробием не возвращается (запись, видевшая удаление, не применяется).
            if tombstone_blocks(conn, "file", &payload.file_id, event)? {
                return Ok(());
            }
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
        // Удаление файла: та же схема, что у заметок и задач — подписанное событие семьи и надгробие,
        // чтобы запоздавшая запись файла (более ранняя по deps) не вернула его.
        ("file", "delete") => {
            if tombstone_blocks(conn, "file", &event.entity_id, event)? {
                return Ok(());
            }
            let found: Option<(String, String)> = conn
                .query_row(
                    "SELECT hash, owner_device_id FROM files WHERE file_id=?1",
                    params![event.entity_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            // Удалить файл может только добавившее его устройство, чужое событие не применяется.
            if found
                .as_ref()
                .is_some_and(|(_, owner)| *owner != event.device_id)
            {
                return Ok(());
            }
            let hash = found.map(|(hash, _)| hash);
            // Записи нет — нечего и удалять: надгробие «впрок», без проверки владельца, ставить нельзя. Свои
            // события владельца приходят по порядку, так что его удаление записи не обгоняет.
            if hash.is_none() {
                return Ok(());
            }
            upsert_tombstone(conn, "file", &event.entity_id, event, &event.created_at)?;
            conn.execute(
                "DELETE FROM files WHERE file_id=?1",
                params![event.entity_id],
            )?;
            remove_from_search(conn, "file", &event.entity_id)?;
            // Служебные записи содержимого (части, копии, объект) чистим, только если на этот хэш больше
            // никто не ссылается: тот же хэш может быть у другого файла или у вложения сообщения.
            if let Some(hash) = hash {
                crate::files::release_hash_rows(conn, &hash)?;
            }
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
    conn.query_row(
        "SELECT value FROM settings WHERE key='network_id'",
        [],
        |r| r.get(0),
    )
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
    /// Имя, тип, размер, длительность и миниатюра вложения; у событий прежних версий их нет.
    #[serde(default)]
    pub attachment_name: Option<String>,
    #[serde(default)]
    pub attachment_mime: Option<String>,
    #[serde(default)]
    pub attachment_size: Option<i64>,
    #[serde(default)]
    pub attachment_duration: Option<i64>,
    #[serde(default)]
    pub attachment_thumb: Option<String>,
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

/// Поля файла из журнала: хэш — ровно SHA-256 в hex, режим из двух известных, число частей соответствует размеру.
fn file_meta_ok(p: &FileMetaPayload) -> bool {
    crate::chat::valid_blob_hash(&p.hash)
        && matches!(p.share_mode.as_str(), "private" | "network_read")
        && p.size <= 1 << 50
        && p.chunks == crate::files::chunk_count_for(p.size)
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
    let causally_after = event.deps.get(&current_key.1).copied().unwrap_or(0)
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
            let priority = sanitize_task_priority(&payload.priority);
            conn.execute(
                &format!(
                    "INSERT INTO {table}({id_col}, title, done, due_date, priority, notes, updated_at,
                                        updated_by, last_device_id, last_seq)
                     VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                     ON CONFLICT({id_col}) DO UPDATE SET title=excluded.title, done=excluded.done,
                       due_date=excluded.due_date, priority=excluded.priority, notes=excluded.notes,
                       updated_at=excluded.updated_at, updated_by=excluded.updated_by,
                       last_device_id=excluded.last_device_id, last_seq=excluded.last_seq"
                ),
                params![
                    payload.task_id,
                    payload.title,
                    payload.done as i64,
                    payload.due_date,
                    priority,
                    payload.notes,
                    payload.updated_at,
                    payload.updated_by,
                    event.device_id,
                    event.seq as i64
                ],
            )?;
            index_for_search(
                conn,
                "task",
                &payload.task_id,
                &payload.title,
                &payload.notes,
            )?;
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
            index_for_search(
                conn,
                "library",
                &payload.item_id,
                &payload.title,
                &payload.notes,
            )?;
        }
        _ => {}
    }
    Ok(())
}

/// Приоритет задачи из старого события (без поля `priority`) — обычный.
fn default_task_priority() -> String {
    "normal".to_string()
}

/// Неизвестный приоритет из чужого события не ломает запись задачи: считаем его обычным.
pub fn sanitize_task_priority(value: &str) -> String {
    match value {
        "high" | "normal" | "low" => value.to_string(),
        _ => default_task_priority(),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskPayload {
    pub task_id: String,
    pub title: String,
    pub done: bool,
    pub due_date: Option<String>,
    /// Нет в событиях прежних версий — тогда задача обычная.
    #[serde(default = "default_task_priority")]
    pub priority: String,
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
        payload_hash: row.get(11)?,
        sig2: row.get(12)?,
        redacted: row.get::<_, i64>(13)? != 0,
    })
}

pub const EVENT_COLUMNS: &str =
    "event_id, network_id, device_id, seq, entity_type, op, entity_id, payload, created_at, deps, signature, payload_hash, sig2, redacted";

pub fn json_event(event: &Event) -> Value {
    let mut v = json!({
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
    });
    if let Some(h) = &event.payload_hash {
        v["payload_hash"] = json!(h);
    }
    if let Some(s) = &event.sig2 {
        v["sig2"] = json!(s);
    }
    if event.redacted {
        v["redacted"] = json!(true);
    }
    v
}

pub fn _touch_conn(_: &Connection) {}

pub fn db_file(data_dir: &std::path::Path) -> std::path::PathBuf {
    db_path(data_dir)
}

#[cfg(test)]
mod file_field_tests {
    use super::*;

    #[test]
    fn synced_file_record_with_path_in_hash_is_not_applied() {
        let conn = Connection::open_in_memory().unwrap();
        let payload = |hash: &str, share: &str, chunks: u64| FileMetaPayload {
            file_id: "f".into(),
            hash: hash.into(),
            name: "n".into(),
            mime: "m".into(),
            size: 1,
            owner_device_id: "d".into(),
            share_mode: share.into(),
            chunks,
            created_at: "x".into(),
        };
        let good = "a".repeat(64);
        assert!(file_meta_ok(&payload(&good, "network_read", 1)));
        assert!(!file_meta_ok(&payload("../../x", "network_read", 1)));
        assert!(!file_meta_ok(&payload(&good, "public", 1)));
        assert!(!file_meta_ok(&payload(&good, "private", 1_000_000)));
        // Таблиц нет: непринятая запись до них не доходит.
        let event = Event {
            event_id: "e".into(),
            network_id: "n".into(),
            device_id: "d".into(),
            seq: 1,
            entity_type: "file".into(),
            op: "upsert".into(),
            entity_id: "f".into(),
            payload: serde_json::to_value(payload("C:/Windows", "network_read", 1)).unwrap(),
            created_at: "x".into(),
            deps: Default::default(),
            signature: String::new(),
            payload_hash: None,
            sig2: None,
            redacted: false,
        };
        apply_projection_tx_conn(&conn, &event, "d").unwrap();
    }

    fn event_of(entity_type: &str, op: &str, entity_id: &str, payload: Value, seq: u64) -> Event {
        Event {
            event_id: format!("e{seq}"),
            network_id: "n".into(),
            device_id: "d".into(),
            seq,
            entity_type: entity_type.into(),
            op: op.into(),
            entity_id: entity_id.into(),
            payload,
            created_at: "2026-01-01T00:00:00.000Z".into(),
            deps: Default::default(),
            signature: String::new(),
            payload_hash: None,
            sig2: None,
            redacted: false,
        }
    }

    #[test]
    fn old_task_events_without_priority_are_normal_and_new_ones_keep_it() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(crate::db::SCHEMA).unwrap();
        // Старое событие: поля priority в теле нет.
        let old = event_of(
            "task",
            "upsert",
            "t1",
            json!({"task_id": "t1", "title": "Старая", "done": false, "due_date": null,
                   "notes": "", "updated_at": "x", "updated_by": "d"}),
            1,
        );
        apply_projection_tx_conn(&conn, &old, "d").unwrap();
        let priority: String = conn
            .query_row("SELECT priority FROM tasks WHERE task_id='t1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(priority, "normal");
        // Новое событие с приоритетом.
        let new = event_of(
            "task",
            "upsert",
            "t2",
            json!({"task_id": "t2", "title": "Важная", "done": false, "due_date": null,
                   "priority": "high", "notes": "", "updated_at": "y", "updated_by": "d"}),
            2,
        );
        apply_projection_tx_conn(&conn, &new, "d").unwrap();
        let priority: String = conn
            .query_row("SELECT priority FROM tasks WHERE task_id='t2'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(priority, "high");
    }

    #[test]
    fn file_delete_removes_row_and_blocks_stale_upsert() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(crate::db::SCHEMA).unwrap();
        let hash = "a".repeat(64);
        let upsert = event_of(
            "file",
            "upsert",
            "f1",
            json!({"file_id": "f1", "hash": hash.clone(), "name": "a.txt", "mime": "text/plain",
                   "size": 1, "owner_device_id": "d", "share_mode": "network_read", "chunks": 1,
                   "created_at": "x"}),
            1,
        );
        apply_projection_tx_conn(&conn, &upsert, "d").unwrap();
        let delete = event_of("file", "delete", "f1", json!({"file_id": "f1"}), 2);
        apply_projection_tx_conn(&conn, &delete, "d").unwrap();
        let left: i64 = conn
            .query_row("SELECT COUNT(*) FROM files WHERE file_id='f1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(left, 0);
        // Последующая запись файла, видевшая удаление (оно есть в deps), надгробием не применяется.
        let mut stale = upsert.clone();
        stale.event_id = "stale".into();
        stale.seq = 3;
        stale.deps.insert("d".into(), 2);
        apply_projection_tx_conn(&conn, &stale, "d").unwrap();
        let left: i64 = conn
            .query_row("SELECT COUNT(*) FROM files WHERE file_id='f1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn delete_of_an_unknown_file_leaves_no_tombstone() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(crate::db::SCHEMA).unwrap();
        let delete = event_of("file", "delete", "ghost", json!({"file_id": "ghost"}), 2);
        apply_projection_tx_conn(&conn, &delete, "d").unwrap();
        let left: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM tombstones WHERE entity_id='ghost'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0);
    }
}
