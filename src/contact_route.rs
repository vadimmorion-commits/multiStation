//! Маршрут до контакта и единственная точка исходящих запросов к нему.
//!
//! Любой запрос к другой семье идёт через [`Hop::post`], а получить [`Hop`] можно только из [`hops_for`]: он читает
//! выбранный для контакта маршрут (таблица `contact_route`, одна на всю семью — событием `contact_route/set`) и
//! отдаёт адреса, разрешённые этим маршрутом. Поэтому «только через Tor» не имеет запасного прямого пути ни в одном
//! вызове: прямого адреса в таком списке просто нет.
//!
//! `.onion` никогда не открывается напрямую, при любом маршруте: прямой клиент спросил бы это имя у DNS.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use crate::events::Event;
use crate::socks5::{self, SocksError};
use axum::http::StatusCode;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader};

/// Выбранный пользователем маршрут контакта.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    /// Как раньше: все известные адреса по очереди. Tor — только если других адресов у контакта нет и он включён.
    #[default]
    Auto,
    /// Только прямые адреса (без посредника).
    Direct,
    /// Только через посредника (адрес `…/t/…`).
    Hub,
    /// Только onion через Tor.
    Tor,
    /// Только адрес Yggdrasil (0200::/7).
    Ygg,
}

impl Mode {
    pub fn parse(name: &str) -> Option<Mode> {
        match name {
            "auto" => Some(Mode::Auto),
            "direct" => Some(Mode::Direct),
            "hub" => Some(Mode::Hub),
            "tor" => Some(Mode::Tor),
            "ygg" => Some(Mode::Ygg),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Mode::Auto => "auto",
            Mode::Direct => "direct",
            Mode::Hub => "hub",
            Mode::Tor => "tor",
            Mode::Ygg => "ygg",
        }
    }
}

/// Запись о маршруте. `mode == None` — значение, которого эта версия не знает (пришло от новой): тогда не соединяемся.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub mode: Option<Mode>,
    /// Адрес, вписанный вручную (onion или Yggdrasil); пусто — нет.
    pub address: String,
}

impl Default for Route {
    fn default() -> Self {
        Route {
            mode: Some(Mode::Auto),
            address: String::new(),
        }
    }
}

pub fn get(conn: &Connection, contact_id: &str) -> rusqlite::Result<Route> {
    Ok(conn
        .query_row(
            "SELECT mode, address FROM contact_route WHERE contact_id=?1",
            params![contact_id],
            |r| {
                Ok(Route {
                    mode: Mode::parse(&r.get::<_, String>(0)?),
                    address: r.get(1)?,
                })
            },
        )
        .optional()?
        .unwrap_or_default())
}

pub fn of(node: &Node, contact_id: &str) -> AppResult<Route> {
    let conn = node.db.lock().expect("db lock");
    Ok(get(&conn, contact_id)?)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Сохранить маршрут контакта (для всех устройств семьи).
pub fn set(node: &Node, contact_id: &str, mode: Mode, address: &str) -> AppResult<()> {
    crate::events::create_local_event(
        node,
        "contact_route",
        "set",
        contact_id,
        json!({ "contact_id": contact_id, "mode": mode.name(), "address": address, "updated_at": now_ms() }),
    )?;
    Ok(())
}

/// Проекция события `contact_route/set` (вызывается из `contacts::project`).
///
/// От детского устройства принимается только переход на Tor (им узел отвечает на запрос, пришедший через onion):
/// он ничего не ослабляет. Остальное меняет только взрослый; вписанный им адрес такое событие не трогает.
pub fn project(conn: &Connection, event: &Event) -> AppResult<()> {
    let p = &event.payload;
    let s = |k: &str| p[k].as_str().unwrap_or_default().to_string();
    if s("contact_id").is_empty() {
        return Ok(());
    }
    let child = crate::child_mode::was_child(conn, &event.device_id, event.seq)?;
    if child && Mode::parse(&s("mode")) != Some(Mode::Tor) {
        return Ok(());
    }
    let address = if child {
        get(conn, &s("contact_id"))?.address
    } else {
        s("address")
    };
    conn.execute(
        "INSERT INTO contact_route(contact_id, mode, address, updated_at) VALUES(?1, ?2, ?3, ?4)
         ON CONFLICT(contact_id) DO UPDATE SET mode=excluded.mode, address=excluded.address,
             updated_at=excluded.updated_at
         WHERE excluded.updated_at >= contact_route.updated_at",
        params![
            s("contact_id"),
            s("mode"),
            address,
            p["updated_at"].as_i64().unwrap_or(0)
        ],
    )?;
    Ok(())
}

/// Заново применить события маршрутов из журнала (при каждом открытии узла; их мало, повтор безопасен).
///
/// Прежняя версия программы такие события хранила, но не применяла: без этого устройство после обновления так и
/// соединялось бы с контактом «только через Tor» напрямую.
pub fn replay(conn: &Connection) -> AppResult<()> {
    let events: Vec<Event> = {
        let mut stmt = conn.prepare(&format!(
            "SELECT {} FROM events WHERE entity_type='contact_route' AND redacted=0 ORDER BY rowid",
            crate::events::EVENT_COLUMNS
        ))?;
        let rows = stmt.query_map([], crate::events::event_from_row)?;
        rows.collect::<Result<_, _>>()?
    };
    if events.is_empty() {
        return Ok(());
    }
    let key: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key='network_key'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    for mut event in events {
        if let Some(sealed) = event.payload["sealed"].as_str().map(str::to_string) {
            let opened = key.as_deref().and_then(|k| {
                crate::e2ee::open_payload_any(conn, &sealed, k)
                    .ok()
                    .flatten()
            });
            // Не расшифровать — остальные всё равно применяются.
            let Some(payload) = opened else { continue };
            event.payload = payload;
        }
        project(conn, &event)?;
    }
    Ok(())
}

// ---------- Виды адресов ----------

fn parsed(address: &str) -> Option<reqwest::Url> {
    let address = crate::reach::without_ipv6_zone(address.trim());
    reqwest::Url::parse(address.as_ref()).ok()
}

fn host_of(url: &reqwest::Url) -> &str {
    url.host_str()
        .unwrap_or_default()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim_end_matches('.')
}

/// Имя в зоне `.onion`.
pub fn is_onion(address: &str) -> bool {
    parsed(address).is_some_and(|u| {
        let host = host_of(&u).to_ascii_lowercase();
        host == "onion" || host.ends_with(".onion")
    })
}

/// Адрес Yggdrasil: IP из 0200::/7.
pub fn is_ygg(address: &str) -> bool {
    parsed(address).is_some_and(|u| {
        matches!(host_of(&u).parse::<IpAddr>(), Ok(IpAddr::V6(v6)) if crate::reach::is_ygg_v6(&v6))
    })
}

/// Адрес через посредника (`tunnel`): путь `/t/<id>`.
pub fn is_relay(address: &str) -> bool {
    parsed(address).is_some_and(|u| u.path().starts_with("/t/"))
}

/// Адрес onion третьей версии: 56 знаков base32 и `.onion`.
pub fn is_onion_v3_host(host: &str) -> bool {
    host.strip_suffix(".onion").is_some_and(|label| {
        label.len() == 56
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
    })
}

/// Вписанный вручную адрес контакта: onion v3 или Yggdrasil. Без схемы дописывается `http://`.
pub fn manual_address(raw: &str) -> Option<String> {
    let raw = raw.trim().trim_end_matches('/');
    if raw.is_empty() {
        return Some(String::new());
    }
    let full = if raw.contains("://") {
        raw.to_string()
    } else {
        format!("http://{raw}")
    };
    if !crate::sync::peer_url_ok(&full) {
        return None;
    }
    let url = parsed(&full)?;
    if url.path() != "/" || url.scheme() != "http" {
        return None;
    }
    let onion = is_onion_v3_host(host_of(&url));
    (onion || is_ygg(&full)).then(|| url.as_str().trim_end_matches('/').to_string())
}

// ---------- Выбор маршрута ----------

/// Клиент запросов к контактам без переходов по перенаправлениям: иначе сервер контакта мог бы увести запрос
/// мимо выбранного пути («только посредник», «только Yggdrasil»).
fn direct_client() -> AppResult<&'static reqwest::Client> {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    if let Some(client) = CLIENT.get() {
        return Ok(client);
    }
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()?;
    Ok(CLIENT.get_or_init(|| client))
}

/// Один адрес, по которому разрешено обратиться к контакту, и способ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hop {
    url: String,
    tor: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteError {
    TorDisabled,
    /// Контакт доступен только по onion, а Tor не включён.
    NeedsTor,
    NoOnion,
    NoYgg,
    NoDirect,
    NoHub,
    NoAddress,
    UnknownMode,
}

impl From<RouteError> for AppError {
    fn from(e: RouteError) -> Self {
        let (code, text) = match e {
            RouteError::TorDisabled => ("tor_disabled", "Tor is turned off on this computer"),
            RouteError::NeedsTor => (
                "route_needs_tor",
                "this contact is reachable only through Tor, and Tor is turned off",
            ),
            RouteError::NoOnion => (
                "route_no_onion",
                "no onion address is known for this contact",
            ),
            RouteError::NoYgg => (
                "route_no_ygg",
                "no Yggdrasil address is known for this contact",
            ),
            RouteError::NoDirect => (
                "route_no_direct",
                "no direct address is known for this contact",
            ),
            RouteError::NoHub => ("route_no_hub", "no relay address is known for this contact"),
            RouteError::NoAddress => ("route_no_address", "contact has no known addresses"),
            RouteError::UnknownMode => (
                "route_unknown",
                "this contact uses a route from a newer version of the program",
            ),
        };
        AppError::new(StatusCode::CONFLICT, text).with_code(code)
    }
}

/// Какие адреса и каким способом пробовать. Чистая функция: сети и базы не трогает.
pub fn plan(
    route: &Route,
    addresses: &[String],
    tor_enabled: bool,
) -> Result<Vec<Hop>, RouteError> {
    let mode = route.mode.ok_or(RouteError::UnknownMode)?;
    if mode == Mode::Tor && !tor_enabled {
        return Err(RouteError::TorDisabled);
    }
    let mut all: Vec<&str> = Vec::new();
    for a in std::iter::once(route.address.as_str()).chain(addresses.iter().map(String::as_str)) {
        let a = a.trim().trim_end_matches('/');
        if !a.is_empty() && !all.contains(&a) {
            all.push(a);
        }
    }
    let direct = |keep: &dyn Fn(&str) -> bool| -> Vec<Hop> {
        all.iter()
            .filter(|a| !is_onion(a) && keep(a))
            .map(|a| Hop {
                url: a.to_string(),
                tor: false,
            })
            .collect()
    };
    // Через Tor — только `http` на onion: шифрует и проверяет адрес сама сеть Tor.
    let onion = || -> Vec<Hop> {
        all.iter()
            .filter(|a| is_onion(a) && parsed(a).is_some_and(|u| u.scheme() == "http"))
            .map(|a| Hop {
                url: a.to_string(),
                tor: true,
            })
            .collect()
    };
    let (hops, missing) = match mode {
        Mode::Auto => {
            let hops = direct(&|_| true);
            if !hops.is_empty() {
                (hops, RouteError::NoAddress)
            } else {
                let hops = onion();
                if !hops.is_empty() && !tor_enabled {
                    return Err(RouteError::NeedsTor);
                }
                (hops, RouteError::NoAddress)
            }
        }
        Mode::Direct => (direct(&|a| !is_relay(a)), RouteError::NoDirect),
        Mode::Hub => (direct(&is_relay), RouteError::NoHub),
        Mode::Tor => (onion(), RouteError::NoOnion),
        Mode::Ygg => (direct(&is_ygg), RouteError::NoYgg),
    };
    if hops.is_empty() {
        Err(missing)
    } else {
        Ok(hops)
    }
}

/// Разрешённые адреса контакта по его маршруту. `pinned` — адрес уже выбран вызывающим (опрос посредника): вписанный
/// вручную не добавляется, но маршрут всё равно действует.
pub(crate) fn hops_for(
    node: &Node,
    contact_id: &str,
    addresses: &[String],
    pinned: bool,
) -> AppResult<Vec<Hop>> {
    let mut route = of(node, contact_id)?;
    if pinned {
        route.address.clear();
    }
    Ok(plan(&route, addresses, crate::tor::config(node).enabled)?)
}

// ---------- Запрос ----------

/// Ответ контакта: код, признак зашифрованного тела и само тело.
pub(crate) struct Reply {
    pub status: reqwest::StatusCode,
    pub encrypted: bool,
    pub body: Vec<u8>,
}

/// Tor строит цепочку долго: меньше минуты ждать нет смысла.
const TOR_MIN_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_HEAD: u64 = 32 * 1024;
const MAX_BODY: usize = 64 * 1024 * 1024;

impl Hop {
    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn is_tor(&self) -> bool {
        self.tor
    }

    /// Адрес из локальной сети для внешнего контакта недостижим: проверяем только соединение (3 с), чтобы быстрее
    /// дойти до публичного адреса. Сам запрос после этого идёт с обычным сроком, медленный ответ не считается
    /// недоступностью. Для Tor прямых соединений не бывает.
    pub(crate) async fn reachable_quickly(&self) -> bool {
        if self.tor {
            return true;
        }
        let Some(url) = parsed(&self.url) else {
            return true;
        };
        let host = host_of(&url).to_string();
        if crate::transport::transport_for_host(&host) != crate::transport::Transport::Lan {
            return true;
        }
        let port = url.port_or_known_default().unwrap_or(80);
        matches!(
            tokio::time::timeout(
                Duration::from_secs(3),
                tokio::net::TcpStream::connect((host.as_str(), port))
            )
            .await,
            Ok(Ok(_))
        )
    }

    /// Единственное место, где запрос к контакту уходит в сеть.
    pub(crate) async fn post(
        &self,
        node: &Node,
        path: &str,
        headers: &[(&str, String)],
        body: Vec<u8>,
        timeout: Duration,
    ) -> AppResult<Reply> {
        let url = format!("{}{}", self.url.trim_end_matches('/'), path);
        if self.tor {
            let proxy = crate::tor::config(node).socks;
            return post_via_socks(proxy, &url, headers, &body, timeout.max(TOR_MIN_TIMEOUT)).await;
        }
        let mut req = direct_client()?.post(url).timeout(timeout);
        for (name, value) in headers {
            req = req.header(*name, value);
        }
        let response = req.body(body).send().await.map_err(|e| {
            AppError::new(
                StatusCode::BAD_GATEWAY,
                format!("contact is unreachable: {e}"),
            )
        })?;
        let status = response.status();
        let encrypted = response
            .headers()
            .get(crate::contact_enc::HEADER_ENC)
            .and_then(|v| v.to_str().ok())
            == Some("1");
        let body = response
            .bytes()
            .await
            .map(|b| b.to_vec())
            .unwrap_or_default();
        Ok(Reply {
            status,
            encrypted,
            body,
        })
    }
}

fn tor_error(e: SocksError) -> AppError {
    let code = match e {
        SocksError::Unreachable => "tor_not_running",
        SocksError::NotSocks | SocksError::AuthRequired => "tor_bad_proxy",
        SocksError::Refused(_) | SocksError::BadTarget => "tor_unreachable",
    };
    let text = match e {
        SocksError::Unreachable => "Tor is not running".to_string(),
        other => format!("Tor: {other}"),
    };
    AppError::new(StatusCode::BAD_GATEWAY, text).with_code(code)
}

fn unreachable_over_tor(why: &str) -> AppError {
    AppError::new(
        StatusCode::BAD_GATEWAY,
        format!("contact is unreachable through Tor: {why}"),
    )
    .with_code("tor_unreachable")
}

/// HTTP/1.1 `POST` поверх SOCKS5: одно соединение на запрос, без переходов по перенаправлениям.
async fn post_via_socks(
    proxy: SocketAddr,
    url: &str,
    headers: &[(&str, String)],
    body: &[u8],
    timeout: Duration,
) -> AppResult<Reply> {
    let url = parsed(url).ok_or_else(|| AppError::bad_request("invalid contact address"))?;
    // Страховка: через этот клиент ходят только onion-адреса.
    if url.scheme() != "http" || !is_onion(url.as_str()) {
        return Err(AppError::internal("only onion addresses go through Tor"));
    }
    let host = host_of(&url).to_string();
    let port = url.port_or_known_default().unwrap_or(80);
    let mut head = format!(
        "POST {} HTTP/1.1\r\nHost: {host}:{port}\r\nContent-Length: {}\r\nConnection: close\r\n",
        url.path(),
        body.len()
    );
    for (name, value) in headers {
        if value.contains(['\r', '\n']) {
            return Err(AppError::bad_request("invalid header value"));
        }
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let talk = async {
        let mut stream = socks5::connect(proxy, &host, port)
            .await
            .map_err(tor_error)?;
        let io = |e: std::io::Error| unreachable_over_tor(&e.to_string());
        stream.write_all(head.as_bytes()).await.map_err(io)?;
        stream.write_all(body).await.map_err(io)?;
        stream.flush().await.map_err(io)?;
        read_response(stream).await.map_err(unreachable_over_tor)
    };
    tokio::time::timeout(timeout, talk)
        .await
        .unwrap_or_else(|_| Err(unreachable_over_tor("timed out")))
}

async fn read_line<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
) -> Result<String, &'static str> {
    let mut line = Vec::new();
    (&mut *reader)
        .take(MAX_HEAD)
        .read_until(b'\n', &mut line)
        .await
        .map_err(|_| "connection lost")?;
    if line.pop() != Some(b'\n') {
        return Err("broken answer");
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    String::from_utf8(line).map_err(|_| "broken answer")
}

async fn read_exactly<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
    length: usize,
    into: &mut Vec<u8>,
) -> Result<(), &'static str> {
    if into.len().saturating_add(length) > MAX_BODY {
        return Err("answer is too large");
    }
    let start = into.len();
    into.resize(start + length, 0);
    reader
        .read_exact(&mut into[start..])
        .await
        .map(|_| ())
        .map_err(|_| "answer is cut off")
}

async fn read_response<R: AsyncRead + Unpin>(stream: R) -> Result<Reply, &'static str> {
    let mut reader = BufReader::new(stream);
    let status_line = read_line(&mut reader).await?;
    let status = status_line
        .strip_prefix("HTTP/1.")
        .and_then(|rest| rest.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .and_then(|code| reqwest::StatusCode::from_u16(code).ok())
        .ok_or("broken answer")?;
    let (mut length, mut chunked, mut encrypted) = (None, false, false);
    for count in 0.. {
        if count > 100 {
            return Err("broken answer");
        }
        let line = read_line(&mut reader).await?;
        if line.is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err("broken answer");
        };
        let value = value.trim();
        if name.eq_ignore_ascii_case("content-length") {
            length = Some(value.parse::<usize>().map_err(|_| "broken answer")?);
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            chunked = value.eq_ignore_ascii_case("chunked");
        } else if name.eq_ignore_ascii_case(crate::contact_enc::HEADER_ENC) {
            encrypted = value == "1";
        }
    }
    let mut body = Vec::new();
    if chunked {
        loop {
            let size = read_line(&mut reader).await?;
            let size = size.split(';').next().unwrap_or_default().trim();
            let size = usize::from_str_radix(size, 16).map_err(|_| "broken answer")?;
            if size == 0 {
                break;
            }
            read_exactly(&mut reader, size, &mut body).await?;
            if !read_line(&mut reader).await?.is_empty() {
                return Err("broken answer");
            }
        }
    } else if let Some(length) = length {
        read_exactly(&mut reader, length, &mut body).await?;
    } else {
        (&mut reader)
            .take(MAX_BODY as u64 + 1)
            .read_to_end(&mut body)
            .await
            .map_err(|_| "answer is cut off")?;
        if body.len() > MAX_BODY {
            return Err("answer is too large");
        }
    }
    Ok(Reply {
        status,
        encrypted,
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONION: &str = "http://abcdefghijklmnopqrstuvwxyz234567abcdefghijklmnopqrstuvwx.onion";
    const LAN: &str = "http://192.168.1.5:4000";
    const PUBLIC: &str = "http://203.0.113.7:4000";
    const RELAY: &str = "https://hub.example.org/t/abc";
    const YGG: &str = "http://[200:1::5]:4000";

    fn all() -> Vec<String> {
        [ONION, LAN, PUBLIC, RELAY, YGG]
            .map(str::to_string)
            .to_vec()
    }

    fn route(mode: Mode) -> Route {
        Route {
            mode: Some(mode),
            address: String::new(),
        }
    }

    fn urls(plan: Result<Vec<Hop>, RouteError>) -> Vec<(String, bool)> {
        plan.unwrap().into_iter().map(|h| (h.url, h.tor)).collect()
    }

    #[test]
    fn auto_keeps_the_old_order_and_never_touches_onion_directly() {
        for tor in [false, true] {
            assert_eq!(
                urls(plan(&route(Mode::Auto), &all(), tor)),
                [LAN, PUBLIC, RELAY, YGG].map(|a| (a.to_string(), false))
            );
        }
    }

    #[test]
    fn auto_uses_tor_only_when_there_is_nothing_else_and_tor_is_on() {
        let only = vec![ONION.to_string()];
        assert_eq!(
            urls(plan(&route(Mode::Auto), &only, true)),
            [(ONION.to_string(), true)]
        );
        assert_eq!(
            plan(&route(Mode::Auto), &only, false),
            Err(RouteError::NeedsTor)
        );
        assert_eq!(
            plan(&route(Mode::Auto), &[], true),
            Err(RouteError::NoAddress)
        );
    }

    #[test]
    fn tor_has_no_direct_fallback() {
        assert_eq!(
            urls(plan(&route(Mode::Tor), &all(), true)),
            [(ONION.to_string(), true)]
        );
        assert_eq!(
            plan(&route(Mode::Tor), &all(), false),
            Err(RouteError::TorDisabled)
        );
        let without = [LAN, PUBLIC, RELAY, YGG].map(str::to_string);
        assert_eq!(
            plan(&route(Mode::Tor), &without, true),
            Err(RouteError::NoOnion)
        );
        // Варианты записи onion тоже не уходят в прямые; https на onion не берётся ни там, ни там.
        let tricky = vec![
            "http://X.ONION./".to_string(),
            "https://secure.onion".to_string(),
        ];
        assert_eq!(
            plan(&route(Mode::Direct), &tricky, true),
            Err(RouteError::NoDirect)
        );
        assert!(plan(&route(Mode::Tor), &tricky, true)
            .unwrap()
            .iter()
            .all(|h| h.tor && h.url.starts_with("http://")));
    }

    #[test]
    fn direct_hub_and_ygg_take_only_their_own_addresses() {
        assert_eq!(
            urls(plan(&route(Mode::Direct), &all(), true)),
            [LAN, PUBLIC, YGG].map(|a| (a.to_string(), false))
        );
        assert_eq!(
            urls(plan(&route(Mode::Hub), &all(), true)),
            [(RELAY.to_string(), false)]
        );
        assert_eq!(
            urls(plan(&route(Mode::Ygg), &all(), true)),
            [(YGG.to_string(), false)]
        );
        let lan = [LAN.to_string()];
        assert_eq!(plan(&route(Mode::Hub), &lan, true), Err(RouteError::NoHub));
        assert_eq!(plan(&route(Mode::Ygg), &lan, true), Err(RouteError::NoYgg));
    }

    #[test]
    fn manual_address_is_first_and_unknown_mode_refuses_everything() {
        let mut manual = route(Mode::Tor);
        manual.address = ONION.to_string();
        assert_eq!(
            urls(plan(&manual, &[LAN.to_string()], true)),
            [(ONION.to_string(), true)]
        );
        let newer = Route {
            mode: None,
            address: String::new(),
        };
        assert_eq!(plan(&newer, &all(), true), Err(RouteError::UnknownMode));
    }

    #[test]
    fn manual_address_accepts_only_onion_v3_and_yggdrasil() {
        let bare = ONION.trim_start_matches("http://");
        assert_eq!(manual_address(bare).as_deref(), Some(ONION));
        assert_eq!(manual_address(&format!("{ONION}/")).as_deref(), Some(ONION));
        assert_eq!(manual_address("[200:1::5]:4000").as_deref(), Some(YGG));
        assert_eq!(manual_address("  ").as_deref(), Some(""));
        for bad in [
            "short.onion",
            LAN,
            "http://example.org",
            "https://[200:1::5]:4000",
            "http://u@[200:1::5]:4000",
            "[200:1::5]:4000/path",
        ] {
            assert_eq!(manual_address(bad), None, "{bad}");
        }
    }

    #[tokio::test]
    async fn response_is_read_by_length_chunks_or_to_the_end() {
        let plain = b"HTTP/1.1 200 OK\r\nx-dpp-enc: 1\r\nContent-Length: 2\r\n\r\nokEXTRA";
        let r = read_response(&plain[..]).await.unwrap();
        assert_eq!((r.status.as_u16(), r.body.as_slice()), (200, &b"ok"[..]));
        let chunked =
            b"HTTP/1.1 403 Forbidden\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nab\r\n1\r\nc\r\n0\r\n\r\n";
        let r = read_response(&chunked[..]).await.unwrap();
        assert_eq!((r.status.as_u16(), r.body.as_slice()), (403, &b"abc"[..]));
        let open = b"HTTP/1.0 200 OK\r\n\r\ntail";
        assert_eq!(read_response(&open[..]).await.unwrap().body, b"tail");
        for bad in [
            &b"garbage"[..],
            b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nshort",
            b"HTTP/1.1 200 OK\r\nContent-Length: 999999999999\r\n\r\n",
        ] {
            assert!(read_response(bad).await.is_err());
        }
    }
}
