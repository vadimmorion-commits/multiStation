//! «Порядок на рабочем столе» (вкладка в «Файлах», только Windows и только взрослый).
//!
//! Правила:
//! - без предпросмотра и подтверждения ничего не переносится; клиент передаёт только идентификаторы из последнего
//!   разбора, а не пути;
//! - ничего не удаляется: ярлыки «убираются» переносом в подпапку внутри папки назначения;
//! - ничего не перезаписывается (к имени добавляется номер); между дисками — только копия с проверкой SHA-256;
//! - каждый шаг сначала записывается в журнал (`<данные узла>/desktop-tidy/`), поэтому «Отменить» работает и после
//!   перезапуска, и после обрыва на середине;
//! - скрытые и системные файлы не показываются; папки, ссылки, файлы «только в облаке» и общий рабочий стол —
//!   только для просмотра.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use crate::organizer::io;
use axum::extract::{Query, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

/// Ярлык больше этого не разбирается.
const MAX_SHORTCUT_BYTES: u64 = 1 << 20;
/// Сколько прошлых переносов показывать.
const HISTORY: usize = 20;

#[derive(Debug, Clone)]
pub struct Folders {
    pub desktop: PathBuf,
    pub public_desktop: Option<PathBuf>,
    pub documents: PathBuf,
}

/// Известные папки Windows: учитывают перенос рабочего стола и «Документов» (например в OneDrive).
/// Где лежит известная папка Windows («Рабочий стол», «Документы», «Загрузки»).
#[cfg(windows)]
pub(crate) fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::SHGetKnownFolderPath;
    let mut raw: windows_sys::core::PWSTR = std::ptr::null_mut();
    // SAFETY: система выделяет строку с завершающим нулём, освобождаем её CoTaskMemFree в любом случае.
    unsafe {
        let hr = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut raw);
        let path = (hr >= 0 && !raw.is_null()).then(|| {
            let mut len = 0;
            while *raw.add(len) != 0 {
                len += 1;
            }
            PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(
                raw, len,
            )))
        });
        CoTaskMemFree(raw as *const _);
        path
    }
}

#[cfg(windows)]
pub fn known_folders() -> Option<Folders> {
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_PublicDesktop,
    };
    Some(Folders {
        desktop: known_folder(&FOLDERID_Desktop)?,
        public_desktop: known_folder(&FOLDERID_PublicDesktop),
        documents: known_folder(&FOLDERID_Documents)?,
    })
}

#[cfg(not(windows))]
pub fn known_folders() -> Option<Folders> {
    None
}

// ---------------------------------------------------------------- ярлыки

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Link {
    /// Куда ведёт ярлык (полный путь или адрес), если это удалось прочитать.
    pub target: Option<String>,
    pub args: String,
    /// Путь прочитан надёжно и это файл на обычном диске: только тогда можно сказать «не открывается».
    pub checkable: bool,
}

fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    let s = b.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]) as usize)
}

fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    let s = b.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
}

/// Строка в кодовой странице Windows (так ярлык хранит, например, русские пути). `None` — прочитать точно нельзя:
/// есть `?` (символы потеряны при записи) или байты не из этой кодовой страницы.
fn ansi_z(b: &[u8], at: usize) -> Option<String> {
    let rest = b.get(at..)?;
    let end = rest.iter().position(|c| *c == 0)?;
    let s = &rest[..end];
    if s.contains(&b'?') {
        None
    } else if s.is_ascii() {
        Some(String::from_utf8_lossy(s).into_owned())
    } else {
        decode_ansi(s)
    }
}

#[cfg(windows)]
fn decode_ansi(s: &[u8]) -> Option<String> {
    #[link(name = "kernel32")]
    extern "system" {
        fn MultiByteToWideChar(
            code_page: u32,
            flags: u32,
            bytes: *const u8,
            len: i32,
            out: *mut u16,
            out_len: i32,
        ) -> i32;
    }
    let len = i32::try_from(s.len()).ok()?;
    let mut out = vec![0u16; s.len()];
    // SAFETY: длины соответствуют буферам; 0 — CP_ACP, 8 — MB_ERR_INVALID_CHARS.
    let n = unsafe { MultiByteToWideChar(0, 8, s.as_ptr(), len, out.as_mut_ptr(), len) };
    (n > 0).then(|| String::from_utf16_lossy(&out[..n as usize]))
}

#[cfg(not(windows))]
fn decode_ansi(_: &[u8]) -> Option<String> {
    None
}

fn utf16_z(b: &[u8], at: usize) -> Option<String> {
    let mut units = Vec::new();
    let mut i = at;
    loop {
        let u = u16_at(b, i)? as u16;
        if u == 0 {
            return Some(String::from_utf16_lossy(&units));
        }
        units.push(u);
        i += 2;
    }
}

/// Разбор `.lnk` (формат MS-SHLLINK): путь из LinkInfo и аргументы. Всё сомнительное — «неизвестно».
pub fn parse_lnk(b: &[u8]) -> Link {
    parse_lnk_opt(b).unwrap_or_default()
}

fn parse_lnk_opt(b: &[u8]) -> Option<Link> {
    if u32_at(b, 0)? != 0x4C {
        return None;
    }
    let flags = u32_at(b, 0x14)?;
    let mut at = 0x4C;
    if flags & 0x1 != 0 {
        at += 2 + u16_at(b, at)?;
    }
    let mut link = Link::default();
    // ForceNoLinkInfo (0x100): блока LinkInfo быть не должно.
    if flags & 0x2 != 0 && flags & 0x100 == 0 {
        let size = u32_at(b, at)?;
        let info = b.get(at..at.checked_add(size)?)?;
        let header = u32_at(info, 4)?;
        // Только локальный путь: сетевые ярлыки не проверяются.
        if u32_at(info, 8)? & 0x1 != 0 {
            let volume = u32_at(info, 12)?;
            let fixed = u32_at(info, volume.checked_add(4)?)? == 3;
            let (base, suffix) = if header >= 0x24 {
                (
                    utf16_z(info, u32_at(info, 28)?),
                    utf16_z(info, u32_at(info, 32)?),
                )
            } else {
                (
                    ansi_z(info, u32_at(info, 16)?),
                    ansi_z(info, u32_at(info, 24)?),
                )
            };
            if let (Some(base), Some(suffix)) = (base, suffix) {
                let target = if suffix.is_empty() {
                    base
                } else {
                    format!("{}\\{suffix}", base.trim_end_matches('\\'))
                };
                if !target.is_empty() {
                    link.target = Some(target);
                    link.checkable = fixed;
                }
            }
        }
        at = at.checked_add(size)?;
    }
    let unicode = flags & 0x80 != 0;
    for bit in [0x4, 0x8, 0x10, 0x20] {
        if flags & bit == 0 {
            continue;
        }
        let count = u16_at(b, at)?;
        let width = if unicode { 2 } else { 1 };
        let data = b.get(at + 2..at + 2 + count * width)?;
        if bit == 0x20 {
            link.args = if unicode {
                let units: Vec<u16> = data
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes(*c))
                    .collect();
                String::from_utf16_lossy(&units)
            } else {
                String::from_utf8_lossy(data).into_owned()
            };
        }
        at += 2 + count * width;
    }
    // Путь из переменных окружения (0x200) и «объявленные» ярлыки установщика (0x1000): LinkInfo не главный.
    if flags & (0x200 | 0x1000) != 0 {
        link.target = None;
        link.checkable = false;
    }
    Some(link)
}

fn parse_url(b: &[u8]) -> Link {
    let text = String::from_utf8_lossy(b);
    Link {
        target: text
            .lines()
            .find_map(|l| l.trim().strip_prefix("URL="))
            .filter(|u| !u.is_empty())
            .map(str::to_string),
        ..Link::default()
    }
}

/// Цели точно нет: диск на месте и постоянный, а файла на нём нет (отказ в доступе не в счёт).
fn target_missing(target: &str) -> bool {
    let path = Path::new(target);
    if !path.is_absolute() || target.starts_with(r"\\") {
        return false;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
        let Some(drive) = target.get(..2) else {
            return false;
        };
        let root: Vec<u16> = format!("{drive}\\").encode_utf16().chain([0]).collect();
        // SAFETY: строка с завершающим нулём живёт до конца вызова; 3 — DRIVE_FIXED.
        if unsafe { GetDriveTypeW(root.as_ptr()) } != 3 {
            return false;
        }
    }
    matches!(std::fs::metadata(io::long_path(path)), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

// ---------------------------------------------------------------- разбор

#[derive(Debug, Clone)]
pub struct Item {
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub kind: &'static str,
    pub size: u64,
    pub mtime: i64,
    /// Почему только просмотр: `public`, `folder`, `cloud`, `link`, `self`.
    pub locked: Option<&'static str>,
    pub target: Option<String>,
    pub duplicate_of: Option<String>,
    /// На этот файл ведёт ярлык с рабочего стола: после переноса он перестанет открываться.
    pub has_shortcut: bool,
}

/// Что сделать с предметом: `remove` — убрать ярлык, `move` — перенести файл.
fn action_of(item: &Item) -> &'static str {
    if item.locked.is_some() {
        "none"
    } else if is_shortcut(&item.name) {
        "remove"
    } else {
        "move"
    }
}

fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .unwrap_or_default()
}

fn is_shortcut(name: &str) -> bool {
    matches!(extension(name).as_str(), "lnk" | "url")
}

/// Тип обычного файла по расширению.
pub fn kind_of(name: &str) -> &'static str {
    let lower = name.to_lowercase();
    match extension(name).as_str() {
        "msi" | "msix" | "msixbundle" | "appx" | "appxbundle" => "installer",
        // Одиночный exe на столе может быть самой программой: установщиком считаем только по имени.
        "exe"
            if ["setup", "install", "distr", "установ"]
                .iter()
                .any(|w| lower.contains(w)) =>
        {
            "installer"
        }
        "pdf" | "doc" | "docx" | "odt" | "rtf" | "txt" | "md" | "djvu" => "document",
        "xls" | "xlsx" | "xlsm" | "ods" | "csv" => "spreadsheet",
        "ppt" | "pptx" | "pps" | "ppsx" | "odp" => "presentation",
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "heic" | "tif" | "tiff" | "svg" => {
            "picture"
        }
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" | "3gp" => "video",
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" => "archive",
        _ => "other",
    }
}

#[cfg(windows)]
fn attributes(meta: &std::fs::Metadata) -> u32 {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes()
}

#[cfg(not(windows))]
fn attributes(_: &std::fs::Metadata) -> u32 {
    0
}

/// Скрытые, системные и служебные файлы не показываются вовсе.
fn hidden(name: &str, attrs: u32) -> bool {
    attrs & (0x2 | 0x4) != 0
        || name.starts_with("~$")
        || name.eq_ignore_ascii_case("desktop.ini")
        || name.eq_ignore_ascii_case("thumbs.db")
        || (cfg!(not(windows)) && name.starts_with('.'))
}

/// Файл «только в облаке»: OFFLINE, RECALL_ON_OPEN, RECALL_ON_DATA_ACCESS.
fn cloud_only(attrs: u32) -> bool {
    attrs & (0x1000 | 0x4_0000 | 0x40_0000) != 0
}

fn mtime_of(meta: &std::fs::Metadata) -> i64 {
    meta.modified().map(io::unix_secs).unwrap_or(0)
}

fn item_id(path: &Path, size: u64, mtime: i64) -> String {
    let mut h = Sha256::new();
    h.update(path.to_string_lossy().as_bytes());
    h.update(size.to_le_bytes());
    h.update(mtime.to_le_bytes());
    h.finalize()[..12]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn list_dir(dir: &Path, public: bool, out: &mut Vec<(Item, Link)>) -> std::io::Result<()> {
    let own_exe = std::env::current_exe().ok();
    for entry in std::fs::read_dir(io::long_path(dir))?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // Метаданные самой записи: по ссылке не проходим.
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let attrs = attributes(&meta);
        if hidden(&name, attrs) {
            continue;
        }
        let path = dir.join(&name);
        let locked = if public {
            Some("public")
        } else if meta.file_type().is_symlink() {
            Some("link")
        } else if meta.is_dir() {
            Some("folder")
        } else if cloud_only(attrs) {
            Some("cloud")
        } else if own_exe.as_deref() == Some(path.as_path()) {
            Some("self")
        } else {
            None
        };
        let size = if meta.is_file() { meta.len() } else { 0 };
        let mut link = Link::default();
        let kind = if meta.is_dir() {
            "folder"
        } else if is_shortcut(&name) {
            // Чтение файла «только в облаке» скачало бы его.
            if meta.is_file() && !cloud_only(attrs) && size <= MAX_SHORTCUT_BYTES {
                if let Ok(bytes) = std::fs::read(io::long_path(&path)) {
                    link = if extension(&name) == "url" {
                        parse_url(&bytes)
                    } else {
                        parse_lnk(&bytes)
                    };
                }
            }
            "shortcut"
        } else {
            kind_of(&name)
        };
        let mtime = mtime_of(&meta);
        out.push((
            Item {
                id: item_id(&path, size, mtime),
                path,
                name,
                kind,
                size,
                mtime,
                locked,
                target: link.target.clone(),
                duplicate_of: None,
                has_shortcut: false,
            },
            link,
        ));
    }
    Ok(())
}

fn display_name(name: &str) -> &str {
    if is_shortcut(name) {
        &name[..name.len() - 4]
    } else {
        name
    }
}

/// Только чтение: что лежит на столе (верхний уровень).
pub fn scan_dirs(desktop: &Path, public: Option<&Path>) -> AppResult<Vec<Item>> {
    let mut found = Vec::new();
    list_dir(desktop, false, &mut found)
        .map_err(|e| AppError::internal(format!("cannot read the desktop: {e}")))?;
    if let Some(public) = public {
        let _ = list_dir(public, true, &mut found);
    }
    // Порядок задаёт, какой из одинаковых ярлыков остаётся «основным»: общий, затем самое короткое имя.
    found.sort_by_key(|(i, _)| {
        (
            i.locked != Some("public"),
            i.name.chars().count(),
            i.name.to_lowercase(),
        )
    });
    let mut seen: HashMap<(String, String), String> = HashMap::new();
    let mut targets: HashSet<String> = HashSet::new();
    for (item, link) in &mut found {
        if item.kind != "shortcut" {
            continue;
        }
        let Some(target) = &link.target else {
            continue;
        };
        targets.insert(target.to_lowercase());
        let key = (target.to_lowercase(), link.args.clone());
        match seen.get(&key) {
            Some(first) => {
                if item.locked.is_none() {
                    item.kind = "duplicate";
                    item.duplicate_of = Some(first.clone());
                }
            }
            None => {
                seen.insert(key, display_name(&item.name).to_string());
            }
        }
        if item.locked.is_none() && link.checkable && target_missing(target) {
            item.kind = "broken";
        }
    }
    let mut out: Vec<Item> = found.into_iter().map(|(i, _)| i).collect();
    for item in &mut out {
        item.has_shortcut = item.kind != "shortcut"
            && targets.contains(&item.path.to_string_lossy().to_lowercase());
    }
    out.sort_by_key(|i| i.name.to_lowercase());
    Ok(out)
}

// ---------------------------------------------------------------- назначение и план

fn subfolder(kind: &str, ru: bool) -> &'static str {
    let [r, e] = match kind {
        "shortcut" | "broken" | "duplicate" => ["Убранные ярлыки", "Removed shortcuts"],
        "installer" => ["Установщики", "Installers"],
        "document" => ["Документы", "Documents"],
        "spreadsheet" => ["Таблицы", "Spreadsheets"],
        "presentation" => ["Презентации", "Presentations"],
        "picture" => ["Картинки", "Pictures"],
        "video" => ["Видео", "Videos"],
        "archive" => ["Архивы", "Archives"],
        _ => ["Прочее", "Other"],
    };
    if ru {
        r
    } else {
        e
    }
}

fn root_name(ru: bool, date: &str) -> String {
    if ru {
        format!("С рабочего стола {date}")
    } else {
        format!("From desktop {date}")
    }
}

fn bad_dest(message: &str) -> AppError {
    AppError::bad_request(message).with_code("bad_destination")
}

/// Папка назначения: существующая, не системная, не внутри рабочего стола и не внутри `blocked`.
pub fn check_dest(
    dest: &Path,
    desktops: &[&Path],
    blocked: &[PathBuf],
    data_dir: &Path,
) -> AppResult<PathBuf> {
    let guard = io::PathGuard::new(&[dest.to_path_buf()], Some(data_dir)).map_err(|e| match e {
        io::IoError::NotFound(_) => bad_dest("Такой папки нет"),
        _ => bad_dest("В эту папку переносить нельзя"),
    })?;
    let dest = guard.roots()[0].clone();
    let canon = |p: &Path| {
        std::fs::canonicalize(p)
            .map(|c| io::strip_long_path(&c))
            .unwrap_or_else(|_| p.to_path_buf())
    };
    if desktops.iter().any(|d| io::path_within(&dest, &canon(d))) {
        return Err(bad_dest("Папка назначения не может быть на рабочем столе"));
    }
    if blocked.iter().any(|b| io::path_within(&dest, &canon(b))) {
        return Err(bad_dest("Это служебная папка программ"));
    }
    Ok(dest)
}

/// Настройки и данные программ: туда тоже не переносим (среди них и «Автозагрузка»).
fn app_data_folders() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = ["APPDATA", "LOCALAPPDATA"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .collect();
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        out.push(PathBuf::from(profile).join("AppData"));
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Op {
    pub name: String,
    pub from: PathBuf,
    pub to: PathBuf,
    pub action: String,
    pub size: u64,
    pub mtime: i64,
    /// `planned`, `moving`, `done`, `failed`, `undoing`, `undone`, `undo_failed`.
    pub state: String,
    #[serde(default)]
    pub error: Option<String>,
    /// Куда «Отменить» начало возвращать: после обрыва там может остаться недописанная или уже готовая копия.
    #[serde(default)]
    pub back: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Batch {
    pub id: String,
    pub created_at: String,
    pub dest: PathBuf,
    /// `running`, `applied`, `partial`, `undone`.
    pub state: String,
    pub ops: Vec<Op>,
    #[serde(default)]
    pub created_dirs: Vec<PathBuf>,
}

/// План переноса выбранного; `items` — последний разбор, `dest` уже проверен [`check_dest`].
pub fn plan(
    items: &[Item],
    ids: &[String],
    dest: &Path,
    ru: bool,
    date: &str,
) -> AppResult<Vec<Op>> {
    if ids.is_empty() {
        return Err(AppError::bad_request("nothing is selected"));
    }
    let root = dest.join(root_name(ru, date));
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for id in ids {
        if !seen.insert(id) {
            continue;
        }
        let item = items.iter().find(|i| &i.id == id).ok_or_else(|| {
            AppError::conflict("Список устарел, разберите стол заново").with_code("stale_scan")
        })?;
        if item.locked.is_some() {
            return Err(AppError::bad_request("this item can only be viewed"));
        }
        let folder = root.join(subfolder(item.kind, ru));
        out.push(Op {
            name: item.name.clone(),
            from: item.path.clone(),
            to: io::unique_name(&folder, &item.name)?,
            action: action_of(item).to_string(),
            size: item.size,
            mtime: item.mtime,
            state: "planned".into(),
            error: None,
            back: None,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------- журнал, перенос и отмена

fn journal_file(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("batch-{id}.json"))
}

/// Запись через временный файл: после обрыва остаётся либо старая, либо новая версия.
fn save(dir: &Path, batch: &Batch) -> std::io::Result<()> {
    use std::io::Write;
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("batch-{}.tmp", batch.id));
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(&serde_json::to_vec(batch)?)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, journal_file(dir, &batch.id))
}

fn load(dir: &Path, id: &str) -> Option<Batch> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return None;
    }
    serde_json::from_slice(&std::fs::read(journal_file(dir, id)).ok()?).ok()
}

/// Прошлые переносы, новые первыми.
pub fn batches(dir: &Path) -> Vec<Batch> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<Batch> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            load(dir, name.strip_prefix("batch-")?.strip_suffix(".json")?)
        })
        .collect();
    out.sort_by(|a, b| b.id.cmp(&a.id));
    out
}

/// Перенос между дисками: проверенная копия, затем удаление исходника; не удалился — копия убирается.
fn copy_then_remove(from: &Path, to: &Path) -> Result<(), io::IoError> {
    io::copy_verified(from, to)?;
    if let Err(e) = std::fs::remove_file(io::long_path(from)) {
        let _ = std::fs::remove_file(io::long_path(to));
        return Err(io::classify(e, from));
    }
    Ok(())
}

fn move_file(from: &Path, to: &Path) -> Result<(), io::IoError> {
    match io::rename_noreplace(from, to) {
        Ok(()) => Ok(()),
        Err(e) if io::is_cross_device(&e) => copy_then_remove(from, to),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(io::IoError::Exists(to.to_path_buf()))
        }
        Err(e) => Err(io::classify(e, from)),
    }
}

/// Файл тот же, что при разборе, и его можно переносить.
fn unchanged(path: &Path, size: u64, mtime: i64) -> bool {
    std::fs::symlink_metadata(io::long_path(path)).is_ok_and(|m| {
        m.is_file() && !cloud_only(attributes(&m)) && m.len() == size && mtime_of(&m) == mtime
    })
}

fn apply_one(batch_dir: &Path, batch: &mut Batch, i: usize) -> Result<(), String> {
    let op = batch.ops[i].clone();
    if !unchanged(&op.from, op.size, op.mtime) {
        return Err("changed".into());
    }
    let folder = op.to.parent().ok_or("io")?;
    let created = io::ensure_dir(folder).map_err(|e| e.code().to_string())?;
    batch.created_dirs.extend(created);
    let name = op
        .to
        .file_name()
        .ok_or("io")?
        .to_string_lossy()
        .into_owned();
    let to = io::unique_name(folder, &name).map_err(|e| e.code().to_string())?;
    batch.ops[i].to = to.clone();
    batch.ops[i].state = "moving".into();
    // Нет записи в журнале — нет переноса.
    save(batch_dir, batch).map_err(|_| "journal")?;
    move_file(&op.from, &to).map_err(|e| e.code().to_string())
}

/// Выполняет план. Ошибка одного файла не останавливает остальные.
pub fn apply(batch_dir: &Path, dest: &Path, ops: Vec<Op>) -> AppResult<Batch> {
    let mut batch = Batch {
        id: format!(
            "{}-{}",
            chrono::Utc::now().format("%Y%m%d%H%M%S%3f"),
            uuid::Uuid::new_v4().simple()
        ),
        created_at: chrono::Utc::now().to_rfc3339(),
        dest: dest.to_path_buf(),
        state: "running".into(),
        ops,
        created_dirs: Vec::new(),
    };
    save(batch_dir, &batch)
        .map_err(|e| AppError::internal(format!("cannot write the journal: {e}")))?;
    for i in 0..batch.ops.len() {
        match apply_one(batch_dir, &mut batch, i) {
            Ok(()) => batch.ops[i].state = "done".into(),
            Err(code) => {
                batch.ops[i].state = "failed".into();
                batch.ops[i].error = Some(code);
            }
        }
        let _ = save(batch_dir, &batch);
    }
    batch.state = if batch.ops.iter().all(|o| o.state == "done") {
        "applied"
    } else {
        "partial"
    }
    .into();
    let _ = save(batch_dir, &batch);
    Ok(batch)
}

fn same_content(a: &Path, b: &Path) -> bool {
    matches!((io::hash_file(a), io::hash_file(b)), (Ok(x), Ok(y)) if x == y)
}

/// Недописанная копия переноса между дисками (наш временный файл рядом с назначением).
fn drop_part(target: &Path) {
    let _ = std::fs::remove_file(io::long_path(&io::part_path(target)));
}

fn undo_one(batch_dir: &Path, batch: &mut Batch, i: usize) -> Result<(), String> {
    let op = batch.ops[i].clone();
    // Обрыв посреди переноса между дисками мог оставить недописанную копию — и там, и при прошлой отмене.
    drop_part(&op.to);
    if let Some(back) = &op.back {
        drop_part(back);
        // Прошлая отмена успела скопировать, но не убрала копию из папки назначения: второй копии не нужно.
        if io::exists(back) && io::exists(&op.to) && same_content(back, &op.to) {
            return std::fs::remove_file(io::long_path(&op.to)).map_err(|_| "io".into());
        }
    }
    let (at_from, at_to) = (io::exists(&op.from), io::exists(&op.to));
    if !at_to {
        return if at_from {
            Ok(())
        } else {
            Err("missing".into())
        };
    }
    let mut back = op.from.clone();
    if at_from {
        let interrupted = op.state == "moving" || op.state == "undoing";
        if interrupted && same_content(&op.from, &op.to) {
            // Две одинаковые копии после обрыва: остаётся та, что на столе.
            return std::fs::remove_file(io::long_path(&op.to)).map_err(|_| "io".into());
        }
        if interrupted && !unchanged(&op.to, op.size, op.mtime) {
            // Перенос не состоялся, а в папке назначения чужой файл: его не трогаем.
            return Ok(());
        }
        // На старом месте появился новый файл: возвращаем под свободным именем.
        let folder = op.from.parent().ok_or("io")?;
        back = io::unique_name(folder, &op.name).map_err(|e| e.code().to_string())?;
    }
    if let Some(folder) = back.parent() {
        io::ensure_dir(folder).map_err(|e| e.code().to_string())?;
    }
    batch.ops[i].state = "undoing".into();
    batch.ops[i].back = Some(back.clone());
    save(batch_dir, batch).map_err(|_| "journal")?;
    move_file(&op.to, &back).map_err(|e| e.code().to_string())
}

/// Возвращает всё на места. Что не получилось, остаётся в журнале, и отмену можно повторить.
pub fn undo(batch_dir: &Path, id: &str) -> AppResult<Batch> {
    let mut batch =
        load(batch_dir, id).ok_or_else(|| AppError::not_found("Такого переноса нет в журнале"))?;
    for i in (0..batch.ops.len()).rev() {
        // Неудавшийся перенос возвращать не надо, но его недописанная копия могла остаться (и не дала бы убрать
        // созданную папку).
        if batch.ops[i].state == "failed" {
            drop_part(&batch.ops[i].to);
        }
        if !matches!(
            batch.ops[i].state.as_str(),
            "moving" | "done" | "undoing" | "undo_failed"
        ) {
            continue;
        }
        match undo_one(batch_dir, &mut batch, i) {
            Ok(()) => {
                batch.ops[i].state = "undone".into();
                batch.ops[i].error = None;
            }
            Err(code) => {
                batch.ops[i].state = "undo_failed".into();
                batch.ops[i].error = Some(code);
            }
        }
        let _ = save(batch_dir, &batch);
    }
    if batch.ops.iter().any(|o| o.state == "undo_failed") {
        batch.state = "partial".into();
    } else {
        batch.state = "undone".into();
        // Только пустые папки, созданные этим переносом, сначала самые глубокие.
        let mut dirs = batch.created_dirs.clone();
        dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
        for dir in dirs {
            let _ = std::fs::remove_dir(io::long_path(&dir));
        }
    }
    save(batch_dir, &batch)
        .map_err(|e| AppError::internal(format!("cannot write the journal: {e}")))?;
    Ok(batch)
}

// ---------------------------------------------------------------- API

#[derive(Default)]
struct Session {
    items: Vec<Item>,
    /// Показанный, но ещё не подтверждённый план: (идентификатор, папка назначения, шаги).
    plan: Option<(String, PathBuf, Vec<Op>)>,
}

static SESSIONS: Mutex<Option<HashMap<PathBuf, Session>>> = Mutex::new(None);
/// Перенос и отмена не идут одновременно.
static WORK: Mutex<()> = Mutex::new(());

fn with_session<T>(data_dir: &Path, f: impl FnOnce(&mut Session) -> T) -> T {
    let mut all = SESSIONS.lock().unwrap_or_else(|p| p.into_inner());
    f(all
        .get_or_insert_with(HashMap::new)
        .entry(data_dir.to_path_buf())
        .or_default())
}

fn work_lock() -> AppResult<MutexGuard<'static, ()>> {
    match WORK.try_lock() {
        Ok(g) => Ok(g),
        Err(std::sync::TryLockError::Poisoned(p)) => Ok(p.into_inner()),
        Err(std::sync::TryLockError::WouldBlock) => {
            Err(AppError::conflict("Перенос уже выполняется, подождите"))
        }
    }
}

fn require_adult(node: &Arc<Node>) -> AppResult<()> {
    if crate::location::current_role(node) != "adult" {
        return Err(AppError::forbidden(
            "section is closed in the child profile",
        ));
    }
    Ok(())
}

fn folders() -> AppResult<Folders> {
    known_folders().ok_or_else(|| AppError::bad_request("desktop tidying works only on Windows"))
}

fn journal_dir(node: &Node) -> PathBuf {
    node.data_dir.join("desktop-tidy")
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> AppResult<T> + Send + 'static,
) -> AppResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| AppError::internal(format!("desktop task: {e}")))?
}

fn iso(secs: i64) -> String {
    chrono::DateTime::<chrono::Utc>::from_timestamp(secs, 0)
        .map(|t| t.to_rfc3339())
        .unwrap_or_default()
}

fn show(p: &Path) -> String {
    io::strip_long_path(p).to_string_lossy().into_owned()
}

fn batch_json(b: &Batch) -> Value {
    json!({
        "id": b.id,
        "created_at": b.created_at,
        "dest": show(&b.dest),
        "state": b.state,
        "moved": b.ops.iter().filter(|o| matches!(o.state.as_str(), "done" | "moving" | "undoing" | "undo_failed")).count(),
        "total": b.ops.len(),
        "problems": b.ops.iter().filter(|o| o.error.is_some()).map(|o| json!({ "name": o.name, "error": o.error })).collect::<Vec<_>>(),
    })
}

#[derive(Deserialize)]
pub struct LangQuery {
    #[serde(default)]
    lang: String,
}

/// GET /api/desktop-tidy — разбор рабочего стола и прошлые переносы. Ничего не меняет.
pub async fn scan(
    State(node): State<Arc<Node>>,
    Query(q): Query<LangQuery>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    let ru = q.lang != "en";
    blocking(move || {
        let history: Vec<Value> = batches(&journal_dir(&node))
            .iter()
            .take(HISTORY)
            .map(batch_json)
            .collect();
        let Some(f) = known_folders() else {
            return Ok(Json(json!({ "supported": false, "items": [], "batches": history })));
        };
        let items = scan_dirs(&f.desktop, f.public_desktop.as_deref())?;
        let list: Vec<Value> = items
            .iter()
            .map(|i| {
                json!({
                    "id": i.id, "name": i.name, "kind": i.kind, "size": i.size,
                    "modified": iso(i.mtime), "action": action_of(i), "locked": i.locked,
                    "folder": i.locked.is_none().then(|| subfolder(i.kind, ru)),
                    "target": i.target, "duplicate_of": i.duplicate_of, "has_shortcut": i.has_shortcut,
                })
            })
            .collect();
        with_session(&node.data_dir, |s| {
            s.items = items;
            s.plan = None;
        });
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        Ok(Json(json!({
            "supported": true,
            "desktop": show(&f.desktop),
            "documents": show(&f.documents),
            "root_name": root_name(ru, &today),
            "items": list,
            "batches": history,
        })))
    })
    .await
}

#[derive(Deserialize)]
pub struct PreviewBody {
    ids: Vec<String>,
    /// Своя папка назначения; пусто — «Документы».
    #[serde(default)]
    dest: String,
    #[serde(default)]
    lang: String,
}

/// POST /api/desktop-tidy/preview — что именно и куда будет перенесено.
pub async fn preview(
    State(node): State<Arc<Node>>,
    Json(body): Json<PreviewBody>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    blocking(move || {
        let f = folders()?;
        let chosen = body.dest.trim().trim_matches('"');
        let dest = if chosen.is_empty() {
            f.documents.clone()
        } else {
            PathBuf::from(chosen)
        };
        let mut desktops = vec![f.desktop.as_path()];
        desktops.extend(f.public_desktop.as_deref());
        let dest = check_dest(&dest, &desktops, &app_data_folders(), &node.data_dir)?;
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let plan_id = uuid::Uuid::new_v4().to_string();
        let ops = with_session(&node.data_dir, |s| {
            let ops = plan(&s.items, &body.ids, &dest, body.lang != "en", &today)?;
            s.plan = Some((plan_id.clone(), dest.clone(), ops.clone()));
            Ok::<_, AppError>(ops)
        })?;
        Ok(Json(json!({
            "plan_id": plan_id,
            "dest": show(&dest),
            "bytes": ops.iter().map(|o| o.size).sum::<u64>(),
            "ops": ops.iter().map(|o| json!({
                "name": o.name, "action": o.action, "from": show(&o.from), "to": show(&o.to),
            })).collect::<Vec<_>>(),
        })))
    })
    .await
}

#[derive(Deserialize)]
pub struct ApplyBody {
    plan_id: String,
    #[serde(default)]
    confirm: bool,
}

/// POST /api/desktop-tidy/apply — выполнить показанный план.
pub async fn apply_plan(
    State(node): State<Arc<Node>>,
    Json(body): Json<ApplyBody>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    if !body.confirm {
        return Err(AppError::bad_request("confirmation is required"));
    }
    blocking(move || {
        let _work = work_lock()?;
        let (dest, ops) = with_session(&node.data_dir, |s| match &s.plan {
            Some((id, _, _)) if *id == body.plan_id => s.plan.take().map(|(_, d, o)| (d, o)),
            _ => None,
        })
        .ok_or_else(|| {
            AppError::conflict("Список устарел, разберите стол заново").with_code("stale_scan")
        })?;
        let batch = apply(&journal_dir(&node), &dest, ops)?;
        Ok(Json(batch_json(&batch)))
    })
    .await
}

#[derive(Deserialize)]
pub struct UndoBody {
    batch_id: String,
}

/// POST /api/desktop-tidy/undo — вернуть всё из одного переноса на место.
pub async fn undo_batch(
    State(node): State<Arc<Node>>,
    Json(body): Json<UndoBody>,
) -> AppResult<Json<Value>> {
    require_adult(&node)?;
    blocking(move || {
        let _work = work_lock()?;
        let batch = undo(&journal_dir(&node), &body.batch_id)?;
        Ok(Json(batch_json(&batch)))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// Ярлык в формате MS-SHLLINK с LinkInfo (ANSI) и аргументами.
    fn lnk(target: &str, args: &str, drive_type: u32) -> Vec<u8> {
        let mut b = vec![0u8; 0x4C];
        b[0] = 0x4C;
        b[0x14..0x18].copy_from_slice(&(0x2u32 | 0x20 | 0x80).to_le_bytes());
        let base = target.len() + 1;
        let size = 28 + 16 + base + 1;
        for v in [size, 28, 1, 28, 44, 0, 44 + base] {
            b.extend((v as u32).to_le_bytes());
        }
        for v in [16u32, drive_type, 0, 16] {
            b.extend(v.to_le_bytes());
        }
        b.extend(target.as_bytes());
        b.extend([0, 0]);
        b.extend((args.encode_utf16().count() as u16).to_le_bytes());
        b.extend(args.encode_utf16().flat_map(u16::to_le_bytes));
        b
    }

    struct Desk {
        _tmp: tempfile::TempDir,
        desktop: PathBuf,
        public: PathBuf,
        dest: PathBuf,
        data: PathBuf,
    }

    fn desk() -> Desk {
        let tmp = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(tmp.path()).unwrap();
        let base = io::strip_long_path(&base);
        let d = Desk {
            desktop: base.join("Desktop"),
            public: base.join("Public"),
            dest: base.join("Documents"),
            data: base.join("data"),
            _tmp: tmp,
        };
        for p in [&d.desktop, &d.public, &d.dest, &d.data] {
            std::fs::create_dir_all(p).unwrap();
        }
        d
    }

    fn find<'a>(items: &'a [Item], name: &str) -> &'a Item {
        items.iter().find(|i| i.name == name).unwrap()
    }

    fn ids(items: &[Item], names: &[&str]) -> Vec<String> {
        names.iter().map(|n| find(items, n).id.clone()).collect()
    }

    #[test]
    fn files_are_sorted_by_type() {
        for (name, kind) in [
            ("a.DOCX", "document"),
            ("заметка.txt", "document"),
            ("b.xlsx", "spreadsheet"),
            ("c.pptx", "presentation"),
            ("d.JPG", "picture"),
            ("e.mp4", "video"),
            ("f.zip", "archive"),
            ("g.msi", "installer"),
            ("ChromeSetup.exe", "installer"),
            ("tool.exe", "other"),
            ("noext", "other"),
        ] {
            assert_eq!(kind_of(name), kind, "{name}");
        }
    }

    #[test]
    fn scan_lists_top_level_and_locks_folders_and_public() {
        let d = desk();
        put(&d.desktop.join("a.txt"), "a");
        put(&d.desktop.join("Папка/inner.txt"), "b");
        put(&d.desktop.join("desktop.ini"), "c");
        put(&d.desktop.join("~$a.docx"), "c");
        put(&d.public.join("common.pdf"), "d");
        let items = scan_dirs(&d.desktop, Some(&d.public)).unwrap();
        let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(names, ["a.txt", "common.pdf", "Папка"]);
        assert_eq!(find(&items, "Папка").locked, Some("folder"));
        assert_eq!(find(&items, "common.pdf").locked, Some("public"));
        for locked in ["Папка", "common.pdf"] {
            let e = plan(&items, &ids(&items, &[locked]), &d.dest, true, "2026-01-01").unwrap_err();
            assert_eq!(e.status, axum::http::StatusCode::BAD_REQUEST);
        }
        let e = plan(&items, &["../../x".into()], &d.dest, true, "2026-01-01").unwrap_err();
        assert_eq!(e.code, Some("stale_scan"));
    }

    #[test]
    fn cloud_and_hidden_attributes_are_respected() {
        assert!(cloud_only(0x40_0000) && cloud_only(0x4_0000) && cloud_only(0x1000));
        assert!(!cloud_only(0x20 | 0x400));
        assert!(hidden("a", 0x2) && hidden("a", 0x4) && !hidden("a", 0x20));
    }

    #[test]
    fn shortcuts_broken_and_duplicates() {
        let d = desk();
        let program = d.desktop.parent().unwrap().join("app.exe");
        put(&program, "x");
        let gone = d.desktop.parent().unwrap().join("gone.exe");
        let program = program.to_str().unwrap();
        let gone = gone.to_str().unwrap();
        // Временная папка с не-ASCII символами: ANSI-путь ярлыка был бы «неизвестен».
        if !program.is_ascii() {
            return;
        }
        for (name, bytes) in [
            ("App.lnk", lnk(program, "", 3)),
            ("App - copy.lnk", lnk(program, "", 3)),
            ("App profile.lnk", lnk(program, "--profile 2", 3)),
            ("Gone.lnk", lnk(gone, "", 3)),
            ("Usb.lnk", lnk(gone, "-u", 2)),
            ("Junk.lnk", b"not a link".to_vec()),
        ] {
            std::fs::write(d.desktop.join(name), bytes).unwrap();
        }
        let items = scan_dirs(&d.desktop, None).unwrap();
        assert_eq!(find(&items, "App.lnk").kind, "shortcut");
        assert_eq!(find(&items, "App - copy.lnk").kind, "duplicate");
        assert_eq!(
            find(&items, "App - copy.lnk").duplicate_of.as_deref(),
            Some("App")
        );
        assert_eq!(find(&items, "App profile.lnk").kind, "shortcut");
        assert_eq!(find(&items, "Gone.lnk").kind, "broken");
        assert_eq!(
            find(&items, "Usb.lnk").kind,
            "shortcut",
            "съёмный диск не проверяется"
        );
        assert_eq!(find(&items, "Junk.lnk").kind, "shortcut");
        assert_eq!(action_of(find(&items, "Gone.lnk")), "remove");
    }

    #[test]
    fn broken_link_bytes_do_not_panic() {
        let good = lnk(r"C:\a\b.exe", "-x", 3);
        for n in 0..good.len() {
            parse_lnk(&good[..n]);
        }
        assert_eq!(parse_lnk(&good).target.as_deref(), Some(r"C:\a\b.exe"));
        assert_eq!(
            parse_url(b"[InternetShortcut]\r\nURL=https://example.org/\r\n")
                .target
                .as_deref(),
            Some("https://example.org/")
        );
    }

    /// Ярлыки, созданные самой Windows во временной папке, в том числе с русским путём.
    #[cfg(windows)]
    #[test]
    fn real_windows_shortcuts_are_read() {
        let d = desk();
        let target = d.dest.join("Моя программа.exe");
        put(&target, "x");
        let quote = |p: &Path| p.to_string_lossy().replace('\'', "''");
        let script = format!(
            "$ws=New-Object -ComObject WScript.Shell; foreach($n in 'a.lnk','b.lnk'){{ \
             $s=$ws.CreateShortcut((Join-Path '{}' $n)); $s.TargetPath='{}'; $s.Arguments='-x'; $s.Save() }}",
            quote(&d.desktop),
            quote(&target)
        );
        let ok = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let link = parse_lnk(&std::fs::read(d.desktop.join("a.lnk")).unwrap());
        // Кодовая страница без русских букв: путь неизвестен, и это тоже правильный ответ.
        let Some(read) = link.target.clone() else {
            return;
        };
        assert!(read.ends_with("Моя программа.exe"), "{read}");
        assert_eq!(link.args, "-x");
        assert!(link.checkable);
        let items = scan_dirs(&d.desktop, None).unwrap();
        assert_eq!(find(&items, "b.lnk").kind, "duplicate");
        std::fs::remove_file(&target).unwrap();
        let items = scan_dirs(&d.desktop, None).unwrap();
        assert_eq!(find(&items, "a.lnk").kind, "broken");
    }

    #[test]
    fn move_never_overwrites_and_undo_returns_everything() {
        let d = desk();
        put(&d.desktop.join("a.txt"), "new");
        put(&d.desktop.join("t.xlsx"), "table");
        let old = d.dest.join("С рабочего стола 2026-01-01/Документы/a.txt");
        put(&old, "old");
        let items = scan_dirs(&d.desktop, None).unwrap();
        let ops = plan(
            &items,
            &ids(&items, &["a.txt", "t.xlsx"]),
            &d.dest,
            true,
            "2026-01-01",
        )
        .unwrap();
        assert!(ops[0].to.ends_with("Документы/a (2).txt"));
        let batch = apply(&d.data, &d.dest, ops).unwrap();
        assert_eq!(batch.state, "applied");
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "old");
        assert!(!d.desktop.join("a.txt").exists());

        // После «перезапуска» всё берётся из журнала на диске. На старом месте появился новый файл.
        put(&d.desktop.join("a.txt"), "other");
        assert_eq!(batches(&d.data).len(), 1);
        let undone = undo(&d.data, &batch.id).unwrap();
        assert_eq!(undone.state, "undone");
        assert_eq!(
            std::fs::read_to_string(d.desktop.join("a.txt")).unwrap(),
            "other"
        );
        assert_eq!(
            std::fs::read_to_string(d.desktop.join("a (2).txt")).unwrap(),
            "new"
        );
        assert_eq!(
            std::fs::read_to_string(d.desktop.join("t.xlsx")).unwrap(),
            "table"
        );
        assert!(!d.dest.join("С рабочего стола 2026-01-01/Таблицы").exists());
        assert!(old.exists(), "чужие файлы и их папки остаются");
    }

    #[test]
    fn a_changed_or_missing_file_fails_alone_and_undo_can_be_repeated() {
        let d = desk();
        put(&d.desktop.join("a.txt"), "a");
        put(&d.desktop.join("b.txt"), "b");
        put(&d.desktop.join("c.txt"), "c");
        let items = scan_dirs(&d.desktop, None).unwrap();
        let ops = plan(
            &items,
            &ids(&items, &["a.txt", "b.txt", "c.txt"]),
            &d.dest,
            false,
            "2026-01-01",
        )
        .unwrap();
        put(&d.desktop.join("b.txt"), "changed since the scan");
        let batch = apply(&d.data, &d.dest, ops).unwrap();
        assert_eq!(batch.state, "partial");
        assert_eq!(batch.ops[1].error.as_deref(), Some("changed"));
        assert!(d.desktop.join("b.txt").exists());

        // Один из перенесённых файлов пропал: остальные возвращаются, отмена помнит о проблеме.
        let moved = batch.ops[0].to.clone();
        let aside = d.data.join("aside");
        std::fs::rename(&moved, &aside).unwrap();
        let first = undo(&d.data, &batch.id).unwrap();
        assert_eq!(first.state, "partial");
        assert_eq!(first.ops[0].error.as_deref(), Some("missing"));
        assert!(d.desktop.join("c.txt").exists());
        std::fs::rename(&aside, &moved).unwrap();
        assert_eq!(undo(&d.data, &batch.id).unwrap().state, "undone");
        assert_eq!(
            std::fs::read_to_string(d.desktop.join("a.txt")).unwrap(),
            "a"
        );
    }

    #[test]
    fn undo_after_an_interrupted_run() {
        let d = desk();
        put(&d.desktop.join("a.txt"), "a");
        put(&d.desktop.join("b.txt"), "b");
        let items = scan_dirs(&d.desktop, None).unwrap();
        let mut ops = plan(
            &items,
            &ids(&items, &["a.txt", "b.txt"]),
            &d.dest,
            true,
            "2026-01-01",
        )
        .unwrap();
        // Обрыв: первый переименован, а «done» не записано; второй скопирован, исходник не удалён.
        for op in &mut ops {
            op.state = "moving".into();
            std::fs::create_dir_all(op.to.parent().unwrap()).unwrap();
        }
        std::fs::rename(&ops[0].from, &ops[0].to).unwrap();
        std::fs::copy(&ops[1].from, &ops[1].to).unwrap();
        let second_copy = ops[1].to.clone();
        let batch = Batch {
            id: "1-x".into(),
            created_at: String::new(),
            dest: d.dest.clone(),
            state: "running".into(),
            ops,
            created_dirs: Vec::new(),
        };
        save(&d.data, &batch).unwrap();
        assert_eq!(undo(&d.data, "1-x").unwrap().state, "undone");
        assert!(d.desktop.join("a.txt").exists() && d.desktop.join("b.txt").exists());
        assert!(!second_copy.exists());
        assert!(undo(&d.data, "..").is_err());
    }

    /// «Отменить» убирает недописанные копии: от неудавшегося переноса и от прерванной прошлой отмены.
    #[test]
    fn undo_cleans_up_partial_and_doubled_copies() {
        let d = desk();
        put(&d.desktop.join("a.txt"), "a");
        put(&d.desktop.join("b.txt"), "b");
        let items = scan_dirs(&d.desktop, None).unwrap();
        let mut ops = plan(
            &items,
            &ids(&items, &["a.txt", "b.txt"]),
            &d.dest,
            true,
            "2026-01-01",
        )
        .unwrap();
        let folder = ops[0].to.parent().unwrap().to_path_buf();
        std::fs::create_dir_all(&folder).unwrap();
        // Первый перенос не удался и оставил кусок копии.
        ops[0].state = "failed".into();
        put(&io::part_path(&ops[0].to), "half");
        // Второй перенесён; прошлая отмена скопировала его под свободным именем (старое уже занято), но оборвалась.
        std::fs::rename(&ops[1].from, &ops[1].to).unwrap();
        put(&ops[1].from, "new file with the old name");
        let back = d.desktop.join("b (2).txt");
        std::fs::copy(&ops[1].to, &back).unwrap();
        ops[1].state = "undoing".into();
        ops[1].back = Some(back.clone());
        let second = ops[1].to.clone();
        let part = io::part_path(&ops[0].to);
        let batch = Batch {
            id: "2-x".into(),
            created_at: String::new(),
            dest: d.dest.clone(),
            state: "partial".into(),
            ops,
            created_dirs: vec![folder.clone()],
        };
        save(&d.data, &batch).unwrap();
        assert_eq!(undo(&d.data, "2-x").unwrap().state, "undone");
        assert!(!part.exists() && !second.exists() && !folder.exists());
        assert!(back.exists() && !d.desktop.join("b (3).txt").exists());
    }

    #[test]
    fn another_volume_move_is_verified_and_keeps_the_target() {
        let d = desk();
        let from = d.desktop.join("a.bin");
        let to = d.dest.join("a.bin");
        put(&from, "data");
        put(&to, "busy");
        assert!(copy_then_remove(&from, &to).is_err());
        assert!(from.exists());
        std::fs::remove_file(&to).unwrap();
        copy_then_remove(&from, &to).unwrap();
        assert!(!from.exists());
        assert_eq!(std::fs::read_to_string(&to).unwrap(), "data");
    }

    #[test]
    fn destination_is_validated() {
        let d = desk();
        let inside = d.desktop.join("sub");
        std::fs::create_dir_all(&inside).unwrap();
        let desktops = [d.desktop.as_path(), d.public.as_path()];
        let blocked = [d.dest.join("AppData")];
        std::fs::create_dir_all(&blocked[0]).unwrap();
        let check = |p: &Path| check_dest(p, &desktops, &blocked, &d.data);
        assert!(check(&d.dest).is_ok());
        for bad in [
            d.desktop.clone(),
            inside,
            d.public.clone(),
            blocked[0].clone(),
            d.data.clone(),
            d.dest.join("no-such"),
            PathBuf::from("relative/folder"),
            d.dest.join("../Desktop"),
        ] {
            assert_eq!(
                check(&bad).unwrap_err().code,
                Some("bad_destination"),
                "{bad:?}"
            );
        }
        for system in io::system_paths() {
            if system.is_dir() {
                assert!(check(&system).is_err(), "{system:?}");
            }
        }
    }
}
