//! API упорядочивания медиатеки: профили, предпросмотр плана, операции плана, применение и откат пакета,
//! журнал, карантин, примеры шаблона. Только взрослый.

use super::dates::Ymd;
use super::io;
use super::plan::{self, Kind, Profile};
use super::profiles;
use super::template::{self, FileCtx};
use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::OptionalExtension;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

/// Размер страницы списка операций.
pub const PAGE_SIZE: i64 = 200;

fn now_secs() -> i64 {
    io::unix_secs(SystemTime::now())
}

fn require_adult(node: &Arc<Node>) -> AppResult<()> {
    if crate::location::current_role(node) != "adult" {
        return Err(AppError::forbidden(
            "Раздел упорядочивания доступен только взрослому профилю",
        ));
    }
    Ok(())
}

fn profile_from(v: Value) -> AppResult<Profile> {
    serde_json::from_value::<Profile>(v)
        .map_err(|e| AppError::bad_request(format!("Профиль заполнен неверно: {e}")))
}

/// Поверх сохранённого профиля накладываются поля из запроса (верхний уровень целиком).
fn overlay(mut base: Value, over: &Value) -> Value {
    if let (Some(b), Some(o)) = (base.as_object_mut(), over.as_object()) {
        for (k, v) in o {
            b.insert(k.clone(), v.clone());
        }
    }
    base
}

fn db_err(e: rusqlite::Error) -> AppError {
    AppError::internal(format!("Ошибка базы данных: {e}"))
}

// ---------------------------------------------------------------- профили

/// GET /api/organizer/profiles → `{profiles: [...]}`. При первом обращении создаются готовые профили.
pub async fn profiles_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    profiles::seed_builtin(&node.db, now_secs());
    let list = profiles::list(&node.db).map_err(db_err)?;
    Ok(Json(
        json!({ "profiles": list.iter().map(|s| s.to_json()).collect::<Vec<_>>() }),
    ))
}

/// GET /api/organizer/profiles/{id}
pub async fn profile_get(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let s = profiles::get(&node.db, &id)
        .map_err(db_err)?
        .ok_or_else(|| AppError::not_found("Профиль не найден"))?;
    Ok(Json(s.to_json()))
}

/// POST /api/organizer/profiles — создать профиль (тело — поля профиля).
pub async fn profile_create(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let p = profile_from(body)?;
    p.validate(false).map_err(AppError::bad_request)?;
    let id = profiles::create(&node.db, &p, now_secs()).map_err(db_err)?;
    let s = profiles::get(&node.db, &id)
        .map_err(db_err)?
        .ok_or_else(|| AppError::internal("Профиль не сохранился"))?;
    Ok(Json(s.to_json()))
}

/// PUT /api/organizer/profiles/{id} — изменить поля (переданные поля заменяют сохранённые, остальные остаются).
pub async fn profile_update(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let cur = profiles::get(&node.db, &id)
        .map_err(db_err)?
        .ok_or_else(|| AppError::not_found("Профиль не найден"))?;
    let merged = overlay(
        serde_json::to_value(&cur.profile).unwrap_or(Value::Null),
        &body,
    );
    let p = profile_from(merged)?;
    p.validate(false).map_err(AppError::bad_request)?;
    profiles::update(&node.db, &id, &p, cur.builtin, now_secs()).map_err(db_err)?;
    let s = profiles::get(&node.db, &id)
        .map_err(db_err)?
        .ok_or_else(|| AppError::not_found("Профиль не найден"))?;
    Ok(Json(s.to_json()))
}

/// DELETE /api/organizer/profiles/{id}
pub async fn profile_delete(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    if !profiles::delete(&node.db, &id).map_err(db_err)? {
        return Err(AppError::not_found("Профиль не найден"));
    }
    Ok(Json(json!({ "ok": true })))
}

// ---------------------------------------------------------------- предпросмотр

/// Что сейчас выполняется на узле (одна задача на каталог данных): построение плана, применение, откат,
/// возврат или очистка карантина, восстановление базы из резервной копии. Все они взаимно исключают друг друга:
/// журнал упорядочивания и записи карантина живут в той же базе, которую подменяет восстановление.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    Preview,
    Apply,
    Rollback,
    /// Возврат файла из карантина или очистка карантина по сроку.
    Quarantine,
    /// Восстановление базы из резервной копии ([`crate::backup::restore_backup`]).
    DbRestore,
}

impl Job {
    fn as_str(self) -> &'static str {
        match self {
            Job::Preview => "preview",
            Job::Apply => "apply",
            Job::Rollback => "rollback",
            Job::Quarantine => "quarantine",
            Job::DbRestore => "db_restore",
        }
    }
}

struct RunEntry {
    job: Job,
    batch: Option<String>,
    flag: Arc<AtomicBool>,
}

static RUNNING: OnceLock<Mutex<HashMap<PathBuf, RunEntry>>> = OnceLock::new();

fn running() -> &'static Mutex<HashMap<PathBuf, RunEntry>> {
    RUNNING.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Одновременно выполняется одна задача упорядочивания на узел; освобождается при завершении, даже если запрос
/// оборвался (фоновая задача держит её до конца).
pub struct RunGuard {
    key: PathBuf,
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        if let Ok(mut m) = running().lock() {
            m.remove(&self.key);
        }
    }
}

fn begin_run(key: PathBuf, job: Job, batch: Option<&str>) -> Option<(RunGuard, Arc<AtomicBool>)> {
    let mut m = running().lock().ok()?;
    if m.contains_key(&key) {
        return None;
    }
    let flag = Arc::new(AtomicBool::new(false));
    m.insert(
        key.clone(),
        RunEntry {
            job,
            batch: batch.map(str::to_string),
            flag: Arc::clone(&flag),
        },
    );
    Some((RunGuard { key }, flag))
}

/// Идёт ли на узле построение плана, применение, откат или работа с карантином.
pub fn busy(data_dir: &std::path::Path) -> bool {
    running()
        .lock()
        .map(|m| m.contains_key(data_dir))
        .unwrap_or(false)
}

/// Занять узел задачей `job` вне маршрутов упорядочивания (восстановление базы из копии). `None` — уже идёт
/// другая задача. Освобождается при удалении возвращённого значения.
pub fn try_begin(data_dir: &std::path::Path, job: Job) -> Option<RunGuard> {
    begin_run(data_dir.to_path_buf(), job, None).map(|(g, _)| g)
}

/// Тестовый хук: вызывается после каждой операции фонового или обычного применения через API на узле с этим
/// каталогом данных (детерминированная пауза посреди пакета в тестах). Действует только в отладочной сборке или
/// со свойством `test-hooks`; в релизной сборке без него не читается.
pub type ApplyHook = Arc<dyn Fn(i64) + Send + Sync>;

static APPLY_HOOKS: OnceLock<Mutex<HashMap<PathBuf, ApplyHook>>> = OnceLock::new();

/// Действуют ли тестовые хуки в этой сборке.
pub const TEST_HOOKS: bool = cfg!(any(debug_assertions, feature = "test-hooks"));

/// Ставит (или снимает при `None`) тестовый хук применения для узла с каталогом `data_dir`.
pub fn set_apply_hook(data_dir: &std::path::Path, hook: Option<ApplyHook>) {
    let mut m = APPLY_HOOKS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    match hook {
        Some(h) => {
            m.insert(data_dir.to_path_buf(), h);
        }
        None => {
            m.remove(data_dir);
        }
    }
}

fn apply_hook(data_dir: &std::path::Path) -> Option<ApplyHook> {
    if !TEST_HOOKS {
        return None;
    }
    APPLY_HOOKS.get()?.lock().ok()?.get(data_dir).cloned()
}

/// Задача, выполняющаяся для пакета `batch_id`: вид и запрошена ли пауза.
fn running_for(data_dir: &std::path::Path, batch_id: &str) -> Option<(Job, bool)> {
    let m = running().lock().ok()?;
    let e = m.get(data_dir)?;
    (e.batch.as_deref() == Some(batch_id)).then(|| (e.job, e.flag.load(Ordering::Relaxed)))
}

/// Ставит флаг остановки задаче вида `job` (и пакета `batch_id`, если задан). Возвращает, нашлась ли такая задача.
fn signal(data_dir: &std::path::Path, job: Job, batch_id: Option<&str>) -> bool {
    let Ok(m) = running().lock() else {
        return false;
    };
    match m.get(data_dir) {
        Some(e) if e.job == job && (batch_id.is_none() || e.batch.as_deref() == batch_id) => {
            e.flag.store(true, Ordering::Relaxed);
            true
        }
        _ => false,
    }
}

fn resolve_preview(node: &Arc<Node>, body: Value) -> AppResult<(Profile, Option<String>)> {
    let inner = match body.get("profile") {
        Some(p) if p.is_object() => p.clone(),
        _ => body.clone(),
    };
    let pid = body["profile_id"]
        .as_str()
        .or_else(|| inner["profile_id"].as_str())
        .map(|s| s.to_string());
    let value = match &pid {
        Some(id) => {
            let s = profiles::get(&node.db, id)
                .map_err(db_err)?
                .ok_or_else(|| AppError::not_found("Профиль не найден"))?;
            overlay(
                serde_json::to_value(&s.profile).unwrap_or(Value::Null),
                &inner,
            )
        }
        None => inner,
    };
    Ok((profile_from(value)?, pid))
}

/// POST /api/organizer/preview — построить план. Тело: поля профиля (или `{profile_id, ...поля для замены}`).
/// Ответ: `{batch_id, summary: {total, move, copy, skip, quarantine, conflicts, duplicates, warnings, bytes, ...}}`.
/// Файлы не меняются.
pub async fn preview(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let (profile, pid) = resolve_preview(&node, body)?;
    profile.validate(true).map_err(AppError::bad_request)?;
    let Some((guard, cancel)) = begin_run(node.data_dir.clone(), Job::Preview, None) else {
        return Err(AppError::conflict("План уже строится, идёт применение, откат, работа с карантином или восстановление базы. Дождитесь завершения"));
    };
    let n2 = Arc::clone(&node);
    let now = now_secs();
    let res = tokio::task::spawn_blocking(move || {
        let _g = guard;
        plan::build_and_store(&n2, &profile, pid.as_deref(), now, &cancel)
    })
    .await
    .map_err(|_| AppError::internal("Построение плана прервано"))??;
    Ok(Json(
        json!({ "batch_id": res.batch_id, "summary": res.summary }),
    ))
}

/// POST /api/organizer/preview/cancel — остановить построение плана (применение и откат не затрагивает).
pub async fn preview_cancel(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let was = signal(&node.data_dir, Job::Preview, None);
    Ok(Json(json!({ "cancelled": was })))
}

// ---------------------------------------------------------------- пакеты

fn parse_json(s: &str) -> Value {
    serde_json::from_str(s).unwrap_or(Value::Null)
}

/// GET /api/organizer/batches/{id} — пакет, сводка и живой прогресс.
/// `progress` — счётчики операций по состояниям прямо из журнала (обновляются после каждой операции):
/// `{total, done, skipped, busy, failed, pending, in_progress, rolled_back, rollback_skipped, bytes_done}`;
/// `running` — для пакета сейчас выполняется задача (`job`: `apply` | `rollback`), `pause_requested` — пауза
/// запрошена и наступит после текущей операции; `current_path` — файл, над которым идёт работа (может отставать
/// на доли секунды); `error` — причина остановки (`interrupted` — обрыв процесса, `busy` — заняты файлы и т. п.).
pub async fn batch_get(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let (row, progress) = {
        let conn = node.db.lock().expect("db lock");
        let row = conn
            .query_row(
                "SELECT state, mode, roots, ops_total, bytes_total, profile, summary, created_at, error, current_path, \
                 started_at, finished_at, rolled_back_at, progress_at FROM org_batches WHERE batch_id=?1",
                [&id],
                |r| {
                    Ok(json!({
                        "state": r.get::<_, String>(0)?,
                        "mode": r.get::<_, String>(1)?,
                        "sources": parse_json(&r.get::<_, String>(2)?),
                        "ops_total": r.get::<_, i64>(3)?,
                        "bytes_total": r.get::<_, i64>(4)?,
                        "profile": parse_json(&r.get::<_, String>(5)?),
                        "summary": parse_json(&r.get::<_, String>(6)?),
                        "created_at": r.get::<_, i64>(7)?,
                        "error": r.get::<_, String>(8)?,
                        "current_path": r.get::<_, String>(9)?,
                        "started_at": r.get::<_, Option<i64>>(10)?,
                        "finished_at": r.get::<_, Option<i64>>(11)?,
                        "rolled_back_at": r.get::<_, Option<i64>>(12)?,
                        "progress_at": r.get::<_, Option<i64>>(13)?,
                    }))
                },
            )
            .optional()
            .map_err(db_err)?;
        let progress = match &row {
            Some(_) => Some(super::apply::op_counts(&conn, &id).map_err(db_err)?),
            None => None,
        };
        (row, progress)
    };
    let (Some(mut out), Some(progress)) = (row, progress) else {
        return Err(AppError::not_found("План не найден"));
    };
    let run = running_for(&node.data_dir, &id);
    let n = |k: &str| progress[k].as_i64().unwrap_or(0);
    out["batch_id"] = json!(id);
    out["ops_done"] = json!(n("done"));
    out["ops_skipped"] = json!(n("skipped"));
    out["ops_failed"] = json!(n("failed"));
    out["ops_busy"] = json!(n("busy"));
    out["ops_pending"] = json!(n("pending") + n("in_progress"));
    out["bytes_done"] = json!(n("bytes_done"));
    out["running"] = json!(run.is_some());
    out["job"] = json!(run.map(|(j, _)| j.as_str()));
    out["pause_requested"] = json!(run.map(|(_, p)| p).unwrap_or(false));
    out["progress"] = progress;
    Ok(Json(out))
}

/// DELETE /api/organizer/batches/{id} — убрать неподтверждённый план. Проверка состояния и удаление — одна
/// транзакция: если пакет успел начать применяться, ответ 409 и журнал цел.
pub async fn batch_discard(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    if plan::discard(&node.db, &id) {
        return Ok(Json(json!({ "ok": true })));
    }
    let state: Option<String> = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT state FROM org_batches WHERE batch_id=?1",
            [&id],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_err)?
    };
    match state {
        None => Err(AppError::not_found("План не найден")),
        Some(_) => Err(AppError::conflict(
            "Этот пакет уже подтверждён или выполнялся, его нельзя удалить",
        )),
    }
}

/// Тело `apply`/`resume`/`rollback`: необязательные поля. Пустое тело или `{}` — как раньше.
#[derive(Deserialize, Default)]
struct RunBody {
    /// Число операций, которое видел владелец в предпросмотре (всего или действий); не совпало — 409.
    confirm_ops: Option<i64>,
    /// Выполнять в фоне: ответ 202 сразу, прогресс — `GET /api/organizer/batches/{id}`.
    #[serde(default)]
    background: bool,
}

fn run_body(bytes: &[u8]) -> AppResult<RunBody> {
    if bytes.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(RunBody::default());
    }
    serde_json::from_slice::<RunBody>(bytes)
        .map_err(|e| AppError::bad_request(format!("Тело запроса заполнено неверно: {e}")))
}

fn accepted(batch_id: &str, state: &str, job: Job, total: Option<i64>) -> Response {
    (
        StatusCode::ACCEPTED,
        Json(json!({ "batch_id": batch_id, "state": state, "background": true, "job": job.as_str(), "total": total })),
    )
        .into_response()
}

/// POST /api/organizer/batches/{id}/apply (и `/resume`) — применить пакет или продолжить после паузы, сбоя или
/// обрыва процесса. Тело (необязательно): `{confirm_ops?: N, background?: bool}`.
/// Без `background`: ждёт конца, ответ 200 `{batch_id, state, total, done, skipped, busy, failed, pending,
/// bytes_done, error, media}`. С `background: true`: ответ 202 `{batch_id, state: "applying", background: true,
/// job: "apply", total}` сразу после проверки, прогресс и итог — `GET /api/organizer/batches/{id}`.
pub async fn batch_apply(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> AppResult<Response> {
    require_adult(&node)?;
    let body = run_body(&body)?;
    let Some((guard, cancel)) = begin_run(node.data_dir.clone(), Job::Apply, Some(&id)) else {
        return Err(AppError::conflict("Уже идёт построение плана, применение или откат пакета, работа с карантином или восстановление базы. Дождитесь завершения"));
    };
    let now = now_secs();
    let n2 = Arc::clone(&node);
    let id2 = id.clone();
    // Проверка, перевод в `applying` и выполнение — одна задача: если запрос оборвётся после старта,
    // пакет всё равно доведётся до итога (а не останется «выполняется» без исполнителя).
    let (tx, rx) = tokio::sync::oneshot::channel::<AppResult<i64>>();
    let task = tokio::task::spawn_blocking(move || {
        let _g = guard;
        let started = match super::apply::start_apply(&n2, &id2, now, body.confirm_ops) {
            Ok(s) => {
                let _ = tx.send(Ok(s.ops_total));
                s
            }
            Err(e) => {
                let _ = tx.send(Err(e));
                return None;
            }
        };
        let hook = apply_hook(&n2.data_dir);
        let opts = super::apply::ApplyOptions {
            after_op: hook.as_ref().map(|h| h.as_ref() as &dyn Fn(i64)),
            ..Default::default()
        };
        let res = super::apply::run_apply(&n2, &started, now, &cancel, &opts);
        if let Err(e) = &res {
            crate::applog::important(
                &n2,
                "warn",
                "organizer",
                "Применение пакета прервано ошибкой",
                &e.message,
            );
        }
        Some(res)
    });
    let total = rx
        .await
        .map_err(|_| AppError::internal("Применение пакета прервано"))??;
    if body.background {
        return Ok(accepted(&id, "applying", Job::Apply, Some(total)));
    }
    let res = task
        .await
        .ok()
        .flatten()
        .ok_or_else(|| AppError::internal("Применение пакета прервано"))??;
    Ok(Json(res).into_response())
}

/// POST /api/organizer/batches/{id}/pause — остановить применение этого пакета после текущей операции.
/// `{paused: false}`, если этот пакет сейчас не применяется (построение плана и другие пакеты не затрагиваются).
pub async fn batch_pause(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let was = signal(&node.data_dir, Job::Apply, Some(&id));
    Ok(Json(json!({ "paused": was })))
}

/// POST /api/organizer/batches/{id}/cancel — отменить ещё не начатый план (условный переход `planned → cancelled`:
/// если пакет успел начать применяться, ответ 409).
pub async fn batch_cancel(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let changed = {
        let conn = node.db.lock().expect("db lock");
        conn.execute(
            "UPDATE org_batches SET state='cancelled', finished_at=?2 WHERE batch_id=?1 AND state='planned'",
            rusqlite::params![id, now_secs()],
        )
        .map_err(db_err)?
    };
    if changed == 0 {
        let state: Option<String> = {
            let conn = node.db.lock().expect("db lock");
            conn.query_row(
                "SELECT state FROM org_batches WHERE batch_id=?1",
                [&id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?
        };
        return match state.as_deref() {
            None => Err(AppError::not_found("План не найден")),
            Some(s) => Err(AppError::conflict(format!(
                "Отменить можно только ещё не начатый план (состояние: {s})"
            ))),
        };
    }
    Ok(Json(json!({ "ok": true, "state": "cancelled" })))
}

/// POST /api/organizer/batches/{id}/rollback — откатить пакет по журналу `org_ops` (повторный вызов после
/// `rollback_partial`/`rollback_interrupted` пробует оставшееся). Тело (необязательно): `{background?: bool}`.
/// Без `background`: ответ 200 `{batch_id, state, rolled_back, rollback_skipped, replaced_restored, skipped: [...],
/// media}`; с `background: true` — 202 `{batch_id, state: "rolling_back", background: true, job: "rollback"}`.
pub async fn batch_rollback(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> AppResult<Response> {
    require_adult(&node)?;
    let body = run_body(&body)?;
    let Some((guard, _cancel)) = begin_run(node.data_dir.clone(), Job::Rollback, Some(&id)) else {
        return Err(AppError::conflict("Уже идёт построение плана, применение или откат пакета, работа с карантином или восстановление базы. Дождитесь завершения"));
    };
    let now = now_secs();
    let n2 = Arc::clone(&node);
    let id2 = id.clone();
    let (tx, rx) = tokio::sync::oneshot::channel::<AppResult<()>>();
    let task = tokio::task::spawn_blocking(move || {
        let _g = guard;
        let started = match super::apply::start_rollback(&n2, &id2) {
            Ok(s) => {
                let _ = tx.send(Ok(()));
                s
            }
            Err(e) => {
                let _ = tx.send(Err(e));
                return None;
            }
        };
        let res = super::apply::run_rollback(&n2, &started, now);
        if let Err(e) = &res {
            crate::applog::important(
                &n2,
                "warn",
                "organizer",
                "Откат пакета прерван ошибкой",
                &e.message,
            );
        }
        Some(res)
    });
    rx.await
        .map_err(|_| AppError::internal("Откат пакета прерван"))??;
    if body.background {
        return Ok(accepted(&id, "rolling_back", Job::Rollback, None));
    }
    let res = task
        .await
        .ok()
        .flatten()
        .ok_or_else(|| AppError::internal("Откат пакета прерван"))??;
    Ok(Json(res).into_response())
}

#[derive(Deserialize)]
pub struct LimitQuery {
    pub limit: Option<i64>,
}

/// GET /api/organizer/journal?limit=100 — журнал пакетов: что применялось и что откачено.
pub async fn journal(
    State(node): State<Arc<Node>>,
    Query(q): Query<LimitQuery>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let conn = node.db.lock().expect("db lock");
    let mut st = conn
        .prepare(
            "SELECT batch_id, profile_id, state, mode, ops_total, ops_done, ops_skipped, ops_failed, bytes_total, bytes_done, \
             error, created_at, confirmed_at, started_at, finished_at, rolled_back_at \
             FROM org_batches ORDER BY created_at DESC, batch_id DESC LIMIT ?1",
        )
        .map_err(db_err)?;
    let rows = st
        .query_map([limit], |r| {
            Ok(json!({
                "batch_id": r.get::<_, String>(0)?,
                "profile_id": r.get::<_, Option<String>>(1)?,
                "state": r.get::<_, String>(2)?,
                "mode": r.get::<_, String>(3)?,
                "ops_total": r.get::<_, i64>(4)?,
                "ops_done": r.get::<_, i64>(5)?,
                "ops_skipped": r.get::<_, i64>(6)?,
                "ops_failed": r.get::<_, i64>(7)?,
                "bytes_total": r.get::<_, i64>(8)?,
                "bytes_done": r.get::<_, i64>(9)?,
                "error": r.get::<_, String>(10)?,
                "created_at": r.get::<_, i64>(11)?,
                "confirmed_at": r.get::<_, Option<i64>>(12)?,
                "started_at": r.get::<_, Option<i64>>(13)?,
                "finished_at": r.get::<_, Option<i64>>(14)?,
                "rolled_back_at": r.get::<_, Option<i64>>(15)?,
            }))
        })
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok(Json(json!({ "batches": rows })))
}

/// GET /api/organizer/quarantine — содержимое карантина: что ждёт возврата или очистки по сроку.
pub async fn quarantine_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let conn = node.db.lock().expect("db lock");
    let mut st = conn
        .prepare(
            "SELECT quarantine_id, batch_id, op_id, original_path, quarantine_path, size, sha256, state, \
             created_at, expires_at, restored_at, restored_path, purged_at, error \
             FROM org_quarantine ORDER BY quarantine_id DESC LIMIT 500",
        )
        .map_err(db_err)?;
    let rows = st
        .query_map([], |r| {
            Ok(json!({
                "quarantine_id": r.get::<_, i64>(0)?,
                "batch_id": r.get::<_, String>(1)?,
                "op_id": r.get::<_, Option<i64>>(2)?,
                "original_path": r.get::<_, String>(3)?,
                "quarantine_path": r.get::<_, String>(4)?,
                "size": r.get::<_, i64>(5)?,
                "sha256": r.get::<_, String>(6)?,
                "state": r.get::<_, String>(7)?,
                "created_at": r.get::<_, i64>(8)?,
                "expires_at": r.get::<_, i64>(9)?,
                "restored_at": r.get::<_, Option<i64>>(10)?,
                "restored_path": r.get::<_, String>(11)?,
                "purged_at": r.get::<_, Option<i64>>(12)?,
                "error": r.get::<_, String>(13)?,
            }))
        })
        .map_err(db_err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(db_err)?;
    Ok(Json(json!({ "items": rows })))
}

fn io_to_app(e: io::IoError) -> AppError {
    match e {
        io::IoError::NotFound(p) if p.to_string_lossy().starts_with("quarantine #") => {
            AppError::not_found("Запись карантина не найдена")
        }
        io::IoError::NotFound(p) => AppError::conflict(format!(
            "Вернуть нельзя: нет файла или папки {}",
            p.display()
        )),
        io::IoError::NotAllowed { reason, .. } => {
            AppError::conflict(format!("Вернуть нельзя: {reason}"))
        }
        other => AppError::conflict(format!("Не удалось вернуть файл: {other}")),
    }
}

fn parent_of(path: &std::path::Path) -> Vec<String> {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| vec![p.to_string_lossy().to_string()])
        .unwrap_or_default()
}

/// Занять узел работой с карантином: не одновременно с применением, откатом и восстановлением базы из копии.
fn begin_quarantine(node: &Node) -> AppResult<RunGuard> {
    try_begin(&node.data_dir, Job::Quarantine).ok_or_else(|| {
        AppError::conflict("Идёт упорядочивание файлов, работа с карантином или восстановление базы. Дождитесь завершения и повторите")
    })
}

/// POST /api/organizer/quarantine/purge — удалить из карантина файлы с истёкшим сроком хранения.
/// 409, пока идёт применение, откат, другой возврат или восстановление базы из копии.
pub async fn quarantine_purge(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let guard = begin_quarantine(&node)?;
    let now = now_secs();
    let rep = tokio::task::spawn_blocking(move || {
        let _g = guard;
        io::quarantine_purge_expired(&node.db, now)
    })
    .await
    .map_err(|_| AppError::internal("Очистка карантина прервана"))?
    .map_err(io_to_app)?;
    let failed: Vec<Value> = rep
        .failed
        .iter()
        .map(|(id, e)| json!({ "quarantine_id": id, "error": e }))
        .collect();
    Ok(Json(
        json!({ "purged": rep.purged, "bytes": rep.bytes, "failed": failed }),
    ))
}

/// POST /api/organizer/quarantine/{id}/restore — вернуть файл из карантина на прежнее место.
/// 409, пока идёт применение, откат, очистка карантина или восстановление базы из копии.
pub async fn quarantine_restore(
    State(node): State<Arc<Node>>,
    Path(id): Path<i64>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let guard = begin_quarantine(&node)?;
    let n2 = Arc::clone(&node);
    let now = now_secs();
    let restored = tokio::task::spawn_blocking(move || {
        let _g = guard;
        io::quarantine_restore_with(
            &n2.db,
            id,
            now,
            io::RestoreOpts {
                data_dir: Some(&n2.data_dir),
                exact: false,
            },
        )
    })
    .await
    .map_err(|_| AppError::internal("Возврат из карантина прерван"))?
    .map_err(io_to_app)?;
    let media = super::remap::after_batch(&node, &[], &parent_of(&restored));
    Ok(Json(
        json!({ "restored_path": restored.to_string_lossy(), "media": media }),
    ))
}

#[derive(Deserialize)]
pub struct OpsQuery {
    pub page: Option<i64>,
    pub filter: Option<String>,
}

/// GET /api/organizer/batches/{id}/ops?page=1&filter=all|conflicts|warnings|duplicates|skipped
/// Страницы по 200 операций, нумерация с 1.
pub async fn batch_ops(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
    Query(q): Query<OpsQuery>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let filter = q.filter.as_deref().unwrap_or("all");
    let cond = match filter {
        "all" | "" => "1=1",
        "conflicts" => "conflict<>''",
        "warnings" => "warnings<>''",
        "duplicates" => "dup_of<>''",
        "skipped" => "kind='skip'",
        other => {
            return Err(AppError::bad_request(format!(
                "Неизвестный фильтр «{other}». Допустимо: all, conflicts, warnings, duplicates, skipped"
            )))
        }
    };
    let page = q.page.unwrap_or(1).max(1);
    let (state, total, rows) = {
        let conn = node.db.lock().expect("db lock");
        let state: Option<String> = conn
            .query_row(
                "SELECT state FROM org_batches WHERE batch_id=?1",
                [&id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        let Some(state) = state else {
            return Err(AppError::not_found("План не найден"));
        };
        let total: i64 = conn
            .query_row(
                &format!("SELECT COUNT(*) FROM org_ops WHERE batch_id=?1 AND {cond}"),
                [&id],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        let mut st = conn
            .prepare(&format!(
                "SELECT seq, kind, src_path, dst_path, state, conflict, size, warnings, dup_of, meta, src_mtime
                 FROM org_ops WHERE batch_id=?1 AND {cond} ORDER BY seq LIMIT ?2 OFFSET ?3"
            ))
            .map_err(db_err)?;
        let rows = st
            .query_map(
                rusqlite::params![id, PAGE_SIZE, (page - 1) * PAGE_SIZE],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, i64>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, String>(8)?,
                        r.get::<_, String>(9)?,
                        r.get::<_, Option<i64>>(10)?,
                    ))
                },
            )
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        (state, total, rows)
    };
    let ops: Vec<Value> = rows
        .into_iter()
        .map(
            |(seq, kind, src, dst, st, conflict, size, warnings, dup_of, meta, mtime)| {
                let m = parse_json(&meta);
                let reason = m["reason"].as_str().unwrap_or("").to_string();
                let warns: Vec<Value> = warnings
                    .split(',')
                    .filter(|w| !w.is_empty())
                    .map(|w| json!({ "code": w, "text": plan::warning_text(w) }))
                    .collect();
                json!({
                    "seq": seq,
                    "kind": kind,
                    "src": src,
                    "dst": dst,
                    "state": st,
                    "size": size,
                    "mtime": mtime,
                    "conflict": conflict,
                    "conflict_text": plan::conflict_text(&conflict),
                    "reason": reason,
                    "reason_text": plan::reason_text(&reason),
                    "dup_of": dup_of,
                    "warnings": warns,
                    "date": m["date"],
                    "date_source": m["date_source"],
                    "media": m["media"],
                })
            },
        )
        .collect();
    Ok(Json(json!({
        "batch_id": id,
        "state": state,
        "filter": if filter.is_empty() { "all" } else { filter },
        "page": page,
        "page_size": PAGE_SIZE,
        "total": total,
        "pages": (total + PAGE_SIZE - 1) / PAGE_SIZE,
        "ops": ops,
    })))
}

// ---------------------------------------------------------------- примеры шаблона

#[derive(Deserialize)]
pub struct ExamplesQuery {
    pub template: Option<String>,
}

fn sample_files() -> Vec<(&'static str, Kind, &'static str, FileCtx, &'static str)> {
    let mk = |kind: Kind,
              d: (i32, u32, u32),
              artist: &str,
              album: &str,
              track: Option<u32>,
              name: &str,
              ext: &str| FileCtx {
        date: Ymd::new(d.0, d.1, d.2),
        artist: artist.into(),
        album: album.into(),
        track,
        kind: kind.title_ru().into(),
        project: "Проект".into(),
        name: name.into(),
        ext: ext.into(),
    };
    vec![
        (
            "music",
            Kind::Music,
            "Bohemian Rhapsody.mp3",
            mk(
                Kind::Music,
                (1975, 10, 31),
                "Queen",
                "A Night at the Opera",
                Some(11),
                "Bohemian Rhapsody",
                "mp3",
            ),
            "Queen, альбом «A Night at the Opera», 1975-10-31",
        ),
        (
            "photo",
            Kind::Photo,
            "IMG_20240315_101500.jpg",
            mk(
                Kind::Photo,
                (2024, 3, 15),
                "",
                "",
                None,
                "IMG_20240315_101500",
                "jpg",
            ),
            "Фото, снято 2024-03-15",
        ),
        (
            "video",
            Kind::Video,
            "VID_20230702_190000.mp4",
            mk(
                Kind::Video,
                (2023, 7, 2),
                "",
                "",
                None,
                "VID_20230702_190000",
                "mp4",
            ),
            "Видео, снято 2023-07-02",
        ),
    ]
}

/// GET /api/organizer/templates/examples?template=... — живой пример шаблона на трёх файлах и список переменных.
/// Ошибка в шаблоне не даёт ошибку запроса: `valid=false` и `error: {position, message}` (для подсказки в редакторе).
pub async fn template_examples(
    State(node): State<Arc<Node>>,
    Query(q): Query<ExamplesQuery>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let src = q.template.unwrap_or_default();
    let variables: Vec<Value> = template::VARIABLES
        .iter()
        .map(|(_, ru, en, d)| json!({ "name": format!("{{{ru}}}"), "alias": format!("{{{en}}}"), "description": d }))
        .collect();
    match template::parse(&src) {
        Err(e) => Ok(Json(json!({
            "template": src,
            "valid": false,
            "error": { "position": e.pos, "message": e.to_string() },
            "examples": [],
            "variables": variables,
        }))),
        Ok(t) => {
            let info = t.info();
            let examples: Vec<Value> = sample_files()
                .into_iter()
                .map(|(kind, _, file, ctx, details)| {
                    let r = template::render(&t, &ctx);
                    let empty: Vec<&str> = r.empty_vars.iter().map(|v| v.name_ru()).collect();
                    json!({
                        "kind": kind,
                        "source": file,
                        "details": details,
                        "result": r.rel_path(&io::sanitize_segment(file)),
                        "empty_variables": empty,
                    })
                })
                .collect();
            Ok(Json(json!({
                "template": src,
                "valid": true,
                "info": { "uses_date": info.uses_date, "uses_tags": info.uses_tags, "has_filename": info.has_filename },
                "examples": examples,
                "variables": variables,
            })))
        }
    }
}
