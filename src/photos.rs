use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::extract::{Query, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const DIRS_KEY: &str = "photo_frame_dirs";

fn configured_dirs(node: &Node) -> Vec<PathBuf> {
    node.get_setting(DIRS_KEY)
        .ok()
        .flatten()
        .unwrap_or_default()
        .split('\n')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// Путь фото, который можно трогать: существующий файл-картинка внутри одной из папок фоторамки.
pub fn allowed_photo_path(node: &Node, path: &str) -> Option<PathBuf> {
    let canon = std::fs::canonicalize(path).ok()?;
    if !canon.is_file() || !is_image(&canon) {
        return None;
    }
    configured_dirs(node)
        .iter()
        .filter_map(|d| std::fs::canonicalize(d).ok())
        .any(|d| canon.starts_with(&d))
        .then_some(canon)
}

fn is_image(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .as_deref(),
        Some("jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp")
    )
}

/// Минимальный размер аудиофайла: отсекает звуки интерфейса и мелкие обрезки.
pub const MIN_AUDIO_BYTES: u64 = 1024 * 1024;
/// Минимальный размер видеофайла: отсекает превью и обложки.
pub const MIN_VIDEO_BYTES: u64 = 5 * 1024 * 1024;

fn is_video(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .as_deref(),
        Some(
            "mp4" | "mkv" | "webm" | "avi" | "mov" | "m4v" | "wmv" | "flv" | "mpg" | "mpeg" | "3gp"
        )
    )
}

fn is_ts(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .as_deref(),
        Some("ts")
    )
}

/// MPEG Transport Stream начинается с синхробайта 0x47 каждые 188 байт.
/// Это отличает видеозаписи от исходников TypeScript с тем же расширением.
fn looks_like_mpeg_ts(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let mut buf = [0u8; 377];
    let Ok(n) = file.read(&mut buf) else {
        return false;
    };
    n == buf.len() && buf[0] == 0x47 && buf[188] == 0x47 && buf[376] == 0x47
}

/// Тип медиафайла с учётом размера и содержимого; `None` — файл не индексируется.
pub(crate) fn media_kind(path: &Path, size: u64) -> Option<&'static str> {
    if is_video(path) {
        if size >= MIN_VIDEO_BYTES {
            return Some("video");
        }
    } else if is_ts(path) {
        if size >= MIN_VIDEO_BYTES && looks_like_mpeg_ts(path) {
            return Some("video");
        }
    } else if is_audio(path) && size >= MIN_AUDIO_BYTES {
        return Some("audio");
    }
    None
}

fn is_audio(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .as_deref(),
        Some(
            "mp3"
                | "wav"
                | "ogg"
                | "oga"
                | "m4a"
                | "flac"
                | "aac"
                | "opus"
                | "wma"
                | "ape"
                | "wv"
                | "aiff"
                | "aif"
                | "mka"
                | "mpc"
                | "dsf"
        )
    )
}

#[derive(Default)]
struct MediaCounts {
    photos: usize,
    videos: usize,
    audio: usize,
}

impl MediaCounts {
    fn total(&self) -> usize {
        self.photos + self.videos + self.audio
    }
}

/// Служебные каталоги, которые не содержат пользовательских медиафайлов.
const SKIP_DIRS: &[&str] = &[
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "$recycle.bin",
    "system volume information",
    "recovery",
    "appdata",
    "node_modules",
    "target",
    ".git",
    "vendor",
    "temp",
    "tmp",
    "cache",
    "perf logs",
    "msocache",
    "config.msi",
    // Каталоги игровых клиентов и игр: гигабайты видеороликов и звуков самой игры.
    "steam",
    "steamapps",
    "steamlibrary",
    "epic games",
    "gog games",
    "gog galaxy",
    "battlenet",
    "battle.net",
    "riot games",
    "ubisoft game launcher",
    "ea games",
    "origin games",
    "games",
    "saved games",
    "windowsapps",
];

fn should_skip(dir: &Path) -> bool {
    dir.file_name()
        .and_then(|n| n.to_str())
        .map(|n| {
            let l = n.to_lowercase();
            SKIP_DIRS.contains(&l.as_str()) || l.starts_with('.')
        })
        .unwrap_or(true)
}

struct ScanBudget<'a> {
    deadline: std::time::Instant,
    max_depth: usize,
    max_results: usize,
    cancel: Option<&'a std::sync::atomic::AtomicBool>,
    hit_limit: std::cell::Cell<bool>,
    was_cancelled: std::cell::Cell<bool>,
}

impl<'a> ScanBudget<'a> {
    fn new(seconds: u64, max_depth: usize, max_results: usize) -> Self {
        Self::new_inner(seconds, max_depth, max_results, None)
    }

    fn new_inner(
        seconds: u64,
        max_depth: usize,
        max_results: usize,
        cancel: Option<&'a std::sync::atomic::AtomicBool>,
    ) -> Self {
        Self {
            deadline: std::time::Instant::now() + std::time::Duration::from_secs(seconds),
            max_depth,
            max_results,
            cancel,
            hit_limit: std::cell::Cell::new(false),
            was_cancelled: std::cell::Cell::new(false),
        }
    }

    fn exhausted(&self, found: usize) -> bool {
        if self
            .cancel
            .is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed))
        {
            self.was_cancelled.set(true);
            return true;
        }
        if found >= self.max_results || std::time::Instant::now() >= self.deadline {
            self.hit_limit.set(true);
            return true;
        }
        false
    }
}

fn walk_images(dir: &Path, out: &mut Vec<PathBuf>, depth: usize, budget: &ScanBudget) {
    if depth > budget.max_depth || budget.exhausted(out.len()) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if budget.exhausted(out.len()) {
            return;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        if ft.is_dir() {
            if !should_skip(&path) {
                walk_images(&path, out, depth + 1, budget);
            }
        } else if ft.is_file() && is_image(&path) {
            out.push(path);
        }
    }
}

fn collect_images(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    let remaining = budget_results_left(out.len());
    if remaining == 0 {
        return;
    }
    let budget = ScanBudget::new(8, 16, remaining);
    walk_images(dir, out, depth, &budget);
}

fn budget_results_left(found: usize) -> usize {
    2000usize.saturating_sub(found)
}

/// Корни локальных дисков: все доступные буквы на Windows, «/» на остальных ОС.
pub fn drive_roots() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        let mut out = Vec::new();
        for b in b'A'..=b'Z' {
            let p = PathBuf::from(format!("{}:\\", b as char));
            if p.is_dir() {
                out.push(p);
            }
        }
        out
    }
    #[cfg(not(windows))]
    {
        vec![PathBuf::from("/")]
    }
}

fn mime_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_lowercase())
        .as_deref()
    {
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("bmp") => "image/bmp",
        _ => "application/octet-stream",
    }
}

/// Кандидаты для автосканирования: системные папки с изображениями.
pub fn scan_candidates() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok()
        .map(PathBuf::from);
    if let Some(home) = home {
        for rel in ["Pictures", "Downloads", "Desktop"] {
            let p = home.join(rel);
            if p.is_dir() {
                out.push(p.to_string_lossy().to_string());
            }
        }
        let onedrive = home.join("OneDrive").join("Pictures");
        if onedrive.is_dir() {
            out.push(onedrive.to_string_lossy().to_string());
        }
    }
    for root in drive_roots() {
        out.push(root.to_string_lossy().to_string());
    }
    out.sort();
    out.dedup();
    out
}

fn walk_media(dir: &Path, counts: &mut MediaCounts, depth: usize, budget: &ScanBudget) {
    if depth > budget.max_depth || budget.exhausted(counts.total()) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if budget.exhausted(counts.total()) {
            return;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        if ft.is_dir() {
            if !should_skip(&path) {
                walk_media(&path, counts, depth + 1, budget);
            }
        } else if ft.is_file() {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            match media_kind(&path, size) {
                Some("video") => counts.videos += 1,
                Some("audio") => counts.audio += 1,
                _ if is_image(&path) => counts.photos += 1,
                _ => {}
            }
        }
    }
}

fn count_media(dir: &Path, seconds: u64) -> MediaCounts {
    let mut counts = MediaCounts::default();
    let budget = ScanBudget::new(seconds, 16, 2000);
    walk_media(dir, &mut counts, 0, &budget);
    counts
}

/// Результат скана медиатеки: найденные файлы и почему скан остановился.
pub struct MediaScan {
    pub files: Vec<(PathBuf, &'static str)>,
    /// Скан остановился по лимиту количества или времени, а не по концу диска.
    pub truncated: bool,
    pub cancelled: bool,
}

/// Состояние фонового скана медиатеки узла: один скан на узел.
pub struct MediaScanState {
    running: std::sync::atomic::AtomicBool,
    cancel: std::sync::atomic::AtomicBool,
    found: std::sync::atomic::AtomicUsize,
    total: std::sync::atomic::AtomicUsize,
    added: std::sync::atomic::AtomicUsize,
    truncated: std::sync::atomic::AtomicBool,
    cancelled: std::sync::atomic::AtomicBool,
    phase: std::sync::Mutex<String>,
    error: std::sync::Mutex<Option<String>>,
}

impl Default for MediaScanState {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaScanState {
    pub fn new() -> Self {
        use std::sync::atomic::AtomicBool;
        Self {
            running: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            found: std::sync::atomic::AtomicUsize::new(0),
            total: std::sync::atomic::AtomicUsize::new(0),
            added: std::sync::atomic::AtomicUsize::new(0),
            truncated: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            phase: std::sync::Mutex::new("idle".to_string()),
            error: std::sync::Mutex::new(None),
        }
    }

    /// Захватывает скан; `false`, если скан уже идёт.
    pub fn begin(&self) -> bool {
        use std::sync::atomic::Ordering;
        if self
            .running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return false;
        }
        self.cancel.store(false, Ordering::SeqCst);
        self.found.store(0, Ordering::SeqCst);
        self.total.store(0, Ordering::SeqCst);
        self.added.store(0, Ordering::SeqCst);
        self.truncated.store(false, Ordering::SeqCst);
        self.cancelled.store(false, Ordering::SeqCst);
        *self.phase.lock().unwrap_or_else(|e| e.into_inner()) = "scanning".to_string();
        *self.error.lock().unwrap_or_else(|e| e.into_inner()) = None;
        true
    }

    pub fn is_running(&self) -> bool {
        self.running.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Флаг отмены для скана; сбрасывается при новом запуске.
    pub fn cancel_flag(&self) -> &std::sync::atomic::AtomicBool {
        &self.cancel
    }

    pub fn request_cancel(&self) {
        if self.is_running() {
            self.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }

    pub fn set_found(&self, n: usize) {
        self.found.store(n, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn set_phase(&self, phase: &str) {
        *self.phase.lock().unwrap_or_else(|e| e.into_inner()) = phase.to_string();
    }

    pub fn start_indexing(&self, total: usize) {
        self.total.store(total, std::sync::atomic::Ordering::SeqCst);
        self.set_phase("indexing");
    }

    pub fn add_indexed(&self) {
        self.added.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn finish(&self, truncated: bool, cancelled: bool) {
        use std::sync::atomic::Ordering;
        self.truncated.store(truncated, Ordering::SeqCst);
        self.cancelled.store(cancelled, Ordering::SeqCst);
        self.set_phase(if cancelled { "cancelled" } else { "done" });
        self.running.store(false, Ordering::SeqCst);
    }

    pub fn fail(&self, message: String) {
        *self.error.lock().unwrap_or_else(|e| e.into_inner()) = Some(message);
        self.set_phase("error");
        self.running
            .store(false, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn status(&self, total_in_db: i64) -> serde_json::Value {
        use std::sync::atomic::Ordering;
        let phase = self.phase.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let error = self.error.lock().unwrap_or_else(|e| e.into_inner()).clone();
        serde_json::json!({
            "running": self.running.load(Ordering::SeqCst),
            "phase": phase,
            "found": self.found.load(Ordering::SeqCst),
            "indexed": self.added.load(Ordering::SeqCst),
            "total": self.total.load(Ordering::SeqCst),
            "in_library": total_in_db,
            "truncated": self.truncated.load(Ordering::SeqCst),
            "cancelled": self.cancelled.load(Ordering::SeqCst),
            "cancelling": self.cancel.load(Ordering::SeqCst) && self.is_running(),
            "error": error,
        })
    }
}

fn walk_media_files<'a>(
    dir: &Path,
    out: &mut Vec<(PathBuf, &'static str)>,
    depth: usize,
    budget: &ScanBudget<'a>,
    on_progress: &mut dyn FnMut(usize),
) {
    if depth > budget.max_depth || budget.exhausted(out.len()) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if budget.exhausted(out.len()) {
            return;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        if ft.is_dir() {
            if !should_skip(&path) {
                walk_media_files(&path, out, depth + 1, budget, on_progress);
            }
        } else if ft.is_file() {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            if let Some(kind) = media_kind(&path, size) {
                out.push((path, kind));
                on_progress(out.len());
            }
        }
    }
}

/// Собирает пути видео и аудио из стандартных папок и на всех дисках ПК.
/// `cancel` останавливает скан, `on_progress` получает число найденных файлов.
pub fn collect_media_files_with(
    max_results: usize,
    cancel: &std::sync::atomic::AtomicBool,
    mut on_progress: impl FnMut(usize),
) -> MediaScan {
    use std::sync::atomic::Ordering;
    let dirs: Vec<PathBuf> = scan_candidates().into_iter().map(PathBuf::from).collect();
    let drives = drive_roots();
    let mut out: Vec<(PathBuf, &'static str)> = Vec::new();
    let mut truncated = false;
    let mut cancelled = false;
    for d in dirs {
        if out.len() >= max_results {
            truncated = true;
            break;
        }
        if cancel.load(Ordering::Relaxed) {
            cancelled = true;
            break;
        }
        // Большая библиотека на диске обходится долго: скан идёт в фоне, виден прогресс, его можно отменить.
        let seconds = if drives.contains(&d) { 1800 } else { 600 };
        let budget = ScanBudget::new_inner(seconds, 16, max_results - out.len(), Some(cancel));
        walk_media_files(&d, &mut out, 0, &budget, &mut on_progress);
        truncated |= budget.hit_limit.get();
        if budget.was_cancelled.get() {
            cancelled = true;
            break;
        }
    }
    // Пути без учёта регистра: на Windows один файл не должен попасть дважды.
    out.sort_by_key(|(p, _)| p.to_string_lossy().to_lowercase());
    out.dedup_by(|a, b| {
        a.0.to_string_lossy().to_lowercase() == b.0.to_string_lossy().to_lowercase()
    });
    MediaScan {
        files: out,
        truncated,
        cancelled,
    }
}

/// Собирает пути видео и аудио из стандартных папок и на всех дисках ПК.
pub fn collect_media_files(max_results: usize) -> Vec<(PathBuf, &'static str)> {
    collect_media_files_with(
        max_results,
        &std::sync::atomic::AtomicBool::new(false),
        |_| {},
    )
    .files
}

/// GET /api/photos/scan-suggest — кандидаты автосканирования (стандартные папки и все диски)
/// с количеством фото.
pub async fn scan_suggest() -> AppResult<Json<Value>> {
    if crate::media_bridge::enabled() {
        let candidates: Vec<Value> = crate::media_bridge::image_buckets()
            .into_iter()
            .map(|(bucket, count)| {
                json!({
                    "path": crate::media_bridge::bucket_key(&bucket),
                    "count": count,
                    "videos": 0,
                    "audio": 0,
                    "total": count,
                })
            })
            .collect();
        return Ok(Json(json!({ "candidates": candidates })));
    }
    let roots = scan_candidates();
    let candidates: Vec<Value> = tokio::task::spawn_blocking(move || {
        let mut candidates = Vec::new();
        let drives = drive_roots()
            .into_iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect::<Vec<_>>();
        for d in roots {
            let seconds = if drives.contains(&d) { 3 } else { 2 };
            let counts = count_media(Path::new(&d), seconds);
            candidates.push(json!({
                "path": d,
                "count": counts.photos,
                "videos": counts.videos,
                "audio": counts.audio,
                "total": counts.total(),
            }));
        }
        candidates
    })
    .await
    .map_err(|e| AppError::internal(format!("scan task: {e}")))?;
    Ok(Json(json!({ "candidates": candidates })))
}

/// GET /api/photos/folders — папки фоторамки.
pub async fn get_folders(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let dirs: Vec<String> = configured_dirs(&node)
        .into_iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    Ok(Json(json!({ "folders": dirs })))
}

#[derive(Deserialize)]
pub struct FoldersBody {
    folders: Vec<String>,
}

/// POST /api/photos/folders — сохранить папки фоторамки.
pub async fn set_folders(
    State(node): State<Arc<Node>>,
    Json(body): Json<FoldersBody>,
) -> AppResult<Json<Value>> {
    let cleaned: Vec<String> = body
        .folders
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    node.set_setting(DIRS_KEY, &cleaned.join("\n"))?;
    get_folders(State(node)).await
}

/// GET /api/photos/frame — все изображения из сохранённых папок (до 2000).
pub async fn frame_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let docs = crate::media_actions::document_paths(&node);
    if crate::media_bridge::enabled() {
        let folders: Vec<String> = configured_dirs(&node)
            .into_iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        let mut items = crate::media_bridge::images_in(&folders);
        items.truncate(2000);
        let photos: Vec<Value> = items
            .iter()
            .map(|i| json!({ "path": i.uri, "name": i.name, "document": docs.contains(&i.uri) }))
            .collect();
        return Ok(Json(json!({ "photos": photos })));
    }
    let dirs = configured_dirs(&node);
    let mut found: Vec<PathBuf> = Vec::new();
    for dir in &dirs {
        collect_images(dir, &mut found, 0);
    }
    // Детский профиль не видит фото из запрещённых родителем папок.
    if let Some(policy) = crate::child_mode::child_policy(&node) {
        let blocked = crate::roles::BlockedPaths::from_policy(&policy);
        if !blocked.is_empty() {
            found.retain(|p| blocked.allows(&p.to_string_lossy()));
        }
    }
    found.sort();
    found.truncate(2000);
    let photos: Vec<Value> = found
        .iter()
        .map(|p| {
            let meta = std::fs::metadata(p).ok();
            let mtime = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let path = p.to_string_lossy().to_string();
            json!({
                "document": docs.contains(&path),
                "path": path,
                "name": p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                "size": meta.as_ref().map(|m| m.len()).unwrap_or(0),
                "mtime": mtime,
            })
        })
        .collect();
    Ok(Json(json!({ "photos": photos })))
}

#[derive(Deserialize)]
pub struct RawQuery {
    path: String,
}

/// GET /api/photos/raw?path=... — отдаёт файл только из разрешённых папок.
pub async fn raw(
    State(node): State<Arc<Node>>,
    Query(q): Query<RawQuery>,
) -> AppResult<impl IntoResponse> {
    if crate::media_bridge::enabled() && crate::media_bridge::is_content_uri(&q.path) {
        let folders: Vec<String> = configured_dirs(&node)
            .into_iter()
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        let item = crate::media_bridge::image_by_uri(&q.path)
            .filter(|i| {
                folders.iter().any(|f| {
                    f.strip_prefix(crate::media_bridge::BUCKET_PREFIX) == Some(i.bucket.as_str())
                })
            })
            .ok_or_else(|| AppError::forbidden("photo is outside configured folders"))?;
        let mut file = crate::media_bridge::open(&item.uri)
            .ok_or_else(|| AppError::not_found("photo not found"))?;
        use std::io::Read;
        let mut bytes = Vec::with_capacity(item.size.min(64 * 1024 * 1024) as usize);
        file.read_to_end(&mut bytes)
            .map_err(|e| AppError::internal(format!("read photo: {e}")))?;
        let mime = if item.mime.starts_with("image/") {
            item.mime.clone()
        } else {
            mime_for(Path::new(&item.name)).to_string()
        };
        let content_type = header::HeaderValue::from_str(&mime)
            .map_err(|e| AppError::internal(format!("invalid content type: {e}")))?;
        let mut headers = header::HeaderMap::new();
        headers.insert(header::CONTENT_TYPE, content_type);
        headers.insert(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("private, max-age=60"),
        );
        return Ok((headers, bytes));
    }
    let requested = PathBuf::from(&q.path);
    let canonical = requested
        .canonicalize()
        .map_err(|_| AppError::not_found("photo not found"))?;
    let allowed = configured_dirs(&node).into_iter().any(|d| {
        d.canonicalize()
            .map(|c| canonical.starts_with(&c))
            .unwrap_or(false)
    });
    if !allowed || !is_image(&canonical) {
        return Err(AppError::forbidden("photo is outside configured folders"));
    }
    let bytes =
        std::fs::read(&canonical).map_err(|e| AppError::internal(format!("read photo: {e}")))?;
    let mime = mime_for(&canonical);
    let mut headers = header::HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, header::HeaderValue::from_static(mime));
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("private, max-age=60"),
    );
    Ok((headers, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dpp-photos-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    #[test]
    fn media_kind_filters_small_files_and_typescript_sources() {
        // Маленький видеофайл — превью или обложка, не видео.
        let small = scratch("tiny.mp4");
        std::fs::write(&small, vec![0u8; 1024]).unwrap();
        assert_eq!(media_kind(&small, 1024), None);

        // Аудио меньше 1 МБ пропускается, от 1 МБ индексируется.
        assert_eq!(media_kind(Path::new("song.mp3"), MIN_AUDIO_BYTES - 1), None);
        assert_eq!(
            media_kind(Path::new("song.mp3"), MIN_AUDIO_BYTES),
            Some("audio")
        );
        assert_eq!(media_kind(Path::new("clip.mp4"), MIN_VIDEO_BYTES - 1), None);
        assert_eq!(
            media_kind(Path::new("clip.mp4"), MIN_VIDEO_BYTES),
            Some("video")
        );

        // .ts с исходником TypeScript — не медиа, даже большого размера.
        let source = scratch("bundle.ts");
        std::fs::write(&source, "export const x: number = 1;\n".repeat(300)).unwrap();
        let source_size = std::fs::metadata(&source).unwrap().len();
        assert_eq!(media_kind(&source, source_size), None);

        // .ts с синхробайтами 0x47 каждые 188 байт и размером от 5 МБ — видео.
        let stream = scratch("movie.ts");
        let mut head = vec![0u8; 377];
        head[0] = 0x47;
        head[188] = 0x47;
        head[376] = 0x47;
        {
            use std::io::Write;
            let mut f = std::fs::File::create(&stream).unwrap();
            f.write_all(&head).unwrap();
            f.set_len(MIN_VIDEO_BYTES + 1).unwrap();
        }
        let stream_size = std::fs::metadata(&stream).unwrap().len();
        assert_eq!(media_kind(&stream, stream_size), Some("video"));
        assert_eq!(media_kind(&stream, MIN_VIDEO_BYTES - 1), None);

        let _ = std::fs::remove_file(&small);
        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_file(&stream);
    }

    #[test]
    fn game_folders_are_skipped() {
        for name in [
            "steam",
            "SteamApps",
            "SteamLibrary",
            "Epic Games",
            "GOG Games",
            "Games",
            "WindowsApps",
        ] {
            assert!(
                should_skip(Path::new("/data").join(name).as_path()),
                "{name} must be skipped"
            );
        }
        assert!(!should_skip(Path::new("C:/Users/Video/Clips")));
    }
}
