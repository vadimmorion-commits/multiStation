//! Дополнение «Торрент-ТВ»: по нажатию взрослого скачивает TorrServer (сторонняя программа, GPL-3.0) со страницы его
//! выпусков на GitHub, сверяет размер и SHA-256 с вшитыми и запускает только для этого компьютера.
//!
//! Без нажатия ничего не скачивается. Версия закреплена: новая попадает в программу только вместе с её суммой.
//! Движок слушает только `127.0.0.1`, его файлы лежат в папке данных, и он закрывается вместе с программой.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const VERSION: &str = "MatriX.153";
const FILE_URL: &str = "https://github.com/YouROK/TorrServer/releases/download/MatriX.153/TorrServer-windows-amd64.exe";
const FILE_SIZE: u64 = 65_689_088;
const FILE_SHA256: &str = "3a20750b92ba0018fa49fac86a05e9dd06d15dd7dbe183c84664f919479eca2f";
/// Свой порт: у установленного вручную TorrServer обычно 8090, мешать ему не нужно.
const PORT: u16 = 8097;
const START_WAIT: Duration = Duration::from_secs(20);

/// Адрес движка, которым управляет программа.
pub fn address() -> String {
    format!("http://127.0.0.1:{PORT}")
}

static BUSY: AtomicBool = AtomicBool::new(false);
/// «Давать движок всем в локальной сети»: по умолчанию движок слушает только этот компьютер.
static LAN: AtomicBool = AtomicBool::new(false);
const LAN_SETTING: &str = "engine_addon_lan";
static RECEIVED: AtomicU64 = AtomicU64::new(0);
static PROBLEM: Mutex<Option<&'static str>> = Mutex::new(None);
static CHILD: Mutex<Option<std::process::Child>> = Mutex::new(None);

fn child() -> std::sync::MutexGuard<'static, Option<std::process::Child>> {
    CHILD.lock().unwrap_or_else(|e| e.into_inner())
}

fn set_problem(problem: Option<&'static str>) {
    *PROBLEM.lock().unwrap_or_else(|e| e.into_inner()) = problem;
}

fn supported() -> bool {
    cfg!(all(windows, target_arch = "x86_64"))
}

fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join("addons").join("torrserver")
}

fn program(data_dir: &Path) -> PathBuf {
    folder(data_dir).join("TorrServer.exe")
}

pub(crate) fn installed(data_dir: &Path) -> bool {
    std::fs::metadata(program(data_dir)).is_ok_and(|m| m.len() == FILE_SIZE)
}

fn running() -> bool {
    child()
        .as_mut()
        .is_some_and(|c| matches!(c.try_wait(), Ok(None)))
}

fn view(data_dir: &Path) -> Value {
    let lan = LAN.load(Ordering::SeqCst);
    let shared = crate::discovery::local_ip()
        .filter(|_| lan)
        .map(|ip| format!("http://{ip}:{PORT}"));
    json!({
        "lan": lan,
        "lan_address": shared,
        "supported": supported(),
        "installed": installed(data_dir),
        "running": running(),
        "installing": BUSY.load(Ordering::SeqCst),
        "received": RECEIVED.load(Ordering::SeqCst),
        "size": FILE_SIZE,
        "version": VERSION,
        "address": address(),
        "problem": *PROBLEM.lock().unwrap_or_else(|e| e.into_inner()),
    })
}

/// Скачивает файл в `target`: сначала во временный, на место он встаёт только с верными размером и суммой.
pub(crate) async fn fetch(
    url: &str,
    size: u64,
    sha256: &str,
    target: &Path,
    received: &AtomicU64,
) -> Result<(), &'static str> {
    let part = target.with_extension("part");
    let result = receive(url, size, sha256, &part, received).await;
    if result.is_ok() {
        std::fs::rename(&part, target).map_err(|_| "disk")?;
    } else {
        let _ = std::fs::remove_file(&part);
    }
    result
}

async fn receive(
    url: &str,
    size: u64,
    sha256: &str,
    part: &Path,
    received: &AtomicU64,
) -> Result<(), &'static str> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| "network")?;
    let mut answer = client.get(url).send().await.map_err(|_| "network")?;
    if !answer.status().is_success() {
        return Err("network");
    }
    let mut file = std::fs::File::create(part).map_err(|_| "disk")?;
    let mut hash = Sha256::new();
    let mut total = 0u64;
    loop {
        let chunk = tokio::time::timeout(Duration::from_secs(60), answer.chunk())
            .await
            .map_err(|_| "network")?
            .map_err(|_| "network")?;
        let Some(chunk) = chunk else { break };
        total += chunk.len() as u64;
        if total > size {
            return Err("mismatch");
        }
        hash.update(&chunk);
        file.write_all(&chunk).map_err(|_| "disk")?;
        received.store(total, Ordering::SeqCst);
    }
    file.sync_all().map_err(|_| "disk")?;
    let digest: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if total != size || digest != sha256 {
        return Err("mismatch");
    }
    Ok(())
}

/// Движок должен закрываться вместе с программой, даже если она упала: задание Windows с «убить при закрытии».
#[cfg(windows)]
pub(crate) fn tie_to_this_process(process: std::os::windows::io::RawHandle) {
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    static JOB: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    // SAFETY: задание без имени, структура обнулена и передаётся со своим размером; описатель задания живёт до конца
    // процесса, описатель дочернего процесса действителен, пока жив `process`.
    unsafe {
        let job = *JOB.get_or_init(|| {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if !job.is_null() {
                let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    std::ptr::from_ref(&limits).cast(),
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
            }
            job as usize
        });
        if job != 0 {
            AssignProcessToJobObject(job as _, process as _);
        }
    }
}

fn listen_on() -> &'static str {
    if LAN.load(Ordering::SeqCst) {
        "0.0.0.0"
    } else {
        "127.0.0.1"
    }
}

/// Порт своего TorrServer, если он открыт домашней сети.
pub(crate) fn lan_port(node: &Node) -> Option<u16> {
    if !LAN.load(Ordering::SeqCst) || !crate::engine::shares_torrserver(node, &address()) {
        return None;
    }
    address().rsplit(':').next()?.parse().ok()
}

fn read_lan(node: &Node) -> bool {
    matches!(node.get_setting(LAN_SETTING), Ok(Some(v)) if v == "1")
}

/// При старте программы: если движком пользуются другие устройства, он нужен сразу, а не с первой своей ссылки.
pub async fn boot(node: Arc<Node>) {
    LAN.store(read_lan(&node), Ordering::SeqCst);
    if LAN.load(Ordering::SeqCst) && crate::engine::shares_torrserver(&node, &address()) {
        ensure_running(&node.data_dir, &address()).await;
    }
}

#[derive(serde::Deserialize)]
pub struct LanBody {
    on: bool,
}

/// PUT /api/engine/addon — открыть движок домашней сети или закрыть обратно.
pub async fn share(
    State(node): State<Arc<Node>>,
    Json(body): Json<LanBody>,
) -> AppResult<Json<Value>> {
    adult(&node)?;
    node.set_setting(LAN_SETTING, if body.on { "1" } else { "0" })?;
    LAN.store(body.on, Ordering::SeqCst);
    stop();
    if body.on {
        ensure_running(&node.data_dir, &address()).await;
    }
    Ok(Json(view(&node.data_dir)))
}

fn spawn(data_dir: &Path) -> std::io::Result<std::process::Child> {
    let home = folder(data_dir);
    let mut command = std::process::Command::new(program(data_dir));
    command
        .args(["--ip", listen_on(), "--port", &PORT.to_string(), "--path"])
        .arg(&home)
        .current_dir(&home)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let process = command.spawn()?;
    #[cfg(windows)]
    tie_to_this_process(std::os::windows::io::AsRawHandle::as_raw_handle(&process));
    Ok(process)
}

async fn answers() -> bool {
    let Ok(client) = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(2))
        .build()
    else {
        return false;
    };
    client
        .get(format!("{}/echo", address()))
        .send()
        .await
        .is_ok_and(|r| r.status().is_success())
}

/// Если нужен именно наш движок и он установлен, а не запущен, — запускает и ждёт ответа.
pub async fn ensure_running(data_dir: &Path, wanted: &str) {
    if wanted.trim_end_matches('/') != address() || !installed(data_dir) || answers().await {
        return;
    }
    {
        let mut slot = child();
        let alive = slot
            .as_mut()
            .is_some_and(|c| matches!(c.try_wait(), Ok(None)));
        if !alive {
            match spawn(data_dir) {
                Ok(process) => *slot = Some(process),
                Err(_) => {
                    set_problem(Some("start"));
                    return;
                }
            }
        }
    }
    let until = std::time::Instant::now() + START_WAIT;
    while std::time::Instant::now() < until {
        if answers().await {
            set_problem(None);
            return;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    set_problem(Some("start"));
}

pub fn stop() {
    if let Some(mut process) = child().take() {
        let _ = process.kill();
        let _ = process.wait();
    }
}

fn adult(node: &Node) -> AppResult<()> {
    crate::child_mode::require_adult(node, "/api/engine")
}

/// GET /api/engine/addon
pub async fn status(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    adult(&node)?;
    Ok(Json(view(&node.data_dir)))
}

/// POST /api/engine/addon — скачать и запустить. Ход виден в `GET`.
pub async fn install(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    adult(&node)?;
    if !supported() {
        return Err(AppError::conflict("only for 64-bit Windows").with_code("addon_unsupported"));
    }
    if BUSY.swap(true, Ordering::SeqCst) {
        return Ok(Json(view(&node.data_dir)));
    }
    set_problem(None);
    RECEIVED.store(0, Ordering::SeqCst);
    if std::fs::create_dir_all(folder(&node.data_dir)).is_err() {
        BUSY.store(false, Ordering::SeqCst);
        return Err(AppError::internal("addon folder"));
    }
    let worker = Arc::clone(&node);
    tokio::spawn(async move {
        let data_dir = worker.data_dir.clone();
        let fetched = if installed(&data_dir) {
            Ok(())
        } else {
            fetch(
                FILE_URL,
                FILE_SIZE,
                FILE_SHA256,
                &program(&data_dir),
                &RECEIVED,
            )
            .await
        };
        match fetched {
            Ok(()) => {
                if crate::engine::use_torrserver(&worker, &address()).is_err() {
                    set_problem(Some("disk"));
                }
                ensure_running(&data_dir, &address()).await;
            }
            Err(problem) => set_problem(Some(problem)),
        }
        BUSY.store(false, Ordering::SeqCst);
    });
    Ok(Json(view(&node.data_dir)))
}

/// DELETE /api/engine/addon — остановить и стереть вместе с его файлами.
pub async fn remove(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    adult(&node)?;
    if BUSY.load(Ordering::SeqCst) {
        return Err(AppError::conflict("still installing").with_code("addon_busy"));
    }
    stop();
    set_problem(None);
    let home = folder(&node.data_dir);
    if home.exists() && std::fs::remove_dir_all(&home).is_err() {
        return Err(
            AppError::new(StatusCode::CONFLICT, "the files are in use, try again")
                .with_code("addon_busy"),
        );
    }
    Ok(Json(view(&node.data_dir)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn file_is_kept_only_with_the_right_size_and_sum() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/file", listener.local_addr().unwrap());
        let app = axum::Router::new().route("/file", axum::routing::get(|| async { "engine" }));
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("TorrServer.exe");
        let sum: String = Sha256::digest(b"engine")
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        for (size, sha) in [(6, "0".repeat(64)), (5, sum.clone()), (7, sum.clone())] {
            assert_eq!(
                fetch(&url, size, &sha, &target, &AtomicU64::new(0)).await,
                Err("mismatch")
            );
            assert!(!target.exists() && !target.with_extension("part").exists());
        }
        assert_eq!(
            fetch(&url, 6, &sum, &target, &AtomicU64::new(0)).await,
            Ok(())
        );
        assert_eq!(std::fs::read(&target).unwrap(), b"engine");
    }
}
