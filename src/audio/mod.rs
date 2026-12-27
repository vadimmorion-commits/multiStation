//! Свой проигрыватель музыки на ПК (Windows): файл декодируется узлом и отдаётся звуковому устройству напрямую,
//! как в аудиофильских проигрывателях. В браузере и на Android музыка по-прежнему играет средствами страницы.

pub mod api;
pub mod decode;
pub mod output;
#[cfg(windows)]
mod wasapi;

use output::{Opened, Sink, Want};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Status {
    /// `idle`, `playing`, `ended` или `error`.
    pub state: &'static str,
    pub session: u64,
    pub media_id: String,
    pub position: f64,
    pub source: Option<decode::Info>,
    pub output: Option<Opened>,
    /// Отсчёты файла доходят до устройства без изменений.
    pub bit_perfect: bool,
    pub error: String,
}

pub struct Request {
    pub media_id: String,
    pub path: PathBuf,
    pub device: String,
    pub exclusive: bool,
    pub position: f64,
}

struct Running {
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<()>,
}

#[derive(Default)]
pub struct Player {
    running: Mutex<(u64, Option<Running>)>,
    status: Arc<Mutex<Status>>,
    volume: Arc<AtomicU32>,
}

pub fn player() -> &'static Player {
    static PLAYER: OnceLock<Player> = OnceLock::new();
    PLAYER.get_or_init(Player::default)
}

impl Player {
    pub fn status(&self) -> Status {
        let mut s = self
            .status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if s.state.is_empty() {
            s.state = "idle";
        }
        s
    }

    pub fn set_volume(&self, percent: u32) {
        self.volume.store(percent.min(100), Ordering::Relaxed);
    }

    /// Останавливает прежний звук и ждёт, пока устройство освободится.
    pub fn stop(&self) {
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        Self::halt(&mut running.1);
        let mut s = self.status.lock().unwrap_or_else(|e| e.into_inner());
        s.state = "idle";
    }

    fn halt(slot: &mut Option<Running>) {
        if let Some(r) = slot.take() {
            r.stop.store(true, Ordering::Relaxed);
            let _ = r.thread.join();
        }
    }

    /// Начинает играть (перемотка и «продолжить» — это тот же вызов с другим местом).
    pub fn play(&self, request: Request) -> Status {
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        Self::halt(&mut running.1);
        running.0 += 1;
        let session = running.0;
        let start = Status {
            state: "playing",
            session,
            media_id: request.media_id.clone(),
            position: request.position,
            ..Default::default()
        };
        *self.status.lock().unwrap_or_else(|e| e.into_inner()) = start.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let (flag, status, volume) = (stop.clone(), self.status.clone(), self.volume.clone());
        let thread = std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                let update = |f: &dyn Fn(&mut Status)| {
                    f(&mut status.lock().unwrap_or_else(|e| e.into_inner()));
                };
                let result = run(&request, &flag, &volume, &update);
                if !flag.load(Ordering::Relaxed) {
                    update(&|s| match &result {
                        Ok(()) => s.state = "ended",
                        Err(e) => {
                            s.state = "error";
                            s.error = e.clone();
                        }
                    });
                }
            });
        match thread {
            Ok(thread) => running.1 = Some(Running { stop, thread }),
            Err(e) => {
                let mut s = self.status.lock().unwrap_or_else(|p| p.into_inner());
                s.state = "error";
                s.error = e.to_string();
            }
        }
        start
    }
}

fn open_sink(device: &str, exclusive: bool, want: Want) -> Result<Box<dyn Sink>, String> {
    #[cfg(any(test, feature = "dev-unofficial"))]
    if device == "null" {
        return Ok(Box::new(output::null::NullSink::new(exclusive, want)));
    }
    #[cfg(windows)]
    {
        use output::Backend;
        wasapi::Wasapi.open(device, exclusive, want)
    }
    #[cfg(not(windows))]
    {
        let _ = (device, exclusive, want);
        Err("unsupported".into())
    }
}

pub fn devices() -> Result<Vec<output::DeviceInfo>, String> {
    #[cfg(windows)]
    {
        use output::Backend;
        wasapi::Wasapi.devices()
    }
    #[cfg(not(windows))]
    Ok(Vec::new())
}

/// Изменить состояние, пока сеанс жив.
type Update<'a> = dyn Fn(&dyn Fn(&mut Status)) + 'a;

fn run(
    request: &Request,
    stop: &AtomicBool,
    volume: &AtomicU32,
    update: &Update,
) -> Result<(), String> {
    let mut source = decode::open(&request.path, request.position)?;
    let info = source.info().clone();
    let want = Want {
        rate: info.rate,
        channels: info.channels,
        bits: info.bits,
    };
    let mut sink = open_sink(&request.device, request.exclusive, want)?;
    let opened = sink.opened().clone();
    let exact = opened.exclusive
        && !info.converted
        && opened.rate == info.rate
        && opened.bits >= info.bits
        && opened.channels == info.channels.max(2);
    update(&|s| {
        s.source = Some(info.clone());
        s.output = Some(opened.clone());
    });
    let channels = usize::from(info.channels);
    let mut chunk = Vec::new();
    let mut at = 0;
    let mut written: u64 = 0;
    let mut finished = false;
    while !stop.load(Ordering::Relaxed) {
        if at >= chunk.len() && !finished {
            finished = !source.read(&mut chunk)?;
            at = 0;
            let percent = volume.load(Ordering::Relaxed);
            if percent < 100 {
                for s in &mut chunk {
                    *s = (i64::from(*s) * i64::from(percent) / 100) as i32;
                }
            }
        }
        let pending = sink.pending()?;
        // Позиция считается по тому, что уже прозвучало; буфер переведён в частоту файла.
        let position =
            request.position + written.saturating_sub(pending) as f64 / f64::from(info.rate);
        let bit_perfect = exact && volume.load(Ordering::Relaxed) == 100;
        update(&|s| {
            s.position = position;
            s.bit_perfect = bit_perfect;
        });
        if finished && at >= chunk.len() {
            if pending == 0 {
                return Ok(());
            }
            // Ждём ровно остаток буфера: дольше в монопольном режиме он может пойти по кругу.
            std::thread::sleep(Duration::from_secs_f64(
                pending as f64 / f64::from(info.rate),
            ));
            return Ok(());
        }
        let frames = sink.push(&chunk[at..])?;
        at += frames * channels;
        written += frames as u64;
        if frames == 0 {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Тихий WAV (одни нули): его можно играть и на настоящем устройстве.
    fn silent_wav(path: &std::path::Path, rate: u32, bits: u16, seconds: f64) {
        let block = u32::from(2 * bits / 8);
        let data = (f64::from(rate) * seconds) as u32 * block;
        let mut w = b"RIFF".to_vec();
        w.extend_from_slice(&(36 + data).to_le_bytes());
        w.extend_from_slice(b"WAVEfmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        for v in [1u16, 2] {
            w.extend_from_slice(&v.to_le_bytes());
        }
        w.extend_from_slice(&rate.to_le_bytes());
        w.extend_from_slice(&(rate * block).to_le_bytes());
        w.extend_from_slice(&(block as u16).to_le_bytes());
        w.extend_from_slice(&bits.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&data.to_le_bytes());
        w.resize(w.len() + data as usize, 0);
        std::fs::write(path, w).unwrap();
    }

    fn wait(player: &Player, done: impl Fn(&Status) -> bool) -> Status {
        for _ in 0..300 {
            let s = player.status();
            if done(&s) {
                return s;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("timeout: {:?}", player.status());
    }

    fn request(path: &std::path::Path, device: &str, exclusive: bool, position: f64) -> Request {
        Request {
            media_id: "m".into(),
            path: path.to_path_buf(),
            device: device.into(),
            exclusive,
            position,
        }
    }

    #[test]
    fn plays_to_the_end_with_position_and_seek() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.wav");
        silent_wav(&file, 96_000, 24, 0.6);
        let player = Player::default();
        player.set_volume(100);
        player.play(request(&file, "null", true, 0.0));
        let s = wait(&player, |s| s.state == "ended");
        let info = s.source.unwrap();
        assert_eq!((info.rate, info.bits, info.channels), (96_000, 24, 2));
        assert!((info.duration - 0.6).abs() < 0.01);
        assert!(s.bit_perfect && s.position > 0.4, "{}", s.position);
        player.play(request(&file, "null", false, 0.4));
        let s = wait(&player, |s| s.state == "ended");
        assert!(
            !s.bit_perfect && s.position >= 0.45 && s.position <= 0.61,
            "{}",
            s.position
        );
        player.play(request(&dir.path().join("no.wav"), "null", false, 0.0));
        assert_eq!(wait(&player, |s| s.state == "error").error, "file_missing");
        player.play(request(&file, "null", false, 0.0));
        player.stop();
        assert_eq!(player.status().state, "idle");
    }

    #[cfg(windows)]
    #[test]
    fn packs_samples_for_the_device() {
        let mut out = [0u8; 12];
        wasapi::pack(&[0x1234_5600, 0x7F00_0000], 1, 2, 24, &mut out);
        assert_eq!(
            out,
            [0x56, 0x34, 0x12, 0x56, 0x34, 0x12, 0, 0, 0x7F, 0, 0, 0x7F]
        );
        let mut out = [0u8; 4];
        wasapi::pack(&[0x1234_0000, -65536], 2, 2, 16, &mut out);
        assert_eq!(out, [0x34, 0x12, 0xFF, 0xFF]);
    }

    /// Форматы, которые делает установленный ffmpeg (без него проверка пропускается).
    #[test]
    fn decodes_common_formats() {
        let Some(ffmpeg) = decode::find_tool("ffmpeg") else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "a.flac", "a.aiff", "a.mp3", "a.m4a", "alac.m4a", "a.ogg", "a.wma", "a.wv",
        ] {
            let file = dir.path().join(name);
            let mut cmd = std::process::Command::new(&ffmpeg);
            cmd.args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=44100:cl=stereo",
                "-t",
                "1",
            ]);
            if name.starts_with("alac") {
                cmd.args(["-c:a", "alac"]);
            }
            if !cmd.arg(&file).status().unwrap().success() {
                continue;
            }
            for start in [0.0, 0.5] {
                let mut source =
                    decode::open(&file, start).unwrap_or_else(|e| panic!("{name}: {e}"));
                assert_eq!(source.info().channels, 2, "{name}");
                let (mut chunk, mut frames) = (Vec::new(), 0);
                while source.read(&mut chunk).unwrap() {
                    frames += chunk.len() / 2;
                }
                let seconds = frames as f64 / f64::from(source.info().rate);
                println!("{name} from {start}: {seconds:.3}s {}", source.info().codec);
                assert!(
                    (seconds - (1.0 - start)).abs() < 0.15,
                    "{name} {start}: {seconds}"
                );
            }
        }
    }

    /// Вручную: `cargo test --lib real_devices -- --ignored --nocapture`. Играет полсекунды тишины.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn real_devices() {
        let dir = tempfile::tempdir().unwrap();
        let player = Player::default();
        player.set_volume(100);
        for device in devices().unwrap() {
            println!("device: {} (default {})", device.name, device.default);
            for (rate, bits, exclusive) in [
                (44_100, 16, false),
                (44_100, 16, true),
                (96_000, 24, true),
                (192_000, 24, true),
            ] {
                let file = dir.path().join(format!("{rate}.wav"));
                silent_wav(&file, rate, bits, 0.4);
                player.play(request(&file, &device.id, exclusive, 0.0));
                let s = wait(&player, |s| s.state != "playing");
                println!(
                    "  {rate}/{bits} exclusive={exclusive}: {} {} {:?} bit_perfect={} pos={:.2}",
                    s.state, s.error, s.output, s.bit_perfect, s.position
                );
            }
        }
    }
}
