//! Наборы под конкретный компьютер: **основа**, **назначение** (отвечает человек) и **добавки** по паспорту.
//!
//! Набор — это список поверх каталога и готовых разделов «Мой ПК», а не второй механизм: настройки из него применяются
//! тем же пакетом (предпросмотр, журнал, откат). Остальные пункты — переход к разделу на экране, окно Windows или совет;
//! сами они ничего не меняют.

use super::passport::{Disk, Edition, Passport};
use super::{find_tweak, require_adult, SystemOps};
use crate::db::Node;
use crate::error::{AppError, AppResult};
use chrono::NaiveDate;
use serde_json::{json, Value};
use std::sync::Arc;

pub const PURPOSE_SETTING: &str = "syshelp_purpose";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Home,
    Office,
    Games,
    Child,
}

impl Purpose {
    pub fn tag(self) -> &'static str {
        match self {
            Purpose::Home => "home",
            Purpose::Office => "office",
            Purpose::Games => "games",
            Purpose::Child => "child",
        }
    }

    pub fn from_tag(tag: &str) -> Option<Self> {
        [Self::Home, Self::Office, Self::Games, Self::Child]
            .into_iter()
            .find(|p| p.tag() == tag)
    }

    fn title(self) -> (&'static str, &'static str) {
        match self {
            Purpose::Home => ("Дом и интернет", "Home and internet"),
            Purpose::Office => ("Учёба и офис", "Study and office"),
            Purpose::Games => ("Игры", "Games"),
            Purpose::Child => ("Ребёнок", "Child"),
        }
    }
}

/// Ожидаемая польза для скорости: по документации Windows, а не по нашим измерениям.
const NOTICEABLE: &str = "noticeable";
const SOME: &str = "some";
const ALMOST_NONE: &str = "almost_none";
const VARIES: &str = "varies";
/// Не про скорость: знание, порядок, конфиденциальность.
const NOT_SPEED: &str = "not_speed";

pub fn tweak_effect(id: &str) -> &'static str {
    match id {
        "disable_background_apps" => SOME,
        // Пункты автозагрузки дают больше всего.
        _ if id.starts_with("startup.") => NOTICEABLE,
        _ if id.starts_with("service.") => VARIES,
        _ => ALMOST_NONE,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum What {
    /// Настройка каталога: применяется пакетом набора.
    Tweak(&'static str),
    /// Готовый раздел экрана «Мой ПК» (его `data-testid`).
    Section(&'static str),
    /// Окно Windows из списка `open_target`: человек меняет сам.
    Window(&'static str),
    Advice,
}

#[derive(Clone, Debug)]
struct Item {
    id: &'static str,
    what: What,
    effect: &'static str,
    title: (String, String),
    note: (String, String),
}

struct Group {
    id: String,
    title: (String, String),
    reason: (String, String),
    items: Vec<Item>,
}

fn pair(ru: &str, en: &str) -> (String, String) {
    (ru.to_string(), en.to_string())
}

fn item(
    id: &'static str,
    what: What,
    effect: &'static str,
    title: (&str, &str),
    note: (&str, &str),
) -> Item {
    Item {
        id,
        what,
        effect,
        title: pair(title.0, title.1),
        note: pair(note.0, note.1),
    }
}

/// Пункт каталога: название берётся из каталога.
fn tweak(id: &'static str) -> Item {
    let t = find_tweak(id);
    Item {
        id,
        what: What::Tweak(id),
        effect: tweak_effect(id),
        title: t.map_or_else(|| pair(id, id), |t| pair(t.title, t.title_en)),
        note: t.map_or_else(|| pair("", ""), |t| pair(t.benefit, t.benefit_en)),
    }
}

fn startup() -> Item {
    item(
        "startup",
        What::Section("pc-startup"),
        NOTICEABLE,
        (
            "Программы в автозагрузке",
            "Programs that start with Windows",
        ),
        (
            "Отключите то, что не нужно сразу после входа. Каждое отключение можно вернуть.",
            "Disable what is not needed right after sign-in. Every item can be restored.",
        ),
    )
}

fn space() -> Item {
    item(
        "cleanup",
        What::Section("pc-cleanup"),
        VARIES,
        ("Свободное место и временные файлы", "Free space and temporary files"),
        (
            "Заметно, только если диск был забит. Удалённое не вернуть: сначала список и подтверждение.",
            "Noticeable only if the disk was full. Deleted files cannot be restored: a list and a confirmation come first.",
        ),
    )
}

fn defrag(disk: Option<Disk>) -> Item {
    item(
        "defrag",
        What::Window("defrag"),
        match disk {
            Some(Disk::Hdd) => NOTICEABLE,
            Some(Disk::Ssd) => ALMOST_NONE,
            None => VARIES,
        },
        ("Обслуживание дисков", "Drive optimization"),
        (
            "Windows сама обслуживает диски раз в неделю. Проверьте в этом окне, что расписание включено и последний проход был недавно.",
            "Windows optimizes drives weekly. Check in this window that the schedule is on and the last run is recent.",
        ),
    )
}

fn base(p: &Passport, today: NaiveDate, now: i64) -> Vec<Item> {
    let support = p.support(today);
    let mut items = vec![
        startup(),
        space(),
        defrag(p.system_disk),
        Item {
            id: "support",
            what: What::Window("update"),
            effect: NOT_SPEED,
            title: pair("Поддержка этой Windows", "Support of this Windows"),
            note: (support.ru, support.en),
        },
        item(
            "health",
            What::Section("pc-health"),
            NOT_SPEED,
            ("Здоровье системы", "System health"),
            (
                "Замедление бывает от поломки, а не от настроек: перегрев, ошибки диска, внезапные выключения.",
                "A slowdown may come from a fault, not from settings: overheating, disk errors, sudden shutdowns.",
            ),
        ),
    ];
    let days = p.boot.map(|boot| (now - boot).max(0) / 86_400);
    if let Some(days) = days.filter(|d| *d > 14) {
        items.push(Item {
            id: "restart",
            what: What::Advice,
            effect: SOME,
            title: pair("Перезагрузите компьютер", "Restart the computer"),
            note: (
                format!("Компьютер не перезагружался {days} дней. «Завершение работы» при быстром запуске — не полная перезагрузка: выберите «Перезагрузка»."),
                format!("The computer has not restarted for {days} days. With Fast Startup, Shut down is not a full restart: choose Restart."),
            ),
        });
    }
    items
}

fn browser_background() -> Item {
    item(
        "browser_background",
        What::Advice,
        SOME,
        ("Браузер не висит в фоне", "Browser does not stay in the background"),
        (
            "В Edge: «Настройки» → «Система и производительность» → выключите «Ускорение запуска» и работу фоновых расширений после закрытия.",
            "In Edge: Settings → System and performance → turn off Startup boost and background apps after closing.",
        ),
    )
}

fn purpose_items(p: &Passport, purpose: Purpose) -> Vec<Item> {
    let windows11 = p.windows() == Some(11);
    match purpose {
        Purpose::Home => vec![
            browser_background(),
            tweak("disable_consumer_features"),
            tweak("disable_ads_id"),
            tweak("disable_start_tips"),
        ],
        Purpose::Office => {
            let mut items = vec![item(
                "search_folders",
                What::Window("search"),
                VARIES,
                ("Поиск по файлам", "File search"),
                (
                    "Исключите из поиска папки с сотнями тысяч файлов. Сам поиск не отключайте.",
                    "Exclude folders with hundreds of thousands of files from search. Do not turn search off.",
                ),
            )];
            if windows11 {
                items.push(item(
                    "widgets",
                    What::Window("taskbar"),
                    ALMOST_NONE,
                    ("Виджеты", "Widgets"),
                    (
                        "Если не пользуетесь, выключите в настройках панели задач.",
                        "If unused, turn them off in the taskbar settings.",
                    ),
                ));
            }
            items.push(item(
                "sync",
                What::Advice,
                NOT_SPEED,
                ("Синхронизацию не трогаем", "Sync stays on"),
                (
                    "OneDrive и подобные программы остаются включёнными: в них рабочие файлы.",
                    "OneDrive and similar programs stay on: your work files are there.",
                ),
            ));
            items
        }
        Purpose::Games => {
            let mut items = Vec::new();
            let refresh = match (p.refresh_hz, p.refresh_max_hz) {
                (Some(now), Some(max)) if now < max => (
                    NOTICEABLE,
                    format!("Сейчас экран работает на {now} Гц, а умеет {max} Гц: выберите большую частоту."),
                    format!("The screen runs at {now} Hz but can do {max} Hz: pick the higher rate."),
                ),
                (Some(now), Some(_)) => (
                    ALMOST_NONE,
                    format!("Экран уже на наибольшей частоте: {now} Гц."),
                    format!("The screen already runs at its highest rate: {now} Hz."),
                ),
                _ => (
                    VARIES,
                    "Проверьте, что выбрана наибольшая частота экрана.".to_string(),
                    "Check that the highest refresh rate is selected.".to_string(),
                ),
            };
            items.push(Item {
                id: "refresh_rate",
                what: What::Window("display_advanced"),
                effect: refresh.0,
                title: pair("Частота экрана", "Screen refresh rate"),
                note: (refresh.1, refresh.2),
            });
            items.push(if p.laptop == Some(true) {
                item(
                    "power_mode",
                    What::Window("power"),
                    VARIES,
                    ("Режим питания от сети", "Power mode on mains"),
                    (
                        "Максимальную производительность выбирайте только для работы от сети: от батареи она быстро разрядит ноутбук.",
                        "Pick best performance for mains power only: on battery it drains a laptop quickly.",
                    ),
                )
            } else {
                item(
                    "power_mode",
                    What::Window("power"),
                    VARIES,
                    ("Режим питания", "Power mode"),
                    (
                        "Выберите наибольшую производительность. Будет чуть больше шума и тепла.",
                        "Pick best performance. A little more noise and heat.",
                    ),
                )
            });
            items.push(item(
                "game_mode",
                What::Window("game_mode"),
                SOME,
                ("Игровой режим", "Game Mode"),
                (
                    "Проверьте, что он включён (по умолчанию так и есть).",
                    "Check that it is on (it is by default).",
                ),
            ));
            if p.build.is_some_and(|b| b >= 22621) {
                items.push(item(
                    "windowed_games",
                    What::Window("graphics"),
                    SOME,
                    (
                        "Оптимизация оконных игр",
                        "Optimizations for windowed games",
                    ),
                    (
                        "Меньше задержка в играх на DirectX 10 и 11, запущенных в окне.",
                        "Lower latency in windowed DirectX 10 and 11 games.",
                    ),
                ));
            }
            items.push(item(
                "gpu_driver",
                What::Section("pc-drivers"),
                VARIES,
                ("Драйвер видеокарты", "Graphics driver"),
                (
                    "Если драйвер старый, поставьте новый с сайта производителя. Сама программа драйверы не ставит.",
                    "If the driver is old, install a new one from the vendor. The program never installs drivers.",
                ),
            ));
            items.push(tweak("disable_game_bar"));
            items
        }
        Purpose::Child => {
            let mut items = vec![
                tweak("disable_consumer_features"),
                tweak("disable_ads_id"),
                tweak("disable_start_tips"),
                tweak("disable_telemetry_policy"),
                tweak("disable_diagtrack"),
            ];
            if windows11 {
                items.push(item(
                    "recall",
                    What::Window("privacy"),
                    NOT_SPEED,
                    ("Снимки экрана Recall", "Recall screen snapshots"),
                    (
                        "Есть только на компьютерах Copilot+. Без согласия пользователя снимки не пишутся: проверьте, что они выключены.",
                        "Only on Copilot+ PCs. Nothing is saved without the user's consent: check that it is off.",
                    ),
                ));
            }
            items
        }
    }
}

struct Addon {
    id: &'static str,
    title: (&'static str, &'static str),
    reason: (String, String),
    items: Vec<Item>,
}

fn addons(p: &Passport) -> Vec<Addon> {
    let windows11 = p.windows() == Some(11);
    let mut list = Vec::new();
    if let Some((ru, en)) = p.weak() {
        let mut items = vec![
            startup(),
            browser_background(),
            item(
                "animations",
                What::Window(if windows11 {
                    "visual_effects"
                } else {
                    "visual_effects_10"
                }),
                SOME,
                ("Без анимации и прозрачности", "No animation or transparency"),
                (
                    "Выключите «Эффекты анимации» и «Эффекты прозрачности»: окна кажутся быстрее.",
                    "Turn off animation and transparency effects: windows feel faster.",
                ),
            ),
            item(
                "remove_programs",
                What::Window("apps"),
                VARIES,
                ("Удалить ненужные программы", "Remove programs you do not use"),
                (
                    "Откроется список Windows: что удалять, решаете вы. Вернуть можно только установив заново.",
                    "Windows shows the list: you decide what to remove. Restoring means installing again.",
                ),
            ),
        ];
        if p.ram_gib().is_some_and(|g| g <= 8.5) {
            items.push(item(
                "add_memory",
                What::Advice,
                NOTICEABLE,
                ("Добавить памяти до 8–16 ГБ", "Add memory up to 8–16 GB"),
                (
                    "На старом компьютере это даёт больше всех настроек вместе.",
                    "On an old computer this gives more than all settings together.",
                ),
            ));
        }
        list.push(Addon {
            id: "weak",
            title: ("Слабый компьютер", "Slow computer"),
            reason: (ru, en),
            items,
        });
    }
    if p.system_disk == Some(Disk::Hdd) {
        list.push(Addon {
            id: "hdd",
            title: ("Жёсткий диск", "Hard disk"),
            reason: pair(
                "Windows стоит на жёстком диске",
                "Windows is on a hard disk",
            ),
            items: vec![
                defrag(p.system_disk),
                item(
                    "fast_startup",
                    What::Advice,
                    NOTICEABLE,
                    ("Быстрый запуск оставить", "Keep Fast Startup"),
                    (
                        "На жёстком диске он заметно ускоряет включение: не отключайте.",
                        "On a hard disk it makes starting noticeably faster: keep it on.",
                    ),
                ),
                startup(),
                item(
                    "ssd",
                    What::Advice,
                    NOTICEABLE,
                    (
                        "Заменить жёсткий диск на SSD",
                        "Replace the hard disk with an SSD",
                    ),
                    (
                        "Это даст старому компьютеру больше всех настроек вместе.",
                        "This gives an old computer more than all settings together.",
                    ),
                ),
            ],
        });
    }
    if p.low_space() {
        let free = p.free_percent().unwrap_or_default();
        let gib = p.disk_free.unwrap_or_default() as f64 / (1u64 << 30) as f64;
        let mut items = vec![
            space(),
            item(
                "old_updates",
                What::Window("storage"),
                ALMOST_NONE,
                ("Старые части обновлений", "Old update files"),
                (
                    "В окне «Память» → «Временные файлы» → «Очистка обновлений Windows». Необратимо: после этого недавние обновления, возможно, нельзя будет удалить.",
                    "In Storage → Temporary files → Windows Update Cleanup. Irreversible: recent updates may no longer be removable afterwards.",
                ),
            ),
        ];
        // Только когда точно настольный: неизвестный тип — не повод отключать гибернацию.
        if p.laptop == Some(false) {
            items.push(tweak("disable_hibernation"));
        }
        list.push(Addon {
            id: "low_space",
            title: ("Мало места", "Low disk space"),
            reason: (
                format!("на диске свободно {gib:.0} ГБ ({free:.0} %)"),
                format!("{gib:.0} GB ({free:.0}%) free on the disk"),
            ),
            items,
        });
    }
    if p.laptop == Some(true) {
        list.push(Addon {
            id: "laptop",
            title: ("Ноутбук", "Laptop"),
            reason: pair("есть батарея", "it has a battery"),
            items: vec![
                item(
                    "battery_sleep",
                    What::Window("power"),
                    NOT_SPEED,
                    ("Экран и сон от батареи", "Screen and sleep on battery"),
                    (
                        "Гасить экран через 3–5 минут: батареи хватает заметно дольше.",
                        "Turn the screen off after 3–5 minutes: the battery lasts noticeably longer.",
                    ),
                ),
                item(
                    "battery_refresh",
                    What::Window("display_advanced"),
                    NOT_SPEED,
                    ("Частота экрана от батареи", "Refresh rate on battery"),
                    (
                        "Ниже или «динамическая»: экран расходует меньше.",
                        "Lower or dynamic: the screen uses less power.",
                    ),
                ),
                item(
                    "battery_report",
                    What::Advice,
                    NOT_SPEED,
                    ("Износ батареи", "Battery wear"),
                    (
                        "Виден выше, в «Состоянии компьютера». Гибернацию на ноутбуке не отключаем.",
                        "Shown above under Computer status. Hibernation stays on on a laptop.",
                    ),
                ),
            ],
        });
    }
    if let (Some(speed), Some(rated)) = (p.ram_speed, p.ram_rated) {
        if speed < rated {
            list.push(Addon {
                id: "memory_speed",
                title: ("Скорость памяти", "Memory speed"),
                reason: (
                    format!("память работает на {speed} МТ/с при паспортных {rated}"),
                    format!("memory runs at {speed} MT/s, rated {rated}"),
                ),
                items: vec![item(
                    "memory_speed",
                    What::Advice,
                    VARIES,
                    ("Память медленнее паспортной скорости", "Memory below its rated speed"),
                    (
                        "Меняется в BIOS (профиль XMP или EXPO), поэтому это только подсказка. Если не уверены, не трогайте.",
                        "Changed in BIOS (XMP or EXPO profile), so this is only a hint. If unsure, leave it.",
                    ),
                )],
            });
        }
    }
    list
}

/// Набор под этот компьютер. Пункт не повторяется: он остаётся в первой по порядку группе. Не подходящие этому
/// компьютеру настройки в набор не попадают; у компьютера «только показ» набора нет.
fn compose(p: &Passport, purpose: Option<Purpose>, today: NaiveDate, now: i64) -> Vec<Group> {
    if p.view_only().is_some() {
        return Vec::new();
    }
    let mut groups = Vec::new();
    if p.virtual_machine == Some(true) {
        groups.push(Group {
            id: "vm".to_string(),
            title: pair("Виртуальная машина", "Virtual machine"),
            reason: pair(
                "Только автозагрузка и место: остальное решает основной компьютер.",
                "Startup and space only: the host computer decides the rest.",
            ),
            items: vec![startup(), space()],
        });
    } else {
        groups.push(Group {
            id: "base".to_string(),
            title: pair("Основа", "Basics"),
            reason: pair(
                "Нужно любому личному компьютеру.",
                "Useful on any personal computer.",
            ),
            items: base(p, today, now),
        });
        if let Some(purpose) = purpose {
            let title = purpose.title();
            groups.push(Group {
                id: format!("purpose_{}", purpose.tag()),
                title: pair(title.0, title.1),
                reason: pair("Вы выбрали это назначение.", "You chose this purpose."),
                items: purpose_items(p, purpose),
            });
        }
        for a in addons(p) {
            groups.push(Group {
                id: a.id.to_string(),
                title: pair(a.title.0, a.title.1),
                reason: a.reason,
                items: a.items,
            });
        }
    }
    let mut seen = std::collections::HashSet::new();
    for group in &mut groups {
        group.items.retain(|i| {
            let fits = match i.what {
                What::Tweak(id) => p.unsuitable(id).is_none(),
                _ => true,
            };
            fits && seen.insert(i.id)
        });
    }
    groups.retain(|g| !g.items.is_empty());
    groups
}

/// Настройки набора: сначала те, что не требуют прав.
fn group_tweaks(groups: &[Group]) -> Vec<&'static str> {
    let mut ids: Vec<&'static str> = groups
        .iter()
        .flat_map(|g| &g.items)
        .filter_map(|i| match i.what {
            What::Tweak(id) => Some(id),
            _ => None,
        })
        .collect();
    ids.sort_by_key(|id| find_tweak(id).is_some_and(|t| t.needs_admin()));
    ids
}

/// «Советуем …» с причинами добавок.
fn recommendation(p: &Passport, purpose: Option<Purpose>, groups: &[Group]) -> (String, String) {
    if p.virtual_machine == Some(true) {
        return pair(
            "Это виртуальная машина: хватит автозагрузки и свободного места.",
            "This is a virtual machine: startup and free space are enough.",
        );
    }
    let (mut ru, mut en) = match purpose {
        Some(purpose) => {
            let title = purpose.title();
            (
                format!("Советуем набор «{}»", title.0),
                format!("We suggest the “{}” set", title.1),
            )
        }
        None => pair(
            "Скажите, для чего этот компьютер, и мы предложим набор",
            "Tell us what this computer is for and we will suggest a set",
        ),
    };
    for g in groups {
        // Основа и назначение уже названы; добавки перечисляются с причиной.
        if g.id == "base" || g.id.starts_with("purpose_") {
            continue;
        }
        ru.push_str(&format!("; добавка «{}»: {}", g.title.0, g.reason.0));
        en.push_str(&format!("; add-on “{}”: {}", g.title.1, g.reason.1));
    }
    ru.push('.');
    en.push('.');
    (ru, en)
}

pub fn purpose(node: &Arc<Node>) -> Option<Purpose> {
    node.get_setting(PURPOSE_SETTING)
        .ok()
        .flatten()
        .and_then(|v| Purpose::from_tag(&v))
}

pub fn set_purpose(node: &Arc<Node>, tag: &str) -> AppResult<Value> {
    require_adult(node)?;
    let purpose = Purpose::from_tag(tag)
        .ok_or_else(|| AppError::bad_request("purpose must be home, office, games or child"))?;
    node.set_setting(PURPOSE_SETTING, purpose.tag())?;
    Ok(json!({ "purpose": purpose.tag() }))
}

fn today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

/// Настройки набора под этот компьютер (для предпросмотра и применения).
pub fn tweak_ids(node: &Arc<Node>, ops: &dyn SystemOps) -> Vec<&'static str> {
    let passport = ops.passport();
    group_tweaks(&compose(
        &passport,
        purpose(node),
        today(),
        chrono::Utc::now().timestamp(),
    ))
}

/// Паспорт, рекомендация, набор и то, что каталогу здесь не подходит. Только чтение.
pub fn profile(node: &Arc<Node>, ops: &dyn SystemOps) -> AppResult<Value> {
    require_adult(node)?;
    if !ops.is_windows() {
        return Ok(json!({ "supported": false }));
    }
    let p = ops.passport();
    let purpose = purpose(node);
    let day = today();
    let groups = compose(&p, purpose, day, chrono::Utc::now().timestamp());
    let support = p.support(day);
    let view_only = p
        .view_only()
        .map(|(ru, en)| json!({ "reason": ru, "reason_en": en }));
    let recommendation = view_only
        .is_none()
        .then(|| recommendation(&p, purpose, &groups));
    let unsuitable: serde_json::Map<String, Value> = super::catalog()
        .iter()
        .filter_map(|t| {
            p.unsuitable(t.id)
                .map(|(ru, en)| (t.id.to_string(), json!({ "reason": ru, "reason_en": en })))
        })
        .collect();
    let tweak_ids = group_tweaks(&groups);
    Ok(json!({
        "supported": true,
        "passport": p.to_json(),
        "home_edition": p.edition() == Some(Edition::Home),
        "support": { "expired": support.expired, "text": support.ru, "text_en": support.en },
        "view_only": view_only,
        "purpose": purpose.map(Purpose::tag),
        "recommendation": recommendation.as_ref().map(|r| &r.0),
        "recommendation_en": recommendation.as_ref().map(|r| &r.1),
        "unsuitable": unsuitable,
        "tweak_ids": tweak_ids,
        "groups": groups.iter().map(|g| json!({
            "id": g.id,
            "title": g.title.0,
            "title_en": g.title.1,
            "reason": g.reason.0,
            "reason_en": g.reason.1,
            "items": g.items.iter().map(|i| {
                let (kind, target) = match i.what {
                    What::Tweak(id) => ("tweak", id),
                    What::Section(id) => ("section", id),
                    What::Window(id) => ("window", id),
                    What::Advice => ("advice", ""),
                };
                json!({
                    "id": i.id,
                    "kind": kind,
                    "target": target,
                    "effect": i.effect,
                    "title": i.title.0,
                    "title_en": i.title.1,
                    "note": i.note.0,
                    "note_en": i.note.1,
                })
            }).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::syshelp::open_target;

    const GB: u64 = 1 << 30;

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 29).unwrap()
    }

    fn machine(laptop: bool, ram: u64, disk: Disk, free: u64) -> Passport {
        Passport {
            build: Some(26200),
            edition_id: Some("Core".to_string()),
            domain: Some(false),
            laptop: Some(laptop),
            ram_bytes: Some(ram * GB),
            system_disk: Some(disk),
            disk_total: Some(500 * GB),
            disk_free: Some(free * GB),
            virtual_machine: Some(false),
            ..Default::default()
        }
    }

    fn group_ids(p: &Passport, purpose: Option<Purpose>) -> Vec<String> {
        compose(p, purpose, day(), 0)
            .into_iter()
            .map(|g| g.id)
            .collect()
    }

    fn all_items(p: &Passport, purpose: Option<Purpose>) -> Vec<Item> {
        compose(p, purpose, day(), 0)
            .into_iter()
            .flat_map(|g| g.items)
            .collect()
    }

    #[test]
    fn addons_follow_the_passport() {
        let p = machine(true, 4, Disk::Hdd, 10);
        assert_eq!(
            group_ids(&p, Some(Purpose::Home)),
            ["base", "purpose_home", "weak", "hdd", "low_space", "laptop"]
        );
        let p = machine(false, 16, Disk::Ssd, 300);
        assert_eq!(group_ids(&p, None), ["base"]);
    }

    #[test]
    fn hibernation_is_offered_only_to_a_desktop_that_needs_space() {
        let has = |p: &Passport| {
            group_tweaks(&compose(p, Some(Purpose::Home), day(), 0))
                .contains(&"disable_hibernation")
        };
        assert!(has(&machine(false, 16, Disk::Ssd, 10)));
        assert!(!has(&machine(true, 16, Disk::Ssd, 10)));
        assert!(!has(&machine(false, 16, Disk::Ssd, 300)));
        let mut unknown = machine(false, 16, Disk::Ssd, 10);
        unknown.laptop = None;
        assert!(!has(&unknown));
    }

    #[test]
    fn view_only_computer_gets_no_set_and_vm_only_startup_and_space() {
        let mut p = machine(true, 4, Disk::Hdd, 10);
        p.domain = Some(true);
        assert!(compose(&p, Some(Purpose::Games), day(), 0).is_empty());
        let mut p = machine(false, 4, Disk::Hdd, 10);
        p.virtual_machine = Some(true);
        let items: Vec<&str> = all_items(&p, Some(Purpose::Child))
            .iter()
            .map(|i| i.id)
            .collect();
        assert_eq!(items, ["startup", "cleanup"]);
    }

    #[test]
    fn items_are_not_repeated_and_every_target_exists() {
        for purpose in [
            Purpose::Home,
            Purpose::Office,
            Purpose::Games,
            Purpose::Child,
        ] {
            for build in [19045, 26200] {
                let mut p = machine(true, 4, Disk::Hdd, 10);
                p.build = Some(build);
                p.ram_speed = Some(2400);
                p.ram_rated = Some(3200);
                p.boot = Some(0);
                let items: Vec<Item> = compose(&p, Some(purpose), day(), 30 * 86_400)
                    .into_iter()
                    .flat_map(|g| g.items)
                    .collect();
                let mut seen = std::collections::HashSet::new();
                for i in &items {
                    assert!(seen.insert(i.id), "повтор пункта {}", i.id);
                    match i.what {
                        What::Tweak(id) => assert!(find_tweak(id).is_some(), "{id}"),
                        What::Window(id) => assert!(open_target(id, None).is_ok(), "{id}"),
                        What::Section(id) => assert!(
                            ["pc-startup", "pc-cleanup", "pc-health", "pc-drivers"].contains(&id),
                            "{id}"
                        ),
                        What::Advice => {}
                    }
                }
                assert!(seen.contains("restart"));
                assert!(!seen.contains("disable_cortana_policy"));
            }
        }
    }

    #[test]
    fn set_tweaks_put_user_settings_first() {
        let p = machine(false, 16, Disk::Ssd, 300);
        let ids = group_tweaks(&compose(&p, Some(Purpose::Child), day(), 0));
        let admin: Vec<bool> = ids
            .iter()
            .map(|id| find_tweak(id).unwrap().needs_admin())
            .collect();
        assert!(admin.windows(2).all(|w| w[0] <= w[1]), "{ids:?}");
        assert!(ids.contains(&"disable_diagtrack"));
    }

    #[test]
    fn recommendation_names_the_reason() {
        let p = machine(false, 16, Disk::Ssd, 10);
        let groups = compose(&p, Some(Purpose::Office), day(), 0);
        let (ru, _) = recommendation(&p, Some(Purpose::Office), &groups);
        assert_eq!(
            ru,
            "Советуем набор «Учёба и офис»; добавка «Мало места»: на диске свободно 10 ГБ (2 %)."
        );
    }
}
