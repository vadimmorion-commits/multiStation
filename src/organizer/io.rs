//! Безопасный ввод-вывод организатора: проверка путей, копирование с проверкой SHA-256, перенос без перезаписи,
//! карантин вместо удаления, санитизация имён Windows, свободное место и занятые файлы.
//!
//! Правила слоя:
//! - все обращения к файловой системе идут через [`long_path`] (на Windows префикс `\\?\`, длинные пути работают);
//! - ничего не перезаписывается: приёмник, который уже существует, даёт [`IoError::Exists`];
//! - исходник при переносе между томами не удаляется, а уходит в карантин `.dpp-quarantine/<пакет>/` на своём томе;
//! - пути, которые возвращает слой и которые пишутся в БД, хранятся без префикса `\\?\` ([`strip_long_path`]).
//!
//! Имена не приводятся к NFC: в зависимостях нет `unicode-normalization` ([`NFC_NORMALIZED`] = false).

use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// Суффикс временного файла, в который идёт копирование до проверки и атомарного переименования.
pub const PART_SUFFIX: &str = ".dpp-part";
/// Скрытая папка карантина в корне источника (на том же томе).
pub const QUARANTINE_DIR: &str = ".dpp-quarantine";
/// Наибольшая длина одного сегмента пути после санитизации (в символах).
pub const MAX_SEGMENT_CHARS: usize = 120;
/// Нормализация имён в NFC не выполняется: нет зависимости. При появлении `unicode-normalization` включить
/// в [`sanitize_segment`] и поставить `true`.
pub const NFC_NORMALIZED: bool = false;
/// Запас свободного места по умолчанию сверх объёма пакета.
pub const DEFAULT_SPACE_RESERVE: u64 = 256 * 1024 * 1024;

const BLOCK: usize = 1 << 20;
const MAX_UNIQUE_ATTEMPTS: u32 = 10_000;
/// Служебные папки, в которые организатор не заходит ни как в источник, ни как в приёмник.
const FORBIDDEN_NAMES: &[&str] = &["$recycle.bin", "system volume information", QUARANTINE_DIR];

// ---------- ошибки ----------

#[derive(Debug)]
pub enum IoError {
    /// Путь вне разрешённых корней, системный, с `..`, корень диска и т. п.
    NotAllowed {
        path: PathBuf,
        reason: &'static str,
    },
    NotFound(PathBuf),
    /// Приёмник уже существует: перезаписи нет.
    Exists(PathBuf),
    /// Файл занят другой программой (ERROR_SHARING_VIOLATION / ERROR_LOCK_VIOLATION): операцию стоит отложить.
    Busy(PathBuf),
    /// Хэш записанной копии не совпал с хэшем прочитанного источника; частичный файл удалён.
    HashMismatch {
        path: PathBuf,
        expected: String,
        actual: String,
    },
    /// Источник изменился (размер или время изменения), пока шло копирование; частичный файл удалён.
    SourceChanged(PathBuf),
    NoSpace {
        path: PathBuf,
        needed: u64,
        available: u64,
    },
    Io {
        path: PathBuf,
        source: io::Error,
    },
}

impl IoError {
    pub fn code(&self) -> &'static str {
        match self {
            IoError::NotAllowed { .. } => "not_allowed",
            IoError::NotFound(_) => "not_found",
            IoError::Exists(_) => "exists",
            IoError::Busy(_) => "busy",
            IoError::HashMismatch { .. } => "hash_mismatch",
            IoError::SourceChanged(_) => "source_changed",
            IoError::NoSpace { .. } => "no_space",
            IoError::Io { .. } => "io",
        }
    }
}

impl fmt::Display for IoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IoError::NotAllowed { path, reason } => {
                write!(f, "path is not allowed ({reason}): {}", path.display())
            }
            IoError::NotFound(p) => write!(f, "file not found: {}", p.display()),
            IoError::Exists(p) => write!(f, "target already exists: {}", p.display()),
            IoError::Busy(p) => write!(f, "file is in use by another program: {}", p.display()),
            IoError::HashMismatch { path, .. } => write!(
                f,
                "copy verification failed (checksum mismatch): {}",
                path.display()
            ),
            IoError::SourceChanged(p) => {
                write!(f, "file changed while it was being copied: {}", p.display())
            }
            IoError::NoSpace {
                path,
                needed,
                available,
            } => {
                write!(
                    f,
                    "not enough free space at {} (needed {needed} bytes, available {available})",
                    path.display()
                )
            }
            IoError::Io { path, source } => write!(f, "io error at {}: {source}", path.display()),
        }
    }
}

impl std::error::Error for IoError {}

impl From<IoError> for crate::error::AppError {
    fn from(e: IoError) -> Self {
        use axum::http::StatusCode;
        let status = match &e {
            IoError::NotAllowed { .. } => StatusCode::FORBIDDEN,
            IoError::NotFound(_) => StatusCode::NOT_FOUND,
            IoError::Exists(_) | IoError::Busy(_) | IoError::SourceChanged(_) => {
                StatusCode::CONFLICT
            }
            IoError::NoSpace { .. } => StatusCode::INSUFFICIENT_STORAGE,
            IoError::HashMismatch { .. } | IoError::Io { .. } => StatusCode::INTERNAL_SERVER_ERROR,
        };
        crate::error::AppError::new(status, e.to_string())
    }
}

fn not_allowed(path: &Path, reason: &'static str) -> IoError {
    IoError::NotAllowed {
        path: path.to_path_buf(),
        reason,
    }
}

/// Занятый файл: на Windows ERROR_SHARING_VIOLATION (32) и ERROR_LOCK_VIOLATION (33), на Unix ETXTBSY.
pub fn is_busy(e: &io::Error) -> bool {
    #[cfg(windows)]
    {
        matches!(e.raw_os_error(), Some(32 | 33))
    }
    #[cfg(not(windows))]
    {
        matches!(e.raw_os_error(), Some(26))
    }
}

fn is_no_space(e: &io::Error) -> bool {
    if e.kind() == io::ErrorKind::StorageFull {
        return true;
    }
    #[cfg(windows)]
    {
        matches!(e.raw_os_error(), Some(112 | 39))
    }
    #[cfg(not(windows))]
    {
        matches!(e.raw_os_error(), Some(28))
    }
}

/// Перенос между томами невозможен простым переименованием (ERROR_NOT_SAME_DEVICE / EXDEV).
pub fn is_cross_device(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::CrossesDevices || {
        #[cfg(windows)]
        {
            matches!(e.raw_os_error(), Some(17))
        }
        #[cfg(not(windows))]
        {
            matches!(e.raw_os_error(), Some(18))
        }
    }
}

/// Переводит ошибку ОС в ошибку слоя с путём, к которому она относится.
pub fn classify(e: io::Error, path: &Path) -> IoError {
    let path = strip_long_path(path);
    if is_busy(&e) {
        return IoError::Busy(path);
    }
    if is_no_space(&e) {
        return IoError::NoSpace {
            path,
            needed: 0,
            available: 0,
        };
    }
    match e.kind() {
        io::ErrorKind::NotFound => IoError::NotFound(path),
        io::ErrorKind::AlreadyExists => IoError::Exists(path),
        _ => IoError::Io { path, source: e },
    }
}

// ---------- длинные пути ----------

fn is_drive_abs(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\'
}

/// Строковая форма [`long_path`] (чистая функция, проверяется на любой ОС):
/// `C:\a\b` → `\\?\C:\a\b`, `\\server\share\x` → `\\?\UNC\server\share\x`; `/` заменяются на `\`,
/// компоненты `.` и пустые убираются. Уже префиксные пути и относительные возвращаются как есть.
pub fn long_path_str(s: &str) -> String {
    if s.starts_with(r"\\?\")
        || s.starts_with(r"\\.\")
        || s.starts_with("//?/")
        || s.starts_with("//./")
    {
        return s.replace('/', "\\");
    }
    let s = s.replace('/', "\\");
    let (prefix, rest, drive) = if let Some(rest) = s.strip_prefix(r"\\") {
        (r"\\?\UNC\", rest.to_string(), false)
    } else if is_drive_abs(&s) {
        (r"\\?\", s.clone(), true)
    } else {
        return s;
    };
    let parts: Vec<&str> = rest
        .split('\\')
        .filter(|seg| !seg.is_empty() && *seg != ".")
        .collect();
    let mut out = format!("{prefix}{}", parts.join("\\"));
    if drive && parts.len() == 1 {
        out.push('\\');
    }
    out
}

/// Обратное к [`long_path_str`]: `\\?\UNC\server\share` → `\\server\share`, `\\?\C:\x` → `C:\x`.
pub fn strip_long_path_str(s: &str) -> String {
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        if is_drive_abs(rest) || (rest.len() == 2 && rest.as_bytes()[1] == b':') {
            return rest.to_string();
        }
    }
    s.to_string()
}

/// Путь для системного вызова: на Windows с префиксом `\\?\` (снимает предел 260 символов), на других ОС как есть.
pub fn long_path(p: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        match p.to_str() {
            Some(s) => PathBuf::from(long_path_str(s)),
            None => p.to_path_buf(),
        }
    }
    #[cfg(not(windows))]
    {
        p.to_path_buf()
    }
}

/// Путь для хранения и показа: без префикса `\\?\`.
pub fn strip_long_path(p: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        match p.to_str() {
            Some(s) => PathBuf::from(strip_long_path_str(s)),
            None => p.to_path_buf(),
        }
    }
    #[cfg(not(windows))]
    {
        p.to_path_buf()
    }
}

fn lp(p: &Path) -> PathBuf {
    long_path(p)
}

/// Есть ли что-то по пути (включая битые ссылки).
pub fn exists(p: &Path) -> bool {
    fs::symlink_metadata(lp(p)).is_ok()
}

fn canonical(p: &Path) -> Result<PathBuf, IoError> {
    fs::canonicalize(lp(p))
        .map(|c| strip_long_path(&c))
        .map_err(|e| classify(e, p))
}

// ---------- проверка путей ----------

fn comp_eq(a: &OsStr, b: &OsStr) -> bool {
    #[cfg(windows)]
    {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

/// `path` лежит внутри `base` или совпадает с ним (по компонентам; на Windows без учёта регистра).
pub fn path_within(path: &Path, base: &Path) -> bool {
    let mut pc = path.components();
    for bc in base.components() {
        match pc.next() {
            Some(x) if comp_eq(x.as_os_str(), bc.as_os_str()) => {}
            _ => return false,
        }
    }
    true
}

fn lexical_check(p: &Path) -> Result<(), IoError> {
    if !p.is_absolute() {
        return Err(not_allowed(p, "path must be absolute"));
    }
    let s = p.to_string_lossy();
    if s.starts_with(r"\\.\") || s.starts_with("//./") || s.starts_with(r"\\?\GLOBALROOT") {
        return Err(not_allowed(p, "device paths are not allowed"));
    }
    if s.to_lowercase().starts_with(r"\\?\volume{") {
        return Err(not_allowed(p, "volume paths are not allowed"));
    }
    if let Some(reason) = local_unc_reason(&s) {
        return Err(not_allowed(p, reason));
    }
    for c in p.components() {
        match c {
            Component::ParentDir => return Err(not_allowed(p, "'..' is not allowed")),
            Component::Normal(n) => {
                let s = n.to_string_lossy();
                if s.contains(':') {
                    return Err(not_allowed(p, "alternate data streams are not allowed"));
                }
                let lower = s.to_lowercase();
                if FORBIDDEN_NAMES.contains(&lower.as_str()) {
                    return Err(not_allowed(p, "service folder"));
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Сервер и общая папка UNC-пути (`\\server\share\...`, `//server/share`, `\\?\UNC\server\share`).
fn unc_parts(s: &str) -> Option<(String, String)> {
    let lower = s.replace('/', "\\");
    let rest = if let Some(r) = lower
        .strip_prefix(r"\\?\UNC\")
        .or_else(|| lower.strip_prefix(r"\\?\unc\"))
    {
        r.to_string()
    } else if let Some(r) = lower.strip_prefix(r"\\") {
        if r.starts_with('?') || (r.starts_with('.') && r[1..].starts_with('\\')) {
            return None;
        }
        r.to_string()
    } else {
        return None;
    };
    let mut it = rest.split('\\').filter(|x| !x.is_empty());
    let server = it.next()?.to_lowercase();
    let share = it.next().unwrap_or("").to_lowercase();
    Some((server, share))
}

/// Имена этого компьютера: NetBIOS (`COMPUTERNAME`) и имя узла.
fn this_computer_names() -> Vec<String> {
    let mut out = Vec::new();
    for var in ["COMPUTERNAME", "HOSTNAME"] {
        if let Ok(v) = std::env::var(var) {
            let v = v.trim().to_lowercase();
            if !v.is_empty() {
                out.push(v);
            }
        }
    }
    out
}

/// UNC-путь, который ведёт на этот же компьютер (`\\localhost\`, `\\127.0.0.1\`, `\\<имя ПК>\`) или в
/// административную общую папку (`\\server\C$`, `ADMIN$`): так можно было бы обойти запрет системных папок,
/// потому что каноническая форма такого пути не совпадает с `C:\Windows`. Сетевые папки других компьютеров
/// (обычные общие папки) разрешены.
pub fn local_unc_reason(path: &str) -> Option<&'static str> {
    let (server, share) = unc_parts(path)?;
    if share.ends_with('$') {
        return Some("administrative shares are not allowed");
    }
    let host = server
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    let first_label = host.split('.').next().unwrap_or("").to_string();
    let is_loopback = host == "localhost"
        || host.ends_with(".localhost")
        || host.starts_with("127.")
        || host == "::1"
        || host == "0:0:0:0:0:0:0:1"
        || host == "0.0.0.0"
        || (host.ends_with(".ipv6-literal.net") && host.starts_with("--1"));
    let is_self = this_computer_names()
        .iter()
        .any(|n| *n == host || *n == first_label);
    if is_loopback || is_self {
        return Some("network path to this computer is not allowed");
    }
    None
}

/// Системные папки, куда организатор не заходит никогда (дополнительно к каталогу данных узла).
pub fn system_paths() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        for var in [
            "SystemRoot",
            "windir",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramW6432",
            "ProgramData",
        ] {
            if let Some(v) = std::env::var_os(var) {
                if !v.is_empty() {
                    out.push(PathBuf::from(v));
                }
            }
        }
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        for dir in [
            "Windows",
            "Program Files",
            "Program Files (x86)",
            "ProgramData",
        ] {
            out.push(PathBuf::from(format!(r"{drive}\{dir}")));
        }
    }
    #[cfg(not(windows))]
    {
        for dir in [
            "/bin", "/boot", "/dev", "/etc", "/lib", "/lib64", "/proc", "/sbin", "/sys", "/usr",
            "/System",
        ] {
            out.push(PathBuf::from(dir));
        }
    }
    out
}

/// Разрешённые корни и запрещённые области. Пути проверяются после каноникализации: ссылка или junction
/// внутри корня, ведущие наружу, отклоняются.
#[derive(Debug, Clone)]
pub struct PathGuard {
    roots: Vec<PathBuf>,
    forbidden: Vec<PathBuf>,
}

impl PathGuard {
    /// `roots` — явно добавленные владельцем папки; `data_dir` — каталог данных узла (запрещён всегда).
    /// Корень диска, системная папка и несуществующая папка корнем быть не могут.
    pub fn new(roots: &[PathBuf], data_dir: Option<&Path>) -> Result<PathGuard, IoError> {
        let mut forbidden: Vec<PathBuf> = system_paths()
            .into_iter()
            .map(|p| canonical(&p).unwrap_or(p))
            .collect();
        if let Some(d) = data_dir {
            forbidden.push(canonical(d).unwrap_or_else(|_| d.to_path_buf()));
        }
        let mut out: Vec<PathBuf> = Vec::new();
        for r in roots {
            let r = strip_long_path(r);
            lexical_check(&r)?;
            let meta = fs::metadata(lp(&r)).map_err(|e| classify(e, &r))?;
            if !meta.is_dir() {
                return Err(not_allowed(&r, "root is not a folder"));
            }
            let c = canonical(&r)?;
            if let Some(reason) = local_unc_reason(&c.to_string_lossy()) {
                return Err(not_allowed(&c, reason));
            }
            if c.parent().is_none() {
                return Err(not_allowed(&c, "a whole drive cannot be a root"));
            }
            if forbidden.iter().any(|f| path_within(&c, f)) {
                return Err(not_allowed(&c, "system or program folder"));
            }
            if !out.iter().any(|o| o == &c) {
                out.push(c);
            }
        }
        if out.is_empty() {
            return Err(not_allowed(Path::new(""), "no folders were added"));
        }
        Ok(PathGuard {
            roots: out,
            forbidden,
        })
    }

    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// Самый глубокий корень, внутри которого лежит путь.
    pub fn root_of(&self, p: &Path) -> Option<&Path> {
        self.roots
            .iter()
            .filter(|r| path_within(p, r))
            .max_by_key(|r| r.components().count())
            .map(|r| r.as_path())
    }

    /// Источник: существующий обычный файл строго внутри корня. Возвращает канонический путь без `\\?\`.
    pub fn check_source(&self, p: &Path) -> Result<PathBuf, IoError> {
        let full = self.resolve(p)?;
        let meta = fs::metadata(lp(&full)).map_err(|e| classify(e, &full))?;
        if !meta.is_file() {
            return Err(not_allowed(&full, "not a regular file"));
        }
        Ok(full)
    }

    /// Приёмник: может не существовать; существующая часть пути каноникализируется и должна быть внутри корня.
    pub fn check_target(&self, p: &Path) -> Result<PathBuf, IoError> {
        self.resolve(p)
    }

    fn resolve(&self, p: &Path) -> Result<PathBuf, IoError> {
        let p = strip_long_path(p);
        lexical_check(&p)?;
        let mut existing = p.clone();
        let mut rest: Vec<OsString> = Vec::new();
        while !exists(&existing) {
            match (existing.file_name(), existing.parent()) {
                (Some(name), Some(parent)) => {
                    rest.push(name.to_os_string());
                    existing = parent.to_path_buf();
                }
                _ => return Err(IoError::NotFound(p)),
            }
        }
        let mut full = canonical(&existing)?;
        for name in rest.iter().rev() {
            full.push(name);
        }
        if let Some(reason) = local_unc_reason(&full.to_string_lossy()) {
            return Err(not_allowed(&full, reason));
        }
        let root = self
            .roots
            .iter()
            .filter(|r| path_within(&full, r) && full.components().count() > r.components().count())
            .max_by_key(|r| r.components().count());
        let Some(root) = root else {
            return Err(not_allowed(&full, "outside the added folders"));
        };
        if self.forbidden.iter().any(|f| path_within(&full, f)) {
            return Err(not_allowed(&full, "system or program folder"));
        }
        // Каноникализация могла привести в служебную папку внутри корня (например, ссылкой в карантин).
        for c in full.components().skip(root.components().count()) {
            if let Component::Normal(n) = c {
                if FORBIDDEN_NAMES.contains(&n.to_string_lossy().to_lowercase().as_str()) {
                    return Err(not_allowed(&full, "service folder"));
                }
            }
        }
        Ok(full)
    }
}

// ---------- имена ----------

const RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "COM¹", "COM²", "COM³", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8",
    "LPT9", "LPT¹", "LPT²", "LPT³", "CONIN$", "CONOUT$",
];

fn trim_tail(s: &str) -> &str {
    s.trim_end_matches(['.', ' '])
}

/// Делит имя на основу и расширение по последней точке; точка в начале (скрытые файлы) расширением не считается.
fn split_ext(name: &str) -> (&str, Option<&str>) {
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => (&name[..i], Some(&name[i + 1..])),
        _ => (name, None),
    }
}

/// Делает из строки допустимое имя файла или папки Windows: недопустимые символы `<>:"/\|?*` и управляющие
/// заменяются на `_`, пробелы по краям и точки в конце убираются, зарезервированные имена (CON, PRN, AUX, NUL,
/// COM1–9, LPT1–9, в том числе с расширением) получают префикс `_`, длина ограничена [`MAX_SEGMENT_CHARS`]
/// символами с сохранением расширения. Пустой результат — `_`. NFC не применяется ([`NFC_NORMALIZED`]).
pub fn sanitize_segment(name: &str) -> String {
    let mapped: String = name
        .chars()
        .map(|c| {
            if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let mut s = trim_tail(mapped.trim_start_matches(' ')).to_string();
    if s.is_empty() {
        return "_".into();
    }
    let base = trim_tail(s.split('.').next().unwrap_or(""));
    if RESERVED
        .iter()
        .any(|r| r.eq_ignore_ascii_case(base) || base.to_uppercase() == *r)
    {
        s = format!("_{s}");
    }
    if s.chars().count() > MAX_SEGMENT_CHARS {
        let (stem, ext) = split_ext(&s);
        s = match ext {
            Some(ext) if ext.chars().count() <= 16 => {
                let keep = MAX_SEGMENT_CHARS - ext.chars().count() - 1;
                let stem: String = stem.chars().take(keep).collect();
                let stem = trim_tail(&stem);
                if stem.is_empty() {
                    "_".to_string() + "." + ext
                } else {
                    format!("{stem}.{ext}")
                }
            }
            _ => {
                let cut: String = s.chars().take(MAX_SEGMENT_CHARS).collect();
                let cut = trim_tail(&cut).to_string();
                if cut.is_empty() {
                    "_".into()
                } else {
                    cut
                }
            }
        };
    }
    s
}

/// Свободное имя в папке: `name`, затем `name (2).ext`, `name (3).ext` и т. д.
pub fn unique_name(dir: &Path, name: &str) -> Result<PathBuf, IoError> {
    let first = dir.join(name);
    if !exists(&first) {
        return Ok(first);
    }
    let (stem, ext) = split_ext(name);
    for n in 2..MAX_UNIQUE_ATTEMPTS {
        let candidate = match ext {
            Some(ext) => dir.join(format!("{stem} ({n}).{ext}")),
            None => dir.join(format!("{stem} ({n})")),
        };
        if !exists(&candidate) && !exists(&part_path(&candidate)) {
            return Ok(candidate);
        }
    }
    Err(IoError::Exists(first))
}

// ---------- папки ----------

/// Создаёт папку со всеми недостающими родителями. Возвращает созданные папки сверху вниз (для `org_dirs_created`).
pub fn ensure_dir(dir: &Path) -> Result<Vec<PathBuf>, IoError> {
    let dir = strip_long_path(dir);
    let mut missing: Vec<PathBuf> = Vec::new();
    let mut cur = dir.clone();
    while !exists(&cur) {
        missing.push(cur.clone());
        match cur.parent() {
            Some(p) => cur = p.to_path_buf(),
            None => break,
        }
    }
    let mut created = Vec::new();
    for d in missing.into_iter().rev() {
        match fs::create_dir(lp(&d)) {
            Ok(()) => created.push(d),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(classify(e, &d)),
        }
    }
    if !fs::metadata(lp(&dir)).map(|m| m.is_dir()).unwrap_or(false) {
        return Err(not_allowed(&dir, "not a folder"));
    }
    Ok(created)
}

/// Удаляет пустые папки от `start` вверх до `stop` включительно; останавливается на первой непустой.
pub fn prune_empty_dirs(start: &Path, stop: &Path) {
    let mut cur = start.to_path_buf();
    while path_within(&cur, stop) {
        if fs::remove_dir(lp(&cur)).is_err() {
            break;
        }
        if cur.components().count() <= stop.components().count() {
            break;
        }
        match cur.parent() {
            Some(p) => cur = p.to_path_buf(),
            None => break,
        }
    }
}

// ---------- системные вызовы Windows ----------

#[cfg(windows)]
mod win {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    pub const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
    pub const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    pub const INVALID_FILE_ATTRIBUTES: u32 = u32::MAX;
    pub const FILE_SHARE_READ: u32 = 0x1;

    #[link(name = "kernel32")]
    extern "system" {
        pub fn MoveFileExW(existing: *const u16, new: *const u16, flags: u32) -> i32;
        pub fn GetDiskFreeSpaceExW(
            dir: *const u16,
            free_to_caller: *mut u64,
            total: *mut u64,
            total_free: *mut u64,
        ) -> i32;
        pub fn GetFileAttributesW(name: *const u16) -> u32;
        pub fn SetFileAttributesW(name: *const u16, attrs: u32) -> i32;
    }

    pub fn wide(p: &Path) -> Vec<u16> {
        p.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }
}

/// Переименование без перезаписи: если приёмник есть, ошибка `AlreadyExists`; между томами — ошибка
/// «другой том» ([`is_cross_device`]), копирование здесь не выполняется.
pub fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        let f = win::wide(&lp(from));
        let t = win::wide(&lp(to));
        // SAFETY: обе строки UTF-16 с завершающим нулём живут до конца вызова.
        let ok = unsafe { win::MoveFileExW(f.as_ptr(), t.as_ptr(), win::MOVEFILE_WRITE_THROUGH) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        if exists(to) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "target exists",
            ));
        }
        match fs::hard_link(from, to) {
            Ok(()) => fs::remove_file(from),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists || is_cross_device(&e) => Err(e),
            Err(_) => {
                if exists(to) {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        "target exists",
                    ));
                }
                fs::rename(from, to)
            }
        }
    }
}

/// Помечает папку скрытой (Windows); на других ОС имя с точкой уже скрыто.
pub fn set_hidden(p: &Path) {
    #[cfg(windows)]
    {
        let w = win::wide(&lp(p));
        // SAFETY: строка с завершающим нулём живёт до конца вызовов.
        unsafe {
            let attrs = win::GetFileAttributesW(w.as_ptr());
            if attrs != win::INVALID_FILE_ATTRIBUTES && attrs & win::FILE_ATTRIBUTE_HIDDEN == 0 {
                win::SetFileAttributesW(w.as_ptr(), attrs | win::FILE_ATTRIBUTE_HIDDEN);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = p;
    }
}

// ---------- свободное место ----------

fn nearest_existing_dir(p: &Path) -> Option<PathBuf> {
    let mut cur = strip_long_path(p);
    loop {
        if fs::metadata(lp(&cur)).map(|m| m.is_dir()).unwrap_or(false) {
            return Some(cur);
        }
        cur = cur.parent()?.to_path_buf();
    }
}

/// Свободное место (доступное текущему пользователю) на томе, где лежит путь или его ближайший существующий родитель.
pub fn free_space(p: &Path) -> io::Result<u64> {
    let dir = nearest_existing_dir(p)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no existing parent folder"))?;
    #[cfg(windows)]
    {
        let try_path = |path: &Path| -> io::Result<u64> {
            let mut s = path.as_os_str().to_os_string();
            if !s.to_string_lossy().ends_with('\\') {
                s.push("\\");
            }
            let w = win::wide(Path::new(&s));
            let mut avail: u64 = 0;
            // SAFETY: указатели на локальные переменные, строка с завершающим нулём.
            let ok = unsafe {
                win::GetDiskFreeSpaceExW(
                    w.as_ptr(),
                    &mut avail,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(avail)
            }
        };
        try_path(&lp(&dir)).or_else(|_| try_path(&dir))
    }
    #[cfg(not(windows))]
    {
        let out = std::process::Command::new("df")
            .arg("-Pk")
            .arg(&dir)
            .output()?;
        let text = String::from_utf8_lossy(&out.stdout);
        text.lines()
            .nth(1)
            .and_then(|l| l.split_whitespace().nth(3))
            .and_then(|v| v.parse::<u64>().ok())
            .map(|kb| kb * 1024)
            .ok_or_else(|| io::Error::new(io::ErrorKind::Other, "cannot read free space"))
    }
}

/// Проверка перед пакетом: на томе приёмника должно быть `needed + reserve` байт. Возвращает доступный объём.
pub fn check_free_space(target: &Path, needed: u64, reserve: u64) -> Result<u64, IoError> {
    let available = free_space(target).map_err(|e| classify(e, target))?;
    if available < needed.saturating_add(reserve) {
        return Err(IoError::NoSpace {
            path: strip_long_path(target),
            needed: needed.saturating_add(reserve),
            available,
        });
    }
    Ok(available)
}

// ---------- хэши и копирование ----------

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hash_reader(r: &mut impl Read) -> io::Result<(String, u64)> {
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; BLOCK];
    let mut total = 0u64;
    loop {
        let n = match r.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        hasher.update(&buf[..n]);
        total += n as u64;
    }
    Ok((to_hex(&hasher.finalize()), total))
}

/// SHA-256 файла (шестнадцатеричная строка) и его размер.
pub fn hash_file(p: &Path) -> Result<(String, u64), IoError> {
    let mut f = File::open(lp(p)).map_err(|e| classify(e, p))?;
    hash_reader(&mut f).map_err(|e| classify(e, p))
}

/// Время изменения в секундах Unix (для журнала).
pub fn unix_secs(t: SystemTime) -> i64 {
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    }
}

/// Путь временного файла копирования: `<dst>.dpp-part`.
pub fn part_path(dst: &Path) -> PathBuf {
    let mut s = dst.as_os_str().to_os_string();
    s.push(PART_SUFFIX);
    PathBuf::from(s)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopyOutcome {
    pub size: u64,
    pub sha_src: String,
    pub sha_dst: String,
    /// Время изменения источника, перенесённое на копию (секунды Unix).
    pub mtime: i64,
}

/// Точки, в которых тесты могут вмешаться в копирование (имитация подмены, занятости и сбоев).
pub enum CopyStage<'a> {
    /// Записан очередной блок; `copied` — байт всего.
    ChunkWritten {
        source: &'a Path,
        part: &'a Path,
        copied: u64,
    },
    /// Данные записаны и сброшены на диск, сейчас начнётся проверка хэша приёмника.
    BeforeVerify { source: &'a Path, part: &'a Path },
}

#[derive(Default)]
pub struct CopyOptions<'a> {
    pub hook: Option<&'a dyn Fn(CopyStage<'_>)>,
}

fn open_source(src: &Path) -> Result<File, IoError> {
    let mut o = OpenOptions::new();
    o.read(true);
    #[cfg(windows)]
    {
        // Пока идёт копирование, другие программы могут читать файл, но не писать в него.
        use std::os::windows::fs::OpenOptionsExt;
        o.share_mode(win::FILE_SHARE_READ);
    }
    o.open(lp(src)).map_err(|e| classify(e, src))
}

/// Копирование с проверкой: см. [`copy_verified_with`].
pub fn copy_verified(src: &Path, dst: &Path) -> Result<CopyOutcome, IoError> {
    copy_verified_with(src, dst, &CopyOptions::default())
}

/// Копирует `src` в `dst` блоками, считая SHA-256 на лету, в `<dst>.dpp-part`; затем `fsync`, повторное чтение
/// копии и сверка хэша, перенос времени изменения и атомарное переименование без перезаписи.
/// Если `dst` существует — [`IoError::Exists`]. При любой ошибке частичный файл удаляется, источник не трогается.
pub fn copy_verified_with(
    src: &Path,
    dst: &Path,
    opts: &CopyOptions<'_>,
) -> Result<CopyOutcome, IoError> {
    let src = strip_long_path(src);
    let dst = strip_long_path(dst);
    if exists(&dst) {
        return Err(IoError::Exists(dst));
    }
    let part = part_path(&dst);
    if exists(&part) {
        // Остаток прерванного копирования: это наш временный файл.
        fs::remove_file(lp(&part)).map_err(|e| classify(e, &part))?;
    }
    let outcome = write_part(&src, &part, opts);
    let result = outcome.and_then(|o| match rename_noreplace(&part, &dst) {
        Ok(()) => Ok(o),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(IoError::Exists(dst.clone())),
        Err(e) => Err(classify(e, &dst)),
    });
    if result.is_err() {
        let _ = fs::remove_file(lp(&part));
    }
    result
}

fn write_part(src: &Path, part: &Path, opts: &CopyOptions<'_>) -> Result<CopyOutcome, IoError> {
    let mut input = open_source(src)?;
    let before = input.metadata().map_err(|e| classify(e, src))?;
    if !before.is_file() {
        return Err(not_allowed(src, "not a regular file"));
    }
    let mut out = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(lp(part))
        .map_err(|e| classify(e, part))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; BLOCK];
    let mut copied = 0u64;
    loop {
        let n = match input.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(classify(e, src)),
        };
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(|e| classify(e, part))?;
        copied += n as u64;
        if let Some(hook) = opts.hook {
            hook(CopyStage::ChunkWritten {
                source: src,
                part,
                copied,
            });
        }
    }
    let sha_src = to_hex(&hasher.finalize());
    out.flush().map_err(|e| classify(e, part))?;
    out.sync_all().map_err(|e| classify(e, part))?;

    let after = fs::metadata(lp(src)).map_err(|e| classify(e, src))?;
    if after.len() != before.len()
        || copied != before.len()
        || after.modified().ok() != before.modified().ok()
    {
        return Err(IoError::SourceChanged(src.to_path_buf()));
    }
    if let Some(hook) = opts.hook {
        hook(CopyStage::BeforeVerify { source: src, part });
    }
    out.seek(SeekFrom::Start(0))
        .map_err(|e| classify(e, part))?;
    let (sha_dst, dst_len) = hash_reader(&mut out).map_err(|e| classify(e, part))?;
    if sha_dst != sha_src || dst_len != copied {
        return Err(IoError::HashMismatch {
            path: part.to_path_buf(),
            expected: sha_src,
            actual: sha_dst,
        });
    }
    let mtime = before.modified().ok();
    if let Some(m) = mtime {
        out.set_modified(m).map_err(|e| classify(e, part))?;
    }
    out.sync_all().map_err(|e| classify(e, part))?;
    drop(out);
    drop(input);
    Ok(CopyOutcome {
        size: copied,
        sha_src,
        sha_dst,
        mtime: mtime.map(unix_secs).unwrap_or(0),
    })
}

// ---------- перенос ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveMethod {
    /// Тот же том: переименование, размер и время изменения сверены.
    Rename,
    /// Разные тома: проверенная копия, оригинал в карантине.
    CopyAndQuarantine,
}

#[derive(Debug, Clone)]
pub struct MoveOutcome {
    pub method: MoveMethod,
    pub size: u64,
    pub mtime: i64,
    pub copy: Option<CopyOutcome>,
    pub quarantine: Option<QuarantineEntry>,
    /// Предупреждение (не ошибка): например, после переименования на том же томе размер или время изменения
    /// отличаются от прочитанных до него (файл тронули в эти миллисекунды или ФС округлила время).
    pub warning: Option<&'static str>,
}

#[derive(Clone, Copy, Default)]
pub struct MoveOptions<'a> {
    /// Всегда идти веткой «копия + карантин» (для тестов и для томов, где переименование ненадёжно).
    pub force_copy: bool,
    /// Для тестов: вызывается после проверенной копии, перед повторной сверкой источника.
    pub after_copy: Option<&'a dyn Fn(&Path)>,
}

impl fmt::Debug for MoveOptions<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MoveOptions")
            .field("force_copy", &self.force_copy)
            .finish()
    }
}

/// Источник всё ещё тот, что скопирован: размер, время изменения и SHA-256.
fn source_still_matches(
    src: &Path,
    copy: &CopyOutcome,
    opts: &MoveOptions<'_>,
) -> Result<(), IoError> {
    if let Some(hook) = opts.after_copy {
        hook(src);
    }
    let meta = fs::metadata(lp(src)).map_err(|e| classify(e, src))?;
    let mtime = meta.modified().ok().map(unix_secs).unwrap_or(0);
    if meta.len() != copy.size || mtime != copy.mtime {
        return Err(IoError::SourceChanged(src.to_path_buf()));
    }
    let (sha, len) = hash_file(src)?;
    if sha != copy.sha_src || len != copy.size {
        return Err(IoError::SourceChanged(src.to_path_buf()));
    }
    Ok(())
}

/// Перенос файла. Тот же том — переименование без перезаписи со сверкой размера и времени изменения.
/// Разные тома (или `force_copy`) — [`copy_verified`], затем исходник уходит в карантин корня `source_root`
/// (не удаляется). Если карантин не удался, только что созданная копия удаляется и исходник остаётся на месте.
pub fn move_verified(
    src: &Path,
    dst: &Path,
    source_root: &Path,
    q: &QuarantineCtx<'_>,
    opts: &MoveOptions<'_>,
) -> Result<MoveOutcome, IoError> {
    let src = strip_long_path(src);
    let dst = strip_long_path(dst);
    if exists(&dst) {
        return Err(IoError::Exists(dst));
    }
    let before = fs::metadata(lp(&src)).map_err(|e| classify(e, &src))?;
    if !before.is_file() {
        return Err(not_allowed(&src, "not a regular file"));
    }
    let mtime = before.modified().ok();
    if !opts.force_copy {
        match rename_noreplace(&src, &dst) {
            Ok(()) => {
                // Переименование уже выполнено: файл на новом месте целиком (rename атомарен). Расхождение
                // размера или времени — не повод сообщать об ошибке (повторить операцию было бы уже нечем),
                // а только предупреждение.
                let after = fs::metadata(lp(&dst)).ok();
                let changed = after
                    .as_ref()
                    .map(|a| a.len() != before.len() || a.modified().ok() != mtime)
                    .unwrap_or(false);
                return Ok(MoveOutcome {
                    method: MoveMethod::Rename,
                    size: after.as_ref().map(|a| a.len()).unwrap_or(before.len()),
                    mtime: after
                        .and_then(|a| a.modified().ok())
                        .or(mtime)
                        .map(unix_secs)
                        .unwrap_or(0),
                    copy: None,
                    quarantine: None,
                    warning: if changed {
                        Some("changed_during_rename")
                    } else {
                        None
                    },
                });
            }
            Err(e) if is_cross_device(&e) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(IoError::Exists(dst)),
            Err(e) => return Err(classify(e, &src)),
        }
    }
    let copy = copy_verified(&src, &dst)?;
    // Между концом копирования и карантином источник могли изменить: тогда копия уже не та. Сверяем размер,
    // время изменения и хэш; при расхождении удаляем только что сделанную копию, оригинал остаётся на месте.
    if let Err(e) = source_still_matches(&src, &copy, opts) {
        let _ = fs::remove_file(lp(&dst));
        return Err(e);
    }
    let q = QuarantineCtx {
        reason: Q_MOVE_SOURCE,
        ..*q
    };
    match quarantine_put(&q, source_root, &src, Some(&copy.sha_src)) {
        Ok(entry) => Ok(MoveOutcome {
            method: MoveMethod::CopyAndQuarantine,
            size: copy.size,
            mtime: copy.mtime,
            copy: Some(copy),
            quarantine: Some(entry),
            warning: None,
        }),
        Err(e) => {
            let _ = fs::remove_file(lp(&dst));
            Err(e)
        }
    }
}

// ---------- карантин ----------

/// Причина записи карантина (`org_quarantine.reason`): по ней откат отличает заменённый файл и оригинал переноса
/// от копии, которую убрал в карантин сам откат. Пустая причина — запись старой версии (до столбца `reason`).
pub const Q_REPLACED: &str = "replaced";
/// Оригинал переноса между томами.
pub const Q_MOVE_SOURCE: &str = "move_source";
/// Дубликат, убранный операцией `quarantine`.
pub const Q_DUPLICATE: &str = "duplicate";
/// Файл пакета, убранный с приёмника откатом.
pub const Q_ROLLBACK: &str = "rollback";

/// Контекст записи в карантин: база (блокируется коротко, не на время работы с файлами), пакет, время.
#[derive(Clone, Copy)]
pub struct QuarantineCtx<'a> {
    pub db: &'a Mutex<Connection>,
    pub batch_id: &'a str,
    pub op_id: Option<i64>,
    /// Текущее время, секунды Unix (параметром, чтобы тесты управляли сроком).
    pub now: i64,
    /// Срок хранения в днях (см. [`crate::organizer::quarantine_days`]).
    pub retention_days: i64,
    /// Причина записи: [`Q_REPLACED`], [`Q_MOVE_SOURCE`], [`Q_DUPLICATE`], [`Q_ROLLBACK`] (или пусто).
    pub reason: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuarantineEntry {
    pub id: i64,
    pub original_path: PathBuf,
    pub quarantine_path: PathBuf,
    pub size: u64,
    pub expires_at: i64,
}

/// Папка карантина корня: `<root>/.dpp-quarantine`.
pub fn quarantine_dir(root: &Path) -> PathBuf {
    root.join(QUARANTINE_DIR)
}

fn valid_batch_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Перенос файла или его проверенная копия с удалением оригинала (если вдруг другой том).
fn relocate(from: &Path, to: &Path) -> Result<(), IoError> {
    match rename_noreplace(from, to) {
        Ok(()) => Ok(()),
        Err(e) if is_cross_device(&e) => {
            copy_verified(from, to)?;
            if let Err(e) = fs::remove_file(lp(from)) {
                // Оригинал остался на месте: копия без записи в БД не должна оставаться в карантине.
                let _ = fs::remove_file(lp(to));
                return Err(classify(e, from));
            }
            Ok(())
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            Err(IoError::Exists(to.to_path_buf()))
        }
        Err(e) => Err(classify(e, from)),
    }
}

/// Кладёт `file` в `<root>/.dpp-quarantine/<batch>/<путь относительно root>` с сохранением структуры папок
/// и записью в `org_quarantine` (срок `retention_days`). При совпадении имени выбирается « (2)» и т. д.
pub fn quarantine_put(
    ctx: &QuarantineCtx<'_>,
    root: &Path,
    file: &Path,
    sha256: Option<&str>,
) -> Result<QuarantineEntry, IoError> {
    if !valid_batch_id(ctx.batch_id) {
        return Err(not_allowed(Path::new(ctx.batch_id), "invalid batch id"));
    }
    let root_c = canonical(root)?;
    let file_c = canonical(file)?;
    if !path_within(&file_c, &root_c) || file_c.components().count() <= root_c.components().count()
    {
        return Err(not_allowed(&file_c, "file is outside its folder"));
    }
    let rel: Vec<Component<'_>> = file_c
        .components()
        .skip(root_c.components().count())
        .collect();
    if rel.iter().any(|c| matches!(c, Component::Normal(n) if n.to_string_lossy().eq_ignore_ascii_case(QUARANTINE_DIR))) {
        return Err(not_allowed(&file_c, "file is already in quarantine"));
    }
    let meta = fs::metadata(lp(&file_c)).map_err(|e| classify(e, &file_c))?;
    if !meta.is_file() {
        return Err(not_allowed(&file_c, "not a regular file"));
    }
    let qroot = quarantine_dir(&root_c);
    ensure_dir(&qroot)?;
    set_hidden(&qroot);
    let mut target = qroot.join(ctx.batch_id);
    for c in &rel {
        target.push(c.as_os_str());
    }
    let parent = target
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| qroot.clone());
    ensure_dir(&parent)?;
    if exists(&target) {
        let name = target
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "file".into());
        target = unique_name(&parent, &name)?;
    }
    let expires_at = ctx.now + ctx.retention_days.max(1) * 86_400;
    let mtime = meta.modified().ok().map(unix_secs);
    let id = {
        let conn = ctx.db.lock().expect("db lock");
        conn.execute(
            "INSERT INTO org_quarantine(batch_id, op_id, root, original_path, quarantine_path, size, sha256, mtime, state, created_at, expires_at, reason)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'moving', ?9, ?10, ?11)",
            params![
                ctx.batch_id,
                ctx.op_id,
                root_c.to_string_lossy(),
                file_c.to_string_lossy(),
                target.to_string_lossy(),
                meta.len() as i64,
                sha256.unwrap_or(""),
                mtime,
                ctx.now,
                expires_at,
                ctx.reason
            ],
        )
        .map_err(|e| IoError::Io { path: file_c.clone(), source: io::Error::other(e.to_string()) })?;
        conn.last_insert_rowid()
    };
    match relocate(&file_c, &target) {
        Ok(()) => {
            let conn = ctx.db.lock().expect("db lock");
            let _ = conn.execute(
                "UPDATE org_quarantine SET state='held' WHERE quarantine_id=?1",
                params![id],
            );
        }
        Err(e) => {
            let conn = ctx.db.lock().expect("db lock");
            let _ = conn.execute(
                "DELETE FROM org_quarantine WHERE quarantine_id=?1",
                params![id],
            );
            drop(conn);
            prune_empty_dirs(&parent, &qroot);
            return Err(e);
        }
    }
    Ok(QuarantineEntry {
        id,
        original_path: file_c,
        quarantine_path: target,
        size: meta.len(),
        expires_at,
    })
}

/// Доступность корней карантина (том подключён) на один проход по записям: каждый корень проверяется один раз.
#[derive(Default)]
struct RootCache(HashMap<String, bool>);

impl RootCache {
    fn available(&mut self, root: &str) -> bool {
        *self.0.entry(root.to_string()).or_insert_with(|| {
            fs::metadata(lp(Path::new(root)))
                .map(|m| m.is_dir())
                .unwrap_or(false)
        })
    }
}

/// Запись карантина в промежуточном состоянии (`moving`, `restoring`, `purging`), оставшаяся после сбоя.
struct RecoverRow {
    id: i64,
    state: String,
    root: String,
    original: PathBuf,
    qpath: PathBuf,
    restored_path: String,
}

/// Что сделать с записью: новое состояние, пометка в `error`.
struct RecoverFix {
    id: i64,
    from: String,
    state: &'static str,
    error: Option<&'static str>,
}

fn recover_rows(conn: &Connection) -> Vec<RecoverRow> {
    conn.prepare(
        "SELECT quarantine_id, state, root, original_path, quarantine_path, restored_path FROM org_quarantine \
         WHERE state IN ('moving','restoring','purging') ORDER BY quarantine_id",
    )
    .and_then(|mut st| {
        st.query_map([], |r| {
            Ok(RecoverRow {
                id: r.get(0)?,
                state: r.get(1)?,
                root: r.get(2)?,
                original: PathBuf::from(r.get::<_, String>(3)?),
                qpath: PathBuf::from(r.get::<_, String>(4)?),
                restored_path: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()
    })
    .unwrap_or_default()
}

/// Совпадают ли два файла: размер и SHA-256. `None` — прочитать не удалось (занят и т. п.), решать позже.
fn same_content(a: &Path, b: &Path) -> Option<bool> {
    let (ma, mb) = (fs::metadata(lp(a)).ok()?, fs::metadata(lp(b)).ok()?);
    if !ma.is_file() || !mb.is_file() || ma.len() != mb.len() {
        return Some(false);
    }
    let (ha, _) = hash_file(a).ok()?;
    let (hb, _) = hash_file(b).ok()?;
    Some(ha == hb)
}

/// Решение по записи по факту на диске (без блокировки БД: хэши могут быть долгими). `None` — оставить как есть:
/// корень недоступен (флешка, NAS отключены — «нет нигде» ничего не доказывает) или файл не прочитать.
fn recover_decide(row: &RecoverRow, roots: &mut RootCache) -> Option<RecoverFix> {
    if !roots.available(&row.root) {
        return None;
    }
    let at_q = exists(&row.qpath);
    let (state, error): (&'static str, Option<&'static str>) = match row.state.as_str() {
        "moving" => match (exists(&row.original), at_q) {
            (false, true) => ("held", None),
            (true, false) => ("cancelled", None),
            // Есть и там, и там: копия между томами без удаления оригинала — или на прежнем месте уже другой файл.
            // Копия в карантине удаляется, только если она совпадает с оригиналом по размеру и SHA-256.
            (true, true) => match same_content(&row.qpath, &row.original) {
                Some(true) => {
                    if fs::remove_file(lp(&row.qpath)).is_err() {
                        return None;
                    }
                    ("cancelled", Some("interrupted copy removed from quarantine"))
                }
                Some(false) => ("held", Some("interrupted move: another file is at the original path, quarantine copy kept")),
                None => return None,
            },
            (false, false) => ("cancelled", Some("file not found after interrupted move")),
        },
        // Возврат оборвался: файл ещё в карантине — возврата не было; на новом месте — возврат состоялся.
        "restoring" => {
            if at_q {
                ("held", None)
            } else if !row.restored_path.is_empty() && exists(Path::new(&row.restored_path)) {
                ("restored", None)
            } else {
                ("purged", Some("file not found after interrupted restore"))
            }
        }
        // Очистка оборвалась: файл на месте — очистка повторится в следующий раз.
        "purging" => {
            if at_q {
                ("held", None)
            } else {
                ("purged", None)
            }
        }
        _ => return None,
    };
    Some(RecoverFix {
        id: row.id,
        from: row.state.clone(),
        state,
        error,
    })
}

fn recover_write(conn: &Connection, fix: &RecoverFix, now: i64) -> usize {
    conn.execute(
        "UPDATE org_quarantine SET state=?2, error=COALESCE(?3, error), \
         restored_at=CASE WHEN ?2='restored' THEN COALESCE(restored_at, ?4) ELSE restored_at END, \
         restored_path=CASE WHEN ?2='held' THEN '' ELSE restored_path END, \
         purged_at=CASE WHEN ?2='purged' THEN COALESCE(purged_at, ?4) ELSE purged_at END \
         WHERE quarantine_id=?1 AND state=?5",
        params![fix.id, fix.state, fix.error, now, fix.from],
    )
    .unwrap_or(0)
}

/// Восстановление после сбоя процесса посреди работы с карантином. Записи `moving` ([`quarantine_put`]):
/// - файл на месте источника, в карантине нет — `cancelled` (перенос не состоялся);
/// - файл в карантине, на месте источника нет — `held` (перенос состоялся, срок хранения прежний);
/// - есть и там, и там: копия в карантине совпадает с оригиналом по размеру и SHA-256 — она удаляется,
///   `cancelled`; не совпадает (на прежнем месте уже другой файл) — `held`, копия остаётся;
/// - нет нигде — `cancelled` с пометкой в `error`.
///
/// Записи `restoring` ([`quarantine_restore_with`]) и `purging` ([`quarantine_purge_expired`]) доводятся по факту:
/// файл в карантине — снова `held`, файл на новом месте — `restored`, удалён — `purged`.
/// Записи с недоступным корнем (том отключён) не трогаются: разберутся, когда том вернётся.
///
/// Вызывается при открытии узла на ещё не разделённом соединении (файловые проверки идут на нём же).
/// Возвращает число исправленных записей. Под общей блокировкой узла — [`quarantine_recover_db`].
pub fn quarantine_recover(conn: &Connection, now: i64) -> usize {
    let mut roots = RootCache::default();
    recover_rows(conn)
        .iter()
        .filter_map(|row| recover_decide(row, &mut roots))
        .map(|fix| recover_write(conn, &fix, now))
        .sum()
}

/// [`quarantine_recover`] для живого узла: записи читаются короткой блокировкой, файлы проверяются (и хэшируются)
/// без неё, итог пишется условными обновлениями под короткой блокировкой.
pub fn quarantine_recover_db(db: &Mutex<Connection>, now: i64) -> usize {
    let rows = {
        let conn = db.lock().unwrap_or_else(|p| p.into_inner());
        recover_rows(&conn)
    };
    if rows.is_empty() {
        return 0;
    }
    let mut roots = RootCache::default();
    let fixes: Vec<RecoverFix> = rows
        .iter()
        .filter_map(|row| recover_decide(row, &mut roots))
        .collect();
    let conn = db.lock().unwrap_or_else(|p| p.into_inner());
    fixes.iter().map(|fix| recover_write(&conn, fix, now)).sum()
}

/// Как возвращать файл из карантина ([`quarantine_restore_with`]).
#[derive(Debug, Clone, Copy, Default)]
pub struct RestoreOpts<'a> {
    /// Каталог данных узла: возврат в него запрещён (как и в системные папки).
    pub data_dir: Option<&'a Path>,
    /// Только на прежнее место: если оно занято, [`IoError::Exists`] (для отката пакета, чтобы ссылки
    /// медиатеки и журнал указывали на настоящий путь). Без флага занятое место даёт имя « (2)».
    pub exact: bool,
}

/// Причина отказа вернуть запись, которая не в состоянии `held`.
fn state_refusal(state: &str) -> &'static str {
    match state {
        "purging" => "quarantine entry is being purged",
        "purged" => "quarantine entry was purged",
        "restoring" => "quarantine entry is being restored",
        "restored" => "quarantine entry was already restored",
        "moving" => "quarantine entry is still being moved",
        "" => "quarantine entry not found",
        _ => "quarantine entry is not held",
    }
}

/// Возвращает файл из карантина на прежнее место. Если там уже есть файл (например, новая копия), ничего не
/// затирается: восстановленный получает имя « (2)». Возвращает итоговый путь.
pub fn quarantine_restore(
    db: &Mutex<Connection>,
    quarantine_id: i64,
    now: i64,
) -> Result<PathBuf, IoError> {
    quarantine_restore_with(db, quarantine_id, now, RestoreOpts::default())
}

/// Возврат из карантина с проверкой пути: прежнее место проверяется [`PathGuard`] от корня записи (ссылка или
/// junction, появившиеся после пакета, не уведут файл за пределы корня или в системную папку), родительская
/// папка должна быть доступна (том подключён).
pub fn quarantine_restore_with(
    db: &Mutex<Connection>,
    quarantine_id: i64,
    now: i64,
    opts: RestoreOpts<'_>,
) -> Result<PathBuf, IoError> {
    let row: Option<(String, String, String, String)> = {
        let conn = db.lock().expect("db lock");
        conn.query_row(
            "SELECT root, original_path, quarantine_path, state FROM org_quarantine WHERE quarantine_id=?1",
            params![quarantine_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(|e| IoError::Io { path: PathBuf::new(), source: io::Error::other(e.to_string()) })?
    };
    let Some((root, original, qpath, state)) = row else {
        return Err(IoError::NotFound(PathBuf::from(format!(
            "quarantine #{quarantine_id}"
        ))));
    };
    let (original, qpath) = (PathBuf::from(original), PathBuf::from(qpath));
    if state != "held" {
        return Err(not_allowed(&qpath, state_refusal(&state)));
    }
    if !exists(&qpath) {
        return Err(IoError::NotFound(qpath));
    }
    let guard = PathGuard::new(&[PathBuf::from(&root)], opts.data_dir)?;
    guard.check_target(&original)?;
    let parent = original
        .parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| not_allowed(&original, "no parent folder"))?;
    ensure_dir(&parent)?;
    let target = if exists(&original) {
        if opts.exact {
            return Err(IoError::Exists(original));
        }
        let name = original
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "file".into());
        unique_name(&parent, &name)?
    } else {
        original.clone()
    };
    // Условный захват записи `held → restoring` до переноса файла: параллельная очистка по сроку (она захватывает
    // `held → purging`) и второй возврат получают честный отказ, а не «файл пропал». Путь возврата пишется сразу,
    // чтобы после обрыва процесса [`quarantine_recover`] нашёл файл на новом месте.
    let claimed = {
        let conn = db.lock().expect("db lock");
        conn.execute(
            "UPDATE org_quarantine SET state='restoring', restored_path=?2 WHERE quarantine_id=?1 AND state='held'",
            params![quarantine_id, target.to_string_lossy()],
        )
        .map_err(|e| IoError::Io { path: qpath.clone(), source: io::Error::other(e.to_string()) })?
    };
    if claimed == 0 {
        let now_state: String = db
            .lock()
            .expect("db lock")
            .query_row(
                "SELECT state FROM org_quarantine WHERE quarantine_id=?1",
                params![quarantine_id],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten()
            .unwrap_or_default();
        return Err(not_allowed(&qpath, state_refusal(&now_state)));
    }
    if let Err(e) = relocate(&qpath, &target) {
        let conn = db.lock().expect("db lock");
        let _ = conn.execute(
            "UPDATE org_quarantine SET state='held', restored_path='' WHERE quarantine_id=?1 AND state='restoring'",
            params![quarantine_id],
        );
        return Err(e);
    }
    {
        let conn = db.lock().expect("db lock");
        let _ = conn.execute(
            "UPDATE org_quarantine SET state='restored', restored_at=?2, restored_path=?3 WHERE quarantine_id=?1 AND state='restoring'",
            params![quarantine_id, now, target.to_string_lossy()],
        );
    }
    if let Some(p) = qpath.parent() {
        prune_empty_dirs(p, &quarantine_dir(Path::new(&root)));
    }
    Ok(target)
}

/// Сверка карантина с диском после восстановления базы из резервной копии: копия могла застать записи `held`,
/// которые потом вернули или очистили. Запись проверяется, только если корень доступен (том подключён):
/// файла в карантине нет, а оригинал на месте — `restored`; нет нигде — `purged` с пометкой в `error`.
/// Файлы в `.dpp-quarantine`, попавшие туда после копии, записей не имеют и остаются на диске (их не удаляем).
/// Возвращает число исправленных записей.
pub fn quarantine_sync_after_restore(conn: &Connection, now: i64) -> usize {
    let rows: Vec<(i64, String, String, String)> = match conn
        .prepare("SELECT quarantine_id, root, original_path, quarantine_path FROM org_quarantine WHERE state='held'")
        .and_then(|mut st| {
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<Result<Vec<_>, _>>()
        }) {
        Ok(r) => r,
        Err(_) => return 0,
    };
    let mut fixed = 0;
    // Доступность корня проверяется один раз на корень: при тысячах записей на отключённом NAS каждый лишний
    // `stat` ждал бы сетевого таймаута.
    let mut roots = RootCache::default();
    for (id, root, original, qpath) in rows {
        if !roots.available(&root) || exists(Path::new(&qpath)) {
            continue;
        }
        let n = if exists(Path::new(&original)) {
            conn.execute(
                "UPDATE org_quarantine SET state='restored', restored_at=?2, restored_path=original_path, \
                 error='after database restore: file is back in place' WHERE quarantine_id=?1 AND state='held'",
                params![id, now],
            )
        } else {
            conn.execute(
                "UPDATE org_quarantine SET state='purged', purged_at=?2, \
                 error='after database restore: file is missing' WHERE quarantine_id=?1 AND state='held'",
                params![id, now],
            )
        };
        fixed += n.unwrap_or(0);
    }
    fixed
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PurgeReport {
    pub purged: u32,
    pub bytes: u64,
    /// Записи, которые удалить не удалось (занят файл и т. п.): id и причина. Останутся до следующего раза.
    pub failed: Vec<(i64, String)>,
}

/// Удаляет из карантина файлы с истёкшим сроком (`expires_at <= now`) и пустые папки после них.
pub fn quarantine_purge_expired(db: &Mutex<Connection>, now: i64) -> Result<PurgeReport, IoError> {
    let rows: Vec<(i64, String, String, i64)> = {
        let conn = db.lock().expect("db lock");
        let mut stmt = conn
            .prepare("SELECT quarantine_id, root, quarantine_path, size FROM org_quarantine WHERE state='held' AND expires_at <= ?1")
            .map_err(|e| IoError::Io { path: PathBuf::new(), source: io::Error::other(e.to_string()) })?;
        let rows = stmt
            .query_map(params![now], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .and_then(|m| m.collect::<Result<Vec<_>, _>>())
            .map_err(|e| IoError::Io {
                path: PathBuf::new(),
                source: io::Error::other(e.to_string()),
            })?;
        rows
    };
    let mut report = PurgeReport::default();
    let mut roots = RootCache::default();
    for (id, root, qpath, size) in rows {
        // Том с карантином отключён: «файла нет» ничего не значит, запись ждёт следующего раза.
        if !roots.available(&root) {
            continue;
        }
        // Сначала условный захват `held → purging`: запись, которую в это время возвращают (`restoring`), не
        // трогается, а возврат после захвата получает отказ «запись очищается», а не «файл удалён».
        let claimed = db
            .lock()
            .expect("db lock")
            .execute(
                "UPDATE org_quarantine SET state='purging' WHERE quarantine_id=?1 AND state='held' AND expires_at <= ?2",
                params![id, now],
            )
            .unwrap_or(0);
        if claimed == 0 {
            continue;
        }
        let qpath = PathBuf::from(qpath);
        let removed = match fs::remove_file(lp(&qpath)) {
            Ok(()) => Ok(size.max(0) as u64),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(0),
            Err(e) => Err(classify(e, &qpath)),
        };
        let conn = db.lock().expect("db lock");
        match removed {
            Ok(bytes) => {
                let _ = conn.execute(
                    "UPDATE org_quarantine SET state='purged', purged_at=?2 WHERE quarantine_id=?1 AND state='purging'",
                    params![id, now],
                );
                report.purged += 1;
                report.bytes += bytes;
                drop(conn);
                if let Some(p) = qpath.parent() {
                    prune_empty_dirs(p, &quarantine_dir(Path::new(&root)));
                }
            }
            Err(e) => {
                let _ = conn.execute(
                    "UPDATE org_quarantine SET state='held', error=?2 WHERE quarantine_id=?1 AND state='purging'",
                    params![id, e.to_string()],
                );
                report.failed.push((id, e.code().to_string()));
            }
        }
    }
    Ok(report)
}
