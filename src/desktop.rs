//! Настольная версия: один экземпляр на папку данных, повторное открытие окна ярлыком и полный выход из приложения.
//! Установку делает установщик Inno Setup (`installer/multistation.iss`, блок 28), режим установки — `install_mode`.
//!
//! Закрытие окна ни о чём не спрашивает и по умолчанию (Windows) оставляет узел в трее: настройка
//! `keep_running_on_close` (явный выбор пользователя) это выключает; без значка в трее узел останавливается. Кнопка «Свернуть в трей» оставляет узел в фоне на эту сессию и показывает значок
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
/// Закрытие окна оставляет узел работать в фоне. По умолчанию — см. [`background_enabled`].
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

/// Где записано, какая копия программы с окном работает у этого пользователя.
fn running_pointer(local_app_data: &str) -> PathBuf {
    Path::new(local_app_data)
        .join(crate::install_mode::APP_DIR)
        .join("running-ui.txt")
}

pub fn remember_running_ui(data_dir: &Path) {
    let Ok(lad) = std::env::var("LOCALAPPDATA") else {
        return;
    };
    let path = running_pointer(&lad);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, data_dir.to_string_lossy().as_bytes());
}

/// Программа у пользователя одна: если уже работает копия с другой папкой данных (установленная рядом с собранной),
/// открывается её окно, а вторая не запускается и второго значка в трее не появляется.
pub async fn reuse_other_running(own: &Path) -> bool {
    let Ok(lad) = std::env::var("LOCALAPPDATA") else {
        return false;
    };
    let remembered = std::fs::read_to_string(running_pointer(&lad))
        .ok()
        .map(PathBuf::from);
    let installed = crate::install_mode::installed_data_dir_in(&lad);
    for dir in remembered.into_iter().chain([installed]) {
        if dir != own && running_url(&dir).await.is_some() {
            println!(
                "Программа уже запущена (папка данных {}): открываю её окно. Чтобы запустить другую копию, сначала выключите эту.",
                dir.display()
            );
            return reuse_running(&dir).await;
        }
    }
    false
}

/// Разрешённые разделы для ярлыков и `dpp ui --open`: только этот список, остальное игнорируется.
pub fn clean_open_section(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "photos" => Some("photos"),
        "videos" => Some("videos"),
        "chats" => Some("chats"),
        _ => None,
    }
}

/// Просит уже работающий узел этой папки данных открыть раздел (`dpp ui --open …` при запущенной программе).
pub async fn notify_running_section(data_dir: &Path, section: &str) -> bool {
    let Some(section) = clean_open_section(section) else {
        return false;
    };
    let Some(url) = running_url(data_dir).await else {
        return false;
    };
    let Some((base, token)) = url.split_once("/?t=") else {
        return false;
    };
    let Ok(client) = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(2))
        .build()
    else {
        return false;
    };
    client
        .post(format!("{base}/api/app/open-section"))
        .header("x-dpp-token", token)
        .json(&serde_json::json!({ "section": section }))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

/// Если в этой папке данных уже работает узел, открывает его окно и возвращает `true`.
/// Процесс остаётся, пока окно открыто: после закрытия он сообщает узлу, и тот останавливается
/// (только если работа в фоне выключена).
pub async fn reuse_running(data_dir: &Path) -> bool {
    let Some(url) = running_url(data_dir).await else {
        return false;
    };
    let profile = data_dir.join("ui-profile");
    if focus_existing_window(&profile) {
        return true;
    }
    let Some(child) = spawn_window(&url, &profile) else {
        return open_in_default_browser(&url);
    };
    #[cfg(windows)]
    brand_window(&profile);
    let closed =
        tokio::task::spawn_blocking(move || wait_window_closed(Some(child), &profile)).await;
    if closed.unwrap_or(false) {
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

/// Процесс Edge/Chrome с этим профилем окна. Браузер держит скрытое окно `Chrome_MessageWindow`, заголовок
/// которого — полный путь папки профиля.
#[cfg(windows)]
fn profile_browser_pid(profile_dir: &Path) -> Option<u32> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GetWindowThreadProcessId, HWND_MESSAGE,
    };

    let class: Vec<u16> = "Chrome_MessageWindow\0".encode_utf16().collect();
    let title: Vec<u16> = profile_dir
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    // SAFETY: строки завершены нулём и живут до конца вызовов.
    unsafe {
        let owner = FindWindowExW(
            HWND_MESSAGE,
            std::ptr::null_mut(),
            class.as_ptr(),
            title.as_ptr(),
        );
        if owner.is_null() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(owner, &mut pid);
        (pid != 0).then_some(pid)
    }
}

/// Окно программы среди окон процесса браузера `pid`.
#[cfg(windows)]
fn find_app_window(pid: u32) -> Option<windows_sys::Win32::Foundation::HWND> {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    };

    struct Search {
        pid: u32,
        found: HWND,
    }
    unsafe extern "system" fn visit(hwnd: HWND, param: LPARAM) -> i32 {
        // SAFETY: `param` — указатель на `Search` из вызывающей функции, живой всё время перебора.
        let search = &mut *(param as *mut Search);
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let mut title = [0u16; 64];
        let len = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32).max(0) as usize;
        if pid == search.pid
            && IsWindowVisible(hwnd) != 0
            && String::from_utf16_lossy(&title[..len]).starts_with("MultiStation")
        {
            search.found = hwnd;
            return 0;
        }
        1
    }

    let mut search = Search {
        pid,
        found: std::ptr::null_mut(),
    };
    // SAFETY: `search` живёт дольше перебора.
    unsafe { EnumWindows(Some(visit), &mut search as *mut Search as LPARAM) };
    (!search.found.is_null()).then_some(search.found)
}

/// Уже открытое окно программы выводит вперёд вместо второго такого же.
#[cfg(windows)]
fn focus_existing_window(profile_dir: &Path) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    let Some(window) = profile_browser_pid(profile_dir).and_then(find_app_window) else {
        return false;
    };
    // SAFETY: дескриптор окна только передаётся обратно в WinAPI.
    unsafe {
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        }
        SetForegroundWindow(window);
    }
    brand_window(profile_dir);
    true
}

/// Ставит окну крупный значок программы: браузер берёт значок сайта 16–32 точки, и на панели задач он мылится.
/// Окно появляется не сразу, а браузер может вернуть свой значок после загрузки страницы — поэтому несколько попыток.
#[cfg(windows)]
fn brand_window(profile_dir: &Path) {
    use windows_sys::Win32::UI::HiDpi::{
        GetDpiForWindow, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateIconFromResourceEx, SendMessageTimeoutW, ICON_BIG, ICON_SMALL, SMTO_ABORTIFHUNG,
        WM_GETICON, WM_SETICON,
    };

    fn icon(px: u32) -> usize {
        const ICO: &[u8] = include_bytes!("../icons/multistation.ico");
        // SAFETY: данные значка живут всё время работы программы; длина передаётся вместе с указателем.
        crate::tray::ico_image(ICO, px).map_or(0, |image| unsafe {
            CreateIconFromResourceEx(
                image.as_ptr(),
                image.len() as u32,
                1,
                0x0003_0000,
                px as i32,
                px as i32,
                0,
            ) as usize
        })
    }
    let profile = profile_dir.to_path_buf();
    // Без потока остаётся значок браузера — не повод падать.
    let _ = std::thread::Builder::new()
        .name("ui-window-icon".into())
        .spawn(move || {
            // Настоящие точки экрана, а не растянутые Windows: по ним считается размер окна.
            // SAFETY: меняет только режим масштаба этого потока.
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
            // Значки ровно под масштаб экрана: растянутый или ужатый Windows значок на панели задач мылится.
            let mut icons: Option<(u32, usize, usize)> = None;
            let mut seen = false;
            for attempt in 0u32.. {
                // Первые 20 секунд часто, дальше редко: браузер возвращает свой значок после перезагрузки страницы.
                std::thread::sleep(std::time::Duration::from_millis(if attempt < 40 {
                    500
                } else {
                    1000
                }));
                let Some(window) = profile_browser_pid(&profile).and_then(find_app_window) else {
                    if attempt < 40 {
                        continue;
                    }
                    break;
                };
                // SAFETY: функция только читает масштаб окна.
                let dpi = unsafe { GetDpiForWindow(window) }.max(96);
                // Первые секунды окно ещё встаёт на место.
                if attempt >= 6 {
                    remember_window(window, dpi, &profile);
                }
                if icons.is_none_or(|(have, _, _)| have != dpi) {
                    // Панель задач рисует значок в 24 точки, заголовок окна — в 16 (при масштабе 100 %).
                    icons = Some((dpi, icon(24 * dpi / 96), icon(16 * dpi / 96)));
                    seen = false;
                }
                let Some((_, big, small)) = icons else {
                    continue;
                };
                for (kind, handle) in [(ICON_BIG, big), (ICON_SMALL, small)] {
                    if handle == 0 {
                        continue;
                    }
                    // Уже стоит наш значок — не трогаем, чтобы панель задач не перерисовывалась.
                    let mut current = 0usize;
                    // SAFETY: значок живёт до конца процесса; сообщения с ограничением по времени не зависнут.
                    unsafe {
                        if seen {
                            SendMessageTimeoutW(
                                window,
                                WM_GETICON,
                                kind as usize,
                                0,
                                SMTO_ABORTIFHUNG,
                                500,
                                &mut current,
                            );
                        }
                        if current != handle {
                            SendMessageTimeoutW(
                                window,
                                WM_SETICON,
                                kind as usize,
                                handle as isize,
                                SMTO_ABORTIFHUNG,
                                500,
                                std::ptr::null_mut(),
                            );
                        }
                    }
                }
                seen = true;
            }
        });
}

#[cfg(not(windows))]
fn focus_existing_window(_profile_dir: &Path) -> bool {
    false
}

/// Где запоминается размер окна: браузер для окна приложения (`--app`) его сам не восстанавливает.
const WINDOW_STATE: &str = "window-state.txt";

/// Ключи браузера по запомненному: «x y ширина высота» — обычное окно, иначе (первый запуск, «max») — на весь экран.
fn window_args(state: &str) -> Vec<String> {
    let numbers: Vec<i32> = state
        .split_whitespace()
        .filter_map(|n| n.parse().ok())
        .collect();
    match numbers[..] {
        [x, y, width, height] if width >= 400 && height >= 300 => vec![
            format!("--window-position={x},{y}"),
            format!("--window-size={width},{height}"),
        ],
        _ => vec!["--start-maximized".into()],
    }
}

/// Запоминает размер окна, пока оно открыто. Свёрнутое окно прежнюю запись не меняет.
#[cfg(windows)]
fn remember_window(window: windows_sys::Win32::Foundation::HWND, dpi: u32, profile_dir: &Path) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsIconic, IsZoomed};

    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: функции только читают состояние окна; `rect` живёт до конца вызова.
    let state = unsafe {
        if IsIconic(window) != 0 {
            return;
        }
        if IsZoomed(window) != 0 {
            "max".to_string()
        } else if GetWindowRect(window, &mut rect) != 0 {
            // Ключи браузера задаются в точках без учёта масштаба экрана.
            let points = |px: i32| px * 96 / dpi as i32;
            format!(
                "{} {} {} {}",
                points(rect.left),
                points(rect.top),
                points(rect.right - rect.left),
                points(rect.bottom - rect.top)
            )
        } else {
            return;
        }
    };
    let file = profile_dir.join(WINDOW_STATE);
    if std::fs::read_to_string(&file).ok().as_deref() != Some(state.as_str()) {
        let _ = std::fs::write(file, state);
    }
}

/// Какой полосу заголовка сделать при следующем открытии окна: «light» или «dark» (пишет интерфейс по своей теме).
const WINDOW_THEME: &str = "window-theme";

/// Запоминает вид темы для заголовка окна. Открытое окно не меняется: браузер читает настройку при запуске.
pub fn remember_window_theme(data_dir: &Path, dark: bool) -> std::io::Result<()> {
    let profile = data_dir.join("ui-profile");
    std::fs::create_dir_all(&profile)?;
    std::fs::write(
        profile.join(WINDOW_THEME),
        if dark { "dark" } else { "light" },
    )
}

/// Заголовок окна рисует сам браузер и по умолчанию берёт цвет Windows. Тема задаётся в настройках нашего профиля,
/// пока браузер с ним не запущен. Нечитаемые настройки не трогаем.
fn apply_window_theme(profile_dir: &Path) {
    let scheme = match std::fs::read_to_string(profile_dir.join(WINDOW_THEME)).as_deref() {
        Ok("light") => 1,
        Ok("dark") => 2,
        _ => return,
    };
    let folder = profile_dir.join("Default");
    let file = folder.join("Preferences");
    let mut prefs: serde_json::Value = match std::fs::read(&file) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(value) => value,
            Err(_) => return,
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
        Err(_) => return,
    };
    let Some(theme) = prefs
        .as_object_mut()
        .map(|all| {
            all.entry("browser")
                .or_insert_with(|| serde_json::json!({}))
        })
        .and_then(|browser| browser.as_object_mut())
        .map(|browser| {
            browser
                .entry("theme")
                .or_insert_with(|| serde_json::json!({}))
        })
        .and_then(|theme| theme.as_object_mut())
    else {
        return;
    };
    theme.insert("color_scheme".into(), scheme.into());
    theme.insert("color_scheme2".into(), scheme.into());
    if std::fs::create_dir_all(&folder).is_ok() {
        let _ = std::fs::write(file, prefs.to_string());
    }
}

/// Запускает окно приложения и возвращает процесс браузера (если запустился).
fn spawn_window(url: &str, profile_dir: &Path) -> Option<std::process::Child> {
    let _ = std::fs::create_dir_all(profile_dir);
    apply_window_theme(profile_dir);
    if let Some(browser) = find_app_browser() {
        let child = std::process::Command::new(browser)
            .arg(format!("--app={url}"))
            .arg(format!("--user-data-dir={}", profile_dir.display()))
            .args(window_args(
                &std::fs::read_to_string(profile_dir.join(WINDOW_STATE)).unwrap_or_default(),
            ))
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

/// Окно стороннего портала (кинотеатр): отдельный профиль браузера, без токена и доступа к узлу.
/// `false` — подходящего браузера нет, адрес открывает сам интерфейс.
pub fn open_portal_window(url: &str, profile_dir: &Path) -> bool {
    !cfg!(test) && spawn_window(url, profile_dir).is_some()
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

/// Следит за окном по опросам раз в секунду: процесс браузера для этого не годится — он может передать адрес другому
/// процессу и сразу выйти, а окно прежнего запуска открыто вообще без нашего процесса.
#[derive(Default)]
#[cfg_attr(not(windows), allow(dead_code))]
struct CloseTracker {
    seen: bool,
    missed: u32,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl CloseTracker {
    /// `None` — окно ещё открыто или ждём его появления. `Some(true)` — окно было и закрыто, сколько бы оно ни
    /// прожило: иначе быстрый крестик оставлял узел работать невидимо. `Some(false)` — окно не появилось за минуту.
    fn poll(&mut self, open: bool) -> Option<bool> {
        if open {
            self.seen = true;
            self.missed = 0;
            return None;
        }
        self.missed += 1;
        if !self.seen {
            (self.missed >= 60).then_some(false)
        } else {
            (self.missed >= 2).then_some(true)
        }
    }
}

/// Ждёт закрытия окна программы; см. [`CloseTracker::poll`]. Блокирующий вызов.
#[cfg(windows)]
fn wait_window_closed(_child: Option<std::process::Child>, profile_dir: &Path) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;

    let mut tracker = CloseTracker::default();
    let mut known = None;
    loop {
        // Найденное окно держим по дескриптору: пока страница перезагружается, заголовок у него может быть другим.
        // SAFETY: функция только проверяет, существует ли окно.
        if known.is_none_or(|window| unsafe { IsWindow(window) } == 0) {
            known = profile_browser_pid(profile_dir).and_then(find_app_window);
        }
        if let Some(lived_long) = tracker.poll(known.is_some()) {
            return lived_long;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

#[cfg(not(windows))]
fn wait_window_closed(child: Option<std::process::Child>, _profile_dir: &Path) -> bool {
    let Some(mut child) = child else {
        return false;
    };
    let started = std::time::Instant::now();
    let _ = child.wait();
    started.elapsed() >= std::time::Duration::from_secs(5)
}

/// Открывает окно приложения и по его закрытию вызывает `on_close(true)`, если окно прожило не меньше 5 секунд.
/// Уже открытое окно (осталось от прежнего запуска) выводится вперёд, и за ним следят так же.
pub fn open_and_watch(
    url: &str,
    profile_dir: &Path,
    on_close: impl FnOnce(bool) + Send + 'static,
) -> bool {
    let child = if focus_existing_window(profile_dir) {
        None
    } else {
        let Some(child) = spawn_window(url, profile_dir) else {
            return false;
        };
        #[cfg(windows)]
        brand_window(profile_dir);
        Some(child)
    };
    let profile = profile_dir.to_path_buf();
    // Builder::spawn: при `panic = "abort"` сбой `thread::spawn` уронил бы весь узел. Без потока окно открыто,
    // но его закрытие не отслеживается (узел остаётся работать, выключается кнопкой).
    let watcher = std::thread::Builder::new()
        .name("ui-window-watch".into())
        .spawn(move || on_close(wait_window_closed(child, &profile)));
    if let Err(e) = watcher {
        eprintln!("desktop: закрытие окна не отслеживается: {e}");
    }
    true
}

/// Закрывает все окна приложения (процесс браузера с профилем `ui-profile`): при сворачивании в трей, выходе и
/// перед перезапуском после обновления. Напрямую через WinAPI: запуск PowerShell для этого занимал 2–3 секунды.
pub fn close_ui_windows(data_dir: &Path) {
    // Тесты cargo не трогают браузеры разработчика.
    if crate::tray::disabled_for_tests() {
        return;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
            PROCESS_TERMINATE,
        };

        let Some(pid) = profile_browser_pid(&data_dir.join("ui-profile")) else {
            return;
        };
        // SAFETY: дескриптор проверяется на ноль и закрывается здесь же.
        unsafe {
            let process = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, pid);
            if process.is_null() {
                return;
            }
            TerminateProcess(process, 0);
            WaitForSingleObject(process, 2000);
            CloseHandle(process);
        }
    }
    #[cfg(not(windows))]
    let _ = data_dir;
}

/// Работа в фоне после закрытия окна: по умолчанию включена там, где есть значок в трее (Windows); без значка
/// (Linux, macOS) выключена, чтобы узел не остался невидимым. Явный выбор пользователя (новый или прежний ключ)
/// сохраняется.
pub fn background_enabled(node: &crate::db::Node) -> bool {
    for key in [KEEP_RUNNING_SETTING, BACKGROUND_SETTING] {
        if let Some(v) = node.get_setting(key).ok().flatten() {
            return v == "true";
        }
    }
    crate::tray::supported()
}

/// Показано ли уже «Программа осталась в трее».
const TRAY_HINT_SETTING: &str = "tray_hint_shown";

/// Один раз за всё время: объяснить, куда делась программа после крестика.
fn tray_hint_once(node: &crate::db::Node) {
    if node.get_setting(TRAY_HINT_SETTING).ok().flatten().is_none()
        && crate::tray::show_left_running_hint()
    {
        let _ = node.set_setting(TRAY_HINT_SETTING, "true");
    }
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
                Ok(()) => {
                    tray_hint_once(node);
                    return false;
                }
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

/// Значок в трее с самого запуска, пока открыто окно: работающий узел виден всегда, даже если закрытие окна не
/// замечено. Решение «остаться в фоне или выключиться» по крестику этим не меняется.
pub fn show_tray_icon(node: &std::sync::Arc<crate::db::Node>) {
    if !crate::tray::supported() || crate::tray::disabled_for_tests() {
        return;
    }
    let node = std::sync::Arc::clone(node);
    let spawned = std::thread::Builder::new()
        .name("tray-icon-start".into())
        .spawn(move || {
            if let Err(e) = crate::tray::ensure(&node, TRAY_START_WAIT) {
                eprintln!("desktop: значок в трее не показан: {e:?}");
            }
        });
    if let Err(e) = spawned {
        eprintln!("desktop: значок в трее не показан: {e}");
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

/// POST /api/app/desktop-shortcuts — ярлыки «Фото», «Видео», «Чаты» на рабочем столе (только Windows).
pub async fn desktop_shortcuts(
    axum::extract::State(node): axum::extract::State<std::sync::Arc<crate::db::Node>>,
) -> AppResult<axum::Json<serde_json::Value>> {
    require_adult(&node)?;
    let args = shortcut_args(&node);
    let created = tokio::task::spawn_blocking(move || create_desktop_shortcuts(&args))
        .await
        .map_err(|e| AppError::internal(format!("desktop shortcuts: {e}")))??;
    Ok(axum::Json(created))
}

/// Общие параметры ярлыков: та же папка данных и те же порты, что у работающей программы, — иначе ярлык
/// открыл бы другую, пустую программу.
fn shortcut_args(node: &crate::db::Node) -> String {
    let dir = std::path::absolute(&node.data_dir).unwrap_or_else(|_| node.data_dir.clone());
    let mut args = format!("--data-dir \"{}\"", dir.display());
    if node.local_port != 0 {
        args.push_str(&format!(" --port {}", node.local_port));
    }
    if node.peer_port != 0 {
        args.push_str(&format!(" --peer-port {}", node.peer_port));
    }
    args
}

/// Кладёт значки ярлыков в постоянную папку профиля; не вышло — у ярлыка будет значок программы.
#[cfg(windows)]
fn shortcut_icons(exe: &str) -> [String; 3] {
    let icons: [(&str, &[u8]); 3] = [
        (
            "shortcut-photos.ico",
            include_bytes!("../icons/shortcut-photos.ico"),
        ),
        (
            "shortcut-videos.ico",
            include_bytes!("../icons/shortcut-videos.ico"),
        ),
        (
            "shortcut-chats.ico",
            include_bytes!("../icons/shortcut-chats.ico"),
        ),
    ];
    let dir = std::env::var_os("LOCALAPPDATA").map(|v| {
        std::path::PathBuf::from(v)
            .join("MultiStation")
            .join("icons")
    });
    icons.map(|(name, bytes)| {
        dir.as_ref()
            .and_then(|d| {
                std::fs::create_dir_all(d).ok()?;
                let path = d.join(name);
                std::fs::write(&path, bytes).ok()?;
                Some(format!("{},0", path.to_string_lossy()))
            })
            .unwrap_or_else(|| format!("{exe},0"))
    })
}

/// Создаёт на рабочем столе три ярлыка: они запускают программу с `ui --open photos|videos|chats`.
#[cfg(windows)]
pub fn create_desktop_shortcuts(args: &str) -> AppResult<serde_json::Value> {
    let exe = std::env::current_exe()
        .map_err(|e| AppError::internal(format!("cannot find the program file: {e}")))?;
    let exe_text = exe.to_string_lossy().to_string();
    let escape = |v: &str| v.replace('\'', "''");
    let exe_q = escape(&exe_text);
    let [photos_icon, videos_icon, chats_icon] = shortcut_icons(&exe_text).map(|v| escape(&v));
    let script = format!(
        "$ErrorActionPreference='Stop'; $ws = New-Object -ComObject WScript.Shell; \
         $desktop = [Environment]::GetFolderPath('Desktop'); \
         $items = @(@{{n='MultiStation — Фото.lnk'; a='ui --open photos {args_q}'; d='MultiStation: Фото'; i='{photos_icon}'}}, \
                    @{{n='MultiStation — Видео.lnk'; a='ui --open videos {args_q}'; d='MultiStation: Видео'; i='{videos_icon}'}}, \
                    @{{n='MultiStation — Чаты.lnk'; a='ui --open chats {args_q}'; d='MultiStation: Чаты'; i='{chats_icon}'}}); \
         foreach ($it in $items) {{ $sc = $ws.CreateShortcut((Join-Path $desktop $it.n)); \
           $sc.TargetPath='{exe_q}'; $sc.Arguments=$it.a; \
           $sc.WorkingDirectory=(Split-Path -Parent '{exe_q}'); \
           $sc.IconLocation=$it.i; $sc.Description=$it.d; $sc.Save() }}; Write-Output $desktop",
        exe_q = exe_q,
        args_q = escape(args)
    );
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|e| AppError::internal(format!("cannot start PowerShell: {e}")))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(AppError::internal(format!(
            "desktop shortcuts were not created: {err}"
        )));
    }
    let desktop = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok(serde_json::json!({
        "created": ["MultiStation — Фото.lnk", "MultiStation — Видео.lnk", "MultiStation — Чаты.lnk"],
        "desktop": desktop,
    }))
}

#[cfg(not(windows))]
pub fn create_desktop_shortcuts(_args: &str) -> AppResult<serde_json::Value> {
    Err(AppError::bad_request(
        "desktop shortcuts are available on Windows only",
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn closing_any_seen_window_is_reported() {
        let run = |open: usize| {
            let mut t = super::CloseTracker::default();
            for _ in 0..open {
                assert_eq!(t.poll(true), None);
            }
            (1..100).find_map(|n| t.poll(false).map(|r| (n, r)))
        };
        assert_eq!(run(0), Some((60, false)));
        assert_eq!(run(1), Some((2, true)));
        assert_eq!(run(5), Some((2, true)));
    }

    #[test]
    fn window_title_bar_follows_the_saved_theme() {
        let data = tempfile::tempdir().unwrap();
        let profile = data.path().join("ui-profile");
        let prefs = profile.join("Default").join("Preferences");
        super::remember_window_theme(data.path(), false).unwrap();
        super::apply_window_theme(&profile);
        let read = || -> serde_json::Value {
            serde_json::from_slice(&std::fs::read(&prefs).unwrap()).unwrap()
        };
        assert_eq!(read()["browser"]["theme"]["color_scheme2"], 1);
        std::fs::write(&prefs, r#"{"browser":{"kept":true}}"#).unwrap();
        super::remember_window_theme(data.path(), true).unwrap();
        super::apply_window_theme(&profile);
        assert_eq!(read()["browser"]["theme"]["color_scheme"], 2);
        assert_eq!(read()["browser"]["kept"], true);
    }

    #[test]
    fn window_opens_maximized_until_a_size_is_remembered() {
        for state in ["", "max", "1 2 3", "0 0 100 50"] {
            assert_eq!(super::window_args(state), ["--start-maximized"]);
        }
        assert_eq!(
            super::window_args("-8 20 1000 700"),
            ["--window-position=-8,20", "--window-size=1000,700"]
        );
    }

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

    #[test]
    fn open_section_accepts_only_known_values() {
        assert_eq!(clean_open_section("photos"), Some("photos"));
        assert_eq!(clean_open_section(" Videos "), Some("videos"));
        assert_eq!(clean_open_section("chats"), Some("chats"));
        for bad in ["", "settings", "photos;calc", "../chats", "unknown"] {
            assert_eq!(clean_open_section(bad), None, "{bad}");
        }
    }
}
