//! Построение плана упорядочивания (предпросмотр). Ничего не копирует, не переносит и не создаёт папок: только читает
//! файлы источников (метаданные, SHA-256 для кандидатов в дубликаты) и пишет план в БД (`org_batches`, `org_ops`).
//!
//! Конвейер: проверка профиля и путей ([`PathGuard`]) → обход папок с лимитами → дубликаты (размер, затем SHA-256 только
//! у файлов с равным размером) → метаданные и целевые пути по шаблону → конфликты внутри плана и с диском → предупреждения
//! и сводка → запись в БД страницами.
//!
//! Виды операций (`org_ops.kind`): `copy`, `move`, `skip` (причина в `meta.reason`), `quarantine` (только в режиме `move`
//! для дубликатов при политике `quarantine`: исходник уйдёт в карантин, цели нет). Состояние всех операций `pending`.
//! Конфликты (`org_ops.conflict`): `exists` (имя занято на диске), `same_target` (несколько файлов плана в один путь),
//! `replace` (политика `keep_newer`: на диске файл старее, при выполнении его надо отправить в карантин), `exists_newer`.

use super::dates::{self, DateSource, Ymd};
use super::exif;
use super::io::{self, IoError, PathGuard};
use super::template::{self, FileCtx, Template, Var};
use crate::db::Node;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const DEFAULT_MAX_DEPTH: usize = 12;
pub const HARD_MAX_DEPTH: usize = 32;
pub const DEFAULT_MAX_FILES: usize = 100_000;
pub const HARD_MAX_FILES: usize = 500_000;
/// Сколько неподтверждённых планов хранится (старые удаляются при построении нового).
pub const KEEP_PLANNED_BATCHES: i64 = 20;
/// Предел времени одного построения плана.
pub const PREVIEW_TIMEOUT: Duration = Duration::from_secs(600);
const DB_CHUNK: usize = 500;

pub const MODES: &[&str] = &["copy", "move"];
pub const CONFLICT_POLICIES: &[&str] = &["rename", "skip", "keep_newer", "keep_both"];
pub const DUPLICATE_POLICIES: &[&str] = &["skip", "quarantine", "keep"];
pub const TYPE_NAMES: &[&str] = &["music", "photo", "video", "document", "other"];

// ---------------------------------------------------------------- профиль

/// Исключения из обхода. Нулевые значения — «без ограничения».
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct Excludes {
    /// Маски с `*` и `?` (без учёта регистра). Маска без `/` проверяется по имени файла, с `/` — по пути от корня источника.
    pub masks: Vec<String>,
    /// Не брать файлы меньше (байт).
    pub min_size: u64,
    /// Не брать файлы больше (байт).
    pub max_size: u64,
    /// Не брать файлы, изменённые менее N дней назад (скорее всего ещё пишутся).
    pub min_age_days: u32,
    /// Не брать файлы, изменённые более N дней назад.
    pub max_age_days: u32,
}

/// Профиль упорядочивания.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    /// Принцип (подпись и идентификатор заготовки), на построение плана не влияет.
    pub principle: String,
    pub template: String,
    pub sources: Vec<String>,
    pub dest_root: String,
    pub exclude: Excludes,
    /// `music`, `photo`, `video`, `document`, `other`; пусто — первые четыре.
    pub types: Vec<String>,
    /// `copy` (по умолчанию) или `move`.
    pub mode: String,
    /// `rename`, `skip`, `keep_newer`, `keep_both`.
    pub conflict_policy: String,
    /// `skip`, `quarantine`, `keep`.
    pub duplicate_policy: String,
    /// Значение переменной `{проект}`.
    pub project: String,
    pub max_depth: usize,
    pub max_files: usize,
}

impl Default for Profile {
    fn default() -> Self {
        Profile {
            name: String::new(),
            principle: String::new(),
            template: String::new(),
            sources: Vec::new(),
            dest_root: String::new(),
            exclude: Excludes::default(),
            types: Vec::new(),
            mode: "copy".into(),
            conflict_policy: "rename".into(),
            duplicate_policy: "skip".into(),
            project: String::new(),
            max_depth: DEFAULT_MAX_DEPTH,
            max_files: DEFAULT_MAX_FILES,
        }
    }
}

impl Profile {
    /// Проверка значений. `for_run=false` — при сохранении профиля (источники и папка назначения могут быть пустыми).
    /// Возвращает разобранный шаблон; ошибка — русский текст.
    pub fn validate(&self, for_run: bool) -> Result<Template, String> {
        if !for_run && self.name.trim().is_empty() {
            return Err("Укажите название профиля".into());
        }
        if self.name.chars().count() > 120 {
            return Err("Название профиля длиннее 120 символов".into());
        }
        let tpl = template::parse(&self.template).map_err(|e| e.to_string())?;
        if !MODES.contains(&self.mode.as_str()) {
            return Err("Режим должен быть «copy» (копировать) или «move» (перенести)".into());
        }
        if !CONFLICT_POLICIES.contains(&self.conflict_policy.as_str()) {
            return Err("Политика конфликтов: rename, skip, keep_newer или keep_both".into());
        }
        if !DUPLICATE_POLICIES.contains(&self.duplicate_policy.as_str()) {
            return Err("Политика дубликатов: skip, quarantine или keep".into());
        }
        for t in &self.types {
            if !TYPE_NAMES.contains(&t.as_str()) {
                return Err(format!(
                    "Неизвестный тип файлов «{t}». Допустимо: music, photo, video, document, other"
                ));
            }
        }
        if self.max_depth == 0 || self.max_depth > HARD_MAX_DEPTH {
            return Err(format!(
                "Глубина обхода должна быть от 1 до {HARD_MAX_DEPTH}"
            ));
        }
        if self.max_files == 0 || self.max_files > HARD_MAX_FILES {
            return Err(format!("Число файлов должно быть от 1 до {HARD_MAX_FILES}"));
        }
        if self.sources.len() > 50 || self.exclude.masks.len() > 200 {
            return Err("Слишком много папок или масок".into());
        }
        if for_run {
            if self.sources.iter().all(|s| s.trim().is_empty()) {
                return Err("Добавьте хотя бы одну папку-источник".into());
            }
            if self.dest_root.trim().is_empty() {
                return Err("Укажите папку назначения".into());
            }
        }
        Ok(tpl)
    }
}

// ---------------------------------------------------------------- типы файлов

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Music,
    Photo,
    Video,
    Document,
    Other,
}

const MUSIC_EXT: &[&str] = &[
    "mp3", "flac", "ogg", "oga", "opus", "m4a", "aac", "wav", "wma", "aiff", "aif", "ape", "wv",
];
const PHOTO_EXT: &[&str] = &[
    "jpg", "jpeg", "jpe", "png", "gif", "bmp", "tif", "tiff", "webp", "heic", "heif", "dng", "cr2",
    "nef", "arw", "orf", "rw2",
];
const VIDEO_EXT: &[&str] = &[
    "mp4", "m4v", "mov", "mkv", "avi", "wmv", "webm", "mpg", "mpeg", "3gp", "3g2", "mts", "m2ts",
    "flv",
];
const DOC_EXT: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "rtf", "odt", "ods", "odp", "csv",
    "md", "epub", "fb2", "djvu",
];
const EXIF_EXT: &[&str] = &[
    "jpg", "jpeg", "jpe", "tif", "tiff", "dng", "cr2", "nef", "arw", "orf", "rw2",
];
const MP4_EXT: &[&str] = &["mp4", "m4v", "mov", "3gp", "3g2"];

impl Kind {
    pub fn from_ext(ext: &str) -> Kind {
        let e = ext.to_lowercase();
        let e = e.as_str();
        if MUSIC_EXT.contains(&e) {
            Kind::Music
        } else if PHOTO_EXT.contains(&e) {
            Kind::Photo
        } else if VIDEO_EXT.contains(&e) {
            Kind::Video
        } else if DOC_EXT.contains(&e) {
            Kind::Document
        } else {
            Kind::Other
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Music => "music",
            Kind::Photo => "photo",
            Kind::Video => "video",
            Kind::Document => "document",
            Kind::Other => "other",
        }
    }

    /// Значение переменной `{тип}`.
    pub fn title_ru(self) -> &'static str {
        match self {
            Kind::Music => "Музыка",
            Kind::Photo => "Фото",
            Kind::Video => "Видео",
            Kind::Document => "Документы",
            Kind::Other => "Другое",
        }
    }
}

// ---------------------------------------------------------------- ошибки и тексты

#[derive(Debug)]
pub enum PlanError {
    /// Ошибка профиля (400).
    Invalid(String),
    /// Путь не разрешён (403).
    NotAllowed(String),
    Cancelled,
    Timeout,
    Db(String),
}

impl std::fmt::Display for PlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlanError::Invalid(s) | PlanError::NotAllowed(s) | PlanError::Db(s) => write!(f, "{s}"),
            PlanError::Cancelled => write!(f, "Построение плана отменено"),
            PlanError::Timeout => write!(
                f,
                "Построение плана заняло слишком много времени: выберите меньше папок"
            ),
        }
    }
}

impl From<PlanError> for crate::error::AppError {
    fn from(e: PlanError) -> Self {
        use axum::http::StatusCode;
        let status = match &e {
            PlanError::Invalid(_) => StatusCode::BAD_REQUEST,
            PlanError::NotAllowed(_) => StatusCode::FORBIDDEN,
            PlanError::Cancelled => StatusCode::CONFLICT,
            PlanError::Timeout => StatusCode::REQUEST_TIMEOUT,
            PlanError::Db(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        crate::error::AppError::new(status, e.to_string())
    }
}

fn reason_ru(r: &str) -> &'static str {
    match r {
        "not_allowed" => "Папка запрещена для упорядочивания",
        "folder_missing" => "Папка не найдена",
        "folder_not_folder" => "Это не папка",
        "folder_system" => "Системная папка или папка данных программы",
        "folder_drive" => "Корень диска нельзя упорядочивать целиком",
        "folder_outside" => "Вне добавленных папок",
        "folder_relative" => "Нужен полный путь",
        _ => "Папка недоступна",
    }
}

/// Перевод ошибки проверки пути в понятный текст.
fn guard_error(e: IoError, which: &str) -> PlanError {
    match e {
        IoError::NotAllowed { path, reason } => {
            let code = match reason {
                "root is not a folder" => "folder_not_folder",
                "a whole drive cannot be a root" => "folder_drive",
                "system or program folder" => "folder_system",
                "outside the added folders" => "folder_outside",
                "path must be absolute" => "folder_relative",
                "no folders were added" => {
                    return PlanError::Invalid("Добавьте хотя бы одну папку-источник".into())
                }
                _ => "not_allowed",
            };
            if code == "folder_relative" {
                PlanError::Invalid(format!(
                    "{which}: нужен полный путь, например C:\\Фото. Получено: {}",
                    path.display()
                ))
            } else {
                PlanError::NotAllowed(format!("{which}: {} ({})", reason_ru(code), path.display()))
            }
        }
        IoError::NotFound(p) => {
            PlanError::Invalid(format!("{which}: папка не найдена ({})", p.display()))
        }
        other => PlanError::Invalid(format!("{which}: папка недоступна ({other})")),
    }
}

pub fn conflict_text(code: &str) -> &'static str {
    match code {
        "exists" => "Файл с таким именем уже есть в папке назначения",
        "same_target" => "Несколько файлов получают одно и то же имя",
        "replace" => "В папке назначения файл старее: он будет заменён, прежний уйдёт в карантин",
        "exists_newer" => "В папке назначения уже лежит более новый файл",
        _ => "",
    }
}

pub fn reason_text(code: &str) -> &'static str {
    match code {
        "in_place" => "Файл уже лежит на своём месте",
        "identical_exists" => "Такой же файл уже есть в папке назначения",
        "duplicate" => "Дубликат другого файла",
        "conflict_policy" => "Пропущен по правилу для конфликтов имён",
        "no_access" => "Нет доступа к файлу",
        "target_not_allowed" => "Путь назначения недоступен",
        "source_not_allowed" => "Файл вне разрешённых папок",
        _ => "",
    }
}

pub fn warning_text(code: &str) -> &'static str {
    match code {
        "long_path" => "Путь длиннее 240 символов: часть программ не сможет открыть файл",
        "date_mtime" => "Даты в файле и в имени нет, взята дата изменения",
        "no_date" => "Дату определить не удалось",
        "no_tags" => "В файле нет тегов для шаблона (исполнитель или альбом)",
        "no_access" => "Нет доступа к файлу",
        _ => "",
    }
}

// ---------------------------------------------------------------- план

/// Одна операция плана.
#[derive(Debug, Clone)]
pub struct PlannedOp {
    pub kind: &'static str,
    pub src: String,
    pub dst: String,
    pub size: u64,
    pub mtime: i64,
    pub sha256: String,
    pub conflict: &'static str,
    pub reason: &'static str,
    pub dup_of: String,
    pub warnings: Vec<&'static str>,
    pub date_source: &'static str,
    pub date: String,
    pub media: &'static str,
    /// Для `conflict=replace`: размер, время изменения и (если считался) SHA-256 файла на месте назначения,
    /// каким его видел предпросмотр. Исполнитель сверяет их перед заменой ([`super::apply`]).
    pub replaced: Option<(u64, i64, String)>,
}

impl PlannedOp {
    fn is_transfer(&self) -> bool {
        self.kind == "copy" || self.kind == "move"
    }
}

#[derive(Debug, Clone, Default)]
pub struct Summary {
    pub total: u64,
    pub copy: u64,
    pub moved: u64,
    pub skip: u64,
    pub quarantine: u64,
    pub conflicts: u64,
    pub duplicates: u64,
    pub warnings: u64,
    pub bytes: u64,
    pub excluded: u64,
    pub unreadable_dirs: u64,
    pub skipped_links: u64,
    pub truncated: bool,
    pub depth_limited: bool,
    pub free_bytes: Option<u64>,
    pub needed_bytes: u64,
    pub enough_space: bool,
    pub notes: Vec<String>,
}

impl Summary {
    pub fn to_json(&self) -> Value {
        json!({
            "total": self.total,
            "move": self.moved,
            "copy": self.copy,
            "skip": self.skip,
            "quarantine": self.quarantine,
            "conflicts": self.conflicts,
            "duplicates": self.duplicates,
            "warnings": self.warnings,
            "bytes": self.bytes,
            "excluded": self.excluded,
            "unreadable_dirs": self.unreadable_dirs,
            "skipped_links": self.skipped_links,
            "truncated": self.truncated,
            "depth_limited": self.depth_limited,
            "free_bytes": self.free_bytes,
            "needed_bytes": self.needed_bytes,
            "enough_space": self.enough_space,
            "notes": self.notes,
        })
    }
}

#[derive(Debug)]
pub struct Plan {
    pub ops: Vec<PlannedOp>,
    pub summary: Summary,
    pub dest_root: String,
    pub sources: Vec<String>,
}

pub struct PlanCtx<'a> {
    /// Текущее время (секунды Unix): для фильтра по возрасту файлов.
    pub now: i64,
    pub cancel: &'a AtomicBool,
    pub deadline: Option<Instant>,
    /// Каталог данных узла: в него организатор не заходит никогда.
    pub data_dir: Option<&'a Path>,
}

// ---------------------------------------------------------------- маски

fn glob_match(p: &[char], t: &[char]) -> bool {
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

struct Mask {
    pat: Vec<char>,
    by_path: bool,
}

fn compile_masks(masks: &[String]) -> Vec<Mask> {
    masks
        .iter()
        .map(|m| m.trim())
        .filter(|m| !m.is_empty())
        .map(|m| {
            let m = m.replace('\\', "/");
            Mask {
                by_path: m.contains('/'),
                pat: m.to_lowercase().chars().collect(),
            }
        })
        .collect()
}

fn masks_hit(masks: &[Mask], name: &str, rel: &str) -> bool {
    if masks.is_empty() {
        return false;
    }
    let n: Vec<char> = name.to_lowercase().chars().collect();
    let r: Vec<char> = rel.to_lowercase().chars().collect();
    masks
        .iter()
        .any(|m| glob_match(&m.pat, if m.by_path { &r } else { &n }))
}

fn is_service_file(name: &str) -> bool {
    let l = name.to_lowercase();
    l == "thumbs.db"
        || l == "desktop.ini"
        || l == ".ds_store"
        || l.starts_with("~$")
        || [".dpp-part", ".crdownload", ".part", ".!ut"]
            .iter()
            .any(|s| l.ends_with(s))
}

fn is_service_dir(name: &str) -> bool {
    let l = name.to_lowercase();
    l.starts_with('.') || l == "$recycle.bin" || l == "system volume information" || l == "@eadir"
}

// ---------------------------------------------------------------- обход

struct Entry {
    path: PathBuf,
    file_name: String,
    stem: String,
    ext: String,
    size: u64,
    mtime: i64,
    kind: Kind,
    /// Причина, по которой файл не обрабатывается: `no_access`, `source_not_allowed`.
    blocked: Option<&'static str>,
}

struct Walker<'a> {
    guard: &'a PathGuard,
    profile: &'a Profile,
    cx: &'a PlanCtx<'a>,
    masks: Vec<Mask>,
    types: HashSet<&'static str>,
    entries: Vec<Entry>,
    excluded: u64,
    unreadable_dirs: u64,
    skipped_links: u64,
    truncated: bool,
    depth_limited: bool,
    ticks: u32,
    /// Папки, в которые обход не заходит вовсе (и не тратит на них лимит файлов): каталог данных узла,
    /// `AppData` профиля пользователя, если корень — сам профиль.
    skip_dirs: Vec<PathBuf>,
}

/// Корень — профиль пользователя Windows (`%USERPROFILE%` или папка с `NTUSER.DAT`).
fn is_user_profile(root: &Path) -> bool {
    if let Some(home) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
        if same_path(&canon(Path::new(&home)), root) {
            return true;
        }
    }
    io::exists(&root.join("NTUSER.DAT"))
}

/// Что обход пропускает целиком: см. [`Walker::skip_dirs`].
fn skip_dirs_for(roots: &[PathBuf], data_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(d) = data_dir {
        out.push(canon(d));
    }
    for r in roots {
        if is_user_profile(r) {
            out.push(r.join("AppData"));
        }
    }
    out
}

fn check_stop(cx: &PlanCtx<'_>) -> Result<(), PlanError> {
    if cx.cancel.load(Ordering::Relaxed) {
        return Err(PlanError::Cancelled);
    }
    if let Some(d) = cx.deadline {
        if Instant::now() > d {
            return Err(PlanError::Timeout);
        }
    }
    Ok(())
}

fn split_name(name: &str) -> (String, String) {
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => {
            (name[..i].to_string(), name[i + 1..].to_string())
        }
        _ => (name.to_string(), String::new()),
    }
}

impl<'a> Walker<'a> {
    fn walk_dir(&mut self, dir: &Path, root: &Path, depth: usize) -> Result<(), PlanError> {
        check_stop(self.cx)?;
        let rd = match fs::read_dir(io::long_path(dir)) {
            Ok(rd) => rd,
            Err(_) => {
                self.unreadable_dirs += 1;
                return Ok(());
            }
        };
        let mut items: Vec<(String, fs::DirEntry)> = Vec::new();
        for e in rd {
            match e {
                Ok(e) => items.push((e.file_name().to_string_lossy().to_string(), e)),
                Err(_) => self.unreadable_dirs += 1,
            }
        }
        items.sort_by(|a, b| {
            a.0.to_lowercase()
                .cmp(&b.0.to_lowercase())
                .then_with(|| a.0.cmp(&b.0))
        });
        for (name, e) in items {
            if self.truncated {
                return Ok(());
            }
            let Ok(ft) = e.file_type() else {
                self.unreadable_dirs += 1;
                continue;
            };
            if ft.is_symlink() {
                self.skipped_links += 1;
                continue;
            }
            let path = io::strip_long_path(&e.path());
            if ft.is_dir() {
                if is_service_dir(&name) || self.skip_dirs.iter().any(|d| same_path(&path, d)) {
                    continue;
                }
                if depth + 1 > self.profile.max_depth {
                    self.depth_limited = true;
                    continue;
                }
                self.walk_dir(&path, root, depth + 1)?;
            } else if ft.is_file() {
                self.ticks += 1;
                if self.ticks % 128 == 0 {
                    check_stop(self.cx)?;
                }
                self.handle_file(path, &name, root, &e);
            }
        }
        Ok(())
    }

    fn handle_file(&mut self, path: PathBuf, name: &str, root: &Path, e: &fs::DirEntry) {
        if is_service_file(name) {
            return;
        }
        let (stem, ext) = split_name(name);
        let kind = Kind::from_ext(&ext);
        if !self.types.contains(kind.as_str()) {
            self.excluded += 1;
            return;
        }
        let rel = path
            .strip_prefix(root)
            .map(|r| r.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| name.to_string());
        if masks_hit(&self.masks, name, &rel) {
            self.excluded += 1;
            return;
        }
        let (size, mtime, readable) = match e.metadata() {
            Ok(m) => (m.len(), m.modified().map(io::unix_secs).unwrap_or(0), true),
            Err(_) => (0, 0, false),
        };
        if readable {
            let ex = &self.profile.exclude;
            if (ex.min_size > 0 && size < ex.min_size) || (ex.max_size > 0 && size > ex.max_size) {
                self.excluded += 1;
                return;
            }
            let age_days = (self.cx.now - mtime).max(0) / 86_400;
            if (ex.min_age_days > 0 && age_days < ex.min_age_days as i64)
                || (ex.max_age_days > 0 && age_days > ex.max_age_days as i64)
            {
                self.excluded += 1;
                return;
            }
        }
        if self.entries.len() >= self.profile.max_files {
            self.truncated = true;
            return;
        }
        let mut blocked = if readable { None } else { Some("no_access") };
        let mut full = path;
        if blocked.is_none() {
            match self.guard.check_source(&full) {
                Ok(p) => full = p,
                Err(_) => blocked = Some("source_not_allowed"),
            }
        }
        self.entries.push(Entry {
            path: full,
            file_name: name.to_string(),
            stem,
            ext,
            size,
            mtime,
            kind,
            blocked,
        });
    }
}

// ---------------------------------------------------------------- метаданные

struct Meta {
    artist: String,
    album: String,
    track: Option<u32>,
    chosen: Option<(Ymd, DateSource)>,
}

fn gather(e: &Entry) -> Meta {
    let mut meta = Meta {
        artist: String::new(),
        album: String::new(),
        track: None,
        chosen: None,
    };
    let mut meta_date: Option<(Ymd, DateSource)> = None;
    let ext = e.ext.to_lowercase();
    match e.kind {
        Kind::Music => {
            if let Some(t) = crate::media_tags::read(&io::long_path(&e.path), false) {
                meta.artist = t.artist;
                meta.album = t.album;
                meta.track = t.track;
                meta_date = t
                    .year
                    .and_then(|y| Ymd::year_only(y as i32))
                    .map(|d| (d, DateSource::Tags));
            }
        }
        Kind::Photo => {
            if EXIF_EXT.contains(&ext.as_str()) {
                meta_date = exif::read_photo(&e.path)
                    .and_then(|m| m.taken())
                    .map(|d| (d, DateSource::Exif));
            }
        }
        Kind::Video => {
            if MP4_EXT.contains(&ext.as_str()) {
                meta_date = exif::read_video(&e.path)
                    .and_then(|m| m.created)
                    .map(|d| (d, DateSource::Exif));
            }
        }
        _ => {}
    }
    meta.chosen = dates::choose(meta_date, dates::from_file_name(&e.file_name), e.mtime);
    meta
}

// ---------------------------------------------------------------- вспомогательное

fn same_path(a: &Path, b: &Path) -> bool {
    let (a, b) = (a.to_string_lossy(), b.to_string_lossy());
    if cfg!(windows) {
        a.to_lowercase() == b.to_lowercase()
    } else {
        a == b
    }
}

fn key_of(p: &Path) -> String {
    p.to_string_lossy().to_lowercase()
}

fn canon(p: &Path) -> PathBuf {
    fs::canonicalize(io::long_path(p))
        .map(|c| io::strip_long_path(&c))
        .unwrap_or_else(|_| p.to_path_buf())
}

/// `name (2).ext`, `name (3).ext`, ...: имя, которого нет ни в плане, ни на диске.
fn pick_unique(desired: &Path, taken: &mut HashSet<String>) -> Option<PathBuf> {
    let dir = desired.parent()?;
    let name = desired.file_name()?.to_string_lossy().to_string();
    let (stem, ext) = split_name(&name);
    for n in 2..10_000u32 {
        let cand = if ext.is_empty() {
            dir.join(format!("{stem} ({n})"))
        } else {
            dir.join(format!("{stem} ({n}).{ext}"))
        };
        let k = key_of(&cand);
        if !taken.contains(&k) && !io::exists(&cand) && !io::exists(&io::part_path(&cand)) {
            taken.insert(k);
            return Some(cand);
        }
    }
    None
}

fn new_op(e: &Entry, kind: &'static str) -> PlannedOp {
    PlannedOp {
        kind,
        src: e.path.to_string_lossy().to_string(),
        dst: String::new(),
        size: e.size,
        mtime: e.mtime,
        sha256: String::new(),
        conflict: "",
        reason: "",
        dup_of: String::new(),
        warnings: Vec::new(),
        date_source: "",
        date: String::new(),
        media: e.kind.as_str(),
        replaced: None,
    }
}

fn make_skip(op: &mut PlannedOp, reason: &'static str) {
    op.kind = "skip";
    op.dst.clear();
    op.reason = reason;
}

// ---------------------------------------------------------------- построение

/// Строит план: читает диск, БД не трогает.
pub fn compute(profile: &Profile, cx: &PlanCtx<'_>) -> Result<Plan, PlanError> {
    let tpl = profile.validate(true).map_err(PlanError::Invalid)?;
    let info = tpl.info();
    let mode_move = profile.mode == "move";

    // Пути: каждый корень проверяется отдельно, чтобы ошибка называла нужную папку.
    let mut roots: Vec<PathBuf> = Vec::new();
    for s in profile
        .sources
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        let p = PathBuf::from(s);
        PathGuard::new(std::slice::from_ref(&p), cx.data_dir)
            .map_err(|e| guard_error(e, &format!("Источник «{s}»")))?;
        roots.push(canon(&p));
    }
    let dest_raw = PathBuf::from(profile.dest_root.trim());
    PathGuard::new(std::slice::from_ref(&dest_raw), cx.data_dir).map_err(|e| {
        guard_error(
            e,
            &format!("Папка назначения «{}»", profile.dest_root.trim()),
        )
    })?;
    let dest = canon(&dest_raw);
    let mut guard_roots = roots.clone();
    guard_roots.push(dest.clone());
    let guard = PathGuard::new(&guard_roots, cx.data_dir).map_err(|e| guard_error(e, "Папки"))?;

    // Вложенные источники не обходятся дважды.
    roots.sort_by_key(|r| r.components().count());
    let mut scan_roots: Vec<PathBuf> = Vec::new();
    for r in roots {
        if !scan_roots.iter().any(|k| io::path_within(&r, k)) {
            scan_roots.push(r);
        }
    }

    let types: HashSet<&'static str> = if profile.types.is_empty() {
        ["music", "photo", "video", "document"]
            .into_iter()
            .collect()
    } else {
        TYPE_NAMES
            .iter()
            .copied()
            .filter(|t| profile.types.iter().any(|x| x.as_str() == *t))
            .collect()
    };
    let mut walker = Walker {
        guard: &guard,
        profile,
        cx,
        masks: compile_masks(&profile.exclude.masks),
        types,
        entries: Vec::new(),
        excluded: 0,
        unreadable_dirs: 0,
        skipped_links: 0,
        truncated: false,
        depth_limited: false,
        ticks: 0,
        skip_dirs: skip_dirs_for(&scan_roots, cx.data_dir),
    };
    for r in &scan_roots {
        walker.walk_dir(r, r, 0)?;
    }
    let Walker {
        mut entries,
        excluded,
        unreadable_dirs,
        skipped_links,
        truncated,
        depth_limited,
        ..
    } = walker;
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    let n = entries.len();

    // Базовые операции.
    let kind_default: &'static str = if mode_move { "move" } else { "copy" };
    let mut ops: Vec<PlannedOp> = entries
        .iter()
        .map(|e| {
            let mut op = new_op(e, kind_default);
            if let Some(b) = e.blocked {
                make_skip(&mut op, b);
                op.warnings.push("no_access");
            }
            op
        })
        .collect();

    // Дубликаты: сначала размер, затем SHA-256 только у файлов с равным размером.
    let mut hashes: Vec<String> = vec![String::new(); n];
    let mut by_size: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
    for (i, e) in entries.iter().enumerate() {
        if e.blocked.is_none() && e.size > 0 {
            by_size.entry(e.size).or_default().push(i);
        }
    }
    for idxs in by_size.values().filter(|v| v.len() > 1) {
        let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for &i in idxs {
            check_stop(cx)?;
            match io::hash_file(&entries[i].path) {
                Ok((h, _)) => {
                    hashes[i] = h.clone();
                    groups.entry(h).or_default().push(i);
                }
                Err(_) => {
                    make_skip(&mut ops[i], "no_access");
                    ops[i].warnings.push("no_access");
                }
            }
        }
        for (_, mut g) in groups.into_iter().filter(|(_, g)| g.len() > 1) {
            g.sort_by(|&a, &b| {
                (entries[a].mtime, &entries[a].path).cmp(&(entries[b].mtime, &entries[b].path))
            });
            let canonical = entries[g[0]].path.to_string_lossy().to_string();
            for &i in &g[1..] {
                ops[i].dup_of = canonical.clone();
                match profile.duplicate_policy.as_str() {
                    "skip" => make_skip(&mut ops[i], "duplicate"),
                    "quarantine" => {
                        if mode_move {
                            ops[i].kind = "quarantine";
                            ops[i].reason = "duplicate";
                        } else {
                            make_skip(&mut ops[i], "duplicate");
                        }
                    }
                    _ => {}
                }
            }
            // Первый файл группы тоже помечается хэшем, но не дубликатом.
        }
    }
    for i in 0..n {
        ops[i].sha256 = hashes[i].clone();
    }

    // Метаданные и целевые пути.
    let mut desired: Vec<Option<PathBuf>> = vec![None; n];
    for i in 0..n {
        if i % 64 == 0 {
            check_stop(cx)?;
        }
        if !ops[i].is_transfer() {
            continue;
        }
        let e = &entries[i];
        let meta = gather(e);
        let ctx = FileCtx {
            date: meta.chosen.map(|c| c.0),
            artist: meta.artist.clone(),
            album: meta.album.clone(),
            track: meta.track,
            kind: e.kind.title_ru().to_string(),
            project: profile.project.clone(),
            name: e.stem.clone(),
            ext: e.ext.clone(),
        };
        if let Some((d, s)) = meta.chosen {
            ops[i].date = d.iso();
            ops[i].date_source = s.as_str();
        }
        let r = template::render(&tpl, &ctx);
        if info.uses_date {
            match meta.chosen {
                None => ops[i].warnings.push("no_date"),
                Some((_, DateSource::Mtime)) => ops[i].warnings.push("date_mtime"),
                _ => {}
            }
        }
        if info.uses_tags && e.kind == Kind::Music && r.empty_vars.iter().any(|v: &Var| v.is_tag())
        {
            ops[i].warnings.push("no_tags");
        }
        let mut p = dest.clone();
        for d in &r.dirs {
            p.push(d);
        }
        p.push(
            r.file_name
                .clone()
                .unwrap_or_else(|| io::sanitize_segment(&e.file_name)),
        );
        match guard.check_target(&p) {
            Ok(full) => {
                if same_path(&full, &e.path) {
                    make_skip(&mut ops[i], "in_place");
                    ops[i].dst = full.to_string_lossy().to_string();
                } else {
                    desired[i] = Some(full);
                }
            }
            Err(_) => make_skip(&mut ops[i], "target_not_allowed"),
        }
    }

    // Конфликты: сначала между файлами плана, затем с диском.
    let mut taken: HashSet<String> = HashSet::new();
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for i in 0..n {
        if let Some(d) = &desired[i] {
            taken.insert(key_of(d));
            groups.entry(key_of(d)).or_default().push(i);
        } else if ops[i].reason == "in_place" {
            taken.insert(key_of(Path::new(&ops[i].dst)));
        }
    }
    let mut final_dst: Vec<Option<PathBuf>> = vec![None; n];
    let mut hash_cache: HashMap<usize, String> = HashMap::new();
    for (i, h) in hashes.iter().enumerate() {
        if !h.is_empty() {
            hash_cache.insert(i, h.clone());
        }
    }
    for (_, mut idxs) in groups {
        idxs.sort_by(|&a, &b| {
            (entries[a].mtime, &entries[a].path).cmp(&(entries[b].mtime, &entries[b].path))
        });
        let winner = if profile.conflict_policy == "keep_newer" {
            *idxs.last().unwrap()
        } else {
            idxs[0]
        };
        let want = desired[winner].clone().unwrap();
        // Проигравшие внутри плана.
        for &i in idxs.iter().filter(|&&i| i != winner) {
            ops[i].conflict = "same_target";
            match profile.conflict_policy.as_str() {
                "rename" | "keep_both" => match pick_unique(&want, &mut taken) {
                    Some(p) => final_dst[i] = Some(p),
                    None => make_skip(&mut ops[i], "conflict_policy"),
                },
                _ => make_skip(&mut ops[i], "conflict_policy"),
            }
        }
        // Победитель против диска.
        if !io::exists(&want) {
            final_dst[winner] = Some(want);
            continue;
        }
        let dst_meta = fs::metadata(io::long_path(&want)).ok();
        let is_dir = dst_meta.as_ref().map(|m| m.is_dir()).unwrap_or(false);
        let mut identical = false;
        let mut dst_hash = String::new();
        if !is_dir {
            if let Some(m) = &dst_meta {
                if m.len() == entries[winner].size && entries[winner].size > 0 {
                    let src_h = match hash_cache.get(&winner) {
                        Some(h) => Some(h.clone()),
                        None => io::hash_file(&entries[winner].path).ok().map(|(h, _)| h),
                    };
                    if let Some(h) = &src_h {
                        hash_cache.insert(winner, h.clone());
                        ops[winner].sha256 = h.clone();
                    }
                    let dst_h = io::hash_file(&want).ok().map(|(h, _)| h);
                    identical = src_h.is_some() && src_h == dst_h;
                    dst_hash = dst_h.unwrap_or_default();
                }
            }
        }
        if identical && profile.conflict_policy != "keep_both" {
            make_skip(&mut ops[winner], "identical_exists");
            ops[winner].dst = want.to_string_lossy().to_string();
            continue;
        }
        ops[winner].conflict = "exists";
        match profile.conflict_policy.as_str() {
            "keep_newer" if !is_dir => {
                let dst_mtime = dst_meta
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .map(io::unix_secs)
                    .unwrap_or(0);
                if entries[winner].mtime > dst_mtime {
                    ops[winner].conflict = "replace";
                    let dst_len = dst_meta.as_ref().map(|m| m.len()).unwrap_or(0);
                    ops[winner].replaced = Some((dst_len, dst_mtime, dst_hash.clone()));
                    final_dst[winner] = Some(want);
                } else {
                    ops[winner].conflict = "exists_newer";
                    make_skip(&mut ops[winner], "conflict_policy");
                    ops[winner].dst = want.to_string_lossy().to_string();
                }
            }
            "skip" => {
                make_skip(&mut ops[winner], "conflict_policy");
                ops[winner].dst = want.to_string_lossy().to_string();
            }
            _ => match pick_unique(&want, &mut taken) {
                Some(p) => final_dst[winner] = Some(p),
                None => {
                    make_skip(&mut ops[winner], "conflict_policy");
                    ops[winner].dst = want.to_string_lossy().to_string();
                }
            },
        }
    }
    for i in 0..n {
        if let Some(p) = &final_dst[i] {
            if ops[i].is_transfer() {
                ops[i].dst = p.to_string_lossy().to_string();
                if p.to_string_lossy().chars().count() > template::PATH_WARN_CHARS {
                    ops[i].warnings.push("long_path");
                }
            }
        }
    }

    // Сводка.
    let mut s = Summary {
        excluded,
        unreadable_dirs,
        skipped_links,
        truncated,
        depth_limited,
        ..Default::default()
    };
    s.total = ops.len() as u64;
    for op in &ops {
        match op.kind {
            "copy" => s.copy += 1,
            "move" => s.moved += 1,
            "quarantine" => s.quarantine += 1,
            _ => s.skip += 1,
        }
        if !op.conflict.is_empty() {
            s.conflicts += 1;
        }
        if !op.dup_of.is_empty() {
            s.duplicates += 1;
        }
        if !op.warnings.is_empty() {
            s.warnings += 1;
        }
        if op.is_transfer() {
            s.bytes += op.size;
        }
    }
    s.needed_bytes = if mode_move { 0 } else { s.bytes };
    s.free_bytes = io::free_space(&dest).ok();
    s.enough_space = match s.free_bytes {
        Some(f) => f >= s.needed_bytes.saturating_add(io::DEFAULT_SPACE_RESERVE),
        None => true,
    };
    if !s.enough_space {
        s.notes
            .push("На диске назначения может не хватить места для копирования".into());
    }
    if s.truncated {
        s.notes.push(format!(
            "Достигнут предел в {} файлов: остальные не рассмотрены. Выберите меньше папок",
            profile.max_files
        ));
    }
    if s.depth_limited {
        s.notes.push(format!(
            "Вложенные папки глубже {} уровней пропущены",
            profile.max_depth
        ));
    }
    if s.unreadable_dirs > 0 {
        s.notes
            .push(format!("Не удалось прочитать папок: {}", s.unreadable_dirs));
    }
    if s.skipped_links > 0 {
        s.notes.push(format!(
            "Ссылки и точки соединения пропущены: {}",
            s.skipped_links
        ));
    }
    if s.total == 0 {
        s.notes.push("Подходящих файлов не найдено".into());
    }

    Ok(Plan {
        ops,
        summary: s,
        dest_root: dest.to_string_lossy().to_string(),
        sources: scan_roots
            .iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect(),
    })
}

// ---------------------------------------------------------------- запись в БД

fn db_err(e: rusqlite::Error) -> PlanError {
    PlanError::Db(format!("Не удалось сохранить план: {e}"))
}

fn op_meta(op: &PlannedOp) -> String {
    let mut m = json!({
        "reason": op.reason,
        "date": op.date,
        "date_source": op.date_source,
        "media": op.media,
    });
    if let Some((size, mtime, sha)) = &op.replaced {
        m["replaced"] = json!({ "size": size, "mtime": mtime, "sha256": sha });
    }
    m.to_string()
}

/// Записывает пакет и операции постранично (замок БД не держится дольше одной порции). Возвращает `batch_id`.
pub fn store(
    db: &Mutex<Connection>,
    profile: &Profile,
    profile_id: Option<&str>,
    plan: &Plan,
    now: i64,
) -> Result<String, PlanError> {
    let batch_id = uuid::Uuid::new_v4().to_string();
    let roots = serde_json::to_string(&plan.sources).unwrap_or_else(|_| "[]".into());
    let profile_json = serde_json::to_string(profile).unwrap_or_default();
    {
        let conn = db.lock().expect("db lock");
        conn.execute(
            "INSERT INTO org_batches (batch_id, profile_id, state, mode, roots, ops_total, bytes_total, profile, summary, created_at)
             VALUES (?1, ?2, 'planned', ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                batch_id,
                profile_id,
                profile.mode,
                roots,
                plan.ops.len() as i64,
                plan.summary.bytes as i64,
                profile_json,
                plan.summary.to_json().to_string(),
                now
            ],
        )
        .map_err(db_err)?;
    }
    let mut seq: i64 = 0;
    for chunk in plan.ops.chunks(DB_CHUNK) {
        let res = (|| -> rusqlite::Result<()> {
            let conn = db.lock().expect("db lock");
            conn.execute_batch("BEGIN")?;
            let r = (|| -> rusqlite::Result<()> {
                let mut st = conn.prepare_cached(
                    "INSERT INTO org_ops (batch_id, seq, kind, src_path, dst_path, state, conflict, size, src_sha256, src_mtime, warnings, dup_of, meta)
                     VALUES (?1, ?2, ?3, ?4, ?5, 'pending', ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                )?;
                for op in chunk {
                    seq += 1;
                    st.execute(params![
                        batch_id,
                        seq,
                        op.kind,
                        op.src,
                        op.dst,
                        op.conflict,
                        op.size as i64,
                        op.sha256,
                        op.mtime,
                        op.warnings.join(","),
                        op.dup_of,
                        op_meta(op)
                    ])?;
                }
                Ok(())
            })();
            match r {
                Ok(()) => conn.execute_batch("COMMIT"),
                Err(e) => {
                    let _ = conn.execute_batch("ROLLBACK");
                    Err(e)
                }
            }
        })();
        if let Err(e) = res {
            discard(db, &batch_id);
            return Err(db_err(e));
        }
    }
    prune_planned(db, &batch_id);
    Ok(batch_id)
}

/// Удаляет пакет вместе с операциями, только если он всё ещё не подтверждён (`planned`): проверка состояния и
/// удаление идут одной транзакцией, поэтому пакет, который успел начать применяться, не теряет журнал.
/// Возвращает `true`, если пакет удалён.
pub fn discard(db: &Mutex<Connection>, batch_id: &str) -> bool {
    let mut conn = db.lock().expect("db lock");
    let res = (|| -> rusqlite::Result<bool> {
        let tx = conn.transaction()?;
        let n = tx.execute(
            "DELETE FROM org_batches WHERE batch_id=?1 AND state='planned'",
            [batch_id],
        )?;
        if n > 0 {
            tx.execute("DELETE FROM org_ops WHERE batch_id=?1", [batch_id])?;
        }
        tx.commit()?;
        Ok(n > 0)
    })();
    res.unwrap_or(false)
}

/// Хранит только последние [`KEEP_PLANNED_BATCHES`] планов в состоянии `planned`.
fn prune_planned(db: &Mutex<Connection>, current: &str) {
    let conn = db.lock().expect("db lock");
    let old: Vec<String> = conn
        .prepare(
            "SELECT batch_id FROM org_batches WHERE state='planned' AND batch_id<>?1
             ORDER BY created_at DESC, rowid DESC LIMIT -1 OFFSET ?2",
        )
        .and_then(|mut st| {
            st.query_map(params![current, KEEP_PLANNED_BATCHES - 1], |r| {
                r.get::<_, String>(0)
            })?
            .collect::<Result<Vec<_>, _>>()
        })
        .unwrap_or_default();
    for id in old {
        if conn
            .execute(
                "DELETE FROM org_batches WHERE batch_id=?1 AND state='planned'",
                [&id],
            )
            .unwrap_or(0)
            > 0
        {
            let _ = conn.execute("DELETE FROM org_ops WHERE batch_id=?1", [&id]);
        }
    }
}

/// Результат предпросмотра.
pub struct Preview {
    pub batch_id: String,
    pub summary: Value,
}

/// Строит план и записывает его. Диск не меняется.
pub fn build_and_store(
    node: &Node,
    profile: &Profile,
    profile_id: Option<&str>,
    now: i64,
    cancel: &AtomicBool,
) -> Result<Preview, PlanError> {
    let cx = PlanCtx {
        now,
        cancel,
        deadline: Some(Instant::now() + PREVIEW_TIMEOUT),
        data_dir: Some(&node.data_dir),
    };
    let plan = compute(profile, &cx)?;
    check_stop(&cx)?;
    let batch_id = store(&node.db, profile, profile_id, &plan, now)?;
    Ok(Preview {
        batch_id,
        summary: plan.summary.to_json(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(p: &str, t: &str) -> bool {
        glob_match(
            &p.to_lowercase().chars().collect::<Vec<_>>(),
            &t.to_lowercase().chars().collect::<Vec<_>>(),
        )
    }

    #[test]
    fn globs() {
        assert!(g("*.tmp", "a.TMP"));
        assert!(g("img_????.jpg", "IMG_0001.jpg"));
        assert!(!g("img_????.jpg", "IMG_001.jpg"));
        assert!(g("*", ""));
        assert!(g("a*b*c", "aXXbYYc"));
        assert!(!g("a*b*c", "aXXbYY"));
        assert!(g("*черновик*", "мой Черновик 2.docx"));
        assert!(g("thumbs.db", "Thumbs.db"));
    }

    #[test]
    fn kinds_by_extension() {
        assert_eq!(Kind::from_ext("MP3"), Kind::Music);
        assert_eq!(Kind::from_ext("jpeg"), Kind::Photo);
        assert_eq!(Kind::from_ext("mov"), Kind::Video);
        assert_eq!(Kind::from_ext("pdf"), Kind::Document);
        assert_eq!(Kind::from_ext("xyz"), Kind::Other);
        assert_eq!(Kind::from_ext(""), Kind::Other);
    }

    #[test]
    fn profile_validation_messages() {
        let mut p = Profile {
            name: "x".into(),
            template: "{год}".into(),
            ..Default::default()
        };
        assert!(p.validate(false).is_ok());
        assert!(p.validate(true).unwrap_err().contains("источник"));
        p.sources = vec!["C:\\a".into()];
        assert!(p.validate(true).unwrap_err().contains("назначения"));
        p.dest_root = "C:\\b".into();
        assert!(p.validate(true).is_ok());
        p.mode = "delete".into();
        assert!(p.validate(true).unwrap_err().contains("Режим"));
        p.mode = "copy".into();
        p.template = "{foo}".into();
        assert!(p
            .validate(true)
            .unwrap_err()
            .contains("неизвестная переменная"));
        p.template = "{год}".into();
        p.types = vec!["zip".into()];
        assert!(p.validate(true).unwrap_err().contains("Неизвестный тип"));
        p.types.clear();
        p.max_files = 0;
        assert!(p.validate(true).is_err());
    }

    #[test]
    fn unique_names_avoid_taken() {
        let mut taken: HashSet<String> = HashSet::new();
        let base = std::env::temp_dir().join("dpp-org-nonexistent-dir-xyz");
        let want = base.join("a.mp3");
        taken.insert(key_of(&want));
        let p1 = pick_unique(&want, &mut taken).unwrap();
        assert!(p1.to_string_lossy().ends_with("a (2).mp3"));
        let p2 = pick_unique(&want, &mut taken).unwrap();
        assert!(p2.to_string_lossy().ends_with("a (3).mp3"));
        let noext = pick_unique(&base.join("README"), &mut taken).unwrap();
        assert!(noext.to_string_lossy().ends_with("README (2)"));
    }
}
