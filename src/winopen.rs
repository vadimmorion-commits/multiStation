//! Окна, которые программа открывает по кнопке (папка, диспетчер, «Параметры»).
//!
//! Windows не даёт фоновому процессу вывести окно вперёд: узел работает за окном приложения, и открытое им окно
//! появляется позади или только мигает в панели задач. Поэтому перед запуском процесс получает право переднего плана,
//! а новое окно после появления поднимается (или сворачивается, если человек так выбрал в настройках).

use std::sync::Arc;

use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};

use crate::db::Node;
use crate::error::{AppError, AppResult};

/// "1" — открывать свёрнутыми; нет записи — на экране поверх остальных окон.
pub const SETTING: &str = "open_windows_minimized";

pub fn minimized(node: &Node) -> bool {
    matches!(node.get_setting(SETTING), Ok(Some(v)) if v == "1")
}

/// GET /api/app/window-open
pub async fn get_settings(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(json!({ "supported": cfg!(windows), "minimized": minimized(&node) }))
}

#[derive(serde::Deserialize)]
pub struct ThemeBody {
    dark: bool,
}

/// PUT /api/app/window-theme — светлая или тёмная тема сейчас: такой будет полоса заголовка окна.
pub async fn set_theme(
    State(node): State<Arc<Node>>,
    Json(body): Json<ThemeBody>,
) -> crate::error::AppResult<Json<Value>> {
    crate::desktop::remember_window_theme(&node.data_dir, body.dark)?;
    Ok(Json(json!({ "ok": true })))
}

/// PUT /api/app/window-open `{ "minimized": bool }`
pub async fn set_settings(
    State(node): State<Arc<Node>>,
    Json(body): Json<Value>,
) -> AppResult<Json<Value>> {
    let on = body
        .get("minimized")
        .and_then(Value::as_bool)
        .ok_or_else(|| AppError::bad_request("minimized is required"))?;
    node.set_setting(SETTING, if on { "1" } else { "0" })?;
    Ok(get_settings(State(node)).await)
}

/// Выполняет запуск `launch` и показывает открывшееся окно так, как просит настройка.
pub fn run<T>(minimized: bool, launch: impl FnOnce() -> T) -> T {
    #[cfg(windows)]
    {
        let before = win::windows();
        win::allow_foreground();
        let result = launch();
        std::thread::spawn(move || win::settle(&before, minimized));
        result
    }
    #[cfg(not(windows))]
    {
        let _ = minimized;
        launch()
    }
}

/// Только право переднего плана: для файлов, открываемых своей программой (её окно не сворачивается).
pub fn allow_foreground() {
    #[cfg(windows)]
    win::allow_foreground();
}

#[cfg(windows)]
mod win {
    use std::time::{Duration, Instant};

    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_MOUSE};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, EnumWindows, GetClassNameW, IsIconic, IsWindowVisible,
        SetForegroundWindow, ShowWindow, ASFW_ANY, SW_RESTORE, SW_SHOWMINNOACTIVE,
    };

    /// Окна проводника, консолей управления и «Параметров»: чужое окно, появившееся в эти секунды, не трогаем.
    const CLASSES: [&str; 3] = ["CabinetWClass", "MMCMainFrame", "ApplicationFrameWindow"];

    pub fn allow_foreground() {
        // Пустое движение мыши: процесс, пославший последний ввод, вправе передать передний план.
        // SAFETY: структура из нулей допустима, это движение мыши на 0 точек.
        unsafe {
            let mut input: INPUT = std::mem::zeroed();
            input.r#type = INPUT_MOUSE;
            input.Anonymous.mi.dwFlags =
                windows_sys::Win32::UI::Input::KeyboardAndMouse::MOUSEEVENTF_MOVE;
            SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
            AllowSetForegroundWindow(ASFW_ANY);
        }
    }

    unsafe extern "system" fn visit(hwnd: HWND, param: LPARAM) -> i32 {
        // SAFETY: `param` — указатель на вектор из `windows()`, живой всё время перебора.
        let found = &mut *(param as *mut Vec<isize>);
        let mut class = [0u16; 64];
        let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        let class = String::from_utf16_lossy(&class[..len.max(0) as usize]);
        if IsWindowVisible(hwnd) != 0 && CLASSES.contains(&class.as_str()) {
            found.push(hwnd as isize);
        }
        1
    }

    pub fn windows() -> Vec<isize> {
        let mut found: Vec<isize> = Vec::new();
        // SAFETY: обратный вызов использует вектор только до возврата из EnumWindows.
        unsafe { EnumWindows(Some(visit), &mut found as *mut Vec<isize> as LPARAM) };
        found
    }

    /// Ждёт новое окно и поднимает либо сворачивает его. Уже открытую папку проводник показывает сам.
    pub fn settle(before: &[isize], minimized: bool) {
        let until = Instant::now() + Duration::from_secs(6);
        while Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
            let Some(new) = windows().into_iter().find(|w| !before.contains(w)) else {
                continue;
            };
            // Окно ещё дорисовывается и само меняет своё состояние.
            std::thread::sleep(Duration::from_millis(250));
            let hwnd = new as HWND;
            // SAFETY: дескриптор получен от EnumWindows; для закрытого окна вызовы ничего не делают.
            unsafe {
                if minimized {
                    ShowWindow(hwnd, SW_SHOWMINNOACTIVE);
                } else {
                    if IsIconic(hwnd) != 0 {
                        ShowWindow(hwnd, SW_RESTORE);
                    }
                    allow_foreground();
                    SetForegroundWindow(hwnd);
                }
            }
            return;
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, IsIconic, PostMessageW, WM_CLOSE,
    };

    /// Открывает настоящие окна проводника, поэтому запускается только вручную:
    /// `cargo test --lib winopen -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn a_new_folder_window_comes_to_the_front_or_stays_minimized() {
        for minimized in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let before = super::win::windows();
            super::run(minimized, || {
                std::process::Command::new("explorer")
                    .arg(dir.path())
                    .spawn()
                    .and_then(|mut c| c.wait())
            })
            .unwrap();
            std::thread::sleep(std::time::Duration::from_secs(4));
            let new = super::win::windows()
                .into_iter()
                .find(|w| !before.contains(w))
                .expect("a folder window");
            let hwnd = new as windows_sys::Win32::Foundation::HWND;
            // SAFETY: дескриптор окна, только что открытого этим тестом.
            unsafe {
                let iconic = IsIconic(hwnd) != 0;
                let front = GetForegroundWindow() == hwnd;
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
                println!("minimized={minimized}: iconic={iconic} front={front}");
                assert_eq!(iconic, minimized);
                assert_eq!(front, !minimized);
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
}
