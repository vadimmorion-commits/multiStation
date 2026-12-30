//! Управление экраном через интернет: те же подписанные и зашифрованные запросы, что и в домашней сети, но по
//! соединению `iroh` (QUIC по ключу устройства, пробивание NAT, запасной путь через сервер-посредник).
//!
//! Выключено по умолчанию; включает взрослый на каждом из двух устройств. Идентификатор узла iroh — это открытый ключ
//! устройства из таблицы `devices`: отдельно его передавать и проверять не нужно, а посредник или чужой узел выдать
//! себя за устройство семьи не может (рукопожатие QUIC подписано закрытым ключом). Соединение без ключа действующего
//! устройства семьи закрывается сразу после рукопожатия; все прежние проверки (подпись каждого запроса, чёрный список,
//! детский профиль, пароль доступа с тормозом подбора, плашка, журнал) остаются в [`super::host`].
//!
//! Посредник видит IP-адреса, ключи (идентификаторы) устройств, время и объём обмена, но не содержимое. Адреса никуда
//! не публикуются: звонящий пробует все посредники из своего списка, поэтому он на обоих устройствах должен совпадать.
//! Порты на роутере не открываются.

use super::{host, store, Origin};
use crate::crypto;
use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::http::StatusCode;
use iroh::dns::{BoxIter, DnsError, DnsResolver, Resolver, TxtRecordData};
use iroh::endpoint::{
    presets, Connection, ConnectionError, QuicTransportConfig, RecvStream, SendStream, VarInt,
};
use iroh::{Endpoint, EndpointAddr, PublicKey, RelayMode, RelayUrl, SecretKey};
use iroh::{TransportAddr, Watcher};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::future::Future;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex, RwLock, Weak};
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tower::ServiceExt;

const ALPN: &[u8] = b"multistation/remote/1";
/// Заголовок запроса (JSON) не больше.
const MAX_HEAD: usize = 4 * 1024;
/// Тело запроса не больше (кадры идут в ответах).
const MAX_REQUEST: usize = 64 * 1024;
/// Ответ (кадр) не больше.
const MAX_RESPONSE: usize = 32 * 1024 * 1024;
const DIAL_TIMEOUT: Duration = Duration::from_secs(20);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// Запрос целиком. Большой: кадр через общий посредник (десятки КБ в секунду) идёт долго, а оборвавшееся соединение
/// QUIC замечает сам и гораздо раньше.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(90);
/// Одновременных рукопожатий с ещё не известными узлами.
const MAX_HANDSHAKES: usize = 8;
/// Одновременных запросов в одном соединении.
const MAX_STREAMS: u32 = 8;
/// Запросов в секунду в одном соединении (у сеанса есть и свой предел, меньше).
const MAX_RPS: u32 = 200;
/// Узел, который только звонит, закрывается после такой тишины: посредник не видит устройство дольше нужного.
const IDLE_CLOSE: Duration = Duration::from_secs(120);

const CLOSE_NOT_ALLOWED: u32 = 1;
const CLOSE_OFF: u32 = 2;
const CLOSE_REPLACED: u32 = 3;

#[derive(Default)]
pub struct InternetState {
    running: Mutex<Option<Arc<Running>>>,
    /// Запуск и остановка — по одному.
    changing: tokio::sync::Mutex<()>,
    /// Звонки — по одному; отдельно от `changing`, чтобы долгий звонок не задерживал выключение.
    dialing: tokio::sync::Mutex<()>,
    /// Почему узел не запустился в последний раз.
    problem: Mutex<Option<String>>,
    test: RwLock<Option<TestNet>>,
}

/// Подмена сети: без посредников, адреса известны заранее. Только для тестов и e2e на одном компьютере.
#[derive(Clone)]
pub struct TestNet {
    pub bind: SocketAddr,
    /// Адреса устройства по его открытому ключу.
    #[allow(clippy::type_complexity)]
    pub dial: Arc<dyn Fn(&str) -> Vec<SocketAddr> + Send + Sync>,
}

/// Подмена из переменной окружения `порт,порт собеседника` — только в сборках разработчика.
fn test_net_from_env() -> Option<TestNet> {
    if cfg!(any(
        debug_assertions,
        feature = "test-hooks",
        feature = "dev-unofficial"
    )) {
        let value = std::env::var("DPP_REMOTE_INTERNET_TEST").ok()?;
        let (mine, theirs) = value.split_once(',')?;
        let mine: u16 = mine.trim().parse().ok()?;
        let theirs: u16 = theirs.trim().parse().ok()?;
        Some(TestNet {
            bind: (Ipv4Addr::LOCALHOST, mine).into(),
            dial: Arc::new(move |_| vec![(Ipv4Addr::LOCALHOST, theirs).into()]),
        })
    } else {
        None
    }
}

impl InternetState {
    pub(super) fn from_env() -> Self {
        InternetState {
            test: RwLock::new(test_net_from_env()),
            ..Default::default()
        }
    }

    /// Только для тестов: работать без посредников по заранее известным адресам.
    pub fn use_net_for_tests(&self, net: TestNet) {
        *self.test.write().expect("internet test lock") = Some(net);
    }

    /// Только для ручного теста: настоящая сеть и посредники.
    pub fn use_real_net_for_tests(&self) {
        *self.test.write().expect("internet test lock") = None;
    }

    fn test_net(&self) -> Option<TestNet> {
        self.test.read().expect("internet test lock").clone()
    }

    fn running(&self) -> Option<Arc<Running>> {
        self.running.lock().expect("internet lock").clone()
    }

    /// Адрес сокета работающего узла (для тестов).
    pub fn bound_for_tests(&self) -> Vec<SocketAddr> {
        self.running()
            .map(|r| r.endpoint.bound_sockets())
            .unwrap_or_default()
    }
}

/// Запущенный узел iroh.
struct Running {
    endpoint: Endpoint,
    /// С какой настройкой посредника запущен.
    relay: String,
    /// Исходящие соединения: ключ устройства → соединение.
    calls: Mutex<HashMap<String, Connection>>,
    /// Входящие соединения: устройство → соединение (одно на устройство).
    guests: Mutex<HashMap<String, Connection>>,
    used: Mutex<Instant>,
}

impl Running {
    fn close_guests(&self, code: u32) {
        for (_, c) in self.guests.lock().expect("guests lock").drain() {
            c.close(VarInt::from_u32(code), b"");
        }
    }
}

/// Отметка запроса, пришедшего по проверенному соединению из интернета. Создаётся только здесь: из сети расширение
/// запроса не подставить.
#[derive(Clone)]
pub(super) struct Caller {
    device_id: String,
}

impl Caller {
    pub(super) fn device_id(&self) -> &str {
        &self.device_id
    }
}

fn refused(code: &'static str) -> AppError {
    AppError::new(StatusCode::CONFLICT, format!("remote control: {code}")).with_code(code)
}

/// Может ли это устройство работать через интернет. На Android системе нужен контекст приложения: без него
/// библиотека аварийно завершила бы программу.
pub fn supported() -> bool {
    #[cfg(target_os = "android")]
    {
        crate::android::network_context_ready()
    }
    #[cfg(not(target_os = "android"))]
    {
        true
    }
}

/// Связь через интернет разрешена на этом устройстве. Ошибка чтения — «нет».
pub fn enabled(node: &Node) -> bool {
    supported() && store::internet(node).is_ok_and(|i| i.enabled)
}

/// Принимаем ли подключения из интернета: разрешены и управление этим компьютером, и связь через интернет.
pub fn accepting(node: &Node) -> bool {
    node.remote.can_host() && store::enabled(node) && enabled(node)
}

/// Свой сервер-посредник: только `https://имя[:порт]`, без пути, имени пользователя и параметров.
fn parse_relay(value: &str) -> Option<RelayUrl> {
    let url = reqwest::Url::parse(value).ok()?;
    let plain = value.len() <= 300
        && url.scheme() == "https"
        && url.host_str().is_some_and(|h| !h.is_empty())
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
        && url.path() == "/";
    plain.then(|| url.as_str().parse().ok()).flatten()
}

fn relay_mode(relay: &str) -> RelayMode {
    match parse_relay(relay) {
        Some(url) => RelayMode::custom([url]),
        None => RelayMode::Default,
    }
}

fn relay_urls(relay: &str) -> Vec<RelayUrl> {
    relay_mode(relay).relay_map().urls()
}

fn host_of(url: &RelayUrl) -> String {
    url.host_str()
        .unwrap_or_default()
        .trim_end_matches('.')
        .to_string()
}

/// Имена посредников — средствами системы: её же настройки DNS, без запасных чужих серверов имён.
#[derive(Debug, Clone, Copy)]
struct SystemDns;

type Lookup<T> = Pin<Box<dyn Future<Output = Result<BoxIter<T>, DnsError>> + Send + 'static>>;

async fn resolve(host: String) -> Result<Vec<SocketAddr>, DnsError> {
    let found = tokio::net::lookup_host((host.trim_end_matches('.'), 0)).await;
    found
        .map(|found| found.collect())
        .map_err(|_| n0_error::e!(DnsError::NoResponse))
}

impl Resolver for SystemDns {
    fn lookup_ipv4(&self, host: String) -> Lookup<Ipv4Addr> {
        Box::pin(async move {
            let found = resolve(host).await?.into_iter().filter_map(|a| match a {
                SocketAddr::V4(a) => Some(*a.ip()),
                SocketAddr::V6(_) => None,
            });
            Ok(Box::new(found) as BoxIter<_>)
        })
    }

    fn lookup_ipv6(&self, host: String) -> Lookup<Ipv6Addr> {
        Box::pin(async move {
            let found = resolve(host).await?.into_iter().filter_map(|a| match a {
                SocketAddr::V6(a) => Some(*a.ip()),
                SocketAddr::V4(_) => None,
            });
            Ok(Box::new(found) as BoxIter<_>)
        })
    }

    fn lookup_txt(&self, _host: String) -> Lookup<TxtRecordData> {
        Box::pin(async { Err(n0_error::e!(DnsError::NoResponse)) })
    }

    fn clear_cache(&self) {}

    fn reset(&self) -> Box<dyn Resolver> {
        Box::new(SystemDns)
    }
}

async fn bind(node: &Node, relay: &str) -> Result<Endpoint, String> {
    let identity = node.identity();
    let key = crate::db::signing_key(&identity).map_err(|e| e.message)?;
    let transport = QuicTransportConfig::builder()
        .max_concurrent_bidi_streams(VarInt::from_u32(MAX_STREAMS))
        .max_concurrent_uni_streams(VarInt::from_u32(0))
        .keep_alive_interval(Duration::from_secs(5))
        .build();
    let builder = Endpoint::builder(presets::Minimal)
        .secret_key(SecretKey::from_bytes(&key.to_bytes()))
        .alpns(vec![ALPN.to_vec()])
        .transport_config(transport)
        .dns_resolver(DnsResolver::custom(SystemDns));
    let builder = match node.remote.internet.test_net() {
        Some(net) => builder
            .relay_mode(RelayMode::Disabled)
            .clear_ip_transports()
            .bind_addr(net.bind)
            .map_err(|e| e.to_string())?,
        None => builder.relay_mode(relay_mode(relay)),
    };
    builder.bind().await.map_err(|e| e.to_string())
}

/// Запускает узел, если он ещё не запущен (или запущен с другой настройкой либо другим ключом). Держать `changing`.
async fn start_locked(node: &Arc<Node>) -> AppResult<Arc<Running>> {
    if !enabled(node) {
        return Err(refused("remote_internet_off"));
    }
    let relay = store::internet(node)?.relay;
    let me = crypto::b64_decode(&node.identity().public_key)?;
    if let Some(running) = node.remote.internet.running() {
        if running.relay == relay && running.endpoint.id().as_bytes().as_slice() == me {
            return Ok(running);
        }
        stop_locked(node, CLOSE_OFF).await;
    }
    let endpoint = match bind(node, &relay).await {
        Ok(endpoint) => endpoint,
        Err(e) => {
            crate::applog::important(
                node,
                "error",
                "security",
                "Связь через интернет для управления экраном не запустилась",
                &e,
            );
            *node.remote.internet.problem.lock().expect("problem lock") = Some(e);
            return Err(refused("remote_internet_failed"));
        }
    };
    *node.remote.internet.problem.lock().expect("problem lock") = None;
    let running = Arc::new(Running {
        endpoint,
        relay,
        calls: Mutex::default(),
        guests: Mutex::default(),
        used: Mutex::new(Instant::now()),
    });
    *node.remote.internet.running.lock().expect("internet lock") = Some(Arc::clone(&running));
    tokio::spawn(run(Arc::downgrade(node), Arc::clone(&running)));
    Ok(running)
}

async fn stop_locked(node: &Node, code: u32) {
    let running = node
        .remote
        .internet
        .running
        .lock()
        .expect("internet lock")
        .take();
    if let Some(running) = running {
        running.close_guests(code);
        // Прощание с собеседниками не должно задерживать ответ окну.
        tokio::spawn(async move {
            let _ = tokio::time::timeout(Duration::from_secs(5), running.endpoint.close()).await;
        });
    }
}

/// Приводит узел в соответствие настройкам: запуск программы, смена настроек.
pub async fn apply(node: &Arc<Node>) {
    let _changing = node.remote.internet.changing.lock().await;
    if accepting(node) {
        let _ = start_locked(node).await;
    } else if !enabled(node) {
        stop_locked(node, CLOSE_OFF).await;
    } else if let Some(running) = node.remote.internet.running() {
        // Звонить можно, принимать — нет. Если сменили посредника, следующий звонок запустит узел заново.
        running.close_guests(CLOSE_OFF);
    }
}

/// Конец работы программы: соединения закрываются, посредник узнаёт об уходе.
pub(super) fn shutdown(node: &Node) {
    let running = node
        .remote
        .internet
        .running
        .lock()
        .expect("internet lock")
        .take();
    if let Some(running) = running {
        running.close_guests(CLOSE_OFF);
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move { running.endpoint.close().await });
        }
    }
}

/// Приём соединений и уборка. Заканчивается вместе с узлом iroh.
async fn run(node: Weak<Node>, running: Arc<Running>) {
    let handshakes = Arc::new(Semaphore::new(MAX_HANDSHAKES));
    let mut tick = tokio::time::interval(Duration::from_secs(15));
    loop {
        tokio::select! {
            incoming = running.endpoint.accept() => {
                let (Some(incoming), Some(node)) = (incoming, node.upgrade()) else { break };
                let free = Arc::clone(&handshakes).try_acquire_owned();
                let (true, Ok(slot)) = (accepting(&node), free) else {
                    incoming.refuse();
                    continue;
                };
                let running = Arc::clone(&running);
                tokio::spawn(async move {
                    let shaken = tokio::time::timeout(HANDSHAKE_TIMEOUT, incoming).await;
                    drop(slot);
                    if let Ok(Ok(connection)) = shaken {
                        welcome(node, running, connection).await;
                    }
                });
            }
            _ = tick.tick() => {
                let Some(node) = node.upgrade() else { break };
                running.calls.lock().expect("calls lock").retain(|_, c| c.close_reason().is_none());
                let quiet = running.used.lock().expect("used lock").elapsed() > IDLE_CLOSE;
                if quiet && !accepting(&node) {
                    let _changing = node.remote.internet.changing.lock().await;
                    // Пока ждали замок, могли позвонить или заменить узел.
                    let quiet = running.used.lock().expect("used lock").elapsed() > IDLE_CLOSE;
                    let current = node.remote.internet.running().is_some_and(|r| Arc::ptr_eq(&r, &running));
                    if quiet && current {
                        stop_locked(&node, CLOSE_OFF).await;
                    }
                }
            }
        }
    }
    let _ = tokio::time::timeout(Duration::from_secs(5), running.endpoint.close()).await;
}

/// Действующее устройство семьи с этим ключом, которому можно управлять этим компьютером.
fn paired(node: &Arc<Node>, key: &str) -> Option<String> {
    let network = node.network_id()?;
    let me = node.identity().device_id;
    let device_id: String = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT device_id FROM devices
             WHERE public_key=?1 AND network_id=?2 AND status='active' AND device_id<>?3",
            params![key, network, me],
            |r| r.get(0),
        )
        .optional()
        .ok()
        .flatten()?
    };
    host::refusal(node, &device_id, Origin::Internet)
        .is_none()
        .then_some(device_id)
}

/// Соединение после рукопожатия: ключ собеседника уже доказан. Чужих отпускаем сразу.
async fn welcome(node: Arc<Node>, running: Arc<Running>, connection: Connection) {
    let key = crypto::b64_encode(connection.remote_id().as_bytes());
    let Some(device_id) = paired(&node, &key) else {
        connection.close(VarInt::from_u32(CLOSE_NOT_ALLOWED), b"");
        return;
    };
    {
        let mut guests = running.guests.lock().expect("guests lock");
        // Проверка под замком: выключение настройки закрывает все соединения из этого же списка.
        if !accepting(&node) {
            connection.close(VarInt::from_u32(CLOSE_OFF), b"");
            return;
        }
        if let Some(old) = guests.insert(device_id.clone(), connection.clone()) {
            old.close(VarInt::from_u32(CLOSE_REPLACED), b"");
        }
    }
    let router = super::api::peer_routes().with_state(Arc::clone(&node));
    let node = Arc::downgrade(&node);
    let mut window = (Instant::now(), 0u32);
    while let Ok((send, recv)) = connection.accept_bi().await {
        if window.0.elapsed() >= Duration::from_secs(1) {
            window = (Instant::now(), 0);
        }
        window.1 += 1;
        if window.1 > MAX_RPS || node.strong_count() == 0 {
            connection.close(VarInt::from_u32(CLOSE_NOT_ALLOWED), b"");
            break;
        }
        let caller = Caller {
            device_id: device_id.clone(),
        };
        let router = router.clone();
        tokio::spawn(async move {
            let _ = tokio::time::timeout(REQUEST_TIMEOUT, answer(router, caller, send, recv)).await;
        });
    }
    let mut guests = running.guests.lock().expect("guests lock");
    if guests
        .get(&device_id)
        .is_some_and(|c| c.stable_id() == connection.stable_id())
    {
        guests.remove(&device_id);
    }
}

/// Запрос в соединении: длина заголовка (4 байта), заголовок, тело до конца потока. Ответ: код (2 байта) и тело.
#[derive(Serialize, Deserialize)]
struct Head {
    path: String,
    device: String,
    timestamp: String,
    nonce: String,
    signature: String,
}

/// Только маршруты управления экраном и только простые знаки в адресе.
fn path_ok(path: &str) -> bool {
    path.starts_with(super::PEER_PREFIX)
        && path.len() <= 200
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'/' || b == b'-')
}

async fn answer(
    router: axum::Router,
    caller: Caller,
    mut send: SendStream,
    mut recv: RecvStream,
) -> Option<()> {
    let mut length = [0u8; 4];
    recv.read_exact(&mut length).await.ok()?;
    let length = u32::from_be_bytes(length) as usize;
    if length > MAX_HEAD {
        return None;
    }
    let mut head = vec![0u8; length];
    recv.read_exact(&mut head).await.ok()?;
    let head: Head = serde_json::from_slice(&head).ok()?;
    if !path_ok(&head.path) {
        return None;
    }
    let body = recv.read_to_end(MAX_REQUEST).await.ok()?;
    let mut request = axum::http::Request::post(&head.path)
        .header("content-type", "application/json")
        .header(crate::sync::HEADER_DEVICE, &head.device)
        .header(crate::sync::HEADER_TIMESTAMP, &head.timestamp)
        .header(crate::sync::HEADER_NONCE, &head.nonce)
        .header(crate::sync::HEADER_SIGNATURE, &head.signature)
        .body(axum::body::Body::from(body))
        .ok()?;
    request.extensions_mut().insert(caller);
    let response = router.oneshot(request).await.ok()?;
    let status = response.status().as_u16();
    let body = axum::body::to_bytes(response.into_body(), MAX_RESPONSE)
        .await
        .ok()?;
    send.write_all(&status.to_be_bytes()).await.ok()?;
    send.write_all(&body).await.ok()?;
    send.finish().ok()?;
    // Дождаться, пока собеседник заберёт ответ: иначе поток оборвётся вместе с задачей.
    let _ = send.stopped().await;
    Some(())
}

/// Соединение с устройством: уже открытое или новое. Второе значение — было ли оно открыто раньше.
async fn call(node: &Arc<Node>, public_key: &str) -> AppResult<(Connection, bool)> {
    let _dialing = node.remote.internet.dialing.lock().await;
    let running = {
        let _changing = node.remote.internet.changing.lock().await;
        start_locked(node).await?
    };
    *running.used.lock().expect("used lock") = Instant::now();
    let open = running
        .calls
        .lock()
        .expect("calls lock")
        .get(public_key)
        .filter(|c| c.close_reason().is_none())
        .cloned();
    if let Some(connection) = open {
        return Ok((connection, true));
    }
    let bytes: [u8; 32] = crypto::b64_decode(public_key)?
        .try_into()
        .map_err(|_| refused("remote_handshake"))?;
    let id = PublicKey::from_bytes(&bytes).map_err(|_| refused("remote_handshake"))?;
    let addresses: Vec<TransportAddr> = match node.remote.internet.test_net() {
        Some(net) => (net.dial)(public_key)
            .into_iter()
            .map(TransportAddr::Ip)
            .collect(),
        None => relay_urls(&running.relay)
            .into_iter()
            .map(TransportAddr::Relay)
            .collect(),
    };
    let address = EndpointAddr::from_parts(id, addresses);
    let connection = tokio::time::timeout(DIAL_TIMEOUT, running.endpoint.connect(address, ALPN))
        .await
        .ok()
        .and_then(Result::ok)
        // Рукопожатие iroh уже проверило ключ; здесь — чтобы это не зависело от чужого кода.
        .filter(|c| c.remote_id() == id)
        .ok_or_else(|| refused("remote_internet_unreachable"))?;
    // Пока звонили, настройку могли выключить или сменить.
    let current = node.remote.internet.running();
    if !enabled(node) || !current.is_some_and(|r| Arc::ptr_eq(&r, &running)) {
        connection.close(VarInt::from_u32(CLOSE_OFF), b"");
        return Err(refused("remote_internet_off"));
    }
    *running.used.lock().expect("used lock") = Instant::now();
    running
        .calls
        .lock()
        .expect("calls lock")
        .insert(public_key.to_string(), connection.clone());
    Ok((connection, false))
}

/// Собеседник сам закрыл соединение: выключил связь через интернет, управление или программу либо отключил нас от
/// семьи. Сеанса у него уже нет, звонить снова незачем.
fn dismissed(connection: &Connection) -> bool {
    matches!(
        connection.close_reason(),
        Some(ConnectionError::ApplicationClosed(close))
            if close.error_code == VarInt::from_u32(CLOSE_OFF)
                || close.error_code == VarInt::from_u32(CLOSE_NOT_ALLOWED)
    )
}

async fn exchange(
    connection: &Connection,
    head: &[u8],
    body: &[u8],
) -> Option<(StatusCode, Vec<u8>)> {
    let (mut send, mut recv) = connection.open_bi().await.ok()?;
    send.write_all(&u32::try_from(head.len()).ok()?.to_be_bytes())
        .await
        .ok()?;
    send.write_all(head).await.ok()?;
    send.write_all(body).await.ok()?;
    send.finish().ok()?;
    let mut status = [0u8; 2];
    recv.read_exact(&mut status).await.ok()?;
    let status = StatusCode::from_u16(u16::from_be_bytes(status)).ok()?;
    let body = recv.read_to_end(MAX_RESPONSE).await.ok()?;
    Some((status, body))
}

/// Подписанный запрос устройству с этим ключом. `again` — если прежнее соединение оказалось мёртвым, позвонить заново
/// и повторить (только для первого шага: повтор сообщения сеанса отклонили бы как подмену). Если собеседник во время
/// сеанса сам закрыл соединение, ответ — `remote_ended`.
pub(super) async fn post(
    node: &Arc<Node>,
    public_key: &str,
    path: &str,
    body: &[u8],
    again: bool,
) -> AppResult<(StatusCode, Vec<u8>)> {
    let over =
        || AppError::new(StatusCode::GONE, "remote session is over").with_code("remote_ended");
    let last = node.remote.internet.running().and_then(|r| {
        let calls = r.calls.lock().expect("calls lock");
        calls.get(public_key).cloned()
    });
    if !again && last.is_some_and(|c| dismissed(&c)) {
        return Err(over());
    }
    loop {
        let (connection, reused) = call(node, public_key).await?;
        let [device, timestamp, nonce, signature] =
            crate::sync::signed_headers(node, "POST", path, body, None)?.map(|(_, value)| value);
        let head = serde_json::to_vec(&Head {
            path: path.to_string(),
            device,
            timestamp,
            nonce,
            signature,
        })?;
        let sent = tokio::time::timeout(REQUEST_TIMEOUT, exchange(&connection, &head, body)).await;
        if let Ok(Some(answer)) = sent {
            return Ok(answer);
        }
        if !again && dismissed(&connection) {
            return Err(over());
        }
        // Не вышло: следующий запрос позвонит заново.
        connection.close(VarInt::from_u32(0), b"");
        if !(again && reused) {
            return Err(refused("remote_internet_unreachable"));
        }
    }
}

/// Система сообщила о смене сети (Android сам об этом библиотеке не говорит).
pub async fn network_changed(node: &Node) {
    if let Some(running) = node.remote.internet.running() {
        running.endpoint.network_change().await;
    }
}

/// Идёт ли обмен напрямую (`direct`) или через посредника (`relay`).
fn path_kind(connection: &Connection) -> &'static str {
    let paths = connection.paths();
    let selected = paths.iter().find(|p| p.is_selected());
    match selected {
        Some(p) if p.is_relay() => "relay",
        Some(_) => "direct",
        None => "unknown",
    }
}

/// Для интерфейса: настройка, связь с посредником и пути открытых соединений.
pub fn status(node: &Node) -> AppResult<Value> {
    let config = store::internet(node)?;
    let running = node.remote.internet.running();
    let relays: Vec<_> = running
        .as_ref()
        .map(|r| r.endpoint.home_relay_status().get())
        .unwrap_or_default();
    let connected = relays.iter().find(|r| r.is_connected());
    let guests: Vec<Value> = running
        .as_ref()
        .map(|r| {
            let guests = r.guests.lock().expect("guests lock");
            guests
                .iter()
                .map(|(id, c)| json!({ "device_id": id, "path": path_kind(c) }))
                .collect()
        })
        .unwrap_or_default();
    Ok(json!({
        "supported": supported(),
        "enabled": config.enabled,
        "relay": config.relay,
        "default_relays": relay_urls("").iter().map(host_of).collect::<Vec<_>>(),
        "accepting": accepting(node),
        "running": running.is_some(),
        "connected_relay": connected.map(|r| host_of(r.url())),
        "problem": node.remote.internet.problem.lock().expect("problem lock").clone(),
        "guests": guests,
    }))
}

/// Путь исходящего соединения с устройством, если оно открыто.
pub(super) fn call_path(node: &Node, public_key: &str) -> Option<&'static str> {
    let running = node.remote.internet.running()?;
    let calls = running.calls.lock().expect("calls lock");
    calls.get(public_key).map(path_kind)
}

/// Включить, выключить, сменить посредника. Только взрослый; включение и смена посредника — опасное действие.
/// Выключение сразу закрывает соединения и сеансы, идущие через интернет.
pub fn configure(
    node: &Arc<Node>,
    on: bool,
    relay: Option<&str>,
    proof: &crate::security::Proof<'_>,
) -> AppResult<()> {
    crate::child_mode::require_adult(node, "remote control settings")?;
    let config = store::internet(node)?;
    if on && !supported() {
        return Err(refused("remote_internet_unsupported"));
    }
    let relay = match relay.map(str::trim) {
        None => config.relay.clone(),
        Some("") => String::new(),
        Some(value) => match parse_relay(value) {
            Some(url) => url.to_string(),
            None => {
                return Err(AppError::bad_request("bad relay address").with_code("remote_relay_bad"))
            }
        },
    };
    let changed_relay = relay != config.relay;
    if (on && !config.enabled) || changed_relay {
        crate::security::confirm(node, proof)?;
    }
    store::set_internet(node, on, &relay)?;
    if !on || changed_relay {
        host::end_internet(node, "internet");
    }
    let what = match (config.enabled, on) {
        (false, true) => Some("Управление экраном через интернет разрешено"),
        (true, false) => Some("Управление экраном через интернет запрещено"),
        _ if changed_relay => Some("Изменён сервер-посредник управления экраном"),
        _ => None,
    };
    if let Some(what) = what {
        crate::applog::important(node, "warn", "security", what, &relay);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_https_relays_are_accepted() {
        assert!(parse_relay("https://relay.example.org").is_some());
        assert!(parse_relay("https://relay.example.org:8443/").is_some());
        for bad in [
            "",
            "relay.example.org",
            "http://relay.example.org",
            "https://user:pw@relay.example.org",
            "https://relay.example.org/path",
            "https://relay.example.org/?a=1",
            "https://relay.example.org/#a",
            "file:///c:/x",
        ] {
            assert!(parse_relay(bad).is_none(), "{bad}");
        }
        assert_eq!(relay_urls("https://relay.example.org").len(), 1);
        assert!(relay_urls("").len() > 1);
    }

    #[test]
    fn only_remote_control_paths_pass() {
        assert!(path_ok("/api/peer/remote/hello"));
        assert!(path_ok("/api/peer/remote/s/0a1b/frame"));
        for bad in [
            "/api/peer/explorer/x/list",
            "/api/peer/remote/../sync",
            "/api/peer/remote/%2e%2e/sync",
            "/api/peer/remote/hello?x=1",
            "/api/status",
        ] {
            assert!(!path_ok(bad), "{bad}");
        }
    }

    /// Соединение доказало одно устройство, а запрос подписало другое (тоже из семьи): отказ. Без отметки соединения и
    /// без домашнего адреса — тоже.
    #[tokio::test]
    async fn a_request_must_be_signed_by_the_device_that_holds_the_connection() {
        let open = |name: &str| {
            let dir = tempfile::tempdir().unwrap();
            let node = Node::open(crate::db::NodeConfig {
                data_dir: dir.path().to_path_buf(),
                node_name: name.into(),
                local_port: 0,
                peer_port: 4000,
                advertise_url: None,
            })
            .unwrap();
            (node, dir)
        };
        let (host_node, _a) = open("host");
        let (phone, _b) = open("phone");
        host_node
            .remote
            .use_fake_for_tests(Arc::new(crate::remote::backend::Fake::new(None)));
        crate::sync::create_network(&host_node, "f").unwrap();
        let signer = phone.identity();
        let network = host_node.network_id().unwrap();
        host_node
            .db
            .lock()
            .unwrap()
            .execute(
                "INSERT INTO devices(device_id, network_id, name, public_key, status, joined_at)
                 VALUES(?1, ?2, 'phone', ?3, 'active', '2026-01-01T00:00:00Z')",
                params![signer.device_id, network, signer.public_key],
            )
            .unwrap();
        store::set_password_hash(&host_node, "hash").unwrap();
        store::set_enabled(&host_node, true).unwrap();
        store::set_internet(&host_node, true, "").unwrap();

        let path = "/api/peer/remote/hello";
        let send = |caller: Option<&str>| {
            let eph = crate::remote::wire::ephemeral().unwrap().public.clone();
            let body = json!({ "v": 1, "to": host_node.identity().device_id, "eph": eph });
            let body = serde_json::to_vec(&body).unwrap();
            let mut request = axum::http::Request::post(path);
            for (name, value) in
                crate::sync::signed_headers(&phone, "POST", path, &body, None).unwrap()
            {
                request = request.header(name, value);
            }
            let mut request = request.body(axum::body::Body::from(body)).unwrap();
            if let Some(id) = caller {
                request.extensions_mut().insert(Caller {
                    device_id: id.into(),
                });
            }
            let router = crate::remote::api::peer_routes().with_state(Arc::clone(&host_node));
            async move { router.oneshot(request).await.unwrap().status() }
        };
        assert_eq!(send(Some(&signer.device_id)).await, StatusCode::OK);
        assert_eq!(send(Some("another")).await, StatusCode::FORBIDDEN);
        assert_eq!(send(None).await, StatusCode::FORBIDDEN);
        // Настройку выключили: тот же правильный запрос уже не проходит.
        store::set_internet(&host_node, false, "").unwrap();
        assert_eq!(send(Some(&signer.device_id)).await, StatusCode::FORBIDDEN);
    }
}
