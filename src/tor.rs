//! Tor для связи с контактами: настройки, onion-адрес и отдельный порт для входящих через onion.
//!
//! Сам Tor ставит и запускает пользователь (служба tor, Tor Browser, Orbot): программа его не скачивает, не запускает
//! и мостов не вшивает. Узлу нужно только знать адрес SOCKS и каталог скрытого сервиса с файлом `hostname`.
//!
//! **Входящие через onion приходят с 127.0.0.1**, а у peer-порта loopback освобождён от чёрного списка и проверки
//! «Доступ снаружи». Поэтому скрытый сервис указывает не на него, а на отдельный порт ([`router`]): на нём есть только
//! пути контактов (`/api/peer/contact/…`), нет ни синхронизации, ни ключей, ни присоединения, свой ограничитель
//! запросов, и никаких прав по адресу отправителя.

use crate::contact_enc::{MaxSealed, SEAL_OVERHEAD};
use crate::db::Node;
use crate::error::{AppError, AppResult};
use crate::socks5::{self, SocksError};
use axum::extract::{DefaultBodyLimit, Extension, State};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

const ENABLED: &str = "tor_enabled";
const SOCKS: &str = "tor_socks";
const HS_DIR: &str = "tor_hs_dir";
const ONION_PORT: &str = "tor_onion_port";
const SHARE: &str = "tor_share_onion";

const DEFAULT_SOCKS_PORT: u16 = 9050;
/// Запросы контактов малы: сообщения, решения, номер куска файла.
const MAX_REQUEST: usize = 128 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone)]
pub struct Config {
    pub enabled: bool,
    pub socks: SocketAddr,
    /// Каталог скрытого сервиса; пусто — только исходящие (без своего onion-адреса).
    pub hs_dir: String,
    pub onion_port: u16,
    /// Добавлять onion-адрес в код для гостей и в адреса для всех контактов.
    pub share_onion: bool,
}

fn setting(node: &Node, key: &str) -> Option<String> {
    node.get_setting(key)
        .ok()
        .flatten()
        .filter(|v| !v.is_empty())
}

/// Адрес SOCKS: только IP этого компьютера или своей сети (имя пришлось бы спрашивать у DNS).
pub fn parse_socks(raw: &str) -> Option<SocketAddr> {
    let raw = raw.trim();
    let raw = raw
        .strip_prefix("socks5h://")
        .or_else(|| raw.strip_prefix("socks5://"))
        .unwrap_or(raw)
        .trim_end_matches('/');
    let raw = match raw.strip_prefix("localhost:") {
        Some(port) => format!("127.0.0.1:{port}"),
        None => raw.to_string(),
    };
    let addr: SocketAddr = raw.parse().ok()?;
    let ip = addr.ip().to_canonical();
    (addr.port() != 0 && !ip.is_unspecified() && crate::reach::is_local_source(&ip)).then_some(addr)
}

fn default_socks() -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), DEFAULT_SOCKS_PORT)
}

fn default_onion_port(node: &Node) -> u16 {
    node.peer_port.checked_add(10).unwrap_or(4010)
}

pub fn config(node: &Node) -> Config {
    Config {
        enabled: setting(node, ENABLED).as_deref() == Some("1"),
        socks: setting(node, SOCKS)
            .and_then(|v| parse_socks(&v))
            .unwrap_or_else(default_socks),
        hs_dir: setting(node, HS_DIR).unwrap_or_default(),
        onion_port: setting(node, ONION_PORT)
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(|| default_onion_port(node)),
        share_onion: setting(node, SHARE).as_deref() == Some("1"),
    }
}

/// Свой onion-адрес из файла `hostname` каталога скрытого сервиса (его пишет сам Tor).
pub fn read_hostname(dir: &str) -> Option<String> {
    use std::io::Read;
    if dir.is_empty() {
        return None;
    }
    let file = std::fs::File::open(Path::new(dir).join("hostname")).ok()?;
    let mut text = String::new();
    file.take(200).read_to_string(&mut text).ok()?;
    let host = text.trim().to_ascii_lowercase();
    crate::contact_route::is_onion_v3_host(&host).then(|| format!("http://{host}"))
}

/// Onion-адрес этого узла, пока Tor включён.
pub fn onion_address(node: &Node) -> Option<String> {
    let cfg = config(node);
    cfg.enabled.then(|| read_hostname(&cfg.hs_dir)).flatten()
}

fn suggested_hs_dir(node: &Node) -> String {
    let dir = node.data_dir.join("tor-onion");
    std::path::absolute(&dir)
        .unwrap_or(dir)
        .display()
        .to_string()
}

/// Готовый кусок `torrc` для пользователя.
pub fn torrc(cfg: &Config, hs_dir: &str) -> String {
    format!(
        "# MultiStation: onion-адрес для связи с контактами\n\
         SocksPort {}\n\
         HiddenServiceDir {hs_dir}\n\
         HiddenServicePort 80 127.0.0.1:{}\n",
        cfg.socks.port(),
        cfg.onion_port
    )
}

pub async fn status(node: &Arc<Node>) -> Value {
    let cfg = config(node);
    let listening = node.tor.port().await;
    let dir = if cfg.hs_dir.is_empty() {
        suggested_hs_dir(node)
    } else {
        cfg.hs_dir.clone()
    };
    json!({
        "enabled": cfg.enabled,
        "socks": cfg.socks.to_string(),
        "hs_dir": cfg.hs_dir,
        "suggested_hs_dir": suggested_hs_dir(node),
        "onion_port": cfg.onion_port,
        "share_onion": cfg.share_onion,
        "onion": read_hostname(&cfg.hs_dir),
        "listening": listening.is_some(),
        "listen_error": node.tor.error(),
        "torrc": torrc(&cfg, &dir),
    })
}

fn bad(code: &'static str, text: &str) -> AppError {
    AppError::bad_request(text).with_code(code)
}

fn valid_dir(dir: &str) -> bool {
    // `#` в torrc начинает комментарий; сетевые пути Windows открыли бы соединение с чужим сервером.
    dir.len() <= 400
        && !dir.contains(['\r', '\n', '#', '"'])
        && !dir.starts_with("\\\\")
        && !dir.starts_with("//")
        && Path::new(dir).is_absolute()
}

#[derive(Deserialize)]
pub struct SettingsBody {
    enabled: Option<bool>,
    socks: Option<String>,
    hs_dir: Option<String>,
    onion_port: Option<u16>,
    share_onion: Option<bool>,
}

pub async fn get_settings(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(status(&node).await)
}

pub async fn set_settings(
    State(node): State<Arc<Node>>,
    Json(body): Json<SettingsBody>,
) -> AppResult<Json<Value>> {
    // Сначала проверяется всё, потом сохраняется: при ошибке настройки не меняются наполовину.
    let mut changes: Vec<(&str, String)> = Vec::new();
    if let Some(raw) = &body.socks {
        let addr = parse_socks(raw).ok_or_else(|| {
            bad(
                "tor_bad_socks",
                "SOCKS address must be IP:port on this computer or network",
            )
        })?;
        changes.push((SOCKS, addr.to_string()));
    }
    if let Some(dir) = &body.hs_dir {
        let dir = dir.trim();
        if !dir.is_empty() && !valid_dir(dir) {
            return Err(bad(
                "tor_bad_dir",
                "hidden service folder must be a full local path",
            ));
        }
        changes.push((HS_DIR, dir.to_string()));
    }
    if let Some(port) = body.onion_port {
        if port < 1024 || port == node.local_port || port == node.peer_port {
            return Err(bad(
                "tor_bad_port",
                "choose another port for the onion service",
            ));
        }
        changes.push((ONION_PORT, port.to_string()));
    }
    let flag = |on: bool| if on { "1" } else { "0" }.to_string();
    if let Some(on) = body.share_onion {
        changes.push((SHARE, flag(on)));
    }
    if let Some(on) = body.enabled {
        changes.push((ENABLED, flag(on)));
    }
    for (key, value) in changes {
        node.set_setting(key, &value)?;
    }
    apply_listener(&node).await;
    Ok(Json(status(&node).await))
}

/// «Проверить»: отвечает ли SOCKS. Наружу ничего не уходит.
pub async fn check(State(node): State<Arc<Node>>) -> Json<Value> {
    let cfg = config(&node);
    let code = match socks5::probe(cfg.socks).await {
        Ok(()) => "ok",
        Err(SocksError::Unreachable) => "tor_not_running",
        Err(_) => "tor_bad_proxy",
    };
    Json(json!({ "ok": code == "ok", "code": code, "socks": cfg.socks.to_string() }))
}

// ---------- Порт для входящих через onion ----------

/// Метка запроса, пришедшего через onion: отвечать такому отправителю напрямую нельзя.
#[derive(Clone, Copy)]
pub struct ViaOnion;

struct Running {
    port: u16,
    stop: tokio::sync::oneshot::Sender<()>,
    task: tokio::task::JoinHandle<()>,
}

#[derive(Default)]
pub struct TorState {
    running: tokio::sync::Mutex<Option<Running>>,
    error: std::sync::Mutex<Option<String>>,
    /// Свой ограничитель: все onion-клиенты неотличимы и не должны мешать своей сети и интерфейсу.
    limiter: crate::dos::DosGuard,
}

impl TorState {
    async fn port(&self) -> Option<u16> {
        self.running
            .lock()
            .await
            .as_ref()
            .filter(|r| !r.task.is_finished())
            .map(|r| r.port)
    }

    fn error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|e| e.clone())
    }

    fn set_error(&self, value: Option<String>) {
        if let Ok(mut error) = self.error.lock() {
            *error = value;
        }
    }
}

/// Открыть или закрыть порт onion по настройкам: нужен, только когда Tor включён и задан каталог скрытого сервиса.
pub async fn apply_listener(node: &Arc<Node>) {
    let cfg = config(node);
    let want = (cfg.enabled && !cfg.hs_dir.is_empty()).then_some(cfg.onion_port);
    let mut running = node.tor.running.lock().await;
    let current = running
        .as_ref()
        .filter(|r| !r.task.is_finished())
        .map(|r| r.port);
    if current == want && current.is_some() {
        return;
    }
    if let Some(old) = running.take() {
        let _ = old.stop.send(());
        let mut task = old.task;
        if tokio::time::timeout(Duration::from_secs(2), &mut task)
            .await
            .is_err()
        {
            task.abort();
        }
    }
    node.tor.set_error(None);
    let Some(port) = want else { return };
    // Только loopback: сюда обращается лишь Tor на этом компьютере.
    let listener = match tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await {
        Ok(l) => l,
        Err(e) => {
            node.tor.set_error(Some(e.to_string()));
            crate::applog::important(
                node,
                "warn",
                "network",
                "Порт для Tor не открылся",
                &format!("127.0.0.1:{port}: {e}"),
            );
            return;
        }
    };
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let app = router(Arc::clone(node));
    let mut shutdown = node.subscribe_shutdown();
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                tokio::select! {
                    _ = stopped => {}
                    _ = shutdown.wait_for(|stop| *stop) => {}
                }
            })
            .await;
    });
    *running = Some(Running { port, stop, task });
}

async fn guard(
    State(node): State<Arc<Node>>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    #[cfg(target_os = "android")]
    if !crate::android::peer_allowed() {
        return AppError::forbidden("peer api is disabled on metered networks").into_response();
    }
    // Ни блокировок, ни освобождений по адресу: у всех он 127.0.0.1. Только общий предел частоты.
    if node
        .tor
        .limiter
        .allow(IpAddr::V4(Ipv4Addr::LOCALHOST), true)
        .is_err()
    {
        return AppError::new(
            axum::http::StatusCode::TOO_MANY_REQUESTS,
            "too many requests, slow down",
        )
        .into_response();
    }
    match tokio::time::timeout(REQUEST_TIMEOUT, next.run(req)).await {
        Ok(response) => response,
        Err(_) => AppError::new(axum::http::StatusCode::GATEWAY_TIMEOUT, "request timed out")
            .into_response(),
    }
}

/// Что доступно через onion: только обмен с контактами (каждый запрос подписан ключом семьи-контакта).
pub fn router(node: Arc<Node>) -> Router {
    use crate::contacts;
    Router::new()
        .route("/api/peer/contact/request", post(contacts::peer_request))
        .route("/api/peer/contact/rotate", post(contacts::peer_rotate))
        .route("/api/peer/contact/status", post(contacts::peer_status))
        .route("/api/peer/contact/decision", post(contacts::peer_decision))
        .route("/api/peer/contact/message", post(contacts::peer_message))
        .route("/api/peer/contact/shares", post(contacts::peer_shares))
        .route("/api/peer/contact/file", post(contacts::peer_file))
        .route(
            "/api/peer/contact/update/offer",
            post(contacts::peer_update_offer),
        )
        .route(
            "/api/peer/contact/update/file",
            post(contacts::peer_update_file),
        )
        .route(
            "/api/peer/contact/update/status",
            post(contacts::peer_update_status),
        )
        .layer(DefaultBodyLimit::max(MAX_REQUEST))
        // То же шифрование между семьями, что на peer-порту: без него контакт, уже перешедший на шифрованный
        // обмен, получил бы отказ. Свой предел тела: слой читает его целиком ещё до обработчика.
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(&node),
            crate::contact_enc::middleware,
        ))
        .layer(Extension(MaxSealed(MAX_REQUEST + SEAL_OVERHEAD)))
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(&node),
            guard,
        ))
        .layer(Extension(ViaOnion))
        .with_state(node)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn socks_address_is_local_ip_only() {
        for ok in [
            "127.0.0.1:9050",
            "localhost:9150",
            "socks5h://127.0.0.1:9050",
            "socks5://192.168.1.2:9050/",
            "[::1]:9050",
        ] {
            assert!(parse_socks(ok).is_some(), "{ok}");
        }
        for bad in [
            "",
            "127.0.0.1",
            "127.0.0.1:0",
            "0.0.0.0:9050",
            "proxy.example.org:9050",
            "203.0.113.5:9050",
            "http://127.0.0.1:9050",
        ] {
            assert!(parse_socks(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn hostname_is_read_only_when_it_is_an_onion_v3() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap();
        assert_eq!(read_hostname(path), None);
        assert_eq!(read_hostname(""), None);
        let host = format!("{}.onion", "a".repeat(56));
        std::fs::write(dir.path().join("hostname"), format!("{host}\r\n")).unwrap();
        assert_eq!(read_hostname(path), Some(format!("http://{host}")));
        for bad in [
            "example.org",
            "abc.onion",
            "secret key material that is long",
        ] {
            std::fs::write(dir.path().join("hostname"), bad).unwrap();
            assert_eq!(read_hostname(path), None, "{bad}");
        }
    }

    #[test]
    fn torrc_points_at_the_separate_port_and_folder_is_checked() {
        let cfg = Config {
            enabled: true,
            socks: default_socks(),
            hs_dir: String::new(),
            onion_port: 4010,
            share_onion: false,
        };
        let text = torrc(&cfg, "/var/lib/ms onion");
        assert!(text.contains("SocksPort 9050\n"));
        assert!(text.contains("HiddenServiceDir /var/lib/ms onion\n"));
        assert!(text.contains("HiddenServicePort 80 127.0.0.1:4010\n"));
        assert!(
            !text.to_lowercase().contains("bridge"),
            "мосты не вшиваются"
        );

        let here = std::env::temp_dir().join("hs").display().to_string();
        assert!(valid_dir(&here));
        for bad in [
            "relative/dir",
            "\\\\server\\share",
            "//server/share",
            "/a\nSocksPort 1",
            "/a#b",
        ] {
            assert!(!valid_dir(bad), "{bad:?}");
        }
    }
}
