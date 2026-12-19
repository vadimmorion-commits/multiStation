//! Помощь с ОС (только Windows для системных изменений): встроенный каталог
//! твиков с описанием рисков, журналом и откатом, проверка питания и батареи
//! перед рискованными операциями, анализ диска (крупные файлы, дубли,
//! снимки размеров и вкладки «Новые / Выросли»), рекомендации по драйверам
//! и сводка «Состояние компьютера». Произвольные команды через API не
//! принимаются: только идентификаторы из каталога.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

pub const BATTERY_THRESHOLD_SETTING: &str = "syshelp_battery_threshold";
pub const DEFAULT_BATTERY_THRESHOLD: i64 = 30;
/// Износ выше 40 % (осталось меньше 60 % проектной ёмкости) — батарея ненадёжна.
pub const WORN_HEALTHY_BELOW_PERCENT: f64 = 60.0;
pub const MIN_DUP_SIZE: u64 = 1024;
pub const MAX_SCAN_ENTRIES: usize = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    Low,
    Medium,
    High,
}

impl Risk {
    pub fn as_str(self) -> &'static str {
        match self {
            Risk::Low => "low",
            Risk::Medium => "medium",
            Risk::High => "high",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegKind {
    Dword,
    Sz,
}

#[derive(Clone, Debug)]
pub enum TweakKind {
    Registry {
        hive: &'static str,
        path: &'static str,
        name: &'static str,
        kind: RegKind,
        on: &'static str,
    },
    Command {
        on: &'static [&'static [&'static str]],
        off: &'static [&'static [&'static str]],
    },
}

#[derive(Clone, Debug)]
pub struct Tweak {
    pub id: &'static str,
    pub title: &'static str,
    pub what: &'static str,
    pub benefit: &'static str,
    pub risk: Risk,
    pub risk_note: &'static str,
    pub reversible: bool,
    pub duration_secs: u32,
    pub kind: TweakKind,
}

const CATALOG: &[Tweak] = &[
    Tweak {
        id: "disable_telemetry_policy",
        title: "Отключить телеметрию (политика)",
        what: "Параметр AllowTelemetry = 0 в политике DataCollection.",
        benefit: "Меньше служебного трафика и фоновой нагрузки.",
        risk: Risk::Medium,
        risk_note: "Канал обновлений остаётся рабочим; откат возвращает прежнее значение.",
        reversible: true,
        duration_secs: 5,
        kind: TweakKind::Registry {
            hive: "HKLM",
            path: r"SOFTWARE\Policies\Microsoft\Windows\DataCollection",
            name: "AllowTelemetry",
            kind: RegKind::Dword,
            on: "0",
        },
    },
    Tweak {
        id: "disable_diagtrack",
        title: "Остановить службу DiagTrack",
        what: "Служба «Совместимость приложений» (телеметрия) останавливается и переводится в отключённые.",
        benefit: "Освобождает память и процессор на слабом ПК.",
        risk: Risk::High,
        risk_note: "Изменение системной службы; откат включает службу обратно.",
        reversible: true,
        duration_secs: 20,
        kind: TweakKind::Command {
            on: &[
                &["sc.exe", "stop", "DiagTrack"],
                &["sc.exe", "config", "DiagTrack", "start=", "disabled"],
            ],
            off: &[
                &["sc.exe", "config", "DiagTrack", "start=", "demand"],
                &["sc.exe", "start", "DiagTrack"],
            ],
        },
    },
    Tweak {
        id: "disable_consumer_features",
        title: "Отключить предлагаемые приложения и советы",
        what: "ContentDeliveryAllowed = 0 в настройках текущего пользователя.",
        benefit: "Меньше фоновых загрузок и рекламы в меню «Пуск».",
        risk: Risk::Medium,
        risk_note: "Затрагивает только текущего пользователя; откат возвращает прежнее значение.",
        reversible: true,
        duration_secs: 5,
        kind: TweakKind::Registry {
            hive: "HKCU",
            path: r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
            name: "ContentDeliveryAllowed",
            kind: RegKind::Dword,
            on: "0",
        },
    },
    Tweak {
        id: "disable_ads_id",
        title: "Отключить идентификатор рекламы",
        what: "AdvertisingInfo\\Enabled = 0 для текущего пользователя.",
        benefit: "Приложения не используют рекламный идентификатор.",
        risk: Risk::Medium,
        risk_note: "Только параметр пользователя; откат возвращает прежнее значение.",
        reversible: true,
        duration_secs: 5,
        kind: TweakKind::Registry {
            hive: "HKCU",
            path: r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo",
            name: "Enabled",
            kind: RegKind::Dword,
            on: "0",
        },
    },
    Tweak {
        id: "disable_background_apps",
        title: "Запретить фоновые приложения",
        what: "GlobalUserDisabled = 1 в BackgroundAccessApplications.",
        benefit: "Фоновые приложения не запускаются и не расходуют батарею.",
        risk: Risk::Medium,
        risk_note: "Уведомления некоторых магазинных приложений могут перестать приходить; откат возвращает значение.",
        reversible: true,
        duration_secs: 5,
        kind: TweakKind::Registry {
            hive: "HKCU",
            path: r"Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications",
            name: "GlobalUserDisabled",
            kind: RegKind::Dword,
            on: "1",
        },
    },
    Tweak {
        id: "disable_game_bar",
        title: "Отключить игровую панель",
        what: "AppCaptureEnabled = 0 в GameDVR.",
        benefit: "Небольшая экономия ресурсов, если панель не используется.",
        risk: Risk::Low,
        risk_note: "Запись игры через игровую панель перестанет работать; откат возвращает значение.",
        reversible: true,
        duration_secs: 5,
        kind: TweakKind::Registry {
            hive: "HKCU",
            path: r"Software\Microsoft\Windows\CurrentVersion\GameDVR",
            name: "AppCaptureEnabled",
            kind: RegKind::Dword,
            on: "0",
        },
    },
    Tweak {
        id: "disable_start_tips",
        title: "Отключить подсказки и рекомендации в «Пуске»",
        what: "SubscribedContent-338389Enabled = 0.",
        benefit: "Меньше лишних карточек и фоновых загрузок.",
        risk: Risk::Low,
        risk_note: "Только оформление; откат возвращает значение.",
        reversible: true,
        duration_secs: 5,
        kind: TweakKind::Registry {
            hive: "HKCU",
            path: r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager",
            name: "SubscribedContent-338389Enabled",
            kind: RegKind::Dword,
            on: "0",
        },
    },
    Tweak {
        id: "disable_delivery_optimization",
        title: "Отключить раздачу обновлений другим ПК",
        what: "Политика DeliveryOptimization\\DODownloadMode = 0.",
        benefit: "ПК не раздаёт и не скачивает обновления у соседних устройств.",
        risk: Risk::Medium,
        risk_note: "Обновления скачиваются только с серверов Microsoft; откат удаляет политику.",
        reversible: true,
        duration_secs: 5,
        kind: TweakKind::Registry {
            hive: "HKLM",
            path: r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization",
            name: "DODownloadMode",
            kind: RegKind::Dword,
            on: "0",
        },
    },
    Tweak {
        id: "disable_cortana_policy",
        title: "Отключить Cortana (политика)",
        what: "Политика Windows Search\\AllowCortana = 0.",
        benefit: "Меньше фоновой активности поискового помощника.",
        risk: Risk::Medium,
        risk_note: "Голосовой помощник перестанет отвечать; откат удаляет политику.",
        reversible: true,
        duration_secs: 5,
        kind: TweakKind::Registry {
            hive: "HKLM",
            path: r"SOFTWARE\Policies\Microsoft\Windows\Windows Search",
            name: "AllowCortana",
            kind: RegKind::Dword,
            on: "0",
        },
    },
    Tweak {
        id: "disable_hibernation",
        title: "Отключить гибернацию",
        what: "powercfg /h off освобождает hiberfil.sys.",
        benefit: "Освобождает на диске объём, сравнимый с оперативной памятью.",
        risk: Risk::High,
        risk_note: "Гибернация и быстрый запуск перестанут работать; откат включает её обратно.",
        reversible: true,
        duration_secs: 10,
        kind: TweakKind::Command {
            on: &[&["powercfg.exe", "/h", "off"]],
            off: &[&["powercfg.exe", "/h", "on"]],
        },
    },
];

pub fn catalog() -> &'static [Tweak] {
    CATALOG
}

pub fn find_tweak(id: &str) -> Option<&'static Tweak> {
    CATALOG.iter().find(|t| t.id == id)
}

/// Пакет «слабый ПК»: набор безопасных пользовательских и политических твиков.
pub fn weak_pc_package() -> &'static [&'static str] {
    &[
        "disable_telemetry_policy",
        "disable_consumer_features",
        "disable_ads_id",
        "disable_background_apps",
        "disable_game_bar",
        "disable_start_tips",
        "disable_delivery_optimization",
        "disable_cortana_policy",
    ]
}

pub fn tweak_json(t: &Tweak) -> Value {
    json!({
        "id": t.id,
        "title": t.title,
        "description": t.what,
        "benefit": t.benefit,
        "risk": t.risk.as_str(),
        "risk_note": t.risk_note,
        "reversible": t.reversible,
        "duration_secs": t.duration_secs,
        "windows_only": true,
    })
}

// ---------------------------------------------------------------------------
// Питание и батарея

#[derive(Clone, Debug, Default)]
pub struct PowerReading {
    /// "ac" | "battery" | "unknown"
    pub source: String,
    pub percent: Option<f64>,
    /// Полная ёмкость к проектной, в процентах (100 — новая батарея).
    pub health_percent: Option<f64>,
    /// Оценка ОС (только как подсказка).
    pub os_est_remaining_min: Option<f64>,
    /// Измеренная нами скорость разряда, % в минуту.
    pub discharge_per_min: Option<f64>,
}

impl PowerReading {
    pub fn on_battery(&self) -> bool {
        self.source == "battery"
    }

    /// Износ выше 40 %: даже средний риск требует подтверждения.
    pub fn worn(&self) -> bool {
        self.health_percent.map(|h| h < WORN_HEALTHY_BELOW_PERCENT).unwrap_or(false)
    }

    /// Собственная оценка оставшегося времени по реальной скорости разряда.
    pub fn own_remaining_min(&self) -> Option<f64> {
        match (self.percent, self.discharge_per_min) {
            (Some(p), Some(rate)) if rate > 0.0 => Some(p / rate),
            _ => None,
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "source": self.source,
            "percent": self.percent,
            "health_percent": self.health_percent,
            "worn": self.worn(),
            "os_estimate_min": self.os_est_remaining_min,
            "discharge_per_min": self.discharge_per_min,
            "own_estimate_min": self.own_remaining_min(),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum PowerDecision {
    Allow,
    Warn(String),
    Block(String),
}

/// Замеры заряда во времени: по ним считается реальная скорость разряда.
fn power_samples() -> &'static Mutex<Vec<(i64, f64)>> {
    static SAMPLES: OnceLock<Mutex<Vec<(i64, f64)>>> = OnceLock::new();
    SAMPLES.get_or_init(|| Mutex::new(Vec::new()))
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn record_reading(mut reading: PowerReading, now: i64) -> PowerReading {
    if let (true, Some(p)) = (reading.on_battery(), reading.percent) {
        let mut samples = power_samples().lock().expect("power lock");
        samples.push((now, p));
        // Оставляем последний час замеров.
        samples.retain(|(t, _)| now - *t <= 3600);
        if let Some(&(t0, p0)) = samples.iter().find(|(t, _)| now - *t >= 60) {
            let minutes = (now - t0) as f64 / 60.0;
            if minutes > 0.0 && p0 > p {
                reading.discharge_per_min = Some((p0 - p) / minutes);
            }
        }
    }
    reading
}

/// Правило проверки питания перед операцией (см. раздел 2.3 плана).
pub fn check_power(risk: Risk, duration_secs: u32, reading: &PowerReading, confirmed: bool) -> PowerDecision {
    if risk == Risk::Low {
        return PowerDecision::Allow;
    }
    let duration_min = duration_secs as f64 / 60.0;
    let remaining = reading.own_remaining_min();
    let too_short = remaining.map(|r| r < duration_min * 2.0 + 1.0).unwrap_or(false);
    let worn_block = reading.on_battery() && (reading.worn() || too_short);
    match risk {
        Risk::High => {
            if reading.on_battery() {
                if confirmed {
                    return PowerDecision::Allow;
                }
                let reason = if worn_block {
                    "батарея изношена или её заряда может не хватить на операцию"
                } else {
                    "устройство работает от батареи"
                };
                return PowerDecision::Block(format!(
                    "{reason}: отключение питания в середине операции может повредить систему или драйвер. Подключите зарядку или подтвердите риск (confirm_battery=true)."
                ));
            }
            PowerDecision::Allow
        }
        Risk::Medium => {
            if !reading.on_battery() {
                return PowerDecision::Allow;
            }
            if worn_block {
                if confirmed {
                    return PowerDecision::Allow;
                }
                return PowerDecision::Block(
                    "батарея изношена или её заряда может не хватить на операцию: подтвердите риск (confirm_battery=true).".to_string(),
                );
            }
            PowerDecision::Warn(
                "Устройство работает от батареи. Подключите зарядку, чтобы отключение питания не прервало изменение.".to_string(),
            )
        }
        Risk::Low => PowerDecision::Allow,
    }
}

/// Фоновая задача без риска для системы (скан диска, снимки размеров):
/// на батарее ниже порога или с изношенной батареей не запускается.
pub fn background_allowed(reading: &PowerReading, threshold_percent: i64) -> bool {
    if !reading.on_battery() {
        return true;
    }
    if reading.worn() {
        return false;
    }
    match reading.percent {
        Some(p) => p >= threshold_percent as f64,
        None => true,
    }
}

pub fn battery_threshold(node: &Arc<Node>) -> i64 {
    node.get_setting(BATTERY_THRESHOLD_SETTING)
        .ok()
        .flatten()
        .and_then(|v| v.parse::<i64>().ok())
        .filter(|v| (0..=100).contains(v))
        .unwrap_or(DEFAULT_BATTERY_THRESHOLD)
}

// ---------------------------------------------------------------------------
// Операции с системой: реальные (Windows) и подменяемые в тестах

pub trait SystemOps: Send + Sync {
    fn is_windows(&self) -> bool {
        cfg!(windows)
    }
    fn read_registry(&self, hive: &str, path: &str, name: &str) -> Result<Option<String>, String>;
    fn write_registry(&self, hive: &str, path: &str, name: &str, kind: RegKind, value: Option<&str>) -> Result<(), String>;
    fn run_command(&self, argv: &[&str]) -> Result<(), String>;
    fn battery(&self) -> PowerReading;
    fn problem_devices(&self) -> Result<Vec<(String, String, String)>, String>;
}

pub struct WindowsOps;

impl WindowsOps {
    fn reg_key(hive: &str, path: &str) -> String {
        format!("{hive}\\{path}")
    }

    fn run(argv: &[&str]) -> Result<String, String> {
        let out = std::process::Command::new(argv[0])
            .args(&argv[1..])
            .output()
            .map_err(|e| format!("{}: {e}", argv[0]))?;
        if !out.status.success() {
            return Err(format!(
                "{} exited {:?}: {}",
                argv[0],
                out.status.code(),
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    }
}

impl SystemOps for WindowsOps {
    fn read_registry(&self, hive: &str, path: &str, name: &str) -> Result<Option<String>, String> {
        if !cfg!(windows) {
            return Err("registry is available only on Windows".to_string());
        }
        let key = Self::reg_key(hive, path);
        let out = std::process::Command::new("reg.exe")
            .args(["query", &key, "/v", name])
            .output()
            .map_err(|e| format!("reg query: {e}"))?;
        if !out.status.success() {
            // Значения нет — это не ошибка: откат должен его удалить.
            return Ok(None);
        }
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            let trimmed = line.trim();
            if !trimmed.starts_with(name) {
                continue;
            }
            let mut parts = trimmed.split_whitespace();
            let _ = parts.next();
            let kind = parts.next().unwrap_or("");
            let raw = parts.collect::<Vec<&str>>().join(" ");
            if kind.eq_ignore_ascii_case("REG_DWORD") {
                let hex = raw.trim_start_matches("0x").trim_start_matches("0X");
                return Ok(Some(u64::from_str_radix(hex, 16).unwrap_or(0).to_string()));
            }
            return Ok(Some(raw));
        }
        Ok(None)
    }

    fn write_registry(&self, hive: &str, path: &str, name: &str, kind: RegKind, value: Option<&str>) -> Result<(), String> {
        if !cfg!(windows) {
            return Err("registry is available only on Windows".to_string());
        }
        let key = Self::reg_key(hive, path);
        match value {
            Some(v) => {
                let kind_arg = match kind {
                    RegKind::Dword => "REG_DWORD",
                    RegKind::Sz => "REG_SZ",
                };
                Self::run(&["reg.exe", "add", &key, "/v", name, "/t", kind_arg, "/d", v, "/f"]).map(|_| ())
            }
            None => {
                // Отсутствующее значение — уже удалено.
                let _ = std::process::Command::new("reg.exe")
                    .args(["delete", &key, "/v", name, "/f"])
                    .output();
                Ok(())
            }
        }
    }

    fn run_command(&self, argv: &[&str]) -> Result<(), String> {
        if !cfg!(windows) {
            return Err("system commands are available only on Windows".to_string());
        }
        Self::run(argv).map(|_| ())
    }

    fn battery(&self) -> PowerReading {
        if !cfg!(windows) {
            return PowerReading { source: "unknown".to_string(), ..Default::default() };
        }
        let ps = r#"$b = Get-CimInstance Win32_Battery -ErrorAction SilentlyContinue | Select-Object -First 1;
$sd = Get-CimInstance -Namespace root\wmi -ClassName BatteryStaticData -ErrorAction SilentlyContinue | Select-Object -First 1;
$fc = Get-CimInstance -Namespace root\wmi -ClassName BatteryFullChargedCapacity -ErrorAction SilentlyContinue | Select-Object -First 1;
[pscustomobject]@{ pct = $b.EstimatedChargeRemaining; status = $b.BatteryStatus; design = $sd.DesignedCapacity; full = $fc.FullChargedCapacity } | ConvertTo-Json -Compress"#;
        let out = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", ps])
            .output();
        let Ok(out) = out else {
            return PowerReading { source: "unknown".to_string(), ..Default::default() };
        };
        let Ok(v) = serde_json::from_slice::<Value>(&out.stdout) else {
            return PowerReading { source: "unknown".to_string(), ..Default::default() };
        };
        let pct = v.get("pct").and_then(|x| x.as_f64());
        let status = v.get("status").and_then(|x| x.as_i64()).unwrap_or(0);
        if pct.is_none() {
            // Нет батареи — настольный ПК от сети.
            return PowerReading { source: "unknown".to_string(), ..Default::default() };
        }
        // Win32_Battery.BatteryStatus: 1,4,5 — разрядка/низкий заряд;
        // 2,3,6..9,11 — питание от сети или зарядка; 10 и прочее — неизвестно.
        let source = match status {
            1 | 4 | 5 => "battery",
            2 | 3 | 6 | 7 | 8 | 9 | 11 => "ac",
            _ => "unknown",
        };
        let design = v.get("design").and_then(|x| x.as_f64());
        let full = v.get("full").and_then(|x| x.as_f64());
        let health_percent = match (design, full) {
            (Some(d), Some(f)) if d > 0.0 => Some((f / d * 100.0).clamp(0.0, 200.0)),
            _ => None,
        };
        PowerReading {
            source: source.to_string(),
            percent: pct,
            health_percent,
            os_est_remaining_min: None,
            discharge_per_min: None,
        }
    }

    fn problem_devices(&self) -> Result<Vec<(String, String, String)>, String> {
        if !cfg!(windows) {
            return Err("drivers are available only on Windows".to_string());
        }
        let ps = "Get-PnpDevice -Status Error,Unknown -ErrorAction SilentlyContinue | Select-Object FriendlyName,InstanceId,Status | ConvertTo-Json -Compress";
        let out = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", ps])
            .output()
            .map_err(|e| format!("powershell: {e}"))?;
        if !out.status.success() {
            return Err("powershell failed".to_string());
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let v: Value = serde_json::from_str(trimmed).map_err(|e| format!("powershell json: {e}"))?;
        let list = if v.is_array() { v.as_array().cloned().unwrap_or_default() } else { vec![v] };
        Ok(list
            .into_iter()
            .map(|item| {
                (
                    item.get("FriendlyName").and_then(|x| x.as_str()).unwrap_or("Устройство").to_string(),
                    item.get("InstanceId").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                    item.get("Status").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                )
            })
            .collect())
    }
}

pub fn real_ops() -> &'static WindowsOps {
    static OPS: OnceLock<WindowsOps> = OnceLock::new();
    OPS.get_or_init(|| WindowsOps)
}

pub fn current_power(ops: &dyn SystemOps) -> PowerReading {
    record_reading(ops.battery(), now_secs())
}

// ---------------------------------------------------------------------------
// Роль и журнал

fn require_adult(node: &Arc<Node>) -> AppResult<()> {
    if crate::location::current_role(node) != "adult" {
        return Err(AppError::forbidden("section is closed in the child profile"));
    }
    Ok(())
}

fn new_session_id(now: i64) -> String {
    let token = crate::crypto::random_token();
    format!("s{now}-{}", &token[..8.min(token.len())])
}

fn apply_one(
    node: &Arc<Node>,
    ops: &dyn SystemOps,
    tweak: &Tweak,
    session: &str,
    reading: &PowerReading,
    decision_warn: Option<String>,
) -> AppResult<Value> {
    let now = now_secs();
    let (before, after) = match &tweak.kind {
        TweakKind::Registry { hive, path, name, kind, on } => {
            let before = ops.read_registry(hive, path, name).map_err(AppError::internal)?;
            ops.write_registry(hive, path, name, *kind, Some(on)).map_err(AppError::internal)?;
            (before, Some(on.to_string()))
        }
        TweakKind::Command { on, .. } => {
            for argv in on.iter() {
                ops.run_command(argv).map_err(AppError::internal)?;
            }
            (None, Some("enabled".to_string()))
        }
    };
    let conn = node.db.lock().expect("db lock");
    conn.execute(
        "INSERT INTO syshelp_journal(tweak_id, session_id, action, risk, before_value, after_value, applied_at, rolled_back)
         VALUES(?1, ?2, 'apply', ?3, ?4, ?5, ?6, 0)",
        rusqlite::params![tweak.id, session, tweak.risk.as_str(), before, after, now],
    )?;
    let journal_id = conn.last_insert_rowid();
    conn.execute(
        "INSERT INTO syshelp_tweaks_state(tweak_id, enabled, journal_id, updated_at)
         VALUES(?1, 1, ?2, ?3)
         ON CONFLICT(tweak_id) DO UPDATE SET enabled = 1, journal_id = excluded.journal_id, updated_at = excluded.updated_at",
        rusqlite::params![tweak.id, journal_id, now],
    )?;
    drop(conn);
    Ok(json!({
        "tweak_id": tweak.id,
        "applied": true,
        "session_id": session,
        "journal_id": journal_id,
        "risk": tweak.risk.as_str(),
        "warning": decision_warn,
        "power": reading.to_json(),
    }))
}

fn rollback_one(node: &Arc<Node>, ops: &dyn SystemOps, tweak: &Tweak, before: Option<String>) -> AppResult<Value> {
    let now = now_secs();
    match &tweak.kind {
        TweakKind::Registry { hive, path, name, kind, .. } => {
            ops.write_registry(hive, path, name, *kind, before.as_deref()).map_err(AppError::internal)?;
        }
        TweakKind::Command { off, .. } => {
            for argv in off.iter() {
                ops.run_command(argv).map_err(AppError::internal)?;
            }
        }
    }
    let conn = node.db.lock().expect("db lock");
    let session: String = conn
        .query_row(
            "SELECT session_id FROM syshelp_tweaks_state s JOIN syshelp_journal j ON j.id = s.journal_id WHERE s.tweak_id = ?1",
            rusqlite::params![tweak.id],
            |r| r.get(0),
        )
        .unwrap_or_default();
    let session = if session.is_empty() { new_session_id(now) } else { session };
    conn.execute(
        "INSERT INTO syshelp_journal(tweak_id, session_id, action, risk, before_value, after_value, applied_at, rolled_back)
         VALUES(?1, ?2, 'rollback', ?3, ?4, NULL, ?5, 1)",
        rusqlite::params![tweak.id, session, tweak.risk.as_str(), before, now],
    )?;
    conn.execute(
        "UPDATE syshelp_journal SET rolled_back = 1 WHERE tweak_id = ?1 AND action = 'apply' AND rolled_back = 0",
        rusqlite::params![tweak.id],
    )?;
    conn.execute(
        "UPDATE syshelp_tweaks_state SET enabled = 0, journal_id = NULL, updated_at = ?1 WHERE tweak_id = ?2",
        rusqlite::params![now, tweak.id],
    )?;
    drop(conn);
    Ok(json!({ "tweak_id": tweak.id, "rolled_back": true, "session_id": session }))
}

fn require_windows_ops(ops: &dyn SystemOps) -> AppResult<()> {
    if !ops.is_windows() {
        return Err(AppError::bad_request("system changes are available only on Windows"));
    }
    Ok(())
}

/// Применяет твик из каталога с проверкой питания. Произвольных команд нет.
pub fn apply_tweak(node: &Arc<Node>, ops: &dyn SystemOps, id: &str, confirm_battery: bool, session: Option<&str>) -> AppResult<Value> {
    require_adult(node)?;
    require_windows_ops(ops)?;
    let tweak = find_tweak(id).ok_or_else(|| AppError::not_found("unknown tweak id"))?;
    let reading = current_power(ops);
    let warn = match check_power(tweak.risk, tweak.duration_secs, &reading, confirm_battery) {
        PowerDecision::Allow => None,
        PowerDecision::Warn(msg) => Some(msg),
        PowerDecision::Block(msg) => return Err(AppError::conflict(msg)),
    };
    let session = session.map(str::to_string).unwrap_or_else(|| new_session_id(now_secs()));
    apply_one(node, ops, tweak, &session, &reading, warn)
}

pub fn rollback_tweak(node: &Arc<Node>, ops: &dyn SystemOps, id: &str, confirm_battery: bool) -> AppResult<Value> {
    require_adult(node)?;
    require_windows_ops(ops)?;
    let tweak = find_tweak(id).ok_or_else(|| AppError::not_found("unknown tweak id"))?;
    let before: Option<String> = {
        let conn = node.db.lock().expect("db lock");
        let row: Option<(i64, i64)> = conn
            .query_row(
                "SELECT enabled, journal_id FROM syshelp_tweaks_state WHERE tweak_id = ?1",
                rusqlite::params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();
        match row {
            Some((1, jid)) => conn
                .query_row("SELECT before_value FROM syshelp_journal WHERE id = ?1", rusqlite::params![jid], |r| r.get(0))
                .ok(),
            _ => return Err(AppError::bad_request("tweak is not applied")),
        }
    };
    let reading = current_power(ops);
    match check_power(tweak.risk, tweak.duration_secs, &reading, confirm_battery) {
        PowerDecision::Allow | PowerDecision::Warn(_) => {}
        PowerDecision::Block(msg) => return Err(AppError::conflict(msg)),
    }
    rollback_one(node, ops, tweak, before)
}

/// Пакет «слабый ПК»: применяет набор твиков одной сессией (высокий риск при батарее).
pub fn apply_package(node: &Arc<Node>, ops: &dyn SystemOps, confirm_battery: bool) -> AppResult<Value> {
    require_adult(node)?;
    require_windows_ops(ops)?;
    let reading = current_power(ops);
    let total_duration: u32 = weak_pc_package().iter().filter_map(|id| find_tweak(id)).map(|t| t.duration_secs).sum();
    let warn = match check_power(Risk::High, total_duration, &reading, confirm_battery) {
        PowerDecision::Allow => None,
        PowerDecision::Warn(msg) => Some(msg),
        PowerDecision::Block(msg) => return Err(AppError::conflict(msg)),
    };
    let session = new_session_id(now_secs());
    let mut results = Vec::new();
    for id in weak_pc_package() {
        if let Some(tweak) = find_tweak(id) {
            let applied = apply_one(node, ops, tweak, &session, &reading, warn.clone())?;
            results.push(applied);
        }
    }
    Ok(json!({ "session_id": session, "package": "weak_pc", "applied": results, "warning": warn, "power": reading.to_json() }))
}

/// Откат всех твиков одной сессии (в обратном порядке применения).
pub fn rollback_session(node: &Arc<Node>, ops: &dyn SystemOps, session: &str, confirm_battery: bool) -> AppResult<Value> {
    require_adult(node)?;
    require_windows_ops(ops)?;
    let entries: Vec<(String, Option<String>, String)> = {
        let conn = node.db.lock().expect("db lock");
        let mut stmt = conn.prepare(
            "SELECT j.tweak_id, j.before_value, j.risk FROM syshelp_journal j
             JOIN syshelp_tweaks_state s ON s.tweak_id = j.tweak_id AND s.journal_id = j.id
             WHERE j.session_id = ?1 AND j.action = 'apply' AND j.rolled_back = 0 AND s.enabled = 1
             ORDER BY j.id DESC",
        )?;
        let rows = stmt.query_map(rusqlite::params![session], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    if entries.is_empty() {
        return Err(AppError::not_found("no applied tweaks in this session"));
    }
    let max_risk = if entries.len() > 1 || entries.iter().any(|(_, _, r)| r == "high") { Risk::High } else { Risk::Medium };
    let reading = current_power(ops);
    match check_power(max_risk, 10 * entries.len() as u32, &reading, confirm_battery) {
        PowerDecision::Allow | PowerDecision::Warn(_) => {}
        PowerDecision::Block(msg) => return Err(AppError::conflict(msg)),
    }
    let mut results = Vec::new();
    for (tweak_id, before, _) in entries {
        if let Some(tweak) = find_tweak(&tweak_id) {
            results.push(rollback_one(node, ops, tweak, before)?);
        }
    }
    Ok(json!({ "session_id": session, "rolled_back": results }))
}

pub fn journal(node: &Arc<Node>, limit: i64) -> AppResult<Value> {
    require_adult(node)?;
    let conn = node.db.lock().expect("db lock");
    let items: Vec<Value> = {
        let mut stmt = conn.prepare(
            "SELECT id, tweak_id, session_id, action, risk, before_value, after_value, applied_at, rolled_back
             FROM syshelp_journal ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(rusqlite::params![limit.clamp(1, 500)], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "tweak_id": r.get::<_, String>(1)?,
                "session_id": r.get::<_, String>(2)?,
                "action": r.get::<_, String>(3)?,
                "risk": r.get::<_, String>(4)?,
                "before_value": r.get::<_, Option<String>>(5)?,
                "after_value": r.get::<_, Option<String>>(6)?,
                "applied_at": r.get::<_, i64>(7)?,
                "rolled_back": r.get::<_, i64>(8)? != 0,
            }))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let applied: Vec<Value> = {
        let mut stmt2 = conn.prepare(
            "SELECT tweak_id, journal_id, updated_at FROM syshelp_tweaks_state WHERE enabled = 1 ORDER BY updated_at DESC",
        )?;
        let rows = stmt2.query_map([], |r| {
            Ok(json!({
                "tweak_id": r.get::<_, String>(0)?,
                "journal_id": r.get::<_, Option<i64>>(1)?,
                "updated_at": r.get::<_, i64>(2)?,
            }))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    drop(conn);
    Ok(json!({ "items": items, "applied": applied }))
}

// ---------------------------------------------------------------------------
// Анализ диска, дубли, снимки размеров

#[derive(Clone, Debug)]
pub struct DiskEntry {
    pub path: String,
    pub size: u64,
    pub mtime: i64,
}

fn walk(dir: &Path, out: &mut Vec<DiskEntry>, max_entries: usize) {
    if out.len() >= max_entries {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        if out.len() >= max_entries {
            return;
        }
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            walk(&path, out, max_entries);
        } else if meta.is_file() {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            out.push(DiskEntry { path: path.to_string_lossy().to_string(), size: meta.len(), mtime });
        }
    }
}

pub fn default_root() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn resolve_root(root: Option<&str>) -> PathBuf {
    match root {
        Some(r) if !r.trim().is_empty() => PathBuf::from(r),
        _ => default_root(),
    }
}

pub fn scan_disk(root: &Path, max_entries: usize) -> AppResult<Vec<DiskEntry>> {
    if !root.exists() {
        return Err(AppError::bad_request("root path does not exist"));
    }
    if !root.is_dir() {
        return Err(AppError::bad_request("root must be a directory"));
    }
    let mut out = Vec::new();
    walk(root, &mut out, max_entries.clamp(1, MAX_SCAN_ENTRIES));
    Ok(out)
}

pub fn largest(entries: &[DiskEntry], limit: usize) -> Vec<Value> {
    let mut sorted: Vec<&DiskEntry> = entries.iter().collect();
    sorted.sort_by(|a, b| b.size.cmp(&a.size));
    sorted
        .into_iter()
        .take(limit)
        .map(|e| json!({ "path": e.path, "size": e.size, "mtime": e.mtime }))
        .collect()
}

/// Дубли: файлы одного размера (не меньше `min_size`) с одинаковым содержимым.
pub fn duplicates(entries: &[DiskEntry], min_size: u64, limit_groups: usize) -> Vec<Value> {
    let mut by_size: HashMap<u64, Vec<&DiskEntry>> = HashMap::new();
    for e in entries {
        if e.size >= min_size {
            by_size.entry(e.size).or_default().push(e);
        }
    }
    let mut groups = Vec::new();
    for (size, files) in by_size {
        if files.len() < 2 {
            continue;
        }
        let mut by_hash: HashMap<String, Vec<&DiskEntry>> = HashMap::new();
        for f in files {
            if let Ok(bytes) = std::fs::read(&f.path) {
                by_hash.entry(crate::crypto::sha256_hex(&bytes)).or_default().push(f);
            }
        }
        for (_hash, same) in by_hash {
            if same.len() >= 2 {
                let wasted: u64 = size * (same.len() as u64 - 1);
                groups.push(json!({
                    "size": size,
                    "wasted": wasted,
                    "files": same.iter().map(|e| e.path.clone()).collect::<Vec<_>>(),
                    "recommendation": "deduplicate",
                }));
            }
        }
    }
    groups.sort_by(|a, b| b["wasted"].as_u64().cmp(&a["wasted"].as_u64()));
    groups.truncate(limit_groups);
    groups
}

/// Рекомендации по крупным файлам: удалить, перенести или дедуплицировать
/// (только карточки, ничего не удаляется).
pub fn recommendations(entries: &[DiskEntry], min_size: u64, limit: usize) -> Vec<Value> {
    let dup_paths: std::collections::HashSet<String> = duplicates(entries, min_size, 50)
        .into_iter()
        .flat_map(|g| g["files"].as_array().cloned().unwrap_or_default())
        .filter_map(|p| p.as_str().map(str::to_string))
        .collect();
    let mut sorted: Vec<&DiskEntry> = entries.iter().filter(|e| e.size >= min_size).collect();
    sorted.sort_by(|a, b| b.size.cmp(&a.size));
    sorted
        .into_iter()
        .take(limit)
        .map(|e| {
            let action = if dup_paths.contains(&e.path) { "deduplicate" } else { "move_or_delete" };
            let reason = match action {
                "deduplicate" => "есть такой же файл с тем же содержимым",
                _ => "крупный файл: проверьте, нужен ли он, перенесите или удалите вручную",
            };
            json!({ "path": e.path, "size": e.size, "action": action, "reason": reason })
        })
        .collect()
}

pub fn save_snapshot(node: &Arc<Node>, root: &Path) -> AppResult<Value> {
    let entries = scan_disk(root, MAX_SCAN_ENTRIES)?;
    let now = now_secs();
    let root_str = root.canonicalize().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| root.to_string_lossy().to_string());
    let conn = node.db.lock().expect("db lock");
    conn.execute("INSERT INTO syshelp_snapshots(root, created_at) VALUES(?1, ?2)", rusqlite::params![root_str, now])?;
    let snapshot_id = conn.last_insert_rowid();
    {
        let mut stmt = conn.prepare(
            "INSERT OR REPLACE INTO syshelp_snapshot_items(snapshot_id, path, size, mtime) VALUES(?1, ?2, ?3, ?4)",
        )?;
        for e in &entries {
            stmt.execute(rusqlite::params![snapshot_id, e.path, e.size as i64, e.mtime])?;
        }
    }
    drop(conn);
    Ok(json!({ "snapshot_id": snapshot_id, "root": root_str, "created_at": now, "files": entries.len() }))
}

pub fn snapshot_with_battery_check(node: &Arc<Node>, ops: &dyn SystemOps, root: &Path, force: bool) -> AppResult<Value> {
    require_adult(node)?;
    let reading = current_power(ops);
    let threshold = battery_threshold(node);
    if !force && !background_allowed(&reading, threshold) {
        return Err(AppError::conflict(format!(
            "фоновая задача не запускается на батарее (порог {threshold}% или изношенная батарея); подключите зарядку или подтвердите запуск"
        )));
    }
    save_snapshot(node, root)
}

/// Вставляет снимок с заданной меткой времени (для истории; в API не открыто).
pub fn save_snapshot_at(node: &Arc<Node>, root: &Path, created_at: i64) -> AppResult<i64> {
    let entries = scan_disk(root, MAX_SCAN_ENTRIES)?;
    let root_str = root.canonicalize().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| root.to_string_lossy().to_string());
    let conn = node.db.lock().expect("db lock");
    conn.execute("INSERT INTO syshelp_snapshots(root, created_at) VALUES(?1, ?2)", rusqlite::params![root_str, created_at])?;
    let snapshot_id = conn.last_insert_rowid();
    {
        let mut stmt = conn.prepare(
            "INSERT OR REPLACE INTO syshelp_snapshot_items(snapshot_id, path, size, mtime) VALUES(?1, ?2, ?3, ?4)",
        )?;
        for e in &entries {
            stmt.execute(rusqlite::params![snapshot_id, e.path, e.size as i64, e.mtime])?;
        }
    }
    Ok(snapshot_id)
}

fn snapshot_items(conn: &rusqlite::Connection, snapshot_id: i64) -> AppResult<HashMap<String, i64>> {
    let mut stmt = conn.prepare("SELECT path, size FROM syshelp_snapshot_items WHERE snapshot_id = ?1")?;
    let rows = stmt.query_map(rusqlite::params![snapshot_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
    let mut map = HashMap::new();
    for row in rows {
        let (p, s) = row?;
        map.insert(p, s);
    }
    Ok(map)
}

/// Сравнение снимков: «Новые» (нет в старом снимке) и «Выросли» (размер
/// больше, чем в старом). Старый снимок — самый свежий из тех, что старше
/// периода (week / month); новый — последний снимок этого же корня.
pub fn disk_changes(node: &Arc<Node>, root: &str, period: &str) -> AppResult<Value> {
    require_adult(node)?;
    let now = now_secs();
    let window = match period {
        "week" => 7 * 86400,
        "month" => 30 * 86400,
        _ => return Err(AppError::bad_request("period must be 'week' or 'month'")),
    };
    let root_path = resolve_root(Some(root));
    let root_norm = root_path
        .canonicalize()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| root_path.to_string_lossy().to_string());
    let conn = node.db.lock().expect("db lock");
    let old_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM syshelp_snapshots WHERE root = ?1 AND created_at <= ?2 ORDER BY created_at DESC, id DESC LIMIT 1",
            rusqlite::params![root_norm, now - window],
            |r| r.get(0),
        )
        .ok();
    let new_id: Option<i64> = conn
        .query_row(
            "SELECT id FROM syshelp_snapshots WHERE root = ?1 ORDER BY created_at DESC, id DESC LIMIT 1",
            rusqlite::params![root_norm],
            |r| r.get(0),
        )
        .ok();
    let (Some(old_id), Some(new_id)) = (old_id, new_id) else {
        return Err(AppError::bad_request("not enough snapshots for this period"));
    };
    if old_id == new_id {
        return Err(AppError::bad_request("not enough snapshots for this period"));
    }
    let old = snapshot_items(&conn, old_id)?;
    let new = snapshot_items(&conn, new_id)?;
    drop(conn);
    let mut fresh = Vec::new();
    let mut grown = Vec::new();
    for (path, size) in &new {
        match old.get(path) {
            None => fresh.push(json!({ "path": path, "size": size })),
            Some(old_size) if size > old_size => grown.push(json!({
                "path": path, "size": size, "old_size": old_size, "delta": size - old_size
            })),
            _ => {}
        }
    }
    let removed = old.keys().filter(|p| !new.contains_key(*p)).count();
    fresh.sort_by(|a, b| b["size"].as_i64().cmp(&a["size"].as_i64()));
    grown.sort_by(|a, b| b["delta"].as_i64().cmp(&a["delta"].as_i64()));
    fresh.truncate(200);
    grown.truncate(200);
    Ok(json!({
        "root": root_norm,
        "period": period,
        "old_snapshot_id": old_id,
        "new_snapshot_id": new_id,
        "new": fresh,
        "grown": grown,
        "removed_count": removed,
    }))
}

// ---------------------------------------------------------------------------
// Драйверы (только рекомендации) и «Состояние компьютера»

pub fn driver_recommendations(ops: &dyn SystemOps) -> AppResult<Value> {
    match ops.problem_devices() {
        Ok(devices) => {
            let items: Vec<Value> = devices
                .into_iter()
                .map(|(name, instance, status)| {
                    json!({
                        "device": name,
                        "instance_id": instance,
                        "status": status,
                        "recommendation": "Проверьте обновление драйвера через Центр обновления Windows или на сайте производителя устройства. Драйверы не устанавливаются автоматически.",
                        "action": "recommend_only",
                    })
                })
                .collect();
            Ok(json!({ "items": items, "note": "только рекомендации: установка драйверов не выполняется" }))
        }
        Err(err) => Ok(json!({ "items": [], "note": format!("список устройств недоступен: {err}") })),
    }
}

pub fn computer_status(node: &Arc<Node>, ops: &dyn SystemOps) -> AppResult<Value> {
    require_adult(node)?;
    let reading = current_power(ops);
    let now = now_secs();
    let (applied, journal_count, last_snapshot, snapshot_count) = {
        let conn = node.db.lock().expect("db lock");
        let applied: i64 = conn.query_row("SELECT COUNT(*) FROM syshelp_tweaks_state WHERE enabled = 1", [], |r| r.get(0))?;
        let journal_count: i64 = conn.query_row("SELECT COUNT(*) FROM syshelp_journal", [], |r| r.get(0))?;
        let last_snapshot: Option<i64> = conn.query_row("SELECT MAX(created_at) FROM syshelp_snapshots", [], |r| r.get(0)).ok().flatten();
        let snapshot_count: i64 = conn.query_row("SELECT COUNT(*) FROM syshelp_snapshots", [], |r| r.get(0))?;
        (applied, journal_count, last_snapshot, snapshot_count)
    };
    let info = crate::platform::info();
    Ok(json!({
        "os": info["os"],
        "is_windows": cfg!(windows),
        "role": crate::location::current_role(node),
        "power": reading.to_json(),
        "battery_threshold": battery_threshold(node),
        "background_allowed": background_allowed(&reading, battery_threshold(node)),
        "tweaks_applied": applied,
        "journal_entries": journal_count,
        "snapshots": snapshot_count,
        "last_snapshot_at": last_snapshot,
        "last_snapshot_age_secs": last_snapshot.map(|t| (now - t).max(0)),
        "system_changes_available": cfg!(windows),
    }))
}

pub fn settings(node: &Arc<Node>) -> AppResult<Value> {
    require_adult(node)?;
    Ok(json!({
        "battery_threshold": battery_threshold(node),
        "is_windows": cfg!(windows),
        "system_changes_available": cfg!(windows),
    }))
}

pub fn set_settings(node: &Arc<Node>, threshold: Option<i64>) -> AppResult<Value> {
    require_adult(node)?;
    if let Some(t) = threshold {
        if !(0..=100).contains(&t) {
            return Err(AppError::bad_request("battery_threshold must be 0..100"));
        }
        node.set_setting(BATTERY_THRESHOLD_SETTING, &t.to_string())?;
    }
    settings(node)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(source: &str, percent: Option<f64>, health: Option<f64>, discharge: Option<f64>) -> PowerReading {
        PowerReading {
            source: source.to_string(),
            percent,
            health_percent: health,
            os_est_remaining_min: None,
            discharge_per_min: discharge,
        }
    }

    #[test]
    fn catalog_ids_are_unique_and_reversible() {
        let mut ids = std::collections::HashSet::new();
        for t in catalog() {
            assert!(ids.insert(t.id), "duplicate tweak id {}", t.id);
            assert!(t.reversible, "tweak {} must be reversible", t.id);
            assert!(!t.risk_note.is_empty());
            assert!(t.duration_secs > 0);
        }
        for id in weak_pc_package() {
            let t = find_tweak(id).expect("package tweak exists");
            assert!(t.reversible);
        }
    }

    #[test]
    fn power_policy_rules() {
        let ac = reading("ac", Some(50.0), Some(100.0), None);
        assert_eq!(check_power(Risk::High, 20, &ac, false), PowerDecision::Allow);

        // Высокий риск на батарее — блок до явного подтверждения.
        let battery = reading("battery", Some(95.0), Some(100.0), None);
        assert!(matches!(check_power(Risk::High, 20, &battery, false), PowerDecision::Block(_)));
        assert_eq!(check_power(Risk::High, 20, &battery, true), PowerDecision::Allow);

        // Средний риск на здоровой батарее — предупреждение, но не блок.
        assert!(matches!(check_power(Risk::Medium, 5, &battery, false), PowerDecision::Warn(_)));

        // Изношенная батарея (>40 % износа): даже средний риск блокируется.
        let worn = reading("battery", Some(95.0), Some(55.0), None);
        assert!(matches!(check_power(Risk::Medium, 5, &worn, false), PowerDecision::Block(_)));
        assert_eq!(check_power(Risk::Medium, 5, &worn, true), PowerDecision::Allow);

        // Заряда по реальной скорости разряда не хватает на операцию.
        let draining = reading("battery", Some(30.0), Some(100.0), Some(10.0));
        assert!(matches!(check_power(Risk::Medium, 300, &draining, false), PowerDecision::Block(_)));

        // Низкий риск (чтение, анализ) — всегда можно.
        assert_eq!(check_power(Risk::Low, 5, &worn, false), PowerDecision::Allow);
    }

    #[test]
    fn background_tasks_respect_threshold_and_wear() {
        assert!(background_allowed(&reading("ac", None, None, None), 30));
        assert!(background_allowed(&reading("battery", Some(80.0), Some(100.0), None), 30));
        assert!(!background_allowed(&reading("battery", Some(20.0), Some(100.0), None), 30));
        assert!(!background_allowed(&reading("battery", Some(90.0), Some(50.0), None), 30), "worn battery blocks background");
        assert!(background_allowed(&reading("battery", None, None, None), 30));
    }

    #[test]
    fn own_remaining_estimate_uses_discharge_rate() {
        let r = reading("battery", Some(60.0), None, Some(2.0));
        assert_eq!(r.own_remaining_min(), Some(30.0));
        let r = reading("battery", Some(60.0), None, None);
        assert_eq!(r.own_remaining_min(), None);
    }
}
