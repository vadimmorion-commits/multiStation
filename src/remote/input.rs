//! Ввод управляющего: события из браузера → действия на компьютере. Здесь же учёт зажатых клавиш и кнопок,
//! чтобы при конце сеанса или обрыве связи всё было отпущено.

use super::backend::{Action, Button, Monitor};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Событий в одной посылке не больше.
pub const MAX_EVENTS: usize = 256;
const MAX_WHEEL: i32 = 1200;
/// Знаков в одном тексте не больше.
const MAX_TEXT: usize = 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum InputEvent {
    /// `x`, `y` — доли ширины и высоты показываемого монитора (0..1).
    Move { x: f64, y: f64 },
    Button {
        b: Button,
        down: bool,
        x: f64,
        y: f64,
    },
    Wheel {
        #[serde(default)]
        dx: i32,
        #[serde(default)]
        dy: i32,
    },
    /// `code` — `KeyboardEvent.code` (физическая клавиша; раскладка — управляемого компьютера).
    Key { code: String, down: bool },
    /// Готовый текст с экранной клавиатуры телефона: раскладка управляемого компьютера на него не влияет.
    Text { text: String },
    /// Отпустить всё (окно управляющего потеряло фокус).
    Release,
}

/// Точка монитора в координатах всего рабочего стола.
fn point(monitor: &Monitor, x: f64, y: f64) -> Option<(i32, i32)> {
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    let axis = |at: f64, origin: i32, size: i32| {
        origin + (at.clamp(0.0, 1.0) * f64::from((size - 1).max(0))).round() as i32
    };
    Some((axis(x, monitor.x, monitor.w), axis(y, monitor.y, monitor.h)))
}

/// Что сейчас зажато по воле управляющего.
#[derive(Default)]
pub struct Held {
    keys: BTreeSet<(u16, bool)>,
    buttons: BTreeSet<Button>,
}

impl Held {
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty() && self.buttons.is_empty()
    }

    /// Действия для одного события. Отпускание незажатого и неизвестная клавиша пропускаются.
    pub fn apply(&mut self, event: &InputEvent, monitor: &Monitor) -> Vec<Action> {
        match event {
            InputEvent::Move { x, y } => point(monitor, *x, *y)
                .map(|(x, y)| vec![Action::Move { x, y }])
                .unwrap_or_default(),
            InputEvent::Button { b, down, x, y } => {
                let at = point(monitor, *x, *y);
                // Нажать непонятно где нельзя, а отпустить надо и так: иначе кнопка осталась бы зажатой до конца
                // сеанса.
                if at.is_none() && *down {
                    return Vec::new();
                }
                let known = if *down {
                    self.buttons.insert(*b);
                    true
                } else {
                    self.buttons.remove(b)
                };
                let mut out: Vec<Action> =
                    at.map(|(x, y)| Action::Move { x, y }).into_iter().collect();
                if known {
                    out.push(Action::Button {
                        button: *b,
                        down: *down,
                    });
                }
                out
            }
            InputEvent::Wheel { dx, dy } => vec![Action::Wheel {
                dx: (*dx).clamp(-MAX_WHEEL, MAX_WHEEL),
                dy: (*dy).clamp(-MAX_WHEEL, MAX_WHEEL),
            }],
            InputEvent::Key { code, down } => {
                let Some((scan, extended)) = scan_code(code) else {
                    // Отпустили клавишу, которую браузер не назвал: неизвестно, какую, — отпускаются все. Отпускание
                    // названной, но незнакомой клавиши ничего не значит: её и не нажимали.
                    if !*down && matches!(code.as_str(), "" | "Unidentified") {
                        return self.release_keys();
                    }
                    return Vec::new();
                };
                if *down {
                    self.keys.insert((scan, extended));
                } else if !self.keys.remove(&(scan, extended)) {
                    return Vec::new();
                }
                vec![Action::Key {
                    scan,
                    extended,
                    down: *down,
                }]
            }
            // Управляющие знаки не набираются: для Enter и Tab есть клавиши.
            InputEvent::Text { text } => text
                .chars()
                .filter(|c| !c.is_control())
                .take(MAX_TEXT)
                .collect::<String>()
                .encode_utf16()
                .map(|unit| Action::Text { unit })
                .collect(),
            InputEvent::Release => self.release(),
        }
    }

    fn release_keys(&mut self) -> Vec<Action> {
        std::mem::take(&mut self.keys)
            .into_iter()
            .map(|(scan, extended)| Action::Key {
                scan,
                extended,
                down: false,
            })
            .collect()
    }

    /// Отпускает всё зажатое. Перед кнопками мыши — [`Action::Cancel`]: это не щелчок и не конец перетаскивания.
    pub fn release(&mut self) -> Vec<Action> {
        let keys = self.release_keys();
        let buttons = std::mem::take(&mut self.buttons);
        (!buttons.is_empty())
            .then_some(Action::Cancel)
            .into_iter()
            .chain(buttons.into_iter().map(|button| Action::Button {
                button,
                down: false,
            }))
            .chain(keys)
            .collect()
    }
}

/// Скан-код набора 1 и признак расширенной клавиши.
pub fn scan_code(code: &str) -> Option<(u16, bool)> {
    const MAIN: &[(&str, u16)] = &[
        ("Escape", 0x01),
        ("Digit1", 0x02),
        ("Digit2", 0x03),
        ("Digit3", 0x04),
        ("Digit4", 0x05),
        ("Digit5", 0x06),
        ("Digit6", 0x07),
        ("Digit7", 0x08),
        ("Digit8", 0x09),
        ("Digit9", 0x0A),
        ("Digit0", 0x0B),
        ("Minus", 0x0C),
        ("Equal", 0x0D),
        ("Backspace", 0x0E),
        ("Tab", 0x0F),
        ("KeyQ", 0x10),
        ("KeyW", 0x11),
        ("KeyE", 0x12),
        ("KeyR", 0x13),
        ("KeyT", 0x14),
        ("KeyY", 0x15),
        ("KeyU", 0x16),
        ("KeyI", 0x17),
        ("KeyO", 0x18),
        ("KeyP", 0x19),
        ("BracketLeft", 0x1A),
        ("BracketRight", 0x1B),
        ("Enter", 0x1C),
        ("ControlLeft", 0x1D),
        ("KeyA", 0x1E),
        ("KeyS", 0x1F),
        ("KeyD", 0x20),
        ("KeyF", 0x21),
        ("KeyG", 0x22),
        ("KeyH", 0x23),
        ("KeyJ", 0x24),
        ("KeyK", 0x25),
        ("KeyL", 0x26),
        ("Semicolon", 0x27),
        ("Quote", 0x28),
        ("Backquote", 0x29),
        ("ShiftLeft", 0x2A),
        ("Backslash", 0x2B),
        ("KeyZ", 0x2C),
        ("KeyX", 0x2D),
        ("KeyC", 0x2E),
        ("KeyV", 0x2F),
        ("KeyB", 0x30),
        ("KeyN", 0x31),
        ("KeyM", 0x32),
        ("Comma", 0x33),
        ("Period", 0x34),
        ("Slash", 0x35),
        ("ShiftRight", 0x36),
        ("NumpadMultiply", 0x37),
        ("AltLeft", 0x38),
        ("Space", 0x39),
        ("CapsLock", 0x3A),
        ("F1", 0x3B),
        ("F2", 0x3C),
        ("F3", 0x3D),
        ("F4", 0x3E),
        ("F5", 0x3F),
        ("F6", 0x40),
        ("F7", 0x41),
        ("F8", 0x42),
        ("F9", 0x43),
        ("F10", 0x44),
        ("ScrollLock", 0x46),
        ("Numpad7", 0x47),
        ("Numpad8", 0x48),
        ("Numpad9", 0x49),
        ("NumpadSubtract", 0x4A),
        ("Numpad4", 0x4B),
        ("Numpad5", 0x4C),
        ("Numpad6", 0x4D),
        ("NumpadAdd", 0x4E),
        ("Numpad1", 0x4F),
        ("Numpad2", 0x50),
        ("Numpad3", 0x51),
        ("Numpad0", 0x52),
        ("NumpadDecimal", 0x53),
        ("IntlBackslash", 0x56),
        ("F11", 0x57),
        ("F12", 0x58),
    ];
    const EXTENDED: &[(&str, u16)] = &[
        ("NumpadEnter", 0x1C),
        ("ControlRight", 0x1D),
        ("NumpadDivide", 0x35),
        ("PrintScreen", 0x37),
        ("AltRight", 0x38),
        ("NumLock", 0x45),
        ("Home", 0x47),
        ("ArrowUp", 0x48),
        ("PageUp", 0x49),
        ("ArrowLeft", 0x4B),
        ("ArrowRight", 0x4D),
        ("End", 0x4F),
        ("ArrowDown", 0x50),
        ("PageDown", 0x51),
        ("Insert", 0x52),
        ("Delete", 0x53),
        ("MetaLeft", 0x5B),
        ("MetaRight", 0x5C),
        ("ContextMenu", 0x5D),
    ];
    let find = |table: &[(&str, u16)]| table.iter().find(|(n, _)| *n == code).map(|(_, s)| *s);
    find(MAIN)
        .map(|s| (s, false))
        .or_else(|| find(EXTENDED).map(|s| (s, true)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITOR: Monitor = Monitor {
        x: -1920,
        y: 0,
        w: 1920,
        h: 1080,
        primary: false,
    };

    fn key(code: &str, down: bool) -> InputEvent {
        InputEvent::Key {
            code: code.into(),
            down,
        }
    }

    #[test]
    fn positions_are_mapped_to_the_shown_monitor() {
        let mut held = Held::default();
        assert_eq!(
            held.apply(&InputEvent::Move { x: 0.0, y: 0.0 }, &MONITOR),
            vec![Action::Move { x: -1920, y: 0 }]
        );
        assert_eq!(
            held.apply(&InputEvent::Move { x: 2.0, y: 1.0 }, &MONITOR),
            vec![Action::Move { x: -1, y: 1079 }]
        );
        assert!(held
            .apply(
                &InputEvent::Move {
                    x: f64::NAN,
                    y: 0.0
                },
                &MONITOR
            )
            .is_empty());
    }

    #[test]
    fn text_is_typed_as_utf16_without_control_characters() {
        let mut held = Held::default();
        let out = held.apply(
            &InputEvent::Text {
                text: "Жя\n\u{1F600}".into(),
            },
            &MONITOR,
        );
        let units: Vec<u16> = "Жя\u{1F600}".encode_utf16().collect();
        assert_eq!(
            out,
            units
                .into_iter()
                .map(|unit| Action::Text { unit })
                .collect::<Vec<_>>()
        );
        assert!(held.is_empty());
    }

    #[test]
    fn a_release_with_a_bad_point_or_an_unnamed_key_is_not_lost() {
        let mut held = Held::default();
        let button = |down, x| InputEvent::Button {
            b: Button::Left,
            down,
            x,
            y: 0.5,
        };
        assert!(held.apply(&button(true, f64::NAN), &MONITOR).is_empty());
        held.apply(&button(true, 0.5), &MONITOR);
        assert_eq!(
            held.apply(&button(false, f64::INFINITY), &MONITOR),
            vec![Action::Button {
                button: Button::Left,
                down: false
            }]
        );
        held.apply(&key("ShiftLeft", true), &MONITOR);
        assert!(held
            .apply(&key("AudioVolumeUp", false), &MONITOR)
            .is_empty());
        assert_eq!(held.apply(&key("Unidentified", false), &MONITOR).len(), 1);
        assert!(held.is_empty());
    }

    #[test]
    fn everything_held_is_released_once() {
        let mut held = Held::default();
        held.apply(&key("ShiftLeft", true), &MONITOR);
        held.apply(&key("MetaLeft", true), &MONITOR);
        held.apply(
            &InputEvent::Button {
                b: Button::Left,
                down: true,
                x: 0.5,
                y: 0.5,
            },
            &MONITOR,
        );
        // Отпускание того, что не нажимали, не подаётся.
        assert!(held.apply(&key("KeyA", false), &MONITOR).is_empty());
        assert!(held.apply(&key("NoSuchKey", true), &MONITOR).is_empty());
        let up = held.release();
        assert_eq!(up.len(), 4, "{up:?}");
        assert_eq!(up[0], Action::Cancel);
        assert!(up[1..].iter().all(|a| matches!(
            a,
            Action::Key { down: false, .. } | Action::Button { down: false, .. }
        )));
        assert!(held.is_empty() && held.release().is_empty());
    }
}
