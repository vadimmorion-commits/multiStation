//! Действия с файлами под корнями: список, сведения, кусок файла, новая папка. Пути проверяет [`super::paths`].

use super::paths;
use super::roots::{Env, Root};
use crate::error::{AppError, AppResult};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Больше в одной папке не показывается.
pub const MAX_ENTRIES: usize = 20_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    /// Время изменения, секунды.
    pub mtime: i64,
    /// Ссылка или соединение каталогов: открыть можно, копирование по ним не ходит.
    #[serde(default)]
    pub link: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Listing {
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub truncated: bool,
    /// Свободно на диске этой папки.
    #[serde(default)]
    pub free: Option<u64>,
}

pub struct Chunk {
    pub data: Vec<u8>,
    pub size: u64,
    pub mtime: i64,
}

/// Отказ с кодом для интерфейса.
pub fn refused(code: &'static str) -> AppError {
    AppError::new(StatusCode::CONFLICT, format!("explorer: {code}")).with_code(code)
}

pub fn io_error(error: std::io::Error) -> AppError {
    use std::io::ErrorKind;
    match error.kind() {
        ErrorKind::NotFound => paths::missing(),
        ErrorKind::PermissionDenied => refused("explorer_no_access"),
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => refused("explorer_no_space"),
        ErrorKind::AlreadyExists => refused("explorer_exists"),
        ErrorKind::ResourceBusy => refused("explorer_busy"),
        // Windows: файл открыт другой программой (32) или часть его заблокирована (33).
        _ if cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33)) => {
            refused("explorer_busy")
        }
        _ => refused("explorer_io"),
    }
}

pub fn modified(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

/// Скрытый системный файл (`desktop.ini`, служебные файлы диска) не показывается.
fn system_hidden(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const HIDDEN: u32 = 0x2;
        const SYSTEM: u32 = 0x4;
        meta.file_attributes() & (HIDDEN | SYSTEM) == HIDDEN | SYSTEM
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        false
    }
}

fn free_space(dir: &Path) -> Option<u64> {
    crate::organizer::io::check_free_space(dir, 0, 0).ok()
}

pub fn list(env: &Env, root: &Root, parts: &[String]) -> AppResult<Listing> {
    let dir = paths::resolve(&env.policy, &root.path, parts)?;
    let read = std::fs::read_dir(&dir).map_err(io_error)?;
    let mut entries = Vec::new();
    let mut truncated = false;
    for item in read.flatten() {
        let Ok(name) = item.file_name().into_string() else {
            continue;
        };
        if !paths::addressable(&name) {
            continue;
        }
        // Сама запись, без перехода по ссылке: системные соединения в профиле («Мои документы» и т. п.) скрыты.
        let (Ok(kind), Ok(own)) = (item.file_type(), item.metadata()) else {
            continue;
        };
        if system_hidden(&own) {
            continue;
        }
        // Ссылка показывается, только если ведёт в открытое место; обычное имя достаточно проверить по правилам.
        let meta = if kind.is_symlink() {
            match std::fs::canonicalize(item.path()) {
                Ok(real) if paths::permitted(&env.policy, &root.path, &real).is_ok() => {
                    std::fs::metadata(&real)
                }
                _ => continue,
            }
        } else if env.policy.is_denied(&dir.join(&name)) {
            continue;
        } else {
            Ok(own)
        };
        let Ok(meta) = meta else {
            continue;
        };
        if system_hidden(&meta) || !(meta.is_dir() || meta.is_file()) {
            continue;
        }
        if entries.len() >= MAX_ENTRIES {
            truncated = true;
            break;
        }
        entries.push(Entry {
            name,
            dir: meta.is_dir(),
            size: if meta.is_dir() { 0 } else { meta.len() },
            mtime: modified(&meta),
            link: kind.is_symlink(),
        });
    }
    entries.sort_by_cached_key(|e| (!e.dir, e.name.to_lowercase()));
    Ok(Listing {
        entries,
        truncated,
        free: free_space(&dir),
    })
}

/// Кусок файла с позиции `offset`, не больше `len` и не больше [`super::CHUNK`].
pub fn read_chunk(
    env: &Env,
    root: &Root,
    parts: &[String],
    offset: u64,
    len: usize,
) -> AppResult<Chunk> {
    let path = paths::resolve(&env.policy, &root.path, parts)?;
    let mut file = std::fs::File::open(&path).map_err(io_error)?;
    paths::opened_inside(&env.policy, &root.path, &file)?;
    let meta = file.metadata().map_err(io_error)?;
    if !meta.is_file() {
        return Err(paths::missing());
    }
    let size = meta.len();
    let len = (len.min(super::CHUNK) as u64).min(size.saturating_sub(offset)) as usize;
    let mut data = vec![0u8; len];
    file.seek(SeekFrom::Start(offset)).map_err(io_error)?;
    // Файл укоротили, пока читали: копия не получится.
    file.read_exact(&mut data)
        .map_err(|_| refused("explorer_changed"))?;
    Ok(Chunk {
        data,
        size,
        mtime: modified(&meta),
    })
}

/// Картинка для значка в панели больше этого размера без системной миниатюры не отдаётся.
pub const MAX_PREVIEW: usize = 12 * 1024 * 1024;

/// Картинка для значка: маленький JPEG от системы (Windows), иначе сам файл, если он невелик — уменьшит окно.
pub fn preview(
    env: &Env,
    root: &Root,
    parts: &[String],
    data_dir: &std::path::Path,
) -> AppResult<Vec<u8>> {
    let path = paths::resolve(&env.policy, &root.path, parts)?;
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if !["jpg", "jpeg", "png", "gif", "bmp", "webp", "heic"].contains(&extension.as_str()) {
        return Err(paths::missing());
    }
    let file = std::fs::File::open(&path).map_err(io_error)?;
    paths::opened_inside(&env.policy, &root.path, &file)?;
    let meta = file.metadata().map_err(io_error)?;
    if !meta.is_file() {
        return Err(paths::missing());
    }
    if let Some(bytes) = crate::thumbs::get(data_dir, &path) {
        return Ok(bytes);
    }
    let mut data = Vec::new();
    file.take(MAX_PREVIEW as u64 + 1)
        .read_to_end(&mut data)
        .map_err(io_error)?;
    if data.len() > MAX_PREVIEW {
        return Err(paths::missing());
    }
    Ok(data)
}

/// Новая папка; уже существующая — не ошибка (`false`).
pub fn mkdir(env: &Env, root: &Root, parts: &[String]) -> AppResult<bool> {
    if !root.write {
        return Err(refused("explorer_read_only"));
    }
    let target = paths::resolve_new(&env.policy, &root.path, parts)?;
    match std::fs::create_dir(&target) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && target.is_dir() => Ok(false),
        Err(e) => Err(io_error(e)),
    }
}
