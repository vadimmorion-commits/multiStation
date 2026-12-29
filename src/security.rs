use crate::crypto;
use crate::db::Node;
use crate::error::{AppError, AppResult};
use ring::hmac;
use ring::pbkdf2;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::num::NonZeroU32;
use std::sync::atomic::Ordering;

const PASSWORD_KEY: &str = "security_password_hash";
const TOTP_PENDING_KEY: &str = "security_totp_pending";
const TOTP_SECRET_KEY: &str = "security_totp_secret";
const TOTP_ENABLED_KEY: &str = "security_totp_enabled";
const PBKDF2_ITERS: u32 = 210_000;
const MIN_PASSWORD_LEN: usize = 8;
const SESSION_TTL_SECS: i64 = 7 * 24 * 60 * 60;
const MAX_LOGIN_FAILURES: u32 = 5;
const LOGIN_LOCK_SECS: i64 = 60;
const RECOVERY_CODE_COUNT: usize = 10;
/// 16 знаков из 32 — 80 бит.
const RECOVERY_CODE_LEN: usize = 16;
/// Последний принятый шаг TOTP: тот же код второй раз не проходит.
const TOTP_LAST_STEP_KEY: &str = "security_totp_last_step";
/// Спрашивать ли пароль и код перед опасными действиями ("0" — не спрашивать; по умолчанию спрашивать).
const CONFIRM_KEY: &str = "security_confirm_dangerous";
/// Общий счётчик попыток второго фактора для опасных действий.
const SECOND_FACTOR_ATTEMPTS: &str = "second-factor";
/// Число цифр кода TOTP (RFC 6238, значение по умолчанию — 6); общее для генерации и проверки.
const TOTP_DIGITS: u32 = 6;
const B32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
const RECOVERY_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

fn get_setting(node: &Node, key: &str) -> AppResult<Option<String>> {
    let conn = node.db.lock().expect("db lock");
    Ok(conn
        .query_row(
            "SELECT value FROM settings WHERE key=?1",
            params![key],
            |r| r.get(0),
        )
        .optional()?)
}

fn set_setting(node: &Node, key: &str, value: Option<&str>) -> AppResult<()> {
    let conn = node.db.lock().expect("db lock");
    match value {
        Some(v) => {
            conn.execute(
                "INSERT INTO settings(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![key, v],
            )?;
        }
        None => {
            conn.execute("DELETE FROM settings WHERE key=?1", params![key])?;
        }
    }
    Ok(())
}

fn hash_password(password: &str, salt: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(PBKDF2_ITERS).expect("iterations > 0"),
        salt,
        password.as_bytes(),
        &mut out,
    );
    out
}

fn encode_password_hash(password: &str) -> String {
    let salt = crypto::random_bytes(16);
    let hash = hash_password(password, &salt);
    format!(
        "pbkdf2-sha256${PBKDF2_ITERS}${}${}",
        crypto::b64_encode(&salt),
        crypto::b64_encode(&hash)
    )
}

fn verify_password_hash(stored: &str, password: &str) -> bool {
    let parts: Vec<&str> = stored.split('$').collect();
    if parts.len() != 4 || parts[0] != "pbkdf2-sha256" {
        return false;
    }
    let (Ok(salt), Ok(expected)) = (crypto::b64_decode(parts[2]), crypto::b64_decode(parts[3]))
    else {
        return false;
    };
    let actual = hash_password(password, &salt);
    crypto::constant_time_eq(&actual, &expected)
}

pub fn password_enabled(node: &Node) -> AppResult<bool> {
    Ok(get_setting(node, PASSWORD_KEY)?.is_some())
}

pub fn totp_enabled(node: &Node) -> AppResult<bool> {
    Ok(get_setting(node, TOTP_ENABLED_KEY)?.as_deref() == Some("1"))
}

/// Совпадает ли строка с паролем программы (пароль удалённого управления должен быть другим).
pub(crate) fn is_app_password(node: &Node, password: &str) -> AppResult<bool> {
    Ok(get_setting(node, PASSWORD_KEY)?.is_some_and(|s| verify_password_hash(&s, password)))
}

fn require_password(node: &Node, password: Option<&str>) -> AppResult<()> {
    let Some(stored) = get_setting(node, PASSWORD_KEY)? else {
        return Ok(());
    };
    let Some(password) = password.filter(|p| !p.is_empty()) else {
        return Err(AppError::forbidden("password is required"));
    };
    if !verify_password_hash(&stored, password) {
        return Err(AppError::forbidden("wrong password"));
    }
    Ok(())
}

pub fn status(node: &Node) -> AppResult<Value> {
    let recovery: i64 = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row("SELECT COUNT(*) FROM recovery_codes", [], |r| r.get(0))?
    };
    Ok(json!({
        "password_enabled": password_enabled(node)?,
        "totp_enabled": totp_enabled(node)?,
        "recovery_codes_left": recovery,
        "confirm_dangerous": confirm_dangerous(node)?,
        "min_password_len": MIN_PASSWORD_LEN,
    }))
}

pub fn set_password(
    node: &Node,
    session_id: &str,
    proof: &Proof,
    new_password: &str,
) -> AppResult<()> {
    if new_password.chars().count() < MIN_PASSWORD_LEN {
        return Err(AppError::bad_request(format!(
            "password must be at least {MIN_PASSWORD_LEN} characters"
        )));
    }
    if password_enabled(node)? {
        confirm(node, proof)?;
    } else {
        // Первый пароль: подтверждения включены.
        set_setting(node, CONFIRM_KEY, None)?;
    }
    set_setting(
        node,
        PASSWORD_KEY,
        Some(&encode_password_hash(new_password)),
    )?;
    node.ui_unlocked.store(true, Ordering::Release);
    // Новый пароль запирает все прочие сессии; текущая остаётся открытой.
    let conn = node.db.lock().expect("db lock");
    conn.execute("UPDATE sessions SET unlocked=0", [])?;
    conn.execute(
        "UPDATE sessions SET unlocked=1 WHERE session_id=?1",
        params![session_id],
    )?;
    Ok(())
}

pub fn disable_password(node: &Node, proof: &Proof) -> AppResult<()> {
    if !password_enabled(node)? {
        return Err(AppError::bad_request("password is not set"));
    }
    confirm(node, proof)?;
    set_setting(node, CONFIRM_KEY, None)?;
    set_setting(node, PASSWORD_KEY, None)?;
    set_setting(node, TOTP_ENABLED_KEY, None)?;
    set_setting(node, TOTP_SECRET_KEY, None)?;
    set_setting(node, TOTP_PENDING_KEY, None)?;
    let conn = node.db.lock().expect("db lock");
    conn.execute("DELETE FROM recovery_codes", [])?;
    conn.execute("UPDATE sessions SET unlocked=1", [])?;
    Ok(())
}

fn totp_code(secret: &[u8], counter: u64) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, secret);
    let tag = hmac::sign(&key, &counter.to_be_bytes());
    let h = tag.as_ref();
    let offset = (h[h.len() - 1] & 0x0f) as usize;
    let bin = ((h[offset] & 0x7f) as u32) << 24
        | (h[offset + 1] as u32) << 16
        | (h[offset + 2] as u32) << 8
        | (h[offset + 3] as u32);
    let modulus = 10u32.pow(TOTP_DIGITS);
    format!("{:0width$}", bin % modulus, width = TOTP_DIGITS as usize)
}

fn base32_encode(data: &[u8]) -> String {
    let mut out = String::new();
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for &b in data {
        buffer = (buffer << 8) | b as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(B32_ALPHABET[((buffer >> bits) & 0x1f) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(B32_ALPHABET[((buffer << (5 - bits)) & 0x1f) as usize] as char);
    }
    out
}

pub fn base32_decode(input: &str) -> AppResult<Vec<u8>> {
    let mut out = Vec::new();
    let mut buffer: u32 = 0;
    let mut bits = 0;
    for ch in input
        .chars()
        .filter(|c| *c != '=' && *c != ' ' && *c != '-')
    {
        let val = B32_ALPHABET
            .iter()
            .position(|&c| c as char == ch.to_ascii_uppercase())
            .ok_or_else(|| AppError::bad_request("invalid base32"))? as u32;
        buffer = (buffer << 5) | val;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    Ok(out)
}

/// Шаг времени, которому соответствует код.
fn matching_step(secret: &[u8], code: &str) -> Option<i64> {
    let code = code.trim().replace(' ', "");
    if code.len() != TOTP_DIGITS as usize || !code.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let step = crypto::now_unix() / 30;
    [-1i64, 0, 1]
        .into_iter()
        .map(|delta| (step + delta).max(0))
        .find(|s| {
            crypto::constant_time_eq(totp_code(secret, *s as u64).as_bytes(), code.as_bytes())
        })
}

/// Принять код один раз: шаг не новее уже принятого отклоняется.
fn accept_totp(node: &Node, secret: &[u8], code: &str) -> AppResult<bool> {
    let Some(step) = matching_step(secret, code) else {
        return Ok(false);
    };
    let conn = node.db.lock().expect("db lock");
    let changed = conn.execute(
        "INSERT INTO settings(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value
         WHERE CAST(settings.value AS INTEGER) < CAST(excluded.value AS INTEGER)",
        params![TOTP_LAST_STEP_KEY, step.to_string()],
    )?;
    Ok(changed == 1)
}

/// Код из приложения или резервный код.
fn check_second_factor(
    node: &Node,
    totp_code: Option<&str>,
    recovery_code: Option<&str>,
) -> AppResult<()> {
    let secret_b32 = get_setting(node, TOTP_SECRET_KEY)?
        .ok_or_else(|| AppError::internal("two-factor secret is missing"))?;
    let secret = base32_decode(&secret_b32)?;
    if let Some(code) = totp_code.filter(|c| !c.trim().is_empty()) {
        if accept_totp(node, &secret, code)? {
            return Ok(());
        }
    }
    if let Some(code) = recovery_code.filter(|c| !c.trim().is_empty()) {
        if uses_recovery_code(node, code)? {
            return Ok(());
        }
    }
    Err(AppError::forbidden("invalid authentication code"))
}

pub fn confirm_dangerous(node: &Node) -> AppResult<bool> {
    Ok(get_setting(node, CONFIRM_KEY)?.as_deref() != Some("0"))
}

/// Перед опасным действием (отключение защиты, смена пароля, новые резервные коды, отключение устройства):
/// пароль и второй фактор, если защита включена и подтверждения не выключены.
pub fn confirm(node: &Node, proof: &Proof) -> AppResult<()> {
    if confirm_dangerous(node)? {
        require_both(node, proof)?;
    }
    Ok(())
}

/// Включить или выключить подтверждения; выключение само требует подтверждения.
pub fn set_confirm_dangerous(node: &Node, enabled: bool, proof: &Proof) -> AppResult<()> {
    if !enabled {
        require_both(node, proof)?;
    }
    set_setting(node, CONFIRM_KEY, (!enabled).then_some("0"))
}

/// Пароль и (при включённой 2FA) второй фактор.
fn require_both(node: &Node, proof: &Proof) -> AppResult<()> {
    // Пустой запрос — не попытка угадать: в счётчик не идёт.
    let empty = |v: Option<&str>| v.is_none_or(|v| v.trim().is_empty());
    if (password_enabled(node)? && empty(proof.password))
        || (totp_enabled(node)? && empty(proof.totp_code) && empty(proof.recovery_code))
    {
        return Err(AppError::forbidden("password and code are required"));
    }
    if !reserve_attempt(node, SECOND_FACTOR_ATTEMPTS, crypto::now_unix()) {
        return Err(AppError::new(
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            "too many attempts, try again later",
        ));
    }
    require_password(node, proof.password)?;
    if totp_enabled(node)? {
        check_second_factor(node, proof.totp_code, proof.recovery_code)?;
    }
    node.login_failures
        .lock()
        .expect("login lock")
        .remove(SECOND_FACTOR_ATTEMPTS);
    Ok(())
}

/// Чем человек подтверждает опасное действие.
#[derive(Debug, Clone, Copy, Default)]
pub struct Proof<'a> {
    pub password: Option<&'a str>,
    pub totp_code: Option<&'a str>,
    pub recovery_code: Option<&'a str>,
}

/// Код TOTP по base32-секрету (используется в тестах и проверке).
pub fn totp_now_b32(secret_b32: &str) -> AppResult<String> {
    let secret = base32_decode(secret_b32)?;
    Ok(totp_code(&secret, (crypto::now_unix() / 30) as u64))
}

pub fn totp_setup(node: &Node, password: Option<&str>) -> AppResult<Value> {
    if totp_enabled(node)? {
        return Err(AppError::conflict(
            "two-factor authentication is already enabled",
        ));
    }
    require_password(node, password)?;
    let secret = crypto::random_bytes(20);
    let secret_b32 = base32_encode(&secret);
    set_setting(node, TOTP_PENDING_KEY, Some(&secret_b32))?;
    let issuer = url_encode("DPP");
    let label = url_encode(&format!("DPP:{}", node.identity().name));
    let uri =
        format!("otpauth://totp/{label}?secret={secret_b32}&issuer={issuer}&digits=6&period=30");
    Ok(json!({ "secret": secret_b32, "otpauth_uri": uri }))
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn salted_code_hash(salt: &str, code: &str) -> String {
    format!(
        "s1${salt}${}",
        crypto::sha256_hex(format!("{salt}{code}").as_bytes())
    )
}

fn generate_recovery_codes(node: &Node) -> AppResult<Vec<String>> {
    let rng_bytes = crypto::random_bytes(RECOVERY_CODE_COUNT * RECOVERY_CODE_LEN);
    let mut codes = Vec::with_capacity(RECOVERY_CODE_COUNT);
    let mut hashes = Vec::with_capacity(RECOVERY_CODE_COUNT);
    for chunk in rng_bytes.chunks(RECOVERY_CODE_LEN) {
        let raw: String = chunk
            .iter()
            .map(|b| RECOVERY_ALPHABET[(*b as usize) % RECOVERY_ALPHABET.len()] as char)
            .collect();
        codes.push(format!(
            "{}-{}-{}-{}",
            &raw[..4],
            &raw[4..8],
            &raw[8..12],
            &raw[12..]
        ));
        let salt = crypto::sha256_hex(&crypto::random_bytes(16));
        hashes.push(salted_code_hash(&salt[..32], &raw));
    }
    let conn = node.db.lock().expect("db lock");
    conn.execute("DELETE FROM recovery_codes", [])?;
    let now = crypto::now_rfc3339();
    for h in &hashes {
        conn.execute(
            "INSERT INTO recovery_codes(code_hash, created_at) VALUES(?1, ?2)",
            params![h, now],
        )?;
    }
    Ok(codes)
}

pub fn totp_enable(node: &Node, code: &str) -> AppResult<Value> {
    if totp_enabled(node)? {
        return Err(AppError::conflict(
            "two-factor authentication is already enabled",
        ));
    }
    let pending = get_setting(node, TOTP_PENDING_KEY)?
        .ok_or_else(|| AppError::bad_request("start two-factor setup first"))?;
    let secret = base32_decode(&pending)?;
    if !accept_totp(node, &secret, code)? {
        return Err(AppError::forbidden("invalid authentication code"));
    }
    set_setting(node, TOTP_SECRET_KEY, Some(&pending))?;
    set_setting(node, TOTP_ENABLED_KEY, Some("1"))?;
    set_setting(node, TOTP_PENDING_KEY, None)?;
    let recovery_codes = generate_recovery_codes(node)?;
    Ok(json!({ "enabled": true, "recovery_codes": recovery_codes }))
}

pub fn totp_disable(node: &Node, proof: &Proof) -> AppResult<()> {
    if !totp_enabled(node)? {
        return Err(AppError::bad_request(
            "two-factor authentication is not enabled",
        ));
    }
    confirm(node, proof)?;
    set_setting(node, TOTP_ENABLED_KEY, None)?;
    set_setting(node, TOTP_SECRET_KEY, None)?;
    set_setting(node, TOTP_PENDING_KEY, None)?;
    let conn = node.db.lock().expect("db lock");
    conn.execute("DELETE FROM recovery_codes", [])?;
    Ok(())
}

pub fn regenerate_recovery_codes(node: &Node, proof: &Proof) -> AppResult<Value> {
    if !totp_enabled(node)? {
        return Err(AppError::bad_request(
            "two-factor authentication is not enabled",
        ));
    }
    confirm(node, proof)?;
    let codes = generate_recovery_codes(node)?;
    Ok(json!({ "recovery_codes": codes }))
}

fn uses_recovery_code(node: &Node, code: &str) -> AppResult<bool> {
    let normalized: String = code
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if normalized.len() < 8 {
        return Ok(false);
    }
    // Коды прежних версий — 8 знаков, SHA-256 без соли; действуют до перевыпуска.
    let legacy = crypto::sha256_hex(normalized.as_bytes());
    let conn = node.db.lock().expect("db lock");
    let stored: Vec<String> = {
        let mut stmt = conn.prepare("SELECT code_hash FROM recovery_codes")?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        rows.collect::<Result<_, _>>()?
    };
    let found = stored
        .into_iter()
        .find(|hash| match hash.split('$').nth(1) {
            Some(salt) => *hash == salted_code_hash(salt, &normalized),
            None => *hash == legacy,
        });
    let Some(hash) = found else {
        return Ok(false);
    };
    let removed = conn.execute(
        "DELETE FROM recovery_codes WHERE code_hash=?1",
        params![hash],
    )?;
    Ok(removed == 1)
}

#[derive(Debug, Clone, Copy)]
pub struct LockState {
    pub password: bool,
    pub totp: bool,
}

pub fn lock_state(node: &Node) -> AppResult<LockState> {
    Ok(LockState {
        password: password_enabled(node)?,
        totp: totp_enabled(node)?,
    })
}

pub fn session_unlocked(node: &Node, session_id: &str) -> AppResult<Option<bool>> {
    let conn = node.db.lock().expect("db lock");
    let row: Option<(i64, i64)> = conn
        .query_row(
            "SELECT unlocked, expires_at FROM sessions WHERE session_id=?1",
            params![session_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    drop(conn);
    // После перезапуска программы прежние открытые сессии снова заперты.
    let gate_open = node.ui_unlocked.load(Ordering::Acquire) || !locked(node)?;
    Ok(row.map(|(unlocked, expires_at)| {
        unlocked == 1 && gate_open && expires_at > crypto::now_unix()
    }))
}

fn locked(node: &Node) -> AppResult<bool> {
    let state = lock_state(node)?;
    Ok(state.password || state.totp)
}

/// «Заблокировать сейчас»: вход спросят снова, не дожидаясь перезапуска.
pub fn lock(node: &Node) -> AppResult<()> {
    if !locked(node)? {
        return Err(AppError::bad_request("set a password first"));
    }
    node.ui_unlocked.store(false, Ordering::Release);
    let conn = node.db.lock().expect("db lock");
    conn.execute("UPDATE sessions SET unlocked=0", [])?;
    Ok(())
}

pub fn create_session(node: &Node) -> AppResult<String> {
    // Однажды разблокированная программа не спрашивает снова до перезапуска.
    let open = !locked(node)? || node.ui_unlocked.load(Ordering::Acquire);
    let session_id = crypto::random_token();
    let now = crypto::now_unix();
    let conn = node.db.lock().expect("db lock");
    conn.execute("DELETE FROM sessions WHERE expires_at < ?1", params![now])?;
    conn.execute(
        "INSERT INTO sessions(session_id, created_at, unlocked, expires_at) VALUES(?1, ?2, ?3, ?4)",
        params![
            session_id,
            crypto::now_rfc3339(),
            open as i64,
            now + SESSION_TTL_SECS
        ],
    )?;
    Ok(session_id)
}

/// Журнал попыток входа (успех/отказ) — для аудита безопасности.
fn log_attempt(node: &Node, session_id: &str, success: bool, reason: &str) {
    if let Ok(conn) = node.db.lock() {
        let _ = conn.execute(
            "INSERT INTO login_attempts(attempt_id, session_id, success, reason, created_at) VALUES(?1, ?2, ?3, ?4, ?5)",
            params![
                crypto::random_token(),
                session_tag(session_id),
                success as i64,
                reason,
                crypto::now_rfc3339()
            ],
        );
        let _ = conn.execute(
            "DELETE FROM login_attempts WHERE created_at < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-30 days')",
            [],
        );
    }
}

pub fn login_attempts_log(node: &Node) -> AppResult<Vec<Value>> {
    let conn = node
        .db
        .lock()
        .map_err(|_| AppError::internal("db lock poisoned"))?;
    let mut stmt = conn.prepare(
        "SELECT attempt_id, session_id, success, reason, created_at
         FROM login_attempts ORDER BY created_at DESC LIMIT 200",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(json!({
                "attempt_id": r.get::<_, String>(0)?,
                // Записи прежних версий хранят полный идентификатор.
                "session_id": r
                    .get::<_, Option<String>>(1)?
                    .map(|s| if s.len() > 12 { session_tag(&s) } else { s }),
                "success": r.get::<_, i64>(2)? != 0,
                "reason": r.get::<_, String>(3)?,
                "created_at": r.get::<_, String>(4)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Занимает одну из [`MAX_LOGIN_FAILURES`] попыток сессии; `false` — сессия временно заблокирована.
/// Успешный вход счётчик сбрасывает.
fn reserve_attempt(node: &Node, session_id: &str, now: i64) -> bool {
    let mut failures = node.login_failures.lock().expect("login lock");
    let entry = failures.entry(session_id.to_string()).or_insert((0, 0));
    if entry.0 >= MAX_LOGIN_FAILURES {
        if now < entry.1 {
            return false;
        }
        *entry = (0, 0);
    }
    entry.0 += 1;
    if entry.0 >= MAX_LOGIN_FAILURES {
        entry.1 = now + LOGIN_LOCK_SECS;
    }
    true
}

/// Метка сессии в журнале: сам идентификатор — секрет cookie, в журнал и в ответ он не попадает.
fn session_tag(session_id: &str) -> String {
    let mut tag = crypto::sha256_hex(session_id.as_bytes());
    tag.truncate(12);
    tag
}

pub fn unlock(
    node: &Node,
    session_id: &str,
    password: Option<&str>,
    totp_code: Option<&str>,
    recovery_code: Option<&str>,
) -> AppResult<Value> {
    let now = crypto::now_unix();
    // Попытка учитывается до проверки пароля: параллельные запросы не обходят предел.
    if !reserve_attempt(node, session_id, now) {
        log_attempt(node, session_id, false, "locked");
        return Err(AppError::new(
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            "too many attempts, try again later",
        ));
    }
    let state = lock_state(node)?;
    let attempt = || -> AppResult<()> {
        if state.password {
            require_password(node, password)?;
        }
        if state.totp {
            check_second_factor(node, totp_code, recovery_code)?;
        }
        Ok(())
    };
    if let Err(e) = attempt() {
        log_attempt(node, session_id, false, &e.message);
        return Err(e);
    }
    node.ui_unlocked.store(true, Ordering::Release);
    log_attempt(node, session_id, true, "ok");
    node.login_failures
        .lock()
        .expect("login lock")
        .remove(session_id);
    {
        let conn = node.db.lock().expect("db lock");
        conn.execute(
            "UPDATE sessions SET unlocked=1 WHERE session_id=?1",
            params![session_id],
        )?;
    }
    Ok(json!({ "unlocked": true }))
}
