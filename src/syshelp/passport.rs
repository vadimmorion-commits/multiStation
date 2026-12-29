//! «Паспорт» компьютера: что это за машина, поддерживается ли её Windows и что ей подходит.
//!
//! Только чтение, без прав администратора: один скрипт PowerShell и режимы экрана. Признак, который прочитать не
//! удалось, остаётся `None` («не удалось узнать») и ничего не запрещает и не предлагает: программа не угадывает.

use chrono::{Datelike, NaiveDate};
use serde_json::{json, Value};

/// Только одинарные кавычки: двойные при передаче через `-Command` теряются.
pub(super) const PASSPORT_PS: &str = r#"[Console]::OutputEncoding=[Text.Encoding]::UTF8
$r = @{}
try { $os = Get-CimInstance Win32_OperatingSystem -ErrorAction Stop; $r.build = [int]$os.BuildNumber; $r.product_type = [int]$os.ProductType; $r.boot = [int64]([DateTimeOffset]$os.LastBootUpTime).ToUnixTimeSeconds(); if ($os.TotalVisibleMemorySize) { $r.memory_used = [int](100 - 100 * $os.FreePhysicalMemory / $os.TotalVisibleMemorySize) } } catch {}
try { $r.edition = [string](Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion' -ErrorAction Stop).EditionID } catch {}
try { $cs = Get-CimInstance Win32_ComputerSystem -ErrorAction Stop; $r.domain = [bool]$cs.PartOfDomain; $r.system_type = [int]$cs.PCSystemType; $r.ram = [int64]$cs.TotalPhysicalMemory; $r.maker = [string]$cs.Manufacturer; $r.model = [string]$cs.Model } catch {}
try { $r.chassis = @((Get-CimInstance Win32_SystemEnclosure -ErrorAction Stop).ChassisTypes | ForEach-Object { [int]$_ }) } catch {}
try { $r.batteries = @(Get-CimInstance Win32_Battery -ErrorAction Stop).Count } catch {}
try { $m = @(Get-CimInstance Win32_PhysicalMemory -ErrorAction Stop); $r.ram_rated = [int](($m | Measure-Object Speed -Minimum).Minimum); $r.ram_speed = [int](($m | Measure-Object ConfiguredClockSpeed -Minimum).Minimum) } catch {}
try { $r.cores = [int]((Get-CimInstance Win32_Processor -Property NumberOfCores -ErrorAction Stop | Measure-Object NumberOfCores -Sum).Sum) } catch {}
try { $d = Get-CimInstance Win32_LogicalDisk -Filter ('DeviceID=''' + $env:SystemDrive + '''') -ErrorAction Stop; $r.disk_total = [int64]$d.Size; $r.disk_free = [int64]$d.FreeSpace } catch {}
try { $n = (Get-Partition -DriveLetter $env:SystemDrive.Substring(0,1) -ErrorAction Stop).DiskNumber; $r.media = [string](Get-PhysicalDisk -ErrorAction Stop | Where-Object { $_.DeviceId -eq [string]$n }).MediaType } catch {}
try { $r.entra = [bool](Test-Path 'HKLM:\SYSTEM\CurrentControlSet\Control\CloudDomainJoin\JoinInfo\*') } catch {}
try { $r.work_account = [bool](Test-Path 'HKCU:\Software\Microsoft\Windows NT\CurrentVersion\WorkplaceJoin\JoinInfo\*') } catch {}
try { $r.mdm = [bool](@(Get-ChildItem 'HKLM:\SOFTWARE\Microsoft\Enrollments' -ErrorAction Stop | Where-Object { $_.GetValue('DiscoveryServiceFullURL') }).Count) } catch {}
ConvertTo-Json -Compress $r"#;

const GIB: f64 = (1u64 << 30) as f64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Disk {
    Ssd,
    Hdd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edition {
    Home,
    Pro,
    Enterprise,
    Education,
    /// LTSC и IoT: свои сроки поддержки.
    Ltsc,
    Server,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Passport {
    pub build: Option<u32>,
    pub edition_id: Option<String>,
    /// `ProductType` 2 и 3 — контроллер домена и сервер.
    pub server: Option<bool>,
    pub domain: Option<bool>,
    /// Компьютер присоединён к Microsoft Entra ID (Azure AD).
    pub entra: Option<bool>,
    /// Компьютером управляет организация (MDM).
    pub mdm: Option<bool>,
    /// Добавлена рабочая или учебная учётная запись. Это не присоединение: ничего не запрещает.
    pub work_account: Option<bool>,
    pub laptop: Option<bool>,
    pub ram_bytes: Option<u64>,
    /// Паспортная и настроенная скорость памяти, МТ/с.
    pub ram_rated: Option<u32>,
    pub ram_speed: Option<u32>,
    pub memory_used_percent: Option<u32>,
    pub cores: Option<u32>,
    pub system_disk: Option<Disk>,
    pub disk_total: Option<u64>,
    pub disk_free: Option<u64>,
    pub refresh_hz: Option<u32>,
    pub refresh_max_hz: Option<u32>,
    pub virtual_machine: Option<bool>,
    /// Когда компьютер включали в последний раз (секунды Unix).
    pub boot: Option<i64>,
}

/// Разбор ответа [`PASSPORT_PS`]. Чего в ответе нет — `None`.
pub(super) fn parse(v: &Value) -> Passport {
    let int = |key: &str| v.get(key).and_then(Value::as_u64);
    let positive = |key: &str| int(key).filter(|n| *n > 0);
    let flag = |key: &str| v.get(key).and_then(Value::as_bool);
    let text = |key: &str| {
        v.get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let chassis: Vec<u64> = match v.get("chassis") {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_u64).collect(),
        Some(n) => n.as_u64().into_iter().collect(),
        None => Vec::new(),
    };
    let system_type = positive("system_type");
    let portable = chassis
        .iter()
        .any(|c| matches!(c, 8 | 9 | 10 | 11 | 14 | 30 | 31 | 32));
    // Батарея бывает и у источника бесперебойного питания: такой ПК считаем ноутбуком — ошибка в эту сторону
    // только прячет отключение гибернации.
    let laptop = if system_type == Some(2) || portable || positive("batteries").is_some() {
        Some(true)
    } else if system_type.is_some() || !chassis.is_empty() {
        Some(false)
    } else {
        None
    };
    let model = [text("maker"), text("model")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let virtual_machine = (!model.is_empty()).then(|| {
        [
            "virtual machine",
            "virtualbox",
            "vmware",
            "qemu",
            "kvm",
            "innotek",
            "parallels",
            "xen",
        ]
        .iter()
        .any(|mark| model.contains(mark))
    });
    Passport {
        build: positive("build").and_then(|b| u32::try_from(b).ok()),
        edition_id: text("edition").map(str::to_string),
        server: positive("product_type").map(|t| t != 1),
        domain: flag("domain"),
        entra: flag("entra"),
        mdm: flag("mdm"),
        work_account: flag("work_account"),
        laptop,
        ram_bytes: positive("ram"),
        ram_rated: positive("ram_rated").and_then(|n| u32::try_from(n).ok()),
        ram_speed: positive("ram_speed").and_then(|n| u32::try_from(n).ok()),
        memory_used_percent: int("memory_used").filter(|n| *n <= 100).map(|n| n as u32),
        cores: positive("cores").and_then(|n| u32::try_from(n).ok()),
        system_disk: match text("media") {
            Some("SSD") => Some(Disk::Ssd),
            Some("HDD") => Some(Disk::Hdd),
            _ => None,
        },
        disk_total: positive("disk_total"),
        disk_free: int("disk_free"),
        refresh_hz: None,
        refresh_max_hz: None,
        virtual_machine,
        boot: positive("boot").and_then(|n| i64::try_from(n).ok()),
    }
}

/// Частота экрана сейчас и наибольшая при том же разрешении (основной монитор).
#[cfg(windows)]
pub(super) fn refresh_rates() -> Option<(u32, u32)> {
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS,
    };
    let read = |index: u32| {
        // SAFETY: DEVMODEW — набор чисел и массивов, нулевое заполнение для него допустимо.
        let mut mode: DEVMODEW = unsafe { std::mem::zeroed() };
        mode.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
        // SAFETY: имя устройства пустое (основной экран), структура живёт до конца вызова и знает свой размер.
        (unsafe { EnumDisplaySettingsW(std::ptr::null(), index, &mut mode) } != 0).then_some(mode)
    };
    let now = read(ENUM_CURRENT_SETTINGS)?;
    // 0 и 1 означают «частота по умолчанию», а не герцы.
    if now.dmDisplayFrequency <= 1 {
        return None;
    }
    let max = (0..2000u32)
        .map_while(read)
        .filter(|m| m.dmPelsWidth == now.dmPelsWidth && m.dmPelsHeight == now.dmPelsHeight)
        .map(|m| m.dmDisplayFrequency)
        .max()
        .unwrap_or(now.dmDisplayFrequency);
    Some((now.dmDisplayFrequency, max.max(now.dmDisplayFrequency)))
}

/// Почему менять настройки здесь нельзя вовсе.
pub type Reason = (&'static str, &'static str);

pub const VIEW_ONLY_ORG: Reason = (
    "Компьютер подключён к организации, поэтому настройки здесь только показываются: правила задаёт она.",
    "This computer is joined to an organization, so settings are only shown here: the organization sets the rules.",
);
const VIEW_ONLY_EDITION: Reason = (
    "Это издание Windows для организаций (Enterprise или Education), поэтому настройки здесь только показываются.",
    "This is an organization edition of Windows (Enterprise or Education), so settings are only shown here.",
);
const VIEW_ONLY_SERVER: Reason = (
    "Windows Server не настраиваем: настройки здесь только показываются.",
    "Windows Server is not tuned: settings are only shown here.",
);

const CORTANA_WIN10_ONLY: Reason = (
    "Только для Windows 10: в Windows 11 Cortana уже не встроена в поиск.",
    "Windows 10 only: on Windows 11 Cortana is no longer part of Search.",
);
const HIBERNATION_NOT_ON_LAPTOP: Reason = (
    "На ноутбуке гибернацию не отключаем: при севшей батарее пропала бы несохранённая работа.",
    "Hibernation is not turned off on a laptop: unsaved work would be lost when the battery runs out.",
);

impl Passport {
    /// 10 или 11 по номеру сборки. Название из реестра брать нельзя: на Windows 11 там «Windows 10».
    pub fn windows(&self) -> Option<u32> {
        match self.build? {
            b if b >= 22000 => Some(11),
            b if b >= 10240 => Some(10),
            _ => None,
        }
    }

    pub fn edition(&self) -> Option<Edition> {
        if self.server == Some(true) {
            return Some(Edition::Server);
        }
        let id = self.edition_id.as_deref()?;
        Some(match id {
            "Core" | "CoreN" | "CoreSingleLanguage" | "CoreCountrySpecific" => Edition::Home,
            _ if id.starts_with("Professional") => Edition::Pro,
            "EnterpriseS" | "EnterpriseSN" => Edition::Ltsc,
            _ if id.starts_with("IoT") => Edition::Ltsc,
            _ if id.starts_with("Enterprise") => Edition::Enterprise,
            _ if id.starts_with("Education") => Edition::Education,
            _ if id.starts_with("Server") => Edition::Server,
            _ => return None,
        })
    }

    /// Присоединён к организации: домен, Entra ID или управление (MDM). `None` — узнать не удалось.
    pub fn organization(&self) -> Option<bool> {
        let signs = [self.domain, self.entra, self.mdm];
        if signs.contains(&Some(true)) {
            Some(true)
        } else if self.domain.is_some() {
            Some(false)
        } else {
            None
        }
    }

    pub fn view_only(&self) -> Option<Reason> {
        if self.organization() == Some(true) {
            return Some(VIEW_ONLY_ORG);
        }
        match self.edition() {
            Some(Edition::Enterprise | Edition::Education) => Some(VIEW_ONLY_EDITION),
            Some(Edition::Server) => Some(VIEW_ONLY_SERVER),
            _ => None,
        }
    }

    /// «Кому подходит»: почему пункт каталога не для этого компьютера.
    pub fn unsuitable(&self, tweak_id: &str) -> Option<Reason> {
        match tweak_id {
            "disable_cortana_policy" if self.windows() == Some(11) => Some(CORTANA_WIN10_ONLY),
            "disable_hibernation" if self.laptop == Some(true) => Some(HIBERNATION_NOT_ON_LAPTOP),
            _ => None,
        }
    }

    pub fn ram_gib(&self) -> Option<f64> {
        self.ram_bytes.map(|b| b as f64 / GIB)
    }

    /// Свободно на диске с Windows, процентов.
    pub fn free_percent(&self) -> Option<f64> {
        match (self.disk_free, self.disk_total) {
            (Some(free), Some(total)) if total > 0 => Some(free as f64 / total as f64 * 100.0),
            _ => None,
        }
    }

    /// Мало места: меньше 15 % или меньше 20 ГБ (наша оценка, не норма Microsoft).
    pub fn low_space(&self) -> bool {
        self.free_percent().is_some_and(|p| p < 15.0)
            || self.disk_free.is_some_and(|b| (b as f64) < 20.0 * GIB)
    }

    /// Почему компьютер считается слабым (наша оценка): память до 4 ГБ, до 8 ГБ и занята больше чем на 80 %, или
    /// два ядра.
    pub fn weak(&self) -> Option<(String, String)> {
        let mut ru = Vec::new();
        let mut en = Vec::new();
        if let Some(ram) = self.ram_gib() {
            let used = self.memory_used_percent;
            if ram <= 4.5 {
                ru.push(format!("памяти {:.0} ГБ", ram));
                en.push(format!("{:.0} GB of memory", ram));
            } else if ram <= 8.5 && used.is_some_and(|u| u > 80) {
                let u = used.unwrap_or_default();
                ru.push(format!("памяти {:.0} ГБ, и сейчас занято {u} %", ram));
                en.push(format!("{:.0} GB of memory, {u}% in use now", ram));
            }
        }
        if let Some(cores) = self.cores.filter(|c| *c <= 2) {
            ru.push(format!("ядер процессора: {cores}"));
            en.push(format!("processor cores: {cores}"));
        }
        (!ru.is_empty()).then(|| (ru.join(", "), en.join(", ")))
    }

    /// Строка «Ноутбук, 8 ГБ памяти, SSD, Windows 11 Домашняя, свободно 12 из 237 ГБ».
    pub fn summary(&self, lang_en: bool) -> String {
        let t = |ru: &str, en: &str| {
            if lang_en {
                en.to_string()
            } else {
                ru.to_string()
            }
        };
        let mut parts = Vec::new();
        parts.push(match (self.virtual_machine, self.laptop) {
            (Some(true), _) => t("Виртуальная машина", "Virtual machine"),
            (_, Some(true)) => t("Ноутбук", "Laptop"),
            (_, Some(false)) => t("Настольный компьютер", "Desktop computer"),
            _ => t("Тип компьютера узнать не удалось", "Computer type unknown"),
        });
        parts.push(match self.ram_gib() {
            Some(g) if lang_en => format!("{g:.0} GB of memory"),
            Some(g) => format!("{g:.0} ГБ памяти"),
            None => t("объём памяти узнать не удалось", "memory size unknown"),
        });
        parts.push(match self.system_disk {
            Some(Disk::Ssd) => "SSD".to_string(),
            Some(Disk::Hdd) => t("жёсткий диск", "hard disk"),
            None => t("тип диска узнать не удалось", "disk type unknown"),
        });
        parts.push(match self.windows() {
            Some(v) => {
                let edition = match self.edition() {
                    Some(Edition::Home) => t(" Домашняя", " Home"),
                    Some(Edition::Pro) => " Pro".to_string(),
                    Some(Edition::Enterprise) => " Enterprise".to_string(),
                    Some(Edition::Education) => " Education".to_string(),
                    Some(Edition::Ltsc) => " LTSC/IoT".to_string(),
                    Some(Edition::Server) => " Server".to_string(),
                    None => String::new(),
                };
                let version = self
                    .version_name()
                    .map(|n| format!(" {n}"))
                    .unwrap_or_default();
                format!("Windows {v}{edition}{version}")
            }
            None => t(
                "версию Windows узнать не удалось",
                "Windows version unknown",
            ),
        });
        if let (Some(free), Some(total)) = (self.disk_free, self.disk_total) {
            let (free, total) = (free as f64 / GIB, total as f64 / GIB);
            parts.push(if lang_en {
                format!("{free:.0} of {total:.0} GB free")
            } else {
                format!("свободно {free:.0} из {total:.0} ГБ")
            });
        }
        parts.join(", ")
    }

    fn version_name(&self) -> Option<&'static str> {
        Some(match self.build? {
            19045 => "22H2",
            22000 => "21H2",
            22621 => "22H2",
            22631 => "23H2",
            26100 => "24H2",
            26200 => "25H2",
            28000 => "26H1",
            26300 => "26H2",
            _ => return None,
        })
    }

    /// Поддерживается ли эта Windows обновлениями безопасности. Сроки — для Домашней и Pro (сверены 2026-12).
    pub fn support(&self, today: NaiveDate) -> Support {
        let unknown = |ru: &str, en: &str| Support {
            expired: None,
            ru: ru.to_string(),
            en: en.to_string(),
        };
        match self.edition() {
            Some(Edition::Home | Edition::Pro) => {}
            Some(Edition::Server) => {
                return unknown(
                    "Windows Server здесь не поддерживается.",
                    "Windows Server is not supported here.",
                )
            }
            Some(_) => {
                return unknown(
                    "У этого издания свои сроки поддержки: уточните их на сайте Microsoft.",
                    "This edition has its own support dates: check them on the Microsoft site.",
                )
            }
            None => {
                return unknown(
                    "Срок поддержки Windows узнать не удалось.",
                    "The Windows support date could not be determined.",
                )
            }
        }
        let date = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap_or(today);
        if self.windows() == Some(10) {
            return if today <= date(2027, 10, 12) {
                Support {
                    expired: Some(true),
                    ru: "Обычная поддержка Windows 10 кончилась в октябре 2025. Продлённые обновления безопасности действуют до 12.10.2027, но на них нужно записаться в «Центре обновления Windows».".to_string(),
                    en: "Regular Windows 10 support ended in October 2025. Extended security updates run until 12 October 2027, but you have to enrol in Windows Update.".to_string(),
                }
            } else {
                Support {
                    expired: Some(true),
                    ru: "Обновления безопасности для Windows 10 кончились. Нужен переход на Windows 11 или другой компьютер.".to_string(),
                    en: "Security updates for Windows 10 have ended. Move to Windows 11 or another computer.".to_string(),
                }
            };
        }
        let end = match self.build {
            Some(22000) => date(2023, 10, 10),
            Some(22621) => date(2024, 10, 8),
            Some(22631) => date(2025, 11, 11),
            Some(26100) => date(2026, 10, 13),
            Some(26200) => date(2027, 10, 12),
            Some(28000) => date(2028, 3, 14),
            Some(26300) => date(2028, 10, 10),
            _ => {
                return unknown(
                    "Срок поддержки этой сборки Windows программе неизвестен.",
                    "The support date of this Windows build is not known to the program.",
                )
            }
        };
        let month_ru = [
            "январе",
            "феврале",
            "марте",
            "апреле",
            "мае",
            "июне",
            "июле",
            "августе",
            "сентябре",
            "октябре",
            "ноябре",
            "декабре",
        ][end.month0() as usize];
        let until_ru = [
            "января",
            "февраля",
            "марта",
            "апреля",
            "мая",
            "июня",
            "июля",
            "августа",
            "сентября",
            "октября",
            "ноября",
            "декабря",
        ][end.month0() as usize];
        let month_en = end.format("%B %Y");
        if today > end {
            Support {
                expired: Some(true),
                ru: format!("Обновления для этой версии Windows кончились в {month_ru} {} года. Первым делом обновите Windows.", end.year()),
                en: format!("Updates for this Windows version ended in {month_en}. Update Windows first."),
            }
        } else {
            Support {
                expired: Some(false),
                ru: format!(
                    "Обновления безопасности — до {until_ru} {} года.",
                    end.year()
                ),
                en: format!("Security updates until {month_en}."),
            }
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "windows": self.windows(),
            "build": self.build,
            "version": self.version_name(),
            "edition": self.edition().map(|e| match e {
                Edition::Home => "home",
                Edition::Pro => "pro",
                Edition::Enterprise => "enterprise",
                Edition::Education => "education",
                Edition::Ltsc => "ltsc",
                Edition::Server => "server",
            }),
            "organization": self.organization(),
            "work_account": self.work_account,
            "laptop": self.laptop,
            "virtual_machine": self.virtual_machine,
            "ram_gb": self.ram_gib().map(f64::round),
            "cores": self.cores,
            "system_disk": self.system_disk.map(|d| match d { Disk::Ssd => "ssd", Disk::Hdd => "hdd" }),
            "disk_free": self.disk_free,
            "disk_total": self.disk_total,
            "refresh_hz": self.refresh_hz,
            "refresh_max_hz": self.refresh_max_hz,
            "summary": self.summary(false),
            "summary_en": self.summary(true),
        })
    }
}

pub struct Support {
    /// `Some(true)` — обычные обновления уже не выходят; `None` — узнать не удалось.
    pub expired: Option<bool>,
    pub ru: String,
    pub en: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home_laptop() -> Value {
        json!({
            "build": 26200, "product_type": 1, "edition": "Core", "domain": false, "entra": false, "mdm": false,
            "work_account": false, "system_type": 2, "chassis": [10], "batteries": 1, "ram": 8_500_000_000u64,
            "memory_used": 45, "cores": 4, "disk_total": 255_000_000_000u64, "disk_free": 12_000_000_000u64,
            "media": "SSD", "maker": "Dell Inc.", "model": "Latitude", "ram_rated": 3200, "ram_speed": 2400,
        })
    }

    #[test]
    fn a_home_laptop_is_described_and_tunable() {
        let p = parse(&home_laptop());
        assert_eq!(p.windows(), Some(11));
        assert_eq!(p.edition(), Some(Edition::Home));
        assert_eq!(p.laptop, Some(true));
        assert_eq!(p.system_disk, Some(Disk::Ssd));
        assert_eq!(p.virtual_machine, Some(false));
        assert_eq!(p.organization(), Some(false));
        assert!(p.view_only().is_none());
        assert!(p.low_space(), "меньше 15 % и меньше 20 ГБ");
        assert!(p.weak().is_none());
        assert_eq!(
            p.summary(false),
            "Ноутбук, 8 ГБ памяти, SSD, Windows 11 Домашняя 25H2, свободно 11 из 237 ГБ"
        );
    }

    #[test]
    fn organization_signs_and_editions_make_it_view_only() {
        for (key, value) in [
            ("domain", json!(true)),
            ("entra", json!(true)),
            ("mdm", json!(true)),
            ("edition", json!("Enterprise")),
            ("edition", json!("Education")),
            ("product_type", json!(3)),
        ] {
            let mut v = home_laptop();
            v[key] = value.clone();
            assert!(parse(&v).view_only().is_some(), "{key}={value}");
        }
        // Рабочая учётная запись на своём компьютере и LTSC сами по себе ничего не запрещают.
        for (key, value) in [
            ("work_account", json!(true)),
            ("edition", json!("IoTEnterpriseS")),
            ("edition", json!("ProfessionalWorkstation")),
        ] {
            let mut v = home_laptop();
            v[key] = value.clone();
            assert!(parse(&v).view_only().is_none(), "{key}={value}");
        }
    }

    #[test]
    fn unknown_signs_forbid_nothing_and_are_named_as_unknown() {
        let p = parse(&json!({}));
        assert_eq!(p, Passport::default());
        assert!(p.view_only().is_none());
        assert_eq!(p.organization(), None);
        assert!(!p.low_space());
        assert!(p.weak().is_none());
        for id in ["disable_cortana_policy", "disable_hibernation"] {
            assert!(p.unsuitable(id).is_none(), "{id}");
        }
        assert!(p.summary(false).contains("узнать не удалось"));
    }

    #[test]
    fn items_suit_only_their_computers() {
        let mut v = home_laptop();
        let p = parse(&v);
        assert!(p.unsuitable("disable_cortana_policy").is_some());
        assert!(p.unsuitable("disable_hibernation").is_some());
        assert!(p.unsuitable("disable_ads_id").is_none());
        v["build"] = json!(19045);
        v["system_type"] = json!(1);
        v["chassis"] = json!([3]);
        v["batteries"] = json!(0);
        let desktop10 = parse(&v);
        assert_eq!(desktop10.laptop, Some(false));
        assert!(desktop10.unsuitable("disable_cortana_policy").is_none());
        assert!(desktop10.unsuitable("disable_hibernation").is_none());
    }

    #[test]
    fn weak_computer_thresholds() {
        let with = |ram: u64, used: u32, cores: u32| Passport {
            ram_bytes: Some(ram << 30),
            memory_used_percent: Some(used),
            cores: Some(cores),
            ..Default::default()
        };
        assert!(with(4, 10, 4).weak().is_some());
        assert!(with(8, 85, 4).weak().is_some());
        assert!(with(8, 70, 4).weak().is_none());
        assert!(with(16, 95, 4).weak().is_none());
        assert!(with(16, 10, 2).weak().is_some());
    }

    #[test]
    fn support_dates_depend_on_build_edition_and_day() {
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let p = |build: u32, edition: &str| Passport {
            build: Some(build),
            edition_id: Some(edition.to_string()),
            ..Default::default()
        };
        let today = day(2026, 12, 29);
        assert_eq!(p(26100, "Core").support(today).expired, Some(true));
        assert_eq!(p(26200, "Core").support(today).expired, Some(false));
        assert!(p(26200, "Core")
            .support(today)
            .ru
            .contains("до октября 2027"));
        assert!(p(19045, "Professional")
            .support(today)
            .ru
            .contains("12.10.2027"));
        assert_eq!(p(99999, "Core").support(today).expired, None);
        assert_eq!(p(26200, "Enterprise").support(today).expired, None);
    }

    #[test]
    fn script_is_single_quoted_and_allowed_to_run() {
        assert!(!PASSPORT_PS.contains('"'));
        assert!(!super::super::command_protected(
            &super::super::powershell_argv(PASSPORT_PS)
        ));
    }

    /// Настоящее чтение этого компьютера (ничего не меняет). Запускается вручную:
    /// `cargo test --lib real_passport -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_passport() {
        use super::super::SystemOps;
        let p = super::super::real_ops().passport();
        println!("{}", p.to_json());
    }
}
