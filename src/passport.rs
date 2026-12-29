//! «Паспорт семьи»: маленький зашифрованный файл с тем, что нельзя получить заново, — контакты других семей и ключ
//! контактов, заметки, задачи, календарь и названия устройств. Медиа и местоположения в нём нет.
//!
//! Шифруется открытым ключом из кода восстановления, поэтому взрослые устройства делают его сами раз в неделю,
//! а открыть можно только самим кодом. Заголовок: `DPPPASS1`, строка JSON, затем шифртекст.

use crate::crypto;
use crate::db::Node;
use crate::error::{AppError, AppResult};
use ed25519_dalek::SigningKey;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::path::PathBuf;

const MAGIC: &[u8] = b"DPPPASS1\n";
const FILE_NAME: &str = "family-passport.dpp";
const MADE_AT: &str = "passport_made_at";
const MADE_FOR: &str = "passport_made_for";
const EXPORTED_AT: &str = "passport_exported_at";
const REMINDED_AT: &str = "passport_reminded_at";
const WEEK: i64 = 7 * 24 * 3600;
const MONTH: i64 = 30 * 24 * 3600;

#[derive(Serialize, Deserialize)]
struct Header {
    network_id: String,
    recovery_public: String,
    ephemeral_public: String,
    made_at: i64,
}

fn path(node: &Node) -> PathBuf {
    node.data_dir.join("passport").join(FILE_NAME)
}

fn number(node: &Node, key: &str) -> i64 {
    node.get_setting(key)
        .ok()
        .flatten()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

fn recovery_public(node: &Node) -> Option<String> {
    let conn = node.db.lock().expect("db lock");
    crate::ownership::bundle(&conn).recovery.map(|r| r.to)
}

fn rows(conn: &Connection, sql: &str) -> AppResult<Vec<Value>> {
    let mut stmt = conn.prepare(sql)?;
    let names: Vec<String> = stmt.column_names().iter().map(|n| n.to_string()).collect();
    let mut found = stmt.query([])?;
    let mut out = Vec::new();
    while let Some(row) = found.next()? {
        let mut item = Map::new();
        for (i, name) in names.iter().enumerate() {
            let value = match row.get_ref(i)? {
                rusqlite::types::ValueRef::Integer(n) => json!(n),
                rusqlite::types::ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                _ => Value::Null,
            };
            item.insert(name.clone(), value);
        }
        out.push(Value::Object(item));
    }
    Ok(out)
}

fn contents(node: &Node) -> AppResult<Value> {
    let conn = node.db.lock().expect("db lock");
    Ok(json!({
        "devices": rows(&conn, "SELECT name FROM devices WHERE status='active' ORDER BY name")?,
        "contact_keys": rows(&conn, "SELECT public_key, private_key, secret FROM family_contact_keys WHERE retired=0
                                     ORDER BY created_at DESC, public_key DESC LIMIT 1")?,
        "contacts": rows(&conn, "SELECT contact_id, name, their_key, addresses, direction, status, intro, trial_until,
                                        requested_at, accepted_at, updated_at FROM family_contacts")?,
        "contact_routes": rows(&conn, "SELECT contact_id, mode, address, updated_at FROM contact_route")?,
        "notes": rows(&conn, "SELECT note_id, title, body, updated_at, updated_by FROM notes")?,
        "tasks": rows(&conn, "SELECT task_id, title, done, due_date, priority, notes, updated_at, updated_by FROM tasks")?,
        "calendar": rows(&conn, "SELECT event_id, title, starts_at, remind_minutes, notes, done, created_at FROM calendar_events")?,
    }))
}

/// Записать свежий паспорт. Нужен код восстановления семьи (его открытый ключ).
fn make(node: &Node) -> AppResult<Vec<u8>> {
    let network_id = node
        .network_id()
        .ok_or_else(|| AppError::bad_request("node is not joined to a network"))?;
    let recovery = recovery_public(node).ok_or_else(|| {
        AppError::bad_request("create a family recovery code on the main device first")
    })?;
    let seed: [u8; 32] = crypto::random_bytes(32)
        .try_into()
        .map_err(|_| AppError::internal("rng failure"))?;
    let ephemeral = crypto::public_key_b64(&SigningKey::from_bytes(&seed));
    let made_at = crypto::now_unix();
    let header = serde_json::to_string(&Header {
        network_id,
        recovery_public: recovery.clone(),
        ephemeral_public: ephemeral.clone(),
        made_at,
    })?;
    let key = crate::contact_enc::shared_key(&crypto::b64_encode(&seed), &ephemeral, &recovery)?;
    let sealed = crate::contact_enc::seal(&key, &header, contents(node)?.to_string().as_bytes())?;
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(header.as_bytes());
    out.push(b'\n');
    out.extend_from_slice(&sealed);
    let target = path(node);
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = target.with_extension("tmp");
    std::fs::write(&tmp, &out)?;
    std::fs::rename(&tmp, &target)?;
    node.set_setting(MADE_AT, &made_at.to_string())?;
    node.set_setting(MADE_FOR, &recovery)?;
    Ok(out)
}

pub fn status(node: &Node) -> AppResult<Value> {
    let at = |key| Some(number(node, key)).filter(|v| *v > 0);
    Ok(json!({
        "has_recovery_code": recovery_public(node).is_some(),
        "made_at": at(MADE_AT),
        "exported_at": at(EXPORTED_AT),
    }))
}

/// Свежий паспорт для сохранения на флешку или в папку.
pub fn export(node: &Node) -> AppResult<Value> {
    let data = make(node)?;
    node.set_setting(EXPORTED_AT, &crypto::now_unix().to_string())?;
    Ok(json!({ "file_name": FILE_NAME, "data": crypto::b64_encode(&data) }))
}

/// Раз в неделю взрослое устройство обновляет паспорт (и сразу после нового кода), раз в месяц напоминает
/// сохранить его вне устройств.
pub fn maintenance(node: &Node) {
    if node.network_id().is_none() || crate::child_mode::is_child(node) {
        return;
    }
    let Some(recovery) = recovery_public(node) else {
        return;
    };
    let now = crypto::now_unix();
    let same_code = matches!(node.get_setting(MADE_FOR), Ok(Some(k)) if k == recovery);
    if !same_code || now - number(node, MADE_AT) >= WEEK {
        if let Err(e) = make(node) {
            eprintln!("family passport failed: {}", e.message);
            return;
        }
    }
    let exported = number(node, EXPORTED_AT);
    let reminded = number(node, REMINDED_AT);
    if now - exported >= MONTH && now - reminded >= MONTH {
        let _ = node.set_setting(REMINDED_AT, &now.to_string());
        if let Ok(conn) = node.db.lock() {
            let _ = conn.execute(
                "INSERT OR IGNORE INTO notifications(notification_id, kind, title, body, entity_id, created_at, silent)
                 VALUES(?1, 'backups', 'Сохраните паспорт семьи', ?2, '', ?3, 0)",
                params![
                    format!("passport:{now}"),
                    "Раз в месяц сохраняйте его на флешку: «Сеть и каналы» → «Семья и устройства»",
                    crypto::now_rfc3339()
                ],
            );
        }
    }
}

fn header(data: &[u8]) -> AppResult<Header> {
    let bad = || AppError::bad_request("this is not a family passport file");
    let rest = data.strip_prefix(MAGIC).ok_or_else(bad)?;
    let split = rest.iter().position(|b| *b == b'\n').ok_or_else(bad)?;
    serde_json::from_slice(&rest[..split]).map_err(|_| bad())
}

fn open(data: &[u8], code: &str) -> AppResult<Value> {
    let bad = || AppError::bad_request("this is not a family passport file");
    let rest = data.strip_prefix(MAGIC).ok_or_else(bad)?;
    let split = rest.iter().position(|b| *b == b'\n').ok_or_else(bad)?;
    let header_text = std::str::from_utf8(&rest[..split]).map_err(|_| bad())?;
    let header: Header = serde_json::from_str(header_text).map_err(|_| bad())?;
    let key = crate::ownership::recovery_key(&header.network_id, code);
    if crypto::public_key_b64(&key) != header.recovery_public {
        return Err(AppError::forbidden("wrong recovery code"));
    }
    let shared = crate::contact_enc::shared_key(
        &crypto::b64_encode(&key.to_bytes()),
        &header.recovery_public,
        &header.ephemeral_public,
    )?;
    let plain =
        crate::contact_enc::open(&shared, header_text, &rest[split + 1..]).map_err(|_| bad())?;
    Ok(serde_json::from_slice(&plain)?)
}

fn exists(node: &Node, sql: &str, id: &str) -> AppResult<bool> {
    let conn = node.db.lock().expect("db lock");
    Ok(conn.query_row(sql, [id], |_| Ok(())).optional()?.is_some())
}

/// Добавить из паспорта то, чего на устройстве нет. Ничего существующего не перезаписывается.
pub fn restore(node: &Node, data: &[u8], code: &str) -> AppResult<Value> {
    if node.network_id().is_none() {
        return Err(AppError::bad_request(
            "create the family first, then restore the passport",
        ));
    }
    // Паспорт подписывает всё от имени семьи, поэтому чужой файл опасен. Там, где код восстановления уже есть,
    // принимается только сделанный с ним; перенос — только главным устройством (в новой семье это её создатель).
    {
        // До блокировки базы: `network_id` берёт ту же блокировку.
        let me = node.identity().device_id;
        let network_id = node.network_id().unwrap_or_default();
        let conn = node.db.lock().expect("db lock");
        if crate::ownership::owner_of(&conn, &network_id)?.as_deref() != Some(me.as_str()) {
            return Err(AppError::forbidden(
                "restore the family passport on the main device",
            ));
        }
        if let Some(key) = crate::ownership::bundle(&conn).recovery {
            if header(data)?.recovery_public != key.to {
                return Err(AppError::forbidden(
                    "this passport was not made with the current recovery code of this family",
                ));
            }
        }
    }
    let passport = open(data, code)?;
    let list = |key: &str| passport[key].as_array().cloned().unwrap_or_default();
    let id = |item: &Value, key: &str| item[key].as_str().unwrap_or_default().to_string();
    let emit = |entity: &str, op: &str, id: &str, payload: Value| {
        crate::events::create_local_event(node, entity, op, id, payload).map(|_| ())
    };
    let count = |sql: &str| -> AppResult<i64> {
        let conn = node.db.lock().expect("db lock");
        Ok(conn.query_row(sql, [], |r| r.get(0))?)
    };

    // Контакты переезжают только в семью без своих контактов: вместе с ними меняется ключ контактов.
    let mut contacts = 0;
    let contacts_skipped = count("SELECT COUNT(*) FROM family_contacts")? > 0;
    if !contacts_skipped {
        if let Some(key) = list("contact_keys").first() {
            let public = id(key, "public_key");
            let current: Vec<String> = {
                let conn = node.db.lock().expect("db lock");
                let mut stmt = conn.prepare(
                    "SELECT public_key FROM family_contact_keys WHERE retired=0 AND public_key<>?1",
                )?;
                let found = stmt.query_map([&public], |r| r.get(0))?;
                found.collect::<Result<_, _>>()?
            };
            let now = crypto::now_unix();
            let payload = |retires: &str| {
                json!({ "public_key": public, "private_key": key["private_key"], "secret": key["secret"],
                        "created_at": now + 1, "updated_at": now, "retires": retires })
            };
            emit("contact_key", "set", &public, payload(""))?;
            for old in current {
                emit("contact_key", "set", &public, payload(&old))?;
            }
        }
        // Маршруты раньше самих контактов: «только через Tor» действует с первой же секунды после переноса.
        for item in list("contact_routes") {
            emit(
                "contact_route",
                "set",
                &id(&item, "contact_id"),
                item.clone(),
            )?;
        }
        for item in list("contacts") {
            let contact_id = id(&item, "contact_id");
            let mut payload = item.clone();
            payload["addresses"] = serde_json::from_str(item["addresses"].as_str().unwrap_or("[]"))
                .unwrap_or_else(|_| json!([]));
            payload["rotation_pending"] = json!(0);
            payload["rotation_from"] = json!("");
            emit("contact", "upsert", &contact_id, payload)?;
            contacts += 1;
        }
    }
    let mut notes = 0;
    for item in list("notes") {
        let note_id = id(&item, "note_id");
        if !exists(node, "SELECT 1 FROM notes WHERE note_id=?1", &note_id)? {
            emit("note", "upsert", &note_id, item)?;
            notes += 1;
        }
    }
    let mut tasks = 0;
    for mut item in list("tasks") {
        let task_id = id(&item, "task_id");
        if !exists(node, "SELECT 1 FROM tasks WHERE task_id=?1", &task_id)? {
            item["done"] = json!(item["done"].as_i64() == Some(1));
            emit("task", "upsert", &task_id, item)?;
            tasks += 1;
        }
    }
    let mut calendar = 0;
    {
        let conn = node.db.lock().expect("db lock");
        for item in list("calendar") {
            calendar += conn.execute(
                "INSERT OR IGNORE INTO calendar_events(event_id, title, starts_at, remind_minutes, notes, done, created_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    id(&item, "event_id"),
                    id(&item, "title"),
                    id(&item, "starts_at"),
                    item["remind_minutes"].as_i64().unwrap_or(15),
                    id(&item, "notes"),
                    item["done"].as_i64().unwrap_or(0),
                    id(&item, "created_at"),
                ],
            )?;
        }
    }
    let devices: Vec<String> = list("devices").iter().map(|d| id(d, "name")).collect();
    Ok(json!({
        "contacts": contacts,
        "contacts_skipped": contacts_skipped,
        "notes": notes,
        "tasks": tasks,
        "calendar": calendar,
        "devices": devices,
    }))
}
