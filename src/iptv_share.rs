//! Передача своих списков ТВ между устройствами семьи: на одном взрослый включает «Поделиться», на другом нажимает
//! «Загрузить». Передаются плейлисты с отметками каналов, свои ресурсы кинотеатра и настройки Торрент-ТВ.
//! Для передачи кому-то другому — файл: отдельно IPTV и отдельно Торрент-ТВ, без разрешений детям и адресов движков.
//!
//! По сети — только семья (подпись активного устройства сети; контакты сюда не проходят) и только по TLS: в адресах плейлистов
//! бывают ключи доступа. Ничего не уходит само — пока не включено здесь и не запрошено там.
//! Всё полученное проверяется так же, как введённое руками.

use crate::api::PeerTls;
use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::{Extension, Json};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

const SETTING: &str = "iptv_share";
const OFFER_PATH: &str = "/api/peer/iptv/offer";
const BUNDLE_PATH: &str = "/api/peer/iptv/bundle";
const MAX_BUNDLE_BYTES: usize = 64 * 1024 * 1024;
const OFFER_TIMEOUT: Duration = Duration::from_secs(8);
const BUNDLE_TIMEOUT: Duration = Duration::from_secs(120);

// Без `Debug`: адреса не должны случайно попасть в журнал.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub(crate) struct Bundle {
    pub playlists: Vec<SharedPlaylist>,
    pub sources: Vec<(String, String)>,
    pub engine: Option<SharedEngine>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub(crate) struct SharedPlaylist {
    pub name: String,
    pub url: Option<String>,
    pub channels: Vec<SharedChannel>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub(crate) struct SharedChannel {
    pub name: String,
    pub group: String,
    pub favorite: bool,
    pub child_allowed: bool,
    /// (адрес, User-Agent, Referer)
    pub addresses: Vec<(String, String, String)>,
}

/// Настройки Торрент-ТВ. Адреса «этот компьютер» не передаются: у получателя они указывали бы на него самого.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub(crate) struct SharedEngine {
    pub torrserver_url: String,
    pub acestream_url: String,
    /// TorrServer этого компьютера открыт домашней сети: получатель подставит его адрес.
    pub torrserver_lan_port: Option<u16>,
}

fn adult(node: &Node) -> AppResult<()> {
    crate::child_mode::require_adult(node, "/api/iptv/share")
}

fn shared(node: &Node) -> bool {
    matches!(node.get_setting(SETTING), Ok(Some(v)) if v == "1")
}

/// Другие активные устройства семьи с известным адресом: (id, имя, адрес).
fn family(node: &Node) -> AppResult<Vec<(String, String, String)>> {
    let me = node.identity().device_id;
    let conn = node.db.lock().expect("db lock");
    let mut stmt = conn.prepare(
        "SELECT device_id, name, address FROM devices
         WHERE status='active' AND address IS NOT NULL AND address<>'' AND device_id<>?1 ORDER BY name",
    )?;
    let list = stmt
        .query_map(params![me], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(list)
}

// ---------------------------------------------------------------- Что отдаём

fn playlists_out(conn: &Connection) -> AppResult<Vec<SharedPlaylist>> {
    let lists: Vec<(i64, String, Option<String>)> = conn
        .prepare("SELECT id, name, url FROM iptv_playlists ORDER BY id")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    let mut stmt = conn.prepare(
        "SELECT c.id, c.name, c.grp, c.favorite, c.child_allowed, u.url, u.user_agent, u.referer
         FROM iptv_channels c JOIN iptv_urls u ON u.channel_id=c.id
         WHERE c.playlist_id=?1 ORDER BY c.id, u.id",
    )?;
    let mut out = Vec::new();
    for (id, name, url) in lists {
        let mut channels: Vec<SharedChannel> = Vec::new();
        let mut last = None;
        let mut rows = stmt.query(params![id])?;
        while let Some(r) = rows.next()? {
            let channel: i64 = r.get(0)?;
            if last != Some(channel) {
                last = Some(channel);
                channels.push(SharedChannel {
                    name: r.get(1)?,
                    group: r.get(2)?,
                    favorite: r.get(3)?,
                    child_allowed: r.get(4)?,
                    addresses: Vec::new(),
                });
            }
            if let Some(channel) = channels.last_mut() {
                channel.addresses.push((r.get(5)?, r.get(6)?, r.get(7)?));
            }
        }
        out.push(SharedPlaylist {
            name,
            url,
            channels,
        });
    }
    Ok(out)
}

fn engine_out(node: &Node) -> AppResult<Option<SharedEngine>> {
    let config = crate::engine::config(node)?;
    if !config.enabled {
        return Ok(None);
    }
    let away = |address: &str| {
        let local = reqwest::Url::parse(address).ok().is_none_or(|u| {
            matches!(
                u.host_str(),
                Some("localhost" | "127.0.0.1" | "[::1]") | None
            )
        });
        if local {
            String::new()
        } else {
            address.to_string()
        }
    };
    Ok(Some(SharedEngine {
        torrserver_url: away(&config.torrserver_url),
        acestream_url: away(&config.acestream_url),
        torrserver_lan_port: crate::engine_addon::lan_port(node),
    }))
}

fn build(node: &Node) -> AppResult<Bundle> {
    let engine = engine_out(node)?;
    let conn = node.db.lock().expect("db lock");
    Ok(Bundle {
        playlists: playlists_out(&conn)?,
        sources: crate::video_sources::export(&conn)?,
        engine,
    })
}

/// Общая проверка запроса соседнего устройства.
fn admit(
    node: &Node,
    headers: &HeaderMap,
    tls: Option<Extension<PeerTls>>,
    path: &str,
    body: &[u8],
) -> AppResult<()> {
    crate::sync::verify_peer_request(node, headers, "POST", path, body)?;
    if !tls.is_some_and(|Extension(PeerTls(on))| on) {
        return Err(AppError::forbidden("this device must connect over TLS"));
    }
    if !shared(node) || crate::child_mode::is_child(node) {
        return Err(AppError::forbidden("this device does not share TV lists"));
    }
    Ok(())
}

pub(crate) async fn peer_offer(
    State(node): State<Arc<Node>>,
    tls: Option<Extension<PeerTls>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> AppResult<Json<Value>> {
    admit(&node, &headers, tls, OFFER_PATH, &body)?;
    let engine = crate::engine::config(&node)?.enabled;
    let conn = node.db.lock().expect("db lock");
    let count = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0));
    Ok(Json(json!({
        "playlists": count("SELECT COUNT(*) FROM iptv_playlists")?,
        "channels": count("SELECT COUNT(*) FROM iptv_channels")?,
        "sources": count("SELECT COUNT(*) FROM video_sources")?,
        "torrent": engine,
    })))
}

pub(crate) async fn peer_bundle(
    State(node): State<Arc<Node>>,
    tls: Option<Extension<PeerTls>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> AppResult<Json<Bundle>> {
    admit(&node, &headers, tls, BUNDLE_PATH, &body)?;
    tokio::task::spawn_blocking(move || build(&node).map(Json))
        .await
        .map_err(|e| AppError::internal(format!("iptv share: {e}")))?
}

// ---------------------------------------------------------------- Получение

/// Запрос к соседнему устройству по TLS; ответ читается не больше предела.
async fn ask(node: &Node, address: &str, path: &str, limit: Duration) -> AppResult<Vec<u8>> {
    let silent = || {
        AppError::new(StatusCode::BAD_GATEWAY, "the device did not answer")
            .with_code("share_unreachable")
    };
    let url = format!("{}{path}", address.trim_end_matches('/'));
    tokio::time::timeout(limit, async {
        let mut resp = crate::sync::signed_post_tls(node, &url, json!({}))
            .await
            .map_err(|_| silent())?
            .ok_or_else(silent)?;
        if resp.status() == StatusCode::FORBIDDEN {
            return Err(
                AppError::conflict("the device does not share TV lists").with_code("share_off")
            );
        }
        if !resp.status().is_success() {
            return Err(silent());
        }
        let mut out = Vec::new();
        while let Some(chunk) = resp.chunk().await.map_err(|_| silent())? {
            out.extend_from_slice(&chunk);
            if out.len() > MAX_BUNDLE_BYTES {
                return Err(
                    AppError::bad_request("the lists are too large").with_code("share_too_large")
                );
            }
        }
        Ok(out)
    })
    .await
    .map_err(|_| silent())?
}

/// GET /api/iptv/share
pub async fn status(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    adult(&node)?;
    let family = !family(&node)?.is_empty();
    let (iptv, torrent) = {
        let conn = node.db.lock().expect("db lock");
        let lists = playlists_out(&conn)?;
        (
            lists.iter().any(|p| !is_torrent(p))
                || !crate::video_sources::export(&conn)?.is_empty(),
            lists.iter().any(is_torrent),
        )
    };
    Ok(Json(json!({
        "on": shared(&node),
        "family": family,
        "iptv": iptv,
        "torrent": torrent || crate::engine::config(&node)?.enabled,
    })))
}

#[derive(Deserialize)]
pub struct ShareBody {
    on: bool,
}

/// PUT /api/iptv/share — давать ли свои списки семье.
pub async fn set(
    State(node): State<Arc<Node>>,
    Json(body): Json<ShareBody>,
) -> AppResult<Json<Value>> {
    adult(&node)?;
    node.set_setting(SETTING, if body.on { "1" } else { "0" })?;
    status(State(node)).await
}

/// POST /api/iptv/share/find — кто из семьи сейчас делится.
pub async fn find(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    adult(&node)?;
    let devices = family(&node)?;
    let asked = devices.len();
    let offers = futures_util::future::join_all(devices.into_iter().map(|(id, name, address)| {
        let node = Arc::clone(&node);
        async move {
            let bytes = ask(&node, &address, OFFER_PATH, OFFER_TIMEOUT).await.ok()?;
            let mut offer: Value = serde_json::from_slice(&bytes).ok()?;
            let object = offer.as_object_mut()?;
            object.insert("device_id".into(), json!(id));
            object.insert("name".into(), json!(name));
            Some(offer)
        }
    }))
    .await;
    let offers: Vec<Value> = offers.into_iter().flatten().collect();
    Ok(Json(json!({ "offers": offers, "asked": asked })))
}

#[derive(Deserialize)]
pub struct LoadBody {
    device_id: String,
}

/// Настройки движка отправителя поверх своих. Возвращает `true`, если движок у него есть, но домашней сети закрыт.
/// `from = None` — из файла (чужой или старый): заданные здесь адреса он не заменяет.
async fn apply_engine(node: &Node, from: Option<&str>, theirs: SharedEngine) -> AppResult<bool> {
    let mut mine = crate::engine::config(node)?;
    mine.enabled = true;
    let default = crate::engine::Config::default();
    let replace =
        |current: &str, usual: &str| from.is_some() || current.is_empty() || current == usual;
    let replace_torr = replace(&mine.torrserver_url, &default.torrserver_url);
    let replace_ace = replace(&mine.acestream_url, &default.acestream_url);
    let lan = theirs.torrserver_lan_port.and_then(|port| {
        let url = reqwest::Url::parse(from?).ok()?;
        Some(format!("http://{}:{port}", url.host_str()?))
    });
    // Свой установленный движок не заменяется чужим.
    let own = crate::engine_addon::installed(&node.data_dir);
    let mut got = false;
    let torr = lan.or_else(|| (!theirs.torrserver_url.is_empty()).then_some(theirs.torrserver_url));
    if let Some(address) = torr.filter(|_| !own && replace_torr) {
        if let Ok(address) = crate::engine::checked_address(&address).await {
            mine.torrserver_url = address;
            got = true;
        }
    }
    if !theirs.acestream_url.is_empty() && replace_ace {
        if let Ok(address) = crate::engine::checked_address(&theirs.acestream_url).await {
            mine.acestream_url = address;
            got = true;
        }
    }
    crate::engine::save(node, &mine)?;
    Ok(from.is_some() && !got && !own)
}

/// POST /api/iptv/share/load — забрать списки и настройки у выбранного устройства.
pub async fn load(
    State(node): State<Arc<Node>>,
    Json(body): Json<LoadBody>,
) -> AppResult<Json<Value>> {
    adult(&node)?;
    let address = family(&node)?
        .into_iter()
        .find(|(id, _, _)| *id == body.device_id)
        .map(|(_, _, address)| address)
        .ok_or_else(|| AppError::not_found("device not found"))?;
    let bytes = ask(&node, &address, BUNDLE_PATH, BUNDLE_TIMEOUT).await?;
    let bundle: Bundle = serde_json::from_slice(&bytes).map_err(|_| {
        AppError::new(StatusCode::BAD_GATEWAY, "bad answer").with_code("share_unreachable")
    })?;
    take(&node, bundle, Some(&address)).await
}

async fn take(node: &Arc<Node>, bundle: Bundle, from: Option<&str>) -> AppResult<Json<Value>> {
    let worker = Arc::clone(node);
    let (mut result, engine) = tokio::task::spawn_blocking(move || {
        let conn = worker.db.lock().expect("db lock");
        let (playlists, channels, refused) = crate::iptv::take_shared(&conn, &bundle.playlists)?;
        let sources = crate::video_sources::add_missing(&conn, &bundle.sources)?;
        Ok::<_, AppError>((
            json!({
                "playlists": playlists,
                "channels": channels,
                "refused": refused,
                "sources": sources,
            }),
            bundle.engine,
        ))
    })
    .await
    .map_err(|e| AppError::internal(format!("iptv share: {e}")))??;
    let torrent = engine.is_some();
    let closed = match engine {
        Some(theirs) => apply_engine(node, from, theirs).await?,
        None => false,
    };
    result["torrent"] = json!(torrent);
    result["engine_closed"] = json!(closed);
    Ok(Json(result))
}

// ---------------------------------------------------------------- Файл

const FILE_FORMAT: &str = "multistation-tv";

#[derive(Serialize, Deserialize)]
struct FileDoc {
    format: String,
    #[serde(flatten)]
    bundle: Bundle,
}

/// Список Торрент-ТВ: в нём больше половины адресов — Ace Stream.
fn is_torrent(playlist: &SharedPlaylist) -> bool {
    let addresses = playlist.channels.iter().flat_map(|c| &c.addresses);
    let (ace, all) = addresses.fold((0, 0), |(ace, all), a| {
        (ace + usize::from(a.0.starts_with("acestream:")), all + 1)
    });
    ace * 2 > all
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    Iptv,
    Torrent,
}

#[derive(Deserialize)]
pub struct ExportQuery {
    kind: Part,
}

/// GET /api/iptv/export?kind=iptv|torrent — файл для передачи.
pub async fn export(
    State(node): State<Arc<Node>>,
    Query(query): Query<ExportQuery>,
) -> AppResult<impl IntoResponse> {
    adult(&node)?;
    let torrent = query.kind == Part::Torrent;
    let text = tokio::task::spawn_blocking(move || {
        let mut bundle = build(&node)?;
        bundle.playlists.retain(|p| is_torrent(p) == torrent);
        // Что смотреть детям, каждая семья решает сама.
        for channel in bundle.playlists.iter_mut().flat_map(|p| &mut p.channels) {
            channel.child_allowed = false;
        }
        if torrent {
            bundle.sources.clear();
            // Адреса домашней сети чужому человеку бесполезны: передаётся только то, что модуль включён.
            bundle.engine = bundle.engine.map(|_| SharedEngine::default());
        } else {
            bundle.engine = None;
        }
        serde_json::to_string(&FileDoc {
            format: FILE_FORMAT.into(),
            bundle,
        })
        .map_err(|_| AppError::internal("iptv export"))
    })
    .await
    .map_err(|e| AppError::internal(format!("iptv export: {e}")))??;
    let name = if torrent {
        "attachment; filename=\"multistation-torrent-tv.json\""
    } else {
        "attachment; filename=\"multistation-iptv.json\""
    };
    Ok((
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CONTENT_DISPOSITION, name),
        ],
        text,
    ))
}

#[derive(Deserialize)]
pub struct ImportBody {
    content: String,
}

/// POST /api/iptv/import — загрузить из такого файла.
pub async fn import(
    State(node): State<Arc<Node>>,
    Json(body): Json<ImportBody>,
) -> AppResult<Json<Value>> {
    adult(&node)?;
    let wrong = || AppError::bad_request("not a TV lists file").with_code("share_bad_file");
    if body.content.len() > MAX_BUNDLE_BYTES {
        return Err(AppError::bad_request("the lists are too large").with_code("share_too_large"));
    }
    let doc: FileDoc = tokio::task::spawn_blocking(move || {
        serde_json::from_str(body.content.trim_start_matches('\u{feff}'))
    })
    .await
    .map_err(|e| AppError::internal(format!("iptv import: {e}")))?
    .map_err(|_| wrong())?;
    if doc.format != FILE_FORMAT {
        return Err(wrong());
    }
    take(&node, doc.bundle, None).await
}

/// Есть ли уже плейлист с этим адресом (или с этим названием, если он из файла).
pub(crate) fn same_playlist(
    conn: &Connection,
    name: &str,
    url: Option<&str>,
) -> AppResult<Option<i64>> {
    let found = match url {
        Some(url) => conn.query_row(
            "SELECT id FROM iptv_playlists WHERE url=?1",
            params![url],
            |r| r.get(0),
        ),
        None => conn.query_row(
            "SELECT id FROM iptv_playlists WHERE url IS NULL AND name=?1",
            params![name],
            |r| r.get(0),
        ),
    };
    Ok(found.optional()?)
}
