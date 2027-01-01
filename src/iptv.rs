//! IPTV по своим плейлистам: пользователь сам добавляет M3U/M3U8 (файлом или по адресу), своих списков и адресов в
//! программе нет. Плейлисты и отметки хранятся в базе этого узла; другим устройствам семьи уходят только по кнопке (`iptv_share.rs`).
//!
//! Страница не ходит к чужим серверам сама: поток идёт через узел. Узел соединяется только с публичными адресами
//! (проверка повторяется после каждой переадресации и для каждой вложенной ссылки плейлиста), а ссылки, которые он
//! отдаёт странице, подписаны и привязаны к каналу, поэтому открытым прокси узел не становится.
//!
//! Детский профиль видит и смотрит только каналы, отмеченные взрослым; адреса каналов ему не отдаются. Управление
//! плейлистами закрыто таблицей [`crate::child_mode::RULES`], а список и поток проверяются здесь.
//!
//! Адреса не попадают в тексты ошибок и журналы: в них бывают ключи доступа.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::body::{Body, Bytes};
use axum::extract::{OriginalUri, Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::Response;
use axum::Json;
use reqwest::Url;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};
use std::borrow::Cow;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

pub const MAX_PLAYLISTS: i64 = 50;
pub const MAX_ENTRIES: usize = 100_000;
pub const MAX_PLAYLIST_BYTES: usize = 24 * 1024 * 1024;
/// Тело запроса добавления из файла: текст внутри JSON-строки растёт из-за экранирования.
pub const IMPORT_BODY_LIMIT: usize = 64 * 1024 * 1024;
const MAX_URL_CHARS: usize = 4096;
const MAX_NAME_CHARS: usize = 200;
const MAX_MANIFEST_BYTES: usize = 4 * 1024 * 1024;
const MAX_REDIRECTS: usize = 5;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
/// Дольше этого без данных — поток считается оборванным, плеер переподключится.
const READ_TIMEOUT: Duration = Duration::from_secs(20);
const PAGE: i64 = 200;
const USER_AGENT: &str = "Mozilla/5.0 (compatible; MultiStation)";

/// Локальные адреса разрешены только проверочным сборкам по переменной окружения (тестовый сервер потоков).
/// В выпускной программе этой возможности нет.
fn allow_local() -> bool {
    cfg!(feature = "dev-unofficial") && std::env::var_os("DPP_IPTV_ALLOW_LOCAL").is_some()
}

fn bad_address() -> AppError {
    AppError::bad_request("the address must be a public http:// or https:// address")
        .with_code("iptv_bad_address")
}

fn unreachable_source() -> AppError {
    AppError::new(StatusCode::BAD_GATEWAY, "the source did not answer")
        .with_code("iptv_unreachable")
}

fn check_url(text: &str) -> Option<Url> {
    if text.chars().count() > MAX_URL_CHARS || text.chars().any(|c| c.is_control() || c == ' ') {
        return None;
    }
    Url::parse(text)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
}

/// Адреса сервера; отказ, если хотя бы один из них не публичный.
async fn resolve(url: &Url, local_ok: bool) -> AppResult<Vec<SocketAddr>> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(bad_address());
    }
    let host = url.host_str().ok_or_else(bad_address)?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let port = url.port_or_known_default().unwrap_or(80);
    let addrs: Vec<SocketAddr> =
        tokio::time::timeout(CONNECT_TIMEOUT, tokio::net::lookup_host((host, port)))
            .await
            .map_err(|_| unreachable_source())?
            .map_err(|_| unreachable_source())?
            .collect();
    if addrs.is_empty() || (!local_ok && !addrs.iter().all(|a| crate::msx::public_ip(a.ip()))) {
        return Err(bad_address());
    }
    Ok(addrs)
}

/// Заголовки, которые плейлист просит для канала.
#[derive(Default, Clone)]
struct Ask {
    user_agent: String,
    referer: String,
}

/// Запрос с переадресациями. Соединение идёт ровно по проверенным адресам: прокси и повторный DNS не участвуют.
async fn open(
    mut url: Url,
    ask: &Ask,
    range: Option<&str>,
    local_ok: bool,
) -> AppResult<(reqwest::Response, Url)> {
    for _ in 0..=MAX_REDIRECTS {
        let addrs = resolve(&url, local_ok).await?;
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .resolve_to_addrs(url.host_str().unwrap_or_default(), &addrs)
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .map_err(|_| AppError::internal("iptv client"))?;
        let agent = if ask.user_agent.is_empty() {
            USER_AGENT
        } else {
            ask.user_agent.as_str()
        };
        let mut req = client.get(url.clone()).header(header::USER_AGENT, agent);
        if !ask.referer.is_empty() {
            req = req.header(header::REFERER, ask.referer.as_str());
        }
        if let Some(range) = range {
            req = req.header(header::RANGE, range);
        }
        let resp = tokio::time::timeout(READ_TIMEOUT, req.send())
            .await
            .map_err(|_| unreachable_source())?
            .map_err(|_| unreachable_source())?;
        if resp.status().is_redirection() {
            url = resp
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| url.join(v).ok())
                .ok_or_else(unreachable_source)?;
            continue;
        }
        if !resp.status().is_success() {
            return Err(unreachable_source());
        }
        return Ok((resp, url));
    }
    Err(unreachable_source())
}

async fn next_chunk(resp: &mut reqwest::Response) -> AppResult<Option<Bytes>> {
    tokio::time::timeout(READ_TIMEOUT, resp.chunk())
        .await
        .map_err(|_| unreachable_source())?
        .map_err(|_| unreachable_source())
}

async fn read_all(
    resp: &mut reqwest::Response,
    mut body: Vec<u8>,
    max: usize,
) -> AppResult<Vec<u8>> {
    while let Some(chunk) = next_chunk(resp).await? {
        body.extend_from_slice(&chunk);
        if body.len() > max {
            return Err(
                AppError::bad_request("the answer is too large").with_code("iptv_too_large")
            );
        }
    }
    Ok(body)
}

// ---------------------------------------------------------------- Разбор плейлиста

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub group: String,
    pub url: String,
    pub user_agent: String,
    pub referer: String,
}

fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME_CHARS)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Ключ названия: одинаковые названия — один канал с несколькими адресами.
fn name_key(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Значение атрибута `key="…"` в строке `#EXTINF`.
fn attr<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let start = line.find(&format!("{key}=\""))? + key.len() + 2;
    let len = line[start..].find('"')?;
    Some(&line[start..start + len])
}

/// Название — всё после первой запятой вне кавычек.
fn title(line: &str) -> &str {
    let mut quoted = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => return &line[i + 1..],
            _ => {}
        }
    }
    ""
}

fn header_value(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii() && !c.is_ascii_control())
        .take(500)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Ссылка Ace Stream в одном и том же написании. Списки пишут её двумя способами: `acestream://…` и адресом движка
/// на этом компьютере (`http://localhost:6878/ace/getstream?infohash=…`). Из второго берётся только сам номер:
/// открывает всё равно движок из настроек, а не адрес из чужого списка.
fn ace_link(address: &str) -> Option<String> {
    let lower = address.trim().to_ascii_lowercase();
    let hex40 = |id: &str| id.len() == 40 && id.bytes().all(|b| b.is_ascii_hexdigit());
    if let Some(id) = lower.strip_prefix("acestream://") {
        let id = id.trim_end_matches('/');
        return hex40(id).then(|| format!("acestream://{id}"));
    }
    if let Some(id) = lower.strip_prefix("acestream:?infohash=") {
        return hex40(id).then(|| lower.clone());
    }
    let url = Url::parse(&lower).ok()?;
    if !matches!(url.host_str(), Some("localhost" | "127.0.0.1"))
        || !matches!(url.path(), "/ace/getstream" | "/ace/manifest.m3u8")
    {
        return None;
    }
    url.query_pairs().find_map(|(k, v)| match &*k {
        "id" | "content_id" if hex40(&v) => Some(format!("acestream://{v}")),
        "infohash" if hex40(&v) => Some(format!("acestream:?infohash={v}")),
        _ => None,
    })
}

/// Открытые ссылки Ace Stream по адресам списка: прежнюю закрываем, когда тот же адрес просят снова.
static ACE_SESSIONS: std::sync::Mutex<Vec<(i64, String)>> = std::sync::Mutex::new(Vec::new());

/// Канал `acestream://` открывает движок (только взрослому и только при включённом модуле). `None` — обычный адрес.
async fn play_ace(node: &Arc<Node>, id: i64, convert: bool) -> AppResult<Option<Value>> {
    let link: Option<String> = {
        let child = child(node);
        let conn = node.db.lock().expect("db lock");
        let row = conn
            .query_row(
                "SELECT channel_id, url FROM iptv_urls WHERE id=?1",
                params![id],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()?;
        match row {
            Some((channel, url)) => {
                visible(&conn, channel, child)?;
                ace_link(&url)
            }
            None => None,
        }
    };
    let Some(link) = link else {
        return Ok(None);
    };
    let earlier = {
        let mut list = ACE_SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
        let at = list.iter().position(|(source, _)| *source == id);
        at.map(|i| list.remove(i).1)
    };
    if let Some(session) = earlier {
        let _ = crate::engine::session_close(State(Arc::clone(node)), Path(session)).await;
    }
    let session = crate::engine::open_link(Arc::clone(node), link).await?;
    ACE_SESSIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((id, session.clone()));
    let converter = crate::converter::installed(&node.data_dir);
    Ok(Some(if convert && converter {
        json!({ "kind": "ts", "url": format!("/api/iptv/convert/{id}?session={session}"), "converter": true })
    } else {
        json!({ "kind": "hls", "url": format!("/api/engine/stream/{session}?file=0"), "converter": converter })
    }))
}

/// Верхняя половина кодовой страницы 866 (консоль Windows с кириллицей), байты 0x80–0xFF.
const CP866: &str = "\
    \u{410}\u{411}\u{412}\u{413}\u{414}\u{415}\u{416}\u{417}\
    \u{418}\u{419}\u{41A}\u{41B}\u{41C}\u{41D}\u{41E}\u{41F}\
    \u{420}\u{421}\u{422}\u{423}\u{424}\u{425}\u{426}\u{427}\
    \u{428}\u{429}\u{42A}\u{42B}\u{42C}\u{42D}\u{42E}\u{42F}\
    \u{430}\u{431}\u{432}\u{433}\u{434}\u{435}\u{436}\u{437}\
    \u{438}\u{439}\u{43A}\u{43B}\u{43C}\u{43D}\u{43E}\u{43F}\
    \u{2591}\u{2592}\u{2593}\u{2502}\u{2524}\u{2561}\u{2562}\u{2556}\
    \u{2555}\u{2563}\u{2551}\u{2557}\u{255D}\u{255C}\u{255B}\u{2510}\
    \u{2514}\u{2534}\u{252C}\u{251C}\u{2500}\u{253C}\u{255E}\u{255F}\
    \u{255A}\u{2554}\u{2569}\u{2566}\u{2560}\u{2550}\u{256C}\u{2567}\
    \u{2568}\u{2564}\u{2565}\u{2559}\u{2558}\u{2552}\u{2553}\u{256B}\
    \u{256A}\u{2518}\u{250C}\u{2588}\u{2584}\u{258C}\u{2590}\u{2580}\
    \u{440}\u{441}\u{442}\u{443}\u{444}\u{445}\u{446}\u{447}\
    \u{448}\u{449}\u{44A}\u{44B}\u{44C}\u{44D}\u{44E}\u{44F}\
    \u{401}\u{451}\u{404}\u{454}\u{407}\u{457}\u{40E}\u{45E}\
    \u{B0}\u{2219}\u{B7}\u{221A}\u{2116}\u{A4}\u{25A0}\u{A0}\
    ";

/// Список, сохранённый через консоль Windows: UTF-8 прочитан как cp866 и записан заново («╨Ь╨░╤В╤З» вместо «Матч»).
/// Чиним только строку, которая целиком превращается обратно в правильный UTF-8.
fn ungarble(line: &str) -> Cow<'_, str> {
    if !line.contains(['╨', '╤']) {
        return line.into();
    }
    let bytes: Option<Vec<u8>> = line
        .chars()
        .map(|c| {
            if c.is_ascii() {
                Some(c as u8)
            } else {
                CP866.chars().position(|x| x == c).map(|i| 0x80 + i as u8)
            }
        })
        .collect();
    match bytes.and_then(|b| String::from_utf8(b).ok()) {
        Some(fixed) => fixed.into(),
        None => line.into(),
    }
}

/// Разбор M3U. Записи с адресами не `http(s)` (udp, rtmp и т. п.) пропускаются и считаются.
pub fn parse_m3u(text: &str) -> AppResult<(Vec<Entry>, usize)> {
    let text = text.trim_start_matches('\u{feff}').trim_start();
    if text.contains("#EXT-X-TARGETDURATION") || text.contains("#EXT-X-STREAM-INF") {
        return Err(
            AppError::bad_request("this is a stream, not a channel list")
                .with_code("iptv_is_stream"),
        );
    }
    let mut out = Vec::new();
    let mut skipped = 0;
    let mut next = Entry::default();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let line = ungarble(line);
        let line = &*line;
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            next.name = clean(title(info));
            if next.name.is_empty() {
                next.name = clean(attr(info, "tvg-name").unwrap_or_default());
            }
            if let Some(group) = attr(info, "group-title") {
                next.group = clean(group);
            }
            next.user_agent = header_value(attr(info, "user-agent").unwrap_or_default());
        } else if let Some(group) = line.strip_prefix("#EXTGRP:") {
            next.group = clean(group);
        } else if let Some(v) = line.strip_prefix("#EXTVLCOPT:http-user-agent=") {
            next.user_agent = header_value(v);
        } else if let Some(v) = line.strip_prefix("#EXTVLCOPT:http-referrer=") {
            next.referer = header_value(v);
        } else if line.starts_with('#') {
            continue;
        } else {
            let mut entry = std::mem::take(&mut next);
            // Приписка Kodi: `адрес|User-Agent=…&Referer=…`.
            let (address, extra) = line.split_once('|').unwrap_or((line, ""));
            for pair in extra.split('&') {
                match pair.split_once('=') {
                    Some((k, v)) if k.eq_ignore_ascii_case("user-agent") => {
                        entry.user_agent = header_value(v)
                    }
                    Some((k, v)) if k.eq_ignore_ascii_case("referer") => {
                        entry.referer = header_value(v)
                    }
                    _ => {}
                }
            }
            // Ace Stream в списке: такой канал играет установленный пользователем движок (`engine.rs`).
            if let Some(link) = ace_link(address) {
                if entry.name.is_empty() {
                    entry.name = "Ace Stream".into();
                }
                entry.url = link;
            } else {
                let Some(url) = check_url(address.trim()) else {
                    skipped += 1;
                    continue;
                };
                if entry.name.is_empty() {
                    entry.name = clean(url.host_str().unwrap_or_default());
                }
                entry.url = address.trim().to_string();
            }
            out.push(entry);
            if out.len() > MAX_ENTRIES {
                return Err(
                    AppError::bad_request("the playlist is too large").with_code("iptv_too_large")
                );
            }
        }
    }
    if out.is_empty() {
        return Err(AppError::bad_request("no channels in the file").with_code("iptv_no_channels"));
    }
    Ok((out, skipped))
}

/// Заменяет каналы плейлиста. Отметки «избранное» и «для детей» и время последнего просмотра переходят только на
/// канал с тем же названием; пропавший или переименованный канал их теряет.
fn store(conn: &Connection, playlist: i64, entries: &[Entry]) -> AppResult<usize> {
    let tx = conn.unchecked_transaction()?;
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM iptv_playlists WHERE id=?1)",
        params![playlist],
        |r| r.get(0),
    )?;
    if !exists {
        return Err(AppError::not_found("playlist not found"));
    }
    let marks: HashMap<String, (i64, i64, i64)> = {
        let mut stmt = tx.prepare(
            "SELECT name_key, favorite, child_allowed, watched_at FROM iptv_channels
             WHERE playlist_id=?1 AND (favorite=1 OR child_allowed=1 OR watched_at>0)",
        )?;
        let rows = stmt.query_map(params![playlist], |r| {
            Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?)))
        })?;
        rows.collect::<Result<_, _>>()?
    };
    tx.execute(
        "DELETE FROM iptv_urls WHERE channel_id IN (SELECT id FROM iptv_channels WHERE playlist_id=?1)",
        params![playlist],
    )?;
    tx.execute(
        "DELETE FROM iptv_channels WHERE playlist_id=?1",
        params![playlist],
    )?;
    let mut channels: HashMap<String, (i64, std::collections::HashSet<&str>)> = HashMap::new();
    {
        let mut add_channel = tx.prepare(
            "INSERT INTO iptv_channels(playlist_id, name, name_key, grp, favorite, child_allowed, watched_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        let mut add_url = tx.prepare(
            "INSERT INTO iptv_urls(channel_id, url, user_agent, referer) VALUES(?1, ?2, ?3, ?4)",
        )?;
        for e in entries {
            let key = name_key(&e.name);
            if !channels.contains_key(&key) {
                let (favorite, child, watched) = marks.get(&key).copied().unwrap_or((0, 0, 0));
                add_channel.execute(params![
                    playlist, e.name, key, e.group, favorite, child, watched
                ])?;
                channels.insert(key.clone(), (tx.last_insert_rowid(), Default::default()));
            }
            let (id, urls) = channels.get_mut(&key).expect("just added");
            if urls.insert(e.url.as_str()) {
                add_url.execute(params![*id, e.url, e.user_agent, e.referer])?;
            }
        }
    }
    tx.execute(
        "UPDATE iptv_playlists SET updated_at=?1 WHERE id=?2",
        params![crate::crypto::now_unix(), playlist],
    )?;
    let count = channels.len();
    tx.commit()?;
    Ok(count)
}

async fn download_playlist(address: &str) -> AppResult<String> {
    let url = check_url(address).ok_or_else(bad_address)?;
    let (mut resp, _) = open(url, &Ask::default(), None, allow_local()).await?;
    let body = read_all(&mut resp, Vec::new(), MAX_PLAYLIST_BYTES).await?;
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// Плейлисты, полученные от своего устройства (`iptv_share.rs`): тот же разбор, что и у введённых руками.
/// Уже имеющийся получает новый список каналов, отметки складываются. Возвращает (плейлистов, каналов, отклонено).
pub(crate) fn take_shared(
    conn: &Connection,
    lists: &[crate::iptv_share::SharedPlaylist],
) -> AppResult<(usize, usize, usize)> {
    let (mut taken, mut channels, mut refused) = (0, 0, 0);
    for list in lists.iter().take(MAX_PLAYLISTS as usize) {
        let mut entries = Vec::new();
        for channel in &list.channels {
            for (address, user_agent, referer) in &channel.addresses {
                if entries.len() >= MAX_ENTRIES {
                    break;
                }
                let url = match ace_link(address) {
                    Some(link) => link,
                    None if check_url(address).is_some() => address.clone(),
                    None => continue,
                };
                entries.push(Entry {
                    name: clean(&channel.name),
                    group: clean(&channel.group),
                    url,
                    user_agent: header_value(user_agent),
                    referer: header_value(referer),
                });
            }
        }
        let mut name = clean(&list.name);
        if name.is_empty() {
            name = "IPTV".to_string();
        }
        let url = list.url.as_deref().filter(|u| check_url(u).is_some());
        if entries.is_empty() {
            refused += 1;
            continue;
        }
        let id = match crate::iptv_share::same_playlist(conn, &name, url)? {
            Some(id) => id,
            None => {
                let count: i64 =
                    conn.query_row("SELECT COUNT(*) FROM iptv_playlists", [], |r| r.get(0))?;
                if count >= MAX_PLAYLISTS {
                    refused += 1;
                    continue;
                }
                conn.execute(
                    "INSERT INTO iptv_playlists(name, url, updated_at) VALUES(?1, ?2, 0)",
                    params![name, url],
                )?;
                conn.last_insert_rowid()
            }
        };
        channels += store(conn, id, &entries)?;
        taken += 1;
        let tx = conn.unchecked_transaction()?;
        {
            let mut mark = tx.prepare(
                "UPDATE iptv_channels SET favorite=MAX(favorite, ?1), child_allowed=MAX(child_allowed, ?2)
                 WHERE playlist_id=?3 AND name_key=?4",
            )?;
            for channel in list
                .channels
                .iter()
                .filter(|c| c.favorite || c.child_allowed)
            {
                mark.execute(params![
                    channel.favorite,
                    channel.child_allowed,
                    id,
                    name_key(&clean(&channel.name))
                ])?;
            }
        }
        tx.commit()?;
    }
    Ok((taken, channels, refused))
}

// ---------------------------------------------------------------- Плейлисты

fn child(node: &Node) -> bool {
    crate::child_mode::is_child(node)
}

fn playlists(conn: &Connection) -> AppResult<Value> {
    let mut stmt = conn.prepare(
        "SELECT p.id, p.name, p.url IS NOT NULL, p.updated_at,
                (SELECT COUNT(*) FROM iptv_channels c WHERE c.playlist_id=p.id)
         FROM iptv_playlists p ORDER BY p.id",
    )?;
    let list = stmt
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "name": r.get::<_, String>(1)?,
                "from_url": r.get::<_, bool>(2)?,
                "updated_at": r.get::<_, i64>(3)?,
                "channels": r.get::<_, i64>(4)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({ "playlists": list }))
}

/// GET /api/iptv/playlists (только взрослый). Адреса плейлистов не отдаются.
pub async fn playlist_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let conn = node.db.lock().expect("db lock");
    Ok(Json(playlists(&conn)?))
}

// Без `Debug`: адрес не должен случайно попасть в журнал.
#[derive(Deserialize)]
pub struct AddBody {
    #[serde(default)]
    name: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    content: String,
}

/// POST /api/iptv/playlists — из файла (`content`) или по адресу (`url`).
pub async fn playlist_add(
    State(node): State<Arc<Node>>,
    Json(body): Json<AddBody>,
) -> AppResult<Json<Value>> {
    let address = body.url.trim().to_string();
    let content = if address.is_empty() {
        body.content
    } else {
        download_playlist(&address).await?
    };
    if content.len() > MAX_PLAYLIST_BYTES {
        return Err(AppError::bad_request("the playlist is too large").with_code("iptv_too_large"));
    }
    let mut name = clean(&body.name);
    if name.is_empty() {
        name = check_url(&address)
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_else(|| "IPTV".to_string());
    }
    // Разбор и запись десятков тысяч строк — вне потоков сервера.
    tokio::task::spawn_blocking(move || {
        let (entries, skipped) = parse_m3u(&content)?;
        let conn = node.db.lock().expect("db lock");
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM iptv_playlists", [], |r| r.get(0))?;
        if count >= MAX_PLAYLISTS {
            return Err(AppError::conflict("too many playlists").with_code("iptv_limit"));
        }
        let url = (!address.is_empty()).then_some(address);
        conn.execute(
            "INSERT INTO iptv_playlists(name, url, updated_at) VALUES(?1, ?2, 0)",
            params![name, url],
        )?;
        let id = conn.last_insert_rowid();
        let channels = store(&conn, id, &entries)?;
        let mut out = playlists(&conn)?;
        out["id"] = json!(id);
        out["added"] = json!(channels);
        out["skipped"] = json!(skipped);
        Ok(Json(out))
    })
    .await
    .map_err(|e| AppError::internal(format!("iptv playlist: {e}")))?
}

/// POST /api/iptv/playlists/{id}/refresh — заново загрузить плейлист по его адресу.
pub async fn playlist_refresh(
    State(node): State<Arc<Node>>,
    Path(id): Path<i64>,
) -> AppResult<Json<Value>> {
    let address: Option<String> = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT url FROM iptv_playlists WHERE id=?1",
            params![id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("playlist not found"))?
    };
    let address = address.ok_or_else(|| {
        AppError::bad_request("the playlist was added from a file").with_code("iptv_from_file")
    })?;
    let content = download_playlist(&address).await?;
    tokio::task::spawn_blocking(move || {
        let (entries, _) = parse_m3u(&content)?;
        let conn = node.db.lock().expect("db lock");
        store(&conn, id, &entries)?;
        Ok(Json(playlists(&conn)?))
    })
    .await
    .map_err(|e| AppError::internal(format!("iptv refresh: {e}")))?
}

/// DELETE /api/iptv/playlists/{id}
pub async fn playlist_remove(
    State(node): State<Arc<Node>>,
    Path(id): Path<i64>,
) -> AppResult<Json<Value>> {
    let conn = node.db.lock().expect("db lock");
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "DELETE FROM iptv_urls WHERE channel_id IN (SELECT id FROM iptv_channels WHERE playlist_id=?1)",
        params![id],
    )?;
    tx.execute(
        "DELETE FROM iptv_channels WHERE playlist_id=?1",
        params![id],
    )?;
    if tx.execute("DELETE FROM iptv_playlists WHERE id=?1", params![id])? == 0 {
        return Err(AppError::not_found("playlist not found"));
    }
    tx.commit()?;
    Ok(Json(playlists(&conn)?))
}

// ---------------------------------------------------------------- Каналы

#[derive(Deserialize)]
pub struct ChannelQuery {
    playlist: Option<i64>,
    group: Option<String>,
    #[serde(default)]
    q: String,
    #[serde(default)]
    favorite: bool,
    /// Только недавно смотренные, последние первыми.
    #[serde(default)]
    recent: bool,
    #[serde(default)]
    offset: i64,
}

fn channel_page(conn: &Connection, query: &ChannelQuery, child: bool) -> AppResult<Value> {
    use rusqlite::types::Value as Sql;
    let mut wheres = vec!["1=1".to_string()];
    let mut args: Vec<Sql> = Vec::new();
    if child {
        wheres.push("child_allowed=1".into());
    }
    if let Some(p) = query.playlist {
        args.push(Sql::Integer(p));
        wheres.push(format!("playlist_id=?{}", args.len()));
    }
    let base_where = wheres.join(" AND ");
    let base_args = args.clone();
    if let Some(g) = &query.group {
        args.push(Sql::Text(g.clone()));
        wheres.push(format!("grp=?{}", args.len()));
    }
    let needle = name_key(&query.q);
    if !needle.is_empty() {
        args.push(Sql::Text(needle));
        wheres.push(format!("instr(name_key, ?{})>0", args.len()));
    }
    if query.favorite {
        wheres.push("favorite=1".into());
    }
    let order = if query.recent {
        wheres.push("watched_at>0".into());
        "watched_at DESC, id"
    } else {
        "id"
    };
    let filter = wheres.join(" AND ");
    let total: i64 = conn.query_row(
        &format!("SELECT COUNT(*) FROM iptv_channels WHERE {filter}"),
        params_from_iter(args.iter()),
        |r| r.get(0),
    )?;
    let offset = query.offset.max(0);
    let channels = {
        let mut stmt = conn.prepare(&format!(
            "SELECT id, name, grp, favorite, child_allowed,
                    NOT EXISTS(SELECT 1 FROM iptv_urls u WHERE u.channel_id=c.id AND u.dead=0),
                    (SELECT COUNT(*) FROM iptv_urls u WHERE u.channel_id=c.id), watched_at
             FROM iptv_channels c WHERE {filter} ORDER BY {order} LIMIT {PAGE} OFFSET {offset}"
        ))?;
        let rows = stmt.query_map(params_from_iter(args.iter()), |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "name": r.get::<_, String>(1)?,
                "group": r.get::<_, String>(2)?,
                "favorite": r.get::<_, bool>(3)?,
                "child_allowed": r.get::<_, bool>(4)?,
                "dead": r.get::<_, bool>(5)?,
                "addresses": r.get::<_, i64>(6)?,
                "watched_at": r.get::<_, i64>(7)?,
            }))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let mut out = json!({ "channels": channels, "total": total });
    // Группы нужны только для первой страницы.
    if offset == 0 {
        let mut stmt = conn.prepare(&format!(
            "SELECT grp, COUNT(*) FROM iptv_channels WHERE {base_where} GROUP BY grp ORDER BY MIN(id)"
        ))?;
        let rows = stmt.query_map(params_from_iter(base_args.iter()), |r| {
            Ok(json!({ "name": r.get::<_, String>(0)?, "count": r.get::<_, i64>(1)? }))
        })?;
        out["groups"] = json!(rows.collect::<Result<Vec<_>, _>>()?);
    }
    Ok(out)
}

/// GET /api/iptv/channels — страница списка. Ребёнку — только разрешённые каналы. Адресов в ответе нет.
pub async fn channels(
    State(node): State<Arc<Node>>,
    Query(query): Query<ChannelQuery>,
) -> AppResult<Json<Value>> {
    let child = child(&node);
    let conn = node.db.lock().expect("db lock");
    Ok(Json(channel_page(&conn, &query, child)?))
}

#[derive(Deserialize)]
pub struct MarkBody {
    favorite: Option<bool>,
    child_allowed: Option<bool>,
}

/// PUT /api/iptv/channels/{id} — отметки «избранное» и «для детей» (только взрослый).
pub async fn channel_mark(
    State(node): State<Arc<Node>>,
    Path(id): Path<i64>,
    Json(body): Json<MarkBody>,
) -> AppResult<Json<Value>> {
    crate::child_mode::require_adult(&node, "PUT /api/iptv/channels")?;
    let conn = node.db.lock().expect("db lock");
    let changed = conn.execute(
        "UPDATE iptv_channels SET favorite=COALESCE(?1, favorite), child_allowed=COALESCE(?2, child_allowed)
         WHERE id=?3",
        params![body.favorite, body.child_allowed, id],
    )?;
    if changed == 0 {
        return Err(AppError::not_found("channel not found"));
    }
    Ok(Json(json!({ "ok": true })))
}

/// Отмечает просмотр: канал попадает в «Недавние».
fn mark_watched(node: &Node, source_id: i64) {
    if let Ok(conn) = node.db.lock() {
        let _ = conn.execute(
            "UPDATE iptv_channels SET watched_at=?1
             WHERE id=(SELECT channel_id FROM iptv_urls WHERE id=?2)",
            params![crate::crypto::now_unix(), source_id],
        );
    }
}

/// DELETE /api/iptv/history — очистить «Недавние» (только взрослый).
pub async fn history_clear(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    crate::child_mode::require_adult(&node, "DELETE /api/iptv/history")?;
    let conn = node.db.lock().expect("db lock");
    conn.execute("UPDATE iptv_channels SET watched_at=0", [])?;
    Ok(Json(json!({ "ok": true })))
}

/// DELETE /api/iptv/channels/{id}/history — убрать один канал из «Недавних» (только взрослый).
pub async fn history_forget(
    State(node): State<Arc<Node>>,
    Path(id): Path<i64>,
) -> AppResult<Json<Value>> {
    crate::child_mode::require_adult(&node, "DELETE /api/iptv/history")?;
    let conn = node.db.lock().expect("db lock");
    conn.execute(
        "UPDATE iptv_channels SET watched_at=0 WHERE id=?1",
        params![id],
    )?;
    Ok(Json(json!({ "ok": true })))
}

/// Канал, доступный этому профилю; ребёнку неразрешённый канал не отличается от несуществующего.
fn visible(conn: &Connection, channel: i64, child: bool) -> AppResult<()> {
    let allowed: Option<bool> = conn
        .query_row(
            "SELECT child_allowed FROM iptv_channels WHERE id=?1",
            params![channel],
            |r| r.get(0),
        )
        .optional()?;
    match allowed {
        Some(allowed) if allowed || !child => Ok(()),
        _ => Err(AppError::not_found("channel not found")),
    }
}

/// GET /api/iptv/channels/{id}/address — адрес для внешнего проигрывателя (только взрослый).
pub async fn channel_address(
    State(node): State<Arc<Node>>,
    Path(id): Path<i64>,
) -> AppResult<Json<Value>> {
    crate::child_mode::require_adult(&node, "GET /api/iptv/channels/address")?;
    // Замок базы отпускается до проверки адреса: она ждёт ответа DNS.
    let url: String = node
        .db
        .lock()
        .expect("db lock")
        .query_row(
            "SELECT url FROM iptv_urls WHERE channel_id=?1 ORDER BY dead, id LIMIT 1",
            params![id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("channel not found"))?;
    // Канал Ace Stream другой программе отдаёт сам движок: там играет и звук, который окно не умеет (AC3).
    if let Some(link) = ace_link(&url) {
        return Ok(Json(
            json!({ "url": crate::engine::ace_address(&node, &link)? }),
        ));
    }
    // Внешний проигрыватель тоже не отправляем на этот компьютер и в домашнюю сеть из чужого списка.
    let parsed = check_url(&url).ok_or_else(bad_address)?;
    resolve(&parsed, allow_local()).await?;
    Ok(Json(json!({ "url": url })))
}

/// GET /api/iptv/channels/{id}/sources — номера адресов канала в порядке попыток (сами адреса не отдаются).
pub async fn channel_sources(
    State(node): State<Arc<Node>>,
    Path(id): Path<i64>,
) -> AppResult<Json<Value>> {
    let child = child(&node);
    let conn = node.db.lock().expect("db lock");
    visible(&conn, id, child)?;
    Ok(Json(json!({ "sources": sources_of(&conn, id, child)? })))
}

/// Имя канала без значков-пометок: «Матч! Планета Ⓢ» и «Матч! Планета» — один канал. «HD» и «+2» — разные.
fn twin_key(name: &str) -> String {
    let plain: String = name
        .chars()
        .filter(|c| !('\u{2460}'..='\u{24ff}').contains(c))
        .filter(|c| c.is_alphanumeric() || c.is_whitespace() || *c == '+')
        .collect();
    name_key(&plain)
}

/// Сколько адресов каналов-двойников добавлять к своим, чтобы не перебирать весь список.
const MAX_TWIN_SOURCES: usize = 12;

/// Адреса канала и его двойников из всех списков (сначала из своего): сначала живые (свои, потом двойников), потом остальные.
/// Детскому профилю — только из разрешённых ему каналов.
fn sources_of(conn: &rusqlite::Connection, id: i64, child: bool) -> AppResult<Vec<i64>> {
    let (playlist, name): (i64, String) = conn.query_row(
        "SELECT playlist_id, name FROM iptv_channels WHERE id=?1",
        params![id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let key = twin_key(&name);
    let mut channels = vec![id];
    if !key.is_empty() {
        let mut stmt = conn.prepare(
            "SELECT id, name FROM iptv_channels
             WHERE id<>?2 AND (?3=0 OR child_allowed=1) ORDER BY playlist_id<>?1, id",
        )?;
        let rows = stmt.query_map(params![playlist, id, child], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (other, other_name) = row?;
            if twin_key(&other_name) == key {
                channels.push(other);
            }
        }
    }
    let mut stmt =
        conn.prepare("SELECT id, dead FROM iptv_urls WHERE channel_id=?1 ORDER BY id")?;
    let mut found: Vec<(bool, bool, i64)> = Vec::new();
    let mut twins = 0;
    for channel in channels {
        let rows = stmt.query_map(params![channel], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?))
        })?;
        for row in rows {
            let (source, dead) = row?;
            let twin = channel != id;
            if twin && twins >= MAX_TWIN_SOURCES {
                break;
            }
            twins += usize::from(twin);
            found.push((dead, twin, source));
        }
    }
    found.sort();
    Ok(found.into_iter().map(|(_, _, source)| source).collect())
}

// ---------------------------------------------------------------- Поток

fn source(node: &Node, id: i64) -> AppResult<(Url, Ask)> {
    let child = child(node);
    let conn = node.db.lock().expect("db lock");
    let (channel, url, ask) = conn
        .query_row(
            "SELECT channel_id, url, user_agent, referer FROM iptv_urls WHERE id=?1",
            params![id],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    Ask {
                        user_agent: r.get(2)?,
                        referer: r.get(3)?,
                    },
                ))
            },
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("channel not found"))?;
    visible(&conn, channel, child)?;
    Ok((check_url(&url).ok_or_else(bad_address)?, ask))
}

fn mark_dead(node: &Node, id: i64, dead: bool) {
    if let Ok(conn) = node.db.lock() {
        let _ = conn.execute(
            "UPDATE iptv_urls SET dead=?1 WHERE id=?2 AND dead<>?1",
            params![dead, id],
        );
    }
}

fn signing_key() -> &'static ring::hmac::Key {
    static KEY: OnceLock<ring::hmac::Key> = OnceLock::new();
    KEY.get_or_init(|| {
        ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &crate::crypto::random_bytes(32))
    })
}

fn sign(source: i64, url: &str) -> String {
    let tag = ring::hmac::sign(signing_key(), format!("{source}\n{url}").as_bytes());
    crate::crypto::b64url_encode(tag.as_ref())
}

fn verified(source: i64, url: &str, signature: &str) -> bool {
    crate::crypto::b64url_decode(signature).is_ok_and(|tag| {
        ring::hmac::verify(signing_key(), format!("{source}\n{url}").as_bytes(), &tag).is_ok()
    })
}

fn hop_link(source: i64, base: &Url, reference: &str) -> Option<String> {
    let url = base.join(reference).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let url = url.to_string();
    Some(format!(
        "/api/iptv/hop/{source}?u={}&s={}",
        crate::crypto::b64url_encode(url.as_bytes()),
        sign(source, &url)
    ))
}

/// Переписывает ссылки HLS-плейлиста на подписанные ссылки узла. `data:` и `skd:` остаются как есть.
fn rewrite_manifest(source: i64, base: &Url, text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !trimmed.starts_with('#') {
            // Ссылку с чужой схемой не передаём странице вовсе.
            out.push_str(&hop_link(source, base, trimmed).unwrap_or_default());
        } else if let Some(start) = trimmed.find("URI=\"").map(|i| i + 5) {
            match trimmed[start..].find('"') {
                Some(len) => {
                    let reference = &trimmed[start..start + len];
                    let link = if reference.starts_with("data:") || reference.starts_with("skd:") {
                        reference.to_string()
                    } else {
                        hop_link(source, base, reference).unwrap_or_default()
                    };
                    out.push_str(&trimmed[..start]);
                    out.push_str(&link);
                    out.push_str(&trimmed[start + len..]);
                }
                None => out.push_str(trimmed),
            }
        } else {
            out.push_str(trimmed);
        }
        out.push('\n');
    }
    out
}

fn content_type(resp: &reqwest::Response) -> String {
    resp.headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// Что это: `hls`, `dash`, `ts` (непрерывный MPEG-TS) или `file` (обычное видео).
fn kind_of(url: &Url, content_type: &str, head: &[u8]) -> Option<&'static str> {
    let path = url.path().to_ascii_lowercase();
    if head.starts_with(b"#EXTM3U") || head.starts_with(b"\xef\xbb\xbf#EXTM3U") {
        return Some("hls");
    }
    // Список частей MPEG-DASH — не поток: иначе он считался бы MPEG-TS.
    if content_type.contains("dash+xml") || path.ends_with(".mpd") && head.first() != Some(&0x47) {
        return Some("dash");
    }
    if content_type.starts_with("text/") || content_type.contains("json") {
        // Страница с ошибкой вместо потока.
        return None;
    }
    if content_type.contains("mp2t") || path.ends_with(".ts") || head.first() == Some(&0x47) {
        return Some("ts");
    }
    if content_type.starts_with("video/")
        || content_type.starts_with("audio/")
        || [".mp4", ".m4v", ".webm", ".mp3", ".m4a", ".aac"]
            .iter()
            .any(|e| path.ends_with(e))
    {
        return Some("file");
    }
    Some("ts")
}

async fn probe(url: Url, ask: &Ask) -> AppResult<&'static str> {
    let (mut resp, url) = open(url, ask, None, allow_local()).await?;
    let kind = content_type(&resp);
    let head = next_chunk(&mut resp)
        .await?
        .ok_or_else(unreachable_source)?;
    kind_of(&url, &kind, &head).ok_or_else(unreachable_source)
}

#[derive(Deserialize)]
pub struct Converted {
    #[serde(default)]
    convert: u8,
    session: Option<String>,
}

/// GET /api/iptv/convert/{source} — тот же канал, преобразованный конвертером.
pub async fn convert(
    State(node): State<Arc<Node>>,
    Path(id): Path<i64>,
    Query(query): Query<Converted>,
) -> AppResult<Response> {
    let input = match query.session {
        Some(session) => {
            visible_source(&node, id)?;
            crate::converter::Input::Engine(crate::engine::ace_playback(&node, &session)?)
        }
        None => {
            let (url, ask) = source(&node, id)?;
            let (response, _) = open(url, &ask, None, allow_local()).await?;
            crate::converter::Input::Feed(response)
        }
    };
    crate::converter::convert(&node.data_dir, input).await
}

fn visible_source(node: &Node, id: i64) -> AppResult<()> {
    let child = child(node);
    let conn = node.db.lock().expect("db lock");
    let channel: i64 = conn
        .query_row(
            "SELECT channel_id FROM iptv_urls WHERE id=?1",
            params![id],
            |r| r.get(0),
        )
        .optional()?
        .ok_or_else(|| AppError::not_found("channel not found"))?;
    visible(&conn, channel, child)
}

/// POST /api/iptv/play/{source} — проверяет адрес и говорит, чем его играть. Неотвечающий адрес помечается.
pub async fn play(
    State(node): State<Arc<Node>>,
    Path(id): Path<i64>,
    Query(query): Query<Converted>,
) -> AppResult<Json<Value>> {
    let convert = query.convert == 1;
    if let Some(answer) = play_ace(&node, id, convert).await? {
        mark_watched(&node, id);
        return Ok(Json(answer));
    }
    let (url, ask) = source(&node, id)?;
    match probe(url, &ask).await {
        Ok(kind) => {
            mark_dead(&node, id, false);
            mark_watched(&node, id);
            // Конвертер берётся только за непрерывный MPEG-TS: плейлисты HLS он здесь не читает.
            let converter = kind == "ts" && crate::converter::installed(&node.data_dir);
            let url = if convert && converter {
                format!("/api/iptv/convert/{id}")
            } else {
                format!("/api/iptv/stream/{id}")
            };
            Ok(Json(
                json!({ "kind": kind, "url": url, "converter": converter }),
            ))
        }
        Err(e) => {
            mark_dead(&node, id, true);
            Err(e)
        }
    }
}

async fn relay(source_id: i64, url: Url, ask: Ask, headers: &HeaderMap) -> AppResult<Response> {
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let (mut resp, url) = open(url, &ask, range, allow_local()).await?;
    let kind = content_type(&resp);
    let first = next_chunk(&mut resp).await?.unwrap_or_default();
    let builder = Response::builder().header(header::CACHE_CONTROL, "no-store");
    if first.starts_with(b"#EXTM3U") || first.starts_with(b"\xef\xbb\xbf#EXTM3U") {
        let body = read_all(&mut resp, first.to_vec(), MAX_MANIFEST_BYTES).await?;
        let text = String::from_utf8_lossy(&body);
        let text = rewrite_manifest(source_id, &url, text.trim_start_matches('\u{feff}'));
        return builder
            .header(header::CONTENT_TYPE, "application/vnd.apple.mpegurl")
            .body(Body::from(text))
            .map_err(|_| AppError::internal("iptv response"));
    }
    if kind_of(&url, &kind, &first) == Some("dash") {
        let body = read_all(&mut resp, first.to_vec(), MAX_MANIFEST_BYTES).await?;
        let text = String::from_utf8_lossy(&body);
        let text =
            crate::iptv_dash::rewrite(&url, text.trim_start_matches('\u{feff}'), &|folder| {
                dash_link(source_id, folder)
            })
            .ok_or_else(unreachable_source)?;
        return builder
            .header(header::CONTENT_TYPE, "application/dash+xml")
            .body(Body::from(text))
            .map_err(|_| AppError::internal("iptv response"));
    }
    // Тип берём только «медийный»: чужая страница не должна открыться от имени узла.
    let kind = if kind.starts_with("video/") || kind.starts_with("audio/") {
        kind
    } else {
        "application/octet-stream".to_string()
    };
    let mut builder = builder
        .status(resp.status().as_u16())
        .header(header::CONTENT_TYPE, kind);
    for name in [
        header::CONTENT_LENGTH,
        header::CONTENT_RANGE,
        header::ACCEPT_RANGES,
    ] {
        if let Some(value) = resp.headers().get(&name) {
            builder = builder.header(name, value.clone());
        }
    }
    let stream =
        futures_util::stream::unfold((Some(first), resp), |(first, mut resp)| async move {
            if let Some(first) = first.filter(|b| !b.is_empty()) {
                return Some((Ok(first), (None, resp)));
            }
            match next_chunk(&mut resp).await {
                Ok(Some(chunk)) => Some((Ok(chunk), (None, resp))),
                Ok(None) => None,
                Err(_) => Some((
                    Err(std::io::Error::other("iptv source stalled")),
                    (None, resp),
                )),
            }
        });
    builder
        .body(Body::from_stream(stream))
        .map_err(|_| AppError::internal("iptv response"))
}

/// GET /api/iptv/stream/{source}
pub async fn stream(
    State(node): State<Arc<Node>>,
    Path(id): Path<i64>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let (url, ask) = source(&node, id)?;
    relay(id, url, ask, &headers).await
}

#[derive(Deserialize)]
pub struct Hop {
    u: String,
    s: String,
}

/// GET /api/iptv/hop/{source} — вложенная ссылка HLS, подписанная узлом.
pub async fn hop(
    State(node): State<Arc<Node>>,
    Path(id): Path<i64>,
    Query(hop): Query<Hop>,
    headers: HeaderMap,
) -> AppResult<Response> {
    let address = String::from_utf8(crate::crypto::b64url_decode(&hop.u)?)
        .map_err(|_| AppError::bad_request("bad link"))?;
    if !verified(id, &address, &hop.s) {
        return Err(AppError::forbidden(
            "the link was not issued by this device",
        ));
    }
    // Права и заголовки берём у канала: отозванное разрешение действует сразу.
    let (_, ask) = source(&node, id)?;
    let url = check_url(&address).ok_or_else(bad_address)?;
    relay(id, url, ask, &headers).await
}

/// Начало ссылки узла для папки DASH-списка. Подпись отличается от подписи ссылок HLS.
fn dash_link(source: i64, folder: &str) -> String {
    format!(
        "/api/iptv/dash/{source}/{}/{}/",
        crate::crypto::b64url_encode(folder.as_bytes()),
        sign(source, &format!("dash\n{folder}"))
    )
}

/// GET /api/iptv/dash/{source}/{folder}/{signature}/{*rest} — часть DASH-канала из подписанной папки.
pub async fn dash(
    State(node): State<Arc<Node>>,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
) -> AppResult<Response> {
    let raw = uri.path_and_query().map(|p| p.as_str()).unwrap_or_default();
    let mut parts = raw.splitn(8, '/').skip(4);
    let (id, folder, signature, rest) = (|| {
        Some((
            parts.next()?.parse::<i64>().ok()?,
            parts.next()?,
            parts.next()?,
            parts.next()?,
        ))
    })()
    .ok_or_else(|| AppError::bad_request("bad link"))?;
    let folder = String::from_utf8(crate::crypto::b64url_decode(folder)?)
        .map_err(|_| AppError::bad_request("bad link"))?;
    if !verified(id, &format!("dash\n{folder}"), signature) {
        return Err(AppError::forbidden(
            "the link was not issued by this device",
        ));
    }
    let (_, ask) = source(&node, id)?;
    // `./` не даёт имени с двоеточием стать отдельным адресом; выход из папки отсекается проверкой начала.
    let address = Url::parse(&folder)
        .ok()
        .and_then(|base| base.join(&format!("./{rest}")).ok())
        .filter(|url| url.as_str().starts_with(&folder))
        .ok_or_else(bad_address)?;
    let url = check_url(address.as_str()).ok_or_else(bad_address)?;
    relay(id, url, ask, &headers).await
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "\u{feff}#EXTM3U\n\
        #EXTINF:-1 tvg-id=\"a\" group-title=\"Спорт, футбол\",Матч  HD\n\
        http://example.com/a.m3u8\n\
        #EXTINF:-1,матч hd\n\
        #EXTGRP:Спорт\n\
        http://example.com/b.m3u8|User-Agent=Box&Referer=http://example.com/\n\
        #EXTINF:-1,Радио\n\
        udp://@239.0.0.1:1234\n";

    #[test]
    fn a_dash_folder_link_keeps_its_signature_when_a_name_is_added() {
        let folder = dash_link(7, "http://example.test/live/");
        assert!(
            folder.starts_with("/api/iptv/dash/7/") && folder.ends_with('/'),
            "{folder}"
        );
    }

    #[test]
    fn a_dash_list_is_not_taken_for_a_stream() {
        let url = Url::parse("http://example.test/live/manifest.mpd").unwrap();
        for kind in [
            "application/dash+xml",
            "text/xml",
            "application/octet-stream",
        ] {
            assert_eq!(kind_of(&url, kind, b"<?xml"), Some("dash"), "{kind}");
        }
        assert_eq!(kind_of(&url, "video/mp2t", b"\x47"), Some("ts"));
    }

    #[test]
    fn names_saved_through_the_console_are_repaired() {
        // «Матч! Футбол» в UTF-8, прочитанный как cp866.
        let garbled = |s: &str| -> String {
            s.bytes()
                .map(|b| match b {
                    0..=0x7F => b as char,
                    _ => CP866.chars().nth(usize::from(b - 0x80)).unwrap(),
                })
                .collect()
        };
        let name = "Матч! Футбол і Ще";
        assert!(garbled(name).contains('╨'));
        assert_eq!(ungarble(&garbled(name)), name);
        // Обычный текст и настоящие рамки не трогаем.
        assert_eq!(ungarble(name), name);
        assert_eq!(ungarble("╨ HD ╨"), "╨ HD ╨");
        assert_eq!(CP866.chars().count(), 128);
    }

    #[test]
    fn acestream_lines_are_channels() {
        let id = "0123456789ABCDEF0123456789abcdef01234567";
        let list = format!(
            "#EXTM3U\n#EXTINF:-1,Матч\nacestream://{id}\n#EXTINF:-1,Плохой\nacestream://123\n"
        );
        let (entries, skipped) = parse_m3u(&list).unwrap();
        assert_eq!((entries.len(), skipped), (1, 1));
        assert_eq!(
            entries[0].url,
            format!("acestream://{}", id.to_ascii_lowercase())
        );
        let low = id.to_ascii_lowercase();
        let local = format!("http://localhost:6878/ace/getstream?infohash={id}");
        assert_eq!(ace_link(&local), Some(format!("acestream:?infohash={low}")));
        let local = format!("http://127.0.0.1:6878/ace/manifest.m3u8?id={id}");
        assert_eq!(ace_link(&local), Some(format!("acestream://{low}")));
        // Только этот компьютер: чужой сервер остаётся обычным адресом.
        let other = format!("http://example.com/ace/getstream?id={id}");
        assert_eq!(ace_link(&other), None);
    }

    #[test]
    fn twins_differ_only_by_marks() {
        assert_eq!(twin_key("Матч! Планета Ⓢ"), twin_key("матч! планета"));
        assert_ne!(twin_key("Первый +2"), twin_key("Первый 2"));
        assert_ne!(twin_key("Матч! Планета HD"), twin_key("Матч! Планета"));
    }

    #[test]
    fn parses_names_groups_and_headers() {
        let (entries, skipped) = parse_m3u(LIST).unwrap();
        assert_eq!(skipped, 1);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "Матч  HD");
        assert_eq!(entries[0].group, "Спорт, футбол");
        assert_eq!(entries[1].group, "Спорт");
        assert_eq!(entries[1].user_agent, "Box");
        assert_eq!(entries[1].url, "http://example.com/b.m3u8");
        assert_eq!(name_key(&entries[0].name), name_key(&entries[1].name));
        assert!(parse_m3u("#EXTM3U\n#EXT-X-TARGETDURATION:4\n").is_err());
        assert!(parse_m3u("just text").is_err());
    }

    fn db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(crate::db::IPTV_SCHEMA).unwrap();
        conn.execute(
            "INSERT INTO iptv_playlists(id, name, updated_at) VALUES(1, 'x', 0)",
            [],
        )
        .unwrap();
        conn
    }

    fn entry(name: &str, url: &str) -> Entry {
        Entry {
            name: name.into(),
            url: url.into(),
            ..Default::default()
        }
    }

    fn query() -> ChannelQuery {
        ChannelQuery {
            playlist: None,
            group: None,
            q: String::new(),
            favorite: false,
            recent: false,
            offset: 0,
        }
    }

    #[test]
    fn marks_follow_the_name_and_child_sees_only_allowed() {
        let conn = db();
        let first = [entry("Мульт", "http://a/1"), entry("Новости", "http://a/2")];
        assert_eq!(store(&conn, 1, &first).unwrap(), 2);
        conn.execute("UPDATE iptv_channels SET child_allowed=1", [])
            .unwrap();
        // Один переименован, другой получил новый адрес.
        let second = [entry("Мульт", "http://a/9"), entry("Боевики", "http://a/2")];
        store(&conn, 1, &second).unwrap();
        let adult = channel_page(&conn, &query(), false).unwrap();
        assert_eq!(adult["total"], 2);
        let kid = channel_page(&conn, &query(), true).unwrap();
        assert_eq!(kid["total"], 1);
        assert_eq!(kid["channels"][0]["name"], "Мульт");
        assert_eq!(kid["groups"][0]["count"], 1);
        let hidden: i64 = conn
            .query_row(
                "SELECT id FROM iptv_channels WHERE name='Боевики'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(visible(&conn, hidden, true).is_err());
        assert!(visible(&conn, hidden, false).is_ok());
    }

    #[test]
    fn recent_channels_survive_a_refresh_and_child_sees_only_allowed() {
        let conn = db();
        let list = [
            entry("Первый", "http://a/1"),
            entry("Второй", "http://a/2"),
            entry("Третий", "http://a/3"),
        ];
        store(&conn, 1, &list).unwrap();
        conn.execute_batch(
            "UPDATE iptv_channels SET watched_at=10 WHERE name='Первый';
             UPDATE iptv_channels SET watched_at=20, child_allowed=1 WHERE name='Третий';",
        )
        .unwrap();
        store(&conn, 1, &list).unwrap();
        let mut q = query();
        q.recent = true;
        let page = channel_page(&conn, &q, false).unwrap();
        assert_eq!(page["total"], 2);
        assert_eq!(page["channels"][0]["name"], "Третий");
        assert_eq!(page["channels"][1]["name"], "Первый");
        let kid = channel_page(&conn, &q, true).unwrap();
        assert_eq!(kid["total"], 1);
    }

    #[test]
    fn big_playlist_is_stored_and_paged() {
        let conn = db();
        let many: Vec<Entry> = (0..30_000)
            .map(|i| entry(&format!("Канал {i}"), &format!("http://a/{i}")))
            .collect();
        assert_eq!(store(&conn, 1, &many).unwrap(), 30_000);
        let mut q = query();
        q.q = "КАНАЛ 2999".into();
        let page = channel_page(&conn, &q, false).unwrap();
        assert_eq!(page["total"], 11);
        q.q.clear();
        let page = channel_page(&conn, &q, false).unwrap();
        assert_eq!(page["channels"].as_array().unwrap().len() as i64, PAGE);
    }

    #[tokio::test]
    async fn local_and_home_addresses_are_refused() {
        for bad in [
            "http://127.0.0.1/x",
            "http://localhost:3900/api/status",
            "http://localhost./",
            "http://192.168.0.1/",
            "http://10.0.0.1/",
            "http://169.254.169.254/latest",
            "http://100.64.0.1/",
            "http://0/",
            "http://2130706433/",
            "http://0x7f000001/",
            "http://0177.0.0.1/",
            "http://127.1/",
            "http://[::1]/",
            "http://[fd00::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[::ffff:7f00:1]/",
        ] {
            let url = check_url(bad).unwrap();
            assert!(resolve(&url, false).await.is_err(), "{bad}");
        }
        assert!(check_url("file:///etc/passwd").is_none());
        assert!(check_url("ftp://example.com/").is_none());
    }

    #[tokio::test]
    async fn redirects_are_checked_and_limited() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let _ = sock.read(&mut buf).await;
                let req = String::from_utf8_lossy(&buf);
                let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
                let response = if path == "/to-file" {
                    "HTTP/1.1 302 Found\r\nLocation: file:///c:/windows/win.ini\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_string()
                } else if path == "/loop" {
                    "HTTP/1.1 302 Found\r\nLocation: /loop\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_string()
                } else {
                    "HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\nContent-Length: 1\r\nConnection: close\r\n\r\n\x47"
                        .to_string()
                };
                let _ = sock.write_all(response.as_bytes()).await;
            }
        });
        let base = Url::parse(&format!("http://{addr}/")).unwrap();
        let ask = Ask::default();
        let to_file = base.join("to-file").unwrap();
        assert!(
            open(to_file, &ask, None, true).await.is_err(),
            "a redirect to a non-http scheme must be refused"
        );
        let looped = base.join("loop").unwrap();
        assert!(
            open(looped, &ask, None, true).await.is_err(),
            "endless redirects must stop"
        );
        server.abort();
    }

    #[test]
    fn playlist_over_limit_is_refused() {
        let mut text = String::from("#EXTM3U\n");
        for i in 0..=MAX_ENTRIES {
            text.push_str(&format!("#EXTINF:-1,Канал {i}\nhttp://a.example/{i}\n"));
        }
        let err = parse_m3u(&text).unwrap_err();
        assert_eq!(err.code, Some("iptv_too_large"));
    }

    #[test]
    fn store_does_not_create_channels_for_a_missing_playlist() {
        let conn = db();
        let entries = [entry("Канал", "http://a.example/1")];
        let result = store(&conn, 999, &entries);
        let orphans: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM iptv_channels WHERE playlist_id=999",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(
            result.is_err() || orphans == 0,
            "channels were created for a playlist that does not exist: {orphans}"
        );
    }

    #[test]
    fn manifest_links_are_signed_and_bound_to_the_channel() {
        let base = Url::parse("http://cdn.example.com/live/index.m3u8").unwrap();
        let text = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"\n#EXTINF:4,\nseg1.ts\nfile:///c:/x\n";
        let out = rewrite_manifest(7, &base, text);
        assert!(!out.contains("cdn.example.com"));
        assert!(!out.contains("file:"));
        assert_eq!(out.matches("/api/iptv/hop/7?u=").count(), 2);
        let address = "http://cdn.example.com/live/seg1.ts";
        assert!(verified(7, address, &sign(7, address)));
        assert!(!verified(8, address, &sign(7, address)));
        assert!(!verified(7, "http://192.168.0.1/", &sign(7, address)));
    }
}
