//! WASAPI через COM напрямую (без новых библиотек): общий режим с микшером Windows и монопольный.

use super::output::{Backend, DeviceInfo, Opened, Sink, Want};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
};

const CLSID_ENUMERATOR: GUID = GUID::from_u128(0xbcde0395_e52f_467c_8e3d_c4579291692e);
const IID_ENUMERATOR: GUID = GUID::from_u128(0xa95664d2_9614_4f35_a746_de8db63617e6);
const IID_AUDIO_CLIENT: GUID = GUID::from_u128(0x1cb9ad4c_dbfa_4c32_b178_c2f568a703b2);
const IID_RENDER_CLIENT: GUID = GUID::from_u128(0xf294acfc_3146_4483_a7bf_addca7c260e2);
const SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);
const FRIENDLY_NAME: PropertyKey = PropertyKey {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};

const SHARED: i32 = 0;
const EXCLUSIVE: i32 = 1;
const NOPERSIST: u32 = 0x0008_0000;
const AUTOCONVERT: u32 = 0x8000_0000 | 0x0800_0000;
const NOT_ALIGNED: HRESULT = 0x8889_0019_u32 as i32;
const INVALIDATED: HRESULT = 0x8889_0004_u32 as i32;
const IN_USE: HRESULT = 0x8889_000A_u32 as i32;
const NOT_ALLOWED: HRESULT = 0x8889_000E_u32 as i32;

#[repr(C)]
struct PropertyKey {
    fmtid: GUID,
    pid: u32,
}

#[repr(C)]
struct PropVariant {
    vt: u16,
    reserved: [u16; 3],
    pointer: *mut u16,
    pad: usize,
}

/// `WAVEFORMATEXTENSIBLE`.
#[repr(C, packed)]
#[derive(Clone, Copy)]
struct Wave {
    tag: u16,
    channels: u16,
    rate: u32,
    bytes_per_sec: u32,
    block: u16,
    container_bits: u16,
    extra: u16,
    valid_bits: u16,
    mask: u32,
    subtype: GUID,
}

fn wave(rate: u32, channels: u16, container: u16, valid: u16) -> Wave {
    let block = channels * container / 8;
    Wave {
        tag: 0xFFFE,
        channels,
        rate,
        bytes_per_sec: rate * u32::from(block),
        block,
        container_bits: container,
        extra: 22,
        valid_bits: valid,
        mask: match channels {
            1 => 0x4,
            2 => 0x3,
            6 => 0x3F,
            8 => 0x63F,
            _ => 0,
        },
        subtype: SUBTYPE_PCM,
    }
}

/// Указатель COM с освобождением.
struct Com(*mut c_void);

impl Com {
    /// SAFETY: `F` обязан совпадать с сигнатурой метода номер `index` интерфейса.
    unsafe fn method<F: Copy>(&self, index: usize) -> F {
        let table = *(self.0 as *const *const usize);
        std::mem::transmute_copy(&*table.add(index))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: метод 2 любого COM-интерфейса — Release.
            unsafe {
                let release: unsafe extern "system" fn(*mut c_void) -> u32 = self.method(2);
                release(self.0);
            }
        }
    }
}

fn check(hr: HRESULT, what: &str) -> Result<(), String> {
    if hr >= 0 {
        Ok(())
    } else if hr == INVALIDATED {
        Err("device_lost".into())
    } else {
        Err(format!("{what}: {hr:#010x}"))
    }
}

type Out = *mut *mut c_void;

fn get(what: &str, call: impl FnOnce(Out) -> HRESULT) -> Result<Com, String> {
    let mut p = null_mut();
    check(call(&mut p), what)?;
    if p.is_null() {
        return Err(format!("{what}: null"));
    }
    Ok(Com(p))
}

fn enumerator() -> Result<Com, String> {
    // SAFETY: COM инициализируется на этом потоке (повторный вызов безвреден), аргументы по документации.
    unsafe {
        CoInitializeEx(null(), COINIT_MULTITHREADED as u32);
        get("enumerator", |out| {
            CoCreateInstance(
                &CLSID_ENUMERATOR,
                null_mut(),
                CLSCTX_ALL,
                &IID_ENUMERATOR,
                out,
            )
        })
    }
}

/// SAFETY: `p` — строка с нулём в конце или null.
unsafe fn take_string(p: *mut u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
    CoTaskMemFree(p.cast());
    s
}

fn device_id(device: &Com) -> String {
    let mut p: *mut u16 = null_mut();
    // SAFETY: IMMDevice::GetId (метод 5) отдаёт строку, которую освобождаем сами.
    unsafe {
        let f: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> HRESULT = device.method(5);
        f(device.0, &mut p);
        take_string(p)
    }
}

fn device_name(device: &Com) -> String {
    // SAFETY: IMMDevice::OpenPropertyStore (4) и IPropertyStore::GetValue (5); строку освобождаем сами.
    unsafe {
        let open: unsafe extern "system" fn(*mut c_void, u32, Out) -> HRESULT = device.method(4);
        let Ok(store) = get("properties", |out| open(device.0, 0, out)) else {
            return String::new();
        };
        let value: unsafe extern "system" fn(
            *mut c_void,
            *const PropertyKey,
            *mut PropVariant,
        ) -> HRESULT = store.method(5);
        let mut v: PropVariant = std::mem::zeroed();
        if value(store.0, &FRIENDLY_NAME, &mut v) >= 0 && v.vt == 31 {
            take_string(v.pointer)
        } else {
            String::new()
        }
    }
}

fn default_device(all: &Com) -> Result<Com, String> {
    // SAFETY: IMMDeviceEnumerator::GetDefaultAudioEndpoint (4): вывод, роль «обычная».
    unsafe {
        let f: unsafe extern "system" fn(*mut c_void, i32, i32, Out) -> HRESULT = all.method(4);
        get("default device", |out| f(all.0, 0, 0, out))
    }
}

pub struct Wasapi;

impl Backend for Wasapi {
    fn devices(&self) -> Result<Vec<DeviceInfo>, String> {
        let all = enumerator()?;
        let default = default_device(&all)
            .map(|d| device_id(&d))
            .unwrap_or_default();
        // SAFETY: EnumAudioEndpoints (3), GetCount (3), Item (4) по документации.
        unsafe {
            let enumerate: unsafe extern "system" fn(*mut c_void, i32, u32, Out) -> HRESULT =
                all.method(3);
            let list = get("devices", |out| enumerate(all.0, 0, 1, out))?;
            let count: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT = list.method(3);
            let item: unsafe extern "system" fn(*mut c_void, u32, Out) -> HRESULT = list.method(4);
            let mut n = 0;
            check(count(list.0, &mut n), "device count")?;
            (0..n)
                .map(|i| {
                    let device = get("device", |out| item(list.0, i, out))?;
                    let id = device_id(&device);
                    Ok(DeviceInfo {
                        name: device_name(&device),
                        default: id == default,
                        id,
                    })
                })
                .collect()
        }
    }

    fn open(&self, id: &str, exclusive: bool, want: Want) -> Result<Box<dyn Sink>, String> {
        let all = enumerator()?;
        let device = if id.is_empty() {
            default_device(&all)?
        } else {
            let wide: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
            // SAFETY: IMMDeviceEnumerator::GetDevice (5), строка с нулём живёт до конца вызова.
            unsafe {
                let f: unsafe extern "system" fn(*mut c_void, *const u16, Out) -> HRESULT =
                    all.method(5);
                get("device", |out| f(all.0, wide.as_ptr(), out))
                    .map_err(|_| "device_lost".to_string())?
            }
        };
        let name = device_name(&device);
        let mut fallback = "";
        if exclusive {
            match open_exclusive(&device, &name, want) {
                Ok(s) => return Ok(Box::new(s)),
                Err(Refused::Busy) => fallback = "busy",
                Err(Refused::Format) => fallback = "format",
                Err(Refused::Other(e)) => return Err(e),
            }
        }
        let mut sink = open_shared(&device, &name, want)?;
        sink.opened.fallback = fallback;
        Ok(Box::new(sink))
    }
}

fn activate(device: &Com) -> Result<Com, String> {
    // SAFETY: IMMDevice::Activate (3) с IID_IAudioClient.
    unsafe {
        let f: unsafe extern "system" fn(
            *mut c_void,
            *const GUID,
            u32,
            *const c_void,
            Out,
        ) -> HRESULT = device.method(3);
        get("audio client", |out| {
            f(device.0, &IID_AUDIO_CLIENT, CLSCTX_ALL, null(), out)
        })
    }
}

type Initialize =
    unsafe extern "system" fn(*mut c_void, i32, u32, i64, i64, *const Wave, *const GUID) -> HRESULT;

enum Refused {
    Busy,
    Format,
    Other(String),
}

impl From<String> for Refused {
    fn from(e: String) -> Self {
        Refused::Other(e)
    }
}

/// Форматы в порядке предпочтения (ширина контейнера, значащие биты): без потери разрядности — сначала.
fn candidates(bits: u16) -> [(u16, u16); 4] {
    match bits {
        0..=16 => [(16, 16), (32, 24), (24, 24), (32, 32)],
        17..=24 => [(32, 24), (24, 24), (32, 32), (16, 16)],
        _ => [(32, 32), (32, 24), (24, 24), (16, 16)],
    }
}

fn open_exclusive(device: &Com, name: &str, want: Want) -> Result<WasapiSink, Refused> {
    // Моно отдаётся в оба канала: монопольно устройства один канал обычно не принимают.
    let channels = want.channels.max(2);
    let mut client = activate(device)?;
    // SAFETY: методы IAudioClient вызываются с номерами и сигнатурами из audioclient.h.
    unsafe {
        let supported: unsafe extern "system" fn(
            *mut c_void,
            i32,
            *const Wave,
            *mut *mut Wave,
        ) -> HRESULT = client.method(7);
        let format = candidates(want.bits)
            .into_iter()
            .map(|(c, v)| wave(want.rate, channels, c, v))
            .find(|w| supported(client.0, EXCLUSIVE, w, null_mut()) == 0)
            .ok_or(Refused::Format)?;
        let mut duration: i64 = 1_000_000; // 100 мс
        for attempt in 0..2 {
            let init: Initialize = client.method(3);
            let hr = init(
                client.0,
                EXCLUSIVE,
                NOPERSIST,
                duration,
                duration,
                &format,
                null(),
            );
            if hr == NOT_ALIGNED && attempt == 0 {
                let size: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT =
                    client.method(4);
                let mut frames = 0;
                check(size(client.0, &mut frames), "buffer size")?;
                duration = (10_000_000.0 * f64::from(frames) / f64::from(want.rate) + 0.5) as i64;
                client = activate(device)?;
                continue;
            }
            if hr == IN_USE || hr == NOT_ALLOWED {
                return Err(Refused::Busy);
            }
            if hr < 0 {
                if hr == INVALIDATED {
                    return Err(Refused::Other("device_lost".into()));
                }
                return Err(Refused::Format);
            }
            break;
        }
        let opened = Opened {
            device: name.to_string(),
            exclusive: true,
            rate: want.rate,
            channels,
            bits: format.valid_bits,
            fallback: "",
        };
        Ok(WasapiSink::new(client, format, want.channels, opened)?)
    }
}

fn open_shared(device: &Com, name: &str, want: Want) -> Result<WasapiSink, String> {
    let client = activate(device)?;
    let channels = want.channels.max(1);
    let format = wave(want.rate, channels, 32, 32);
    // SAFETY: GetMixFormat (8) отдаёт память, которую освобождаем; Initialize (3) по документации.
    unsafe {
        let mix: unsafe extern "system" fn(*mut c_void, *mut *mut Wave) -> HRESULT =
            client.method(8);
        let mut p: *mut Wave = null_mut();
        check(mix(client.0, &mut p), "mix format")?;
        // Обычный WAVEFORMATEX короче расширенного: читаются только общие поля.
        let rate = std::ptr::addr_of!((*p).rate).read_unaligned();
        let out_channels = std::ptr::addr_of!((*p).channels).read_unaligned();
        let bits = std::ptr::addr_of!((*p).container_bits).read_unaligned();
        CoTaskMemFree(p.cast());
        let init: Initialize = client.method(3);
        check(
            init(
                client.0,
                SHARED,
                NOPERSIST | AUTOCONVERT,
                2_000_000,
                0,
                &format,
                null(),
            ),
            "open device",
        )?;
        let opened = Opened {
            device: name.to_string(),
            exclusive: false,
            rate,
            channels: out_channels,
            bits,
            fallback: "",
        };
        WasapiSink::new(client, format, want.channels, opened)
    }
}

struct WasapiSink {
    render: Com,
    client: Com,
    format: Wave,
    source_channels: u16,
    buffer: u32,
    started: bool,
    opened: Opened,
}

impl WasapiSink {
    fn new(
        client: Com,
        format: Wave,
        source_channels: u16,
        opened: Opened,
    ) -> Result<Self, String> {
        // SAFETY: GetBufferSize (4) и GetService (14) после успешного Initialize.
        unsafe {
            let size: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT =
                client.method(4);
            let service: unsafe extern "system" fn(*mut c_void, *const GUID, Out) -> HRESULT =
                client.method(14);
            let mut buffer = 0;
            check(size(client.0, &mut buffer), "buffer size")?;
            let render = get("render client", |out| {
                service(client.0, &IID_RENDER_CLIENT, out)
            })?;
            Ok(Self {
                render,
                client,
                format,
                source_channels,
                buffer,
                started: false,
                opened,
            })
        }
    }

    fn padding(&self) -> Result<u32, String> {
        // SAFETY: IAudioClient::GetCurrentPadding (6).
        unsafe {
            let f: unsafe extern "system" fn(*mut c_void, *mut u32) -> HRESULT =
                self.client.method(6);
            let mut n = 0;
            check(f(self.client.0, &mut n), "padding")?;
            Ok(n)
        }
    }
}

/// Отсчёты (по старшему разряду) в байты устройства; моно при двух выходных каналах повторяется.
pub(super) fn pack(samples: &[i32], source: u16, target: u16, container: u16, out: &mut [u8]) {
    let (source, target) = (usize::from(source), usize::from(target));
    let size = usize::from(container / 8);
    for (frame, bytes) in samples
        .chunks_exact(source)
        .zip(out.chunks_exact_mut(target * size))
    {
        for (i, slot) in bytes.chunks_exact_mut(size).enumerate() {
            let sample = frame[i.min(source - 1)].to_le_bytes();
            slot.copy_from_slice(&sample[4 - size..]);
        }
    }
}

impl Sink for WasapiSink {
    fn opened(&self) -> &Opened {
        &self.opened
    }

    fn push(&mut self, samples: &[i32]) -> Result<usize, String> {
        let free = self.buffer.saturating_sub(self.padding()?);
        let frames = (samples.len() / usize::from(self.source_channels)).min(free as usize);
        if frames == 0 {
            return Ok(0);
        }
        // SAFETY: GetBuffer (3) отдаёт ровно `frames * block` байт, после заполнения — ReleaseBuffer (4).
        unsafe {
            let lock: unsafe extern "system" fn(*mut c_void, u32, *mut *mut u8) -> HRESULT =
                self.render.method(3);
            let release: unsafe extern "system" fn(*mut c_void, u32, u32) -> HRESULT =
                self.render.method(4);
            let mut data: *mut u8 = null_mut();
            check(lock(self.render.0, frames as u32, &mut data), "buffer")?;
            let format = self.format;
            let out = std::slice::from_raw_parts_mut(data, frames * usize::from(format.block));
            pack(
                &samples[..frames * usize::from(self.source_channels)],
                self.source_channels,
                format.channels,
                format.container_bits,
                out,
            );
            check(release(self.render.0, frames as u32, 0), "release buffer")?;
            if !self.started {
                let start: unsafe extern "system" fn(*mut c_void) -> HRESULT =
                    self.client.method(10);
                check(start(self.client.0), "start")?;
                self.started = true;
            }
        }
        Ok(frames)
    }

    fn pending(&self) -> Result<u64, String> {
        self.padding().map(u64::from)
    }
}

impl Drop for WasapiSink {
    fn drop(&mut self) {
        // SAFETY: IAudioClient::Stop (11); объекты освобождаются своими Drop.
        unsafe {
            let stop: unsafe extern "system" fn(*mut c_void) -> HRESULT = self.client.method(11);
            stop(self.client.0);
        }
    }
}
