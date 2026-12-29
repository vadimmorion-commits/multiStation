//! Автоматический поиск документов и книг на этом устройстве. Файлы не копируются и не раздаются семье:
//! в таблице `local_docs` лежит только список (путь наружу не уходит, кроме локального открытия).
//! Книга или документ решается по расширению, названиям папок и числу страниц; выбор пользователя
//! (`user_kind`) пересканирование не трогает.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::body::Body;
use axum::extract::{Path as AxPath, State};
use axum::http::{header, HeaderMap, HeaderValue};
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS local_docs (
    id         TEXT PRIMARY KEY,
    path       TEXT NOT NULL UNIQUE,
    name       TEXT NOT NULL,
    ext        TEXT NOT NULL,
    size       INTEGER NOT NULL DEFAULT 0,
    mtime      INTEGER NOT NULL DEFAULT 0,
    auto_kind  TEXT NOT NULL,
    user_kind  TEXT,
    created_at TEXT NOT NULL
);";

const BOOK: &str = "book";
const DOCUMENT: &str = "document";

/// PDF без подсказки от папки считается книгой начиная с этого числа страниц.
const BOOK_PAGES: u32 = 60;
/// Больше этого PDF ради подсчёта страниц не читаем.
const PAGE_READ_LIMIT: u64 = 48 * 1024 * 1024;
const MAX_FILES: usize = 50_000;
const SCAN_SECONDS: u64 = 180;
const MAX_DEPTH: usize = 16;

/// Расширения только книг.
const BOOK_EXT: &[&str] = &["epub", "fb2", "fb2.zip", "fbz", "mobi", "azw", "azw3"];
/// Документы, которые берём из любой папки.
const DOC_EXT: &[&str] = &[
    "pdf", "djvu", "djv", "doc", "docx", "odt", "xls", "xlsx", "ods", "ppt", "pptx", "odp", "rtf",
];
/// Простой текст есть в любой программе, поэтому берётся только из личных папок.
const TEXT_EXT: &[&str] = &["txt", "md", "csv"];

const BOOK_WORDS: &[&str] = &[
    "book",
    "books",
    "ebook",
    "ebooks",
    "library",
    "книга",
    "книги",
    "книжки",
    "библиотека",
    "бібліотека",
];
const DOC_WORDS: &[&str] = &[
    "doc",
    "docs",
    "document",
    "documents",
    "документ",
    "документы",
    "документи",
    "документація",
    "документация",
];

/// Системные, программные и служебные каталоги.
const SKIP_DIRS: &[&str] = &[
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "$recycle.bin",
    "system volume information",
    "recovery",
    "appdata",
    "perflogs",
    "msocache",
    "config.msi",
    "windowsapps",
    "node_modules",
    "target",
    "vendor",
    "venv",
    "__pycache__",
    "site-packages",
    "dist-packages",
    "temp",
    "tmp",
    "cache",
    "steam",
    "steamapps",
    "steamlibrary",
    "epic games",
    "gog games",
    "riot games",
    "games",
];

/// Признаки папки программы или проекта: простой текст в ней — не документы пользователя.
pub(crate) const PROJECT_MARKS: &[&str] = &[
    ".git",
    "package.json",
    "cargo.toml",
    "pom.xml",
    "build.gradle",
    "requirements.txt",
    "cmakelists.txt",
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hint {
    None,
    Book,
    Document,
}

fn dir_hint(name: &str) -> Hint {
    let lower = name.to_lowercase();
    let mut words = lower.split(|c: char| !c.is_alphanumeric());
    if words.clone().any(|w| BOOK_WORDS.contains(&w)) {
        Hint::Book
    } else if words.any(|w| DOC_WORDS.contains(&w)) {
        Hint::Document
    } else {
        Hint::None
    }
}

/// Расширение файла, если он нам интересен.
fn known_ext(name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    if lower.ends_with(".fb2.zip") {
        return Some("fb2.zip".into());
    }
    let (_, ext) = lower.rsplit_once('.')?;
    (BOOK_EXT.contains(&ext) || DOC_EXT.contains(&ext) || TEXT_EXT.contains(&ext))
        .then(|| ext.to_string())
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay.get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

/// Наибольшее число страниц, которое видно в PDF без распаковки; 0 — не видно.
fn pdf_pages(data: &[u8]) -> u32 {
    let mut best = 0u32;
    let mut at = 0;
    while let Some(pos) = find(data, b"/Count ", at) {
        at = pos + 7;
        // `/Count` есть и у оглавления: считаем только рядом с узлом дерева страниц.
        let around = &data[pos.saturating_sub(300)..(pos + 300).min(data.len())];
        if find(around, b"/Pages", 0).is_none() {
            continue;
        }
        let n: String = data[at..]
            .iter()
            .take(7)
            .take_while(|b| b.is_ascii_digit())
            .map(|&b| b as char)
            .collect();
        best = best.max(n.parse().unwrap_or(0));
    }
    if best > 0 {
        return best;
    }
    let mut pages = 0;
    let mut at = 0;
    while let Some(pos) = find(data, b"/Type", at) {
        at = pos + 5;
        let rest = &data[at..];
        let rest = rest.strip_prefix(b" ").unwrap_or(rest);
        if rest.starts_with(b"/Page") && rest.get(5) != Some(&b's') {
            pages += 1;
        }
    }
    pages
}

fn classify(path: &Path, ext: &str, size: u64, hint: Hint) -> &'static str {
    if BOOK_EXT.contains(&ext) {
        return BOOK;
    }
    match hint {
        Hint::Book if !matches!(ext, "xls" | "xlsx" | "ods" | "ppt" | "pptx" | "odp" | "csv") => {
            return BOOK
        }
        Hint::Book | Hint::Document => return DOCUMENT,
        Hint::None => {}
    }
    match ext {
        "djvu" | "djv" => BOOK,
        "pdf" if size <= PAGE_READ_LIMIT => {
            let mut data = Vec::new();
            let read = std::fs::File::open(path).and_then(|mut f| f.read_to_end(&mut data));
            if read.is_ok() && pdf_pages(&data) >= BOOK_PAGES {
                BOOK
            } else {
                DOCUMENT
            }
        }
        _ => DOCUMENT,
    }
}

/// Где искать. `DPP_SCAN_ROOTS` (список путей, как PATH) заменяет обычные корни — для тестов.
fn roots() -> Vec<PathBuf> {
    if let Some(list) = std::env::var_os("DPP_SCAN_ROOTS") {
        return std::env::split_paths(&list)
            .filter(|p| p.is_dir())
            .collect();
    }
    #[cfg(target_os = "android")]
    {
        let mut out = vec![PathBuf::from("/storage/emulated/0")];
        // Карты памяти: /storage/XXXX-XXXX.
        if let Ok(list) = std::fs::read_dir("/storage") {
            out.extend(list.flatten().map(|e| e.path()).filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.contains('-'))
            }));
        }
        out
    }
    #[cfg(windows)]
    {
        crate::photos::drive_roots()
    }
    #[cfg(not(any(windows, target_os = "android")))]
    {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .into_iter()
            .collect()
    }
}

/// Личные папки, где простой текст считается документом.
fn personal_dirs() -> Vec<PathBuf> {
    if std::env::var_os("DPP_SCAN_ROOTS").is_some() || cfg!(target_os = "android") {
        return roots();
    }
    let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) else {
        return Vec::new();
    };
    let home = PathBuf::from(home);
    let mut out: Vec<PathBuf> = ["Documents", "Desktop", "Downloads"]
        .iter()
        .map(|d| home.join(d))
        .collect();
    if let Ok(list) = std::fs::read_dir(&home) {
        out.extend(list.flatten().map(|e| e.path()).filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("OneDrive"))
        }));
    }
    out
}

struct Found {
    path: PathBuf,
    ext: String,
    size: u64,
    mtime: i64,
    hint: Hint,
}

struct Walk<'a> {
    cancel: &'a AtomicBool,
    deadline: std::time::Instant,
    personal: Vec<PathBuf>,
    out: Vec<Found>,
    truncated: bool,
}

impl Walk<'_> {
    fn visit(&mut self, dir: &Path, depth: usize, hint: Hint, text: bool, project: bool) {
        if depth > MAX_DEPTH || self.cancel.load(Ordering::Relaxed) {
            return;
        }
        if self.out.len() >= MAX_FILES || std::time::Instant::now() >= self.deadline {
            self.truncated = true;
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let entries: Vec<_> = entries.flatten().collect();
        let project = project
            || entries.iter().any(|e| {
                let n = e.file_name().to_string_lossy().to_lowercase();
                PROJECT_MARKS.contains(&n.as_str())
            });
        let text = text || self.personal.iter().any(|p| p == dir);
        for entry in entries {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            if ft.is_dir() {
                let lower = name.to_lowercase();
                // `Android/` в памяти телефона — данные приложений.
                let app_data = cfg!(target_os = "android") && depth == 0 && lower == "android";
                if app_data || SKIP_DIRS.contains(&lower.as_str()) {
                    continue;
                }
                let next = match dir_hint(&name) {
                    Hint::None => hint,
                    h => h,
                };
                self.visit(&path, depth + 1, next, text, project);
                continue;
            }
            let Some(ext) = known_ext(&name) else {
                continue;
            };
            if TEXT_EXT.contains(&ext.as_str()) && (project || (!text && hint == Hint::None)) {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() || meta.len() == 0 {
                continue;
            }
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            self.out.push(Found {
                path,
                ext,
                size: meta.len(),
                mtime,
                hint,
            });
        }
    }
}

fn run_scan(node: &Node) -> AppResult<(bool, bool)> {
    let state = &node.doc_scan;
    let mut walk = Walk {
        cancel: state.cancel_flag(),
        deadline: std::time::Instant::now() + std::time::Duration::from_secs(SCAN_SECONDS),
        personal: personal_dirs(),
        out: Vec::new(),
        truncated: false,
    };
    for root in roots() {
        let hint = root
            .file_name()
            .map(|n| dir_hint(&n.to_string_lossy()))
            .unwrap_or(Hint::None);
        walk.visit(&root, 0, hint, false, false);
        state.set_found(walk.out.len());
    }
    let truncated = walk.truncated;
    state.start_indexing(walk.out.len());
    let now = crate::crypto::now_rfc3339();
    for f in &walk.out {
        if state.cancel_flag().load(Ordering::Relaxed) {
            return Ok((truncated, true));
        }
        let path = f.path.to_string_lossy().to_string();
        let known: Option<(i64, i64)> = {
            let conn = node.db.lock().expect("db lock");
            conn.query_row(
                "SELECT size, mtime FROM local_docs WHERE path=?1",
                params![path],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?
        };
        if known != Some((f.size as i64, f.mtime)) {
            // PDF читается до захвата базы: иначе интерфейс ждал бы весь поиск.
            let kind = classify(&f.path, &f.ext, f.size, f.hint);
            let id = format!("doc-{}", &crate::crypto::sha256_hex(path.as_bytes())[..16]);
            let name = f
                .path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let conn = node.db.lock().expect("db lock");
            conn.execute(
                "INSERT INTO local_docs(id, path, name, ext, size, mtime, auto_kind, created_at)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(path) DO UPDATE SET size=?5, mtime=?6, auto_kind=?7",
                params![id, path, name, f.ext, f.size as i64, f.mtime, kind, now],
            )?;
        }
        state.add_indexed();
    }
    if !truncated {
        // Убираем только то, чего точно нет на диске (отозванный доступ — не повод забыть выбор пользователя).
        let conn = node.db.lock().expect("db lock");
        let all: Vec<(String, String)> = conn
            .prepare("SELECT id, path FROM local_docs")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        for (id, path) in all {
            let gone = matches!(std::fs::metadata(&path), Err(e) if e.kind() == std::io::ErrorKind::NotFound);
            if gone {
                conn.execute("DELETE FROM local_docs WHERE id=?1", params![id])?;
            }
        }
    }
    node.set_setting("docs_scanned", &now)?;
    Ok((truncated, false))
}

fn total(node: &Node) -> AppResult<i64> {
    let conn = node.db.lock().expect("db lock");
    Ok(conn.query_row("SELECT COUNT(*) FROM local_docs", [], |r| r.get(0))?)
}

/// POST /api/docs/scan — поиск в фоне.
pub async fn scan(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    if !node.doc_scan.begin() {
        return Ok(Json(json!({ "started": false, "running": true })));
    }
    tokio::task::spawn_blocking(move || match run_scan(&node) {
        Ok((truncated, cancelled)) => node.doc_scan.finish(truncated, cancelled),
        Err(e) => node.doc_scan.fail(e.message),
    });
    Ok(Json(json!({ "started": true, "running": true })))
}

pub async fn status(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let total = total(&node)?;
    Ok(Json(node.doc_scan.status(total)))
}

struct Row {
    id: String,
    path: String,
    name: String,
    ext: String,
    size: i64,
    mtime: i64,
    kind: String,
}

/// GET /api/docs — список без полных путей.
pub async fn list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let rows: Vec<Row> = {
        let conn = node.db.lock().expect("db lock");
        let mut stmt = conn.prepare(
            "SELECT id, path, name, ext, size, mtime, COALESCE(user_kind, auto_kind)
             FROM local_docs ORDER BY name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Row {
                id: r.get(0)?,
                path: r.get(1)?,
                name: r.get(2)?,
                ext: r.get(3)?,
                size: r.get(4)?,
                mtime: r.get(5)?,
                kind: r.get(6)?,
            })
        })?;
        rows.collect::<Result<_, _>>()?
    };
    let blocked =
        crate::child_mode::child_policy(&node).map(|p| crate::roles::BlockedPaths::from_policy(&p));
    let items: Vec<Value> = rows
        .into_iter()
        .filter(|r| blocked.as_ref().is_none_or(|b| b.allows(&r.path)))
        .map(|r| {
            let folder = Path::new(&r.path)
                .parent()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            json!({ "id": r.id, "name": r.name, "ext": r.ext, "size": r.size, "mtime": r.mtime, "kind": r.kind, "folder": folder })
        })
        .collect();
    let scanned = node.get_setting("docs_scanned")?.is_some();
    Ok(Json(json!({ "items": items, "scanned": scanned })))
}

/// Имя, расширение и путь записи с проверкой детского профиля.
fn lookup(node: &Node, id: &str) -> AppResult<(String, String, PathBuf)> {
    let row: Option<(String, String, String)> = {
        let conn = node.db.lock().expect("db lock");
        conn.query_row(
            "SELECT name, ext, path FROM local_docs WHERE id=?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
    };
    let (name, ext, path) = row.ok_or_else(|| AppError::not_found("file not found"))?;
    if !crate::child_mode::path_visible(crate::child_mode::child_policy(node).as_ref(), &path) {
        return Err(AppError::forbidden("this folder is closed by a parent"));
    }
    let path = PathBuf::from(path);
    if !path.is_file() {
        return Err(AppError::not_found("file is no longer on disk"));
    }
    Ok((name, ext, path))
}

#[derive(serde::Deserialize)]
pub struct KindBody {
    kind: String,
}

/// POST /api/docs/{id}/kind — перенести между книгами и документами.
pub async fn set_kind(
    State(node): State<Arc<Node>>,
    AxPath(id): AxPath<String>,
    Json(body): Json<KindBody>,
) -> AppResult<Json<Value>> {
    if body.kind != BOOK && body.kind != DOCUMENT {
        return Err(AppError::bad_request("kind must be book or document"));
    }
    lookup(&node, &id)?;
    let conn = node.db.lock().expect("db lock");
    conn.execute(
        "UPDATE local_docs SET user_kind=?2 WHERE id=?1",
        params![id, body.kind],
    )?;
    Ok(Json(json!({ "ok": true })))
}

fn mime(ext: &str) -> &'static str {
    match ext {
        "pdf" => "application/pdf",
        "txt" | "md" => "text/plain",
        "csv" => "text/csv",
        "rtf" => "application/rtf",
        "epub" => "application/epub+zip",
        "fb2" => "application/x-fictionbook+xml",
        "fb2.zip" | "fbz" => "application/zip",
        "mobi" | "azw" | "azw3" => "application/x-mobipocket-ebook",
        "djvu" | "djv" => "image/vnd.djvu",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "odt" => "application/vnd.oasis.opendocument.text",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "odp" => "application/vnd.oasis.opendocument.presentation",
        _ => "application/octet-stream",
    }
}

/// GET /api/docs/{id}/content — сам файл (только скачивание: чужой HTML в окне программы не открывается).
pub async fn content(
    State(node): State<Arc<Node>>,
    AxPath(id): AxPath<String>,
) -> AppResult<Response> {
    let gone = || AppError::not_found("file is no longer on disk");
    let (name, ext, path) = lookup(&node, &id)?;
    let file = tokio::fs::File::open(&path).await.map_err(|_| gone())?;
    let len = file.metadata().await.map_err(|_| gone())?.len();
    let stream = futures_util::stream::unfold(file, |mut file| async move {
        use tokio::io::AsyncReadExt;
        let mut buf = vec![0u8; 64 * 1024];
        match file.read(&mut buf).await {
            Ok(0) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((Ok::<_, std::io::Error>(axum::body::Bytes::from(buf)), file))
            }
            Err(e) => Some((Err(e), file)),
        }
    });
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime(&ext)));
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    let encoded: String = name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"._-".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename*=UTF-8''{encoded}")) {
        headers.insert(header::CONTENT_DISPOSITION, v);
    }
    Ok((headers, Body::from_stream(stream)).into_response())
}

/// GET /api/docs/{id}/path — для оболочки Android, которая открывает файл системным приложением.
pub async fn path_of(
    State(node): State<Arc<Node>>,
    AxPath(id): AxPath<String>,
) -> AppResult<Json<Value>> {
    let (_, ext, path) = lookup(&node, &id)?;
    Ok(Json(
        json!({ "path": path.to_string_lossy(), "mime": mime(&ext) }),
    ))
}

fn launch(path: &Path, reveal: bool) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let p = path.to_string_lossy().replace('/', "\\");
        let arg = if reveal {
            format!("/select,\"{p}\"")
        } else {
            format!("\"{p}\"")
        };
        let _ = std::process::Command::new("explorer").raw_arg(arg).spawn();
    }
    #[cfg(not(windows))]
    {
        let target = if reveal {
            path.parent().unwrap_or(path)
        } else {
            path
        };
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let _ = std::process::Command::new(opener).arg(target).spawn();
    }
}

/// POST /api/docs/{id}/open — открыть программой по умолчанию.
pub async fn open(
    State(node): State<Arc<Node>>,
    AxPath(id): AxPath<String>,
) -> AppResult<Json<Value>> {
    let (_, _, path) = lookup(&node, &id)?;
    crate::winopen::allow_foreground();
    launch(&path, false);
    Ok(Json(json!({ "ok": true })))
}

/// POST /api/docs/{id}/reveal — показать в папке.
pub async fn reveal(
    State(node): State<Arc<Node>>,
    AxPath(id): AxPath<String>,
) -> AppResult<Json<Value>> {
    let (_, _, path) = lookup(&node, &id)?;
    crate::winopen::run(crate::winopen::minimized(&node), || launch(&path, true));
    Ok(Json(json!({ "ok": true })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names_decide() {
        assert_eq!(dir_hint("Мои Книги"), Hint::Book);
        assert_eq!(dir_hint("Books_2024"), Hint::Book);
        assert_eq!(dir_hint("Documents"), Hint::Document);
        assert_eq!(dir_hint("Документи"), Hint::Document);
        assert_eq!(dir_hint("Docker"), Hint::None);
        let p = Path::new("x.pdf");
        assert_eq!(classify(p, "pdf", 10, Hint::Book), BOOK);
        assert_eq!(classify(p, "pdf", 10, Hint::Document), DOCUMENT);
        assert_eq!(classify(p, "xlsx", 10, Hint::Book), DOCUMENT);
        assert_eq!(classify(p, "epub", 10, Hint::Document), BOOK);
        assert_eq!(known_ext("Роман.FB2.ZIP").as_deref(), Some("fb2.zip"));
        assert_eq!(known_ext("photo.jpg"), None);
    }

    #[test]
    fn pdf_page_count_ignores_outline_count() {
        assert_eq!(pdf_pages(b"<< /Type /Outlines /Count 900 >>"), 0);
        assert_eq!(pdf_pages(b"<< /Type /Pages /Count 120 >>"), 120);
        assert_eq!(pdf_pages(b"/Type /Page >> /Type/Page >>"), 2);
    }

    #[test]
    fn plain_text_is_taken_only_from_personal_or_named_folders() {
        let dir = std::env::temp_dir().join(format!("dpp-docscan-{}", uuid::Uuid::new_v4()));
        for rel in [
            "app/readme.txt",
            "Documents/note.txt",
            "project/Documents/Cargo.toml",
            "project/Documents/todo.md",
            "project/Documents/plan.pdf",
            "node_modules/a.pdf",
        ] {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
        let cancel = AtomicBool::new(false);
        let mut walk = Walk {
            cancel: &cancel,
            deadline: std::time::Instant::now() + std::time::Duration::from_secs(10),
            personal: Vec::new(),
            out: Vec::new(),
            truncated: false,
        };
        walk.visit(&dir, 0, Hint::None, false, false);
        let mut names: Vec<String> = walk
            .out
            .iter()
            .map(|f| f.path.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        names.sort();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(names, ["note.txt", "plan.pdf"]);
    }
}
