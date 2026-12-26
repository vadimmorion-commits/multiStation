use crate::crypto;
use crate::db::Node;
use crate::error::{AppError, AppResult};

use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::OptionalExtension;
use serde_json::{json, Value};

/// Магия и размеры запечатанной полезной нагрузки события.
const E2EE_MAGIC: &[u8; 4] = b"E2E1";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;

/// Сетевой ключ — общий секрет сети (строка приглашения/настройки сети).
/// Хранится только в settings локального узла, в события и API не выдаётся.
pub fn network_key(node: &Node) -> AppResult<Option<String>> {
    let conn = node
        .db
        .lock()
        .map_err(|_| AppError::internal("db lock poisoned"))?;
    let key: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key='network_key'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    Ok(key)
}

pub fn ensure_network_key(node: &Node) -> AppResult<String> {
    if let Some(key) = network_key(node)? {
        return Ok(key);
    }
    let rng = SystemRandom::new();
    let mut raw = [0u8; KEY_LEN];
    rng.fill(&mut raw)
        .map_err(|_| AppError::internal("rng failure"))?;
    let key = crypto::b64_encode(&raw);
    let conn = node
        .db
        .lock()
        .map_err(|_| AppError::internal("db lock poisoned"))?;
    conn.execute(
        "INSERT INTO settings(key, value) VALUES('network_key', ?1)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        rusqlite::params![key],
    )?;
    Ok(key)
}

/// Устанавливает сетевой ключ (при вступлении в сеть — из данных приглашения).
pub fn set_network_key(node: &Node, key: &str) -> AppResult<()> {
    if key.len() < 16 {
        return Err(AppError::bad_request("network key too short"));
    }
    let conn = node
        .db
        .lock()
        .map_err(|_| AppError::internal("db lock poisoned"))?;
    conn.execute(
        "INSERT INTO settings(key, value) VALUES('network_key', ?1)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        rusqlite::params![key],
    )?;
    Ok(())
}

fn derive_key(passphrase: &str, salt: &[u8]) -> [u8; KEY_LEN] {
    let mut key = [0u8; KEY_LEN];
    ring::pbkdf2::derive(
        ring::pbkdf2::PBKDF2_HMAC_SHA256,
        std::num::NonZeroU32::new(120_000).expect("iterations > 0"),
        salt,
        passphrase.as_bytes(),
        &mut key,
    );
    key
}

/// Шифрует полезную нагрузку события сетевым ключом: E2E1|salt|nonce|ciphertext.
pub fn seal_payload(plain: &Value, key_material: &str) -> AppResult<String> {
    let rng = SystemRandom::new();
    let mut salt = [0u8; SALT_LEN];
    rng.fill(&mut salt)
        .map_err(|_| AppError::internal("rng failure"))?;
    let mut nonce = [0u8; NONCE_LEN];
    rng.fill(&mut nonce)
        .map_err(|_| AppError::internal("rng failure"))?;
    let key = derive_key(key_material, &salt);
    let key = LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, &key).map_err(|_| AppError::internal("invalid key"))?,
    );
    let mut in_out = serde_json::to_vec(plain).map_err(|e| AppError::internal(e.to_string()))?;
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::from(E2EE_MAGIC),
        &mut in_out,
    )
    .map_err(|_| AppError::internal("payload encryption failed"))?;
    let mut out = Vec::with_capacity(4 + SALT_LEN + NONCE_LEN + in_out.len());
    out.extend_from_slice(E2EE_MAGIC);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&in_out);
    Ok(crypto::b64_encode(&out))
}

/// Расшифровывает запечатанную полезную нагрузку. Возвращает None, если данные не зашифрованы.
pub fn open_payload(sealed: &str, key_material: &str) -> AppResult<Option<Value>> {
    let raw = match crypto::b64_decode(sealed) {
        Ok(raw) => raw,
        Err(_) => return Ok(None),
    };
    if raw.len() < 4 + SALT_LEN + NONCE_LEN + 16 || &raw[..4] != E2EE_MAGIC {
        return Ok(None);
    }
    let salt = &raw[4..4 + SALT_LEN];
    let mut nonce = [0u8; NONCE_LEN];
    nonce.copy_from_slice(&raw[4 + SALT_LEN..4 + SALT_LEN + NONCE_LEN]);
    let key = derive_key(key_material, salt);
    let key = LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, &key).map_err(|_| AppError::internal("invalid key"))?,
    );
    let mut in_out = raw[4 + SALT_LEN + NONCE_LEN..].to_vec();
    let plain = key
        .open_in_place(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(E2EE_MAGIC),
            &mut in_out,
        )
        .map_err(|_| AppError::forbidden("cannot decrypt event payload: wrong network key"))?;
    Ok(Some(
        serde_json::from_slice(plain).map_err(|e| AppError::internal(e.to_string()))?,
    ))
}

/// Открыть действующим ключом или одним из прежних ключей связки.
pub fn open_payload_any(
    conn: &rusqlite::Connection,
    sealed: &str,
    primary: &str,
) -> AppResult<Option<Value>> {
    open_payload(sealed, primary).or_else(|e| {
        crate::family_keys::load(conn)
            .iter()
            .find_map(|k| open_payload(sealed, &k.key).ok())
            .ok_or(e)
    })
}

/// Магия зашифрованного файлового чанка (хранение на диске).
const CHUNK_MAGIC: &[u8; 4] = b"FEN1";

/// Шифрует чанк файла сетевым ключом для хранения на диске: FEN1|salt|nonce|ciphertext.
pub fn seal_bytes(plain: &[u8], key_material: &str) -> AppResult<Vec<u8>> {
    let rng = SystemRandom::new();
    let mut salt = [0u8; SALT_LEN];
    rng.fill(&mut salt)
        .map_err(|_| AppError::internal("rng failure"))?;
    let mut nonce = [0u8; NONCE_LEN];
    rng.fill(&mut nonce)
        .map_err(|_| AppError::internal("rng failure"))?;
    let key = derive_key(key_material, &salt);
    let key = LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, &key).map_err(|_| AppError::internal("invalid key"))?,
    );
    let mut in_out = plain.to_vec();
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::from(CHUNK_MAGIC),
        &mut in_out,
    )
    .map_err(|_| AppError::internal("chunk encryption failed"))?;
    let mut out = Vec::with_capacity(4 + SALT_LEN + NONCE_LEN + in_out.len());
    out.extend_from_slice(CHUNK_MAGIC);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&in_out);
    Ok(out)
}

/// Расшифровывает чанк файла, зашифрованный `seal_bytes`.
pub fn open_bytes(sealed: &[u8], key_material: &str) -> AppResult<Vec<u8>> {
    if sealed.len() < 4 + SALT_LEN + NONCE_LEN + 16 || &sealed[..4] != CHUNK_MAGIC {
        return Err(AppError::internal("chunk has no encryption header"));
    }
    let salt = &sealed[4..4 + SALT_LEN];
    let mut nonce = [0u8; NONCE_LEN];
    nonce.copy_from_slice(&sealed[4 + SALT_LEN..4 + SALT_LEN + NONCE_LEN]);
    let key = derive_key(key_material, salt);
    let key = LessSafeKey::new(
        UnboundKey::new(&AES_256_GCM, &key).map_err(|_| AppError::internal("invalid key"))?,
    );
    let mut in_out = sealed[4 + SALT_LEN + NONCE_LEN..].to_vec();
    let plain = key
        .open_in_place(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(CHUNK_MAGIC),
            &mut in_out,
        )
        .map_err(|_| AppError::forbidden("cannot decrypt file chunk: wrong network key"))?;
    Ok(plain.to_vec())
}

/// Шифрует payload события перед записью, если у сети есть ключ.
pub fn protect_payload(node: &Node, payload: &Value) -> AppResult<Value> {
    match network_key(node)? {
        Some(key) => Ok(json!({ "sealed": seal_payload(payload, &key)? })),
        None => Ok(payload.clone()),
    }
}

/// Расшифровывает payload события (локально, перед применением проекции).
pub fn unprotect_payload(node: &Node, payload: &Value) -> AppResult<Value> {
    match payload.get("sealed").and_then(Value::as_str) {
        Some(sealed) => match network_key(node)? {
            Some(key) => {
                let conn = node
                    .db
                    .lock()
                    .map_err(|_| AppError::internal("db lock poisoned"))?;
                open_payload_any(&conn, sealed, &key)?
            }
            .ok_or_else(|| AppError::internal("sealed payload without magic")),
            None => Err(AppError::forbidden(
                "event is sealed but this node has no network key",
            )),
        },
        None => Ok(payload.clone()),
    }
}
