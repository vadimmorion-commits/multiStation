//! Чтение звука из файла в PCM: собственные декодеры (Symphonia), для остального — ffmpeg, если он установлен.
//! Отсчёты всегда 32-битные, выровненные по старшему разряду: 16 и 24 бита переносятся без изменений.

use serde::Serialize;
use std::io::Read;
use std::path::{Path, PathBuf};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Info {
    pub codec: String,
    pub rate: u32,
    pub channels: u16,
    pub bits: u16,
    pub duration: f64,
    /// Звук по дороге пересчитывается (DSD в PCM, сведение каналов): побитовой передачи нет.
    pub converted: bool,
}

pub trait Source: Send {
    fn info(&self) -> &Info;
    /// Очередная порция отсчётов (каналы по очереди); `false` — файл кончился.
    fn read(&mut self, out: &mut Vec<i32>) -> Result<bool, String>;
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

pub fn open(path: &Path, start: f64) -> Result<Box<dyn Source>, String> {
    if !path.is_file() {
        return Err("file_missing".into());
    }
    match Native::open(path, start) {
        Ok(s) => Ok(Box::new(s)),
        Err(_) => match Ffmpeg::open(path, start) {
            Ok(s) => Ok(Box::new(s)),
            Err(e) => Err(e),
        },
    }
}

struct Native {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track: u32,
    skip_until: u64,
    info: Info,
}

impl Native {
    fn open(path: &Path, start: f64) -> Result<Self, String> {
        let ext = extension(path);
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let stream = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        hint.with_extension(&ext);
        let probed = symphonia::default::get_probe()
            .format(
                &hint,
                stream,
                &FormatOptions {
                    enable_gapless: true,
                    ..Default::default()
                },
                &MetadataOptions::default(),
            )
            .map_err(|e| e.to_string())?;
        let mut format = probed.format;
        let track = format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            .ok_or("no audio track")?;
        let params = track.codec_params.clone();
        let track = track.id;
        let decoder = symphonia::default::get_codecs()
            .make(&params, &DecoderOptions::default())
            .map_err(|e| e.to_string())?;
        let rate = params.sample_rate.ok_or("unknown sample rate")?;
        let channels = params.channels.ok_or("unknown channels")?.count() as u16;
        let duration = params.n_frames.map_or(0.0, |n| n as f64 / f64::from(rate));
        // У сжатых с потерями форматов разрядности нет: просим у устройства 24 бита.
        let bits = params.bits_per_sample.unwrap_or(24) as u16;
        let mut skip_until = 0;
        if start > 0.0 {
            let seeked = format
                .seek(
                    SeekMode::Accurate,
                    SeekTo::Time {
                        time: Time::from(start),
                        track_id: Some(track),
                    },
                )
                .map_err(|e| e.to_string())?;
            skip_until = seeked.required_ts;
        }
        Ok(Self {
            format,
            decoder,
            track,
            skip_until,
            info: Info {
                codec: ext.to_ascii_uppercase(),
                rate,
                channels,
                bits,
                duration,
                converted: false,
            },
        })
    }
}

impl Source for Native {
    fn info(&self) -> &Info {
        &self.info
    }

    fn read(&mut self, out: &mut Vec<i32>) -> Result<bool, String> {
        out.clear();
        loop {
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Ok(false)
                }
                Err(e) => return Err(e.to_string()),
            };
            if packet.track_id() != self.track {
                continue;
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(d) => d,
                // Испорченный кусок пропускается, как в обычных проигрывателях.
                Err(SymError::DecodeError(_)) => continue,
                Err(e) => return Err(e.to_string()),
            };
            if decoded.frames() == 0 {
                continue;
            }
            let channels = decoded.spec().channels.count();
            let mut buf = SampleBuffer::<i32>::new(decoded.capacity() as u64, *decoded.spec());
            buf.copy_interleaved_ref(decoded);
            let samples = buf.samples();
            // После перемотки кадры до нужного места отбрасываются.
            let skip = (self.skip_until.saturating_sub(packet.ts()) as usize * channels)
                .min(samples.len());
            if skip == samples.len() {
                continue;
            }
            out.extend_from_slice(&samples[skip..]);
            return Ok(true);
        }
    }
}

/// ffmpeg и ffprobe из PATH; программа их не скачивает и не носит с собой.
pub fn find_tool(name: &str) -> Option<PathBuf> {
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(&file))
        .find(|p| p.is_file())
}

fn tool(path: PathBuf) -> std::process::Command {
    #[allow(unused_mut)]
    let mut cmd = std::process::Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // без окна консоли
    }
    cmd.stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    cmd
}

struct Ffmpeg {
    child: std::process::Child,
    pipe: std::process::ChildStdout,
    tail: Vec<u8>,
    info: Info,
}

impl Ffmpeg {
    fn open(path: &Path, start: f64) -> Result<Self, String> {
        let (Some(ffmpeg), Some(ffprobe)) = (find_tool("ffmpeg"), find_tool("ffprobe")) else {
            return Err("need_ffmpeg".into());
        };
        let probe = tool(ffprobe)
            .args(["-v", "error", "-protocol_whitelist", "file,pipe", "-select_streams", "a:0"])
            .args(["-show_entries", "stream=codec_name,sample_rate,channels,bits_per_raw_sample,bits_per_sample:format=duration"])
            .args(["-of", "json", "-i"])
            .arg(path)
            .output()
            .map_err(|e| e.to_string())?;
        let json: serde_json::Value =
            serde_json::from_slice(&probe.stdout).map_err(|_| "unsupported".to_string())?;
        let stream = &json["streams"][0];
        let number = |v: &serde_json::Value| {
            v.as_u64()
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                .unwrap_or(0) as u32
        };
        let codec = stream["codec_name"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let source_rate = number(&stream["sample_rate"]);
        let source_channels = number(&stream["channels"]) as u16;
        if codec.is_empty() || source_rate == 0 || source_channels == 0 {
            return Err("unsupported".into());
        }
        let dsd = codec.starts_with("dsd");
        // DSD переводится в PCM; частоты выше 192 кГц устройства обычно не принимают.
        let rate = if source_rate > 192_000 {
            176_400
        } else {
            source_rate
        };
        let channels = source_channels.min(2);
        let bits =
            match number(&stream["bits_per_raw_sample"]).max(number(&stream["bits_per_sample"])) {
                b @ 8..=32 if !dsd => b as u16,
                _ => 24,
            };
        let duration = json["format"]["duration"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0.0);
        let mut child = tool(ffmpeg)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-protocol_whitelist",
                "file,pipe",
                "-ss",
            ])
            .arg(format!("{:.3}", start.max(0.0)))
            .arg("-i")
            .arg(path)
            .args(["-map", "0:a:0", "-f", "s32le", "-ac"])
            .arg(channels.to_string())
            .arg("-ar")
            .arg(rate.to_string())
            .arg("pipe:1")
            .stdout(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let pipe = child.stdout.take().ok_or("no ffmpeg output")?;
        Ok(Self {
            child,
            pipe,
            tail: Vec::new(),
            info: Info {
                codec: codec.to_ascii_uppercase(),
                rate,
                channels,
                bits,
                duration,
                converted: dsd || rate != source_rate || channels != source_channels,
            },
        })
    }
}

impl Source for Ffmpeg {
    fn info(&self) -> &Info {
        &self.info
    }

    fn read(&mut self, out: &mut Vec<i32>) -> Result<bool, String> {
        out.clear();
        let frame = 4 * usize::from(self.info.channels);
        let mut buf = [0u8; 32 * 1024];
        while self.tail.len() < frame {
            let n = self.pipe.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                return Ok(false);
            }
            self.tail.extend_from_slice(&buf[..n]);
        }
        let whole = self.tail.len() / frame * frame;
        out.extend(
            self.tail[..whole]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|c| i32::from_le_bytes(*c)),
        );
        self.tail.drain(..whole);
        Ok(true)
    }
}

impl Drop for Ffmpeg {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
