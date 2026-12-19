//! Платформенный слой: единый интерфейс к файловой системе, медиаиндексу,
//! автозапуску, брандмауэру, уведомлениям и сведениям о системе.
//! Текущая реализация — для настольных ОС; мобильные подключаются отдельными
//! модулями с теми же трейтами.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Доступ к файловой системе: пути в API проходят только через провайдер.
pub trait FsProvider: Send + Sync {
    fn canonicalize(&self, path: &Path) -> std::io::Result<PathBuf>;
    fn exists(&self, path: &Path) -> bool;
}

/// Индекс медиафайлов на устройстве.
pub trait MediaIndex: Send + Sync {
    fn collect(&self, max_results: usize) -> Vec<(PathBuf, &'static str)>;
}

/// Автозапуск приложения после входа в систему.
pub trait Autostart: Send + Sync {
    fn supported(&self) -> bool;
    fn enabled(&self) -> bool;
    fn set_enabled(&self, enabled: bool) -> std::io::Result<()>;
}

/// Правило брандмауэра для входящих подключений.
pub trait Firewall: Send + Sync {
    fn supported(&self) -> bool;
}

/// Системные уведомления.
pub trait Notifier: Send + Sync {
    fn supported(&self) -> bool;
}

/// Сведения о системе и поддерживаемые возможности.
pub trait SystemInfo: Send + Sync {
    fn snapshot(&self) -> Value;
}

#[derive(Default)]
pub struct DesktopPlatform;

impl FsProvider for DesktopPlatform {
    fn canonicalize(&self, path: &Path) -> std::io::Result<PathBuf> {
        std::fs::canonicalize(path)
    }

    fn exists(&self, path: &Path) -> bool {
        path.is_file()
    }
}

impl MediaIndex for DesktopPlatform {
    fn collect(&self, max_results: usize) -> Vec<(PathBuf, &'static str)> {
        crate::photos::collect_media_files(max_results)
    }
}

impl Autostart for DesktopPlatform {
    fn supported(&self) -> bool {
        cfg!(windows) || cfg!(target_os = "linux") || cfg!(target_os = "macos")
    }

    fn enabled(&self) -> bool {
        false
    }

    fn set_enabled(&self, _enabled: bool) -> std::io::Result<()> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "autostart manager is not configured yet",
        ))
    }
}

impl Firewall for DesktopPlatform {
    fn supported(&self) -> bool {
        cfg!(windows)
    }
}

impl Notifier for DesktopPlatform {
    fn supported(&self) -> bool {
        false
    }
}

impl SystemInfo for DesktopPlatform {
    fn snapshot(&self) -> Value {
        let os = if cfg!(windows) {
            "windows"
        } else if cfg!(target_os = "macos") {
            "macos"
        } else if cfg!(target_os = "android") {
            "android"
        } else if cfg!(target_os = "ios") {
            "ios"
        } else {
            "linux"
        };
        json!({
            "os": os,
            "family": if cfg!(windows) { "windows" } else { "unix" },
            "arch": std::env::consts::ARCH,
            "version": env!("CARGO_PKG_VERSION"),
            "capabilities": {
                "fs_provider": true,
                "media_index": true,
                "media_scan_progress": true,
                "autostart": Autostart::supported(&DesktopPlatform),
                "firewall": Firewall::supported(&DesktopPlatform),
                "notifications": Notifier::supported(&DesktopPlatform),
                "local_media_stream": true,
                "tls": true,
            }
        })
    }
}

pub fn current() -> DesktopPlatform {
    DesktopPlatform
}

pub fn info() -> Value {
    SystemInfo::snapshot(&current())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_info_lists_capabilities() {
        let v = info();
        assert!(v["os"].is_string());
        assert!(v["arch"].is_string());
        assert_eq!(v["capabilities"]["fs_provider"], true);
        assert_eq!(v["capabilities"]["media_index"], true);
        assert_eq!(v["version"], env!("CARGO_PKG_VERSION"));
    }
}
