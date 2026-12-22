//! API упорядочивания медиатеки: профили, предпросмотр плана, операции плана, примеры шаблона.
//! Только взрослый. Применения плана пока нет: маршрут `apply` отвечает 501.

use super::dates::Ymd;
use super::io;
use super::plan::{self, Kind, Profile};
use super::profiles;
use super::template::{self, FileCtx};
use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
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
        return Err(AppError::forbidden("Раздел упорядочивания доступен только взрослому профилю"));
    }
    Ok(())
}

fn profile_from(v: Value) -> AppResult<Profile> {
    serde_json::from_value::<Profile>(v).map_err(|e| AppError::bad_request(format!("Профиль заполнен неверно: {e}")))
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
    Ok(Json(json!({ "profiles": list.iter().map(|s| s.to_json()).collect::<Vec<_>>() })))
}

/// GET /api/organizer/profiles/{id}
pub async fn profile_get(State(node): State<Arc<Node>>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let s = profiles::get(&node.db, &id).map_err(db_err)?.ok_or_else(|| AppError::not_found("Профиль не найден"))?;
    Ok(Json(s.to_json()))
}

/// POST /api/organizer/profiles — создать профиль (тело — поля профиля).
pub async fn profile_create(State(node): State<Arc<Node>>, Json(body): Json<Value>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let p = profile_from(body)?;
    p.validate(false).map_err(AppError::bad_request)?;
    let id = profiles::create(&node.db, &p, now_secs()).map_err(db_err)?;
    let s = profiles::get(&node.db, &id).map_err(db_err)?.ok_or_else(|| AppError::internal("Профиль не сохранился"))?;
    Ok(Json(s.to_json()))
}

/// PUT /api/organizer/profiles/{id} — изменить поля (переданные поля заменяют сохранённые, остальные остаются).
pub async fn profile_update(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let cur = profiles::get(&node.db, &id).map_err(db_err)?.ok_or_else(|| AppError::not_found("Профиль не найден"))?;
    let merged = overlay(serde_json::to_value(&cur.profile).unwrap_or(Value::Null), &body);
    let p = profile_from(merged)?;
    p.validate(false).map_err(AppError::bad_request)?;
    profiles::update(&node.db, &id, &p, cur.builtin, now_secs()).map_err(db_err)?;
    let s = profiles::get(&node.db, &id).map_err(db_err)?.ok_or_else(|| AppError::not_found("Профиль не найден"))?;
    Ok(Json(s.to_json()))
}

/// DELETE /api/organizer/profiles/{id}
pub async fn profile_delete(State(node): State<Arc<Node>>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    if !profiles::delete(&node.db, &id).map_err(db_err)? {
        return Err(AppError::not_found("Профиль не найден"));
    }
    Ok(Json(json!({ "ok": true })))
}

// ---------------------------------------------------------------- предпросмотр

static RUNNING: OnceLock<Mutex<HashMap<PathBuf, Arc<AtomicBool>>>> = OnceLock::new();

fn running() -> &'static Mutex<HashMap<PathBuf, Arc<AtomicBool>>> {
    RUNNING.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Одновременно строится один план на узел; освобождается при завершении, даже если запрос оборвался.
struct RunGuard {
    key: PathBuf,
}

impl Drop for RunGuard {
    fn drop(&mut self) {
        if let Ok(mut m) = running().lock() {
            m.remove(&self.key);
        }
    }
}

fn begin_run(key: PathBuf) -> Option<(RunGuard, Arc<AtomicBool>)> {
    let mut m = running().lock().ok()?;
    if m.contains_key(&key) {
        return None;
    }
    let flag = Arc::new(AtomicBool::new(false));
    m.insert(key.clone(), Arc::clone(&flag));
    Some((RunGuard { key }, flag))
}

fn resolve_preview(node: &Arc<Node>, body: Value) -> AppResult<(Profile, Option<String>)> {
    let inner = match body.get("profile") {
        Some(p) if p.is_object() => p.clone(),
        _ => body.clone(),
    };
    let pid = body["profile_id"].as_str().or_else(|| inner["profile_id"].as_str()).map(|s| s.to_string());
    let value = match &pid {
        Some(id) => {
            let s = profiles::get(&node.db, id).map_err(db_err)?.ok_or_else(|| AppError::not_found("Профиль не найден"))?;
            overlay(serde_json::to_value(&s.profile).unwrap_or(Value::Null), &inner)
        }
        None => inner,
    };
    Ok((profile_from(value)?, pid))
}

/// POST /api/organizer/preview — построить план. Тело: поля профиля (или `{profile_id, ...поля для замены}`).
/// Ответ: `{batch_id, summary: {total, move, copy, skip, quarantine, conflicts, duplicates, warnings, bytes, ...}}`.
/// Файлы не меняются.
pub async fn preview(State(node): State<Arc<Node>>, Json(body): Json<Value>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let (profile, pid) = resolve_preview(&node, body)?;
    profile.validate(true).map_err(AppError::bad_request)?;
    let Some((guard, cancel)) = begin_run(node.data_dir.clone()) else {
        return Err(AppError::conflict("План уже строится. Дождитесь завершения или отмените его"));
    };
    let n2 = Arc::clone(&node);
    let now = now_secs();
    let res = tokio::task::spawn_blocking(move || {
        let _g = guard;
        plan::build_and_store(&n2, &profile, pid.as_deref(), now, &cancel)
    })
    .await
    .map_err(|_| AppError::internal("Построение плана прервано"))??;
    Ok(Json(json!({ "batch_id": res.batch_id, "summary": res.summary })))
}

/// POST /api/organizer/preview/cancel — остановить построение плана.
pub async fn preview_cancel(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let was = match running().lock() {
        Ok(m) => m.get(&node.data_dir).map(|f| f.store(true, Ordering::Relaxed)).is_some(),
        Err(_) => false,
    };
    Ok(Json(json!({ "cancelled": was })))
}

// ---------------------------------------------------------------- пакеты

fn parse_json(s: &str) -> Value {
    serde_json::from_str(s).unwrap_or(Value::Null)
}

/// GET /api/organizer/batches/{id} — пакет и сводка.
pub async fn batch_get(State(node): State<Arc<Node>>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let row = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT state, mode, roots, ops_total, bytes_total, profile, summary, created_at FROM org_batches WHERE batch_id=?1",
            [&id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, i64>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, i64>(7)?,
                ))
            },
        )
        .optional()
        .map_err(db_err)?
    };
    let Some((state, mode, roots, total, bytes, profile, summary, created)) = row else {
        return Err(AppError::not_found("План не найден"));
    };
    Ok(Json(json!({
        "batch_id": id,
        "state": state,
        "mode": mode,
        "sources": parse_json(&roots),
        "ops_total": total,
        "bytes_total": bytes,
        "profile": parse_json(&profile),
        "summary": parse_json(&summary),
        "created_at": created,
    })))
}

/// DELETE /api/organizer/batches/{id} — убрать неподтверждённый план.
pub async fn batch_discard(State(node): State<Arc<Node>>, Path(id): Path<String>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let state: Option<String> = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row("SELECT state FROM org_batches WHERE batch_id=?1", [&id], |r| r.get(0)).optional().map_err(db_err)?
    };
    match state.as_deref() {
        None => Err(AppError::not_found("План не найден")),
        Some("planned") => {
            plan::discard(&node.db, &id);
            Ok(Json(json!({ "ok": true })))
        }
        Some(_) => Err(AppError::conflict("Этот пакет уже подтверждён или выполнялся, его нельзя удалить")),
    }
}

/// POST /api/organizer/batches/{id}/apply — пока не реализовано.
pub async fn batch_apply(State(node): State<Arc<Node>>, Path(_id): Path<String>) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    Err(AppError::new(StatusCode::NOT_IMPLEMENTED, "Применение будет добавлено позже"))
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
        let state: Option<String> =
            conn.query_row("SELECT state FROM org_batches WHERE batch_id=?1", [&id], |r| r.get(0)).optional().map_err(db_err)?;
        let Some(state) = state else {
            return Err(AppError::not_found("План не найден"));
        };
        let total: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM org_ops WHERE batch_id=?1 AND {cond}"), [&id], |r| r.get(0))
            .map_err(db_err)?;
        let mut st = conn
            .prepare(&format!(
                "SELECT seq, kind, src_path, dst_path, state, conflict, size, warnings, dup_of, meta, src_mtime
                 FROM org_ops WHERE batch_id=?1 AND {cond} ORDER BY seq LIMIT ?2 OFFSET ?3"
            ))
            .map_err(db_err)?;
        let rows = st
            .query_map(rusqlite::params![id, PAGE_SIZE, (page - 1) * PAGE_SIZE], |r| {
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
            })
            .map_err(db_err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_err)?;
        (state, total, rows)
    };
    let ops: Vec<Value> = rows
        .into_iter()
        .map(|(seq, kind, src, dst, st, conflict, size, warnings, dup_of, meta, mtime)| {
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
        })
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
    let mk = |kind: Kind, d: (i32, u32, u32), artist: &str, album: &str, track: Option<u32>, name: &str, ext: &str| FileCtx {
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
            mk(Kind::Music, (1975, 10, 31), "Queen", "A Night at the Opera", Some(11), "Bohemian Rhapsody", "mp3"),
            "Queen, альбом «A Night at the Opera», 1975-10-31",
        ),
        (
            "photo",
            Kind::Photo,
            "IMG_20240315_101500.jpg",
            mk(Kind::Photo, (2024, 3, 15), "", "", None, "IMG_20240315_101500", "jpg"),
            "Фото, снято 2024-03-15",
        ),
        (
            "video",
            Kind::Video,
            "VID_20230702_190000.mp4",
            mk(Kind::Video, (2023, 7, 2), "", "", None, "VID_20230702_190000", "mp4"),
            "Видео, снято 2023-07-02",
        ),
    ]
}

/// GET /api/organizer/templates/examples?template=... — живой пример шаблона на трёх файлах и список переменных.
/// Ошибка в шаблоне не даёт ошибку запроса: `valid=false` и `error: {position, message}` (для подсказки в редакторе).
pub async fn template_examples(State(node): State<Arc<Node>>, Query(q): Query<ExamplesQuery>) -> AppResult<Json<Value>> {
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
