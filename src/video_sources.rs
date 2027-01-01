//! Свои источники видео пользователя (этап 2 «Кинотеатра»): названия и адреса, выбранный источник, импорт из файла.
//!
//! Хранятся только в базе этого узла: не события журнала, поэтому на другие устройства семьи не уходят. Адрес узел
//! запрашивает только при запуске портала Media Station X ([`crate::msx`]). В адресе могут быть пароль или ключ доступа, поэтому он не попадает в тексты ошибок и журналы.
//! Детскому профилю маршруты закрыты таблицей [`crate::child_mode::RULES`].

use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::extract::{Path, State};
use axum::Json;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

pub const MAX_SOURCES: usize = 200;
pub const MAX_NAME_CHARS: usize = 100;
pub const MAX_URL_CHARS: usize = 2048;
pub const MAX_IMPORT_BYTES: usize = 256 * 1024;
pub const MAX_IMPORT_ENTRIES: usize = 1000;
/// Предел тела запроса импорта: текст файла внутри JSON-строки может вырасти в несколько раз.
pub const IMPORT_BODY_LIMIT: usize = 2 * 1024 * 1024;

const ACTIVE_KEY: &str = "video_sources.active";

// Без `Debug`: адрес не должен случайно попасть в журнал.
#[derive(Deserialize)]
pub struct SourceBody {
    name: String,
    url: String,
}

#[derive(Deserialize)]
pub struct ActiveBody {
    id: Option<i64>,
}

#[derive(Deserialize)]
pub struct ImportBody {
    content: String,
}

/// Проверенный источник: что сохранить и по чему искать повтор.
struct Checked {
    name: String,
    url: String,
    key: String,
}

/// Причина отказа: код для импорта и он же — в коде ошибки формы.
#[derive(Clone, Copy)]
enum Reject {
    BadItem,
    BadUrl,
    BadName,
    TooLong,
    Duplicate,
    Limit,
}

impl Reject {
    fn reason(self) -> &'static str {
        match self {
            Reject::BadItem => "bad_item",
            Reject::BadUrl => "bad_url",
            Reject::BadName => "bad_name",
            Reject::TooLong => "too_long",
            Reject::Duplicate => "duplicate",
            Reject::Limit => "limit",
        }
    }

    fn error(self) -> AppError {
        match self {
            Reject::BadItem | Reject::BadName => {
                AppError::bad_request("source name is empty or has control characters")
                    .with_code("video_bad_name")
            }
            Reject::BadUrl => AppError::bad_request("address must be a http:// or https:// URL")
                .with_code("video_bad_url"),
            Reject::TooLong => {
                AppError::bad_request("name or address is too long").with_code("video_too_long")
            }
            Reject::Duplicate => AppError::conflict("this address is already in the list")
                .with_code("video_duplicate"),
            Reject::Limit => {
                AppError::conflict("the list of sources is full").with_code("video_limit")
            }
        }
    }
}

fn parse_url(url: &str) -> Option<reqwest::Url> {
    // Разборщик молча выбрасывает переводы строк и пробелы по краям: такие адреса отклоняются до него.
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let lower = url.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return None;
    }
    reqwest::Url::parse(url)
        .ok()
        .filter(|u| u.host_str().is_some_and(|h| !h.is_empty()))
}

/// Один домен без схемы и пути, как вводят на телевизоре (`example.com`), считается адресом https.
fn bare_domain(url: &str) -> String {
    let host = url.strip_suffix('/').unwrap_or(url);
    let looks = host.contains('.')
        && !host.starts_with(['.', '-'])
        && !host.ends_with('.')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        && host
            .rsplit('.')
            .next()
            .is_some_and(|tld| tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()));
    if looks {
        format!("https://{host}")
    } else {
        url.to_string()
    }
}

/// `name = None` (в файле названия нет) — названием становится имя сервера из адреса, без логина и ключей.
fn check(name: Option<&str>, url: &str) -> Result<Checked, Reject> {
    let url = url.trim();
    let url = &bare_domain(url);
    if url.chars().count() > MAX_URL_CHARS {
        return Err(Reject::TooLong);
    }
    let parsed = parse_url(url).ok_or(Reject::BadUrl)?;
    let name = match name.map(str::trim) {
        Some(n) if !n.is_empty() => n.to_string(),
        _ => parsed
            .host_str()
            .unwrap_or_default()
            .chars()
            .take(MAX_NAME_CHARS)
            .collect(),
    };
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(Reject::TooLong);
    }
    if name.chars().any(char::is_control) {
        return Err(Reject::BadName);
    }
    Ok(Checked {
        name,
        url: url.to_string(),
        key: parsed.to_string(),
    })
}

fn check_form(body: &SourceBody) -> AppResult<Checked> {
    if body.name.trim().is_empty() {
        return Err(Reject::BadName.error());
    }
    check(Some(&body.name), &body.url).map_err(Reject::error)
}

fn rows(conn: &Connection) -> AppResult<Vec<(i64, String, String, String)>> {
    let mut stmt = conn.prepare("SELECT id, name, url, url_key FROM video_sources ORDER BY id")?;
    let list = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(list)
}

fn state(conn: &Connection) -> AppResult<Value> {
    let list = rows(conn)?;
    let active: Option<i64> = conn
        .query_row(
            "SELECT value FROM settings WHERE key=?1",
            params![ACTIVE_KEY],
            |r| r.get::<_, String>(0),
        )
        .optional()?
        .and_then(|v| v.parse().ok())
        .filter(|id| list.iter().any(|s| s.0 == *id));
    let sources: Vec<Value> = list
        .iter()
        .map(|(id, name, url, _)| json!({"id": id, "name": name, "url": url}))
        .collect();
    Ok(json!({"sources": sources, "active_id": active}))
}

fn insert(conn: &Connection, source: &Checked) -> AppResult<()> {
    conn.execute(
        "INSERT INTO video_sources(name, url, url_key) VALUES(?1, ?2, ?3)",
        params![source.name, source.url, source.key],
    )?;
    Ok(())
}

/// Свои ресурсы для передачи другому устройству семьи: (название, адрес).
pub(crate) fn export(conn: &Connection) -> AppResult<Vec<(String, String)>> {
    Ok(rows(conn)?.into_iter().map(|s| (s.1, s.2)).collect())
}

/// Добавляет полученные ресурсы, которых здесь ещё нет; возвращает, сколько добавлено.
pub(crate) fn add_missing(conn: &Connection, list: &[(String, String)]) -> AppResult<usize> {
    let mut keys: std::collections::HashSet<String> =
        rows(conn)?.into_iter().map(|s| s.3).collect();
    let mut added = 0;
    for (name, url) in list.iter().take(MAX_IMPORT_ENTRIES) {
        let Ok(source) = check(Some(name), url) else {
            continue;
        };
        if keys.len() < MAX_SOURCES && !keys.contains(&source.key) {
            insert(conn, &source)?;
            keys.insert(source.key);
            added += 1;
        }
    }
    Ok(added)
}

pub async fn list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = node.db.lock().expect("db lock");
    Ok(Json(state(&conn)?))
}

pub async fn create(
    State(node): State<Arc<Node>>,
    Json(body): Json<SourceBody>,
) -> AppResult<Json<Value>> {
    let source = check_form(&body)?;
    let conn = node.db.lock().expect("db lock");
    let list = rows(&conn)?;
    if list.iter().any(|s| s.3 == source.key) {
        return Err(Reject::Duplicate.error());
    }
    if list.len() >= MAX_SOURCES {
        return Err(Reject::Limit.error());
    }
    insert(&conn, &source)?;
    Ok(Json(state(&conn)?))
}

pub async fn update(
    State(node): State<Arc<Node>>,
    Path(id): Path<i64>,
    Json(body): Json<SourceBody>,
) -> AppResult<Json<Value>> {
    let source = check_form(&body)?;
    let conn = node.db.lock().expect("db lock");
    if rows(&conn)?.iter().any(|s| s.0 != id && s.3 == source.key) {
        return Err(Reject::Duplicate.error());
    }
    let changed = conn.execute(
        "UPDATE video_sources SET name=?1, url=?2, url_key=?3 WHERE id=?4",
        params![source.name, source.url, source.key, id],
    )?;
    if changed == 0 {
        return Err(AppError::not_found("source not found"));
    }
    Ok(Json(state(&conn)?))
}

pub async fn remove(State(node): State<Arc<Node>>, Path(id): Path<i64>) -> AppResult<Json<Value>> {
    let conn = node.db.lock().expect("db lock");
    if conn.execute("DELETE FROM video_sources WHERE id=?1", params![id])? == 0 {
        return Err(AppError::not_found("source not found"));
    }
    conn.execute(
        "DELETE FROM settings WHERE key=?1 AND value=?2",
        params![ACTIVE_KEY, id.to_string()],
    )?;
    Ok(Json(state(&conn)?))
}

pub async fn set_active(
    State(node): State<Arc<Node>>,
    Json(body): Json<ActiveBody>,
) -> AppResult<Json<Value>> {
    let conn = node.db.lock().expect("db lock");
    match body.id {
        None => {
            conn.execute("DELETE FROM settings WHERE key=?1", params![ACTIVE_KEY])?;
        }
        Some(id) => {
            if !rows(&conn)?.iter().any(|s| s.0 == id) {
                return Err(AppError::not_found("source not found"));
            }
            conn.execute(
                "INSERT INTO settings(key, value) VALUES(?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                params![ACTIVE_KEY, id.to_string()],
            )?;
        }
    }
    Ok(Json(state(&conn)?))
}

/// Запись файла: номер (строки текста или элемента массива) и источник либо причина отказа.
type Entry = (usize, Result<Checked, Reject>);

/// Разбор файла: JSON-массив `{name, url}` или текст «адрес» / «название | адрес» по строкам.
fn parse_file(content: &str) -> AppResult<Vec<Entry>> {
    let text = content.trim_start_matches('\u{feff}').trim();
    if text.starts_with('[') || text.starts_with('{') {
        // Текст ошибки разборщика не возвращается: он может процитировать кусок файла с ключом доступа.
        let items: Vec<Value> = serde_json::from_str(text).map_err(|_| {
            AppError::bad_request("the file is not a JSON array").with_code("video_file_bad_json")
        })?;
        return Ok(items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let name = item.get("name");
                let entry = match item.get("url").and_then(Value::as_str) {
                    Some(url) if name.is_none_or(|n| n.is_string() || n.is_null()) => {
                        check(name.and_then(Value::as_str), url)
                    }
                    _ => Err(Reject::BadItem),
                };
                (i + 1, entry)
            })
            .collect());
    }
    if text.starts_with("#EXTM3U") {
        // Плейлист — это список каналов, а не источников: построчно он засорил бы список.
        return Err(
            AppError::bad_request("the file is an M3U playlist, not a list of sources")
                .with_code("video_file_playlist"),
        );
    }
    Ok(content
        .trim_start_matches('\u{feff}')
        .lines()
        .enumerate()
        .map(|(i, line)| (i + 1, line.trim()))
        .filter(|(_, line)| !line.is_empty() && !line.starts_with('#'))
        .map(|(n, line)| {
            let is_url = |s: &str| {
                let s = s.to_ascii_lowercase();
                s.starts_with("http://") || s.starts_with("https://")
            };
            let entry = match line.split_once('|') {
                Some((name, url)) if !is_url(line) => check(Some(name), url),
                _ => check(None, line),
            };
            (n, entry)
        })
        .collect())
}

pub async fn import(
    State(node): State<Arc<Node>>,
    Json(body): Json<ImportBody>,
) -> AppResult<Json<Value>> {
    if body.content.len() > MAX_IMPORT_BYTES {
        return Err(
            AppError::bad_request("the file is too large").with_code("video_file_too_large")
        );
    }
    let entries = parse_file(&body.content)?;
    if entries.len() > MAX_IMPORT_ENTRIES {
        return Err(
            AppError::bad_request("the file has too many entries").with_code("video_file_too_many")
        );
    }
    let conn = node.db.lock().expect("db lock");
    let tx = conn.unchecked_transaction()?;
    let mut keys: std::collections::HashSet<String> = rows(&tx)?.into_iter().map(|s| s.3).collect();
    let mut added = 0;
    let mut skipped = Vec::new();
    for (n, entry) in entries {
        let result = entry.and_then(|source| {
            if keys.contains(&source.key) {
                Err(Reject::Duplicate)
            } else if keys.len() >= MAX_SOURCES {
                Err(Reject::Limit)
            } else {
                Ok(source)
            }
        });
        match result {
            Ok(source) => {
                insert(&tx, &source)?;
                keys.insert(source.key);
                added += 1;
            }
            Err(why) => skipped.push(json!({"n": n, "reason": why.reason()})),
        }
    }
    let mut out = state(&tx)?;
    tx.commit()?;
    out["added"] = json!(added);
    out["skipped"] = json!(skipped);
    Ok(Json(out))
}
