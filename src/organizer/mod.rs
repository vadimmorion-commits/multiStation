//! Упорядочивание медиатеки (каталогизатор): схема журнала, безопасный ввод-вывод, карантин, избранное.
//!
//! Шаги 1–8 плана `docs/plans/organizer-plan-2026-12-22.md`: фундамент ([`io`]), шаблоны путей ([`template`]),
//! даты ([`dates`]), метаданные фото и видео ([`exif`]), построение плана предпросмотра ([`plan`]), API
//! ([`api`], [`profiles`]), применение пакета и откат ([`apply`]) и перенос ссылок медиатеки ([`remap`]).
//! Предпросмотр ничего не перемещает и не копирует; применение не удаляет файлы (карантин вместо удаления).

pub mod api;
pub mod apply;
pub mod dates;
pub mod exif;
pub mod favorites;
pub mod io;
pub mod plan;
pub mod profiles;
pub mod remap;
pub mod template;

use rusqlite::{Connection, OptionalExtension};

/// Состояния пакета (`org_batches.state`). Ограничений CHECK в схеме нет, чтобы новые состояния не требовали
/// пересборки таблицы; допустимые значения перечислены здесь.
pub const BATCH_STATES: &[&str] = &[
    "planned",              // план построен, на диске ничего не менялось
    "confirmed", // резерв: сервер это состояние не выставляет, подтверждение пишется в `confirmed_at` при старте
    "applying",  // выполняется
    "paused", // остановлен пользователем, занятыми файлами или сбоем процесса (`error='interrupted'`), можно продолжить
    "applied", // все операции завершены (часть могла быть пропущена)
    "failed", // остановлен ошибкой, можно продолжить или откатить
    "cancelled", // отменён до начала
    "rolling_back", // идёт откат
    "rolled_back", // откат завершён полностью
    "rollback_partial", // откат завершён, но часть файлов изменилась после пакета и не тронута
    "rollback_interrupted", // откат прерван сбоем процесса; повторный откат продолжает его
];

/// Состояния операции (`org_ops.state`).
pub const OP_STATES: &[&str] = &[
    "pending",
    "in_progress",
    "done",
    "skipped",
    "busy",
    "failed",
    "rolled_back",
    "rollback_skipped",
];

/// Состояния записи карантина (`org_quarantine.state`).
/// `cancelled` — перенос в карантин прерван сбоем процесса и не состоялся ([`io::quarantine_recover`]).
/// `restoring` и `purging` — запись захвачена возвратом или очисткой по сроку (условный переход из `held`,
/// чтобы они не мешали друг другу); после обрыва процесса доводятся по факту на диске.
pub const QUARANTINE_STATES: &[&str] = &[
    "moving",
    "held",
    "restoring",
    "restored",
    "purging",
    "purged",
    "cancelled",
];

/// Таблицы организатора и серверного избранного. Время в таблицах `org_*` хранится в секундах Unix
/// (как в `syshelp_journal`), чтобы сроки карантина считались без разбора строк.
pub const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS media_favorites (
    media_id   TEXT PRIMARY KEY,
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS org_profiles (
    profile_id      TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    mode            TEXT NOT NULL DEFAULT 'copy',
    roots           TEXT NOT NULL DEFAULT '[]',
    template        TEXT NOT NULL DEFAULT '',
    conflict_policy TEXT NOT NULL DEFAULT 'rename',
    settings        TEXT NOT NULL DEFAULT '{}',
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS org_batches (
    batch_id      TEXT PRIMARY KEY,
    profile_id    TEXT,
    state         TEXT NOT NULL DEFAULT 'planned',
    mode          TEXT NOT NULL DEFAULT 'copy',
    roots         TEXT NOT NULL DEFAULT '[]',
    ops_total     INTEGER NOT NULL DEFAULT 0,
    ops_done      INTEGER NOT NULL DEFAULT 0,
    ops_failed    INTEGER NOT NULL DEFAULT 0,
    ops_skipped   INTEGER NOT NULL DEFAULT 0,
    bytes_total   INTEGER NOT NULL DEFAULT 0,
    bytes_done    INTEGER NOT NULL DEFAULT 0,
    tree_dump     TEXT NOT NULL DEFAULT '',
    error         TEXT NOT NULL DEFAULT '',
    profile       TEXT NOT NULL DEFAULT '',
    summary       TEXT NOT NULL DEFAULT '',
    created_at    INTEGER NOT NULL,
    confirmed_at  INTEGER,
    started_at    INTEGER,
    finished_at   INTEGER,
    rolled_back_at INTEGER
);
CREATE INDEX IF NOT EXISTS idx_org_batches_state ON org_batches(state, created_at);

CREATE TABLE IF NOT EXISTS org_ops (
    op_id          INTEGER PRIMARY KEY AUTOINCREMENT,
    batch_id       TEXT NOT NULL,
    seq            INTEGER NOT NULL,
    kind           TEXT NOT NULL,
    src_path       TEXT NOT NULL,
    dst_path       TEXT NOT NULL DEFAULT '',
    state          TEXT NOT NULL DEFAULT 'pending',
    conflict       TEXT NOT NULL DEFAULT '',
    size           INTEGER NOT NULL DEFAULT 0,
    src_sha256     TEXT NOT NULL DEFAULT '',
    dst_sha256     TEXT NOT NULL DEFAULT '',
    src_mtime      INTEGER,
    dst_mtime      INTEGER,
    quarantine_id  INTEGER,
    attempts       INTEGER NOT NULL DEFAULT 0,
    error          TEXT NOT NULL DEFAULT '',
    warnings       TEXT NOT NULL DEFAULT '',
    dup_of         TEXT NOT NULL DEFAULT '',
    meta           TEXT NOT NULL DEFAULT '',
    started_at     INTEGER,
    finished_at    INTEGER,
    rolled_back_at INTEGER,
    UNIQUE(batch_id, seq)
);
CREATE INDEX IF NOT EXISTS idx_org_ops_batch ON org_ops(batch_id, state);

CREATE TABLE IF NOT EXISTS org_dirs_created (
    batch_id   TEXT NOT NULL,
    path       TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    removed_at INTEGER,
    PRIMARY KEY(batch_id, path)
);

CREATE TABLE IF NOT EXISTS org_quarantine (
    quarantine_id   INTEGER PRIMARY KEY AUTOINCREMENT,
    batch_id        TEXT NOT NULL,
    op_id           INTEGER,
    root            TEXT NOT NULL,
    original_path   TEXT NOT NULL,
    quarantine_path TEXT NOT NULL,
    size            INTEGER NOT NULL DEFAULT 0,
    sha256          TEXT NOT NULL DEFAULT '',
    mtime           INTEGER,
    state           TEXT NOT NULL DEFAULT 'moving',
    created_at      INTEGER NOT NULL,
    expires_at      INTEGER NOT NULL,
    restored_at     INTEGER,
    restored_path   TEXT NOT NULL DEFAULT '',
    purged_at       INTEGER,
    error           TEXT NOT NULL DEFAULT '',
    reason          TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_org_quarantine_expiry ON org_quarantine(state, expires_at);
CREATE INDEX IF NOT EXISTS idx_org_quarantine_batch ON org_quarantine(batch_id);
"#;

/// Создаёт таблицы организатора, если их нет. Будущие новые столбцы добавлять здесь через
/// `ALTER TABLE ... ADD COLUMN` с игнорированием ошибки «столбец уже есть», как в `db.rs`.
pub fn migrate(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(SCHEMA)?;
    // Столбцы, добавленные после первой версии схемы (в старых базах их нет).
    for stmt in [
        "ALTER TABLE org_batches ADD COLUMN profile TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE org_batches ADD COLUMN summary TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE org_ops ADD COLUMN warnings TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE org_ops ADD COLUMN dup_of TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE org_ops ADD COLUMN meta TEXT NOT NULL DEFAULT ''",
        // Живой прогресс применения: занятые файлы и текущая операция (для опроса из интерфейса).
        "ALTER TABLE org_batches ADD COLUMN ops_busy INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE org_batches ADD COLUMN current_path TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE org_batches ADD COLUMN progress_at INTEGER",
        // Причина записи карантина (`replaced`, `move_source`, `duplicate`, `rollback`): откат не путает
        // заменённый файл с копией, которую убрал сам.
        "ALTER TABLE org_quarantine ADD COLUMN reason TEXT NOT NULL DEFAULT ''",
    ] {
        let _ = conn.execute(stmt, []);
    }
    Ok(())
}

/// Причина в `org_batches.error`, когда пакет остановлен не пользователем, а обрывом процесса.
pub const INTERRUPTED: &str = "interrupted";

/// Разбор после запуска узла (или восстановления базы из копии): записи карантина `moving`, а также пакеты,
/// которые выполнялись или откатывались в момент обрыва процесса. `applying` становится `paused`
/// (`error='interrupted'`, продолжается тем же `apply`/`resume`, операции `in_progress` разбираются по факту
/// на диске), `rolling_back` — `rollback_interrupted` (повторный откат продолжает с того же места).
/// Возвращает число переведённых пакетов.
pub fn startup_recover(conn: &Connection, now: i64) -> usize {
    io::quarantine_recover(conn, now);
    let a = conn
        .execute(
            "UPDATE org_batches SET state='paused', error=?1, current_path='' WHERE state='applying'",
            [INTERRUPTED],
        )
        .unwrap_or(0);
    let r = conn
        .execute(
            "UPDATE org_batches SET state='rollback_interrupted', error=?1, current_path='' WHERE state='rolling_back'",
            [INTERRUPTED],
        )
        .unwrap_or(0);
    a + r
}

/// Ключ настройки срока хранения карантина (в днях).
pub const QUARANTINE_DAYS_KEY: &str = "organizer.quarantine_days";
pub const QUARANTINE_DAYS_DEFAULT: i64 = 30;

/// Срок хранения карантина: настройка `organizer.quarantine_days`, по умолчанию 30 дней, допустимо 1..=365.
pub fn quarantine_days(conn: &Connection) -> i64 {
    conn.query_row(
        "SELECT value FROM settings WHERE key=?1",
        [QUARANTINE_DAYS_KEY],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
    .and_then(|v| v.trim().parse::<i64>().ok())
    .map(|d| d.clamp(1, 365))
    .unwrap_or(QUARANTINE_DAYS_DEFAULT)
}
