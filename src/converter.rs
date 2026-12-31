//! Дополнение «Конвертер видео»: FFmpeg (сторонняя программа, GPL-3.0) для каналов, картинку которых окно не разбирает
//! (например, чересстрочная 1080i). В сборку не входит: скачивается по нажатию взрослого, версия, размер и SHA-256
//! закреплены. Пока идёт такой канал, FFmpeg на ходу переделывает поток в H.264 + AAC.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::response::Response;
use axum::Json;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{OnceCell, Semaphore};

const VERSION: &str = "9.1";
const FILE_URL: &str =
    "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip";
const FILE_SIZE: u64 = 119_467_219;
const FILE_SHA256: &str = "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd";
/// Преобразование нагружает компьютер: больше двух каналов сразу не берём.
static SLOTS: Semaphore = Semaphore::const_new(2);
const STALL: Duration = Duration::from_secs(60);

static BUSY: AtomicBool = AtomicBool::new(false);
static RECEIVED: AtomicU64 = AtomicU64::new(0);
static PROBLEM: Mutex<Option<&'static str>> = Mutex::new(None);

fn set_problem(problem: Option<&'static str>) {
    *PROBLEM.lock().unwrap_or_else(|e| e.into_inner()) = problem;
}

fn supported() -> bool {
    cfg!(all(windows, target_arch = "x86_64"))
}

fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join("addons").join("ffmpeg")
}

fn program(data_dir: &Path) -> PathBuf {
    folder(data_dir).join("ffmpeg.exe")
}

pub fn installed(data_dir: &Path) -> bool {
    std::fs::metadata(program(data_dir)).is_ok_and(|m| m.len() > 1_000_000)
}

fn view(data_dir: &Path) -> Value {
    json!({
        "supported": supported(),
        "installed": installed(data_dir),
        "installing": BUSY.load(Ordering::SeqCst),
        "received": RECEIVED.load(Ordering::SeqCst),
        "size": FILE_SIZE,
        "version": VERSION,
        "problem": *PROBLEM.lock().unwrap_or_else(|e| e.into_inner()),
    })
}

fn command(program: &Path) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(program);
    command.kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // без окна
    command
}

/// Из архива берётся только `ffmpeg.exe`; распаковывает встроенный в Windows `tar`.
async fn unpack(archive: &Path, into: &Path) -> Result<(), &'static str> {
    let root = std::env::var_os("SystemRoot").ok_or("unpack")?;
    let tar = Path::new(&root).join("System32").join("tar.exe");
    let done = command(&tar)
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(into)
        .args(["--strip-components", "2", "*/bin/ffmpeg.exe"])
        .stdin(Stdio::null())
        .status()
        .await
        .map_err(|_| "unpack")?;
    if done.success() {
        Ok(())
    } else {
        Err("unpack")
    }
}

async fn put(data_dir: &Path) -> Result<(), &'static str> {
    let home = folder(data_dir);
    let archive = home.join("ffmpeg.zip");
    crate::engine_addon::fetch(FILE_URL, FILE_SIZE, FILE_SHA256, &archive, &RECEIVED).await?;
    let result = unpack(&archive, &home).await;
    let _ = std::fs::remove_file(&archive);
    if result.is_err() || !installed(data_dir) {
        let _ = std::fs::remove_file(program(data_dir));
        return Err("unpack");
    }
    Ok(())
}

fn adult(node: &Node) -> AppResult<()> {
    crate::child_mode::require_adult(node, "/api/converter")
}

/// GET /api/converter
pub async fn status(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    adult(&node)?;
    Ok(Json(view(&node.data_dir)))
}

/// POST /api/converter — скачать. Ход виден в `GET`.
pub async fn install(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    adult(&node)?;
    if !supported() {
        return Err(AppError::conflict("only for 64-bit Windows").with_code("addon_unsupported"));
    }
    if installed(&node.data_dir) || BUSY.swap(true, Ordering::SeqCst) {
        return Ok(Json(view(&node.data_dir)));
    }
    set_problem(None);
    RECEIVED.store(0, Ordering::SeqCst);
    if std::fs::create_dir_all(folder(&node.data_dir)).is_err() {
        BUSY.store(false, Ordering::SeqCst);
        return Err(AppError::internal("addon folder"));
    }
    let data_dir = node.data_dir.clone();
    tokio::spawn(async move {
        if let Err(problem) = put(&data_dir).await {
            set_problem(Some(problem));
        }
        BUSY.store(false, Ordering::SeqCst);
    });
    Ok(Json(view(&node.data_dir)))
}

/// DELETE /api/converter
pub async fn remove(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    adult(&node)?;
    let home = folder(&node.data_dir);
    if BUSY.load(Ordering::SeqCst) || (home.exists() && std::fs::remove_dir_all(&home).is_err()) {
        return Err(
            AppError::new(StatusCode::CONFLICT, "the files are in use, try again")
                .with_code("addon_busy"),
        );
    }
    set_problem(None);
    Ok(Json(view(&node.data_dir)))
}

/// Кодировщик видеокарты, если он здесь работает; иначе процессором.
async fn encoder(program: &Path) -> &'static str {
    static CHOSEN: OnceCell<&'static str> = OnceCell::const_new();
    CHOSEN
        .get_or_init(|| async {
            for name in ["h264_qsv", "h264_nvenc", "h264_amf", "h264_mf"] {
                let test = command(program)
                    .args(["-v", "error", "-f", "lavfi", "-i", "color=s=1280x720:r=25"])
                    .args(["-frames:v", "5", "-pix_fmt", "nv12", "-c:v", name])
                    .args(["-f", "null", "-"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                if matches!(tokio::time::timeout(Duration::from_secs(15), test).await, Ok(Ok(s)) if s.success())
                {
                    return name;
                }
            }
            "libx264"
        })
        .await
}

pub enum Input {
    /// Поток движка на этом компьютере: FFmpeg читает его сам.
    Engine(String),
    /// Поток из интернета: узел читает его сам (с проверкой адресов) и передаёт в FFmpeg.
    Feed(reqwest::Response),
}

/// Преобразованный поток MPEG-TS. FFmpeg закрывается, как только проигрыватель перестал читать.
pub async fn convert(data_dir: &Path, input: Input) -> AppResult<Response> {
    let failed = || AppError::internal("converter");
    if !installed(data_dir) {
        return Err(AppError::conflict("no converter").with_code("converter_missing"));
    }
    let permit = SLOTS.try_acquire().map_err(|_| {
        AppError::conflict("too many conversions at once").with_code("converter_busy")
    })?;
    let program = program(data_dir);
    let video = encoder(&program).await;
    let mut run = command(&program);
    run.args(["-hide_banner", "-loglevel", "error"]);
    match &input {
        Input::Engine(url) => {
            run.args(["-protocol_whitelist", "http,tcp,crypto", "-i", url]);
        }
        Input::Feed(_) => {
            run.args([
                "-protocol_whitelist",
                "pipe",
                "-f",
                "mpegts",
                "-i",
                "pipe:0",
            ]);
        }
    }
    run.args(["-map", "0:v:0", "-map", "0:a:0?"])
        // Чересстрочные кадры собираются в обычные, остальные не трогаются.
        .args(["-vf", "yadif=mode=0:deint=1,format=nv12", "-c:v", video])
        .args([
            "-b:v", "6M", "-maxrate", "8M", "-bufsize", "12M", "-g", "50",
        ]);
    if video == "libx264" {
        run.args(["-preset", "veryfast", "-tune", "zerolatency"]);
    }
    run.args(["-c:a", "aac", "-ac", "2", "-ar", "48000", "-b:a", "160k"])
        .args(["-f", "mpegts", "-flush_packets", "1", "pipe:1"])
        .stdin(match input {
            Input::Feed(_) => Stdio::piped(),
            Input::Engine(_) => Stdio::null(),
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = run.spawn().map_err(|_| failed())?;
    #[cfg(windows)]
    if let Some(handle) = child.raw_handle() {
        crate::engine_addon::tie_to_this_process(handle);
    }
    if let (Input::Feed(mut source), Some(mut pipe)) = (input, child.stdin.take()) {
        // Задача кончается сама: источник замолчал или FFmpeg закрыт.
        tokio::spawn(async move {
            while let Ok(Ok(Some(chunk))) = tokio::time::timeout(STALL, source.chunk()).await {
                if pipe.write_all(&chunk).await.is_err() {
                    break;
                }
            }
        });
    }
    let out = child.stdout.take().ok_or_else(failed)?;
    let body = futures_util::stream::unfold(
        (out, child, permit),
        |(mut out, child, permit)| async move {
            let mut buffer = vec![0u8; 64 * 1024];
            match tokio::time::timeout(STALL, out.read(&mut buffer)).await {
                Ok(Ok(n)) if n > 0 => {
                    buffer.truncate(n);
                    Some((
                        Ok::<Bytes, std::io::Error>(buffer.into()),
                        (out, child, permit),
                    ))
                }
                _ => None,
            }
        },
    );
    Response::builder()
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::CONTENT_TYPE, "video/mp2t")
        .body(Body::from_stream(body))
        .map_err(|_| failed())
}
