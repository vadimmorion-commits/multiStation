//! Вывод звука. Проигрыватель знает только эти два интерфейса: WASAPI есть сейчас, ASIO подключается так же
//! (`Backend` со списком драйверов и `Sink`, принимающий те же 32-битные отсчёты).

use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub default: bool,
}

/// Чего хочет файл.
#[derive(Clone, Copy, Debug)]
pub struct Want {
    pub rate: u32,
    pub channels: u16,
    pub bits: u16,
}

/// Что на самом деле получило устройство.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Opened {
    pub device: String,
    pub exclusive: bool,
    pub rate: u32,
    pub channels: u16,
    pub bits: u16,
    /// Почему не так, как просили: `""`, `busy` или `format` (монопольный режим не открылся, играет через микшер).
    pub fallback: &'static str,
}

pub trait Sink {
    fn opened(&self) -> &Opened;
    /// Берёт сколько влезает в буфер устройства и возвращает число принятых кадров (0 — подождать).
    fn push(&mut self, samples: &[i32]) -> Result<usize, String>;
    /// Кадры, принятые, но ещё не прозвучавшие.
    fn pending(&self) -> Result<u64, String>;
}

pub trait Backend {
    fn devices(&self) -> Result<Vec<DeviceInfo>, String>;
    /// `device` — id из `devices()`, пустая строка — устройство по умолчанию.
    fn open(&self, device: &str, exclusive: bool, want: Want) -> Result<Box<dyn Sink>, String>;
}

/// Вывод «в никуда» со скоростью настоящего устройства: для тестов без звука.
#[cfg(any(test, feature = "dev-unofficial"))]
pub mod null {
    use super::*;

    pub struct NullSink {
        opened: Opened,
        started: Option<std::time::Instant>,
        written: u64,
    }

    impl NullSink {
        pub fn new(exclusive: bool, want: Want) -> Self {
            Self {
                opened: Opened {
                    device: "null".into(),
                    exclusive,
                    rate: want.rate,
                    channels: want.channels,
                    bits: want.bits,
                    fallback: "",
                },
                started: None,
                written: 0,
            }
        }
        fn played(&self) -> u64 {
            self.started.map_or(0, |s| {
                ((s.elapsed().as_secs_f64() * f64::from(self.opened.rate)) as u64).min(self.written)
            })
        }
    }

    impl Sink for NullSink {
        fn opened(&self) -> &Opened {
            &self.opened
        }
        fn push(&mut self, samples: &[i32]) -> Result<usize, String> {
            self.started.get_or_insert_with(std::time::Instant::now);
            let room =
                u64::from(self.opened.rate / 10).saturating_sub(self.written - self.played());
            let frames = (samples.len() / usize::from(self.opened.channels)).min(room as usize);
            self.written += frames as u64;
            Ok(frames)
        }
        fn pending(&self) -> Result<u64, String> {
            Ok(self.written - self.played())
        }
    }
}
