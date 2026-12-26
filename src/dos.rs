use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Параметры token-bucket и авто-блокировки для одного листенера.
#[derive(Clone, Copy)]
pub struct Limits {
    pub rps: f64,
    pub burst: f64,
    pub max_auth_failures: u32,
    pub failure_window_secs: f64,
    pub block_secs: f64,
}

pub const LOCAL_LIMITS: Limits = Limits {
    rps: 30.0,
    burst: 300.0,
    max_auth_failures: 30,
    failure_window_secs: 600.0,
    block_secs: 300.0,
};

/// Интерфейс на этом же компьютере или телефоне: сетка фото запрашивает сотни миниатюр за прокрутку.
pub const LOOPBACK_LIMITS: Limits = Limits {
    rps: 200.0,
    burst: 3000.0,
    ..LOCAL_LIMITS
};

pub const PEER_LIMITS: Limits = Limits {
    rps: 20.0,
    burst: 100.0,
    max_auth_failures: 20,
    failure_window_secs: 600.0,
    block_secs: 600.0,
};

/// Предел записей в таблице ограничителя одного листенера.
pub const MAX_ENTRIES: usize = 8192;
/// Запись без запросов дольше этого срока (и не заблокированная) удаляется при чистке.
const IDLE_SECS: f64 = 600.0;
/// Плановая чистка по времени не чаще раза в минуту.
const SWEEP_EVERY_SECS: f64 = 60.0;
/// При заполненной таблице внеплановая чистка не чаще раза в секунду (иначе O(n) на каждый запрос).
const FULL_SWEEP_MIN_SECS: f64 = 1.0;
/// Сколько записей просматривается при вытеснении по размеру (выборочный LRU, O(1) на запрос).
const EVICT_SAMPLE: usize = 16;

struct Entry {
    tokens: f64,
    last: f64,
    failures: u32,
    window_start: f64,
    blocked_until: f64,
}

impl Entry {
    fn new(now: f64, burst: f64) -> Self {
        Entry {
            tokens: burst,
            last: now,
            failures: 0,
            window_start: now,
            blocked_until: 0.0,
        }
    }
}

struct Table {
    map: HashMap<IpAddr, Entry>,
    last_sweep: f64,
    max_entries: usize,
}

impl Table {
    fn new(max_entries: usize) -> Self {
        Table {
            map: HashMap::new(),
            last_sweep: 0.0,
            max_entries: max_entries.max(1),
        }
    }

    /// Чистка по времени: остаются недавно активные и ещё заблокированные записи.
    fn sweep(&mut self, now: f64) {
        self.map
            .retain(|_, e| now - e.last < IDLE_SECS || e.blocked_until > now);
        self.last_sweep = now;
    }

    /// Запись для ключа; при заполненной таблице сначала чистка (не чаще [`FULL_SWEEP_MIN_SECS`]),
    /// затем вытеснение самой давней из выборки незаблокированных записей.
    fn entry(&mut self, key: IpAddr, now: f64, burst: f64) -> &mut Entry {
        if now - self.last_sweep >= SWEEP_EVERY_SECS {
            self.sweep(now);
        }
        if !self.map.contains_key(&key) && self.map.len() >= self.max_entries {
            if now - self.last_sweep >= FULL_SWEEP_MIN_SECS {
                self.sweep(now);
            }
            if self.map.len() >= self.max_entries {
                self.evict_one(now);
            }
        }
        self.map
            .entry(key)
            .or_insert_with(|| Entry::new(now, burst))
    }

    fn evict_one(&mut self, now: f64) {
        let mut victim: Option<(IpAddr, f64)> = None;
        let mut fallback: Option<(IpAddr, f64)> = None;
        for (k, e) in self.map.iter().take(EVICT_SAMPLE) {
            let slot = if e.blocked_until > now {
                &mut fallback
            } else {
                &mut victim
            };
            if slot.map(|(_, last)| e.last < last).unwrap_or(true) {
                *slot = Some((*k, e.last));
            }
        }
        // Заблокированные вытесняются, только если вся выборка заблокирована.
        if let Some((k, _)) = victim.or(fallback) {
            self.map.remove(&k);
        }
    }
}

/// Ключ ограничителя и авто-блокировки: IPv4 (в том числе пришедший как `::ffff:a.b.c.d`) — сам адрес;
/// глобальный IPv6 — сеть /64 (у одного абонента обычно целая /64, перебор адресов внутри неё не обходит
/// лимит); loopback, link-local и ULA IPv6 — полный адрес (иначе все устройства домашней сети делили бы
/// один счётчик).
pub fn rate_key(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) if !crate::reach::is_local_source(&IpAddr::V6(v6)) => {
            IpAddr::V6(v6_prefix64(&v6))
        }
        other => other,
    }
}

/// Сеть /64 адреса IPv6 (младшие 64 бита обнулены).
pub fn v6_prefix64(v6: &Ipv6Addr) -> Ipv6Addr {
    let s = v6.segments();
    Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0)
}

pub struct DosGuard {
    local: Mutex<Table>,
    peer: Mutex<Table>,
    uploads: std::sync::Arc<Semaphore>,
    /// Таймаут обработки запроса, мс (по умолчанию [`REQUEST_TIMEOUT_MS`]; тесты уменьшают его для своего узла).
    request_timeout_ms: AtomicU64,
    /// Отклонённые запросы из интернета при выключенном «Доступе снаружи»: всего и с последней записи в журнал.
    external_rejected_total: AtomicU64,
    external_rejected_pending: AtomicU64,
    /// Время (с) последней записи об отклонённых запросах извне: не чаще раза в минуту.
    external_logged_at: AtomicI64,
}

/// Таймаут обработки запроса по умолчанию: 300 с.
pub const REQUEST_TIMEOUT_MS: u64 = 300_000;
/// Записи журнала об отклонённых запросах извне — не чаще одной в этот срок.
pub const EXTERNAL_LOG_EVERY_SECS: i64 = 60;

fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn limits_for(peer: bool) -> Limits {
    if peer {
        PEER_LIMITS
    } else {
        LOCAL_LIMITS
    }
}

impl DosGuard {
    pub fn new() -> Self {
        Self::with_max_entries(MAX_ENTRIES)
    }

    /// Ограничитель с заданным пределом таблицы (тесты проверяют вытеснение на маленьком пределе).
    pub fn with_max_entries(max_entries: usize) -> Self {
        DosGuard {
            local: Mutex::new(Table::new(max_entries)),
            peer: Mutex::new(Table::new(max_entries)),
            uploads: std::sync::Arc::new(Semaphore::new(2)),
            request_timeout_ms: AtomicU64::new(REQUEST_TIMEOUT_MS),
            external_rejected_total: AtomicU64::new(0),
            external_rejected_pending: AtomicU64::new(0),
            external_logged_at: AtomicI64::new(i64::MIN),
        }
    }

    fn table(&self, peer: bool) -> &Mutex<Table> {
        if peer {
            &self.peer
        } else {
            &self.local
        }
    }

    /// Таймаут обработки запроса этим узлом (маршруты без таймаута — см. `api::is_long_local_route`).
    pub fn request_timeout(&self) -> Duration {
        Duration::from_millis(self.request_timeout_ms.load(Ordering::Relaxed))
    }

    /// Меняет таймаут обработки запроса (тесты: проверить, что долгие маршруты его не получают).
    pub fn set_request_timeout(&self, t: Duration) {
        self.request_timeout_ms.store(
            t.as_millis().min(u64::MAX as u128) as u64,
            Ordering::Relaxed,
        );
    }

    /// Проверяет, не заблокирован ли IP (для IPv6 — его /64) и есть ли у него токен. Возвращает Err(()) при отказе.
    #[allow(clippy::result_unit_err)]
    pub fn allow(&self, ip: IpAddr, peer: bool) -> Result<(), ()> {
        self.allow_at(ip, peer, now_secs())
    }

    #[allow(clippy::result_unit_err)]
    pub fn allow_at(&self, ip: IpAddr, peer: bool, now: f64) -> Result<(), ()> {
        let limits = if !peer && ip.is_loopback() {
            LOOPBACK_LIMITS
        } else {
            limits_for(peer)
        };
        let mut table = self.table(peer).lock().map_err(|_| ())?;
        let entry = table.entry(rate_key(ip), now, limits.burst);
        if entry.blocked_until > now {
            return Err(());
        }
        let elapsed = (now - entry.last).max(0.0);
        entry.last = now;
        entry.tokens = (entry.tokens + elapsed * limits.rps).min(limits.burst);
        if entry.tokens < 1.0 {
            return Err(());
        }
        entry.tokens -= 1.0;
        Ok(())
    }

    pub fn is_blocked(&self, ip: IpAddr, peer: bool) -> bool {
        let now = now_secs();
        let Ok(table) = self.table(peer).lock() else {
            return false;
        };
        table
            .map
            .get(&rate_key(ip))
            .map(|e| e.blocked_until > now)
            .unwrap_or(false)
    }

    /// Учитывает ошибку авторизации; после серии ошибок блокирует IP (для IPv6 — /64) на время.
    pub fn record_auth_failure(&self, ip: IpAddr, peer: bool) {
        self.record_auth_failure_at(ip, peer, now_secs())
    }

    pub fn record_auth_failure_at(&self, ip: IpAddr, peer: bool, now: f64) {
        let limits = limits_for(peer);
        let Ok(mut table) = self.table(peer).lock() else {
            return;
        };
        let entry = table.entry(rate_key(ip), now, limits.burst);
        if now - entry.window_start > limits.failure_window_secs {
            entry.window_start = now;
            entry.failures = 0;
        }
        entry.failures += 1;
        if entry.failures >= limits.max_auth_failures {
            entry.blocked_until = now + limits.block_secs;
            entry.failures = 0;
            entry.window_start = now;
        }
    }

    /// Число записей в таблице ограничителя (диагностика и тесты).
    pub fn tracked(&self, peer: bool) -> usize {
        self.table(peer).lock().map(|t| t.map.len()).unwrap_or(0)
    }

    /// Учитывает отклонённый запрос извне. Возвращает `Some(n)` — сколько отклонено с прошлой записи, — если
    /// пора записать в журнал (не чаще раза в [`EXTERNAL_LOG_EVERY_SECS`]); иначе `None`.
    pub fn note_external_rejected(&self, now: i64) -> Option<u64> {
        self.external_rejected_total.fetch_add(1, Ordering::Relaxed);
        self.external_rejected_pending
            .fetch_add(1, Ordering::Relaxed);
        let last = self.external_logged_at.load(Ordering::Relaxed);
        if last != i64::MIN && now.saturating_sub(last) < EXTERNAL_LOG_EVERY_SECS {
            return None;
        }
        // Пишет только тот поток, который сдвинул отметку времени.
        self.external_logged_at
            .compare_exchange(last, now, Ordering::AcqRel, Ordering::Relaxed)
            .ok()
            .map(|_| self.external_rejected_pending.swap(0, Ordering::AcqRel))
    }

    /// Всего отклонено запросов извне с запуска узла.
    pub fn external_rejected_total(&self) -> u64 {
        self.external_rejected_total.load(Ordering::Relaxed)
    }

    /// Слот параллельной загрузки файла (не более 2 одновременно).
    pub fn try_upload_slot(&self) -> Option<OwnedSemaphorePermit> {
        self.uploads.clone().try_acquire_owned().ok()
    }
}

impl Default for DosGuard {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn ipv6_is_keyed_by_64_but_ipv4_and_local_v6_by_address() {
        assert_eq!(rate_key(ip("2001:db8:1:2::5")), ip("2001:db8:1:2::"));
        assert_eq!(
            rate_key(ip("2001:db8:1:2:aaaa:bbbb:cccc:dddd")),
            ip("2001:db8:1:2::")
        );
        assert_eq!(rate_key(ip("203.0.113.9")), ip("203.0.113.9"));
        assert_eq!(rate_key(ip("::ffff:203.0.113.9")), ip("203.0.113.9"));
        assert_eq!(rate_key(ip("fe80::1")), ip("fe80::1"));
        assert_eq!(rate_key(ip("fd00::1:2")), ip("fd00::1:2"));
    }

    #[test]
    fn rotating_addresses_inside_one_64_share_the_bucket_and_the_block() {
        let g = DosGuard::new();
        let now = 1_000_000.0;
        // Бюджет peer-листенера (burst 100) расходуется общим на всю /64.
        for i in 0..PEER_LIMITS.burst as u32 {
            assert!(g
                .allow_at(ip(&format!("2001:db8:1:2::{:x}", i + 1)), true, now)
                .is_ok());
        }
        assert!(
            g.allow_at(ip("2001:db8:1:2::ffff"), true, now).is_err(),
            "новый адрес в той же /64 не даёт новых токенов"
        );
        assert!(
            g.allow_at(ip("2001:db8:1:3::1"), true, now).is_ok(),
            "соседняя /64 — свой счётчик"
        );
        // Авто-блокировка после серии ошибок действует на всю /64.
        for i in 0..PEER_LIMITS.max_auth_failures {
            g.record_auth_failure_at(ip(&format!("2001:db8:9:9::{:x}", i + 1)), true, now);
        }
        assert!(g
            .allow_at(ip("2001:db8:9:9::abcd"), true, now + 1.0)
            .is_err());
        assert_eq!(g.tracked(true), 3);
    }

    #[test]
    fn table_is_bounded_and_keeps_blocked_entries() {
        let g = DosGuard::with_max_entries(64);
        let now = 2_000_000.0;
        for _ in 0..PEER_LIMITS.max_auth_failures {
            g.record_auth_failure_at(ip("198.51.100.66"), true, now);
        }
        for i in 0..5000u32 {
            let a = IpAddr::V4(std::net::Ipv4Addr::from(0xCB00_0000u32 + i));
            let _ = g.allow_at(a, true, now + 0.5);
        }
        assert!(
            g.tracked(true) <= 64,
            "таблица не растёт сверх предела: {}",
            g.tracked(true)
        );
        assert!(
            g.allow_at(ip("198.51.100.66"), true, now + 0.5).is_err(),
            "заблокированный источник не вытеснен"
        );
        // Чистка по времени: после простоя и окончания блока остаётся только свежая запись.
        let _ = g.allow_at(
            ip("192.0.2.1"),
            true,
            now + PEER_LIMITS.block_secs + IDLE_SECS + 1.0,
        );
        assert_eq!(g.tracked(true), 1);
    }

    #[test]
    fn external_rejections_are_logged_at_most_once_a_minute() {
        let g = DosGuard::new();
        assert_eq!(g.note_external_rejected(100), Some(1), "первая — сразу");
        for t in 101..150 {
            assert_eq!(g.note_external_rejected(t), None);
        }
        assert_eq!(
            g.note_external_rejected(160),
            Some(50),
            "через минуту — с числом накопленных"
        );
        assert_eq!(g.note_external_rejected(161), None);
        assert_eq!(g.external_rejected_total(), 52);
    }
}
