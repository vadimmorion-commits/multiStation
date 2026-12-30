//! JNI-точка входа для Android-обвязки (`com.dpp.multistation.DppCore`).
//! Без JNI-крейта: три вызова таблицы JNIEnv (строки) и экспорт функций.

use crate::server::{RunningNode, ServeOptions};
use serde_json::{json, Value};
use std::ffi::{c_char, c_void, CStr, CString};
use std::sync::Mutex;

type JString = *mut c_void;
type JObject = *mut c_void;
type JInt = i32;
type JBoolean = u8;

/// Индексы функций в таблице `JNINativeInterface_` (jni.h, JNI 1.6+).
const NEW_STRING_UTF: usize = 167;
const GET_STRING_UTF_CHARS: usize = 169;
const RELEASE_STRING_UTF_CHARS: usize = 170;
const EXCEPTION_CLEAR: usize = 17;
const NEW_GLOBAL_REF: usize = 21;
const DELETE_GLOBAL_REF: usize = 22;
const DELETE_LOCAL_REF: usize = 23;
const GET_OBJECT_CLASS: usize = 31;
const GET_METHOD_ID: usize = 33;
const CALL_INT_METHOD: usize = 49;
const GET_JAVA_VM: usize = 219;
const EXCEPTION_CHECK: usize = 228;

/// Индексы функций в таблице `JNIInvokeInterface_` (jni.h).
const VM_ATTACH_CURRENT_THREAD: usize = 4;
const VM_DETACH_CURRENT_THREAD: usize = 5;
const VM_GET_ENV: usize = 6;
const JNI_VERSION_1_6: i32 = 0x0001_0006;
const JNI_EDETACHED: i32 = -2;

#[derive(Default)]
struct DeviceState {
    os_version: String,
    sdk_int: i32,
    model: String,
    official: bool,
    metered: bool,
    peer_allowed: bool,
    battery_percent: i32,
    low_power: bool,
    apk_path: String,
}

static DEVICE: Mutex<Option<DeviceState>> = Mutex::new(None);

type JMethodId = *mut c_void;
type JavaVm = *const *const c_void;

/// Указатель таблицы `JNIInvokeInterface_` из `JavaVM*`.
unsafe fn vm_fn(vm: JavaVm, index: usize) -> *const c_void {
    let table = *vm as *const *const c_void;
    *table.add(index)
}

/// Мост к Kotlin-объекту MediaStoreBridge: открыть файл MediaStore по fd и проверить наличие.
struct ContentBridge {
    obj: usize,
    open_fd: usize,
    exists: usize,
}

/// Мост к Kotlin-объекту InstallBridge: установка скачанного APK по согласию пользователя.
struct InstallBridge {
    obj: usize,
    install: usize,
}

static JAVA_VM: Mutex<Option<usize>> = Mutex::new(None);
static CONTENT_BRIDGE: Mutex<Option<ContentBridge>> = Mutex::new(None);
static INSTALL_BRIDGE: Mutex<Option<InstallBridge>> = Mutex::new(None);

/// JavaVM процесса (для вызовов из потоков Rust).
pub(crate) unsafe fn global_vm(env: *mut *const *const c_void) -> Option<JavaVm> {
    if let Ok(slot) = JAVA_VM.lock() {
        if let Some(vm) = *slot {
            return Some(vm as JavaVm);
        }
    }
    let get_vm: extern "system" fn(*mut *const *const c_void, *mut *mut c_void) -> i32 =
        std::mem::transmute(jni_fn(env, GET_JAVA_VM));
    let mut vm: *mut c_void = std::ptr::null_mut();
    if get_vm(env, &mut vm) != 0 || vm.is_null() {
        return None;
    }
    if let Ok(mut slot) = JAVA_VM.lock() {
        *slot = Some(vm as usize);
    }
    Some(vm as JavaVm)
}

/// Вызов метода MediaStoreBridge с одним строковым аргументом из любого потока Rust.
fn call_bridge_int(method: fn(&ContentBridge) -> usize, arg: &str) -> Option<i32> {
    let (obj, method_id) = {
        let slot = CONTENT_BRIDGE.lock().ok()?;
        let bridge = slot.as_ref()?;
        (bridge.obj, method(bridge))
    };
    call_object_int(obj, method_id, arg)
}

/// Выполняет вызовы JNI из любого потока Rust: не присоединённый к Java поток присоединяется на время вызова.
/// `None` — нет JavaVM или Java бросила исключение (оно снято).
pub(crate) unsafe fn with_env<T>(run: impl FnOnce(*mut *const *const c_void) -> T) -> Option<T> {
    let vm = JAVA_VM.lock().ok().and_then(|s| *s)? as JavaVm;
    let mut env: *mut c_void = std::ptr::null_mut();
    let get_env: extern "system" fn(JavaVm, *mut *mut c_void, i32) -> i32 =
        std::mem::transmute(vm_fn(vm, VM_GET_ENV));
    let mut res = get_env(vm, &mut env, JNI_VERSION_1_6);
    let attached = res == JNI_EDETACHED;
    if attached {
        let attach: extern "system" fn(JavaVm, *mut *mut c_void, *mut c_void) -> i32 =
            std::mem::transmute(vm_fn(vm, VM_ATTACH_CURRENT_THREAD));
        res = attach(vm, &mut env, std::ptr::null_mut());
    }
    if res != 0 || env.is_null() {
        return None;
    }
    let env = env as *mut *const *const c_void;
    let out = run(env);
    let check: extern "system" fn(*mut *const *const c_void) -> JBoolean =
        std::mem::transmute(jni_fn(env, EXCEPTION_CHECK));
    let failed = check(env) != 0;
    if failed {
        let clear: extern "system" fn(*mut *const *const c_void) =
            std::mem::transmute(jni_fn(env, EXCEPTION_CLEAR));
        clear(env);
    }
    if attached {
        let detach: extern "system" fn(JavaVm) -> i32 =
            std::mem::transmute(vm_fn(vm, VM_DETACH_CURRENT_THREAD));
        detach(vm);
    }
    (!failed).then_some(out)
}

pub(crate) unsafe fn delete_local_ref(env: *mut *const *const c_void, object: *mut c_void) {
    let delete: extern "system" fn(*mut *const *const c_void, JObject) =
        std::mem::transmute(jni_fn(env, DELETE_LOCAL_REF));
    delete(env, object);
}

/// Вызов метода `(String)Int` у Java-объекта из любого потока Rust.
fn call_object_int(obj: usize, method_id: usize, arg: &str) -> Option<i32> {
    unsafe {
        with_env(|env| {
            let jarg = new_string(env, arg);
            let call: extern "system" fn(
                *mut *const *const c_void,
                JObject,
                JMethodId,
                JString,
            ) -> JInt = std::mem::transmute(jni_fn(env, CALL_INT_METHOD));
            let out = call(env, obj as JObject, method_id as JMethodId, jarg);
            // После исключения удалять локальную ссылку можно.
            delete_local_ref(env, jarg);
            out
        })
    }
}

/// Открывает файл MediaStore по `content://`-адресу через ContentResolver (только чтение).
pub fn open_content(uri: &str) -> Option<std::fs::File> {
    use std::os::fd::FromRawFd;
    let fd = call_bridge_int(|b| b.open_fd, uri)?;
    if fd < 0 {
        return None;
    }
    Some(unsafe { std::fs::File::from_raw_fd(fd) })
}

/// Проверяет, что элемент MediaStore ещё существует (для уборки медиатеки).
pub fn content_exists(uri: &str) -> bool {
    call_bridge_int(|b| b.exists, uri)
        .map(|v| v != 0)
        .unwrap_or(false)
}

/// Отдаёт проверенный APK системному установщику (пользователь подтверждает установку сам).
/// Код 0 — установщик открыт, 1 — нужно разрешить установку из этого приложения.
pub fn install_apk(path: &std::path::Path) -> crate::error::AppResult<()> {
    let (obj, method_id) = {
        let slot = INSTALL_BRIDGE
            .lock()
            .ok()
            .and_then(|s| s.as_ref().map(|b| (b.obj, b.install)));
        slot.ok_or_else(|| crate::error::AppError::internal("install bridge is not registered"))?
    };
    match call_object_int(obj, method_id, &path.to_string_lossy()) {
        Some(0) => Ok(()),
        Some(1) => Err(crate::error::AppError::forbidden(
            "allow installing apps from MultiStation in system settings, then repeat the install",
        )),
        _ => Err(crate::error::AppError::internal(
            "system installer did not open",
        )),
    }
}

/// Путь к установленному APK (`applicationInfo.sourceDir`) для раздачи обновлений.
pub fn apk_path() -> Option<String> {
    with_device(|d| {
        if d.apk_path.is_empty() {
            None
        } else {
            Some(d.apk_path.clone())
        }
    })
    .flatten()
}

fn with_device<T>(f: impl FnOnce(&mut DeviceState) -> T) -> Option<T> {
    let mut slot = DEVICE.lock().ok()?;
    slot.get_or_insert_with(DeviceState::default);
    Some(f(slot.as_mut().expect("initialized above")))
}

/// Информация об устройстве для `GET /api/platform`.
pub fn device_info() -> Value {
    with_device(|d| {
        json!({
            "os_version": d.os_version,
            "sdk_int": d.sdk_int,
            "model": d.model,
            "network": { "metered": d.metered, "peer_allowed": d.peer_allowed },
            "battery": { "percent": d.battery_percent, "low_power": d.low_power },
        })
    })
    .unwrap_or_else(|| json!({}))
}

/// «Официальная» сборка: отпечаток сертификата совпадает со вшитым (проверяет Kotlin).
pub fn official_build() -> bool {
    with_device(|d| d.official).unwrap_or(false)
}

/// Peer API разрешён в текущей сети (Wi-Fi или явно разрешённая мобильная).
pub fn peer_allowed() -> bool {
    with_device(|d| d.peer_allowed).unwrap_or(true)
}

/// Тяжёлые задачи (скан диска, синхронизация) откладываются при низком заряде.
pub fn heavy_tasks_ok() -> bool {
    with_device(|d| !d.low_power && (d.battery_percent < 0 || d.battery_percent > 15))
        .unwrap_or(true)
}

struct Runner {
    runtime: tokio::runtime::Runtime,
    node: RunningNode,
}

static RUNNER: Mutex<Option<Runner>> = Mutex::new(None);

unsafe fn jni_table(env: *mut *const *const c_void) -> *const *const c_void {
    *env
}

pub(crate) unsafe fn jni_fn(env: *mut *const *const c_void, index: usize) -> *const c_void {
    *jni_table(env).add(index)
}

unsafe fn get_string(env: *mut *const *const c_void, value: JString) -> Option<String> {
    if value.is_null() {
        return None;
    }
    let get: extern "system" fn(*mut *const *const c_void, JString, *mut u8) -> *const c_char =
        std::mem::transmute(jni_fn(env, GET_STRING_UTF_CHARS));
    let release: extern "system" fn(*mut *const *const c_void, JString, *const c_char) =
        std::mem::transmute(jni_fn(env, RELEASE_STRING_UTF_CHARS));
    let ptr = get(env, value, std::ptr::null_mut());
    if ptr.is_null() {
        return None;
    }
    let text = CStr::from_ptr(ptr).to_string_lossy().into_owned();
    release(env, value, ptr);
    Some(text)
}

pub(crate) unsafe fn new_string(env: *mut *const *const c_void, text: &str) -> JString {
    let Ok(c_text) = CString::new(text) else {
        return std::ptr::null_mut();
    };
    let make: extern "system" fn(*mut *const *const c_void, *const c_char) -> JString =
        std::mem::transmute(jni_fn(env, NEW_STRING_UTF));
    make(env, c_text.as_ptr())
}

fn stop_runner() {
    let taken = RUNNER.lock().ok().and_then(|mut slot| slot.take());
    if let Some(runner) = taken {
        runner.node.abort();
        runner
            .runtime
            .shutdown_timeout(std::time::Duration::from_millis(500));
    }
}

/// Запускает узел и возвращает локальный адрес с токеном (`http://127.0.0.1:ПОРТ/?t=…`).
/// При ошибке возвращает NULL.
#[no_mangle]
pub unsafe extern "system" fn Java_com_dpp_multistation_DppCore_start(
    env: *mut *const *const c_void,
    _this: JObject,
    data_dir: JString,
    port: JInt,
    peer_port: JInt,
    name: JString,
) -> JString {
    let Some(data_dir) = get_string(env, data_dir) else {
        return std::ptr::null_mut();
    };
    let name = get_string(env, name);
    stop_runner();
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(_) => return std::ptr::null_mut(),
    };
    let started = runtime.block_on(crate::server::start(ServeOptions {
        data_dir: std::path::PathBuf::from(data_dir),
        port: port.clamp(1, 65535) as u16,
        peer_port: peer_port.clamp(0, 65535) as u16,
        name: name.filter(|n| !n.trim().is_empty()),
        advertise_url: None,
        open_window: false,
    }));
    match started {
        Ok(node) => {
            let url = node.local_url.clone();
            if let Ok(mut slot) = RUNNER.lock() {
                *slot = Some(Runner { runtime, node });
            }
            new_string(env, &url)
        }
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub unsafe extern "system" fn Java_com_dpp_multistation_DppCore_stop(
    _env: *mut *const *const c_void,
    _this: JObject,
) {
    stop_runner();
}

/// Локальный токен узла (для переподключения WebView без перезапуска).
#[no_mangle]
pub unsafe extern "system" fn Java_com_dpp_multistation_DppCore_token(
    env: *mut *const *const c_void,
    _this: JObject,
) -> JString {
    let token = RUNNER
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().map(|r| r.node.token.clone()));
    match token {
        Some(token) => new_string(env, &token),
        None => std::ptr::null_mut(),
    }
}

/// Сведения об устройстве: версия ОС, модель, признак официальной сборки.
#[no_mangle]
pub unsafe extern "system" fn Java_com_dpp_multistation_DppCore_setDeviceInfo(
    env: *mut *const *const c_void,
    _this: JObject,
    os_version: JString,
    sdk: JInt,
    model: JString,
    official: JBoolean,
) {
    let os_version = get_string(env, os_version).unwrap_or_default();
    let model = get_string(env, model).unwrap_or_default();
    with_device(|d| {
        d.os_version = os_version;
        d.sdk_int = sdk;
        d.model = model;
        d.official = official != 0;
    });
}

/// Контекст приложения для библиотеки связи через интернет (`remote::internet`): список сетевых интерфейсов она
/// спрашивает у системы. Передаётся один раз за жизнь процесса.
static NETWORK_CONTEXT: std::sync::OnceLock<()> = std::sync::OnceLock::new();

/// Передан ли контекст. Без него библиотека аварийно завершает программу, поэтому связь через интернет не включается.
pub fn network_context_ready() -> bool {
    NETWORK_CONTEXT.get().is_some()
}

#[no_mangle]
pub unsafe extern "system" fn Java_com_dpp_multistation_DppCore_setAppContext(
    env: *mut *const *const c_void,
    _this: JObject,
    context: JObject,
) {
    if context.is_null() {
        return;
    }
    let Some(vm) = global_vm(env) else { return };
    NETWORK_CONTEXT.get_or_init(|| {
        let new_global: extern "system" fn(*mut *const *const c_void, JObject) -> JObject =
            std::mem::transmute(jni_fn(env, NEW_GLOBAL_REF));
        // Глобальная ссылка живёт до конца процесса: контекст приложения тоже.
        let context = new_global(env, context);
        iroh::dns::install_android_jni_context(vm as *mut c_void, context);
    });
}

/// Состояние сети: лимитная ли она (мобильная) и разрешён ли peer API в ней.
#[no_mangle]
pub unsafe extern "system" fn Java_com_dpp_multistation_DppCore_setNetworkState(
    _env: *mut *const *const c_void,
    _this: JObject,
    metered: JBoolean,
    allowed: JBoolean,
) {
    with_device(|d| {
        d.metered = metered != 0;
        d.peer_allowed = allowed != 0;
    });
    // Идущему сеансу через интернет о смене сети (Wi-Fi ↔ мобильная) сообщаем сами.
    if let Ok(slot) = RUNNER.lock() {
        if let Some(runner) = slot.as_ref() {
            let node = std::sync::Arc::clone(&runner.node.node);
            runner
                .runtime
                .spawn(async move { crate::remote::internet::network_changed(&node).await });
        }
    }
}

/// Состояние батареи: процент (−1 — нет данных) и режим энергосбережения.
#[no_mangle]
pub unsafe extern "system" fn Java_com_dpp_multistation_DppCore_setPowerState(
    _env: *mut *const *const c_void,
    _this: JObject,
    battery_percent: JInt,
    low_power: JBoolean,
) {
    with_device(|d| {
        d.battery_percent = battery_percent;
        d.low_power = low_power != 0;
    });
}

/// Регистрация моста к медиатеке (`com.dpp.multistation.MediaStoreBridge`).
#[no_mangle]
pub unsafe extern "system" fn Java_com_dpp_multistation_DppCore_setMediaBridge(
    env: *mut *const *const c_void,
    _this: JObject,
    bridge: JObject,
) {
    if bridge.is_null() {
        return;
    }
    let _ = global_vm(env);
    let get_class: extern "system" fn(*mut *const *const c_void, JObject) -> JObject =
        std::mem::transmute(jni_fn(env, GET_OBJECT_CLASS));
    let get_method: extern "system" fn(
        *mut *const *const c_void,
        JObject,
        *const c_char,
        *const c_char,
    ) -> JMethodId = std::mem::transmute(jni_fn(env, GET_METHOD_ID));
    let new_global: extern "system" fn(*mut *const *const c_void, JObject) -> JObject =
        std::mem::transmute(jni_fn(env, NEW_GLOBAL_REF));
    let delete_local: extern "system" fn(*mut *const *const c_void, JObject) =
        std::mem::transmute(jni_fn(env, DELETE_LOCAL_REF));
    let cls = get_class(env, bridge);
    if cls.is_null() {
        return;
    }
    let open_name = CString::new("openFd").unwrap_or_default();
    let exists_name = CString::new("exists").unwrap_or_default();
    let sig = CString::new("(Ljava/lang/String;)I").unwrap_or_default();
    let open_fd = get_method(env, cls, open_name.as_ptr(), sig.as_ptr());
    let exists = get_method(env, cls, exists_name.as_ptr(), sig.as_ptr());
    delete_local(env, cls);
    if open_fd.is_null() || exists.is_null() {
        let clear: extern "system" fn(*mut *const *const c_void) =
            std::mem::transmute(jni_fn(env, EXCEPTION_CLEAR));
        if !open_fd.is_null() || !exists.is_null() {
            clear(env);
        }
        return;
    }
    let global = new_global(env, bridge);
    if global.is_null() {
        return;
    }
    let old = CONTENT_BRIDGE.lock().ok().and_then(|mut slot| {
        slot.replace(ContentBridge {
            obj: global as usize,
            open_fd: open_fd as usize,
            exists: exists as usize,
        })
    });
    if let Some(old) = old {
        let delete_global: extern "system" fn(*mut *const *const c_void, JObject) =
            std::mem::transmute(jni_fn(env, DELETE_GLOBAL_REF));
        delete_global(env, old.obj as JObject);
    }
}

/// Путь к установленному APK (`applicationInfo.sourceDir`) — для раздачи обновлений.
#[no_mangle]
pub unsafe extern "system" fn Java_com_dpp_multistation_DppCore_setApkPath(
    env: *mut *const *const c_void,
    _this: JObject,
    path: JString,
) {
    if let Some(text) = get_string(env, path) {
        with_device(|d| d.apk_path = text);
    }
}

/// Регистрация моста установки (`com.dpp.multistation.InstallBridge`, метод `install(String): Int`).
#[no_mangle]
pub unsafe extern "system" fn Java_com_dpp_multistation_DppCore_setInstallBridge(
    env: *mut *const *const c_void,
    _this: JObject,
    bridge: JObject,
) {
    if bridge.is_null() {
        return;
    }
    let _ = global_vm(env);
    let get_class: extern "system" fn(*mut *const *const c_void, JObject) -> JObject =
        std::mem::transmute(jni_fn(env, GET_OBJECT_CLASS));
    let get_method: extern "system" fn(
        *mut *const *const c_void,
        JObject,
        *const c_char,
        *const c_char,
    ) -> JMethodId = std::mem::transmute(jni_fn(env, GET_METHOD_ID));
    let new_global: extern "system" fn(*mut *const *const c_void, JObject) -> JObject =
        std::mem::transmute(jni_fn(env, NEW_GLOBAL_REF));
    let delete_local: extern "system" fn(*mut *const *const c_void, JObject) =
        std::mem::transmute(jni_fn(env, DELETE_LOCAL_REF));
    let cls = get_class(env, bridge);
    if cls.is_null() {
        return;
    }
    let name = CString::new("install").unwrap_or_default();
    let sig = CString::new("(Ljava/lang/String;)I").unwrap_or_default();
    let install = get_method(env, cls, name.as_ptr(), sig.as_ptr());
    delete_local(env, cls);
    if install.is_null() {
        let clear: extern "system" fn(*mut *const *const c_void) =
            std::mem::transmute(jni_fn(env, EXCEPTION_CLEAR));
        clear(env);
        return;
    }
    let global = new_global(env, bridge);
    if global.is_null() {
        return;
    }
    let old = INSTALL_BRIDGE.lock().ok().and_then(|mut slot| {
        slot.replace(InstallBridge {
            obj: global as usize,
            install: install as usize,
        })
    });
    if let Some(old) = old {
        let delete_global: extern "system" fn(*mut *const *const c_void, JObject) =
            std::mem::transmute(jni_fn(env, DELETE_GLOBAL_REF));
        delete_global(env, old.obj as JObject);
    }
}

/// Снимок MediaStore (JSON от Kotlin): фото и видео для фоторамки и медиатеки.
#[no_mangle]
pub unsafe extern "system" fn Java_com_dpp_multistation_DppCore_setMediaStore(
    env: *mut *const *const c_void,
    _this: JObject,
    snapshot: JString,
) {
    if let Some(text) = get_string(env, snapshot) {
        crate::media_bridge::set_snapshot_json(&text);
    }
}

/// Выбранная пользователем SAF-папка (`content://…tree/…`) для копий и обмена.
#[no_mangle]
pub unsafe extern "system" fn Java_com_dpp_multistation_DppCore_setSafFolder(
    env: *mut *const *const c_void,
    _this: JObject,
    uri: JString,
) {
    crate::media_bridge::set_saf_folder(get_string(env, uri));
}
