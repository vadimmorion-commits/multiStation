use crate::crypto;
use crate::db::Node;
use crate::error::{AppError, AppResult};
use ring::aead::{self, LessSafeKey, UnboundKey, AES_256_GCM, NONCE_LEN};
use ring::pbkdf2;
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

const BACKUP_MAGIC: &[u8; 8] = b"DPPB1ENC";
const SALT_LEN: usize = 16;
const PBKDF2_ITERS: u32 = 210_000;

fn backup_key(passphrase: &str, salt: &[u8]) -> [u8; 32] {
    let mut key = [0u8; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        std::num::NonZeroU32::new(PBKDF2_ITERS).expect("iterations > 0"),
        salt,
        passphrase.as_bytes(),
        &mut key,
    );
    key
}

pub fn encrypt_backup_bytes(plain: &[u8], passphrase: &str) -> AppResult<Vec<u8>> {
    let rng = SystemRandom::new();
    let mut salt = [0u8; SALT_LEN];
    rng.fill(&mut salt)
        .map_err(|_| AppError::internal("rng failure"))?;
    let mut nonce = [0u8; NONCE_LEN];
    rng.fill(&mut nonce)
        .map_err(|_| AppError::internal("rng failure"))?;
    let key = backup_key(passphrase, &salt);
    let key = LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, &key).map_err(|_| AppError::internal("invalid key"))?,
    );
    let mut in_out = plain.to_vec();
    key.seal_in_place_append_tag(
        aead::Nonce::assume_unique_for_key(nonce),
        aead::Aad::from(BACKUP_MAGIC),
        &mut in_out,
    )
    .map_err(|_| AppError::internal("backup encryption failed"))?;
    let mut out = Vec::with_capacity(8 + SALT_LEN + NONCE_LEN + in_out.len());
    out.extend_from_slice(BACKUP_MAGIC);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&in_out);
    Ok(out)
}

pub fn decrypt_backup_bytes(data: &[u8], passphrase: &str) -> AppResult<Vec<u8>> {
    if data.len() < 8 + SALT_LEN + NONCE_LEN + 16 || &data[..8] != BACKUP_MAGIC {
        return Err(AppError::bad_request("not an encrypted backup"));
    }
    let salt = &data[8..8 + SALT_LEN];
    let mut nonce = [0u8; NONCE_LEN];
    nonce.copy_from_slice(&data[8 + SALT_LEN..8 + SALT_LEN + NONCE_LEN]);
    let key = backup_key(passphrase, salt);
    let key = LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, &key).map_err(|_| AppError::internal("invalid key"))?,
    );
    let mut in_out = data[8 + SALT_LEN + NONCE_LEN..].to_vec();
    let plain = key
        .open_in_place(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(BACKUP_MAGIC),
            &mut in_out,
        )
        .map_err(|_| AppError::forbidden("wrong passphrase or corrupted backup"))?;
    Ok(plain.to_vec())
}

pub fn create_backup(node: &Arc<Node>, note: &str, passphrase: Option<&str>) -> AppResult<Value> {
    let passphrase = passphrase.filter(|p| !p.is_empty());
    let backup_id = uuid::Uuid::new_v4().to_string();
    let file_name = format!(
        "backup-{}-{}.db",
        chrono::Utc::now().format("%Y%m%d-%H%M%S-%3f"),
        &backup_id[..8]
    );
    let target = node.data_dir.join("backups").join(&file_name);
    {
        let conn = node.db.lock().expect("db lock");
        conn.execute(
            "VACUUM INTO ?1",
            params![target.to_string_lossy().to_string()],
        )?;
    }
    let plain = std::fs::read(&target)?;
    let bytes = match passphrase {
        Some(p) => {
            let encrypted = encrypt_backup_bytes(&plain, p)?;
            std::fs::write(&target, &encrypted)?;
            encrypted
        }
        None => plain,
    };
    let encrypted = passphrase.is_some();
    let sha = crypto::sha256_hex(&bytes);
    let size = bytes.len() as i64;
    let now = crypto::now_rfc3339();
    let conn = node.db.lock().expect("db lock");
    conn.execute(
        "INSERT INTO backups(backup_id, file_name, created_at, size, sha256, note, encrypted)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![backup_id, file_name, now, size, sha, note, encrypted as i64],
    )?;
    Ok(json!({
        "backup_id": backup_id,
        "file_name": file_name,
        "created_at": now,
        "size": size,
        "sha256": sha,
        "verified": true,
        "note": note,
        "encrypted": encrypted,
    }))
}

pub fn list_backups(node: &Node) -> AppResult<Vec<Value>> {
    let conn = node.db.lock().expect("db lock");
    let mut stmt = conn.prepare(
        "SELECT backup_id, file_name, created_at, size, sha256, verified_at, note, encrypted
         FROM backups ORDER BY created_at DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "backup_id": r.get::<_, String>(0)?,
            "file_name": r.get::<_, String>(1)?,
            "created_at": r.get::<_, String>(2)?,
            "size": r.get::<_, i64>(3)?,
            "sha256": r.get::<_, String>(4)?,
            "verified_at": r.get::<_, Option<String>>(5)?,
            "note": r.get::<_, String>(6)?,
            "encrypted": r.get::<_, i64>(7)? != 0,
        }))
    })?;
    let out = rows.collect::<Result<Vec<_>, _>>()?;
    Ok(out)
}

pub fn verify_backup(node: &Node, backup_id: &str, passphrase: Option<&str>) -> AppResult<Value> {
    let (file_name, expected, encrypted): (String, String, bool) = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT file_name, sha256, encrypted FROM backups WHERE backup_id=?1",
            params![backup_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0)),
        )
        .map_err(|_| AppError::not_found("backup not found"))?
    };
    let path = backup_path(node, &file_name)?;
    let bytes = std::fs::read(&path)?;
    let actual = crypto::sha256_hex(&bytes);
    if actual != expected {
        return Err(AppError::conflict(format!(
            "backup integrity check failed: expected {expected}, got {actual}"
        )));
    }
    if encrypted {
        let passphrase = passphrase
            .filter(|p| !p.is_empty())
            .ok_or_else(|| AppError::bad_request("backup is encrypted; passphrase required"))?;
        let plain = decrypt_backup_bytes(&bytes, passphrase)?;
        if !plain.starts_with(b"SQLite format 3\0") {
            return Err(AppError::conflict(
                "decrypted backup is not a SQLite database",
            ));
        }
    }
    {
        let conn = node.db.lock().expect("db lock");
        conn.execute(
            "UPDATE backups SET verified_at=?2 WHERE backup_id=?1",
            params![backup_id, crypto::now_rfc3339()],
        )?;
    }
    Ok(
        json!({ "backup_id": backup_id, "verified": true, "sha256": actual, "encrypted": encrypted }),
    )
}

pub fn restore_backup(
    node: &Arc<Node>,
    backup_id: &str,
    passphrase: Option<&str>,
) -> AppResult<Value> {
    #[derive(Debug)]
    struct BackupRow {
        backup_id: String,
        file_name: String,
        created_at: String,
        size: i64,
        sha256: String,
        verified_at: Option<String>,
        note: String,
        encrypted: bool,
    }
    let (file_name, encrypted, expected, registry) = {
        let conn = node.db.lock().expect("db lock");
        let mut stmt = conn.prepare(
            "SELECT backup_id, file_name, created_at, size, sha256, verified_at, note, encrypted FROM backups",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(BackupRow {
                backup_id: r.get(0)?,
                file_name: r.get(1)?,
                created_at: r.get(2)?,
                size: r.get(3)?,
                sha256: r.get(4)?,
                verified_at: r.get(5)?,
                note: r.get(6)?,
                encrypted: r.get::<_, i64>(7)? != 0,
            })
        })?;
        let mut registry = Vec::new();
        let mut target = None;
        for row in rows {
            let row = row?;
            if row.backup_id == backup_id {
                target = Some((row.file_name.clone(), row.encrypted, row.sha256.clone()));
            }
            registry.push(row);
        }
        let (file_name, encrypted, expected) =
            target.ok_or_else(|| AppError::not_found("backup not found"))?;
        (file_name, encrypted, expected, registry)
    };
    let source_path = backup_path(node, &file_name)?;
    // Изменённый или повреждённый файл не восстанавливается (та же сверка, что при проверке копии).
    let actual = crypto::sha256_hex(&std::fs::read(&source_path)?);
    if actual != expected {
        return Err(AppError::conflict(format!(
            "backup integrity check failed: expected {expected}, got {actual}"
        )));
    }
    // Пока упорядочивание применяет или откатывает пакет (или идёт возврат и очистка карантина), базу менять
    // нельзя: журнал пишется в неё же. Замок занимается атомарно и держится до конца восстановления, так что новые
    // применение, откат и работа с карантином в это время получают 409.
    let _organizer_lock = crate::organizer::api::try_begin(&node.data_dir, crate::organizer::api::Job::DbRestore)
        .ok_or_else(|| {
            AppError::conflict(
                "Идёт упорядочивание файлов (предпросмотр, применение, откат или работа с карантином). Дождитесь завершения и повторите",
            )
        })?;
    let (open_path, temp_path) = if encrypted {
        let passphrase = passphrase
            .filter(|p| !p.is_empty())
            .ok_or_else(|| AppError::bad_request("backup is encrypted; passphrase required"))?;
        let data = std::fs::read(&source_path)?;
        let plain = decrypt_backup_bytes(&data, passphrase)?;
        if !plain.starts_with(b"SQLite format 3\0") {
            return Err(AppError::conflict(
                "decrypted backup is not a SQLite database",
            ));
        }
        let tmp = node
            .data_dir
            .join("backups")
            .join(format!(".restore-{}.db", uuid::Uuid::new_v4()));
        std::fs::write(&tmp, &plain)?;
        (tmp.clone(), Some(tmp))
    } else {
        (source_path, None)
    };
    let outcome = (|| -> AppResult<()> {
        let source = rusqlite::Connection::open(&open_path)?;
        let mut dest = node.db.lock().expect("db lock");
        {
            let backup = rusqlite::backup::Backup::new(&source, &mut dest)?;
            backup.run_to_completion(64, std::time::Duration::from_millis(10), None)?;
        }
        // Копия могла быть сделана старой версией: те же миграции схемы, что при открытии узла, до любой работы
        // с восстановленными данными (входящие сообщения, журнал, упорядочивание).
        crate::db::migrate_schema(&dest)?;
        dest.execute_batch(
            "CREATE TABLE IF NOT EXISTS used_nonces (nonce TEXT PRIMARY KEY, expires_at INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS login_attempts (
                 attempt_id TEXT PRIMARY KEY,
                 session_id TEXT,
                 success    INTEGER NOT NULL,
                 reason     TEXT NOT NULL,
                 created_at TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS sessions (
                 session_id TEXT PRIMARY KEY,
                 created_at TEXT NOT NULL,
                 unlocked   INTEGER NOT NULL DEFAULT 1,
                 expires_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS recovery_codes (
                 code_hash  TEXT PRIMARY KEY,
                 created_at TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS media_sources (
                 source_id  TEXT PRIMARY KEY,
                 title      TEXT NOT NULL,
                 url        TEXT NOT NULL,
                 kind       TEXT NOT NULL,
                 created_at TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS local_media (
                 id         TEXT PRIMARY KEY,
                 title      TEXT NOT NULL,
                 path       TEXT NOT NULL UNIQUE,
                 kind       TEXT NOT NULL,
                 size       INTEGER NOT NULL DEFAULT 0,
                 mtime      INTEGER NOT NULL DEFAULT 0,
                 created_at TEXT NOT NULL
             );",
        )?;
        // The registry of backups is local metadata and must survive a restore.
        for row in &registry {
            dest.execute(
                "INSERT OR REPLACE INTO backups(backup_id, file_name, created_at, size, sha256,
                                                verified_at, note, encrypted)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    row.backup_id,
                    row.file_name,
                    row.created_at,
                    row.size,
                    row.sha256,
                    row.verified_at,
                    row.note,
                    row.encrypted as i64
                ],
            )?;
        }
        // Упорядочивание: журнал пакетов и карантина из копии мог отстать от диска. Прерванные пакеты
        // переводятся в состояния, из которых можно продолжить или откатить, записи карантина сверяются с диском.
        let now = crypto::now_unix();
        crate::organizer::startup_recover(&dest, now);
        crate::organizer::io::quarantine_sync_after_restore(&dest, now);
        Ok(())
    })();
    if let Some(tmp) = temp_path {
        let _ = std::fs::remove_file(tmp);
    }
    outcome?;
    node.reload_identity()?;
    let counts = node_stats_counts(node)?;
    Ok(json!({ "backup_id": backup_id, "restored": true, "stats": counts }))
}

fn backup_path(node: &Node, file_name: &str) -> AppResult<PathBuf> {
    let path = node.data_dir.join("backups").join(file_name);
    if !path.exists() {
        return Err(AppError::not_found("backup file is missing on disk"));
    }
    Ok(path)
}

fn node_stats_counts(node: &Node) -> AppResult<serde_json::Value> {
    let conn = node.db.lock().expect("db lock");
    let count = |table: &str| -> AppResult<i64> {
        let sql = format!("SELECT COUNT(*) FROM {table}");
        Ok(conn.query_row(&sql, [], |r| r.get(0))?)
    };
    Ok(json!({
        "events": count("events")?,
        "notes": count("notes")?,
        "tasks": count("tasks")?,
        "library_items": count("library_items")?,
        "messages": count("messages")?,
    }))
}

pub fn backup_exists(node: &Node, backup_id: &str) -> AppResult<bool> {
    let conn = node.db.lock().expect("db lock");
    Ok(conn
        .query_row(
            "SELECT 1 FROM backups WHERE backup_id=?1",
            params![backup_id],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
        .is_some())
}

/// Создаёт резервную копию и сразу проверяет её чтением; при сбое удаляет файл.
pub fn create_verified_backup(
    node: &Arc<Node>,
    note: &str,
    passphrase: Option<&str>,
) -> AppResult<Value> {
    let created = create_backup(node, note, passphrase)?;
    let backup_id = created["backup_id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    match verify_backup(node, &backup_id, passphrase) {
        Ok(verified) => {
            let conn = node.db.lock().expect("db lock");
            let now = crypto::now_rfc3339();
            conn.execute(
                "UPDATE backups SET verified_at=?1 WHERE backup_id=?2",
                params![now, backup_id],
            )?;
            let mut out = created;
            out["verified"] = json!(true);
            out["verify"] = verified;
            Ok(out)
        }
        Err(e) => {
            let _ = delete_backup_file(node, &backup_id);
            Err(AppError::internal(format!(
                "backup verification failed: {}",
                e.message
            )))
        }
    }
}

fn delete_backup_file(node: &Node, backup_id: &str) -> AppResult<()> {
    let conn = node.db.lock().expect("db lock");
    let file_name: Option<String> = conn
        .query_row(
            "SELECT file_name FROM backups WHERE backup_id=?1",
            params![backup_id],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(name) = file_name {
        let _ = std::fs::remove_file(node.data_dir.join("backups").join(name));
        conn.execute("DELETE FROM backups WHERE backup_id=?1", params![backup_id])?;
    }
    Ok(())
}

/// Диагностика при запуске: целостность базы, наличие файлов и резервных копий.
pub fn diagnostics(node: &Arc<Node>) -> AppResult<Value> {
    let (integrity, files, blobs, messages) = {
        let conn = node.db.lock().expect("db lock");
        let integrity: String = conn
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .unwrap_or_else(|_| "error".to_string());
        let count = |table: &str| -> i64 {
            conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap_or(0)
        };
        (integrity, count("files"), count("blobs"), count("messages"))
    };
    let backups = list_backups(node)?;
    let healthy = integrity.eq_ignore_ascii_case("ok");
    let latest = backups.first().cloned().unwrap_or(Value::Null);
    let issues = if healthy {
        Vec::<String>::new()
    } else {
        vec!["database integrity check failed".to_string()]
    };
    let report = json!({
        "healthy": healthy,
        "integrity": integrity,
        "files": files,
        "blobs": blobs,
        "messages": messages,
        "backups": backups.len(),
        "latest_backup": latest,
        "issues": issues,
        "checked_at": crypto::now_rfc3339(),
    });
    node.set_setting("diagnostics_report", &report.to_string())?;
    Ok(report)
}

/// Ремонт на месте: при повреждённой базе восстанавливает последнюю проверенную копию.
pub fn repair(node: &Arc<Node>) -> AppResult<Value> {
    let report = diagnostics(node)?;
    if report["healthy"] == true {
        return Ok(json!({ "repaired": false, "healthy": true, "report": report }));
    }
    let backups = list_backups(node)?;
    let mut restored_from = Value::Null;
    for b in &backups {
        let id = b["backup_id"].as_str().unwrap_or_default();
        if id.is_empty() {
            continue;
        }
        if verify_backup(node, id, None).is_ok() {
            restore_backup(node, id, None)?;
            restored_from = json!(id);
            break;
        }
    }
    if restored_from.is_null() {
        return Err(AppError::internal(
            "no verified backup available to repair the database",
        ));
    }
    Ok(json!({
        "repaired": true,
        "restored_from": restored_from,
        "healthy": diagnostics(node)?["healthy"],
    }))
}

/// Шаги мастера переноса узла на другой компьютер (с экспортом проверенной копии).
pub fn transfer_guide(node: &Arc<Node>) -> AppResult<Value> {
    let export = create_verified_backup(node, "transfer", None)?;
    Ok(json!({
        "backup": export,
        "steps": [
            "export",
            "copy_to_new_pc",
            "install_and_start",
            "restore_backup",
            "verify",
        ],
        "notes": {
            "export": "Создана проверенная резервная копия узла.",
            "copy_to_new_pc": "Скопируйте файл копии из папки data/backups на новый компьютер.",
            "install_and_start": "Установите приложение и запустите узел на новом компьютере.",
            "restore_backup": "В разделе «Резервные копии» восстановите копию по её идентификатору.",
            "verify": "Проверьте целостность: диагностика должна вернуть healthy=true.",
        },
        "backup_id": export["backup_id"],
    }))
}
