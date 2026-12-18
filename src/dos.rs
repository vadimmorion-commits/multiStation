use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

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

pub const PEER_LIMITS: Limits = Limits {
    rps: 20.0,
    burst: 100.0,
    max_auth_failures: 20,
    failure_window_secs: 600.0,
    block_secs: 600.0,
};

struct Entry {
    tokens: f64,
    last: f64,
    failures: u32,
    window_start: f64,
    blocked_until: f64,
}

impl Entry {
    fn new(now: f64, burst: f64) -> Self {
        Entry { tokens: burst, last: now, failures: 0, window_start: now, blocked_until: 0.0 }
    }
}

pub struct DosGuard {
    local: Mutex<HashMap<IpAddr, Entry>>,
    peer: Mutex<HashMap<IpAddr, Entry>>,
    uploads: std::sync::Arc<Semaphore>,
}

fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn map_for<'a>(guard: &'a DosGuard, peer: bool) -> &'a Mutex<HashMap<IpAddr, Entry>> {
    if peer { &guard.peer } else { &guard.local }
}

fn limits_for(peer: bool) -> Limits {
    if peer { PEER_LIMITS } else { LOCAL_LIMITS }
}

impl DosGuard {
    pub fn new() -> Self {
        DosGuard {
            local: Mutex::new(HashMap::new()),
            peer: Mutex::new(HashMap::new()),
            uploads: std::sync::Arc::new(Semaphore::new(2)),
        }
    }

    /// Проверяет, не заблокирован ли IP и есть ли у него токен. Возвращает Err(()) при отказе.
    pub fn allow(&self, ip: IpAddr, peer: bool) -> Result<(), ()> {
        let limits = limits_for(peer);
        let now = now_secs();
        let mut map = map_for(self, peer).lock().map_err(|_| ())?;
        // Периодическая чистка, чтобы карта не росла бесконечно.
        if map.len() > 4096 {
            map.retain(|_, e| now - e.last < 600.0 && e.blocked_until < now);
        }
        let entry = map.entry(ip).or_insert_with(|| Entry::new(now, limits.burst));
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
        let Ok(map) = map_for(self, peer).lock() else { return false };
        map.get(&ip).map(|e| e.blocked_until > now).unwrap_or(false)
    }

    /// Учитывает ошибку авторизации; после серии ошибок блокирует IP на время.
    pub fn record_auth_failure(&self, ip: IpAddr, peer: bool) {
        let limits = limits_for(peer);
        let now = now_secs();
        let Ok(mut map) = map_for(self, peer).lock() else { return };
        let entry = map.entry(ip).or_insert_with(|| Entry::new(now, limits.burst));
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
