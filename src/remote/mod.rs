//! Удалённое управление экраном компьютера: в домашней сети, а если это разрешили на обоих устройствах — и через
//! интернет ([`internet`]).
//!
//! Управляемый принимает только устройства своей семьи (подпись ключом устройства), не заблокированные и не
//! детские, только из домашней сети (или по проверенному соединению [`internet`]) и только с паролем доступа; выключено по умолчанию; во время сеанса на экране
//! плашка с кнопкой «Отключить». Права никогда не выдаются по признаку «запрос с 127.0.0.1»: наоборот, loopback
//! отклоняется (так приходят пересылка посредника и Tor). Веб управляющего ходит только к своему узлу.
//!
//! Модули: [`host`] — управляемая сторона, [`client`] — управляющая, [`wire`] — шифрование канала, [`frame`] —
//! плитки кадра, [`input`] — ввод, [`backend`] / `win` — всё, что трогает систему, [`store`] — `remote.db`,
//! [`api`] — локальные и peer-маршруты.

pub mod api;
pub mod backend;
pub mod client;
pub mod frame;
pub mod host;
pub mod input;
pub mod internet;
pub mod store;
#[cfg(windows)]
mod win;
pub mod wire;

use crate::db::Node;
use backend::Backend;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

/// Префикс peer-маршрутов.
pub const PEER_PREFIX: &str = "/api/peer/remote/";
/// Молчание управляющего, после которого отпускаются зажатые клавиши и кнопки.
const RELEASE_AFTER_MS: u64 = 3_000;
/// Молчание управляющего, после которого сеанс заканчивается.
const END_AFTER_MS: u64 = 15_000;

/// Состояние удалённого управления узла.
pub struct RemoteState {
    backend: RwLock<Arc<dyn Backend>>,
    /// Умею подключаться к чужому экрану: Windows и Android (показывать свой — только Windows).
    control_allowed: AtomicBool,
    loopback_allowed: AtomicBool,
    release_after_ms: AtomicU64,
    end_after_ms: AtomicU64,
    pub(crate) store: Mutex<Option<rusqlite::Connection>>,
    pub(crate) host: host::HostState,
    pub(crate) client: client::ClientState,
    pub internet: internet::InternetState,
}

/// Откуда пришёл запрос управления.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Адрес домашней сети.
    Home(IpAddr),
    /// Проверенное соединение через интернет: ключ устройства доказан рукопожатием ([`internet`]).
    Internet,
}

/// Подмена экрана и ввода из переменной окружения — только в сборках разработчика (e2e), не в релизной.
fn fake_from_env() -> Option<Arc<dyn Backend>> {
    if cfg!(any(
        debug_assertions,
        feature = "test-hooks",
        feature = "dev-unofficial"
    )) {
        let value = std::env::var_os("DPP_REMOTE_FAKE").filter(|v| !v.is_empty())?;
        let log = (value != "1").then(|| std::path::PathBuf::from(value));
        Some(Arc::new(backend::Fake::new(log)))
    } else {
        None
    }
}

/// Тестовый процесс cargo настоящий экран и ввод не получает никогда.
fn system_backend() -> Arc<dyn Backend> {
    let test_process =
        cfg!(test) || std::env::current_exe().is_ok_and(|exe| crate::tray::is_cargo_test_exe(&exe));
    if test_process {
        return Arc::new(backend::Unsupported);
    }
    #[cfg(windows)]
    {
        Arc::new(win::Windows)
    }
    #[cfg(not(windows))]
    {
        Arc::new(backend::Unsupported)
    }
}

impl Default for RemoteState {
    fn default() -> Self {
        let fake = fake_from_env();
        // Подменённый узел e2e работает на одном компьютере: ему нужен loopback.
        let loopback = fake.is_some();
        RemoteState {
            backend: RwLock::new(fake.unwrap_or_else(system_backend)),
            control_allowed: AtomicBool::new(loopback || cfg!(any(windows, target_os = "android"))),
            loopback_allowed: AtomicBool::new(loopback),
            release_after_ms: AtomicU64::new(RELEASE_AFTER_MS),
            end_after_ms: AtomicU64::new(END_AFTER_MS),
            store: Mutex::new(None),
            host: Default::default(),
            client: Default::default(),
            internet: internet::InternetState::from_env(),
        }
    }
}

impl RemoteState {
    pub fn backend(&self) -> Arc<dyn Backend> {
        Arc::clone(&self.backend.read().expect("remote backend lock"))
    }

    /// Умею показывать свой экран и принимать управление (только Windows).
    pub fn can_host(&self) -> bool {
        self.backend().supported()
    }

    /// Умею подключаться к чужому экрану и управлять им (Windows и Android).
    pub fn can_control(&self) -> bool {
        self.control_allowed.load(Ordering::SeqCst)
    }

    /// Только для тестов: проверить узел, который не умеет управлять чужим экраном (или наоборот).
    pub fn set_control_for_tests(&self, allowed: bool) {
        self.control_allowed.store(allowed, Ordering::SeqCst);
    }

    /// Запоминать пароль доступа можно только там, где есть защищённое хранилище (Windows).
    pub fn can_remember(&self) -> bool {
        cfg!(windows)
    }

    /// Только для тестов: подмена экрана и ввода и работа двух узлов на одном компьютере. Настоящий узел этого не
    /// вызывает.
    pub fn use_fake_for_tests(&self, fake: Arc<dyn Backend>) {
        // Подмена заменяет и настоящую систему: тесты проходят и там, где управлять экраном нельзя (Linux).
        self.control_allowed.store(true, Ordering::SeqCst);
        *self.backend.write().expect("remote backend lock") = fake;
        self.loopback_allowed.store(true, Ordering::SeqCst);
    }

    /// Только для тестов: короче сроки «отпустить клавиши» и «закончить сеанс».
    pub fn set_timeouts_for_tests(&self, release_after_ms: u64, end_after_ms: u64) {
        self.release_after_ms
            .store(release_after_ms, Ordering::SeqCst);
        self.end_after_ms.store(end_after_ms, Ordering::SeqCst);
    }

    fn release_after(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.release_after_ms.load(Ordering::SeqCst))
    }

    fn end_after(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.end_after_ms.load(Ordering::SeqCst))
    }

    fn loopback_allowed(&self) -> bool {
        self.loopback_allowed.load(Ordering::SeqCst)
    }
}

/// Адрес из своей домашней сети: частные IPv4 и link-local, IPv6 `fe80::/10` и `fc00::/7`. Loopback не считается
/// (так приходят посредник, Tor и обратный прокси), CGNAT 100.64/10 тоже (сети провайдеров и VPN).
pub fn home_source(ip: &IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            let first = v6.segments()[0];
            (first & 0xffc0) == 0xfe80 || (first & 0xfe00) == 0xfc00
        }
    }
}

pub(crate) fn source_allowed(node: &Node, ip: &IpAddr) -> bool {
    home_source(ip) || (node.remote.loopback_allowed() && ip.to_canonical().is_loopback())
}

/// Запрос идущего сеанса от того же адреса: общий ограничитель peer-порта его не считает (кадры и ввод идут чаще
/// его предела), у сеанса свой. Номер сеанса — случайный, без него послабления нет.
pub fn is_session_request(node: &Node, path: &str, ip: IpAddr) -> bool {
    path.strip_prefix("/api/peer/remote/s/")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(sid, _)| node.remote.host.is_session(sid, ip))
}

/// Конец работы узла: идущий сеанс заканчивается, клавиши отпускаются.
pub fn shutdown(node: &Arc<Node>) {
    host::end(node, None, "shutdown");
    internet::shutdown(node);
}
