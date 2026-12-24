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
    /// Команда, записанная сейчас в автозапуске (реальное состояние системы), если она есть.
    fn command(&self) -> Option<String>;
    fn enabled(&self) -> bool {
        self.command().is_some()
    }
    /// Включает автозапуск с командой `command` или выключает его.
    fn set_enabled(&self, enabled: bool, command: &str) -> std::io::Result<()>;
}

/// Имя значения автозапуска в реестре Windows.
pub const AUTOSTART_NAME: &str = "MultiStation";
#[cfg(windows)]
const RUN_KEY: &str = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";

/// Только в отладочной сборке или со свойством `test-hooks` (тесты): файл вместо реестра, чтобы тесты не
/// трогали систему. В релизной сборке без `test-hooks` переменная игнорируется.
fn autostart_test_file() -> Option<PathBuf> {
    if cfg!(any(debug_assertions, feature = "test-hooks")) {
        std::env::var_os("DPP_TEST_AUTOSTART_FILE")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    } else {
        None
    }
}

/// Подмена автозапуска файлом действует в этом процессе: тест, который включает автозапуск, обязан проверить
/// это до первого вызова, иначе (например, `cargo test --release` без `test-hooks`) он записал бы в настоящий
/// `HKCU\...\Run`.
pub fn autostart_test_override_active() -> bool {
    autostart_test_file().is_some()
}

#[cfg(windows)]
fn reg_command(args: &[&str]) -> std::io::Result<std::process::Output> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("reg")
        .args(args)
        .creation_flags(0x0800_0000)
        .output()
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
        // Пока только Windows (ключ реестра HKCU\\...\\Run); Linux и macOS — позже.
        cfg!(windows) || autostart_test_file().is_some()
    }

    fn command(&self) -> Option<String> {
        if let Some(file) = autostart_test_file() {
            return std::fs::read_to_string(file)
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
        }
        #[cfg(windows)]
        {
            let out = reg_command(&["query", RUN_KEY, "/v", AUTOSTART_NAME]).ok()?;
            if !out.status.success() {
                return None;
            }
            let text = String::from_utf8_lossy(&out.stdout).to_string();
            return text.lines().find_map(|line| {
                let line = line.trim();
                let rest = line.strip_prefix(AUTOSTART_NAME)?;
                let (_, data) = rest.split_once("REG_SZ")?;
                Some(data.trim().to_string()).filter(|d| !d.is_empty())
            });
        }
        #[cfg(not(windows))]
        None
    }

    fn set_enabled(&self, enabled: bool, command: &str) -> std::io::Result<()> {
        if let Some(file) = autostart_test_file() {
            return if enabled {
                std::fs::write(file, command)
            } else {
                match std::fs::remove_file(file) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                    _ => Ok(()),
                }
            };
        }
        #[cfg(windows)]
        {
            let out = if enabled {
                reg_command(&[
                    "add",
                    RUN_KEY,
                    "/v",
                    AUTOSTART_NAME,
                    "/t",
                    "REG_SZ",
                    "/d",
                    command,
                    "/f",
                ])?
            } else if self.command().is_none() {
                return Ok(());
            } else {
                reg_command(&["delete", RUN_KEY, "/v", AUTOSTART_NAME, "/f"])?
            };
            if out.status.success() {
                return Ok(());
            }
            let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(std::io::Error::new(
                std::io::ErrorKind::Other,
                if msg.is_empty() {
                    "reg.exe failed".to_string()
                } else {
                    msg
                },
            ));
        }
        #[cfg(not(windows))]
        {
            let _ = (enabled, command);
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "autostart is not supported on this system",
            ))
        }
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
        let base = json!({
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
        });
        // На Android локальные пути и системные твики недоступны: медиатека идёт
        // через MediaStore (только чтение), папки копий и обмена — через SAF (ТЗ, этап C).
        #[cfg(target_os = "android")]
        {
            let mut v = base;
            v["capabilities"]["fs_provider"] = json!(false);
            v["capabilities"]["media_index"] = json!(true);
            v["capabilities"]["media_store"] = json!(true);
            v["capabilities"]["local_media_stream"] = json!(true);
            v["capabilities"]["saf_folder"] = json!(true);
            v["capabilities"]["system_tweaks"] = json!(false);
            v["capabilities"]["drivers"] = json!(false);
            v["unavailable_on_android"] = json!(["system_tweaks", "drivers", "local_fs_paths"]);
            if let Some(device) = crate::android::device_info().as_object() {
                for (k, val) in device {
                    v["device"][k.clone()] = val.clone();
                }
            }
            if let Some(uri) = crate::media_bridge::saf_folder() {
                v["device"]["saf_folder"] = json!(uri);
            }
            v
        }
        #[cfg(not(target_os = "android"))]
        base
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
