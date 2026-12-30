//! Проводник по локальной сети (а с отдельного согласия на обоих устройствах — и через интернет): две панели, просмотр и копирование файлов между устройствами семьи, перенос и
//! удаление через корзину. Проект и модель угроз — `docs/plans/lan-explorer-design.md`.
//!
//! Всё решается на отдающем узле: [`host`] принимает только подписанные запросы активных взрослых устройств семьи из
//! домашней сети по TLS или по проверенному соединению [`crate::remote::internet`], [`access`] говорит, что этому устройству открыто, [`roots`] строит корни и запреты,
//! [`paths`] не даёт выйти за них. [`client`] и [`jobs`] — сторона того, кто копирует; [`api`] — маршруты.

pub mod access;
pub mod api;
pub mod client;
pub mod fsops;
pub mod host;
pub mod jobs;
pub mod paths;
pub mod roots;
pub mod trash;
pub mod uploads;

use crate::db::Node;
use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// Префикс peer-маршрутов.
pub const PEER_PREFIX: &str = "/api/peer/explorer/";
/// Файлы передаются кусками этого размера: память не зависит от размера файла, каждый запрос короткий.
pub const CHUNK: usize = 4 * 1024 * 1024;

/// Сколько после удачной проверки подписи запросы с этого адреса считает свой ограничитель (куски идут чаще общего
/// предела peer-порта), и его предел в секунду.
const TRUST: Duration = Duration::from_secs(60);
const TRUSTED_RPS: u32 = 200;

struct Trust {
    seen: Instant,
    second: Instant,
    count: u32,
}

/// Состояние проводника на узле.
pub struct ExplorerState {
    /// Подмена корней для тестов и e2e; настоящие диски тогда не отдаются.
    test_roots: RwLock<Option<Vec<PathBuf>>>,
    loopback_allowed: AtomicBool,
    peers: Mutex<HashMap<IpAddr, Trust>>,
    /// Каким путём отвечает устройство и когда это выяснили.
    routes: Mutex<HashMap<String, (client::Link, Instant)>>,
    /// Кто и когда приходил через интернет: для записи в журнал.
    visitors: Mutex<HashMap<String, Instant>>,
    pub(crate) uploads: uploads::Uploads,
    pub(crate) jobs: jobs::Jobs,
}

/// Корни из переменной окружения — только в сборках разработчика (e2e), не в релизной.
fn roots_from_env() -> Option<Vec<PathBuf>> {
    if cfg!(any(
        debug_assertions,
        feature = "test-hooks",
        feature = "dev-unofficial"
    )) {
        let value = std::env::var_os("DPP_EXPLORER_ROOTS").filter(|v| !v.is_empty())?;
        Some(std::env::split_paths(&value).collect())
    } else {
        None
    }
}

impl Default for ExplorerState {
    fn default() -> Self {
        let roots = roots_from_env();
        // Подменённый узел e2e работает на одном компьютере: ему нужен loopback.
        let loopback = roots.is_some();
        ExplorerState {
            test_roots: RwLock::new(roots),
            loopback_allowed: AtomicBool::new(loopback),
            peers: Mutex::default(),
            routes: Mutex::default(),
            visitors: Mutex::default(),
            uploads: Default::default(),
            jobs: Default::default(),
        }
    }
}

impl ExplorerState {
    /// Только для тестов: свои папки вместо дисков и работа двух узлов на одном компьютере.
    pub fn use_roots_for_tests(&self, roots: Vec<PathBuf>) {
        *self.test_roots.write().expect("explorer roots lock") = Some(roots);
        self.loopback_allowed.store(true, Ordering::SeqCst);
    }

    pub(crate) fn test_roots(&self) -> Option<Vec<PathBuf>> {
        self.test_roots.read().expect("explorer roots lock").clone()
    }

    /// Устройство с этого адреса только что подтвердило подпись.
    pub(crate) fn trust(&self, ip: IpAddr) {
        let now = Instant::now();
        let mut peers = self.peers.lock().expect("explorer peers lock");
        peers.retain(|_, t| now.duration_since(t.seen) < TRUST);
        peers
            .entry(ip.to_canonical())
            .and_modify(|t| t.seen = now)
            .or_insert(Trust {
                seen: now,
                second: now,
                count: 0,
            });
    }

    /// Приход через интернет заслуживает записи в журнале: первый за час.
    fn first_visit(&self, device_id: &str) -> bool {
        let mut visitors = self.visitors.lock().expect("explorer visitors lock");
        visitors.retain(|_, at| at.elapsed() < Duration::from_secs(3600));
        visitors
            .insert(device_id.to_string(), Instant::now())
            .is_none()
    }

    fn take_trusted(&self, ip: IpAddr) -> bool {
        let now = Instant::now();
        let mut peers = self.peers.lock().expect("explorer peers lock");
        let Some(t) = peers.get_mut(&ip.to_canonical()) else {
            return false;
        };
        if now.duration_since(t.seen) >= TRUST {
            return false;
        }
        if now.duration_since(t.second) >= Duration::from_secs(1) {
            t.second = now;
            t.count = 0;
        }
        t.count += 1;
        t.count <= TRUSTED_RPS
    }
}

/// Адрес из своей домашней сети (loopback так не считается: посредник, Tor, обратный прокси).
pub(crate) fn source_allowed(node: &Node, ip: &IpAddr) -> bool {
    crate::remote::home_source(ip)
        || (node.explorer.loopback_allowed.load(Ordering::SeqCst)
            && ip.to_canonical().is_loopback())
}

/// Запрос проводника от недавно проверенного адреса: общий ограничитель peer-порта его не считает, у него свой.
pub fn is_trusted_request(node: &Node, path: &str, ip: IpAddr) -> bool {
    path.starts_with(PEER_PREFIX) && node.explorer.take_trusted(ip)
}

/// Запуск узла: убрать незаконченные копии, оставшиеся от прошлого раза.
pub fn startup(node: &Arc<Node>) {
    uploads::remove_leftovers(node);
}
