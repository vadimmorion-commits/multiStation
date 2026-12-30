//! Windows: снимок экрана (GDI), JPEG (GDI+), ввод (`SendInput`), плашка поверх всех окон и DPAPI.
//!
//! Окна запроса прав (UAC) и экран входа находятся на другом рабочем столе: снимок там не получается, а ввод туда не
//! доходит. Окна программ, запущенных от администратора, ввод тоже не принимают (защита Windows).

use super::backend::{Action, Backend, Banner, Button, Monitor};
use super::frame::{Image, Rect};
use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{LocalFree, HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus as gp;
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};
use windows_sys::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForWindow, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Поток видит настоящие физические точки, пока значение живо.
struct Dpi(DPI_AWARENESS_CONTEXT);

impl Dpi {
    fn physical() -> Self {
        // SAFETY: меняет настройку только текущего потока; прежнее значение возвращается в `drop`.
        Dpi(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}

impl Drop for Dpi {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: значение получено от той же функции в этом потоке.
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

pub struct Windows;

unsafe extern "system" fn collect_monitor(
    handle: HMONITOR,
    _: HDC,
    _: *mut RECT,
    data: LPARAM,
) -> i32 {
    // SAFETY: `data` — указатель на список из `monitors`, живущий всё время перечисления.
    unsafe {
        let list = &mut *(data as *mut Vec<Monitor>);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(handle, &mut info) != 0 {
            let r = info.rcMonitor;
            list.push(Monitor {
                x: r.left,
                y: r.top,
                w: r.right - r.left,
                h: r.bottom - r.top,
                primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
            });
        }
    }
    1
}

/// Курсор рисуется поверх снимка: сам `BitBlt` его не копирует.
unsafe fn draw_cursor(dc: HDC, monitor: &Monitor) {
    // SAFETY: структуры заполняются системой; растры, выданные `GetIconInfo`, удаляются здесь же.
    unsafe {
        let mut cursor: CURSORINFO = std::mem::zeroed();
        cursor.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
        if GetCursorInfo(&mut cursor) == 0 || cursor.flags != CURSOR_SHOWING {
            return;
        }
        let mut icon: ICONINFO = std::mem::zeroed();
        if GetIconInfo(cursor.hCursor, &mut icon) == 0 {
            return;
        }
        DrawIconEx(
            dc,
            cursor.ptScreenPos.x - monitor.x - icon.xHotspot as i32,
            cursor.ptScreenPos.y - monitor.y - icon.yHotspot as i32,
            cursor.hCursor,
            0,
            0,
            0,
            null_mut(),
            DI_NORMAL,
        );
        if !icon.hbmMask.is_null() {
            DeleteObject(icon.hbmMask as HGDIOBJ);
        }
        if !icon.hbmColor.is_null() {
            DeleteObject(icon.hbmColor as HGDIOBJ);
        }
    }
}

fn gdiplus_ready() -> bool {
    static READY: OnceLock<bool> = OnceLock::new();
    *READY.get_or_init(|| {
        let input = gp::GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        let mut token = 0usize;
        // SAFETY: структуры заполнены по документации; GDI+ живёт до конца процесса.
        unsafe { gp::GdiplusStartup(&mut token, &input, null_mut()) == 0 }
    })
}

/// Методы `IStream`, которые нужны, чтобы забрать готовый JPEG из памяти.
#[repr(C)]
struct StreamVtbl {
    query_interface: *const c_void,
    add_ref: *const c_void,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    read: unsafe extern "system" fn(*mut c_void, *mut c_void, u32, *mut u32) -> i32,
    write: *const c_void,
    seek: unsafe extern "system" fn(*mut c_void, i64, u32, *mut u64) -> i32,
}

/// Всё из потока в памяти (на диск снимок экрана не пишется).
unsafe fn drain(stream: *mut c_void) -> Option<Vec<u8>> {
    const SET: u32 = 0;
    const END: u32 = 2;
    // SAFETY: `stream` — живой `IStream`; буфер имеет заявленный размер.
    unsafe {
        let vtbl = &**(stream as *const *const StreamVtbl);
        let mut size = 0u64;
        if (vtbl.seek)(stream, 0, END, &mut size) < 0 || (vtbl.seek)(stream, 0, SET, null_mut()) < 0
        {
            return None;
        }
        let mut out = vec![0u8; usize::try_from(size).ok()?];
        let mut read = 0u32;
        if (vtbl.read)(
            stream,
            out.as_mut_ptr().cast(),
            u32::try_from(out.len()).ok()?,
            &mut read,
        ) < 0
        {
            return None;
        }
        out.truncate(read as usize);
        Some(out)
    }
}

fn key_input(scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: 0,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn mouse_input(dx: i32, dy: i32, data: i32, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Точка рабочего стола в шкале `SendInput` (0..65535 на весь рабочий стол всех мониторов).
pub(super) fn absolute(at: i32, origin: i32, size: i32) -> i32 {
    let span = i64::from((size - 1).max(1));
    let offset = i64::from(at - origin).clamp(0, span);
    ((offset * 65_535 + span / 2) / span) as i32
}

impl Backend for Windows {
    fn supported(&self) -> bool {
        true
    }

    fn monitors(&self) -> Vec<Monitor> {
        let _dpi = Dpi::physical();
        let mut list: Vec<Monitor> = Vec::new();
        // SAFETY: обратный вызов получает указатель на `list` и работает только во время этого вызова.
        unsafe {
            EnumDisplayMonitors(
                null_mut(),
                null(),
                Some(collect_monitor),
                &mut list as *mut _ as LPARAM,
            );
        }
        list.sort_by_key(|m| !m.primary);
        list
    }

    fn capture(&self, monitor: &Monitor) -> Option<Image> {
        let (w, h) = (monitor.w, monitor.h);
        if w <= 0 || h <= 0 || w > 16_384 || h > 16_384 {
            return None;
        }
        let _dpi = Dpi::physical();
        // SAFETY: все объекты GDI создаются и освобождаются здесь; `bits` действует, пока жив растр.
        unsafe {
            let screen = GetDC(null_mut());
            if screen.is_null() {
                return None;
            }
            let memory = CreateCompatibleDC(screen);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = w;
            // Отрицательная высота — строки сверху вниз.
            info.bmiHeader.biHeight = -h;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut c_void = null_mut();
            let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let mut image = None;
            if !memory.is_null() && !bitmap.is_null() && !bits.is_null() {
                let old = SelectObject(memory, bitmap as HGDIOBJ);
                if BitBlt(memory, 0, 0, w, h, screen, monitor.x, monitor.y, SRCCOPY) != 0 {
                    draw_cursor(memory, monitor);
                    GdiFlush();
                    let len = w as usize * h as usize * 4;
                    image = Some(Image {
                        width: w as u32,
                        height: h as u32,
                        pixels: std::slice::from_raw_parts(bits as *const u8, len).to_vec(),
                    });
                }
                SelectObject(memory, old);
            }
            if !bitmap.is_null() {
                DeleteObject(bitmap as HGDIOBJ);
            }
            if !memory.is_null() {
                DeleteDC(memory);
            }
            ReleaseDC(null_mut(), screen);
            image
        }
    }

    fn encode_jpeg(&self, image: &Image, rect: Rect, quality: i32) -> Option<Vec<u8>> {
        const JPEG_ENCODER: GUID = GUID::from_u128(0x557cf401_1a04_11d3_9a73_0000f81ef32e);
        const ENCODER_QUALITY: GUID = GUID::from_u128(0x1d5be4b5_fa4a_452d_9cdd_5db35105e7eb);
        const PIXEL_FORMAT_32BPP_RGB: i32 = 0x0002_2009;
        const VALUE_TYPE_LONG: u32 = 4;
        if !gdiplus_ready()
            || rect.w == 0
            || rect.h == 0
            || rect.x + rect.w > image.width
            || rect.y + rect.h > image.height
            || image.pixels.len() < image.width as usize * image.height as usize * 4
        {
            return None;
        }
        let stride = image.width as usize * 4;
        let start = rect.y as usize * stride + rect.x as usize * 4;
        // SAFETY: прямоугольник внутри картинки (проверено выше), GDI+ только читает эту память, пока жив `bitmap`;
        // поток в памяти и растр освобождаются здесь же.
        unsafe {
            let mut bitmap: *mut gp::GpBitmap = null_mut();
            if gp::GdipCreateBitmapFromScan0(
                rect.w as i32,
                rect.h as i32,
                stride as i32,
                PIXEL_FORMAT_32BPP_RGB,
                image.pixels.as_ptr().add(start),
                &mut bitmap,
            ) != 0
            {
                return None;
            }
            let mut stream: *mut c_void = null_mut();
            let mut out = None;
            if CreateStreamOnHGlobal(null_mut(), 1, &mut stream) >= 0 && !stream.is_null() {
                let mut quality = quality;
                let params = gp::EncoderParameters {
                    Count: 1,
                    Parameter: [gp::EncoderParameter {
                        Guid: ENCODER_QUALITY,
                        NumberOfValues: 1,
                        Type: VALUE_TYPE_LONG,
                        Value: (&mut quality as *mut i32).cast(),
                    }],
                };
                if gp::GdipSaveImageToStream(bitmap.cast(), stream, &JPEG_ENCODER, &params) == 0 {
                    out = drain(stream);
                }
                let vtbl = &**(stream as *const *const StreamVtbl);
                (vtbl.release)(stream);
            }
            gp::GdipDisposeImage(bitmap.cast());
            out
        }
    }

    fn input(&self, actions: &[Action]) {
        let _dpi = Dpi::physical();
        // SAFETY: функции без указателей на наши данные; `SendInput` получает массив из одного элемента.
        unsafe {
            let (vx, vy, vw, vh) = (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            );
            let send = |input: INPUT| {
                SendInput(1, &input, std::mem::size_of::<INPUT>() as i32);
            };
            for action in actions {
                match *action {
                    Action::Move { x, y } => send(mouse_input(
                        absolute(x, vx, vw),
                        absolute(y, vy, vh),
                        0,
                        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                    )),
                    Action::Button { button, down } => {
                        let (flag, data) = match (button, down) {
                            (Button::Left, true) => (MOUSEEVENTF_LEFTDOWN, 0),
                            (Button::Left, false) => (MOUSEEVENTF_LEFTUP, 0),
                            (Button::Right, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
                            (Button::Right, false) => (MOUSEEVENTF_RIGHTUP, 0),
                            (Button::Middle, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
                            (Button::Middle, false) => (MOUSEEVENTF_MIDDLEUP, 0),
                            // XBUTTON1 = 1, XBUTTON2 = 2.
                            (Button::Back, true) => (MOUSEEVENTF_XDOWN, 1),
                            (Button::Back, false) => (MOUSEEVENTF_XUP, 1),
                            (Button::Forward, true) => (MOUSEEVENTF_XDOWN, 2),
                            (Button::Forward, false) => (MOUSEEVENTF_XUP, 2),
                        };
                        send(mouse_input(0, 0, data, flag));
                    }
                    Action::Wheel { dx, dy } => {
                        if dy != 0 {
                            send(mouse_input(0, 0, dy, MOUSEEVENTF_WHEEL));
                        }
                        if dx != 0 {
                            send(mouse_input(0, 0, dx, MOUSEEVENTF_HWHEEL));
                        }
                    }
                    Action::Key {
                        scan,
                        extended,
                        down,
                    } => {
                        let mut flags = KEYEVENTF_SCANCODE;
                        if extended {
                            flags |= KEYEVENTF_EXTENDEDKEY;
                        }
                        if !down {
                            flags |= KEYEVENTF_KEYUP;
                        }
                        send(key_input(scan, flags));
                    }
                    // Отпускания идут следом: Windows отдельного «отменить» не нужно.
                    Action::Cancel => {}
                    Action::Text { unit } => {
                        send(key_input(unit, KEYEVENTF_UNICODE));
                        send(key_input(unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
                    }
                }
            }
        }
    }

    fn banner(
        &self,
        controller: &str,
        on_disconnect: Box<dyn Fn() + Send + Sync>,
    ) -> Option<Box<dyn Banner>> {
        open_banner(BannerKind::Control, controller, on_disconnect)
    }

    fn share_banner(
        &self,
        viewer: &str,
        on_stop: Box<dyn Fn() + Send + Sync>,
    ) -> Option<Box<dyn Banner>> {
        open_banner(BannerKind::Share, viewer, on_stop)
    }
}

/// Управляют этим экраном или только смотрят.
#[derive(Clone, Copy)]
enum BannerKind {
    Control,
    Share,
}

fn open_banner(
    kind: BannerKind,
    other: &str,
    on_disconnect: Box<dyn Fn() + Send + Sync>,
) -> Option<Box<dyn Banner>> {
    let name = other.to_string();
    let alive = Arc::new(AtomicBool::new(false));
    let thread_alive = Arc::clone(&alive);
    let (ready, shown) = std::sync::mpsc::channel::<Option<u32>>();
    std::thread::Builder::new()
        .name("remote-banner".into())
        .spawn(move || banner_thread(kind, name, Arc::from(on_disconnect), thread_alive, ready))
        .ok()?;
    let thread = shown
        .recv_timeout(std::time::Duration::from_secs(3))
        .ok()
        .flatten()?;
    Some(Box::new(BannerHandle { thread, alive }))
}

struct BannerHandle {
    thread: u32,
    alive: Arc<AtomicBool>,
}

impl Banner for BannerHandle {
    fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }
}

impl Drop for BannerHandle {
    /// Просьба закрыться; ждать поток нельзя — вызов может идти из него самого (нажата «Отключить»).
    fn drop(&mut self) {
        if self.alive.load(Ordering::SeqCst) {
            // SAFETY: сообщение потоку; несуществующий поток даёт только ошибку.
            unsafe { PostThreadMessageW(self.thread, WM_QUIT, 0, 0) };
        }
    }
}

struct BannerWindow {
    hwnd: HWND,
    font: HFONT,
    /// Масштаб монитора, под который построено окно.
    dpi: u32,
}

struct BannerState {
    text: Vec<u16>,
    button: Vec<u16>,
    on_disconnect: Arc<dyn Fn() + Send + Sync>,
    /// Который ряд сверху: плашка показа стоит под плашкой управления и не закрывает её.
    row: i32,
    /// Плашка перенесена в левый верхний угол (иначе — вверху по центру).
    left: bool,
    /// Мониторы, под которые построены окна.
    monitors: Vec<Monitor>,
    windows: Vec<BannerWindow>,
}

thread_local! {
    static BANNER: RefCell<Option<BannerState>> = const { RefCell::new(None) };
}

const DISCONNECT_ID: usize = 1;
/// Свой сигнал потоку плашки: проверить мониторы сейчас, не дожидаясь таймера.
const BANNER_CHECK: u32 = WM_APP + 1;
const BANNER_CHECK_MS: u32 = 500;
const BANNER_CLASS: &str = "MultiStationRemoteBanner";
const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}
const BANNER_BG: u32 = rgb(140, 32, 40);
const BANNER_FG: u32 = rgb(255, 255, 255);
/// Фон кнопки переноса плашки.
const BANNER_MOVE_BG: u32 = rgb(184, 72, 80);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn disconnect_pressed() {
    let callback = BANNER.with(|b| b.borrow().as_ref().map(|s| Arc::clone(&s.on_disconnect)));
    if let Some(callback) = callback {
        callback();
    }
}

/// Возвращает плашку поверх всех окон; `false` — показать её не удалось.
fn keep_on_top(hwnd: HWND) -> bool {
    // SAFETY: окно этого потока.
    unsafe {
        if IsIconic(hwnd) != 0 || IsWindowVisible(hwnd) == 0 {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        ) != 0
            && IsWindowVisible(hwnd) != 0
    }
}

/// Пора строить окна заново: изменились мониторы или разрешение, окно пропало или сменился масштаб его монитора.
/// `scales` — масштаб каждого окна при постройке и сейчас (0 — окна больше нет).
fn outdated(built: &[Monitor], now: &[Monitor], scales: &[(u32, u32)]) -> bool {
    built != now || scales.is_empty() || scales.iter().any(|(was, is)| was != is)
}

/// Где показывать плашку: все мониторы, а если список пуст — основной экран.
fn banner_areas() -> Vec<Monitor> {
    let monitors = Windows.monitors();
    if !monitors.is_empty() {
        return monitors;
    }
    // SAFETY: чтение размеров основного экрана.
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    vec![Monitor {
        x: 0,
        y: 0,
        w,
        h,
        primary: true,
    }]
}

/// Левый край плашки: у левого края монитора или по его центру.
fn banner_x(monitor: &Monitor, width: i32, left: bool) -> i32 {
    if left {
        monitor.x
    } else {
        monitor.x + (monitor.w - width) / 2
    }
}

/// Кнопка переноса: квадрат слева от «Отключить». Размеры — в долях высоты плашки (44 точки).
fn move_rect(client: &RECT) -> RECT {
    let h = client.bottom;
    let right = client.right - h * (8 + 120 + 8) / 44;
    RECT {
        left: right - h,
        top: h * 7 / 44,
        right,
        bottom: h - h * 7 / 44,
    }
}

/// Переносит плашки по всем мониторам: из центра в левый угол и обратно.
fn toggle_position() {
    let Some((left, row, windows)) = BANNER.with(|b| {
        b.borrow_mut().as_mut().map(|s| {
            s.left = !s.left;
            let windows: Vec<(HWND, Monitor)> = s
                .windows
                .iter()
                .map(|w| w.hwnd)
                .zip(s.monitors.iter().cloned())
                .collect();
            (s.left, s.row, windows)
        })
    }) else {
        return;
    };
    for (hwnd, monitor) in windows {
        // SAFETY: окна этого потока; заимствование состояния уже отпущено.
        unsafe {
            let mut at: RECT = std::mem::zeroed();
            GetWindowRect(hwnd, &mut at);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                banner_x(&monitor, at.right - at.left, left),
                monitor.y + row * (at.bottom - at.top),
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            );
            // Стрелка на кнопке меняет направление.
            InvalidateRect(hwnd, null(), 1);
        }
    }
}

/// Окно вверху монитора (по центру или слева), в масштабе этого монитора.
fn build_window(
    text: &[u16],
    button: &[u16],
    row: i32,
    left: bool,
    monitor: &Monitor,
) -> Option<BannerWindow> {
    let (class, caption, button_class) = (wide(BANNER_CLASS), wide("MultiStation"), wide("BUTTON"));
    let face = wide("Segoe UI");
    // SAFETY: вызовы WinAPI со своими строками и структурами; окно принадлежит этому потоку.
    unsafe {
        let instance = GetModuleHandleW(null());
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            caption.as_ptr(),
            WS_POPUP | WS_CLIPCHILDREN,
            monitor.x,
            monitor.y,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return None;
        }
        let dpi = GetDpiForWindow(hwnd);
        let scale = |v: i32| v * dpi.max(96) as i32 / 96;
        let font = CreateFontW(
            -scale(15),
            0,
            0,
            0,
            600,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            0,
            face.as_ptr(),
        );
        let mut size = SIZE { cx: 0, cy: 0 };
        let dc = GetDC(hwnd);
        let old = SelectObject(dc, font as HGDIOBJ);
        GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32 - 1, &mut size);
        SelectObject(dc, old);
        ReleaseDC(hwnd, dc);

        let (button_w, height) = (scale(120), scale(44));
        // Отступ, текст, зазор, кнопка переноса, зазор, «Отключить», край.
        let width = (scale(14) + size.cx + scale(20) + scale(44) + scale(8) + button_w + scale(8))
            .min(monitor.w);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            banner_x(monitor, width, left),
            monitor.y + row * height,
            width,
            height,
            SWP_NOACTIVATE,
        );
        let control = CreateWindowExW(
            0,
            button_class.as_ptr(),
            button.as_ptr(),
            WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON as u32,
            width - button_w - scale(8),
            scale(7),
            button_w,
            height - scale(14),
            hwnd,
            DISCONNECT_ID as HMENU,
            instance,
            null(),
        );
        let window = BannerWindow { hwnd, font, dpi };
        if control.is_null() {
            destroy_windows(vec![window]);
            return None;
        }
        SendMessageW(control, WM_SETFONT, font as WPARAM, 1);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        Some(window)
    }
}

fn destroy_windows(windows: Vec<BannerWindow>) {
    for window in windows {
        // SAFETY: окно и шрифт созданы этим потоком и больше не используются.
        unsafe {
            DestroyWindow(window.hwnd);
            DeleteObject(window.font as HGDIOBJ);
        }
    }
}

/// Приводит плашки в соответствие с мониторами. `false` — хотя бы на одном показать не удалось.
fn refresh_banner() -> bool {
    let monitors = banner_areas();
    let Some((stale, text, button, row, left)) = BANNER.with(|b| {
        b.borrow().as_ref().map(|s| {
            let scales: Vec<(u32, u32)> = s
                .windows
                .iter()
                // SAFETY: для уже уничтоженного окна возвращается 0.
                .map(|w| (w.dpi, unsafe { GetDpiForWindow(w.hwnd) }))
                .collect();
            (
                outdated(&s.monitors, &monitors, &scales),
                s.text.clone(),
                s.button.clone(),
                s.row,
                s.left,
            )
        })
    }) else {
        return false;
    };
    if stale {
        let mut fresh = Vec::new();
        for monitor in &monitors {
            match build_window(&text, &button, row, left, monitor) {
                Some(window) => fresh.push(window),
                None => {
                    destroy_windows(fresh);
                    return false;
                }
            }
        }
        let old = BANNER.with(|b| {
            b.borrow_mut().as_mut().map(|s| {
                s.monitors = monitors;
                std::mem::replace(&mut s.windows, fresh)
            })
        });
        destroy_windows(old.unwrap_or_default());
    }
    // Заимствование отпущено до вызовов, которые сами шлют окнам сообщения.
    let windows: Vec<HWND> = BANNER.with(|b| {
        b.borrow()
            .as_ref()
            .map(|s| s.windows.iter().map(|w| w.hwnd).collect())
            .unwrap_or_default()
    });
    !windows.is_empty() && windows.into_iter().all(keep_on_top)
}

unsafe extern "system" fn banner_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: обычная оконная процедура; структуры заполняются системой.
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                let mut all: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut all);
                let brush = CreateSolidBrush(BANNER_BG);
                FillRect(dc, &all, brush);
                DeleteObject(brush as HGDIOBJ);
                BANNER.with(|b| {
                    if let Some(state) = b.borrow().as_ref() {
                        let Some(window) = state.windows.iter().find(|w| w.hwnd == hwnd) else {
                            return;
                        };
                        let old = SelectObject(dc, window.font as HGDIOBJ);
                        SetBkMode(dc, TRANSPARENT as i32);
                        SetTextColor(dc, BANNER_FG);
                        let mut text = all;
                        // Отступы в долях высоты плашки (44 точки): слева текст, справа кнопки.
                        text.left += all.bottom / 3;
                        text.right -= all.bottom * 188 / 44;
                        DrawTextW(
                            dc,
                            state.text.as_ptr(),
                            -1,
                            &mut text,
                            DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
                        );
                        let mut arrow = move_rect(&all);
                        let fill = CreateSolidBrush(BANNER_MOVE_BG);
                        FillRect(dc, &arrow, fill);
                        DeleteObject(fill as HGDIOBJ);
                        let glyph = wide(if state.left { "→" } else { "←" });
                        DrawTextW(
                            dc,
                            glyph.as_ptr(),
                            -1,
                            &mut arrow,
                            DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX,
                        );
                        SelectObject(dc, old);
                    }
                });
                EndPaint(hwnd, &ps);
                0
            }
            WM_COMMAND if wparam & 0xFFFF == DISCONNECT_ID => {
                disconnect_pressed();
                0
            }
            WM_LBUTTONUP => {
                // Точка в координатах окна: младшее и старшее слово со знаком.
                let (x, y) = (lparam as i16 as i32, (lparam >> 16) as i16 as i32);
                let mut all: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut all);
                let arrow = move_rect(&all);
                if (arrow.left..arrow.right).contains(&x) && (arrow.top..arrow.bottom).contains(&y)
                {
                    toggle_position();
                }
                0
            }
            // Нажатие на плашку не отнимает ввод у программы, с которой работают.
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            // Закрытие плашки (Alt+F4 и подобное) равно отключению: без плашки сеанс не идёт.
            WM_CLOSE => {
                disconnect_pressed();
                0
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED => {
                PostThreadMessageW(GetCurrentThreadId(), BANNER_CHECK, 0, 0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// Поток плашки: по окну на каждом мониторе вверху (по центру или, по кнопке, слева), пока идёт сеанс. Мониторы, разрешение и масштаб могут
/// смениться — окна строятся заново; не получилось — поток заканчивается, а с ним и сеанс.
fn banner_thread(
    kind: BannerKind,
    controller: String,
    on_disconnect: Arc<dyn Fn() + Send + Sync>,
    alive: Arc<AtomicBool>,
    ready: std::sync::mpsc::Sender<Option<u32>>,
) {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // Плашка — на мониторах в физических точках: поток живёт в том же масштабе, что и снимок.
    let _dpi = Dpi::physical();
    // SAFETY: вызовы WinAPI со своими строками и структурами; окна живут только в этом потоке.
    unsafe {
        let ru = GetUserDefaultUILanguage() & 0x3ff == 0x19;
        let (text, button, row) = match (kind, ru) {
            (BannerKind::Control, true) => (
                format!("Вашим экраном управляет «{controller}»"),
                "Отключить",
                0,
            ),
            (BannerKind::Control, false) => (
                format!("\"{controller}\" is controlling your screen"),
                "Disconnect",
                0,
            ),
            (BannerKind::Share, true) => (
                format!("Вы показываете экран: «{controller}»"),
                "Остановить",
                1,
            ),
            (BannerKind::Share, false) => (
                format!("You are showing your screen to \"{controller}\""),
                "Stop",
                1,
            ),
        };
        BANNER.with(|b| {
            *b.borrow_mut() = Some(BannerState {
                text: wide(&text),
                button: wide(button),
                on_disconnect,
                row,
                left: false,
                monitors: Vec::new(),
                windows: Vec::new(),
            })
        });
        let class = wide(BANNER_CLASS);
        let wc = WNDCLASSW {
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(banner_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: GetModuleHandleW(null()),
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: class.as_ptr(),
        };
        // Повторная регистрация возвращает «класс уже есть» — класс остаётся.
        RegisterClassW(&wc);

        if refresh_banner() {
            alive.store(true, Ordering::SeqCst);
            SetTimer(null_mut(), 0, BANNER_CHECK_MS, None);
            // Очередь сообщений потока уже есть (созданы окна): просьбу закрыться она не потеряет.
            if ready.send(Some(GetCurrentThreadId())).is_ok() {
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    let check = msg.hwnd.is_null()
                        && (msg.message == WM_TIMER || msg.message == BANNER_CHECK);
                    if check {
                        if !refresh_banner() {
                            break;
                        }
                        continue;
                    }
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        } else {
            let _ = ready.send(None);
        }
        alive.store(false, Ordering::SeqCst);
        let state = BANNER.with(|b| b.borrow_mut().take());
        destroy_windows(state.map(|s| s.windows).unwrap_or_default());
    }
}

/// Шифрует строку средствами Windows: расшифровать может только эта учётная запись на этом компьютере.
pub(super) fn protect(data: &[u8], entropy: &[u8]) -> Option<Vec<u8>> {
    crypt(data, entropy, true)
}

pub(super) fn unprotect(data: &[u8], entropy: &[u8]) -> Option<Vec<u8>> {
    crypt(data, entropy, false)
}

fn crypt(data: &[u8], entropy: &[u8], protect: bool) -> Option<Vec<u8>> {
    let blob = |bytes: &[u8]| CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let (input, salt) = (blob(data), blob(entropy));
    let mut out = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: входные блоки указывают на живые срезы и только читаются; выданный системой буфер копируется и
    // освобождается.
    unsafe {
        let ok = if protect {
            CryptProtectData(
                &input,
                null(),
                &salt,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                &salt,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return None;
        }
        let result = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        std::ptr::write_bytes(out.pbData, 0, out.cbData as usize);
        LocalFree(out.pbData.cast());
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_desktop_coordinates_cover_the_whole_range() {
        assert_eq!(absolute(-1920, -1920, 3840), 0);
        assert_eq!(absolute(1919, -1920, 3840), 65_535);
        assert_eq!(absolute(5000, 0, 1920), 65_535);
        assert_eq!(absolute(0, 0, 1), 0);
    }

    /// Только решение «строить ли заново»: окна в тестах не создаются.
    #[test]
    fn the_banner_is_rebuilt_when_monitors_or_scale_change() {
        let monitor = |x, w| Monitor {
            x,
            y: 0,
            w,
            h: 1080,
            primary: x == 0,
        };
        let one = [monitor(0, 1920)];
        let two = [monitor(0, 1920), monitor(1920, 1280)];
        let same = [(96, 96)];
        assert!(!outdated(&one, &one, &same));
        assert!(outdated(&one, &two, &same), "подключили монитор");
        assert!(outdated(&two, &one, &[(96, 96), (96, 96)]), "отключили");
        assert!(outdated(&one, &[monitor(0, 1280)], &same), "разрешение");
        assert!(outdated(&one, &one, &[(96, 144)]), "масштаб");
        assert!(outdated(&one, &one, &[(96, 0)]), "окно пропало");
        assert!(outdated(&[], &one, &[]), "первая постройка");
    }

    #[test]
    fn the_banner_moves_to_the_left_corner_and_back() {
        let second = Monitor {
            x: 1920,
            y: 0,
            w: 1280,
            h: 1024,
            primary: false,
        };
        assert_eq!(banner_x(&second, 600, false), 2260);
        assert_eq!(banner_x(&second, 600, true), 1920);
        let client = RECT {
            left: 0,
            top: 0,
            right: 600,
            bottom: 44,
        };
        let arrow = move_rect(&client);
        assert_eq!((arrow.left, arrow.right), (420, 464));
        assert!(
            arrow.right <= client.right - 128,
            "не залезает на «Отключить»"
        );
    }

    /// DPAPI ничего не трогает в системе: только шифрует для текущей учётной записи.
    #[test]
    fn dpapi_round_trip_is_bound_to_entropy() {
        let sealed = protect(b"secret password", b"device-a").expect("protect");
        assert!(!sealed.windows(6).any(|w| w == b"secret"));
        assert_eq!(
            unprotect(&sealed, b"device-a").as_deref(),
            Some(&b"secret password"[..])
        );
        assert!(unprotect(&sealed, b"device-b").is_none());
    }
}
