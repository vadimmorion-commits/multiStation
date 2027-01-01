//! Необязательный модуль «Торрент-ТВ»: подключение к внешнему движку, который пользователь ставит сам
//! (TorrServer или Ace Stream). Своего торрент-движка, поиска, каталогов, трекеров и адресов в программе нет:
//! пользователь вставляет свою ссылку `magnet:` или `acestream://`, узел передаёт её движку и показывает поток.
//!
//! Модуль выключен, пока взрослый не включит его в настройках; детскому профилю он закрыт целиком. Движок может
//! стоять только на этом компьютере или в домашней сети: узел соединяется лишь с такими адресами, идёт только по
//! путям самого движка (чужой сервер из ответа движка или переадресации отбрасывается) и не отдаёт странице
//! адресов для самостоятельной загрузки, кроме кнопки «Открыть в другой программе».
//!
//! Ссылки пользователя и адреса движка не попадают в тексты ошибок и журналы. Открытые ссылки живут только в
//! памяти и не сохраняются.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::body::{Body, Bytes};
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::Response;
use axum::Json;
use reqwest::Url;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const CONFIG_KEY: &str = "engine_config";
const MAX_LINK_CHARS: usize = 4096;
const MAX_ANSWER_BYTES: usize = 2 * 1024 * 1024;
const MAX_FILES: usize = 2000;
/// Открытых ссылок одновременно; при переполнении забывается самая старая.
const MAX_SESSIONS: usize = 16;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// Ответ движка на команду.
const API_TIMEOUT: Duration = Duration::from_secs(30);
/// Поток торрента может подолгу молчать, пока движок находит раздающих.
const STREAM_TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub enabled: bool,
    /// Пустая строка — этот движок не используется.
    pub torrserver_url: String,
    pub acestream_url: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            enabled: false,
            torrserver_url: "http://127.0.0.1:8090".into(),
            acestream_url: "http://127.0.0.1:6878".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    TorrServer,
    AceStream,
}

#[derive(Debug, PartialEq, Eq)]
enum Link {
    Magnet {
        uri: String,
        hash: String,
    },
    Ace(String),
    /// Ace Stream по infohash: так канал записан в списках с адресом движка.
    AceHash(String),
}

fn bad_address() -> AppError {
    AppError::bad_request("the engine must be on this computer or in the home network")
        .with_code("engine_bad_address")
}

fn bad_link() -> AppError {
    AppError::bad_request("paste a magnet: or acestream:// link").with_code("engine_bad_link")
}

fn unreachable_engine() -> AppError {
    AppError::new(StatusCode::BAD_GATEWAY, "the engine did not answer")
        .with_code("engine_unreachable")
}

fn engine_off() -> AppError {
    AppError::conflict("the module is turned off").with_code("engine_off")
}

fn parse_link(text: &str) -> AppResult<Link> {
    let text = text.trim();
    if text.is_empty()
        || text.chars().count() > MAX_LINK_CHARS
        || text.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err(bad_link());
    }
    let is_hex40 = |s: &str| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit());
    let lower = text.to_ascii_lowercase();
    if let Some(id) = lower.strip_prefix("acestream://") {
        let id = id.trim_end_matches('/');
        return if is_hex40(id) {
            Ok(Link::Ace(id.to_string()))
        } else {
            Err(bad_link())
        };
    }
    if let Some(id) = lower.strip_prefix("acestream:?infohash=") {
        return if is_hex40(id) {
            Ok(Link::AceHash(id.to_string()))
        } else {
            Err(bad_link())
        };
    }
    if let Some(query) = lower.strip_prefix("magnet:?") {
        let hash = query
            .split('&')
            .find_map(|p| p.strip_prefix("xt=urn:btih:"))
            .ok_or_else(bad_link)?;
        let base32 = hash.len() == 32 && hash.bytes().all(|b| b.is_ascii_alphanumeric());
        if !is_hex40(hash) && !base32 {
            return Err(bad_link());
        }
        return Ok(Link::Magnet {
            uri: text.to_string(),
            hash: hash.to_string(),
        });
    }
    Err(bad_link())
}

/// Этот компьютер или домашняя сеть. Адреса провайдера, «link-local» и весь интернет — нет.
fn home_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private(),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => home_ip(IpAddr::V4(v4)),
            None => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00,
        },
    }
}

/// Адрес движка: только схема, сервер и порт.
fn parse_origin(text: &str) -> Option<Url> {
    let url = Url::parse(text.trim()).ok()?;
    let plain = matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none();
    plain.then_some(url)
}

async fn resolve(origin: &Url) -> AppResult<Vec<SocketAddr>> {
    let host = origin.host_str().ok_or_else(bad_address)?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let port = origin.port_or_known_default().unwrap_or(80);
    let addrs: Vec<SocketAddr> =
        tokio::time::timeout(CONNECT_TIMEOUT, tokio::net::lookup_host((host, port)))
            .await
            .map_err(|_| unreachable_engine())?
            .map_err(|_| unreachable_engine())?
            .collect();
    if addrs.is_empty() {
        return Err(unreachable_engine());
    }
    if !addrs.iter().all(|a| home_ip(a.ip())) {
        return Err(bad_address());
    }
    Ok(addrs)
}

/// Путь и запрос из ссылки движка. Сервер из неё не используется: соединяемся только с заданным адресом.
fn on_origin(origin: &Url, reference: &str) -> Option<Url> {
    let url = origin.join(reference).ok()?;
    let mut out = origin.clone();
    out.set_path(url.path());
    out.set_query(url.query());
    Some(out)
}

async fn send(
    origin: &Url,
    mut url: Url,
    body: Option<&Value>,
    range: Option<&str>,
    wait: Duration,
) -> AppResult<reqwest::Response> {
    let addrs = resolve(origin).await?;
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .resolve_to_addrs(origin.host_str().unwrap_or_default(), &addrs)
        .connect_timeout(CONNECT_TIMEOUT)
        .build()
        .map_err(|_| AppError::internal("engine client"))?;
    for _ in 0..4 {
        let mut req = match body {
            Some(body) => client.post(url.clone()).json(body),
            None => client.get(url.clone()),
        };
        if let Some(range) = range {
            req = req.header(header::RANGE, range);
        }
        let resp = tokio::time::timeout(wait, req.send())
            .await
            .map_err(|_| unreachable_engine())?
            .map_err(|_| unreachable_engine())?;
        if resp.status().is_redirection() {
            url = resp
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| url.join(v).ok())
                .and_then(|v| on_origin(origin, v.as_str()))
                .ok_or_else(unreachable_engine)?;
            continue;
        }
        if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
            return Err(
                AppError::new(StatusCode::BAD_GATEWAY, "the engine asks for a password")
                    .with_code("engine_auth"),
            );
        }
        if !resp.status().is_success() {
            return Err(unreachable_engine());
        }
        return Ok(resp);
    }
    Err(unreachable_engine())
}

async fn read_text(mut resp: reqwest::Response) -> AppResult<String> {
    let mut body = Vec::new();
    while let Some(chunk) = tokio::time::timeout(API_TIMEOUT, resp.chunk())
        .await
        .map_err(|_| unreachable_engine())?
        .map_err(|_| unreachable_engine())?
    {
        body.extend_from_slice(&chunk);
        if body.len() > MAX_ANSWER_BYTES {
            return Err(unreachable_engine());
        }
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

async fn ask_json(origin: &Url, url: Url, body: Option<&Value>) -> AppResult<Value> {
    let resp = send(origin, url, body, None, API_TIMEOUT).await?;
    serde_json::from_str(&read_text(resp).await?).map_err(|_| unreachable_engine())
}

fn path(origin: &Url, path: &str, query: &[(&str, &str)]) -> Url {
    let mut url = origin.clone();
    url.set_path(path);
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
    }
    url
}

/// Ответ движка на проверку связи: его версия.
async fn version(kind: Kind, origin: &Url) -> AppResult<String> {
    let text = match kind {
        Kind::TorrServer => {
            let resp = send(
                origin,
                path(origin, "/echo", &[]),
                None,
                None,
                CONNECT_TIMEOUT,
            )
            .await?;
            read_text(resp).await?
        }
        Kind::AceStream => {
            let url = path(origin, "/webui/api/service", &[("method", "get_version")]);
            ask_json(origin, url, None).await?["result"]["version"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        }
    };
    let text = text.trim();
    // Страница другого сервера на этом порту — не движок.
    if text.is_empty() || text.len() > 64 || text.contains(['<', '{']) {
        return Err(unreachable_engine());
    }
    Ok(text.to_string())
}

// ---------------------------------------------------------------- Открытые ссылки

#[derive(Debug, Clone, Serialize)]
struct FileItem {
    id: u64,
    name: String,
    size: u64,
    /// Чем играть: `ts` (непрерывный поток) или `file`.
    play: &'static str,
}

#[derive(Debug, Clone)]
struct Session {
    id: String,
    kind: Kind,
    origin: Url,
    title: String,
    /// TorrServer: хеш торрента и ссылка пользователя (в ней могут быть его трекеры).
    hash: String,
    link: String,
    /// Ace Stream: куда отправить «стоп» и откуда брать поток (пути на самом движке).
    command: Option<Url>,
    playback: Option<Url>,
    files: Vec<FileItem>,
}

impl Session {
    fn view(&self) -> Value {
        json!({
            "session": self.id,
            "kind": self.kind,
            "title": self.title,
            "ready": !self.files.is_empty(),
            "files": self.files,
        })
    }

    fn file_url(&self, file: u64) -> AppResult<Url> {
        let known = self.files.iter().any(|f| f.id == file);
        if !known {
            return Err(AppError::not_found("file not found"));
        }
        match self.kind {
            Kind::AceStream => self.playback.clone().ok_or_else(unreachable_engine),
            Kind::TorrServer => {
                let mut url = path(
                    &self.origin,
                    "/stream",
                    &[("link", &self.link), ("index", &file.to_string())],
                );
                url.query_pairs_mut().append_key_only("play");
                Ok(url)
            }
        }
    }
}

static SESSIONS: Mutex<Vec<Session>> = Mutex::new(Vec::new());

fn sessions() -> std::sync::MutexGuard<'static, Vec<Session>> {
    SESSIONS.lock().unwrap_or_else(|e| e.into_inner())
}

fn remember(session: Session) {
    let mut list = sessions();
    if list.len() >= MAX_SESSIONS {
        list.remove(0);
    }
    list.push(session);
}

fn find(id: &str) -> AppResult<Session> {
    sessions()
        .iter()
        .find(|s| s.id == id)
        .cloned()
        .ok_or_else(|| AppError::not_found("the link is not open").with_code("engine_no_session"))
}

/// Название для показа без служебных символов.
fn clean(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Видео и звук из списка файлов торрента; остальное (субтитры, картинки, тексты) не показываем.
fn media_files(status: &Value) -> Vec<FileItem> {
    status["file_stats"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let full = f["path"].as_str()?;
            let name = clean(full.rsplit(['/', '\\']).next().unwrap_or(full));
            let ext = name
                .rsplit('.')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            let play = match ext.as_str() {
                "ts" | "m2ts" => "ts",
                "mp4" | "m4v" | "mkv" | "webm" | "avi" | "mov" | "mpg" | "mpeg" | "wmv" | "flv"
                | "mp3" | "m4a" | "aac" | "flac" | "ogg" => "file",
                _ => return None,
            };
            Some(FileItem {
                id: f["id"].as_u64()?,
                size: f["length"].as_u64().unwrap_or(0),
                name,
                play,
            })
        })
        .take(MAX_FILES)
        .collect()
}

async fn torrserver_status(origin: &Url, hash: &str) -> AppResult<Value> {
    ask_json(
        origin,
        path(origin, "/torrents", &[]),
        Some(&json!({ "action": "get", "hash": hash })),
    )
    .await
}

// ---------------------------------------------------------------- Обработчики

pub(crate) fn config(node: &Node) -> AppResult<Config> {
    let conn = node.db.lock().expect("db lock");
    let text: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key=?1",
            params![CONFIG_KEY],
            |r| r.get(0),
        )
        .optional()?;
    Ok(text
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default())
}

fn adult(node: &Node) -> AppResult<()> {
    crate::child_mode::require_adult(node, "/api/engine")
}

fn enabled(node: &Node) -> AppResult<Config> {
    adult(node)?;
    let config = config(node)?;
    if !config.enabled {
        return Err(engine_off());
    }
    Ok(config)
}

pub(crate) fn save(node: &Node, next: &Config) -> AppResult<()> {
    let text = serde_json::to_string(next).map_err(|_| AppError::internal("engine config"))?;
    node.db.lock().expect("db lock").execute(
        "INSERT INTO settings(key, value) VALUES(?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value=?2",
        params![CONFIG_KEY, text],
    )?;
    Ok(())
}

/// Дополнение установило TorrServer: дальше используется он.
pub(crate) fn use_torrserver(node: &Node, address: &str) -> AppResult<()> {
    let mut next = config(node)?;
    next.torrserver_url = address.to_string();
    save(node, &next)
}

/// GET /api/engine
pub async fn config_get(State(node): State<Arc<Node>>) -> AppResult<Json<Config>> {
    adult(&node)?;
    Ok(Json(config(&node)?))
}

/// Приводит адрес движка к виду `http://сервер:порт` и проверяет, что он домашний. Пустой остаётся пустым.
pub(crate) async fn checked_address(text: &str) -> AppResult<String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(String::new());
    }
    let origin = parse_origin(text).ok_or_else(bad_address)?;
    match resolve(&origin).await {
        Ok(_) => {}
        // Имя пока не находится (компьютер с движком выключен) — проверим при подключении.
        Err(e) if e.code == Some("engine_unreachable") => {}
        Err(e) => return Err(e),
    }
    Ok(origin.as_str().trim_end_matches('/').to_string())
}

/// PUT /api/engine
pub async fn config_set(
    State(node): State<Arc<Node>>,
    Json(body): Json<Config>,
) -> AppResult<Json<Config>> {
    adult(&node)?;
    let next = Config {
        enabled: body.enabled,
        torrserver_url: checked_address(&body.torrserver_url).await?,
        acestream_url: checked_address(&body.acestream_url).await?,
    };
    save(&node, &next)?;
    if !next.enabled {
        sessions().clear();
        crate::engine_addon::stop();
    }
    Ok(Json(next))
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckKind {
    TorrServer,
    AceStream,
}

#[derive(Deserialize)]
pub struct CheckBody {
    kind: CheckKind,
    url: String,
}

/// POST /api/engine/check — отвечает ли движок по этому адресу (можно проверить до сохранения).
pub async fn check(
    State(node): State<Arc<Node>>,
    Json(body): Json<CheckBody>,
) -> AppResult<Json<Value>> {
    adult(&node)?;
    let kind = match body.kind {
        CheckKind::TorrServer => Kind::TorrServer,
        CheckKind::AceStream => Kind::AceStream,
    };
    let origin = parse_origin(&body.url).ok_or_else(bad_address)?;
    if kind == Kind::TorrServer {
        crate::engine_addon::ensure_running(&node.data_dir, origin.as_str()).await;
    }
    let version = version(kind, &origin).await?;
    Ok(Json(json!({ "ok": true, "version": version })))
}

#[derive(Deserialize)]
pub struct OpenBody {
    link: String,
}

fn origin_of(address: &str) -> AppResult<Url> {
    parse_origin(address).ok_or_else(|| {
        AppError::bad_request("this engine has no address in settings").with_code("engine_not_set")
    })
}

/// POST /api/engine/open — передать свою ссылку движку.
pub async fn open(
    State(node): State<Arc<Node>>,
    Json(body): Json<OpenBody>,
) -> AppResult<Json<Value>> {
    let config = enabled(&node)?;
    let id = crate::crypto::b64url_encode(&crate::crypto::random_bytes(18));
    let link = parse_link(&body.link)?;
    // Чем назван поток для Ace Stream: номером содержимого или infohash.
    let named = if matches!(link, Link::AceHash(_)) {
        "infohash"
    } else {
        "content_id"
    };
    let session = match link {
        Link::Magnet { uri, hash } => {
            let origin = origin_of(&config.torrserver_url)?;
            crate::engine_addon::ensure_running(&node.data_dir, &config.torrserver_url).await;
            let status = ask_json(
                &origin,
                path(&origin, "/torrents", &[]),
                Some(&json!({ "action": "add", "link": &uri, "save_to_db": false })),
            )
            .await?;
            let hash = status["hash"]
                .as_str()
                .filter(|h| h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit()))
                .map(str::to_string)
                .unwrap_or(hash);
            Session {
                id,
                kind: Kind::TorrServer,
                title: clean(status["title"].as_str().unwrap_or_default()),
                files: media_files(&status),
                origin,
                hash,
                link: uri,
                command: None,
                playback: None,
            }
        }
        Link::Ace(content) | Link::AceHash(content) => {
            let origin = origin_of(&config.acestream_url)?;
            let url = path(
                &origin,
                "/ace/manifest.m3u8",
                &[
                    (named, content.as_str()),
                    ("format", "json"),
                    // Звук AC3 окно не играет: движок сам переводит его в AAC (только в HLS).
                    ("transcode_audio", "1"),
                ],
            );
            let answer = ask_json(&origin, url, None).await?;
            let playback = answer["response"]["playback_url"]
                .as_str()
                .and_then(|u| on_origin(&origin, u))
                .ok_or_else(|| {
                    AppError::new(
                        StatusCode::BAD_GATEWAY,
                        "the engine could not open the link",
                    )
                    .with_code("engine_refused")
                })?;
            Session {
                id,
                kind: Kind::AceStream,
                title: String::new(),
                hash: String::new(),
                link: String::new(),
                command: answer["response"]["command_url"]
                    .as_str()
                    .and_then(|u| on_origin(&origin, u)),
                playback: Some(playback),
                files: vec![FileItem {
                    id: 0,
                    name: "Ace Stream".into(),
                    size: 0,
                    play: "hls",
                }],
                origin,
            }
        }
    };
    let view = session.view();
    remember(session);
    Ok(Json(view))
}

/// Адрес потока Ace Stream на движке из настроек — для другой программы на этом компьютере.
pub(crate) fn ace_address(node: &Node, link: &str) -> AppResult<String> {
    let config = enabled(node)?;
    let (name, id) = match parse_link(link)? {
        Link::Ace(id) => ("content_id", id),
        Link::AceHash(id) => ("infohash", id),
        Link::Magnet { .. } => return Err(bad_link()),
    };
    let origin = origin_of(&config.acestream_url)?;
    Ok(path(&origin, "/ace/getstream", &[(name, &id)]).to_string())
}

/// Нужен ли движок при старте: модуль включён, профиль взрослый и в настройках стоит именно он.
pub(crate) fn shares_torrserver(node: &Node, address: &str) -> bool {
    adult(node).is_ok()
        && config(node)
            .is_ok_and(|c| c.enabled && c.torrserver_url.trim_end_matches('/') == address)
}

/// Движок по этому адресу и его версия.
async fn find_engine(client: reqwest::Client, ip: std::net::Ipv4Addr, port: u16) -> Option<Value> {
    let base = format!("http://{ip}:{port}");
    let (kind, version) = if port == 6878 {
        let url = format!("{base}/webui/api/service?method=get_version");
        let answer: Value = client.get(url).send().await.ok()?.json().await.ok()?;
        (
            "acestream",
            answer["result"]["version"].as_str()?.to_string(),
        )
    } else {
        let answer = client.get(format!("{base}/echo")).send().await.ok()?;
        let text = answer.text().await.ok()?;
        if !text.starts_with("MatriX") {
            return None;
        }
        ("torrserver", text)
    };
    let version: String = version.chars().take(40).collect();
    Some(json!({ "kind": kind, "url": base, "version": version }))
}

/// POST /api/engine/discover — по нажатию: ищет движки в своей сети `/24` и на этом компьютере.
pub async fn discover(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    use futures_util::StreamExt;
    adult(&node)?;
    let own = crate::discovery::local_ip()
        .and_then(|ip| ip.parse::<std::net::Ipv4Addr>().ok())
        .filter(|ip| ip.is_private());
    let mut hosts = vec![std::net::Ipv4Addr::LOCALHOST];
    if let Some(ip) = own {
        let [a, b, c, mine] = ip.octets();
        hosts.extend(
            (1..255)
                .filter(|d| *d != mine)
                .map(|d| std::net::Ipv4Addr::new(a, b, c, d)),
        );
    }
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_millis(900))
        .build()
        .map_err(|_| AppError::internal("search"))?;
    let targets: Vec<_> = hosts
        .into_iter()
        .flat_map(|ip| [6878, 8090, 8097].map(|port| (ip, port)))
        .collect();
    let mut found: Vec<Value> = futures_util::stream::iter(targets)
        .map(|(ip, port)| find_engine(client.clone(), ip, port))
        .buffer_unordered(48)
        .filter_map(|r| async move { r })
        .collect()
        .await;
    found.sort_by_key(|f| f["url"].as_str().unwrap_or_default().to_string());
    Ok(Json(
        json!({ "found": found, "searched_network": own.is_some() }),
    ))
}

/// Поток открытого сеанса Ace Stream на движке — для конвертера на этом же компьютере.
pub(crate) fn ace_playback(node: &Node, id: &str) -> AppResult<String> {
    enabled(node)?;
    let session = find(id)?;
    if !matches!(session.kind, Kind::AceStream) {
        return Err(AppError::not_found("file not found"));
    }
    session.file_url(0).map(|u| u.to_string())
}

/// Для канала из плейлиста: те же проверки, что и для вставленной вручную ссылки. Возвращает номер сеанса.
pub(crate) async fn open_link(node: Arc<Node>, link: String) -> AppResult<String> {
    let Json(view) = open(State(node), Json(OpenBody { link })).await?;
    view["session"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(unreachable_engine)
}

/// GET /api/engine/session/{id} — список файлов; пока движок ищет раздающих, он пуст.
pub async fn session_get(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    enabled(&node)?;
    let mut session = find(&id)?;
    if session.files.is_empty() && session.kind == Kind::TorrServer {
        let status = torrserver_status(&session.origin, &session.hash).await?;
        session.files = media_files(&status);
        if session.title.is_empty() {
            session.title = clean(status["title"].as_str().unwrap_or_default());
        }
        if let Some(stored) = sessions().iter_mut().find(|s| s.id == id) {
            stored.files = session.files.clone();
            stored.title = session.title.clone();
        }
    }
    Ok(Json(session.view()))
}

/// DELETE /api/engine/session/{id} — Ace Stream просим остановиться; TorrServer отключает торрент сам.
pub async fn session_close(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    adult(&node)?;
    let closed = {
        let mut list = sessions();
        list.iter().position(|s| s.id == id).map(|i| list.remove(i))
    };
    if let Some(Session {
        origin,
        command: Some(mut command),
        ..
    }) = closed
    {
        command.query_pairs_mut().append_pair("method", "stop");
        let _ = send(&origin, command, None, None, CONNECT_TIMEOUT).await;
    }
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
pub struct FileQuery {
    #[serde(default)]
    file: u64,
    /// Кусок передачи Ace Stream: путь на движке из его же плейлиста.
    part: Option<String>,
}

/// Куски HLS движок отдаёт только отсюда; другие его адреса через этот путь не открыть.
const ACE_PARTS: &str = "/ace/c/";

/// Плейлист движка указывает на сам движок, а странице он недоступен: ссылки на куски идут через узел.
fn rewrite_ace(session: &str, base: &Url, text: &str) -> String {
    let mut out = String::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if line.starts_with('#') {
            out.push_str(line);
        } else if let Some(url) = base
            .join(line)
            .ok()
            .filter(|u| u.path().starts_with(ACE_PARTS))
        {
            let part = match url.query() {
                Some(q) => format!("{}?{q}", url.path()),
                None => url.path().to_string(),
            };
            let part = crate::crypto::b64url_encode(part.as_bytes());
            out.push_str(&format!("/api/engine/stream/{session}?file=0&part={part}"));
        }
        out.push('\n');
    }
    out
}

/// GET /api/engine/session/{id}/address — адрес потока для другой программы на этом устройстве.
pub async fn address(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
    Query(query): Query<FileQuery>,
) -> AppResult<Json<Value>> {
    enabled(&node)?;
    let url = find(&id)?.file_url(query.file)?;
    Ok(Json(json!({ "url": url.as_str() })))
}

/// GET /api/engine/stream/{id}?file=N — поток через узел (страница к движку напрямую не ходит).
pub async fn stream(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
    Query(query): Query<FileQuery>,
    headers: HeaderMap,
) -> AppResult<Response> {
    enabled(&node)?;
    let session = find(&id)?;
    let mut url = session.file_url(query.file)?;
    let playlist = matches!(session.kind, Kind::AceStream) && query.part.is_none();
    if let Some(part) = &query.part {
        let part = crate::crypto::b64url_decode(part)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .unwrap_or_default();
        let part = part.as_str();
        url = session
            .origin
            .join(part)
            .ok()
            .filter(|u| {
                matches!(session.kind, Kind::AceStream)
                    && part.starts_with(ACE_PARTS)
                    && u.path().starts_with(ACE_PARTS)
            })
            .ok_or_else(|| AppError::not_found("file not found"))?;
    }
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let mut resp = send(&session.origin, url.clone(), None, range, STREAM_TIMEOUT).await?;
    if playlist {
        let mut body = Vec::new();
        while let Some(chunk) = tokio::time::timeout(STREAM_TIMEOUT, resp.chunk())
            .await
            .ok()
            .and_then(Result::ok)
            .ok_or_else(unreachable_engine)?
        {
            body.extend_from_slice(&chunk);
            if body.len() > 1024 * 1024 {
                return Err(unreachable_engine());
            }
        }
        if !resp.status().is_success() || !body.starts_with(b"#EXTM3U") {
            return Err(unreachable_engine());
        }
        return Response::builder()
            .header(header::CACHE_CONTROL, "no-store")
            .header(header::CONTENT_TYPE, "application/vnd.apple.mpegurl")
            .body(Body::from(rewrite_ace(
                &session.id,
                &url,
                &String::from_utf8_lossy(&body),
            )))
            .map_err(|_| AppError::internal("engine response"));
    }
    // Тип берём только «медийный»: ответ движка не должен открыться страницей от имени узла.
    let kind = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_ascii_lowercase)
        .filter(|k| k.starts_with("video/") || k.starts_with("audio/"))
        .unwrap_or_else(|| "application/octet-stream".to_string());
    let mut builder = Response::builder()
        .status(resp.status().as_u16())
        .header(header::CACHE_CONTROL, "no-store")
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
    let body = futures_util::stream::unfold(resp, |mut resp| async move {
        match tokio::time::timeout(STREAM_TIMEOUT, resp.chunk()).await {
            Ok(Ok(Some(chunk))) => Some((Ok::<Bytes, std::io::Error>(chunk), resp)),
            Ok(Ok(None)) => None,
            _ => Some((Err(std::io::Error::other("engine stream stalled")), resp)),
        }
    });
    builder
        .body(Body::from_stream(body))
        .map_err(|_| AppError::internal("engine response"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn ace_playlist_parts_go_through_the_node() {
        let base = Url::parse("http://127.0.0.1:6878/ace/m/x.m3u8").unwrap();
        let text = "#EXTM3U\n#EXTINF:8,\nhttp://127.0.0.1:6878/ace/c/ab/0.ts\n#EXTINF:8,\nhttp://127.0.0.1:6878/webui/api\n";
        let out = rewrite_ace("s1", &base, text);
        let part = crate::crypto::b64url_encode(b"/ace/c/ab/0.ts");
        assert!(out.contains(&format!("/api/engine/stream/s1?file=0&part={part}")));
        assert!(!out.contains("127.0.0.1") && !out.contains("webui"));
    }

    #[test]
    fn only_magnet_and_acestream_links_are_accepted() {
        assert_eq!(
            parse_link(&format!(" acestream://{HASH} ")).unwrap(),
            Link::Ace(HASH.into())
        );
        let magnet = format!("magnet:?dn=a&xt=urn:btih:{HASH}");
        assert_eq!(
            parse_link(&magnet).unwrap(),
            Link::Magnet {
                uri: magnet.clone(),
                hash: HASH.into()
            }
        );
        for bad in [
            "",
            HASH,
            "http://example.com/file.torrent",
            "file:///c:/x.torrent",
            "magnet:?dn=no-hash",
            "magnet:?xt=urn:btih:zz",
            "acestream://short",
            "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567 extra",
        ] {
            assert!(parse_link(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn engine_address_is_an_origin_only() {
        assert!(parse_origin("http://127.0.0.1:8090").is_some());
        assert!(parse_origin("http://127.0.0.1:8090/").is_some());
        for bad in [
            "ftp://127.0.0.1",
            "http://user:secret@127.0.0.1:8090",
            "http://127.0.0.1:8090/api",
            "http://127.0.0.1:8090/?a=1",
            "127.0.0.1:8090",
        ] {
            assert!(parse_origin(bad).is_none(), "{bad}");
        }
    }

    #[tokio::test]
    async fn only_this_computer_and_home_network() {
        for good in [
            "http://127.0.0.1:8090",
            "http://localhost:6878",
            "http://192.168.1.10:8090",
            "http://10.0.0.5",
            "http://[::1]:8090",
        ] {
            let url = parse_origin(good).unwrap();
            assert!(resolve(&url).await.is_ok(), "{good}");
        }
        for bad in [
            "http://8.8.8.8",
            "http://169.254.169.254",
            "http://100.64.0.1",
            "http://0.0.0.0",
            "http://[::ffff:8.8.8.8]",
        ] {
            let url = parse_origin(bad).unwrap();
            assert!(resolve(&url).await.is_err(), "{bad}");
        }
    }

    #[test]
    fn links_from_the_engine_stay_on_the_engine() {
        let origin = parse_origin("http://192.168.1.10:6878").unwrap();
        for reference in [
            "http://127.0.0.1:6878/ace/r/a/b?x=1",
            "http://evil.example/ace/r/a/b?x=1",
            "//evil.example/ace/r/a/b?x=1",
            "/ace/r/a/b?x=1",
        ] {
            assert_eq!(
                on_origin(&origin, reference).unwrap().as_str(),
                "http://192.168.1.10:6878/ace/r/a/b?x=1",
                "{reference}"
            );
        }
    }

    #[test]
    fn only_media_files_of_a_torrent_are_listed() {
        let status = json!({ "file_stats": [
            { "id": 1, "path": "Folder/clip.mkv", "length": 10 },
            { "id": 2, "path": "Folder/subs.srt", "length": 1 },
            { "id": 3, "path": "part.ts", "length": 5 },
        ]});
        let files = media_files(&status);
        assert_eq!(files.len(), 2);
        assert_eq!(
            (files[0].name.as_str(), files[0].play),
            ("clip.mkv", "file")
        );
        assert_eq!((files[1].id, files[1].play), (3, "ts"));
    }
}
