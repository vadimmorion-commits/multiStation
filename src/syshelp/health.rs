//! «Мой ПК»: здоровье системы. Только чтение журнала System: номера событий, их число и время, а из полей события —
//! код остановки, путь системного дампа и номер диска. Тексты сообщений не читаются (в них бывают имена файлов и
//! программ).

use super::{powershell_argv, WindowsOps};
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const DAYS: u32 = 30;
const CACHE_TTL: Duration = Duration::from_secs(3600);

/// Только одинарные кавычки: двойные при передаче через `-Command` теряются.
pub(super) const HEALTH_PS: &str = r#"[Console]::OutputEncoding=[Text.Encoding]::UTF8
$since = (Get-Date).AddDays(-30)
$r = @{ events = @(); errors = @(); boot = 0 }
$q = @(
  @{ p = 'Microsoft-Windows-Kernel-Power'; id = 41 },
  @{ p = 'disk'; id = 7,51,153 },
  @{ p = 'Microsoft-Windows-WHEA-Logger'; id = 17,18,19 },
  @{ p = 'Microsoft-Windows-WER-SystemErrorReporting'; id = 1001 }
)
foreach ($f in $q) {
  try {
    Get-WinEvent -FilterHashtable @{ LogName = 'System'; ProviderName = $f.p; Id = $f.id; StartTime = $since } -MaxEvents 500 -ErrorAction Stop | Group-Object Id | ForEach-Object {
      $items = @($_.Group | Select-Object -First 10 | ForEach-Object { @{ at = [int64]([DateTimeOffset]$_.TimeCreated).ToUnixTimeSeconds(); a = [string]$_.Properties[0].Value; b = if ($f.id -contains 1001) { [string]$_.Properties[1].Value } else { '' } } })
      $r.events += @{ provider = $f.p; id = [int]$_.Name; count = $_.Count; last = [int64]([DateTimeOffset]$_.Group[0].TimeCreated).ToUnixTimeSeconds(); items = $items }
    }
  } catch { if ($_.FullyQualifiedErrorId -notlike 'NoMatchingEventsFound*') { $r.errors += $f.p } }
}
try { $r.boot = [int64]([DateTimeOffset](Get-CimInstance Win32_OperatingSystem -ErrorAction Stop).LastBootUpTime).ToUnixTimeSeconds() } catch {}
ConvertTo-Json -Compress -Depth 4 $r"#;

struct Kind {
    id: &'static str,
    ids: &'static [u64],
    provider: &'static str,
    /// `bad` — стоит заняться сейчас, `warn` — понаблюдать.
    severity: &'static str,
    title: [&'static str; 2],
    what: [&'static str; 2],
    advice: [&'static str; 2],
    open: &'static str,
}

const KINDS: &[Kind] = &[
    Kind {
        id: "unexpected_shutdown",
        ids: &[41],
        provider: "Microsoft-Windows-Kernel-Power",
        severity: "warn",
        title: ["Внезапные выключения", "Unexpected shutdowns"],
        what: [
            "Компьютер выключился или перезагрузился, не завершив работу: пропало питание, зависание, перегрев.",
            "The computer turned off or restarted without shutting down: power loss, a hang or overheating.",
        ],
        advice: [
            "Если это не вы выключали кнопкой: проверьте кабель и блок питания, почистите вентиляторы от пыли.",
            "If you did not hold the power button: check the cable and power supply, clean the fans.",
        ],
        open: "events",
    },
    Kind {
        id: "blue_screen",
        ids: &[1001],
        provider: "Microsoft-Windows-WER-SystemErrorReporting",
        severity: "bad",
        title: ["Синие экраны", "Blue screens"],
        what: [
            "Windows остановилась из-за критической ошибки. Чаще всего виноват драйвер или память.",
            "Windows stopped on a critical error. Usually a driver or the memory.",
        ],
        advice: [
            "Установите обновления Windows и драйверов. Если повторяется — проверьте память («Диагностика памяти Windows»).",
            "Install Windows and driver updates. If it repeats, run Windows Memory Diagnostic.",
        ],
        open: "update",
    },
    Kind {
        id: "disk_errors",
        ids: &[7, 51, 153],
        provider: "disk",
        severity: "bad",
        title: ["Ошибки диска", "Disk errors"],
        what: [
            "Диск не смог прочитать или записать данные с первого раза. Возможен износ диска или плохой кабель; событие бывает и от отключённой на ходу флешки.",
            "A drive failed to read or write at the first attempt. It may be wear or a bad cable; a USB stick pulled out early also causes it.",
        ],
        advice: [
            "Сначала скопируйте важные файлы на другой диск. Затем проверьте диск: свойства диска → «Сервис» → «Проверить».",
            "Back up important files first. Then check the drive: drive properties → Tools → Check.",
        ],
        open: "events",
    },
    Kind {
        id: "hardware_errors",
        ids: &[17, 18, 19],
        provider: "Microsoft-Windows-WHEA-Logger",
        severity: "warn",
        title: ["Аппаратные ошибки", "Hardware errors"],
        what: [
            "Процессор, память или шина сообщили об ошибке (часто исправленной).",
            "The processor, memory or a bus reported an error (often a corrected one).",
        ],
        advice: [
            "Отключите разгон, обновите BIOS и драйверы чипсета. Если ошибок много — покажите компьютер мастеру.",
            "Turn off overclocking, update the BIOS and chipset drivers. If there are many, have the computer checked.",
        ],
        open: "events",
    },
];

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Частые коды остановки: названия из документации Windows.
fn stop_name(code: u64) -> Option<&'static str> {
    Some(match code {
        0x0A => "IRQL_NOT_LESS_OR_EQUAL",
        0x1A => "MEMORY_MANAGEMENT",
        0x1E => "KMODE_EXCEPTION_NOT_HANDLED",
        0x3B => "SYSTEM_SERVICE_EXCEPTION",
        0x50 => "PAGE_FAULT_IN_NONPAGED_AREA",
        0x7A => "KERNEL_DATA_INPAGE_ERROR",
        0x7E => "SYSTEM_THREAD_EXCEPTION_NOT_HANDLED",
        0x9F => "DRIVER_POWER_STATE_FAILURE",
        0xD1 => "DRIVER_IRQL_NOT_LESS_OR_EQUAL",
        0xEF => "CRITICAL_PROCESS_DIED",
        0x116 => "VIDEO_TDR_FAILURE",
        0x124 => "WHEA_UNCORRECTABLE_ERROR",
        0x133 => "DPC_WATCHDOG_VIOLATION",
        0x139 => "KERNEL_SECURITY_CHECK_FAILURE",
        0x154 => "UNEXPECTED_STORE_EXCEPTION",
        _ => return None,
    })
}

/// Только системный дамп: `MEMORY.DMP` или файл прямо в `Minidump` папки Windows. Другие пути не показываются.
fn dump_path(raw: &str, windows: &str) -> Option<String> {
    let low = raw.to_lowercase();
    let rest = low.strip_prefix(&format!("{}\\", windows.to_lowercase()))?;
    let ok = rest == "memory.dmp"
        || rest
            .strip_prefix("minidump\\")
            .is_some_and(|n| n.ends_with(".dmp") && !n.contains(['\\', '/', '"']) && n.len() > 4);
    ok.then(|| raw.to_string())
}

fn windows_dir() -> String {
    std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())
}

/// Подробности одного события: время, код остановки, дамп, номер диска.
fn detail(kind: &str, id: u64, item: &Value) -> Value {
    let a = item["a"].as_str().unwrap_or("").trim();
    let mut out = json!({ "at": item["at"].as_u64().unwrap_or(0), "event_id": id });
    let code = match kind {
        "unexpected_shutdown" => a.parse::<u64>().ok(),
        "blue_screen" => a
            .strip_prefix("0x")
            .and_then(|h| h.split(|c: char| !c.is_ascii_hexdigit()).next())
            .and_then(|h| u64::from_str_radix(h, 16).ok()),
        _ => None,
    };
    if let Some(code) = code {
        out["code"] = json!(format!("0x{code:X}"));
        out["code_name"] = json!(stop_name(code));
    }
    if kind == "blue_screen" {
        if let Some(file) = dump_path(item["b"].as_str().unwrap_or("").trim(), &windows_dir()) {
            // Без прав администратора файл может не читаться: «нет» — только если его точно нет.
            out["dump_gone"] =
                json!(std::fs::metadata(&file)
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound));
            out["dump"] = json!(file);
        }
    }
    if kind == "disk_errors" {
        if let Some(n) = a
            .strip_prefix(r"\Device\Harddisk")
            .and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next())
            .and_then(|n| n.parse::<u32>().ok())
        {
            out["disk"] = json!(n);
        }
    }
    out
}

/// Дамп из последнего отчёта по имени файла: путь из запроса не принимается.
pub(super) fn dump_of(name: &str) -> Option<std::path::PathBuf> {
    let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache.as_ref()?.1["findings"]
        .as_array()?
        .iter()
        .flat_map(|f| f["events"].as_array().into_iter().flatten())
        .filter_map(|e| e["dump"].as_str())
        .find(|p| p.rsplit('\\').next() == Some(name))
        .map(std::path::PathBuf::from)
}

/// Разбор ответа скрипта в находки с пояснениями.
fn report(raw: &Value, now: u64) -> Value {
    let events = raw["events"].as_array().cloned().unwrap_or_default();
    let findings: Vec<Value> = KINDS
        .iter()
        .filter_map(|k| {
            let (mut count, mut last) = (0u64, 0u64);
            for e in &events {
                if e["provider"].as_str() == Some(k.provider)
                    && e["id"].as_u64().is_some_and(|id| k.ids.contains(&id))
                {
                    count += e["count"].as_u64().unwrap_or(0);
                    last = last.max(e["last"].as_u64().unwrap_or(0));
                }
            }
            (count > 0).then(|| {
                let mut list: Vec<Value> = events
                    .iter()
                    .filter(|e| {
                        e["provider"].as_str() == Some(k.provider)
                            && e["id"].as_u64().is_some_and(|id| k.ids.contains(&id))
                    })
                    .flat_map(|e| {
                        let id = e["id"].as_u64().unwrap_or(0);
                        e["items"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(move |i| detail(k.id, id, i))
                    })
                    .collect();
                list.sort_by_key(|e| std::cmp::Reverse(e["at"].as_u64().unwrap_or(0)));
                list.truncate(10);
                json!({
                    "id": k.id, "severity": k.severity, "count": count, "last": last,
                    "title": k.title[0], "title_en": k.title[1],
                    "what": k.what[0], "what_en": k.what[1],
                    "advice": k.advice[0], "advice_en": k.advice[1],
                    "open": k.open, "event_ids": k.ids, "events": list,
                })
            })
        })
        .collect();
    let boot = raw["boot"].as_u64().filter(|b| *b > 0 && *b <= now);
    json!({
        "supported": true,
        "days": DAYS,
        "checked_at": now,
        "uptime_secs": boot.map(|b| now - b),
        // Что прочитать не удалось: «ничего не найдено» тогда не значит «всё хорошо».
        "incomplete": raw["errors"].as_array().is_some_and(|e| !e.is_empty()),
        "findings": findings,
    })
}

fn read_events() -> Option<Value> {
    let out = WindowsOps::output(&powershell_argv(HEALTH_PS)).ok()?;
    serde_json::from_slice(&out.stdout).ok()
}

type Cache = Mutex<Option<(Instant, Value)>>;

/// Отчёт из запаса или новое чтение. Замок на время чтения не держится: оно длится десятки секунд, а остальные
/// запросы должны получать прежний отчёт сразу.
fn cached(cache: &Cache, refresh: bool, read: impl FnOnce() -> Option<Value>) -> Value {
    let lock = || cache.lock().unwrap_or_else(|e| e.into_inner());
    if !refresh {
        if let Some((at, value)) = lock().as_ref() {
            if at.elapsed() < CACHE_TTL {
                return value.clone();
            }
        }
    }
    match read() {
        Some(value) => {
            *lock() = Some((Instant::now(), value.clone()));
            value
        }
        None => json!({ "supported": true, "failed": true, "findings": [] }),
    }
}

static CACHE: Cache = Mutex::new(None);

/// Отчёт о здоровье; повторное чтение журнала — не чаще раза в час, если не попросили явно.
pub fn health(refresh: bool) -> Value {
    if !cfg!(windows) {
        return json!({ "supported": false, "findings": [] });
    }
    cached(&CACHE, refresh, || {
        read_events().map(|raw| report(&raw, now_secs()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_grouped_by_provider_and_id() {
        let raw = json!({
            "boot": 900,
            "errors": [],
            "events": [
                { "provider": "disk", "id": 7, "count": 2, "last": 100 },
                { "provider": "disk", "id": 153, "count": 3, "last": 200 },
                // тот же номер у другого источника — не диск
                { "provider": "Other", "id": 7, "count": 50, "last": 999 },
                { "provider": "Microsoft-Windows-Kernel-Power", "id": 41, "count": 1, "last": 50 }
            ]
        });
        let r = report(&raw, 1000);
        assert_eq!(r["uptime_secs"], 100);
        assert_eq!(r["incomplete"], false);
        let f = r["findings"].as_array().unwrap();
        assert_eq!(f.len(), 2);
        let disk = f.iter().find(|x| x["id"] == "disk_errors").unwrap();
        assert_eq!(disk["count"], 5);
        assert_eq!(disk["last"], 200);
    }

    #[test]
    fn events_carry_stop_code_system_dump_and_disk_number() {
        let w = windows_dir();
        let raw = json!({ "errors": [], "events": [
            { "provider": "Microsoft-Windows-WER-SystemErrorReporting", "id": 1001, "count": 1, "last": 5,
              "items": [{ "at": 5, "a": "0x0000009f (0x3, 0x1, 0x2, 0x4)", "b": format!("{w}\\Minidump\\010125-1.dmp") }] },
            { "provider": "Microsoft-Windows-Kernel-Power", "id": 41, "count": 1, "last": 6,
              "items": [{ "at": 6, "a": "0", "b": "" }] },
            { "provider": "disk", "id": 7, "count": 1, "last": 7,
              "items": [{ "at": 7, "a": r"\Device\Harddisk2\DR2", "b": "" }] },
        ]});
        let r = report(&raw, 10);
        let f = r["findings"].as_array().unwrap();
        let get = |id: &str| f.iter().find(|x| x["id"] == id).unwrap()["events"][0].clone();
        assert_eq!(get("blue_screen")["code"], "0x9F");
        assert_eq!(
            get("blue_screen")["code_name"],
            "DRIVER_POWER_STATE_FAILURE"
        );
        assert!(get("blue_screen")["dump"]
            .as_str()
            .unwrap()
            .ends_with("010125-1.dmp"));
        assert_eq!(get("blue_screen")["dump_gone"], true);
        assert_eq!(get("unexpected_shutdown")["code"], "0x0");
        assert_eq!(get("disk_errors")["disk"], 2);
        // Чужие пути не показываются.
        for bad in [
            r"C:\Users\u\a.dmp",
            r"C:\Windows\Minidump\..\x.dmp",
            r"C:\Windows\notepad.exe",
        ] {
            assert_eq!(dump_path(bad, r"C:\Windows"), None, "{bad}");
        }
    }

    #[test]
    fn the_cache_is_not_locked_while_the_log_is_read() {
        let cache: Cache = Mutex::new(None);
        let first = cached(&cache, false, || {
            assert!(cache.try_lock().is_ok(), "замок на время чтения отпущен");
            Some(json!(1))
        });
        assert_eq!(first, json!(1));
        assert_eq!(cached(&cache, false, || panic!("из запаса")), json!(1));
        assert_eq!(cached(&cache, true, || None)["failed"], true);
        assert_eq!(cached(&cache, false, || panic!("запас цел")), json!(1));
    }

    #[test]
    fn unreadable_log_is_reported_as_incomplete() {
        let r = report(&json!({ "events": [], "errors": ["disk"] }), 1000);
        assert_eq!(r["incomplete"], true);
        assert!(r["uptime_secs"].is_null());
        assert!(!super::super::command_protected(&powershell_argv(
            HEALTH_PS
        )));
        assert!(!HEALTH_PS.contains('"'));
    }
}
