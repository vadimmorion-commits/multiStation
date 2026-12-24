//! Настольная версия: один экземпляр на папку данных, повторное открытие окна ярлыком,
//! установка самой программой (запуск без параметров) и полный выход из приложения.
//!
//! Закрытие окна по умолчанию останавливает узел: настройка `keep_running_on_close` (явный выбор пользователя)
//! оставляет его работать в фоне. Кнопка «Свернуть в трей» оставляет узел в фоне на эту сессию и показывает значок
//! в трее; «Выключить полностью» (в приложении и меню значка) останавливает узел после предупреждения.
//! Ярлык при повторном запуске находит работающий узел по файлу сеанса и просто открывает окно.
//!
//! Правило «фон на эту сессию» (`tray_session`, решение владельца, волна 5, блок 23): узел намеренно работает в фоне,
//! когда виден его значок — после «Свернуть в трей», после «Открыть» / двойного щелчка по значку и после старта без
//! окна (автозапуск, `--no-window`), если значок появился. Тогда крестик окна возвращает узел «в трей». Окно, открытое
//! ярлыком, когда значка нет, закрывается крестиком с полной остановкой узла (если не включена `keep_running_on_close`).
//! Фоновый процесс никогда не бывает невидимым: если значок показать не удалось, узел не прячется — старт без окна
//! открывает окно приложения, а закрытие окна при работе в фоне останавливает узел.
//!
//! Любой выход (кнопки, меню значка, закрытие окна) идёт через [`shutdown_node`]: серверам даётся срок
//! (`server::SHUTDOWN_GRACE`), затем соединения обрываются, помощник «Мой ПК» останавливается, значок убирается
//! после фактической остановки, и процесс завершается (`main`); сторож выхода гарантирует конец процесса.

use crate::error::{AppError, AppResult};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

pub const SESSION_FILE: &str = "ui-session.json";
/// Прежнее имя настройки (до 0.2.10): читается, если новой настройки ещё нет.
pub const BACKGROUND_SETTING: &str = "desktop_background";
/// Закрытие окна оставляет узел работать в фоне. По умолчанию выключено.
pub const KEEP_RUNNING_SETTING: &str = "keep_running_on_close";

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

/// Удаляет файл сеанса, только если его записал этот процесс (`pid`): второй узел на той же папке данных (или
/// перезапуск после обновления, успевший записать свой файл) не теряет свой сеанс из-за выхода старого процесса.
pub fn remove_session(data_dir: &Path) {
    let path = session_path(data_dir);
    if session_owned_by(&path, std::process::id()) {
        let _ = std::fs::remove_file(path);
    }
}

fn session_owned_by(path: &Path, pid: u32) -> bool {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["pid"].as_u64())
        == Some(u64::from(pid))
}

/// Адрес окна работающего узла этой папки данных (с токеном), если узел отвечает.
pub async fn running_url(data_dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(session_path(data_dir)).ok()?;
    let v = serde_json::from_str::<serde_json::Value>(&text).ok()?;
    let (port, token) = (v["port"].as_u64()?, v["token"].as_str()?.to_string());
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(2))
        .build()
        .ok()?;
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
/// Процесс остаётся, пока окно открыто: после закрытия он сообщает узлу, и тот останавливается
/// (только если работа в фоне выключена).
pub async fn reuse_running(data_dir: &Path) -> bool {
    let Some(url) = running_url(data_dir).await else {
        return false;
    };
    let profile = data_dir.join("ui-profile");
    let Some(mut child) = spawn_window(&url, &profile) else {
        return open_in_default_browser(&url);
    };
    let started = std::time::Instant::now();
    let _ = tokio::task::spawn_blocking(move || child.wait()).await;
    if started.elapsed() >= std::time::Duration::from_secs(5) {
        if let Some((base, token)) = url.split_once("/?t=") {
            let _ = reqwest::Client::new()
                .post(format!("{base}/api/app/window-closed"))
                .header("x-dpp-token", token)
                .timeout(std::time::Duration::from_secs(3))
                .send()
                .await;
        }
    }
    true
}

fn find_app_browser() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if cfg!(target_os = "windows") {
        for base in [
            std::env::var("ProgramFiles(x86)").ok(),
            std::env::var("ProgramFiles").ok(),
            std::env::var("LOCALAPPDATA").ok(),
        ]
        .into_iter()
        .flatten()
        {
            for rel in [
                "Microsoft\\Edge\\Application\\msedge.exe",
                "Google\\Chrome\\Application\\chrome.exe",
            ] {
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
        for name in [
            "google-chrome",
            "chromium",
            "chromium-browser",
            "microsoft-edge",
        ] {
            for dir in path_env.split(':') {
                candidates.push(PathBuf::from(dir).join(name));
            }
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// Запускает окно приложения и возвращает процесс браузера (если запустился).
fn spawn_window(url: &str, profile_dir: &Path) -> Option<std::process::Child> {
    let _ = std::fs::create_dir_all(profile_dir);
    if let Some(browser) = find_app_browser() {
        let child = std::process::Command::new(browser)
            .arg(format!("--app={url}"))
            .arg(format!("--user-data-dir={}", profile_dir.display()))
            .arg("--window-size=1280,860")
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            // Окно приложения не должно предлагать перевод страницы, вход в учётную запись и синхронизацию браузера.
            .arg("--disable-sync")
            .arg("--disable-features=Translate,TranslateUI,msImplicitSignin,msEdgeSyncConsent")
            .spawn();
        if let Ok(child) = child {
            return Some(child);
        }
    }
    None
}

fn open_in_default_browser(url: &str) -> bool {
    let opener = if cfg!(target_os = "windows") {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener).arg(url).spawn().is_ok()
}

/// Открывает окно приложения и по его закрытию вызывает `on_close(true)`, если окно прожило не меньше 5 секунд.
/// Быстрый выход процесса (браузер передал адрес уже открытому окну того же профиля) закрытием не считается.
pub fn open_and_watch(
    url: &str,
    profile_dir: &Path,
    on_close: impl FnOnce(bool) + Send + 'static,
) -> bool {
    match spawn_window(url, profile_dir) {
        Some(mut child) => {
            // Builder::spawn: при `panic = "abort"` сбой `thread::spawn` уронил бы весь узел. Без потока окно открыто,
            // но его закрытие не отслеживается (узел остаётся работать, выключается кнопкой).
            let watcher = std::thread::Builder::new()
                .name("ui-window-watch".into())
                .spawn(move || {
                    let started = std::time::Instant::now();
                    let _ = child.wait();
                    on_close(started.elapsed() >= std::time::Duration::from_secs(5));
                });
            if let Err(e) = watcher {
                eprintln!("desktop: закрытие окна не отслеживается: {e}");
            }
            true
        }
        None => open_in_default_browser(url),
    }
}

/// Закрывает все окна приложения (браузер с профилем `ui-profile`): перед перезапуском после обновления,
/// чтобы новое окно не открывалось поверх старого, уже мёртвого.
pub fn close_ui_windows(data_dir: &Path) {
    // Тесты cargo не запускают PowerShell и не трогают браузеры разработчика.
    if crate::tray::disabled_for_tests() {
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let profile = data_dir
            .join("ui-profile")
            .display()
            .to_string()
            .replace('\'', "''");
        let script = format!(
            "Get-CimInstance Win32_Process | Where-Object {{ $_.Name -in 'msedge.exe','chrome.exe' -and $_.CommandLine -like '*{profile}*' }} | ForEach-Object {{ Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }}"
        );
        let _ = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &script,
            ])
            .creation_flags(0x0800_0000)
            .status();
    }
    #[cfg(not(windows))]
    let _ = data_dir;
}

/// Работа в фоне после закрытия окна: по умолчанию выключена — закрытие окна останавливает узел.
/// Явный выбор пользователя (новый или прежний ключ) сохраняется.
pub fn background_enabled(node: &crate::db::Node) -> bool {
    for key in [KEEP_RUNNING_SETTING, BACKGROUND_SETTING] {
        if let Some(v) = node.get_setting(key).ok().flatten() {
            return v == "true";
        }
    }
    false
}

/// Сессионное решение «Свернуть в трей»: узел остаётся в фоне и при закрытии окна до выхода из приложения;
/// постоянная настройка при этом не меняется.
static TRAY_SESSION: AtomicBool = AtomicBool::new(false);

pub fn tray_session() -> bool {
    TRAY_SESSION.load(Ordering::SeqCst)
}

pub fn set_tray_session(on: bool) {
    TRAY_SESSION.store(on, Ordering::SeqCst);
}

/// Остаётся ли узел работать после закрытия окна: по настройке или по сессионному решению «Свернуть в трей».
pub fn should_stay_running(node: &crate::db::Node) -> bool {
    background_enabled(node) || tray_session()
}

/// Сколько `minimize-to-tray` ждёт появления значка, прежде чем спокойно отказать (окно при этом не закрывается).
pub const TRAY_MINIMIZE_WAIT: std::time::Duration = std::time::Duration::from_secs(5);
/// Сколько закрытие окна при работе в фоне ждёт значка; не появился — узел останавливается, а не прячется.
pub const TRAY_CLOSE_WAIT: std::time::Duration = std::time::Duration::from_secs(15);
/// Старт без окна ждёт значка (Explorer после входа в Windows может подняться не сразу); не появился — окно приложения.
pub const TRAY_START_WAIT: std::time::Duration = std::time::Duration::from_secs(70);
/// Сторож выхода: если через столько секунд после запроса остановки процесс ещё жив (что-то зависло), он
/// завершается принудительно (значок перед этим убирается).
pub const EXIT_WATCHDOG: std::time::Duration = std::time::Duration::from_secs(20);

/// Выключает узел полностью: журнал и запрос остановки. Дальше `server::RunningNode::wait` даёт серверам
/// `SHUTDOWN_GRACE`, обрывает оставшиеся соединения, останавливает помощника «Мой ПК», убирает значок (после
/// фактической остановки) и возвращает управление `main`, который завершает процесс. Повторный вызов ничего не делает.
pub fn shutdown_node(node: &std::sync::Arc<crate::db::Node>) {
    #[cfg(target_os = "android")]
    {
        crate::applog::important(node, "info", "app", "Узел выключен пользователем", "");
    }
    #[cfg(not(target_os = "android"))]
    {
        if node.shutdown_requested() {
            return;
        }
        crate::applog::important(node, "info", "app", "Узел выключен пользователем", "");
        node.request_shutdown();
    }
}

/// Сторож выхода (только настоящий процесс узла, `server::run_serve`): после запроса остановки ждёт
/// [`EXIT_WATCHDOG`]; если процесс ещё жив — убирает значок, файл сеанса и завершает процесс. Так зависшая
/// блокирующая задача или соединение не оставят невидимый процесс.
pub fn spawn_exit_watchdog(node: &std::sync::Arc<crate::db::Node>) {
    let node = std::sync::Arc::clone(node);
    let spawned = std::thread::Builder::new()
        .name("exit-watchdog".into())
        .spawn(move || {
            while !node.shutdown_requested() {
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            std::thread::sleep(EXIT_WATCHDOG);
            eprintln!(
                "shutdown: узел не завершился за {} с, выход принудительно",
                EXIT_WATCHDOG.as_secs()
            );
            exit_process(&node.data_dir, 0);
        });
    if let Err(e) = spawned {
        eprintln!("shutdown: сторож выхода не запущен: {e}");
    }
}

/// Последний шаг перед `process::exit`: убрать значок (и дождаться NIM_DELETE, чтобы не остался «призрачный») и свой
/// файл сеанса.
pub fn exit_process(data_dir: &Path, code: i32) -> ! {
    let _ = crate::tray::hide_and_wait(std::time::Duration::from_secs(2));
    remove_session(data_dir);
    use std::io::Write;
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    std::process::exit(code)
}

/// GET /api/app/tray — есть ли значок в трее на этой системе, показан ли он и работает ли узел «в трее» в этой сессии.
pub async fn tray_info(
    axum::extract::State(node): axum::extract::State<std::sync::Arc<crate::db::Node>>,
) -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({
        "supported": crate::tray::supported(),
        "shown": crate::tray::is_shown(),
        "in_tray": tray_session(),
        "keep_running_on_close": background_enabled(&node),
    }))
}

/// POST /api/app/minimize-to-tray — закрыть окно и оставить узел работать со значком в трее (на эту сессию).
/// Окно закрывается только после того, как значок появился; нет значка — 409 `tray_unavailable` со спокойным
/// текстом, окно остаётся открытым, сессионное решение не меняется.
pub async fn minimize_to_tray(
    axum::extract::State(node): axum::extract::State<std::sync::Arc<crate::db::Node>>,
) -> AppResult<axum::Json<serde_json::Value>> {
    if !crate::tray::supported() {
        return Err(AppError::bad_request(
            "tray is supported only on Windows desktop",
        ));
    }
    let n = std::sync::Arc::clone(&node);
    let shown = tokio::task::spawn_blocking(move || crate::tray::ensure(&n, TRAY_MINIMIZE_WAIT))
        .await
        .unwrap_or(Err(crate::tray::TrayError::NotShown));
    if let Err(e) = shown {
        return Err(AppError::conflict(e.message_ru()).with_code("tray_unavailable"));
    }
    set_tray_session(true);
    let dir = node.data_dir.clone();
    let _ = tokio::task::spawn_blocking(move || close_ui_windows(&dir)).await;
    Ok(axum::Json(serde_json::json!({ "ok": true, "tray": true })))
}

/// POST /api/app/shutdown — выключить узел полностью (после предупреждения в приложении или меню значка).
pub async fn shutdown(
    axum::extract::State(node): axum::extract::State<std::sync::Arc<crate::db::Node>>,
) -> axum::Json<serde_json::Value> {
    shutdown_node(&node);
    axum::Json(serde_json::json!({ "ok": true }))
}

/// Окно закрыто: узел останавливается, если не включена работа в фоне и не выбрано «Свернуть в трей». При работе в
/// фоне показывается значок; не появился — узел тоже останавливается (фоновый процесс не бывает невидимым).
/// Возвращает `true`, если останавливается. Блокирующий вызов (ожидание значка до [`TRAY_CLOSE_WAIT`]).
pub fn window_closed_local(node: &std::sync::Arc<crate::db::Node>) -> bool {
    #[cfg(target_os = "android")]
    {
        let _ = node;
        false
    }
    #[cfg(not(target_os = "android"))]
    {
        if should_stay_running(node) {
            match crate::tray::ensure(node, TRAY_CLOSE_WAIT) {
                Ok(()) => return false,
                // Тест cargo: значка нет нарочно, узел не останавливаем.
                Err(crate::tray::TrayError::DisabledInTests) => return false,
                Err(e) => {
                    crate::applog::important(
                        node,
                        "warn",
                        "app",
                        "Окно закрыто, значок в трее не появился: узел остановлен, чтобы не работать невидимо",
                        &format!("{e:?}"),
                    );
                    shutdown_node(node);
                    return true;
                }
            }
        }
        crate::applog::important(
            node,
            "info",
            "app",
            "Окно закрыто, приложение остановлено (работа в фоне выключена)",
            "",
        );
        shutdown_node(node);
        true
    }
}

/// POST /api/app/window-closed — окно, открытое повторным запуском, закрыто.
pub async fn window_closed(
    axum::extract::State(node): axum::extract::State<std::sync::Arc<crate::db::Node>>,
) -> axum::Json<serde_json::Value> {
    let n = std::sync::Arc::clone(&node);
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        let _ = tokio::task::spawn_blocking(move || window_closed_local(&n)).await;
    });
    axum::Json(serde_json::json!({ "background": background_enabled(&node) }))
}

/// Узел запущен без окна (автозапуск, `--no-window`) или окно не открылось: фоновый процесс не бывает невидимым.
/// В отдельном потоке ждёт значок до [`TRAY_START_WAIT`]: появился — узел намеренно работает в фоне
/// (`tray_session = true`, как после «Открыть» из значка); не появился — открывается окно приложения (если
/// `open_window_fallback`). В тестах cargo ничего не делает: ни значка, ни окна.
pub fn keep_visible_in_background(
    node: &std::sync::Arc<crate::db::Node>,
    url: String,
    open_window_fallback: bool,
) {
    if !crate::tray::supported() || crate::tray::disabled_for_tests() {
        return;
    }
    let node = std::sync::Arc::clone(node);
    let open_fallback = |node: std::sync::Arc<crate::db::Node>, url: &str| {
        let profile = node.data_dir.join("ui-profile");
        let watch = std::sync::Arc::clone(&node);
        open_and_watch(url, &profile, move |lived_long| {
            if lived_long {
                window_closed_local(&watch);
            }
        })
    };
    let n = std::sync::Arc::clone(&node);
    let u = url.clone();
    let spawned = std::thread::Builder::new()
        .name("tray-start".into())
        .spawn(move || match crate::tray::ensure(&n, TRAY_START_WAIT) {
            Ok(()) => set_tray_session(true),
            Err(e) => {
                crate::applog::important(
                    &n,
                    "warn",
                    "app",
                    "Значок в трее не появился при запуске без окна",
                    &format!("{e:?}"),
                );
                if open_window_fallback {
                    let _ = open_fallback(n, &u);
                }
            }
        });
    if spawned.is_err() && open_window_fallback {
        let _ = open_fallback(node, &url);
    }
}

fn require_adult(node: &std::sync::Arc<crate::db::Node>) -> AppResult<()> {
    if crate::location::current_role(node) != "adult" {
        return Err(AppError::forbidden(
            "this setting can be changed only by an adult",
        ));
    }
    Ok(())
}

fn keep_running_json(node: &crate::db::Node) -> serde_json::Value {
    let on = background_enabled(node);
    // `background` — прежнее имя поля, оставлено для совместимости.
    serde_json::json!({ "keep_running_on_close": on, "background": on })
}

/// GET /api/app/keep-running и прежний GET /api/app/background — работает ли узел после закрытия окна.
pub async fn background_get(
    axum::extract::State(node): axum::extract::State<std::sync::Arc<crate::db::Node>>,
) -> AppResult<axum::Json<serde_json::Value>> {
    require_adult(&node)?;
    Ok(axum::Json(keep_running_json(&node)))
}

/// POST/PUT /api/app/keep-running {"keep_running_on_close": bool} (прежний вид: PUT /api/app/background {"background": bool}).
pub async fn background_put(
    axum::extract::State(node): axum::extract::State<std::sync::Arc<crate::db::Node>>,
    axum::Json(body): axum::Json<serde_json::Value>,
) -> AppResult<axum::Json<serde_json::Value>> {
    require_adult(&node)?;
    let on = body["keep_running_on_close"]
        .as_bool()
        .or_else(|| body["background"].as_bool())
        .ok_or_else(|| AppError::bad_request("keep_running_on_close must be true or false"))?;
    node.set_setting(KEEP_RUNNING_SETTING, if on { "true" } else { "false" })?;
    Ok(axum::Json(keep_running_json(&node)))
}

/// POST /api/app/quit — полностью остановить узел (кнопка «Выйти из приложения» с подтверждением в интерфейсе).
/// Тот же путь, что «Выключить полностью»: срок серверам, остановка помощника, значок убирается, процесс выходит.
pub async fn quit(
    axum::extract::State(node): axum::extract::State<std::sync::Arc<crate::db::Node>>,
) -> axum::Json<serde_json::Value> {
    crate::applog::important(&node, "info", "app", "Приложение закрыто пользователем", "");
    shutdown_node(&node);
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
    let base =
        std::env::var("LOCALAPPDATA").map_err(|_| AppError::internal("LOCALAPPDATA is not set"))?;
    Ok(PathBuf::from(base).join("MultiStation"))
}

#[cfg_attr(not(windows), allow(dead_code))]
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
        setup_windows()
    }
    #[cfg(not(windows))]
    {
        Err(AppError::bad_request(
            "no command given: run `dpp ui` or `dpp serve`",
        ))
    }
}

#[cfg(windows)]
fn setup_windows() -> AppResult<()> {
    let exe =
        std::env::current_exe().map_err(|e| AppError::internal(format!("current exe: {e}")))?;
    let dest = install_dir()?;
    let dest_exe = dest.join("dpp.exe");
    let launch = |dir: &Path| -> AppResult<()> {
        let mut c = std::process::Command::new(dir.join("dpp.exe"));
        c.arg("ui").current_dir(dir);
        c.spawn()
            .map(|_| ())
            .map_err(|e| AppError::internal(format!("start: {e}")))
    };
    if exe.parent().map(|p| same_path(p, &dest)).unwrap_or(false) {
        return launch(&dest);
    }
    std::fs::create_dir_all(&dest)
        .map_err(|e| AppError::internal(format!("create {}: {e}", dest.display())))?;
    // Предыдущая копия может работать: останавливаем, иначе файл занят.
    // Только копию из папки установки: другие запущенные узлы (например, с другой папкой данных) не трогаем.
    let stop = format!(
        "Get-Process dpp -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -eq '{}' }} | Stop-Process -Force",
        dest_exe.display().to_string().replace('\'', "''")
    );
    let _ = no_window(std::process::Command::new("powershell").args([
        "-NoProfile",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        &stop,
    ]))
    .status();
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
        return Err(AppError::internal(format!(
            "cannot copy the program to {}",
            dest.display()
        )));
    }
    // Подписанный манифест рядом с установщиком подтверждает, что сборка официальная.
    if let Some(src) = exe.parent() {
        for f in [
            crate::release::MANIFEST_FILE,
            crate::release::SIGNATURE_FILE,
        ] {
            let p = src.join(f);
            if p.is_file() {
                let _ = std::fs::copy(&p, dest.join(f));
            }
        }
    }
    let _ = std::fs::write(
        dest.join("uninstall.cmd"),
        include_str!("../installer/uninstall.cmd"),
    );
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
    let _ = no_window(std::process::Command::new("powershell").args([
        "-NoProfile",
        "-ExecutionPolicy",
        "Bypass",
        "-Command",
        &ps,
    ]))
    .status();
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
        let _ = no_window(
            std::process::Command::new("reg")
                .args(["add", key, "/v", name, "/t", "REG_SZ", "/d", &value, "/f"]),
        )
        .status();
    }
    launch(&dest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_file_is_removed_only_by_the_process_that_wrote_it() {
        let dir = tempfile::tempdir().unwrap();
        // Файл другого процесса (второй узел на той же папке или новый процесс после обновления) остаётся.
        let other = serde_json::json!({ "port": 1, "token": "t", "pid": std::process::id().wrapping_add(1) });
        std::fs::write(session_path(dir.path()), other.to_string()).unwrap();
        remove_session(dir.path());
        assert!(
            session_path(dir.path()).exists(),
            "чужой файл сеанса не удаляется"
        );
        // Повреждённый файл тоже не считается своим.
        std::fs::write(session_path(dir.path()), "{").unwrap();
        remove_session(dir.path());
        assert!(session_path(dir.path()).exists());
        // Свой — удаляется.
        write_session(dir.path(), 5, "tok");
        assert!(session_owned_by(
            &session_path(dir.path()),
            std::process::id()
        ));
        remove_session(dir.path());
        assert!(
            !session_path(dir.path()).exists(),
            "свой файл сеанса удалён"
        );
        // Нет файла — ничего не происходит.
        remove_session(dir.path());
    }
}
