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
//!
//! Если владелец запустил помощника с правами администратора ([`helper`], окно
//! UAC один раз за сеанс), такие твики идут через него: с проверками внутри
//! помощника и снимком прежнего состояния перед каждым изменением.

pub mod cleanup;
pub mod health;
pub mod helper;
pub mod passport;
pub mod sets;
pub mod startup;

use crate::db::Node;
use crate::error::{AppError, AppResult};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

pub const BATTERY_THRESHOLD_SETTING: &str = "syshelp_battery_threshold";
pub const DEFAULT_BATTERY_THRESHOLD: i64 = 30;
/// Износ выше 40 % (осталось меньше 60 % проектной ёмкости) — батарея ненадёжна.
pub const WORN_HEALTHY_BELOW_PERCENT: f64 = 60.0;
pub const MIN_DUP_SIZE: u64 = 1024;
pub const MAX_SCAN_ENTRIES: usize = 20_000;

pub const NEEDS_ADMIN_RU: &str =
    "Для этого изменения нужны права администратора: нажмите «Разрешить изменения» в разделе «Мой ПК» или запустите MultiStation от имени администратора.";
pub const NEEDS_ADMIN_EN: &str = "This change needs administrator rights: press “Allow changes” in the “My PC” section, or run MultiStation as administrator.";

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
        Self {
            kind,
            data: data.into(),
        }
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
        Some(Self {
            kind,
            data: data.to_string(),
        })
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
            RegKind::Binary if self.data.is_empty() => {
                Err("пустое двоичное значение нельзя восстановить через reg.exe".to_string())
            }
            RegKind::MultiSz if self.data.is_empty() => {
                Err("пустое многострочное значение нельзя восстановить через reg.exe".to_string())
            }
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

    /// Число `Start` из реестра и `START_TYPE` из `sc qc` (отложенный запуск — отдельный признак).
    fn from_code(code: u32) -> Option<Self> {
        Some(match code {
            0 => ServiceStart::Boot,
            1 => ServiceStart::System,
            2 => ServiceStart::Auto,
            3 => ServiceStart::Demand,
            4 => ServiceStart::Disabled,
            _ => return None,
        })
    }

    /// Boot и System меняет только драйверное ядро: их не трогаем. Это же правило — для `Start` в реестре
    /// ([`start_value_changeable`]) и для `sc config … start=` ([`command_protected`]).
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
        format!(
            "service:{};{}",
            self.start.tag(),
            if self.running { "running" } else { "stopped" }
        )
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
        format!(
            "{}, {}",
            self.start.tag(),
            if self.running { "running" } else { "stopped" }
        )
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
        benefit: "Меньше диагностических данных. На скорость почти не влияет.",
        benefit_en: "Less diagnostic data. Makes almost no difference to speed.",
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
        benefit: "Меньше отправки диагностических данных. На скорость почти не влияет.",
        benefit_en: "Less diagnostic data sent. Makes almost no difference to speed.",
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
        caveat: "В Windows 11 фоновая работа настраивается у каждого приложения отдельно: действует ли там этот общий выключатель, не подтверждено.",
        caveat_en: "Windows 11 sets background activity per app: whether this global switch works there is not confirmed.",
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
        title: "Отключить советы Windows",
        title_en: "Turn off Windows tips",
        what: "SubscribedContent-338389Enabled = 0.",
        what_en: "SubscribedContent-338389Enabled = 0.",
        benefit: "Меньше всплывающих советов. На скорость почти не влияет.",
        benefit_en: "Fewer pop-up tips. Makes almost no difference to speed.",
        risk: Risk::Low,
        risk_note: "Только оформление; откат возвращает значение.",
        risk_note_en: "Cosmetic only; rollback restores the value.",
        caveat: "Параметр отвечает за общие советы Windows. Что он убирает именно рекомендации в «Пуске», Microsoft не подтверждает.",
        caveat_en: "This setting covers general Windows tips. Microsoft does not confirm that it removes recommendations in Start.",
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
        title: "Раздача обновлений только внутри дома",
        title_en: "Share updates inside your home network only",
        what: "Политика DeliveryOptimization\\DODownloadMode = 1.",
        what_en: "Policy DeliveryOptimization\\DODownloadMode = 1.",
        benefit: "Компьютер не раздаёт обновления в интернет, а домашние компьютеры по-прежнему делятся ими друг с другом.",
        benefit_en: "The PC does not upload updates to the internet, while computers at home still share them.",
        risk: Risk::Low,
        risk_note: "Откат возвращает прежнее значение или удаляет политику.",
        risk_note_en: "Rollback restores the previous value or removes the policy.",
        caveat: "Windows обычно уже так настроена: пункт полезен, если разрешён обмен с компьютерами из интернета.",
        caveat_en: "Windows is usually set this way already: this helps if sharing with internet PCs is allowed.",
        reversible: true,
        duration_secs: 5,
        kind: TweakKind::Registry {
            hive: "HKLM",
            path: r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization",
            name: "DODownloadMode",
            kind: RegKind::Dword,
            on: "1",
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
        caveat: "Только для Windows 10: на Windows 11 Cortana уже не встроена в поиск.",
        caveat_en: "Windows 10 only: on Windows 11 Cortana is no longer part of Search.",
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
        benefit: "Освобождает на диске около 40 % объёма оперативной памяти (примерно 1,5 ГБ при 4 ГБ памяти).",
        benefit_en: "Frees disk space of about 40% of the RAM size (roughly 1.5 GB with 4 GB of RAM).",
        risk: Risk::High,
        risk_note: "Ноутбук без гибернации при севшей батарее потеряет несохранённую работу. Перестанет работать и быстрый запуск. Откат возвращает прежнее состояние гибернации.",
        risk_note_en: "Without hibernation a laptop loses unsaved work when the battery runs out. Fast Startup stops working too. Rollback restores the previous hibernation state.",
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
    if let Some(t) = CATALOG.iter().find(|t| t.id == id) {
        return Some(t);
    }
    // Пункты автозагрузки и службы: цель описана самим id.
    if let Some(t) = startup::dynamic_tweak(id) {
        return Some(t);
    }
    #[cfg(test)]
    {
        return TEST_TWEAKS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .copied()
            .find(|t| t.id == id);
    }
    #[allow(unreachable_code)]
    None
}

/// Твики, которых нет в каталоге, только для тестов этого крейта (нужны, чтобы проверить защиту на пути
/// «id из запроса → каталог», в том числе через HTTP и откат по журналу). Только добавляются, id уникальны.
#[cfg(test)]
static TEST_TWEAKS: Mutex<Vec<&'static Tweak>> = Mutex::new(Vec::new());

#[cfg(test)]
pub(crate) fn register_test_tweak(t: Tweak) -> &'static Tweak {
    let mut list = TEST_TWEAKS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(found) = list.iter().copied().find(|x| x.id == t.id) {
        return found;
    }
    let t: &'static Tweak = Box::leak(Box::new(t));
    list.push(t);
    t
}

/// Пакет «Меньше рекламы и сбора данных»: набор безопасных пользовательских и политических твиков.
/// Сначала твики текущего пользователя (HKCU, права не нужны), затем те, что
/// требуют администратора: без прав применится хотя бы первая часть.
pub fn privacy_package() -> &'static [&'static str] {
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
        "helper_allowed": t.needs_admin() && helper::helper_allows(t),
        "effect": sets::tweak_effect(t.id),
        "reversible": t.reversible,
        "duration_secs": t.duration_secs,
        "windows_only": true,
    })
}

// ---------------------------------------------------------------------------
// Защищённые цели (deny-list)
//
// Каталог твиков задан в коде, произвольных путей и служб API не принимает. Список ниже — вторая линия обороны: на
// случай будущих твиков (автозагрузка и службы, помощник с правами администратора), ошибки в каталоге или
// подменённой записи журнала. Цель из списка не меняется ни при применении, ни при откате, ни в пакете; сам список
// при этом не делает ничего «безопасным» — остальные твики по-прежнему проходят права, питание и журнал.
//
// Сопоставление устойчиво к записи пути: регистр букв, `HKLM`/`HKEY_LOCAL_MACHINE`/`HKLM:`, `Registry::`,
// `Microsoft.PowerShell.Core\Registry::`, `Computer\`, `\\?\`, `\\.\`, `\??\`, `\Registry\Machine`, `/` вместо `\`,
// лишние и концевые разделители, пробелы вокруг частей, `.` и `..` (проверяются и путь после `..`, и путь «как
// написан» — защищён, если защищён любой из них), `ControlSet001…` = `CurrentControlSet`, `Wow6432Node`,
// `HKU\<SID>` = `HKCU`, `HKU\<SID>_Classes` и `HKCR` = `Software\Classes` обоих кустов, `HKCC`. Путь, который нельзя
// однозначно разобрать (неизвестный куст, управляющие символы, `..` выше корня, повтор куста, не-ASCII символ, который
// Windows без учёта регистра примет за ASCII, — `ſ`, знак Кельвина), считается защищённым.
//
// Не покрыто (теоретический риск): раздел-ссылка реестра (`REG_LINK`, `SymbolicLinkValue`). reg.exe открывает такие
// разделы с переходом по ссылке, а признак ссылки виден только при открытии с `REG_OPTION_OPEN_LINK`, поэтому
// чтением через `reg query` ссылку не распознать; создать новую ссылку reg.exe не умеет.

/// Коды отказа по паспорту компьютера.
pub const VIEW_ONLY_CODE: &str = "view_only";
pub const NOT_SUITABLE_CODE: &str = "not_suitable";

/// Машинный код ответа (`"code"` в теле ошибки) для интерфейса.
pub const PROTECTED_TARGET_CODE: &str = "protected_target";
pub const PROTECTED_TARGET_RU: &str =
    "Это системная настройка Windows, менять её здесь небезопасно.";
pub const PROTECTED_TARGET_EN: &str =
    "This is a core Windows setting, it is not safe to change it here.";

/// Разделы реестра, которые не меняются вместе со всеми подразделами. Пишутся как в regedit; часть `*` — любой один
/// раздел. Внутри закрытых разделов открыто только то, что перечислено в [`PROTECTED_REG_EXCEPTIONS`],
/// [`PROTECTED_REG_VALUE_EXCEPTIONS`] и [`PROTECTED_REG_DATA_EXCEPTIONS`].
pub const PROTECTED_REG_PATHS: &[&str] = &[
    // Кусты учётных записей и политики безопасности, хранилище загрузки (BCD), снимок оборудования.
    r"HKLM\SAM",
    r"HKLM\SECURITY",
    r"HKLM\BCD00000000",
    r"HKLM\HARDWARE",
    // Загрузка: выбор набора управления, программа установки (CmdLine запускается при загрузке от SYSTEM),
    // буквы дисков, база драйверов и экземпляры устройств.
    r"HKLM\SYSTEM\Select",
    r"HKLM\SYSTEM\Setup",
    r"HKLM\SYSTEM\MountedDevices",
    r"HKLM\SYSTEM\DriverDatabase",
    r"HKLM\SYSTEM\CurrentControlSet\Enum",
    // Диспетчер сеансов — закрыт по умолчанию, открыты только разделы из PROTECTED_REG_EXCEPTIONS (Power — быстрый
    // запуск, Memory Management\PrefetchParameters — предвыборка). Закрыты значения BootExecute, SetupExecute,
    // PendingFileRenameOperations, ProtectionMode, SafeDllSearchMode, ExcludeFromKnownDlls, GlobalFlag и подразделы
    // Environment (Path, ComSpec), Subsystems, KnownDLLs, AppCertDlls, DOS Devices, Memory Management
    // (FeatureSettingsOverride — защита от Spectre). Ошибка здесь — Windows не загружается или теряет защиту.
    r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager",
    // Безопасный режим; классы дисков, томов и контроллеров хранения (фильтры UpperFilters/LowerFilters остальных
    // классов — в PROTECTED_REG_VALUES, прочие настройки устройств, например PnPCapabilities сетевой карты, открыты);
    // порядок загрузки групп служб, кодовые страницы.
    r"HKLM\SYSTEM\CurrentControlSet\Control\SafeBoot",
    r"HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e967-e325-11ce-bfc1-08002be10318}",
    r"HKLM\SYSTEM\CurrentControlSet\Control\Class\{71a27cdd-812a-11d0-bec7-08002be2092f}",
    r"HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e97b-e325-11ce-bfc1-08002be10318}",
    r"HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e96a-e325-11ce-bfc1-08002be10318}",
    r"HKLM\SYSTEM\CurrentControlSet\Control\CriticalDeviceDatabase",
    r"HKLM\SYSTEM\CurrentControlSet\Control\ServiceGroupOrder",
    r"HKLM\SYSTEM\CurrentControlSet\Control\GroupOrderList",
    r"HKLM\SYSTEM\CurrentControlSet\Control\Nls",
    // LSA (пакеты проверки подлинности, RunAsPPL, LmCompatibilityLevel), поставщики безопасности и SCHANNEL,
    // целостность кода (HVCI), VBS/Credential Guard, криптография, BitLocker.
    r"HKLM\SYSTEM\CurrentControlSet\Control\Lsa",
    r"HKLM\SYSTEM\CurrentControlSet\Control\LsaExtensionConfig",
    r"HKLM\SYSTEM\CurrentControlSet\Control\SecurityProviders",
    r"HKLM\SYSTEM\CurrentControlSet\Control\CI",
    r"HKLM\SYSTEM\CurrentControlSet\Control\DeviceGuard",
    r"HKLM\SYSTEM\CurrentControlSet\Control\Cryptography",
    r"HKLM\SYSTEM\CurrentControlSet\Control\BitLocker",
    // Перехват паролей через сетевого поставщика, доступ к удалённому реестру, удалённый рабочий стол (открыто только
    // усиление — PROTECTED_REG_DATA_EXCEPTIONS), мониторы и среды печати (мониторы и процессоры печати — известный
    // способ закрепиться в системе).
    r"HKLM\SYSTEM\CurrentControlSet\Control\NetworkProvider",
    r"HKLM\SYSTEM\CurrentControlSet\Control\SecurePipeServers",
    r"HKLM\SYSTEM\CurrentControlSet\Control\Terminal Server",
    r"HKLM\SYSTEM\CurrentControlSet\Control\Print\Monitors",
    r"HKLM\SYSTEM\CurrentControlSet\Control\Print\Environments",
    // Журналы событий безопасности и Защитника, которые пишутся с самой загрузки (телеметрийный
    // AutoLogger-Diagtrack-Listener сюда не входит).
    r"HKLM\SYSTEM\CurrentControlSet\Control\WMI\Autologger\EventLog-Security",
    r"HKLM\SYSTEM\CurrentControlSet\Control\WMI\Autologger\EventLog-System",
    r"HKLM\SYSTEM\CurrentControlSet\Control\WMI\Autologger\EventLog-Application",
    r"HKLM\SYSTEM\CurrentControlSet\Control\WMI\Autologger\DefenderApiLogger",
    r"HKLM\SYSTEM\CurrentControlSet\Control\WMI\Autologger\DefenderAuditLogger",
    // Правила брандмауэра (хранятся под службой SharedAccess), стек Winsock (поставщики LSP), параметры IPv6
    // (DisabledComponents — IPv6 нужен самому узлу), права доступа к любой службе (её подраздел Security). Разделы
    // служб из PROTECTED_SERVICES защищены отдельно, значения любой службы — в PROTECTED_REG_VALUES.
    r"HKLM\SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy",
    r"HKLM\SYSTEM\CurrentControlSet\Services\WinSock2\Parameters",
    r"HKLM\SYSTEM\CurrentControlSet\Services\Tcpip6\Parameters",
    r"HKLM\SYSTEM\CurrentControlSet\Services\*\Security",
    // Вход в систему (Shell, Userinit, AutoAdminLogon), подмена программ отладчиком (IFEO, SilentProcessExit, AeDebug —
    // отладчик при падении программы), AppInit_DLLs, группы svchost, профили пользователей, восстановление системы,
    // задания планировщика (TaskCache).
    r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon",
    r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options",
    r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SilentProcessExit",
    r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\AeDebug",
    r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Windows",
    r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Svchost",
    r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList",
    r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore",
    r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Schedule\TaskCache",
    r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\SystemRestore",
    // UAC (EnableLUA, ConsentPromptBehaviorAdmin, PromptOnSecureDesktop, FilterAdministratorToken,
    // LocalAccountTokenFilterPolicy), поставщики учётных данных экрана входа.
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System",
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Authentication",
    // Обновления Windows (в том числе через MDM-политики PolicyManager и «Параметры» UX\Settings) и хранилище
    // компонентов.
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate",
    r"HKLM\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate",
    r"HKLM\SOFTWARE\Microsoft\WindowsUpdate\UX\Settings",
    r"HKLM\SOFTWARE\Microsoft\PolicyManager\current\device\Update",
    r"HKLM\SOFTWARE\Microsoft\PolicyManager\default\Update",
    r"HKLM\SOFTWARE\Microsoft\PolicyManager\default\device\Update",
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing",
    // Каналы журнала событий.
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\WINEVT",
    r"HKLM\SOFTWARE\Policies\Microsoft\Windows\EventLog",
    // Защитник Windows (в том числе исключения и MDM-политики), брандмауэр, политики запуска программ (SRP,
    // AppLocker), VBS, BitLocker, удалённый рабочий стол.
    r"HKLM\SOFTWARE\Microsoft\Windows Defender",
    r"HKLM\SOFTWARE\Microsoft\Windows Defender Security Center",
    r"HKLM\SOFTWARE\Microsoft\Windows Advanced Threat Protection",
    r"HKLM\SOFTWARE\Microsoft\PolicyManager\current\device\Defender",
    r"HKLM\SOFTWARE\Microsoft\PolicyManager\default\Defender",
    r"HKLM\SOFTWARE\Microsoft\PolicyManager\default\device\Defender",
    r"HKLM\SOFTWARE\Policies\Microsoft\Windows Defender",
    r"HKLM\SOFTWARE\Policies\Microsoft\Windows Defender Security Center",
    r"HKLM\SOFTWARE\Policies\Microsoft\Windows Advanced Threat Protection",
    r"HKLM\SOFTWARE\Policies\Microsoft\WindowsFirewall",
    r"HKLM\SOFTWARE\Policies\Microsoft\Windows\Safer",
    r"HKLM\SOFTWARE\Policies\Microsoft\Windows\SrpV2",
    r"HKLM\SOFTWARE\Policies\Microsoft\Windows\DeviceGuard",
    r"HKLM\SOFTWARE\Policies\Microsoft\FVE",
    r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Terminal Services",
    // Криптография (MachineGuid, поставщики), DCOM и RPC; помощники netsh (их DLL грузит netsh.exe), Active Setup
    // (StubPath запускается при входе каждого пользователя).
    r"HKLM\SOFTWARE\Microsoft\Cryptography",
    r"HKLM\SOFTWARE\Microsoft\Ole",
    r"HKLM\SOFTWARE\Microsoft\Rpc",
    r"HKLM\SOFTWARE\Microsoft\NetSh",
    r"HKLM\SOFTWARE\Microsoft\Active Setup\Installed Components",
    // Запуск программ и известные обходы UAC (ms-settings, mscfile, Folder, Launcher.SystemSettings и приложение
    // «Параметры» AppX82a6…) — в обоих кустах.
    r"HKLM\SOFTWARE\Classes\exefile",
    r"HKLM\SOFTWARE\Classes\comfile",
    r"HKLM\SOFTWARE\Classes\batfile",
    r"HKLM\SOFTWARE\Classes\cmdfile",
    r"HKLM\SOFTWARE\Classes\piffile",
    r"HKLM\SOFTWARE\Classes\scrfile",
    r"HKLM\SOFTWARE\Classes\lnkfile",
    r"HKLM\SOFTWARE\Classes\mscfile",
    r"HKLM\SOFTWARE\Classes\.exe",
    r"HKLM\SOFTWARE\Classes\.com",
    r"HKLM\SOFTWARE\Classes\.bat",
    r"HKLM\SOFTWARE\Classes\.cmd",
    r"HKLM\SOFTWARE\Classes\.lnk",
    r"HKLM\SOFTWARE\Classes\ms-settings",
    r"HKLM\SOFTWARE\Classes\Folder\shell\open",
    r"HKLM\SOFTWARE\Classes\Launcher.SystemSettings",
    r"HKLM\SOFTWARE\Classes\AppX82a6gwre4fdg3bt635tn5ctqjf8msdd2",
    r"HKCU\Software\Classes\exefile",
    r"HKCU\Software\Classes\comfile",
    r"HKCU\Software\Classes\batfile",
    r"HKCU\Software\Classes\cmdfile",
    r"HKCU\Software\Classes\piffile",
    r"HKCU\Software\Classes\scrfile",
    r"HKCU\Software\Classes\lnkfile",
    r"HKCU\Software\Classes\mscfile",
    r"HKCU\Software\Classes\.exe",
    r"HKCU\Software\Classes\.com",
    r"HKCU\Software\Classes\.bat",
    r"HKCU\Software\Classes\.cmd",
    r"HKCU\Software\Classes\.lnk",
    r"HKCU\Software\Classes\ms-settings",
    r"HKCU\Software\Classes\Folder\shell\open",
    r"HKCU\Software\Classes\Launcher.SystemSettings",
    r"HKCU\Software\Classes\AppX82a6gwre4fdg3bt635tn5ctqjf8msdd2",
    // Текущий пользователь: подмена оболочки входа, запрет диспетчера задач и редактора реестра; список запрещённых
    // программ DisallowRun (в обоих кустах).
    r"HKCU\Software\Microsoft\Windows NT\CurrentVersion\Winlogon",
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\System",
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer\DisallowRun",
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Explorer\DisallowRun",
];

/// Разделы внутри закрытых, которые открыты вместе с подразделами (то, что нужно будущим твикам): быстрый запуск
/// (`HiberbootEnabled`) и предвыборка (`EnablePrefetcher`, `EnableSuperfetch`).
pub const PROTECTED_REG_EXCEPTIONS: &[&str] = &[
    r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Power",
    r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management\PrefetchParameters",
];

/// Отдельные значения (`*` в пути — любой один раздел); соседние значения тех же разделов открыты.
pub const PROTECTED_REG_VALUES: &[(&str, &str)] = &[
    // SmartScreen.
    (
        r"HKLM\SOFTWARE\Policies\Microsoft\Windows\System",
        "EnableSmartScreen",
    ),
    (
        r"HKLM\SOFTWARE\Policies\Microsoft\Windows\System",
        "ShellSmartScreenLevel",
    ),
    (
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer",
        "SmartScreenEnabled",
    ),
    // Программа, библиотека, вид и учётная запись любой службы, действия при сбое (FailureCommand запускает команду от
    // имени службы). Тип запуска `Start` — отдельное правило: только 2–4 и только поверх 2–4.
    (r"HKLM\SYSTEM\CurrentControlSet\Services\*", "ImagePath"),
    (r"HKLM\SYSTEM\CurrentControlSet\Services\*", "ServiceDll"),
    (r"HKLM\SYSTEM\CurrentControlSet\Services\*", "Type"),
    (r"HKLM\SYSTEM\CurrentControlSet\Services\*", "ObjectName"),
    (
        r"HKLM\SYSTEM\CurrentControlSet\Services\*",
        "FailureCommand",
    ),
    (
        r"HKLM\SYSTEM\CurrentControlSet\Services\*",
        "FailureActions",
    ),
    (
        r"HKLM\SYSTEM\CurrentControlSet\Services\*\Parameters",
        "ServiceDll",
    ),
    // Фильтры классов устройств (без них пропадают клавиатура, диски, камера) — у класса и у его устройств.
    (
        r"HKLM\SYSTEM\CurrentControlSet\Control\Class\*",
        "UpperFilters",
    ),
    (
        r"HKLM\SYSTEM\CurrentControlSet\Control\Class\*",
        "LowerFilters",
    ),
    (
        r"HKLM\SYSTEM\CurrentControlSet\Control\Class\*\*",
        "UpperFilters",
    ),
    (
        r"HKLM\SYSTEM\CurrentControlSet\Control\Class\*\*",
        "LowerFilters",
    ),
    // Переменные среды пользователя, которыми подменяют системную папку (известный обход UAC); остальные открыты.
    (r"HKCU\Environment", "windir"),
    (r"HKCU\Environment", "SystemRoot"),
    // Команда при каждом запуске cmd.exe.
    (r"HKLM\SOFTWARE\Microsoft\Command Processor", "AutoRun"),
    (r"HKCU\Software\Microsoft\Command Processor", "AutoRun"),
    // Запрет запуска программ и окна «Выполнить».
    (
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Explorer",
        "DisallowRun",
    ),
    (
        r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Explorer",
        "NoRun",
    ),
    (
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer",
        "DisallowRun",
    ),
    (
        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer",
        "NoRun",
    ),
];

/// Значения внутри закрытых разделов, которые можно менять (задержка подтверждений TCP для игр и удалённой работы).
/// Только запись и удаление самого значения: раздел целиком (`/va`, удаление раздела) остаётся закрытым.
pub const PROTECTED_REG_VALUE_EXCEPTIONS: &[(&str, &str)] = &[
    (
        r"HKLM\SYSTEM\CurrentControlSet\Services\Tcpip\Parameters",
        "TcpAckFrequency",
    ),
    (
        r"HKLM\SYSTEM\CurrentControlSet\Services\Tcpip\Parameters",
        "TcpNoDelay",
    ),
    (
        r"HKLM\SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces\*",
        "TcpAckFrequency",
    ),
    (
        r"HKLM\SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces\*",
        "TcpNoDelay",
    ),
];

/// Значения закрытых разделов, которые можно записать только с этими данными (DWORD): то, что защиту усиливает
/// (запретить удалённый рабочий стол, требовать проверку подлинности на уровне сети). Ослабление (`fDenyTSConnections=0`,
/// `UserAuthentication=0`, любой `SecurityLayer`) и удаление закрыты — в том числе при откате.
pub const PROTECTED_REG_DATA_EXCEPTIONS: &[(&str, &str, u32)] = &[
    (
        r"HKLM\SYSTEM\CurrentControlSet\Control\Terminal Server",
        "fDenyTSConnections",
        1,
    ),
    (
        r"HKLM\SYSTEM\CurrentControlSet\Control\Terminal Server\WinStations\RDP-Tcp",
        "UserAuthentication",
        1,
    ),
    (
        r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\Terminal Services",
        "fDenyTSConnections",
        1,
    ),
];

/// Автозапуск: значения здесь можно удалять (а отключать — через `StartupApproved`, он не закрыт), но не создавать и не
/// менять. Разделы закрыты вместе с подразделами (RunOnceEx).
pub const NO_NEW_VALUE_KEYS: &[&str] = &[
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce",
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnceEx",
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\RunServices",
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\RunServicesOnce",
    r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Explorer\Run",
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\RunOnce",
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\RunOnceEx",
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\RunServices",
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\RunServicesOnce",
    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer\Run",
];

/// Службы и драйверы, которые не отключаются и не останавливаются: имя службы (как в `sc.exe`) и отображаемые имена
/// (английское и русское; русские — как в Windows 10/11, `ё`/`е` и пробелы не важны). Их разделы
/// `HKLM\SYSTEM\CurrentControlSet\Services\<имя>` тоже защищены (кроме значений из PROTECTED_REG_VALUE_EXCEPTIONS).
pub const PROTECTED_SERVICES: &[(&str, &[&str])] = &[
    // RPC и COM: без них не работает почти ничего, включая сам вход в систему.
    (
        "RpcSs",
        &[
            "Remote Procedure Call (RPC)",
            "Удаленный вызов процедур (RPC)",
        ],
    ),
    (
        "RpcEptMapper",
        &["RPC Endpoint Mapper", "Сопоставитель конечных точек RPC"],
    ),
    (
        "DcomLaunch",
        &[
            "DCOM Server Process Launcher",
            "Модуль запуска процессов DCOM-сервера",
        ],
    ),
    (
        "EventSystem",
        &["COM+ Event System", "Система событий COM+"],
    ),
    // Сеансы, вход, профили, политики, фоновая инфраструктура меню «Пуск» и приложений, учётные записи в приложениях.
    (
        "LSM",
        &["Local Session Manager", "Диспетчер локальных сеансов"],
    ),
    (
        "SamSs",
        &[
            "Security Accounts Manager",
            "Диспетчер учетных записей безопасности",
        ],
    ),
    (
        "ProfSvc",
        &["User Profile Service", "Служба профилей пользователей"],
    ),
    (
        "gpsvc",
        &["Group Policy Client", "Клиент групповой политики"],
    ),
    ("Schedule", &["Task Scheduler", "Планировщик заданий"]),
    ("UserManager", &["User Manager", "Диспетчер пользователей"]),
    ("CoreMessagingRegistrar", &["CoreMessaging"]),
    (
        "BrokerInfrastructure",
        &[
            "Background Tasks Infrastructure Service",
            "Служба инфраструктуры фоновых задач",
        ],
    ),
    (
        "SystemEventsBroker",
        &["System Events Broker", "Брокер системных событий"],
    ),
    (
        "StateRepository",
        &["State Repository Service", "Служба репозитория состояний"],
    ),
    (
        "Appinfo",
        &["Application Information", "Сведения о приложении"],
    ),
    ("Netlogon", &["Netlogon", "Сетевой вход в систему"]),
    (
        "TokenBroker",
        &["Web Account Manager", "Диспетчер веб-учетных записей"],
    ),
    // Журнал событий и WMI.
    ("EventLog", &["Windows Event Log", "Журнал событий Windows"]),
    (
        "Winmgmt",
        &[
            "Windows Management Instrumentation",
            "Инструментарий управления Windows",
        ],
    ),
    // Защита: антивирус, центр безопасности, брандмауэр и его фильтры, ключи и учётные данные, криптография, BitLocker,
    // лицензия Windows.
    (
        "WinDefend",
        &[
            "Microsoft Defender Antivirus Service",
            "Windows Defender Antivirus Service",
            "Служба антивирусной программы Microsoft Defender",
            "Служба антивирусной программы Защитника Windows",
        ],
    ),
    (
        "WdNisSvc",
        &[
            "Microsoft Defender Antivirus Network Inspection Service",
            "Служба проверки сети антивирусной программы Microsoft Defender",
        ],
    ),
    (
        "Sense",
        &[
            "Windows Defender Advanced Threat Protection Service",
            "Microsoft Defender for Endpoint Service",
        ],
    ),
    (
        "SecurityHealthService",
        &["Windows Security Service", "Служба безопасности Windows"],
    ),
    (
        "wscsvc",
        &["Security Center", "Центр обеспечения безопасности"],
    ),
    (
        "mpssvc",
        &[
            "Windows Defender Firewall",
            "Windows Firewall",
            "Брандмауэр Защитника Windows",
            "Брандмауэр Windows",
        ],
    ),
    (
        "BFE",
        &["Base Filtering Engine", "Служба базовой фильтрации"],
    ),
    ("KeyIso", &["CNG Key Isolation", "Изоляция ключей CNG"]),
    (
        "VaultSvc",
        &["Credential Manager", "Диспетчер учетных данных"],
    ),
    (
        "CryptSvc",
        &["Cryptographic Services", "Службы криптографии"],
    ),
    (
        "BDESVC",
        &[
            "BitLocker Drive Encryption Service",
            "Служба шифрования дисков BitLocker",
        ],
    ),
    (
        "sppsvc",
        &["Software Protection", "Защита программного обеспечения"],
    ),
    // Обновления и установка: без них Windows не получает исправления безопасности и не ставит программы.
    ("wuauserv", &["Windows Update", "Центр обновления Windows"]),
    (
        "UsoSvc",
        &[
            "Update Orchestrator Service",
            "Служба оркестратора обновлений",
        ],
    ),
    (
        "WaaSMedicSvc",
        &[
            "Windows Update Medic Service",
            "Служба Medic центра обновления Windows",
        ],
    ),
    (
        "BITS",
        &[
            "Background Intelligent Transfer Service",
            "Фоновая интеллектуальная служба передачи (BITS)",
        ],
    ),
    (
        "TrustedInstaller",
        &["Windows Modules Installer", "Установщик модулей Windows"],
    ),
    ("msiserver", &["Windows Installer", "Установщик Windows"]),
    // Точки восстановления.
    ("VSS", &["Volume Shadow Copy", "Теневое копирование тома"]),
    (
        "swprv",
        &[
            "Microsoft Software Shadow Copy Provider",
            "Программный поставщик теневого копирования (Microsoft)",
        ],
    ),
    // Оборудование и питание.
    ("PlugPlay", &["Plug and Play"]),
    ("Power", &["Power", "Питание"]),
    // Сеть: адрес, имена, определение и список сетей (профиль «Частная/Общественная» для брандмауэра), Wi-Fi, общий
    // доступ к файлам как клиент, точное время (без него не проходят TLS и Kerberos; раздел TimeProviders закрыт
    // вместе со службой). Без них узел теряет семью.
    ("Dhcp", &["DHCP Client", "DHCP-клиент"]),
    ("Dnscache", &["DNS Client", "DNS-клиент"]),
    (
        "NlaSvc",
        &[
            "Network Location Awareness",
            "Сведения о подключенных сетях",
        ],
    ),
    ("netprofm", &["Network List Service", "Служба списка сетей"]),
    (
        "nsi",
        &[
            "Network Store Interface Service",
            "Служба интерфейса сохранения сети",
        ],
    ),
    (
        "Wcmsvc",
        &[
            "Windows Connection Manager",
            "Диспетчер подключений Windows",
        ],
    ),
    ("WlanSvc", &["WLAN AutoConfig", "Служба автонастройки WLAN"]),
    ("LanmanWorkstation", &["Workstation", "Рабочая станция"]),
    ("W32Time", &["Windows Time", "Служба времени Windows"]),
    // Звук.
    ("AudioSrv", &["Windows Audio"]),
    (
        "AudioEndpointBuilder",
        &[
            "Windows Audio Endpoint Builder",
            "Средство построения конечных точек Windows Audio",
        ],
    ),
    // Драйверы загрузки, дисков, файловых систем, сети, ввода и Защитника: отключение — Windows не загружается или
    // теряет диск, сеть, клавиатуру. Тип запуска boot/system и так не меняется, но раздел реестра тоже закрыт.
    ("ACPI", &[]),
    ("pci", &[]),
    ("disk", &[]),
    ("partmgr", &[]),
    ("volmgr", &[]),
    ("volmgrx", &[]),
    ("volsnap", &[]),
    ("mountmgr", &[]),
    ("Ntfs", &[]),
    ("fvevol", &[]),
    ("storahci", &[]),
    ("stornvme", &[]),
    ("CLFS", &[]),
    ("CNG", &[]),
    ("KSecDD", &[]),
    ("KSecPkg", &[]),
    ("FltMgr", &[]),
    ("FileInfo", &[]),
    ("Wof", &[]),
    ("Tcpip", &[]),
    ("NDIS", &[]),
    ("AFD", &[]),
    ("nsiproxy", &[]),
    ("mpsdrv", &[]),
    ("WdFilter", &[]),
    ("WdBoot", &[]),
    ("WdNisDrv", &[]),
    ("kbdclass", &[]),
    ("mouclass", &[]),
    ("i8042prt", &[]),
];

fn lower(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).collect()
}

/// Не-ASCII символ, который Windows при сравнении без учёта регистра может принять за ASCII-букву (`ſ` → `S`,
/// знак Кельвина `K` → `k`, `ı` → `I`, лигатуры `ﬀ` → `FF`), и полноширинные формы ASCII (`Ｓ`). Имя с таким символом
/// считается защищённым: проще отказать, чем повторять таблицу регистра Windows.
fn ascii_lookalike(c: char) -> bool {
    !c.is_ascii()
        && (c.to_uppercase().any(|u| u.is_ascii())
            || c.to_lowercase().any(|l| l.is_ascii())
            || ('\u{FF01}'..='\u{FF5E}').contains(&c))
}

/// Управляющие символы или «двойники» ASCII ([`ascii_lookalike`]).
fn suspicious_name(s: &str) -> bool {
    s.chars().any(|c| c.is_control() || ascii_lookalike(c))
}

/// Префикс без учёта регистра; возвращает остаток строки.
fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let mut rest = s.char_indices();
    for pc in prefix.chars() {
        let (_, c) = rest.next()?;
        if !c.to_lowercase().eq(pc.to_lowercase()) {
            return None;
        }
    }
    Some(rest.next().map(|(i, _)| &s[i..]).unwrap_or(""))
}

fn is_hive_name(comp: &str) -> bool {
    matches!(
        comp.trim_end_matches(':'),
        "hklm"
            | "hkey_local_machine"
            | "hkcu"
            | "hkey_current_user"
            | "hku"
            | "hkey_users"
            | "hkcr"
            | "hkey_classes_root"
            | "hkcc"
            | "hkey_current_config"
            | "registry"
    )
}

/// Части пути после куста: без `Wow6432Node`, `ControlSetNNN` → `currentcontrolset`.
fn canon_tail(mut comps: Vec<String>) -> Vec<String> {
    comps.retain(|c| c != "wow6432node" && c != "wowaa32node");
    if comps.len() >= 3 && comps[0] == "hklm" && comps[1] == "system" {
        let cs = &comps[2];
        if let Some(digits) = cs.strip_prefix("controlset") {
            if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
                comps[2] = "currentcontrolset".to_string();
            }
        }
    }
    comps
}

/// Куст и части пути → канонические пути (`hklm\…` или `hkcu\…`). `None` — разобрать нельзя.
fn map_hive(comps: &[String]) -> Option<Vec<Vec<String>>> {
    let (first, rest) = comps.split_first()?;
    let join = |prefix: &[&str], rest: &[String]| -> Vec<String> {
        prefix
            .iter()
            .map(|p| p.to_string())
            .chain(rest.iter().cloned())
            .collect()
    };
    // Пользовательский куст по SID: `<SID>` — как HKCU, `<SID>_Classes` — его Software\Classes.
    let user = |rest: &[String]| -> Option<Vec<Vec<String>>> {
        match rest.split_first() {
            None => Some(vec![vec!["hku".to_string()]]),
            Some((sid, tail)) => {
                if tail.first().is_some_and(|c| is_hive_name(c)) {
                    return None;
                }
                Some(vec![if sid.ends_with("_classes") {
                    join(&["hkcu", "software", "classes"], tail)
                } else {
                    join(&["hkcu"], tail)
                }])
            }
        }
    };
    let first = first.trim_end_matches(':');
    if first != "registry"
        && first != "hku"
        && first != "hkey_users"
        && rest.first().is_some_and(|c| is_hive_name(c))
    {
        return None;
    }
    let out = match first {
        "hklm" | "hkey_local_machine" => vec![join(&["hklm"], rest)],
        "hkcu" | "hkey_current_user" => vec![join(&["hkcu"], rest)],
        "hku" | "hkey_users" => user(rest)?,
        "hkcr" | "hkey_classes_root" => vec![
            join(&["hklm", "software", "classes"], rest),
            join(&["hkcu", "software", "classes"], rest),
        ],
        "hkcc" | "hkey_current_config" => vec![join(
            &[
                "hklm",
                "system",
                "currentcontrolset",
                "hardware profiles",
                "current",
            ],
            rest,
        )],
        // Путь ядра: \Registry\Machine\…, \Registry\User\<SID>\…
        "registry" => match rest.split_first() {
            Some((m, tail)) if m == "machine" => {
                if tail.first().is_some_and(|c| is_hive_name(c)) {
                    return None;
                }
                vec![join(&["hklm"], tail)]
            }
            Some((u, tail)) if u == "user" => user(tail)?,
            _ => return None,
        },
        _ => return None,
    };
    Some(out.into_iter().map(canon_tail).collect())
}

/// Все канонические формы пути реестра. `None` — путь подозрительный или непонятный (считается защищённым).
fn reg_candidates(hive: &str, path: &str) -> Option<Vec<Vec<String>>> {
    let hive = hive.trim();
    let joined = if hive.is_empty() {
        path.to_string()
    } else {
        format!("{hive}\\{path}")
    };
    if suspicious_name(&joined) {
        return None;
    }
    let mut s: &str = &joined.replace('/', "\\");
    let owned;
    loop {
        let t = s.trim_start_matches(|c: char| c == '\\' || c.is_whitespace());
        let next = [
            "??\\",
            "?\\",
            ".\\",
            "microsoft.powershell.core\\registry::",
            "registry::",
            "computer\\",
            "компьютер\\",
        ]
        .iter()
        .find_map(|p| strip_prefix_ci(t, p));
        match next {
            Some(rest) => s = rest,
            None => {
                s = t;
                break;
            }
        }
    }
    // `HKLM:SOFTWARE` (диск PowerShell без косой черты) → `HKLM:\SOFTWARE`.
    if let Some(colon) = s.find(':') {
        if !s[..colon].contains('\\') && is_hive_name(&lower(&s[..colon])) {
            owned = format!("{}\\{}", &s[..colon], &s[colon + 1..]);
            s = &owned;
        }
    }
    let raw: Vec<String> = s
        .split('\\')
        .map(|c| lower(c.trim()))
        .filter(|c| !c.is_empty() && c != ".")
        .collect();
    // `...`, `?`, `??` и `::` посреди пути — не обычные имена разделов, а попытка обойти разбор.
    if raw.iter().any(|c| {
        (c.len() > 2 && c.chars().all(|ch| ch == '.')) || c == "?" || c == "??" || c.contains("::")
    }) {
        return None;
    }
    let mut forms = Vec::new();
    if raw.iter().any(|c| c == "..") {
        let mut resolved: Vec<String> = Vec::new();
        for c in &raw {
            if c == ".." {
                resolved.pop()?;
            } else {
                resolved.push(c.clone());
            }
        }
        forms.push(resolved);
        forms.push(raw.into_iter().filter(|c| c != "..").collect());
    } else {
        forms.push(raw);
    }
    let mut out = Vec::new();
    for f in forms {
        out.extend(map_hive(&f)?);
    }
    Some(out)
}

/// Имя службы для сравнения: нижний регистр, `ё` = `е`, только буквы и цифры. `None` — такого имени у службы быть
/// не может (косая черта, управляющие символы, «двойники» ASCII, пусто).
fn service_norm(name: &str) -> Option<String> {
    if name.contains(['\\', '/']) || suspicious_name(name) {
        return None;
    }
    let n: String = lower(name)
        .chars()
        .map(|c| if c == 'ё' { 'е' } else { c })
        .filter(|c| c.is_alphanumeric())
        .collect();
    (!n.is_empty()).then_some(n)
}

/// Имя значения для сравнения. `None` — подозрительное (управляющие символы, «двойники» ASCII).
fn value_norm(name: &str) -> Option<String> {
    (!suspicious_name(name)).then(|| lower(name.trim()))
}

struct ProtectedIndex {
    keys: Vec<Vec<String>>,
    key_exceptions: Vec<Vec<String>>,
    values: Vec<(Vec<String>, String)>,
    value_exceptions: Vec<(Vec<String>, String)>,
    data_exceptions: Vec<(Vec<String>, String, RegValue)>,
    no_new_values: Vec<Vec<String>>,
    services: std::collections::HashSet<String>,
}

fn protected_index() -> &'static ProtectedIndex {
    static INDEX: OnceLock<ProtectedIndex> = OnceLock::new();
    INDEX.get_or_init(|| {
        let canon =
            |p: &str| -> Vec<Vec<String>> { reg_candidates("", p).expect("protected path parses") };
        let pairs = |list: &[(&str, &str)]| -> Vec<(Vec<String>, String)> {
            list.iter()
                .flat_map(|(p, v)| canon(p).into_iter().map(move |c| (c, lower(v))))
                .collect()
        };
        ProtectedIndex {
            keys: PROTECTED_REG_PATHS.iter().flat_map(|p| canon(p)).collect(),
            key_exceptions: PROTECTED_REG_EXCEPTIONS
                .iter()
                .flat_map(|p| canon(p))
                .collect(),
            values: pairs(PROTECTED_REG_VALUES),
            value_exceptions: pairs(PROTECTED_REG_VALUE_EXCEPTIONS),
            data_exceptions: PROTECTED_REG_DATA_EXCEPTIONS
                .iter()
                .flat_map(|(p, v, d)| {
                    canon(p)
                        .into_iter()
                        .map(move |c| (c, lower(v), RegValue::dword(*d)))
                })
                .collect(),
            no_new_values: NO_NEW_VALUE_KEYS.iter().flat_map(|p| canon(p)).collect(),
            services: PROTECTED_SERVICES
                .iter()
                .flat_map(|(name, display)| std::iter::once(*name).chain(display.iter().copied()))
                .map(|n| service_norm(n).expect("protected service name"))
                .collect(),
        }
    })
}

/// Совпадение частей пути для защиты: `*` с любой стороны — любой раздел (литерал `*` во входном пути тоже, в
/// сторону отказа).
fn comp_match(a: &str, b: &str) -> bool {
    a == b || a == "*" || b == "*"
}

/// `a` — начало `b` (или весь `b`).
fn has_prefix(a: &[String], b: &[String]) -> bool {
    a.len() <= b.len() && a.iter().zip(b).all(|(x, y)| comp_match(x, y))
}

fn same_path(a: &[String], b: &[String]) -> bool {
    a.len() == b.len() && has_prefix(a, b)
}

/// Для исключений: `*` — только в образце, литерал `*` во входном пути исключением не открывается.
fn has_prefix_strict(pattern: &[String], cand: &[String]) -> bool {
    pattern.len() <= cand.len()
        && pattern
            .iter()
            .zip(cand)
            .all(|(p, c)| c != "*" && (p == "*" || p == c))
}

fn same_path_strict(pattern: &[String], cand: &[String]) -> bool {
    pattern.len() == cand.len() && has_prefix_strict(pattern, cand)
}

const SERVICES_KEY: [&str; 4] = ["hklm", "system", "currentcontrolset", "services"];

fn services_key() -> Vec<String> {
    SERVICES_KEY.map(String::from).to_vec()
}

/// Раздел самой службы: `HKLM\SYSTEM\CurrentControlSet\Services\<имя>`.
fn is_service_root(c: &[String]) -> bool {
    c.len() == 5 && has_prefix(&services_key(), c)
}

fn key_protected(cand: &[String]) -> bool {
    let idx = protected_index();
    // Самое длинное совпадение решает: исключение внутри закрытого раздела открывает его, закрытый раздел внутри
    // исключения снова закрывает.
    if let Some(len) = idx
        .keys
        .iter()
        .filter(|e| has_prefix(e, cand))
        .map(Vec::len)
        .max()
    {
        if !idx
            .key_exceptions
            .iter()
            .any(|x| x.len() > len && has_prefix_strict(x, cand))
        {
            return true;
        }
    }
    // Любое хранилище BCD, подключённое как HKLM\BCD<цифры>.
    if cand.len() >= 2 && cand[0] == "hklm" {
        if let Some(d) = cand[1].strip_prefix("bcd") {
            if !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()) {
                return true;
            }
        }
    }
    cand.len() >= 5
        && has_prefix(&services_key(), cand)
        && service_norm(&cand[4]).is_none_or(|n| idx.services.contains(&n))
}

/// Закрыто ли значение `name` (уже нормализованное, `None` — любое) в разделе `c` независимо от данных.
fn location_protected(c: &[String], name: Option<&str>) -> bool {
    let idx = protected_index();
    let excepted = name.is_some_and(|n| {
        idx.value_exceptions
            .iter()
            .any(|(p, v)| v == n && same_path_strict(p, c))
    });
    (!excepted && key_protected(c))
        || name.is_some_and(|n| idx.values.iter().any(|(p, v)| v == n && same_path(p, c)))
}

/// Тип запуска в реестре (`Start`), который можно ставить и поверх которого можно писать: то же правило, что у
/// твиков служб ([`ServiceStart::restorable`]) — не boot (0) и не system (1).
fn start_value_changeable(v: &RegValue) -> bool {
    v.kind == RegKind::Dword
        && v.data
            .trim()
            .parse::<u32>()
            .ok()
            .and_then(ServiceStart::from_code)
            .is_some_and(ServiceStart::restorable)
}

/// Значение `Start` раздела службы (для непонятного пути — тоже «да», запись туда и так закрыта).
fn is_service_start_target(hive: &str, path: &str, name: &str) -> bool {
    value_norm(name).is_some_and(|n| n == "start")
        && reg_candidates(hive, path).is_none_or(|cands| cands.iter().any(|c| is_service_root(c)))
}

/// Защищено ли значение `value` (или раздел целиком, если `None`) в разделе `hive\path` — без учёта данных: значения,
/// открытые только для отдельных данных ([`PROTECTED_REG_DATA_EXCEPTIONS`]), здесь закрыты. Для записи —
/// [`registry_write_protected`].
pub fn registry_target_protected(hive: &str, path: &str, value: Option<&str>) -> bool {
    let Some(cands) = reg_candidates(hive, path) else {
        return true;
    };
    let name = match value {
        Some(v) => match value_norm(v) {
            Some(n) => Some(n),
            None => return true,
        },
        None => None,
    };
    cands.iter().any(|c| location_protected(c, name.as_deref()))
}

/// Можно ли записать (`Some`) или удалить (`None`) значение `name` в разделе `hive\path`. Кроме закрытых разделов и
/// значений: данные-исключения (только усиление защиты), автозапуск (значения не создаются и не меняются), тип запуска
/// службы (только 2–4, удалять нельзя; текущее значение проверяют `capture_before` и `WindowsOps::write_registry`).
pub fn registry_write_protected(
    hive: &str,
    path: &str,
    name: &str,
    value: Option<&RegValue>,
) -> bool {
    let Some(cands) = reg_candidates(hive, path) else {
        return true;
    };
    let Some(n) = value_norm(name) else {
        return true;
    };
    let idx = protected_index();
    cands.iter().any(|c| {
        if value.is_some_and(|v| {
            idx.data_exceptions
                .iter()
                .any(|(p, dn, dv)| *dn == n && same_path_strict(p, c) && dv == v)
        }) {
            return false;
        }
        if location_protected(c, Some(&n)) {
            return true;
        }
        if value.is_some() && idx.no_new_values.iter().any(|k| has_prefix(k, c)) {
            return true;
        }
        is_service_root(c) && n == "start" && !value.is_some_and(start_value_changeable)
    })
}

/// Удаление всех значений раздела (`reg delete … /va`): закрыто, если закрыт раздел или в нём есть защищённое значение
/// (SmartScreen, программа службы, переменные среды и т. п.).
pub fn registry_values_protected(hive: &str, path: &str) -> bool {
    let Some(cands) = reg_candidates(hive, path) else {
        return true;
    };
    let idx = protected_index();
    cands.iter().any(|c| {
        key_protected(c) || is_service_root(c) || idx.values.iter().any(|(p, _)| same_path(p, c))
    })
}

/// Защищено ли что-то внутри раздела целиком (удаление раздела): раздел защищён сам, лежит внутри защищённого или
/// содержит защищённый раздел или значение.
pub fn registry_subtree_protected(hive: &str, path: &str) -> bool {
    let Some(cands) = reg_candidates(hive, path) else {
        return true;
    };
    let idx = protected_index();
    cands.iter().any(|c| {
        key_protected(c)
            || idx.keys.iter().any(|e| has_prefix(c, e))
            || idx.values.iter().any(|(p, _)| has_prefix(c, p))
            || has_prefix(c, &services_key())
    })
}

/// Выгрузка раздела в файл (`reg export`): закрыта для защищённых разделов и разделов, которые их содержат.
fn registry_export_protected(hive: &str, path: &str) -> bool {
    let Some(cands) = reg_candidates(hive, path) else {
        return true;
    };
    let idx = protected_index();
    cands
        .iter()
        .any(|c| key_protected(c) || c.len() < 2 || idx.keys.iter().any(|e| has_prefix(c, e)))
}

/// Защищена ли служба: по имени службы или отображаемому имени, без учёта регистра и пробелов.
pub fn service_protected(name: &str) -> bool {
    match service_norm(name) {
        Some(n) => protected_index().services.contains(&n),
        None => true,
    }
}

/// Попадает ли цель твика в deny-list (для реестра — с целевыми данными).
pub fn tweak_protected(tweak: &Tweak) -> bool {
    match &tweak.kind {
        TweakKind::Registry {
            hive,
            path,
            name,
            kind,
            on,
        } => registry_write_protected(hive, path, name, Some(&RegValue::new(*kind, *on))),
        TweakKind::Service { name } => {
            service_protected(name)
                || registry_target_protected(
                    "HKLM",
                    &format!(r"SYSTEM\CurrentControlSet\Services\{name}"),
                    None,
                )
        }
        TweakKind::Hibernation => false,
    }
}

/// Скрипты PowerShell, которые запускает модуль: только чтение (батарея, устройства с ошибками, здоровье,
/// автозагрузка, паспорт компьютера). Других нет:
/// `command_protected` пропускает PowerShell только с одним из них, слово в слово.
const BATTERY_PS: &str = r#"$b = Get-CimInstance Win32_Battery -ErrorAction SilentlyContinue | Select-Object -First 1;
$sd = Get-CimInstance -Namespace root\wmi -ClassName BatteryStaticData -ErrorAction SilentlyContinue | Select-Object -First 1;
$fc = Get-CimInstance -Namespace root\wmi -ClassName BatteryFullChargedCapacity -ErrorAction SilentlyContinue | Select-Object -First 1;
[pscustomobject]@{ pct = $b.EstimatedChargeRemaining; status = $b.BatteryStatus; design = $sd.DesignedCapacity; full = $fc.FullChargedCapacity } | ConvertTo-Json -Compress"#;
const PROBLEM_DEVICES_PS: &str =
    "Get-PnpDevice -Status Error,Unknown -ErrorAction SilentlyContinue | Select-Object FriendlyName,InstanceId,Status | ConvertTo-Json -Compress";
const POWERSHELL_ARGS: [&str; 3] = ["-NoProfile", "-NonInteractive", "-Command"];

fn powershell_argv(script: &'static str) -> [&'static str; 5] {
    [
        "powershell.exe",
        POWERSHELL_ARGS[0],
        POWERSHELL_ARGS[1],
        POWERSHELL_ARGS[2],
        script,
    ]
}

/// Права процесса: метка целостности токена.
const WHOAMI_ARGV: [&str; 5] = ["whoami.exe", "/groups", "/fo", "csv", "/nh"];

/// Имя программы для сравнения: последняя часть пути без концевых точек и пробелов (Win32 их отбрасывает: `sc.`,
/// `sc.exe.` и `sc.exe ` — это `sc.exe`), нижний регистр, без `.exe`. Не-ASCII и управляющие символы — `None`
/// (не распознаётся, значит запрещено).
fn program_name(program: &str) -> Option<String> {
    let base = program.rsplit(['\\', '/']).next().unwrap_or(program);
    let base = base.trim_end_matches(['.', ' ']);
    if base.is_empty() || !base.chars().all(|c| c.is_ascii_graphic() || c == ' ') {
        return None;
    }
    let base = base.to_ascii_lowercase();
    Some(base.strip_suffix(".exe").unwrap_or(&base).to_string())
}

/// Ключ командной строки: `/x` или `-x`.
fn is_switch(a: &str) -> bool {
    a.len() > 1 && (a.starts_with('/') || a.starts_with('-'))
}

fn switch_is(a: &str, name: &str) -> bool {
    is_switch(a) && a[1..].eq_ignore_ascii_case(name)
}

#[derive(Default)]
struct RegSwitches<'a> {
    v: Option<&'a str>,
    ve: bool,
    va: bool,
    t: Option<&'a str>,
    d: Option<&'a str>,
}

/// Ключи `reg add`/`delete`/`export` по порядку, как их читает reg.exe: после `/v`, `/t`, `/s`, `/d` следующий
/// аргумент — значение ключа, а не ключ (данные после `/d` — данные, даже если начинаются с `/`). Неизвестный или
/// повторённый ключ, лишний аргумент, имя значения или тип, похожий на ключ, — `None` (команда отвергается).
fn parse_reg_switches<'a>(args: &[&'a str], allowed: &[&str]) -> Option<RegSwitches<'a>> {
    let mut sw = RegSwitches::default();
    let mut seen: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = args[i];
        if !is_switch(a) {
            return None;
        }
        let mut name = a[1..].to_ascii_lowercase();
        if name == "reg:32" || name == "reg:64" {
            name = "reg".to_string();
        }
        if !allowed.contains(&name.as_str()) || seen.contains(&name) {
            return None;
        }
        let value = if matches!(name.as_str(), "v" | "t" | "s" | "d") {
            i += 1;
            let v = *args.get(i)?;
            if name != "d" && is_switch(v) {
                return None;
            }
            Some(v)
        } else {
            None
        };
        match name.as_str() {
            "v" => sw.v = value,
            "t" => sw.t = value,
            "d" => sw.d = value,
            "ve" => sw.ve = true,
            "va" => sw.va = true,
            _ => {}
        }
        seen.push(name);
        i += 1;
    }
    Some(sw)
}

/// Значение из `reg add /t … /d …` (по умолчанию REG_SZ, пустые данные). Числа — десятичные или `0x…`, приводятся к
/// десятичному виду, как в [`RegValue`]. Неизвестный тип или неразборчивое число — `None`.
fn cli_reg_value(t: Option<&str>, d: Option<&str>) -> Option<RegValue> {
    let kind = match t.map(|t| t.to_ascii_uppercase()).as_deref() {
        None | Some("REG_SZ") => RegKind::Sz,
        Some("REG_EXPAND_SZ") => RegKind::ExpandSz,
        Some("REG_MULTI_SZ") => RegKind::MultiSz,
        Some("REG_DWORD") => RegKind::Dword,
        Some("REG_QWORD") => RegKind::Qword,
        Some("REG_BINARY") => RegKind::Binary,
        Some(_) => return None,
    };
    let number = |d: &str| -> Option<u64> {
        let d = d.trim();
        match d.strip_prefix("0x").or_else(|| d.strip_prefix("0X")) {
            Some(hex) => u64::from_str_radix(hex, 16).ok(),
            None => d.parse().ok(),
        }
    };
    Some(match kind {
        RegKind::Dword => RegValue::new(kind, u32::try_from(number(d?)?).ok()?.to_string()),
        RegKind::Qword => RegValue::new(kind, number(d?)?.to_string()),
        _ => RegValue::new(kind, d.unwrap_or("")),
    })
}

/// Файл для `reg export`: только `export.reg` в своей папке `dpp-regexport-…` прямо во временном каталоге
/// ([`private_temp_dir`]).
fn export_file_ok(file: &str) -> bool {
    let p = Path::new(file);
    let (Some(dir), Some(name)) = (p.parent(), p.file_name()) else {
        return false;
    };
    name == "export.reg"
        && dir.parent() == Some(std::env::temp_dir().as_path())
        && dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("dpp-regexport-"))
}

fn reg_command_protected(args: &[&str]) -> bool {
    let (Some(sub), Some(key)) = (args.first(), args.get(1).copied()) else {
        return true;
    };
    if key.is_empty() || is_switch(key) {
        return true;
    }
    let rest = &args[2..];
    match sub.to_ascii_lowercase().as_str() {
        // Чтение: ничего не меняет.
        "query" => false,
        "add" => {
            let Some(sw) = parse_reg_switches(rest, &["v", "ve", "t", "s", "d", "f", "reg"]) else {
                return true;
            };
            if sw.v.is_some() && sw.ve {
                return true;
            }
            match cli_reg_value(sw.t, sw.d) {
                Some(value) => registry_write_protected("", key, sw.v.unwrap_or(""), Some(&value)),
                None => true,
            }
        }
        "delete" => {
            let Some(sw) = parse_reg_switches(rest, &["v", "ve", "va", "f", "reg"]) else {
                return true;
            };
            match (sw.v, sw.ve, sw.va) {
                (Some(name), false, false) => registry_write_protected("", key, name, None),
                (None, true, false) => registry_write_protected("", key, "", None),
                (None, false, true) => registry_values_protected("", key),
                (None, false, false) => registry_subtree_protected("", key),
                _ => true,
            }
        }
        // Модуль читает текстовые значения через экспорт: только в свою временную папку и не из закрытых разделов.
        "export" => match rest.split_first() {
            Some((file, flags)) => {
                parse_reg_switches(flags, &["y", "reg"]).is_none()
                    || !export_file_ok(file)
                    || registry_export_protected("", key)
            }
            None => true,
        },
        // save, restore, load, unload, import, copy, compare, flags и прочее модулю не нужны.
        _ => true,
    }
}

fn sc_command_protected(args: &[&str]) -> bool {
    let Some(sub) = args.first() else { return true };
    // Другой компьютер (`sc \\ПК …`) модулю не нужен.
    if sub.starts_with("\\\\") || sub.starts_with("//") {
        return true;
    }
    let sub = sub.to_ascii_lowercase();
    // Чтение и запуск — для любой службы, в том числе защищённой.
    const READ: &[&str] = &[
        "query",
        "queryex",
        "qc",
        "qdescription",
        "qfailure",
        "sdshow",
        "getdisplayname",
        "getkeyname",
    ];
    if READ.contains(&sub.as_str()) || sub == "start" {
        return false;
    }
    let Some(svc) = args.get(1) else { return true };
    if service_protected(svc) {
        return true;
    }
    match sub.as_str() {
        "stop" | "interrogate" | "continue" | "showsid" => args.len() != 2,
        "enumdepend" => args.len() > 3,
        // Только тип запуска (как у твиков служб): не boot/system; путь программы, учётная запись и прочее — нет.
        "config" => {
            !(args.len() == 4
                && args[2].eq_ignore_ascii_case("start=")
                && ServiceStart::from_tag(&args[3].to_ascii_lowercase())
                    .is_some_and(ServiceStart::restorable))
        }
        // Остальные запросы (`qsidtype`, `qprivs`, `qtriggerinfo`…) — чтение.
        s => !s.starts_with('q'),
    }
}

fn net_command_protected(args: &[&str]) -> bool {
    let Some(sub) = args.first() else { return true };
    // `/y` (`/yes`) только подтверждает остановку зависимых служб: имя службы — остальные аргументы.
    let names: Vec<&str> = args[1..]
        .iter()
        .copied()
        .filter(|a| !(switch_is(a, "y") || switch_is(a, "yes")))
        .collect();
    if names.is_empty() || names.iter().any(|a| is_switch(a)) {
        return true;
    }
    match sub.to_ascii_lowercase().as_str() {
        "start" => false,
        "stop" => names.iter().any(|n| service_protected(n)) || service_protected(&names.join(" ")),
        _ => true,
    }
}

fn powercfg_allowed(args: &[&str]) -> bool {
    let sw = |a: &str, names: &[&str]| {
        is_switch(a) && names.iter().any(|n| a[1..].eq_ignore_ascii_case(n))
    };
    match args {
        [h, state] => {
            sw(h, &["h", "hibernate"])
                && (state.eq_ignore_ascii_case("on") || state.eq_ignore_ascii_case("off"))
        }
        [one] => sw(
            one,
            &[
                "a",
                "availablesleepstates",
                "l",
                "list",
                "getactivescheme",
                "q",
                "query",
            ],
        ),
        _ => false,
    }
}

/// Последняя линия обороны для настоящих вызовов программ: `true` — команду запускать нельзя. Это allow-list:
/// пропускаются только `reg` (`query`; `add`/`delete` не в защищённые цели; `export` только в свою временную папку),
/// `sc` (чтение и запуск любой службы; `stop`, `config … start=` (не boot/system) и запросы — не для защищённых),
/// `net start`/`net stop` (не защищённых; `/y` допускается), `powercfg` (`/h on|off` и чтение), `whoami`,
/// `fsutil dirty query` и PowerShell только с зашитыми скриптами чтения. Всё остальное (`cmd /c`, другие скрипты
/// PowerShell, `wmic`, `schtasks`, `netsh`, `bcdedit`, `vssadmin`, `wevtutil`, `net user`, `reg import/save/restore/load`,
/// `regedit`…) запрещено.
pub fn command_protected(argv: &[&str]) -> bool {
    let Some((program, raw_args)) = argv.split_first() else {
        return true;
    };
    let args: Vec<&str> = raw_args.iter().map(|a| a.trim()).collect();
    match program_name(program).as_deref() {
        Some("reg") => reg_command_protected(&args),
        Some("sc") => sc_command_protected(&args),
        Some("net" | "net1") => net_command_protected(&args),
        Some("powercfg") => !powercfg_allowed(&args),
        Some("whoami") => false,
        Some("fsutil") => {
            !(args.len() == 3
                && args[0].eq_ignore_ascii_case("dirty")
                && args[1].eq_ignore_ascii_case("query"))
        }
        Some("powershell") => ![
            BATTERY_PS,
            PROBLEM_DEVICES_PS,
            health::HEALTH_PS,
            startup::STARTUP_PS,
            passport::PASSPORT_PS,
        ]
        .iter()
        .any(|s| {
            raw_args
                == [
                    POWERSHELL_ARGS[0],
                    POWERSHELL_ARGS[1],
                    POWERSHELL_ARGS[2],
                    *s,
                ]
        }),
        _ => true,
    }
}

fn protected_error() -> AppError {
    AppError::new(
        axum::http::StatusCode::UNPROCESSABLE_ENTITY,
        PROTECTED_TARGET_RU,
    )
    .with_code(PROTECTED_TARGET_CODE)
}

/// Отказ до любых действий, если твик с таким id есть и его цель защищена (неизвестный id решает вызывающий).
fn refuse_protected_id(id: &str) -> AppResult<()> {
    match find_tweak(id) {
        Some(t) if tweak_protected(t) => Err(protected_error()),
        _ => Ok(()),
    }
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
        self.health_percent
            .map(|h| h < WORN_HEALTHY_BELOW_PERCENT)
            .unwrap_or(false)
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
pub fn check_power(
    risk: Risk,
    duration_secs: u32,
    reading: &PowerReading,
    confirmed: bool,
) -> PowerDecision {
    if risk == Risk::Low {
        return PowerDecision::Allow;
    }
    let duration_min = duration_secs as f64 / 60.0;
    let remaining = reading.own_remaining_min();
    let too_short = remaining
        .map(|r| r < duration_min * 2.0 + 1.0)
        .unwrap_or(false);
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
    fn read_registry(&self, hive: &str, path: &str, name: &str)
        -> Result<Option<RegValue>, String>;
    /// `None` — удалить значение (если его уже нет, это не ошибка).
    fn write_registry(
        &self,
        hive: &str,
        path: &str,
        name: &str,
        value: Option<&RegValue>,
    ) -> Result<(), String>;
    /// Команда твика (`sc config/stop/start`, `powercfg /h`). Метод открыт как шов для подмены в тестах (в том числе
    /// интеграционных), поэтому приватным быть не может; настоящий [`WindowsOps`] запускает только то, что пропускает
    /// allow-list [`command_protected`].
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
    /// Что это за компьютер. По умолчанию «ничего не известно»: такой паспорт ничего не запрещает.
    fn passport(&self) -> passport::Passport {
        passport::Passport::default()
    }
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

/// Зависшая системная программа не должна навсегда занять поток узла и замок твиков.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(120);

/// `Command::output` со сроком: по его истечении программа останавливается.
fn output_within(
    mut cmd: std::process::Command,
    limit: Duration,
) -> Result<std::process::Output, String> {
    use std::process::Stdio;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    // Вывод читается отдельными потоками: полная труба остановила бы саму программу.
    fn drain(
        pipe: Option<impl std::io::Read + Send + 'static>,
    ) -> std::sync::mpsc::Receiver<Vec<u8>> {
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            let _ = send.send(bytes);
        });
        receive
    }
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let started = std::time::Instant::now();
    let mut pause = Duration::from_millis(1);
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if started.elapsed() >= limit {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("не завершилась за {} с", limit.as_secs()));
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(50));
    };
    // Трубу может держать запущенный программой процесс: ждём не бесконечно.
    let rest = |r: std::sync::mpsc::Receiver<Vec<u8>>| {
        let left = limit.saturating_sub(started.elapsed());
        r.recv_timeout(left.max(Duration::from_secs(1)))
            .map_err(|_| "вывод программы не дочитан".to_string())
    };
    Ok(std::process::Output {
        status,
        stdout: rest(stdout)?,
        stderr: rest(stderr)?,
    })
}

/// Вывод консольной программы для сообщений: UTF-8 как есть, иначе только
/// ASCII (кодовая страница OEM зависит от системы, угадывать её не будем).
fn console_text(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.trim().to_string(),
        Err(_) => bytes
            .iter()
            .map(|b| {
                if b.is_ascii_graphic() || *b == b' ' || *b == b'\n' {
                    *b as char
                } else {
                    '?'
                }
            })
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
    let hex = text
        .trim()
        .trim_start_matches("0x")
        .trim_start_matches("0X");
    u64::from_str_radix(hex, 16).map_err(|_| format!("не удалось разобрать число «{text}»"))
}

/// Разбирает значение из вывода `reg query /v` для типов без текста.
/// `Ok(None)` — тип текстовый (SZ/EXPAND/MULTI): его надо читать через экспорт.
fn parse_numeric_query_value(kind: &str, data: &str) -> Result<Option<RegValue>, String> {
    match kind.to_ascii_uppercase().as_str() {
        "REG_DWORD" => Ok(Some(RegValue::new(
            RegKind::Dword,
            parse_hex_number(data)?.to_string(),
        ))),
        "REG_QWORD" => Ok(Some(RegValue::new(
            RegKind::Qword,
            parse_hex_number(data)?.to_string(),
        ))),
        "REG_BINARY" => {
            let hex = data.trim().to_ascii_uppercase();
            if !hex.len().is_multiple_of(2) || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err("не удалось разобрать двоичное значение".to_string());
            }
            Ok(Some(RegValue::new(RegKind::Binary, hex)))
        }
        "REG_SZ" | "REG_EXPAND_SZ" | "REG_MULTI_SZ" => Ok(None),
        other => Err(format!(
            "тип значения {other} не поддерживается, твик не применяется"
        )),
    }
}

fn decode_reg_file(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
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
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect()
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
        let n = u32::from_str_radix(hex.trim(), 16)
            .map_err(|_| "не удалось разобрать DWORD".to_string())?;
        return Ok(Some(RegValue::dword(n)));
    }
    let (kind_code, data) = if let Some(data) = rest.strip_prefix("hex:") {
        ("0".to_string(), data)
    } else if let Some(after) = rest.strip_prefix("hex(") {
        let (code, data) = after
            .split_once("):")
            .ok_or("не удалось разобрать тип значения")?;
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
            Ok(Some(RegValue::new(
                RegKind::ExpandSz,
                String::from_utf16_lossy(&units),
            )))
        }
        "7" => {
            let mut units = utf16_units(&bytes);
            while units.last() == Some(&0) {
                units.pop();
            }
            let parts: Vec<String> = units
                .split(|u| *u == 0)
                .map(String::from_utf16_lossy)
                .collect();
            Ok(Some(RegValue::new(RegKind::MultiSz, parts.join("\\0"))))
        }
        "b" => {
            if bytes.is_empty() || bytes.len() > 8 {
                return Err("не удалось разобрать QWORD".to_string());
            }
            let mut buf = [0u8; 8];
            buf[..bytes.len()].copy_from_slice(&bytes);
            Ok(Some(RegValue::new(
                RegKind::Qword,
                u64::from_le_bytes(buf).to_string(),
            )))
        }
        other => Err(format!(
            "тип значения hex({other}) не поддерживается, твик не применяется"
        )),
    }
}

/// Находит значение `name` в разделе `key_long` текста `reg export`.
pub fn parse_reg_export(
    text: &str,
    key_long: &str,
    name: &str,
) -> Result<Option<RegValue>, String> {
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
        let Some((n, end)) = parse_quoted(line) else {
            continue;
        };
        let rest = line[end..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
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
    match ServiceStart::from_code(code) {
        Some(ServiceStart::Auto) if delayed => Ok(ServiceStart::AutoDelayed),
        Some(start) => Ok(start),
        None => Err(format!("неизвестный тип запуска службы: {code}")),
    }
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
        // Последняя линия обороны: все внешние программы модуля (reg, sc, powercfg, whoami, fsutil и PowerShell для
        // батареи и устройств) запускаются только отсюда и только из allow-list `command_protected`.
        if command_protected(argv) {
            return Err(PROTECTED_TARGET_RU.to_string());
        }
        let mut cmd = command(argv[0]);
        cmd.args(&argv[1..]);
        output_within(cmd, COMMAND_TIMEOUT).map_err(|e| format!("{}: {e}", argv[0]))
    }

    fn run(argv: &[&str]) -> Result<String, String> {
        let out = Self::output(argv)?;
        if !out.status.success() {
            let mut text = console_text(&out.stderr);
            if text.is_empty() {
                text = console_text(&out.stdout);
            }
            return Err(format!(
                "{} exited {:?}: {}",
                argv[0],
                out.status.code(),
                text
            ));
        }
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    }

    fn query_ok(key: &str) -> bool {
        Self::output(&["reg.exe", "query", key])
            .map(|o| o.status.success())
            .unwrap_or(false)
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
                Some(names) if names.iter().any(|n| n.eq_ignore_ascii_case(child)) => {
                    KeyState::Unreadable
                }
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
        let dir =
            private_temp_dir("dpp-regexport").map_err(|e| Self::unreadable(&key, name, &e))?;
        let file = dir.join("export.reg");
        let file_str = file.to_string_lossy().to_string();
        let out = Self::output(&["reg.exe", "export", &key, &file_str, "/y"]);
        let result = match out {
            Ok(o) if o.status.success() => match std::fs::read(&file) {
                Ok(bytes) => parse_reg_export(
                    &decode_reg_file(&bytes),
                    &format!("{}\\{path}", hive_long(hive)?),
                    name,
                )
                .and_then(|v| {
                    v.ok_or_else(|| {
                        Self::unreadable(&key, name, "значение исчезло во время чтения")
                    })
                    .map(Some)
                }),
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
        if let Ok(out) = Self::output(&WHOAMI_ARGV) {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout).to_string();
                return text.contains("S-1-16-12288") || text.contains("S-1-16-16384");
            }
        }
        // Запасной способ: fsutil без прав отвечает «Доступ запрещён».
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
        Self::output(&["fsutil.exe", "dirty", "query", &drive])
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
}

impl SystemOps for WindowsOps {
    fn is_elevated(&self) -> bool {
        // Права процесса за время работы не меняются.
        static ELEVATED: OnceLock<bool> = OnceLock::new();
        *ELEVATED.get_or_init(Self::detect_elevated)
    }

    fn read_registry(
        &self,
        hive: &str,
        path: &str,
        name: &str,
    ) -> Result<Option<RegValue>, String> {
        if !cfg!(windows) {
            return Err("registry is available only on Windows".to_string());
        }
        hive_long(hive)?;
        let key = Self::reg_key(hive, path);
        let out = Self::output(&["reg.exe", "query", &key, "/v", name])?;
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout).to_string();
            for line in text.lines() {
                let Some((n, kind, data)) = parse_reg_query_line(line) else {
                    continue;
                };
                if !n.eq_ignore_ascii_case(name) {
                    continue;
                }
                return match parse_numeric_query_value(&kind, &data)? {
                    Some(v) => Ok(Some(v)),
                    None => Self::read_text_value(hive, path, name),
                };
            }
            // Имя не из ASCII (ярлык в автозагрузке «Яндекс.lnk») reg.exe печатает в кодировке OEM и по выводу
            // не узнаётся: значение есть, читаем его из выгрузки в UTF-16.
            if !name.is_ascii() {
                return Self::read_text_value(hive, path, name);
            }
            return Err(Self::unreadable(
                &key,
                name,
                "в ответе reg.exe нет значения",
            ));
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

    fn write_registry(
        &self,
        hive: &str,
        path: &str,
        name: &str,
        value: Option<&RegValue>,
    ) -> Result<(), String> {
        if registry_write_protected(hive, path, name, value) {
            return Err(PROTECTED_TARGET_RU.to_string());
        }
        if !cfg!(windows) {
            return Err("registry is available only on Windows".to_string());
        }
        hive_long(hive)?;
        // Тип запуска службы меняется только поверх 2–4 (как у твиков служб): boot/system и отсутствие — отказ.
        if is_service_start_target(hive, path, name) {
            match self.read_registry(hive, path, name) {
                Ok(Some(current)) if start_value_changeable(&current) => {}
                _ => return Err(PROTECTED_TARGET_RU.to_string()),
            }
        }
        let key = Self::reg_key(hive, path);
        match value {
            Some(v) => {
                v.restorable()?;
                Self::run(&[
                    "reg.exe",
                    "add",
                    &key,
                    "/v",
                    name,
                    "/t",
                    v.kind.reg_type(),
                    "/d",
                    &v.data,
                    "/f",
                ])
                .map(|_| ())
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
                format!(
                    "sc qc {name}: код {:?}, {}",
                    qc.status.code(),
                    console_text(&qc.stdout)
                )
            });
        }
        let mut start = parse_sc_qc(&String::from_utf8_lossy(&qc.stdout))?;
        if start == ServiceStart::Auto {
            // Запасной признак «отложенного запуска» на случай, если sc его не показал.
            let delayed = self
                .read_registry(
                    "HKLM",
                    &format!(r"SYSTEM\CurrentControlSet\Services\{name}"),
                    "DelayedAutostart",
                )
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
            return PowerReading {
                source: "unknown".to_string(),
                ..Default::default()
            };
        }
        // powershell поднимается долго (сотни мс): несколько секунд отвечаем последним замером.
        static CACHE: Mutex<Option<(std::time::Instant, PowerReading)>> = Mutex::new(None);
        if let Some((at, reading)) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            if at.elapsed() < POWER_CACHE_TTL {
                return reading.clone();
            }
        }
        let reading = Self::battery_uncached();
        *CACHE.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((std::time::Instant::now(), reading.clone()));
        reading
    }

    fn problem_devices(&self) -> Result<Vec<(String, String, String)>, String> {
        Self::problem_devices_impl()
    }

    fn passport(&self) -> passport::Passport {
        if !cfg!(windows) {
            return passport::Passport::default();
        }
        // Замок держится на время чтения: скрипт идёт несколько секунд, и второй запрос ждёт его, а не запускает свой.
        let mut cache = passport_cache().lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, ttl, p)) = cache.as_ref() {
            if at.elapsed() < *ttl {
                return p.clone();
            }
        }
        let (p, ttl) = Self::passport_uncached();
        *cache = Some((std::time::Instant::now(), ttl, p.clone()));
        p
    }
}

type PassportCache = Mutex<Option<(std::time::Instant, Duration, passport::Passport)>>;

fn passport_cache() -> &'static PassportCache {
    static CACHE: PassportCache = Mutex::new(None);
    &CACHE
}

/// Забыть паспорт: следующий запрос прочитает компьютер заново.
pub fn forget_passport() {
    *passport_cache().lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Сколько живёт кэш замера батареи ([`WindowsOps`]).
pub const POWER_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(5);

impl WindowsOps {
    /// Паспорт и срок, на который ему можно верить: неудачное чтение повторяется скоро.
    fn passport_uncached() -> (passport::Passport, Duration) {
        let read = Self::output(&powershell_argv(passport::PASSPORT_PS))
            .ok()
            .and_then(|out| serde_json::from_slice::<Value>(&out.stdout).ok());
        let ttl = Duration::from_secs(if read.is_some() { 600 } else { 30 });
        let mut p = read.map(|v| passport::parse(&v)).unwrap_or_default();
        // Запасной признак домена, когда скрипт не ответил (например, PowerShell ограничен правилами организации).
        if p.domain.is_none() && std::env::var_os("USERDNSDOMAIN").is_some_and(|d| !d.is_empty()) {
            p.domain = Some(true);
        }
        #[cfg(windows)]
        if let Some((now, max)) = passport::refresh_rates() {
            p.refresh_hz = Some(now);
            p.refresh_max_hz = Some(max);
        }
        (p, ttl)
    }

    fn battery_uncached() -> PowerReading {
        let Ok(out) = Self::output(&powershell_argv(BATTERY_PS)) else {
            return PowerReading {
                source: "unknown".to_string(),
                ..Default::default()
            };
        };
        let Ok(v) = serde_json::from_slice::<Value>(&out.stdout) else {
            return PowerReading {
                source: "unknown".to_string(),
                ..Default::default()
            };
        };
        let pct = v.get("pct").and_then(|x| x.as_f64());
        let status = v.get("status").and_then(|x| x.as_i64()).unwrap_or(0);
        if pct.is_none() {
            // Нет батареи — настольный ПК от сети.
            return PowerReading {
                source: "unknown".to_string(),
                ..Default::default()
            };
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
        let out = Self::output(&powershell_argv(PROBLEM_DEVICES_PS))?;
        // Get-PnpDevice с -ErrorAction SilentlyContinue завершается кодом 1, когда устройств одного из
        // состояний нет: список при этом верный. Отказ — только если PowerShell сам сообщил об ошибке.
        if !out.status.success() && !out.stderr.is_empty() {
            return Err("powershell failed".to_string());
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let v: Value =
            serde_json::from_str(trimmed).map_err(|e| format!("powershell json: {e}"))?;
        let list = if v.is_array() {
            v.as_array().cloned().unwrap_or_default()
        } else {
            vec![v]
        };
        Ok(list
            .into_iter()
            .map(|item| {
                (
                    item.get("FriendlyName")
                        .and_then(|x| x.as_str())
                        .unwrap_or("Устройство")
                        .to_string(),
                    item.get("InstanceId")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    item.get("Status")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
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
        return Err(AppError::forbidden(
            "section is closed in the child profile",
        ));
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
    /// Цель твика в deny-list: ничего не читается и не меняется.
    Protected,
    /// Помощник администратора отказал по своему allow-list (цель или данные не из его списка); текст — его, по-русски.
    NotAllowed(String),
    /// Компьютер организации или Windows для организаций: только показ.
    ViewOnly(passport::Reason),
    /// Пункт не для этого компьютера.
    NotSuitable(passport::Reason),
    /// Откат отказан: прежнее состояние неизвестно.
    Refused(String, String),
    Error(String),
}

impl StepFail {
    fn reason(&self) -> &'static str {
        match self {
            StepFail::NeedsAdmin => "needs_admin",
            StepFail::Protected => PROTECTED_TARGET_CODE,
            StepFail::NotAllowed(_) => helper::CODE_NOT_ALLOWED,
            StepFail::ViewOnly(_) => VIEW_ONLY_CODE,
            StepFail::NotSuitable(_) => NOT_SUITABLE_CODE,
            StepFail::Refused(..) => "refused",
            StepFail::Error(_) => "error",
        }
    }

    fn messages(&self, action: &str) -> (String, String) {
        match self {
            StepFail::NeedsAdmin => (NEEDS_ADMIN_RU.to_string(), NEEDS_ADMIN_EN.to_string()),
            StepFail::Protected => (
                PROTECTED_TARGET_RU.to_string(),
                PROTECTED_TARGET_EN.to_string(),
            ),
            StepFail::NotAllowed(ru) => (ru.clone(), helper::NOT_ALLOWED_EN.to_string()),
            StepFail::ViewOnly((ru, en)) | StepFail::NotSuitable((ru, en)) => {
                (ru.to_string(), en.to_string())
            }
            StepFail::Refused(ru, en) => (ru.clone(), en.clone()),
            StepFail::Error(e) => (
                format!(
                    "Не удалось {}: {e}",
                    if action == "apply" {
                        "применить"
                    } else {
                        "откатить"
                    }
                ),
                format!(
                    "Could not {}: {e}",
                    if action == "apply" {
                        "apply"
                    } else {
                        "roll back"
                    }
                ),
            ),
        }
    }

    fn into_app_error(self, action: &str) -> AppError {
        match self {
            StepFail::NeedsAdmin => AppError::forbidden(NEEDS_ADMIN_RU),
            StepFail::Protected => protected_error(),
            StepFail::NotAllowed(ru) => {
                AppError::new(axum::http::StatusCode::UNPROCESSABLE_ENTITY, ru)
                    .with_code(helper::CODE_NOT_ALLOWED)
            }
            StepFail::Refused(ru, _) => AppError::conflict(ru),
            StepFail::ViewOnly((ru, _)) => AppError::forbidden(ru).with_code(VIEW_ONLY_CODE),
            StepFail::NotSuitable((ru, _)) => {
                AppError::new(axum::http::StatusCode::UNPROCESSABLE_ENTITY, ru)
                    .with_code(NOT_SUITABLE_CODE)
            }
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
    conn.query_row(
        "SELECT enabled FROM syshelp_tweaks_state WHERE tweak_id = ?1",
        rusqlite::params![id],
        |r| r.get::<_, i64>(0),
    )
    .map(|v| v == 1)
    .unwrap_or(false)
}

/// Настоящее текущее состояние перед изменением в виде записи журнала.
/// `Ok(None)` — только для значения реестра, которого нет. Ошибка чтения
/// означает «не менять».
fn capture_before(ops: &dyn SystemOps, tweak: &Tweak) -> Result<Option<String>, String> {
    match &tweak.kind {
        TweakKind::Registry {
            hive, path, name, ..
        } => {
            let current = ops.read_registry(hive, path, name)?;
            // Тип запуска службы в реестре — то же правило, что у твиков служб: только поверх 2–4.
            if is_service_start_target(hive, path, name)
                && !current.as_ref().is_some_and(start_value_changeable)
            {
                return Err(format!(
                    "тип запуска службы ({}) менять нельзя",
                    current
                        .map(|v| v.display())
                        .unwrap_or_else(|| "нет".to_string())
                ));
            }
            match current {
                None => Ok(None),
                Some(v) => {
                    v.restorable()?;
                    Ok(Some(v.encode()))
                }
            }
        }
        TweakKind::Service { name } => {
            let info = ops.service_info(name)?;
            if !info.start.restorable() {
                return Err(format!(
                    "тип запуска службы {name} ({}) менять нельзя",
                    info.start.tag()
                ));
            }
            Ok(Some(info.encode()))
        }
        TweakKind::Hibernation => Ok(Some(
            if ops.hibernate_enabled()? {
                "hibernate:on"
            } else {
                "hibernate:off"
            }
            .to_string(),
        )),
    }
}

fn after_encoded(tweak: &Tweak) -> String {
    match &tweak.kind {
        TweakKind::Registry { .. } => tweak.target_value().map(|v| v.encode()).unwrap_or_default(),
        TweakKind::Service { .. } => ServiceInfo {
            start: ServiceStart::Disabled,
            running: false,
        }
        .encode(),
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

fn execute_apply(
    ops: &dyn SystemOps,
    tweak: &Tweak,
    before: &Option<String>,
) -> Result<(), String> {
    match &tweak.kind {
        TweakKind::Registry {
            hive, path, name, ..
        } => {
            let target = tweak.target_value().ok_or("нет целевого значения")?;
            ops.write_registry(hive, path, name, Some(&target))?;
            match ops.read_registry(hive, path, name)? {
                Some(v) if v == target => Ok(()),
                Some(v) => Err(format!(
                    "после записи значение {name} равно {}, а не {}",
                    v.display(),
                    target.display()
                )),
                None => Err(format!("после записи значение {name} не найдено")),
            }
        }
        TweakKind::Service { name } => {
            let info = before
                .as_deref()
                .and_then(ServiceInfo::decode)
                .ok_or("не записано состояние службы")?;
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
fn execute_restore(
    ops: &dyn SystemOps,
    tweak: &Tweak,
    before: &Option<String>,
) -> Result<Vec<String>, StepFail> {
    let mut warnings = Vec::new();
    match &tweak.kind {
        TweakKind::Registry {
            hive, path, name, ..
        } => {
            let value = match before {
                None => None,
                Some(enc) => Some(registry_before(tweak, enc).ok_or_else(|| {
                    StepFail::Refused(REFUSE_RU.to_string(), REFUSE_EN.to_string())
                })?),
            };
            // «До» из журнала проверяется так же, как цель: откат не ослабляет защиту (fDenyTSConnections=0), не
            // создаёт автозапуск и не ставит службе boot/system.
            if registry_write_protected(hive, path, name, value.as_ref()) {
                return Err(StepFail::Protected);
            }
            ops.write_registry(hive, path, name, value.as_ref())
                .map_err(StepFail::Error)?;
        }
        TweakKind::Service { name } => {
            let info = before
                .as_deref()
                .and_then(ServiceInfo::decode)
                .filter(|i| i.start.restorable())
                .ok_or_else(|| StepFail::Refused(REFUSE_RU.to_string(), REFUSE_EN.to_string()))?;
            ops.run_command(&["sc.exe", "config", name, "start=", info.start.tag()])
                .map_err(StepFail::Error)?;
            if info.running {
                if let Err(e) = ops.run_command(&["sc.exe", "start", name]) {
                    warnings.push(format!("служба {name} не запустилась, запустите её вручную или перезагрузите ПК: {e}"));
                }
            }
        }
        TweakKind::Hibernation => match before.as_deref() {
            Some("hibernate:on") => ops
                .run_command(&["powercfg.exe", "/h", "on"])
                .map_err(StepFail::Error)?,
            Some("hibernate:off") => {}
            _ => {
                return Err(StepFail::Refused(
                    REFUSE_RU.to_string(),
                    REFUSE_EN.to_string(),
                ))
            }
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
    // Прежняя запись «применено», если она осталась (пункт включали обратно вне программы), больше не действует.
    conn.execute(
        "UPDATE syshelp_journal SET rolled_back = 1 WHERE tweak_id = ?1 AND action = 'apply' AND rolled_back = 0",
        rusqlite::params![tweak.id],
    )
    .map_err(|e| e.to_string())?;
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
    let _ = conn.execute(
        "DELETE FROM syshelp_journal WHERE id = ?1",
        rusqlite::params![journal_id],
    );
    let _ = conn.execute(
        "UPDATE syshelp_tweaks_state SET enabled = 0, journal_id = NULL, updated_at = ?1 WHERE tweak_id = ?2",
        rusqlite::params![now_secs(), tweak.id],
    );
}

/// Применение не удалось и вернуть прежнее состояние тоже не удалось: система, возможно, изменена. Запись
/// журнала с «до» остаётся (статус `failed_restore`), твик считается применённым, откат доступен.
fn db_mark_failed_restore(node: &Arc<Node>, journal_id: i64) {
    let conn = node.db.lock().expect("db lock");
    let _ = conn.execute(
        "UPDATE syshelp_journal SET status = 'failed_restore' WHERE id = ?1",
        rusqlite::params![journal_id],
    );
}

fn applied_json(
    tweak: &Tweak,
    session: &str,
    journal_id: i64,
    status: &str,
    before: &Option<String>,
    after: &str,
) -> Value {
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

/// Кто выполнит шаг, которому нужны права: `Ok(None)` — сам узел (права не нужны, например HKCU, или узел и так с
/// правами), `Ok(Some(помощник))` — запущенный и отвечающий помощник, если твик из его allow-list (помощник
/// проверит это и сам), `Err(NeedsAdmin)` — некому.
fn admin_route(
    node: &Arc<Node>,
    tweak: &Tweak,
    elevated: bool,
) -> Result<Option<Arc<helper::HelperClient>>, StepFail> {
    if !tweak.needs_admin() || elevated {
        return Ok(None);
    }
    if !helper::helper_allows(tweak) {
        return Err(StepFail::NeedsAdmin);
    }
    node.syshelp_helper
        .ready()
        .map(Some)
        .ok_or(StepFail::NeedsAdmin)
}

/// Помощник запущен (без обращения к нему): для предпросмотра и оценки длительности пакета.
fn helper_running(node: &Arc<Node>) -> bool {
    node.syshelp_helper.current().is_some()
}

/// Может ли твик, которому нужны права, выполнить запущенный помощник (запущен и твик из его allow-list).
fn helper_can(tweak: &Tweak, helper_up: bool) -> bool {
    helper_up && helper::helper_allows(tweak)
}

/// Что записано в журнале как «стало» у применённого пункта.
fn recorded_after(node: &Arc<Node>, id: &str) -> Option<String> {
    let conn = node.db.lock().expect("db lock");
    conn.query_row(
        "SELECT j.after_value FROM syshelp_tweaks_state s JOIN syshelp_journal j ON j.id = s.journal_id
         WHERE s.tweak_id = ?1 AND s.enabled = 1",
        rusqlite::params![id],
        |r| r.get::<_, Option<String>>(0),
    )
    .ok()
    .flatten()
}

/// Применённое вернули обратно вне программы (Windows после обновления или человек): запись «применено» устарела,
/// применять нужно снова. Не прочиталось — считаем, что всё как было.
fn turned_back_on(node: &Arc<Node>, ops: &dyn SystemOps, tweak: &Tweak) -> bool {
    if startup::is_dynamic(tweak.id) {
        return match &tweak.kind {
            TweakKind::Registry {
                hive, path, name, ..
            } => ops
                .read_registry(hive, path, name)
                .is_ok_and(|v| !v.is_some_and(|v| startup::marked_disabled(&v.data))),
            TweakKind::Service { name } => ops
                .service_info(name)
                .is_ok_and(|info| info.start != ServiceStart::Disabled),
            TweakKind::Hibernation => false,
        };
    }
    // Сравнивается с тем, что записала программа тогда, а не с нынешним каталогом: значение пункта могло смениться.
    let Some(after) = recorded_after(node, tweak.id) else {
        return false;
    };
    match &tweak.kind {
        TweakKind::Registry { .. } => capture_before(ops, tweak).is_ok_and(|now| {
            now.as_deref().and_then(|v| registry_before(tweak, v)) != registry_before(tweak, &after)
        }),
        // Только тип запуска: остановленную службу Windows могла снова запустить по требованию.
        TweakKind::Service { name } => ops
            .service_info(name)
            .is_ok_and(|info| info.start != ServiceStart::Disabled),
        TweakKind::Hibernation => ops.hibernate_enabled().is_ok_and(|on| on),
    }
}

/// Почему этот пункт на этом компьютере применять нельзя. Уже применённый (и не возвращённый обратно) не проверяется:
/// повторное применение ничего не меняет. Откат не запрещается никогда.
fn blocked(node: &Arc<Node>, ops: &dyn SystemOps, tweak: &Tweak) -> Option<StepFail> {
    if tweak_enabled(node, tweak.id) && !turned_back_on(node, ops, tweak) {
        return None;
    }
    let passport = ops.passport();
    if let Some(reason) = passport.view_only() {
        return Some(StepFail::ViewOnly(reason));
    }
    passport.unsuitable(tweak.id).map(StepFail::NotSuitable)
}

/// Отказ «только показ» для действий вне каталога (очистка).
pub fn refuse_view_only(ops: &dyn SystemOps) -> AppResult<()> {
    match ops.passport().view_only() {
        Some(reason) => Err(StepFail::ViewOnly(reason).into_app_error("apply")),
        None => Ok(()),
    }
}

/// Применённые пункты каталога, которые Windows или человек вернули обратно. Только чтение; ничего не применяет.
pub fn recheck(node: &Arc<Node>, ops: &dyn SystemOps) -> AppResult<Value> {
    require_adult(node)?;
    if !ops.is_windows() {
        return Ok(json!({ "reverted": [] }));
    }
    let _serial = tweak_lock();
    let reverted: Vec<Value> = catalog()
        .iter()
        .filter(|t| tweak_enabled(node, t.id) && turned_back_on(node, ops, t))
        .map(|t| json!({ "tweak_id": t.id, "title": t.title, "title_en": t.title_en }))
        .collect();
    Ok(json!({ "reverted": reverted }))
}

/// Один шаг применения: права, чтение «до», запись «до» в журнал, изменение,
/// проверка. При сбое всё, что успело измениться, возвращается назад.
fn apply_step(
    node: &Arc<Node>,
    ops: &dyn SystemOps,
    tweak: &Tweak,
    session: &str,
    elevated: bool,
) -> Result<Value, StepFail> {
    // Первым делом, до прав и чтения «до»: защищённая цель не трогается ни в каком виде.
    if tweak_protected(tweak) {
        return Err(StepFail::Protected);
    }
    if tweak_enabled(node, tweak.id) && !turned_back_on(node, ops, tweak) {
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
            return Ok(applied_json(
                tweak,
                &old_session,
                jid,
                "already_applied",
                &before,
                &after,
            ));
        }
    }
    if let Some(fail) = blocked(node, ops, tweak) {
        return Err(fail);
    }
    // Без прав — через помощника, если он запущен: те же шаги, но запись идёт его операциями (со снимком).
    let hops =
        admin_route(node, tweak, elevated)?.map(|client| helper::HelperOps::new(ops, client));
    let ops: &dyn SystemOps = match &hops {
        Some(h) => h,
        None => ops,
    };
    let before = capture_before(ops, tweak).map_err(|e| {
        StepFail::Error(format!(
            "не удалось прочитать текущее состояние, ничего не изменено: {e}"
        ))
    })?;
    let after = after_encoded(tweak);
    let journal_id = db_record_apply(node, tweak, session, &before, &after, now_secs())
        .map_err(StepFail::Error)?;
    if let Err(e) = execute_apply(ops, tweak, &before) {
        // Помощник (или проверка узла перед ним) отказал по правилам до первого изменения: ничего не изменено,
        // возвращать нечего; ответ — 422 (`protected_target` или `not_allowed`), а не сбой.
        if let Some(fail) = hops
            .as_ref()
            .filter(|h| h.changes() == 0)
            .and_then(|h| h.refusal_fail())
        {
            db_discard_apply(node, tweak, journal_id);
            return Err(fail);
        }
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
                    StepFail::Refused(ru, _) | StepFail::NotAllowed(ru) => ru,
                    StepFail::NeedsAdmin => NEEDS_ADMIN_RU.to_string(),
                    StepFail::Protected => PROTECTED_TARGET_RU.to_string(),
                    StepFail::ViewOnly((ru, _)) | StepFail::NotSuitable((ru, _)) => ru.to_string(),
                };
                Err(StepFail::Error(format!(
                    "{e}; вернуть прежнее состояние сразу не удалось ({detail}). Запись с прежним состоянием сохранена в журнале, откат можно повторить"
                )))
            }
        };
    }
    match &hops {
        None => Ok(applied_json(
            tweak, session, journal_id, "applied", &before, &after,
        )),
        Some(h) => {
            // «До» — то, что помощник прочитал прямо перед изменением; запись журнала подписана ключом узла.
            let before = helper::attach_to_journal(node, h, journal_id, tweak, session, &before).map_err(|e| {
                StepFail::Error(format!(
                    "изменение применено помощником, но запись журнала не дополнена его данными ({e}); откат пойдёт по записи узла"
                ))
            })?;
            let mut v = applied_json(tweak, session, journal_id, "applied", &before, &after);
            v["via_helper"] = json!(true);
            v["snapshot"] = json!(h.first_snapshot().map(|s| s.file));
            v["export"] = json!(h.first_export());
            Ok(v)
        }
    }
}

/// Один шаг отката: права, возврат записанного «до», пометка в журнале.
fn rollback_step(
    node: &Arc<Node>,
    ops: &dyn SystemOps,
    tweak: &Tweak,
    before: &Option<String>,
    elevated: bool,
) -> Result<Value, StepFail> {
    // «До» из журнала мог записать кто угодно: откат в защищённую цель тоже не пишет.
    if tweak_protected(tweak) {
        return Err(StepFail::Protected);
    }
    let warnings = match admin_route(node, tweak, elevated)? {
        // Через помощника: значение реестра — по снимку страховки (с проверкой подписи журнала), остальное — его
        // операциями по журналу.
        Some(client) => helper::rollback_via_helper(node, ops, client, tweak, before)?,
        None => execute_restore(ops, tweak, before)?,
    };
    let now = now_secs();
    let conn = node.db.lock().expect("db lock");
    let session: String = conn
        .query_row(
            "SELECT session_id FROM syshelp_tweaks_state s JOIN syshelp_journal j ON j.id = s.journal_id WHERE s.tweak_id = ?1",
            rusqlite::params![tweak.id],
            |r| r.get(0),
        )
        .unwrap_or_default();
    let session = if session.is_empty() {
        new_session_id(now)
    } else {
        session
    };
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
    db.map_err(|e| {
        StepFail::Error(format!(
            "состояние восстановлено, но запись в журнал не удалась: {e}"
        ))
    })?;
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
        return Err(AppError::bad_request(
            "system changes are available only on Windows",
        ));
    }
    Ok(())
}

/// Применяет твик из каталога с проверкой питания и прав. Произвольных команд нет.
/// Без прав администратора для твика, которому они нужны, возвращается
/// `{"status":"needs_admin","applied":false,...}` без изменений в системе.
pub fn apply_tweak(
    node: &Arc<Node>,
    ops: &dyn SystemOps,
    id: &str,
    confirm_battery: bool,
    session: Option<&str>,
) -> AppResult<Value> {
    require_adult(node)?;
    refuse_protected_id(id)?;
    // Неизвестный id — «не найдено» на любой платформе, до проверки Windows.
    let tweak = find_tweak(id).ok_or_else(|| AppError::not_found("unknown tweak id"))?;
    startup::refuse_unlisted(id)?;
    require_windows_ops(ops)?;
    let _serial = tweak_lock();
    // До вопроса про батарею: незачем подтверждать то, что всё равно не будет сделано.
    if let Some(fail) = blocked(node, ops, tweak) {
        return Err(fail.into_app_error("apply"));
    }
    let reading = current_power(ops);
    let warn = match check_power(tweak.risk, tweak.duration_secs, &reading, confirm_battery) {
        PowerDecision::Allow => None,
        PowerDecision::Warn(msg) => Some(msg),
        PowerDecision::Block(msg) => return Err(AppError::conflict(msg)),
    };
    let session = session
        .map(str::to_string)
        .unwrap_or_else(|| new_session_id(now_secs()));
    match apply_step(node, ops, tweak, &session, ops.is_elevated()) {
        Ok(mut v) => {
            v["warning"] = json!(warn);
            v["power"] = reading.to_json();
            Ok(v)
        }
        Err(StepFail::NeedsAdmin) => Ok(fail_json(
            tweak,
            &StepFail::NeedsAdmin,
            "apply",
            Some(&session),
        )),
        Err(other) => Err(other.into_app_error("apply")),
    }
}

pub fn rollback_tweak(
    node: &Arc<Node>,
    ops: &dyn SystemOps,
    id: &str,
    confirm_battery: bool,
) -> AppResult<Value> {
    require_adult(node)?;
    refuse_protected_id(id)?;
    // Неизвестный id — «не найдено» на любой платформе, до проверки Windows.
    let tweak = find_tweak(id).ok_or_else(|| AppError::not_found("unknown tweak id"))?;
    require_windows_ops(ops)?;
    let _serial = tweak_lock();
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
            Some((1, jid)) => conn.query_row(
                "SELECT before_value FROM syshelp_journal WHERE id = ?1",
                rusqlite::params![jid],
                |r| r.get::<_, Option<String>>(0),
            )?,
            _ => return Err(AppError::bad_request("tweak is not applied")),
        }
    };
    let elevated = ops.is_elevated();
    if tweak.needs_admin() && !elevated && !helper_can(tweak, helper_running(node)) {
        return Ok(fail_json(tweak, &StepFail::NeedsAdmin, "rollback", None));
    }
    let reading = current_power(ops);
    match check_power(tweak.risk, tweak.duration_secs, &reading, confirm_battery) {
        PowerDecision::Allow | PowerDecision::Warn(_) => {}
        PowerDecision::Block(msg) => return Err(AppError::conflict(msg)),
    }
    match rollback_step(node, ops, tweak, &before, elevated) {
        Ok(v) => Ok(v),
        // Помощник завершился между проверкой и шагом: ответ тот же, что без помощника.
        Err(StepFail::NeedsAdmin) => Ok(fail_json(tweak, &StepFail::NeedsAdmin, "rollback", None)),
        Err(e) => Err(e.into_app_error("rollback")),
    }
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

/// Пакет «Меньше рекламы и сбора данных»: применяет набор твиков одной сессией. Первыми идут
/// твики текущего пользователя. Сбой или нехватка прав на одном шаге не
/// останавливают остальные; в ответе есть `session_id`, `applied` и `failed`,
/// поэтому применённое всегда можно откатить.
pub fn apply_package(
    node: &Arc<Node>,
    ops: &dyn SystemOps,
    confirm_battery: bool,
) -> AppResult<Value> {
    apply_package_ids(node, ops, privacy_package(), confirm_battery)
}

/// Только отмеченные пользователем пункты пакета. Чужие идентификаторы и пустой выбор отвергаются целиком.
pub fn apply_package_selected(
    node: &Arc<Node>,
    ops: &dyn SystemOps,
    wanted: &[String],
    confirm_battery: bool,
) -> AppResult<Value> {
    require_adult(node)?;
    apply_subset(node, ops, privacy_package(), wanted, confirm_battery)
}

/// Отмеченные пункты набора под этот компьютер ([`sets`]); список набора считает сервер, а не запрос.
pub fn apply_set_selected(
    node: &Arc<Node>,
    ops: &dyn SystemOps,
    wanted: &[String],
    confirm_battery: bool,
) -> AppResult<Value> {
    require_adult(node)?;
    refuse_view_only(ops)?;
    let ids = sets::tweak_ids(node, ops);
    apply_subset(node, ops, &ids, wanted, confirm_battery)
}

fn apply_subset(
    node: &Arc<Node>,
    ops: &dyn SystemOps,
    package: &[&str],
    wanted: &[String],
    confirm_battery: bool,
) -> AppResult<Value> {
    if wanted.is_empty() || wanted.iter().any(|w| !package.contains(&w.as_str())) {
        return Err(AppError::bad_request(
            "ids must be a non-empty subset of the package",
        ));
    }
    let ids: Vec<&str> = package
        .iter()
        .copied()
        .filter(|id| wanted.iter().any(|w| w == id))
        .collect();
    apply_package_ids(node, ops, &ids, confirm_battery)
}

/// Пакет с защищённой целью отвергается целиком, до питания, прав и первого шага.
fn refuse_protected_package(ids: &[&str]) -> AppResult<()> {
    ids.iter().try_for_each(|id| refuse_protected_id(id))
}

fn apply_package_ids(
    node: &Arc<Node>,
    ops: &dyn SystemOps,
    ids: &[&str],
    confirm_battery: bool,
) -> AppResult<Value> {
    require_adult(node)?;
    refuse_protected_package(ids)?;
    require_windows_ops(ops)?;
    refuse_view_only(ops)?;
    let _serial = tweak_lock();
    // Пункты не для этого компьютера пропускаются и называются отдельно: это не сбой пакета.
    let mut skipped = Vec::new();
    let ids: Vec<&str> = ids
        .iter()
        .copied()
        .filter(|id| {
            let Some(tweak) = find_tweak(id) else {
                return true;
            };
            match blocked(node, ops, tweak) {
                Some(fail) => {
                    skipped.push(fail_json(tweak, &fail, "apply", None));
                    false
                }
                None => true,
            }
        })
        .collect();
    let reading = current_power(ops);
    let elevated = ops.is_elevated();
    let helper_up = !elevated && helper_running(node);
    let total_duration: u32 = ids
        .iter()
        .filter_map(|id| find_tweak(id))
        .filter(|t| elevated || helper_can(t, helper_up) || !t.needs_admin())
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
    for id in &ids {
        let Some(tweak) = find_tweak(id) else {
            continue;
        };
        match apply_step(node, ops, tweak, &session, elevated) {
            Ok(v) => applied.push(v),
            Err(fail) => failed.push(fail_json(tweak, &fail, "apply", Some(&session))),
        }
    }
    let status = package_summary(&applied, &failed);
    let needs_admin = failed.iter().any(|f| f["reason"] == "needs_admin");
    Ok(json!({
        "session_id": session,
        "status": status,
        "applied": applied,
        "failed": failed,
        "skipped": skipped,
        "needs_admin": needs_admin,
        "elevated": elevated,
        "helper_running": helper_up,
        "can_rollback": !applied.is_empty(),
        "warning": warn,
        "power": reading.to_json(),
    }))
}

/// Предпросмотр одного твика: ничего не пишет и не запускает, только читает. `helper` — запущен помощник с правами
/// администратора (тогда твик с правами из его allow-list тоже можно применить).
fn preview_item(
    node: &Arc<Node>,
    ops: &dyn SystemOps,
    tweak: &Tweak,
    elevated: bool,
    helper: bool,
) -> Value {
    let reverted = tweak_enabled(node, tweak.id) && turned_back_on(node, ops, tweak);
    let already = tweak_enabled(node, tweak.id) && !reverted;
    let after = after_encoded(tweak);
    let needs_admin = tweak.needs_admin();
    let via_helper = needs_admin && !elevated && helper_can(tweak, helper);
    let admin = elevated || via_helper;
    let (before, before_missing, read_error) = match capture_before(ops, tweak) {
        Ok(enc) => (display_state(tweak, enc.as_deref()), enc.is_none(), None),
        Err(e) => (None, false, Some(e)),
    };
    let after_text = display_state(tweak, Some(&after));
    let would_change = read_error.is_none() && !already && (before_missing || before != after_text);
    let block = blocked(node, ops, tweak).map(|fail| (fail.reason(), fail.messages("apply")));
    let can_apply = read_error.is_none() && block.is_none() && (!needs_admin || admin);
    let status = if already {
        "already_applied"
    } else if let Some((reason, _)) = &block {
        reason
    } else if needs_admin && !admin {
        "needs_admin"
    } else if read_error.is_some() {
        "unreadable"
    } else {
        "preview"
    };
    let (message, message_en) = match block {
        Some((_, (ru, en))) => (json!(ru), json!(en)),
        None if needs_admin && !admin => (json!(NEEDS_ADMIN_RU), json!(NEEDS_ADMIN_EN)),
        None => (Value::Null, Value::Null),
    };
    json!({
        "tweak_id": tweak.id,
        "title": tweak.title,
        "title_en": tweak.title_en,
        "dry_run": true,
        "status": status,
        "reverted": reverted,
        "needs_admin": needs_admin,
        "elevated": elevated,
        "helper_running": helper,
        "via_helper": via_helper,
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
        "message": message,
        "message_en": message_en,
    })
}

/// `dry_run` для одного твика: «было → станет», нужны ли права, риск.
pub fn preview_tweak(node: &Arc<Node>, ops: &dyn SystemOps, id: &str) -> AppResult<Value> {
    require_adult(node)?;
    refuse_protected_id(id)?;
    require_windows_ops(ops)?;
    let tweak = find_tweak(id).ok_or_else(|| AppError::not_found("unknown tweak id"))?;
    startup::refuse_unlisted(id)?;
    let elevated = ops.is_elevated();
    Ok(preview_item(
        node,
        ops,
        tweak,
        elevated,
        !elevated && helper_running(node),
    ))
}

/// `dry_run` для пакета «Меньше рекламы и сбора данных».
pub fn preview_package(node: &Arc<Node>, ops: &dyn SystemOps) -> AppResult<Value> {
    preview_package_ids(node, ops, privacy_package())
}

/// `dry_run` для набора под этот компьютер.
pub fn preview_set(node: &Arc<Node>, ops: &dyn SystemOps) -> AppResult<Value> {
    require_adult(node)?;
    let ids = sets::tweak_ids(node, ops);
    preview_package_ids(node, ops, &ids)
}

fn preview_package_ids(node: &Arc<Node>, ops: &dyn SystemOps, ids: &[&str]) -> AppResult<Value> {
    require_adult(node)?;
    refuse_protected_package(ids)?;
    require_windows_ops(ops)?;
    let elevated = ops.is_elevated();
    let helper = !elevated && helper_running(node);
    let items: Vec<Value> = ids
        .iter()
        .filter_map(|id| find_tweak(id))
        .map(|t| preview_item(node, ops, t, elevated, helper))
        .collect();
    let blocked = items
        .iter()
        .filter(|i| i["needs_admin"] == true && !elevated && i["via_helper"] != true)
        .filter(|i| i["status"] != VIEW_ONLY_CODE && i["status"] != NOT_SUITABLE_CODE)
        .count();
    Ok(json!({
        "dry_run": true,
        "session_id": Value::Null,
        "elevated": elevated,
        "helper_running": helper,
        "needs_admin": blocked > 0,
        "needs_admin_count": blocked,
        "items": items,
    }))
}

/// Откат всех твиков одной сессии (в обратном порядке применения). Шаг, на
/// котором не хватило прав или случился сбой, остаётся применённым и попадает
/// в `failed`; остальные откатываются.
pub fn rollback_session(
    node: &Arc<Node>,
    ops: &dyn SystemOps,
    session: &str,
    confirm_battery: bool,
) -> AppResult<Value> {
    require_adult(node)?;
    // Порядок как у остальных функций: роль, затем защита и только потом ОС. Какие твики в сессии, видно только из
    // журнала, поэтому он читается раньше (это чтение своей базы, система не трогается).
    let _serial = tweak_lock();
    let entries: Vec<(String, Option<String>, String)> = {
        let conn = node.db.lock().expect("db lock");
        let mut stmt = conn.prepare(
            "SELECT j.tweak_id, j.before_value, j.risk FROM syshelp_journal j
             JOIN syshelp_tweaks_state s ON s.tweak_id = j.tweak_id AND s.journal_id = j.id
             WHERE j.session_id = ?1 AND j.action = 'apply' AND j.rolled_back = 0 AND s.enabled = 1
             ORDER BY j.id DESC",
        )?;
        let rows = stmt.query_map(rusqlite::params![session], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    // Сессия с защищённой целью не откатывается и частично: сначала проверка всех шагов.
    if entries
        .iter()
        .any(|(id, _, _)| find_tweak(id).is_some_and(tweak_protected))
    {
        return Err(protected_error());
    }
    require_windows_ops(ops)?;
    if entries.is_empty() {
        return Err(AppError::not_found("no applied tweaks in this session"));
    }
    let max_risk = if entries.len() > 1 || entries.iter().any(|(_, _, r)| r == "high") {
        Risk::High
    } else {
        Risk::Medium
    };
    let reading = current_power(ops);
    match check_power(
        max_risk,
        10 * entries.len() as u32,
        &reading,
        confirm_battery,
    ) {
        PowerDecision::Allow | PowerDecision::Warn(_) => {}
        PowerDecision::Block(msg) => return Err(AppError::conflict(msg)),
    }
    let elevated = ops.is_elevated();
    let mut rolled_back = Vec::new();
    let mut failed = Vec::new();
    for (tweak_id, before, _) in entries {
        let Some(tweak) = find_tweak(&tweak_id) else {
            continue;
        };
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
            "SELECT id, tweak_id, session_id, action, risk, before_value, after_value, applied_at, rolled_back, status,
                    via, snapshot_file, snapshot_sha256, export_file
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
                // Изменение через помощника администратора: `via = "helper"`, снимок страховки (путь `<сеанс>/<файл>`
                // внутри папки помощника `%ProgramData%\MultiStation\syshelp\<SID>`, SHA-256) и выгрузка ветки `.reg`.
                "via": r.get::<_, Option<String>>(10)?,
                "snapshot_file": r.get::<_, Option<String>>(11)?,
                "snapshot_sha256": r.get::<_, Option<String>>(12)?,
                "export_file": r.get::<_, Option<String>>(13)?,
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
            out.push(DiskEntry {
                path: path.to_string_lossy().to_string(),
                size: meta.len(),
                mtime,
            });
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
    sorted.sort_by_key(|e| std::cmp::Reverse(e.size));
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
                by_hash
                    .entry(crate::crypto::sha256_hex(&bytes))
                    .or_default()
                    .push(f);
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
    sorted.sort_by_key(|e| std::cmp::Reverse(e.size));
    sorted
        .into_iter()
        .take(limit)
        .map(|e| {
            let action = if dup_paths.contains(&e.path) {
                "deduplicate"
            } else {
                "move_or_delete"
            };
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
    let root_str = root
        .canonicalize()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| root.to_string_lossy().to_string());
    let conn = node.db.lock().expect("db lock");
    conn.execute(
        "INSERT INTO syshelp_snapshots(root, created_at) VALUES(?1, ?2)",
        rusqlite::params![root_str, now],
    )?;
    let snapshot_id = conn.last_insert_rowid();
    {
        let mut stmt = conn.prepare(
            "INSERT OR REPLACE INTO syshelp_snapshot_items(snapshot_id, path, size, mtime) VALUES(?1, ?2, ?3, ?4)",
        )?;
        for e in &entries {
            stmt.execute(rusqlite::params![
                snapshot_id,
                e.path,
                e.size as i64,
                e.mtime
            ])?;
        }
    }
    drop(conn);
    Ok(
        json!({ "snapshot_id": snapshot_id, "root": root_str, "created_at": now, "files": entries.len() }),
    )
}

pub fn snapshot_with_battery_check(
    node: &Arc<Node>,
    ops: &dyn SystemOps,
    root: &Path,
    force: bool,
) -> AppResult<Value> {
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
    let root_str = root
        .canonicalize()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| root.to_string_lossy().to_string());
    let conn = node.db.lock().expect("db lock");
    conn.execute(
        "INSERT INTO syshelp_snapshots(root, created_at) VALUES(?1, ?2)",
        rusqlite::params![root_str, created_at],
    )?;
    let snapshot_id = conn.last_insert_rowid();
    {
        let mut stmt = conn.prepare(
            "INSERT OR REPLACE INTO syshelp_snapshot_items(snapshot_id, path, size, mtime) VALUES(?1, ?2, ?3, ?4)",
        )?;
        for e in &entries {
            stmt.execute(rusqlite::params![
                snapshot_id,
                e.path,
                e.size as i64,
                e.mtime
            ])?;
        }
    }
    Ok(snapshot_id)
}

fn snapshot_items(
    conn: &rusqlite::Connection,
    snapshot_id: i64,
) -> AppResult<HashMap<String, i64>> {
    let mut stmt =
        conn.prepare("SELECT path, size FROM syshelp_snapshot_items WHERE snapshot_id = ?1")?;
    let rows = stmt.query_map(rusqlite::params![snapshot_id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
    })?;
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
        return Err(AppError::bad_request(
            "not enough snapshots for this period",
        ));
    };
    if old_id == new_id {
        return Err(AppError::bad_request(
            "not enough snapshots for this period",
        ));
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
            Ok(
                json!({ "items": items, "note": "только рекомендации: установка драйверов не выполняется" }),
            )
        }
        Err(err) => {
            Ok(json!({ "items": [], "note": format!("список устройств недоступен: {err}") }))
        }
    }
}

pub fn computer_status(node: &Arc<Node>, ops: &dyn SystemOps) -> AppResult<Value> {
    require_adult(node)?;
    let reading = current_power(ops);
    let now = now_secs();
    let (applied, journal_count, last_snapshot, snapshot_count) = {
        let conn = node.db.lock().expect("db lock");
        let applied: i64 = conn.query_row(
            "SELECT COUNT(*) FROM syshelp_tweaks_state WHERE enabled = 1",
            [],
            |r| r.get(0),
        )?;
        let journal_count: i64 =
            conn.query_row("SELECT COUNT(*) FROM syshelp_journal", [], |r| r.get(0))?;
        let last_snapshot: Option<i64> = conn
            .query_row("SELECT MAX(created_at) FROM syshelp_snapshots", [], |r| {
                r.get(0)
            })
            .ok()
            .flatten();
        let snapshot_count: i64 =
            conn.query_row("SELECT COUNT(*) FROM syshelp_snapshots", [], |r| r.get(0))?;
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
        "helper": helper::status_value(node, ops),
        // Покажет ли нажатие «Разрешить изменения» окно Windows или сразу откажет. Само окна не показывает.
        "helper_can_start": windows && helper::can_be_started(),
    }))
}

/// Открыть на этом компьютере нужное окно Windows или папку. Что именно запускать, решает только этот список;
/// путь берётся из белого списка очистки или из последнего списка автозагрузки, из запроса — только идентификатор.
fn open_target(target: &str, id: Option<&str>) -> AppResult<(&'static str, String)> {
    let fixed = |program: &'static str, arg: &str| Ok((program, arg.to_string()));
    let unknown = || AppError::not_found("nothing to open");
    match target {
        "startup_apps" => fixed("explorer.exe", "ms-settings:startupapps"),
        "storage" => fixed("explorer.exe", "ms-settings:storagesense"),
        "apps" => fixed("explorer.exe", "ms-settings:appsfeatures"),
        "update" => fixed("explorer.exe", "ms-settings:windowsupdate"),
        "recycle_bin" => fixed("explorer.exe", "shell:RecycleBinFolder"),
        "services" => fixed("mmc.exe", "services.msc"),
        "tasks" => fixed("mmc.exe", "taskschd.msc"),
        "events" => fixed("mmc.exe", "eventvwr.msc"),
        "optional_updates" => fixed("explorer.exe", "ms-settings:windowsupdate-optionalupdates"),
        "devices" => fixed("mmc.exe", "devmgmt.msc"),
        "defrag" => fixed("dfrgui.exe", ""),
        "visual_effects" => fixed("explorer.exe", "ms-settings:easeofaccess-visualeffects"),
        "visual_effects_10" => fixed("explorer.exe", "ms-settings:easeofaccess-display"),
        "display_advanced" => fixed("explorer.exe", "ms-settings:display-advanced"),
        "power" => fixed("explorer.exe", "ms-settings:powersleep"),
        "game_mode" => fixed("explorer.exe", "ms-settings:gaming-gamemode"),
        "graphics" => fixed("explorer.exe", "ms-settings:display-advancedgraphics"),
        "search" => fixed("explorer.exe", "ms-settings:cortana-windowssearch"),
        "taskbar" => fixed("explorer.exe", "ms-settings:taskbar"),
        "privacy" => fixed("explorer.exe", "ms-settings:privacy"),
        "dump" => {
            let file = id.and_then(health::dump_of).ok_or_else(unknown)?;
            Ok(("explorer.exe", format!("/select,\"{}\"", file.display())))
        }
        "scan_item" => {
            let path = id.and_then(crate::pcscan::known_path).ok_or_else(unknown)?;
            Ok(("explorer.exe", format!("/select,\"{}\"", path.display())))
        }
        "cleanup_folder" => {
            let dir = id.and_then(cleanup::folder_of).ok_or_else(unknown)?;
            Ok(("explorer.exe", format!("\"{}\"", dir.display())))
        }
        "startup_folder" => {
            let file = id
                .and_then(startup::file_of)
                .filter(|p| p.is_file())
                .ok_or_else(unknown)?;
            Ok(("explorer.exe", format!("/select,\"{}\"", file.display())))
        }
        _ => Err(unknown()),
    }
}

/// Открыть окно так, как это делает двойной щелчок. Именно `ShellExecuteW`: `mmc.exe` просит прав
/// (`highestAvailable`), и `CreateProcess` отвечает на это ошибкой 740, а оболочка сама показывает запрос прав.
/// Программа берётся из папки Windows, а не поиском по имени.
#[cfg(windows)]
fn shell_open(program: &str, arg: &str) -> AppResult<isize> {
    use windows_sys::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let file = wide(&system_program(program).to_string_lossy());
    let params = wide(arg);
    // Свой поток: COM для оболочки не должен достаться потоку из общего пула.
    std::thread::spawn(move || {
        // SAFETY: COM для этого потока; освобождается, только если инициализация удалась.
        let com = unsafe {
            CoInitializeEx(
                std::ptr::null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
            )
        };
        // SAFETY: строки с нулём на конце живут до конца вызова, остальные указатели могут быть пустыми.
        let code = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                std::ptr::null(),
                file.as_ptr(),
                params.as_ptr(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        } as isize;
        if com >= 0 {
            // SAFETY: пара к успешному CoInitializeEx.
            unsafe { CoUninitialize() };
        }
        code
    })
    .join()
    .map_err(|_| AppError::internal("cannot open the window"))
}

#[cfg(windows)]
fn system_program(program: &str) -> std::path::PathBuf {
    let windows = std::path::PathBuf::from(
        std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()),
    );
    match program {
        "explorer.exe" => windows.join(program),
        _ => windows.join("System32").join(program),
    }
}

/// Ответ `ShellExecuteW`: больше 32 — открыто; 5 — человек отказал в запросе прав.
#[cfg_attr(not(windows), allow(dead_code))]
fn shell_result(code: isize) -> AppResult<Value> {
    match code {
        c if c > 32 => Ok(json!({ "opened": true })),
        5 => Ok(json!({ "opened": false, "cancelled": true })),
        c => Err(AppError::internal(format!(
            "cannot open the window (code {c})"
        ))),
    }
}

/// Вызов блокирующий: ждёт ответа в окне запроса прав.
pub fn open(target: &str, id: Option<&str>) -> AppResult<Value> {
    let (program, arg) = open_target(target, id)?;
    #[cfg(windows)]
    {
        shell_result(shell_open(program, &arg)?)
    }
    #[cfg(not(windows))]
    {
        let _ = (program, arg);
        Err(AppError::bad_request("only on Windows"))
    }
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
mod open_tests {
    use super::*;

    #[test]
    fn only_listed_targets_can_be_opened() {
        assert_eq!(open_target("services", None).unwrap().1, "services.msc");
        assert!(open_target("cmd.exe", None).is_err());
        assert_eq!(open_target("devices", None).unwrap().1, "devmgmt.msc");
        assert!(open_target("dump", Some("..")).is_err());
        assert!(open_target("scan_item", Some(r"C:\Windows\System32\cmd.exe")).is_err());
        assert!(open_target("cleanup_folder", Some("..")).is_err());
        assert!(open_target("startup_folder", Some(r"C:\Windows\notepad.exe")).is_err());
    }

    /// Окна в тесте не открываются: проверяются разбор ответа оболочки и путь программы.
    #[test]
    fn shell_answer_and_program_path() {
        assert_eq!(shell_result(42).unwrap()["opened"], true);
        assert_eq!(shell_result(5).unwrap()["cancelled"], true);
        assert!(shell_result(2).is_err());
        #[cfg(windows)]
        for program in ["mmc.exe", "explorer.exe"] {
            assert!(system_program(program).is_file(), "{program}");
        }
    }

    #[test]
    fn a_hung_program_is_stopped_after_the_limit() {
        let slow = if cfg!(windows) {
            let mut c = command("ping.exe");
            c.args(["-n", "30", "127.0.0.1"]);
            c
        } else {
            let mut c = command("sleep");
            c.arg("30");
            c
        };
        let started = std::time::Instant::now();
        assert!(output_within(slow, Duration::from_millis(300)).is_err());
        assert!(started.elapsed() < Duration::from_secs(10));
        let mut quick = command(if cfg!(windows) { "cmd.exe" } else { "sh" });
        quick.args([if cfg!(windows) { "/C" } else { "-c" }, "echo ok"]);
        let out = output_within(quick, Duration::from_secs(20)).unwrap();
        assert!(out.status.success());
        assert!(String::from_utf8_lossy(&out.stdout).contains("ok"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(
        source: &str,
        percent: Option<f64>,
        health: Option<f64>,
        discharge: Option<f64>,
    ) -> PowerReading {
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
        for id in privacy_package() {
            let t = find_tweak(id).expect("package tweak exists");
            assert!(t.reversible);
        }
    }

    #[test]
    fn power_policy_rules() {
        let ac = reading("ac", Some(50.0), Some(100.0), None);
        assert_eq!(
            check_power(Risk::High, 20, &ac, false),
            PowerDecision::Allow
        );

        // Высокий риск на батарее — блок до явного подтверждения.
        let battery = reading("battery", Some(95.0), Some(100.0), None);
        assert!(matches!(
            check_power(Risk::High, 20, &battery, false),
            PowerDecision::Block(_)
        ));
        assert_eq!(
            check_power(Risk::High, 20, &battery, true),
            PowerDecision::Allow
        );

        // Средний риск на здоровой батарее — предупреждение, но не блок.
        assert!(matches!(
            check_power(Risk::Medium, 5, &battery, false),
            PowerDecision::Warn(_)
        ));

        // Изношенная батарея (>40 % износа): даже средний риск блокируется.
        let worn = reading("battery", Some(95.0), Some(55.0), None);
        assert!(matches!(
            check_power(Risk::Medium, 5, &worn, false),
            PowerDecision::Block(_)
        ));
        assert_eq!(
            check_power(Risk::Medium, 5, &worn, true),
            PowerDecision::Allow
        );

        // Заряда по реальной скорости разряда не хватает на операцию.
        let draining = reading("battery", Some(30.0), Some(100.0), Some(10.0));
        assert!(matches!(
            check_power(Risk::Medium, 300, &draining, false),
            PowerDecision::Block(_)
        ));

        // Низкий риск (чтение, анализ) — всегда можно.
        assert_eq!(
            check_power(Risk::Low, 5, &worn, false),
            PowerDecision::Allow
        );
    }

    #[test]
    fn background_tasks_respect_threshold_and_wear() {
        assert!(background_allowed(&reading("ac", None, None, None), 30));
        assert!(background_allowed(
            &reading("battery", Some(80.0), Some(100.0), None),
            30
        ));
        assert!(!background_allowed(
            &reading("battery", Some(20.0), Some(100.0), None),
            30
        ));
        assert!(
            !background_allowed(&reading("battery", Some(90.0), Some(50.0), None), 30),
            "worn battery blocks background"
        );
        assert!(background_allowed(
            &reading("battery", None, None, None),
            30
        ));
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
        assert_eq!(
            get("S").unwrap(),
            Some(RegValue::new(RegKind::Sz, "Привіт  ёж"))
        );
        assert_eq!(
            get("s").unwrap(),
            Some(RegValue::new(RegKind::Sz, "Привіт  ёж")),
            "names are case-insensitive"
        );
        assert_eq!(get("D").unwrap(), Some(RegValue::dword(10)));
        assert_eq!(
            get("M").unwrap(),
            Some(RegValue::new(RegKind::MultiSz, "a\\0b"))
        );
        assert_eq!(
            get("E").unwrap(),
            Some(RegValue::new(RegKind::ExpandSz, "%TEMP%\\x"))
        );
        assert_eq!(get("Q").unwrap(), Some(RegValue::new(RegKind::Qword, "10")));
        assert_eq!(
            get("B").unwrap(),
            Some(RegValue::new(RegKind::Binary, "0A0B0C")),
            "wrapped hex lines are joined"
        );
        assert_eq!(
            get("N\"q").unwrap(),
            Some(RegValue::new(RegKind::Sz, "a\\\"b"))
        );
        assert!(
            get("U").is_err(),
            "REG_DWORD_BIG_ENDIAN and other types are rejected"
        );
        assert_eq!(get("Missing").unwrap(), None);
        // Значение из вложенного раздела не подставляется.
        assert_eq!(
            parse_reg_export(text, r"HKEY_CURRENT_USER\Software\Y", "S").unwrap(),
            None
        );
    }

    #[test]
    fn parses_reg_query_lines_without_collapsing_spaces() {
        let (n, k, d) = parse_reg_query_line("    Some Name    REG_DWORD    0x1").unwrap();
        assert_eq!(
            (n.as_str(), k.as_str(), d.as_str()),
            ("Some Name", "REG_DWORD", "0x1")
        );
        assert_eq!(
            parse_numeric_query_value("REG_DWORD", "0xff").unwrap(),
            Some(RegValue::dword(255))
        );
        assert_eq!(
            parse_numeric_query_value("REG_QWORD", "0x10").unwrap(),
            Some(RegValue::new(RegKind::Qword, "16"))
        );
        assert_eq!(
            parse_numeric_query_value("REG_BINARY", "0a0B").unwrap(),
            Some(RegValue::new(RegKind::Binary, "0A0B"))
        );
        assert_eq!(
            parse_numeric_query_value("REG_SZ", "x").unwrap(),
            None,
            "text types go through reg export"
        );
        assert!(parse_numeric_query_value("REG_NONE", "").is_err());
        assert!(parse_reg_query_line("HKEY_LOCAL_MACHINE\\SOFTWARE").is_none());
    }

    #[test]
    fn parses_sc_output_independent_of_language() {
        let qc = "SERVICE_NAME: DiagTrack\n        TYPE               : 10  WIN32_OWN_PROCESS \n        START_TYPE         : 2   AUTO_START\n        DISPLAY_NAME       : \u{fffd}\u{fffd}\n";
        assert_eq!(parse_sc_qc(qc).unwrap(), ServiceStart::Auto);
        assert_eq!(
            parse_sc_qc("        START_TYPE         : 2   AUTO_START  (DELAYED)\n").unwrap(),
            ServiceStart::AutoDelayed
        );
        assert_eq!(
            parse_sc_qc("START_TYPE : 3   DEMAND_START\n").unwrap(),
            ServiceStart::Demand
        );
        assert_eq!(
            parse_sc_qc("START_TYPE : 4   DISABLED\n").unwrap(),
            ServiceStart::Disabled
        );
        assert_eq!(
            parse_sc_qc("START_TYPE : 1   SYSTEM_START\n").unwrap(),
            ServiceStart::System
        );
        assert!(parse_sc_qc("nothing here").is_err());
        assert!(parse_sc_query_running("        STATE              : 4  RUNNING \n").unwrap());
        assert!(!parse_sc_query_running("        STATE              : 1  STOPPED \n").unwrap());
        assert!(parse_sc_query_running("x").is_err());
    }

    #[test]
    fn service_info_journal_roundtrip() {
        let info = ServiceInfo {
            start: ServiceStart::AutoDelayed,
            running: true,
        };
        assert_eq!(ServiceInfo::decode(&info.encode()), Some(info));
        assert_eq!(ServiceInfo::decode("service:bogus;running"), None);
        assert_eq!(ServiceInfo::decode("demand"), None);
    }

    #[test]
    fn tweaks_needing_admin_are_flagged_and_package_starts_with_user_tweaks() {
        for id in [
            "disable_telemetry_policy",
            "disable_diagtrack",
            "disable_hibernation",
            "disable_delivery_optimization",
            "disable_cortana_policy",
        ] {
            assert!(find_tweak(id).unwrap().needs_admin(), "{id}");
        }
        for id in [
            "disable_consumer_features",
            "disable_ads_id",
            "disable_background_apps",
            "disable_game_bar",
            "disable_start_tips",
        ] {
            assert!(!find_tweak(id).unwrap().needs_admin(), "{id}");
        }
        let flags: Vec<bool> = privacy_package()
            .iter()
            .map(|id| find_tweak(id).unwrap().needs_admin())
            .collect();
        let first_admin = flags.iter().position(|f| *f).unwrap();
        assert!(
            flags[first_admin..].iter().all(|f| *f),
            "all user tweaks come before admin ones"
        );
    }

    #[test]
    fn console_text_keeps_ascii_of_non_utf8_output() {
        assert_eq!(
            console_text(b"ERROR: Access is denied.\r\n"),
            "ERROR: Access is denied."
        );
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
            let _ = std::process::Command::new("reg.exe")
                .args(["delete", &key, "/f"])
                .output();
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
            assert_eq!(
                ops.read_registry("HKCU", &path, name).unwrap().as_ref(),
                Some(v),
                "value {name}"
            );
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

/// Deny-list: сопоставление путей и служб, отказ на всех путях применения. Реестр и службы этой машины не
/// меняются: системные вызовы подменены `MockOps`, настоящий `WindowsOps` проверяется только на отказ до запуска
/// `reg.exe` в разделе, куда запись невозможна даже администратору (`HKLM\SAM\SAM`).
#[cfg(test)]
mod protected_tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    #[derive(Default)]
    struct MockOps {
        regs: Mutex<HashMap<(String, String, String), RegValue>>,
        cmds: Mutex<Vec<String>>,
        reads: AtomicUsize,
        writes: AtomicUsize,
        not_elevated: AtomicBool,
        not_windows: AtomicBool,
        /// Тип запуска, который возвращает `service_info` (по умолчанию auto).
        service_start: Mutex<Option<ServiceStart>>,
        passport: Mutex<passport::Passport>,
    }

    impl MockOps {
        fn touched(&self) -> usize {
            self.reads.load(Ordering::SeqCst)
                + self.writes.load(Ordering::SeqCst)
                + self.cmds.lock().unwrap().len()
        }
        fn reg(&self, hive: &str, path: &str, name: &str) -> Option<RegValue> {
            self.regs
                .lock()
                .unwrap()
                .get(&(hive.to_string(), path.to_string(), name.to_string()))
                .cloned()
        }
    }

    impl SystemOps for MockOps {
        fn passport(&self) -> passport::Passport {
            self.passport.lock().unwrap().clone()
        }
        fn is_windows(&self) -> bool {
            !self.not_windows.load(Ordering::SeqCst)
        }
        fn is_elevated(&self) -> bool {
            !self.not_elevated.load(Ordering::SeqCst)
        }
        fn read_registry(
            &self,
            hive: &str,
            path: &str,
            name: &str,
        ) -> Result<Option<RegValue>, String> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            Ok(self.reg(hive, path, name))
        }
        fn write_registry(
            &self,
            hive: &str,
            path: &str,
            name: &str,
            value: Option<&RegValue>,
        ) -> Result<(), String> {
            self.writes.fetch_add(1, Ordering::SeqCst);
            let key = (hive.to_string(), path.to_string(), name.to_string());
            let mut regs = self.regs.lock().unwrap();
            match value {
                Some(v) => regs.insert(key, v.clone()),
                None => regs.remove(&key),
            };
            Ok(())
        }
        fn run_command(&self, argv: &[&str]) -> Result<(), String> {
            self.cmds.lock().unwrap().push(argv.join(" "));
            Ok(())
        }
        fn service_info(&self, _name: &str) -> Result<ServiceInfo, String> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            Ok(ServiceInfo {
                start: self
                    .service_start
                    .lock()
                    .unwrap()
                    .unwrap_or(ServiceStart::Auto),
                running: true,
            })
        }
        fn hibernate_enabled(&self) -> Result<bool, String> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            Ok(true)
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

    #[test]
    fn startup_and_service_items_apply_only_when_listed_and_roll_back() {
        let _serial = startup::TEST_LIST.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        let ops = MockOps::default();
        startup::parse_inventory(
            &json!({
                "run": [{ "loc": "hkcu_run", "name": "Test App", "command": "C:\\a.exe", "enabled": true }],
                "services": [{ "name": "ListedSvc", "title": "Listed", "command": "C:\\Program Files\\l.exe" }],
            }),
            true,
        );
        assert!(apply_tweak(&node, &ops, "service.OtherSvc", true, None).is_err());
        assert!(apply_tweak(&node, &ops, "service.WinDefend", true, None).is_err());
        assert_eq!(ops.touched(), 0);

        let path = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
        let item = "startup.hkcu_run.Test App";
        let applied = apply_tweak(&node, &ops, item, true, None).unwrap();
        assert_eq!(applied["status"], "applied", "{applied}");
        let mark = ops.reg("HKCU", path, "Test App").unwrap();
        assert_eq!(mark.kind, RegKind::Binary);
        assert!(mark.data.starts_with("03"));
        let session = applied["session_id"].as_str().unwrap();
        apply_tweak(&node, &ops, "service.ListedSvc", true, Some(session)).unwrap();

        // После перезапуска списка нет: откат идёт по журналу и id.
        startup::parse_inventory(&json!({}), true);
        rollback_session(&node, &ops, session, true).unwrap();
        assert_eq!(ops.reg("HKCU", path, "Test App"), None);
        let cmds = ops.cmds.lock().unwrap().join(";");
        assert!(
            cmds.contains("sc.exe config ListedSvc start= disabled"),
            "{cmds}"
        );
        assert!(
            cmds.contains("sc.exe config ListedSvc start= auto"),
            "{cmds}"
        );
        assert!(!command_protected(&[
            "reg.exe",
            "add",
            &format!("HKCU\\{path}"),
            "/v",
            "Test App",
            "/t",
            "REG_BINARY",
            "/d",
            &mark.data,
            "/f",
        ]));
    }

    #[test]
    fn item_turned_on_outside_the_program_can_be_disabled_again() {
        let _serial = startup::TEST_LIST.lock().unwrap_or_else(|e| e.into_inner());
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        let ops = MockOps::default();
        startup::parse_inventory(
            &json!({ "run": [{ "loc": "hkcu_run", "name": "Back App", "command": "C:\\a.exe", "enabled": true }] }),
            true,
        );
        let path = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
        let item = "startup.hkcu_run.Back App";
        let first = apply_tweak(&node, &ops, item, true, None).unwrap();
        assert_eq!(first["status"], "applied");
        let again = apply_tweak(&node, &ops, item, true, None).unwrap();
        assert_eq!(again["status"], "already_applied");

        // Человек включил пункт в Диспетчере задач.
        let on = RegValue::new(RegKind::Binary, "020000000000000000000000");
        ops.write_registry("HKCU", path, "Back App", Some(&on))
            .unwrap();
        let second = apply_tweak(&node, &ops, item, true, None).unwrap();
        assert_eq!(second["status"], "applied", "{second}");
        assert!(ops
            .reg("HKCU", path, "Back App")
            .unwrap()
            .data
            .starts_with("03"));
        let active: i64 = node
            .db
            .lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM syshelp_journal WHERE tweak_id = ?1 AND action = 'apply' AND rolled_back = 0",
                rusqlite::params![item],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(active, 1, "прежняя запись закрыта");
        // Возврат — к тому, что было перед вторым отключением.
        rollback_tweak(&node, &ops, item, true).unwrap();
        assert_eq!(ops.reg("HKCU", path, "Back App"), Some(on));
    }

    fn test_tweak(id: &'static str, kind: TweakKind) -> &'static Tweak {
        register_test_tweak(Tweak {
            id,
            title: "Тестовый твик",
            title_en: "Test tweak",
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

    fn reg_kind(hive: &'static str, path: &'static str, name: &'static str) -> TweakKind {
        TweakKind::Registry {
            hive,
            path,
            name,
            kind: RegKind::Dword,
            on: "0",
        }
    }

    /// Защищённый раздел (LSA) под алиасом ControlSet001. Маршруты HTTP используют настоящий WindowsOps, но защита
    /// срабатывает раньше любого обращения к системе.
    fn lsa_tweak() -> &'static Tweak {
        test_tweak(
            "test_protected_lsa",
            reg_kind("HKLM", r"SYSTEM\ControlSet001\Control\Lsa", "RunAsPPL"),
        )
    }

    fn open_node(dir: &Path) -> Arc<Node> {
        Node::open(crate::NodeConfig {
            data_dir: dir.to_path_buf(),
            node_name: "deny".into(),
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

    fn assert_protected(err: AppError) {
        assert_eq!(
            err.status,
            axum::http::StatusCode::UNPROCESSABLE_ENTITY,
            "{}",
            err.message
        );
        assert_eq!(err.code, Some(PROTECTED_TARGET_CODE));
        assert_eq!(err.message, PROTECTED_TARGET_RU);
    }

    fn journal_len(node: &Arc<Node>) -> i64 {
        node.db
            .lock()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM syshelp_journal", [], |r| r.get(0))
            .unwrap()
    }

    /// Файл экспорта в «своей» папке, как у `read_text_value` (папка не создаётся: проверяется только путь).
    fn private_export_file() -> String {
        std::env::temp_dir()
            .join("dpp-regexport-test")
            .join("export.reg")
            .to_string_lossy()
            .to_string()
    }

    fn set_reg(ops: &MockOps, hive: &str, path: &str, name: &str, value: Option<RegValue>) {
        let key = (hive.to_string(), path.to_string(), name.to_string());
        let mut regs = ops.regs.lock().unwrap();
        match value {
            Some(v) => regs.insert(key, v),
            None => regs.remove(&key),
        };
    }

    const LSA: &str = r"SYSTEM\CurrentControlSet\Control\Lsa";

    #[test]
    fn registry_paths_match_whatever_the_spelling() {
        let p = |hive: &str, path: &str| registry_target_protected(hive, path, Some("X"));
        // Регистр букв и написание куста.
        for (hive, path) in [
            ("HKLM", LSA),
            ("hklm", r"system\currentcontrolset\control\LSA"),
            ("HKEY_LOCAL_MACHINE", LSA),
            ("hkey_local_machine", LSA),
            ("HKLM:", LSA),
            (
                "",
                r"HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Lsa",
            ),
            ("", r"HKLM:\SYSTEM\CurrentControlSet\Control\Lsa"),
            ("", r"HKLM:SYSTEM\CurrentControlSet\Control\Lsa"),
            (
                "",
                r"Registry::HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Lsa",
            ),
            ("", r"registry::hklm\SYSTEM\CurrentControlSet\Control\Lsa"),
            ("Registry::HKLM", LSA),
            (
                "",
                r"Microsoft.PowerShell.Core\Registry::HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Lsa",
            ),
            (
                "",
                r"Computer\HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Lsa",
            ),
            (
                "",
                r"Компьютер\HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Lsa",
            ),
            (
                "",
                r"\Registry\Machine\SYSTEM\CurrentControlSet\Control\Lsa",
            ),
            (
                "",
                r"\REGISTRY\MACHINE\SYSTEM\CurrentControlSet\Control\Lsa",
            ),
        ] {
            assert!(p(hive, path), "куст: {hive} | {path}");
        }
        // Префиксы \\?\, \\.\, \??\.
        for path in [
            r"\\?\HKLM\SYSTEM\CurrentControlSet\Control\Lsa",
            r"\\.\HKLM\SYSTEM\CurrentControlSet\Control\Lsa",
            r"\??\HKLM\SYSTEM\CurrentControlSet\Control\Lsa",
            r"\\?\Registry::HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Lsa",
            r"\??\Registry\Machine\SYSTEM\CurrentControlSet\Control\Lsa",
        ] {
            assert!(p("", path), "префикс: {path}");
        }
        // `.` и `..`: проверяется и разрешённый путь, и «как написан»; выше корня — отказ.
        for (hive, path) in [
            ("HKLM", r"SOFTWARE\..\SYSTEM\CurrentControlSet\Control\Lsa"),
            (
                "HKLM",
                r"SYSTEM\CurrentControlSet\Control\FileSystem\..\Lsa",
            ),
            ("HKLM", r"SYSTEM\CurrentControlSet\Control\Lsa\..\Lsa"),
            (
                "HKLM",
                r"SYSTEM\CurrentControlSet\Control\Lsa\..\FileSystem",
            ),
            ("HKLM", r"SYSTEM\.\CurrentControlSet\.\Control\.\Lsa"),
            ("HKCU", r"..\HKLM\SYSTEM\CurrentControlSet\Control\Lsa"),
            (
                "HKCU",
                r"Software\..\..\HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Lsa",
            ),
            ("HKLM", r"..\..\SOFTWARE\Microsoft"),
            ("HKLM", r"SYSTEM\CurrentControlSet\...\Control\Lsa"),
        ] {
            assert!(p(hive, path), "точки: {hive} | {path}");
        }
        // Лишние, концевые и прямые косые, пробелы вокруг частей.
        for (hive, path) in [
            ("HKLM", r"SYSTEM\\CurrentControlSet\\\Control\Lsa\"),
            ("HKLM", "SYSTEM/CurrentControlSet//Control/Lsa/"),
            ("HKLM", r"\SYSTEM\CurrentControlSet\Control\Lsa"),
            (r"HKLM\", r"\\SYSTEM\CurrentControlSet\Control\Lsa"),
            ("HKLM", r" SYSTEM \ CurrentControlSet \Control\ Lsa "),
            ("", "HKLM//SYSTEM/CurrentControlSet/Control/Lsa"),
        ] {
            assert!(p(hive, path), "разделители: {hive} | {path}");
        }
        // Наборы управления, подразделы, 32-битное представление.
        for (hive, path) in [
            ("HKLM", r"SYSTEM\ControlSet001\Control\Lsa"),
            (
                "HKLM",
                r"SYSTEM\ControlSet002\Control\Session Manager\Memory Management",
            ),
            ("HKLM", r"system\controlset003\control\safeboot\minimal"),
            ("HKLM", r"SYSTEM\CurrentControlSet\Control\Lsa\MSV1_0"),
            (
                "HKLM",
                r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon\Notify\x",
            ),
            (
                "HKLM",
                r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\sethc.exe",
            ),
            (
                "HKLM",
                r"SOFTWARE\Wow6432Node\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\sethc.exe",
            ),
            (
                "HKLM",
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System",
            ),
            (
                "HKLM",
                r"SOFTWARE\Policies\Microsoft\Windows Defender\Exclusions\Paths",
            ),
            (
                "HKLM",
                r"SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU",
            ),
            (
                "HKLM",
                r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules",
            ),
            ("HKLM", r"SAM\SAM\Domains"),
            ("HKLM", r"SECURITY\Policy"),
            ("HKLM", r"BCD00000000\Objects"),
            ("HKLM", r"BCD00000001"),
        ] {
            assert!(p(hive, path), "подраздел: {hive} | {path}");
        }
        // Пользовательские кусты: HKU\<SID>, .DEFAULT, <SID>_Classes, HKCR, путь ядра.
        for (hive, path) in [
            (
                "HKCU",
                r"Software\Microsoft\Windows NT\CurrentVersion\Winlogon",
            ),
            (
                "HKU",
                r"S-1-5-21-1-2-3-1001\Software\Microsoft\Windows NT\CurrentVersion\Winlogon",
            ),
            (
                "",
                r"HKEY_USERS\.DEFAULT\Software\Microsoft\Windows\CurrentVersion\Policies\System",
            ),
            (
                "HKU",
                r"S-1-5-21-1-2-3-1001_Classes\ms-settings\shell\open\command",
            ),
            ("HKCR", r"exefile\shell\open\command"),
            ("HKEY_CLASSES_ROOT", r"mscfile\shell\open\command"),
            ("HKCU", r"Software\Classes\Folder\shell\open\command"),
            (
                "",
                r"\Registry\User\S-1-5-21-1\Software\Microsoft\Windows NT\CurrentVersion\Winlogon",
            ),
        ] {
            assert!(p(hive, path), "пользователь: {hive} | {path}");
        }
        // Разделы защищённых служб — по имени службы в любом регистре.
        for path in [
            r"SYSTEM\CurrentControlSet\Services\RpcSs",
            r"SYSTEM\ControlSet001\Services\rpcss\Parameters",
            r"SYSTEM\CurrentControlSet\Services\WinDefend",
            r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters",
        ] {
            assert!(p("HKLM", path), "служба: {path}");
        }
        // Непонятный путь — защищён: неизвестный куст, нет куста, управляющие символы, повтор куста, удалённый ПК.
        for (hive, path) in [
            ("HKXX", r"SOFTWARE\x"),
            ("", r"SOFTWARE\Microsoft"),
            ("HKLM", "SOFTWARE\\x\0y"),
            ("HKLM", "SOFTWARE\\x\ty"),
            ("HKLM", r"HKLM\SOFTWARE\x"),
            ("HKCU", r"HKEY_LOCAL_MACHINE\SOFTWARE\x"),
            ("HKLM", r"SOFTWARE\?\x"),
            ("HKLM", r"SOFTWARE\Registry::HKLM\x"),
            ("", r"\\server\HKLM\SOFTWARE\x"),
        ] {
            assert!(p(hive, path), "подозрительный: {hive:?} | {path:?}");
        }
        // Значения: SmartScreen закрыт, соседние параметры того же раздела — нет.
        let sys = r"SOFTWARE\Policies\Microsoft\Windows\System";
        assert!(registry_target_protected(
            "HKLM",
            sys,
            Some("EnableSmartScreen")
        ));
        assert!(registry_target_protected(
            "HKLM",
            sys,
            Some(" enablesmartscreen ")
        ));
        assert!(registry_target_protected(
            "HKLM",
            r"SOFTWARE\Wow6432Node\Policies\Microsoft\Windows\System",
            Some("EnableSmartScreen")
        ));
        assert!(!registry_target_protected(
            "HKLM",
            sys,
            Some("EnableActivityFeed")
        ));
        assert!(!registry_target_protected("HKLM", sys, None));
        // Без лишнего: соседи и родители защищённых разделов, обычные настройки.
        for (hive, path) in [
            ("HKLM", r"SYSTEM\CurrentControlSet\Control"),
            ("HKLM", r"SYSTEM\CurrentControlSet\Control\FileSystem"),
            ("HKLM", r"SYSTEM\CurrentControlSet\Control\LsaBackup"),
            ("HKLM", r"SYSTEM\CurrentControlSet\Control\Power"),
            (
                "HKLM",
                r"SYSTEM\CurrentControlSet\Control\WMI\Autologger\AutoLogger-Diagtrack-Listener",
            ),
            ("HKLM", r"SYSTEM\CurrentControlSet\Services\DiagTrack"),
            ("HKLM", r"SYSTEM\CurrentControlSet\Services\SharedAccess"),
            ("HKLM", r"SOFTWARE\Policies\Microsoft\Windows"),
            (
                "HKLM",
                r"SOFTWARE\Policies\Microsoft\Windows\DataCollection",
            ),
            (
                "HKLM",
                r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization",
            ),
            ("HKLM", r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
            ("HKCU", r"Software\Microsoft\Windows\CurrentVersion\Run"),
            (
                "HKCU",
                r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32",
            ),
            ("HKCU", r"Software\Classes\.txt"),
            (
                "HKU",
                r"S-1-5-21-1-2-3-1001\Software\Microsoft\Windows\CurrentVersion\GameDVR",
            ),
        ] {
            assert!(!p(hive, path), "лишний отказ: {hive} | {path}");
        }
    }

    #[test]
    fn services_match_by_name_and_display_name() {
        for name in [
            "RpcSs",
            "rpcss",
            " RPCSS ",
            "Rpc Ss",
            "Remote Procedure Call (RPC)",
            "remote  procedure call (rpc)",
            "Удаленный вызов процедур (RPC)",
            "Удалённый вызов процедур (RPC)",
            "DNS Client",
            "dns-клиент",
            "Windows Defender Firewall",
            "Брандмауэр Защитника Windows",
            "Microsoft Defender Antivirus Service",
            "Windows Update",
            "Центр обновления Windows",
            "LanmanWorkstation",
            "Workstation",
            "Ntfs",
            "tcpip",
            "",
            "Rpc\\Ss",
            "RpcSs\0",
        ] {
            assert!(service_protected(name), "{name:?}");
        }
        for name in [
            "DiagTrack",
            "Spooler",
            "SysMain",
            "WSearch",
            "Fax",
            "XblGameSave",
            "Connected User Experiences and Telemetry",
        ] {
            assert!(!service_protected(name), "{name:?}");
        }
        assert!(tweak_protected(test_tweak(
            "test_protected_service_case",
            TweakKind::Service { name: " rpcSS " }
        )));
        assert!(tweak_protected(test_tweak(
            "test_protected_service_display",
            TweakKind::Service { name: "DNS Client" }
        )));
    }

    #[test]
    fn commands_touching_protected_targets_are_refused() {
        let refused: &[&[&str]] = &[
            &["sc.exe", "config", "RpcSs", "start=", "disabled"],
            &["SC.EXE", "CONFIG", "rpcss", "start=", "disabled"],
            &[r"C:\Windows\System32\sc.exe", "stop", "WinDefend"],
            &["sc", r"\\pc", "config", "Dnscache", "start=", "disabled"],
            &["sc.exe", "delete", "BFE"],
            &["sc.exe", "failure", "EventLog", "reset=", "0"],
            &["sc.exe", "config", "DNS Client", "start=", "disabled"],
            &["net", "stop", "DNS Client"],
            &["net.exe", "stop", "Dnscache"],
            &["net1", "pause", "Winmgmt"],
            &[
                "reg.exe",
                "add",
                r"HKLM\SYSTEM\ControlSet001\Control\Lsa",
                "/v",
                "RunAsPPL",
                "/t",
                "REG_DWORD",
                "/d",
                "0",
                "/f",
            ],
            &[
                "reg",
                "add",
                r"HKLM\SOFTWARE\Policies\Microsoft\Windows\System",
                "-V",
                "EnableSmartScreen",
                "/d",
                "0",
            ],
            &[
                "reg.exe",
                "add",
                r"HKCU\Software\Classes\ms-settings\shell\open\command",
                "/ve",
                "/d",
                "cmd.exe",
                "/f",
            ],
            &[
                "reg.exe",
                "delete",
                r"HKLM\SYSTEM\CurrentControlSet\Control",
                "/f",
            ],
            &[
                "reg.exe",
                "delete",
                r"HKLM\SYSTEM\CurrentControlSet\Services",
                "/f",
            ],
            &[
                "reg.exe",
                "delete",
                r"HKLM\SOFTWARE\Policies\Microsoft\Windows\System",
                "/f",
            ],
            &[
                "reg.exe",
                "delete",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\System",
                "/va",
                "/f",
            ],
            &["reg.exe", "delete", r"HKLM\SOFTWARE", "/f"],
            &["reg.exe", "import", "x.reg"],
            &["reg.exe", "restore", r"HKLM\SYSTEM", "x.hiv"],
            &[
                "reg.exe",
                "copy",
                r"HKCU\Software\X",
                r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon",
                "/s",
                "/f",
            ],
            &[
                "reg.exe",
                "load",
                r"HKLM\SYSTEM\CurrentControlSet\Control\Lsa\X",
                "x.hiv",
            ],
            &["reg.exe", "bogus", r"HKCU\Software\X"],
            &["bcdedit.exe", "/set", "{current}", "safeboot", "minimal"],
            &["regedit.exe", "/s", "x.reg"],
            // Пустая команда, экспорт закрытого раздела, PowerShell не с зашитым скриптом чтения.
            &[],
            &[
                "reg.exe",
                "export",
                r"HKLM\SYSTEM\CurrentControlSet\Control\Lsa",
                "x.reg",
                "/y",
            ],
            &[
                "powershell.exe",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Get-NetConnectionProfile",
            ],
        ];
        for argv in refused {
            assert!(command_protected(argv), "{argv:?}");
        }
        let allowed: &[&[&str]] = &[
            &["sc.exe", "qc", "RpcSs"],
            &["sc.exe", "query", "WinDefend"],
            &["sc.exe", "queryex", "Dnscache"],
            &["sc.exe", "start", "RpcSs"],
            &["sc.exe", "config", "DiagTrack", "start=", "disabled"],
            &["sc.exe", "stop", "DiagTrack"],
            &["reg.exe", "query", r"HKLM\SECURITY"],
            &[
                "reg.exe",
                "add",
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\GameDVR",
                "/v",
                "AppCaptureEnabled",
                "/t",
                "REG_DWORD",
                "/d",
                "0",
                "/f",
            ],
            &[
                "reg.exe",
                "delete",
                r"HKLM\SOFTWARE\Policies\Microsoft\Windows\System",
                "/v",
                "EnableActivityFeed",
                "/f",
            ],
            &["reg.exe", "delete", r"HKCU\Software\DppSyshelpTest1", "/f"],
            &["powercfg.exe", "/h", "off"],
            &powershell_argv(BATTERY_PS),
            &powershell_argv(PROBLEM_DEVICES_PS),
        ];
        for argv in allowed {
            assert!(!command_protected(argv), "{argv:?}");
        }
    }

    #[test]
    fn existing_catalog_has_no_protected_targets() {
        for t in catalog() {
            assert!(
                !tweak_protected(t),
                "твик каталога {} попал в deny-list",
                t.id
            );
            // И команды, которыми его применяет настоящий WindowsOps, тоже проходят.
            match &t.kind {
                TweakKind::Registry {
                    hive,
                    path,
                    name,
                    kind,
                    on,
                } => {
                    let key = format!("{hive}\\{path}");
                    let export = private_export_file();
                    for argv in [
                        vec![
                            "reg.exe",
                            "add",
                            &key,
                            "/v",
                            name,
                            "/t",
                            kind.reg_type(),
                            "/d",
                            on,
                            "/f",
                        ],
                        vec!["reg.exe", "delete", &key, "/v", name, "/f"],
                        vec!["reg.exe", "query", &key, "/v", name],
                        vec!["reg.exe", "query", &key],
                        vec!["reg.exe", "export", &key, &export, "/y"],
                    ] {
                        assert!(!command_protected(&argv), "{}: {argv:?}", t.id);
                    }
                }
                TweakKind::Service { name } => {
                    for argv in [
                        vec!["sc.exe", "config", name, "start=", "disabled"],
                        vec!["sc.exe", "config", name, "start=", "delayed-auto"],
                        vec!["sc.exe", "stop", name],
                        vec!["sc.exe", "start", name],
                        vec!["sc.exe", "qc", name],
                        vec!["sc.exe", "query", name],
                    ] {
                        assert!(!command_protected(&argv), "{}: {argv:?}", t.id);
                    }
                }
                TweakKind::Hibernation => {
                    assert!(!command_protected(&["powercfg.exe", "/h", "off"]));
                    assert!(!command_protected(&["powercfg.exe", "/h", "on"]));
                }
            }
        }
        // Чтение, которым пользуются «Состояние компьютера», батарея, драйверы и проверка прав.
        for argv in [
            WHOAMI_ARGV.to_vec(),
            vec!["fsutil.exe", "dirty", "query", "C:"],
            powershell_argv(BATTERY_PS).to_vec(),
            powershell_argv(PROBLEM_DEVICES_PS).to_vec(),
            vec![
                "reg.exe",
                "query",
                r"HKLM\SYSTEM\CurrentControlSet\Control\Power",
                "/v",
                "HibernateEnabled",
            ],
            vec![
                "reg.exe",
                "query",
                r"HKLM\SYSTEM\CurrentControlSet\Services\DiagTrack",
                "/v",
                "DelayedAutostart",
            ],
        ] {
            assert!(!command_protected(&argv), "{argv:?}");
        }
        assert!(refuse_protected_package(privacy_package()).is_ok());
        // Списки сами разбираются (иначе protected_index паникует) и не пусты.
        let idx = protected_index();
        assert_eq!(idx.keys.len(), PROTECTED_REG_PATHS.len());
        assert!(idx.services.len() > PROTECTED_SERVICES.len());
    }

    #[test]
    fn real_ops_refuse_protected_registry_before_reg_exe() {
        // Отказ раньше проверки ОС и запуска reg.exe: текст — наш, а не reg.exe/«только Windows». Раздел
        // HKLM\SAM\SAM закрыт и для администратора, так что без защиты запись тоже не прошла бы.
        let err = WindowsOps
            .write_registry(
                "HKLM",
                r"SAM\SAM\Domains",
                "DppNeverWritten",
                Some(&RegValue::dword(1)),
            )
            .unwrap_err();
        assert_eq!(err, PROTECTED_TARGET_RU);
        let err = WindowsOps::output(&[
            "reg.exe",
            "add",
            r"HKLM\SAM\SAM\Domains",
            "/v",
            "DppNeverWritten",
            "/t",
            "REG_DWORD",
            "/d",
            "1",
            "/f",
        ])
        .unwrap_err();
        assert_eq!(err, PROTECTED_TARGET_RU);
    }

    #[test]
    fn protected_tweak_is_refused_on_preview_apply_and_rollback_without_touching_system() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        let svc = test_tweak("test_protected_rpcss", TweakKind::Service { name: "RpcSs" });
        let display = test_tweak(
            "test_protected_dns_display",
            TweakKind::Service { name: "DNS Client" },
        );
        let ops = MockOps::default();
        for t in [lsa_tweak(), svc, display] {
            assert_protected(preview_tweak(&node, &ops, t.id).unwrap_err());
            assert_protected(apply_tweak(&node, &ops, t.id, true, None).unwrap_err());
            assert_protected(apply_tweak(&node, &ops, t.id, false, Some("s1-test")).unwrap_err());
            assert_protected(rollback_tweak(&node, &ops, t.id, true).unwrap_err());
            // Внутренние шаги тоже отказывают сами, без обращения к системе.
            assert!(matches!(
                apply_step(&node, &ops, t, "s", true),
                Err(StepFail::Protected)
            ));
            assert!(matches!(
                rollback_step(&node, &ops, t, &Some("dword:1".into()), true),
                Err(StepFail::Protected)
            ));
        }
        // Без прав администратора ответ тот же: «защищено», а не «нужны права».
        ops.not_elevated.store(true, Ordering::SeqCst);
        assert_protected(preview_tweak(&node, &ops, lsa_tweak().id).unwrap_err());
        assert_protected(apply_tweak(&node, &ops, lsa_tweak().id, false, None).unwrap_err());
        assert_eq!(ops.touched(), 0, "ни чтения, ни записи, ни команд");
        assert_eq!(journal_len(&node), 0);
        // Отказ шага в пакете — с тем же кодом.
        let fail = fail_json(lsa_tweak(), &StepFail::Protected, "apply", None);
        assert_eq!(
            (fail["reason"].as_str(), fail["message"].as_str()),
            (Some(PROTECTED_TARGET_CODE), Some(PROTECTED_TARGET_RU))
        );
    }

    #[test]
    fn package_with_one_protected_target_is_rejected_whole() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        let ops = MockOps::default();
        let gamedvr = r"Software\Microsoft\Windows\CurrentVersion\GameDVR";
        ops.write_registry(
            "HKCU",
            gamedvr,
            "AppCaptureEnabled",
            Some(&RegValue::dword(1)),
        )
        .unwrap();
        ops.writes.store(0, Ordering::SeqCst);
        // Защищённая цель в конце пакета: первые шаги тоже не выполняются.
        let ids = ["disable_game_bar", "disable_ads_id", lsa_tweak().id];
        assert_protected(preview_package_ids(&node, &ops, &ids).unwrap_err());
        assert_protected(apply_package_ids(&node, &ops, &ids, true).unwrap_err());
        assert_eq!(ops.touched(), 0);
        assert_eq!(
            ops.reg("HKCU", gamedvr, "AppCaptureEnabled"),
            Some(RegValue::dword(1))
        );
        assert_eq!(journal_len(&node), 0);
        assert!(!tweak_enabled(&node, "disable_game_bar"));
    }

    #[test]
    fn rollback_with_protected_entry_is_refused_and_session_stays_whole() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        let ops = MockOps::default();
        let applied = apply_tweak(&node, &ops, "disable_game_bar", false, Some("s-mixed")).unwrap();
        assert_eq!(applied["status"], "applied");
        // Запись журнала с защищённой целью в той же сессии (как от старой версии или подменённой базы).
        let lsa = lsa_tweak();
        db_record_apply(
            &node,
            lsa,
            "s-mixed",
            &Some("dword:1".into()),
            "dword:0",
            now_secs(),
        )
        .unwrap();
        let before = ops.touched();
        assert_protected(rollback_session(&node, &ops, "s-mixed", true).unwrap_err());
        assert_protected(rollback_tweak(&node, &ops, lsa.id, true).unwrap_err());
        assert_eq!(ops.touched(), before, "откат не начат ни для одного шага");
        assert!(
            tweak_enabled(&node, "disable_game_bar"),
            "обычный твик сессии остался применённым"
        );
        assert_eq!(
            ops.reg(
                "HKCU",
                r"Software\Microsoft\Windows\CurrentVersion\GameDVR",
                "AppCaptureEnabled"
            ),
            Some(RegValue::dword(0))
        );
        // Обычный твик по-прежнему откатывается сам по себе.
        let back = rollback_tweak(&node, &ops, "disable_game_bar", false).unwrap();
        assert_eq!(back["status"], "rolled_back");
    }

    #[test]
    fn child_and_admin_rules_are_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        let ops = MockOps::default();
        // Взрослый без прав администратора: обычный HKLM-твик — «нужны права», как и раньше.
        ops.not_elevated.store(true, Ordering::SeqCst);
        let preview = preview_tweak(&node, &ops, "disable_telemetry_policy").unwrap();
        assert_eq!(preview["status"], "needs_admin");
        let applied = apply_tweak(&node, &ops, "disable_telemetry_policy", false, None).unwrap();
        assert_eq!(
            (applied["status"].as_str(), applied["reason"].as_str()),
            (Some("needs_admin"), Some("needs_admin"))
        );
        // Ребёнок: раздел закрыт (403) и для обычных, и для защищённых целей; код protected_target не выдаётся.
        set_child(&node);
        for id in ["disable_game_bar", lsa_tweak().id] {
            for err in [
                preview_tweak(&node, &ops, id).unwrap_err(),
                apply_tweak(&node, &ops, id, true, None).unwrap_err(),
                rollback_tweak(&node, &ops, id, true).unwrap_err(),
            ] {
                assert_eq!(err.status, axum::http::StatusCode::FORBIDDEN, "{id}");
                assert_eq!(err.code, None);
            }
        }
        assert_eq!(
            preview_package_ids(&node, &ops, &[lsa_tweak().id])
                .unwrap_err()
                .status,
            axum::http::StatusCode::FORBIDDEN
        );
    }

    const CDM: &str = r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo";

    fn desktop(build: u32) -> passport::Passport {
        passport::Passport {
            build: Some(build),
            edition_id: Some("Core".to_string()),
            domain: Some(false),
            laptop: Some(false),
            ..Default::default()
        }
    }

    #[test]
    fn organization_computer_is_view_only_but_own_changes_can_be_rolled_back() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        let ops = MockOps::default();
        // Изменение сделано до присоединения к организации.
        apply_tweak(&node, &ops, "disable_ads_id", false, None).unwrap();
        *ops.passport.lock().unwrap() = passport::Passport {
            domain: Some(true),
            ..desktop(26200)
        };
        let writes = ops.writes.load(Ordering::SeqCst);

        let preview = preview_tweak(&node, &ops, "disable_game_bar").unwrap();
        assert_eq!(
            (preview["status"].as_str(), preview["can_apply"].as_bool()),
            (Some(VIEW_ONLY_CODE), Some(false))
        );
        for err in [
            apply_tweak(&node, &ops, "disable_game_bar", true, None).unwrap_err(),
            apply_package(&node, &ops, true).unwrap_err(),
            apply_set_selected(&node, &ops, &["disable_ads_id".to_string()], true).unwrap_err(),
            refuse_view_only(&ops).unwrap_err(),
        ] {
            assert_eq!(err.status, axum::http::StatusCode::FORBIDDEN);
            assert_eq!(err.code, Some(VIEW_ONLY_CODE));
        }
        assert_eq!(ops.writes.load(Ordering::SeqCst), writes);
        assert!(ops.cmds.lock().unwrap().is_empty());
        assert!(sets::tweak_ids(&node, &ops).is_empty());
        assert_eq!(
            rollback_tweak(&node, &ops, "disable_ads_id", false).unwrap()["status"],
            "rolled_back"
        );
    }

    #[test]
    fn items_not_for_this_computer_are_refused_and_skipped_by_the_package() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        let ops = MockOps::default();
        *ops.passport.lock().unwrap() = passport::Passport {
            laptop: Some(true),
            ..desktop(26200)
        };
        for id in ["disable_cortana_policy", "disable_hibernation"] {
            assert_eq!(
                preview_tweak(&node, &ops, id).unwrap()["status"],
                NOT_SUITABLE_CODE,
                "{id}"
            );
            let err = apply_tweak(&node, &ops, id, true, None).unwrap_err();
            assert_eq!(err.code, Some(NOT_SUITABLE_CODE), "{id}");
        }
        assert_eq!(ops.writes.load(Ordering::SeqCst), 0);
        assert!(ops.cmds.lock().unwrap().is_empty());
        let pkg = apply_package(&node, &ops, false).unwrap();
        assert_eq!(pkg["status"], "applied", "{pkg}");
        assert_eq!(pkg["skipped"][0]["tweak_id"], "disable_cortana_policy");
        assert_eq!(
            pkg["applied"].as_array().unwrap().len(),
            privacy_package().len() - 1
        );
    }

    #[test]
    fn a_value_turned_back_is_noticed_and_can_be_applied_again() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        let ops = MockOps::default();
        set_reg(&ops, "HKCU", CDM, "Enabled", Some(RegValue::dword(1)));
        apply_tweak(&node, &ops, "disable_ads_id", false, None).unwrap();
        assert_eq!(recheck(&node, &ops).unwrap()["reverted"], json!([]));

        // Windows после обновления вернула своё значение.
        set_reg(&ops, "HKCU", CDM, "Enabled", Some(RegValue::dword(1)));
        let writes = ops.writes.load(Ordering::SeqCst);
        assert_eq!(
            recheck(&node, &ops).unwrap()["reverted"][0]["tweak_id"],
            "disable_ads_id"
        );
        assert_eq!(
            ops.writes.load(Ordering::SeqCst),
            writes,
            "само не применяется"
        );
        let preview = preview_tweak(&node, &ops, "disable_ads_id").unwrap();
        assert_eq!(
            (preview["status"].as_str(), preview["reverted"].as_bool()),
            (Some("preview"), Some(true))
        );
        assert_eq!(
            apply_tweak(&node, &ops, "disable_ads_id", false, None).unwrap()["status"],
            "applied"
        );
        assert_eq!(recheck(&node, &ops).unwrap()["reverted"], json!([]));
        rollback_tweak(&node, &ops, "disable_ads_id", false).unwrap();
        assert_eq!(ops.reg("HKCU", CDM, "Enabled"), Some(RegValue::dword(1)));
    }

    #[test]
    fn the_set_applies_only_its_own_settings() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        let ops = MockOps::default();
        *ops.passport.lock().unwrap() = desktop(26200);
        sets::set_purpose(&node, "home").unwrap();
        assert!(sets::set_purpose(&node, "dev").is_err());
        let preview = preview_set(&node, &ops).unwrap();
        let ids: Vec<String> = preview["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["tweak_id"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(
            ids,
            [
                "disable_consumer_features",
                "disable_ads_id",
                "disable_start_tips"
            ]
        );
        assert!(
            apply_set_selected(&node, &ops, &["disable_diagtrack".to_string()], false).is_err()
        );
        assert_eq!(ops.writes.load(Ordering::SeqCst), 0);
        let done = apply_set_selected(&node, &ops, &ids, false).unwrap();
        assert_eq!(done["status"], "applied", "{done}");
        assert_eq!(done["applied"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn existing_tweaks_still_preview_apply_and_roll_back() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        let ops = MockOps::default();
        let preview = preview_package(&node, &ops).unwrap();
        assert_eq!(
            preview["items"].as_array().unwrap().len(),
            privacy_package().len()
        );
        let pkg = apply_package(&node, &ops, false).unwrap();
        assert_eq!(pkg["status"], "applied", "{pkg}");
        assert_eq!(
            pkg["applied"].as_array().unwrap().len(),
            privacy_package().len()
        );
        let session = pkg["session_id"].as_str().unwrap().to_string();
        let back = rollback_session(&node, &ops, &session, false).unwrap();
        assert_eq!(back["status"], "rolled_back", "{back}");
        for id in ["disable_diagtrack", "disable_hibernation"] {
            assert_eq!(preview_tweak(&node, &ops, id).unwrap()["status"], "preview");
            assert_eq!(
                apply_tweak(&node, &ops, id, true, None).unwrap()["status"],
                "applied"
            );
            assert_eq!(
                rollback_tweak(&node, &ops, id, true).unwrap()["status"],
                "rolled_back"
            );
        }
        assert!(ops
            .cmds
            .lock()
            .unwrap()
            .iter()
            .any(|c| c == "sc.exe config DiagTrack start= disabled"));
    }

    #[tokio::test]
    async fn protected_target_over_http_is_422_with_code() {
        use tower::ServiceExt;
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        let id = lsa_tweak().id;
        let router = crate::api::local_router(Arc::clone(&node));
        let token = node.local_token.clone();
        let post = |path: &str, body: Value| {
            axum::http::Request::builder()
                .method("POST")
                .uri(path)
                .header("x-dpp-token", token.as_str())
                .header("content-type", "application/json")
                .body(axum::body::Body::from(body.to_string()))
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
        // Защита срабатывает до любых обращений к настоящей системе (маршруты используют WindowsOps).
        for (path, body) in [
            (
                "/api/syshelp/tweaks/apply",
                json!({"id": id, "dry_run": true}),
            ),
            (
                "/api/syshelp/tweaks/apply",
                json!({"id": id, "confirm_battery": true}),
            ),
            (
                "/api/syshelp/tweaks/rollback",
                json!({"id": id, "confirm_battery": true}),
            ),
        ] {
            let (status, v) = call(post(path, body)).await;
            assert_eq!(
                status,
                axum::http::StatusCode::UNPROCESSABLE_ENTITY,
                "{path}: {v}"
            );
            assert_eq!(v["code"], PROTECTED_TARGET_CODE, "{v}");
            assert_eq!(v["error"], PROTECTED_TARGET_RU, "{v}");
        }
        // Обычные ошибки — без поля code, как раньше.
        let (status, v) = call(post(
            "/api/syshelp/tweaks/apply",
            json!({"id": "format_c", "dry_run": true}),
        ))
        .await;
        if cfg!(windows) {
            assert_eq!(status, axum::http::StatusCode::NOT_FOUND, "{v}");
        }
        assert!(v.get("code").is_none(), "{v}");
        // Ребёнку — 403 без protected_target.
        set_child(&node);
        let (status, v) = call(post(
            "/api/syshelp/tweaks/apply",
            json!({"id": id, "dry_run": true}),
        ))
        .await;
        assert_eq!(status, axum::http::StatusCode::FORBIDDEN, "{v}");
        assert!(v.get("code").is_none(), "{v}");
        assert_eq!(journal_len(&node), 0);
    }

    const DIAG: &str = r"SYSTEM\CurrentControlSet\Services\DiagTrack";

    #[test]
    fn any_service_keeps_program_account_and_boot_start_closed() {
        let exe = RegValue::new(RegKind::ExpandSz, r"C:\evil.exe");
        for name in [
            "ImagePath",
            "imagepath",
            " ServiceDll ",
            "Type",
            "ObjectName",
            "FailureCommand",
            "FailureActions",
        ] {
            assert!(
                registry_target_protected("HKLM", DIAG, Some(name)),
                "{name}"
            );
            assert!(
                registry_write_protected("HKLM", DIAG, name, Some(&exe)),
                "{name}"
            );
            assert!(registry_write_protected("HKLM", DIAG, name, None), "{name}");
            assert!(
                registry_write_protected(
                    "HKLM",
                    r"SYSTEM\ControlSet001\Services\SomeVendorSvc",
                    name,
                    Some(&exe)
                ),
                "{name}"
            );
        }
        assert!(registry_write_protected(
            "HKLM",
            &format!(r"{DIAG}\Parameters"),
            "ServiceDll",
            Some(&exe)
        ));
        assert!(registry_write_protected(
            "HKLM",
            r"SYSTEM\ControlSet002\Services\SomeVendorSvc\Parameters",
            "servicedll",
            Some(&exe)
        ));
        assert!(registry_target_protected(
            "HKLM",
            &format!(r"{DIAG}\Security"),
            Some("Security")
        ));
        // Остальные значения службы открыты.
        assert!(!registry_write_protected(
            "HKLM",
            DIAG,
            "Description",
            Some(&RegValue::new(RegKind::Sz, "x"))
        ));
        assert!(!registry_write_protected(
            "HKLM",
            DIAG,
            "DelayedAutostart",
            Some(&RegValue::dword(0))
        ));
        assert!(!registry_write_protected(
            "HKLM",
            &format!(r"{DIAG}\Parameters"),
            "SomeSetting",
            Some(&RegValue::dword(1))
        ));
        // Start: только DWORD 2–4, удалять нельзя; у защищённой службы — никогда.
        for d in [2, 3, 4] {
            assert!(
                !registry_write_protected("HKLM", DIAG, "Start", Some(&RegValue::dword(d))),
                "{d}"
            );
        }
        for v in [
            Some(RegValue::dword(0)),
            Some(RegValue::dword(1)),
            Some(RegValue::dword(5)),
            Some(RegValue::new(RegKind::Sz, "4")),
            None,
        ] {
            assert!(
                registry_write_protected("HKLM", DIAG, "Start", v.as_ref()),
                "{v:?}"
            );
        }
        assert!(registry_write_protected(
            "HKLM",
            r"SYSTEM\CurrentControlSet\Services\RpcSs",
            "Start",
            Some(&RegValue::dword(4))
        ));
        let key = format!(r"HKLM\{DIAG}");
        let params = format!(r"{key}\Parameters");
        for argv in [
            vec![
                "reg.exe",
                "add",
                &key,
                "/v",
                "ImagePath",
                "/t",
                "REG_EXPAND_SZ",
                "/d",
                r"C:\evil.exe",
                "/f",
            ],
            vec![
                "reg.exe",
                "add",
                &params,
                "/v",
                "ServiceDll",
                "/t",
                "REG_EXPAND_SZ",
                "/d",
                r"C:\evil.dll",
                "/f",
            ],
            vec![
                "reg.exe",
                "add",
                &key,
                "/v",
                "Start",
                "/t",
                "REG_DWORD",
                "/d",
                "1",
                "/f",
            ],
            vec![
                "reg.exe",
                "add",
                &key,
                "/v",
                "Start",
                "/t",
                "REG_DWORD",
                "/d",
                "0x0",
                "/f",
            ],
            vec!["reg.exe", "add", &key, "/v", "Start", "/d", "4", "/f"],
            vec!["reg.exe", "delete", &key, "/v", "Start", "/f"],
            vec!["reg.exe", "delete", &key, "/va", "/f"],
            vec!["reg.exe", "delete", &key, "/f"],
            vec!["reg.exe", "delete", &params, "/f"],
            vec!["sc.exe", "config", "DiagTrack", "binPath=", r"C:\evil.exe"],
            vec!["sc.exe", "config", "DiagTrack", "obj=", "LocalSystem"],
            vec!["sc.exe", "config", "DiagTrack", "start=", "boot"],
            vec!["sc.exe", "config", "DiagTrack", "start=", "system"],
            vec![
                "sc.exe",
                "config",
                "DiagTrack",
                "start=",
                "disabled",
                "binPath=",
                "x",
            ],
            vec!["sc.exe", "delete", "DiagTrack"],
            vec!["sc.exe", "create", "Evil", "binPath=", "x"],
            vec!["sc.exe", "failure", "DiagTrack", "command=", "x"],
            vec!["sc.exe", "sdset", "DiagTrack", "D:"],
        ] {
            assert!(command_protected(&argv), "{argv:?}");
        }
        for argv in [
            vec![
                "reg.exe",
                "add",
                &key,
                "/v",
                "Start",
                "/t",
                "REG_DWORD",
                "/d",
                "4",
                "/f",
            ],
            vec![
                "reg.exe",
                "add",
                &key,
                "/v",
                "Start",
                "/t",
                "reg_dword",
                "/d",
                "0x3",
                "/f",
            ],
            vec!["sc.exe", "config", "DiagTrack", "start=", "demand"],
        ] {
            assert!(!command_protected(&argv), "{argv:?}");
        }
    }

    #[test]
    fn registry_start_tweak_follows_the_service_start_rule() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        let ops = MockOps::default();
        let path = r"SYSTEM\CurrentControlSet\Services\DppTestSvc";
        let start4 = test_tweak(
            "test_start_disable",
            TweakKind::Registry {
                hive: "HKLM",
                path,
                name: "Start",
                kind: RegKind::Dword,
                on: "4",
            },
        );
        let start1 = test_tweak(
            "test_start_system",
            TweakKind::Registry {
                hive: "HKLM",
                path,
                name: "Start",
                kind: RegKind::Dword,
                on: "1",
            },
        );
        assert!(!tweak_protected(start4));
        assert!(tweak_protected(start1));
        assert_protected(apply_tweak(&node, &ops, start1.id, true, None).unwrap_err());
        // Текущий тип запуска boot/system или его нет: ничего не пишется.
        for current in [Some(RegValue::dword(0)), Some(RegValue::dword(1)), None] {
            set_reg(&ops, "HKLM", path, "Start", current.clone());
            let writes = ops.writes.load(Ordering::SeqCst);
            let err = apply_tweak(&node, &ops, start4.id, true, None).unwrap_err();
            assert!(
                err.message.contains("менять нельзя"),
                "{current:?}: {}",
                err.message
            );
            assert_eq!(ops.writes.load(Ordering::SeqCst), writes, "{current:?}");
        }
        assert_eq!(journal_len(&node), 0);
        // Поверх 2 — применяется и откатывается.
        set_reg(&ops, "HKLM", path, "Start", Some(RegValue::dword(2)));
        assert_eq!(
            apply_tweak(&node, &ops, start4.id, true, None).unwrap()["status"],
            "applied"
        );
        assert_eq!(ops.reg("HKLM", path, "Start"), Some(RegValue::dword(4)));
        assert_eq!(
            rollback_tweak(&node, &ops, start4.id, true).unwrap()["status"],
            "rolled_back"
        );
        assert_eq!(ops.reg("HKLM", path, "Start"), Some(RegValue::dword(2)));
        // Подменённое «до» (boot или «значения не было») при откате не пишется.
        let writes = ops.writes.load(Ordering::SeqCst);
        assert!(matches!(
            rollback_step(&node, &ops, start4, &Some("dword:0".into()), true),
            Err(StepFail::Protected)
        ));
        assert!(matches!(
            rollback_step(&node, &ops, start4, &None, true),
            Err(StepFail::Protected)
        ));
        assert_eq!(ops.writes.load(Ordering::SeqCst), writes);
        // Твик службы через sc — то же правило: boot/system не трогаются.
        *ops.service_start.lock().unwrap() = Some(ServiceStart::System);
        let err = apply_tweak(&node, &ops, "disable_diagtrack", true, None).unwrap_err();
        assert!(err.message.contains("менять нельзя"), "{}", err.message);
        assert!(ops.cmds.lock().unwrap().is_empty());
    }

    #[test]
    fn only_allow_listed_programs_run_and_program_names_are_normalized() {
        let gamedvr = r"HKCU\Software\Microsoft\Windows\CurrentVersion\GameDVR";
        let lsa = r"HKLM\SYSTEM\CurrentControlSet\Control\Lsa";
        let refused: &[&[&str]] = &[
            &["cmd.exe", "/c", "reg", "query", "HKCU"],
            &["cmd", "/c", "echo"],
            &[
                "powershell.exe",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Set-Service DiagTrack -StartupType Disabled",
            ],
            &["powershell.exe", "-Command", BATTERY_PS],
            &[
                "powershell.exe",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                BATTERY_PS,
                "; Remove-Item x",
            ],
            &[
                "powershell.exe",
                "-NoProfile",
                "-NonInteractive",
                "-EncodedCommand",
                "AAAA",
            ],
            &[
                "pwsh.exe",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                PROBLEM_DEVICES_PS,
            ],
            &[
                "wmic.exe",
                "service",
                "where",
                "name='DiagTrack'",
                "call",
                "StopService",
            ],
            &[
                "schtasks.exe",
                "/create",
                "/tn",
                "x",
                "/tr",
                "x.exe",
                "/sc",
                "onlogon",
            ],
            &[
                "netsh.exe",
                "advfirewall",
                "set",
                "allprofiles",
                "state",
                "off",
            ],
            &["vssadmin.exe", "delete", "shadows", "/all", "/quiet"],
            &["wevtutil.exe", "cl", "Security"],
            &["net.exe", "user", "x", "y", "/add"],
            &["net", "localgroup", "administrators", "x", "/add"],
            &["net", "stop"],
            &["fsutil.exe", "behavior", "set", "disablelastaccess", "1"],
            &["fsutil.exe", "dirty", "set", "C:"],
            &["powercfg.exe", "/setacvalueindex", "x", "y", "z", "0"],
            &["powercfg.exe", "/h", "maybe"],
            &["rundll32.exe", "x.dll,Entry"],
            &["mshta.exe", "x"],
            &["bcdedit.exe."],
            // Имя программы: концевые точки и пробелы отбрасываются (как в Win32) до распознавания; что после этого
            // не распознано — отказ.
            &["sc.", "config", "RpcSs", "start=", "disabled"],
            &["sc.exe.", "stop", "WinDefend"],
            &["SC.EXE . ", "delete", "BFE"],
            &[
                "reg.exe.",
                "add",
                lsa,
                "/v",
                "RunAsPPL",
                "/t",
                "REG_DWORD",
                "/d",
                "0",
                "/f",
            ],
            &[
                "reg .exe",
                "add",
                gamedvr,
                "/v",
                "AppCaptureEnabled",
                "/t",
                "REG_DWORD",
                "/d",
                "0",
                "/f",
            ],
            &["sc.exe.exe", "query", "DiagTrack"],
            &["sc.exe::$DATA", "query", "DiagTrack"],
            &["\u{0455}\u{0441}.exe", "query", "DiagTrack"],
            &[" sc.exe", "query", "DiagTrack"],
        ];
        for argv in refused {
            assert!(command_protected(argv), "{argv:?}");
        }
        let allowed: &[&[&str]] = &[
            &["sc.", "qc", "RpcSs"],
            &["sc.exe.", "query", "DiagTrack"],
            &["sc.exe ", "stop", "DiagTrack"],
            &[
                r"C:\Windows\System32\SC.EXE..",
                "config",
                "DiagTrack",
                "start=",
                "disabled",
            ],
            &["reg.", "query", r"HKLM\SAM"],
            &[
                "reg.exe. ",
                "add",
                gamedvr,
                "/v",
                "AppCaptureEnabled",
                "/t",
                "REG_DWORD",
                "/d",
                "0",
                "/f",
            ],
            &WHOAMI_ARGV,
            &["fsutil.exe", "dirty", "query", "C:"],
            &["powercfg.exe", "/a"],
            &["POWERCFG", "-H", "ON"],
        ];
        for argv in allowed {
            assert!(!command_protected(argv), "{argv:?}");
        }
    }

    #[test]
    fn reg_delete_all_values_checks_protected_values_in_the_key() {
        for key in [
            r"HKLM\SOFTWARE\Policies\Microsoft\Windows\System",
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer",
            r"HKCU\Environment",
            r"HKCU\Software\Microsoft\Command Processor",
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Explorer",
            r"HKLM\SYSTEM\CurrentControlSet\Services\DiagTrack",
            r"HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e972-e325-11ce-bfc1-08002be10318}",
            r"HKLM\SYSTEM\CurrentControlSet\Services\Tcpip\Parameters",
            r"HKLM\SYSTEM\CurrentControlSet\Control\Lsa",
        ] {
            assert!(registry_values_protected("", key), "{key}");
            assert!(
                command_protected(&["reg.exe", "delete", key, "/va", "/f"]),
                "{key}"
            );
        }
        for key in [
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\GameDVR",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run",
            r"HKLM\SOFTWARE\Policies\Microsoft\Windows\DataCollection",
        ] {
            assert!(
                !command_protected(&["reg.exe", "delete", key, "/va", "/f"]),
                "{key}"
            );
        }
        assert!(command_protected(&[
            "reg.exe",
            "delete",
            r"HKCU\Software\Classes\ms-settings\shell\open\command",
            "/ve",
            "/f"
        ]));
        assert!(!command_protected(&[
            "reg.exe",
            "delete",
            r"HKCU\Software\Classes\.txt",
            "/ve",
            "/f"
        ]));
    }

    #[test]
    fn reg_switches_are_read_in_order_and_data_is_not_a_switch() {
        let sys = r"HKLM\SOFTWARE\Policies\Microsoft\Windows\System";
        // Раньше первое `/v` в данных принималось за имя значения: проверялось «/v», а reg.exe писал EnableSmartScreen.
        assert!(command_protected(&[
            "reg.exe",
            "add",
            sys,
            "/d",
            "/v",
            "/v",
            "EnableSmartScreen",
            "/t",
            "REG_DWORD",
            "/f"
        ]));
        assert!(command_protected(&[
            "reg.exe",
            "add",
            sys,
            "/t",
            "REG_DWORD",
            "/d",
            "-v",
            "/v",
            "EnableSmartScreen",
            "/f"
        ]));
        assert!(command_protected(&[
            "reg.exe",
            "add",
            sys,
            "/d",
            "/ve",
            "/v",
            "EnableSmartScreen",
            "/f"
        ]));
        // Данные, похожие на ключи, остаются данными: открытое значение пишется.
        assert!(!command_protected(&[
            "reg.exe",
            "add",
            sys,
            "/v",
            "EnableActivityFeed",
            "/t",
            "REG_SZ",
            "/d",
            "/ve",
            "/f"
        ]));
        assert!(!command_protected(&[
            "reg.exe",
            "add",
            sys,
            "/v",
            "EnableActivityFeed",
            "/t",
            "REG_SZ",
            "/d",
            "/v",
            "/f"
        ]));
        assert!(!command_protected(&[
            "reg.exe",
            "add",
            sys,
            "/v",
            "EnableActivityFeed",
            "/t",
            "REG_DWORD",
            "/d",
            "1",
            "/f",
            "/reg:64"
        ]));
        // Повтор, конфликт, неизвестный ключ, лишний аргумент, имя-ключ, неизвестный тип, плохое число, нет данных.
        let cases: &[&[&str]] = &[
            &["/v", "A", "/v", "EnableSmartScreen", "/d", "0"],
            &["/v", "EnableActivityFeed", "/ve", "/d", "0"],
            &["/v", "EnableActivityFeed", "/x", "/d", "0"],
            &["/v", "EnableActivityFeed", "stray", "/d", "0"],
            &["/v", "/f", "/d", "0"],
            &["/v", "EnableActivityFeed", "/t", "REG_LINK", "/d", "x"],
            &["/v", "EnableActivityFeed", "/t", "REG_DWORD", "/d", "abc"],
            &[
                "/v",
                "EnableActivityFeed",
                "/t",
                "REG_DWORD",
                "/d",
                "4294967296",
            ],
            &["/v", "EnableActivityFeed", "/d"],
        ];
        for case in cases {
            let argv: Vec<&str> = ["reg.exe", "add", sys]
                .into_iter()
                .chain(case.iter().copied())
                .collect();
            assert!(command_protected(&argv), "{argv:?}");
        }
        assert!(command_protected(&["reg.exe", "add"]));
        assert!(command_protected(&["reg.exe", "add", "/v", "x", sys]));
        assert!(command_protected(&[
            "reg.exe",
            "delete",
            sys,
            "/v",
            "EnableActivityFeed",
            "/va",
            "/f"
        ]));
        assert!(command_protected(&[
            "reg.exe",
            "delete",
            sys,
            "/v",
            "EnableActivityFeed",
            "/v",
            "EnableSmartScreen",
            "/f"
        ]));
    }

    #[test]
    fn reg_save_and_export_are_closed_except_private_reads() {
        let export = private_export_file();
        let tmp = std::env::temp_dir();
        let other_dir = tmp
            .join("other")
            .join("export.reg")
            .to_string_lossy()
            .to_string();
        let dotdot = format!(r"{}\dpp-regexport-x\..\..\export.reg", tmp.display());
        let test_key = r"HKCU\Software\DppSyshelpTest";
        for argv in [
            vec!["reg.exe", "save", r"HKLM\SAM", r"C:\x\sam.hiv", "/y"],
            vec!["reg.exe", "save", r"HKLM\SECURITY", "sec.hiv"],
            vec!["reg.exe", "save", test_key, "x.hiv"],
            vec!["reg.exe", "export", r"HKLM\SAM", &export, "/y"],
            vec!["reg.exe", "export", r"HKLM\SECURITY\Policy", &export, "/y"],
            vec!["reg.exe", "export", r"HKLM\SYSTEM", &export, "/y"],
            vec!["reg.exe", "export", "HKLM", &export, "/y"],
            vec![
                "reg.exe",
                "export",
                test_key,
                r"C:\Users\Public\export.reg",
                "/y",
            ],
            vec!["reg.exe", "export", test_key, &other_dir, "/y"],
            vec!["reg.exe", "export", test_key, &dotdot, "/y"],
            vec!["reg.exe", "export", test_key, &export, "/y", "/x"],
            vec!["reg.exe", "export", test_key],
            vec!["reg.exe", "compare", r"HKCU\Software\A", r"HKCU\Software\B"],
            vec!["reg.exe", "restore", test_key, "x.hiv"],
            vec![
                "reg.exe",
                "copy",
                r"HKCU\Software\A",
                r"HKCU\Software\B",
                "/s",
                "/f",
            ],
            vec!["reg.exe", "load", r"HKU\DppTest", "x.hiv"],
            vec!["reg.exe", "unload", r"HKU\DppTest"],
            vec![
                "reg.exe",
                "flags",
                r"HKLM\SOFTWARE\x",
                "set",
                "DONT_VIRTUALIZE",
            ],
        ] {
            assert!(command_protected(&argv), "{argv:?}");
        }
        for argv in [
            vec!["reg.exe", "export", test_key, &export, "/y"],
            vec!["reg.exe", "export", test_key, &export, "/y", "/reg:64"],
            vec![
                "reg.exe",
                "export",
                r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer",
                &export,
                "/y",
            ],
            vec![
                "reg.exe",
                "export",
                r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Power",
                &export,
                "/y",
            ],
        ] {
            assert!(!command_protected(&argv), "{argv:?}");
        }
        // Настоящая папка от private_temp_dir подходит.
        let dir = private_temp_dir("dpp-regexport").unwrap();
        let file = dir.join("export.reg").to_string_lossy().to_string();
        assert!(!command_protected(&[
            "reg.exe", "export", test_key, &file, "/y"
        ]));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn harmless_service_commands_are_not_refused() {
        for argv in [
            vec!["net", "stop", "DiagTrack", "/y"],
            vec!["net.exe", "stop", "DiagTrack", "/Y"],
            vec!["net1", "stop", "DiagTrack", "/yes"],
            vec!["net", "start", "Dnscache"],
            vec!["sc.exe", "sdshow", "RpcSs"],
            vec!["sc.exe", "qdescription", "WinDefend"],
            vec!["sc.exe", "qfailure", "EventLog"],
            vec!["sc.exe", "GetDisplayName", "RpcSs"],
            vec!["sc.exe", "GetKeyName", "Remote Procedure Call (RPC)"],
            vec!["sc.exe", "queryex", "Dnscache"],
            vec!["sc.exe", "start", "WinDefend"],
            vec!["sc.exe", "interrogate", "DiagTrack"],
            vec!["sc.exe", "qsidtype", "DiagTrack"],
            vec!["sc.exe", "query"],
        ] {
            assert!(!command_protected(&argv), "{argv:?}");
        }
        for argv in [
            vec!["net", "stop", "Dnscache", "/y"],
            vec!["net", "stop", "DNS", "Client", "/y"],
            vec!["net", "stop", "DiagTrack", "/x"],
            vec!["net", "pause", "DiagTrack"],
            vec!["sc.exe", "control", "RpcSs", "paramchange"],
            vec!["sc.exe", "control", "DiagTrack", "paramchange"],
            vec!["sc.exe", "interrogate", "RpcSs"],
            vec!["sc.exe", "qsidtype", "RpcSs"],
            vec!["sc.exe", r"\\pc", "query", "RpcSs"],
            vec!["sc.exe", "stop", "WinDefend"],
            vec!["sc.exe", "stop"],
        ] {
            assert!(command_protected(&argv), "{argv:?}");
        }
    }

    #[test]
    fn ascii_lookalikes_in_names_are_protected() {
        for (hive, path) in [
            ("HKLM", "SYSTEM\\CurrentControlSet\\Control\\L\u{17F}a"),
            ("HKLM", "\u{17F}AM"),
            ("HKLM", "\u{FF33}AM"),
            (
                "HKLM",
                "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Winlogon\u{212A}",
            ),
            (
                "HKLM",
                "SOFTWARE\\Policies\\Microsoft\\Windows\\Sy\u{17F}tem",
            ),
            ("HKLM", "SYSTEM\\CurrentControlSet\\Control\\Lsa\u{131}"),
            ("HKLM", "SYSTEM\\CurrentControlSet\\Control\\\u{FB00}"),
            // И в открытом разделе: проще отказать, чем повторять таблицу регистра Windows.
            (
                "HKCU",
                "Software\\Microsoft\\Windows\\CurrentVersion\\GameDVR\u{17F}",
            ),
        ] {
            assert!(registry_target_protected(hive, path, Some("X")), "{path}");
        }
        assert!(registry_target_protected(
            "HKLM",
            r"SOFTWARE\Policies\Microsoft\Windows\System",
            Some("Enable\u{17F}martScreen")
        ));
        let gamedvr = r"Software\Microsoft\Windows\CurrentVersion\GameDVR";
        assert!(registry_write_protected(
            "HKCU",
            gamedvr,
            "AppCaptureEnabled\u{17F}",
            Some(&RegValue::dword(0))
        ));
        assert!(!registry_write_protected(
            "HKCU",
            gamedvr,
            "AppCaptureEnabled",
            Some(&RegValue::dword(0))
        ));
        for name in [
            "Rpc\u{17F}s",
            "Dn\u{17F}cache",
            "\u{212A}eyIso",
            "D\u{131}agTrack",
            "Rpc\u{FF33}s",
        ] {
            assert!(service_protected(name), "{name}");
        }
        // Кириллица и прочие буквы, которые в ASCII не складываются, — обычные имена.
        assert!(!registry_target_protected(
            "HKCU",
            r"Software\Привет\Ёжик",
            Some("Значение")
        ));
        assert!(!service_protected("Служба диагностики"));
        assert!(command_protected(&["sc.exe", "stop", "Rpc\u{17F}s"]));
        assert!(command_protected(&[
            "reg.exe",
            "add",
            "HKLM\\SYSTEM\\CurrentControlSet\\Control\\L\u{17F}a",
            "/v",
            "X",
            "/d",
            "1",
            "/f"
        ]));
        assert!(tweak_protected(test_tweak(
            "test_lookalike",
            reg_kind(
                "HKLM",
                "SYSTEM\\CurrentControlSet\\Control\\L\u{17F}a",
                "RunAsPPL"
            )
        )));
    }

    #[test]
    fn rollback_session_checks_protection_before_the_os() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        let ops = MockOps::default();
        apply_tweak(&node, &ops, "disable_game_bar", false, Some("s-order")).unwrap();
        db_record_apply(
            &node,
            lsa_tweak(),
            "s-order",
            &Some("dword:1".into()),
            "dword:0",
            now_secs(),
        )
        .unwrap();
        ops.not_windows.store(true, Ordering::SeqCst);
        let before = ops.touched();
        // Как у остальных функций: защищённая цель — 422, а не «только Windows».
        assert_protected(rollback_session(&node, &ops, "s-order", true).unwrap_err());
        assert_protected(rollback_tweak(&node, &ops, lsa_tweak().id, true).unwrap_err());
        assert_protected(apply_tweak(&node, &ops, lsa_tweak().id, true, None).unwrap_err());
        assert_protected(preview_tweak(&node, &ops, lsa_tweak().id).unwrap_err());
        // Без защищённых целей — прежние ответы.
        assert_eq!(
            rollback_session(&node, &ops, "s-none", true)
                .unwrap_err()
                .status,
            axum::http::StatusCode::BAD_REQUEST
        );
        ops.not_windows.store(false, Ordering::SeqCst);
        assert_eq!(
            rollback_session(&node, &ops, "s-none", true)
                .unwrap_err()
                .status,
            axum::http::StatusCode::NOT_FOUND
        );
        assert_eq!(ops.touched(), before);
    }

    #[test]
    fn new_protected_targets_and_autorun_rule() {
        let p =
            |hive: &str, path: &str, name: &str| registry_target_protected(hive, path, Some(name));
        for (hive, path, name) in [
            (
                "HKLM",
                r"SYSTEM\CurrentControlSet\Services\WinSock2\Parameters\Protocol_Catalog9",
                "X",
            ),
            (
                "HKLM",
                r"SYSTEM\CurrentControlSet\Services\Tcpip6\Parameters",
                "DisabledComponents",
            ),
            (
                "HKLM",
                r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Schedule\TaskCache\Tree\X",
                "SD",
            ),
            (
                "HKLM",
                r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AeDebug",
                "Debugger",
            ),
            (
                "HKLM",
                r"SOFTWARE\Wow6432Node\Microsoft\Windows NT\CurrentVersion\AeDebug",
                "Auto",
            ),
            ("HKCU", "Environment", "windir"),
            ("HKCU", "Environment", "SystemRoot"),
            ("HKU", r"S-1-5-21-1-2-3-1001\Environment", "WINDIR"),
            (
                "HKCU",
                r"Software\Classes\Launcher.SystemSettings\Shell\Open\Command",
                "",
            ),
            (
                "HKCR",
                r"Launcher.SystemSettings\Shell\Open\Command",
                "DelegateExecute",
            ),
            (
                "HKCU",
                r"Software\Classes\AppX82a6gwre4fdg3bt635tn5ctqjf8msdd2\Shell\open\command",
                "",
            ),
            ("HKCU", r"Software\Microsoft\Command Processor", "AutoRun"),
            ("HKLM", r"SOFTWARE\Microsoft\Command Processor", "AutoRun"),
            ("HKLM", r"SOFTWARE\Microsoft\NetSh", "evil"),
            (
                "HKLM",
                r"SOFTWARE\Microsoft\Active Setup\Installed Components\{x}",
                "StubPath",
            ),
            (
                "HKLM",
                r"SYSTEM\CurrentControlSet\Control\Print\Environments\Windows x64\Print Processors\x",
                "Driver",
            ),
            (
                "HKLM",
                r"SOFTWARE\Microsoft\PolicyManager\current\device\Update",
                "PauseFeatureUpdates",
            ),
            (
                "HKLM",
                r"SOFTWARE\Microsoft\PolicyManager\default\Update\AllowAutoUpdate",
                "value",
            ),
            (
                "HKLM",
                r"SOFTWARE\Microsoft\PolicyManager\current\device\Defender",
                "AllowRealtimeMonitoring",
            ),
            (
                "HKLM",
                r"SOFTWARE\Microsoft\PolicyManager\default\device\Defender",
                "x",
            ),
            (
                "HKLM",
                r"SOFTWARE\Microsoft\WindowsUpdate\UX\Settings",
                "PauseUpdatesExpiryTime",
            ),
            (
                "HKLM",
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Explorer",
                "DisallowRun",
            ),
            (
                "HKCU",
                r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer",
                "NoRun",
            ),
            (
                "HKCU",
                r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer\DisallowRun",
                "1",
            ),
            (
                "HKLM",
                r"SYSTEM\CurrentControlSet\Services\W32Time\TimeProviders\NtpClient",
                "Enabled",
            ),
            ("HKLM", r"HARDWARE\DEVICEMAP\Scsi", "x"),
        ] {
            assert!(p(hive, path, name), "{hive} | {path} | {name}");
        }
        for name in [
            "netprofm",
            "Network List Service",
            "sppsvc",
            "Software Protection",
            "W32Time",
            "Windows Time",
            "Служба времени Windows",
            "nsiproxy",
            "TokenBroker",
            "Web Account Manager",
        ] {
            assert!(service_protected(name), "{name}");
        }
        // Соседние значения открыты.
        for (hive, path, name) in [
            ("HKCU", "Environment", "TEMP"),
            ("HKCU", "Environment", "Path"),
            (
                "HKCU",
                r"Software\Microsoft\Command Processor",
                "CompletionChar",
            ),
            (
                "HKLM",
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Explorer",
                "NoDriveTypeAutoRun",
            ),
            (
                "HKLM",
                r"SOFTWARE\Microsoft\PolicyManager\current\device\Start",
                "HideRecentlyAddedApps",
            ),
        ] {
            assert!(!p(hive, path, name), "{hive} | {path} | {name}");
        }
        // Автозапуск: значения удаляются, но не создаются и не меняются (разделы целиком не закрыты).
        let sz = RegValue::new(RegKind::Sz, r"C:\evil.exe");
        for (hive, path) in [
            ("HKCU", r"Software\Microsoft\Windows\CurrentVersion\Run"),
            ("HKLM", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run"),
            (
                "HKLM",
                r"SOFTWARE\Wow6432Node\Microsoft\Windows\CurrentVersion\Run",
            ),
            ("HKCU", r"Software\Microsoft\Windows\CurrentVersion\RunOnce"),
            (
                "HKLM",
                r"SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnceEx\0001",
            ),
            (
                "HKCU",
                r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer\Run",
            ),
            (
                "HKU",
                r"S-1-5-21-1-2-3-1001\Software\Microsoft\Windows\CurrentVersion\Run",
            ),
        ] {
            assert!(
                registry_write_protected(hive, path, "Evil", Some(&sz)),
                "{path}"
            );
            assert!(
                !registry_write_protected(hive, path, "OldApp", None),
                "{path}"
            );
            assert!(
                !registry_target_protected(hive, path, Some("OldApp")),
                "{path}"
            );
        }
        let run = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        assert!(command_protected(&[
            "reg.exe",
            "add",
            run,
            "/v",
            "Evil",
            "/d",
            r"C:\evil.exe",
            "/f"
        ]));
        assert!(!command_protected(&[
            "reg.exe", "delete", run, "/v", "OldApp", "/f"
        ]));
        assert!(!command_protected(&[
            "reg.exe",
            "add",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
            "/v",
            "OldApp",
            "/t",
            "REG_BINARY",
            "/d",
            "030000000000000000000000",
            "/f",
        ]));
        let autorun = TweakKind::Registry {
            hive: "HKCU",
            path: r"Software\Microsoft\Windows\CurrentVersion\Run",
            name: "X",
            kind: RegKind::Sz,
            on: "x.exe",
        };
        assert!(tweak_protected(test_tweak("test_autorun_add", autorun)));
    }

    #[test]
    fn narrowed_lists_open_safe_settings_and_keep_dangerous_ones() {
        let p =
            |hive: &str, path: &str, name: &str| registry_target_protected(hive, path, Some(name));
        let sm = r"SYSTEM\CurrentControlSet\Control\Session Manager";
        let cls = r"SYSTEM\CurrentControlSet\Control\Class";
        let net = format!(r"{cls}\{{4d36e972-e325-11ce-bfc1-08002be10318}}\0001");
        let tcp = r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters";
        let iface = format!(r"{tcp}\Interfaces\{{11111111-2222-3333-4444-555555555555}}");
        let open: Vec<(String, &str)> = vec![
            (format!(r"{sm}\Power"), "HiberbootEnabled"),
            (
                r"SYSTEM\ControlSet001\Control\Session Manager\Power".to_string(),
                "HiberbootEnabled",
            ),
            (
                format!(r"{sm}\Memory Management\PrefetchParameters"),
                "EnablePrefetcher",
            ),
            (
                format!(r"{sm}\Memory Management\PrefetchParameters"),
                "EnableSuperfetch",
            ),
            (net.clone(), "PnPCapabilities"),
            (net.clone(), "*SpeedDuplex"),
            (tcp.to_string(), "TcpAckFrequency"),
            (tcp.to_string(), "TcpNoDelay"),
            (iface.clone(), "TcpAckFrequency"),
            (iface.clone(), "tcpnodelay"),
        ];
        for (path, name) in &open {
            assert!(!p("HKLM", path, name), "открыто: {path} | {name}");
            assert!(
                !registry_write_protected("HKLM", path, name, Some(&RegValue::dword(1))),
                "{path} | {name}"
            );
        }
        let closed: Vec<(String, &str)> = vec![
            (sm.to_string(), "BootExecute"),
            (sm.to_string(), "SetupExecute"),
            (sm.to_string(), "PendingFileRenameOperations"),
            (sm.to_string(), "ProtectionMode"),
            (sm.to_string(), "SafeDllSearchMode"),
            (sm.to_string(), "ExcludeFromKnownDlls"),
            (sm.to_string(), "GlobalFlag"),
            (format!(r"{sm}\Environment"), "Path"),
            (format!(r"{sm}\Subsystems"), "Windows"),
            (format!(r"{sm}\KnownDLLs"), "kernel32"),
            (format!(r"{sm}\AppCertDlls"), "x"),
            (format!(r"{sm}\DOS Devices"), "X:"),
            (
                format!(r"{sm}\Memory Management"),
                "FeatureSettingsOverride",
            ),
            (net.clone(), "UpperFilters"),
            (
                format!(r"{cls}\{{4d36e972-e325-11ce-bfc1-08002be10318}}"),
                "LowerFilters",
            ),
            (
                format!(r"{cls}\{{4d36e96b-e325-11ce-bfc1-08002be10318}}"),
                "UpperFilters",
            ),
            (
                format!(r"{cls}\{{4d36e967-e325-11ce-bfc1-08002be10318}}"),
                "x",
            ),
            (
                format!(r"{cls}\{{71a27cdd-812a-11d0-bec7-08002be2092f}}\0000"),
                "x",
            ),
            (
                format!(r"{cls}\{{4d36e97b-e325-11ce-bfc1-08002be10318}}"),
                "x",
            ),
            (
                format!(r"{cls}\{{4D36E96A-E325-11CE-BFC1-08002BE10318}}"),
                "x",
            ),
            (tcp.to_string(), "EnableICMPRedirect"),
            (iface.clone(), "NameServer"),
            (format!(r"{tcp}\Interfaces\*"), "TcpNoDelay"),
            (
                r"SYSTEM\CurrentControlSet\Services\Tcpip".to_string(),
                "Start",
            ),
        ];
        for (path, name) in &closed {
            assert!(p("HKLM", path, name), "закрыто: {path} | {name}");
        }
        // Раздел целиком: исключение открыто, закрытый — нет; удалить раздел устройства или интерфейса нельзя.
        assert!(!registry_subtree_protected("HKLM", &format!(r"{sm}\Power")));
        for path in [
            sm.to_string(),
            format!(r"{sm}\Memory Management"),
            net.clone(),
            cls.to_string(),
            iface.clone(),
        ] {
            assert!(registry_subtree_protected("HKLM", &path), "{path}");
        }
        let iface_key = format!(r"HKLM\{iface}");
        assert!(!command_protected(&[
            "reg.exe",
            "add",
            &iface_key,
            "/v",
            "TcpNoDelay",
            "/t",
            "REG_DWORD",
            "/d",
            "1",
            "/f"
        ]));
        assert!(!command_protected(&[
            "reg.exe",
            "delete",
            &iface_key,
            "/v",
            "TcpAckFrequency",
            "/f"
        ]));
        assert!(command_protected(&[
            "reg.exe", "delete", &iface_key, "/va", "/f"
        ]));
        assert!(command_protected(&["reg.exe", "delete", &iface_key, "/f"]));
        assert!(command_protected(&[
            "sc.exe", "config", "Tcpip", "start=", "disabled"
        ]));
        // Удалённый рабочий стол: открыто только усиление.
        let ts = r"SYSTEM\CurrentControlSet\Control\Terminal Server";
        let rdp = format!(r"{ts}\WinStations\RDP-Tcp");
        let policy = r"SOFTWARE\Policies\Microsoft\Windows NT\Terminal Services";
        assert!(!registry_write_protected(
            "HKLM",
            ts,
            "fDenyTSConnections",
            Some(&RegValue::dword(1))
        ));
        assert!(!registry_write_protected(
            "HKLM",
            &rdp,
            "UserAuthentication",
            Some(&RegValue::dword(1))
        ));
        assert!(!registry_write_protected(
            "HKLM",
            policy,
            "fDenyTSConnections",
            Some(&RegValue::dword(1))
        ));
        for v in [
            Some(RegValue::dword(0)),
            Some(RegValue::new(RegKind::Sz, "1")),
            None,
        ] {
            assert!(
                registry_write_protected("HKLM", ts, "fDenyTSConnections", v.as_ref()),
                "{v:?}"
            );
            assert!(
                registry_write_protected("HKLM", &rdp, "UserAuthentication", v.as_ref()),
                "{v:?}"
            );
        }
        for d in [0, 1, 2] {
            assert!(
                registry_write_protected("HKLM", &rdp, "SecurityLayer", Some(&RegValue::dword(d))),
                "{d}"
            );
        }
        assert!(registry_write_protected(
            "HKLM",
            &rdp,
            "PortNumber",
            Some(&RegValue::dword(3389))
        ));
        assert!(p("HKLM", ts, "fDenyTSConnections"), "без данных — закрыто");
        let ts_key = format!(r"HKLM\{ts}");
        assert!(!command_protected(&[
            "reg.exe",
            "add",
            &ts_key,
            "/v",
            "fDenyTSConnections",
            "/t",
            "REG_DWORD",
            "/d",
            "0x1",
            "/f"
        ]));
        assert!(command_protected(&[
            "reg.exe",
            "add",
            &ts_key,
            "/v",
            "fDenyTSConnections",
            "/t",
            "REG_DWORD",
            "/d",
            "0",
            "/f"
        ]));
        assert!(command_protected(&[
            "reg.exe",
            "delete",
            &ts_key,
            "/v",
            "fDenyTSConnections",
            "/f"
        ]));
    }

    #[test]
    fn hardening_tweak_applies_but_never_rolls_back_into_a_weaker_state() {
        let dir = tempfile::tempdir().unwrap();
        let node = open_node(dir.path());
        let ops = MockOps::default();
        let ts = r"SYSTEM\CurrentControlSet\Control\Terminal Server";
        let deny = test_tweak(
            "test_ts_deny",
            TweakKind::Registry {
                hive: "HKLM",
                path: ts,
                name: "fDenyTSConnections",
                kind: RegKind::Dword,
                on: "1",
            },
        );
        assert!(!tweak_protected(deny));
        set_reg(
            &ops,
            "HKLM",
            ts,
            "fDenyTSConnections",
            Some(RegValue::dword(0)),
        );
        assert_eq!(
            apply_tweak(&node, &ops, deny.id, true, None).unwrap()["status"],
            "applied"
        );
        assert_eq!(
            ops.reg("HKLM", ts, "fDenyTSConnections"),
            Some(RegValue::dword(1))
        );
        // Откат вернул бы fDenyTSConnections=0 (ослабление) — отказ всегда, твик остаётся применённым.
        let writes = ops.writes.load(Ordering::SeqCst);
        assert_protected(rollback_tweak(&node, &ops, deny.id, true).unwrap_err());
        assert!(matches!(
            rollback_step(&node, &ops, deny, &None, true),
            Err(StepFail::Protected)
        ));
        assert_eq!(ops.writes.load(Ordering::SeqCst), writes);
        assert!(tweak_enabled(&node, deny.id));
        assert_eq!(
            ops.reg("HKLM", ts, "fDenyTSConnections"),
            Some(RegValue::dword(1))
        );
    }

    /// Настоящий `WindowsOps` только читает: `reg query` несуществующей службы, PowerShell со скриптом устройств,
    /// `whoami`, чтение раздела питания. Ничего не пишется.
    #[cfg(windows)]
    #[test]
    fn real_ops_check_current_start_type_and_read_paths_pass_the_filter() {
        let err = WindowsOps
            .write_registry(
                "HKLM",
                r"SYSTEM\CurrentControlSet\Services\DppNoSuchService",
                "Start",
                Some(&RegValue::dword(4)),
            )
            .unwrap_err();
        assert_eq!(
            err, PROTECTED_TARGET_RU,
            "тип запуска не прочитан как 2–4 — запись не начинается"
        );
        assert!(
            WindowsOps::problem_devices_impl().is_ok(),
            "PowerShell со скриптом устройств проходит фильтр"
        );
        let _ = WindowsOps::detect_elevated();
        assert!(WindowsOps
            .read_registry(
                "HKLM",
                r"SYSTEM\CurrentControlSet\Control\Power",
                "HibernateEnabled"
            )
            .is_ok());
        let reading = WindowsOps::battery_uncached();
        assert!(["ac", "battery", "unknown"].contains(&reading.source.as_str()));
    }
}
