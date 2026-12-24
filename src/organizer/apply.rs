//! Применение и откат пакета упорядочивания (шаги 6–7 плана `docs/plans/organizer-plan-2026-12-22.md`):
//! исполнитель операций `copy`, `move`, `quarantine` по `org_ops` и откат по журналу. Ни применение, ни откат
//! не удаляют файлы: заменяемый файл, оригинал при переносе между томами и убираемая откатом копия уходят
//! в карантин. Состояние каждой операции пишется в БД до и после действия, поэтому после сбоя пакет
//! продолжается тем же `apply` (операции `in_progress` разбираются по факту на диске, [`reconcile`]).
//! После применения и отката ссылки медиатеки переносятся и затронутые папки пересканируются ([`super::remap`]).
//!
//! Тяжёлые действия (SHA-256, копирование, `stat`) выполняются без блокировки `node.db`; блокировка берётся
//! только на короткие записи журнала.
//!
//! Время в журнале (`started_at`, `finished_at`, `progress_at`, `rolled_back_at`) берётся в момент записи
//! ([`ts`]), а не из начала запроса: пакет может идти часами. Параметр `now` задаёт только сроки карантина.

use super::io::{self, IoError, MoveOptions, PathGuard, QuarantineCtx, RestoreOpts};
use super::plan::Profile;
use super::{quarantine_days, INTERRUPTED};
use crate::db::Node;
use crate::error::{AppError, AppResult};
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Состояния пакета, из которых можно начинать или продолжать применение.
/// `paused` включает пакет, прерванный сбоем процесса (`error='interrupted'`, см. [`super::startup_recover`]).
pub const APPLY_FROM: &[&str] = &["planned", "confirmed", "paused", "failed"];

/// Состояния пакета, из которых можно откатывать (в том числе повторно, после частичного или прерванного отката).
pub const ROLLBACK_FROM: &[&str] = &[
    "applied",
    "failed",
    "paused",
    "rollback_partial",
    "rollback_interrupted",
];

/// Как часто обновлять `current_path` пакета во время применения (для опроса из интерфейса).
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// Причины записей карантина, которые ищутся для каждого вида файла (пустая причина — запись старой версии).
const REPLACED_REASONS: &[&str] = &[io::Q_REPLACED];
const MOVE_REASONS: &[&str] = &[io::Q_MOVE_SOURCE];
const DUP_REASONS: &[&str] = &[io::Q_DUPLICATE];

/// Время записи в журнал: секунды Unix в момент вызова.
fn ts() -> i64 {
    crate::crypto::now_unix()
}

struct OpRow {
    op_id: i64,
    kind: String,
    src: String,
    dst: String,
    size: u64,
    conflict: String,
    src_sha256: String,
    dst_sha256: String,
    quarantine_id: Option<i64>,
    dup_of: String,
    meta: String,
    src_mtime: Option<i64>,
}

struct OpDone {
    dst_sha256: String,
    dst_mtime: Option<i64>,
    quarantine_id: Option<i64>,
}

/// Итог одной операции: выполнена или пропущена по проверке (код причины в `org_ops.error`).
enum Outcome {
    Done(OpDone),
    Skip(&'static str),
}

/// Настройки исполнителя для тестов.
#[derive(Default)]
pub struct ApplyOptions<'a> {
    /// Перенос всегда веткой «копия + карантин», как между разными томами.
    pub force_copy: bool,
    /// Вызывается после каждой операции с её `op_id` (тесты: пауза посреди пакета).
    pub after_op: Option<&'a dyn Fn(i64)>,
}

fn db_err(e: rusqlite::Error) -> AppError {
    AppError::internal(format!("Ошибка базы данных: {e}"))
}

fn lock(node: &Node) -> std::sync::MutexGuard<'_, rusqlite::Connection> {
    node.db.lock().unwrap_or_else(|p| p.into_inner())
}

fn row_map(r: &rusqlite::Row<'_>) -> rusqlite::Result<OpRow> {
    Ok(OpRow {
        op_id: r.get(0)?,
        kind: r.get(1)?,
        src: r.get(2)?,
        dst: r.get(3)?,
        size: r.get::<_, i64>(4)? as u64,
        conflict: r.get(5)?,
        src_sha256: r.get(6)?,
        dst_sha256: r.get(7)?,
        quarantine_id: r.get(8)?,
        dup_of: r.get(9)?,
        meta: r.get(10)?,
        src_mtime: r.get(11)?,
    })
}

const OP_COLUMNS: &str =
    "op_id, kind, src_path, dst_path, size, conflict, src_sha256, dst_sha256, quarantine_id, dup_of, meta, src_mtime";

fn select_ops(node: &Node, batch_id: &str, where_sql: &str, order: &str) -> AppResult<Vec<OpRow>> {
    let conn = lock(node);
    let mut st = conn
        .prepare(&format!(
            "SELECT {OP_COLUMNS} FROM org_ops WHERE batch_id=?1 AND {where_sql} ORDER BY {order}"
        ))
        .map_err(db_err)?;
    let rows = st
        .query_map([batch_id], row_map)
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok(rows)
}

fn sql_list(states: &[&str]) -> String {
    states
        .iter()
        .map(|s| format!("'{s}'"))
        .collect::<Vec<_>>()
        .join(",")
}

/// Возвращает пакет в состояние, из которого его можно продолжить, если выполнение оборвалось ошибкой
/// или паникой после перевода в `applying`/`rolling_back` (иначе пакет остался бы «выполняется» навсегда).
struct StateGuard<'a> {
    node: &'a Node,
    batch_id: &'a str,
    from: &'static str,
    to: &'static str,
    armed: bool,
}

impl<'a> StateGuard<'a> {
    fn new(node: &'a Node, batch_id: &'a str, from: &'static str, to: &'static str) -> Self {
        StateGuard {
            node,
            batch_id,
            from,
            to,
            armed: true,
        }
    }
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for StateGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            let conn = lock(self.node);
            let _ = conn.execute(
                "UPDATE org_batches SET state=?3, error=?4, current_path='' WHERE batch_id=?1 AND state=?2",
                params![self.batch_id, self.from, self.to, INTERRUPTED],
            );
        }
    }
}

/// Пакет, переведённый в `applying` и готовый к выполнению ([`start_apply`] → [`run_apply`]).
pub struct Started {
    pub batch_id: String,
    pub ops_total: i64,
    guard: PathGuard,
    dest_root: PathBuf,
    retention_days: i64,
}

/// Проверяет пакет и атомарно переводит его в `applying`. `confirm_ops` — число операций, которое видел
/// владелец в предпросмотре: принимается всего операций (`summary.total`) или число действий
/// (`copy`+`move`+`quarantine`); если передано и не совпало — 409, пакет не трогается.
pub fn start_apply(
    node: &Node,
    batch_id: &str,
    now: i64,
    confirm_ops: Option<i64>,
) -> AppResult<Started> {
    let (state, roots_json, profile_json, ops_total, actions) = {
        let conn = lock(node);
        conn.query_row(
            "SELECT state, roots, profile, ops_total, \
             (SELECT COUNT(*) FROM org_ops WHERE batch_id=?1 AND kind<>'skip') FROM org_batches WHERE batch_id=?1",
            [batch_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            },
        )
        .optional()
        .map_err(db_err)?
        .ok_or_else(|| AppError::not_found("План не найден"))?
    };
    if !APPLY_FROM.contains(&state.as_str()) {
        return Err(AppError::conflict(apply_refusal(&state)));
    }
    if let Some(n) = confirm_ops {
        if n != ops_total && n != actions {
            return Err(AppError::conflict(format!(
                "Число операций изменилось: подтверждено {n}, в пакете {ops_total} (действий {actions}). Проверьте предпросмотр"
            )));
        }
    }
    let profile: Profile = serde_json::from_str(&profile_json)
        .map_err(|e| AppError::internal(format!("Профиль пакета повреждён: {e}")))?;
    let roots: Vec<String> = serde_json::from_str(&roots_json).unwrap_or_default();
    let dest_root = PathBuf::from(profile.dest_root.trim());
    let mut guard_roots: Vec<PathBuf> = roots.iter().map(PathBuf::from).collect();
    if !profile.dest_root.trim().is_empty() {
        guard_roots.push(dest_root.clone());
    }
    let guard = PathGuard::new(&guard_roots, Some(&node.data_dir)).map_err(|e| {
        AppError::conflict(format!(
            "Папки пакета изменились или недоступны, постройте план заново: {e}"
        ))
    })?;
    let retention_days = quarantine_days(&lock(node));
    let changed = {
        let conn = lock(node);
        conn.execute(
            &format!(
                "UPDATE org_batches SET state='applying', error='', current_path='', confirmed_at=COALESCE(confirmed_at, ?2), \
                 started_at=COALESCE(started_at, ?2), finished_at=NULL WHERE batch_id=?1 AND state IN ({})",
                sql_list(APPLY_FROM)
            ),
            params![batch_id, now],
        )
        .map_err(db_err)?
    };
    if changed == 0 {
        let now_state: String = lock(node)
            .query_row(
                "SELECT state FROM org_batches WHERE batch_id=?1",
                [batch_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?
            .unwrap_or_default();
        return Err(AppError::conflict(apply_refusal(&now_state)));
    }
    Ok(Started {
        batch_id: batch_id.to_string(),
        ops_total,
        guard,
        dest_root,
        retention_days,
    })
}

fn apply_refusal(state: &str) -> &'static str {
    match state {
        "applying" => "Пакет уже выполняется",
        "applied" => "Пакет уже применён",
        "cancelled" => "Пакет отменён до начала",
        "rolling_back" | "rolled_back" | "rollback_partial" | "rollback_interrupted" => {
            "Пакет уже откатывается или откачен"
        }
        "" => "План не найден",
        _ => "Пакет нельзя применить в этом состоянии",
    }
}

/// Применяет (или продолжает) пакет. `cancel` — флаг паузы (ставится маршрутом `pause`).
/// Возвращает итог: состояние пакета и счётчики операций.
pub fn apply(node: &Node, batch_id: &str, now: i64, cancel: &AtomicBool) -> AppResult<Value> {
    apply_with(node, batch_id, now, cancel, None, &ApplyOptions::default())
}

/// [`apply`] с подтверждением числа операций и настройками для тестов.
pub fn apply_with(
    node: &Node,
    batch_id: &str,
    now: i64,
    cancel: &AtomicBool,
    confirm_ops: Option<i64>,
    opts: &ApplyOptions<'_>,
) -> AppResult<Value> {
    let started = start_apply(node, batch_id, now, confirm_ops)?;
    run_apply(node, &started, now, cancel, opts)
}

/// Выполняет пакет, уже переведённый в `applying` ([`start_apply`]). Любая ошибка или паника до итоговой
/// записи возвращает пакет в `paused` с `error='interrupted'`.
pub fn run_apply(
    node: &Node,
    s: &Started,
    now: i64,
    cancel: &AtomicBool,
    opts: &ApplyOptions<'_>,
) -> AppResult<Value> {
    let batch_id = s.batch_id.as_str();
    let mut sg = StateGuard::new(node, batch_id, "applying", "paused");
    // Хэши при разборе карантина — без блокировки БД.
    io::quarantine_recover_db(&node.db, now);
    lock(node)
        .execute(
            "UPDATE org_ops SET state='skipped', error='', started_at=NULL, finished_at=?2 \
             WHERE batch_id=?1 AND kind='skip' AND state IN ('pending','in_progress','busy','failed')",
            params![batch_id, ts()],
        )
        .map_err(db_err)?;

    reconcile(node, batch_id, &s.guard, now, s.retention_days)?;
    let ops = select_ops(
        node,
        batch_id,
        "state IN ('pending','busy','failed')",
        "seq",
    )?;

    let needed: u64 = ops
        .iter()
        .filter(|o| {
            o.kind == "copy"
                || (o.kind == "move"
                    && (opts.force_copy || !same_volume(Path::new(&o.src), Path::new(&o.dst))))
        })
        .map(|o| o.size)
        .sum();
    let mut fatal: Option<String> = None;
    if needed > 0 {
        if let Err(e) = io::check_free_space(&s.dest_root, needed, io::DEFAULT_SPACE_RESERVE) {
            fatal = Some(e.code().to_string());
        }
    }
    let mut paused = false;
    let mut last_progress: Option<Instant> = None;
    if fatal.is_none() {
        for op in &ops {
            if cancel.load(Ordering::Relaxed) {
                paused = true;
                break;
            }
            if last_progress
                .map(|t| t.elapsed() >= PROGRESS_EVERY)
                .unwrap_or(true)
            {
                let _ = lock(node).execute(
                    "UPDATE org_batches SET current_path=?2, progress_at=?3 WHERE batch_id=?1",
                    params![batch_id, op.src, ts()],
                );
                last_progress = Some(Instant::now());
            }
            let res = apply_one(
                node,
                batch_id,
                &s.guard,
                op,
                now,
                s.retention_days,
                opts.force_copy,
            );
            if let Some(hook) = opts.after_op {
                hook(op.op_id);
            }
            if let Err(code) = res {
                fatal = Some(code);
                break;
            }
        }
    }
    let mut out = finish(node, batch_id, fatal, paused)?;
    sg.disarm();
    let (moves, dirs) = sync_targets(node, batch_id, "done", false);
    let media = super::remap::after_batch(node, &moves, &dirs);
    if let Some(obj) = out.as_object_mut() {
        obj.insert("media".to_string(), media);
    }
    Ok(out)
}

fn same_volume(a: &Path, b: &Path) -> bool {
    let key = |p: &Path| {
        p.components()
            .next()
            .map(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase())
    };
    key(a) == key(b)
}

fn file_size(p: &Path) -> Option<u64> {
    fs::metadata(io::long_path(p))
        .ok()
        .filter(|m| m.is_file())
        .map(|m| m.len())
}

fn dst_mtime(dst: &Path) -> Option<i64> {
    fs::metadata(io::long_path(dst))
        .ok()
        .and_then(|m| m.modified().ok())
        .map(io::unix_secs)
}

fn same_path(a: &Path, b: &Path) -> bool {
    io::path_within(a, b) && io::path_within(b, a)
}

/// Запись карантина операции (для поиска по прежнему месту и причине).
struct QEntry {
    id: i64,
    original: String,
    qpath: String,
    state: String,
    restored_path: String,
    reason: String,
    sha256: String,
    size: i64,
}

fn reason_ok(reason: &str, allowed: &[&str]) -> bool {
    reason.is_empty() || allowed.contains(&reason)
}

/// Записи карантина операции с прежним местом `original` и причиной из `reasons` (или пустой — старая версия):
/// сначала по `org_ops.quarantine_id` (`hint`), затем по `op_id` от новых к старым. Запись карантина создаётся
/// с `op_id` до переноса, поэтому находится, даже если процесс оборвался до записи в `org_ops`.
fn op_entries(
    node: &Node,
    op_id: i64,
    hint: Option<i64>,
    original: &str,
    reasons: &[&str],
) -> Vec<QEntry> {
    const COLS: &str =
        "quarantine_id, original_path, quarantine_path, state, restored_path, reason, sha256, size";
    let map = |r: &rusqlite::Row<'_>| {
        Ok(QEntry {
            id: r.get(0)?,
            original: r.get(1)?,
            qpath: r.get(2)?,
            state: r.get(3)?,
            restored_path: r.get(4)?,
            reason: r.get(5)?,
            sha256: r.get(6)?,
            size: r.get(7)?,
        })
    };
    let conn = lock(node);
    let mut cands: Vec<QEntry> = Vec::new();
    if let Some(q) = hint {
        if let Ok(Some(row)) = conn
            .query_row(
                &format!("SELECT {COLS} FROM org_quarantine WHERE quarantine_id=?1"),
                [q],
                map,
            )
            .optional()
        {
            cands.push(row);
        }
    }
    if let Ok(mut st) = conn.prepare(&format!(
        "SELECT {COLS} FROM org_quarantine WHERE op_id=?1 ORDER BY quarantine_id DESC"
    )) {
        if let Ok(rows) = st.query_map([op_id], map) {
            cands.extend(rows.flatten().filter(|e| Some(e.id) != hint));
        }
    }
    drop(conn);
    cands.retain(|e| {
        reason_ok(&e.reason, reasons) && same_path(Path::new(&e.original), Path::new(original))
    });
    cands
}

/// Запись карантина `held` этой операции, у которой прежнее место — `original`, а причина — из `reasons`
/// (заменённый файл на месте назначения, оригинал переноса между томами, дубликат). Копии, которые убрал
/// в карантин сам откат (`reason='rollback'`), сюда не попадают.
fn held_entry(
    node: &Node,
    op_id: i64,
    hint: Option<i64>,
    original: &str,
    reasons: &[&str],
) -> Option<i64> {
    op_entries(node, op_id, hint, original, reasons)
        .into_iter()
        .find(|e| e.state == "held")
        .map(|e| e.id)
}

/// Последняя по времени запись карантина операции для `original` уже возвращена точно на это место, и файл там:
/// шаг отката сделан до обрыва процесса (журнал не успел записать итог).
fn already_back(
    node: &Node,
    op_id: i64,
    hint: Option<i64>,
    original: &str,
    reasons: &[&str],
) -> bool {
    let mut entries = op_entries(node, op_id, hint, original, reasons);
    entries.sort_by_key(|e| std::cmp::Reverse(e.id));
    entries.first().is_some_and(|e| {
        e.state == "restored"
            && !e.restored_path.is_empty()
            && same_path(Path::new(&e.restored_path), Path::new(original))
            && io::exists(Path::new(original))
    })
}

/// Запись `held`, файл которой уже вернулся на прежнее место (обрыв после переноса, до записи в БД): файла
/// в карантине нет, на прежнем месте файл с записанным SHA-256 (или того же размера, если хэш не записан).
/// Тогда запись доводится до `restored` и возвращается `true`.
fn settle_back(node: &Node, qid: i64) -> bool {
    let Some(e) = ({
        let conn = lock(node);
        conn.query_row(
            "SELECT quarantine_id, original_path, quarantine_path, state, restored_path, reason, sha256, size \
             FROM org_quarantine WHERE quarantine_id=?1 AND state='held'",
            [qid],
            |r| {
                Ok(QEntry {
                    id: r.get(0)?,
                    original: r.get(1)?,
                    qpath: r.get(2)?,
                    state: r.get(3)?,
                    restored_path: r.get(4)?,
                    reason: r.get(5)?,
                    sha256: r.get(6)?,
                    size: r.get(7)?,
                })
            },
        )
        .optional()
        .ok()
        .flatten()
    }) else {
        return false;
    };
    let original = Path::new(&e.original);
    if io::exists(Path::new(&e.qpath)) || !io::exists(original) {
        return false;
    }
    let matches = if !e.sha256.is_empty() {
        io::hash_file(original)
            .map(|(h, _)| h == e.sha256)
            .unwrap_or(false)
    } else {
        file_size(original) == Some(e.size.max(0) as u64)
    };
    if !matches {
        return false;
    }
    lock(node)
        .execute(
            "UPDATE org_quarantine SET state='restored', restored_at=?2, restored_path=original_path, \
             error='restored before interruption' WHERE quarantine_id=?1 AND state='held'",
            params![e.id, ts()],
        )
        .map(|n| n > 0)
        .unwrap_or(false)
}

fn restore_exact(node: &Node, qid: i64, now: i64) -> Result<PathBuf, IoError> {
    io::quarantine_restore_with(
        &node.db,
        qid,
        now,
        RestoreOpts {
            data_dir: Some(&node.data_dir),
            exact: true,
        },
    )
}

/// Разбирает операции, оставшиеся в `in_progress` после обрыва процесса: что уже сделано на диске, что повторить.
/// Оригинал, ушедший в карантин до копии, возвращается на место. Хэши и обращения к диску — без блокировки БД.
fn reconcile(
    node: &Node,
    batch_id: &str,
    guard: &PathGuard,
    now: i64,
    retention_days: i64,
) -> AppResult<()> {
    let ops = select_ops(node, batch_id, "state='in_progress'", "seq")?;
    for op in ops {
        let src = PathBuf::from(&op.src);
        let dst = PathBuf::from(&op.dst);
        match op.kind.as_str() {
            "copy" | "move" => {
                let replaced = if op.conflict == "replace" {
                    held_entry(node, op.op_id, op.quarantine_id, &op.dst, REPLACED_REASONS)
                } else {
                    None
                };
                // Готов ли файл на приёмнике: размер и (если известен ожидаемый) SHA-256. Копия пишется во временный
                // `.dpp-part` и переименовывается атомарно, поэтому файл нужного размера и хэша — наш.
                // Хэш в журнале не записан, а источник на месте — сверяем с хэшем источника.
                let mut finished: Option<String> = None;
                if file_size(&dst) == Some(op.size) {
                    if let Ok((h, _)) = io::hash_file(&dst) {
                        let matches = if !op.src_sha256.is_empty() {
                            op.src_sha256 == h
                        } else if io::exists(&src) {
                            io::hash_file(&src).map(|(s, _)| s == h).unwrap_or(false)
                        } else {
                            true
                        };
                        if matches {
                            finished = Some(h);
                        }
                    }
                }
                if let Some(sha) = finished {
                    let mut qid = replaced
                        .or_else(|| {
                            held_entry(node, op.op_id, op.quarantine_id, &op.src, MOVE_REASONS)
                        })
                        .or(op.quarantine_id);
                    if op.kind == "move" && io::exists(&src) {
                        // Перенос между томами оборвался после копии, но до карантина оригинала: доделываем.
                        let src_ok = io::hash_file(&src).map(|(h, _)| h == sha).unwrap_or(false);
                        let root = guard.root_of(&src).map(Path::to_path_buf);
                        if let (true, Some(root)) = (src_ok, root) {
                            let qctx = QuarantineCtx {
                                db: &node.db,
                                batch_id,
                                op_id: Some(op.op_id),
                                now,
                                retention_days,
                                reason: io::Q_MOVE_SOURCE,
                            };
                            if let Ok(e) = io::quarantine_put(&qctx, &root, &src, Some(&sha)) {
                                qid = replaced.or(Some(e.id));
                            }
                        }
                    }
                    lock(node)
                        .execute(
                            "UPDATE org_ops SET state='done', dst_sha256=?2, dst_mtime=?3, quarantine_id=?4, error='', \
                             finished_at=?5 WHERE op_id=?1",
                            params![op.op_id, sha, dst_mtime(&dst), qid, ts()],
                        )
                        .map_err(db_err)?;
                    continue;
                }
                // Перенос на том же томе уже сделан переименованием, а журнал не успел записать `done`: источника нет,
                // файл на приёмнике, оригинал в карантин не уходил (записей карантина для источника нет), корень
                // источника доступен. Признаётся, даже если файл изменился после предпросмотра (тогда предупреждение
                // `changed_since_preview`); хэш приёмника пересчитывается, чтобы откат оставался возможным.
                if op.kind == "move" && renamed_in_place(node, guard, &op, &src, &dst) {
                    if let Some(sha) = hash_retry(&dst) {
                        let changed = !op.src_sha256.is_empty() && op.src_sha256 != sha;
                        lock(node)
                            .execute(
                                "UPDATE org_ops SET state='done', dst_sha256=?2, dst_mtime=?3, \
                                 quarantine_id=COALESCE(?4, quarantine_id), error='', finished_at=?5, \
                                 warnings=CASE WHEN ?6=0 OR instr(warnings, 'changed_since_preview')>0 THEN warnings \
                                 WHEN warnings='' THEN 'changed_since_preview' ELSE warnings || ',changed_since_preview' END \
                                 WHERE op_id=?1",
                                params![op.op_id, sha, dst_mtime(&dst), replaced, ts(), changed as i64],
                            )
                            .map_err(db_err)?;
                        continue;
                    }
                }
                let mut clear_qid: Option<i64> = None;
                if op.kind == "move" && !io::exists(&src) {
                    if let Some(qid) =
                        held_entry(node, op.op_id, op.quarantine_id, &op.src, MOVE_REASONS)
                    {
                        if restore_exact(node, qid, now).is_ok() {
                            clear_qid = Some(qid);
                        }
                    }
                }
                lock(node)
                    .execute(
                        "UPDATE org_ops SET state='pending', error='', started_at=NULL, \
                         quarantine_id=CASE WHEN ?2 IS NOT NULL THEN ?2 WHEN quarantine_id=?3 THEN NULL ELSE quarantine_id END \
                         WHERE op_id=?1",
                        params![op.op_id, replaced, clear_qid],
                    )
                    .map_err(db_err)?;
            }
            "quarantine" => {
                let qid = held_entry(node, op.op_id, op.quarantine_id, &op.src, DUP_REASONS);
                let src_here = io::exists(&src);
                let conn = lock(node);
                if let Some(qid) = qid {
                    conn.execute(
                        "UPDATE org_ops SET state='done', quarantine_id=?2, error='', finished_at=?3 WHERE op_id=?1",
                        params![op.op_id, qid, ts()],
                    )
                    .map_err(db_err)?;
                } else if src_here {
                    conn.execute("UPDATE org_ops SET state='pending', error='', started_at=NULL WHERE op_id=?1", params![op.op_id])
                        .map_err(db_err)?;
                } else {
                    conn.execute(
                        "UPDATE org_ops SET state='failed', error='not_found', finished_at=?2 WHERE op_id=?1",
                        params![op.op_id, ts()],
                    )
                    .map_err(db_err)?;
                }
            }
            _ => {
                lock(node)
                    .execute("UPDATE org_ops SET state='skipped', error='', finished_at=?2 WHERE op_id=?1", params![op.op_id, ts()])
                    .map_err(db_err)?;
            }
        }
    }
    Ok(())
}

/// Признаки уже сделанного переименования операции `move` (см. [`reconcile`]): источника нет, на приёмнике файл,
/// корень источника доступен (отключённый том ничего не доказывает), для источника нет записей карантина
/// (значит, это не перенос между томами) и нет недописанного временного файла.
fn renamed_in_place(node: &Node, guard: &PathGuard, op: &OpRow, src: &Path, dst: &Path) -> bool {
    if io::exists(src) || file_size(dst).is_none() || io::exists(&io::part_path(dst)) {
        return false;
    }
    let root_ok = guard
        .root_of(src)
        .map(|r| {
            fs::metadata(io::long_path(r))
                .map(|m| m.is_dir())
                .unwrap_or(false)
        })
        .unwrap_or(false);
    if !root_ok {
        return false;
    }
    op_entries(node, op.op_id, None, &op.src, MOVE_REASONS)
        .iter()
        .all(|e| !matches!(e.state.as_str(), "moving" | "held" | "restoring"))
}

/// SHA-256 файла с повтором, если файл ненадолго занят (антивирус, индексатор). `None` — прочитать не удалось.
fn hash_retry(p: &Path) -> Option<String> {
    for attempt in 0..3 {
        match io::hash_file(p) {
            Ok((h, _)) => return Some(h),
            Err(IoError::Busy(_)) if attempt < 2 => std::thread::sleep(Duration::from_millis(200)),
            Err(_) => return None,
        }
    }
    None
}

/// Выполняет одну операцию и записывает её итог. `Err(код)` — остановить пакет.
fn apply_one(
    node: &Node,
    batch_id: &str,
    guard: &PathGuard,
    op: &OpRow,
    now: i64,
    retention_days: i64,
    force_copy: bool,
) -> Result<(), String> {
    lock(node)
        .execute(
            "UPDATE org_ops SET state='in_progress', started_at=?2, attempts=attempts+1, error='', finished_at=NULL \
             WHERE op_id=?1",
            params![op.op_id, ts()],
        )
        .map_err(|e| e.to_string())?;
    let res = run_op(node, batch_id, guard, op, now, retention_days, force_copy);
    if res.is_err() && op.conflict == "replace" {
        undo_replace(node, op, now);
    }
    let conn = lock(node);
    match res {
        Ok(Outcome::Done(done)) => {
            conn.execute(
                "UPDATE org_ops SET state='done', dst_sha256=?2, dst_mtime=?3, \
                 quarantine_id=COALESCE(?4, quarantine_id), error='', finished_at=?5 WHERE op_id=?1",
                params![op.op_id, done.dst_sha256, done.dst_mtime, done.quarantine_id, ts()],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        }
        Ok(Outcome::Skip(code)) => {
            conn.execute(
                "UPDATE org_ops SET state='skipped', error=?2, finished_at=?3 WHERE op_id=?1",
                params![op.op_id, code, ts()],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        }
        Err(IoError::Busy(_)) => {
            conn.execute(
                "UPDATE org_ops SET state='busy', error='busy', finished_at=NULL WHERE op_id=?1",
                params![op.op_id],
            )
            .map_err(|e| e.to_string())?;
            Ok(())
        }
        Err(e) => {
            let code = e.code();
            conn.execute(
                "UPDATE org_ops SET state='failed', error=?2, finished_at=NULL WHERE op_id=?1",
                params![op.op_id, code],
            )
            .map_err(|err| err.to_string())?;
            Err(code.to_string())
        }
    }
}

/// Операция с заменой не удалась (занят файл, ошибка копии): если новый файл на место назначения так и не лёг,
/// заменённый файл сразу возвращается из карантина на прежнее место.
fn undo_replace(node: &Node, op: &OpRow, now: i64) {
    let dst = Path::new(&op.dst);
    if io::exists(dst) {
        return;
    }
    let hint: Option<i64> = lock(node)
        .query_row(
            "SELECT quarantine_id FROM org_ops WHERE op_id=?1",
            [op.op_id],
            |r| r.get(0),
        )
        .ok()
        .flatten();
    if let Some(qid) = held_entry(
        node,
        op.op_id,
        hint.or(op.quarantine_id),
        &op.dst,
        REPLACED_REASONS,
    ) {
        if restore_exact(node, qid, now).is_ok() {
            let _ = lock(node).execute(
                "UPDATE org_ops SET quarantine_id=NULL WHERE op_id=?1 AND quarantine_id=?2",
                params![op.op_id, qid],
            );
        }
    }
}

/// Сведения о заменяемом файле, записанные предпросмотром (`meta.replaced`).
fn replaced_meta(op: &OpRow) -> Option<(u64, i64, String)> {
    let m: Value = serde_json::from_str(&op.meta).ok()?;
    let r = m.get("replaced")?;
    Some((
        r["size"].as_u64()?,
        r["mtime"].as_i64()?,
        r["sha256"].as_str().unwrap_or("").to_string(),
    ))
}

/// Где сейчас лежит оригинал дубликата: на прежнем месте или там, куда его уже перенёс этот же пакет.
fn original_location(node: &Node, batch_id: &str, dup_of: &str) -> PathBuf {
    let moved: Option<String> = lock(node)
        .query_row(
            "SELECT dst_path FROM org_ops WHERE batch_id=?1 AND src_path=?2 AND kind='move' AND state='done' LIMIT 1",
            params![batch_id, dup_of],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten();
    PathBuf::from(moved.unwrap_or_else(|| dup_of.to_string()))
}

fn run_op(
    node: &Node,
    batch_id: &str,
    guard: &PathGuard,
    op: &OpRow,
    now: i64,
    retention_days: i64,
    force_copy: bool,
) -> Result<Outcome, IoError> {
    let qctx = QuarantineCtx {
        db: &node.db,
        batch_id,
        op_id: Some(op.op_id),
        now,
        retention_days,
        reason: io::Q_REPLACED,
    };
    let not_allowed = |p: &Path, reason: &'static str| IoError::NotAllowed {
        path: p.to_path_buf(),
        reason,
    };
    match op.kind.as_str() {
        "copy" | "move" => {
            let src = guard.check_source(Path::new(&op.src))?;
            let dst = guard.check_target(Path::new(&op.dst))?;
            let mut qid = op.quarantine_id;
            if op.conflict == "replace" && io::exists(&dst) {
                // Заменяем только тот файл, который видел предпросмотр: размер, время изменения и хэш (если считался).
                if let Some((size, mtime, sha)) = replaced_meta(op) {
                    let meta =
                        fs::metadata(io::long_path(&dst)).map_err(|e| io::classify(e, &dst))?;
                    if !meta.is_file() || meta.len() != size || dst_mtime(&dst) != Some(mtime) {
                        return Ok(Outcome::Skip("changed_since_preview"));
                    }
                    if !sha.is_empty() && io::hash_file(&dst)?.0 != sha {
                        return Ok(Outcome::Skip("changed_since_preview"));
                    }
                }
                let root = guard
                    .root_of(&dst)
                    .ok_or_else(|| not_allowed(&dst, "outside the added folders"))?;
                // Запись карантина создаётся с `op_id` до переноса файла, а `org_ops.quarantine_id` — до копирования:
                // после сбоя, паузы или ошибки заменённый файл находится и возвращается ([`undo_replace`], откат).
                let entry = io::quarantine_put(&qctx, root, &dst, None)?;
                qid = Some(entry.id);
                lock(node)
                    .execute(
                        "UPDATE org_ops SET quarantine_id=?2 WHERE op_id=?1",
                        params![op.op_id, entry.id],
                    )
                    .map_err(|e| IoError::Io {
                        path: dst.clone(),
                        source: std::io::Error::other(e.to_string()),
                    })?;
            }
            if let Some(parent) = dst.parent() {
                let created = io::ensure_dir(parent)?;
                if !created.is_empty() {
                    let conn = lock(node);
                    for p in &created {
                        let _ = conn.execute(
                            "INSERT OR IGNORE INTO org_dirs_created (batch_id, path, created_at) VALUES (?1, ?2, ?3)",
                            params![batch_id, p.to_string_lossy().to_string(), ts()],
                        );
                    }
                }
            }
            if op.kind == "copy" {
                let out = io::copy_verified(&src, &dst)?;
                Ok(Outcome::Done(OpDone {
                    dst_sha256: out.sha_dst,
                    dst_mtime: Some(out.mtime),
                    quarantine_id: qid,
                }))
            } else {
                let root = guard
                    .root_of(&src)
                    .ok_or_else(|| not_allowed(&src, "outside the added folders"))?;
                let mopts = MoveOptions {
                    force_copy,
                    ..MoveOptions::default()
                };
                let mctx = QuarantineCtx {
                    reason: io::Q_MOVE_SOURCE,
                    ..qctx
                };
                let out = io::move_verified(&src, &dst, root, &mctx, &mopts)?;
                // Хэш предпросмотра годится, только если файл с тех пор не менялся (размер и время те же);
                // иначе хэш приёмника пересчитывается, чтобы откат сверял настоящее содержимое.
                let preview_hash_valid = !op.src_sha256.is_empty()
                    && out.warning.is_none()
                    && out.size == op.size
                    && op.src_mtime == Some(out.mtime);
                let dst_sha = match &out.copy {
                    Some(c) => c.sha_dst.clone(),
                    None if preview_hash_valid => op.src_sha256.clone(),
                    None => hash_retry(&dst).unwrap_or_default(),
                };
                Ok(Outcome::Done(OpDone {
                    dst_sha256: dst_sha,
                    dst_mtime: Some(out.mtime),
                    quarantine_id: qid.or_else(|| out.quarantine.as_ref().map(|q| q.id)),
                }))
            }
        }
        "quarantine" => {
            let src = guard.check_source(Path::new(&op.src))?;
            // Дубликат уходит в карантин, только если он всё ещё тот же файл и его оригинал на месте и совпадает.
            let (src_sha, _) = io::hash_file(&src)?;
            if !op.src_sha256.is_empty() && src_sha != op.src_sha256 {
                return Ok(Outcome::Skip("changed_since_preview"));
            }
            if op.dup_of.is_empty() {
                return Ok(Outcome::Skip("duplicate_original_missing"));
            }
            let orig = original_location(node, batch_id, &op.dup_of);
            let Ok(orig) = guard.check_source(&orig) else {
                return Ok(Outcome::Skip("duplicate_original_missing"));
            };
            if same_path(&orig, &src) {
                return Ok(Outcome::Skip("duplicate_original_missing"));
            }
            match io::hash_file(&orig) {
                Ok((h, _)) if h == src_sha => {}
                Ok(_) => return Ok(Outcome::Skip("duplicate_original_changed")),
                Err(IoError::Busy(p)) => return Err(IoError::Busy(p)),
                Err(_) => return Ok(Outcome::Skip("duplicate_original_missing")),
            }
            let root = guard
                .root_of(&src)
                .ok_or_else(|| not_allowed(&src, "outside the added folders"))?;
            let dctx = QuarantineCtx {
                reason: io::Q_DUPLICATE,
                ..qctx
            };
            let entry = io::quarantine_put(&dctx, root, &src, Some(&src_sha))?;
            Ok(Outcome::Done(OpDone {
                dst_sha256: String::new(),
                dst_mtime: None,
                quarantine_id: Some(entry.id),
            }))
        }
        other => Err(IoError::NotAllowed {
            path: PathBuf::from(other),
            reason: "unknown operation",
        }),
    }
}

/// Счётчики операций пакета по состояниям (живой прогресс для `GET /api/organizer/batches/{id}`).
pub fn op_counts(conn: &rusqlite::Connection, batch_id: &str) -> rusqlite::Result<Value> {
    let mut by_state: HashMap<String, i64> = HashMap::new();
    let mut bytes_done: i64 = 0;
    let mut total: i64 = 0;
    let mut st = conn.prepare(
        "SELECT state, COUNT(*), COALESCE(SUM(CASE WHEN kind IN ('copy','move') THEN size ELSE 0 END), 0) \
         FROM org_ops WHERE batch_id=?1 GROUP BY state",
    )?;
    let rows = st.query_map([batch_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    for row in rows {
        let (state, n, bytes) = row?;
        total += n;
        if state == "done" {
            bytes_done = bytes;
        }
        by_state.insert(state, n);
    }
    let g = |k: &str| by_state.get(k).copied().unwrap_or(0);
    Ok(json!({
        "total": total,
        "done": g("done"),
        "skipped": g("skipped"),
        "busy": g("busy"),
        "failed": g("failed"),
        "pending": g("pending"),
        "in_progress": g("in_progress"),
        "rolled_back": g("rolled_back"),
        "rollback_skipped": g("rollback_skipped"),
        "bytes_done": bytes_done,
    }))
}

fn finish(node: &Node, batch_id: &str, fatal: Option<String>, paused: bool) -> AppResult<Value> {
    let now = ts();
    let conn = lock(node);
    let c = op_counts(&conn, batch_id).map_err(db_err)?;
    let n = |k: &str| c[k].as_i64().unwrap_or(0);
    let (done, skipped, busy, failed, pending) = (
        n("done"),
        n("skipped"),
        n("busy"),
        n("failed"),
        n("pending") + n("in_progress"),
    );
    let first_error: String = conn
        .query_row(
            "SELECT error FROM org_ops WHERE batch_id=?1 AND state='failed' AND error<>'' ORDER BY seq LIMIT 1",
            [batch_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_err)?
        .unwrap_or_default();
    let error = match &fatal {
        Some(code) => code.clone(),
        None if failed > 0 => first_error,
        None if busy > 0 => "busy".to_string(),
        None => String::new(),
    };
    let state = if fatal.is_some() || failed > 0 {
        "failed"
    } else if paused || busy + pending > 0 {
        "paused"
    } else {
        "applied"
    };
    let finished_at: Option<i64> = if state == "applied" { Some(now) } else { None };
    conn.execute(
        "UPDATE org_batches SET state=?2, error=?3, finished_at=?4, current_path='', progress_at=?5, \
         ops_done=?6, ops_skipped=?7, ops_failed=?8, ops_busy=?9, bytes_done=?10 WHERE batch_id=?1",
        params![batch_id, state, error, finished_at, now, done, skipped, failed, busy, n("bytes_done")],
    )
    .map_err(db_err)?;
    Ok(json!({
        "batch_id": batch_id,
        "state": state,
        "total": n("total"),
        "done": done,
        "skipped": skipped,
        "busy": busy,
        "failed": failed,
        "pending": pending,
        "bytes_done": n("bytes_done"),
        "error": error,
    }))
}

// ---------- откат (шаг 7) ----------

fn parent_dir(path: &str) -> Option<String> {
    let p = Path::new(path);
    p.parent()
        .filter(|d| !d.as_os_str().is_empty())
        .map(|d| d.to_string_lossy().to_string())
}

/// Пары путей и папки операций пакета в состоянии `op_state` для синхронизации медиатеки.
/// `reverse` — для отката: перенесённый `move` возвращается с `dst_path` на `src_path`.
fn sync_targets(
    node: &Node,
    batch_id: &str,
    op_state: &str,
    reverse: bool,
) -> (Vec<(String, String)>, Vec<String>) {
    let rows: Vec<(String, String, String)> = {
        let conn = lock(node);
        let Ok(mut st) = conn
            .prepare("SELECT kind, src_path, dst_path FROM org_ops WHERE batch_id=?1 AND state=?2")
        else {
            return (Vec::new(), Vec::new());
        };
        let rows = st
            .query_map(params![batch_id, op_state], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .map(|it| it.filter_map(|x| x.ok()).collect::<Vec<_>>())
            .unwrap_or_default();
        rows
    };
    let mut moves = Vec::new();
    let mut dirs: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut add_dir = |p: &str| {
        if let Some(d) = parent_dir(p) {
            if seen.insert(d.clone()) {
                dirs.push(d);
            }
        }
    };
    for (kind, src, dst) in &rows {
        match kind.as_str() {
            "move" if reverse => {
                moves.push((dst.clone(), src.clone()));
                add_dir(src);
                add_dir(dst);
            }
            "move" => {
                moves.push((src.clone(), dst.clone()));
                add_dir(src);
                add_dir(dst);
            }
            "copy" | "quarantine" => {
                add_dir(src);
                add_dir(dst);
            }
            _ => {}
        }
    }
    (moves, dirs)
}

fn os_code(e: &std::io::Error) -> &'static str {
    if e.kind() == std::io::ErrorKind::NotFound {
        "not_found"
    } else if e.kind() == std::io::ErrorKind::AlreadyExists {
        "src_exists"
    } else if io::is_busy(e) {
        "busy"
    } else {
        "io"
    }
}

/// Ожидаемый SHA-256 файла на приёмнике (записан при применении).
fn expected_hash(op: &OpRow) -> &str {
    if !op.dst_sha256.is_empty() {
        op.dst_sha256.as_str()
    } else {
        op.src_sha256.as_str()
    }
}

/// Сверяет SHA-256 файла на приёмнике с записанным в журнал при применении. Хэша в журнале нет — откат такой
/// операции не трогает файл (`no_hash`): без сверки нельзя доказать, что это файл пакета.
fn check_dst_hash(op: &OpRow, dst: &Path) -> Result<(), String> {
    let expect = expected_hash(op);
    if expect.is_empty() {
        return Err("no_hash".into());
    }
    let meta = fs::metadata(io::long_path(dst)).map_err(|e| os_code(&e).to_string())?;
    if !meta.is_file() {
        return Err("changed_after_batch".into());
    }
    match io::hash_file(dst) {
        Ok((h, _)) if h == expect => Ok(()),
        Ok(_) => Err("changed_after_batch".into()),
        Err(e) => Err(e.code().to_string()),
    }
}

/// Оригинал копии на месте и совпадает с копией: только тогда копию можно убрать.
fn check_source_intact(op: &OpRow, guard: &PathGuard, src: &Path) -> Result<(), String> {
    let src = match guard.check_source(src) {
        Ok(p) => p,
        Err(IoError::NotFound(_)) => return Err("source_missing".into()),
        Err(e) => return Err(e.code().to_string()),
    };
    match io::hash_file(&src) {
        Ok((h, _)) if h == expected_hash(op) => Ok(()),
        Ok(_) => Err("source_changed".into()),
        Err(IoError::NotFound(_)) => Err("source_missing".into()),
        Err(e) => Err(e.code().to_string()),
    }
}

/// Убирает файл пакета с приёмника в карантин (откат ничего не удаляет).
fn quarantine_dst(node: &Node, ctx: &RbCtx<'_>, op: &OpRow, dst: &Path) -> Result<(), String> {
    let dst_c = ctx
        .guard
        .check_target(dst)
        .map_err(|e| e.code().to_string())?;
    let root = ctx
        .guard
        .root_of(&dst_c)
        .ok_or_else(|| "not_allowed".to_string())?;
    let qctx = QuarantineCtx {
        db: &node.db,
        batch_id: ctx.batch_id,
        op_id: Some(op.op_id),
        now: ctx.now,
        retention_days: ctx.retention_days,
        reason: io::Q_ROLLBACK,
    };
    io::quarantine_put(&qctx, root, &dst_c, Some(expected_hash(op)))
        .map(|_| ())
        .map_err(|e| e.code().to_string())
}

/// Заменённый пакетом файл уже вернулся на `dst` (откат оборвался после этого шага): значит, копия пакета
/// с приёмника уже убрана — возврат требует свободного места.
fn replaced_already_back(node: &Node, op: &OpRow) -> bool {
    op.conflict == "replace"
        && already_back(node, op.op_id, op.quarantine_id, &op.dst, REPLACED_REASONS)
}

/// Возвращает на `dst` файл, который пакет заменил (он лежит в карантине). Место должно быть свободно.
/// Запись карантина, созданная самим откатом (копия пакета, `reason='rollback'`), за заменённый файл не принимается.
fn restore_replaced(node: &Node, op: &OpRow, now: i64) -> Result<bool, String> {
    if op.conflict != "replace" {
        return Ok(false);
    }
    let Some(qid) = held_entry(node, op.op_id, op.quarantine_id, &op.dst, REPLACED_REASONS) else {
        return Ok(false);
    };
    if io::exists(Path::new(&op.dst)) {
        return Err("replaced_target_busy".into());
    }
    restore_exact(node, qid, now)
        .map(|_| true)
        .map_err(|e| e.code().to_string())
}

struct RbCtx<'a> {
    batch_id: &'a str,
    guard: &'a PathGuard,
    now: i64,
    retention_days: i64,
}

/// Откатывает одну применённую операцию. `Err(код)` — операция остаётся как после пакета (`rollback_skipped`).
/// Повторный вызов безопасен, в том числе после обрыва процесса между действием на диске и записью в журнал:
/// уже сделанные шаги распознаются по диску (копии на приёмнике нет, а оригинал на месте — убрана; оригинал
/// переноса или дубликат уже на прежнем месте, а запись карантина ещё `held` — запись доводится до `restored`;
/// заменённый файл уже вернулся — все шаги операции сделаны).
fn rollback_one(node: &Node, ctx: &RbCtx<'_>, op: &OpRow) -> Result<(), String> {
    let src = PathBuf::from(&op.src);
    let dst = PathBuf::from(&op.dst);
    let now = ctx.now;
    let check = |p: &Path| {
        ctx.guard
            .check_target(p)
            .map(|_| ())
            .map_err(|e| e.code().to_string())
    };
    match op.kind.as_str() {
        "copy" => {
            check(&dst)?;
            if replaced_already_back(node, op) {
                return Ok(());
            }
            if io::exists(&dst) {
                check_dst_hash(op, &dst)?;
                // Копию убираем, только если оригинал на месте и тот же: иначе копия может быть единственной.
                check_source_intact(op, ctx.guard, &src)?;
                quarantine_dst(node, ctx, op, &dst)?;
            }
            restore_replaced(node, op, now).map(|_| ())
        }
        "move" => {
            check(&src)?;
            check(&dst)?;
            if replaced_already_back(node, op) {
                return Ok(());
            }
            let mut orig_q = held_entry(node, op.op_id, op.quarantine_id, &op.src, MOVE_REASONS);
            // Оригинал переноса между томами уже вернулся на место до обрыва, а запись ещё `held`: доводим её до
            // `restored` и дальше идём веткой «оригинал на месте — убрать копию».
            if orig_q.is_some_and(|qid| settle_back(node, qid)) {
                orig_q = None;
            }
            if let Some(qid) = orig_q {
                // Перенос между томами: оригинал в карантине. Сначала вернуть его, и только потом убрать копию.
                let dst_here = io::exists(&dst);
                if dst_here {
                    check_dst_hash(op, &dst)?;
                }
                if io::exists(&src) {
                    return Err("src_exists".into());
                }
                restore_exact(node, qid, now).map_err(|e| e.code().to_string())?;
                if dst_here {
                    quarantine_dst(node, ctx, op, &dst).map_err(|_| "copy_left".to_string())?;
                }
            } else if io::exists(&dst) {
                check_dst_hash(op, &dst)?;
                if io::exists(&src) {
                    // Оригинал уже на месте (перенос между томами оборвался до карантина или откат повторяется):
                    // копию убираем, только если оригинал совпадает с ней.
                    check_source_intact(op, ctx.guard, &src)
                        .map_err(|_| "src_exists".to_string())?;
                    quarantine_dst(node, ctx, op, &dst)?;
                } else {
                    if let Some(parent) = src.parent() {
                        io::ensure_dir(parent).map_err(|e| e.code().to_string())?;
                    }
                    io::rename_noreplace(&dst, &src).map_err(|e| os_code(&e).to_string())?;
                }
            } else if !io::exists(&src) {
                return Err("not_found".into());
            }
            restore_replaced(node, op, now).map(|_| ())
        }
        "quarantine" => {
            check(&src)?;
            let Some(qid) = held_entry(node, op.op_id, op.quarantine_id, &op.src, DUP_REASONS)
            else {
                // Дубликат уже возвращён на место (повтор после обрыва) — шаг сделан.
                if already_back(node, op.op_id, op.quarantine_id, &op.src, DUP_REASONS) {
                    return Ok(());
                }
                return Err("quarantine_missing".into());
            };
            if settle_back(node, qid) {
                return Ok(());
            }
            restore_exact(node, qid, now)
                .map(|_| ())
                .map_err(|e| match e {
                    IoError::Exists(_) => "src_exists".to_string(),
                    other => other.code().to_string(),
                })
        }
        _ => Ok(()),
    }
}

/// Убирает созданные пакетом папки, если после отката они опустели.
fn cleanup_created_dirs(node: &Node, batch_id: &str) {
    let mut dirs: Vec<String> = {
        let conn = lock(node);
        let Ok(mut st) = conn
            .prepare("SELECT path FROM org_dirs_created WHERE batch_id=?1 AND removed_at IS NULL")
        else {
            return;
        };
        let rows = st
            .query_map([batch_id], |r| r.get::<_, String>(0))
            .map(|it| it.filter_map(|x| x.ok()).collect::<Vec<_>>())
            .unwrap_or_default();
        rows
    };
    dirs.sort_by_key(|p| std::cmp::Reverse(Path::new(p).components().count()));
    for d in &dirs {
        let removed =
            fs::remove_dir(io::long_path(Path::new(d))).is_ok() || !io::exists(Path::new(d));
        if removed {
            let _ = lock(node).execute(
                "UPDATE org_dirs_created SET removed_at=?2 WHERE batch_id=?1 AND path=?3",
                params![batch_id, ts(), d],
            );
        }
    }
}

/// Пакет, переведённый в `rolling_back` ([`start_rollback`] → [`run_rollback`]).
pub struct RollbackStarted {
    pub batch_id: String,
    guard: PathGuard,
    retention_days: i64,
}

/// Проверяет пакет и атомарно переводит его в `rolling_back`. Пути проверяются [`PathGuard`] по доступным
/// папкам пакета; операции в недоступных папках (например, отключённая карта памяти) пропускаются.
pub fn start_rollback(node: &Node, batch_id: &str) -> AppResult<RollbackStarted> {
    let (state, roots_json, profile_json): (String, String, String) = {
        let conn = lock(node);
        conn.query_row(
            "SELECT state, roots, profile FROM org_batches WHERE batch_id=?1",
            [batch_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(db_err)?
        .ok_or_else(|| AppError::not_found("Пакет не найден"))?
    };
    if !ROLLBACK_FROM.contains(&state.as_str()) {
        return Err(AppError::conflict(rollback_refusal(&state)));
    }
    let mut roots: Vec<PathBuf> = serde_json::from_str::<Vec<String>>(&roots_json)
        .unwrap_or_default()
        .into_iter()
        .map(PathBuf::from)
        .collect();
    if let Ok(p) = serde_json::from_str::<Profile>(&profile_json) {
        if !p.dest_root.trim().is_empty() {
            roots.push(PathBuf::from(p.dest_root.trim()));
        }
    }
    roots.retain(|r| {
        fs::metadata(io::long_path(r))
            .map(|m| m.is_dir())
            .unwrap_or(false)
    });
    let guard = PathGuard::new(&roots, Some(&node.data_dir)).map_err(|e| {
        AppError::conflict(format!(
            "Папки пакета недоступны, откат сейчас невозможен: {e}"
        ))
    })?;
    let retention_days = quarantine_days(&lock(node));
    let changed = lock(node)
        .execute(
            &format!(
                "UPDATE org_batches SET state='rolling_back', error='', current_path='', rolled_back_at=NULL \
                 WHERE batch_id=?1 AND state IN ({})",
                sql_list(ROLLBACK_FROM)
            ),
            [batch_id],
        )
        .map_err(db_err)?;
    if changed == 0 {
        let now_state: String = lock(node)
            .query_row(
                "SELECT state FROM org_batches WHERE batch_id=?1",
                [batch_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?
            .unwrap_or_default();
        return Err(AppError::conflict(rollback_refusal(&now_state)));
    }
    Ok(RollbackStarted {
        batch_id: batch_id.to_string(),
        guard,
        retention_days,
    })
}

fn rollback_refusal(state: &str) -> &'static str {
    match state {
        "rolled_back" => "Пакет уже откачен",
        "rolling_back" => "Откат уже идёт",
        "applying" => "Пакет ещё применяется",
        "" => "Пакет не найден",
        _ => "Пакет ещё не применялся — откатывать нечего",
    }
}

/// Откатывает применённые операции пакета (шаг 7): копии и перенесённые файлы убираются с приёмника в карантин
/// (копия — только если оригинал на месте и совпадает), перенесённые файлы возвращаются на место (между томами —
/// сначала оригинал из карантина, потом копия в карантин), заменённые файлы и карантин восстанавливаются из
/// `org_quarantine`, опустевшие созданные папки убираются. Файл, изменённый после пакета (SHA-256 не совпал), не
/// трогается: операция становится `rollback_skipped`; повторный откат пробует такие операции снова.
/// Ответ: `{batch_id, state, rolled_back, rollback_skipped, replaced_restored, skipped: [{op_id, kind, src, dst, error}], media}`.
pub fn rollback(node: &Node, batch_id: &str, now: i64) -> AppResult<Value> {
    let started = start_rollback(node, batch_id)?;
    run_rollback(node, &started, now)
}

/// Выполняет откат пакета, уже переведённого в `rolling_back`. Ошибка или паника до итоговой записи
/// оставляет пакет в `rollback_interrupted` (повторный откат продолжает).
pub fn run_rollback(node: &Node, s: &RollbackStarted, now: i64) -> AppResult<Value> {
    let batch_id = s.batch_id.as_str();
    let mut sg = StateGuard::new(node, batch_id, "rolling_back", "rollback_interrupted");
    io::quarantine_recover_db(&node.db, now);
    // Операции, оборвавшиеся посреди применения, сначала разбираются по факту: сделанное откатывается ниже.
    reconcile(node, batch_id, &s.guard, now, s.retention_days)?;
    let ctx = RbCtx {
        batch_id,
        guard: &s.guard,
        now,
        retention_days: s.retention_days,
    };
    let ops = select_ops(
        node,
        batch_id,
        "state IN ('done','rollback_skipped')",
        "seq DESC",
    )?;
    let mut rolled = 0usize;
    let mut last_progress: Option<Instant> = None;
    for op in &ops {
        if last_progress
            .map(|t| t.elapsed() >= PROGRESS_EVERY)
            .unwrap_or(true)
        {
            let _ = lock(node).execute(
                "UPDATE org_batches SET current_path=?2, progress_at=?3 WHERE batch_id=?1",
                params![batch_id, op.dst, ts()],
            );
            last_progress = Some(Instant::now());
        }
        let res = rollback_one(node, &ctx, op);
        let conn = lock(node);
        match res {
            Ok(()) => {
                conn.execute(
                    "UPDATE org_ops SET state='rolled_back', error='', rolled_back_at=?2 WHERE op_id=?1",
                    params![op.op_id, ts()],
                )
                .map_err(db_err)?;
                rolled += 1;
            }
            Err(code) => {
                conn.execute(
                    "UPDATE org_ops SET state='rollback_skipped', error=?2, rolled_back_at=?3 WHERE op_id=?1",
                    params![op.op_id, code, ts()],
                )
                .map_err(db_err)?;
            }
        }
    }
    // Замены, которые не состоялись (операция не выполнена), но заменённый файл остался в карантине. Если вернуть
    // его не удалось (место занято, файл недоступен), откат частичный: операция попадает в `skipped`, а повторный
    // откат пробует снова. Состояние самой операции (`pending`, `failed`, ...) не меняется — оно про применение.
    let mut replaced_restored = 0usize;
    let mut orphan_skipped: Vec<Value> = Vec::new();
    let orphans = select_ops(
        node,
        batch_id,
        "conflict='replace' AND state IN ('pending','busy','failed','skipped')",
        "seq DESC",
    )?;
    for op in &orphans {
        match restore_replaced(node, op, now) {
            Ok(true) => {
                replaced_restored += 1;
                let _ = lock(node).execute(
                    "UPDATE org_ops SET quarantine_id=NULL WHERE op_id=?1",
                    [op.op_id],
                );
            }
            Ok(false) => {}
            Err(code) => orphan_skipped.push(json!({
                "op_id": op.op_id,
                "kind": op.kind,
                "src": op.src,
                "dst": op.dst,
                "error": code,
            })),
        }
    }
    cleanup_created_dirs(node, batch_id);
    // Итог по всему пакету, а не только по этому проходу: оставшиеся `rollback_skipped` делают откат частичным.
    let mut skipped: Vec<Value> = {
        let conn = lock(node);
        let mut st = conn
            .prepare("SELECT op_id, kind, src_path, dst_path, error FROM org_ops WHERE batch_id=?1 AND state='rollback_skipped' ORDER BY seq")
            .map_err(db_err)?;
        let rows = st
            .query_map([batch_id], |r| {
                Ok(json!({
                    "op_id": r.get::<_, i64>(0)?,
                    "kind": r.get::<_, String>(1)?,
                    "src": r.get::<_, String>(2)?,
                    "dst": r.get::<_, String>(3)?,
                    "error": r.get::<_, String>(4)?,
                }))
            })
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        rows
    };
    skipped.extend(orphan_skipped);
    let state = if skipped.is_empty() {
        "rolled_back"
    } else {
        "rollback_partial"
    };
    let first_err = skipped
        .first()
        .and_then(|v| v["error"].as_str())
        .unwrap_or("")
        .to_string();
    {
        let conn = lock(node);
        let c = op_counts(&conn, batch_id).map_err(db_err)?;
        conn.execute(
            "UPDATE org_batches SET state=?2, error=?3, rolled_back_at=?4, current_path='', progress_at=?4, \
             ops_done=?5, bytes_done=?6 WHERE batch_id=?1",
            params![batch_id, state, first_err, ts(), c["done"].as_i64().unwrap_or(0), c["bytes_done"].as_i64().unwrap_or(0)],
        )
        .map_err(db_err)?;
    }
    sg.disarm();
    let (moves, dirs) = sync_targets(node, batch_id, "rolled_back", true);
    let media = super::remap::after_batch(node, &moves, &dirs);
    Ok(json!({
        "batch_id": batch_id,
        "state": state,
        "rolled_back": rolled,
        "rollback_skipped": skipped.len(),
        "replaced_restored": replaced_restored,
        "skipped": skipped,
        "media": media,
    }))
}
