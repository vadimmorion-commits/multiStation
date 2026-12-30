//! Удалённое управление экраном компьютера или телефона: в домашней сети, а если это разрешили на обоих устройствах —
//! и через интернет ([`internet`]).
//!
//! Управляемый принимает только устройства своей семьи (подпись ключом устройства), не заблокированные и не
//! детские, только из домашней сети (или по проверенному соединению [`internet`]) и только с паролем доступа; выключено по умолчанию; во время сеанса на экране
//! плашка с кнопкой «Отключить». Права никогда не выдаются по признаку «запрос с 127.0.0.1»: наоборот, loopback
//! отклоняется (так приходят пересылка посредника и Tor). Веб управляющего ходит только к своему узлу. Телефон сверх
//! этого спрашивает согласие на месте перед каждым сеансом.
//!
//! Модули: [`host`] — управляемая сторона, [`client`] — управляющая, [`wire`] — шифрование канала, [`frame`] —
//! плитки кадра, [`input`] — ввод, [`backend`] / `win` / [`phone`] — всё, что трогает систему, [`store`] —
//! `remote.db`, [`files`] — тот же пароль для файлов через интернет, [`api`] — локальные и peer-маршруты.

pub mod api;
pub mod backend;
pub mod client;
pub mod files;
pub mod frame;
pub mod host;
pub mod input;
pub mod internet;
pub mod phone;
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
/// Сколько ждём ответа человека на телефоне: молчание — отказ.
const CONFIRM_WITHIN_MS: u64 = 60_000;
/// Телефон: столько без единого действия управляющего — и сеанс заканчивается (забытое окно держало бы его
/// экран включённым без конца). Компьютера это не касается.
const IDLE_INPUT_AFTER_MS: u64 = 10 * 60_000;
/// Пауза перед новым запросом после двух отказов подряд.
const DECLINE_PAUSE_MS: u64 = 60_000;

/// Состояние удалённого управления узла.
pub struct RemoteState {
    backend: RwLock<Arc<dyn Backend>>,
    /// Умею подключаться к чужому экрану (Windows и Android).
    control_allowed: AtomicBool,
    loopback_allowed: AtomicBool,
    release_after_ms: AtomicU64,
    end_after_ms: AtomicU64,
    idle_input_after_ms: AtomicU64,
    confirm_within_ms: AtomicU64,
    decline_pause_ms: AtomicU64,
    pub(crate) store: Mutex<Option<rusqlite::Connection>>,
    pub(crate) host: host::HostState,
    pub(crate) client: client::ClientState,
    pub(crate) files: files::FilesState,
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
        // Подменённый «телефон»: в этом файле — ответ человека за ним.
        if let Some(answers) = std::env::var_os("DPP_REMOTE_FAKE_PHONE").filter(|v| !v.is_empty()) {
            let fake = phone::FakePhone::new(log, Some(answers.into()));
            return Some(Arc::new(phone::Phone::new(fake)));
        }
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
    #[cfg(target_os = "android")]
    {
        Arc::new(phone::Phone::new(crate::android_remote::Android))
    }
    #[cfg(not(any(windows, target_os = "android")))]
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
            idle_input_after_ms: AtomicU64::new(IDLE_INPUT_AFTER_MS),
            confirm_within_ms: AtomicU64::new(CONFIRM_WITHIN_MS),
            decline_pause_ms: AtomicU64::new(DECLINE_PAUSE_MS),
            store: Mutex::new(None),
            host: Default::default(),
            client: Default::default(),
            files: Default::default(),
            internet: internet::InternetState::from_env(),
        }
    }
}

impl RemoteState {
    pub fn backend(&self) -> Arc<dyn Backend> {
        Arc::clone(&self.backend.read().expect("remote backend lock"))
    }

    /// Умею показывать свой экран и принимать управление (Windows и Android).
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

    /// Только для тестов: короче срок «телефон без действий».
    pub fn set_idle_input_for_tests(&self, after_ms: u64) {
        self.idle_input_after_ms.store(after_ms, Ordering::SeqCst);
    }

    /// Только для тестов: короче срок ответа на телефоне и пауза после отказов.
    pub fn set_confirm_for_tests(&self, within_ms: u64, pause_ms: u64) {
        self.confirm_within_ms.store(within_ms, Ordering::SeqCst);
        self.decline_pause_ms.store(pause_ms, Ordering::SeqCst);
    }

    fn confirm_within(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.confirm_within_ms.load(Ordering::SeqCst))
    }

    fn decline_pause(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.decline_pause_ms.load(Ordering::SeqCst))
    }

    fn release_after(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.release_after_ms.load(Ordering::SeqCst))
    }

    fn idle_input_after(&self) -> std::time::Duration {
        std::time::Duration::from_millis(self.idle_input_after_ms.load(Ordering::SeqCst))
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
    files::end_all(node, "shutdown");
    internet::shutdown(node);
}
