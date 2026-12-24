use crate::crypto;
use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::extract::{Path, Query, State};
use axum::Json;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

const BUILTIN_CATALOG: &str = r#"[
  {
    "id": "codec-ffmpeg",
    "title": "Кодек-пак FFmpeg (MKV, MOV, HEVC, AC3/DTS)",
    "kind": "codec-pack",
    "description": "Локальный ffmpeg/ffprobe: транскод в H.264/Opus на лету, извлечение дорожек и субтитров из MKV.",
    "mime": ["video/x-matroska", "video/quicktime", "video/x-msvideo", "video/x-ms-wmv", "video/mp2t"],
    "codecs": ["h264", "hevc", "vp9", "av1", "aac", "ac3", "eac3", "dts", "mp3", "opus", "flac"],
    "exts": ["mkv", "mov", "avi", "wmv", "flv", "ts", "m2ts", "mpg", "mpeg", "3gp", "alac", "wma", "ape", "dsf"],
    "os": ["windows", "macos", "linux"],
    "version": "0.1.0",
    "size": 0,
    "sha256": "",
    "url": ""
  },
  {
    "id": "photo-heic",
    "title": "Фото HEIC / HEIF / RAW / TIFF",
    "kind": "photo-codec",
    "description": "Конвертация HEIC/HEIF/RAW/TIFF в JPEG для просмотра в браузере.",
    "mime": ["image/heic", "image/heif", "image/tiff"],
    "codecs": ["heic", "heif", "tiff", "raw"],
    "exts": ["heic", "heif", "tif", "tiff", "cr2", "nef", "arw", "dng", "orf", "rw2"],
    "os": ["windows", "macos", "linux"],
    "version": "0.1.0",
    "size": 0,
    "sha256": "",
    "url": ""
  },
  {
    "id": "player-mpv",
    "title": "Нативный плеер mpv",
    "kind": "player",
    "description": "Отдельное окно mpv для форматов, которые не тянет браузер.",
    "mime": [],
    "codecs": ["h264", "hevc", "vp9", "av1", "ac3", "dts", "wmv"],
    "exts": ["mkv", "mov", "avi", "wmv", "flv", "ts", "m2ts", "heic"],
    "os": ["windows", "macos", "linux"],
    "version": "0.1.0",
    "size": 0,
    "sha256": "",
    "url": ""
  }
]"#;

// Форматы, которые встроенный браузерный плеер проигрывает сам.
const NATIVE_EXTS: &[&str] = &[
    "mp4", "m4v", "webm", "ogv", "mp3", "wav", "ogg", "oga", "m4a", "aac", "opus", "flac", "png",
    "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CatalogEntry {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub mime: Vec<String>,
    #[serde(default)]
    pub codecs: Vec<String>,
    #[serde(default)]
    pub exts: Vec<String>,
    #[serde(default)]
    pub os: Vec<String>,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub local_file: String,
    #[serde(default)]
    pub signature: String,
}

#[derive(Debug, Deserialize)]
struct CatalogFile {
    #[serde(default)]
    plugins: Vec<CatalogEntry>,
    #[serde(default)]
    public_key: String,
}

#[derive(Debug, Clone)]
struct Catalog {
    entries: Vec<CatalogEntry>,
    public_key: String,
}

fn now() -> String {
    crypto::now_rfc3339()
}

fn plugins_dir(node: &Node) -> PathBuf {
    node.data_dir.join("plugins")
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_' || b == b'.'
        })
        && !id.contains("..")
}

fn current_os() -> &'static str {
    match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "macos",
        _ => "linux",
    }
}

fn load_catalog(node: &Node) -> Catalog {
    let mut catalog = Catalog {
        entries: serde_json::from_str(BUILTIN_CATALOG).unwrap_or_default(),
        public_key: node
            .get_setting("plugins_public_key")
            .ok()
            .flatten()
            .unwrap_or_default(),
    };
    let path = plugins_dir(node).join("index.json");
    if let Ok(raw) = std::fs::read_to_string(&path) {
        let parsed: Result<CatalogFile, _> = serde_json::from_str(&raw);
        if let Ok(file) = parsed {
            if !file.public_key.is_empty() {
                catalog.public_key = file.public_key;
            }
            for entry in file.plugins {
                if !valid_id(&entry.id) {
                    continue;
                }
                if let Some(slot) = catalog.entries.iter_mut().find(|e| e.id == entry.id) {
                    *slot = entry;
                } else {
                    catalog.entries.push(entry);
                }
            }
        }
    }
    catalog
}

fn find_entry(catalog: &Catalog, id: &str) -> Option<CatalogEntry> {
    catalog.entries.iter().find(|e| e.id == id).cloned()
}

fn find_by_ext<'a>(catalog: &'a Catalog, ext: &str) -> Option<&'a CatalogEntry> {
    let os = current_os();
    catalog
        .entries
        .iter()
        .filter(|e| e.os.is_empty() || e.os.iter().any(|o| o == os))
        .find(|e| e.exts.iter().any(|x| x.eq_ignore_ascii_case(ext)))
}

#[derive(Debug, Clone)]
struct InstalledRow {
    plugin_id: String,
    title: String,
    kind: String,
    version: String,
    sha256: String,
    path: String,
    enabled: bool,
    installed_at: String,
}

fn installed_rows(node: &Node) -> AppResult<Vec<InstalledRow>> {
    let conn = node.db.lock().expect("db lock");
    let mut stmt = conn.prepare(
        "SELECT plugin_id, title, kind, version, sha256, path, enabled, installed_at FROM installed_plugins ORDER BY plugin_id",
    )?;
    let rows = stmt
        .query_map([], |row| {
            Ok(InstalledRow {
                plugin_id: row.get(0)?,
                title: row.get(1)?,
                kind: row.get(2)?,
                version: row.get(3)?,
                sha256: row.get(4)?,
                path: row.get(5)?,
                enabled: row.get::<_, i64>(6)? != 0,
                installed_at: row.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn installed_one(node: &Node, id: &str) -> AppResult<Option<InstalledRow>> {
    Ok(installed_rows(node)?
        .into_iter()
        .find(|r| r.plugin_id == id))
}

fn row_json(r: &InstalledRow) -> Value {
    json!({
        "id": r.plugin_id,
        "title": r.title,
        "kind": r.kind,
        "version": r.version,
        "sha256": r.sha256,
        "path": r.path,
        "enabled": r.enabled,
        "installed_at": r.installed_at,
    })
}

fn entry_available(e: &CatalogEntry) -> bool {
    !e.url.is_empty() || !e.local_file.is_empty()
}

pub async fn plugins_list(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    let catalog = load_catalog(&node);
    let installed = installed_rows(&node)?;
    let items: Vec<Value> = catalog
        .entries
        .iter()
        .map(|e| {
            let inst = installed.iter().find(|r| r.plugin_id == e.id);
            let status = if inst.is_some() {
                "installed"
            } else if entry_available(e) {
                "available"
            } else {
                "planned"
            };
            json!({
                "id": e.id,
                "title": e.title,
                "kind": e.kind,
                "description": e.description,
                "exts": e.exts,
                "codecs": e.codecs,
                "os": e.os,
                "version": e.version,
                "size": e.size,
                "status": status,
                "installed": inst.map(row_json),
            })
        })
        .collect();
    Ok(Json(json!({
        "plugins": items,
        "installed": installed.iter().map(row_json).collect::<Vec<_>>(),
        "public_key": catalog.public_key,
        "os": current_os(),
    })))
}

#[derive(Deserialize)]
pub struct InstallRequest {
    pub id: String,
}

fn safe_file_name(entry: &CatalogEntry) -> String {
    let from_url = entry
        .url
        .rsplit('/')
        .next()
        .unwrap_or("")
        .split('?')
        .next()
        .unwrap_or("")
        .to_string();
    let from_local = entry
        .local_file
        .replace('\\', "/")
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_string();
    let cand = if !from_url.is_empty() {
        from_url
    } else {
        from_local
    };
    let ok = !cand.is_empty()
        && cand.len() <= 128
        && cand != "."
        && cand != ".."
        && !cand.contains("..")
        && cand
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_');
    if ok {
        cand
    } else {
        format!("{}.bin", entry.id)
    }
}

async fn fetch_bytes(node: &Node, entry: &CatalogEntry) -> AppResult<Vec<u8>> {
    if !entry.local_file.is_empty() {
        let rel = &entry.local_file;
        if rel.contains("..") || rel.starts_with('/') || rel.starts_with('\\') {
            return Err(AppError::bad_request(
                "local_file must stay inside data/plugins",
            ));
        }
        let path = plugins_dir(node).join(rel);
        return tokio::fs::read(&path)
            .await
            .map_err(|e| AppError::bad_request(format!("cannot read local_file: {e}")));
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(600))
        .build()
        .map_err(|e| AppError::internal(format!("http client: {e}")))?;
    let resp = client
        .get(&entry.url)
        .send()
        .await
        .map_err(|e| AppError::bad_request(format!("download failed: {e}")))?;
    if !resp.status().is_success() {
        return Err(AppError::bad_request(format!(
            "download failed: HTTP {}",
            resp.status().as_u16()
        )));
    }
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| AppError::bad_request(format!("download failed: {e}")))?;
    Ok(bytes.to_vec())
}

pub async fn plugins_install(
    State(node): State<Arc<Node>>,
    Json(body): Json<InstallRequest>,
) -> AppResult<Json<Value>> {
    let id = body.id.trim().to_string();
    if !valid_id(&id) {
        return Err(AppError::bad_request("invalid plugin id"));
    }
    let catalog = load_catalog(&node);
    let entry = find_entry(&catalog, &id)
        .ok_or_else(|| AppError::not_found("plugin not found in catalog"))?;
    if !entry_available(&entry) {
        return Err(AppError::bad_request(
            "plugin is not published in catalog yet",
        ));
    }
    if entry.sha256.len() != 64 || !entry.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(AppError::bad_request("plugin manifest must contain sha256"));
    }
    let sig_msg = format!(
        "{}:{}:{}",
        entry.id,
        entry.version,
        entry.sha256.to_ascii_lowercase()
    );
    if !entry.signature.is_empty() {
        if catalog.public_key.is_empty() {
            return Err(AppError::bad_request(
                "plugin is signed, but registry public_key is not configured",
            ));
        }
        if !crypto::verify(&catalog.public_key, sig_msg.as_bytes(), &entry.signature) {
            return Err(AppError::bad_request(
                "plugin signature verification failed",
            ));
        }
    } else if !catalog.public_key.is_empty() {
        return Err(AppError::bad_request("plugin manifest has no signature"));
    }

    let bytes = fetch_bytes(&node, &entry).await?;
    let actual = crypto::sha256_hex(&bytes);
    if !actual.eq_ignore_ascii_case(&entry.sha256) {
        return Err(AppError::bad_request(format!(
            "sha256 mismatch: expected {}, got {}",
            entry.sha256.to_ascii_lowercase(),
            actual
        )));
    }

    let dir = plugins_dir(&node).join(&id);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| AppError::internal(format!("cannot create plugin dir: {e}")))?;
    let file_name = safe_file_name(&entry);
    let file_path = dir.join(&file_name);
    tokio::fs::write(&file_path, &bytes)
        .await
        .map_err(|e| AppError::internal(format!("cannot write plugin file: {e}")))?;
    let manifest = serde_json::to_string_pretty(&entry).unwrap_or_default();
    tokio::fs::write(dir.join("manifest.json"), manifest)
        .await
        .map_err(|e| AppError::internal(format!("cannot write manifest: {e}")))?;

    {
        let conn = node.db.lock().expect("db lock");
        conn.execute(
            "INSERT INTO installed_plugins (plugin_id, title, kind, version, sha256, path, enabled, installed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7)
             ON CONFLICT(plugin_id) DO UPDATE SET
               title = excluded.title, kind = excluded.kind, version = excluded.version,
               sha256 = excluded.sha256, path = excluded.path, enabled = 1, installed_at = excluded.installed_at",
            params![
                id,
                entry.title,
                entry.kind,
                entry.version,
                actual,
                format!("plugins/{id}/{file_name}"),
                now()
            ],
        )?;
    }
    let row =
        installed_one(&node, &id)?.ok_or_else(|| AppError::internal("installed row missing"))?;
    Ok(Json(json!({ "ok": true, "plugin": row_json(&row) })))
}

pub async fn plugins_remove(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
) -> AppResult<Json<Value>> {
    if !valid_id(&id) {
        return Err(AppError::bad_request("invalid plugin id"));
    }
    {
        let conn = node.db.lock().expect("db lock");
        conn.execute(
            "DELETE FROM installed_plugins WHERE plugin_id = ?1",
            params![id],
        )?;
    }
    let dir = plugins_dir(&node).join(&id);
    if dir.exists() {
        tokio::fs::remove_dir_all(&dir)
            .await
            .map_err(|e| AppError::internal(format!("cannot remove plugin dir: {e}")))?;
    }
    Ok(Json(json!({ "ok": true, "id": id })))
}

#[derive(Deserialize)]
pub struct ToggleRequest {
    pub enabled: bool,
}

pub async fn plugins_toggle(
    State(node): State<Arc<Node>>,
    Path(id): Path<String>,
    Json(body): Json<ToggleRequest>,
) -> AppResult<Json<Value>> {
    if !valid_id(&id) {
        return Err(AppError::bad_request("invalid plugin id"));
    }
    let changed = {
        let conn = node.db.lock().expect("db lock");
        conn.execute(
            "UPDATE installed_plugins SET enabled = ?1 WHERE plugin_id = ?2",
            params![if body.enabled { 1 } else { 0 }, id],
        )?
    };
    if changed == 0 {
        return Err(AppError::not_found("plugin is not installed"));
    }
    let row =
        installed_one(&node, &id)?.ok_or_else(|| AppError::internal("installed row missing"))?;
    Ok(Json(json!({ "ok": true, "plugin": row_json(&row) })))
}

#[derive(Deserialize)]
pub struct ResolveQuery {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub ext: String,
}

pub async fn plugins_resolve(
    State(node): State<Arc<Node>>,
    Query(q): Query<ResolveQuery>,
) -> AppResult<Json<Value>> {
    let ext = if !q.ext.is_empty() {
        q.ext.trim_start_matches('.').to_ascii_lowercase()
    } else {
        q.name.rsplit('.').next().unwrap_or("").to_ascii_lowercase()
    };
    if ext.is_empty() || ext.len() > 16 || !ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Ok(Json(
            json!({ "ext": ext, "native": false, "plugin": Value::Null }),
        ));
    }
    if NATIVE_EXTS.contains(&ext.as_str()) {
        return Ok(Json(
            json!({ "ext": ext, "native": true, "plugin": Value::Null }),
        ));
    }
    let catalog = load_catalog(&node);
    let installed = installed_rows(&node)?;
    let plugin = find_by_ext(&catalog, &ext).map(|e| {
        let inst = installed.iter().find(|r| r.plugin_id == e.id);
        json!({
            "id": e.id,
            "title": e.title,
            "kind": e.kind,
            "version": e.version,
            "status": if let Some(r) = inst {
                if r.enabled { "installed" } else { "disabled" }
            } else if entry_available(e) { "available" } else { "planned" },
        })
    });
    Ok(Json(
        json!({ "ext": ext, "native": false, "plugin": plugin }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_and_file_name_are_sanitized() {
        assert!(valid_id("codec-ffmpeg"));
        assert!(!valid_id("../etc"));
        assert!(!valid_id("Bad"));
        let e = CatalogEntry {
            id: "codec-ffmpeg".into(),
            title: String::new(),
            kind: String::new(),
            description: String::new(),
            mime: vec![],
            codecs: vec![],
            exts: vec![],
            os: vec![],
            version: String::new(),
            size: 0,
            sha256: String::new(),
            url: "https://example.test/files/ffmpeg.zip?x=1".into(),
            local_file: String::new(),
            signature: String::new(),
        };
        assert_eq!(safe_file_name(&e), "ffmpeg.zip");
        let mut bad = e.clone();
        bad.url = "https://example.test/..%2f..".into();
        assert_eq!(safe_file_name(&bad), "codec-ffmpeg.bin");
    }

    #[test]
    fn resolve_matches_native_and_plugin_exts() {
        let catalog = Catalog {
            entries: serde_json::from_str(BUILTIN_CATALOG).unwrap(),
            public_key: String::new(),
        };
        assert!(find_by_ext(&catalog, "mp4").is_none());
        assert_eq!(
            find_by_ext(&catalog, "mkv").map(|e| e.id.as_str()),
            Some("codec-ffmpeg")
        );
        assert_eq!(
            find_by_ext(&catalog, "heic").map(|e| e.id.as_str()),
            Some("photo-heic")
        );
    }
}
