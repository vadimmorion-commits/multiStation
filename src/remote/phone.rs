//! Управляемый телефон: согласие на самом телефоне и перевод мыши и клавиш управляющего в жесты и набор текста.
//! Всё, что трогает Android, — за [`PhoneBridge`]: настоящий мост — `android_remote`, для тестов — [`FakePhone`].
//! Сам перевод от системы не зависит и проверяется на компьютере.

use super::backend::{Action, Backend, Banner, Button, Consent, Monitor};
use super::frame::{Image, Rect};
use serde::Serialize;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Движение пальца меньше этого (в точках изображения) — касание на месте, а не перетаскивание.
const SLOP: i32 = 12;
/// Удержание дольше — долгое нажатие.
const LONG_PRESS: Duration = Duration::from_millis(500);
const TAP_MS: u64 = 60;
const LONG_PRESS_MS: u64 = 700;
/// Жест, начатый перед концом сеанса, Android доводит до конца: поэтому он не длиннее этого.
const MAX_STROKE_MS: u64 = 1500;
/// Знаков имени управляющего в вопросе на телефоне не больше.
const MAX_NAME: usize = 40;
/// Точек в пути перетаскивания не больше.
const MAX_POINTS: usize = 48;
/// Меньший сдвиг прокрутки копится: короткий «свайп» телефон принял бы за касание и что-нибудь нажал.
const MIN_SCROLL: i32 = 48;
/// Знаков в одной команде набора не больше.
const MAX_TEXT: usize = 1000;

const WAITING: u8 = 0;
const GRANTED: u8 = 1;
const DECLINED: u8 = 2;

/// Связь одного запроса с тем, что происходит на телефоне: ответ человека, захват экрана, «Отключить».
pub struct Link {
    consent: AtomicU8,
    alive: AtomicBool,
    on_disconnect: Box<dyn Fn() + Send + Sync>,
}

impl Link {
    fn new(on_disconnect: Box<dyn Fn() + Send + Sync>) -> Self {
        Link {
            consent: AtomicU8::new(WAITING),
            alive: AtomicBool::new(true),
            on_disconnect,
        }
    }

    fn answer(&self, answer: u8) {
        let _ = self
            .consent
            .compare_exchange(WAITING, answer, Ordering::SeqCst, Ordering::SeqCst);
    }

    /// На телефоне разрешили (и система дала захват экрана).
    pub fn granted(&self) {
        self.answer(GRANTED);
    }

    pub fn declined(&self) {
        self.answer(DECLINED);
    }

    /// Захвата или видимого знака больше нет: система отозвала разрешение, службу остановили.
    pub fn lost(&self) {
        self.alive.store(false, Ordering::SeqCst);
    }

    /// Нажали «Отключить» на телефоне.
    pub fn disconnect(&self) {
        (self.on_disconnect)();
    }

    pub fn consent(&self) -> Consent {
        match self.consent.load(Ordering::SeqCst) {
            GRANTED => Consent::Granted,
            DECLINED => Consent::Declined,
            _ => Consent::Waiting,
        }
    }

    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PhoneKey {
    Back,
    Home,
    Recents,
    Enter,
    Backspace,
    Delete,
}

/// Что телефон должен сделать. Координаты — в точках передаваемого изображения.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "c", rename_all = "lowercase")]
pub enum Command {
    /// Палец ставится в первую точку, идёт по остальным и поднимается через `ms`.
    Stroke {
        points: Vec<[i32; 2]>,
        ms: u64,
    },
    /// Прокрутка: палец из `x`, `y` на `dx`, `dy`.
    Scroll {
        x: i32,
        y: i32,
        dx: i32,
        dy: i32,
    },
    /// Набрать в поле, где стоит курсор.
    Text {
        text: String,
    },
    Key {
        key: PhoneKey,
    },
}

/// То, что делает Android.
pub trait PhoneBridge: Send + Sync + 'static {
    /// Мост есть и эта версия Android годится.
    fn available(&self) -> bool;
    /// Чего не хватает (код отказа): `remote_input_off`, `remote_notify_off`.
    fn missing(&self) -> Option<&'static str>;
    /// Размер передаваемого изображения при нынешнем положении экрана.
    fn screen(&self) -> Option<(u32, u32)>;
    /// Спросить человека. `None` — спросить не удалось; иначе номер запроса.
    fn ask(&self, controller: &str, link: Arc<Link>) -> Option<u32>;
    /// Конец запроса: убрать окно вопроса, прекратить захват, снять знак.
    fn stop(&self, id: u32);
    /// Последний снимок. `None` — снимка ещё нет.
    fn grab(&self, id: u32) -> Option<Image>;
    fn encode_jpeg(&self, image: &Image, rect: Rect, quality: i32) -> Option<Vec<u8>>;
    fn act(&self, id: u32, command: &Command);
}

struct Stroke {
    points: Vec<[i32; 2]>,
    started: Instant,
    moved: bool,
}

/// Имя устройства для вопроса и знака на телефоне: коротко, в одну строку и без знаков, меняющих порядок букв, —
/// иначе именем можно было бы переписать сам вопрос.
fn shown_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(
                    c,
                    '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}'
                )
        })
        .collect();
    let mut short: String = clean.trim().chars().take(MAX_NAME).collect();
    if short.len() < clean.trim().len() {
        short.push('…');
    }
    if short.is_empty() {
        short.push_str("Без имени");
    }
    short
}

/// Мышь и клавиши управляющего → жесты. Жест выполняется целиком, когда кнопку отпустили.
#[derive(Default)]
struct Touch {
    cursor: Option<[i32; 2]>,
    stroke: Option<Stroke>,
    alt: bool,
    scroll: (i32, i32),
}

impl Touch {
    fn apply(&mut self, actions: &[Action], now: Instant, screen: (u32, u32)) -> Vec<Command> {
        let mut out = Vec::new();
        let mut text: Vec<u16> = Vec::new();
        let center = [(screen.0 / 2) as i32, (screen.1 / 2) as i32];
        for action in actions {
            if let Action::Text { unit } = *action {
                text.push(unit);
                continue;
            }
            flush_text(&mut text, &mut out);
            let at = self.cursor.unwrap_or(center);
            match *action {
                Action::Move { x, y } => {
                    self.cursor = Some([x, y]);
                    if let Some(stroke) = &mut self.stroke {
                        let start = stroke.points[0];
                        stroke.moved |= (x - start[0]).abs() > SLOP || (y - start[1]).abs() > SLOP;
                        if stroke.points.last() != Some(&[x, y]) {
                            stroke.points.push([x, y]);
                        }
                        if stroke.points.len() > MAX_POINTS * 2 {
                            thin(&mut stroke.points);
                        }
                    }
                }
                Action::Button {
                    button: Button::Left,
                    down: true,
                } => {
                    self.stroke = Some(Stroke {
                        points: vec![at],
                        started: now,
                        moved: false,
                    });
                }
                Action::Button {
                    button: Button::Left,
                    down: false,
                } => {
                    if let Some(stroke) = self.stroke.take() {
                        out.push(finish(stroke, now));
                    }
                }
                // Правая кнопка (и долгое касание на телефоне-управляющем) — долгое нажатие.
                Action::Button {
                    button: Button::Right,
                    down: true,
                } => out.push(Command::Stroke {
                    points: vec![at],
                    ms: LONG_PRESS_MS,
                }),
                Action::Button {
                    button: Button::Back,
                    down: true,
                } => out.push(Command::Key {
                    key: PhoneKey::Back,
                }),
                Action::Button {
                    button: Button::Middle,
                    down: true,
                } => out.push(Command::Key {
                    key: PhoneKey::Home,
                }),
                Action::Button { .. } => {}
                Action::Wheel { dx, dy } => {
                    // Колесо «вверх» — содержимое вниз: палец вниз. Колесо «вправо» — палец влево.
                    self.scroll.0 = self.scroll.0.saturating_sub(dx);
                    self.scroll.1 = self.scroll.1.saturating_add(dy);
                    let (dx, dy) = self.scroll;
                    if dx.abs() >= MIN_SCROLL || dy.abs() >= MIN_SCROLL {
                        self.scroll = (0, 0);
                        out.push(Command::Scroll {
                            x: at[0],
                            y: at[1],
                            dx: if dx.abs() >= MIN_SCROLL { dx } else { 0 },
                            dy: if dy.abs() >= MIN_SCROLL { dy } else { 0 },
                        });
                    }
                }
                Action::Key {
                    scan,
                    extended,
                    down,
                } => {
                    if scan == 0x38 {
                        self.alt = down;
                    }
                    let key = match (scan, extended) {
                        (0x01, false) => Some(PhoneKey::Back),
                        (0x0E, false) => Some(PhoneKey::Backspace),
                        (0x53, true) => Some(PhoneKey::Delete),
                        (0x1C, _) => Some(PhoneKey::Enter),
                        (0x5B | 0x5C, true) => Some(PhoneKey::Home),
                        (0x0F, false) if self.alt => Some(PhoneKey::Recents),
                        _ => None,
                    };
                    if let Some(key) = key.filter(|_| down) {
                        out.push(Command::Key { key });
                    }
                }
                Action::Cancel => {
                    self.stroke = None;
                    self.alt = false;
                    self.scroll = (0, 0);
                }
                Action::Text { .. } => {}
            }
        }
        flush_text(&mut text, &mut out);
        out
    }
}

fn flush_text(units: &mut Vec<u16>, out: &mut Vec<Command>) {
    if units.is_empty() {
        return;
    }
    let text = String::from_utf16_lossy(units)
        .chars()
        .take(MAX_TEXT)
        .collect();
    units.clear();
    out.push(Command::Text { text });
}

/// Каждая вторая точка пути, концы на месте.
fn thin(points: &mut Vec<[i32; 2]>) {
    let last = points.last().copied();
    let mut index = 0;
    points.retain(|_| {
        index += 1;
        index % 2 == 1
    });
    if points.last().copied() != last {
        points.extend(last);
    }
}

fn finish(mut stroke: Stroke, now: Instant) -> Command {
    let held = now.saturating_duration_since(stroke.started);
    let held_ms = held.as_millis().min(u128::from(MAX_STROKE_MS)) as u64;
    if !stroke.moved {
        stroke.points.truncate(1);
        let ms = if held >= LONG_PRESS {
            held_ms.max(LONG_PRESS_MS)
        } else {
            TAP_MS
        };
        return Command::Stroke {
            points: stroke.points,
            ms,
        };
    }
    while stroke.points.len() > MAX_POINTS {
        thin(&mut stroke.points);
    }
    Command::Stroke {
        points: stroke.points,
        ms: held_ms.max(100),
    }
}

/// Кадр Android (`RGBA_8888`, строки с отступом `stride`) → [`Image`] (BGRX). `None` — буфер меньше заявленного.
pub fn from_rgba(data: &[u8], width: u32, height: u32, stride: usize) -> Option<Image> {
    let (w, h) = (width as usize, height as usize);
    let row = w.checked_mul(4)?;
    if w == 0 || h == 0 || w > 8192 || h > 8192 || stride < row {
        return None;
    }
    // Последняя строка может быть без отступа.
    if data.len() < stride.checked_mul(h - 1)?.checked_add(row)? {
        return None;
    }
    let mut pixels = Vec::with_capacity(row * h);
    for y in 0..h {
        for p in data[y * stride..y * stride + row].as_chunks::<4>().0 {
            pixels.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
    }
    Some(Image {
        width,
        height,
        pixels,
    })
}

/// Плитка из [`Image`] в порядке байтов `ARGB_8888` Android (R, G, B, A). `None` — плитка выходит за снимок.
pub fn rgba_tile(image: &Image, rect: Rect) -> Option<Vec<u8>> {
    if rect.w == 0
        || rect.h == 0
        || rect.x.checked_add(rect.w)? > image.width
        || rect.y.checked_add(rect.h)? > image.height
    {
        return None;
    }
    let stride = image.width as usize * 4;
    let row = rect.w as usize * 4;
    let mut out = Vec::with_capacity(row * rect.h as usize);
    for y in rect.y..rect.y + rect.h {
        let from = y as usize * stride + rect.x as usize * 4;
        for p in image.pixels.get(from..from + row)?.as_chunks::<4>().0 {
            out.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
    }
    Some(out)
}

struct Active {
    id: u32,
    link: Arc<Link>,
    touch: Touch,
}

struct Inner<B> {
    bridge: B,
    active: Mutex<Option<Active>>,
}

impl<B> Inner<B> {
    fn active(&self) -> MutexGuard<'_, Option<Active>> {
        self.active.lock().expect("phone session lock")
    }

    /// Номер запроса, по которому разрешили и захват ещё идёт.
    fn granted(&self) -> Option<u32> {
        self.active()
            .as_ref()
            .filter(|a| a.link.consent() == Consent::Granted && a.link.alive())
            .map(|a| a.id)
    }
}

/// Телефон как управляемое устройство.
pub struct Phone<B: PhoneBridge>(Arc<Inner<B>>);

impl<B: PhoneBridge> Phone<B> {
    pub fn new(bridge: B) -> Self {
        Phone(Arc::new(Inner {
            bridge,
            active: Mutex::new(None),
        }))
    }
}

struct PhoneBanner<B: PhoneBridge> {
    inner: Arc<Inner<B>>,
    id: u32,
    link: Arc<Link>,
}

impl<B: PhoneBridge> Banner for PhoneBanner<B> {
    fn alive(&self) -> bool {
        self.link.alive()
    }
    fn consent(&self) -> Consent {
        self.link.consent()
    }
}

impl<B: PhoneBridge> Drop for PhoneBanner<B> {
    fn drop(&mut self) {
        {
            let mut active = self.inner.active();
            if active.as_ref().is_some_and(|a| a.id == self.id) {
                *active = None;
            }
        }
        // Без замка: мост может позвать обратно.
        self.inner.bridge.stop(self.id);
    }
}

impl<B: PhoneBridge> Backend for Phone<B> {
    fn supported(&self) -> bool {
        self.0.bridge.available()
    }

    fn phone(&self) -> bool {
        true
    }

    fn missing(&self) -> Option<&'static str> {
        self.0.bridge.missing()
    }

    fn monitors(&self) -> Vec<Monitor> {
        self.0
            .bridge
            .screen()
            .map(|(w, h)| Monitor {
                x: 0,
                y: 0,
                w: w as i32,
                h: h as i32,
                primary: true,
            })
            .into_iter()
            .collect()
    }

    fn capture(&self, _: &Monitor) -> Option<Image> {
        let id = self.0.granted()?;
        self.0.bridge.grab(id)
    }

    fn encode_jpeg(&self, image: &Image, rect: Rect, quality: i32) -> Option<Vec<u8>> {
        self.0.bridge.encode_jpeg(image, rect, quality)
    }

    fn input(&self, actions: &[Action]) {
        let Some(screen) = self.0.bridge.screen() else {
            return;
        };
        let (id, commands) = {
            let mut active = self.0.active();
            let Some(active) = active
                .as_mut()
                .filter(|a| a.link.consent() == Consent::Granted && a.link.alive())
            else {
                return;
            };
            (
                active.id,
                active.touch.apply(actions, Instant::now(), screen),
            )
        };
        for command in &commands {
            self.0.bridge.act(id, command);
        }
    }

    /// Здесь это не плашка, а вопрос человеку: знак на экране и «Отключить» появляются после его согласия.
    fn banner(
        &self,
        controller: &str,
        on_disconnect: Box<dyn Fn() + Send + Sync>,
    ) -> Option<Box<dyn Banner>> {
        let link = Arc::new(Link::new(on_disconnect));
        let id = self
            .0
            .bridge
            .ask(&shown_name(controller), Arc::clone(&link))?;
        *self.0.active() = Some(Active {
            id,
            link: Arc::clone(&link),
            touch: Touch::default(),
        });
        Some(Box::new(PhoneBanner {
            inner: Arc::clone(&self.0),
            id,
            link,
        }))
    }
}

impl<B: PhoneBridge> PhoneBridge for Arc<B> {
    fn available(&self) -> bool {
        (**self).available()
    }
    fn missing(&self) -> Option<&'static str> {
        (**self).missing()
    }
    fn screen(&self) -> Option<(u32, u32)> {
        (**self).screen()
    }
    fn ask(&self, controller: &str, link: Arc<Link>) -> Option<u32> {
        (**self).ask(controller, link)
    }
    fn stop(&self, id: u32) {
        (**self).stop(id);
    }
    fn grab(&self, id: u32) -> Option<Image> {
        (**self).grab(id)
    }
    fn encode_jpeg(&self, image: &Image, rect: Rect, quality: i32) -> Option<Vec<u8>> {
        (**self).encode_jpeg(image, rect, quality)
    }
    fn act(&self, id: u32, command: &Command) {
        (**self).act(id, command);
    }
}

struct FakeAsk {
    id: u32,
    controller: String,
    link: Arc<Link>,
}

/// «Телефон» для тестов: ничего в системе не делает. Отвечает тест ([`FakePhone::allow`]) или, в e2e, файл.
pub struct FakePhone {
    size: Mutex<(u32, u32)>,
    ask: Arc<Mutex<Option<FakeAsk>>>,
    next: AtomicU32,
    pub asked: AtomicUsize,
    pub grabs: AtomicUsize,
    mark: AtomicU8,
    missing: Mutex<Option<&'static str>>,
    commands: Mutex<Vec<Value>>,
    /// Команды дописываются сюда строками JSON.
    log: Option<PathBuf>,
    /// e2e: в файле `allow`, `deny` или `stop` («Отключить») — вместо человека за телефоном.
    answers: Option<PathBuf>,
}

impl FakePhone {
    pub fn new(log: Option<PathBuf>, answers: Option<PathBuf>) -> Self {
        FakePhone {
            size: Mutex::new((360, 800)),
            ask: Default::default(),
            next: AtomicU32::new(0),
            asked: AtomicUsize::new(0),
            grabs: AtomicUsize::new(0),
            mark: AtomicU8::new(0),
            missing: Mutex::new(None),
            commands: Mutex::new(Vec::new()),
            log,
            answers,
        }
    }

    fn link(&self) -> Option<Arc<Link>> {
        self.ask
            .lock()
            .expect("fake phone")
            .as_ref()
            .map(|a| Arc::clone(&a.link))
    }

    /// Имя устройства в вопросе, который сейчас на экране (или идущего сеанса).
    pub fn controller(&self) -> Option<String> {
        self.ask
            .lock()
            .expect("fake phone")
            .as_ref()
            .map(|a| a.controller.clone())
    }

    pub fn allow(&self) {
        if let Some(link) = self.link() {
            link.granted();
        }
    }

    pub fn decline(&self) {
        if let Some(link) = self.link() {
            link.declined();
        }
    }

    pub fn disconnect(&self) {
        if let Some(link) = self.link() {
            link.disconnect();
        }
    }

    /// Система отозвала захват экрана.
    pub fn lose(&self) {
        if let Some(link) = self.link() {
            link.lost();
        }
    }

    pub fn set_missing(&self, code: Option<&'static str>) {
        *self.missing.lock().expect("fake phone") = code;
    }

    pub fn rotate(&self) {
        let mut size = self.size.lock().expect("fake phone");
        *size = (size.1, size.0);
    }

    pub fn change_screen(&self) {
        self.mark.fetch_add(1, Ordering::SeqCst);
    }

    pub fn commands(&self) -> Vec<Value> {
        self.commands.lock().expect("fake phone").clone()
    }
}

impl PhoneBridge for FakePhone {
    fn available(&self) -> bool {
        true
    }

    fn missing(&self) -> Option<&'static str> {
        *self.missing.lock().expect("fake phone")
    }

    fn screen(&self) -> Option<(u32, u32)> {
        Some(*self.size.lock().expect("fake phone"))
    }

    fn ask(&self, controller: &str, link: Arc<Link>) -> Option<u32> {
        let id = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        self.asked.fetch_add(1, Ordering::SeqCst);
        if let Some(path) = &self.answers {
            // Прежний ответ не в счёт: спрашивают заново.
            let _ = std::fs::remove_file(path);
            let (path, link, current) = (path.clone(), Arc::clone(&link), Arc::clone(&self.ask));
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(100));
                if !current
                    .lock()
                    .expect("fake phone")
                    .as_ref()
                    .is_some_and(|a| a.id == id)
                {
                    break;
                }
                match std::fs::read_to_string(&path).unwrap_or_default().trim() {
                    "allow" => link.granted(),
                    "deny" => link.declined(),
                    "stop" => {
                        link.disconnect();
                        break;
                    }
                    _ => {}
                }
            });
        }
        *self.ask.lock().expect("fake phone") = Some(FakeAsk {
            id,
            controller: controller.to_string(),
            link,
        });
        Some(id)
    }

    fn stop(&self, id: u32) {
        let mut ask = self.ask.lock().expect("fake phone");
        if ask.as_ref().is_some_and(|a| a.id == id) {
            *ask = None;
        }
    }

    fn grab(&self, _: u32) -> Option<Image> {
        self.grabs.fetch_add(1, Ordering::SeqCst);
        let (width, height) = self.screen()?;
        let mut pixels = vec![0; (width * height * 4) as usize];
        pixels[0] = self.mark.load(Ordering::SeqCst);
        Some(Image {
            width,
            height,
            pixels,
        })
    }

    fn encode_jpeg(&self, image: &Image, rect: Rect, quality: i32) -> Option<Vec<u8>> {
        super::backend::Fake::new(None).encode_jpeg(image, rect, quality)
    }

    fn act(&self, _: u32, command: &Command) {
        let value = serde_json::json!(command);
        if let Some(path) = &self.log {
            use std::io::Write;
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
            {
                let _ = writeln!(file, "{value}");
            }
        }
        self.commands.lock().expect("fake phone").push(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: (u32, u32) = (720, 1600);

    fn button(button: Button, down: bool) -> Action {
        Action::Button { button, down }
    }

    fn at(x: i32, y: i32) -> Action {
        Action::Move { x, y }
    }

    #[test]
    fn a_click_is_a_tap_and_a_drag_is_a_stroke_after_release() {
        let mut touch = Touch::default();
        let t = Instant::now();
        let left_down = button(Button::Left, true);
        let left_up = button(Button::Left, false);
        assert!(touch.apply(&[at(10, 20), left_down], t, SCREEN).is_empty());
        // Дрожь в пределах пары точек — всё равно касание.
        assert_eq!(
            touch.apply(&[at(14, 22), left_up], t, SCREEN),
            vec![Command::Stroke {
                points: vec![[10, 20]],
                ms: TAP_MS
            }]
        );
        // Долго держали на месте — долгое нажатие.
        touch.apply(&[at(10, 20), left_down], t, SCREEN);
        assert_eq!(
            touch.apply(&[left_up], t + Duration::from_millis(900), SCREEN),
            vec![Command::Stroke {
                points: vec![[10, 20]],
                ms: 900
            }]
        );
        touch.apply(&[at(100, 900), left_down], t, SCREEN);
        touch.apply(&[at(100, 700)], t, SCREEN);
        assert_eq!(
            touch.apply(
                &[at(100, 300), left_up],
                t + Duration::from_millis(250),
                SCREEN
            ),
            vec![Command::Stroke {
                points: vec![[100, 900], [100, 700], [100, 300]],
                ms: 250
            }]
        );
        // Отпускание без нажатия ничего не делает.
        assert!(touch.apply(&[left_up], t, SCREEN).is_empty());
    }

    #[test]
    fn a_forced_release_never_completes_a_gesture() {
        let mut touch = Touch::default();
        let t = Instant::now();
        touch.apply(&[at(10, 20), button(Button::Left, true)], t, SCREEN);
        let out = touch.apply(
            &[at(300, 20), Action::Cancel, button(Button::Left, false)],
            t,
            SCREEN,
        );
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn long_paths_are_thinned_and_keep_their_ends() {
        let mut touch = Touch::default();
        let t = Instant::now();
        touch.apply(&[at(0, 0), button(Button::Left, true)], t, SCREEN);
        for x in 1..500 {
            touch.apply(&[at(x, 0)], t, SCREEN);
        }
        let out = touch.apply(&[button(Button::Left, false)], t, SCREEN);
        let Command::Stroke { points, ms } = &out[0] else {
            panic!("{out:?}");
        };
        assert!(points.len() <= MAX_POINTS && points.len() > 2);
        assert_eq!((points[0], *points.last().unwrap()), ([0, 0], [499, 0]));
        assert_eq!(*ms, 100);
    }

    #[test]
    fn right_button_wheel_and_keys_become_phone_actions() {
        let mut touch = Touch::default();
        let t = Instant::now();
        assert_eq!(
            touch.apply(&[at(5, 6), button(Button::Right, true)], t, SCREEN),
            vec![Command::Stroke {
                points: vec![[5, 6]],
                ms: LONG_PRESS_MS
            }]
        );
        // Мелкая прокрутка копится, чтобы не превратиться в касание; колесо «вниз» ведёт палец вверх.
        let wheel = Action::Wheel { dx: 0, dy: -30 };
        assert!(touch.apply(&[wheel], t, SCREEN).is_empty());
        assert_eq!(
            touch.apply(&[wheel], t, SCREEN),
            vec![Command::Scroll {
                x: 5,
                y: 6,
                dx: 0,
                dy: -60
            }]
        );
        assert_eq!(
            touch.apply(&[Action::Wheel { dx: 120, dy: 0 }], t, SCREEN),
            vec![Command::Scroll {
                x: 5,
                y: 6,
                dx: -120,
                dy: 0
            }]
        );
        let key = |scan, extended, down| Action::Key {
            scan,
            extended,
            down,
        };
        let tap = |touch: &mut Touch, scan, extended| {
            touch.apply(
                &[key(scan, extended, true), key(scan, extended, false)],
                t,
                SCREEN,
            )
        };
        let one = |key| vec![Command::Key { key }];
        assert_eq!(tap(&mut touch, 0x01, false), one(PhoneKey::Back));
        assert_eq!(tap(&mut touch, 0x5B, true), one(PhoneKey::Home));
        assert_eq!(tap(&mut touch, 0x1C, false), one(PhoneKey::Enter));
        assert_eq!(tap(&mut touch, 0x0E, false), one(PhoneKey::Backspace));
        assert_eq!(tap(&mut touch, 0x53, true), one(PhoneKey::Delete));
        // Tab сам по себе телефону нечем нажать; с Alt — список недавних.
        assert!(tap(&mut touch, 0x0F, false).is_empty());
        let out = touch.apply(
            &[
                key(0x38, false, true),
                key(0x0F, false, true),
                key(0x0F, false, false),
                key(0x38, false, false),
            ],
            t,
            SCREEN,
        );
        assert_eq!(out, one(PhoneKey::Recents));
    }

    #[test]
    fn the_name_in_the_question_is_short_and_cannot_reorder_it() {
        assert_eq!(shown_name("Ноутбук"), "Ноутбук");
        assert_eq!(
            shown_name(" Мама\n\nРазрешить\u{202E}не\u{200F} "),
            "МамаРазрешитьне"
        );
        assert_eq!(shown_name(&"я".repeat(200)), format!("{}…", "я".repeat(40)));
        assert_eq!(shown_name("\u{2066}\t"), "Без имени");
    }

    /// Начатый жест переживает конец сеанса, поэтому он короткий, сколько бы кнопку ни держали.
    #[test]
    fn a_gesture_is_never_long() {
        let mut touch = Touch::default();
        let t = Instant::now();
        for moved in [false, true] {
            touch.apply(&[at(10, 20), button(Button::Left, true)], t, SCREEN);
            if moved {
                touch.apply(&[at(300, 20)], t, SCREEN);
            }
            let out = touch.apply(
                &[button(Button::Left, false)],
                t + Duration::from_secs(20),
                SCREEN,
            );
            assert!(
                matches!(out[..], [Command::Stroke { ms: 1500, .. }]),
                "{out:?}"
            );
        }
    }

    #[test]
    fn typed_text_is_joined() {
        let mut touch = Touch::default();
        let actions: Vec<Action> = "Жи \u{1F600}"
            .encode_utf16()
            .map(|unit| Action::Text { unit })
            .collect();
        assert_eq!(
            touch.apply(&actions, Instant::now(), SCREEN),
            vec![Command::Text {
                text: "Жи \u{1F600}".into()
            }]
        );
    }

    #[test]
    fn android_pixels_are_converted_both_ways_and_short_buffers_refused() {
        // 2×2, строки по 12 байт (4 лишних), последняя без отступа.
        let data = [
            1, 2, 3, 4, 5, 6, 7, 8, 0, 0, 0, 0, //
            9, 10, 11, 12, 13, 14, 15, 16,
        ];
        let image = from_rgba(&data, 2, 2, 12).unwrap();
        assert_eq!(&image.pixels[..8], &[3, 2, 1, 255, 7, 6, 5, 255]);
        assert!(from_rgba(&data[..19], 2, 2, 12).is_none());
        assert!(from_rgba(&data, 2, 2, 4).is_none());
        assert!(from_rgba(&data, 0, 2, 12).is_none());
        let rect = Rect {
            x: 1,
            y: 1,
            w: 1,
            h: 1,
        };
        assert_eq!(rgba_tile(&image, rect).unwrap(), vec![13, 14, 15, 255]);
        assert!(rgba_tile(&image, Rect { x: 2, ..rect }).is_none());
    }
}
