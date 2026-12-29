//! Мост управления этим телефоном к Kotlin (`com.dpp.multistation.RemoteBridge`): вопрос человеку, захват экрана,
//! сжатие плиток и ввод. Что и когда делать, решает `remote::phone`; здесь только вызовы.

use crate::android::{delete_local_ref, global_vm, jni_fn, new_string, with_env};
use crate::remote::frame::{Image, Rect};
use crate::remote::phone::{self, Command, Link, PhoneBridge};
use std::collections::HashMap;
use std::ffi::{c_char, c_void, CString};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

type Env = *mut *const *const c_void;
type JObject = *mut c_void;

/// Индексы функций в таблице `JNINativeInterface_` (jni.h).
const EXCEPTION_CLEAR: usize = 17;
const NEW_GLOBAL_REF: usize = 21;
const GET_OBJECT_CLASS: usize = 31;
const GET_METHOD_ID: usize = 33;
const CALL_INT_METHOD_A: usize = 51;
const NEW_DIRECT_BYTE_BUFFER: usize = 229;
const GET_DIRECT_BUFFER_ADDRESS: usize = 230;
const GET_DIRECT_BUFFER_CAPACITY: usize = 231;

/// События от Kotlin (`DppCore.remoteEvent`).
const GRANTED: i32 = 1;
const DECLINED: i32 = 2;
const DISCONNECT: i32 = 3;
const LOST: i32 = 4;

/// Методы `RemoteBridge`: имя и подпись.
const METHODS: [(&str, &str); 7] = [
    ("ready", "()I"),
    ("screen", "()I"),
    ("ask", "(ILjava/lang/String;)I"),
    ("stop", "(I)I"),
    ("grab", "(I)I"),
    ("encode", "(Ljava/nio/ByteBuffer;IIILjava/nio/ByteBuffer;)I"),
    ("act", "(ILjava/lang/String;)I"),
];
const READY: usize = 0;
const SCREEN: usize = 1;
const ASK: usize = 2;
const STOP: usize = 3;
const GRAB: usize = 4;
const ENCODE: usize = 5;
const ACT: usize = 6;

struct Bridge {
    object: usize,
    methods: [usize; METHODS.len()],
}

static BRIDGE: Mutex<Option<Bridge>> = Mutex::new(None);
static LINKS: LazyLock<Mutex<HashMap<u32, Arc<Link>>>> = LazyLock::new(Default::default);
static FRAME: Mutex<Option<Image>> = Mutex::new(None);
/// Номера запросов начинаются со случайного: уведомление, оставшееся от прошлого запуска, не совпадёт с новым
/// запросом. До `i32::MAX` остаётся запас, нуль («запроса нет») не получается.
static NEXT: LazyLock<AtomicU32> = LazyLock::new(|| {
    let mut start = [0u8; 4];
    start.copy_from_slice(&crate::crypto::random_bytes(4));
    AtomicU32::new(u32::from_le_bytes(start) & 0x3fff_ffff)
});

/// Аргумент вызова (`jvalue` — 8 байт на 64-разрядных архитектурах, для которых собирается приложение).
type Value = u64;

unsafe fn call(env: Env, method: usize, args: &[Value]) -> Option<i32> {
    let (object, id) = {
        let slot = BRIDGE.lock().ok()?;
        let bridge = slot.as_ref()?;
        (bridge.object, bridge.methods[method])
    };
    let call: extern "system" fn(Env, JObject, JObject, *const Value) -> i32 =
        std::mem::transmute(jni_fn(env, CALL_INT_METHOD_A));
    Some(call(env, object as JObject, id as JObject, args.as_ptr()))
}

/// Вызов без объектов в аргументах.
fn invoke(method: usize, args: &[Value]) -> Option<i32> {
    unsafe { with_env(|env| call(env, method, args)).flatten() }
}

/// Вызов с номером и строкой.
fn invoke_text(method: usize, id: u32, text: &str) -> Option<i32> {
    unsafe {
        with_env(|env| {
            let text = new_string(env, text);
            if text.is_null() {
                return None;
            }
            let out = call(env, method, &[Value::from(id), text as Value]);
            delete_local_ref(env, text);
            out
        })
        .flatten()
    }
}

/// Настоящий телефон.
pub struct Android;

impl PhoneBridge for Android {
    fn available(&self) -> bool {
        BRIDGE.lock().is_ok_and(|b| b.is_some())
    }

    fn missing(&self) -> Option<&'static str> {
        match invoke(READY, &[]) {
            Some(0) => None,
            Some(2) => Some("remote_notify_off"),
            _ => Some("remote_input_off"),
        }
    }

    fn screen(&self) -> Option<(u32, u32)> {
        let packed = invoke(SCREEN, &[]).filter(|v| *v > 0)? as u32;
        Some((packed >> 16, packed & 0xffff)).filter(|(w, h)| *w > 0 && *h > 0)
    }

    fn ask(&self, controller: &str, link: Arc<Link>) -> Option<u32> {
        let id = NEXT.fetch_add(1, Ordering::SeqCst) + 1;
        *FRAME.lock().ok()? = None;
        LINKS.lock().ok()?.insert(id, link);
        if invoke_text(ASK, id, controller) != Some(0) {
            LINKS.lock().ok()?.remove(&id);
            return None;
        }
        Some(id)
    }

    fn stop(&self, id: u32) {
        if let Ok(mut links) = LINKS.lock() {
            links.remove(&id);
        }
        invoke(STOP, &[Value::from(id)]);
        if let Ok(mut frame) = FRAME.lock() {
            *frame = None;
        }
    }

    fn grab(&self, id: u32) -> Option<Image> {
        // Новый снимок, если он есть, Kotlin передаёт вызовом `remoteFrame` прямо отсюда.
        invoke(GRAB, &[Value::from(id)]);
        FRAME.lock().ok()?.clone()
    }

    fn encode_jpeg(&self, image: &Image, rect: Rect, quality: i32) -> Option<Vec<u8>> {
        let mut pixels = phone::rgba_tile(image, rect)?;
        let mut out = vec![0u8; pixels.len() + 4096];
        let length = unsafe {
            with_env(|env| {
                let wrap: extern "system" fn(Env, *mut c_void, i64) -> JObject =
                    std::mem::transmute(jni_fn(env, NEW_DIRECT_BYTE_BUFFER));
                // Буферы Java живут только во время вызова: `encode` их не сохраняет.
                let input = wrap(env, pixels.as_mut_ptr().cast(), pixels.len() as i64);
                let output = wrap(env, out.as_mut_ptr().cast(), out.len() as i64);
                if input.is_null() || output.is_null() {
                    return None;
                }
                let length = call(
                    env,
                    ENCODE,
                    &[
                        input as Value,
                        Value::from(rect.w),
                        Value::from(rect.h),
                        quality as Value,
                        output as Value,
                    ],
                );
                delete_local_ref(env, input);
                delete_local_ref(env, output);
                length
            })
            .flatten()?
        };
        let length = usize::try_from(length)
            .ok()
            .filter(|l| *l > 0 && *l <= out.len())?;
        out.truncate(length);
        Some(out)
    }

    fn act(&self, id: u32, command: &Command) {
        invoke_text(ACT, id, &serde_json::json!(command).to_string());
    }
}

/// Регистрация моста (`com.dpp.multistation.RemoteBridge`).
#[no_mangle]
pub unsafe extern "system" fn Java_com_dpp_multistation_DppCore_setRemoteBridge(
    env: Env,
    _this: JObject,
    bridge: JObject,
) {
    // Служба программы могла перезапуститься: мост уже есть. Прежнюю ссылку заменять и удалять нельзя — другой
    // поток мог взять её из-под замка и сейчас вызывает метод.
    if bridge.is_null() || global_vm(env).is_none() || Android.available() {
        return;
    }
    let get_class: extern "system" fn(Env, JObject) -> JObject =
        std::mem::transmute(jni_fn(env, GET_OBJECT_CLASS));
    let get_method: extern "system" fn(Env, JObject, *const c_char, *const c_char) -> JObject =
        std::mem::transmute(jni_fn(env, GET_METHOD_ID));
    let new_global: extern "system" fn(Env, JObject) -> JObject =
        std::mem::transmute(jni_fn(env, NEW_GLOBAL_REF));
    let class = get_class(env, bridge);
    if class.is_null() {
        return;
    }
    let mut methods = [0usize; METHODS.len()];
    for (slot, (name, signature)) in methods.iter_mut().zip(METHODS) {
        let (name, signature) = (
            CString::new(name).unwrap_or_default(),
            CString::new(signature).unwrap_or_default(),
        );
        *slot = get_method(env, class, name.as_ptr(), signature.as_ptr()) as usize;
        if *slot == 0 {
            let clear: extern "system" fn(Env) = std::mem::transmute(jni_fn(env, EXCEPTION_CLEAR));
            clear(env);
            delete_local_ref(env, class);
            return;
        }
    }
    delete_local_ref(env, class);
    let object = new_global(env, bridge);
    if object.is_null() {
        return;
    }
    if let Ok(mut slot) = BRIDGE.lock() {
        slot.get_or_insert(Bridge {
            object: object as usize,
            methods,
        });
    }
}

/// Новый снимок экрана (`RGBA_8888` в прямом буфере, `stride` — байт в строке).
#[no_mangle]
pub unsafe extern "system" fn Java_com_dpp_multistation_DppCore_remoteFrame(
    env: Env,
    _this: JObject,
    buffer: JObject,
    width: i32,
    height: i32,
    stride: i32,
) {
    if buffer.is_null() || width <= 0 || height <= 0 || stride <= 0 {
        return;
    }
    let address: extern "system" fn(Env, JObject) -> *const u8 =
        std::mem::transmute(jni_fn(env, GET_DIRECT_BUFFER_ADDRESS));
    let capacity: extern "system" fn(Env, JObject) -> i64 =
        std::mem::transmute(jni_fn(env, GET_DIRECT_BUFFER_CAPACITY));
    let (data, length) = (address(env, buffer), capacity(env, buffer));
    if data.is_null() || length <= 0 {
        return;
    }
    let bytes = std::slice::from_raw_parts(data, length as usize);
    let image = phone::from_rgba(bytes, width as u32, height as u32, stride as usize);
    if let (Some(image), Ok(mut frame)) = (image, FRAME.lock()) {
        *frame = Some(image);
    }
}

/// Что произошло на телефоне с запросом `id`.
#[no_mangle]
pub unsafe extern "system" fn Java_com_dpp_multistation_DppCore_remoteEvent(
    _env: Env,
    _this: JObject,
    id: i32,
    event: i32,
) {
    let Some(link) = LINKS
        .lock()
        .ok()
        .and_then(|links| links.get(&(id as u32)).cloned())
    else {
        return;
    };
    match event {
        GRANTED => link.granted(),
        DECLINED => link.declined(),
        LOST => link.lost(),
        // Конец сеанса пишет в базу: не на главном потоке приложения.
        DISCONNECT => {
            std::thread::spawn(move || link.disconnect());
        }
        _ => {}
    }
}
