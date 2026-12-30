//! `<данные>/remote.db` — всё об удалённом управлении этого устройства. Отдельный файл намеренно: он не
//! синхронизируется, не входит в резервные копии (они делаются из `platform.db`) и в `.dpp-bundle`. Поэтому
//! восстановление старой копии не включает управление заново и не возвращает прежний пароль.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

pub const FILE: &str = "remote.db";
/// Что открывали: экран или файлы (поле `kind` журнала).
pub const SCREEN: &str = "screen";
pub const FILES: &str = "files";
/// Записей журнала сеансов хранится не больше.
const MAX_JOURNAL: i64 = 500;

const SCHEMA: &str = "
PRAGMA secure_delete = ON;
CREATE TABLE IF NOT EXISTS remote_host (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS remote_saved (device_id TEXT PRIMARY KEY, public_key TEXT NOT NULL, secret BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS remote_sessions (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    device_id   TEXT NOT NULL,
    device_name TEXT NOT NULL,
    started_at  INTEGER NOT NULL,
    ended_at    INTEGER,
    reason      TEXT NOT NULL DEFAULT '',
    internet    INTEGER NOT NULL DEFAULT 0,
    kind        TEXT NOT NULL DEFAULT 'screen'
);
";

fn with<T>(node: &Node, run: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> AppResult<T> {
    let mut slot = node.remote.store.lock().expect("remote store lock");
    if slot.is_none() {
        let conn = Connection::open(node.data_dir.join(FILE))?;
        conn.execute_batch(SCHEMA)?;
        // Журнал прежних версий — без отметок «через интернет» и «файлы».
        for (column, kind) in [
            ("internet", "INTEGER NOT NULL DEFAULT 0"),
            ("kind", "TEXT NOT NULL DEFAULT 'screen'"),
        ] {
            let old = conn
                .prepare(&format!("SELECT {column} FROM remote_sessions LIMIT 1"))
                .is_err();
            if old {
                conn.execute_batch(&format!(
                    "ALTER TABLE remote_sessions ADD COLUMN {column} {kind}"
                ))?;
            }
        }
        // Сеансы, оборванные вместе с программой.
        conn.execute(
            "UPDATE remote_sessions SET ended_at=started_at, reason='interrupted' WHERE ended_at IS NULL",
            [],
        )?;
        *slot = Some(conn);
    }
    let conn = slot
        .as_ref()
        .ok_or_else(|| AppError::internal("remote store is closed"))?;
    Ok(run(conn)?)
}

/// Настройки управляемого устройства и счётчик попыток пароля (переживает перезапуск).
#[derive(Debug, Default, Clone)]
pub struct Host {
    pub enabled: bool,
    pub password_hash: Option<String>,
    pub failures: u32,
    pub next_attempt_at: i64,
}

fn get(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT value FROM remote_host WHERE key=?1", [key], |r| {
        r.get(0)
    })
    .optional()
}

fn put(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO remote_host(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![key, value],
    )?;
    Ok(())
}

pub fn host(node: &Node) -> AppResult<Host> {
    with(node, |c| {
        Ok(Host {
            enabled: get(c, "enabled")?.as_deref() == Some("1"),
            password_hash: get(c, "password")?,
            failures: get(c, "failures")?
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            next_attempt_at: get(c, "next_attempt_at")?
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
        })
    })
}

/// Разрешено ли управление. Ошибка чтения — «нет».
pub fn enabled(node: &Node) -> bool {
    host(node).is_ok_and(|h| h.enabled && h.password_hash.is_some())
}

pub fn set_enabled(node: &Node, enabled: bool) -> AppResult<()> {
    with(node, |c| put(c, "enabled", if enabled { "1" } else { "0" }))
}

/// Новый пароль доступа (только хеш) начинает счёт попыток заново.
pub fn set_password_hash(node: &Node, hash: &str) -> AppResult<()> {
    with(node, |c| {
        put(c, "password", hash)?;
        put(c, "failures", "0")?;
        put(c, "next_attempt_at", "0")
    })
}

pub fn set_attempts(node: &Node, failures: u32, next_attempt_at: i64) -> AppResult<()> {
    with(node, |c| {
        put(c, "failures", &failures.to_string())?;
        put(c, "next_attempt_at", &next_attempt_at.to_string())
    })
}

/// Связь через интернет на этом устройстве (и для звонков, и для приёма).
#[derive(Debug, Default, Clone)]
pub struct Internet {
    /// Управление экраном.
    pub enabled: bool,
    /// Файлы (проводник): отдельное согласие.
    pub files: bool,
    /// Свой сервер-посредник; пусто — общедоступные серверы проекта iroh.
    pub relay: String,
}

pub fn internet(node: &Node) -> AppResult<Internet> {
    with(node, |c| {
        Ok(Internet {
            enabled: get(c, "internet")?.as_deref() == Some("1"),
            files: get(c, "internet_files")?.as_deref() == Some("1"),
            relay: get(c, "internet_relay")?.unwrap_or_default(),
        })
    })
}

pub fn set_internet(node: &Node, internet: &Internet) -> AppResult<()> {
    let flag = |on| if on { "1" } else { "0" };
    with(node, |c| {
        put(c, "internet", flag(internet.enabled))?;
        put(c, "internet_files", flag(internet.files))?;
        put(c, "internet_relay", &internet.relay)
    })
}

pub fn session_started(
    node: &Node,
    device_id: &str,
    name: &str,
    at: i64,
    internet: bool,
    kind: &str,
) -> AppResult<i64> {
    with(node, |c| {
        c.execute(
            "INSERT INTO remote_sessions(device_id, device_name, started_at, internet, kind) VALUES(?1, ?2, ?3, ?4, ?5)",
            params![device_id, name, at, internet, kind],
        )?;
        let id = c.last_insert_rowid();
        c.execute(
            "DELETE FROM remote_sessions WHERE id <= ?1 - ?2",
            params![id, MAX_JOURNAL],
        )?;
        Ok(id)
    })
}

pub fn session_ended(node: &Node, id: i64, at: i64, reason: &str) -> AppResult<()> {
    with(node, |c| {
        c.execute(
            "UPDATE remote_sessions SET ended_at=?2, reason=?3 WHERE id=?1",
            params![id, at, reason],
        )?;
        Ok(())
    })
}

/// Журнал сеансов: кто, когда, сколько. Ни снимков, ни набранного.
pub fn journal(node: &Node, limit: i64) -> AppResult<Vec<Value>> {
    with(node, |c| {
        let mut stmt = c.prepare(
            "SELECT device_id, device_name, started_at, ended_at, reason, internet, kind FROM remote_sessions ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit], |r| {
            let started: i64 = r.get(2)?;
            let ended: Option<i64> = r.get(3)?;
            Ok(json!({
                "device_id": r.get::<_, String>(0)?,
                "device_name": r.get::<_, String>(1)?,
                "started_at": started,
                "ended_at": ended,
                "seconds": ended.map(|e| (e - started).max(0)),
                "reason": r.get::<_, String>(4)?,
                "internet": r.get::<_, bool>(5)?,
                "kind": r.get::<_, String>(6)?,
            }))
        })?;
        rows.collect()
    })
}

pub fn save_secret(node: &Node, device_id: &str, public_key: &str, secret: &[u8]) -> AppResult<()> {
    with(node, |c| {
        c.execute(
            "INSERT INTO remote_saved(device_id, public_key, secret) VALUES(?1, ?2, ?3)
             ON CONFLICT(device_id) DO UPDATE SET public_key=excluded.public_key, secret=excluded.secret",
            params![device_id, public_key, secret],
        )?;
        Ok(())
    })
}

/// Сохранённый секрет, только для того же ключа устройства.
pub fn secret(node: &Node, device_id: &str, public_key: &str) -> AppResult<Option<Vec<u8>>> {
    with(node, |c| {
        c.query_row(
            "SELECT secret FROM remote_saved WHERE device_id=?1 AND public_key=?2",
            params![device_id, public_key],
            |r| r.get(0),
        )
        .optional()
    })
}

pub fn forget_secret(node: &Node, device_id: &str) -> AppResult<()> {
    with(node, |c| {
        c.execute("DELETE FROM remote_saved WHERE device_id=?1", [device_id])?;
        Ok(())
    })
}

pub fn saved_devices(node: &Node) -> AppResult<Vec<String>> {
    with(node, |c| {
        let mut stmt = c.prepare("SELECT device_id FROM remote_saved ORDER BY device_id")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        rows.collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// База прежней версии открывается, журнал цел, новые записи различают экран и файлы.
    #[test]
    fn an_old_journal_gets_the_new_columns() {
        let dir = tempfile::tempdir().unwrap();
        let node = Node::open(crate::db::NodeConfig {
            data_dir: dir.path().to_path_buf(),
            node_name: "host".into(),
            local_port: 0,
            peer_port: 4000,
            advertise_url: None,
        })
        .unwrap();
        *node.remote.store.lock().unwrap() = None;
        let _ = std::fs::remove_file(dir.path().join(FILE));
        Connection::open(dir.path().join(FILE))
            .unwrap()
            .execute_batch(
                "CREATE TABLE remote_sessions (id INTEGER PRIMARY KEY AUTOINCREMENT, device_id TEXT NOT NULL,
                 device_name TEXT NOT NULL, started_at INTEGER NOT NULL, ended_at INTEGER, reason TEXT NOT NULL DEFAULT '');
                 INSERT INTO remote_sessions(device_id, device_name, started_at, ended_at) VALUES('d', 'old', 1, 2);",
            )
            .unwrap();
        session_started(&node, "d", "new", 3, true, FILES).unwrap();
        let journal = journal(&node, 10).unwrap();
        let kinds: Vec<_> = journal
            .iter()
            .map(|j| {
                (
                    j["device_name"].clone(),
                    j["kind"].clone(),
                    j["internet"].clone(),
                )
            })
            .collect();
        assert_eq!(
            kinds,
            vec![
                (json!("new"), json!("files"), json!(true)),
                (json!("old"), json!("screen"), json!(false)),
            ]
        );
    }
}
