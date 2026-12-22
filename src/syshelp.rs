//! Помощь с ОС (только Windows для системных изменений): встроенный каталог
//! твиков с описанием рисков, журналом и откатом, проверка питания и батареи
//! перед рискованными операциями, анализ диска (крупные файлы, дубли,
//! снимки размеров и вкладки «Новые / Выросли»), рекомендации по драйверам
//! и сводка «Состояние компьютера». Произвольные команды через API не
//! принимаются: только идентификаторы из каталога.
//!
//! Узел работает без прав администратора. Твики, которым они нужны (HKLM,
//! службы, гибернация), без прав не применяются и возвращают статус
//! `needs_admin`; остальные твики пакета применяются. Перед изменением
//! читается настоящее прежнее состояние (значение и тип реестра, тип запуска
//! службы, состояние гибернации), откат возвращает именно его.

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

pub const NEEDS_ADMIN_RU: &str = "Для этого изменения нужно запустить DPP от имени администратора.";
pub const NEEDS_ADMIN_EN: &str = "This change requires running DPP as administrator.";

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

/// Типы значений реестра, которые модуль умеет читать и точно восстанавливать.
/// Значения других типов (REG_NONE, REG_LINK, REG_RESOURCE_LIST и т. п.) не
/// трогаются: твик с таким значением не применяется.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegKind {
    Dword,
    Qword,
    Sz,
    ExpandSz,
    MultiSz,
    Binary,
}

impl RegKind {
    fn tag(self) -> &'static str {
        match self {
            RegKind::Dword => "dword",
            RegKind::Qword => "qword",
            RegKind::Sz => "sz",
            RegKind::ExpandSz => "expand",
            RegKind::MultiSz => "multi",
            RegKind::Binary => "bin",
        }
    }

    fn from_tag(tag: &str) -> Option<Self> {
        Some(match tag {
            "dword" => RegKind::Dword,
            "qword" => RegKind::Qword,
            "sz" => RegKind::Sz,
            "expand" => RegKind::ExpandSz,
            "multi" => RegKind::MultiSz,
            "bin" => RegKind::Binary,
            _ => return None,
        })
    }

    /// Имя типа для `reg add /t`.
    pub fn reg_type(self) -> &'static str {
        match self {
            RegKind::Dword => "REG_DWORD",
            RegKind::Qword => "REG_QWORD",
            RegKind::Sz => "REG_SZ",
            RegKind::ExpandSz => "REG_EXPAND_SZ",
            RegKind::MultiSz => "REG_MULTI_SZ",
            RegKind::Binary => "REG_BINARY",
        }
    }
}

/// Значение реестра с типом. `data`: DWORD и QWORD — десятичное число; SZ и
/// EXPAND_SZ — текст как есть; MULTI_SZ — строки через `\0` (два символа:
/// обратная косая и ноль, как в `reg add`); BINARY — шестнадцатеричная строка.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegValue {
    pub kind: RegKind,
    pub data: String,
}

impl RegValue {
    pub fn new(kind: RegKind, data: impl Into<String>) -> Self {
        Self { kind, data: data.into() }
    }

    pub fn dword(value: u32) -> Self {
        Self::new(RegKind::Dword, value.to_string())
    }

    /// Запись в журнал: `dword:1`, `sz:текст`, `multi:a\0b`, `bin:0A0B`.
    pub fn encode(&self) -> String {
        format!("{}:{}", self.kind.tag(), self.data)
    }

    /// Разбор записи журнала. Старые записи (до версии с типами) без префикса
    /// возвращают `None`: вызывающий подставляет тип твика.
    pub fn decode(text: &str) -> Option<Self> {
        let (tag, data) = text.split_once(':')?;
        let kind = RegKind::from_tag(tag)?;
        Some(Self { kind, data: data.to_string() })
    }

    pub fn display(&self) -> String {
        match self.kind {
            RegKind::MultiSz => self.data.replace("\\0", " | "),
            RegKind::Binary => format!("hex:{}", self.data),
            _ => self.data.clone(),
        }
    }

    /// Можно ли записать это значение обратно через `reg add` без потерь.
    fn restorable(&self) -> Result<(), String> {
        match self.kind {
            RegKind::Binary if self.data.is_empty() => Err("пустое двоичное значение нельзя восстановить через reg.exe".to_string()),
            RegKind::MultiSz if self.data.is_empty() => Err("пустое многострочное значение нельзя восстановить через reg.exe".to_string()),
            _ => Ok(()),
        }
    }
}

/// Тип запуска службы.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceStart {
    Boot,
    System,
    Auto,
    AutoDelayed,
    Demand,
    Disabled,
}

impl ServiceStart {
    pub fn tag(self) -> &'static str {
        match self {
            ServiceStart::Boot => "boot",
            ServiceStart::System => "system",
            ServiceStart::Auto => "auto",
            ServiceStart::AutoDelayed => "delayed-auto",
            ServiceStart::Demand => "demand",
            ServiceStart::Disabled => "disabled",
        }
    }

    fn from_tag(tag: &str) -> Option<Self> {
        Some(match tag {
            "boot" => ServiceStart::Boot,
            "system" => ServiceStart::System,
            "auto" => ServiceStart::Auto,
            "delayed-auto" => ServiceStart::AutoDelayed,
            "demand" => ServiceStart::Demand,
            "disabled" => ServiceStart::Disabled,
            _ => return None,
        })
    }

    /// Boot и System меняет только драйверное ядро: их не трогаем.
    fn restorable(self) -> bool {
        !matches!(self, ServiceStart::Boot | ServiceStart::System)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServiceInfo {
    pub start: ServiceStart,
    pub running: bool,
}

impl ServiceInfo {
    /// Запись в журнал: `service:auto;running`.
    fn encode(&self) -> String {
        format!("service:{};{}", self.start.tag(), if self.running { "running" } else { "stopped" })
    }

    fn decode(text: &str) -> Option<Self> {
        let rest = text.strip_prefix("service:")?;
        let (start, state) = rest.split_once(';')?;
        Some(Self {
            start: ServiceStart::from_tag(start)?,
            running: match state {
                "running" => true,
                "stopped" => false,
                _ => return None,
            },
        })
    }

    fn display(&self) -> String {
        format!("{}, {}", self.start.tag(), if self.running { "running" } else { "stopped" })
    }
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
    /// Служба Windows: применение — отключить и остановить; откат — вернуть
    /// записанный тип запуска и запустить, если она работала.
    Service { name: &'static str },
    /// Гибернация: применение — `powercfg /h off`; откат — прежнее состояние.
    Hibernation,
}

#[derive(Clone, Debug)]
pub struct Tweak {
    pub id: &'static str,
    pub title: &'static str,
    pub title_en: &'static str,
    pub what: &'static str,
    pub what_en: &'static str,
    pub benefit: &'static str,
    pub benefit_en: &'static str,
    pub risk: Risk,
    pub risk_note: &'static str,
    pub risk_note_en: &'static str,
    /// Оговорка о реальном действии твика (пусто, если не нужна).
    pub caveat: &'static str,
    pub caveat_en: &'static str,
    pub reversible: bool,
    pub duration_secs: u32,
    pub kind: TweakKind,
}

impl Tweak {
    /// Нужны ли права администратора: HKLM, службы и `powercfg /h`.
    pub fn needs_admin(&self) -> bool {
        match &self.kind {
            TweakKind::Registry { hive, .. } => !hive.eq_ignore_ascii_case("HKCU"),
            TweakKind::Service { .. } | TweakKind::Hibernation => true,
        }
    }

    fn target_value(&self) -> Option<RegValue> {
        match &self.kind {
            TweakKind::Registry { kind, on, .. } => Some(RegValue::new(*kind, *on)),
            _ => None,
        }
    }
}

const CATALOG: &[Tweak] = &[
    Tweak {
        id: "disable_telemetry_policy",
        title: "Отключить телеметрию (политика)",
        title_en: "Turn off telemetry (policy)",
        what: "Параметр AllowTelemetry = 0 в политике DataCollection.",
        what_en: "AllowTelemetry = 0 in the DataCollection policy.",
        benefit: "Меньше служебного трафика и фоновой нагрузки.",
        benefit_en: "Less diagnostic traffic and background load.",
        risk: Risk::Medium,
        risk_note: "Канал обновлений остаётся рабочим; откат возвращает прежнее значение.",
        risk_note_en: "Windows Update keeps working; rollback restores the previous value.",
        caveat: "Полностью работает только в Enterprise/Education; в Home/Pro действует как минимальный уровень сбора данных.",
        caveat_en: "Fully honoured only on Enterprise/Education; on Home/Pro it acts as the minimum (Required) level.",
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
        title: "Телеметрия (Connected User Experiences and Telemetry)",
        title_en: "Telemetry (Connected User Experiences and Telemetry)",
        what: "Служба DiagTrack останавливается и переводится в отключённые.",
        what_en: "The DiagTrack service is stopped and set to disabled.",
        benefit: "Освобождает память и процессор на слабом ПК.",
        benefit_en: "Frees memory and CPU on a weak PC.",
        risk: Risk::High,
        risk_note: "Изменение системной службы; откат возвращает исходный тип запуска и запускает службу, если она работала.",
        risk_note_en: "Changes a system service; rollback restores the original start type and starts the service if it was running.",
        caveat: "",
        caveat_en: "",
        reversible: true,
        duration_secs: 20,
        kind: TweakKind::Service { name: "DiagTrack" },
    },
    Tweak {
        id: "disable_consumer_features",
        title: "Отключить предлагаемые приложения и советы",
        title_en: "Turn off suggested apps and tips",
        what: "ContentDeliveryAllowed = 0 в настройках текущего пользователя.",
        what_en: "ContentDeliveryAllowed = 0 for the current user.",
        benefit: "Меньше фоновых загрузок и рекламы в меню «Пуск».",
        benefit_en: "Fewer background downloads and ads in the Start menu.",
        risk: Risk::Medium,
        risk_note: "Затрагивает только текущего пользователя; откат возвращает прежнее значение.",
        risk_note_en: "Affects the current user only; rollback restores the previous value.",
        caveat: "",
        caveat_en: "",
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
        title_en: "Turn off the advertising ID",
        what: "AdvertisingInfo\\Enabled = 0 для текущего пользователя.",
        what_en: "AdvertisingInfo\\Enabled = 0 for the current user.",
        benefit: "Приложения не используют рекламный идентификатор.",
        benefit_en: "Apps no longer use the advertising identifier.",
        risk: Risk::Medium,
        risk_note: "Только параметр пользователя; откат возвращает прежнее значение.",
        risk_note_en: "A per-user setting only; rollback restores the previous value.",
        caveat: "",
        caveat_en: "",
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
        title_en: "Block background apps",
        what: "GlobalUserDisabled = 1 в BackgroundAccessApplications.",
        what_en: "GlobalUserDisabled = 1 in BackgroundAccessApplications.",
        benefit: "Фоновые приложения не запускаются и не расходуют батарею.",
        benefit_en: "Background apps do not start and do not drain the battery.",
        risk: Risk::Medium,
        risk_note: "Уведомления некоторых магазинных приложений могут перестать приходить; откат возвращает значение.",
        risk_note_en: "Notifications from some Store apps may stop; rollback restores the value.",
        caveat: "",
        caveat_en: "",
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
        title_en: "Turn off the Game Bar",
        what: "AppCaptureEnabled = 0 в GameDVR.",
        what_en: "AppCaptureEnabled = 0 in GameDVR.",
        benefit: "Небольшая экономия ресурсов, если панель не используется.",
        benefit_en: "A small saving of resources if the bar is not used.",
        risk: Risk::Low,
        risk_note: "Запись игры через игровую панель перестанет работать; откат возвращает значение.",
        risk_note_en: "Game recording through the Game Bar stops working; rollback restores the value.",
        caveat: "",
        caveat_en: "",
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
        title_en: "Turn off tips and recommendations in Start",
        what: "SubscribedContent-338389Enabled = 0.",
        what_en: "SubscribedContent-338389Enabled = 0.",
        benefit: "Меньше лишних карточек и фоновых загрузок.",
        benefit_en: "Fewer extra cards and background downloads.",
        risk: Risk::Low,
        risk_note: "Только оформление; откат возвращает значение.",
        risk_note_en: "Cosmetic only; rollback restores the value.",
        caveat: "",
        caveat_en: "",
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
        title_en: "Stop sharing updates with other PCs",
        what: "Политика DeliveryOptimization\\DODownloadMode = 0.",
        what_en: "Policy DeliveryOptimization\\DODownloadMode = 0.",
        benefit: "ПК не раздаёт и не скачивает обновления у соседних устройств.",
        benefit_en: "The PC neither shares nor downloads updates from nearby devices.",
        risk: Risk::Medium,
        risk_note: "Обновления скачиваются только с серверов Microsoft; откат возвращает прежнее значение или удаляет политику.",
        risk_note_en: "Updates are downloaded from Microsoft servers only; rollback restores the previous value or removes the policy.",
        caveat: "",
        caveat_en: "",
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
        title_en: "Turn off Cortana (policy)",
        what: "Политика Windows Search\\AllowCortana = 0.",
        what_en: "Policy Windows Search\\AllowCortana = 0.",
        benefit: "Меньше фоновой активности поискового помощника.",
        benefit_en: "Less background activity from the search assistant.",
        risk: Risk::Medium,
        risk_note: "Голосовой помощник перестанет отвечать; откат возвращает прежнее значение или удаляет политику.",
        risk_note_en: "The voice assistant stops responding; rollback restores the previous value or removes the policy.",
        caveat: "На Windows 11 Cortana уже не встроена в поиск, поэтому политика мало что меняет.",
        caveat_en: "On Windows 11 Cortana is no longer part of Search, so this policy changes little.",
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
        title_en: "Turn off hibernation",
        what: "powercfg /h off освобождает hiberfil.sys.",
        what_en: "powercfg /h off frees hiberfil.sys.",
        benefit: "Освобождает на диске объём, сравнимый с оперативной памятью.",
        benefit_en: "Frees disk space comparable to the amount of RAM.",
        risk: Risk::High,
        risk_note: "Гибернация и быстрый запуск перестанут работать; откат возвращает прежнее состояние гибернации.",
        risk_note_en: "Hibernation and Fast Startup stop working; rollback restores the previous hibernation state.",
        caveat: "",
        caveat_en: "",
        reversible: true,
        duration_secs: 10,
        kind: TweakKind::Hibernation,
    },
];

pub fn catalog() -> &'static [Tweak] {
    CATALOG
}

pub fn find_tweak(id: &str) -> Option<&'static Tweak> {
    CATALOG.iter().find(|t| t.id == id)
}

/// Пакет «слабый ПК»: набор безопасных пользовательских и политических твиков.
/// Сначала твики текущего пользователя (HKCU, права не нужны), затем те, что
/// требуют администратора: без прав применится хотя бы первая часть.
pub fn weak_pc_package() -> &'static [&'static str] {
    &[
        "disable_consumer_features",
        "disable_ads_id",
        "disable_background_apps",
        "disable_game_bar",
        "disable_start_tips",
        "disable_telemetry_policy",
        "disable_delivery_optimization",
        "disable_cortana_policy",
    ]
}

pub fn tweak_json(t: &Tweak) -> Value {
    json!({
        "id": t.id,
        "title": t.title,
        "title_en": t.title_en,
        "description": t.what,
        "description_en": t.what_en,
        "benefit": t.benefit,
        "benefit_en": t.benefit_en,
        "risk": t.risk.as_str(),
        "risk_note": t.risk_note,
        "risk_note_en": t.risk_note_en,
        "caveat": if t.caveat.is_empty() { Value::Null } else { json!(t.caveat) },
        "caveat_en": if t.caveat_en.is_empty() { Value::Null } else { json!(t.caveat_en) },
        "needs_admin": t.needs_admin(),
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
    /// Запущен ли узел с правами администратора (повышенный токен).
    fn is_elevated(&self) -> bool {
        true
    }
    /// `Ok(None)` — значения нет; `Err` — нет доступа или не удалось прочитать
    /// (это разные случаи: при ошибке ничего не меняется и не удаляется).
    fn read_registry(&self, hive: &str, path: &str, name: &str) -> Result<Option<RegValue>, String>;
    /// `None` — удалить значение (если его уже нет, это не ошибка).
    fn write_registry(&self, hive: &str, path: &str, name: &str, value: Option<&RegValue>) -> Result<(), String>;
    fn run_command(&self, argv: &[&str]) -> Result<(), String>;
    /// Исходный тип запуска и состояние службы.
    fn service_info(&self, _name: &str) -> Result<ServiceInfo, String> {
        Err("service info is not supported".to_string())
    }
    /// Включена ли гибернация сейчас (реестр: HibernateEnabled, иначе HibernateEnabledDefault).
    fn hibernate_enabled(&self) -> Result<bool, String> {
        const PATH: &str = r"SYSTEM\CurrentControlSet\Control\Power";
        for name in ["HibernateEnabled", "HibernateEnabledDefault"] {
            match self.read_registry("HKLM", PATH, name)? {
                Some(v) if v.kind == RegKind::Dword => return Ok(v.data != "0"),
                Some(_) => return Err(format!("неожиданный тип значения {name}")),
                None => continue,
            }
        }
        Err("не удалось определить состояние гибернации".to_string())
    }
    fn battery(&self) -> PowerReading;
    fn problem_devices(&self) -> Result<Vec<(String, String, String)>, String>;
}

pub struct WindowsOps;

/// Процесс без окна консоли (узел может быть оконным приложением).
fn command(program: &str) -> std::process::Command {
    #[allow(unused_mut)]
    let mut cmd = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// Вывод консольной программы для сообщений: UTF-8 как есть, иначе только
/// ASCII (кодовая страница OEM зависит от системы, угадывать её не будем).
fn console_text(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.trim().to_string(),
        Err(_) => bytes
            .iter()
            .map(|b| if b.is_ascii_graphic() || *b == b' ' || *b == b'\n' { *b as char } else { '?' })
            .collect::<String>()
            .trim()
            .to_string(),
    }
}

fn hive_long(hive: &str) -> Result<&'static str, String> {
    match hive.to_ascii_uppercase().as_str() {
        "HKLM" => Ok("HKEY_LOCAL_MACHINE"),
        "HKCU" => Ok("HKEY_CURRENT_USER"),
        other => Err(format!("куст реестра {other} не поддерживается")),
    }
}

/// Строка `reg query /v`: `    Имя    REG_DWORD    0x1` → (имя, тип, данные).
fn parse_reg_query_line(line: &str) -> Option<(String, String, String)> {
    let line = line.trim_end_matches(['\r', '\n']);
    let body = line.trim_start();
    let idx = body.find("    REG_")?;
    let name = body[..idx].to_string();
    let rest = &body[idx + 4..];
    let type_end = rest.find(' ').unwrap_or(rest.len());
    let kind = rest[..type_end].to_string();
    let data = rest[type_end..].trim_start().to_string();
    Some((name, kind, data))
}

fn parse_hex_number(text: &str) -> Result<u64, String> {
    let hex = text.trim().trim_start_matches("0x").trim_start_matches("0X");
    u64::from_str_radix(hex, 16).map_err(|_| format!("не удалось разобрать число «{text}»"))
}

/// Разбирает значение из вывода `reg query /v` для типов без текста.
/// `Ok(None)` — тип текстовый (SZ/EXPAND/MULTI): его надо читать через экспорт.
fn parse_numeric_query_value(kind: &str, data: &str) -> Result<Option<RegValue>, String> {
    match kind.to_ascii_uppercase().as_str() {
        "REG_DWORD" => Ok(Some(RegValue::new(RegKind::Dword, parse_hex_number(data)?.to_string()))),
        "REG_QWORD" => Ok(Some(RegValue::new(RegKind::Qword, parse_hex_number(data)?.to_string()))),
        "REG_BINARY" => {
            let hex = data.trim().to_ascii_uppercase();
            if hex.len() % 2 != 0 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err("не удалось разобрать двоичное значение".to_string());
            }
            Ok(Some(RegValue::new(RegKind::Binary, hex)))
        }
        "REG_SZ" | "REG_EXPAND_SZ" | "REG_MULTI_SZ" => Ok(None),
        other => Err(format!("тип значения {other} не поддерживается, твик не применяется")),
    }
}

fn decode_reg_file(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units)
    } else if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(&bytes[3..]).to_string()
    } else {
        String::from_utf8_lossy(bytes).to_string()
    }
}

/// Читает строку в кавычках с экранированием `\\` и `\"`; возвращает строку и
/// позицию после закрывающей кавычки.
fn parse_quoted(text: &str) -> Option<(String, usize)> {
    let mut chars = text.char_indices();
    match chars.next() {
        Some((_, '"')) => {}
        _ => return None,
    }
    let mut out = String::new();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => {
                let (_, next) = chars.next()?;
                out.push(next);
            }
            '"' => return Some((out, i + 1)),
            other => out.push(other),
        }
    }
    None
}

fn parse_hex_bytes(text: &str) -> Result<Vec<u8>, String> {
    text.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| u8::from_str_radix(s, 16).map_err(|_| format!("не удалось разобрать байт «{s}»")))
        .collect()
}

fn utf16_units(bytes: &[u8]) -> Vec<u16> {
    bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect()
}

/// Данные значения из `.reg`-файла: `"текст"`, `dword:…`, `hex:…`, `hex(N):…`.
fn parse_reg_data(rest: &str) -> Result<Option<RegValue>, String> {
    let rest = rest.trim();
    if rest.starts_with('"') {
        let (text, _) = parse_quoted(rest).ok_or("не удалось разобрать строку значения")?;
        return Ok(Some(RegValue::new(RegKind::Sz, text)));
    }
    if rest == "-" {
        return Ok(None);
    }
    if let Some(hex) = rest.strip_prefix("dword:") {
        let n = u32::from_str_radix(hex.trim(), 16).map_err(|_| "не удалось разобрать DWORD".to_string())?;
        return Ok(Some(RegValue::dword(n)));
    }
    let (kind_code, data) = if let Some(data) = rest.strip_prefix("hex:") {
        ("0".to_string(), data)
    } else if let Some(after) = rest.strip_prefix("hex(") {
        let (code, data) = after.split_once("):").ok_or("не удалось разобрать тип значения")?;
        (code.to_ascii_lowercase(), data)
    } else {
        return Err("неизвестный формат значения в экспорте реестра".to_string());
    };
    let bytes = parse_hex_bytes(data)?;
    match kind_code.as_str() {
        "0" => Ok(Some(RegValue::new(
            RegKind::Binary,
            bytes.iter().map(|b| format!("{b:02X}")).collect::<String>(),
        ))),
        "2" => {
            let mut units = utf16_units(&bytes);
            while units.last() == Some(&0) {
                units.pop();
            }
            Ok(Some(RegValue::new(RegKind::ExpandSz, String::from_utf16_lossy(&units))))
        }
        "7" => {
            let mut units = utf16_units(&bytes);
            while units.last() == Some(&0) {
                units.pop();
            }
            let parts: Vec<String> = units.split(|u| *u == 0).map(String::from_utf16_lossy).collect();
            Ok(Some(RegValue::new(RegKind::MultiSz, parts.join("\\0"))))
        }
        "b" => {
            if bytes.is_empty() || bytes.len() > 8 {
                return Err("не удалось разобрать QWORD".to_string());
            }
            let mut buf = [0u8; 8];
            buf[..bytes.len()].copy_from_slice(&bytes);
            Ok(Some(RegValue::new(RegKind::Qword, u64::from_le_bytes(buf).to_string())))
        }
        other => Err(format!("тип значения hex({other}) не поддерживается, твик не применяется")),
    }
}

/// Находит значение `name` в разделе `key_long` текста `reg export`.
pub fn parse_reg_export(text: &str, key_long: &str, name: &str) -> Result<Option<RegValue>, String> {
    // Склеиваем строки hex, перенесённые через `\` в конце.
    let mut logical: Vec<String> = Vec::new();
    let mut cur: Option<String> = None;
    for raw in text.lines() {
        let t = raw.trim_end();
        match cur.take() {
            Some(mut acc) => {
                acc.push_str(t.trim_start());
                if acc.ends_with('\\') {
                    acc.pop();
                    cur = Some(acc);
                } else {
                    logical.push(acc);
                }
            }
            None => {
                if t.starts_with('"') && t.contains("=hex") && t.ends_with('\\') {
                    let mut acc = t.to_string();
                    acc.pop();
                    cur = Some(acc);
                } else {
                    logical.push(t.to_string());
                }
            }
        }
    }
    if let Some(acc) = cur {
        logical.push(acc);
    }
    let header = format!("[{key_long}]").to_lowercase();
    let mut in_section = false;
    for line in &logical {
        if line.starts_with('[') && line.ends_with(']') {
            in_section = line.to_lowercase() == header;
            continue;
        }
        if !in_section || !line.starts_with('"') {
            continue;
        }
        let Some((n, end)) = parse_quoted(line) else { continue };
        let rest = line[end..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else { continue };
        if n.eq_ignore_ascii_case(name) {
            return parse_reg_data(rest);
        }
    }
    Ok(None)
}

/// Тип запуска и «отложенный запуск» из вывода `sc qc` (числа не зависят от языка).
pub fn parse_sc_qc(text: &str) -> Result<ServiceStart, String> {
    let line = text
        .lines()
        .find(|l| l.trim_start().starts_with("START_TYPE"))
        .ok_or("в ответе sc qc нет START_TYPE")?;
    let after = line.split_once(':').map(|(_, r)| r).unwrap_or("");
    let code: u32 = after
        .split_whitespace()
        .next()
        .and_then(|t| t.parse().ok())
        .ok_or("не удалось разобрать START_TYPE")?;
    let delayed = line.to_ascii_uppercase().contains("DELAYED");
    Ok(match code {
        0 => ServiceStart::Boot,
        1 => ServiceStart::System,
        2 if delayed => ServiceStart::AutoDelayed,
        2 => ServiceStart::Auto,
        3 => ServiceStart::Demand,
        4 => ServiceStart::Disabled,
        other => return Err(format!("неизвестный тип запуска службы: {other}")),
    })
}

/// Запущена ли служба по выводу `sc query` (код состояния 1 — остановлена).
pub fn parse_sc_query_running(text: &str) -> Result<bool, String> {
    let line = text
        .lines()
        .find(|l| l.trim_start().starts_with("STATE"))
        .ok_or("в ответе sc query нет STATE")?;
    let after = line.split_once(':').map(|(_, r)| r).unwrap_or("");
    let code: u32 = after
        .split_whitespace()
        .next()
        .and_then(|t| t.parse().ok())
        .ok_or("не удалось разобрать STATE")?;
    Ok(code != 1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyState {
    Exists,
    Missing,
    /// Раздел есть, но прочитать его нельзя (нет доступа или другая ошибка).
    Unreadable,
}

impl WindowsOps {
    fn reg_key(hive: &str, path: &str) -> String {
        if path.is_empty() {
            hive.to_string()
        } else {
            format!("{hive}\\{path}")
        }
    }

    fn output(argv: &[&str]) -> Result<std::process::Output, String> {
        command(argv[0]).args(&argv[1..]).output().map_err(|e| format!("{}: {e}", argv[0]))
    }

    fn run(argv: &[&str]) -> Result<String, String> {
        let out = Self::output(argv)?;
        if !out.status.success() {
            let mut text = console_text(&out.stderr);
            if text.is_empty() {
                text = console_text(&out.stdout);
            }
            return Err(format!("{} exited {:?}: {}", argv[0], out.status.code(), text));
        }
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    }

    fn query_ok(key: &str) -> bool {
        Self::output(&["reg.exe", "query", key]).map(|o| o.status.success()).unwrap_or(false)
    }

    /// Имена подразделов (последние компоненты) из `reg query КЛЮЧ`.
    fn subkey_names(key: &str) -> Option<Vec<String>> {
        let out = Self::output(&["reg.exe", "query", key]).ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let mut names = Vec::new();
        let mut first = true;
        for line in text.lines() {
            if line.trim().is_empty() {
                continue;
            }
            if first {
                first = false; // заголовок: сам ключ
                continue;
            }
            if line.starts_with(' ') || line.starts_with('\t') {
                continue; // значения
            }
            if let Some(last) = line.trim_end().rsplit('\\').next() {
                names.push(last.to_string());
            }
        }
        Some(names)
    }

    /// Отличает «раздела нет» от «раздел есть, но не читается» без разбора
    /// локализованных сообщений: по спискам подразделов родителей.
    fn key_state(hive: &str, path: &str) -> KeyState {
        if path.is_empty() {
            return KeyState::Exists;
        }
        let key = Self::reg_key(hive, path);
        if Self::query_ok(&key) {
            return KeyState::Exists;
        }
        let (parent_path, child) = match path.rfind('\\') {
            Some(i) => (&path[..i], &path[i + 1..]),
            None => ("", path),
        };
        match Self::key_state(hive, parent_path) {
            KeyState::Missing => KeyState::Missing,
            KeyState::Unreadable => KeyState::Unreadable,
            KeyState::Exists => match Self::subkey_names(&Self::reg_key(hive, parent_path)) {
                Some(names) if names.iter().any(|n| n.eq_ignore_ascii_case(child)) => KeyState::Unreadable,
                Some(_) => KeyState::Missing,
                None => KeyState::Unreadable,
            },
        }
    }

    fn unreadable(key: &str, name: &str, detail: &str) -> String {
        format!("нет доступа или ошибка чтения реестра ({key}, значение {name}): {detail}")
    }

    /// Текстовые значения читаем из `reg export`: файл в UTF-16, кодовая
    /// страница консоли не влияет, пробелы внутри значения сохраняются.
    fn read_text_value(hive: &str, path: &str, name: &str) -> Result<Option<RegValue>, String> {
        let key = Self::reg_key(hive, path);
        // Своя новая папка со случайным именем: `reg export /y` перезаписывает файл, поэтому предсказуемое имя
        // в общем %TEMP% позволило бы подложить ссылку или прочитать чужой файл.
        let dir = private_temp_dir("dpp-regexport").map_err(|e| Self::unreadable(&key, name, &e))?;
        let file = dir.join("export.reg");
        let file_str = file.to_string_lossy().to_string();
        let out = Self::output(&["reg.exe", "export", &key, &file_str, "/y"]);
        let result = match out {
            Ok(o) if o.status.success() => match std::fs::read(&file) {
                Ok(bytes) => parse_reg_export(&decode_reg_file(&bytes), &format!("{}\\{path}", hive_long(hive)?), name)
                    .and_then(|v| v.ok_or_else(|| Self::unreadable(&key, name, "значение исчезло во время чтения"))
                        .map(Some)),
                Err(e) => Err(Self::unreadable(&key, name, &e.to_string())),
            },
            Ok(o) => Err(Self::unreadable(&key, name, &console_text(&o.stderr))),
            Err(e) => Err(e),
        };
        let _ = std::fs::remove_dir_all(&dir);
        result
    }

    fn detect_elevated() -> bool {
        if !cfg!(windows) {
            return false;
        }
        // Метка целостности токена: High (12288) или System (16384).
        if let Ok(out) = Self::output(&["whoami.exe", "/groups", "/fo", "csv", "/nh"]) {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout).to_string();
                return text.contains("S-1-16-12288") || text.contains("S-1-16-16384");
            }
        }
        // Запасной способ: fsutil без прав отвечает «Доступ запрещён».
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
        Self::output(&["fsutil.exe", "dirty", "query", &drive]).map(|o| o.status.success()).unwrap_or(false)
    }
}

impl SystemOps for WindowsOps {
    fn is_elevated(&self) -> bool {
        // Права процесса за время работы не меняются.
        static ELEVATED: OnceLock<bool> = OnceLock::new();
        *ELEVATED.get_or_init(Self::detect_elevated)
    }

    fn read_registry(&self, hive: &str, path: &str, name: &str) -> Result<Option<RegValue>, String> {
        if !cfg!(windows) {
            return Err("registry is available only on Windows".to_string());
        }
        hive_long(hive)?;
        let key = Self::reg_key(hive, path);
        let out = Self::output(&["reg.exe", "query", &key, "/v", name])?;
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout).to_string();
            for line in text.lines() {
                let Some((n, kind, data)) = parse_reg_query_line(line) else { continue };
                if !n.eq_ignore_ascii_case(name) {
                    continue;
                }
                return match parse_numeric_query_value(&kind, &data)? {
                    Some(v) => Ok(Some(v)),
                    None => Self::read_text_value(hive, path, name),
                };
            }
            return Err(Self::unreadable(&key, name, "в ответе reg.exe нет значения"));
        }
        // Чтение не удалось: «значения нет» или «нет доступа / ошибка».
        match Self::key_state(hive, path) {
            KeyState::Missing => Ok(None),
            KeyState::Unreadable => Err(Self::unreadable(&key, name, &console_text(&out.stderr))),
            KeyState::Exists => {
                // Раздел читается: значение либо отсутствует, либо в нём ошибка.
                let listing = Self::output(&["reg.exe", "query", &key])?;
                if !listing.status.success() {
                    return Err(Self::unreadable(&key, name, &console_text(&listing.stderr)));
                }
                let text = String::from_utf8_lossy(&listing.stdout).to_string();
                let present = text
                    .lines()
                    .filter_map(parse_reg_query_line)
                    .any(|(n, _, _)| n.eq_ignore_ascii_case(name));
                if present {
                    Err(Self::unreadable(&key, name, &console_text(&out.stderr)))
                } else {
                    Ok(None)
                }
            }
        }
    }

    fn write_registry(&self, hive: &str, path: &str, name: &str, value: Option<&RegValue>) -> Result<(), String> {
        if !cfg!(windows) {
            return Err("registry is available only on Windows".to_string());
        }
        hive_long(hive)?;
        let key = Self::reg_key(hive, path);
        match value {
            Some(v) => {
                v.restorable()?;
                Self::run(&["reg.exe", "add", &key, "/v", name, "/t", v.kind.reg_type(), "/d", &v.data, "/f"]).map(|_| ())
            }
            None => {
                if Self::run(&["reg.exe", "delete", &key, "/v", name, "/f"]).is_ok() {
                    return Ok(());
                }
                // Удаление не удалось: если значения и так нет, всё в порядке,
                // иначе это настоящая ошибка (например, нет прав).
                match self.read_registry(hive, path, name) {
                    Ok(None) => Ok(()),
                    Ok(Some(_)) => Err(format!("не удалось удалить значение {name} в {key}")),
                    Err(e) => Err(e),
                }
            }
        }
    }

    fn run_command(&self, argv: &[&str]) -> Result<(), String> {
        if !cfg!(windows) {
            return Err("system commands are available only on Windows".to_string());
        }
        Self::run(argv).map(|_| ())
    }

    fn service_info(&self, name: &str) -> Result<ServiceInfo, String> {
        if !cfg!(windows) {
            return Err("services are available only on Windows".to_string());
        }
        let qc = Self::output(&["sc.exe", "qc", name])?;
        if !qc.status.success() {
            return Err(if qc.status.code() == Some(1060) {
                format!("служба {name} не найдена")
            } else {
                format!("sc qc {name}: код {:?}, {}", qc.status.code(), console_text(&qc.stdout))
            });
        }
        let mut start = parse_sc_qc(&String::from_utf8_lossy(&qc.stdout))?;
        if start == ServiceStart::Auto {
            // Запасной признак «отложенного запуска» на случай, если sc его не показал.
            let delayed = self
                .read_registry("HKLM", &format!(r"SYSTEM\CurrentControlSet\Services\{name}"), "DelayedAutostart")
                .ok()
                .flatten();
            if matches!(delayed, Some(v) if v.kind == RegKind::Dword && v.data == "1") {
                start = ServiceStart::AutoDelayed;
            }
        }
        let query = Self::output(&["sc.exe", "query", name])?;
        if !query.status.success() {
            return Err(format!("sc query {name}: код {:?}", query.status.code()));
        }
        let running = parse_sc_query_running(&String::from_utf8_lossy(&query.stdout))?;
        Ok(ServiceInfo { start, running })
    }

    fn battery(&self) -> PowerReading {
        if !cfg!(windows) {
            return PowerReading { source: "unknown".to_string(), ..Default::default() };
        }
        // powershell поднимается долго (сотни мс): несколько секунд отвечаем последним замером.
        static CACHE: Mutex<Option<(std::time::Instant, PowerReading)>> = Mutex::new(None);
        if let Some((at, reading)) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            if at.elapsed() < POWER_CACHE_TTL {
                return reading.clone();
            }
        }
        let reading = Self::battery_uncached();
        *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((std::time::Instant::now(), reading.clone()));
        reading
    }

    fn problem_devices(&self) -> Result<Vec<(String, String, String)>, String> {
        Self::problem_devices_impl()
    }
}

/// Сколько живёт кэш замера батареи ([`WindowsOps`]).
pub const POWER_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(5);

impl WindowsOps {
    fn battery_uncached() -> PowerReading {
        let ps = r#"$b = Get-CimInstance Win32_Battery -ErrorAction SilentlyContinue | Select-Object -First 1;
$sd = Get-CimInstance -Namespace root\wmi -ClassName BatteryStaticData -ErrorAction SilentlyContinue | Select-Object -First 1;
$fc = Get-CimInstance -Namespace root\wmi -ClassName BatteryFullChargedCapacity -ErrorAction SilentlyContinue | Select-Object -First 1;
[pscustomobject]@{ pct = $b.EstimatedChargeRemaining; status = $b.BatteryStatus; design = $sd.DesignedCapacity; full = $fc.FullChargedCapacity } | ConvertTo-Json -Compress"#;
        let out = command("powershell.exe")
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

    fn problem_devices_impl() -> Result<Vec<(String, String, String)>, String> {
        if !cfg!(windows) {
            return Err("drivers are available only on Windows".to_string());
        }
        let ps = "Get-PnpDevice -Status Error,Unknown -ErrorAction SilentlyContinue | Select-Object FriendlyName,InstanceId,Status | ConvertTo-Json -Compress";
        let out = command("powershell.exe")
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

/// Новая папка во временном каталоге со случайным именем. `create_dir` не проходит, если что-то с таким именем
/// уже есть (в том числе ссылка), поэтому папка точно наша; дополнительно проверяется, что это не ссылка.
pub fn private_temp_dir(prefix: &str) -> Result<PathBuf, String> {
    let base = std::env::temp_dir();
    for _ in 0..16 {
        let token = crate::crypto::random_token();
        let dir = base.join(format!("{prefix}-{}", &token[..16.min(token.len())]));
        match std::fs::create_dir(&dir) {
            Ok(()) => {
                let meta = std::fs::symlink_metadata(&dir).map_err(|e| e.to_string())?;
                if !meta.is_dir() || meta.file_type().is_symlink() {
                    return Err("временная папка подменена".to_string());
                }
                return Ok(dir);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("не удалось создать временную папку".to_string())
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

/// Применение и откат твиков идут по одному на процесс узла: двойной клик или пакет одновременно с одиночным
/// иначе прочитали бы «до» посреди чужого изменения и потеряли бы настоящее исходное состояние.
fn tweak_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn new_session_id(now: i64) -> String {
    let token = crate::crypto::random_token();
    format!("s{now}-{}", &token[..8.min(token.len())])
}

const REFUSE_RU: &str = "Не удалось определить прежнее состояние (запись журнала сделана старой версией), поэтому откат не выполнен, чтобы не угадывать. Верните настройку вручную.";
const REFUSE_EN: &str = "The previous state could not be determined (the journal entry was written by an older version), so the rollback was not performed instead of guessing. Restore the setting manually.";

/// Причина, по которой шаг не выполнен.
#[derive(Debug)]
enum StepFail {
    NeedsAdmin,
    /// Откат отказан: прежнее состояние неизвестно.
    Refused(String, String),
    Error(String),
}

impl StepFail {
    fn reason(&self) -> &'static str {
        match self {
            StepFail::NeedsAdmin => "needs_admin",
            StepFail::Refused(..) => "refused",
            StepFail::Error(_) => "error",
        }
    }

    fn messages(&self, action: &str) -> (String, String) {
        match self {
            StepFail::NeedsAdmin => (NEEDS_ADMIN_RU.to_string(), NEEDS_ADMIN_EN.to_string()),
            StepFail::Refused(ru, en) => (ru.clone(), en.clone()),
            StepFail::Error(e) => (
                format!("Не удалось {}: {e}", if action == "apply" { "применить" } else { "откатить" }),
                format!("Could not {}: {e}", if action == "apply" { "apply" } else { "roll back" }),
            ),
        }
    }

    fn into_app_error(self, action: &str) -> AppError {
        match self {
            StepFail::NeedsAdmin => AppError::forbidden(NEEDS_ADMIN_RU),
            StepFail::Refused(ru, _) => AppError::conflict(ru),
            other => AppError::internal(other.messages(action).0),
        }
    }
}

fn fail_json(tweak: &Tweak, fail: &StepFail, action: &str, session: Option<&str>) -> Value {
    let (ru, en) = fail.messages(action);
    json!({
        "tweak_id": tweak.id,
        "title": tweak.title,
        "title_en": tweak.title_en,
        "status": fail.reason(),
        "reason": fail.reason(),
        "needs_admin": matches!(fail, StepFail::NeedsAdmin),
        "applied": false,
        "rolled_back": false,
        "session_id": session,
        "message": ru,
        "message_en": en,
    })
}

fn tweak_enabled(node: &Arc<Node>, id: &str) -> bool {
    let conn = node.db.lock().expect("db lock");
    conn.query_row("SELECT enabled FROM syshelp_tweaks_state WHERE tweak_id = ?1", rusqlite::params![id], |r| r.get::<_, i64>(0))
        .map(|v| v == 1)
        .unwrap_or(false)
}

/// Настоящее текущее состояние перед изменением в виде записи журнала.
/// `Ok(None)` — только для значения реестра, которого нет. Ошибка чтения
/// означает «не менять».
fn capture_before(ops: &dyn SystemOps, tweak: &Tweak) -> Result<Option<String>, String> {
    match &tweak.kind {
        TweakKind::Registry { hive, path, name, .. } => match ops.read_registry(hive, path, name)? {
            None => Ok(None),
            Some(v) => {
                v.restorable()?;
                Ok(Some(v.encode()))
            }
        },
        TweakKind::Service { name } => {
            let info = ops.service_info(name)?;
            if !info.start.restorable() {
                return Err(format!("тип запуска службы {name} ({}) менять нельзя", info.start.tag()));
            }
            Ok(Some(info.encode()))
        }
        TweakKind::Hibernation => Ok(Some(if ops.hibernate_enabled()? { "hibernate:on" } else { "hibernate:off" }.to_string())),
    }
}

fn after_encoded(tweak: &Tweak) -> String {
    match &tweak.kind {
        TweakKind::Registry { .. } => tweak.target_value().map(|v| v.encode()).unwrap_or_default(),
        TweakKind::Service { .. } => ServiceInfo { start: ServiceStart::Disabled, running: false }.encode(),
        TweakKind::Hibernation => "hibernate:off".to_string(),
    }
}

/// Запись журнала реестра: с типом (`dword:1`) или старая без типа (`1`).
fn registry_before(tweak: &Tweak, enc: &str) -> Option<RegValue> {
    if let Some(v) = RegValue::decode(enc) {
        return Some(v);
    }
    match &tweak.kind {
        TweakKind::Registry { kind, .. } => Some(RegValue::new(*kind, enc)),
        _ => None,
    }
}

/// Понятная строка «состояние» для карточки («было → станет»).
fn display_state(tweak: &Tweak, enc: Option<&str>) -> Option<String> {
    let enc = enc?;
    match &tweak.kind {
        TweakKind::Registry { .. } => registry_before(tweak, enc).map(|v| v.display()),
        TweakKind::Service { .. } => ServiceInfo::decode(enc).map(|i| i.display()),
        TweakKind::Hibernation => Some(enc.strip_prefix("hibernate:").unwrap_or(enc).to_string()),
    }
}

fn execute_apply(ops: &dyn SystemOps, tweak: &Tweak, before: &Option<String>) -> Result<(), String> {
    match &tweak.kind {
        TweakKind::Registry { hive, path, name, .. } => {
            let target = tweak.target_value().ok_or("нет целевого значения")?;
            ops.write_registry(hive, path, name, Some(&target))?;
            match ops.read_registry(hive, path, name)? {
                Some(v) if v == target => Ok(()),
                Some(v) => Err(format!("после записи значение {name} равно {}, а не {}", v.display(), target.display())),
                None => Err(format!("после записи значение {name} не найдено")),
            }
        }
        TweakKind::Service { name } => {
            let info = before.as_deref().and_then(ServiceInfo::decode).ok_or("не записано состояние службы")?;
            ops.run_command(&["sc.exe", "config", name, "start=", "disabled"])?;
            if info.running {
                ops.run_command(&["sc.exe", "stop", name])?;
            }
            Ok(())
        }
        TweakKind::Hibernation => {
            if before.as_deref() == Some("hibernate:on") {
                ops.run_command(&["powercfg.exe", "/h", "off"])?;
            }
            Ok(())
        }
    }
}

/// Возвращает то, что записано в журнале «до». Предупреждения (например,
/// служба не запустилась) возвращаются отдельно: основное состояние уже
/// восстановлено.
fn execute_restore(ops: &dyn SystemOps, tweak: &Tweak, before: &Option<String>) -> Result<Vec<String>, StepFail> {
    let mut warnings = Vec::new();
    match &tweak.kind {
        TweakKind::Registry { hive, path, name, .. } => {
            let value = match before {
                None => None,
                Some(enc) => Some(registry_before(tweak, enc).ok_or_else(|| StepFail::Refused(REFUSE_RU.to_string(), REFUSE_EN.to_string()))?),
            };
            ops.write_registry(hive, path, name, value.as_ref()).map_err(StepFail::Error)?;
        }
        TweakKind::Service { name } => {
            let info = before
                .as_deref()
                .and_then(ServiceInfo::decode)
                .filter(|i| i.start.restorable())
                .ok_or_else(|| StepFail::Refused(REFUSE_RU.to_string(), REFUSE_EN.to_string()))?;
            ops.run_command(&["sc.exe", "config", name, "start=", info.start.tag()]).map_err(StepFail::Error)?;
            if info.running {
                if let Err(e) = ops.run_command(&["sc.exe", "start", name]) {
                    warnings.push(format!("служба {name} не запустилась, запустите её вручную или перезагрузите ПК: {e}"));
                }
            }
        }
        TweakKind::Hibernation => match before.as_deref() {
            Some("hibernate:on") => ops.run_command(&["powercfg.exe", "/h", "on"]).map_err(StepFail::Error)?,
            Some("hibernate:off") => {}
            _ => return Err(StepFail::Refused(REFUSE_RU.to_string(), REFUSE_EN.to_string())),
        },
    }
    Ok(warnings)
}

fn db_record_apply(
    node: &Arc<Node>,
    tweak: &Tweak,
    session: &str,
    before: &Option<String>,
    after: &str,
    now: i64,
) -> Result<i64, String> {
    let conn = node.db.lock().expect("db lock");
    conn.execute(
        "INSERT INTO syshelp_journal(tweak_id, session_id, action, risk, before_value, after_value, applied_at, rolled_back)
         VALUES(?1, ?2, 'apply', ?3, ?4, ?5, ?6, 0)",
        rusqlite::params![tweak.id, session, tweak.risk.as_str(), before, after, now],
    )
    .map_err(|e| e.to_string())?;
    let journal_id = conn.last_insert_rowid();
    conn.execute(
        "INSERT INTO syshelp_tweaks_state(tweak_id, enabled, journal_id, updated_at)
         VALUES(?1, 1, ?2, ?3)
         ON CONFLICT(tweak_id) DO UPDATE SET enabled = 1, journal_id = excluded.journal_id, updated_at = excluded.updated_at",
        rusqlite::params![tweak.id, journal_id, now],
    )
    .map_err(|e| e.to_string())?;
    Ok(journal_id)
}

/// Применение не удалось, а то, что успело измениться, вернуть удалось: запись «применено» убирается.
fn db_discard_apply(node: &Arc<Node>, tweak: &Tweak, journal_id: i64) {
    let conn = node.db.lock().expect("db lock");
    let _ = conn.execute("DELETE FROM syshelp_journal WHERE id = ?1", rusqlite::params![journal_id]);
    let _ = conn.execute(
        "UPDATE syshelp_tweaks_state SET enabled = 0, journal_id = NULL, updated_at = ?1 WHERE tweak_id = ?2",
        rusqlite::params![now_secs(), tweak.id],
    );
}

/// Применение не удалось и вернуть прежнее состояние тоже не удалось: система, возможно, изменена. Запись
/// журнала с «до» остаётся (статус `failed_restore`), твик считается применённым, откат доступен.
fn db_mark_failed_restore(node: &Arc<Node>, journal_id: i64) {
    let conn = node.db.lock().expect("db lock");
    let _ = conn.execute("UPDATE syshelp_journal SET status = 'failed_restore' WHERE id = ?1", rusqlite::params![journal_id]);
}

fn applied_json(tweak: &Tweak, session: &str, journal_id: i64, status: &str, before: &Option<String>, after: &str) -> Value {
    json!({
        "tweak_id": tweak.id,
        "title": tweak.title,
        "title_en": tweak.title_en,
        "status": status,
        "applied": true,
        "needs_admin": tweak.needs_admin(),
        "session_id": session,
        "journal_id": journal_id,
        "risk": tweak.risk.as_str(),
        "before": display_state(tweak, before.as_deref()),
        "before_missing": matches!(tweak.kind, TweakKind::Registry { .. }) && before.is_none(),
        "after": display_state(tweak, Some(after)),
    })
}

/// Один шаг применения: права, чтение «до», запись «до» в журнал, изменение,
/// проверка. При сбое всё, что успело измениться, возвращается назад.
fn apply_step(node: &Arc<Node>, ops: &dyn SystemOps, tweak: &Tweak, session: &str, elevated: bool) -> Result<Value, StepFail> {
    if tweak_enabled(node, tweak.id) {
        // Повторное применение безопасно: прежнее состояние в журнале не перезаписывается.
        let conn = node.db.lock().expect("db lock");
        let row: Option<(i64, String, Option<String>, Option<String>)> = conn
            .query_row(
                "SELECT j.id, j.session_id, j.before_value, j.after_value FROM syshelp_tweaks_state s
                 JOIN syshelp_journal j ON j.id = s.journal_id WHERE s.tweak_id = ?1",
                rusqlite::params![tweak.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .ok();
        drop(conn);
        if let Some((jid, old_session, before, after)) = row {
            let after = after.unwrap_or_else(|| after_encoded(tweak));
            return Ok(applied_json(tweak, &old_session, jid, "already_applied", &before, &after));
        }
    }
    if tweak.needs_admin() && !elevated {
        return Err(StepFail::NeedsAdmin);
    }
    let before = capture_before(ops, tweak).map_err(|e| StepFail::Error(format!("не удалось прочитать текущее состояние, ничего не изменено: {e}")))?;
    let after = after_encoded(tweak);
    let journal_id = db_record_apply(node, tweak, session, &before, &after, now_secs()).map_err(StepFail::Error)?;
    if let Err(e) = execute_apply(ops, tweak, &before) {
        // Возвращаем то, что успело измениться. Запись «применено» убирается, только если возврат удался.
        return match execute_restore(ops, tweak, &before) {
            Ok(_) => {
                db_discard_apply(node, tweak, journal_id);
                Err(StepFail::Error(e))
            }
            // Возврат не удался, но система и так в прежнем состоянии (например, запись сорвалась целиком):
            // запись «применено» не нужна.
            Err(_) if capture_before(ops, tweak).ok().as_ref() == Some(&before) => {
                db_discard_apply(node, tweak, journal_id);
                Err(StepFail::Error(e))
            }
            Err(restore) => {
                db_mark_failed_restore(node, journal_id);
                let detail = match restore {
                    StepFail::Error(r) => r,
                    StepFail::Refused(ru, _) => ru,
                    StepFail::NeedsAdmin => NEEDS_ADMIN_RU.to_string(),
                };
                Err(StepFail::Error(format!(
                    "{e}; вернуть прежнее состояние сразу не удалось ({detail}). Запись с прежним состоянием сохранена в журнале, откат можно повторить"
                )))
            }
        };
    }
    Ok(applied_json(tweak, session, journal_id, "applied", &before, &after))
}

/// Один шаг отката: права, возврат записанного «до», пометка в журнале.
fn rollback_step(node: &Arc<Node>, ops: &dyn SystemOps, tweak: &Tweak, before: &Option<String>, elevated: bool) -> Result<Value, StepFail> {
    if tweak.needs_admin() && !elevated {
        return Err(StepFail::NeedsAdmin);
    }
    let warnings = execute_restore(ops, tweak, before)?;
    let now = now_secs();
    let conn = node.db.lock().expect("db lock");
    let session: String = conn
        .query_row(
            "SELECT session_id FROM syshelp_tweaks_state s JOIN syshelp_journal j ON j.id = s.journal_id WHERE s.tweak_id = ?1",
            rusqlite::params![tweak.id],
            |r| r.get(0),
        )
        .unwrap_or_default();
    let session = if session.is_empty() { new_session_id(now) } else { session };
    let db = (|| -> Result<(), rusqlite::Error> {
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
        Ok(())
    })();
    drop(conn);
    db.map_err(|e| StepFail::Error(format!("состояние восстановлено, но запись в журнал не удалась: {e}")))?;
    Ok(json!({
        "tweak_id": tweak.id,
        "title": tweak.title,
        "title_en": tweak.title_en,
        "status": "rolled_back",
        "rolled_back": true,
        "session_id": session,
        "warnings": warnings,
    }))
}

fn require_windows_ops(ops: &dyn SystemOps) -> AppResult<()> {
    if !ops.is_windows() {
        return Err(AppError::bad_request("system changes are available only on Windows"));
    }
    Ok(())
}

/// Применяет твик из каталога с проверкой питания и прав. Произвольных команд нет.
/// Без прав администратора для твика, которому они нужны, возвращается
/// `{"status":"needs_admin","applied":false,...}` без изменений в системе.
pub fn apply_tweak(node: &Arc<Node>, ops: &dyn SystemOps, id: &str, confirm_battery: bool, session: Option<&str>) -> AppResult<Value> {
    require_adult(node)?;
    require_windows_ops(ops)?;
    let _serial = tweak_lock();
    let tweak = find_tweak(id).ok_or_else(|| AppError::not_found("unknown tweak id"))?;
    let reading = current_power(ops);
    let warn = match check_power(tweak.risk, tweak.duration_secs, &reading, confirm_battery) {
        PowerDecision::Allow => None,
        PowerDecision::Warn(msg) => Some(msg),
        PowerDecision::Block(msg) => return Err(AppError::conflict(msg)),
    };
    let session = session.map(str::to_string).unwrap_or_else(|| new_session_id(now_secs()));
    match apply_step(node, ops, tweak, &session, ops.is_elevated()) {
        Ok(mut v) => {
            v["warning"] = json!(warn);
            v["power"] = reading.to_json();
            Ok(v)
        }
        Err(StepFail::NeedsAdmin) => Ok(fail_json(tweak, &StepFail::NeedsAdmin, "apply", Some(&session))),
        Err(other) => Err(other.into_app_error("apply")),
    }
}

pub fn rollback_tweak(node: &Arc<Node>, ops: &dyn SystemOps, id: &str, confirm_battery: bool) -> AppResult<Value> {
    require_adult(node)?;
    require_windows_ops(ops)?;
    let _serial = tweak_lock();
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
            Some((1, jid)) => conn.query_row("SELECT before_value FROM syshelp_journal WHERE id = ?1", rusqlite::params![jid], |r| {
                r.get::<_, Option<String>>(0)
            })?,
            _ => return Err(AppError::bad_request("tweak is not applied")),
        }
    };
    let elevated = ops.is_elevated();
    if tweak.needs_admin() && !elevated {
        return Ok(fail_json(tweak, &StepFail::NeedsAdmin, "rollback", None));
    }
    let reading = current_power(ops);
    match check_power(tweak.risk, tweak.duration_secs, &reading, confirm_battery) {
        PowerDecision::Allow | PowerDecision::Warn(_) => {}
        PowerDecision::Block(msg) => return Err(AppError::conflict(msg)),
    }
    rollback_step(node, ops, tweak, &before, elevated).map_err(|e| e.into_app_error("rollback"))
}

fn package_summary(applied: &[Value], failed: &[Value]) -> &'static str {
    match (applied.is_empty(), failed.is_empty()) {
        (_, true) => "applied",
        (false, false) => "partial",
        (true, false) => {
            if failed.iter().all(|f| f["reason"] == "needs_admin") {
                "needs_admin"
            } else {
                "failed"
            }
        }
    }
}

/// Пакет «слабый ПК»: применяет набор твиков одной сессией. Первыми идут
/// твики текущего пользователя. Сбой или нехватка прав на одном шаге не
/// останавливают остальные; в ответе есть `session_id`, `applied` и `failed`,
/// поэтому применённое всегда можно откатить.
pub fn apply_package(node: &Arc<Node>, ops: &dyn SystemOps, confirm_battery: bool) -> AppResult<Value> {
    require_adult(node)?;
    require_windows_ops(ops)?;
    let _serial = tweak_lock();
    let reading = current_power(ops);
    let elevated = ops.is_elevated();
    let total_duration: u32 = weak_pc_package()
        .iter()
        .filter_map(|id| find_tweak(id))
        .filter(|t| elevated || !t.needs_admin())
        .map(|t| t.duration_secs)
        .sum();
    let warn = match check_power(Risk::High, total_duration, &reading, confirm_battery) {
        PowerDecision::Allow => None,
        PowerDecision::Warn(msg) => Some(msg),
        PowerDecision::Block(msg) => return Err(AppError::conflict(msg)),
    };
    let session = new_session_id(now_secs());
    let mut applied = Vec::new();
    let mut failed = Vec::new();
    for id in weak_pc_package() {
        let Some(tweak) = find_tweak(id) else { continue };
        match apply_step(node, ops, tweak, &session, elevated) {
            Ok(v) => applied.push(v),
            Err(fail) => failed.push(fail_json(tweak, &fail, "apply", Some(&session))),
        }
    }
    let status = package_summary(&applied, &failed);
    let needs_admin = failed.iter().any(|f| f["reason"] == "needs_admin");
    Ok(json!({
        "session_id": session,
        "package": "weak_pc",
        "status": status,
        "applied": applied,
        "failed": failed,
        "needs_admin": needs_admin,
        "elevated": elevated,
        "can_rollback": !applied.is_empty(),
        "warning": warn,
        "power": reading.to_json(),
    }))
}

/// Предпросмотр одного твика: ничего не пишет и не запускает, только читает.
fn preview_item(node: &Arc<Node>, ops: &dyn SystemOps, tweak: &Tweak, elevated: bool) -> Value {
    let already = tweak_enabled(node, tweak.id);
    let after = after_encoded(tweak);
    let needs_admin = tweak.needs_admin();
    let (before, before_missing, read_error) = match capture_before(ops, tweak) {
        Ok(enc) => (display_state(tweak, enc.as_deref()), enc.is_none(), None),
        Err(e) => (None, false, Some(e)),
    };
    let after_text = display_state(tweak, Some(&after));
    let would_change = read_error.is_none() && !already && (before_missing || before != after_text);
    let can_apply = read_error.is_none() && (!needs_admin || elevated);
    json!({
        "tweak_id": tweak.id,
        "title": tweak.title,
        "title_en": tweak.title_en,
        "dry_run": true,
        "status": if already { "already_applied" } else if needs_admin && !elevated { "needs_admin" } else if read_error.is_some() { "unreadable" } else { "preview" },
        "needs_admin": needs_admin,
        "elevated": elevated,
        "can_apply": can_apply,
        "already_applied": already,
        "would_change": would_change,
        "risk": tweak.risk.as_str(),
        "risk_note": tweak.risk_note,
        "risk_note_en": tweak.risk_note_en,
        "caveat": if tweak.caveat.is_empty() { Value::Null } else { json!(tweak.caveat) },
        "caveat_en": if tweak.caveat_en.is_empty() { Value::Null } else { json!(tweak.caveat_en) },
        "before": before,
        "before_missing": before_missing,
        "after": after_text,
        "read_error": read_error,
        "message": if needs_admin && !elevated { json!(NEEDS_ADMIN_RU) } else { Value::Null },
        "message_en": if needs_admin && !elevated { json!(NEEDS_ADMIN_EN) } else { Value::Null },
    })
}

/// `dry_run` для одного твика: «было → станет», нужны ли права, риск.
pub fn preview_tweak(node: &Arc<Node>, ops: &dyn SystemOps, id: &str) -> AppResult<Value> {
    require_adult(node)?;
    require_windows_ops(ops)?;
    let tweak = find_tweak(id).ok_or_else(|| AppError::not_found("unknown tweak id"))?;
    Ok(preview_item(node, ops, tweak, ops.is_elevated()))
}

/// `dry_run` для пакета «слабый ПК».
pub fn preview_package(node: &Arc<Node>, ops: &dyn SystemOps) -> AppResult<Value> {
    require_adult(node)?;
    require_windows_ops(ops)?;
    let elevated = ops.is_elevated();
    let items: Vec<Value> = weak_pc_package()
        .iter()
        .filter_map(|id| find_tweak(id))
        .map(|t| preview_item(node, ops, t, elevated))
        .collect();
    let blocked = items.iter().filter(|i| i["needs_admin"] == true && !elevated).count();
    Ok(json!({
        "dry_run": true,
        "package": "weak_pc",
        "session_id": Value::Null,
        "elevated": elevated,
        "needs_admin": blocked > 0,
        "needs_admin_count": blocked,
        "items": items,
    }))
}

/// Откат всех твиков одной сессии (в обратном порядке применения). Шаг, на
/// котором не хватило прав или случился сбой, остаётся применённым и попадает
/// в `failed`; остальные откатываются.
pub fn rollback_session(node: &Arc<Node>, ops: &dyn SystemOps, session: &str, confirm_battery: bool) -> AppResult<Value> {
    require_adult(node)?;
    require_windows_ops(ops)?;
    let _serial = tweak_lock();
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
    let elevated = ops.is_elevated();
    let mut rolled_back = Vec::new();
    let mut failed = Vec::new();
    for (tweak_id, before, _) in entries {
        let Some(tweak) = find_tweak(&tweak_id) else { continue };
        match rollback_step(node, ops, tweak, &before, elevated) {
            Ok(v) => rolled_back.push(v),
            Err(fail) => failed.push(fail_json(tweak, &fail, "rollback", Some(session))),
        }
    }
    let status = package_summary(&rolled_back, &failed);
    let needs_admin = failed.iter().any(|f| f["reason"] == "needs_admin");
    Ok(json!({
        "session_id": session,
        "status": if status == "applied" { "rolled_back" } else { status },
        "rolled_back": rolled_back,
        "failed": failed,
        "needs_admin": needs_admin,
        "elevated": elevated,
    }))
}

pub fn journal(node: &Arc<Node>, limit: i64) -> AppResult<Value> {
    require_adult(node)?;
    let conn = node.db.lock().expect("db lock");
    let items: Vec<Value> = {
        let mut stmt = conn.prepare(
            "SELECT id, tweak_id, session_id, action, risk, before_value, after_value, applied_at, rolled_back, status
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
                // `failed_restore`: применение сорвалось и сразу вернуть не удалось; откат доступен.
                "status": r.get::<_, Option<String>>(9)?,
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
    // Не Windows (например, Android): обычный ответ 200 с `supported: false`, без ошибок и без записи в систему.
    let windows = ops.is_windows();
    Ok(json!({
        "os": info["os"],
        "supported": windows,
        "is_windows": windows,
        "role": crate::location::current_role(node),
        "power": reading.to_json(),
        "battery_threshold": battery_threshold(node),
        "background_allowed": background_allowed(&reading, battery_threshold(node)),
        "tweaks_applied": applied,
        "journal_entries": journal_count,
        "snapshots": snapshot_count,
        "last_snapshot_at": last_snapshot,
        "last_snapshot_age_secs": last_snapshot.map(|t| (now - t).max(0)),
        "system_changes_available": windows,
        "elevated": ops.is_elevated(),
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

    #[test]
    fn reg_value_journal_encoding_roundtrip() {
        for v in [
            RegValue::dword(7),
            RegValue::new(RegKind::Qword, "18446744073709551615"),
            RegValue::new(RegKind::Sz, "a  b: c"),
            RegValue::new(RegKind::ExpandSz, "%TEMP%\\x"),
            RegValue::new(RegKind::MultiSz, "a\\0b"),
            RegValue::new(RegKind::Binary, "0A0B"),
        ] {
            assert_eq!(RegValue::decode(&v.encode()), Some(v));
        }
        // Старая запись без типа не разбирается: подставляется тип твика.
        assert_eq!(RegValue::decode("1"), None);
        let t = find_tweak("disable_game_bar").unwrap();
        assert_eq!(registry_before(t, "1"), Some(RegValue::dword(1)));
    }

    #[test]
    fn parses_reg_export_all_types_and_ignores_other_sections() {
        let text = "Windows Registry Editor Version 5.00\r\n\r\n\
[HKEY_CURRENT_USER\\Software\\X]\r\n\
\"S\"=\"Привіт  ёж\"\r\n\
\"D\"=dword:0000000a\r\n\
\"M\"=hex(7):61,00,00,00,62,00,00,00,00,00\r\n\
\"E\"=hex(2):25,00,54,00,45,00,4d,00,50,00,25,00,5c,00,78,00,00,00\r\n\
\"Q\"=hex(b):0a,00,00,00,00,00,00,00\r\n\
\"B\"=hex:0a,0b,\\\r\n  0c\r\n\
\"N\\\"q\"=\"a\\\\\\\"b\"\r\n\
\"U\"=hex(4):01,00\r\n\
\r\n\
[HKEY_CURRENT_USER\\Software\\X\\Sub]\r\n\
\"S\"=\"other\"\r\n";
        let key = r"HKEY_CURRENT_USER\Software\X";
        let get = |n: &str| parse_reg_export(text, key, n);
        assert_eq!(get("S").unwrap(), Some(RegValue::new(RegKind::Sz, "Привіт  ёж")));
        assert_eq!(get("s").unwrap(), Some(RegValue::new(RegKind::Sz, "Привіт  ёж")), "names are case-insensitive");
        assert_eq!(get("D").unwrap(), Some(RegValue::dword(10)));
        assert_eq!(get("M").unwrap(), Some(RegValue::new(RegKind::MultiSz, "a\\0b")));
        assert_eq!(get("E").unwrap(), Some(RegValue::new(RegKind::ExpandSz, "%TEMP%\\x")));
        assert_eq!(get("Q").unwrap(), Some(RegValue::new(RegKind::Qword, "10")));
        assert_eq!(get("B").unwrap(), Some(RegValue::new(RegKind::Binary, "0A0B0C")), "wrapped hex lines are joined");
        assert_eq!(get("N\"q").unwrap(), Some(RegValue::new(RegKind::Sz, "a\\\"b")));
        assert!(get("U").is_err(), "REG_DWORD_BIG_ENDIAN and other types are rejected");
        assert_eq!(get("Missing").unwrap(), None);
        // Значение из вложенного раздела не подставляется.
        assert_eq!(parse_reg_export(text, r"HKEY_CURRENT_USER\Software\Y", "S").unwrap(), None);
    }

    #[test]
    fn parses_reg_query_lines_without_collapsing_spaces() {
        let (n, k, d) = parse_reg_query_line("    Some Name    REG_DWORD    0x1").unwrap();
        assert_eq!((n.as_str(), k.as_str(), d.as_str()), ("Some Name", "REG_DWORD", "0x1"));
        assert_eq!(parse_numeric_query_value("REG_DWORD", "0xff").unwrap(), Some(RegValue::dword(255)));
        assert_eq!(parse_numeric_query_value("REG_QWORD", "0x10").unwrap(), Some(RegValue::new(RegKind::Qword, "16")));
        assert_eq!(parse_numeric_query_value("REG_BINARY", "0a0B").unwrap(), Some(RegValue::new(RegKind::Binary, "0A0B")));
        assert_eq!(parse_numeric_query_value("REG_SZ", "x").unwrap(), None, "text types go through reg export");
        assert!(parse_numeric_query_value("REG_NONE", "").is_err());
        assert!(parse_reg_query_line("HKEY_LOCAL_MACHINE\\SOFTWARE").is_none());
    }

    #[test]
    fn parses_sc_output_independent_of_language() {
        let qc = "SERVICE_NAME: DiagTrack\n        TYPE               : 10  WIN32_OWN_PROCESS \n        START_TYPE         : 2   AUTO_START\n        DISPLAY_NAME       : \u{fffd}\u{fffd}\n";
        assert_eq!(parse_sc_qc(qc).unwrap(), ServiceStart::Auto);
        assert_eq!(parse_sc_qc("        START_TYPE         : 2   AUTO_START  (DELAYED)\n").unwrap(), ServiceStart::AutoDelayed);
        assert_eq!(parse_sc_qc("START_TYPE : 3   DEMAND_START\n").unwrap(), ServiceStart::Demand);
        assert_eq!(parse_sc_qc("START_TYPE : 4   DISABLED\n").unwrap(), ServiceStart::Disabled);
        assert_eq!(parse_sc_qc("START_TYPE : 1   SYSTEM_START\n").unwrap(), ServiceStart::System);
        assert!(parse_sc_qc("nothing here").is_err());
        assert_eq!(parse_sc_query_running("        STATE              : 4  RUNNING \n").unwrap(), true);
        assert_eq!(parse_sc_query_running("        STATE              : 1  STOPPED \n").unwrap(), false);
        assert!(parse_sc_query_running("x").is_err());
    }

    #[test]
    fn service_info_journal_roundtrip() {
        let info = ServiceInfo { start: ServiceStart::AutoDelayed, running: true };
        assert_eq!(ServiceInfo::decode(&info.encode()), Some(info));
        assert_eq!(ServiceInfo::decode("service:bogus;running"), None);
        assert_eq!(ServiceInfo::decode("demand"), None);
    }

    #[test]
    fn tweaks_needing_admin_are_flagged_and_package_starts_with_user_tweaks() {
        for id in ["disable_telemetry_policy", "disable_diagtrack", "disable_hibernation", "disable_delivery_optimization", "disable_cortana_policy"] {
            assert!(find_tweak(id).unwrap().needs_admin(), "{id}");
        }
        for id in ["disable_consumer_features", "disable_ads_id", "disable_background_apps", "disable_game_bar", "disable_start_tips"] {
            assert!(!find_tweak(id).unwrap().needs_admin(), "{id}");
        }
        let flags: Vec<bool> = weak_pc_package().iter().map(|id| find_tweak(id).unwrap().needs_admin()).collect();
        let first_admin = flags.iter().position(|f| *f).unwrap();
        assert!(flags[first_admin..].iter().all(|f| *f), "all user tweaks come before admin ones");
    }

    #[test]
    fn console_text_keeps_ascii_of_non_utf8_output() {
        assert_eq!(console_text(b"ERROR: Access is denied.\r\n"), "ERROR: Access is denied.");
        assert_eq!(console_text(&[0x8e, b'K', 0x8f]), "?K?");
        assert_eq!(console_text("Відмовлено".as_bytes()), "Відмовлено");
    }

    /// Настоящий reg.exe на временном разделе HKCU (раздел удаляется в конце).
    #[cfg(windows)]
    #[test]
    fn windows_ops_registry_roundtrip_missing_and_unreadable() {
        let ops = WindowsOps;
        let path = format!(r"Software\DppSyshelpTest{}", std::process::id());
        let key = format!(r"HKCU\{path}");
        let cleanup = || {
            let _ = std::process::Command::new("reg.exe").args(["delete", &key, "/f"]).output();
        };
        cleanup();
        // Раздела нет: «нет значения», не ошибка.
        assert_eq!(ops.read_registry("HKCU", &path, "Nope").unwrap(), None);
        let values = [
            ("D", RegValue::dword(5)),
            ("Q", RegValue::new(RegKind::Qword, "4294967296")),
            ("S", RegValue::new(RegKind::Sz, "Привіт  ёж, два  пробела")),
            ("E", RegValue::new(RegKind::ExpandSz, "%TEMP%\\x y")),
            ("M", RegValue::new(RegKind::MultiSz, "one\\0two words")),
            ("B", RegValue::new(RegKind::Binary, "0A0B")),
        ];
        for (name, v) in &values {
            ops.write_registry("HKCU", &path, name, Some(v)).unwrap();
        }
        for (name, v) in &values {
            assert_eq!(ops.read_registry("HKCU", &path, name).unwrap().as_ref(), Some(v), "value {name}");
        }
        // Раздел есть, значения нет.
        assert_eq!(ops.read_registry("HKCU", &path, "Nope").unwrap(), None);
        // Удаление значения и повторное удаление несуществующего — без ошибки.
        ops.write_registry("HKCU", &path, "D", None).unwrap();
        ops.write_registry("HKCU", &path, "D", None).unwrap();
        assert_eq!(ops.read_registry("HKCU", &path, "D").unwrap(), None);
        cleanup();
        assert_eq!(ops.read_registry("HKCU", &path, "S").unwrap(), None);
        // Раздел, который нельзя прочитать: ошибка, а не «нет значения».
        if !ops.is_elevated() {
            assert!(ops.read_registry("HKLM", "SECURITY", "x").is_err());
        }
        // Права определяются без паники, служба читается.
        let _ = ops.is_elevated();
        assert!(ops.service_info("Winmgmt").is_ok());
        assert!(ops.service_info("DppNoSuchService").is_err());
    }
}
