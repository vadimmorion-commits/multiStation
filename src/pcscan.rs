//! «Мой ПК»: разбор целого диска и проверка драйверов. Только чтение: ничего не удаляется и не ставится.
//! Обе работы идут фоновыми потоками и не трогают базу узла.

use crate::{AppError, AppResult};
use serde_json::{json, Value};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

const KEEP_LARGEST: usize = 100;
/// Дубли ищутся среди файлов крупнее: мелочь почти не даёт места, а память занимает.
const DUP_MIN: u64 = 5 * 1024 * 1024;
const SNAP_MIN: u64 = 50 * 1024 * 1024;
const SNAP_KEEP: usize = 60;
const DAY: u64 = 86_400;
/// За сколько дней показывается прирост по датам файлов.
const PERIODS: [u64; 3] = [7, 14, 30];
/// Папки прироста — не глубже этого от корня: глубже строк становится слишком много.
const RECENT_DEPTH: usize = 4;
const RECENT_TOP: usize = 10;

#[derive(Default, Clone, Copy)]
struct Dir {
    size: u64,
    mtime: u64,
    /// Байты файлов, созданных за каждый из [`PERIODS`].
    new: [u64; 3],
    /// Байты старых файлов, изменённых за период (их полный размер, не прирост).
    changed: [u64; 3],
}

type Top = BinaryHeap<Reverse<(u64, u64, PathBuf)>>;

#[derive(Default)]
struct Recent {
    new_bytes: u64,
    new_files: u64,
    changed_bytes: u64,
    changed_files: u64,
    new_top: Top,
    changed_top: Top,
}

fn keep(top: &mut Top, max: usize, size: u64, time: u64, path: &Path) {
    if top.len() < max || top.peek().is_some_and(|m| size > m.0 .0) {
        top.push(Reverse((size, time, path.to_path_buf())));
        if top.len() > max {
            top.pop();
        }
    }
}

struct Report {
    root: PathBuf,
    finished_at: u64,
    files: u64,
    bytes: u64,
    unreadable: u64,
    cancelled: bool,
    dirs: HashMap<PathBuf, Dir>,
    children: HashMap<PathBuf, Vec<PathBuf>>,
    largest: Vec<(u64, u64, PathBuf)>,
    types: Vec<(String, u64, u64)>,
    categories: HashMap<&'static str, (u64, u64)>,
    duplicates: Vec<(u64, Vec<PathBuf>)>,
    recent: [Recent; 3],
}

static RUNNING: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);
static FILES: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static REPORT: Mutex<Option<Arc<Report>>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn now() -> u64 {
    secs(SystemTime::now())
}

fn secs(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Что это за место: можно ли чистить без опаски, или там личное.
pub fn category(path: &Path) -> &'static str {
    let p = path.to_string_lossy().to_lowercase().replace('\\', "/");
    let has = |s: &str| p.contains(s);
    if has("/$recycle.bin") {
        "trash"
    } else if has("/appdata/local/temp/")
        || has("/windows/temp/")
        || has("/cache/")
        || has("/code cache/")
        || has("/softwaredistribution/download/")
    {
        "cache"
    } else if has("/node_modules/")
        || has("/target/debug/")
        || has("/target/release/")
        || has("/build/intermediates/")
        || has("/.gradle/caches/")
        || has("/__pycache__/")
    {
        "build"
    } else if has("/windows/") || has("/program files") || has("/programdata/") {
        "system"
    } else if [
        "/documents/",
        "/pictures/",
        "/videos/",
        "/music/",
        "/desktop/",
        "/downloads/",
        "/onedrive",
    ]
    .iter()
    .any(|s| has(s))
    {
        "personal"
    } else {
        "other"
    }
}

fn sample(path: &Path, size: u64) -> Option<String> {
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut data = Vec::with_capacity(buf.len() * 2);
    let n = f.read(&mut buf).ok()?;
    data.extend_from_slice(&buf[..n]);
    if size > buf.len() as u64 {
        f.seek(SeekFrom::End(-(buf.len() as i64))).ok()?;
        let n = f.read(&mut buf).ok()?;
        data.extend_from_slice(&buf[..n]);
    }
    Some(crate::crypto::sha256_hex(&data))
}

fn walk(root: &Path) -> Report {
    walk_at(root, now())
}

/// `at` — «сейчас», от которого отсчитываются периоды прироста.
fn walk_at(root: &Path, at: u64) -> Report {
    let mut recent: [Recent; 3] = Default::default();
    let mut dirs: HashMap<PathBuf, Dir> = HashMap::new();
    let mut order: Vec<PathBuf> = Vec::new();
    let mut largest: BinaryHeap<Reverse<(u64, u64, PathBuf)>> = BinaryHeap::new();
    let mut types: HashMap<String, (u64, u64)> = HashMap::new();
    let mut categories: HashMap<&'static str, (u64, u64)> = HashMap::new();
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    let (mut files, mut bytes, mut unreadable) = (0u64, 0u64, 0u64);
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if CANCEL.load(Ordering::Relaxed) {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            unreadable += 1;
            continue;
        };
        let mut own = Dir::default();
        for entry in entries.flatten() {
            // «Остановить» действует и внутри огромной папки.
            if CANCEL.load(Ordering::Relaxed) {
                break;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            // Ссылки и точки соединения не проходим: иначе одно и то же считается дважды или по кругу.
            if kind.is_symlink() {
                continue;
            }
            let path = entry.path();
            if kind.is_dir() {
                stack.push(path);
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let size = meta.len();
            let mtime = meta.modified().map(secs).unwrap_or(0);
            own.size += size;
            own.mtime = own.mtime.max(mtime);
            // Где даты создания нет, файл считается только изменённым.
            let created = meta.created().map(secs).unwrap_or(0);
            for (i, days) in PERIODS.iter().enumerate() {
                let since = at.saturating_sub(days * DAY);
                let r = &mut recent[i];
                if created >= since && created > 0 {
                    own.new[i] += size;
                    r.new_bytes += size;
                    r.new_files += 1;
                    keep(&mut r.new_top, RECENT_TOP, size, created, &path);
                } else if mtime >= since && mtime > 0 {
                    own.changed[i] += size;
                    r.changed_bytes += size;
                    r.changed_files += 1;
                    keep(&mut r.changed_top, RECENT_TOP, size, mtime, &path);
                }
            }
            files += 1;
            bytes += size;
            FILES.store(files, Ordering::Relaxed);
            BYTES.store(bytes, Ordering::Relaxed);
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .filter(|e| e.len() <= 10)
                .unwrap_or_default();
            let t = types.entry(ext).or_default();
            t.0 += size;
            t.1 += 1;
            let c = categories.entry(category(&path)).or_default();
            c.0 += size;
            c.1 += 1;
            if size >= DUP_MIN {
                by_size.entry(size).or_default().push(path.clone());
            }
            if largest.len() < KEEP_LARGEST || largest.peek().is_some_and(|m| size > m.0 .0) {
                largest.push(Reverse((size, mtime, path)));
                if largest.len() > KEEP_LARGEST {
                    largest.pop();
                }
            }
        }
        order.push(dir.clone());
        dirs.insert(dir, own);
    }
    // Размеры папок складываются снизу вверх: родитель всегда обойдён раньше детей.
    let mut children: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    for dir in order.iter().rev() {
        let own = dirs.get(dir).copied().unwrap_or_default();
        if dir == root {
            continue;
        }
        if let Some(parent) = dir.parent() {
            if let Some(p) = dirs.get_mut(parent) {
                p.size += own.size;
                p.mtime = p.mtime.max(own.mtime);
                for i in 0..PERIODS.len() {
                    p.new[i] += own.new[i];
                    p.changed[i] += own.changed[i];
                }
                children
                    .entry(parent.to_path_buf())
                    .or_default()
                    .push(dir.clone());
            }
        }
    }
    // Вероятные дубли: один размер и одинаковые начало и конец.
    let mut groups: Vec<(u64, Vec<PathBuf>)> =
        by_size.into_iter().filter(|(_, v)| v.len() > 1).collect();
    groups.sort_by_key(|(s, v)| Reverse(s * (v.len() as u64 - 1)));
    let mut duplicates = Vec::new();
    for (size, paths) in groups {
        if duplicates.len() >= 50 || CANCEL.load(Ordering::Relaxed) {
            break;
        }
        let mut same: HashMap<String, Vec<PathBuf>> = HashMap::new();
        for p in paths {
            if let Some(h) = sample(&p, size) {
                same.entry(h).or_default().push(p);
            }
        }
        duplicates.extend(
            same.into_values()
                .filter(|v| v.len() > 1)
                .map(|v| (size, v)),
        );
    }
    let mut largest: Vec<_> = largest.into_iter().map(|Reverse(x)| x).collect();
    largest.sort_by_key(|x| Reverse(x.0));
    let mut types: Vec<_> = types.into_iter().map(|(e, (s, n))| (e, s, n)).collect();
    types.sort_by_key(|t| Reverse(t.1));
    types.truncate(20);
    Report {
        root: root.to_path_buf(),
        finished_at: now(),
        files,
        bytes,
        unreadable,
        cancelled: CANCEL.load(Ordering::Relaxed),
        dirs,
        children,
        largest,
        types,
        categories,
        duplicates,
        recent,
    }
}

/// Прирост по папкам без двойного счёта: папки на глубине [`RECENT_DEPTH`] берутся целиком, а выше — только
/// файлы, лежащие прямо в них.
fn recent_folders(r: &Report, i: usize) -> Vec<(u64, u64, &PathBuf)> {
    let base = r.root.components().count();
    let mut out: Vec<(u64, u64, &PathBuf)> = r
        .dirs
        .iter()
        .filter_map(|(path, d)| {
            let depth = path.components().count() - base;
            if depth > RECENT_DEPTH {
                return None;
            }
            let (mut new, mut changed) = (d.new[i], d.changed[i]);
            if depth < RECENT_DEPTH {
                for kid in r.children.get(path).into_iter().flatten() {
                    new = new.saturating_sub(r.dirs[kid].new[i]);
                    changed = changed.saturating_sub(r.dirs[kid].changed[i]);
                }
            }
            (new > 0).then_some((new, changed, path))
        })
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.cmp(b.2)));
    out.truncate(RECENT_TOP);
    out
}

fn recent_json(r: &Report) -> Value {
    let files = |top: &Top| {
        let mut list: Vec<&(u64, u64, PathBuf)> = top.iter().map(|x| &x.0).collect();
        list.sort_by_key(|x| Reverse(x.0));
        list.iter()
            .map(|(s, t, p)| json!({ "path": p.to_string_lossy(), "size": s, "time": t }))
            .collect::<Vec<_>>()
    };
    PERIODS
        .iter()
        .enumerate()
        .map(|(i, days)| {
            let x = &r.recent[i];
            json!({
                "days": days,
                "new_bytes": x.new_bytes,
                "new_files": x.new_files,
                "per_day": x.new_bytes / days,
                "changed_bytes": x.changed_bytes,
                "changed_files": x.changed_files,
                "folders": recent_folders(r, i).iter().map(|(n, c, p)| json!({ "path": p.to_string_lossy(), "new": n, "changed": c })).collect::<Vec<_>>(),
                "new_largest": files(&x.new_top),
                "changed_largest": files(&x.changed_top),
            })
        })
        .collect()
}

/// Путь из последнего отчёта (для «Показать в папке»): чужой путь из запроса не открывается.
pub fn known_path(path: &str) -> Option<PathBuf> {
    let r = lock(&REPORT).clone()?;
    let p = PathBuf::from(path);
    let listed = r.dirs.contains_key(&p)
        || r.largest.iter().any(|x| x.2 == p)
        || r.duplicates.iter().any(|(_, v)| v.contains(&p))
        || r.recent
            .iter()
            .any(|x| x.new_top.iter().chain(&x.changed_top).any(|f| f.0 .2 == p));
    listed.then_some(p)
}

/// Запускает разбор в фоне; второй одновременно не начинается.
pub fn start(data_dir: PathBuf, root: &str) -> AppResult<Value> {
    let root = PathBuf::from(root);
    if !root.is_dir() {
        return Err(AppError::bad_request("no such drive or folder"));
    }
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Err(AppError::conflict("scan is already running"));
    }
    CANCEL.store(false, Ordering::SeqCst);
    FILES.store(0, Ordering::Relaxed);
    BYTES.store(0, Ordering::Relaxed);
    std::thread::spawn(move || {
        let report = std::panic::catch_unwind(|| walk(&root));
        if let Ok(report) = report {
            if !report.cancelled {
                save_snapshot(&data_dir, &report);
            }
            *lock(&REPORT) = Some(Arc::new(report));
        }
        RUNNING.store(false, Ordering::SeqCst);
    });
    Ok(json!({ "started": true }))
}

pub fn cancel() {
    CANCEL.store(true, Ordering::SeqCst);
}

#[derive(serde::Serialize, serde::Deserialize, Clone)]
struct Snapshot {
    root: String,
    at: u64,
    dirs: HashMap<String, u64>,
}

fn snapshots_file(data_dir: &Path) -> PathBuf {
    data_dir.join("pc_snapshots.json")
}

fn load_snapshots(data_dir: &Path) -> Vec<Snapshot> {
    std::fs::read(snapshots_file(data_dir))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Снимок крупных папок (три уровня) после каждого полного разбора, не чаще одного в сутки.
fn save_snapshot(data_dir: &Path, r: &Report) {
    let root = r.root.to_string_lossy().to_string();
    let depth = r.root.components().count();
    let dirs = r
        .dirs
        .iter()
        .filter(|(p, d)| d.size >= SNAP_MIN && p.components().count() <= depth + 3)
        .map(|(p, d)| (p.to_string_lossy().to_string(), d.size))
        .collect();
    let mut all = load_snapshots(data_dir);
    all.retain(|s| s.root != root || s.at / DAY != r.finished_at / DAY);
    all.push(Snapshot {
        root: root.clone(),
        at: r.finished_at,
        dirs,
    });
    let mut own = all.iter().filter(|s| s.root == root).count();
    all.retain(|s| {
        if s.root == root && own > SNAP_KEEP {
            own -= 1;
            false
        } else {
            true
        }
    });
    if let Ok(b) = serde_json::to_vec(&all) {
        let _ = std::fs::write(snapshots_file(data_dir), b);
    }
}

/// Что выросло и уменьшилось за период; пока истории мало — с какой даты сравнение будет полным.
pub fn changes(data_dir: &Path, root: &str, days: u64) -> Value {
    let mut all: Vec<Snapshot> = load_snapshots(data_dir)
        .into_iter()
        .filter(|s| s.root == root)
        .collect();
    all.sort_by_key(|s| s.at);
    let (Some(first), Some(last)) = (all.first(), all.last()) else {
        return json!({ "snapshots": 0, "full_from": Value::Null, "items": [] });
    };
    let want = last.at.saturating_sub(days * DAY);
    let base = all.iter().rev().find(|s| s.at <= want).unwrap_or(first);
    let full = base.at <= want;
    let mut items: Vec<(i64, &String, u64)> = last
        .dirs
        .iter()
        .map(|(p, size)| {
            let before = base.dirs.get(p).copied().unwrap_or(0);
            (*size as i64 - before as i64, p, *size)
        })
        .chain(
            base.dirs
                .iter()
                .filter(|(p, _)| !last.dirs.contains_key(*p))
                .map(|(p, size)| (-(*size as i64), p, 0)),
        )
        .filter(|x| x.0.unsigned_abs() >= 10 * 1024 * 1024)
        .collect();
    items.sort_by_key(|x| Reverse(x.0.unsigned_abs()));
    items.truncate(30);
    json!({
        "snapshots": all.len(),
        "since": base.at,
        "until": last.at,
        "full_from": if full { Value::Null } else { json!(first.at + days * DAY) },
        "items": items.iter().map(|(d, p, s)| json!({ "path": p, "delta": d, "size": s })).collect::<Vec<_>>(),
    })
}

/// Если диск уже разбирали, а снимку больше суток, при открытии экрана разбор повторяется в фоне.
pub fn refresh_stale(data_dir: &Path) {
    if RUNNING.load(Ordering::SeqCst) {
        return;
    }
    let root = match lock(&REPORT).as_ref() {
        Some(r) if now().saturating_sub(r.finished_at) <= DAY => return,
        Some(r) => Some(r.root.to_string_lossy().to_string()),
        None => load_snapshots(data_dir)
            .into_iter()
            .max_by_key(|s| s.at)
            .filter(|s| now().saturating_sub(s.at) > DAY)
            .map(|s| s.root),
    };
    if let Some(root) = root {
        let _ = start(data_dir.to_path_buf(), &root);
    }
}

/// Состояние и итог разбора; `dir` — папка, содержимое которой раскрывают.
pub fn status(data_dir: &Path, dir: Option<&str>) -> Value {
    let report = lock(&REPORT).clone();
    let mut out = json!({
        "running": RUNNING.load(Ordering::SeqCst),
        "files": FILES.load(Ordering::Relaxed),
        "bytes": BYTES.load(Ordering::Relaxed),
        "report": Value::Null,
    });
    let Some(r) = report else {
        return out;
    };
    let dir = dir.map(PathBuf::from).unwrap_or_else(|| r.root.clone());
    let mut kids: Vec<(&PathBuf, Dir)> = r
        .children
        .get(&dir)
        .map(|v| v.iter().map(|p| (p, r.dirs[p])).collect())
        .unwrap_or_default();
    kids.sort_by_key(|k| Reverse(k.1.size));
    kids.truncate(40);
    let path = |p: &Path| p.to_string_lossy().to_string();
    out["report"] = json!({
        "root": path(&r.root),
        "finished_at": r.finished_at,
        "cancelled": r.cancelled,
        "files": r.files,
        "bytes": r.bytes,
        "unreadable": r.unreadable,
        "dir": path(&dir),
        "parent": if dir == r.root { Value::Null } else { json!(dir.parent().map(path)) },
        "folders": kids.iter().map(|(p, d)| json!({ "path": path(p), "size": d.size, "mtime": d.mtime, "category": category(&p.join("x")) })).collect::<Vec<_>>(),
        "largest": r.largest.iter().map(|(s, m, p)| json!({ "path": path(p), "size": s, "mtime": m, "category": category(p) })).collect::<Vec<_>>(),
        "types": r.types.iter().map(|(e, s, n)| json!({ "ext": e, "size": s, "count": n })).collect::<Vec<_>>(),
        "categories": r.categories.iter().map(|(c, (s, n))| json!({ "id": c, "size": s, "count": n })).collect::<Vec<_>>(),
        "duplicates": r.duplicates.iter().map(|(s, v)| json!({ "size": s, "paths": v.iter().map(|p| path(p)).collect::<Vec<_>>() })).collect::<Vec<_>>(),
    });
    out["report"]["recent"] = recent_json(&r);
    let root = path(&r.root);
    out["week"] = changes(data_dir, &root, 7);
    out["month"] = changes(data_dir, &root, 30);
    out
}

// ---------------------------------------------------------------- Windows: диски, драйверы, настройки

fn powershell(script: &str) -> Result<String, String> {
    if !cfg!(windows) {
        return Err("only on Windows".into());
    }
    #[allow(unused_mut)]
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-Command", script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr)
            .chars()
            .take(300)
            .collect());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

const DRIVES_PS: &str = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; ConvertTo-Json -Compress @(Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3' | ForEach-Object { @{ root = $_.DeviceID + '\\'; name = [string]$_.VolumeName; total = [uint64]$_.Size; free = [uint64]$_.FreeSpace } })";

pub fn drives() -> Value {
    powershell(DRIVES_PS)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(s.trim()).ok())
        .unwrap_or_else(|| json!([]))
}

/// Только чтение: поиск обновлений драйверов в Windows Update, версии установленных и устройства с ошибкой.
const DRIVERS_PS: &str = r#"[Console]::OutputEncoding=[Text.Encoding]::UTF8
$r = @{ updates = @(); drivers = @(); problems = @(); errors = @() }
$present = @{}
try {
  Get-CimInstance Win32_PnPEntity -ErrorAction Stop | Where-Object { $_.Present } | ForEach-Object {
    $present[$_.DeviceID] = $true
    if ($_.ConfigManagerErrorCode -ne 0) { $r.problems += @{ name = [string]$_.Name; id = [string]$_.DeviceID; code = [int]$_.ConfigManagerErrorCode } }
  }
} catch { $r.errors += 'devices' }
try {
  Get-CimInstance Win32_PnPSignedDriver -ErrorAction Stop | Where-Object { $_.DeviceName -and $_.DriverProviderName -and $_.DriverProviderName -ne 'Microsoft' -and $present[$_.DeviceID] } | ForEach-Object {
    $d = ''; if ($_.DriverDate) { $d = $_.DriverDate.ToString('yyyy-MM-dd') }
    $r.drivers += @{ name = [string]$_.DeviceName; vendor = [string]$_.DriverProviderName; version = [string]$_.DriverVersion; date = $d }
  }
} catch { $r.errors += 'drivers' }
try {
  $found = (New-Object -ComObject Microsoft.Update.Session).CreateUpdateSearcher().Search("IsInstalled=0 and Type='Driver'")
  foreach ($u in $found.Updates) {
    $d = ''; if ($u.DriverVerDate) { $d = $u.DriverVerDate.ToString('yyyy-MM-dd') }
    $r.updates += @{ title = [string]$u.Title; vendor = [string]$u.DriverManufacturer; model = [string]$u.DriverModel; date = $d }
  }
} catch { $r.errors += 'update' }
ConvertTo-Json -Compress -Depth 4 $r"#;

static CHECKING: AtomicBool = AtomicBool::new(false);
static DRIVERS: Mutex<Option<Value>> = Mutex::new(None);

pub fn check_drivers() -> Value {
    if !CHECKING.swap(true, Ordering::SeqCst) {
        std::thread::spawn(|| {
            let mut result = powershell(DRIVERS_PS)
                .ok()
                .and_then(|s| serde_json::from_str::<Value>(s.trim()).ok())
                .unwrap_or_else(
                    || json!({ "updates": [], "drivers": [], "problems": [], "errors": ["all"] }),
                );
            result["checked_at"] = json!(now());
            *lock(&DRIVERS) = Some(result);
            CHECKING.store(false, Ordering::SeqCst);
        });
    }
    drivers()
}

pub fn drivers() -> Value {
    json!({ "checking": CHECKING.load(Ordering::SeqCst), "result": lock(&DRIVERS).clone() })
}

pub fn open_windows_update() -> AppResult<Value> {
    if !cfg!(windows) {
        return Err(AppError::bad_request("only on Windows"));
    }
    std::process::Command::new("explorer.exe")
        .arg("ms-settings:windowsupdate")
        .spawn()
        .map_err(|e| AppError::internal(e.to_string()))?;
    Ok(json!({ "opened": true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Тесты ниже трогают общие для процесса флаги разбора (`REPORT`, `RUNNING`): идут по одному.
    static SCAN_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn old_report(root: &Path, finished_at: u64) -> Report {
        Report {
            root: root.to_path_buf(),
            finished_at,
            files: 0,
            bytes: 0,
            unreadable: 0,
            cancelled: false,
            dirs: HashMap::new(),
            children: HashMap::new(),
            largest: Vec::new(),
            types: Vec::new(),
            categories: HashMap::new(),
            duplicates: Vec::new(),
            recent: Default::default(),
        }
    }

    #[test]
    fn growth_is_counted_by_file_dates_without_snapshots() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("disk");
        std::fs::create_dir_all(root.join("a/b/c/d/e")).unwrap();
        std::fs::write(root.join("a/one.bin"), vec![1u8; 100]).unwrap();
        std::fs::write(root.join("a/b/c/d/e/deep.bin"), vec![1u8; 50]).unwrap();
        let _serial = lock(&SCAN_TEST_LOCK);
        CANCEL.store(false, Ordering::SeqCst);
        // Десять дней спустя: за неделю новых нет, за две — есть.
        let r = walk_at(&root, now() + 10 * DAY);
        let v = recent_json(&r);
        assert_eq!(v[0]["days"], 7);
        assert_eq!(v[0]["new_bytes"], 0);
        assert_eq!(v[1]["new_bytes"], 150);
        assert_eq!(v[1]["per_day"], 150 / 14);
        assert_eq!(v[2]["new_files"], 2);
        assert_eq!(v[1]["new_largest"][0]["size"], 100);
        // Без двойного счёта: сумма по папкам равна общему приросту.
        let folders = v[1]["folders"].as_array().unwrap();
        assert_eq!(folders.len(), 2);
        assert_eq!(
            folders
                .iter()
                .map(|f| f["new"].as_u64().unwrap())
                .sum::<u64>(),
            150
        );
    }

    #[test]
    fn scan_sums_folders_finds_duplicates_and_snapshots() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("disk");
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        let big = vec![7u8; DUP_MIN as usize];
        std::fs::write(root.join("a/one.bin"), &big).unwrap();
        std::fs::write(root.join("a/b/two.bin"), &big).unwrap();
        std::fs::write(root.join("note.txt"), b"hi").unwrap();
        CANCEL.store(false, Ordering::SeqCst);
        let r = walk(&root);
        assert_eq!(r.files, 3);
        assert_eq!(r.dirs[&root].size, 2 * DUP_MIN + 2);
        assert_eq!(r.dirs[&root.join("a")].size, 2 * DUP_MIN);
        assert_eq!(r.duplicates.len(), 1);
        save_snapshot(dir.path(), &r);
        let ch = changes(dir.path(), &root.to_string_lossy(), 7);
        assert_eq!(ch["snapshots"], 1);
        assert!(ch["full_from"].as_u64().unwrap() > r.finished_at);
    }

    #[test]
    fn categories_keep_personal_apart_from_cache() {
        assert_eq!(
            category(Path::new(r"C:\Users\u\AppData\Local\Temp\x.tmp")),
            "cache"
        );
        assert_eq!(
            category(Path::new(r"C:\w\app\node_modules\x\i.js")),
            "build"
        );
        assert_eq!(
            category(Path::new(r"C:\Users\u\Pictures\a.jpg")),
            "personal"
        );
    }

    #[test]
    fn report_older_than_a_day_is_scanned_again_when_the_screen_opens() {
        let _serial = lock(&SCAN_TEST_LOCK);
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("disk");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.txt"), b"hello").unwrap();
        let old = now().saturating_sub(2 * DAY);
        *lock(&REPORT) = Some(Arc::new(old_report(&root, old)));
        CANCEL.store(false, Ordering::SeqCst);
        refresh_stale(dir.path());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let fresh = lock(&REPORT)
                .as_ref()
                .is_some_and(|r| r.finished_at > old && r.files == 1);
            if fresh && !RUNNING.load(Ordering::SeqCst) {
                break;
            }
            if std::time::Instant::now() > deadline {
                *lock(&REPORT) = None;
                panic!("the stale report was not refreshed in the background");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        *lock(&REPORT) = None;
    }

    #[test]
    fn second_scan_is_refused_while_the_first_is_running() {
        let _serial = lock(&SCAN_TEST_LOCK);
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("disk");
        std::fs::create_dir_all(&root).unwrap();
        *lock(&REPORT) = None;
        RUNNING.store(true, Ordering::SeqCst);
        let second = start(dir.path().to_path_buf(), &root.to_string_lossy());
        RUNNING.store(false, Ordering::SeqCst);
        assert!(second.is_err(), "a second scan started at the same time");
        assert!(lock(&REPORT).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn walk_skips_junctions_and_does_not_loop() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("disk");
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("sub/a.txt"), b"hi").unwrap();
        let link = root.join("sub").join("loop");
        let out = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&root)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "could not create a directory junction: {} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        CANCEL.store(false, Ordering::SeqCst);
        let r = walk(&root);
        assert_eq!(r.files, 1, "files behind the junction must not be counted");
    }
}
