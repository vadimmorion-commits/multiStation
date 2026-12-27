//! Главное устройство семьи: передача роли, запасное главное и код восстановления. Записи подписаны и расходятся
//! вместе со связкой ключей (только по TLS), поэтому доходят раньше событий, подписанных новым главным.
//!
//! - `designate`: главное устройство заранее называет запасное (пустое `to` снимает назначение);
//! - `recovery_key`: главное записывает открытый ключ, выведенный из кода восстановления (`to`);
//! - `transfer`: главное само передаёт роль;
//! - `takeover`: запасное берёт роль, предъявляя назначение; прежнее главное отключается;
//! - `recovery`: то же с любого устройства по коду восстановления (запись подписана ключом из кода);
//! - `vote` и `election`: взрослое устройство берёт роль голосами большинства взрослых (не меньше двух).
//!
//! Единственное взрослое устройство без кода роль не берёт: его не отличить от украденного, пока главное
//! просто выключено.

use crate::crypto;
use crate::db::{signing_key, Node};
use crate::error::{AppError, AppResult};
use ed25519_dalek::SigningKey;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};

const CHAIN: &str = "ownership_chain";
const BACKUP: &str = "ownership_backup";
const RECOVERY: &str = "ownership_recovery";
const VOTES: &str = "ownership_votes";
const MAX_CHAIN: usize = 100;
/// Сколько действует голос.
const VOTE_SECS: i64 = 14 * 24 * 3600;
const CLOCK_SKEW_SECS: i64 = 24 * 3600;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Record {
    pub kind: String,
    /// Порядковый номер смены главного, к которой относится запись (смен до неё + 1).
    pub gen: u64,
    pub from: String,
    pub to: String,
    pub at: i64,
    /// Последнее событие прежнего главного: всё, что он подписал позже, прав главного не имеет.
    #[serde(default)]
    pub old_seq: u64,
    pub sig: String,
    /// Назначение запасного или открытый ключ восстановления, на которые опирается захват роли.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warrant: Option<Box<Record>>,
    /// Кто голосовал (только `vote`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
    /// Голоса, на которые опирается `election`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub votes: Vec<Record>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Bundle {
    #[serde(default)]
    pub chain: Vec<Record>,
    #[serde(default)]
    pub backup: Option<Record>,
    #[serde(default)]
    pub recovery: Option<Record>,
    #[serde(default)]
    pub votes: Vec<Record>,
}

fn signing_input(network_id: &str, r: &Record) -> String {
    let mut input = format!(
        "dpp-owner-v1|{network_id}|{}|{}|{}|{}|{}|{}",
        r.kind, r.gen, r.from, r.to, r.at, r.old_seq
    );
    if !r.by.is_empty() {
        input.push('|');
        input.push_str(&r.by);
    }
    input
}

fn setting<T: serde::de::DeserializeOwned>(conn: &Connection, key: &str) -> Option<T> {
    conn.query_row("SELECT value FROM settings WHERE key=?1", [key], |r| {
        r.get::<_, String>(0)
    })
    .optional()
    .ok()
    .flatten()
    .and_then(|v| serde_json::from_str(&v).ok())
}

fn put<T: Serialize>(conn: &Connection, key: &str, value: &T) -> AppResult<()> {
    conn.execute(
        "INSERT INTO settings(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![key, serde_json::to_string(value)?],
    )?;
    Ok(())
}

pub fn bundle(conn: &Connection) -> Bundle {
    Bundle {
        chain: setting(conn, CHAIN).unwrap_or_default(),
        backup: setting(conn, BACKUP),
        recovery: setting(conn, RECOVERY),
        votes: setting(conn, VOTES).unwrap_or_default(),
    }
}

pub fn owner_of(conn: &Connection, network_id: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT owner_device_id FROM networks WHERE network_id=?1",
        [network_id],
        |r| r.get(0),
    )
    .optional()
}

/// Может ли это устройство подписывать состав семьи своим событием номер `seq`: нынешнее главное
/// или прежнее — для того, что оно подписало до смены.
pub fn was_owner(
    conn: &Connection,
    network_id: &str,
    device_id: &str,
    seq: u64,
) -> rusqlite::Result<bool> {
    if owner_of(conn, network_id)?.as_deref() == Some(device_id) {
        return Ok(true);
    }
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM owner_history WHERE device_id=?1 AND until_seq >= ?2)",
        params![device_id, seq as i64],
        |r| r.get(0),
    )
}

fn public_key(conn: &Connection, network_id: &str, device_id: &str) -> Option<(String, String)> {
    conn.query_row(
        "SELECT public_key, status FROM devices WHERE device_id=?1 AND network_id=?2",
        params![device_id, network_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .ok()
    .flatten()
}

/// Взрослые устройства семьи, кроме главного: только они голосуют и только из них выбирают.
pub fn voters(conn: &Connection, network_id: &str) -> rusqlite::Result<Vec<String>> {
    let owner = owner_of(conn, network_id)?.unwrap_or_default();
    let mut stmt = conn.prepare(
        "SELECT device_id FROM devices WHERE network_id=?1 AND status='active' AND device_id<>?2",
    )?;
    let rows = stmt.query_map(params![network_id, owner], |r| r.get::<_, String>(0))?;
    let mut out = Vec::new();
    for id in rows {
        let id = id?;
        if !crate::child_mode::was_child(conn, &id, i64::MAX as u64)? {
            out.push(id);
        }
    }
    Ok(out)
}

/// Сколько голосов нужно; `None` — голосовать некому (меньше двух взрослых), остаётся код восстановления.
pub fn votes_needed(voters: usize) -> Option<usize> {
    (voters >= 2).then_some(voters / 2 + 1)
}

/// Голос подписан взрослым устройством за взрослое устройство (пустое `to` — голос отозван).
fn vote_ok(
    conn: &Connection,
    network_id: &str,
    v: &Record,
    gen: u64,
    owner: &str,
    eligible: &[String],
    now: i64,
) -> bool {
    v.kind == "vote"
        && v.gen == gen
        && v.from == owner
        && eligible.contains(&v.by)
        && (v.to.is_empty() || eligible.contains(&v.to))
        && v.at <= now.saturating_add(CLOCK_SKEW_SECS)
        && v.at >= now.saturating_sub(VOTE_SECS)
        && signed_by(conn, network_id, v, &v.by)
}

/// Открытые ключи прежних главных и время, до которого их подписи на ключах семьи действуют.
pub fn past_owner_keys(conn: &Connection, network_id: &str) -> Vec<(String, i64)> {
    bundle(conn)
        .chain
        .iter()
        .filter_map(|r| public_key(conn, network_id, &r.from).map(|(k, _)| (k, r.at)))
        .collect()
}

fn signed_with(network_id: &str, r: &Record, key: &str) -> bool {
    crypto::verify(key, signing_input(network_id, r).as_bytes(), &r.sig)
}

fn signed_by(conn: &Connection, network_id: &str, r: &Record, signer: &str) -> bool {
    public_key(conn, network_id, signer).is_some_and(|(k, _)| signed_with(network_id, r, &k))
}

fn history(conn: &Connection, r: &Record) -> AppResult<()> {
    conn.execute(
        "INSERT INTO owner_history(device_id, until_seq) VALUES(?1, ?2)
         ON CONFLICT(device_id) DO UPDATE SET until_seq=MAX(until_seq, excluded.until_seq)",
        params![r.from, r.old_seq as i64],
    )?;
    Ok(())
}

/// Применить одну смену главного. `false` — запись не подходит (чужая подпись, устаревшая, не та очередь).
fn apply_change(conn: &Connection, network_id: &str, r: &Record) -> AppResult<bool> {
    let current = bundle(conn);
    let mut chain = current.chain.clone();
    let Some(owner) = owner_of(conn, network_id)? else {
        return Ok(false);
    };
    if r.gen != chain.len() as u64 + 1
        || r.from != owner
        || r.to == owner
        || chain.len() >= MAX_CHAIN
    {
        return Ok(false);
    }
    if public_key(conn, network_id, &r.to).is_none_or(|(_, status)| status != "active") {
        return Ok(false);
    }
    let valid = match (r.kind.as_str(), r.warrant.as_deref()) {
        ("transfer", _) => signed_by(conn, network_id, r, &r.from),
        ("takeover", Some(d)) => {
            // Главное могло позже назвать другое запасное или снять назначение.
            let replaced = current
                .backup
                .as_ref()
                .is_some_and(|b| b.gen == r.gen && b.at > d.at && b.to != r.to);
            d.kind == "designate"
                && d.gen == r.gen
                && d.from == r.from
                && d.to == r.to
                && !replaced
                && signed_by(conn, network_id, d, &d.from)
                && signed_by(conn, network_id, r, &r.to)
        }
        // Ключ кода берётся только из своей копии: присланному вместе с захватом доверия нет.
        ("recovery", _) => current
            .recovery
            .as_ref()
            .is_some_and(|key| signed_with(network_id, r, &key.to)),
        ("election", _) => {
            let eligible = voters(conn, network_id)?;
            let supporters: std::collections::BTreeSet<&str> = r
                .votes
                .iter()
                .take(MAX_CHAIN)
                .filter(|v| v.to == r.to)
                .filter(|v| vote_ok(conn, network_id, v, r.gen, &r.from, &eligible, r.at))
                // Отозванный или переданный другому голос старой копией не вернуть.
                .filter(|v| {
                    !current
                        .votes
                        .iter()
                        .any(|k| k.by == v.by && k.at > v.at && k.to != r.to)
                })
                .map(|v| v.by.as_str())
                .collect();
            eligible.contains(&r.to)
                && votes_needed(eligible.len()).is_some_and(|need| supporters.len() >= need)
                && signed_by(conn, network_id, r, &r.to)
        }
        _ => false,
    };
    if !valid {
        return Ok(false);
    }
    conn.execute(
        "UPDATE networks SET owner_device_id=?2 WHERE network_id=?1",
        params![network_id, r.to],
    )?;
    history(conn, r)?;
    if r.kind != "transfer" {
        conn.execute(
            "UPDATE devices SET status='revoked', revoked_at=?2 WHERE device_id=?1",
            params![r.from, crypto::now_rfc3339()],
        )?;
    }
    conn.execute(
        "DELETE FROM settings WHERE key IN (?1, ?2)",
        [BACKUP, VOTES],
    )?;
    chain.push(r.clone());
    put(conn, CHAIN, &chain)?;
    Ok(true)
}

/// Принять записи другого устройства семьи.
pub fn merge(node: &Node, incoming: &Bundle) -> AppResult<()> {
    let Some(network_id) = node.network_id() else {
        return Ok(());
    };
    let mut changed = false;
    {
        let mut conn = node.db.lock().expect("db lock");
        let tx = conn.transaction()?;
        for r in incoming.chain.iter().take(MAX_CHAIN) {
            changed |= apply_change(&tx, &network_id, r)?;
        }
        let current = bundle(&tx);
        let owner = owner_of(&tx, &network_id)?.unwrap_or_default();
        let next = current.chain.len() as u64 + 1;
        let records = [
            (&incoming.backup, &current.backup, "designate", BACKUP),
            (
                &incoming.recovery,
                &current.recovery,
                "recovery_key",
                RECOVERY,
            ),
        ];
        for (new, old, kind, key) in records {
            let Some(r) = new else { continue };
            if r.kind == kind
                && r.gen == next
                && r.from == owner
                && old.as_ref().is_none_or(|old| old.at < r.at)
                && signed_by(&tx, &network_id, r, &r.from)
            {
                put(&tx, key, r)?;
            }
        }
        changed_votes(
            &tx,
            &network_id,
            &incoming.votes,
            &node.identity().device_id,
        )?;
        tx.commit()?;
    }
    if changed {
        crate::applog::important(
            node,
            "warn",
            "devices",
            "Сменилось главное устройство семьи",
            "",
        );
    }
    Ok(())
}

/// Принять чужие голоса: от каждого устройства действует самый новый. О новом голосе узнают взрослые и главное.
fn changed_votes(
    conn: &Connection,
    network_id: &str,
    incoming: &[Record],
    me: &str,
) -> AppResult<()> {
    let mut current = bundle(conn);
    let owner = owner_of(conn, network_id)?.unwrap_or_default();
    let gen = current.chain.len() as u64 + 1;
    let eligible = voters(conn, network_id)?;
    let now = crypto::now_unix();
    let mut changed = false;
    for v in incoming.iter().take(MAX_CHAIN) {
        if !vote_ok(conn, network_id, v, gen, &owner, &eligible, now)
            || current.votes.iter().any(|k| k.by == v.by && k.at >= v.at)
        {
            continue;
        }
        current.votes.retain(|k| k.by != v.by);
        current.votes.push(v.clone());
        changed = true;
        if !v.to.is_empty()
            && v.by != me
            && !crate::child_mode::was_child(conn, me, i64::MAX as u64)?
        {
            let name = |id: &str| -> rusqlite::Result<String> {
                conn.query_row("SELECT name FROM devices WHERE device_id=?1", [id], |r| {
                    r.get(0)
                })
            };
            conn.execute(
                "INSERT OR IGNORE INTO notifications(notification_id, kind, title, body, entity_id, created_at, silent)
                 VALUES(?1, 'devices', 'Голосование за главное устройство', ?2, ?3, ?4, 0)",
                params![
                    format!("vote:{}:{}", v.by, v.at),
                    format!(
                        "«{}» предлагает сделать главным «{}». Если это не вы и не ваша семья — отключите первое устройство",
                        name(&v.by)?,
                        name(&v.to)?
                    ),
                    v.by,
                    crypto::now_rfc3339()
                ],
            )?;
        }
    }
    if changed {
        put(conn, VOTES, &current.votes)?;
    }
    Ok(())
}

/// Вступающее устройство получает историю от главного, чей ключ был в приглашении, и принимает её как есть.
pub fn adopt(conn: &Connection, incoming: &Bundle) -> AppResult<()> {
    forget(conn)?;
    // Голоса придут обычным обменом и пройдут проверку подписей.
    let chain: Vec<Record> = incoming.chain.iter().take(MAX_CHAIN).cloned().collect();
    for r in &chain {
        history(conn, r)?;
    }
    put(conn, CHAIN, &chain)?;
    if let Some(b) = &incoming.backup {
        put(conn, BACKUP, b)?;
    }
    if let Some(r) = &incoming.recovery {
        put(conn, RECOVERY, r)?;
    }
    Ok(())
}

pub fn forget(conn: &Connection) -> AppResult<()> {
    conn.execute(
        "DELETE FROM settings WHERE key IN (?1, ?2, ?3, ?4) OR key LIKE 'owner_cap:%'",
        [CHAIN, BACKUP, RECOVERY, VOTES],
    )?;
    conn.execute("DELETE FROM owner_history", [])?;
    Ok(())
}

/// Устройство прислало записи о главном — значит, понимает их.
pub fn note_capable(node: &Node, device_id: &str) {
    let conn = node.db.lock().expect("db lock");
    let _ = put(&conn, &format!("owner_cap:{device_id}"), &1);
}

/// Устройства семьи, которые о смене главного не узнают (прежняя версия или ещё не было обмена).
pub fn outdated(conn: &Connection, network_id: &str, me: &str) -> rusqlite::Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT name FROM devices d WHERE network_id=?1 AND status='active' AND device_id<>?2
           AND NOT EXISTS (SELECT 1 FROM settings WHERE key='owner_cap:' || d.device_id)",
    )?;
    let rows = stmt.query_map(params![network_id, me], |r| r.get(0))?;
    rows.collect()
}

struct Me {
    network_id: String,
    id: String,
    owner: String,
    current: Bundle,
}

fn me(node: &Node) -> AppResult<Me> {
    let network_id = node
        .network_id()
        .ok_or_else(|| AppError::bad_request("node is not joined to a network"))?;
    let id = node.identity().device_id;
    let conn = node.db.lock().expect("db lock");
    let owner = owner_of(&conn, &network_id)?.unwrap_or_default();
    Ok(Me {
        current: bundle(&conn),
        network_id,
        id,
        owner,
    })
}

impl Me {
    fn record(&self, kind: &str, to: &str, at: i64) -> Record {
        Record {
            kind: kind.into(),
            gen: self.current.chain.len() as u64 + 1,
            from: self.owner.clone(),
            to: to.into(),
            at,
            old_seq: 0,
            sig: String::new(),
            warrant: None,
            by: String::new(),
            votes: Vec::new(),
        }
    }

    fn require_main(&self) -> AppResult<()> {
        if self.owner == self.id {
            Ok(())
        } else {
            Err(AppError::forbidden("only the main device can do this"))
        }
    }
}

fn sign(network_id: &str, key: &SigningKey, mut r: Record) -> Record {
    r.sig = crypto::sign(key, signing_input(network_id, &r).as_bytes());
    r
}

fn require_updated(node: &Node, m: &Me) -> AppResult<()> {
    let conn = node.db.lock().expect("db lock");
    let old = outdated(&conn, &m.network_id, &m.id)?;
    if old.is_empty() {
        Ok(())
    } else {
        Err(AppError::bad_request(format!(
            "these devices must be updated and synced first: {}",
            old.join(", ")
        )))
    }
}

fn require_target(node: &Node, m: &Me, device_id: &str) -> AppResult<()> {
    let conn = node.db.lock().expect("db lock");
    match public_key(&conn, &m.network_id, device_id) {
        Some((_, status)) if status == "active" && device_id != m.id => Ok(()),
        _ => Err(AppError::not_found("device not found")),
    }
}

/// Главное устройство назначает запасное (`None` — снять назначение).
pub fn designate(node: &Node, to: Option<&str>) -> AppResult<()> {
    let m = me(node)?;
    m.require_main()?;
    if let Some(to) = to {
        require_target(node, &m, to)?;
        require_updated(node, &m)?;
    }
    let previous = m.current.backup.as_ref().map_or(0, |b| b.at);
    let at = crypto::now_unix().max(previous + 1);
    let record = sign(
        &m.network_id,
        &signing_key(&node.identity())?,
        m.record("designate", to.unwrap_or_default(), at),
    );
    let conn = node.db.lock().expect("db lock");
    put(&conn, BACKUP, &record)
}

pub(crate) fn recovery_key(network_id: &str, code: &str) -> SigningKey {
    let code: String = code
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    let seed: [u8; 32] = Sha256::digest(format!("dpp-recovery-v1|{network_id}|{code}")).into();
    SigningKey::from_bytes(&seed)
}

/// Новый код восстановления семьи (прежний перестаёт действовать). Показывается один раз и нигде не хранится.
pub fn new_recovery_code(node: &Node) -> AppResult<String> {
    let m = me(node)?;
    m.require_main()?;
    require_updated(node, &m)?;
    // 128 бит случайности: подобрать нельзя, поэтому открытый ключ можно раздать семье.
    let raw = crypto::hex(&crypto::random_bytes(16));
    let code = raw
        .as_bytes()
        .chunks(4)
        .map(|c| String::from_utf8_lossy(c).into_owned())
        .collect::<Vec<_>>()
        .join("-");
    let public = crypto::public_key_b64(&recovery_key(&m.network_id, &code));
    let previous = m.current.recovery.as_ref().map_or(0, |b| b.at);
    let at = crypto::now_unix().max(previous + 1);
    let record = sign(
        &m.network_id,
        &signing_key(&node.identity())?,
        m.record("recovery_key", &public, at),
    );
    let conn = node.db.lock().expect("db lock");
    put(&conn, RECOVERY, &record)?;
    Ok(code)
}

fn commit_change(node: &Node, network_id: &str, record: &Record) -> AppResult<()> {
    let mut conn = node.db.lock().expect("db lock");
    let tx = conn.transaction()?;
    if !apply_change(&tx, network_id, record)? {
        return Err(AppError::forbidden(
            "the change of the main device was not accepted",
        ));
    }
    tx.commit()?;
    Ok(())
}

fn old_seq(node: &Node, device_id: &str) -> u64 {
    let conn = node.db.lock().expect("db lock");
    conn.query_row(
        "SELECT max_seq FROM sync_state WHERE device_id=?1",
        [device_id],
        |r| r.get::<_, i64>(0),
    )
    .map_or(0, |v| v.max(0) as u64)
}

/// Главное устройство передаёт роль другому.
pub fn transfer(node: &Node, to: &str) -> AppResult<()> {
    let m = me(node)?;
    m.require_main()?;
    require_target(node, &m, to)?;
    require_updated(node, &m)?;
    let mut record = m.record("transfer", to, crypto::now_unix());
    record.old_seq = old_seq(node, &m.id);
    let record = sign(&m.network_id, &signing_key(&node.identity())?, record);
    commit_change(node, &m.network_id, &record)
}

/// Голос за новое главное устройство (`None` — отозвать свой голос).
pub fn vote(node: &Node, to: Option<&str>) -> AppResult<()> {
    let m = me(node)?;
    let network_id = m.network_id.clone();
    let previous = m
        .current
        .votes
        .iter()
        .find(|v| v.by == m.id)
        .map_or(0, |v| v.at);
    let mut record = m.record("vote", to.unwrap_or_default(), 0);
    record.at = crypto::now_unix().max(previous + 1);
    record.by = m.id.clone();
    let record = sign(&network_id, &signing_key(&node.identity())?, record);
    let conn = node.db.lock().expect("db lock");
    let eligible = voters(&conn, &network_id)?;
    if votes_needed(eligible.len()).is_none() {
        return Err(AppError::forbidden(
            "voting needs at least two adult devices besides the main one; use the recovery code",
        ));
    }
    if !vote_ok(
        &conn,
        &network_id,
        &record,
        record.gen,
        &m.owner,
        &eligible,
        crypto::now_unix(),
    ) {
        return Err(AppError::forbidden(
            "only adult devices vote, and only for another adult device",
        ));
    }
    let mut votes = m.current.votes.clone();
    votes.retain(|v| v.by != m.id);
    votes.push(record);
    put(&conn, VOTES, &votes)
}

/// Захват роли, когда главное потеряно или взломано: прежнее отключается, ключи меняются.
/// Без кода — заранее названное запасное или избранное большинством взрослых; с кодом восстановления — любое.
pub fn takeover(node: &Node, code: Option<&str>) -> AppResult<()> {
    let m = me(node)?;
    if m.owner == m.id {
        return Err(AppError::bad_request("this device is already the main one"));
    }
    let mut record = m.record("takeover", &m.id, crypto::now_unix());
    record.old_seq = old_seq(node, &m.owner);
    let record = match code {
        Some(code) => {
            record.kind = "recovery".into();
            let key = recovery_key(&m.network_id, code);
            let known = m
                .current
                .recovery
                .as_ref()
                .is_some_and(|r| r.to == crypto::public_key_b64(&key));
            if !known {
                return Err(AppError::forbidden("wrong recovery code"));
            }
            sign(&m.network_id, &key, record)
        }
        None => {
            if let Some(warrant) = m.current.backup.clone().filter(|b| b.to == m.id) {
                record.warrant = Some(Box::new(warrant));
            } else {
                record.kind = "election".into();
                record.votes = m
                    .current
                    .votes
                    .iter()
                    .filter(|v| v.to == m.id)
                    .cloned()
                    .collect();
                if record.votes.is_empty() {
                    return Err(AppError::forbidden(
                        "this device is neither the backup main device nor elected by the adults",
                    ));
                }
            }
            sign(&m.network_id, &signing_key(&node.identity())?, record)
        }
    };
    commit_change(node, &m.network_id, &record)?;
    crate::events::create_local_event(
        node,
        "device",
        "revoke",
        &m.owner,
        json!({ "device_id": m.owner, "revoked_at": crypto::now_rfc3339(), "reason": "main device replaced" }),
    )?;
    crate::family_keys::rotate(node)
}
