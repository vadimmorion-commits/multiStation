//! Мост к медиатеке Android (MediaStore, только чтение) и SAF-папке.
//! На настольных ОС снимок пуст: там ядро работает с обычными путями.

use serde_json::Value;
use std::sync::Mutex;

/// Префикс папки-корзины MediaStore в настройках фоторамки: `mediastore:<bucket>`.
pub const BUCKET_PREFIX: &str = "mediastore:";

#[derive(Clone, Debug, Default)]
pub struct StoreItem {
    pub uri: String,
    pub name: String,
    pub bucket: String,
    pub mime: String,
    pub size: u64,
    pub mtime: i64,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub images: Vec<StoreItem>,
    pub videos: Vec<StoreItem>,
}

static SNAPSHOT: Mutex<Option<Snapshot>> = Mutex::new(None);
static SAF_FOLDER: Mutex<Option<String>> = Mutex::new(None);

/// Есть ли на этой платформе мост к MediaStore (только Android).
pub fn enabled() -> bool {
    cfg!(target_os = "android")
}

pub fn is_content_uri(path: &str) -> bool {
    path.starts_with("content://")
}

fn parse_items(list: Option<&Value>) -> Vec<StoreItem> {
    list.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    let uri = v.get("uri").and_then(Value::as_str)?.trim();
                    if !uri.starts_with("content://") {
                        return None;
                    }
                    Some(StoreItem {
                        uri: uri.to_string(),
                        name: v
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        bucket: v
                            .get("bucket")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        mime: v
                            .get("mime")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        size: v.get("size").and_then(Value::as_u64).unwrap_or(0),
                        mtime: v.get("mtime").and_then(Value::as_i64).unwrap_or(0),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_snapshot(json: &str) -> Option<Snapshot> {
    let root: Value = serde_json::from_str(json).ok()?;
    Some(Snapshot {
        images: parse_items(root.get("images")),
        videos: parse_items(root.get("videos")),
    })
}

/// Сохраняет снимок MediaStore, переданный Kotlin-обвязкой (JSON).
pub fn set_snapshot_json(json: &str) -> bool {
    match parse_snapshot(json) {
        Some(snap) => {
            if let Ok(mut slot) = SNAPSHOT.lock() {
                *slot = Some(snap);
            }
            true
        }
        None => false,
    }
}

pub fn snapshot() -> Snapshot {
    SNAPSHOT
        .lock()
        .ok()
        .and_then(|s| s.clone())
        .unwrap_or_default()
}

pub fn bucket_key(bucket: &str) -> String {
    format!("{BUCKET_PREFIX}{bucket}")
}

/// Корзины изображений с количеством — кандидаты для фоторамки на Android.
pub fn image_buckets() -> Vec<(String, usize)> {
    let snap = snapshot();
    let mut map: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for item in &snap.images {
        *map.entry(item.bucket.clone()).or_insert(0) += 1;
    }
    map.into_iter().collect()
}

/// Изображения из выбранных корзин-папок (`mediastore:<bucket>`), новые сверху.
pub fn images_in(folders: &[String]) -> Vec<StoreItem> {
    let wanted: Vec<&str> = folders
        .iter()
        .filter_map(|f| f.strip_prefix(BUCKET_PREFIX))
        .collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<StoreItem> = snapshot()
        .images
        .into_iter()
        .filter(|i| wanted.iter().any(|w| *w == i.bucket.as_str()))
        .collect();
    out.sort_by(|a, b| b.mtime.cmp(&a.mtime).then_with(|| a.name.cmp(&b.name)));
    out
}

/// Видео из MediaStore не меньше порога (как `MIN_VIDEO_BYTES` на ПК).
pub fn videos(min_size: u64) -> Vec<StoreItem> {
    let mut out: Vec<StoreItem> = snapshot()
        .videos
        .into_iter()
        .filter(|v| v.size >= min_size)
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub fn image_by_uri(uri: &str) -> Option<StoreItem> {
    snapshot().images.into_iter().find(|i| i.uri == uri)
}

/// Файл MediaStore читается через `ContentResolver.openFileDescriptor` (Kotlin → JNI).
pub fn open(uri: &str) -> Option<std::fs::File> {
    #[cfg(target_os = "android")]
    {
        crate::android::open_content(uri)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = uri;
        None
    }
}

/// Есть ли ещё элемент в MediaStore (для уборки медиатеки).
pub fn exists(uri: &str) -> bool {
    #[cfg(target_os = "android")]
    {
        crate::android::content_exists(uri)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = uri;
        false
    }
}

/// Папка SAF для резервных копий и обмена (`content://…tree/…`).
pub fn set_saf_folder(uri: Option<String>) {
    let cleaned = uri.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    if let Ok(mut slot) = SAF_FOLDER.lock() {
        *slot = cleaned;
    }
}

pub fn saf_folder() -> Option<String> {
    SAF_FOLDER.lock().ok().and_then(|s| s.clone())
}

#[cfg(test)]
pub fn set_snapshot_for_test(snap: Option<Snapshot>) {
    if let Ok(mut slot) = SNAPSHOT.lock() {
        *slot = snap;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(uri: &str, bucket: &str, size: u64, mtime: i64) -> Value {
        serde_json::json!({
            "uri": uri, "name": "f.bin", "bucket": bucket, "mime": "image/jpeg",
            "size": size, "mtime": mtime
        })
    }

    #[test]
    fn parses_snapshot_and_filters_buckets_and_video_size() {
        let json = serde_json::json!({
            "images": [
                item("content://media/external/images/media/1", "Camera", 100, 10),
                item("content://media/external/images/media/2", "Camera", 100, 20),
                item("content://media/external/images/media/3", "Downloads", 100, 30),
                {"uri": "file:///etc/passwd", "name": "bad"}
            ],
            "videos": [
                item("content://media/external/video/media/4", "Movies", 6 * 1024 * 1024, 5),
                item("content://media/external/video/media/5", "Movies", 1024, 6)
            ]
        })
        .to_string();
        let snap = parse_snapshot(&json).unwrap();
        assert_eq!(snap.images.len(), 3);
        assert_eq!(snap.videos.len(), 2);
        set_snapshot_for_test(Some(snap));

        let buckets = image_buckets();
        assert_eq!(
            buckets,
            vec![("Camera".to_string(), 2), ("Downloads".to_string(), 1)]
        );

        let cam = images_in(&[bucket_key("Camera")]);
        assert_eq!(cam.len(), 2);
        assert_eq!(cam[0].uri, "content://media/external/images/media/2");

        let vids = videos(5 * 1024 * 1024);
        assert_eq!(vids.len(), 1);
        assert_eq!(vids[0].uri, "content://media/external/video/media/4");

        assert!(image_by_uri("content://media/external/images/media/3").is_some());
        assert!(image_by_uri("content://media/external/images/media/99").is_none());

        set_snapshot_for_test(None);
    }

    #[test]
    fn saf_folder_keeps_only_non_empty_uri() {
        set_saf_folder(Some(
            "content://com.android.externalstorage.documents/tree/primary%3ABackup".into(),
        ));
        assert!(saf_folder().unwrap().ends_with("Backup"));
        set_saf_folder(Some("  ".into()));
        assert!(saf_folder().is_none());
    }
}
