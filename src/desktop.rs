//! Настольная версия: один экземпляр на папку данных, повторное открытие окна ярлыком,
//! установка самой программой (запуск без параметров) и полный выход из приложения.
//!
//! Закрытие окна не останавливает узел: он продолжает работать в фоне (синхронизация семьи,
//! контакты, раздача обновлений). Ярлык при повторном запуске находит работающий узел по файлу
//! сеанса и просто открывает окно; полностью выйти можно кнопкой «Выйти из приложения».

use crate::error::{AppError, AppResult};
use std::path::{Path, PathBuf};

pub const SESSION_FILE: &str = "ui-session.json";

fn session_path(data_dir: &Path) -> PathBuf {
    data_dir.join(SESSION_FILE)
}

/// Запоминает порт и токен работающего узла, чтобы повторный запуск мог открыть окно.
/// Файл лежит в папке данных пользователя (там же, где ключи и база).
pub fn write_session(data_dir: &Path, port: u16, token: &str) {
    let body = serde_json::json!({ "port": port, "token": token, "pid": std::process::id() });
    let _ = std::fs::create_dir_all(data_dir);
    let _ = std::fs::write(session_path(data_dir), body.to_string());
}

pub fn remove_session(data_dir: &Path) {
    let _ = std::fs::remove_file(session_path(data_dir));
}

/// Адрес окна работающего узла этой папки данных (с токеном), если узел отвечает.
pub async fn running_url(data_dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(session_path(data_dir)).ok()?;
    let v = serde_json::from_str::<serde_json::Value>(&text).ok()?;
    let (port, token) = (v["port"].as_u64()?, v["token"].as_str()?.to_string());
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(2)).build().ok()?;
    let alive = client
        .get(format!("http://127.0.0.1:{port}/api/release/status"))
        .header("x-dpp-token", &token)
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false);
    alive.then(|| format!("http://127.0.0.1:{port}/?t={token}"))
}

/// Если в этой папке данных уже работает узел, открывает его окно и возвращает `true`.
pub async fn reuse_running(data_dir: &Path) -> bool {
    match running_url(data_dir).await {
        Some(url) => open_app_window(&url, &data_dir.join("ui-profile")),
        None => false,
    }
}

fn find_app_browser() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "windows") {
        for base in [std::env::var("ProgramFiles(x86)").ok(), std::env::var("ProgramFiles").ok(), std::env::var("LOCALAPPDATA").ok()]
            .into_iter()
            .flatten()
        {
            for rel in ["Microsoft\\Edge\\Application\\msedge.exe", "Google\\Chrome\\Application\\chrome.exe"] {
                candidates.push(PathBuf::from(&base).join(rel));
            }
        }
    } else if cfg!(target_os = "macos") {
        for p in [
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
        ] {
            candidates.push(PathBuf::from(p));
        }
    } else if let Ok(path_env) = std::env::var("PATH") {
        for name in ["google-chrome", "chromium", "chromium-browser", "microsoft-edge"] {
            for dir in path_env.split(':') {
                candidates.push(PathBuf::from(dir).join(name));
            }
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// Открывает адрес в окне приложения (Edge/Chrome в режиме `--app`), иначе в браузере по умолчанию.
pub fn open_app_window(url: &str, profile_dir: &Path) -> bool {
    let _ = std::fs::create_dir_all(profile_dir);
    if let Some(browser) = find_app_browser() {
        let child = std::process::Command::new(browser)
            .arg(format!("--app={url}"))
            .arg(format!("--user-data-dir={}", profile_dir.display()))
            .arg("--window-size=1280,860")
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .spawn();
        if let Ok(mut child) = child {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            return true;
        }
    }
    let opener = if cfg!(target_os = "windows") {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener).arg(url).spawn().is_ok()
}

/// POST /api/app/quit — полностью остановить узел (кнопка «Выйти из приложения» с подтверждением в интерфейсе).
pub async fn quit(axum::extract::State(node): axum::extract::State<std::sync::Arc<crate::db::Node>>) -> axum::Json<serde_json::Value> {
    crate::applog::important(&node, "info", "app", "Приложение закрыто пользователем", "");
    let dir = node.data_dir.clone();
    #[cfg(not(target_os = "android"))]
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
        remove_session(&dir);
        std::process::exit(0);
    });
    #[cfg(target_os = "android")]
    let _ = dir;
    axum::Json(serde_json::json!({ "ok": true }))
}

// ---------- Установка самой программой (запуск без параметров) ----------

#[cfg(windows)]
fn no_window(cmd: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000)
}

#[cfg(windows)]
fn install_dir() -> AppResult<PathBuf> {
    let base = std::env::var("LOCALAPPDATA").map_err(|_| AppError::internal("LOCALAPPDATA is not set"))?;
    Ok(PathBuf::from(base).join("MultiStation"))
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// Запуск без параметров. Из любой другой папки устанавливает программу в
/// `%LOCALAPPDATA%\MultiStation` (ярлыки, запись в «Приложения»), из папки установки открывает окно.
pub fn default_launch() -> AppResult<()> {
    #[cfg(windows)]
    {
        return setup_windows();
    }
    #[cfg(not(windows))]
    {
        Err(AppError::bad_request("no command given: run `dpp ui` or `dpp serve`"))
    }
}

#[cfg(windows)]
fn setup_windows() -> AppResult<()> {
    let exe = std::env::current_exe().map_err(|e| AppError::internal(format!("current exe: {e}")))?;
    let dest = install_dir()?;
    let dest_exe = dest.join("dpp.exe");
    let launch = |dir: &Path| -> AppResult<()> {
        let mut c = std::process::Command::new(dir.join("dpp.exe"));
        c.arg("ui").current_dir(dir);
        c.spawn().map(|_| ()).map_err(|e| AppError::internal(format!("start: {e}")))
    };
    if exe.parent().map(|p| same_path(p, &dest)).unwrap_or(false) {
        return launch(&dest);
    }
    std::fs::create_dir_all(&dest).map_err(|e| AppError::internal(format!("create {}: {e}", dest.display())))?;
    // Предыдущая копия может работать: останавливаем, иначе файл занят.
    // Только копию из папки установки: другие запущенные узлы (например, с другой папкой данных) не трогаем.
    let stop = format!(
        "Get-Process dpp -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -eq '{}' }} | Stop-Process -Force",
        dest_exe.display().to_string().replace('\'', "''")
    );
    let _ = no_window(std::process::Command::new("powershell").args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &stop])).status();
    std::thread::sleep(std::time::Duration::from_millis(700));
    let mut copied = false;
    for _ in 0..10 {
        if std::fs::copy(&exe, &dest_exe).is_ok() {
            copied = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    if !copied {
        return Err(AppError::internal(format!("cannot copy the program to {}", dest.display())));
    }
    // Подписанный манифест рядом с установщиком подтверждает, что сборка официальная.
    if let Some(src) = exe.parent() {
        for f in [crate::release::MANIFEST_FILE, crate::release::SIGNATURE_FILE] {
            let p = src.join(f);
            if p.is_file() {
                let _ = std::fs::copy(&p, dest.join(f));
            }
        }
    }
    let _ = std::fs::write(dest.join("uninstall.cmd"), include_str!("../installer/uninstall.cmd"));
    let d = dest.display().to_string().replace('\'', "''");
    let ps = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $make = {{ param($path) $l = $ws.CreateShortcut($path); $l.TargetPath = '{d}\\dpp.exe'; $l.Arguments = 'ui'; \
           $l.WorkingDirectory = '{d}'; $l.IconLocation = '{d}\\dpp.exe,0'; $l.Description = 'MultiStation'; $l.Save() }}; \
         & $make ([Environment]::GetFolderPath('Desktop') + '\\MultiStation.lnk'); \
         $start = [Environment]::GetFolderPath('Programs') + '\\MultiStation'; \
         New-Item -ItemType Directory -Force -Path $start | Out-Null; \
         & $make ($start + '\\MultiStation.lnk')"
    );
    let _ = no_window(std::process::Command::new("powershell").args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &ps])).status();
    let key = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\MultiStation";
    let uninstall = format!("\"{}\\uninstall.cmd\"", dest.display());
    for (name, value) in [
        ("DisplayName", "MultiStation".to_string()),
        ("DisplayVersion", env!("CARGO_PKG_VERSION").to_string()),
        ("Publisher", "MultiStation".to_string()),
        ("InstallLocation", dest.display().to_string()),
        ("DisplayIcon", format!("{}\\dpp.exe,0", dest.display())),
        ("UninstallString", uninstall),
    ] {
        let _ = no_window(std::process::Command::new("reg").args(["add", key, "/v", name, "/t", "REG_SZ", "/d", &value, "/f"])).status();
    }
    launch(&dest)
}
