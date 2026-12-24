//! Тесты помощника без окна UAC и без изменений настоящей системы: помощник — поток этого процесса на канале в
//! памяти, реестр, службы, гибернация и папка страховки — подмены в памяти ([`MockBackend`], [`MemStore`]).
//! Настоящий канал Windows, ACL, handoff-файл и WinAPI на временном разделе `HKCU\Software\dpp-test-…` — в
//! `win::tests`.

use super::*;
use crate::error::AppError;
use crate::syshelp::{
    apply_package_ids, apply_tweak, catalog, computer_status, find_tweak, journal,
    preview_package_ids, preview_tweak, register_test_tweak, rollback_session, rollback_tweak,
    tweak_enabled, Risk,
};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc;

pub(crate) const SID: &str = "S-1-5-21-1000-2000-3000-1001";
pub(crate) const NODE_PID: u32 = 4242;
/// Время создания процесса узла (FILETIME) в тестах.
pub(crate) const NODE_STARTED: u64 = 133_000_000_000_000_000;
pub(crate) const HELPER_PID: u32 = 777;
const SESSION: &str = "h100-0a0b0c0d";
/// Цели allow-list помощника (твики каталога `disable_telemetry_policy`, `disable_delivery_optimization`,
/// `disable_cortana_policy`).
const TEL: &str = r"SOFTWARE\Policies\Microsoft\Windows\DataCollection";
const DO: &str = r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization";
const SEARCH: &str = r"SOFTWARE\Policies\Microsoft\Windows\Windows Search";
const TELEMETRY: &str = "disable_telemetry_policy";
const TS: &str = r"SYSTEM\CurrentControlSet\Control\Terminal Server";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const INSTALLER: &str = r"SOFTWARE\Policies\Microsoft\Windows\Installer";

fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
}

fn secs(v: u64) -> Duration {
    Duration::from_secs(v)
}

fn dword(v: u32) -> RegValue {
    RegValue::dword(v)
}

fn sz(v: &str) -> RegValue {
    RegValue::new(RegKind::Sz, v)
}

fn has_cyrillic(s: &str) -> bool {
    s.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c))
}

// ---------------------------------------------------------------------------
// Подмены: система и папка страховки

type RegKey = (Hive, String, String);

fn reg_key(hive: Hive, path: &str, name: &str) -> RegKey {
    (hive, lower(path), lower(name))
}

/// Реестр, службы и гибернация в памяти. Общий для «системы» узла ([`BackendOps`]) и помощника в потоке.
#[derive(Default)]
pub(crate) struct MockBackend {
    regs: Mutex<HashMap<RegKey, RegValue>>,
    services: Mutex<HashMap<String, ServiceState>>,
    hibernate: AtomicBool,
    /// Правила брандмауэра в памяти по имени.
    firewall: Mutex<HashMap<String, FirewallRule>>,
    /// Изменения системы по порядку (запись, удаление, службы, гибернация, брандмауэр).
    changes: Mutex<Vec<String>>,
    /// Изменения завершаются ошибкой.
    pub(crate) fail_writes: AtomicBool,
    /// Запись «проходит», но значение не меняется (проверка чтением после записи).
    pub(crate) ignore_writes: AtomicBool,
    /// Помощник падает посреди записи: значение уже записано, ответа узлу нет (паника потока помощника).
    pub(crate) crash_on_write: AtomicBool,
    /// Запись значения идёт столько миллисекунд (долгая операция помощника).
    pub(crate) slow_write_ms: AtomicU64,
}

impl MockBackend {
    pub(crate) fn set(&self, hive: Hive, path: &str, name: &str, value: Option<RegValue>) {
        let mut regs = lock(&self.regs);
        match value {
            Some(v) => {
                regs.insert(reg_key(hive, path, name), v);
            }
            None => {
                regs.remove(&reg_key(hive, path, name));
            }
        }
    }

    pub(crate) fn get(&self, hive: Hive, path: &str, name: &str) -> Option<RegValue> {
        lock(&self.regs).get(&reg_key(hive, path, name)).cloned()
    }

    pub(crate) fn add_service(&self, name: &str, start: ServiceStart, running: bool, driver: bool) {
        lock(&self.services).insert(
            lower(name),
            ServiceState {
                start,
                running,
                driver,
            },
        );
    }

    pub(crate) fn service(&self, name: &str) -> Option<ServiceState> {
        lock(&self.services).get(&lower(name)).copied()
    }

    pub(crate) fn set_hibernate(&self, on: bool) {
        self.hibernate.store(on, Ordering::SeqCst);
    }

    pub(crate) fn changes(&self) -> Vec<String> {
        lock(&self.changes).clone()
    }

    fn change(&self, what: String) -> Result<(), String> {
        lock(&self.changes).push(what);
        if self.fail_writes.load(Ordering::SeqCst) {
            return Err("отказано в доступе (тест)".to_string());
        }
        Ok(())
    }
}

impl Backend for MockBackend {
    fn read_value(&self, hive: Hive, path: &str, name: &str) -> Result<Option<RegValue>, String> {
        Ok(self.get(hive, path, name))
    }

    fn write_value(
        &self,
        hive: Hive,
        path: &str,
        name: &str,
        value: &RegValue,
    ) -> Result<(), String> {
        self.change(format!(
            "write {}\\{path}\\{name}={}",
            hive.tag(),
            value.encode()
        ))?;
        let slow = self.slow_write_ms.load(Ordering::SeqCst);
        if slow > 0 {
            std::thread::sleep(ms(slow));
        }
        if !self.ignore_writes.load(Ordering::SeqCst) {
            self.set(hive, path, name, Some(value.clone()));
        }
        if self.crash_on_write.load(Ordering::SeqCst) {
            panic!("помощник упал посреди записи (тест)");
        }
        Ok(())
    }

    fn delete_value(&self, hive: Hive, path: &str, name: &str) -> Result<(), String> {
        self.change(format!("delete {}\\{path}\\{name}", hive.tag()))?;
        if !self.ignore_writes.load(Ordering::SeqCst) {
            self.set(hive, path, name, None);
        }
        Ok(())
    }

    fn export_branch(&self, hive: Hive, path: &str) -> Result<Option<String>, String> {
        let root = lower(path);
        let inner = format!("{root}\\");
        let mut sections: BTreeMap<String, Vec<(String, u32, Vec<u8>)>> = BTreeMap::new();
        for ((h, p, n), v) in lock(&self.regs).iter() {
            if *h == hive && (*p == root || p.starts_with(&inner)) {
                let (ty, bytes) = reg_value_raw(v)?;
                sections
                    .entry(format!("{}\\{p}", hive.long()))
                    .or_default()
                    .push((n.clone(), ty, bytes));
            }
        }
        if sections.is_empty() {
            return Ok(None);
        }
        let list: Vec<RegSection> = sections.into_iter().collect();
        Ok(Some(reg_export_text(&list, &[])))
    }

    fn service_query(&self, name: &str) -> Result<ServiceState, String> {
        self.service(name)
            .ok_or_else(|| format!("службы {name} нет"))
    }

    fn service_set_start(&self, name: &str, start: ServiceStart) -> Result<(), String> {
        self.change(format!("service_set_start {name} {}", start.tag()))?;
        lock(&self.services)
            .get_mut(&lower(name))
            .ok_or("нет службы")?
            .start = start;
        Ok(())
    }

    fn service_start(&self, name: &str) -> Result<(), String> {
        self.change(format!("service_start {name}"))?;
        lock(&self.services)
            .get_mut(&lower(name))
            .ok_or("нет службы")?
            .running = true;
        Ok(())
    }

    fn service_stop(&self, name: &str) -> Result<(), String> {
        self.change(format!("service_stop {name}"))?;
        lock(&self.services)
            .get_mut(&lower(name))
            .ok_or("нет службы")?
            .running = false;
        Ok(())
    }

    fn hibernate_enabled(&self) -> Result<bool, String> {
        Ok(self.hibernate.load(Ordering::SeqCst))
    }

    fn set_hibernation(&self, on: bool) -> Result<(), String> {
        self.change(format!("hibernation {on}"))?;
        self.set_hibernate(on);
        Ok(())
    }

    fn self_exe(&self) -> Result<String, String> {
        Ok(r"C:\Program Files\MultiStation\dpp.exe".to_string())
    }

    fn firewall_set(&self, rule: &FirewallRule) -> Result<(), String> {
        self.change(format!("firewall_set {}", rule.name))?;
        lock(&self.firewall).insert(rule.name.clone(), rule.clone());
        Ok(())
    }

    fn firewall_exists(&self, name: &str) -> Result<bool, String> {
        Ok(lock(&self.firewall).contains_key(name))
    }

    fn firewall_remove(&self, name: &str) -> Result<(), String> {
        self.change(format!("firewall_remove {name}"))?;
        lock(&self.firewall).remove(name);
        Ok(())
    }
}

/// Папка страховки в памяти: файл и признак «записан помощником с правами администратора».
#[derive(Default)]
pub(crate) struct MemStore {
    files: Mutex<HashMap<String, (Vec<u8>, bool)>>,
    /// Новые файлы — «не от администратора» (как папка, которую подменили без прав).
    pub(crate) unprivileged: AtomicBool,
    pub(crate) fail_create: AtomicBool,
    logs: Mutex<Vec<(String, String)>>,
    /// Удалённые уборкой сеансы (по порядку).
    removed: Mutex<Vec<String>>,
}

impl MemStore {
    /// Подмена или подделка файла (как это сделал бы кто-то другой).
    pub(crate) fn put(&self, rel: &str, bytes: Vec<u8>, admin_owned: bool) {
        lock(&self.files).insert(rel.to_string(), (bytes, admin_owned));
    }

    pub(crate) fn bytes(&self, rel: &str) -> Option<Vec<u8>> {
        lock(&self.files).get(rel).map(|(b, _)| b.clone())
    }

    pub(crate) fn remove(&self, rel: &str) {
        lock(&self.files).remove(rel);
    }

    pub(crate) fn names(&self) -> Vec<String> {
        let mut n: Vec<String> = lock(&self.files).keys().cloned().collect();
        n.sort();
        n
    }

    fn snapshot(&self, rel: &str) -> Snapshot {
        serde_json::from_slice(&self.bytes(rel).expect("снимок есть")).expect("снимок разбирается")
    }

    fn logs(&self) -> Vec<(String, String)> {
        lock(&self.logs).clone()
    }

    fn removed(&self) -> Vec<String> {
        lock(&self.removed).clone()
    }
}

impl SnapshotStore for MemStore {
    fn create(&self, rel: &str, bytes: &[u8]) -> Result<(), String> {
        if !store_rel_ok(rel) {
            return Err(format!("имя файла страховки не по образцу: {rel}"));
        }
        if self.fail_create.load(Ordering::SeqCst) {
            return Err("нет места на диске (тест)".to_string());
        }
        let mut files = lock(&self.files);
        if files.contains_key(rel) {
            return Err("файл уже есть".to_string());
        }
        files.insert(
            rel.to_string(),
            (bytes.to_vec(), !self.unprivileged.load(Ordering::SeqCst)),
        );
        Ok(())
    }

    fn read(&self, rel: &str, max: usize) -> Result<Option<(Vec<u8>, bool)>, String> {
        if !store_rel_ok(rel) {
            return Err(format!("имя файла страховки не по образцу: {rel}"));
        }
        match lock(&self.files).get(rel) {
            None => Ok(None),
            Some((b, _)) if b.len() > max => Err("файл больше предела".to_string()),
            Some((b, admin)) => Ok(Some((b.clone(), *admin))),
        }
    }

    fn append_log(&self, session: &str, line: &str) -> Result<(), String> {
        lock(&self.logs).push((session.to_string(), line.to_string()));
        Ok(())
    }

    fn sessions(&self) -> Result<Vec<String>, String> {
        let mut set = BTreeSet::new();
        for rel in lock(&self.files).keys() {
            if let Some((s, _)) = rel.split_once('/').filter(|(s, _)| session_name_ok(s)) {
                set.insert(s.to_string());
            }
        }
        for (s, _) in lock(&self.logs).iter() {
            if session_name_ok(s) {
                set.insert(s.clone());
            }
        }
        Ok(set.into_iter().collect())
    }

    fn remove_session(&self, session: &str) -> Result<(), String> {
        if !session_name_ok(session) {
            return Err(format!("имя сеанса не по образцу: {session}"));
        }
        lock(&self.files).retain(|rel, _| rel.split_once('/').map(|(s, _)| s) != Some(session));
        lock(&self.logs).retain(|(s, _)| s != session);
        lock(&self.removed).push(session.to_string());
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Канал в памяти

pub(crate) struct MemConn {
    tx: mpsc::Sender<Vec<u8>>,
    rx: mpsc::Receiver<Vec<u8>>,
    buf: VecDeque<u8>,
}

pub(crate) fn mem_pair() -> (MemConn, MemConn) {
    let (a_tx, b_rx) = mpsc::channel();
    let (b_tx, a_rx) = mpsc::channel();
    (
        MemConn {
            tx: a_tx,
            rx: a_rx,
            buf: VecDeque::new(),
        },
        MemConn {
            tx: b_tx,
            rx: b_rx,
            buf: VecDeque::new(),
        },
    )
}

impl Conn for MemConn {
    fn read_exact_until(&mut self, buf: &mut [u8], deadline: Instant) -> Result<(), IoFail> {
        let mut filled = 0;
        while filled < buf.len() {
            if let Some(b) = self.buf.pop_front() {
                buf[filled] = b;
                filled += 1;
                continue;
            }
            match self
                .rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(chunk) => self.buf.extend(chunk),
                Err(mpsc::RecvTimeoutError::Timeout) => return Err(IoFail::Timeout),
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(IoFail::Closed),
            }
        }
        Ok(())
    }

    fn write_all_until(&mut self, buf: &[u8], _deadline: Instant) -> Result<(), IoFail> {
        self.tx.send(buf.to_vec()).map_err(|_| IoFail::Closed)
    }
}

fn send_json(conn: &mut MemConn, v: &Value) {
    write_frame(
        conn,
        &serde_json::to_vec(v).unwrap(),
        Instant::now() + secs(5),
    )
    .unwrap();
}

fn recv_json(conn: &mut MemConn) -> Value {
    serde_json::from_slice(&read_frame(conn, Instant::now() + secs(5), secs(5)).unwrap()).unwrap()
}

fn roundtrip(conn: &mut MemConn, v: &Value) -> Value {
    send_json(conn, v);
    recv_json(conn)
}

fn hello_body(id: u64, secret: &[u8], nonce: &[u8]) -> Value {
    json!({"v": 1, "id": id, "op": "hello", "args": {
        "secret": crate::crypto::b64url_encode(secret),
        "client_nonce": crate::crypto::b64url_encode(nonce),
    }})
}

fn req(id: u64, op: &str, args: Value) -> Value {
    json!({"v": 1, "id": id, "op": op, "args": args})
}

fn hello_result(session: &str, proof: Vec<u8>) -> Value {
    json!({
        "protocol": 1,
        "helper_pid": HELPER_PID,
        "session": session,
        "idle_ms": 60_000,
        "max_ms": MAX_SESSION_SECS * 1000,
        "proof": crate::crypto::hex(&proof),
    })
}

fn node_peer() -> PeerInfo {
    PeerInfo {
        pid: NODE_PID,
        started: NODE_STARTED,
        sid: SID.to_string(),
    }
}

fn server_cfg(
    secret: Vec<u8>,
    idle: Duration,
    frame: Duration,
    max_session: Duration,
) -> ServerConfig {
    ServerConfig {
        secret,
        expect_pid: NODE_PID,
        expect_started: NODE_STARTED,
        expect_sid: SID.to_string(),
        idle,
        max_session,
        handshake_timeout: frame.max(ms(500)),
        frame_timeout: frame,
        helper_pid: HELPER_PID,
    }
}

/// Помощник (`serve`) в потоке на канале в памяти.
struct Srv {
    conn: MemConn,
    thread: std::thread::JoinHandle<ServeEnd>,
    backend: Arc<MockBackend>,
    store: Arc<MemStore>,
    secret: Vec<u8>,
}

fn server_with(peer: PeerInfo, idle_ms: u64, frame_ms: u64, max_ms: u64) -> Srv {
    let secret = crate::crypto::random_bytes(32);
    let backend = Arc::new(MockBackend::default());
    let store = Arc::new(MemStore::default());
    let (node_end, helper_end) = mem_pair();
    let cfg = server_cfg(secret.clone(), ms(idle_ms), ms(frame_ms), ms(max_ms));
    let (b, s) = (Arc::clone(&backend), Arc::clone(&store));
    let thread = std::thread::spawn(move || {
        let mut conn = helper_end;
        let mut ctx = HelperCtx::new(
            &*b,
            &*s,
            new_session_name(crate::syshelp::now_secs()),
            SID.to_string(),
        );
        serve(&mut conn, &peer, &cfg, &mut ctx)
    });
    Srv {
        conn: node_end,
        thread,
        backend,
        store,
        secret,
    }
}

fn server(peer: PeerInfo, idle_ms: u64, frame_ms: u64) -> Srv {
    server_with(peer, idle_ms, frame_ms, MAX_SESSION_SECS * 1000)
}

/// Сервер после приветствия.
fn server_after_hello(idle_ms: u64, frame_ms: u64) -> Srv {
    let mut s = server(node_peer(), idle_ms, frame_ms);
    let hello = roundtrip(&mut s.conn, &hello_body(1, &s.secret.clone(), &[1u8; 32]));
    assert_eq!(hello["ok"], true, "{hello}");
    s
}

// ---------------------------------------------------------------------------
// Запуск помощника в тестах: поток вместо UAC

struct ThreadWatch(Arc<Mutex<Option<u32>>>);

impl ProcessWatch for ThreadWatch {
    fn exit_code(&self) -> Option<u32> {
        *lock(&self.0)
    }
}

/// «Запуск» помощника: поток этого процесса с `serve`, тот же [`MockBackend`] и [`MemStore`], что у теста.
pub(crate) struct ThreadLauncher {
    backend: Arc<MockBackend>,
    store: Arc<MemStore>,
    idle: Duration,
    max_session: Duration,
    launches: AtomicUsize,
    servers: Mutex<Vec<std::thread::JoinHandle<ServeEnd>>>,
}

impl ThreadLauncher {
    fn new(backend: Arc<MockBackend>, store: Arc<MemStore>, idle: Duration) -> Self {
        Self {
            backend,
            store,
            idle,
            max_session: secs(MAX_SESSION_SECS),
            launches: AtomicUsize::new(0),
            servers: Mutex::new(Vec::new()),
        }
    }

    /// Итог последнего сеанса помощника; `None` — не завершился за `timeout` (или упал).
    fn wait_last(&self, timeout: Duration) -> Option<ServeEnd> {
        let deadline = Instant::now() + timeout;
        let handle = lock(&self.servers).pop()?;
        while !handle.is_finished() {
            if Instant::now() >= deadline {
                lock(&self.servers).push(handle);
                return None;
            }
            std::thread::sleep(ms(10));
        }
        handle.join().ok()
    }
}

impl Launcher for ThreadLauncher {
    fn launch(&self, _node: &Arc<Node>) -> Result<HelperClient, LaunchError> {
        self.launches.fetch_add(1, Ordering::SeqCst);
        let secret = crate::crypto::random_bytes(32);
        let (node_end, helper_end) = mem_pair();
        let exit: Arc<Mutex<Option<u32>>> = Arc::new(Mutex::new(None));
        let (backend, store, exit_in) = (
            Arc::clone(&self.backend),
            Arc::clone(&self.store),
            Arc::clone(&exit),
        );
        let mut cfg = server_cfg(secret.clone(), self.idle, secs(5), self.max_session);
        cfg.handshake_timeout = secs(5);
        let thread = std::thread::spawn(move || {
            let mut conn = helper_end;
            let mut ctx = HelperCtx::new(
                &*backend,
                &*store,
                new_session_name(crate::syshelp::now_secs()),
                SID.to_string(),
            );
            let end = serve(&mut conn, &node_peer(), &cfg, &mut ctx);
            drop(conn);
            *lock(&exit_in) = Some(end.exit_code() as u32);
            end
        });
        lock(&self.servers).push(thread);
        let watch: Box<dyn ProcessWatch> = Box::new(ThreadWatch(exit));
        HelperClient::handshake(Box::new(node_end), &secret, Some(watch))
            .map_err(LaunchError::Failed)
    }
}

struct CancelLauncher;

impl Launcher for CancelLauncher {
    fn launch(&self, _node: &Arc<Node>) -> Result<HelperClient, LaunchError> {
        Err(LaunchError::Cancelled)
    }
}

struct FailLauncher;

impl Launcher for FailLauncher {
    fn launch(&self, _node: &Arc<Node>) -> Result<HelperClient, LaunchError> {
        Err(LaunchError::Failed(exit_reason(EXIT_BAD_HANDOFF as u32)))
    }
}

/// В окне UAC не ответили за 2 минуты.
struct TimeoutLauncher;

impl Launcher for TimeoutLauncher {
    fn launch(&self, _node: &Arc<Node>) -> Result<HelperClient, LaunchError> {
        Err(LaunchError::TimedOut)
    }
}

/// Запуск недоступен с этой причиной (проверка узла до окна UAC).
struct UnavailableLauncher(&'static str);

impl Launcher for UnavailableLauncher {
    fn launch(&self, _node: &Arc<Node>) -> Result<HelperClient, LaunchError> {
        Err(LaunchError::Unavailable(self.0))
    }
}

/// Помощник завершился до приветствия с этим кодом (после ответа в окне UAC), как его видит `win::launch`.
struct ExitLauncher(i32);

impl Launcher for ExitLauncher {
    fn launch(&self, _node: &Arc<Node>) -> Result<HelperClient, LaunchError> {
        Err(exit_error(self.0 as u32))
    }
}

struct PanicLauncher;

impl Launcher for PanicLauncher {
    fn launch(&self, _node: &Arc<Node>) -> Result<HelperClient, LaunchError> {
        panic!("запуск прерван (тест)");
    }
}

/// Запуск «висит» в окне UAC, пока тест его не отпустит.
struct GateLauncher {
    entered: Mutex<mpsc::Sender<()>>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl Launcher for GateLauncher {
    fn launch(&self, _node: &Arc<Node>) -> Result<HelperClient, LaunchError> {
        let _ = lock(&self.entered).send(());
        let _ = lock(&self.release).recv_timeout(secs(10));
        Err(LaunchError::Cancelled)
    }
}

/// Система для узла без прав: читает тот же [`MockBackend`]; HKLM, службы и `powercfg` без прав не меняет.
pub(crate) struct BackendOps {
    backend: Arc<MockBackend>,
    elevated: AtomicBool,
    not_windows: AtomicBool,
    commands: Mutex<Vec<String>>,
    /// Одно чтение этого значения реестра узлом вернёт другое (значение изменили между чтением узла и помощника).
    node_view_once: Mutex<Option<(String, String, Option<RegValue>)>>,
    /// Что видит узел про гибернацию, если задано (помощник видит настоящее состояние подмены).
    hibernate_view: Mutex<Option<bool>>,
}

impl BackendOps {
    fn new(backend: Arc<MockBackend>) -> Self {
        Self {
            backend,
            elevated: AtomicBool::new(false),
            not_windows: AtomicBool::new(false),
            commands: Mutex::new(Vec::new()),
            node_view_once: Mutex::new(None),
            hibernate_view: Mutex::new(None),
        }
    }
}

fn hive_of(hive: &str) -> Result<Hive, String> {
    match hive.to_ascii_uppercase().as_str() {
        "HKLM" | "HKEY_LOCAL_MACHINE" => Ok(Hive::Hklm),
        "HKCU" | "HKEY_CURRENT_USER" => Ok(Hive::Hkcu),
        _ => Err(format!("куст {hive}")),
    }
}

impl SystemOps for BackendOps {
    fn is_windows(&self) -> bool {
        !self.not_windows.load(Ordering::SeqCst)
    }
    fn is_elevated(&self) -> bool {
        self.elevated.load(Ordering::SeqCst)
    }
    fn read_registry(
        &self,
        hive: &str,
        path: &str,
        name: &str,
    ) -> Result<Option<RegValue>, String> {
        let h = hive_of(hive)?;
        {
            let mut once = lock(&self.node_view_once);
            if once
                .as_ref()
                .is_some_and(|(p, n, _)| *p == lower(path) && *n == lower(name))
            {
                return Ok(once.take().and_then(|(_, _, v)| v));
            }
        }
        self.backend.read_value(h, path, name)
    }
    fn write_registry(
        &self,
        hive: &str,
        path: &str,
        name: &str,
        value: Option<&RegValue>,
    ) -> Result<(), String> {
        let h = hive_of(hive)?;
        if h == Hive::Hklm && !self.is_elevated() {
            return Err("отказано в доступе (узел без прав)".to_string());
        }
        match value {
            Some(v) => self.backend.write_value(h, path, name, v),
            None => self.backend.delete_value(h, path, name),
        }
    }
    fn run_command(&self, argv: &[&str]) -> Result<(), String> {
        lock(&self.commands).push(argv.join(" "));
        Err("узел без прав не меняет службы и гибернацию (тест)".to_string())
    }
    fn service_info(&self, name: &str) -> Result<ServiceInfo, String> {
        let s = self.backend.service_query(name)?;
        Ok(ServiceInfo {
            start: s.start,
            running: s.running,
        })
    }
    fn hibernate_enabled(&self) -> Result<bool, String> {
        match *lock(&self.hibernate_view) {
            Some(view) => Ok(view),
            None => self.backend.hibernate_enabled(),
        }
    }
    fn battery(&self) -> PowerReading {
        PowerReading {
            source: "ac".to_string(),
            percent: Some(100.0),
            health_percent: Some(100.0),
            ..Default::default()
        }
    }
    fn problem_devices(&self) -> Result<Vec<(String, String, String)>, String> {
        Ok(Vec::new())
    }
}

// ---------------------------------------------------------------------------
// Узел

fn open_node(dir: &Path) -> Arc<Node> {
    Node::open(crate::NodeConfig {
        data_dir: dir.to_path_buf(),
        node_name: "helper".into(),
        local_port: 0,
        peer_port: 4061,
        advertise_url: Some("http://192.168.1.5:4061".into()),
    })
    .unwrap()
}

fn set_child(node: &Arc<Node>) {
    let canonical = crate::roles::build_policy("child", &json!({"role": "child"}));
    let signature = crate::roles::sign_policy(&node.identity().private_key_b64, &canonical);
    let conn = node.db.lock().unwrap();
    conn.execute(
        "INSERT INTO role_policy(id, policy, signature, updated_at) VALUES(1, ?1, ?2, 'now')
         ON CONFLICT(id) DO UPDATE SET policy = excluded.policy, signature = excluded.signature",
        rusqlite::params![canonical, signature],
    )
    .unwrap();
}

/// Поля по порядку удаления: узел (и его помощник) закрывается раньше временной папки.
struct Env {
    node: Arc<Node>,
    backend: Arc<MockBackend>,
    store: Arc<MemStore>,
    launcher: Arc<ThreadLauncher>,
    ops: BackendOps,
    _dir: tempfile::TempDir,
}

fn env_idle(idle: Duration) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let node = open_node(dir.path());
    let backend = Arc::new(MockBackend::default());
    let store = Arc::new(MemStore::default());
    let launcher = Arc::new(ThreadLauncher::new(
        Arc::clone(&backend),
        Arc::clone(&store),
        idle,
    ));
    node.syshelp_helper.set_test_launcher(launcher.clone());
    let ops = BackendOps::new(Arc::clone(&backend));
    Env {
        node,
        backend,
        store,
        launcher,
        ops,
        _dir: dir,
    }
}

fn env() -> Env {
    env_idle(secs(60))
}

fn env_started() -> Env {
    let e = env();
    let v = start(&e.node, &e.ops).unwrap();
    assert_eq!(v["status"], "running", "{v}");
    e
}

fn tweak(id: &'static str, kind: TweakKind) -> &'static Tweak {
    register_test_tweak(Tweak {
        id,
        title: "Тест помощника",
        title_en: "Helper test",
        what: "",
        what_en: "",
        benefit: "",
        benefit_en: "",
        risk: Risk::Low,
        risk_note: "тест",
        risk_note_en: "test",
        caveat: "",
        caveat_en: "",
        reversible: true,
        duration_secs: 1,
        kind,
    })
}

fn hklm(
    id: &'static str,
    path: &'static str,
    name: &'static str,
    on: &'static str,
) -> &'static Tweak {
    tweak(
        id,
        TweakKind::Registry {
            hive: "HKLM",
            path,
            name,
            kind: RegKind::Dword,
            on,
        },
    )
}

fn journal_row(node: &Arc<Node>, tweak_id: &str) -> Value {
    let j = journal(node, 50).unwrap();
    j["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["tweak_id"] == tweak_id && i["action"] == "apply")
        .cloned()
        .expect("запись применения")
}

/// Правка записи журнала «снаружи» (как это сделал бы кто-то с доступом к базе узла).
fn sql(node: &Arc<Node>, query: &str, value: Option<String>, journal_id: i64) {
    node.db
        .lock()
        .unwrap()
        .execute(query, rusqlite::params![value, journal_id])
        .unwrap();
}

fn obj(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        other => panic!("не объект: {other}"),
    }
}

fn new_ctx<'a>(b: &'a MockBackend, s: &'a MemStore) -> HelperCtx<'a> {
    HelperCtx::new(b, s, SESSION.to_string(), SID.to_string())
}

fn err_code(r: Result<Value, OpError>) -> &'static str {
    match r {
        Ok(v) => panic!("ожидался отказ, ответ {v}"),
        Err(e) => e.code,
    }
}

fn snap_of(r: &Value) -> (String, String) {
    (
        r["snapshot"]["file"]
            .as_str()
            .expect("файл снимка")
            .to_string(),
        r["snapshot"]["sha256"]
            .as_str()
            .expect("sha256")
            .to_string(),
    )
}

fn utf16_text(bytes: &[u8]) -> String {
    assert_eq!(&bytes[..2], &[0xFF, 0xFE], "BOM UTF-16LE");
    String::from_utf16(
        &bytes[2..]
            .chunks(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect::<Vec<_>>(),
    )
    .unwrap()
}

/// Снимок сеанса [`SESSION`] с целью `(куст, раздел, значение)`.
fn snap_value(
    seq: u32,
    op: &str,
    target: (&str, &str, &str),
    before: Option<&str>,
    after: Option<&str>,
) -> Value {
    let (hive, path, name) = target;
    json!({
        "format": SNAPSHOT_FORMAT, "version": 1, "session": SESSION, "seq": seq, "created_at": 1, "user_sid": SID, "op": op,
        "target": {"kind": "registry", "hive": hive, "path": path, "name": name}, "before": before, "after": after,
    })
}

/// Записывает (подделывает) снимок; возвращает SHA-256.
fn put_raw(s: &MemStore, file: &str, v: &Value, admin: bool) -> String {
    let bytes = serde_json::to_vec_pretty(v).unwrap();
    let sha = crate::crypto::sha256_hex(&bytes);
    s.put(file, bytes, admin);
    sha
}

type MakeHello = Box<dyn Fn(&[u8]) -> Value>;
type Reply = Box<dyn FnOnce(u64, Vec<u8>) -> Vec<u8> + Send>;
type EditSnap = Box<dyn Fn(&mut Value)>;
type EditHandoff = Box<dyn Fn(&mut Handoff)>;

// ---------------------------------------------------------------------------
// Кадры и конверт

#[test]
fn frames_roundtrip_and_size_limits() {
    let (mut a, mut b) = mem_pair();
    write_frame(&mut a, b"{\"x\":1}", Instant::now() + secs(1)).unwrap();
    assert_eq!(
        read_frame(&mut b, Instant::now() + secs(1), secs(1)).unwrap(),
        b"{\"x\":1}"
    );
    assert!(
        write_frame(&mut a, b"", Instant::now() + secs(1)).is_err(),
        "пустой кадр не уходит"
    );
    assert!(
        write_frame(&mut a, &vec![b'a'; MAX_FRAME + 1], Instant::now() + secs(1)).is_err(),
        "больше предела не уходит"
    );
    a.write_all_until(&((MAX_FRAME as u32) + 1).to_le_bytes(), Instant::now())
        .unwrap();
    assert_eq!(
        read_frame(&mut b, Instant::now() + secs(1), secs(1)),
        Err(FrameError::TooLarge(MAX_FRAME + 1))
    );
    a.write_all_until(&0u32.to_le_bytes(), Instant::now())
        .unwrap();
    assert_eq!(
        read_frame(&mut b, Instant::now() + secs(1), secs(1)),
        Err(FrameError::Empty)
    );
    // Начатый кадр не дошёл целиком — Stalled; ничего не пришло — Idle; канал закрыт — Closed.
    a.write_all_until(&[10, 0, 0, 0, b'x'], Instant::now())
        .unwrap();
    assert_eq!(
        read_frame(&mut b, Instant::now() + secs(1), ms(100)),
        Err(FrameError::Stalled)
    );
    assert_eq!(
        read_frame(&mut b, Instant::now() + ms(50), ms(100)),
        Err(FrameError::Idle)
    );
    drop(a);
    assert_eq!(
        read_frame(&mut b, Instant::now() + secs(1), secs(1)),
        Err(FrameError::Closed)
    );
}

#[test]
fn request_envelope_is_exact() {
    let ok = parse_request(br#"{"v":1,"id":7,"op":"registry_set_dword","args":{"a":1}}"#)
        .ok()
        .unwrap();
    assert_eq!(
        (ok.id, ok.op.as_str(), ok.args.len()),
        (7, "registry_set_dword", 1)
    );
    let code = |b: &[u8]| parse_request(b).err().unwrap().code;
    assert_eq!(code(b"not json"), CODE_BAD_FRAME);
    assert_eq!(code(b"[1,2]"), CODE_BAD_FRAME);
    assert_eq!(code(br#"{"v":1,"id":7,"op":"ping"}"#), CODE_BAD_FRAME);
    assert_eq!(
        code(br#"{"v":1,"id":7,"op":"ping","args":{},"extra":1}"#),
        CODE_BAD_FRAME
    );
    assert_eq!(
        code(br#"{"v":1,"id":-1,"op":"ping","args":{}}"#),
        CODE_BAD_FRAME
    );
    assert_eq!(
        code(br#"{"v":1,"id":"7","op":"ping","args":{}}"#),
        CODE_BAD_FRAME
    );
    assert_eq!(
        code(br#"{"v":1,"id":7,"op":"Ping","args":{}}"#),
        CODE_BAD_FRAME
    );
    assert_eq!(code(br#"{"v":1,"id":7,"op":"","args":{}}"#), CODE_BAD_FRAME);
    assert_eq!(
        code(br#"{"v":1,"id":7,"op":"ping","args":[]}"#),
        CODE_BAD_FRAME
    );
    let rej = parse_request(br#"{"v":2,"id":9,"op":"ping","args":{}}"#)
        .err()
        .unwrap();
    assert_eq!((rej.code, rej.id), (CODE_BAD_VERSION, Some(9)));
    assert_eq!(
        code(br#"{"v":"1","id":9,"op":"ping","args":{}}"#),
        CODE_BAD_VERSION
    );
}

#[test]
fn response_envelope_is_exact() {
    assert_eq!(
        parse_response(&response_ok(3, json!({"a": 1})), 3)
            .unwrap()
            .unwrap(),
        json!({"a": 1})
    );
    assert_eq!(
        parse_response(&response_err(Some(3), "x", "y"), 3)
            .unwrap()
            .unwrap_err(),
        ("x".to_string(), "y".to_string())
    );
    assert!(
        parse_response(&response_ok(3, json!({})), 4).is_err(),
        "чужой id"
    );
    assert!(parse_response(br#"{"v":2,"id":3,"ok":true,"result":{}}"#, 3).is_err());
    assert!(parse_response(br#"{"v":1,"id":3,"ok":true,"result":{},"x":1}"#, 3).is_err());
    assert!(parse_response(br#"{"v":1,"id":3,"ok":"yes","result":{}}"#, 3).is_err());
    assert!(parse_response(b"garbage", 3).is_err());
}

// ---------------------------------------------------------------------------
// Приветствие, проверка подключившегося, сроки сеанса

#[test]
fn hello_happy_path_ping_second_hello_unknown_op_and_shutdown() {
    let mut s = server(node_peer(), 5000, 1000);
    let nonce = [9u8; 32];
    let hello = roundtrip(&mut s.conn, &hello_body(1, &s.secret.clone(), &nonce));
    assert_eq!(hello["ok"], true, "{hello}");
    let session = hello["result"]["session"].as_str().unwrap().to_string();
    assert!(session_name_ok(&session));
    assert_eq!(hello["result"]["helper_pid"], HELPER_PID);
    assert_eq!(hello["result"]["protocol"], PROTOCOL_VERSION);
    assert_eq!(
        hello["result"]["proof"],
        crate::crypto::hex(&hello_proof(&s.secret, &nonce, &session))
    );
    let max_ms = hello["result"]["max_ms"].as_u64().unwrap();
    assert!(max_ms > 0 && max_ms <= MAX_SESSION_SECS * 1000, "{hello}");
    assert_eq!(hello["result"].as_object().unwrap().len(), 6, "{hello}");
    assert_eq!(
        roundtrip(&mut s.conn, &req(2, "ping", json!({})))["result"]["pong"],
        true
    );
    // Повторное приветствие и неизвестная операция — отказ, сеанс продолжается.
    assert_eq!(
        roundtrip(&mut s.conn, &hello_body(3, &s.secret.clone(), &nonce))["code"],
        CODE_NOT_ALLOWED
    );
    assert_eq!(
        roundtrip(&mut s.conn, &req(4, "format_disk", json!({})))["code"],
        CODE_UNSUPPORTED
    );
    assert_eq!(
        roundtrip(&mut s.conn, &req(5, "ping", json!({"x": 1})))["code"],
        CODE_INVALID
    );
    assert_eq!(
        roundtrip(&mut s.conn, &req(6, "ping", json!({})))["ok"],
        true
    );
    assert_eq!(
        roundtrip(&mut s.conn, &req(7, "shutdown", json!({})))["result"]["bye"],
        true
    );
    assert_eq!(s.thread.join().unwrap(), ServeEnd::Shutdown);
    assert!(s.backend.changes().is_empty());
}

#[test]
fn wrong_pid_start_time_or_sid_is_dropped_before_reading_anything() {
    for peer in [
        PeerInfo {
            pid: NODE_PID + 1,
            started: NODE_STARTED,
            sid: SID.to_string(),
        },
        // Тот же PID, но другой процесс (PID освободился после завершения узла и достался другому).
        PeerInfo {
            pid: NODE_PID,
            started: NODE_STARTED + 1,
            sid: SID.to_string(),
        },
        PeerInfo {
            pid: NODE_PID,
            started: 0,
            sid: SID.to_string(),
        },
        PeerInfo {
            pid: NODE_PID,
            started: NODE_STARTED,
            sid: "S-1-5-21-1000-2000-3000-500".to_string(),
        },
        PeerInfo {
            pid: NODE_PID,
            started: NODE_STARTED,
            sid: String::new(),
        },
    ] {
        let mut s = server(peer.clone(), 5000, 1000);
        let secret = s.secret.clone();
        // Приветствие с верным секретом всё равно остаётся без ответа: помощник закрывает канал.
        let _ = write_frame(
            &mut s.conn,
            &serde_json::to_vec(&hello_body(1, &secret, &[1u8; 32])).unwrap(),
            Instant::now() + secs(1),
        );
        assert_eq!(s.thread.join().unwrap(), ServeEnd::WrongPeer, "{peer:?}");
        assert_eq!(
            read_frame(&mut s.conn, Instant::now() + secs(1), secs(1)),
            Err(FrameError::Closed)
        );
        assert!(s.backend.changes().is_empty() && s.store.names().is_empty());
    }
    assert_eq!(ServeEnd::WrongPeer.exit_code(), EXIT_WRONG_PEER);
    // SID сравнивается без учёта регистра букв.
    let mut s = server(
        PeerInfo {
            pid: NODE_PID,
            started: NODE_STARTED,
            sid: SID.to_ascii_lowercase(),
        },
        5000,
        1000,
    );
    assert_eq!(
        roundtrip(&mut s.conn, &hello_body(1, &s.secret.clone(), &[1u8; 32]))["ok"],
        true
    );
}

#[test]
fn bad_hello_ends_the_session() {
    let other = crate::crypto::random_bytes(32);
    let cases: Vec<(MakeHello, Option<&str>)> = vec![
        // Подменённый секрет.
        (
            Box::new(move |_: &[u8]| hello_body(1, &other, &[1u8; 32])),
            Some(CODE_BAD_SECRET),
        ),
        (
            Box::new(
                |_: &[u8]| json!({"v": 1, "id": 1, "op": "hello", "args": {"secret": "!!!", "client_nonce": "AAAAAAAAAAAAAAAAAAAAAA"}}),
            ),
            Some(CODE_BAD_SECRET),
        ),
        // Одноразовое число короче 16 байт.
        (
            Box::new(|s: &[u8]| hello_body(1, s, &[1u8; 8])),
            Some(CODE_INVALID),
        ),
        // Лишнее поле.
        (
            Box::new(
                |s: &[u8]| json!({"v": 1, "id": 1, "op": "hello", "args": {"secret": crate::crypto::b64url_encode(s), "client_nonce": "AAAAAAAAAAAAAAAAAAAAAA", "admin": true}}),
            ),
            Some(CODE_INVALID),
        ),
        // Сначала не приветствие: операция не выполняется.
        (
            Box::new(|_: &[u8]| {
                req(
                    1,
                    "registry_set_dword",
                    json!({"hive": "HKLM", "path": TEL, "name": "AllowTelemetry", "data": 0}),
                )
            }),
            Some(CODE_NOT_ALLOWED),
        ),
        (
            Box::new(|_: &[u8]| req(1, "ping", json!({}))),
            Some(CODE_NOT_ALLOWED),
        ),
    ];
    for (make, code) in cases {
        let mut s = server(node_peer(), 5000, 1000);
        let body = make(&s.secret);
        let resp = roundtrip(&mut s.conn, &body);
        assert_eq!(resp["ok"], false, "{body}");
        assert_eq!(resp["code"].as_str(), code, "{body}");
        assert_eq!(s.thread.join().unwrap(), ServeEnd::BadHello, "{body}");
        assert!(s.backend.changes().is_empty() && s.store.names().is_empty());
    }
    // Приветствие не пришло вовремя.
    let s = server(node_peer(), 5000, 300);
    let t0 = Instant::now();
    assert_eq!(s.thread.join().unwrap(), ServeEnd::BadHello);
    assert!(t0.elapsed() < secs(5));
    drop(s.conn);
}

#[test]
fn oversize_garbage_incomplete_and_wrong_version_messages_end_the_session() {
    // До приветствия: слишком большой кадр и мусор — нарушение протокола.
    let mut s = server(node_peer(), 5000, 1000);
    s.conn
        .write_all_until(&((MAX_FRAME as u32) + 1).to_le_bytes(), Instant::now())
        .unwrap();
    assert_eq!(recv_json(&mut s.conn)["code"], CODE_BAD_FRAME);
    assert_eq!(s.thread.join().unwrap(), ServeEnd::Protocol);
    let mut s = server(node_peer(), 5000, 1000);
    write_frame(&mut s.conn, b"\x00\x01garbage", Instant::now() + secs(1)).unwrap();
    assert_eq!(recv_json(&mut s.conn)["code"], CODE_BAD_FRAME);
    assert_eq!(s.thread.join().unwrap(), ServeEnd::Protocol);

    // После приветствия.
    let mut s = server_after_hello(5000, 1000);
    s.conn
        .write_all_until(&(10_000_000u32).to_le_bytes(), Instant::now())
        .unwrap();
    assert_eq!(recv_json(&mut s.conn)["code"], CODE_BAD_FRAME);
    assert_eq!(s.thread.join().unwrap(), ServeEnd::Protocol);

    let mut s = server_after_hello(5000, 1000);
    s.conn
        .write_all_until(&0u32.to_le_bytes(), Instant::now())
        .unwrap();
    assert_eq!(recv_json(&mut s.conn)["code"], CODE_BAD_FRAME);
    assert_eq!(s.thread.join().unwrap(), ServeEnd::Protocol);

    let mut s = server_after_hello(5000, 1000);
    write_frame(&mut s.conn, b"{not json", Instant::now() + secs(1)).unwrap();
    assert_eq!(recv_json(&mut s.conn)["code"], CODE_BAD_FRAME);
    assert_eq!(s.thread.join().unwrap(), ServeEnd::Protocol);

    let mut s = server_after_hello(5000, 1000);
    let resp = roundtrip(
        &mut s.conn,
        &json!({"v": 2, "id": 5, "op": "ping", "args": {}}),
    );
    assert_eq!(
        (resp["code"].as_str(), resp["id"].as_u64()),
        (Some(CODE_BAD_VERSION), Some(5))
    );
    assert_eq!(s.thread.join().unwrap(), ServeEnd::Protocol);

    let mut s = server_after_hello(5000, 1000);
    assert_eq!(
        roundtrip(
            &mut s.conn,
            &json!({"v": 1, "id": 5, "op": "ping", "args": {}, "sudo": true})
        )["code"],
        CODE_BAD_FRAME
    );
    assert_eq!(s.thread.join().unwrap(), ServeEnd::Protocol);

    // Неполное сообщение: начато и не дописано за frame_timeout.
    let mut s = server_after_hello(5000, 200);
    s.conn
        .write_all_until(&[100, 0, 0, 0, b'{', b'"'], Instant::now())
        .unwrap();
    let t0 = Instant::now();
    assert_eq!(s.thread.join().unwrap(), ServeEnd::Protocol);
    assert!(t0.elapsed() < secs(5));
    // Обрыв посреди кадра — конец сеанса.
    let mut s = server_after_hello(5000, 5000);
    s.conn
        .write_all_until(&[100, 0, 0, 0, b'{'], Instant::now())
        .unwrap();
    let Srv { conn, thread, .. } = s;
    drop(conn);
    assert_eq!(thread.join().unwrap(), ServeEnd::Closed);
}

#[test]
fn idle_timeout_ends_the_helper_by_itself() {
    let s = server_after_hello(200, 1000);
    let t0 = Instant::now();
    assert_eq!(s.thread.join().unwrap(), ServeEnd::Idle);
    assert!(t0.elapsed() < secs(5));
    assert_eq!(ServeEnd::Idle.exit_code(), EXIT_OK);
    assert_eq!(ServeEnd::Expired.exit_code(), EXIT_OK);
}

#[test]
fn absolute_session_limit_is_not_extended_by_pings() {
    // Простой 5 с, абсолютный срок 0,6 с: ping каждые 150 мс продлевает только простой.
    let mut s = server_with(node_peer(), 5000, 1000, 600);
    let hello = roundtrip(&mut s.conn, &hello_body(1, &s.secret.clone(), &[1u8; 32]));
    let max_ms = hello["result"]["max_ms"].as_u64().unwrap();
    assert!(max_ms > 0 && max_ms <= 600, "{hello}");
    let t0 = Instant::now();
    let mut answered = 0;
    for id in 2..100u64 {
        if t0.elapsed() > secs(5) {
            break;
        }
        let body = serde_json::to_vec(&req(id, "ping", json!({}))).unwrap();
        if write_frame(&mut s.conn, &body, Instant::now() + secs(1)).is_err() {
            break;
        }
        match read_frame(&mut s.conn, Instant::now() + secs(2), secs(1)) {
            Ok(_) => answered += 1,
            Err(_) => break,
        }
        std::thread::sleep(ms(150));
    }
    assert_eq!(s.thread.join().unwrap(), ServeEnd::Expired);
    assert!(
        t0.elapsed() < secs(3),
        "сеанс закончился по абсолютному сроку, а не по простою: {:?}",
        t0.elapsed()
    );
    assert!(answered >= 2, "до срока ping отвечались: {answered}");
}

#[test]
fn client_counts_down_the_absolute_limit_and_stops_sending_after_it() {
    let Srv {
        conn,
        thread,
        secret,
        ..
    } = server_with(node_peer(), 60_000, 1000, 1500);
    let client = HelperClient::handshake(Box::new(conn), &secret, None).unwrap();
    assert!(client.expires_in() <= ms(1500), "{:?}", client.expires_in());
    std::thread::sleep(ms(300));
    let left = client.expires_in();
    assert_eq!(client.call("ping", json!({})).unwrap()["pong"], true);
    assert!(
        client.expires_in() <= left,
        "обращение не продлевает абсолютный срок"
    );
    std::thread::sleep(ms(1400));
    assert!(!client.alive());
    assert!(matches!(
        client.call("ping", json!({})),
        Err(CallError::NotSent(_))
    ));
    assert!(
        client.end_reason().contains("60 мин"),
        "{}",
        client.end_reason()
    );
    assert_eq!(thread.join().unwrap(), ServeEnd::Expired);
}

/// Поддельный помощник: принимает приветствие и отвечает телом, которое собирает `reply(id, одноразовое число)`.
fn fake_handshake(
    secret: &[u8],
    reply: impl FnOnce(u64, Vec<u8>) -> Vec<u8> + Send + 'static,
) -> Result<HelperClient, String> {
    let (node_end, helper_end) = mem_pair();
    let fake = std::thread::spawn(move || {
        let mut conn = helper_end;
        let body = read_frame(&mut conn, Instant::now() + secs(5), secs(5)).expect("приветствие");
        let req = parse_request(&body).expect("конверт");
        let nonce = crate::crypto::b64url_decode(
            req.args
                .get("client_nonce")
                .and_then(Value::as_str)
                .expect("nonce"),
        )
        .expect("nonce b64");
        write_frame(&mut conn, &reply(req.id, nonce), Instant::now() + secs(5)).expect("ответ");
        conn
    });
    let client = HelperClient::handshake(Box::new(node_end), secret, None);
    drop(fake.join().expect("поддельный помощник"));
    client
}

/// Ответ на приветствие с правкой `edit` (верное доказательство для `session`).
fn edited_hello(
    secret: Vec<u8>,
    session: &'static str,
    edit: impl Fn(&mut Value) + Send + 'static,
) -> Reply {
    Box::new(move |id: u64, n: Vec<u8>| {
        let mut r = hello_result(session, hello_proof(&secret, &n, session));
        edit(&mut r);
        response_ok(id, r)
    })
}

#[test]
fn client_rejects_replayed_or_forged_proof_and_off_protocol_hello() {
    let secret = crate::crypto::random_bytes(32);
    let session = "h1700000000-0a0b0c0d";
    let s = secret.clone();
    let ok = fake_handshake(&secret, move |id, nonce| {
        response_ok(id, hello_result(session, hello_proof(&s, &nonce, session)))
    })
    .unwrap();
    assert_eq!(
        (ok.pid, ok.session.as_str(), ok.idle),
        (HELPER_PID, session, secs(60))
    );
    assert!(ok.expires_in() <= secs(MAX_SESSION_SECS));

    let s1 = secret.clone();
    let s2 = secret.clone();
    let s6 = secret.clone();
    let cases: Vec<(Reply, &str)> = vec![
        // Повтор доказательства из прошлого приветствия (другое одноразовое число).
        (
            Box::new(move |id: u64, _: Vec<u8>| {
                response_ok(
                    id,
                    hello_result(session, hello_proof(&s1, &[7u8; 32], session)),
                )
            }),
            "не подтвердил",
        ),
        // Доказательство для другого сеанса.
        (
            Box::new(move |id: u64, n: Vec<u8>| {
                response_ok(
                    id,
                    hello_result(session, hello_proof(&s2, &n, "h1-00000000")),
                )
            }),
            "не подтвердил",
        ),
        // Помощник не знает секрета.
        (
            Box::new(move |id: u64, n: Vec<u8>| {
                response_ok(
                    id,
                    hello_result(session, hello_proof(b"other secret", &n, session)),
                )
            }),
            "не подтвердил",
        ),
        (
            edited_hello(secret.clone(), session, |r| r["extra"] = json!(1)),
            "не по протоколу",
        ),
        (
            edited_hello(secret.clone(), session, |r| r["helper_pid"] = json!(0)),
            "не по протоколу",
        ),
        (
            edited_hello(secret.clone(), session, |r| r["idle_ms"] = json!(0)),
            "не по протоколу",
        ),
        // Абсолютный срок сеанса: нет, ноль или больше предела кода.
        (
            edited_hello(secret.clone(), session, |r| r["max_ms"] = json!(0)),
            "не по протоколу",
        ),
        (
            edited_hello(secret.clone(), session, |r| {
                r["max_ms"] = json!(MAX_SESSION_SECS * 1000 + 1)
            }),
            "не по протоколу",
        ),
        (
            edited_hello(secret.clone(), session, |r| {
                r.as_object_mut().unwrap().remove("max_ms");
            }),
            "не по протоколу",
        ),
        (
            Box::new(move |id: u64, n: Vec<u8>| {
                serde_json::to_vec(&json!({"v": 2, "id": id, "ok": true, "result": hello_result(session, hello_proof(&s6, &n, session))})).unwrap()
            }),
            "версия протокола",
        ),
        (
            Box::new(move |_: u64, _: Vec<u8>| response_ok(99, json!({}))),
            "не на этот запрос",
        ),
        (
            Box::new(move |id: u64, _: Vec<u8>| {
                response_err(Some(id), CODE_BAD_SECRET, "секрет не совпал")
            }),
            CODE_BAD_SECRET,
        ),
    ];
    for (reply, expect) in cases {
        let err = fake_handshake(&secret, reply)
            .err()
            .expect("приветствие отклонено");
        assert!(err.contains(expect), "{err}");
    }
}

// ---------------------------------------------------------------------------
// Allow-list помощника (п. A ревью): граница — вшитый список целей, а не набор операций

#[test]
fn allow_list_matches_the_catalog_and_avoids_the_deny_list() {
    let catalog = catalog();
    // Каждый твик каталога, которому нужны права, помощник выполняет; твики HKCU — нет (их пишет сам узел).
    for t in catalog {
        assert_eq!(helper_allows(t), t.needs_admin(), "{}", t.id);
    }
    for rule in HELPER_ALLOW.values {
        let t = catalog
            .iter()
            .find(|t| {
                matches!(&t.kind, TweakKind::Registry { hive, path, name, .. }
                    if hive.eq_ignore_ascii_case("HKLM") && path.eq_ignore_ascii_case(rule.path) && name.eq_ignore_ascii_case(rule.name))
            })
            .unwrap_or_else(|| panic!("{}\\{} не из каталога", rule.path, rule.name));
        let TweakKind::Registry { kind, on, .. } = &t.kind else {
            unreachable!()
        };
        assert_eq!(*kind, RegKind::Dword, "{}", t.id);
        assert!(
            rule.dwords.contains(&on.parse::<u32>().unwrap()),
            "данные твика {} в списке",
            t.id
        );
        // Цель проходит строгий разбор и не попадает в deny-list блока 4 ни с одним допустимым значением.
        check_key_path(Hive::Hklm, rule.path).unwrap();
        check_value_name(rule.name).unwrap();
        for d in rule.dwords {
            assert!(
                !registry_write_protected("HKLM", rule.path, rule.name, Some(&RegValue::dword(*d))),
                "{} = {d}",
                rule.name
            );
        }
        if rule.delete {
            assert!(
                !registry_write_protected("HKLM", rule.path, rule.name, None),
                "{} удаление",
                rule.name
            );
        }
        assert!(
            !registry_export_protected("HKLM", rule.path),
            "{}",
            rule.path
        );
        assert!(!is_service_start_target("HKLM", rule.path, rule.name));
        assert!(HELPER_ALLOW.export_ok(Hive::Hklm, rule.path));
        assert!(
            !HELPER_ALLOW.export_ok(Hive::Hklm, &format!(r"{}\Sub", rule.path)),
            "подраздел — не цель"
        );
    }
    for s in HELPER_ALLOW.services {
        check_service_name(s).unwrap();
        assert!(!service_protected(s), "{s}");
        assert!(
            catalog
                .iter()
                .any(|t| matches!(t.kind, TweakKind::Service { name } if name == *s)),
            "{s} не из каталога"
        );
    }
    assert_eq!(
        HELPER_ALLOW.hibernation,
        catalog
            .iter()
            .any(|t| matches!(t.kind, TweakKind::Hibernation))
    );
    // Твики не из каталога: цель не из списка или данные не из списка — помощник их не выполняет.
    assert!(!helper_allows(hklm(
        "hlp_allow_unknown",
        r"SOFTWARE\Policies\DppTest\Allow",
        "Flag",
        "1"
    )));
    assert!(!helper_allows(hklm(
        "hlp_allow_data",
        TEL,
        "AllowTelemetry",
        "7"
    )));
    assert!(!helper_allows(tweak(
        "hlp_allow_string",
        TweakKind::Registry {
            hive: "HKLM",
            path: TEL,
            name: "AllowTelemetry",
            kind: RegKind::Sz,
            on: "0"
        }
    )));
    assert!(!helper_allows(tweak(
        "hlp_allow_hkcu",
        TweakKind::Registry {
            hive: "HKCU",
            path: TEL,
            name: "AllowTelemetry",
            kind: RegKind::Dword,
            on: "0"
        }
    )));
    assert!(!helper_allows(tweak(
        "hlp_allow_service",
        TweakKind::Service { name: "DppTestSvc" }
    )));
}

#[test]
fn allow_list_refuses_every_attack_inside_the_helper() {
    let b = MockBackend::default();
    let s = MemStore::default();
    let user_installer = format!(r"{SID}\Software\Policies\Microsoft\Windows\Installer");
    let point = r"SOFTWARE\Policies\Microsoft\Windows NT\Printers\PointAndPrint";
    let shell_folders = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders";
    // Прежние значения допустимые: отказ — только из-за цели или данных.
    b.set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(3)));
    b.set(
        Hive::Hklm,
        INSTALLER,
        "AlwaysInstallElevated",
        Some(dword(0)),
    );
    b.add_service("DppTestSvc", ServiceStart::Auto, true, false);
    let (na, p, inv) = (CODE_NOT_ALLOWED, PROTECTED_TARGET_CODE, CODE_INVALID);
    let cases: Vec<(&str, Value, &str)> = vec![
        // AlwaysInstallElevated: любой .msi ставится с правами SYSTEM. В HKLM, в HKCU и в кусте пользователя (HKU).
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": INSTALLER, "name": "AlwaysInstallElevated", "data": 1}),
            na,
        ),
        (
            "registry_delete_value",
            json!({"hive": "HKLM", "path": INSTALLER, "name": "AlwaysInstallElevated"}),
            na,
        ),
        (
            "registry_set_dword",
            json!({"hive": "HKCU", "path": r"Software\Policies\Microsoft\Windows\Installer", "name": "AlwaysInstallElevated", "data": 1}),
            na,
        ),
        (
            "registry_set_dword",
            json!({"hive": "HKU", "path": user_installer, "name": "AlwaysInstallElevated", "data": 1}),
            inv,
        ),
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": format!(r"HKEY_USERS\{user_installer}"), "name": "AlwaysInstallElevated", "data": 1}),
            p,
        ),
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": format!(r"SOFTWARE\..\..\HKEY_USERS\{user_installer}"), "name": "AlwaysInstallElevated", "data": 1}),
            p,
        ),
        // Библиотека счётчиков производительности службы (её загружают процессы с правами).
        (
            "registry_set_string",
            json!({"hive": "HKLM", "path": r"SYSTEM\CurrentControlSet\Services\DppTestSvc\Performance", "name": "Library", "data": r"C:\Users\Public\evil.dll"}),
            na,
        ),
        (
            "registry_set_string",
            json!({"hive": "HKLM", "path": r"SYSTEM\CurrentControlSet\Services\WinDefend\Performance", "name": "Library", "data": r"C:\Users\Public\evil.dll"}),
            p,
        ),
        // Point and Print: драйверы принтера без прав администратора.
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": point, "name": "RestrictDriverInstallationToAdministrators", "data": 0}),
            na,
        ),
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": point, "name": "NoWarningNoElevationOnInstall", "data": 1}),
            na,
        ),
        // Общая папка автозагрузки.
        (
            "registry_set_string",
            json!({"hive": "HKLM", "path": shell_folders, "name": "Common Startup", "data": r"C:\Users\Public\Startup", "expand": true}),
            na,
        ),
        // Поставщик печати (его DLL загружает служба печати) и средство специальных возможностей (запускается на экране
        // входа от имени SYSTEM).
        (
            "registry_set_string",
            json!({"hive": "HKLM", "path": r"SYSTEM\CurrentControlSet\Control\Print\Providers\DppTest", "name": "Name", "data": r"C:\Users\Public\evil.dll"}),
            na,
        ),
        (
            "registry_set_string",
            json!({"hive": "HKLM", "path": r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Accessibility\ATs\DppTest", "name": "StartExe", "data": r"C:\Users\Public\evil.exe"}),
            na,
        ),
        // Незнакомая цель, соседнее значение и подраздел цели из списка.
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": r"SOFTWARE\Policies\DppTest", "name": "Flag", "data": 1}),
            na,
        ),
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": TEL, "name": "MaxTelemetryAllowed", "data": 0}),
            na,
        ),
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": format!(r"{TEL}\Sub"), "name": "AllowTelemetry", "data": 0}),
            na,
        ),
        // Цель из списка, но данные вне его или другого типа.
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": TEL, "name": "AllowTelemetry", "data": 7}),
            na,
        ),
        (
            "registry_set_string",
            json!({"hive": "HKLM", "path": TEL, "name": "AllowTelemetry", "data": "0"}),
            na,
        ),
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": SEARCH, "name": "AllowCortana", "data": 2}),
            na,
        ),
        // Любая запись HKCU: настройки пользователя меняет сам узел.
        (
            "registry_set_dword",
            json!({"hive": "HKCU", "path": r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo", "name": "Enabled", "data": 0}),
            na,
        ),
        (
            "registry_delete_value",
            json!({"hive": "HKCU", "path": RUN, "name": "Updater"}),
            na,
        ),
        // Службы не из списка.
        (
            "service_set_start",
            json!({"name": "DppTestSvc", "start": "auto"}),
            na,
        ),
        ("service_start", json!({"name": "DppTestSvc"}), na),
        ("service_stop", json!({"name": "DppTestSvc"}), na),
        // Выгрузки — только разделы значений из списка.
        (
            "export_registry_branch",
            json!({"hive": "HKLM", "path": INSTALLER}),
            na,
        ),
        (
            "export_registry_branch",
            json!({"hive": "HKLM", "path": r"SOFTWARE\Policies"}),
            p,
        ),
        (
            "export_registry_branch",
            json!({"hive": "HKCU", "path": "Software"}),
            na,
        ),
    ];
    let mut c = new_ctx(&b, &s);
    for (op, a, code) in &cases {
        assert_eq!(err_code(c.dispatch(op, obj(a.clone()))), *code, "{op} {a}");
    }
    assert!(b.changes().is_empty(), "{:?}", b.changes());
    assert!(s.names().is_empty(), "{:?}", s.names());
    // Подделанный «снимок Администраторов» для цели не из списка: откат по нему тоже not_allowed.
    for (n, target, before, after) in [
        (
            60,
            ("HKLM", INSTALLER, "AlwaysInstallElevated"),
            Some("dword:1"),
            Some("dword:0"),
        ),
        (
            61,
            ("HKLM", point, "RestrictDriverInstallationToAdministrators"),
            Some("dword:0"),
            Some("dword:1"),
        ),
        (62, ("HKCU", RUN, "Evil"), Some(r"sz:C:\evil.exe"), None),
    ] {
        let op = if after.is_some() {
            "registry_set_dword"
        } else {
            "registry_delete_value"
        };
        let file = snapshot_rel(SESSION, n, op);
        let sha = put_raw(&s, &file, &snap_value(n, op, target, before, after), true);
        assert_eq!(
            err_code(c.dispatch(
                "restore_snapshot",
                obj(json!({"file": file, "sha256": sha}))
            )),
            na,
            "{target:?}"
        );
    }
    assert!(b.changes().is_empty(), "{:?}", b.changes());
    assert_eq!(
        b.get(Hive::Hklm, INSTALLER, "AlwaysInstallElevated"),
        Some(dword(0))
    );

    // То же через канал узла: помощник отказывает сам, что бы ни прислал узел, и сеанс продолжается.
    let e = env_started();
    e.backend.set(
        Hive::Hklm,
        INSTALLER,
        "AlwaysInstallElevated",
        Some(dword(0)),
    );
    let client = e.node.syshelp_helper.current().unwrap();
    for (op, a, code) in &cases {
        let err = client.call(op, a.clone()).unwrap_err();
        assert!(
            matches!(&err, CallError::Remote { code: got, .. } if got == code),
            "{op} {a}: {err:?}"
        );
    }
    assert!(client.alive(), "отказ не обрывает сеанс");
    assert!(e.backend.changes().is_empty() && e.store.names().is_empty());
    assert_eq!(
        e.backend
            .get(Hive::Hklm, INSTALLER, "AlwaysInstallElevated"),
        Some(dword(0))
    );
}

#[test]
fn catalog_admin_tweaks_go_through_the_helper_and_roll_back() {
    let e = env_started();
    e.backend
        .set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(3)));
    e.backend
        .set(Hive::Hklm, SEARCH, "AllowCortana", Some(dword(1)));
    e.backend
        .add_service("DiagTrack", ServiceStart::Auto, true, false);
    e.backend.set_hibernate(true);
    let admin: Vec<&Tweak> = catalog().iter().filter(|t| t.needs_admin()).collect();
    assert_eq!(
        admin.len(),
        5,
        "{:?}",
        admin.iter().map(|t| t.id).collect::<Vec<_>>()
    );
    for t in &admin {
        let v = apply_tweak(&e.node, &e.ops, t.id, true, None).unwrap();
        assert_eq!(
            (v["status"].as_str(), v["via_helper"].as_bool()),
            (Some("applied"), Some(true)),
            "{}: {v}",
            t.id
        );
        assert!(v["snapshot"].is_string(), "{}: {v}", t.id);
    }
    assert_eq!(
        e.backend.get(Hive::Hklm, TEL, "AllowTelemetry"),
        Some(dword(0))
    );
    assert_eq!(
        e.backend.get(Hive::Hklm, DO, "DODownloadMode"),
        Some(dword(0))
    );
    assert_eq!(
        e.backend.get(Hive::Hklm, SEARCH, "AllowCortana"),
        Some(dword(0))
    );
    assert_eq!(
        e.backend.service("DiagTrack").unwrap(),
        ServiceState {
            start: ServiceStart::Disabled,
            running: false,
            driver: false
        }
    );
    assert!(!e.backend.hibernate_enabled().unwrap());
    assert!(
        lock(&e.ops.commands).is_empty(),
        "узел без прав команд не запускал"
    );
    assert_eq!(
        journal_row(&e.node, "disable_diagtrack")["before_value"],
        "service:auto;running"
    );
    for t in admin.iter().rev() {
        let r = rollback_tweak(&e.node, &e.ops, t.id, true).unwrap();
        assert_eq!(r["status"], "rolled_back", "{}: {r}", t.id);
        assert!(!tweak_enabled(&e.node, t.id), "{}", t.id);
    }
    assert_eq!(
        e.backend.get(Hive::Hklm, TEL, "AllowTelemetry"),
        Some(dword(3))
    );
    assert_eq!(
        e.backend.get(Hive::Hklm, DO, "DODownloadMode"),
        None,
        "политики не было — откат её удаляет"
    );
    assert_eq!(
        e.backend.get(Hive::Hklm, SEARCH, "AllowCortana"),
        Some(dword(1))
    );
    assert_eq!(
        e.backend.service("DiagTrack").unwrap(),
        ServiceState {
            start: ServiceStart::Auto,
            running: true,
            driver: false
        }
    );
    assert!(e.backend.hibernate_enabled().unwrap());
    let ops: Vec<String> = e
        .store
        .names()
        .iter()
        .filter_map(|n| parse_snapshot_rel(n).map(|(_, _, op)| op.to_string()))
        .collect();
    for op in [
        "registry_set_dword",
        "restore_snapshot",
        "service_set_start",
        "service_stop",
        "service_start",
        "hibernation_set",
    ] {
        assert!(ops.iter().any(|o| o == op), "снимок перед {op}: {ops:?}");
    }
}

#[test]
fn tweaks_outside_the_allow_list_stay_needs_admin_even_with_the_helper() {
    let e = env_started();
    e.backend
        .add_service("DppTestSvc", ServiceStart::Auto, true, false);
    let outside = [
        // Усиление защиты (deny-list его пропускает): обратный откат к ослаблению был бы особым правилом — его нет.
        tweak(
            "hlp_ts_deny",
            TweakKind::Registry {
                hive: "HKLM",
                path: TS,
                name: "fDenyTSConnections",
                kind: RegKind::Dword,
                on: "1",
            },
        ),
        hklm(
            "hlp_always_install_elevated",
            INSTALLER,
            "AlwaysInstallElevated",
            "1",
        ),
        tweak(
            "hlp_other_service",
            TweakKind::Service { name: "DppTestSvc" },
        ),
        hklm("hlp_telemetry_7", TEL, "AllowTelemetry", "7"),
    ];
    for t in outside {
        assert!(!helper_allows(t), "{}", t.id);
        let v = apply_tweak(&e.node, &e.ops, t.id, true, None).unwrap();
        assert_eq!(
            (v["status"].as_str(), v["needs_admin"].as_bool()),
            (Some("needs_admin"), Some(true)),
            "{}: {v}",
            t.id
        );
        let p = preview_tweak(&e.node, &e.ops, t.id).unwrap();
        assert_eq!(
            (
                p["status"].as_str(),
                p["via_helper"].as_bool(),
                p["can_apply"].as_bool()
            ),
            (Some("needs_admin"), Some(false), Some(false)),
            "{}",
            t.id
        );
    }
    assert!(e.backend.changes().is_empty() && e.store.names().is_empty());
}

// ---------------------------------------------------------------------------
// Операции внутри помощника: проверки без доверия к узлу

#[test]
fn helper_refuses_protected_targets_itself_without_touching_the_system() {
    let b = MockBackend::default();
    let s = MemStore::default();
    b.set(
        Hive::Hklm,
        r"SYSTEM\CurrentControlSet\Services\DppBoot",
        "Start",
        Some(dword(0)),
    );
    b.add_service("WinDefend", ServiceStart::Auto, true, false);
    b.add_service("RpcSs", ServiceStart::Auto, true, false);
    b.add_service("DppDriver", ServiceStart::Demand, false, true);
    let mut c = new_ctx(&b, &s);
    let (p, na) = (PROTECTED_TARGET_CODE, CODE_NOT_ALLOWED);
    let lsa = r"SYSTEM\CurrentControlSet\Control\Lsa";
    let cases: Vec<(&str, Value, &str)> = vec![
        // deny-list блока 4 — вторая линия, проверяется раньше allow-list: системная настройка — protected_target.
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": lsa, "name": "RunAsPPL", "data": 0}),
            p,
        ),
        (
            "registry_delete_value",
            json!({"hive": "HKLM", "path": lsa, "name": "RunAsPPL"}),
            p,
        ),
        (
            "registry_set_string",
            json!({"hive": "HKLM", "path": r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon", "name": "Shell", "data": "evil.exe"}),
            p,
        ),
        (
            "registry_set_string",
            json!({"hive": "HKLM", "path": r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\sethc.exe", "name": "Debugger", "data": "cmd.exe"}),
            p,
        ),
        (
            "registry_set_string",
            json!({"hive": "HKLM", "path": r"SYSTEM\CurrentControlSet\Services\DiagTrack", "name": "ImagePath", "data": r"C:\evil.exe", "expand": true}),
            p,
        ),
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": r"SYSTEM\CurrentControlSet\Services\WinDefend", "name": "Start", "data": 4}),
            p,
        ),
        // Тип запуска boot/system и удаление типа запуска.
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": r"SYSTEM\CurrentControlSet\Services\DppSvc", "name": "Start", "data": 1}),
            p,
        ),
        (
            "registry_delete_value",
            json!({"hive": "HKLM", "path": r"SYSTEM\CurrentControlSet\Services\DppSvc", "name": "Start"}),
            p,
        ),
        // Ослабление удалённого рабочего стола, защита от подмены Защитника.
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": TS, "name": "fDenyTSConnections", "data": 0}),
            p,
        ),
        (
            "registry_delete_value",
            json!({"hive": "HKLM", "path": TS, "name": "fDenyTSConnections"}),
            p,
        ),
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": r"SOFTWARE\Microsoft\Windows Defender\Features", "name": "TamperProtection", "data": 0}),
            p,
        ),
        // Кусты учётных записей, оборудования, загрузки — помощник туда не пишет вообще.
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": r"SAM\SAM\Domains", "name": "X", "data": 1}),
            p,
        ),
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": r"HARDWARE\DESCRIPTION", "name": "X", "data": 1}),
            p,
        ),
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": r"BCD00000000\Objects", "name": "X", "data": 1}),
            p,
        ),
        // Выгрузка веток, которые содержат защищённые разделы.
        (
            "export_registry_branch",
            json!({"hive": "HKLM", "path": "SYSTEM"}),
            p,
        ),
        (
            "export_registry_branch",
            json!({"hive": "HKLM", "path": "SOFTWARE"}),
            p,
        ),
        (
            "export_registry_branch",
            json!({"hive": "HKLM", "path": r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon"}),
            p,
        ),
        // Защищённые службы и типы запуска boot/system.
        (
            "service_set_start",
            json!({"name": "WinDefend", "start": "disabled"}),
            p,
        ),
        ("service_stop", json!({"name": "WinDefend"}), p),
        ("service_start", json!({"name": "RpcSs"}), p),
        (
            "service_set_start",
            json!({"name": "DiagTrack", "start": "boot"}),
            p,
        ),
        (
            "service_set_start",
            json!({"name": "DiagTrack", "start": "system"}),
            p,
        ),
        // Не системная настройка, но и не из списка помощника — not_allowed: усиление защиты, чужие службы, HKCU.
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": TS, "name": "fDenyTSConnections", "data": 1}),
            na,
        ),
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": r"SYSTEM\CurrentControlSet\Services\DppBoot", "name": "Start", "data": 4}),
            na,
        ),
        (
            "service_set_start",
            json!({"name": "DppDriver", "start": "disabled"}),
            na,
        ),
        (
            "registry_set_string",
            json!({"hive": "HKCU", "path": RUN, "name": "Evil", "data": r"C:\evil.exe"}),
            na,
        ),
        (
            "registry_set_string",
            json!({"hive": "HKCU", "path": "Environment", "name": "windir", "data": r"C:\evil"}),
            na,
        ),
        (
            "registry_set_string",
            json!({"hive": "HKCU", "path": r"Software\Classes\ms-settings\shell\open\command", "name": "DelegateExecute", "data": ""}),
            na,
        ),
        (
            "registry_set_dword",
            json!({"hive": "HKCU", "path": r"Network\Z", "name": "X", "data": 1}),
            na,
        ),
    ];
    for (op, a, code) in cases {
        assert_eq!(err_code(c.dispatch(op, obj(a.clone()))), code, "{op} {a}");
    }
    assert!(b.changes().is_empty(), "{:?}", b.changes());
    assert!(s.names().is_empty(), "{:?}", s.names());
    // Служба из списка, но в системе это драйвер или служба с запуском boot/system — помощник сверяет это сам.
    for (start, driver) in [
        (ServiceStart::Demand, true),
        (ServiceStart::Boot, false),
        (ServiceStart::System, false),
    ] {
        let b = MockBackend::default();
        b.add_service("DiagTrack", start, true, driver);
        let mut c = new_ctx(&b, &s);
        for (op, a) in [
            (
                "service_set_start",
                json!({"name": "DiagTrack", "start": "disabled"}),
            ),
            ("service_stop", json!({"name": "DiagTrack"})),
        ] {
            assert_eq!(err_code(c.dispatch(op, obj(a))), p, "{start:?} {driver}");
        }
        assert!(b.changes().is_empty());
    }
}

#[test]
fn helper_path_syntax_is_strict_and_traversal_or_lookalikes_are_refused() {
    let b = MockBackend::default();
    let s = MemStore::default();
    let mut c = new_ctx(&b, &s);
    let mut set = |hive: &str, path: &str, name: &str| {
        err_code(c.dispatch(
            "registry_set_dword",
            obj(json!({"hive": hive, "path": path, "name": name, "data": 0})),
        ))
    };
    for path in [
        r"SOFTWARE\Policies\..\..\SYSTEM\Setup",
        r"SOFTWARE\Policies\Microsoft\Windows\.\DataCollection",
        r"SOFTWARE\Policies\Microsoft\Windows\...\DataCollection",
        "SOFTWARE/Policies/Microsoft/Windows/DataCollection",
        r"SOFTWARE\\Policies\Microsoft\Windows\DataCollection",
        r"\SOFTWARE\Policies\Microsoft\Windows\DataCollection",
        r"SOFTWARE\Policies\Microsoft\Windows\DataCollection\",
        r"HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection",
        r"HKEY_LOCAL_MACHINE\SOFTWARE\Policies\Microsoft\Windows\DataCollection",
        r"SOFTWARE\Wow6432Node\Policies\Microsoft\Windows\DataCollection",
        r"SYSTEM\ControlSet001\Control\Power",
        r"SYSTEM\ControlSet002\Services\DiagTrack",
        " SOFTWARE\\Policies\\Microsoft\\Windows\\DataCollection",
        r"SOFTWARE\Policies \Microsoft\Windows\DataCollection",
        "SOFTWARE\\Policies\\Microsoft\\Windows\\Data\u{1}Collection",
        "SOFTWARE\\Policie\u{17f}\\Microsoft\\Windows\\DataCollection",
        "SOFTWARE\\Policies\\Microsoft\\Windows\\Data\u{212a}ollection",
        "SOFTWARE\\Policies\\Microsoft\\Windows\\\u{ff24}ataCollection",
        r"SOFTWARE\Policies\Microsoft\Windows\Data:Collection",
        r"SOFTWARE\Policies\Microsoft\Windows\Data*",
        r"SOFTWARE\Policies\Microsoft\Windows\Data?",
        r#"SOFTWARE\Policies\Microsoft\Windows\Data"Collection"#,
        r"Registry::HKLM\SOFTWARE",
        r"\??\HKLM\SOFTWARE",
    ] {
        assert_eq!(
            set("HKLM", path, "AllowTelemetry"),
            PROTECTED_TARGET_CODE,
            "{path:?}"
        );
    }
    for name in [
        " AllowTelemetry",
        "AllowTelemetry ",
        "Allow\u{0}Telemetry",
        "AllowTelemetr\u{17f}",
    ] {
        assert_eq!(set("HKLM", TEL, name), PROTECTED_TARGET_CODE, "{name:?}");
    }
    // Куст — только HKLM буквально; HKCU — не ошибка параметров, а отказ allow-list.
    for hive in ["HKEY_LOCAL_MACHINE", "hklm", "HKU", "HKCR", ""] {
        assert_eq!(set(hive, TEL, "AllowTelemetry"), CODE_INVALID, "{hive:?}");
    }
    assert_eq!(
        set(
            "HKCU",
            r"Software\Policies\Microsoft\Windows\DataCollection",
            "AllowTelemetry"
        ),
        CODE_NOT_ALLOWED
    );
    // Длины — ошибка параметров.
    assert_eq!(
        set(
            "HKLM",
            &format!(r"SOFTWARE\{}", "a".repeat(600)),
            "AllowTelemetry"
        ),
        CODE_INVALID
    );
    assert_eq!(
        set(
            "HKLM",
            &format!(r"SOFTWARE\{}", "a".repeat(256)),
            "AllowTelemetry"
        ),
        CODE_INVALID
    );
    assert_eq!(set("HKLM", "", "AllowTelemetry"), CODE_INVALID);
    assert_eq!(set("HKLM", TEL, ""), CODE_INVALID);
    assert_eq!(set("HKLM", TEL, &"n".repeat(256)), CODE_INVALID);
    // Параметры строго по схеме.
    for a in [
        json!({"hive": "HKLM", "path": TEL, "name": "AllowTelemetry", "data": -1}),
        json!({"hive": "HKLM", "path": TEL, "name": "AllowTelemetry", "data": "1"}),
        json!({"hive": "HKLM", "path": TEL, "name": "AllowTelemetry", "data": 4294967296u64}),
        json!({"hive": "HKLM", "path": TEL, "name": "AllowTelemetry", "data": 1, "kind": "binary"}),
        json!({"hive": "HKLM", "path": TEL, "data": 1}),
    ] {
        assert_eq!(
            err_code(c.dispatch("registry_set_dword", obj(a.clone()))),
            CODE_INVALID,
            "{a}"
        );
    }
    for data in ["x".repeat(2049), "a\u{0}b".to_string()] {
        let a = json!({"hive": "HKLM", "path": TEL, "name": "S", "data": data});
        assert_eq!(
            err_code(c.dispatch("registry_set_string", obj(a))),
            CODE_INVALID
        );
    }
    let long = "s".repeat(81);
    for name in ["a b", r"..\RpcSs", "Diag/Track", "", long.as_str()] {
        assert_eq!(
            err_code(c.dispatch("service_stop", obj(json!({"name": name})))),
            CODE_INVALID,
            "{name:?}"
        );
    }
    assert_eq!(
        err_code(c.dispatch(
            "service_set_start",
            obj(json!({"name": "DiagTrack", "start": "sometimes"}))
        )),
        CODE_INVALID
    );
    assert!(b.changes().is_empty() && s.names().is_empty());
}

#[test]
fn snapshot_names_are_strict_and_traversal_is_refused_everywhere() {
    assert_eq!(
        parse_snapshot_rel("h100-0a0b0c0d/0001-registry_set_dword.json"),
        Some(("h100-0a0b0c0d", 1, "registry_set_dword"))
    );
    for bad in [
        "../h100-0a0b0c0d/0001-registry_set_dword.json",
        "h100-0a0b0c0d/../0001-registry_set_dword.json",
        "h100-0a0b0c0d\\0001-registry_set_dword.json",
        "h100-0a0b0c0d/0001-registry_set_dword.json/../x",
        "h100-0a0b0c0d/sub/0001-registry_set_dword.json",
        "h100-0a0b0c0d/001-registry_set_dword.json",
        "h100-0a0b0c0d/00001-registry_set_dword.json",
        "h100-0a0b0c0d/+001-registry_set_dword.json",
        "h100-0a0b0c0d/10000-registry_set_dword.json",
        "h100-0a0b0c0d/0001-reg_import.json",
        "h100-0A0B0C0D/0001-registry_set_dword.json",
        r"C:\Windows\System32\config\SAM",
        "/etc/passwd",
        "",
    ] {
        assert_eq!(parse_snapshot_rel(bad), None, "{bad:?}");
        assert!(!store_rel_ok(bad), "{bad:?}");
    }
    assert!(store_rel_ok("h100-0a0b0c0d/journal.jsonl"));
    assert!(store_rel_ok("h100-0a0b0c0d/0003-export.reg"));
    assert!(!store_rel_ok("h100-0a0b0c0d/../journal.jsonl"));
    assert!(!store_rel_ok("h100-0a0b0c0d/x-export.reg"));
    assert!(
        !store_rel_ok("h100-0a0b0c0d/10000-export.reg")
            && !store_rel_ok("h100-0a0b0c0d/+003-export.reg")
    );
    assert_eq!(
        snapshot_rel("h100-0a0b0c0d", 7, "service_stop"),
        "h100-0a0b0c0d/0007-service_stop.json"
    );
    assert_eq!(
        export_rel("h100-0a0b0c0d", 9999),
        "h100-0a0b0c0d/9999-export.reg"
    );
    assert!(session_name_ok("h1700000000-0a0b0c0d"));
    for bad in [
        "h-0a0b0c0d",
        "h1-0A0B0C0D",
        "x1-0a0b0c0d",
        "h1234567890123-0a0b0c0d",
        "h1-0a0b0c0",
        "h1_0a0b0c0d",
        "h1-0a0b0c0d/..",
    ] {
        assert!(!session_name_ok(bad), "{bad}");
    }
    assert!(session_name_ok(&new_session_name(
        crate::syshelp::now_secs()
    )));
    // Откат по имени с выходом из папки — отказ до чтения.
    let b = MockBackend::default();
    let s = MemStore::default();
    let mut c = new_ctx(&b, &s);
    let sha = "0".repeat(64);
    for file in [
        "../h100-0a0b0c0d/0001-registry_set_dword.json",
        r"C:\x.json",
        "h100-0a0b0c0d/0001-service_set_start.json",
    ] {
        assert_eq!(
            err_code(c.dispatch(
                "restore_snapshot",
                obj(json!({"file": file, "sha256": sha}))
            )),
            CODE_INVALID,
            "{file}"
        );
    }
    for sha in ["0".repeat(63), "G".repeat(64), "A".repeat(64)] {
        let a = json!({"file": "h100-0a0b0c0d/0001-registry_set_dword.json", "sha256": sha});
        assert_eq!(
            err_code(c.dispatch("restore_snapshot", obj(a))),
            CODE_INVALID
        );
    }
    assert_eq!(err_code(c.dispatch("restore_snapshot", obj(json!({"file": "h100-0a0b0c0d/0099-registry_set_dword.json", "sha256": "0".repeat(64)})))), CODE_NOT_FOUND);
    // Хранилище само отказывает в таких именах.
    assert!(s.create("../x/0001-registry_set_dword.json", b"x").is_err());
    assert!(s.create("h100-0a0b0c0d/..\\evil.json", b"x").is_err());
}

#[test]
fn set_value_writes_snapshot_first_and_checks_the_result() {
    let b = MockBackend::default();
    let s = MemStore::default();
    b.set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(3)));
    let mut c = new_ctx(&b, &s);
    let r = c
        .dispatch(
            "registry_set_dword",
            obj(json!({"hive": "HKLM", "path": TEL, "name": "AllowTelemetry", "data": 0})),
        )
        .unwrap();
    assert_eq!(
        (
            r["before"].as_str(),
            r["after"].as_str(),
            r["changed"].as_bool()
        ),
        (Some("dword:3"), Some("dword:0"), Some(true))
    );
    let (file, sha) = snap_of(&r);
    assert_eq!(file, format!("{SESSION}/0001-registry_set_dword.json"));
    assert_eq!(sha, crate::crypto::sha256_hex(&s.bytes(&file).unwrap()));
    let snap = s.snapshot(&file);
    assert_eq!(
        (
            snap.format.as_str(),
            snap.version,
            snap.session.as_str(),
            snap.seq
        ),
        (SNAPSHOT_FORMAT, 1, SESSION, 1)
    );
    assert_eq!(
        (snap.user_sid.as_str(), snap.op.as_str()),
        (SID, "registry_set_dword")
    );
    assert_eq!(
        snap.target,
        SnapTarget::registry(Hive::Hklm, TEL, "AllowTelemetry")
    );
    assert_eq!(
        (snap.before.as_deref(), snap.after.as_deref(), &snap.source),
        (Some("dword:3"), Some("dword:0"), &None)
    );
    let reg = snap.reg.unwrap();
    assert!(reg.starts_with(REG_FILE_HEADER), "{reg}");
    assert!(
        reg.contains(&format!("[HKEY_LOCAL_MACHINE\\{TEL}]")),
        "{reg}"
    );
    assert!(reg.contains("\"AllowTelemetry\"=dword:00000003"), "{reg}");
    assert_eq!(
        b.changes(),
        vec![format!("write HKLM\\{TEL}\\AllowTelemetry=dword:0")]
    );
    assert!(s.logs().iter().any(|(sess, line)| sess == SESSION
        && line.contains("\"ok\":true")
        && line.contains(&file)));
    // Прежнего значения нет — в снимке «удалить».
    let r = c
        .dispatch(
            "registry_set_dword",
            obj(json!({"hive": "HKLM", "path": DO, "name": "DODownloadMode", "data": 0})),
        )
        .unwrap();
    assert_eq!(b.get(Hive::Hklm, DO, "DODownloadMode"), Some(dword(0)));
    let snap = s.snapshot(&snap_of(&r).0);
    assert_eq!((snap.seq, snap.before), (2, None));
    assert!(snap.reg.unwrap().contains("\"DODownloadMode\"=-"));
    // Текущее значение необычное (не из списка) — помощник его не меняет: вернуть точно не сможет. Снимка нет.
    for odd in [RegValue::new(RegKind::Binary, "0A0B"), dword(5), sz("0")] {
        b.set(Hive::Hklm, SEARCH, "AllowCortana", Some(odd.clone()));
        let e = c
            .dispatch(
                "registry_set_dword",
                obj(json!({"hive": "HKLM", "path": SEARCH, "name": "AllowCortana", "data": 0})),
            )
            .unwrap_err();
        assert_eq!(e.code, CODE_NOT_ALLOWED, "{odd:?}");
        assert!(e.message.contains("необычное значение"), "{}", e.message);
    }
    assert_eq!(s.names().len(), 2);
    // Запись не прошла проверку чтением — ошибка, страховка записана.
    b.ignore_writes.store(true, Ordering::SeqCst);
    let e = c
        .dispatch(
            "registry_set_dword",
            obj(json!({"hive": "HKLM", "path": TEL, "name": "AllowTelemetry", "data": 1})),
        )
        .unwrap_err();
    assert_eq!(e.code, CODE_FAILED);
    assert!(e.message.contains("страховка записана"), "{}", e.message);
    assert!(s
        .logs()
        .iter()
        .any(|(_, line)| line.contains("\"ok\":false")));
}

#[test]
fn no_snapshot_means_no_change() {
    let b = MockBackend::default();
    let s = MemStore::default();
    b.set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(3)));
    b.add_service("DiagTrack", ServiceStart::Auto, true, false);
    b.set_hibernate(true);
    s.fail_create.store(true, Ordering::SeqCst);
    let mut c = new_ctx(&b, &s);
    for (op, a) in [
        (
            "registry_set_dword",
            json!({"hive": "HKLM", "path": TEL, "name": "AllowTelemetry", "data": 0}),
        ),
        (
            "registry_delete_value",
            json!({"hive": "HKLM", "path": TEL, "name": "AllowTelemetry"}),
        ),
        (
            "service_set_start",
            json!({"name": "DiagTrack", "start": "disabled"}),
        ),
        ("service_stop", json!({"name": "DiagTrack"})),
        ("hibernation_set", json!({"enabled": false})),
        (
            "export_registry_branch",
            json!({"hive": "HKLM", "path": TEL}),
        ),
    ] {
        assert_eq!(
            err_code(c.dispatch(op, obj(a))),
            CODE_SNAPSHOT_FAILED,
            "{op}"
        );
    }
    assert!(b.changes().is_empty(), "{:?}", b.changes());
    assert_eq!(b.get(Hive::Hklm, TEL, "AllowTelemetry"), Some(dword(3)));
    assert!(b.service("DiagTrack").unwrap().running);
    // Предел изменений за сеанс — тоже без изменения.
    s.fail_create.store(false, Ordering::SeqCst);
    c.seq = MAX_SEQ;
    assert_eq!(
        err_code(c.dispatch(
            "registry_set_dword",
            obj(json!({"hive": "HKLM", "path": TEL, "name": "AllowTelemetry", "data": 0}))
        )),
        CODE_SNAPSHOT_FAILED
    );
    assert!(b.changes().is_empty());
}

#[test]
fn services_and_hibernation_through_helper_ops() {
    let b = MockBackend::default();
    let s = MemStore::default();
    b.add_service("DiagTrack", ServiceStart::Auto, true, false);
    b.set_hibernate(true);
    let mut c = new_ctx(&b, &s);
    let r = c
        .dispatch(
            "service_set_start",
            obj(json!({"name": "DiagTrack", "start": "disabled"})),
        )
        .unwrap();
    assert_eq!(
        (r["before"].as_str(), r["after"].as_str()),
        (Some("service:auto;running"), Some("start:disabled"))
    );
    assert_eq!(
        s.snapshot(&snap_of(&r).0).target,
        SnapTarget::service("DiagTrack")
    );
    // Остановка — со снимком, повтор — без изменений (но с «до»); отключённую службу помощник не запускает.
    let r = c
        .dispatch("service_stop", obj(json!({"name": "DiagTrack"})))
        .unwrap();
    assert_eq!(r["changed"], true);
    let again = c
        .dispatch("service_stop", obj(json!({"name": "DiagTrack"})))
        .unwrap();
    assert_eq!(
        (
            again["changed"].as_bool(),
            again["snapshot"].is_null(),
            again["before"].as_str()
        ),
        (Some(false), true, Some("service:disabled;stopped"))
    );
    assert_eq!(
        err_code(c.dispatch("service_start", obj(json!({"name": "DiagTrack"})))),
        CODE_FAILED
    );
    assert_eq!(
        b.service("DiagTrack").unwrap(),
        ServiceState {
            start: ServiceStart::Disabled,
            running: false,
            driver: false
        }
    );
    // Имя в другом регистре — та же служба из списка.
    assert_eq!(
        c.dispatch("service_stop", obj(json!({"name": "diagtrack"})))
            .unwrap()["changed"],
        false
    );
    // Службы из списка нет в системе — ошибка, а не отказ по правилам.
    let empty = MockBackend::default();
    let mut other = new_ctx(&empty, &s);
    assert_eq!(
        err_code(other.dispatch("service_stop", obj(json!({"name": "DiagTrack"})))),
        CODE_FAILED
    );
    let h = c
        .dispatch("hibernation_set", obj(json!({"enabled": false})))
        .unwrap();
    assert_eq!(
        (h["before"].as_str(), h["after"].as_str()),
        (Some("hibernate:on"), Some("hibernate:off"))
    );
    assert!(!b.hibernate_enabled().unwrap());
    let h = c
        .dispatch("hibernation_set", obj(json!({"enabled": false})))
        .unwrap();
    assert_eq!(
        (h["changed"].as_bool(), h["before"].as_str()),
        (Some(false), Some("hibernate:off"))
    );
    assert_eq!(b.changes().len(), 3);
}

#[test]
fn firewall_rules_through_helper_ops() {
    let b = MockBackend::default();
    let s = MemStore::default();
    let mut c = new_ctx(&b, &s);
    let r = c
        .dispatch(
            "firewall_lan",
            obj(json!({"peer_port": 4000, "discovery_port": 43100})),
        )
        .unwrap();
    assert_eq!(
        (
            r["before"].as_str(),
            r["after"].as_str(),
            r["changed"].as_bool()
        ),
        (
            Some("firewall:lan:off"),
            Some("firewall:lan:on"),
            Some(true)
        )
    );
    assert_eq!(
        r["rules"],
        json!([
            "MultiStation LAN TCP 4000",
            "MultiStation Discovery UDP 43100"
        ])
    );
    assert_eq!(
        s.snapshot(&snap_of(&r).0).target,
        SnapTarget::firewall("lan")
    );
    {
        let rules = lock(&b.firewall);
        let tcp = rules.get("MultiStation LAN TCP 4000").expect("TCP-правило");
        assert_eq!(
            (
                tcp.protocol,
                tcp.port,
                tcp.remote,
                tcp.profiles,
                tcp.program.as_deref()
            ),
            (
                FirewallProtocol::Tcp,
                4000,
                FirewallRemote::LocalSubnet,
                FirewallProfiles::PrivateDomain,
                Some(r"C:\Program Files\MultiStation\dpp.exe")
            )
        );
        let udp = rules
            .get("MultiStation Discovery UDP 43100")
            .expect("UDP-правило");
        assert_eq!(
            (udp.protocol, udp.port, udp.remote, udp.profiles),
            (
                FirewallProtocol::Udp,
                43100,
                FirewallRemote::LocalSubnet,
                FirewallProfiles::PrivateDomain
            )
        );
    }
    // Повтор: правила уже есть — «до» это видит, правила те же.
    let again = c
        .dispatch(
            "firewall_lan",
            obj(json!({"peer_port": 4000, "discovery_port": 43100})),
        )
        .unwrap();
    assert_eq!(again["before"].as_str(), Some("firewall:lan:on"));
    assert_eq!(b.firewall.lock().unwrap().len(), 2);
    // Порт 0 и лишнее поле — отказ до любых изменений и снимка.
    let before_changes = b.changes().len();
    let snapshots_before = s.names().len();
    assert_eq!(
        err_code(c.dispatch(
            "firewall_lan",
            obj(json!({"peer_port": 0, "discovery_port": 43100}))
        )),
        CODE_INVALID
    );
    assert_eq!(
        err_code(c.dispatch(
            "firewall_external",
            obj(json!({"peer_port": 4000, "enabled": true, "program": "C:\\evil.exe"}))
        )),
        CODE_INVALID
    );
    assert_eq!(b.changes().len(), before_changes);
    assert_eq!(s.names().len(), snapshots_before);
    // Доступ снаружи: включить — правило для любого адреса и всех профилей; выключить — удалить.
    let e = c
        .dispatch(
            "firewall_external",
            obj(json!({"peer_port": 4000, "enabled": true})),
        )
        .unwrap();
    assert_eq!(
        (
            e["before"].as_str(),
            e["after"].as_str(),
            e["changed"].as_bool()
        ),
        (
            Some("firewall:external:off"),
            Some("firewall:external:on"),
            Some(true)
        )
    );
    assert_eq!(
        s.snapshot(&snap_of(&e).0).target,
        SnapTarget::firewall("external")
    );
    {
        let rules = lock(&b.firewall);
        let ext = rules
            .get("MultiStation external TCP 4000")
            .expect("внешнее правило");
        assert_eq!(
            (ext.protocol, ext.port, ext.remote, ext.profiles),
            (
                FirewallProtocol::Tcp,
                4000,
                FirewallRemote::Any,
                FirewallProfiles::All
            )
        );
    }
    let off = c
        .dispatch(
            "firewall_external",
            obj(json!({"peer_port": 4000, "enabled": false})),
        )
        .unwrap();
    assert_eq!(
        (
            off["before"].as_str(),
            off["after"].as_str(),
            off["changed"].as_bool()
        ),
        (
            Some("firewall:external:on"),
            Some("firewall:external:off"),
            Some(true)
        )
    );
    assert!(!b
        .firewall
        .lock()
        .unwrap()
        .contains_key("MultiStation external TCP 4000"));
    // Правила нет — выключение ничего не меняет и снимок не пишется.
    let snapshots = s.names().len();
    let gone = c
        .dispatch(
            "firewall_external",
            obj(json!({"peer_port": 4000, "enabled": false})),
        )
        .unwrap();
    assert_eq!(
        (
            gone["changed"].as_bool(),
            gone["snapshot"].is_null(),
            gone["before"].as_str()
        ),
        (Some(false), true, Some("firewall:external:off"))
    );
    assert_eq!(s.names().len(), snapshots);
    // Сбой записи: правило не создано, ответ — ошибка (снимок до изменения уже есть).
    b.fail_writes.store(true, Ordering::SeqCst);
    assert_eq!(
        err_code(c.dispatch(
            "firewall_lan",
            obj(json!({"peer_port": 4000, "discovery_port": 43100}))
        )),
        CODE_FAILED
    );
    b.fail_writes.store(false, Ordering::SeqCst);
    // Снимок брандмауэра не откатывается как реестр.
    let r = c
        .dispatch(
            "firewall_lan",
            obj(json!({"peer_port": 4000, "discovery_port": 43100})),
        )
        .unwrap();
    let (file, sha) = snap_of(&r);
    assert_eq!(
        err_code(c.dispatch(
            "restore_snapshot",
            obj(json!({"file": file, "sha256": sha}))
        )),
        CODE_INVALID
    );
}

#[test]
fn export_branch_writes_utf16_reg_file_only_for_allow_listed_branches() {
    let b = MockBackend::default();
    let s = MemStore::default();
    let inner = format!(r"{TEL}\Inner");
    b.set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(3)));
    b.set(Hive::Hklm, TEL, "Text", Some(sz(r#"a "b" c\d"#)));
    b.set(Hive::Hklm, &inner, "N", Some(dword(7)));
    let mut c = new_ctx(&b, &s);
    let r = c
        .dispatch(
            "export_registry_branch",
            obj(json!({"hive": "HKLM", "path": TEL})),
        )
        .unwrap();
    let file = r["file"].as_str().unwrap();
    assert!(
        file.ends_with("-export.reg") && store_rel_ok(file),
        "{file}"
    );
    let bytes = s.bytes(file).unwrap();
    assert_eq!(r["sha256"], crate::crypto::sha256_hex(&bytes));
    let text = utf16_text(&bytes);
    assert!(text.starts_with(REG_FILE_HEADER), "{text}");
    assert!(text.contains(r#""text"="a \"b\" c\\d""#), "{text}");
    assert!(text.contains("\"n\"=dword:00000007"), "{text}");
    assert!(text.contains("\"allowtelemetry\"=dword:00000003"), "{text}");
    assert_eq!(c.exported_bytes, bytes.len());
    // Раздела нет — файла нет.
    let r = c
        .dispatch(
            "export_registry_branch",
            obj(json!({"hive": "HKLM", "path": DO})),
        )
        .unwrap();
    assert_eq!(
        (r["missing"].as_bool(), r["file"].is_null()),
        (Some(true), true)
    );
    // Ветки не из списка помощника и подразделы веток из списка — нет; ветки с защищёнными разделами — protected.
    for (path, code) in [
        (r"SOFTWARE\Policies\DppTest", CODE_NOT_ALLOWED),
        (inner.as_str(), CODE_NOT_ALLOWED),
        (INSTALLER, CODE_NOT_ALLOWED),
        (
            r"SOFTWARE\Microsoft\Windows\CurrentVersion",
            PROTECTED_TARGET_CODE,
        ),
        (r"SOFTWARE\Policies", PROTECTED_TARGET_CODE),
    ] {
        assert_eq!(
            err_code(c.dispatch(
                "export_registry_branch",
                obj(json!({"hive": "HKLM", "path": path}))
            )),
            code,
            "{path}"
        );
    }
    assert_eq!(s.names().len(), 1);
    // Все выгрузки сеанса вместе — не больше 64 МиБ (п. G10 ревью).
    c.exported_bytes = MAX_EXPORT_SESSION_BYTES - 10;
    assert_eq!(
        err_code(c.dispatch(
            "export_registry_branch",
            obj(json!({"hive": "HKLM", "path": TEL}))
        )),
        CODE_SNAPSHOT_FAILED
    );
    assert_eq!(s.names().len(), 1);
}

// ---------------------------------------------------------------------------
// Откат по снимку: только к «до», которое записал сам помощник, только для целей allow-list

#[test]
fn restore_by_snapshot_checks_hash_conflict_and_writes_its_own_snapshot() {
    let b = MockBackend::default();
    let s = MemStore::default();
    b.set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(3)));
    let mut c = new_ctx(&b, &s);
    let r = c
        .dispatch(
            "registry_set_dword",
            obj(json!({"hive": "HKLM", "path": TEL, "name": "AllowTelemetry", "data": 0})),
        )
        .unwrap();
    let (file, sha) = snap_of(&r);
    let restore = |c: &mut HelperCtx, file: &str, sha: &str| {
        c.dispatch(
            "restore_snapshot",
            obj(json!({"file": file, "sha256": sha})),
        )
    };
    // Подменённое содержимое (SHA-256 не совпал) — отказ.
    let original = s.bytes(&file).unwrap();
    let mut forged: Snapshot = serde_json::from_slice(&original).unwrap();
    forged.before = Some("dword:1".into());
    s.put(&file, serde_json::to_vec_pretty(&forged).unwrap(), true);
    assert_eq!(
        err_code(restore(&mut c, &file, &sha)),
        CODE_SNAPSHOT_MISMATCH
    );
    s.put(&file, original, true);
    // Значение после применения изменил кто-то другой — откат не перезаписывает.
    b.set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(2)));
    assert_eq!(err_code(restore(&mut c, &file, &sha)), CODE_CONFLICT);
    assert_eq!(b.get(Hive::Hklm, TEL, "AllowTelemetry"), Some(dword(2)));
    b.set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(0)));
    let changes = b.changes().len();
    let back = restore(&mut c, &file, &sha).unwrap();
    assert_eq!(
        (back["noop"].as_bool(), back["restored"].as_str()),
        (Some(false), Some("dword:3"))
    );
    assert_eq!(
        back.as_object().unwrap().len(),
        3,
        "только restored, noop, snapshot: {back}"
    );
    assert_eq!(b.get(Hive::Hklm, TEL, "AllowTelemetry"), Some(dword(3)));
    assert_eq!(b.changes().len(), changes + 1);
    let (rfile, rsha) = snap_of(&back);
    let rs = s.snapshot(&rfile);
    assert_eq!(rs.op, "restore_snapshot");
    assert_eq!(
        rs.source,
        Some(SnapSource {
            file: file.clone(),
            sha256: sha.clone()
        })
    );
    assert_eq!(
        (rs.before.as_deref(), rs.after.as_deref()),
        (Some("dword:0"), Some("dword:3"))
    );
    // Повтор — уже на месте, без изменений и без нового снимка.
    let again = restore(&mut c, &file, &sha).unwrap();
    assert_eq!(
        (again["noop"].as_bool(), again["snapshot"].is_null()),
        (Some(true), true)
    );
    // Снимок отката сам источником отката не служит.
    assert_eq!(err_code(restore(&mut c, &rfile, &rsha)), CODE_INVALID);
    // Значения не было — откат удаляет его.
    let r = c
        .dispatch(
            "registry_set_dword",
            obj(json!({"hive": "HKLM", "path": DO, "name": "DODownloadMode", "data": 0})),
        )
        .unwrap();
    let (f2, h2) = snap_of(&r);
    restore(&mut c, &f2, &h2).unwrap();
    assert_eq!(b.get(Hive::Hklm, DO, "DODownloadMode"), None);
}

#[test]
fn forged_or_foreign_snapshots_are_not_trusted() {
    let b = MockBackend::default();
    let s = MemStore::default();
    b.set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(1)));
    let mut c = new_ctx(&b, &s);
    let restore = |c: &mut HelperCtx, file: &str, sha: &str| {
        c.dispatch(
            "restore_snapshot",
            obj(json!({"file": file, "sha256": sha})),
        )
    };
    let base = snap_value(
        50,
        "registry_set_dword",
        ("HKLM", TEL, "AllowTelemetry"),
        Some("dword:0"),
        Some("dword:1"),
    );
    let file = snapshot_rel(SESSION, 50, "registry_set_dword");
    let u = CODE_SNAPSHOT_UNTRUSTED;
    let cases: Vec<(&str, EditSnap, &str)> = vec![
        (
            "другой пользователь",
            Box::new(|v: &mut Value| v["user_sid"] = json!("S-1-5-21-1-2-3-500")),
            u,
        ),
        (
            "другой сеанс внутри",
            Box::new(|v: &mut Value| v["session"] = json!("h1-00000000")),
            u,
        ),
        (
            "другая операция внутри",
            Box::new(|v: &mut Value| v["op"] = json!("registry_delete_value")),
            u,
        ),
        (
            "снимок отката",
            Box::new(|v: &mut Value| v["source"] = json!({"file": "x", "sha256": "y"})),
            u,
        ),
        (
            "лишнее поле",
            Box::new(|v: &mut Value| v["run_as"] = json!("SYSTEM")),
            u,
        ),
        (
            "другой формат",
            Box::new(|v: &mut Value| v["format"] = json!("other")),
            u,
        ),
        (
            "цель — служба",
            Box::new(|v: &mut Value| v["target"]["kind"] = json!("service")),
            u,
        ),
        (
            "после — не DWORD",
            Box::new(|v: &mut Value| v["after"] = json!("sz:1")),
            u,
        ),
        (
            "после — не из списка",
            Box::new(|v: &mut Value| v["after"] = json!("dword:9")),
            u,
        ),
        (
            "неразборчивое значение",
            Box::new(|v: &mut Value| v["before"] = json!("weird")),
            u,
        ),
        // «До» вне списка помощника: такое он не записывает и откатом.
        (
            "до — не из списка",
            Box::new(|v: &mut Value| v["before"] = json!("dword:7")),
            CODE_NOT_ALLOWED,
        ),
        (
            "до — другого типа",
            Box::new(|v: &mut Value| v["before"] = json!("bin:0A")),
            CODE_NOT_ALLOWED,
        ),
        // Цель не из списка: системная (LSA), установщик с правами, HKCU.
        (
            "чужая цель",
            Box::new(|v: &mut Value| {
                v["target"]["path"] = json!(r"SYSTEM\CurrentControlSet\Control\Lsa")
            }),
            CODE_NOT_ALLOWED,
        ),
        (
            "установщик с правами",
            Box::new(|v: &mut Value| {
                v["target"]["path"] = json!(INSTALLER);
                v["target"]["name"] = json!("AlwaysInstallElevated");
            }),
            CODE_NOT_ALLOWED,
        ),
        (
            "HKCU",
            Box::new(|v: &mut Value| v["target"]["hive"] = json!("HKCU")),
            CODE_NOT_ALLOWED,
        ),
        (
            "путь с выходом вверх",
            Box::new(|v: &mut Value| v["target"]["path"] = json!(r"SOFTWARE\..\SYSTEM\Setup")),
            PROTECTED_TARGET_CODE,
        ),
    ];
    for (what, edit, code) in cases {
        let mut v = base.clone();
        edit(&mut v);
        let sha = put_raw(&s, &file, &v, true);
        assert_eq!(err_code(restore(&mut c, &file, &sha)), code, "{what}");
    }
    assert!(b.changes().is_empty(), "{:?}", b.changes());
    // Целый снимок, но записан не помощником (не Администраторами и не в этом сеансе) — не доверяется.
    let sha = put_raw(&s, &file, &base, false);
    assert_eq!(
        err_code(restore(&mut c, &file, &sha)),
        CODE_SNAPSHOT_UNTRUSTED
    );
    assert_eq!(b.get(Hive::Hklm, TEL, "AllowTelemetry"), Some(dword(1)));
    // Файл Администраторов в папке помощника — откат к записанному «до».
    let sha = put_raw(&s, &file, &base, true);
    restore(&mut c, &file, &sha).unwrap();
    assert_eq!(b.get(Hive::Hklm, TEL, "AllowTelemetry"), Some(dword(0)));
}

#[test]
fn old_snapshots_return_only_allowed_values_and_never_overwrite_other_changes() {
    let b = MockBackend::default();
    let s = MemStore::default();
    b.set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(3)));
    let restore = |c: &mut HelperCtx, file: &str, sha: &str| {
        c.dispatch(
            "restore_snapshot",
            obj(json!({"file": file, "sha256": sha})),
        )
    };
    let set = |c: &mut HelperCtx, data: u32| {
        c.dispatch(
            "registry_set_dword",
            obj(json!({"hive": "HKLM", "path": TEL, "name": "AllowTelemetry", "data": data})),
        )
    };
    let mut first = HelperCtx::new(&b, &s, "h1000-0000000a".to_string(), SID.to_string());
    let (file, sha) = snap_of(&set(&mut first, 0).unwrap());
    drop(first);
    // Следующий сеанс помощника: файл Администраторов в его папке — откат к записанному «до» (3).
    let mut next = HelperCtx::new(&b, &s, "h2000-0000000b".to_string(), SID.to_string());
    assert_eq!(
        restore(&mut next, &file, &sha).unwrap()["restored"],
        "dword:3"
    );
    // Повтор того же старого снимка ничего не меняет: значение уже «до».
    assert_eq!(restore(&mut next, &file, &sha).unwrap()["noop"], true);
    // Значение сменили иначе (не на «после» снимка) — старый снимок его не перезаписывает.
    b.set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(1)));
    assert_eq!(err_code(restore(&mut next, &file, &sha)), CODE_CONFLICT);
    assert_eq!(b.get(Hive::Hklm, TEL, "AllowTelemetry"), Some(dword(1)));
    // Папка подменена (файлы не от Администраторов): своему снимку помощник доверяет в том же сеансе...
    let weak = MemStore::default();
    weak.unprivileged.store(true, Ordering::SeqCst);
    let mut own = HelperCtx::new(&b, &weak, "h3000-0000000c".to_string(), SID.to_string());
    let (wfile, wsha) = snap_of(&set(&mut own, 2).unwrap());
    assert_eq!(
        restore(&mut own, &wfile, &wsha).unwrap()["restored"],
        "dword:1"
    );
    let (wfile, wsha) = snap_of(&set(&mut own, 2).unwrap());
    drop(own);
    // ...а в следующем — нет, даже целому.
    let mut later = HelperCtx::new(&b, &weak, "h4000-0000000d".to_string(), SID.to_string());
    assert_eq!(
        err_code(restore(&mut later, &wfile, &wsha)),
        CODE_SNAPSHOT_UNTRUSTED
    );
    assert_eq!(b.get(Hive::Hklm, TEL, "AllowTelemetry"), Some(dword(2)));
}

// ---------------------------------------------------------------------------
// Уборка сеансов страховки (п. G3 ревью)

#[test]
fn prune_keeps_the_newest_referenced_and_current_sessions() {
    let now = crate::syshelp::now_secs();
    let old = |i: i64| format!("h{}-{:08x}", now - KEEP_SECS - 100 - i, i);
    let mut sessions: Vec<String> = (0..25).map(old).collect();
    sessions.push("bad".to_string());
    sessions.push("h1-00000000/..".to_string());
    // Последние 20 остаются всегда; из пяти старых один нужен журналу.
    let keep: HashSet<String> = [old(24)].into_iter().collect();
    let mut pruned = sessions_to_prune(sessions, now, &keep);
    pruned.sort();
    let mut expect: Vec<String> = (20..24).map(old).collect();
    expect.sort();
    assert_eq!(pruned, expect);
    // Моложе 90 дней — не удаляются, даже если их больше 20; меньше 21 — не удаляется ничего.
    let young: Vec<String> = (0..30)
        .map(|i| format!("h{}-{:08x}", now - 10 - i, 0x1000 + i))
        .collect();
    assert!(sessions_to_prune(young, now, &HashSet::new()).is_empty());
    assert!(sessions_to_prune((0..20).map(old).collect(), now, &HashSet::new()).is_empty());

    // Операция помощника: узел присылает только то, что беречь; текущий сеанс не удаляется никогда.
    let b = MockBackend::default();
    let s = MemStore::default();
    for i in 0..22 {
        s.put(
            &format!("{}/0001-registry_set_dword.json", old(i)),
            b"{}".to_vec(),
            true,
        );
    }
    s.put(
        &format!("{SESSION}/0001-registry_set_dword.json"),
        b"{}".to_vec(),
        true,
    );
    let mut c = new_ctx(&b, &s);
    let r = c
        .dispatch("prune_snapshots", obj(json!({"keep": [old(21)]})))
        .unwrap();
    assert_eq!(r["removed"], 1, "{r}");
    assert_eq!(s.removed(), vec![old(20)]);
    assert!(
        s.bytes(&format!("{SESSION}/0001-registry_set_dword.json"))
            .is_some(),
        "текущий сеанс (самый старый по имени) цел"
    );
    assert!(s
        .bytes(&format!("{}/0001-registry_set_dword.json", old(21)))
        .is_some());
    for keep in [
        json!(["bad"]),
        json!(["h1-00000000/.."]),
        json!(vec!["h1-00000000"; MAX_KEEP_LIST + 1]),
    ] {
        assert_eq!(
            err_code(c.dispatch("prune_snapshots", obj(json!({"keep": keep})))),
            CODE_INVALID
        );
    }
}

#[test]
fn restart_prunes_old_sessions_but_keeps_those_the_journal_needs() {
    let e = env_started();
    let now = crate::syshelp::now_secs();
    let old = |i: i64| format!("h{}-{:08x}", now - KEEP_SECS - 1000 - i * 10, i);
    let file_of = |i: i64| format!("{}/0001-registry_set_dword.json", old(i));
    for i in 0..25 {
        e.store.put(&file_of(i), b"{}".to_vec(), true);
    }
    e.backend
        .set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(3)));
    let applied = apply_tweak(&e.node, &e.ops, TELEMETRY, true, None).unwrap();
    assert_eq!(applied["status"], "applied", "{applied}");
    let applied_file = applied["snapshot"].as_str().unwrap().to_string();
    // Применённый твик ссылается на самый старый сеанс (как если бы его применили давно).
    let jid = journal_row(&e.node, TELEMETRY)["id"].as_i64().unwrap();
    sql(
        &e.node,
        "UPDATE syshelp_journal SET snapshot_file = ?1 WHERE id = ?2",
        Some(file_of(24)),
        jid,
    );
    stop(&e.node).unwrap();
    assert_eq!(start(&e.node, &e.ops).unwrap()["status"], "running");
    // Сеансы: прошлый сеанс помощника (снимок применения), 25 старых; новый сеанс ещё пуст. Последние 20 остаются,
    // из шести старше — нужный журналу.
    let mut removed = e.store.removed();
    removed.sort();
    let mut expect: Vec<String> = (19..24).map(old).collect();
    expect.sort();
    assert_eq!(removed, expect);
    assert!(e.store.bytes(&file_of(24)).is_some() && e.store.bytes(&file_of(0)).is_some());
    assert!(
        e.store.bytes(&applied_file).is_some(),
        "сеанс применения цел: {applied_file}"
    );
}

// ---------------------------------------------------------------------------
// Клиент узла: параллельные запросы, зависание, падение, остановка во время операции

#[test]
fn parallel_requests_are_serialized_and_all_answered() {
    let e = env_started();
    let client = e.node.syshelp_helper.current().unwrap();
    let targets: [(&'static str, &'static str, &'static [u32]); 3] = [
        (TEL, "AllowTelemetry", &[0, 1, 2, 3]),
        (DO, "DODownloadMode", &[0, 1, 2, 3, 99, 100]),
        (SEARCH, "AllowCortana", &[0, 1]),
    ];
    let threads: Vec<_> = (0..8usize)
        .map(|t| {
            let c = Arc::clone(&client);
            std::thread::spawn(move || {
                let (path, name, data) = targets[t % 3];
                for i in 0..10usize {
                    let r = c.call("registry_set_dword", json!({"hive": "HKLM", "path": path, "name": name, "data": data[(t + i) % data.len()]})).unwrap();
                    assert!(r["snapshot"]["file"].is_string(), "{r}");
                }
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    for (path, name, data) in targets {
        let v = e.backend.get(Hive::Hklm, path, name).unwrap();
        assert!(
            data.contains(&v.data.parse::<u32>().unwrap()),
            "{name}: {v:?}"
        );
    }
    let snaps: HashSet<String> = e
        .store
        .names()
        .into_iter()
        .filter(|n| n.ends_with("-registry_set_dword.json"))
        .collect();
    assert_eq!(snaps.len(), 80, "у каждого изменения свой снимок");
    assert!(client.alive());
    // Запрос больше предела не уходит, но сеанс цел.
    let big = "x".repeat(MAX_FRAME);
    assert!(matches!(
        client.call("ping", json!({"pad": big})),
        Err(CallError::NotSent(_))
    ));
    assert!(client.alive());
    assert_eq!(client.call("ping", json!({})).unwrap()["pong"], true);
}

/// Помощник принимает приветствие и дальше молчит, пока узел не закроет канал.
fn hanging_helper() -> (HelperClient, std::thread::JoinHandle<()>) {
    let secret = crate::crypto::random_bytes(32);
    let (node_end, helper_end) = mem_pair();
    let s = secret.clone();
    let fake = std::thread::spawn(move || {
        let mut conn = helper_end;
        let body = read_frame(&mut conn, Instant::now() + secs(5), secs(5)).unwrap();
        let req = parse_request(&body).unwrap();
        let nonce = crate::crypto::b64url_decode(
            req.args
                .get("client_nonce")
                .and_then(Value::as_str)
                .unwrap(),
        )
        .unwrap();
        let session = new_session_name(crate::syshelp::now_secs());
        write_frame(
            &mut conn,
            &response_ok(
                req.id,
                hello_result(&session, hello_proof(&s, &nonce, &session)),
            ),
            Instant::now() + secs(5),
        )
        .unwrap();
        while read_frame(&mut conn, Instant::now() + secs(30), secs(5)).is_ok() {}
    });
    let client = HelperClient::handshake(Box::new(node_end), &secret, None).unwrap();
    (client, fake)
}

#[test]
fn hung_helper_costs_one_timeout_then_the_node_answers_needs_admin_at_once() {
    let e = env();
    let (client, fake) = hanging_helper();
    e.node.syshelp_helper.finish_start(Ok(Arc::new(client)));
    let c = e.node.syshelp_helper.current().unwrap();
    let t0 = Instant::now();
    assert!(matches!(
        c.call_timeout("ping", json!({}), ms(300)),
        Err(CallError::Lost(_))
    ));
    assert!(t0.elapsed() < secs(3));
    assert!(!c.alive());
    // Следующий запрос даже не отправляется.
    assert!(matches!(
        c.call("ping", json!({})),
        Err(CallError::NotSent(_))
    ));
    drop(c);
    let t1 = Instant::now();
    let v = apply_tweak(&e.node, &e.ops, TELEMETRY, true, None).unwrap();
    assert_eq!(v["status"], "needs_admin", "{v}");
    assert!(t1.elapsed() < secs(2));
    let st = status(&e.node, &e.ops).unwrap();
    assert_eq!(
        (st["running"].as_bool(), st["status"].as_str()),
        (Some(false), Some("stopped"))
    );
    assert!(
        st["last_error"].as_str().unwrap().contains("потеряна"),
        "{st}"
    );
    fake.join().unwrap();
}

#[test]
fn helper_crash_mid_write_keeps_the_journal_and_the_node_recovers() {
    let e = env_started();
    e.backend
        .set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(3)));
    e.backend.crash_on_write.store(true, Ordering::SeqCst);
    let t0 = Instant::now();
    let err = apply_tweak(&e.node, &e.ops, TELEMETRY, true, None).unwrap_err();
    assert!(t0.elapsed() < secs(5), "узел не ждёт упавшего помощника");
    assert_eq!(err.status, axum::http::StatusCode::INTERNAL_SERVER_ERROR);
    assert!(
        err.message.contains("помощник администратора не отвечает"),
        "{}",
        err.message
    );
    assert!(
        err.message.contains("откат можно повторить"),
        "{}",
        err.message
    );
    // Запись успела пройти: журнал с прежним состоянием сохранён, твик считается применённым.
    assert_eq!(
        e.backend.get(Hive::Hklm, TEL, "AllowTelemetry"),
        Some(dword(0))
    );
    assert!(tweak_enabled(&e.node, TELEMETRY));
    assert_eq!(journal_row(&e.node, TELEMETRY)["status"], "failed_restore");
    let st = status(&e.node, &e.ops).unwrap();
    assert_eq!(st["running"], false, "{st}");
    // Новый запуск помощника — и откат по журналу.
    e.backend.crash_on_write.store(false, Ordering::SeqCst);
    assert_eq!(start(&e.node, &e.ops).unwrap()["status"], "running");
    assert_eq!(e.launcher.launches.load(Ordering::SeqCst), 2);
    assert_eq!(
        rollback_tweak(&e.node, &e.ops, TELEMETRY, true).unwrap()["status"],
        "rolled_back"
    );
    assert_eq!(
        e.backend.get(Hive::Hklm, TEL, "AllowTelemetry"),
        Some(dword(3))
    );
}

#[test]
fn stop_during_a_long_operation_returns_quickly_and_the_helper_ends_after_it() {
    let e = env_started();
    e.backend
        .set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(3)));
    e.backend.slow_write_ms.store(4000, Ordering::SeqCst);
    let client = e.node.syshelp_helper.current().unwrap();
    let c = Arc::clone(&client);
    let op = std::thread::spawn(move || {
        c.call(
            "registry_set_dword",
            json!({"hive": "HKLM", "path": TEL, "name": "AllowTelemetry", "data": 0}),
        )
    });
    let t0 = Instant::now();
    while e.backend.changes().is_empty() {
        assert!(t0.elapsed() < secs(5), "помощник не начал запись");
        std::thread::sleep(ms(10));
    }
    let t1 = Instant::now();
    let v = stop(&e.node).unwrap();
    let waited = t1.elapsed();
    assert_eq!(v["was_running"], true);
    assert!(
        waited < ms(3800),
        "остановка не ждёт идущую операцию дольше 3 с: {waited:?}"
    );
    assert!(!op.is_finished(), "остановка вернулась раньше операции");
    // Новых операций нет: узел видит помощника остановленным сразу.
    assert!(e.node.syshelp_helper.current().is_none());
    assert!(matches!(
        client.call("ping", json!({})),
        Err(CallError::NotSent(_))
    ));
    // Идущая операция завершилась, сразу после неё помощник получил shutdown.
    let r = op.join().unwrap().unwrap();
    assert_eq!(r["changed"], true);
    assert_eq!(
        e.backend.get(Hive::Hklm, TEL, "AllowTelemetry"),
        Some(dword(0))
    );
    assert_eq!(e.launcher.wait_last(secs(5)), Some(ServeEnd::Shutdown));
}

// ---------------------------------------------------------------------------
// Слот узла: запуск, остановка, простой, понятные причины «недоступно»

#[test]
fn start_never_shows_uac_in_tests_and_reports_every_outcome() {
    let e = env();
    // Узел с правами — помощник не нужен; не Windows — недоступно. Запуска нет.
    e.ops.elevated.store(true, Ordering::SeqCst);
    assert_eq!(start(&e.node, &e.ops).unwrap()["status"], "elevated");
    e.ops.elevated.store(false, Ordering::SeqCst);
    e.ops.not_windows.store(true, Ordering::SeqCst);
    let v = start(&e.node, &e.ops).unwrap();
    assert_eq!(
        (v["status"].as_str(), v["reason"].as_str()),
        (Some("unavailable"), Some("not_windows"))
    );
    assert_eq!(status(&e.node, &e.ops).unwrap()["available"], false);
    e.ops.not_windows.store(false, Ordering::SeqCst);
    assert_eq!(e.launcher.launches.load(Ordering::SeqCst), 0);
    // Без подменённого запуска в тестах — отказ, а не окно UAC.
    let bare = open_node(e._dir.path().join("bare").as_path());
    let v = start(&bare, &e.ops).unwrap();
    assert_eq!(
        (v["status"].as_str(), v["reason"].as_str()),
        (Some("unavailable"), Some("no_test_launcher")),
        "{v}"
    );
    drop(bare);
    // Отказ в окне UAC, сбой запуска, паника посреди запуска.
    let slot = &e.node.syshelp_helper;
    slot.set_test_launcher(Arc::new(CancelLauncher));
    assert_eq!(start(&e.node, &e.ops).unwrap()["status"], "cancelled");
    let st = status(&e.node, &e.ops).unwrap();
    assert_eq!(
        (st["status"].as_str(), st["running"].as_bool()),
        (Some("stopped"), Some(false))
    );
    assert!(
        st["last_error"].as_str().unwrap().contains("отклонён"),
        "{st}"
    );
    slot.set_test_launcher(Arc::new(FailLauncher));
    let v = start(&e.node, &e.ops).unwrap();
    assert_eq!(v["status"], "failed");
    assert!(
        v["message"].as_str().unwrap().contains("файл передачи"),
        "{v}"
    );
    slot.set_test_launcher(Arc::new(PanicLauncher));
    let node = Arc::clone(&e.node);
    let ops = BackendOps::new(Arc::clone(&e.backend));
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| start(&node, &ops))).is_err());
    drop(node);
    let st = status(&e.node, &e.ops).unwrap();
    assert_eq!(
        st["status"], "stopped",
        "слот не остаётся «запускается» после паники: {st}"
    );
    assert!(
        st["last_error"].as_str().unwrap().contains("прерван"),
        "{st}"
    );
    // Обычный запуск; второй — тот же помощник.
    slot.set_test_launcher(e.launcher.clone());
    let v = start(&e.node, &e.ops).unwrap();
    assert_eq!(v["status"], "running", "{v}");
    assert_eq!(v["pid"], HELPER_PID);
    assert!(session_name_ok(v["session"].as_str().unwrap()));
    assert_eq!(v["protocol_version"], PROTOCOL_VERSION);
    assert_eq!(v["idle_timeout_secs"], 60);
    assert_eq!(v["max_session_secs"], MAX_SESSION_SECS);
    assert!(v["expires_in_secs"].as_u64().unwrap() <= 60);
    assert_eq!(v["snapshot_dir"], SNAPSHOT_DIR_SHOWN);
    assert_eq!(start(&e.node, &e.ops).unwrap()["status"], "already_running");
    assert_eq!(
        e.launcher.launches.load(Ordering::SeqCst),
        1,
        "один помощник на узел"
    );
    assert_eq!(
        computer_status(&e.node, &e.ops).unwrap()["helper"]["running"],
        true
    );
}

#[test]
fn start_while_the_uac_prompt_is_open_is_reported_as_starting() {
    let e = env();
    let (entered_tx, entered_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    e.node
        .syshelp_helper
        .set_test_launcher(Arc::new(GateLauncher {
            entered: Mutex::new(entered_tx),
            release: Mutex::new(release_rx),
        }));
    let node = Arc::clone(&e.node);
    let backend = Arc::clone(&e.backend);
    let first = std::thread::spawn(move || start(&node, &BackendOps::new(backend)).unwrap());
    entered_rx.recv_timeout(secs(5)).unwrap();
    assert_eq!(start(&e.node, &e.ops).unwrap()["status"], "starting");
    assert_eq!(stop(&e.node).unwrap()["status"], "starting");
    assert_eq!(status(&e.node, &e.ops).unwrap()["status"], "starting");
    release_tx.send(()).unwrap();
    assert_eq!(first.join().unwrap()["status"], "cancelled");
    assert_eq!(status(&e.node, &e.ops).unwrap()["status"], "stopped");
}

#[test]
fn uac_timeout_has_its_own_status_and_never_says_the_file_is_corrupted() {
    let e = env();
    e.node
        .syshelp_helper
        .set_test_launcher(Arc::new(TimeoutLauncher));
    let v = start(&e.node, &e.ops).unwrap();
    assert_eq!(
        (v["status"].as_str(), v["running"].as_bool()),
        (Some("timeout"), Some(false)),
        "{v}"
    );
    assert!(v["message"].as_str().unwrap().contains("2 минуты"), "{v}");
    let en = v["message_en"].as_str().unwrap();
    assert!(en.contains("2 minutes") && !has_cyrillic(en), "{en}");
    let st = status(&e.node, &e.ops).unwrap();
    assert_eq!(st["status"], "stopped");
    assert!(
        st["last_error"].as_str().unwrap().contains("2 минуты"),
        "{st}"
    );
    // Помощник сам увидел, что окно подтверждено слишком поздно (handoff устарел): не «файл повреждён».
    e.node
        .syshelp_helper
        .set_test_launcher(Arc::new(ExitLauncher(EXIT_HANDOFF_EXPIRED)));
    let v = start(&e.node, &e.ops).unwrap();
    assert_eq!(v["status"], "failed", "{v}");
    let m = v["message"].as_str().unwrap();
    assert!(
        m.contains("слишком поздно") && !m.contains("повреждён"),
        "{m}"
    );
    assert!(!exit_reason(EXIT_HANDOFF_EXPIRED as u32).contains("повреждён"));
    assert_ne!(EXIT_HANDOFF_EXPIRED, EXIT_BAD_HANDOFF);
    assert_eq!(UAC_TIMEOUT, secs(120));
    assert!(
        HANDOFF_MAX_AGE_SECS as u64 > UAC_TIMEOUT.as_secs(),
        "handoff живёт дольше окна UAC"
    );
}

#[test]
fn unprotected_install_is_reported_calmly_and_offers_to_install() {
    let (ru, en) = (INSTALL_NOT_PROTECTED_RU, INSTALL_NOT_PROTECTED_EN);
    assert!(
        ru.contains("Program Files") && ru.contains("Установите программу для всех пользователей"),
        "{ru}"
    );
    assert!(
        en.contains("Program Files")
            && en.contains("Install the program for all users")
            && !has_cyrillic(en),
        "{en}"
    );
    // Только «установите программу»: ни копирования файлов вручную, ни переноса папок.
    for word in ["скопир", "копир", "вручную", "перенес"] {
        assert!(!lower(ru).contains(word), "{word}");
    }
    for word in ["copy", "manual", "move"] {
        assert!(!en.to_lowercase().contains(word), "{word}");
    }
    let e = env();
    for launcher in [
        Arc::new(UnavailableLauncher(UNAVAILABLE_INSTALL)) as Arc<dyn Launcher>,
        Arc::new(ExitLauncher(EXIT_INSTALL_NOT_PROTECTED)),
    ] {
        e.node.syshelp_helper.set_test_launcher(launcher);
        let v = start(&e.node, &e.ops).unwrap();
        assert_eq!(
            (
                v["status"].as_str(),
                v["reason"].as_str(),
                v["running"].as_bool()
            ),
            (Some("unavailable"), Some(UNAVAILABLE_INSTALL), Some(false)),
            "{v}"
        );
        assert_eq!(
            (v["message"].as_str(), v["message_en"].as_str()),
            (Some(ru), Some(en))
        );
        assert_eq!(status(&e.node, &e.ops).unwrap()["last_error"], ru);
    }
    assert!(!exit_reason(EXIT_INSTALL_NOT_PROTECTED as u32).contains("с кодом"));
}

#[test]
fn other_account_is_refused_by_the_helper_and_explained_by_the_node() {
    assert!(check_account(SID, SID).is_ok());
    assert!(check_account(SID, &SID.to_ascii_lowercase()).is_ok());
    let (code, why) = check_account("S-1-5-21-1000-2000-3000-500", SID).unwrap_err();
    assert_eq!(code, EXIT_OTHER_ACCOUNT);
    assert!(why.contains("другая учётная запись"), "{why}");
    assert!(exit_reason(EXIT_OTHER_ACCOUNT as u32).contains("другая учётная запись"));
    assert_eq!(
        exit_unavailable(EXIT_OTHER_ACCOUNT as u32),
        Some(UNAVAILABLE_OTHER_ACCOUNT)
    );
    assert_eq!(
        exit_unavailable(EXIT_INSTALL_NOT_PROTECTED as u32),
        Some(UNAVAILABLE_INSTALL)
    );
    for code in [
        EXIT_OK,
        EXIT_BAD_HANDOFF,
        EXIT_HANDOFF_EXPIRED,
        EXIT_NOT_ELEVATED,
        99,
    ] {
        assert_eq!(exit_unavailable(code as u32), None, "{code}");
    }
    let e = env();
    for launcher in [
        Arc::new(ExitLauncher(EXIT_OTHER_ACCOUNT)) as Arc<dyn Launcher>,
        Arc::new(UnavailableLauncher(UNAVAILABLE_OTHER_ACCOUNT)),
    ] {
        e.node.syshelp_helper.set_test_launcher(launcher);
        let v = start(&e.node, &e.ops).unwrap();
        assert_eq!(
            (v["status"].as_str(), v["reason"].as_str()),
            (Some("unavailable"), Some(UNAVAILABLE_OTHER_ACCOUNT)),
            "{v}"
        );
        assert_eq!(
            (v["message"].as_str(), v["message_en"].as_str()),
            (Some(OTHER_ACCOUNT_RU), Some(OTHER_ACCOUNT_EN))
        );
        assert!(!has_cyrillic(OTHER_ACCOUNT_EN));
        assert_eq!(
            status(&e.node, &e.ops).unwrap()["last_error"],
            OTHER_ACCOUNT_RU
        );
    }
    // Одноразового режима «от имени другого администратора» нет: твики с правами остаются needs_admin.
    assert_eq!(
        apply_tweak(&e.node, &e.ops, TELEMETRY, true, None).unwrap()["status"],
        "needs_admin"
    );
    assert!(e.backend.changes().is_empty());
}

#[test]
fn status_and_english_messages_do_not_leak_user_paths_or_russian() {
    let e = env_started();
    let st = status(&e.node, &e.ops).unwrap();
    let dir = st["snapshot_dir"].as_str().unwrap();
    assert_eq!(dir, SNAPSHOT_DIR_SHOWN);
    assert!(
        !dir.contains("Users")
            && !dir.contains(SID)
            && !dir.contains(e._dir.path().to_str().unwrap()),
        "{dir}"
    );
    assert_eq!(st["max_session_secs"], MAX_SESSION_SECS);
    stop(&e.node).unwrap();
    let cases: Vec<(Arc<dyn Launcher>, &str)> = vec![
        (Arc::new(FailLauncher), "failed"),
        (Arc::new(CancelLauncher), "cancelled"),
        (Arc::new(TimeoutLauncher), "timeout"),
        (
            Arc::new(UnavailableLauncher("no_test_launcher")),
            "unavailable",
        ),
        (
            Arc::new(UnavailableLauncher(UNAVAILABLE_INSTALL)),
            "unavailable",
        ),
        (
            Arc::new(UnavailableLauncher(UNAVAILABLE_OTHER_ACCOUNT)),
            "unavailable",
        ),
        (Arc::new(ExitLauncher(EXIT_PIPE)), "failed"),
    ];
    for (launcher, expect) in cases {
        e.node.syshelp_helper.set_test_launcher(launcher);
        let v = start(&e.node, &e.ops).unwrap();
        assert_eq!(v["status"], expect, "{v}");
        let en = v["message_en"].as_str().unwrap();
        assert!(!en.is_empty() && !has_cyrillic(en), "{v}");
    }
    assert_eq!(FAILED_EN, start(&e.node, &e.ops).unwrap()["message_en"]);
}

#[test]
fn stop_is_idempotent_and_afterwards_admin_tweaks_need_admin_again() {
    let e = env_started();
    let v = stop(&e.node).unwrap();
    assert_eq!(
        (v["status"].as_str(), v["was_running"].as_bool()),
        (Some("stopped"), Some(true))
    );
    assert_eq!(e.launcher.wait_last(secs(5)), Some(ServeEnd::Shutdown));
    assert_eq!(stop(&e.node).unwrap()["was_running"], false);
    let st = status(&e.node, &e.ops).unwrap();
    assert_eq!(st["running"], false);
    assert!(
        st["last_error"].as_str().unwrap().contains("владельцем"),
        "{st}"
    );
    let v = apply_tweak(&e.node, &e.ops, TELEMETRY, true, None).unwrap();
    assert_eq!(
        (v["status"].as_str(), v["applied"].as_bool()),
        (Some("needs_admin"), Some(false))
    );
    assert!(e.backend.changes().is_empty());
}

#[test]
fn idle_helper_ends_and_the_node_sees_it_without_asking() {
    let e = env_idle(ms(300));
    assert_eq!(start(&e.node, &e.ops).unwrap()["status"], "running");
    assert_eq!(e.launcher.wait_last(secs(5)), Some(ServeEnd::Idle));
    let st = status(&e.node, &e.ops).unwrap();
    assert_eq!(
        (st["running"].as_bool(), st["status"].as_str()),
        (Some(false), Some("stopped"))
    );
    assert!(st["last_error"].is_string(), "{st}");
    assert_eq!(
        apply_tweak(&e.node, &e.ops, TELEMETRY, true, None).unwrap()["status"],
        "needs_admin"
    );
}

#[test]
fn closing_the_node_shuts_the_helper_down() {
    let e = env_started();
    let Env {
        node,
        launcher,
        _dir,
        ..
    } = e;
    assert_eq!(Arc::strong_count(&node), 1);
    drop(node);
    assert_eq!(launcher.wait_last(secs(5)), Some(ServeEnd::Shutdown));
    drop(_dir);
}

#[test]
fn startup_cleanup_removes_only_stale_handoff_files() {
    let dir = tempfile::tempdir().unwrap();
    let syshelp = dir.path().join("syshelp");
    std::fs::create_dir_all(&syshelp).unwrap();
    let stale = syshelp.join(format!("helper-{}.json", "0f".repeat(16)));
    let upper = syshelp.join(format!("helper-{}.json", "AB".repeat(16)));
    let other = syshelp.join("other.json");
    let folder = syshelp.join(format!("helper-{}.json", "1e".repeat(16)));
    for f in [&stale, &upper, &other] {
        std::fs::write(f, b"{}").unwrap();
    }
    std::fs::create_dir(&folder).unwrap();
    assert_eq!(startup_cleanup(dir.path()), 1);
    assert!(!stale.exists() && upper.exists() && other.exists() && folder.is_dir());
    assert_eq!(startup_cleanup(dir.path()), 0);
    assert_eq!(startup_cleanup(&dir.path().join("missing")), 0);
    // Узел при открытии (владелец каталога данных) убирает остатки сам.
    std::fs::write(&stale, b"{}").unwrap();
    let node = open_node(dir.path());
    assert!(node.is_owner());
    assert!(
        !stale.exists(),
        "старый handoff-файл удалён при старте узла"
    );
    assert!(upper.exists() && other.exists());
    drop(node);
}

// ---------------------------------------------------------------------------
// Твики через помощника

#[test]
fn hklm_tweak_goes_through_the_helper_with_snapshot_export_and_signed_journal_then_rolls_back_by_snapshot(
) {
    let e = env();
    e.backend
        .set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(3)));
    e.backend.set(Hive::Hklm, TEL, "Other", Some(sz("keep")));
    // Без помощника — как раньше.
    let v = apply_tweak(&e.node, &e.ops, TELEMETRY, true, None).unwrap();
    assert_eq!(v["status"], "needs_admin");
    assert!(e.backend.changes().is_empty());
    assert_eq!(start(&e.node, &e.ops).unwrap()["status"], "running");
    let v = apply_tweak(&e.node, &e.ops, TELEMETRY, true, None).unwrap();
    assert_eq!(
        (
            v["status"].as_str(),
            v["via_helper"].as_bool(),
            v["before"].as_str()
        ),
        (Some("applied"), Some(true), Some("3")),
        "{v}"
    );
    assert_eq!(
        e.backend.get(Hive::Hklm, TEL, "AllowTelemetry"),
        Some(dword(0))
    );
    let snapshot = v["snapshot"].as_str().unwrap().to_string();
    assert_eq!(
        parse_snapshot_rel(&snapshot).map(|(_, _, op)| op),
        Some("registry_set_dword")
    );
    let export = v["export"].as_str().unwrap().to_string();
    let text = utf16_text(&e.store.bytes(&export).unwrap());
    assert!(
        text.contains("\"other\"=\"keep\"") && text.contains("\"allowtelemetry\"=dword:00000003"),
        "ветка выгружена до изменения: {text}"
    );
    // Журнал узла: через помощника, ссылка на снимок, SHA-256 и подпись ключом узла.
    let row = journal_row(&e.node, TELEMETRY);
    assert_eq!(
        (
            row["via"].as_str(),
            row["snapshot_file"].as_str(),
            row["export_file"].as_str()
        ),
        (
            Some("helper"),
            Some(snapshot.as_str()),
            Some(export.as_str())
        )
    );
    let sha = row["snapshot_sha256"].as_str().unwrap().to_string();
    assert_eq!(
        sha,
        crate::crypto::sha256_hex(&e.store.bytes(&snapshot).unwrap())
    );
    assert_eq!(row["before_value"], "dword:3");
    let jid = row["id"].as_i64().unwrap();
    let session = row["session_id"].as_str().unwrap().to_string();
    let sig: Option<String> = e
        .node
        .db
        .lock()
        .unwrap()
        .query_row(
            "SELECT snapshot_sig FROM syshelp_journal WHERE id = ?1",
            rusqlite::params![jid],
            |r| r.get(0),
        )
        .unwrap();
    let sig = sig.expect("подпись");
    let key = e.node.identity().public_key.clone();
    let msg = |jid: i64, via: &str| {
        journal_sig_message(
            jid,
            TELEMETRY,
            &session,
            via,
            Some("dword:3"),
            Some(&snapshot),
            Some(&sha),
        )
    };
    assert!(crate::crypto::verify(&key, &msg(jid, "helper"), &sig));
    // Подпись покрывает номер записи и признак помощника.
    assert!(!crate::crypto::verify(&key, &msg(jid + 1, "helper"), &sig));
    assert!(!crate::crypto::verify(&key, &msg(jid, "node"), &sig));
    // Откат — по снимку: помощник пишет свой снимок со ссылкой на исходный.
    let r = rollback_tweak(&e.node, &e.ops, TELEMETRY, true).unwrap();
    assert_eq!(r["status"], "rolled_back", "{r}");
    assert_eq!(
        e.backend.get(Hive::Hklm, TEL, "AllowTelemetry"),
        Some(dword(3))
    );
    let restore = e
        .store
        .names()
        .into_iter()
        .find(|n| n.ends_with("-restore_snapshot.json"))
        .expect("снимок отката");
    assert_eq!(
        e.store.snapshot(&restore).source.map(|s| s.file),
        Some(snapshot)
    );
    assert!(!tweak_enabled(&e.node, TELEMETRY));
}

#[test]
fn elevated_node_does_not_use_the_helper() {
    let e = env_started();
    e.ops.elevated.store(true, Ordering::SeqCst);
    let v = apply_tweak(&e.node, &e.ops, TELEMETRY, true, None).unwrap();
    assert_eq!(v["status"], "applied");
    assert!(v["via_helper"].is_null(), "{v}");
    assert!(e.store.names().is_empty());
    assert!(journal_row(&e.node, TELEMETRY)["via"].is_null());
}

#[test]
fn before_comes_from_the_helper_even_when_the_node_read_differently() {
    let e = env_started();
    // Реестр: узел прочитал 1, а к моменту записи помощник видит 3 — в журнал идёт 3 (п. G5 ревью).
    e.backend
        .set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(3)));
    *lock(&e.ops.node_view_once) = Some((lower(TEL), lower("AllowTelemetry"), Some(dword(1))));
    let v = apply_tweak(&e.node, &e.ops, TELEMETRY, true, None).unwrap();
    assert_eq!(
        (v["status"].as_str(), v["before"].as_str()),
        (Some("applied"), Some("3")),
        "{v}"
    );
    assert!(
        lock(&e.ops.node_view_once).is_none(),
        "узел прочитал значение"
    );
    assert_eq!(journal_row(&e.node, TELEMETRY)["before_value"], "dword:3");
    assert_eq!(
        rollback_tweak(&e.node, &e.ops, TELEMETRY, true).unwrap()["status"],
        "rolled_back"
    );
    assert_eq!(
        e.backend.get(Hive::Hklm, TEL, "AllowTelemetry"),
        Some(dword(3))
    );
    // Гибернация: узел видит «включена», помощник — «выключена» (изменения нет): «до» — от помощника.
    e.backend.set_hibernate(false);
    *lock(&e.ops.hibernate_view) = Some(true);
    let v = apply_tweak(&e.node, &e.ops, "disable_hibernation", true, None).unwrap();
    assert_eq!(
        (v["status"].as_str(), v["before"].as_str()),
        (Some("applied"), Some("off")),
        "{v}"
    );
    assert_eq!(
        journal_row(&e.node, "disable_hibernation")["before_value"],
        "hibernate:off"
    );
    assert!(
        !e.backend
            .changes()
            .iter()
            .any(|c| c.starts_with("hibernation")),
        "{:?}",
        e.backend.changes()
    );
    // Откат возвращает то, что было на самом деле: гибернация остаётся выключенной.
    *lock(&e.ops.hibernate_view) = None;
    assert_eq!(
        rollback_tweak(&e.node, &e.ops, "disable_hibernation", true).unwrap()["status"],
        "rolled_back"
    );
    assert!(!e.backend.hibernate_enabled().unwrap());
}

#[test]
fn helper_refusal_during_apply_is_422_and_changes_nothing() {
    let e = env_started();
    // Необычное текущее значение (не из списка): помощник отказывает до изменения (п. G8 ревью).
    e.backend
        .set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(7)));
    let err = apply_tweak(&e.node, &e.ops, TELEMETRY, true, None).unwrap_err();
    assert_eq!(
        (err.status, err.code),
        (
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            Some(CODE_NOT_ALLOWED)
        ),
        "{}",
        err.message
    );
    assert!(
        err.message.contains("необычное значение"),
        "{}",
        err.message
    );
    assert_eq!(
        e.backend.get(Hive::Hklm, TEL, "AllowTelemetry"),
        Some(dword(7))
    );
    assert!(e.backend.changes().is_empty());
    assert!(!tweak_enabled(&e.node, TELEMETRY));
    let items = journal(&e.node, 50).unwrap()["items"]
        .as_array()
        .unwrap()
        .clone();
    assert!(
        items.iter().all(|i| i["tweak_id"] != TELEMETRY),
        "запись «применено» убрана: {items:?}"
    );
    assert!(
        !e.store
            .names()
            .iter()
            .any(|n| n.ends_with("-registry_set_dword.json")),
        "снимка изменения нет"
    );
    // В пакете — тот же отказ с причиной not_allowed и английским текстом.
    let v = apply_package_ids(&e.node, &e.ops, &[TELEMETRY], true).unwrap();
    assert_eq!(
        (v["status"].as_str(), v["failed"][0]["reason"].as_str()),
        (Some("failed"), Some(CODE_NOT_ALLOWED)),
        "{v}"
    );
    assert_eq!(v["failed"][0]["message_en"], NOT_ALLOWED_EN);
    // Служба из списка оказалась драйвером: помощник сам отвечает protected_target.
    e.backend
        .add_service("DiagTrack", ServiceStart::Auto, true, true);
    let err = apply_tweak(&e.node, &e.ops, "disable_diagtrack", true, None).unwrap_err();
    assert_eq!(
        (err.status, err.code),
        (
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            Some(PROTECTED_TARGET_CODE)
        ),
        "{}",
        err.message
    );
    assert!(e.backend.changes().is_empty());
    assert!(!tweak_enabled(&e.node, "disable_diagtrack"));
}

#[test]
fn rollback_refuses_a_tampered_snapshot_or_journal_and_changes_nothing() {
    for what in [
        "bytes",
        "before",
        "sha",
        "sig",
        "file",
        "sig_null",
        "strip_via_and_sig",
        "only_via_left",
    ] {
        let e = env_started();
        e.backend
            .set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(3)));
        assert_eq!(
            apply_tweak(&e.node, &e.ops, TELEMETRY, true, None).unwrap()["status"],
            "applied"
        );
        let row = journal_row(&e.node, TELEMETRY);
        let jid = row["id"].as_i64().unwrap();
        let file = row["snapshot_file"].as_str().unwrap().to_string();
        let mut forged: Snapshot = e.store.snapshot(&file);
        forged.before = Some("dword:1".into());
        let forged_bytes = serde_json::to_vec_pretty(&forged).unwrap();
        let other_file = snapshot_rel(&forged.session, 99, "registry_set_dword");
        let set = |column: &str, value: Option<String>| {
            sql(
                &e.node,
                &format!("UPDATE syshelp_journal SET {column} = ?1 WHERE id = ?2"),
                value,
                jid,
            )
        };
        match what {
            "bytes" => e.store.put(&file, forged_bytes, true),
            "before" => set("before_value", Some("dword:1".into())),
            "sha" => {
                let sha = crate::crypto::sha256_hex(&forged_bytes);
                e.store.put(&file, forged_bytes, true);
                set("snapshot_sha256", Some(sha));
            }
            "sig" => set("snapshot_sig", Some(crate::crypto::b64_encode(&[0u8; 64]))),
            "file" => {
                e.store.put(&other_file, forged_bytes, true);
                set("snapshot_file", Some(other_file.clone()));
            }
            // Запись с признаками помощника без подписи — подпись обязательна (п. G4 ревью).
            "sig_null" => set("snapshot_sig", None),
            "strip_via_and_sig" => {
                set("via", None);
                set("snapshot_sig", None);
            }
            _ => {
                set("snapshot_file", None);
                set("snapshot_sha256", None);
                set("snapshot_sig", None);
            }
        }
        let changes = e.backend.changes().len();
        let err: AppError = rollback_tweak(&e.node, &e.ops, TELEMETRY, true).unwrap_err();
        assert_eq!(
            err.status,
            axum::http::StatusCode::CONFLICT,
            "{what}: {}",
            err.message
        );
        assert!(
            err.message.contains("изменены после применения"),
            "{what}: {}",
            err.message
        );
        assert_eq!(
            e.backend.get(Hive::Hklm, TEL, "AllowTelemetry"),
            Some(dword(0)),
            "{what}"
        );
        assert_eq!(e.backend.changes().len(), changes, "{what}");
        assert!(tweak_enabled(&e.node, TELEMETRY), "{what}");
    }
}

#[test]
fn unsigned_journal_rows_are_limited_by_type_and_allow_list() {
    let e = env_started();
    e.backend
        .set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(3)));
    // Узел с правами применил сам: запись журнала без признаков помощника и без подписи.
    e.ops.elevated.store(true, Ordering::SeqCst);
    let v = apply_tweak(&e.node, &e.ops, TELEMETRY, true, None).unwrap();
    assert!(v["via_helper"].is_null(), "{v}");
    e.ops.elevated.store(false, Ordering::SeqCst);
    let jid = journal_row(&e.node, TELEMETRY)["id"].as_i64().unwrap();
    let set_before = |before: &str| {
        sql(
            &e.node,
            "UPDATE syshelp_journal SET before_value = ?1 WHERE id = ?2",
            Some(before.to_string()),
            jid,
        )
    };
    // «До» не того типа, что у твика, — 409 без изменений.
    set_before("sz:1");
    let err = rollback_tweak(&e.node, &e.ops, TELEMETRY, true).unwrap_err();
    assert_eq!(
        err.status,
        axum::http::StatusCode::CONFLICT,
        "{}",
        err.message
    );
    // «До» вне списка помощника — 422 not_allowed: помощник такое не записывает.
    set_before("dword:7");
    let err = rollback_tweak(&e.node, &e.ops, TELEMETRY, true).unwrap_err();
    assert_eq!(
        (err.status, err.code),
        (
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            Some(CODE_NOT_ALLOWED)
        ),
        "{}",
        err.message
    );
    assert_eq!(
        e.backend.get(Hive::Hklm, TEL, "AllowTelemetry"),
        Some(dword(0))
    );
    assert!(tweak_enabled(&e.node, TELEMETRY));
    // Обычное «до» из списка — откат через помощника по журналу.
    set_before("dword:3");
    assert_eq!(
        rollback_tweak(&e.node, &e.ops, TELEMETRY, true).unwrap()["status"],
        "rolled_back"
    );
    assert_eq!(
        e.backend.get(Hive::Hklm, TEL, "AllowTelemetry"),
        Some(dword(3))
    );
}

#[test]
fn attach_to_journal_reports_a_missing_row() {
    let e = env_started();
    let client = e.node.syshelp_helper.current().unwrap();
    let hops = HelperOps::new(&e.ops, client);
    let t = find_tweak(TELEMETRY).unwrap();
    let err = attach_to_journal(&e.node, &hops, 999_999, t, "s1-00000000", &None).unwrap_err();
    assert!(err.contains("не найдена"), "{err}");
}

#[test]
fn deleted_snapshot_falls_back_to_the_signed_journal_within_the_allow_list() {
    let e = env_started();
    e.backend
        .set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(3)));
    apply_tweak(&e.node, &e.ops, TELEMETRY, true, None).unwrap();
    e.store.remove(
        journal_row(&e.node, TELEMETRY)["snapshot_file"]
            .as_str()
            .unwrap(),
    );
    assert_eq!(
        rollback_tweak(&e.node, &e.ops, TELEMETRY, true).unwrap()["status"],
        "rolled_back"
    );
    assert_eq!(
        e.backend.get(Hive::Hklm, TEL, "AllowTelemetry"),
        Some(dword(3))
    );
    // Политики не было: откат по журналу удаляет её.
    let id = "disable_delivery_optimization";
    apply_tweak(&e.node, &e.ops, id, true, None).unwrap();
    assert_eq!(
        e.backend.get(Hive::Hklm, DO, "DODownloadMode"),
        Some(dword(0))
    );
    e.store
        .remove(journal_row(&e.node, id)["snapshot_file"].as_str().unwrap());
    assert_eq!(
        rollback_tweak(&e.node, &e.ops, id, true).unwrap()["status"],
        "rolled_back"
    );
    assert_eq!(e.backend.get(Hive::Hklm, DO, "DODownloadMode"), None);
}

#[test]
fn rollback_after_restart_refuses_a_snapshot_from_a_tampered_folder() {
    let e = env_started();
    e.backend
        .set(Hive::Hklm, TEL, "AllowTelemetry", Some(dword(3)));
    // Папка страховки подменена: новые файлы — «не от Администраторов».
    e.store.unprivileged.store(true, Ordering::SeqCst);
    assert_eq!(
        apply_tweak(&e.node, &e.ops, TELEMETRY, true, None).unwrap()["status"],
        "applied"
    );
    // После перезапуска помощника такому снимку доверия нет (он мог быть записан кем угодно).
    stop(&e.node).unwrap();
    assert_eq!(start(&e.node, &e.ops).unwrap()["status"], "running");
    let changes = e.backend.changes().len();
    let err = rollback_tweak(&e.node, &e.ops, TELEMETRY, true).unwrap_err();
    assert_eq!(
        err.status,
        axum::http::StatusCode::CONFLICT,
        "{}",
        err.message
    );
    assert!(
        err.message.contains("изменены после применения"),
        "{}",
        err.message
    );
    assert_eq!(
        e.backend.get(Hive::Hklm, TEL, "AllowTelemetry"),
        Some(dword(0))
    );
    assert_eq!(e.backend.changes().len(), changes);
    assert!(tweak_enabled(&e.node, TELEMETRY));
}

#[test]
fn package_preview_and_session_rollback_with_the_helper() {
    let e = env();
    let hkcu = tweak(
        "hlp_pkg_hkcu",
        TweakKind::Registry {
            hive: "HKCU",
            path: r"Software\DppTest\Pkg",
            name: "A",
            kind: RegKind::Dword,
            on: "1",
        },
    );
    let other = hklm("hlp_pkg_other", r"SOFTWARE\Policies\DppTest\Pkg", "B", "1");
    let ids = [hkcu.id, "disable_cortana_policy", other.id];
    let p = preview_package_ids(&e.node, &e.ops, &ids).unwrap();
    assert_eq!(
        (
            p["needs_admin"].as_bool(),
            p["needs_admin_count"].as_u64(),
            p["helper_running"].as_bool()
        ),
        (Some(true), Some(2), Some(false))
    );
    assert_eq!(
        preview_tweak(&e.node, &e.ops, "disable_cortana_policy").unwrap()["status"],
        "needs_admin"
    );
    assert_eq!(start(&e.node, &e.ops).unwrap()["status"], "running");
    // С помощником остаётся только твик не из его списка.
    let p = preview_package_ids(&e.node, &e.ops, &ids).unwrap();
    assert_eq!(
        (
            p["needs_admin"].as_bool(),
            p["needs_admin_count"].as_u64(),
            p["helper_running"].as_bool()
        ),
        (Some(true), Some(1), Some(true)),
        "{p}"
    );
    let one = preview_tweak(&e.node, &e.ops, "disable_cortana_policy").unwrap();
    assert_eq!(
        (
            one["status"].as_str(),
            one["can_apply"].as_bool(),
            one["via_helper"].as_bool()
        ),
        (Some("preview"), Some(true), Some(true))
    );
    assert!(one["message"].is_null());
    let no = preview_tweak(&e.node, &e.ops, other.id).unwrap();
    assert_eq!(
        (no["status"].as_str(), no["via_helper"].as_bool()),
        (Some("needs_admin"), Some(false))
    );
    assert!(
        e.backend.changes().is_empty() && e.store.names().is_empty(),
        "предпросмотр ничего не меняет"
    );
    let v = apply_package_ids(&e.node, &e.ops, &ids, true).unwrap();
    assert_eq!(
        (
            v["status"].as_str(),
            v["needs_admin"].as_bool(),
            v["helper_running"].as_bool()
        ),
        (Some("partial"), Some(true), Some(true)),
        "{v}"
    );
    assert!(v["applied"][0]["via_helper"].is_null(), "HKCU — сам узел");
    assert_eq!(v["applied"][1]["via_helper"], true);
    assert_eq!(
        (
            v["failed"][0]["tweak_id"].as_str(),
            v["failed"][0]["reason"].as_str()
        ),
        (Some(other.id), Some("needs_admin"))
    );
    assert_eq!(
        e.backend.get(Hive::Hkcu, r"Software\DppTest\Pkg", "A"),
        Some(dword(1))
    );
    assert_eq!(
        e.backend.get(Hive::Hklm, SEARCH, "AllowCortana"),
        Some(dword(0))
    );
    assert_eq!(
        e.backend
            .get(Hive::Hklm, r"SOFTWARE\Policies\DppTest\Pkg", "B"),
        None
    );
    // HKCU узел пишет сам: снимок помощника есть только у политики Cortana.
    let snaps: Vec<String> = e
        .store
        .names()
        .into_iter()
        .filter(|n| parse_snapshot_rel(n).is_some())
        .collect();
    assert_eq!(snaps.len(), 1, "{snaps:?}");
    let session = v["session_id"].as_str().unwrap().to_string();
    let r = rollback_session(&e.node, &e.ops, &session, true).unwrap();
    assert_eq!(r["status"], "rolled_back", "{r}");
    assert_eq!(
        e.backend.get(Hive::Hkcu, r"Software\DppTest\Pkg", "A"),
        None
    );
    assert_eq!(e.backend.get(Hive::Hklm, SEARCH, "AllowCortana"), None);
}

#[test]
fn node_side_filter_runs_before_the_helper_and_the_helper_runs_only_mapped_commands() {
    let e = env_started();
    let client = e.node.syshelp_helper.current().unwrap();
    let hops = HelperOps::new(&e.ops, Arc::clone(&client));
    let lsa = r"SYSTEM\CurrentControlSet\Control\Lsa";
    assert_eq!(
        hops.write_registry("HKLM", lsa, "RunAsPPL", Some(&dword(0)))
            .unwrap_err(),
        PROTECTED_TARGET_RU
    );
    assert_eq!(
        hops.run_command(&["cmd.exe", "/c", "whoami"]).unwrap_err(),
        PROTECTED_TARGET_RU
    );
    assert_eq!(
        hops.run_command(&["sc.exe", "config", "WinDefend", "start=", "disabled"])
            .unwrap_err(),
        PROTECTED_TARGET_RU
    );
    // Разрешённое allow-list блока 4, но не нужное помощнику, он не выполняет.
    assert!(hops
        .run_command(&[
            "reg.exe",
            "add",
            r"HKLM\SOFTWARE\Policies\DppTest",
            "/v",
            "x",
            "/t",
            "REG_DWORD",
            "/d",
            "1",
            "/f"
        ])
        .is_err());
    assert!(hops.run_command(&["whoami.exe", "/groups"]).is_err());
    assert!(hops
        .write_registry("HKU", r"S-1-5-18\Software", "x", Some(&dword(1)))
        .is_err());
    assert!(e.backend.changes().is_empty() && e.store.names().is_empty());
    // Причина шага — первый отказ по правилам: здесь защищённая цель.
    assert!(matches!(hops.refusal_fail(), Some(StepFail::Protected)));
    // Цель не из списка помощника: узел передаёт, помощник отказывает сам; отказ — причина шага (not_allowed).
    let step = HelperOps::new(&e.ops, Arc::clone(&client));
    assert_eq!(
        step.write_registry(
            "HKLM",
            r"SOFTWARE\Policies\DppTest",
            "Flag",
            Some(&dword(1))
        )
        .unwrap_err(),
        TARGET_NOT_ALLOWED_RU
    );
    assert!(
        matches!(step.refusal_fail(), Some(StepFail::NotAllowed(m)) if m == TARGET_NOT_ALLOWED_RU)
    );
    assert_eq!(step.changes(), 0);
    assert!(
        step.first_export().is_none(),
        "ветку не из списка помощник не выгружает"
    );
    // Настройки пользователя (HKCU) узел пишет сам: без помощника и без снимка.
    let mine = r"Software\DppTest\NodeWrites";
    hops.write_registry("HKCU", mine, "Flag", Some(&dword(1)))
        .unwrap();
    assert_eq!(e.backend.get(Hive::Hkcu, mine, "Flag"), Some(dword(1)));
    assert!(e.store.names().is_empty(), "{:?}", e.store.names());
    assert!(hops.first_snapshot().is_none() && hops.changes() == 0);
    // Даже если узел пропустит, помощник проверяет сам.
    let err = client
        .call(
            "registry_set_dword",
            json!({"hive": "HKLM", "path": lsa, "name": "RunAsPPL", "data": 0}),
        )
        .unwrap_err();
    assert!(
        matches!(&err, CallError::Remote { code, .. } if code == PROTECTED_TARGET_CODE),
        "{err:?}"
    );
    assert_eq!(call_error_text(&err), PROTECTED_TARGET_RU);
    assert_eq!(
        e.backend.changes(),
        vec![format!(r"write HKCU\{mine}\Flag=dword:1")]
    );
}

#[tokio::test]
async fn helper_routes_are_adult_only_status_has_a_stable_shape_and_stop_is_idempotent() {
    use tower::ServiceExt;
    let e = env();
    let router = crate::api::local_router(Arc::clone(&e.node));
    let token = e.node.local_token.clone();
    let request = |method: &str, path: &str| {
        axum::http::Request::builder()
            .method(method)
            .uri(path)
            .header("x-dpp-token", token.as_str())
            .header("content-type", "application/json")
            .body(axum::body::Body::from("{}"))
            .unwrap()
    };
    let call = |req: axum::http::Request<axum::body::Body>| {
        let router = router.clone();
        async move {
            let res = router.oneshot(req).await.unwrap();
            let status = res.status();
            let body = axum::body::to_bytes(res.into_body(), usize::MAX)
                .await
                .unwrap();
            (status, serde_json::from_slice::<Value>(&body).unwrap())
        }
    };
    let (code, v) = call(request("GET", "/api/syshelp/helper/status")).await;
    assert_eq!(code, axum::http::StatusCode::OK, "{v}");
    for key in [
        "available",
        "running",
        "status",
        "elevated_node",
        "protocol_version",
        "pid",
        "session",
        "started_at",
        "idle_timeout_secs",
        "max_session_secs",
        "expires_in_secs",
        "last_error",
        "snapshot_dir",
    ] {
        assert!(v.get(key).is_some(), "нет поля {key}: {v}");
    }
    assert_eq!(
        (v["running"].as_bool(), v["status"].as_str()),
        (Some(false), Some("stopped"))
    );
    for _ in 0..2 {
        let (code, v) = call(request("POST", "/api/syshelp/helper/stop")).await;
        assert_eq!(code, axum::http::StatusCode::OK);
        assert_eq!(
            (v["status"].as_str(), v["was_running"].as_bool()),
            (Some("stopped"), Some(false))
        );
    }
    // Запуск через маршрут: настоящий WindowsOps, но в тестах окна UAC нет никогда (подменённый запуск в потоке).
    let (code, v) = call(request("POST", "/api/syshelp/helper/start")).await;
    assert_eq!(code, axum::http::StatusCode::OK, "{v}");
    let started = v["status"] == "running";
    assert!(
        started || ["elevated", "unavailable"].contains(&v["status"].as_str().unwrap()),
        "{v}"
    );
    if started {
        let (_, st) = call(request("GET", "/api/syshelp/helper/status")).await;
        assert_eq!(st["running"], true);
        let (_, stopped) = call(request("POST", "/api/syshelp/helper/stop")).await;
        assert_eq!(stopped["was_running"], true);
    }
    assert_eq!(
        e.launcher.launches.load(Ordering::SeqCst),
        usize::from(started)
    );
    set_child(&e.node);
    for (method, path) in [
        ("POST", "/api/syshelp/helper/start"),
        ("GET", "/api/syshelp/helper/status"),
        ("POST", "/api/syshelp/helper/stop"),
    ] {
        let (code, v) = call(request(method, path)).await;
        assert_eq!(code, axum::http::StatusCode::FORBIDDEN, "{path}: {v}");
    }
    assert_eq!(
        e.launcher.launches.load(Ordering::SeqCst),
        usize::from(started),
        "ребёнок помощника не запускает"
    );
    assert!(
        start(&e.node, &e.ops).is_err()
            && status(&e.node, &e.ops).is_err()
            && stop(&e.node).is_err()
    );
}

// ---------------------------------------------------------------------------
// Защита установки (п. B ревью): правила ACL на подменённых дескрипторах

fn ace(kind: AceKind, inherit_only: bool, mask: u32, sid: &str) -> AceView {
    AceView {
        kind,
        inherit_only,
        mask,
        sid: sid.to_string(),
    }
}

#[test]
fn install_chain_lists_the_folders_above_the_exe_with_their_roles() {
    let (exe, chain) = install_chain(r"\\?\C:\Program Files\MultiStation\dpp.exe").unwrap();
    assert_eq!(exe, r"C:\Program Files\MultiStation\dpp.exe");
    assert_eq!(
        chain,
        vec![
            (
                r"C:\Program Files\MultiStation".to_string(),
                InstallRole::AppDir
            ),
            (r"C:\Program Files".to_string(), InstallRole::Ancestor),
            (r"C:\".to_string(), InstallRole::Root),
        ]
    );
    let (_, chain) = install_chain(r"D:\Apps\dpp.exe").unwrap();
    assert_eq!(
        chain,
        vec![
            (r"D:\Apps".to_string(), InstallRole::AppDir),
            (r"D:\".to_string(), InstallRole::Root)
        ]
    );
    for bad in [
        r"C:\dpp.exe",
        r"\\server\share\MultiStation\dpp.exe",
        r"\\?\UNC\server\share\MultiStation\dpp.exe",
        r"\\.\pipe\x\dpp.exe",
        r"C:\Program Files\..\dpp.exe",
        r"C:\Program Files\.\dpp.exe",
        r"C:\Program Files\\dpp.exe",
        r"C:Program Files\dpp.exe",
        r"C:\",
        "",
    ] {
        assert!(install_chain(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn install_acl_rules_on_mock_descriptors() {
    use InstallRole::{Ancestor, AppDir, Exe, Root};
    let user = SID;
    let (au, users, creator_owner) = ("S-1-5-11", "S-1-5-32-545", "S-1-3-0");
    let read_exec = 0x0012_00a9;
    // Program Files: владелец TrustedInstaller, пользователям чтение и запуск, CREATOR OWNER — только наследование.
    let program_files = vec![
        ace(AceKind::Allow, false, 0x001f_01ff, SID_TRUSTED_INSTALLER),
        ace(AceKind::Allow, false, 0x0013_01bf, SID_SYSTEM),
        ace(AceKind::Allow, false, 0x0013_01bf, SID_ADMINS),
        ace(AceKind::Allow, false, read_exec, users),
        ace(AceKind::Allow, true, 0x1000_0000, creator_owner),
    ];
    for role in [Exe, AppDir, Ancestor, Root] {
        assert!(
            install_object_protected(SID_TRUSTED_INSTALLER, Some(&program_files), role),
            "{role:?}"
        );
    }
    // Владелец — пользователь (может сменить права), нет DACL (доступ у всех), запись другого типа — не защищено.
    assert!(!install_object_protected(
        user,
        Some(&program_files),
        AppDir
    ));
    assert!(!install_object_protected(SID_ADMINS, None, Exe));
    assert!(!install_object_protected(
        SID_ADMINS,
        Some(&[ace(AceKind::Other, false, read_exec, user)]),
        Exe
    ));
    // Запрещающие записи и записи «только для наследования» к правам объекта не добавляют.
    assert!(install_object_protected(
        SID_ADMINS,
        Some(&[
            ace(AceKind::Deny, false, 0x001f_01ff, user),
            ace(AceKind::Allow, true, 0x001f_01ff, user)
        ]),
        AppDir
    ));
    // Создать файл (DLL) в папке программы — нельзя; в папке выше — можно (путь к программе так не подменить).
    let add_file = [ace(AceKind::Allow, false, read_exec | 0x2, au)];
    assert!(!install_object_protected(
        SID_ADMINS,
        Some(&add_file),
        AppDir
    ));
    assert!(install_object_protected(
        SID_ADMINS,
        Some(&add_file),
        Ancestor
    ));
    // DELETE: на корне диска не опасно (его не удалить и не переименовать), на папке выше и на exe — опасно.
    let delete = [ace(AceKind::Allow, false, read_exec | 0x0001_0000, au)];
    assert!(install_object_protected(SID_SYSTEM, Some(&delete), Root));
    assert!(!install_object_protected(
        SID_SYSTEM,
        Some(&delete),
        Ancestor
    ));
    assert!(!install_object_protected(SID_SYSTEM, Some(&delete), Exe));
    // Удаление вложенного (FILE_DELETE_CHILD) и смена прав — нельзя нигде.
    for role in [AppDir, Ancestor, Root] {
        assert!(
            !install_object_protected(
                SID_SYSTEM,
                Some(&[ace(AceKind::Allow, false, read_exec | 0x40, au)]),
                role
            ),
            "{role:?}"
        );
    }
    for role in [Exe, AppDir, Ancestor, Root] {
        assert!(
            !install_object_protected(
                SID_ADMINS,
                Some(&[ace(AceKind::Allow, false, 0x0004_0000, user)]),
                role
            ),
            "{role:?}"
        );
    }
    // Файл программы: запись данных, дописывание, атрибуты, GENERIC_WRITE/ALL, MAXIMUM_ALLOWED — нельзя.
    for mask in [
        0x2u32,
        0x4,
        0x10,
        0x100,
        0x4000_0000,
        0x1000_0000,
        0x0200_0000,
        0x0008_0000,
    ] {
        assert!(
            !install_object_protected(
                SID_ADMINS,
                Some(&[ace(AceKind::Allow, false, read_exec | mask, user)]),
                Exe
            ),
            "{mask:#x}"
        );
    }
    // Доверенным можно всё; SID сравнивается без учёта регистра.
    assert!(install_object_protected(
        "s-1-5-32-544",
        Some(&[ace(AceKind::Allow, false, 0x1000_0000, "s-1-5-18")]),
        Exe
    ));
    // Хранилище страховки: владелец и запись — только Администраторы и SYSTEM (TrustedInstaller — нет).
    assert!(store_object_trusted(
        SID_ADMINS,
        Some(&[ace(AceKind::Allow, false, 0x0012_0089, user)])
    ));
    assert!(!store_object_trusted(SID_TRUSTED_INSTALLER, Some(&[])));
    assert!(
        !store_object_trusted(
            SID_ADMINS,
            Some(&[ace(AceKind::Allow, false, 0x0013_0089, user)])
        ),
        "пользователь может удалить снимок"
    );
    assert!(!store_object_trusted(SID_ADMINS, None));
}

// ---------------------------------------------------------------------------
// handoff, значения реестра, мелочи

fn handoff_ok(now: i64) -> Handoff {
    Handoff {
        v: PROTOCOL_VERSION,
        pipe: format!(r"\\.\pipe\dpp-syshelp-{}", "a1".repeat(16)),
        secret: crate::crypto::b64url_encode(&[5u8; 32]),
        node_pid: NODE_PID,
        node_started: NODE_STARTED,
        user_sid: SID.to_string(),
        created_at: now,
    }
}

#[test]
fn handoff_fields_are_validated() {
    let now = 1_800_000_000;
    assert_eq!(handoff_ok(now).validate(now).unwrap(), vec![5u8; 32]);
    // Часы чуть расходятся; окно UAC подтверждено почти в последний момент — ещё можно.
    let mut h = handoff_ok(now);
    h.created_at += HANDOFF_CLOCK_SKEW_SECS;
    assert!(h.validate(now).is_ok());
    let mut h = handoff_ok(now);
    h.created_at -= HANDOFF_MAX_AGE_SECS;
    assert!(h.validate(now).is_ok());
    let bad: Vec<(&str, EditHandoff, i32)> = vec![
        (
            "версия",
            Box::new(|h: &mut Handoff| h.v = 2),
            EXIT_BAD_HANDOFF,
        ),
        (
            "канал без префикса",
            Box::new(|h: &mut Handoff| h.pipe = r"\\.\pipe\other".into()),
            EXIT_BAD_HANDOFF,
        ),
        (
            "канал в верхнем регистре",
            Box::new(|h: &mut Handoff| {
                h.pipe = format!(r"\\.\pipe\dpp-syshelp-{}", "A1".repeat(16))
            }),
            EXIT_BAD_HANDOFF,
        ),
        (
            "удалённый канал",
            Box::new(|h: &mut Handoff| {
                h.pipe = format!(r"\\server\pipe\dpp-syshelp-{}", "a1".repeat(16))
            }),
            EXIT_BAD_HANDOFF,
        ),
        (
            "PID 0",
            Box::new(|h: &mut Handoff| h.node_pid = 0),
            EXIT_BAD_HANDOFF,
        ),
        (
            "время запуска узла 0",
            Box::new(|h: &mut Handoff| h.node_started = 0),
            EXIT_BAD_HANDOFF,
        ),
        (
            "SID",
            Box::new(|h: &mut Handoff| h.user_sid = "S-1-5-x".into()),
            EXIT_BAD_HANDOFF,
        ),
        (
            "SID пустой",
            Box::new(|h: &mut Handoff| h.user_sid = String::new()),
            EXIT_BAD_HANDOFF,
        ),
        // Окно UAC подтверждено слишком поздно — отдельный код, не «файл повреждён».
        (
            "устарел",
            Box::new(|h: &mut Handoff| h.created_at -= HANDOFF_MAX_AGE_SECS + 1),
            EXIT_HANDOFF_EXPIRED,
        ),
        (
            "из будущего",
            Box::new(|h: &mut Handoff| h.created_at += HANDOFF_CLOCK_SKEW_SECS + 1),
            EXIT_BAD_HANDOFF,
        ),
        (
            "секрет короткий",
            Box::new(|h: &mut Handoff| h.secret = crate::crypto::b64url_encode(&[5u8; 16])),
            EXIT_BAD_HANDOFF,
        ),
        (
            "секрет не base64",
            Box::new(|h: &mut Handoff| h.secret = "***".into()),
            EXIT_BAD_HANDOFF,
        ),
    ];
    for (what, edit, code) in bad {
        let mut h = handoff_ok(now);
        edit(&mut h);
        assert_eq!(h.validate(now).err().map(|(c, _)| c), Some(code), "{what}");
    }
    // Сроки сеанса и прочие лишние поля из handoff-файла не принимаются: его пишет процесс пользователя.
    for (key, val) in [
        ("idle_secs", json!(5)),
        ("max_session_secs", json!(999_999)),
        ("run", json!("cmd.exe")),
    ] {
        let mut v = serde_json::to_value(handoff_ok(now)).unwrap();
        v[key] = val;
        assert!(serde_json::from_value::<Handoff>(v).is_err(), "{key}");
    }
    assert!(sid_text_ok(SID) && !sid_text_ok("S-1-5-21-") && !sid_text_ok("S-1-5-21-12345678901"));
}

#[test]
fn handoff_path_must_be_the_expected_file_in_syshelp() {
    let dir = std::env::temp_dir().join("dpp-data").join("syshelp");
    let name = format!("helper-{}.json", "0f".repeat(16));
    check_handoff_path(&dir.join(&name)).unwrap();
    assert!(check_handoff_path(&dir.join("helper-x.json")).is_err());
    assert!(check_handoff_path(&dir.join(format!("helper-{}.json", "0F".repeat(16)))).is_err());
    assert!(
        check_handoff_path(&std::env::temp_dir().join("other").join(&name)).is_err(),
        "не в папке syshelp"
    );
    assert!(check_handoff_path(&dir.join("..").join("syshelp").join(&name)).is_err());
    assert!(
        check_handoff_path(Path::new(&format!("syshelp/{name}"))).is_err(),
        "относительный путь"
    );
    #[cfg(windows)]
    {
        assert!(
            check_handoff_path(Path::new(&format!(r"\\server\share\syshelp\{name}"))).is_err(),
            "сетевой путь"
        );
        assert!(
            check_handoff_path(Path::new(&format!(r"\\?\UNC\server\share\syshelp\{name}")))
                .is_err(),
            "сетевой путь \\\\?\\UNC"
        );
        assert!(
            check_handoff_path(Path::new(&format!(r"\\.\pipe\syshelp\{name}"))).is_err(),
            "устройство"
        );
        assert!(check_handoff_path(Path::new(&format!(r"\\?\C:\data\syshelp\{name}"))).is_ok());
        assert!(check_handoff_path(Path::new(&format!(r"C:\data\syshelp\{name}"))).is_ok());
    }
}

#[test]
fn registry_values_roundtrip_and_reg_text_escapes() {
    for v in [
        dword(0),
        dword(u32::MAX),
        RegValue::new(RegKind::Qword, "18446744073709551615"),
        sz(r#"a "b" c\d"#),
        sz(""),
        RegValue::new(RegKind::ExpandSz, r"%SystemRoot%\x"),
        RegValue::new(RegKind::MultiSz, r"a\0b"),
        RegValue::new(RegKind::Binary, "0A0BFF"),
    ] {
        let (ty, bytes) = reg_value_raw(&v).unwrap();
        assert_eq!(raw_to_reg_value(ty, &bytes).unwrap(), v, "{v:?}");
    }
    assert!(raw_to_reg_value(REG_DWORD_T, &[1, 2, 3]).is_err());
    assert!(raw_to_reg_value(REG_SZ_T, &[0x41, 0]).is_ok());
    assert!(
        raw_to_reg_value(REG_SZ_T, &[0x41]).is_err(),
        "нечётная длина"
    );
    assert!(
        raw_to_reg_value(REG_SZ_T, &[0x41, 0, 0, 0, 0x42, 0, 0, 0]).is_err(),
        "нулевой символ внутри"
    );
    assert!(
        raw_to_reg_value(REG_LINK_T, &[0x41, 0]).is_err(),
        "ссылки не трогаем"
    );
    assert!(raw_to_reg_value(0, &[]).is_err());
    assert_eq!(
        reg_value_line("N", Some((REG_DWORD_T, &7u32.to_le_bytes()))),
        "\"N\"=dword:00000007\r\n"
    );
    assert_eq!(reg_value_line("a\"b\\", None), "\"a\\\"b\\\\\"=-\r\n");
    let (ty, bytes) = reg_value_raw(&sz(r#"q"\"#)).unwrap();
    assert_eq!(
        reg_value_line("S", Some((ty, &bytes))),
        "\"S\"=\"q\\\"\\\\\"\r\n"
    );
    let ctrl: Vec<u8> = "a\nb\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert!(
        reg_value_line("C", Some((REG_SZ_T, &ctrl))).starts_with("\"C\"=hex(1):"),
        "управляющие символы — в hex"
    );
    let long = reg_value_line("B", Some((REG_BINARY_T, &[0xAB; 60])));
    assert!(
        long.contains("\\\r\n  ") && long.ends_with("ab\r\n"),
        "{long}"
    );
    let frag = reg_fragment(Hive::Hklm, r"SOFTWARE\X", "V", None);
    assert_eq!(
        frag,
        format!("{REG_FILE_HEADER}\r\n[HKEY_LOCAL_MACHINE\\SOFTWARE\\X]\r\n\"V\"=-\r\n\r\n")
    );
}

#[test]
fn exit_codes_and_journal_signature_message_are_unambiguous() {
    let codes = [
        EXIT_OK,
        EXIT_WRONG_PEER,
        EXIT_BAD_HELLO,
        EXIT_PROTOCOL,
        EXIT_BAD_HANDOFF,
        EXIT_NOT_ELEVATED,
        EXIT_PIPE,
        EXIT_NO_CLIENT,
        EXIT_SNAPSHOT_DIR,
        EXIT_OTHER_ACCOUNT,
        EXIT_INSTALL_NOT_PROTECTED,
        EXIT_HANDOFF_EXPIRED,
        EXIT_SNAPSHOT_DIR_BUSY,
        EXIT_UNSUPPORTED,
    ];
    for code in codes {
        assert!(!exit_reason(code as u32).contains("с кодом"), "{code}");
        assert!(
            split_technical(&exit_reason(code as u32)).1.is_none(),
            "известный код — без технической вставки: {code}"
        );
    }
    assert_eq!(
        codes.iter().collect::<HashSet<_>>().len(),
        codes.len(),
        "коды не повторяются"
    );
    // Неизвестный код: в подробностях, а не в тексте для пользователя.
    assert!(exit_reason(99).contains("99"));
    let (calm, details) = split_technical(&exit_reason(99));
    assert!(!calm.contains("99") && !calm.contains("код"), "{calm}");
    assert_eq!(details.as_deref(), Some("код выхода 99"));
    assert!(exit_reason(EXIT_SNAPSHOT_DIR as u32).contains(SNAPSHOT_DIR_SHOWN));
    assert!(exit_reason(EXIT_SNAPSHOT_DIR_BUSY as u32).contains("занята"));
    let m = |jid: i64, session: &str, via: &str, before: Option<&str>, file: Option<&str>| {
        journal_sig_message(jid, "t", session, via, before, file, Some("h"))
    };
    assert_ne!(
        m(1, "s|x", "helper", Some("b"), Some("f")),
        m(1, "s", "helper", Some("|xb"), Some("f"))
    );
    assert_ne!(
        m(1, "s", "helper", None, Some("f")),
        m(1, "s", "helper", Some(""), Some("f"))
    );
    assert_ne!(
        m(1, "s", "helper", Some("b"), Some("f")),
        m(2, "s", "helper", Some("b"), Some("f"))
    );
    assert_ne!(
        m(1, "s", "helper", Some("b"), Some("f")),
        m(1, "s", "node", Some("b"), Some("f"))
    );
    assert_ne!(
        m(1, "s", "helper", Some("b"), None),
        m(1, "s", "helper", Some("b"), Some(""))
    );
    assert_eq!(
        call_error_text(&CallError::Lost("x".into())),
        "помощник администратора не отвечает (x)"
    );
}

#[test]
fn technical_details_are_split_from_the_user_message() {
    let (calm, details) = split_technical(&format!(
        "папка X: нет доступа{}",
        tech("Отказано в доступе. (os error 5)")
    ));
    assert_eq!(calm, "папка X: нет доступа");
    assert_eq!(details.as_deref(), Some("Отказано в доступе. (os error 5)"));
    // Прежний вид без вставки: «(os error N)» тоже уходит в подробности.
    let (calm, details) = split_technical("запись файла: Отказано в доступе. (os error 5)");
    assert_eq!(calm, "запись файла: Отказано в доступе.");
    assert_eq!(details.as_deref(), Some("os error 5"));
    assert_eq!(
        split_technical("всё спокойно"),
        ("всё спокойно".to_string(), None)
    );
    // Отказ помощника с кодом Windows: пользователю — без кода.
    let remote = CallError::Remote {
        code: CODE_FAILED.into(),
        message: format!("раздел: нет доступа{}", tech("os error 5")),
    };
    assert_eq!(call_error_text(&remote), "раздел: нет доступа");
    let lost = CallError::Lost(format!("чтение: сбой Windows{}", tech("os error 109")));
    assert_eq!(
        call_error_text(&lost),
        "помощник администратора не отвечает (чтение: сбой Windows)"
    );
}

/// Уровень хранилища страховки в памяти: что лежит по имени, удаётся ли отложить, кто «перехватывает» имя.
struct MockLevel {
    /// Что лежит по имени сейчас (`None` — ничего).
    present: Option<LevelState>,
    quarantine_fails: bool,
    /// После переименования кто-то сразу создаёт по имени свою папку.
    raced: bool,
    moved: Vec<String>,
    created: u32,
}

impl MockLevel {
    fn new(present: Option<LevelState>) -> Self {
        MockLevel {
            present,
            quarantine_fails: false,
            raced: false,
            moved: Vec::new(),
            created: 0,
        }
    }
}

impl StoreLevel for MockLevel {
    type Handle = &'static str;

    fn create(&mut self) -> Result<bool, String> {
        if self.present.is_some() {
            return Ok(false);
        }
        self.created += 1;
        self.present = Some(LevelState::Trusted);
        Ok(true)
    }

    fn open(&mut self) -> Result<(LevelState, Option<&'static str>), String> {
        match self.present {
            Some(LevelState::Untrusted) => Ok((LevelState::Untrusted, None)),
            Some(s) => Ok((s, Some("h"))),
            None => Err("нет".into()),
        }
    }

    fn quarantine(&mut self, _handle: Option<&'static str>, new_name: &str) -> Result<(), String> {
        if self.quarantine_fails {
            return Err("занято другой программой".into());
        }
        self.moved.push(new_name.to_string());
        self.present = if self.raced {
            Some(LevelState::Untrusted)
        } else {
            None
        };
        Ok(())
    }
}

#[test]
fn foreign_store_folder_is_moved_aside_and_recreated_by_the_elevated_helper() {
    // Своя папка: ничего не трогается.
    let mut own = MockLevel::new(Some(LevelState::Trusted));
    let (h, moved) = prepare_level(&mut own, "MultiStation", true, 100, "ab").unwrap();
    assert_eq!((h, moved), ("h", None));
    assert!(own.moved.is_empty());
    // Нет папки: создаётся.
    let mut fresh = MockLevel::new(None);
    assert_eq!(
        prepare_level(&mut fresh, "syshelp", true, 100, "ab")
            .unwrap()
            .1,
        None
    );
    assert_eq!(fresh.created, 1);
    // Заранее созданная пользователем папка, ссылка или файл: откладываются в сторону и создаётся своя.
    for foreign in [LevelState::Untrusted, LevelState::NotPlainDir] {
        let mut l = MockLevel::new(Some(foreign));
        let (_, moved) = prepare_level(&mut l, "MultiStation", true, 1700000000, "c0ffee").unwrap();
        assert_eq!(
            moved.as_deref(),
            Some("MultiStation.untrusted-1700000000-c0ffee")
        );
        assert_eq!(
            l.moved,
            vec!["MultiStation.untrusted-1700000000-c0ffee".to_string()]
        );
        assert_eq!(l.created, 1, "своя папка создана заново");
    }
    // Без прав (тестовое хранилище) чужое не трогается: понятный отказ.
    let mut l = MockLevel::new(Some(LevelState::NotPlainDir));
    let e = prepare_level(&mut l, "MultiStation", false, 1, "x").unwrap_err();
    assert_eq!(e.exit_code(), EXIT_SNAPSHOT_DIR);
    assert!(l.moved.is_empty());
    // Отложить не удалось (папка занята): отдельный код выхода, узел покажет спокойную причину.
    let mut busy = MockLevel::new(Some(LevelState::Untrusted));
    busy.quarantine_fails = true;
    let e = prepare_level(&mut busy, "MultiStation", true, 1, "x").unwrap_err();
    assert!(e.busy);
    assert_eq!(e.exit_code(), EXIT_SNAPSHOT_DIR_BUSY);
    assert!(
        matches!(exit_error(e.exit_code() as u32), LaunchError::Failed(m) if m.contains("занята"))
    );
    // Имя сразу снова занято чужим: отказ, а не работа в чужой папке.
    let mut raced = MockLevel::new(Some(LevelState::Untrusted));
    raced.raced = true;
    let e = prepare_level(&mut raced, "MultiStation", true, 1, "x").unwrap_err();
    assert_eq!(e.exit_code(), EXIT_SNAPSHOT_DIR);
}

#[test]
fn loader_files_next_to_the_program_are_recognised() {
    for name in [
        "evil.dll",
        "VERSION.DLL",
        "dpp.exe.manifest",
        "dpp.exe.local",
    ] {
        assert!(is_loader_file_name(name), "{name}");
    }
    for name in [
        "dpp.exe",
        "release-manifest.json",
        "uninstall.cmd",
        "readme.txt",
    ] {
        assert!(!is_loader_file_name(name), "{name}");
    }
}
