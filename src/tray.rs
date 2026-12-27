//! Значок узла в области уведомлений Windows (Shell_NotifyIcon): меню «Открыть» / «Выключить полностью»,
//! двойной щелчок открывает окно приложения. На других системах значка нет, функции — заглушки.
//!
//! Правило видимости (волна 5, блок 23): фоновый процесс узла никогда не бывает невидимым. Значок показывается при
//! любом старте без окна и по «Свернуть в трей». Если область уведомлений его не приняла (Explorer ещё не запущен или
//! не отвечает), добавление повторяется раз в 2 с до минуты; при перезапуске Explorer (сообщение `TaskbarCreated`)
//! значок добавляется заново. Не появился — `ensure` возвращает ошибку, и вызывающий не прячет узел: открывает окно
//! приложения (старт без окна) или не закрывает его («Свернуть в трей»).
//!
//! Состояние значка одно на процесс и меняется только под замком ([`Core`]): поток значка и вызовы `ensure` /
//! `hide_and_wait` из других потоков не гоняются друг с другом, ожидание — на условной переменной.
//!
//! В `cargo test` значок отключён ([`disabled_for_tests`]): тесты не показывают значок и окна разработчику.

use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use crate::db::Node;

/// Почему значок не показан.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayError {
    /// Значка нет на этой системе (не Windows).
    Unsupported,
    /// Значок отключён в тестовом запуске (`cargo test`).
    DisabledInTests,
    /// Область уведомлений не приняла значок за отведённое время.
    NotShown,
}

impl TrayError {
    /// Спокойный текст для пользователя.
    pub fn message_ru(self) -> &'static str {
        match self {
            TrayError::Unsupported => "Значок в области уведомлений есть только в Windows.",
            TrayError::DisabledInTests => "Значок в области уведомлений отключён в тестовом запуске.",
            TrayError::NotShown => {
                "Значок в области уведомлений сейчас недоступен (панель задач Windows не отвечает), поэтому окно не закрыто: \
                 узел продолжает работать в нём. Попробуйте ещё раз через минуту."
            }
        }
    }
}

/// Поддерживается ли значок в трее на этой системе.
pub fn supported() -> bool {
    cfg!(all(windows, not(target_os = "android")))
}

/// Значок и связанные с ним окна отключены, потому что процесс — тест cargo: юнит-тесты (`cfg(test)`) и тестовые exe
/// (`…\target\<профиль>\deps\<имя>.exe`). `DPP_TRAY_IN_TESTS=1` возвращает настоящий значок (ручная проверка).
/// В таком процессе узел без окна не показывает ни значка, ни окна приложения и не запускает PowerShell.
pub fn disabled_for_tests() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| {
        if std::env::var("DPP_TRAY_IN_TESTS").is_ok_and(|v| v == "1") {
            return false;
        }
        cfg!(test)
            || std::env::current_exe()
                .map(|p| is_cargo_test_exe(&p))
                .unwrap_or(false)
    })
}

/// Тестовый exe cargo: лежит в папке `deps`, над которой (до трёх уровней) есть `target`, либо процесс запущен cargo
/// (`CARGO_MANIFEST_DIR` задан). Обычная установка (`%LOCALAPPDATA%\MultiStation`, Program Files) сюда не подходит.
pub(crate) fn is_cargo_test_exe(exe: &Path) -> bool {
    let Some(dir) = exe.parent() else {
        return false;
    };
    let named = |p: &Path, name: &str| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name));
    // Старая раскладка cargo — `target/<профиль>/deps/`, новая (Rust 1.100) — `…/build/<пакет>/<хеш>/out/`.
    let new_layout =
        named(dir, "out") && dir.ancestors().skip(1).take(3).any(|a| named(a, "build"));
    if !named(dir, "deps") && !new_layout {
        return false;
    }
    std::env::var_os("CARGO_MANIFEST_DIR").is_some()
        || dir.ancestors().skip(1).take(5).any(|a| named(a, "target"))
}

// ---------------------------------------------------------------------------
// Состояние значка (под замком)

/// Фаза значка.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    /// Потока значка нет.
    Idle,
    /// Поток запущен, значок добавляется (с повтором).
    Starting,
    /// Значок в области уведомлений.
    Shown,
    /// Поток жив (ждёт `TaskbarCreated` или нового `ensure`), но значок так и не добавился.
    NotShown,
    /// Значок убирается, поток завершается.
    Stopping,
}

#[derive(Debug)]
pub(crate) struct Core {
    pub(crate) phase: Phase,
    /// Окно потока значка (0 — ещё не создано или поток завершён).
    pub(crate) hwnd: isize,
}

/// Что делать вызывающему `ensure` на этом шаге.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum EnsureStep {
    Done,
    /// Запустить поток значка (фаза уже `Starting`).
    Spawn,
    /// Попросить живой поток повторить добавление (фаза уже `Starting`).
    Retry(isize),
    Wait,
    Failed,
}

/// Что делать вызывающему `hide_and_wait` на этом шаге.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum HideStep {
    Done,
    /// Послать окну значка просьбу убрать значок (фаза уже `Stopping`).
    Post(isize),
    Wait,
}

#[cfg_attr(not(all(windows, not(target_os = "android"))), allow(dead_code))]
impl Core {
    pub(crate) const fn new() -> Self {
        Core {
            phase: Phase::Idle,
            hwnd: 0,
        }
    }

    /// Шаг `ensure`; `triggered` — этот вызывающий уже запустил поток или повтор: тогда «не показан» — окончательный
    /// ответ, а не повод начинать снова.
    pub(crate) fn ensure_step(&mut self, triggered: bool) -> EnsureStep {
        match self.phase {
            Phase::Shown => EnsureStep::Done,
            Phase::Idle if !triggered => {
                self.phase = Phase::Starting;
                EnsureStep::Spawn
            }
            Phase::NotShown if !triggered && self.hwnd != 0 => {
                self.phase = Phase::Starting;
                EnsureStep::Retry(self.hwnd)
            }
            Phase::Idle | Phase::NotShown => EnsureStep::Failed,
            Phase::Starting | Phase::Stopping => EnsureStep::Wait,
        }
    }

    /// Шаг `hide_and_wait`.
    pub(crate) fn hide_step(&mut self) -> HideStep {
        match self.phase {
            Phase::Idle => HideStep::Done,
            Phase::Stopping => HideStep::Wait,
            // Окно ещё не создано: поток увидит `Stopping` сразу после создания и завершится сам.
            Phase::Starting if self.hwnd == 0 => {
                self.phase = Phase::Stopping;
                HideStep::Wait
            }
            Phase::Starting | Phase::Shown | Phase::NotShown => {
                self.phase = Phase::Stopping;
                HideStep::Post(self.hwnd)
            }
        }
    }

    /// Поток создал окно. `false` — пока окно создавалось, значок попросили убрать: окно закрыть, поток завершить.
    pub(crate) fn window_created(&mut self, hwnd: isize) -> bool {
        if self.phase == Phase::Stopping {
            return false;
        }
        self.hwnd = hwnd;
        true
    }

    pub(crate) fn icon_added(&mut self) {
        if self.phase == Phase::Starting {
            self.phase = Phase::Shown;
        }
    }

    pub(crate) fn attempts_exhausted(&mut self) {
        if self.phase == Phase::Starting {
            self.phase = Phase::NotShown;
        }
    }

    /// Explorer перезапущен (`TaskbarCreated`): добавлять ли значок заново. Во время уборки — нет.
    pub(crate) fn readd_started(&mut self) -> bool {
        match self.phase {
            Phase::Shown | Phase::NotShown => {
                self.phase = Phase::Starting;
                true
            }
            Phase::Starting => true,
            Phase::Idle | Phase::Stopping => false,
        }
    }

    pub(crate) fn thread_ended(&mut self) {
        self.phase = Phase::Idle;
        self.hwnd = 0;
    }
}

static CORE: Mutex<Core> = Mutex::new(Core::new());
static CHANGED: Condvar = Condvar::new();

fn core() -> MutexGuard<'static, Core> {
    CORE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Меняет состояние под замком и будит ждущих.
#[cfg_attr(not(all(windows, not(target_os = "android"))), allow(dead_code))]
fn update<R>(f: impl FnOnce(&mut Core) -> R) -> R {
    let mut g = core();
    let r = f(&mut g);
    drop(g);
    CHANGED.notify_all();
    r
}

/// Показан ли значок сейчас.
pub fn is_shown() -> bool {
    core().phase == Phase::Shown
}

#[cfg_attr(not(all(windows, not(target_os = "android"))), allow(dead_code))]
fn ensure_with(
    wait: Duration,
    mut spawn: impl FnMut() -> bool,
    mut retry: impl FnMut(isize) -> bool,
) -> Result<(), TrayError> {
    let deadline = Instant::now() + wait;
    let mut g = core();
    let mut triggered = false;
    loop {
        match g.ensure_step(triggered) {
            EnsureStep::Done => return Ok(()),
            EnsureStep::Failed => return Err(TrayError::NotShown),
            EnsureStep::Spawn => {
                triggered = true;
                if !spawn() {
                    g.thread_ended();
                    drop(g);
                    CHANGED.notify_all();
                    return Err(TrayError::NotShown);
                }
            }
            EnsureStep::Retry(hwnd) => {
                triggered = true;
                if !retry(hwnd) {
                    g.phase = Phase::NotShown;
                    drop(g);
                    CHANGED.notify_all();
                    return Err(TrayError::NotShown);
                }
            }
            EnsureStep::Wait => {}
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(TrayError::NotShown);
        }
        g = CHANGED
            .wait_timeout(g, left)
            .unwrap_or_else(|e| e.into_inner())
            .0;
    }
}

#[cfg_attr(not(all(windows, not(target_os = "android"))), allow(dead_code))]
fn hide_with(wait: Duration, mut post: impl FnMut(isize) -> bool) -> bool {
    let deadline = Instant::now() + wait;
    let mut g = core();
    loop {
        match g.hide_step() {
            HideStep::Done => return true,
            // Окна уже нет — поток завершается сам и переведёт фазу в `Idle`.
            HideStep::Post(hwnd) => {
                let _ = post(hwnd);
            }
            HideStep::Wait => {}
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        g = CHANGED
            .wait_timeout(g, left)
            .unwrap_or_else(|e| e.into_inner())
            .0;
    }
}

/// Показывает значок (если его ещё нет) и ждёт результата не дольше `wait`. Блокирующий вызов: из асинхронного кода —
/// через `spawn_blocking`. Ошибка `NotShown` при истёкшем `wait` не останавливает повтор в потоке значка: значок может
/// появиться позже.
pub fn ensure(node: &Arc<Node>, wait: Duration) -> Result<(), TrayError> {
    if !supported() {
        return Err(TrayError::Unsupported);
    }
    if disabled_for_tests() {
        return Err(TrayError::DisabledInTests);
    }
    #[cfg(all(windows, not(target_os = "android")))]
    {
        win::set_node(node);
        ensure_with(wait, win::spawn_thread, win::post_retry)
    }
    #[cfg(not(all(windows, not(target_os = "android"))))]
    {
        let _ = (node, wait);
        Err(TrayError::Unsupported)
    }
}

/// Всплывающая подсказка у значка «Программа осталась в трее» (язык — как у Windows). `false` — показать нечем.
pub fn show_left_running_hint() -> bool {
    #[cfg(all(windows, not(target_os = "android")))]
    {
        let hwnd = {
            let c = core();
            if c.phase != Phase::Shown {
                return false;
            }
            c.hwnd
        };
        win::balloon(hwnd)
    }
    #[cfg(not(all(windows, not(target_os = "android"))))]
    {
        false
    }
}

/// Убирает значок и ждёт, пока Explorer его удалит (NIM_DELETE) и поток значка завершится, не дольше `wait`.
/// Вызывается после фактической остановки узла и перед любым `process::exit`, чтобы не оставлять «призрачный» значок.
pub fn hide_and_wait(wait: Duration) -> bool {
    if !supported() || disabled_for_tests() {
        return true;
    }
    #[cfg(all(windows, not(target_os = "android")))]
    {
        hide_with(wait, win::post_remove)
    }
    #[cfg(not(all(windows, not(target_os = "android"))))]
    {
        let _ = wait;
        true
    }
}

#[cfg(all(windows, not(target_os = "android")))]
mod win {
    use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
    use std::sync::{Arc, OnceLock};

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
        NIM_MODIFY, NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    use super::update;
    use crate::db::Node;

    const WM_TRAY: u32 = WM_APP + 1;
    const WM_TRAY_REMOVE: u32 = WM_APP + 2;
    const WM_TRAY_RETRY: u32 = WM_APP + 3;
    const TRAY_UID: u32 = 1;
    const RETRY_TIMER: usize = 1;
    /// Повтор добавления значка: раз в 2 с, до 30 попыток (около минуты — Explorer после входа в Windows).
    const RETRY_EVERY_MS: u32 = 2000;
    const MAX_ATTEMPTS: u32 = 30;
    const CMD_OPEN: i32 = 1;
    const CMD_SHUTDOWN: i32 = 2;

    static NODE: OnceLock<Arc<Node>> = OnceLock::new();
    /// Номер сообщения `TaskbarCreated` (Explorer рассылает его всем окнам верхнего уровня после перезапуска).
    static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
    /// Попытки добавить значок подряд (только поток значка).
    static ATTEMPTS: AtomicU32 = AtomicU32::new(0);
    /// Окно подтверждения выключения открыто (не больше одного).
    static CONFIRM_OPEN: AtomicBool = AtomicBool::new(false);
    static CONFIRM_HWND: AtomicIsize = AtomicIsize::new(0);

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub(super) fn set_node(node: &Arc<Node>) {
        let _ = NODE.set(Arc::clone(node));
    }

    /// Поток значка (`Builder::spawn`: при `panic = "abort"` сбой `thread::spawn` уронил бы весь процесс).
    pub(super) fn spawn_thread() -> bool {
        std::thread::Builder::new()
            .name("tray-icon".into())
            .spawn(run)
            .is_ok()
    }

    fn post(hwnd: isize, msg: u32) -> bool {
        // SAFETY: PostMessageW с недействительным окном просто возвращает ошибку.
        unsafe { PostMessageW(hwnd as HWND, msg, 0, 0) != 0 }
    }

    pub(super) fn post_retry(hwnd: isize) -> bool {
        post(hwnd, WM_TRAY_RETRY)
    }

    pub(super) fn post_remove(hwnd: isize) -> bool {
        post(hwnd, WM_TRAY_REMOVE)
    }

    /// Просим 32 px: Windows сама уменьшит его под масштаб экрана, и значок не размывается.
    const TRAY_ICON_PX: u32 = 32;

    fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
        // SAFETY: обычная структура из чисел и указателей, нули допустимы.
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = TRAY_UID;
        nid
    }

    /// Значок программы из `icons/multistation.ico`, вшитый в исполняемый файл; не разобрался — системный.
    fn app_icon() -> HICON {
        static ICON: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        *ICON.get_or_init(|| {
            const ICO: &[u8] = include_bytes!("../icons/multistation.ico");
            // SAFETY: данные значка живут всё время работы программы; длина передаётся вместе с указателем.
            let own = super::ico_image(ICO, TRAY_ICON_PX).map(|image| unsafe {
                CreateIconFromResourceEx(
                    image.as_ptr(),
                    image.len() as u32,
                    1,
                    0x0003_0000,
                    TRAY_ICON_PX as i32,
                    TRAY_ICON_PX as i32,
                    0,
                )
            });
            match own {
                Some(icon) if !icon.is_null() => icon as usize,
                // SAFETY: системный значок, без модуля.
                _ => unsafe { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) as usize },
            }
        }) as HICON
    }

    fn full_icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
        let mut nid = icon_data(hwnd);
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = app_icon();
        let tip: Vec<u16> = "MultiStation".encode_utf16().collect();
        nid.szTip[..tip.len()].copy_from_slice(&tip);
        nid
    }

    pub(super) fn balloon(hwnd: isize) -> bool {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        // SAFETY: функция без аргументов, только читает настройку системы. 0x19 — основной код русского языка.
        let ru = unsafe { GetUserDefaultUILanguage() } & 0x3ff == 0x19;
        let text = if ru {
            "Программа осталась в трее. Выйти: правой кнопкой по значку → «Выключить полностью»."
        } else {
            "The program is still running in the tray. To quit: right-click the icon."
        };
        let mut nid = icon_data(hwnd as HWND);
        nid.uFlags = NIF_INFO;
        let put = |to: &mut [u16], s: &str| {
            let room = to.len() - 1;
            for (d, c) in to.iter_mut().zip(s.encode_utf16().take(room)) {
                *d = c;
            }
        };
        put(&mut nid.szInfo, text);
        put(&mut nid.szInfoTitle, "MultiStation");
        // SAFETY: структура заполнена, окно значка принадлежит этому процессу.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) != 0 }
    }

    /// Добавляет значок; не вышло — повтор по таймеру, после [`MAX_ATTEMPTS`] — «не показан» (поток остаётся и ждёт
    /// `TaskbarCreated` или нового `ensure`).
    unsafe fn try_add(hwnd: HWND) {
        let nid = full_icon_data(hwnd);
        // NIM_MODIFY — значок уже есть (повтор после успеха).
        let ok = Shell_NotifyIconW(NIM_ADD, &nid) != 0 || Shell_NotifyIconW(NIM_MODIFY, &nid) != 0;
        if ok {
            ATTEMPTS.store(0, Ordering::SeqCst);
            KillTimer(hwnd, RETRY_TIMER);
            update(|c| c.icon_added());
            return;
        }
        let n = ATTEMPTS.fetch_add(1, Ordering::SeqCst) + 1;
        if n >= MAX_ATTEMPTS {
            KillTimer(hwnd, RETRY_TIMER);
            update(|c| c.attempts_exhausted());
        } else {
            SetTimer(hwnd, RETRY_TIMER, RETRY_EVERY_MS, None);
        }
    }

    fn run() {
        // SAFETY: вызовы WinAPI со своими строками и структурами; окно и значок живут в этом потоке.
        unsafe {
            let tb_name = wide("TaskbarCreated");
            TASKBAR_CREATED.store(RegisterWindowMessageW(tb_name.as_ptr()), Ordering::SeqCst);
            let hinstance = GetModuleHandleW(std::ptr::null());
            let class_name = wide("MultiStationTrayWindow");
            let title = wide("MultiStation");
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: app_icon(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
            };
            // Повторная регистрация (поток значка запущен второй раз) возвращает «класс уже есть» — класс остаётся.
            RegisterClassW(&wc);
            // Окно верхнего уровня (не message-only): только такие получают рассылку `TaskbarCreated`.
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                update(|c| c.thread_ended());
                return;
            }
            if !update(|c| c.window_created(hwnd as isize)) {
                DestroyWindow(hwnd);
                update(|c| c.thread_ended());
                return;
            }
            let tb = TASKBAR_CREATED.load(Ordering::SeqCst);
            if tb != 0 {
                // Узел, запущенный с правами администратора, иначе не получил бы рассылку от Explorer (UIPI).
                ChangeWindowMessageFilterEx(hwnd, tb, MSGFLT_ALLOW, std::ptr::null_mut());
            }
            ATTEMPTS.store(0, Ordering::SeqCst);
            try_add(hwnd);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            update(|c| c.thread_ended());
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let tb = TASKBAR_CREATED.load(Ordering::SeqCst);
        if tb != 0 && msg == tb {
            // Explorer перезапущен: прежний значок пропал вместе с ним, добавляем заново (с повтором).
            if update(|c| c.readd_started()) {
                ATTEMPTS.store(0, Ordering::SeqCst);
                try_add(hwnd);
            }
            return 0;
        }
        match msg {
            WM_TRAY => {
                let event = (lparam as usize & 0xFFFF) as u32;
                if event == WM_LBUTTONDBLCLK {
                    crate::desktop::set_tray_session(true);
                    open_window();
                } else if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                    show_menu(hwnd);
                }
                0
            }
            WM_TRAY_RETRY => {
                ATTEMPTS.store(0, Ordering::SeqCst);
                try_add(hwnd);
                0
            }
            WM_TIMER if wparam == RETRY_TIMER => {
                try_add(hwnd);
                0
            }
            WM_TRAY_REMOVE => {
                KillTimer(hwnd, RETRY_TIMER);
                let nid = icon_data(hwnd);
                Shell_NotifyIconW(NIM_DELETE, &nid);
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe fn show_menu(hwnd: HWND) {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let open = wide("Открыть");
        let shutdown = wide("Выключить полностью");
        AppendMenuW(menu, MF_STRING, CMD_OPEN as usize, open.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_STRING, CMD_SHUTDOWN as usize, shutdown.as_ptr());
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_BOTTOMALIGN | TPM_LEFTALIGN,
            pt.x,
            pt.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        if cmd == CMD_OPEN {
            // «Открыть» из значка: узел намеренно работает в фоне, крестик окна вернёт его в трей.
            crate::desktop::set_tray_session(true);
            open_window();
        } else if cmd == CMD_SHUTDOWN {
            confirm_and_shutdown();
        }
    }

    fn open_window() {
        let Some(node) = NODE.get().cloned() else {
            return;
        };
        let spawned = std::thread::Builder::new()
            .name("tray-open".into())
            .spawn(move || {
                let url = format!(
                    "http://127.0.0.1:{}/?t={}",
                    node.local_port, node.local_token
                );
                let profile = node.data_dir.join("ui-profile");
                let watch = Arc::clone(&node);
                let _ = crate::desktop::open_and_watch(&url, &profile, move |lived_long| {
                    if lived_long {
                        crate::desktop::window_closed_local(&watch);
                    }
                });
            });
        if let Err(e) = spawned {
            eprintln!("tray: окно не открыто: {e}");
        }
    }

    /// Окно подтверждения «Выключить полностью»: поверх всех окон, кнопки «Отмена» (по умолчанию) и «Выключить».
    /// Повторный выбор пункта меню, пока окно открыто, только выводит его вперёд.
    fn confirm_and_shutdown() {
        let Some(node) = NODE.get().cloned() else {
            return;
        };
        if CONFIRM_OPEN.swap(true, Ordering::SeqCst) {
            let open = CONFIRM_HWND.load(Ordering::SeqCst);
            if open != 0 {
                // SAFETY: недействительное окно — просто ошибка.
                unsafe { SetForegroundWindow(open as HWND) };
            }
            return;
        }
        let spawned = std::thread::Builder::new()
            .name("tray-confirm".into())
            .spawn(move || {
                let answer = crate::tray_confirm::ask(&CONFIRM_HWND);
                CONFIRM_OPEN.store(false, Ordering::SeqCst);
                match answer {
                    Some(true) => {
                        // Окно закрывается вместе с программой: иначе оно остаётся на экране уже без узла.
                        crate::desktop::close_ui_windows(&node.data_dir);
                        crate::desktop::shutdown_node(&node);
                    }
                    Some(false) => {}
                    None => eprintln!("tray: окно подтверждения не создано"),
                }
            });
        if let Err(e) = spawned {
            CONFIRM_OPEN.store(false, Ordering::SeqCst);
            eprintln!("tray: окно подтверждения не открыто: {e}");
        }
    }
}

/// Картинка нужного размера из файла .ico: наименьшая не меньше `px`, иначе самая большая.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn ico_image(ico: &[u8], px: u32) -> Option<&[u8]> {
    let word = |at: usize| Some(u16::from_le_bytes(ico.get(at..at + 2)?.try_into().ok()?));
    let dword =
        |at: usize| Some(u32::from_le_bytes(ico.get(at..at + 4)?.try_into().ok()?) as usize);
    let mut best: Option<(u32, &[u8])> = None;
    for i in 0..usize::from(word(4)?) {
        let entry = 6 + i * 16;
        let width = match *ico.get(entry)? {
            0 => 256,
            w => u32::from(w),
        };
        let (len, offset) = (dword(entry + 8)?, dword(entry + 12)?);
        let image = ico.get(offset..offset.checked_add(len)?)?;
        let better = match best {
            None => true,
            Some((have, _)) if have < px => width > have,
            Some((have, _)) => width >= px && width < have,
        };
        if better {
            best = Some((width, image));
        }
    }
    best.map(|(_, image)| image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_is_disabled_under_cargo_test_and_test_exe_is_recognised() {
        assert!(
            disabled_for_tests(),
            "в cargo test настоящий значок не показывается"
        );
        assert!(is_cargo_test_exe(Path::new(
            r"C:/w/proj/target/debug/deps/mvp1-0123abcd.exe"
        )));
        assert!(is_cargo_test_exe(Path::new(
            r"C:/w/proj/target/x86_64-pc-windows-msvc/debug/deps/dpp-1.exe"
        )));
        assert!(is_cargo_test_exe(Path::new(
            r"C:/w/proj/target/debug/build/dpp/0123abcd/out/mvp1-0123abcd.exe"
        )));
        // Установленная программа — не тест, даже если её папка называется странно.
        let installed = Path::new(r"C:/Users/u/AppData/Local/MultiStation/dpp.exe");
        assert!(!is_cargo_test_exe(installed));
        assert!(!is_cargo_test_exe(Path::new(
            r"C:/Program Files/MultiStation/dpp.exe"
        )));
    }

    #[test]
    fn ensure_starts_once_and_waits_then_reports_final_result() {
        let mut c = Core::new();
        assert_eq!(c.ensure_step(false), EnsureStep::Spawn);
        assert_eq!(c.phase, Phase::Starting);
        // Второй вызывающий, пока идёт добавление, ждёт (второго потока нет).
        assert_eq!(c.ensure_step(false), EnsureStep::Wait);
        assert!(c.window_created(42));
        c.icon_added();
        assert_eq!(c.phase, Phase::Shown);
        assert_eq!(c.ensure_step(false), EnsureStep::Done);
        assert_eq!(c.ensure_step(true), EnsureStep::Done);
    }

    #[test]
    fn exhausted_attempts_fail_the_caller_and_a_new_ensure_retries_in_the_live_thread() {
        let mut c = Core::new();
        assert_eq!(c.ensure_step(false), EnsureStep::Spawn);
        assert!(c.window_created(7));
        c.attempts_exhausted();
        assert_eq!(c.phase, Phase::NotShown);
        // Тот, кто запускал, получает окончательный отказ (не начинает снова сам).
        assert_eq!(c.ensure_step(true), EnsureStep::Failed);
        // Новый вызов просит живой поток повторить.
        assert_eq!(c.ensure_step(false), EnsureStep::Retry(7));
        assert_eq!(c.phase, Phase::Starting);
        c.icon_added();
        assert_eq!(c.phase, Phase::Shown);
        // Поток не запустился вовсе (окно не создано) — запускавший получает отказ.
        let mut d = Core::new();
        assert_eq!(d.ensure_step(false), EnsureStep::Spawn);
        d.thread_ended();
        assert_eq!(d.ensure_step(true), EnsureStep::Failed);
    }

    #[test]
    fn hide_during_start_and_explorer_restart_do_not_race() {
        // Уборка до создания окна: поток увидит `Stopping` и завершится, значок не появится.
        let mut c = Core::new();
        assert_eq!(c.ensure_step(false), EnsureStep::Spawn);
        assert_eq!(c.hide_step(), HideStep::Wait);
        assert_eq!(c.phase, Phase::Stopping);
        assert!(
            !c.window_created(9),
            "окно, созданное после просьбы убрать значок, закрывается"
        );
        c.thread_ended();
        assert_eq!(c.hide_step(), HideStep::Done);

        // Значок показан: уборка посылает окну просьбу; повторная уборка ждёт; добавление во время уборки не
        // переводит фазу обратно в «показан».
        let mut s = Core::new();
        s.ensure_step(false);
        s.window_created(5);
        s.icon_added();
        assert_eq!(s.hide_step(), HideStep::Post(5));
        assert_eq!(s.hide_step(), HideStep::Wait);
        s.icon_added();
        assert_eq!(s.phase, Phase::Stopping);
        assert!(
            !s.readd_started(),
            "во время уборки значок после перезапуска Explorer не возвращается"
        );
        assert_eq!(
            s.ensure_step(false),
            EnsureStep::Wait,
            "новый ensure ждёт конца уборки"
        );
        s.thread_ended();
        assert_eq!(
            s.ensure_step(false),
            EnsureStep::Spawn,
            "после уборки — новый поток"
        );

        // Перезапуск Explorer при показанном значке: снова «добавляется», потом «показан».
        let mut r = Core::new();
        r.ensure_step(false);
        r.window_created(3);
        r.icon_added();
        assert!(r.readd_started());
        assert_eq!(r.phase, Phase::Starting);
        r.icon_added();
        assert_eq!(r.phase, Phase::Shown);
        // И при «не показан» (Explorer появился позже, чем кончились попытки).
        r.attempts_exhausted();
        let mut n = Core::new();
        n.ensure_step(false);
        n.window_created(4);
        n.attempts_exhausted();
        assert!(n.readd_started());
        n.icon_added();
        assert_eq!(n.phase, Phase::Shown);
    }

    #[test]
    fn ensure_and_hide_are_safe_no_ops_in_tests() {
        assert!(hide_and_wait(Duration::from_millis(10)));
        assert!(!is_shown());
    }
}

#[cfg(test)]
mod icon_tests {
    #[test]
    fn project_icon_has_the_tray_size() {
        let ico = include_bytes!("../icons/multistation.ico");
        let image = super::ico_image(ico, 32).expect("image");
        // PNG: ширина лежит в заголовке IHDR.
        assert_eq!(&image[16..20], &32u32.to_be_bytes());
        assert!(super::ico_image(&ico[..10], 32).is_none());
    }
}
