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

fn is_image(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_lowercase())
            .as_deref(),
        Some("jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp")
    )
}

fn collect_images(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 3 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_images(&path, out, depth + 1);
        } else if is_image(&path) {
            out.push(path);
        }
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
    let dirs = configured_dirs(&node);
    let mut found: Vec<PathBuf> = Vec::new();
    for dir in &dirs {
        collect_images(dir, &mut found, 0);
    }
    found.sort();
    found.truncate(2000);
    let photos: Vec<Value> = found
        .iter()
        .map(|p| {
            json!({
                "path": p.to_string_lossy().to_string(),
                "name": p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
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
pub async fn raw(State(node): State<Arc<Node>>, Query(q): Query<RawQuery>) -> AppResult<impl IntoResponse> {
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
    let bytes = std::fs::read(&canonical).map_err(|e| AppError::internal(format!("read photo: {e}")))?;
    let mime = mime_for(&canonical);
    let mut headers = header::HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, header::HeaderValue::from_static(mime));
    headers.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("private, max-age=60"),
    );
    Ok((headers, bytes))
}
