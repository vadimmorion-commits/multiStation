//! Окно «Выключить узел?» для значка в трее — в том же виде, что и окно внутри программы. Своё окно вместо
//! системного `MessageBoxW`: появляется сразу, без открытия браузера. Кнопки настоящие (`BUTTON` с собственной
//! отрисовкой), поэтому работают клавиатура и программы чтения с экрана. Enter без выбора и Esc — «Отмена».

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_SELECTED};
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForSystem, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_SYSTEM_AWARE,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, SetFocus, VK_LEFT, VK_RIGHT, VK_TAB,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const TITLE: &str = "Выключить узел?";
const TEXT: &str = concat!(
    "Узел будет выключен. Пока он выключен, этот компьютер не получает сообщения, ",
    "не синхронизируется и недоступен для других устройств семьи: взять с него файлы нельзя. ",
    "Включить снова можно запуском приложения."
);

/// Размеры в точках при 100 % (как в окне программы).
const WIDTH: i32 = 524;
const PAD: i32 = 24;
const BUTTON_H: i32 = 40;
const CANCEL_W: i32 = 84;
const OK_W: i32 = 112;
/// Радиусы углов: «Отмена» — скруглённый прямоугольник, «Выключить» — «таблетка».
const CANCEL_RADIUS: i32 = 11;
const OK_RADIUS: i32 = BUTTON_H / 2;
/// Во сколько раз крупнее рисуется кнопка перед уменьшением: так края получаются плавными.
const SMOOTH: i32 = 4;

const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}
const BG: u32 = rgb(22, 27, 39);
const BORDER: u32 = rgb(45, 52, 69);
const TITLE_FG: u32 = rgb(236, 238, 244);
const TEXT_FG: u32 = rgb(154, 163, 182);
const CANCEL_BG: u32 = rgb(29, 36, 52);
const CANCEL_BORDER: u32 = rgb(52, 60, 79);
const OK_BG: u32 = rgb(46, 27, 37);
const OK_BORDER: u32 = rgb(112, 45, 56);
const OK_FG: u32 = rgb(240, 108, 108);
const FOCUS: u32 = rgb(99, 140, 255);

/// Выбор пользователя из оконной процедуры: 0 — ещё нет, иначе `IDOK` / `IDCANCEL`.
static ANSWER: AtomicIsize = AtomicIsize::new(0);
/// Рамка выбранной кнопки видна только после нажатия клавиш перемещения — как в окне программы.
static KEYBOARD: AtomicBool = AtomicBool::new(false);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn scale(v: i32) -> i32 {
    // 9/10: среднее между этим окном при обычном масштабе и окном внутри программы.
    // SAFETY: функция без аргументов и побочных эффектов.
    (v * unsafe { GetDpiForSystem() } as i32 * 9 + 480) / 960
}

unsafe fn font(px: i32, weight: i32) -> HFONT {
    let face = wide("Segoe UI");
    CreateFontW(
        -scale(px),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        OUT_DEFAULT_PRECIS as u32,
        CLIP_DEFAULT_PRECIS as u32,
        CLEARTYPE_QUALITY as u32,
        0,
        face.as_ptr(),
    )
}

unsafe fn draw_text(
    dc: HDC,
    text: &str,
    rect: &mut RECT,
    color: u32,
    px: i32,
    weight: i32,
    format: u32,
) {
    let font = font(px, weight);
    let old = SelectObject(dc, font as HGDIOBJ);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, color);
    let text = wide(text);
    DrawTextW(dc, text.as_ptr(), -1, rect, format);
    SelectObject(dc, old);
    DeleteObject(font as HGDIOBJ);
}

unsafe fn fill(dc: HDC, rect: &RECT, color: u32) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, rect, brush);
    DeleteObject(brush as HGDIOBJ);
}

/// Кнопка со скруглёнными углами: GDI рисует края «лесенкой», поэтому фигура рисуется в [`SMOOTH`] раз крупнее
/// и уменьшается с усреднением.
unsafe fn rounded(dc: HDC, rect: &RECT, radius: i32, bg: u32, border: u32, border_w: i32) {
    let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
    let big = RECT {
        left: 0,
        top: 0,
        right: w * SMOOTH,
        bottom: h * SMOOTH,
    };
    let memory = CreateCompatibleDC(dc);
    let bitmap = CreateCompatibleBitmap(dc, big.right, big.bottom);
    let old_bitmap = SelectObject(memory, bitmap as HGDIOBJ);
    fill(memory, &big, BG);
    let brush = CreateSolidBrush(bg);
    let pen = CreatePen(PS_INSIDEFRAME, border_w * SMOOTH, border);
    let old_brush = SelectObject(memory, brush as HGDIOBJ);
    let old_pen = SelectObject(memory, pen as HGDIOBJ);
    RoundRect(
        memory,
        0,
        0,
        big.right,
        big.bottom,
        radius * 2 * SMOOTH,
        radius * 2 * SMOOTH,
    );
    SetStretchBltMode(dc, HALFTONE);
    SetBrushOrgEx(dc, 0, 0, std::ptr::null_mut());
    StretchBlt(
        dc, rect.left, rect.top, w, h, memory, 0, 0, big.right, big.bottom, SRCCOPY,
    );
    SelectObject(memory, old_brush);
    SelectObject(memory, old_pen);
    SelectObject(memory, old_bitmap);
    DeleteObject(brush as HGDIOBJ);
    DeleteObject(pen as HGDIOBJ);
    DeleteObject(bitmap as HGDIOBJ);
    DeleteDC(memory);
}

/// Высота абзаца при заданной ширине.
unsafe fn text_height(width: i32) -> i32 {
    let dc = GetDC(std::ptr::null_mut());
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: width,
        bottom: 0,
    };
    draw_text(
        dc,
        TEXT,
        &mut rect,
        TEXT_FG,
        14,
        400,
        DT_WORDBREAK | DT_CALCRECT,
    );
    ReleaseDC(std::ptr::null_mut(), dc);
    rect.bottom
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            let mut all: RECT = std::mem::zeroed();
            GetClientRect(hwnd, &mut all);
            fill(dc, &all, BG);
            let mut title = RECT {
                left: scale(PAD),
                top: scale(PAD),
                right: all.right - scale(PAD),
                bottom: scale(PAD + 26),
            };
            draw_text(dc, TITLE, &mut title, TITLE_FG, 17, 700, DT_SINGLELINE);
            let mut body = RECT {
                left: scale(PAD),
                top: scale(PAD + 38),
                right: all.right - scale(PAD),
                bottom: all.bottom,
            };
            draw_text(dc, TEXT, &mut body, TEXT_FG, 14, 400, DT_WORDBREAK);
            EndPaint(hwnd, &ps);
            0
        }
        WM_DRAWITEM => {
            let item = &*(lparam as *const DRAWITEMSTRUCT);
            let ok = item.CtlID == IDOK as u32;
            let (label, mut bg, border, fg) = if ok {
                ("Выключить", OK_BG, OK_BORDER, OK_FG)
            } else {
                ("Отмена", CANCEL_BG, CANCEL_BORDER, TITLE_FG)
            };
            if item.itemState & ODS_SELECTED != 0 {
                bg = BG;
            }
            let focused = item.itemState & ODS_FOCUS != 0 && KEYBOARD.load(Ordering::SeqCst);
            let mut rect = item.rcItem;
            rounded(
                item.hDC,
                &rect,
                scale(if ok { OK_RADIUS } else { CANCEL_RADIUS }),
                bg,
                if focused { FOCUS } else { border },
                scale(if focused { 2 } else { 1 }),
            );
            draw_text(
                item.hDC,
                label,
                &mut rect,
                fg,
                14,
                600,
                DT_SINGLELINE | DT_CENTER | DT_VCENTER,
            );
            1
        }
        // Для Enter: выбранная кнопка, иначе «Отмена» (без этого ответа система считала бы нажатым «Выключить»).
        DM_GETDEFID => {
            let focus = GetFocus();
            let id = if !focus.is_null() && GetDlgCtrlID(focus) == IDOK {
                IDOK
            } else {
                IDCANCEL
            };
            ((DC_HASDEFID as LRESULT) << 16) | id as LRESULT
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            if id == IDOK || id == IDCANCEL {
                ANSWER.store(id as isize, Ordering::SeqCst);
            }
            0
        }
        WM_CLOSE => {
            ANSWER.store(IDCANCEL as isize, Ordering::SeqCst);
            0
        }
        // Окно без заголовка перетаскивается за любое свободное место.
        WM_NCHITTEST => HTCAPTION as LRESULT,
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Показывает окно и ждёт выбора; `true` — выключить. `shown` на время показа хранит дескриптор окна.
/// `None` — окно создать не удалось.
pub fn ask(shown: &AtomicIsize) -> Option<bool> {
    // SAFETY: вызовы WinAPI со своими строками и структурами; окно живёт только в этом потоке.
    unsafe {
        // Чётко при масштабе экрана больше 100 %: только для потока этого окна.
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_SYSTEM_AWARE);
        let hinstance = GetModuleHandleW(std::ptr::null());
        let class = wide("MultiStationConfirmWindow");
        let wc = WNDCLASSW {
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: std::ptr::null_mut(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
        };
        // Повторная регистрация возвращает «класс уже есть» — класс остаётся.
        RegisterClassW(&wc);

        let width = scale(WIDTH);
        let buttons_top = scale(PAD + 38) + text_height(width - scale(PAD) * 2) + scale(18);
        let height = buttons_top + scale(BUTTON_H + PAD);
        // Посередине того экрана, где сейчас мышь (меню значка открывали на нём).
        let mut cursor = POINT { x: 0, y: 0 };
        GetCursorPos(&mut cursor);
        let mut monitor: MONITORINFO = std::mem::zeroed();
        monitor.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(
            MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        );
        let work = monitor.rcWork;

        let caption = wide("MultiStation — выключить узел?");
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST,
            class.as_ptr(),
            caption.as_ptr(),
            WS_POPUP | WS_CLIPCHILDREN,
            (work.left + work.right - width) / 2,
            (work.top + work.bottom - height) / 2,
            width,
            height,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            return None;
        }
        // Скруглённые углы и рамка (Windows 11; на 10 вызовы просто ничего не делают).
        let corner = DWMWCP_ROUND;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&corner as *const i32).cast(),
            std::mem::size_of_val(&corner) as u32,
        );
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            (&BORDER as *const u32).cast(),
            std::mem::size_of_val(&BORDER) as u32,
        );

        let button_class = wide("BUTTON");
        let ok_left = width - scale(PAD + OK_W);
        let cancel_left = ok_left - scale(12 + CANCEL_W);
        let mut cancel = std::ptr::null_mut();
        for (id, label, left, w) in [
            (IDCANCEL, "Отмена", cancel_left, CANCEL_W),
            (IDOK, "Выключить", ok_left, OK_W),
        ] {
            let label = wide(label);
            let button = CreateWindowExW(
                0,
                button_class.as_ptr(),
                label.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
                left,
                buttons_top,
                scale(w),
                scale(BUTTON_H),
                hwnd,
                id as usize as HMENU,
                hinstance,
                std::ptr::null(),
            );
            if button.is_null() {
                DestroyWindow(hwnd);
                return None;
            }
            if id == IDCANCEL {
                cancel = button;
            }
        }

        ANSWER.store(0, Ordering::SeqCst);
        KEYBOARD.store(false, Ordering::SeqCst);
        shown.store(hwnd as isize, Ordering::SeqCst);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(cancel);
        let mut msg: MSG = std::mem::zeroed();
        while ANSWER.load(Ordering::SeqCst) == 0
            && GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0
        {
            if msg.message == WM_KEYDOWN
                && [VK_TAB, VK_LEFT, VK_RIGHT].contains(&(msg.wParam as u16))
                && !KEYBOARD.swap(true, Ordering::SeqCst)
            {
                RedrawWindow(
                    hwnd,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    RDW_INVALIDATE | RDW_ALLCHILDREN,
                );
            }
            if IsDialogMessageW(hwnd, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        shown.store(0, Ordering::SeqCst);
        DestroyWindow(hwnd);
        Some(ANSWER.load(Ordering::SeqCst) == IDOK as isize)
    }
}
