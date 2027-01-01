use crate::crypto;
use crate::error::{AppError, AppResult};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

pub const SCHEMA: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;
PRAGMA synchronous = NORMAL;

CREATE TABLE IF NOT EXISTS settings (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS networks (
    network_id      TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    invite_secret   TEXT NOT NULL,
    owner_device_id TEXT NOT NULL,
    created_at      TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS devices (
    device_id  TEXT PRIMARY KEY,
    network_id TEXT NOT NULL,
    name       TEXT NOT NULL,
    public_key TEXT NOT NULL,
    status     TEXT NOT NULL DEFAULT 'active',
    address    TEXT,
    joined_at  TEXT NOT NULL,
    revoked_at TEXT,
    transport  TEXT NOT NULL DEFAULT 'remote',
    lan_ip     TEXT
);
CREATE INDEX IF NOT EXISTS idx_devices_network ON devices(network_id, status);

CREATE TABLE IF NOT EXISTS events (
    event_id    TEXT PRIMARY KEY,
    network_id  TEXT NOT NULL,
    device_id   TEXT NOT NULL,
    seq         INTEGER NOT NULL,
    entity_type TEXT NOT NULL,
    op          TEXT NOT NULL,
    entity_id   TEXT NOT NULL,
    payload     TEXT NOT NULL,
    created_at  TEXT NOT NULL,
    deps        TEXT NOT NULL,
    signature   TEXT NOT NULL,
    UNIQUE(device_id, seq)
);
CREATE INDEX IF NOT EXISTS idx_events_seq ON events(network_id, device_id, seq);

CREATE TABLE IF NOT EXISTS sync_state (
    device_id TEXT PRIMARY KEY,
    max_seq   INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS peer_sync (
    peer_device_id  TEXT PRIMARY KEY,
    last_attempt_at TEXT,
    last_success_at TEXT,
    last_error      TEXT
);

CREATE TABLE IF NOT EXISTS peer_have (
    peer_device_id TEXT NOT NULL,
    device_id      TEXT NOT NULL,
    max_seq        INTEGER NOT NULL,
    PRIMARY KEY(peer_device_id, device_id)
);

CREATE TABLE IF NOT EXISTS tombstones (
    entity_type TEXT NOT NULL,
    entity_id   TEXT NOT NULL,
    device_id   TEXT NOT NULL,
    seq         INTEGER NOT NULL,
    deleted_at  TEXT NOT NULL,
    PRIMARY KEY(entity_type, entity_id)
);

CREATE TABLE IF NOT EXISTS notes (
    note_id        TEXT PRIMARY KEY,
    title          TEXT NOT NULL,
    body           TEXT NOT NULL DEFAULT '',
    updated_at     TEXT NOT NULL,
    updated_by     TEXT NOT NULL,
    last_device_id TEXT NOT NULL,
    last_seq       INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS note_conflicts (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    note_id          TEXT NOT NULL,
    event_id         TEXT NOT NULL UNIQUE,
    incoming_device_id TEXT NOT NULL,
    incoming_title   TEXT NOT NULL,
    incoming_body    TEXT NOT NULL,
    incoming_updated_at TEXT NOT NULL,
    kept_device_id   TEXT NOT NULL,
    kept_title       TEXT NOT NULL,
    kept_body        TEXT NOT NULL,
    kept_updated_at  TEXT NOT NULL,
    detected_at      TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS tasks (
    task_id        TEXT PRIMARY KEY,
    title          TEXT NOT NULL,
    done           INTEGER NOT NULL DEFAULT 0,
    due_date       TEXT,
    priority       TEXT NOT NULL DEFAULT 'normal',
    notes          TEXT NOT NULL DEFAULT '',
    updated_at     TEXT NOT NULL,
    updated_by     TEXT NOT NULL,
    last_device_id TEXT NOT NULL,
    last_seq       INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS library_items (
    item_id        TEXT PRIMARY KEY,
    title          TEXT NOT NULL,
    kind           TEXT NOT NULL,
    status         TEXT NOT NULL DEFAULT 'wishlist',
    priority       TEXT NOT NULL DEFAULT 'normal',
    rating         INTEGER,
    notes          TEXT NOT NULL DEFAULT '',
    cover_url      TEXT,
    updated_at     TEXT NOT NULL,
    updated_by     TEXT NOT NULL,
    last_device_id TEXT NOT NULL,
    last_seq       INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS conversations (
    conversation_id TEXT PRIMARY KEY,
    title           TEXT NOT NULL,
    kind            TEXT NOT NULL DEFAULT 'group',
    members         TEXT NOT NULL DEFAULT '[]',
    created_at      TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS messages (
    message_id       TEXT PRIMARY KEY,
    conversation_id  TEXT NOT NULL,
    sender_device_id TEXT NOT NULL,
    sender_name      TEXT NOT NULL,
    body             TEXT NOT NULL,
    created_at       TEXT NOT NULL,
    reply_to         TEXT,
    forwarded_from   TEXT,
    attachment_hash  TEXT,
    attachment_kind  TEXT
);
CREATE INDEX IF NOT EXISTS idx_messages_conversation ON messages(conversation_id, created_at);

CREATE TABLE IF NOT EXISTS notifications (
    notification_id TEXT PRIMARY KEY,
    kind            TEXT NOT NULL,
    title           TEXT NOT NULL,
    body            TEXT NOT NULL DEFAULT '',
    entity_id       TEXT,
    created_at      TEXT NOT NULL,
    read_at         TEXT
);

CREATE TABLE IF NOT EXISTS app_log (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    ts        INTEGER NOT NULL,
    level     TEXT NOT NULL DEFAULT 'info',
    category  TEXT NOT NULL,
    message   TEXT NOT NULL,
    details   TEXT NOT NULL DEFAULT '',
    important INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_app_log_ts ON app_log(ts);

DROP TABLE IF EXISTS contacts;
DROP TABLE IF EXISTS contact_shares;
DROP TABLE IF EXISTS contact_messages;

CREATE TABLE IF NOT EXISTS family_contact_keys (
    public_key  TEXT PRIMARY KEY,
    private_key TEXT NOT NULL,
    secret      TEXT NOT NULL,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    retired     INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS family_contacts (
    contact_id       TEXT PRIMARY KEY,
    name             TEXT NOT NULL,
    their_key        TEXT NOT NULL,
    addresses        TEXT NOT NULL DEFAULT '[]',
    direction        TEXT NOT NULL,
    status           TEXT NOT NULL,
    intro            TEXT NOT NULL DEFAULT '',
    trial_until      INTEGER,
    requested_at     INTEGER NOT NULL,
    accepted_at      INTEGER,
    updated_at       INTEGER NOT NULL,
    rotation_pending INTEGER NOT NULL DEFAULT 0,
    rotation_from    TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_family_contacts_key ON family_contacts(their_key);

CREATE TABLE IF NOT EXISTS family_contact_messages (
    message_id TEXT PRIMARY KEY,
    contact_id TEXT NOT NULL,
    direction  TEXT NOT NULL,
    body       TEXT NOT NULL,
    ts         INTEGER NOT NULL,
    delivered  INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX IF NOT EXISTS idx_family_contact_messages ON family_contact_messages(contact_id, ts);

CREATE TABLE IF NOT EXISTS family_contact_shares (
    contact_id TEXT NOT NULL,
    file_id    TEXT NOT NULL,
    enabled    INTEGER NOT NULL DEFAULT 1,
    updated_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (contact_id, file_id)
);

-- Маршрут до контакта (`contact_route`), один на всю семью. Нет записи — `auto`.
CREATE TABLE IF NOT EXISTS contact_route (
    contact_id TEXT PRIMARY KEY,
    mode       TEXT NOT NULL,
    address    TEXT NOT NULL DEFAULT '',
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS knock_attempts (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    source     TEXT NOT NULL,
    action     TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_knock_attempts_source ON knock_attempts(source, created_at);
CREATE INDEX IF NOT EXISTS idx_knock_attempts_created ON knock_attempts(created_at);

CREATE TABLE IF NOT EXISTS peer_blacklist (
    source     TEXT PRIMARY KEY,
    reason     TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS dashboard_layouts (
    scope      TEXT PRIMARY KEY,
    layout     TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS message_status (
    message_id  TEXT NOT NULL,
    device_id   TEXT NOT NULL,
    delivered_at TEXT,
    read_at     TEXT,
    PRIMARY KEY (message_id, device_id)
);

CREATE TABLE IF NOT EXISTS message_reactions (
    message_id TEXT NOT NULL,
    device_id  TEXT NOT NULL,
    emoji      TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY(message_id, device_id)
);

CREATE TABLE IF NOT EXISTS file_objects (
    hash       TEXT PRIMARY KEY,
    size       INTEGER NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS files (
    file_id         TEXT PRIMARY KEY,
    hash            TEXT NOT NULL,
    name            TEXT NOT NULL,
    mime            TEXT NOT NULL DEFAULT 'application/octet-stream',
    size            INTEGER NOT NULL,
    owner_device_id TEXT NOT NULL,
    share_mode      TEXT NOT NULL DEFAULT 'private',
    chunks          INTEGER NOT NULL DEFAULT 0,
    created_at      TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS file_locations (
    hash      TEXT NOT NULL,
    device_id TEXT NOT NULL,
    verified  INTEGER NOT NULL DEFAULT 1,
    added_at  TEXT NOT NULL,
    PRIMARY KEY(hash, device_id)
);

CREATE TABLE IF NOT EXISTS file_chunks (
    hash TEXT NOT NULL,
    idx  INTEGER NOT NULL,
    size INTEGER NOT NULL,
    PRIMARY KEY(hash, idx)
);

CREATE TABLE IF NOT EXISTS transfers (
    hash           TEXT NOT NULL,
    peer_device_id TEXT NOT NULL,
    next_chunk     INTEGER NOT NULL,
    total_chunks   INTEGER NOT NULL,
    updated_at     TEXT NOT NULL,
    PRIMARY KEY(hash, peer_device_id)
);

CREATE TABLE IF NOT EXISTS backups (
    backup_id   TEXT PRIMARY KEY,
    file_name   TEXT NOT NULL,
    created_at  TEXT NOT NULL,
    size        INTEGER NOT NULL,
    sha256      TEXT NOT NULL,
    verified_at TEXT,
    note        TEXT NOT NULL DEFAULT '',
    encrypted   INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS used_nonces (
    nonce      TEXT PRIMARY KEY,
    expires_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS login_attempts (
    attempt_id  TEXT PRIMARY KEY,
    session_id  TEXT,
    success     INTEGER NOT NULL,
    reason      TEXT NOT NULL,
    created_at  TEXT NOT NULL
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

CREATE TABLE IF NOT EXISTS group_members (
    group_id  TEXT NOT NULL,
    device_id TEXT NOT NULL,
    role      TEXT NOT NULL DEFAULT 'member',
    status    TEXT NOT NULL DEFAULT 'active',
    joined_at TEXT NOT NULL,
    PRIMARY KEY(group_id, device_id)
);

CREATE TABLE IF NOT EXISTS device_aliases (
    owner_device_id TEXT NOT NULL,
    device_id       TEXT NOT NULL,
    alias           TEXT NOT NULL,
    PRIMARY KEY(owner_device_id, device_id)
);

-- Фото, которые владелец отправил в «Документы»: путь фото -> копия в хранилище файлов (метка «document»).
CREATE TABLE IF NOT EXISTS photo_documents (
    path       TEXT PRIMARY KEY,
    file_id    TEXT NOT NULL,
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
);
CREATE TABLE IF NOT EXISTS media_positions (
    media_id   TEXT PRIMARY KEY,
    position   REAL NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);
-- Фото, найденные поиском по дискам (на Android фото берутся из MediaStore).
CREATE TABLE IF NOT EXISTS local_photos (
    path  TEXT PRIMARY KEY,
    size  INTEGER NOT NULL DEFAULT 0,
    mtime INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS playlists (
    playlist_id TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    created_at  TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS playlist_items (
    playlist_id TEXT NOT NULL,
    media_id    TEXT NOT NULL,
    position    INTEGER NOT NULL,
    PRIMARY KEY(playlist_id, media_id)
);
CREATE TABLE IF NOT EXISTS calendar_events (
    event_id       TEXT PRIMARY KEY,
    title          TEXT NOT NULL,
    starts_at      TEXT NOT NULL,
    remind_minutes INTEGER NOT NULL DEFAULT 15,
    notes          TEXT NOT NULL DEFAULT '',
    done           INTEGER NOT NULL DEFAULT 0,
    created_at     TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS projects (
    project_id  TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    created_at  TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS project_docs (
    doc_id     TEXT PRIMARY KEY,
    project_id TEXT NOT NULL,
    title      TEXT NOT NULL,
    body       TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS call_signals (
    signal_id   TEXT PRIMARY KEY,
    call_id     TEXT NOT NULL,
    from_device TEXT NOT NULL,
    to_device   TEXT NOT NULL,
    kind        TEXT NOT NULL,
    data        TEXT NOT NULL,
    created_at  TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_call_signals_call ON call_signals(call_id, created_at);

CREATE TABLE IF NOT EXISTS grants (
    grant_id       TEXT PRIMARY KEY,
    network_id     TEXT NOT NULL,
    granted_by     TEXT NOT NULL,
    grantee_device TEXT,
    grantee_group  TEXT,
    scope          TEXT NOT NULL,
    perms          TEXT NOT NULL,
    expires_at     TEXT,
    status         TEXT NOT NULL DEFAULT 'active',
    created_at     TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_grants_grantee ON grants(grantee_device, scope, status);

CREATE TABLE IF NOT EXISTS admin_audit (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    actor      TEXT NOT NULL,
    action     TEXT NOT NULL,
    details    TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS feedback (
    id         TEXT PRIMARY KEY,
    category   TEXT NOT NULL DEFAULT 'other',
    body       TEXT NOT NULL,
    contact    TEXT NOT NULL DEFAULT '',
    status     TEXT NOT NULL DEFAULT 'new',
    reply      TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS analytics_events (
    event_day  TEXT NOT NULL,
    module     TEXT NOT NULL,
    kind       TEXT NOT NULL DEFAULT 'open',
    count      INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(event_day, module, kind)
);

CREATE TABLE IF NOT EXISTS device_regions (
    device_id  TEXT PRIMARY KEY,
    country    TEXT NOT NULL DEFAULT '',
    region     TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS ad_stats (
    event_day   TEXT NOT NULL,
    campaign_id TEXT NOT NULL,
    kind        TEXT NOT NULL,
    count       INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(event_day, campaign_id, kind)
);

CREATE TABLE IF NOT EXISTS accounts (
    account_id TEXT PRIMARY KEY,
    label      TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS groups (
    group_id   TEXT PRIMARY KEY,
    name       TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS entitlements (
    subject    TEXT NOT NULL,
    kind       TEXT NOT NULL,
    source     TEXT NOT NULL DEFAULT 'local',
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    PRIMARY KEY(subject, kind)
);

CREATE TABLE IF NOT EXISTS installed_plugins (
    plugin_id    TEXT PRIMARY KEY,
    title        TEXT NOT NULL DEFAULT '',
    kind         TEXT NOT NULL DEFAULT '',
    version      TEXT NOT NULL DEFAULT '',
    sha256       TEXT NOT NULL DEFAULT '',
    path         TEXT NOT NULL DEFAULT '',
    enabled      INTEGER NOT NULL DEFAULT 1,
    installed_at TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE TABLE IF NOT EXISTS role_policy (
    id         INTEGER PRIMARY KEY CHECK (id = 1),
    policy     TEXT NOT NULL,
    signature  TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS role_blocks (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    actor      TEXT NOT NULL,
    action     TEXT NOT NULL,
    target     TEXT NOT NULL DEFAULT '',
    reason     TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL
);

-- Роли устройств семьи из журнала (событие `device_role/set`, подписано самим устройством): роль на момент
-- события устройства с номером seq — последняя запись этого устройства с меньшим seq.
CREATE TABLE IF NOT EXISTS device_role_confirmed (
    device_id TEXT PRIMARY KEY,
    upto      INTEGER NOT NULL,
    by_device TEXT,
    by_seq    INTEGER
);
CREATE TABLE IF NOT EXISTS device_role_history (
    device_id  TEXT NOT NULL,
    seq        INTEGER NOT NULL,
    role       TEXT NOT NULL,
    created_at TEXT NOT NULL,
    PRIMARY KEY (device_id, seq)
);

-- Вычищенные события, пришедшие от других устройств, чья причина (удаление, правка, очистка) ещё не
-- подтвердилась своим событием: заглушка не подписана, поэтому узел просит у семьи исходное событие.
CREATE TABLE IF NOT EXISTS redaction_claims (
    event_id    TEXT PRIMARY KEY,
    entity_type TEXT NOT NULL,
    op          TEXT NOT NULL,
    entity_id   TEXT NOT NULL,
    device_id   TEXT NOT NULL,
    seq         INTEGER NOT NULL,
    scope_id    TEXT NOT NULL DEFAULT '',
    kind        TEXT NOT NULL DEFAULT '',
    created_at  TEXT NOT NULL DEFAULT '',
    received_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS location_shares (
    device_id          TEXT PRIMARY KEY,
    enabled            INTEGER NOT NULL DEFAULT 0,
    consent_by         TEXT NOT NULL DEFAULT '',
    updated_at         INTEGER NOT NULL DEFAULT 0,
    find_requested_at  INTEGER
);

CREATE TABLE IF NOT EXISTS location_points (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    device_id    TEXT NOT NULL,
    lat          REAL NOT NULL,
    lon          REAL NOT NULL,
    accuracy_m   REAL,
    recorded_at  INTEGER NOT NULL,
    expires_at   INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_location_points_device ON location_points(device_id, recorded_at);

CREATE TABLE IF NOT EXISTS location_places (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    device_id   TEXT NOT NULL,
    cell        TEXT NOT NULL,
    lat         REAL NOT NULL,
    lon         REAL NOT NULL,
    visits      INTEGER NOT NULL DEFAULT 0,
    first_seen  INTEGER NOT NULL,
    last_seen   INTEGER NOT NULL,
    UNIQUE(device_id, cell)
);

CREATE TABLE IF NOT EXISTS syshelp_journal (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    tweak_id      TEXT NOT NULL,
    session_id    TEXT NOT NULL,
    action        TEXT NOT NULL,
    risk          TEXT NOT NULL,
    before_value  TEXT,
    after_value   TEXT,
    applied_at    INTEGER NOT NULL,
    rolled_back   INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS syshelp_tweaks_state (
    tweak_id    TEXT PRIMARY KEY,
    enabled     INTEGER NOT NULL DEFAULT 0,
    journal_id  INTEGER,
    updated_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS syshelp_snapshots (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    root        TEXT NOT NULL,
    created_at  INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS syshelp_snapshot_items (
    snapshot_id  INTEGER NOT NULL,
    path         TEXT NOT NULL,
    size         INTEGER NOT NULL,
    mtime        INTEGER NOT NULL,
    PRIMARY KEY(snapshot_id, path)
);

CREATE TABLE IF NOT EXISTS analytics_monthly (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    month          TEXT NOT NULL,
    install_hash   TEXT NOT NULL,
    family_hash    TEXT NOT NULL,
    devices        INTEGER NOT NULL,
    members        INTEGER NOT NULL,
    version        TEXT NOT NULL,
    os             TEXT NOT NULL,
    country        TEXT NOT NULL DEFAULT '',
    region         TEXT NOT NULL DEFAULT '',
    region_source  TEXT NOT NULL DEFAULT '',
    received_at    INTEGER NOT NULL,
    UNIQUE(month, install_hash)
);

-- Свои источники видео этого устройства (`video_sources.rs`): не событие журнала, не синхронизируется.
CREATE TABLE IF NOT EXISTS video_sources (
    id      INTEGER PRIMARY KEY AUTOINCREMENT,
    name    TEXT NOT NULL,
    url     TEXT NOT NULL,
    url_key TEXT NOT NULL UNIQUE
);

CREATE VIRTUAL TABLE IF NOT EXISTS search_fts USING fts5(
    entity_type UNINDEXED,
    entity_id UNINDEXED,
    title,
    body,
    tokenize='unicode61'
);
"#;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Identity {
    pub device_id: String,
    pub name: String,
    pub public_key: String,
    #[serde(rename = "private_key")]
    pub private_key_b64: String,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct NodeConfig {
    pub data_dir: PathBuf,
    pub node_name: String,
    pub local_port: u16,
    pub peer_port: u16,
    pub advertise_url: Option<String>,
}

/// Плейлисты IPTV этого устройства (`iptv.rs`): не события журнала, не синхронизируются (передача — `iptv_share.rs`).
pub(crate) const IPTV_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS iptv_playlists (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    name       TEXT NOT NULL,
    url        TEXT,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS iptv_channels (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    playlist_id   INTEGER NOT NULL,
    name          TEXT NOT NULL,
    name_key      TEXT NOT NULL,
    grp           TEXT NOT NULL DEFAULT '',
    favorite      INTEGER NOT NULL DEFAULT 0,
    child_allowed INTEGER NOT NULL DEFAULT 0,
    watched_at    INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS iptv_channels_playlist ON iptv_channels(playlist_id, grp);
CREATE TABLE IF NOT EXISTS iptv_urls (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    channel_id INTEGER NOT NULL,
    url        TEXT NOT NULL,
    user_agent TEXT NOT NULL DEFAULT '',
    referer    TEXT NOT NULL DEFAULT '',
    dead       INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS iptv_urls_channel ON iptv_urls(channel_id);
";

/// Схема и миграции базы узла: та же последовательность при открытии узла и после восстановления из резервной
/// копии (старая копия могла быть сделана до появления новых таблиц и столбцов). Повторный вызов безопасен.
pub fn migrate_schema(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(SCHEMA)?;
    conn.execute_batch(crate::doc_scan::SCHEMA)?;
    conn.execute_batch(IPTV_SCHEMA)?;
    // Когда канал смотрели последний раз: для «Недавних».
    let _ = conn.execute(
        "ALTER TABLE iptv_channels ADD COLUMN watched_at INTEGER NOT NULL DEFAULT 0",
        [],
    );
    // Журнал: колонки вычистки (payload_hash, sig2, redacted) и индекс по сущности.
    crate::events::migrate(conn)?;
    // Таблицы организатора медиатеки и серверное избранное (`org_*`, `media_favorites`).
    crate::organizer::migrate(conn)?;
    // Чаты: удаление и правка сообщений, закрепление, избранное, прочитано, локальные скрытия.
    crate::chat::migrate(conn)?;
    // Маршруты контактов, пришедшие, пока программа их ещё не понимала.
    crate::contact_route::replay(conn)?;
    let _ = conn.execute(
        "ALTER TABLE backups ADD COLUMN encrypted INTEGER NOT NULL DEFAULT 0",
        [],
    );
    // Журнал твиков: статус записи (`failed_restore` — применение сорвалось и вернуть сразу не удалось).
    let _ = conn.execute("ALTER TABLE syshelp_journal ADD COLUMN status TEXT", []);
    // Журнал твиков: изменение через помощника администратора (`via = 'helper'`), снимок страховки, его SHA-256,
    // подпись записи ключом узла и выгрузка ветки `.reg` (волна 5, блок 5).
    for col in [
        "via TEXT",
        "snapshot_file TEXT",
        "snapshot_sha256 TEXT",
        "snapshot_sig TEXT",
        "export_file TEXT",
    ] {
        let _ = conn.execute(&format!("ALTER TABLE syshelp_journal ADD COLUMN {col}"), []);
    }
    let _ = conn.execute(
        "ALTER TABLE devices ADD COLUMN transport TEXT NOT NULL DEFAULT 'remote'",
        [],
    );
    let _ = conn.execute("ALTER TABLE devices ADD COLUMN lan_ip TEXT", []);
    // Каким событием главного подтверждено, что устройством снова пользуется взрослый.
    let _ = conn.execute(
        "ALTER TABLE device_role_confirmed ADD COLUMN by_device TEXT",
        [],
    );
    let _ = conn.execute(
        "ALTER TABLE device_role_confirmed ADD COLUMN by_seq INTEGER",
        [],
    );
    let _ = conn.execute("ALTER TABLE messages ADD COLUMN attachment_kind TEXT", []);
    // Приоритет задачи у существующих баз: у старых задач он обычный.
    let _ = conn.execute(
        "ALTER TABLE tasks ADD COLUMN priority TEXT NOT NULL DEFAULT 'normal'",
        [],
    );
    let _ = conn.execute("ALTER TABLE files ADD COLUMN tags TEXT", []);
    let _ = conn.execute("ALTER TABLE files ADD COLUMN subtitles_url TEXT", []);
    let _ = conn.execute("ALTER TABLE files ADD COLUMN poster_url TEXT", []);
    let _ = conn.execute(
        "ALTER TABLE files ADD COLUMN storage TEXT NOT NULL DEFAULT 'keep'",
        [],
    );
    let _ = conn.execute(
        "ALTER TABLE local_media ADD COLUMN mtime INTEGER NOT NULL DEFAULT 0",
        [],
    );
    // Теги аудио и длительность; `tags_done=0` — файл ещё не разобран.
    for col in [
        "tag_title TEXT NOT NULL DEFAULT ''",
        "artist TEXT NOT NULL DEFAULT ''",
        "album TEXT NOT NULL DEFAULT ''",
        "year INTEGER",
        "track INTEGER",
        "duration REAL NOT NULL DEFAULT 0",
        "has_cover INTEGER NOT NULL DEFAULT 0",
        "tags_done INTEGER NOT NULL DEFAULT 0",
        // Папка файла на Android (у content://-адреса её нет в самом пути).
        "folder TEXT NOT NULL DEFAULT ''",
    ] {
        let _ = conn.execute(&format!("ALTER TABLE local_media ADD COLUMN {col}"), []);
    }
    let _ = conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_local_media_kind_title ON local_media(kind, title)",
        [],
    );
    let _ = conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_local_media_tags_done ON local_media(tags_done)",
        [],
    );
    // Исходящая очередь сообщений контактам: статус, повторы, причина последней ошибки.
    // Сообщения, которые не дошли в прежних версиях, помечаются «не удалось» (повторов у них не было).
    if conn
        .execute("ALTER TABLE family_contact_messages ADD COLUMN status TEXT NOT NULL DEFAULT 'delivered'", [])
        .is_ok()
    {
        let _ = conn.execute("UPDATE family_contact_messages SET status='failed' WHERE direction='out' AND delivered=0", []);
    }
    for col in [
        "attempts INTEGER NOT NULL DEFAULT 0",
        "next_retry_at INTEGER NOT NULL DEFAULT 0",
        "last_error TEXT NOT NULL DEFAULT ''",
        "deadline_at INTEGER NOT NULL DEFAULT 0",
        "origin_device TEXT NOT NULL DEFAULT ''",
        "status_at INTEGER NOT NULL DEFAULT 0",
    ] {
        let _ = conn.execute(
            &format!("ALTER TABLE family_contact_messages ADD COLUMN {col}"),
            [],
        );
    }
    Ok(())
}

pub struct Node {
    pub db: Mutex<Connection>,
    pub identity: RwLock<Identity>,
    pub data_dir: PathBuf,
    pub node_name: String,
    pub local_port: u16,
    pub peer_port: u16,
    /// Объявленный адрес peer API ([`Node::advertise_url`]). Меняется без перезапуска, если он определён автоматически
    /// (`advertise_auto`) и сменилась сеть (`reach::refresh_advertise_to`).
    advertise: RwLock<String>,
    /// Адрес определён узлом сам (по адресу в сети при запуске), а не задан владельцем (`--advertise-url`): только такой
    /// адрес обновляется при смене сети. Ставит `server::start`; `Node::open` — всегда `false` (адрес из конфигурации).
    pub advertise_auto: std::sync::atomic::AtomicBool,
    pub http: reqwest::Client,
    /// Открытые TLS-соединения peer-порта (`tls::TlsListener`).
    pub tls_conns: crate::tls::TlsConns,
    /// Клиенты с закреплённым сертификатом по набору ключей устройств (`peer_link`).
    pub tls_clients: Mutex<std::collections::HashMap<String, crate::peer_link::Pinned>>,
    pub local_token: String,
    /// Вход уже выполнен после запуска: до перезапуска пароль не спрашивается снова.
    pub ui_unlocked: std::sync::atomic::AtomicBool,
    pub login_failures: Mutex<std::collections::HashMap<String, (u32, i64)>>,
    pub dos: crate::dos::DosGuard,
    pub discovered: Mutex<std::collections::HashMap<String, (String, String, String, i64)>>,
    pub media_scan: crate::photos::MediaScanState,
    /// Ход поиска документов и книг (тот же вид статуса, что у медиатеки).
    pub doc_scan: crate::photos::MediaScanState,
    pub demo_mode: bool,
    pub parent: crate::vault::ParentSession,
    pub reach: crate::reach::ReachState,
    /// Peer-порт слушает dual-stack `[::]` (IPv6 и IPv4 на одном сокете).
    pub peer_dual_stack: std::sync::atomic::AtomicBool,
    /// Peer-порт занят и принимает соединения (`server::record_peer_bind`); `false` — слушатель не запускался.
    pub peer_listening: std::sync::atomic::AtomicBool,
    /// Причина отката peer-порта с dual-stack `[::]` на `0.0.0.0` (текст ошибки ОС), если откат был.
    pub peer_bind_fallback: Mutex<Option<String>>,
    /// Состояние приёма UDP-обнаружения: `discovery::STATE_*` (не запускался, слушает, порт занят).
    pub discovery_state: std::sync::atomic::AtomicU8,
    pub tunnel: crate::tunnel::TunnelState,
    /// Порт для входящих через Tor и его ограничитель.
    pub tor: crate::tor::TorState,
    /// Состояние фоновой синхронизации семьи (защита от параллельного запуска, серии неудач).
    pub bg_sync: crate::sync::BgSyncState,
    /// Толчок «есть что отправить семье»: будит отправку, не дожидаясь интервала.
    pub sync_nudge: tokio::sync::Notify,
    /// Помощник «Мой ПК» с правами администратора (запускается владельцем через UAC, один на узел).
    pub syshelp_helper: crate::syshelp::helper::HelperSlot,
    /// Удалённое управление экраном: подмена в тестах, идущий сеанс, открытые окна, `remote.db`.
    pub explorer: crate::explorer::ExplorerState,
    pub remote: crate::remote::RemoteState,
    /// Демонстрация экрана: идущий показ, приглашения и открытые окна просмотра (только в памяти).
    pub screen_share: crate::screen_share::ScreenShare,
    /// Запрос корректной остановки узла (`POST /api/app/shutdown`, меню значка в трее): серверы и фоновые задачи
    /// завершаются, `server::RunningNode::wait` возвращает управление, процесс выходит.
    shutdown: tokio::sync::watch::Sender<bool>,
    /// Замок владельца каталога данных (`.node-owner.lock`): узел, который его держит, отвечает за разбор
    /// упорядочивания после сбоя. `None` — каталог открыт без восстановления (подкоманда `info`, второй процесс).
    owner_lock: Option<std::fs::File>,
}

/// Имя файла-замка владельца каталога данных.
pub const OWNER_LOCK_FILE: &str = ".node-owner.lock";

/// Пытается стать владельцем каталога данных: исключительный замок на файл, который держится, пока жив процесс
/// (ОС снимает его и при аварийном завершении). `None` — каталог уже открыт другим живым узлом.
fn take_owner_lock(data_dir: &std::path::Path) -> Option<std::fs::File> {
    let f = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(data_dir.join(OWNER_LOCK_FILE))
        .ok()?;
    f.try_lock().ok()?;
    Some(f)
}

impl Node {
    /// Открывает узел как владелец каталога данных: с разбором упорядочивания после сбоя (см. [`Node::open_with`]).
    pub fn open(config: NodeConfig) -> AppResult<Arc<Node>> {
        Node::open_with(config, true)
    }

    /// Открывает узел. `recover = true` — живой сервер: если удалось занять замок владельца каталога данных,
    /// выполняется [`crate::organizer::startup_recover`] (записи карантина `moving`, пакеты `applying` и
    /// `rolling_back`, оставшиеся после сбоя). Если каталог уже открыт другим живым узлом, разбор не выполняется:
    /// его пакеты и карантин принадлежат тому процессу. `recover = false` — служебное открытие (подкоманда `info`):
    /// ни замка, ни разбора.
    pub fn open_with(config: NodeConfig, recover: bool) -> AppResult<Arc<Node>> {
        std::fs::create_dir_all(&config.data_dir)?;
        std::fs::create_dir_all(config.data_dir.join("blobs"))?;
        std::fs::create_dir_all(config.data_dir.join("backups"))?;
        let conn = Connection::open(config.data_dir.join("platform.db"))?;
        // Удалённое у всех (тела сообщений, вычищенные события) затирается нулями в файле БД, а не остаётся
        // в свободных страницах.
        conn.execute_batch("PRAGMA secure_delete = ON;")?;
        migrate_schema(&conn)?;
        let identity = load_or_create_identity(&conn, &config.node_name)?;
        // Один раз после обновления: заново применить события чатов, которые прежняя версия пропустила,
        // и вычистить из журнала тела уже удалённых сообщений.
        if let Err(e) = crate::chat::startup(&conn) {
            eprintln!("chat startup migration failed: {}", e.message);
        }
        // Упорядочивание: записи карантина «moving» и пакеты «applying»/«rolling_back», оставшиеся после сбоя.
        // Только у владельца каталога: второй процесс принял бы чужое живое применение за оборванное.
        let owner_lock = if recover {
            take_owner_lock(&config.data_dir)
        } else {
            None
        };
        if owner_lock.is_some() {
            crate::organizer::startup_recover(&conn, crypto::now_unix());
            // handoff-файлы помощника «Мой ПК», оставшиеся после сбоя запуска (живой есть только у запускающего узла).
            crate::syshelp::helper::startup_cleanup(&config.data_dir);
        }
        Ok(Arc::new(Node {
            owner_lock,
            db: Mutex::new(conn),
            identity: RwLock::new(identity),
            data_dir: config.data_dir,
            node_name: config.node_name,
            local_port: config.local_port,
            peer_port: config.peer_port,
            advertise: RwLock::new(
                config
                    .advertise_url
                    .unwrap_or_else(|| format!("http://127.0.0.1:{}", config.peer_port)),
            ),
            advertise_auto: std::sync::atomic::AtomicBool::new(false),
            http: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(30))
                .build()?,
            tls_conns: Default::default(),
            tls_clients: Default::default(),
            local_token: crate::crypto::random_token(),
            ui_unlocked: Default::default(),
            login_failures: Mutex::new(std::collections::HashMap::new()),
            dos: crate::dos::DosGuard::new(),
            discovered: Mutex::new(std::collections::HashMap::new()),
            media_scan: crate::photos::MediaScanState::new(),
            doc_scan: crate::photos::MediaScanState::new(),
            parent: crate::vault::ParentSession::default(),
            reach: crate::reach::ReachState::default(),
            peer_dual_stack: std::sync::atomic::AtomicBool::new(false),
            peer_listening: std::sync::atomic::AtomicBool::new(false),
            peer_bind_fallback: Mutex::new(None),
            discovery_state: std::sync::atomic::AtomicU8::new(crate::discovery::STATE_NOT_STARTED),
            tunnel: crate::tunnel::TunnelState::default(),
            tor: crate::tor::TorState::default(),
            bg_sync: crate::sync::BgSyncState::default(),
            sync_nudge: tokio::sync::Notify::new(),
            syshelp_helper: crate::syshelp::helper::HelperSlot::default(),
            explorer: Default::default(),
            remote: Default::default(),
            screen_share: Default::default(),
            shutdown: tokio::sync::watch::channel(false).0,
            demo_mode: std::env::var("DPP_DEMO").map(|v| v == "1").unwrap_or(false),
        }))
    }

    /// Просит узел корректно остановиться: серверы перестают принимать соединения, `RunningNode::wait` завершается.
    pub fn request_shutdown(&self) {
        self.shutdown.send_replace(true);
    }

    /// Был ли запрошен останов узла.
    pub fn shutdown_requested(&self) -> bool {
        *self.shutdown.borrow()
    }

    /// Следит за запросом остановки (`true` — пора останавливаться).
    pub fn subscribe_shutdown(&self) -> tokio::sync::watch::Receiver<bool> {
        self.shutdown.subscribe()
    }

    pub fn identity(&self) -> Identity {
        self.identity.read().expect("identity lock").clone()
    }

    /// Текущий объявленный адрес peer API (`http://<адрес>:<peer_port>` или заданный владельцем).
    pub fn advertise_url(&self) -> String {
        self.advertise.read().expect("advertise lock").clone()
    }

    /// Заменяет объявленный адрес; возвращает прежний. Решение, можно ли менять, — у вызывающего
    /// (`reach::refresh_advertise_to` меняет только автоматически определённый адрес).
    pub fn set_advertise_url(&self, url: String) -> String {
        std::mem::replace(&mut *self.advertise.write().expect("advertise lock"), url)
    }

    /// Владеет ли этот узел каталогом данных (и, значит, разбором упорядочивания после сбоя).
    pub fn is_owner(&self) -> bool {
        self.owner_lock.is_some()
    }

    pub fn reload_identity(&self) -> AppResult<()> {
        let conn = self.db.lock().expect("db lock");
        let identity = load_or_create_identity(&conn, &self.node_name)?;
        *self.identity.write().expect("identity lock") = identity;
        Ok(())
    }

    pub fn network_id(&self) -> Option<String> {
        let conn = self.db.lock().expect("db lock");
        conn.query_row(
            "SELECT value FROM settings WHERE key='network_id'",
            [],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> AppResult<()> {
        let conn = self.db.lock().expect("db lock");
        conn.execute(
            "INSERT INTO settings(key, value) VALUES(?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> AppResult<Option<String>> {
        let conn = self.db.lock().expect("db lock");
        Ok(conn
            .query_row(
                "SELECT value FROM settings WHERE key=?1",
                params![key],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn blob_path(&self, hash: &str, idx: u64) -> PathBuf {
        self.data_dir
            .join("blobs")
            .join(hash)
            .join(format!("{idx}.chunk"))
    }
}

pub fn load_or_create_identity(conn: &Connection, node_name: &str) -> AppResult<Identity> {
    let existing: Option<String> = conn
        .query_row("SELECT value FROM settings WHERE key='identity'", [], |r| {
            r.get(0)
        })
        .optional()?;
    if let Some(json) = existing {
        let identity: Identity = serde_json::from_str(&json)?;
        if !identity.name.is_empty() && !identity.device_id.is_empty() {
            return Ok(identity);
        }
    }
    let sk = crypto::generate_signing_key();
    let identity = Identity {
        device_id: uuid::Uuid::new_v4().to_string(),
        name: node_name.to_string(),
        public_key: crypto::public_key_b64(&sk),
        private_key_b64: crypto::b64_encode(&sk.to_bytes()),
        created_at: crypto::now_rfc3339(),
    };
    conn.execute(
        "INSERT INTO settings(key, value) VALUES('identity', ?1)
         ON CONFLICT(key) DO UPDATE SET value=excluded.value",
        params![serde_json::to_string(&identity)?],
    )?;
    Ok(identity)
}

pub fn signing_key(identity: &Identity) -> AppResult<ed25519_dalek::SigningKey> {
    let bytes = crypto::b64_decode(&identity.private_key_b64)?;
    let arr = <[u8; 32]>::try_from(bytes.as_slice())
        .map_err(|_| AppError::internal("invalid private key length"))?;
    Ok(ed25519_dalek::SigningKey::from_bytes(&arr))
}

pub fn state_vector(conn: &Connection) -> AppResult<BTreeMap<String, u64>> {
    let mut stmt = conn.prepare("SELECT device_id, max_seq FROM sync_state")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u64>(1)?)))?;
    let mut map = BTreeMap::new();
    for row in rows {
        let (device_id, seq) = row?;
        map.insert(device_id, seq);
    }
    Ok(map)
}

pub fn tombstone_of(
    conn: &Connection,
    entity_type: &str,
    entity_id: &str,
) -> AppResult<Option<(String, u64, String)>> {
    Ok(conn
        .query_row(
            "SELECT device_id, seq, deleted_at FROM tombstones WHERE entity_type=?1 AND entity_id=?2",
            params![entity_type, entity_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?)
}

/// A row exists and the tombstone is the current state.
pub fn tombstone_blocks(
    conn: &Connection,
    entity_type: &str,
    entity_id: &str,
    event: &crate::events::Event,
) -> AppResult<bool> {
    match tombstone_of(conn, entity_type, entity_id)? {
        Some((device_id, seq, _)) => Ok(event.deps.get(&device_id).copied().unwrap_or(0) >= seq),
        None => Ok(false),
    }
}

pub fn upsert_tombstone(
    conn: &Connection,
    entity_type: &str,
    entity_id: &str,
    event: &crate::events::Event,
    deleted_at: &str,
) -> AppResult<()> {
    conn.execute(
        "INSERT OR IGNORE INTO tombstones(entity_type, entity_id, device_id, seq, deleted_at)
         VALUES(?1, ?2, ?3, ?4, ?5)",
        params![
            entity_type,
            entity_id,
            event.device_id,
            event.seq,
            deleted_at
        ],
    )?;
    Ok(())
}

pub fn remove_from_search(conn: &Connection, entity_type: &str, entity_id: &str) -> AppResult<()> {
    conn.execute(
        "DELETE FROM search_fts WHERE entity_type=?1 AND entity_id=?2",
        params![entity_type, entity_id],
    )?;
    Ok(())
}

pub fn index_for_search(
    conn: &Connection,
    entity_type: &str,
    entity_id: &str,
    title: &str,
    body: &str,
) -> AppResult<()> {
    remove_from_search(conn, entity_type, entity_id)?;
    conn.execute(
        "INSERT INTO search_fts(entity_type, entity_id, title, body) VALUES(?1, ?2, ?3, ?4)",
        params![entity_type, entity_id, title, body],
    )?;
    Ok(())
}

pub fn db_path(data_dir: &Path) -> PathBuf {
    data_dir.join("platform.db")
}
