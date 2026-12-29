//! «Мой ПК»: безопасная очистка. Удаляются только файлы внутри зашитого списка каталогов текущего пользователя;
//! запрос передаёт идентификаторы категорий, а не пути. Ссылки и точки соединения не проходятся и не удаляются.

use crate::{AppError, AppResult};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// Предел обхода одной категории: экран не должен висеть минутами.
const MAX_ENTRIES: usize = 200_000;
/// Свежие временные файлы могут быть нужны открытым программам.
const TEMP_MIN_AGE: Duration = Duration::from_secs(24 * 3600);

struct Category {
    id: &'static str,
    title: [&'static str; 2],
    what: [&'static str; 2],
    /// Что при этом не трогается.
    keeps: [&'static str; 2],
    /// Чем это грозит.
    risk: [&'static str; 2],
    min_age: Duration,
    /// `false` — только файлы самой папки, без подпапок.
    recurse: bool,
    /// Какие имена файлов удалять (имя в нижнем регистре).
    accept: fn(&str) -> bool,
}

fn any_name(_: &str) -> bool {
    true
}

fn thumbnail_name(name: &str) -> bool {
    (name.starts_with("thumbcache_") || name.starts_with("iconcache_")) && name.ends_with(".db")
}

const CATEGORIES: &[Category] = &[
    Category {
        id: "user_temp",
        title: ["Временные файлы", "Temporary files"],
        what: [
            "Файлы старше суток во временной папке вашей учётной записи (вместе с подпапками).",
            "Files older than a day in your account's temporary folder, subfolders included.",
        ],
        keeps: [
            "Windows, установленные программы, «Документы», «Загрузки», рабочий стол, фото и временная папка самой Windows.",
            "Windows, installed programs, Documents, Downloads, the desktop, photos and the Windows temporary folder itself.",
        ],
        risk: [
            "Система продолжит работать. Но если вы открывали вложение или файл прямо из архива, правили его и не сохранили в свою папку, копия лежит здесь и пропадёт. Файлы, которые Windows не даёт удалить, пропускаются; открытый программой файл может удалиться — сначала закройте программы и установщики.",
            "The system keeps working. But if you opened an attachment or a file straight from an archive, edited it and did not save it to your own folder, that copy is here and will be lost. Files Windows refuses to delete are skipped; a file a program has open may still be deleted, so close programs and installers first.",
        ],
        min_age: TEMP_MIN_AGE,
        recurse: true,
        accept: any_name,
    },
    Category {
        id: "crash_dumps",
        title: ["Дампы сбоев программ", "Program crash dumps"],
        what: [
            "Снимки памяти упавших программ из папки CrashDumps вашей учётной записи.",
            "Memory snapshots of crashed programs from the CrashDumps folder of your account.",
        ],
        keeps: [
            "Сами программы, их настройки и ваши файлы; системные дампы синих экранов в папке Windows.",
            "The programs, their settings and your files; blue screen dumps in the Windows folder.",
        ],
        risk: [
            "На работу не влияет. Нельзя будет разобрать причину прошлых падений программ.",
            "Nothing stops working. Past program crashes can no longer be investigated.",
        ],
        min_age: Duration::ZERO,
        recurse: true,
        accept: any_name,
    },
    Category {
        id: "error_reports",
        title: ["Отчёты об ошибках Windows", "Windows error reports"],
        what: [
            "Отчёты о сбоях программ вашей учётной записи: накопленные для отправки и уже отправленные.",
            "Failure reports of your account: queued and already sent.",
        ],
        keeps: [
            "Программы, ваши файлы и общие отчёты Windows всего компьютера.",
            "Programs, your files and the computer-wide Windows reports.",
        ],
        risk: [
            "На работу не влияет. Неотправленные отчёты уже не отправятся.",
            "Nothing stops working. Unsent reports will never be sent.",
        ],
        min_age: Duration::ZERO,
        recurse: true,
        accept: any_name,
    },
    Category {
        id: "chrome_cache",
        title: ["Кэш Google Chrome", "Google Chrome cache"],
        what: [
            "Копии частей сайтов: папки Cache, Code Cache и GPUCache всех профилей Chrome.",
            "Copies of parts of websites: the Cache, Code Cache and GPUCache folders of every Chrome profile.",
        ],
        keeps: [
            "Пароли, cookie (вход на сайты остаётся), история, закладки, вкладки и загрузки.",
            "Passwords, cookies (you stay signed in), history, bookmarks, tabs and downloads.",
        ],
        risk: [
            "Сайты первый раз откроются медленнее, кэш со временем наберётся снова. Сначала закройте браузер.",
            "Sites load slower the first time and the cache fills up again. Close the browser first.",
        ],
        min_age: Duration::ZERO,
        recurse: true,
        accept: any_name,
    },
    Category {
        id: "edge_cache",
        title: ["Кэш Microsoft Edge", "Microsoft Edge cache"],
        what: [
            "Копии частей сайтов: папки Cache, Code Cache и GPUCache всех профилей Edge.",
            "Copies of parts of websites: the Cache, Code Cache and GPUCache folders of every Edge profile.",
        ],
        keeps: [
            "Пароли, cookie (вход на сайты остаётся), история, закладки, вкладки и загрузки.",
            "Passwords, cookies (you stay signed in), history, bookmarks, tabs and downloads.",
        ],
        risk: [
            "Сайты первый раз откроются медленнее, кэш со временем наберётся снова. Сначала закройте браузер.",
            "Sites load slower the first time and the cache fills up again. Close the browser first.",
        ],
        min_age: Duration::ZERO,
        recurse: true,
        accept: any_name,
    },
    Category {
        id: "firefox_cache",
        title: ["Кэш Mozilla Firefox", "Mozilla Firefox cache"],
        what: [
            "Копии частей сайтов: папка cache2 всех профилей Firefox.",
            "Copies of parts of websites: the cache2 folder of every Firefox profile.",
        ],
        keeps: [
            "Пароли, cookie, история, закладки, вкладки и загрузки.",
            "Passwords, cookies, history, bookmarks, tabs and downloads.",
        ],
        risk: [
            "Сайты первый раз откроются медленнее. Сначала закройте браузер.",
            "Sites load slower the first time. Close the browser first.",
        ],
        min_age: Duration::ZERO,
        recurse: true,
        accept: any_name,
    },
    Category {
        id: "thumbnails",
        title: ["Кэш миниатюр и значков", "Thumbnail and icon cache"],
        what: [
            "Только файлы thumbcache_*.db и iconcache_*.db в папке Проводника.",
            "Only the thumbcache_*.db and iconcache_*.db files in the Explorer folder.",
        ],
        keeps: [
            "Сами фото, видео, документы и ярлыки.",
            "Your photos, videos, documents and shortcuts.",
        ],
        risk: [
            "Windows создаст их заново; в первое время значки и миниатюры появляются медленнее. Занятые Проводником файлы пропускаются.",
            "Windows builds them again; icons and thumbnails appear slower for a while. Files held by Explorer are skipped.",
        ],
        min_age: Duration::ZERO,
        recurse: false,
        accept: thumbnail_name,
    },
];

/// То, что отсюда не удаляется: где это и как убрать средствами Windows (`open` — цель [`super::open`]).
fn manual() -> Value {
    json!([
        {
            "id": "recycle_bin", "open": "recycle_bin",
            "title": "Корзина", "title_en": "Recycle bin",
            "advice": "Откройте корзину, проверьте, что там ничего нужного, и очистите её. Удаляется всё её содержимое без возможности восстановления; остальные файлы не трогаются.",
            "advice_en": "Open the recycle bin, check there is nothing you need, then empty it. Everything in it is deleted for good; other files are not touched."
        },
        {
            "id": "windows_storage", "open": "storage",
            "title": "Файлы Windows и обновлений", "title_en": "Windows and update files",
            "advice": "«Параметры → Система → Память → Временные файлы»: Windows сама удалит старые обновления. Прочтите каждую галочку: «Загрузки» и «Корзина» — это ваши файлы, а без «Предыдущих установок Windows» нельзя вернуться на прежнюю версию. Вручную папки Windows не трогайте.",
            "advice_en": "Settings → System → Storage → Temporary files: Windows removes old update files itself. Read every checkbox: Downloads and Recycle Bin are your files, and without Previous Windows installations you cannot go back to the earlier version. Do not touch Windows folders by hand."
        },
        {
            "id": "apps", "open": "apps",
            "title": "Ненужные программы", "title_en": "Programs you do not use",
            "advice": "«Параметры → Приложения»: удалите то, чем не пользуетесь. Программа может удалить и свои данные; драйверы и непонятные компоненты (Microsoft, производитель компьютера) не удаляйте.",
            "advice_en": "Settings → Apps: uninstall what you do not use. A program may remove its own data too; keep drivers and components you do not recognise (Microsoft, the PC maker)."
        }
    ])
}

/// Подпапки `dir` (не ссылки), имя которых подходит.
fn subdirs(dir: &Path, accept: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| accept(&e.file_name().to_string_lossy()))
        .map(|e| e.path())
        .filter(|p| is_real_dir(p))
        .collect()
}

/// Белый список каталогов категории внутри `%LOCALAPPDATA%` (`base`). Существующие и без ссылок по пути.
fn roots(base: &Path, id: &str) -> Vec<PathBuf> {
    let chromium = |vendor: PathBuf| -> Vec<PathBuf> {
        subdirs(&vendor.join("User Data"), |n| {
            n == "Default" || n.starts_with("Profile ")
        })
        .iter()
        .flat_map(|p| [p.join("Cache"), p.join("Code Cache"), p.join("GPUCache")])
        .collect()
    };
    let windows = base.join("Microsoft").join("Windows");
    let list = match id {
        "user_temp" => vec![base.join("Temp")],
        "crash_dumps" => vec![base.join("CrashDumps")],
        "error_reports" => vec![
            windows.join("WER").join("ReportArchive"),
            windows.join("WER").join("ReportQueue"),
        ],
        "chrome_cache" => chromium(base.join("Google").join("Chrome")),
        "edge_cache" => chromium(base.join("Microsoft").join("Edge")),
        "firefox_cache" => subdirs(
            &base.join("Mozilla").join("Firefox").join("Profiles"),
            |_| true,
        )
        .iter()
        .map(|p| p.join("cache2"))
        .collect(),
        "thumbnails" => vec![windows.join("Explorer")],
        _ => Vec::new(),
    };
    list.into_iter().filter(|p| no_links(base, p)).collect()
}

/// Ссылка, точка соединения или любая другая точка повторной обработки: не проходим и не удаляем.
fn is_link(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & REPARSE_POINT != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

fn is_real_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !is_link(&m))
}

/// Каждая папка от `base` до `root` — настоящая: подменённая ссылкой промежуточная увела бы очистку в чужое место.
fn no_links(base: &Path, root: &Path) -> bool {
    let Ok(rest) = root.strip_prefix(base) else {
        return false;
    };
    let mut at = base.to_path_buf();
    rest.components().all(|c| {
        at.push(c);
        is_real_dir(&at)
    })
}

#[derive(Default, Debug, PartialEq, Eq)]
struct Totals {
    files: u64,
    bytes: u64,
    /// Не удалось удалить: занят или нет доступа.
    skipped: u64,
    truncated: bool,
    /// Идёт настоящая очистка по запросу: счётчики отражаются в [`PROGRESS`].
    live: bool,
}

/// Ход очистки для интерфейса: удаление длится минуты, и без него кнопка выглядит сломанной.
#[derive(Default)]
struct Progress {
    running: bool,
    files: u64,
    bytes: u64,
    skipped: u64,
    /// Сколько насчитано перед удалением: примерное, файлы успевают появляться и пропадать.
    total_files: u64,
    total_bytes: u64,
    title: [&'static str; 2],
    /// Итог последней очистки: переживает перезагрузку страницы и переход на другой экран.
    results: Value,
    finished_at: u64,
}

static PROGRESS: Mutex<Progress> = Mutex::new(Progress {
    running: false,
    files: 0,
    bytes: 0,
    skipped: 0,
    total_files: 0,
    total_bytes: 0,
    title: ["", ""],
    results: Value::Null,
    finished_at: 0,
});

fn progress_lock() -> std::sync::MutexGuard<'static, Progress> {
    PROGRESS.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn progress() -> Value {
    let p = progress_lock();
    json!({
        "running": p.running,
        "files": p.files,
        "bytes": p.bytes,
        "skipped": p.skipped,
        "total_files": p.total_files,
        "total_bytes": p.total_bytes,
        "title": p.title[0], "title_en": p.title[1],
        "results": p.results,
        "finished_at": p.finished_at,
    })
}

/// Снимает отметку «идёт» и при панике тоже: иначе очистку нельзя было бы запустить до перезапуска.
struct Running;

impl Drop for Running {
    fn drop(&mut self) {
        progress_lock().running = false;
    }
}

/// Достаточно ли стар файл. Берётся позднее из времени изменения и создания: распакованный вчера архив несёт
/// старые даты изменения.
fn old_enough(meta: &std::fs::Metadata, now: SystemTime, min_age: Duration) -> bool {
    if min_age.is_zero() {
        return true;
    }
    let Ok(modified) = meta.modified() else {
        return false;
    };
    let latest = meta.created().map_or(modified, |c| c.max(modified));
    now.duration_since(latest).is_ok_and(|age| age >= min_age)
}

fn sweep(
    root: &Path,
    cat: &Category,
    now: SystemTime,
    delete: bool,
    max_entries: usize,
    totals: &mut Totals,
) {
    let mut stack = vec![root.to_path_buf()];
    let mut emptied: Vec<PathBuf> = Vec::new();
    let mut seen = 0usize;
    'walk: while let Some(dir) = stack.pop() {
        // Папку могли подменить ссылкой, пока она ждала своей очереди.
        if !is_real_dir(&dir) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > max_entries {
                totals.truncated = true;
                // Опустевшие папки всё равно убираются.
                break 'walk;
            }
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if is_link(&meta) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if meta.is_dir() {
                // Временные папки самого узла (`dpp-…`) не трогаются.
                if cat.recurse && !name.starts_with("dpp-") {
                    stack.push(path);
                }
                continue;
            }
            if !(cat.accept)(&name) || !old_enough(&meta, now, cat.min_age) {
                continue;
            }
            if delete {
                if std::fs::remove_file(&path).is_err() {
                    totals.skipped += 1;
                    if totals.live {
                        progress_lock().skipped += 1;
                    }
                    continue;
                }
                if totals.live {
                    let mut p = progress_lock();
                    p.files += 1;
                    p.bytes += meta.len();
                }
                if dir != root && emptied.last() != Some(&dir) {
                    emptied.push(dir.clone());
                }
            }
            totals.files += 1;
            totals.bytes += meta.len();
        }
    }
    // `remove_dir` удаляет только пустую папку; глубокие идут позже в списке, поэтому с конца.
    for dir in emptied.iter().rev() {
        if is_real_dir(dir) {
            let _ = std::fs::remove_dir(dir);
        }
    }
}

fn local_app_data() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.parent().is_some())
}

fn measure(
    base: &Path,
    cat: &Category,
    now: SystemTime,
    delete: bool,
    max_entries: usize,
) -> (Vec<PathBuf>, Totals) {
    let roots = roots(base, cat.id);
    let mut totals = Totals {
        live: delete && progress_lock().running,
        ..Totals::default()
    };
    for root in &roots {
        sweep(root, cat, now, delete, max_entries, &mut totals);
    }
    (roots, totals)
}

fn scan_at(base: &Path) -> Vec<Value> {
    let now = SystemTime::now();
    CATEGORIES
        .iter()
        .filter_map(|cat| {
            let (roots, t) = measure(base, cat, now, false, MAX_ENTRIES);
            if roots.is_empty() {
                return None;
            }
            Some(json!({
                "id": cat.id,
                "title": cat.title[0], "title_en": cat.title[1],
                "what": cat.what[0], "what_en": cat.what[1],
                "keeps": cat.keeps[0], "keeps_en": cat.keeps[1],
                "risk": cat.risk[0], "risk_en": cat.risk[1],
                "paths": roots.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>(),
                "files": t.files,
                "bytes": t.bytes,
                "truncated": t.truncated,
            }))
        })
        .collect()
}

/// Что можно освободить. Только чтение.
pub fn scan() -> Value {
    let base = local_app_data();
    json!({
        "supported": base.is_some(),
        "items": base.map(|b| scan_at(&b)).unwrap_or_default(),
        "manual": if cfg!(windows) { manual() } else { json!([]) },
    })
}

/// Первая существующая папка категории (для кнопки «Открыть папку»).
pub(super) fn folder_of(id: &str) -> Option<PathBuf> {
    roots(&local_app_data()?, id).into_iter().next()
}

fn chosen(ids: &[String]) -> AppResult<Vec<&'static Category>> {
    for id in ids {
        if !CATEGORIES.iter().any(|c| c.id == id) {
            return Err(AppError::bad_request("unknown cleanup category"));
        }
    }
    if ids.is_empty() {
        return Err(AppError::bad_request("nothing is selected"));
    }
    Ok(CATEGORIES
        .iter()
        .filter(|c| ids.iter().any(|id| id == c.id))
        .collect())
}

fn run_at(base: &Path, ids: &[String], max_entries: usize) -> AppResult<Value> {
    let cats = chosen(ids)?;
    let now = SystemTime::now();
    let results: Vec<Value> = cats
        .iter()
        .map(|cat| {
            progress_lock().title = cat.title;
            let (_, t) = measure(base, cat, now, true, max_entries);
            json!({
                "id": cat.id,
                "title": cat.title[0], "title_en": cat.title[1],
                "deleted": t.files,
                "bytes": t.bytes,
                "skipped": t.skipped,
                // Предел обхода достигнут: часть файлов осталась.
                "truncated": t.truncated,
            })
        })
        .collect();
    Ok(json!({ "results": results }))
}

/// Удаляет выбранные категории. Без `confirm` ничего не происходит.
pub fn run(ids: &[String], confirm: bool) -> AppResult<Value> {
    if !confirm {
        return Err(AppError::bad_request("confirmation is required"));
    }
    let cats = chosen(ids)?;
    let base =
        local_app_data().ok_or_else(|| AppError::bad_request("cleanup works only on Windows"))?;
    {
        let mut p = progress_lock();
        if p.running {
            return Err(AppError::conflict("cleanup is already running"));
        }
        *p = Progress {
            running: true,
            ..Progress::default()
        };
    }
    let _running = Running;
    // Сначала подсчёт: без общего объёма не показать, сколько осталось.
    let now = SystemTime::now();
    for cat in &cats {
        progress_lock().title = cat.title;
        let (_, t) = measure(&base, cat, now, false, MAX_ENTRIES);
        let mut p = progress_lock();
        p.total_files += t.files;
        p.total_bytes += t.bytes;
    }
    let out = run_at(&base, ids, MAX_ENTRIES)?;
    let mut p = progress_lock();
    p.results = out["results"].clone();
    p.finished_at = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: &Path, bytes: usize) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, vec![1u8; bytes]).unwrap();
    }

    fn link_dir(target: &Path, link: &Path) {
        // `mklink` принимает только обратные косые.
        let link: PathBuf = link.components().collect();
        #[cfg(windows)]
        {
            let out = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&link)
                .arg(target)
                .output()
                .unwrap();
            assert!(out.status.success(), "could not create a junction");
        }
        #[cfg(not(windows))]
        std::os::unix::fs::symlink(target, link).unwrap();
    }

    fn category(id: &str) -> &'static Category {
        CATEGORIES.iter().find(|c| c.id == id).unwrap()
    }

    #[test]
    fn only_selected_whitelisted_files_are_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("local");
        put(&base.join("CrashDumps/a.dmp"), 10);
        put(&base.join("CrashDumps/sub/b.dmp"), 5);
        put(&base.join("Google/Chrome/User Data/Default/Cache/c"), 7);
        put(&base.join("Google/Chrome/User Data/Default/Login Data"), 3);
        put(&base.join("Microsoft/Windows/Explorer/thumbcache_32.db"), 4);
        put(&base.join("Microsoft/Windows/Explorer/other.dat"), 4);
        put(&base.join("Keep/me.txt"), 1);

        let found = scan_at(&base);
        let chrome = found.iter().find(|i| i["id"] == "chrome_cache").unwrap();
        assert_eq!(chrome["bytes"], 7);
        assert!(
            base.join("CrashDumps/a.dmp").exists(),
            "scan deletes nothing"
        );

        let ids = ["crash_dumps".into(), "thumbnails".into()];
        let out = run_at(&base, &ids, MAX_ENTRIES).unwrap();
        assert_eq!(out["results"][0]["deleted"], 2);
        assert_eq!(out["results"][0]["bytes"], 15);
        assert!(base.join("CrashDumps").is_dir(), "the root itself stays");
        assert!(!base.join("CrashDumps/sub").exists());
        assert!(!base
            .join("Microsoft/Windows/Explorer/thumbcache_32.db")
            .exists());
        assert!(base.join("Microsoft/Windows/Explorer/other.dat").exists());
        assert!(base
            .join("Google/Chrome/User Data/Default/Cache/c")
            .exists());
        assert!(base
            .join("Google/Chrome/User Data/Default/Login Data")
            .exists());
        assert!(base.join("Keep/me.txt").exists());
    }

    #[test]
    fn links_are_neither_followed_nor_removed() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("local");
        let outside = dir.path().join("outside");
        put(&outside.join("precious.txt"), 8);
        put(&base.join("CrashDumps/a.dmp"), 1);
        link_dir(&outside, &base.join("CrashDumps/link"));
        // сама папка категории — ссылка наружу
        link_dir(&outside, &base.join("Temp"));
        // ссылка посередине пути
        let wer_outside = dir.path().join("wer");
        put(&wer_outside.join("ReportQueue/r.wer"), 2);
        std::fs::create_dir_all(base.join("Microsoft/Windows")).unwrap();
        link_dir(&wer_outside, &base.join("Microsoft/Windows/WER"));

        let ids = [
            "crash_dumps".into(),
            "user_temp".into(),
            "error_reports".into(),
        ];
        let out = run_at(&base, &ids, MAX_ENTRIES).unwrap();
        assert_eq!(out["results"].as_array().unwrap().len(), 3);
        assert!(outside.join("precious.txt").exists());
        assert!(wer_outside.join("ReportQueue/r.wer").exists());
        assert!(std::fs::symlink_metadata(base.join("CrashDumps/link")).is_ok());
        assert!(!base.join("CrashDumps/a.dmp").exists());
    }

    #[test]
    fn fresh_temporary_files_and_node_folders_stay() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Temp");
        put(&root.join("fresh.tmp"), 3);
        put(&root.join("dpp-regexport-x/export.reg"), 3);
        let cat = category("user_temp");
        let mut t = Totals::default();
        sweep(&root, cat, SystemTime::now(), true, MAX_ENTRIES, &mut t);
        assert_eq!(t.files, 0);
        assert!(root.join("fresh.tmp").exists());
        // двое суток спустя свежий файл уже старый, а папка узла по-прежнему не трогается
        let later = SystemTime::now() + Duration::from_secs(2 * 24 * 3600);
        sweep(&root, cat, later, true, MAX_ENTRIES, &mut t);
        assert_eq!(t.files, 1);
        assert!(root.join("dpp-regexport-x/export.reg").exists());
    }

    #[test]
    fn unfinished_cleanup_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().to_path_buf();
        for i in 0..5 {
            put(&base.join(format!("CrashDumps/{i}.dmp")), 1);
        }
        let ids = ["crash_dumps".to_string()];
        let out = run_at(&base, &ids, 3).unwrap();
        assert_eq!(out["results"][0]["truncated"], true);
        assert_eq!(out["results"][0]["deleted"], 3);
        let out = run_at(&base, &ids, MAX_ENTRIES).unwrap();
        assert_eq!(out["results"][0]["truncated"], false);
        assert_eq!(out["results"][0]["deleted"], 2);
    }

    #[test]
    fn unknown_category_or_empty_choice_deletes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().to_path_buf();
        put(&base.join("CrashDumps/a.dmp"), 1);
        assert!(run_at(&base, &["crash_dumps".into(), "../..".into()], MAX_ENTRIES).is_err());
        assert!(run_at(&base, &[], MAX_ENTRIES).is_err());
        assert!(run(&["crash_dumps".into()], false).is_err());
        assert!(base.join("CrashDumps/a.dmp").exists());
    }
}
