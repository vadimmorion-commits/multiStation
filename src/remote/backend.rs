//! Всё, что трогает экран, мышь и клавиатуру, — за этим интерфейсом. Настоящая реализация — `win`; в тестах —
//! [`Fake`], который ничего в системе не делает (тесты не снимают экран и не двигают мышь).

use super::frame::{Image, Rect};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Monitor {
    /// Координаты на рабочем столе в физических точках.
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub primary: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Button {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

/// Действие с мышью или клавиатурой.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Action {
    /// Точка рабочего стола в физических точках.
    Move {
        x: i32,
        y: i32,
    },
    Button {
        button: Button,
        down: bool,
    },
    Wheel {
        dx: i32,
        dy: i32,
    },
    Key {
        scan: u16,
        extended: bool,
        down: bool,
    },
    /// Один знак UTF-16, набранный независимо от раскладки: нажатие и сразу отпускание.
    Text {
        unit: u16,
    },
    /// Дальше зажатое отпускается принудительно (конец сеанса, обрыв, потеря фокуса), а не человеком: начатое
    /// действие нужно бросить, а не доделать.
    Cancel,
}

/// Согласие человека за управляемым устройством на этот сеанс.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consent {
    /// Спросили и ждём: ни кадров, ни ввода.
    Waiting,
    Granted,
    Declined,
}

/// Плашка «Вашим экраном управляет …». Закрывается при уничтожении.
pub trait Banner: Send {
    /// Плашка ещё на экране.
    fn alive(&self) -> bool;
    /// На компьютере разрешение дано паролем доступа; телефон спрашивает на месте каждый раз.
    fn consent(&self) -> Consent {
        Consent::Granted
    }
}

pub trait Backend: Send + Sync {
    /// Умею показывать свой экран и принимать управление (управляющая сторона от этого не зависит).
    fn supported(&self) -> bool;
    /// Это телефон: ввод — касания и текст, каждый сеанс подтверждают на нём самом.
    fn phone(&self) -> bool {
        false
    }
    /// Чего не хватает, чтобы принять управление (код отказа), например не включена служба ввода.
    fn missing(&self) -> Option<&'static str> {
        None
    }
    /// Мониторы, основной первым.
    fn monitors(&self) -> Vec<Monitor>;
    /// Снимок монитора с курсором. `None` — экран сейчас не снять (экран входа, окно запроса прав).
    fn capture(&self, monitor: &Monitor) -> Option<Image>;
    /// `quality` — качество JPEG, 1–100.
    fn encode_jpeg(&self, image: &Image, rect: Rect, quality: i32) -> Option<Vec<u8>>;
    fn input(&self, actions: &[Action]);
    /// Показывает плашку поверх всех окон; `on_disconnect` — нажата «Отключить» (или плашку закрыли).
    /// `None` — плашку показать не удалось: тогда сеанс не начинается.
    fn banner(
        &self,
        controller: &str,
        on_disconnect: Box<dyn Fn() + Send + Sync>,
    ) -> Option<Box<dyn Banner>>;
    /// Плашка демонстрации экрана «Ваш экран видит …» с кнопкой «Остановить». Подмене хватает обычной.
    fn share_banner(
        &self,
        viewer: &str,
        on_stop: Box<dyn Fn() + Send + Sync>,
    ) -> Option<Box<dyn Banner>> {
        self.banner(viewer, on_stop)
    }
}

/// Система, где управление не поддерживается (и любые тестовые процессы без подмены).
pub struct Unsupported;

impl Backend for Unsupported {
    fn supported(&self) -> bool {
        false
    }
    fn monitors(&self) -> Vec<Monitor> {
        Vec::new()
    }
    fn capture(&self, _: &Monitor) -> Option<Image> {
        None
    }
    fn encode_jpeg(&self, _: &Image, _: Rect, _: i32) -> Option<Vec<u8>> {
        None
    }
    fn input(&self, _: &[Action]) {}
    fn banner(&self, _: &str, _: Box<dyn Fn() + Send + Sync>) -> Option<Box<dyn Banner>> {
        None
    }
}

/// Картинка 1×1: ею подмена «кодирует» любую плитку (интерфейс растягивает её на размер плитки).
const FAKE_JPEG: &[u8] = &[
    255, 216, 255, 224, 0, 16, 74, 70, 73, 70, 0, 1, 1, 1, 0, 96, 0, 96, 0, 0, 255, 219, 0, 67, 0,
    3, 2, 2, 3, 2, 2, 3, 3, 3, 3, 4, 3, 3, 4, 5, 8, 5, 5, 4, 4, 5, 10, 7, 7, 6, 8, 12, 10, 12, 12,
    11, 10, 11, 11, 13, 14, 18, 16, 13, 14, 17, 14, 11, 11, 16, 22, 16, 17, 19, 20, 21, 21, 21, 12,
    15, 23, 24, 22, 20, 24, 18, 20, 21, 20, 255, 219, 0, 67, 1, 3, 4, 4, 5, 4, 5, 9, 5, 5, 9, 20,
    13, 11, 13, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20,
    20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20, 20,
    20, 20, 20, 20, 20, 255, 192, 0, 17, 8, 0, 1, 0, 1, 3, 1, 34, 0, 2, 17, 1, 3, 17, 1, 255, 196,
    0, 31, 0, 0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11,
    255, 196, 0, 181, 16, 0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 125, 1, 2, 3, 0, 4, 17, 5,
    18, 33, 49, 65, 6, 19, 81, 97, 7, 34, 113, 20, 50, 129, 145, 161, 8, 35, 66, 177, 193, 21, 82,
    209, 240, 36, 51, 98, 114, 130, 9, 10, 22, 23, 24, 25, 26, 37, 38, 39, 40, 41, 42, 52, 53, 54,
    55, 56, 57, 58, 67, 68, 69, 70, 71, 72, 73, 74, 83, 84, 85, 86, 87, 88, 89, 90, 99, 100, 101,
    102, 103, 104, 105, 106, 115, 116, 117, 118, 119, 120, 121, 122, 131, 132, 133, 134, 135, 136,
    137, 138, 146, 147, 148, 149, 150, 151, 152, 153, 154, 162, 163, 164, 165, 166, 167, 168, 169,
    170, 178, 179, 180, 181, 182, 183, 184, 185, 186, 194, 195, 196, 197, 198, 199, 200, 201, 202,
    210, 211, 212, 213, 214, 215, 216, 217, 218, 225, 226, 227, 228, 229, 230, 231, 232, 233, 234,
    241, 242, 243, 244, 245, 246, 247, 248, 249, 250, 255, 196, 0, 31, 1, 0, 3, 1, 1, 1, 1, 1, 1,
    1, 1, 1, 0, 0, 0, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 255, 196, 0, 181, 17, 0, 2, 1, 2,
    4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 119, 0, 1, 2, 3, 17, 4, 5, 33, 49, 6, 18, 65, 81, 7, 97, 113,
    19, 34, 50, 129, 8, 20, 66, 145, 161, 177, 193, 9, 35, 51, 82, 240, 21, 98, 114, 209, 10, 22,
    36, 52, 225, 37, 241, 23, 24, 25, 26, 38, 39, 40, 41, 42, 53, 54, 55, 56, 57, 58, 67, 68, 69,
    70, 71, 72, 73, 74, 83, 84, 85, 86, 87, 88, 89, 90, 99, 100, 101, 102, 103, 104, 105, 106, 115,
    116, 117, 118, 119, 120, 121, 122, 130, 131, 132, 133, 134, 135, 136, 137, 138, 146, 147, 148,
    149, 150, 151, 152, 153, 154, 162, 163, 164, 165, 166, 167, 168, 169, 170, 178, 179, 180, 181,
    182, 183, 184, 185, 186, 194, 195, 196, 197, 198, 199, 200, 201, 202, 210, 211, 212, 213, 214,
    215, 216, 217, 218, 226, 227, 228, 229, 230, 231, 232, 233, 234, 242, 243, 244, 245, 246, 247,
    248, 249, 250, 255, 218, 0, 12, 3, 1, 0, 2, 17, 3, 17, 0, 63, 0, 240, 122, 40, 162, 191, 115,
    63, 44, 63, 255, 217,
];

struct FakeScreen {
    monitors: Vec<Monitor>,
    /// Значение, которым залита точка (0, 0) каждого снимка: тест меняет его, чтобы «изменить экран».
    mark: u8,
    actions: Vec<Action>,
    /// Имя управляющего на последней плашке.
    banner_name: String,
    on_disconnect: Option<Arc<dyn Fn() + Send + Sync>>,
    banner_alive: Option<Arc<AtomicBool>>,
}

/// Подмена для тестов: «экран» в памяти, ввод записывается в список (и в файл, если задан).
pub struct Fake {
    screen: Mutex<FakeScreen>,
    log: Option<PathBuf>,
    captures: AtomicUsize,
    pub fail_banner: AtomicBool,
    /// Сколько раз просили плашку и сколько миллисекунд она «создаётся».
    pub banner_calls: AtomicUsize,
    pub banner_delay_ms: AtomicU64,
    /// Сколько миллисекунд «снимается» экран (медленный кадр).
    pub capture_delay_ms: AtomicU64,
    /// Умеет ли эта подмена показывать свой экран (для проверки отказа управляемого узла).
    pub supports_host: AtomicBool,
}

struct FakeBanner(Arc<AtomicBool>);

impl Banner for FakeBanner {
    fn alive(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

impl Drop for FakeBanner {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Fake {
    pub fn new(log: Option<PathBuf>) -> Self {
        let monitor = |x, w, h, primary| Monitor {
            x,
            y: 0,
            w,
            h,
            primary,
        };
        Fake {
            screen: Mutex::new(FakeScreen {
                monitors: vec![monitor(0, 640, 360, true), monitor(640, 320, 200, false)],
                mark: 0,
                actions: Vec::new(),
                banner_name: String::new(),
                on_disconnect: None,
                banner_alive: None,
            }),
            log,
            captures: AtomicUsize::new(0),
            fail_banner: AtomicBool::new(false),
            banner_calls: AtomicUsize::new(0),
            banner_delay_ms: AtomicU64::new(0),
            capture_delay_ms: AtomicU64::new(0),
            supports_host: AtomicBool::new(true),
        }
    }

    fn screen(&self) -> std::sync::MutexGuard<'_, FakeScreen> {
        self.screen.lock().expect("fake screen")
    }

    /// «На экране что-то изменилось».
    pub fn change_screen(&self) {
        let mut s = self.screen();
        s.mark = s.mark.wrapping_add(1);
    }

    pub fn actions(&self) -> Vec<Action> {
        self.screen().actions.clone()
    }

    pub fn captures(&self) -> usize {
        self.captures.load(Ordering::SeqCst)
    }

    /// Имя на плашке, пока она на экране.
    pub fn banner(&self) -> Option<String> {
        let s = self.screen();
        s.banner_alive
            .as_ref()
            .is_some_and(|a| a.load(Ordering::SeqCst))
            .then(|| s.banner_name.clone())
    }

    /// Плашку больше не показать (сменились мониторы, и окно не создалось).
    pub fn lose_banner(&self) {
        if let Some(alive) = &self.screen().banner_alive {
            alive.store(false, Ordering::SeqCst);
        }
    }

    /// Нажатие «Отключить» на плашке.
    pub fn click_disconnect(&self) {
        let callback = self.screen().on_disconnect.clone();
        if let Some(callback) = callback {
            callback();
        }
    }
}

impl Backend for Fake {
    fn supported(&self) -> bool {
        self.supports_host.load(Ordering::SeqCst)
    }

    fn monitors(&self) -> Vec<Monitor> {
        self.screen().monitors.clone()
    }

    fn capture(&self, monitor: &Monitor) -> Option<Image> {
        self.captures.fetch_add(1, Ordering::SeqCst);
        let delay = self.capture_delay_ms.load(Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(delay));
        let (width, height) = (monitor.w as u32, monitor.h as u32);
        let mut pixels = vec![0; (width * height * 4) as usize];
        pixels[0] = self.screen().mark;
        Some(Image {
            width,
            height,
            pixels,
        })
    }

    fn encode_jpeg(&self, _: &Image, _: Rect, _: i32) -> Option<Vec<u8>> {
        Some(FAKE_JPEG.to_vec())
    }

    fn input(&self, actions: &[Action]) {
        self.screen().actions.extend_from_slice(actions);
        if let Some(path) = &self.log {
            use std::io::Write;
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
            {
                for action in actions {
                    let _ = writeln!(file, "{}", serde_json::json!(action));
                }
            }
        }
    }

    fn banner(
        &self,
        controller: &str,
        on_disconnect: Box<dyn Fn() + Send + Sync>,
    ) -> Option<Box<dyn Banner>> {
        self.banner_calls.fetch_add(1, Ordering::SeqCst);
        let delay = self.banner_delay_ms.load(Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(delay));
        if self.fail_banner.load(Ordering::SeqCst) {
            return None;
        }
        let alive = Arc::new(AtomicBool::new(true));
        let mut s = self.screen();
        s.banner_name = controller.to_string();
        s.on_disconnect = Some(Arc::from(on_disconnect));
        s.banner_alive = Some(alive.clone());
        Some(Box::new(FakeBanner(alive)))
    }
}
