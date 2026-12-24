//! Windows-часть помощника «Мой ПК» (волна 5, блок 5): именованный канал и проверка подключившегося, SID и токены,
//! проверка защиты установки (dpp.exe и папки над ним), handoff-файл, папка страховки в ProgramData с ACL, реестр и
//! службы через WinAPI, запуск через UAC (`runas`).
//!
//! Небезопасные вызовы — это WinAPI с буферами, длина которых передаётся тут же; дескрипторы, ключи реестра и память
//! WinAPI освобождают обёртки при выходе из области видимости. Окружение повышенного процесса недоверенное (его
//! собирает Windows из переменных пользователя): помощник не раскрывает переменные окружения и не берёт из них пути.

use super::{
    check_account, check_handoff_path, exit_error, install_chain, install_object_protected,
    new_session_name, prepare_level, raw_to_reg_value, reg_export_text, reg_value_raw, serve,
    session_name_ok, store_object_trusted, store_rel_ok, tech, AceKind, AceView, Backend, Conn,
    FirewallProfiles, FirewallProtocol, FirewallRemote, FirewallRule, Handoff, HelperClient,
    HelperCtx, Hive, InstallRole, IoFail, LaunchError, LevelState, PeerInfo, ProcessWatch,
    RegSection, ServeEnd, ServerConfig, ServiceState, SnapshotStore, StoreFail, StoreLevel,
    CONNECT_TIMEOUT, EXIT_BAD_HANDOFF, EXIT_INSTALL_NOT_PROTECTED, EXIT_NOT_ELEVATED,
    EXIT_NO_CLIENT, EXIT_PIPE, FRAME_TIMEOUT, HANDSHAKE_TIMEOUT, HELPER_SUBCOMMAND, IDLE_SECS,
    MAX_EXPORT_BYTES, MAX_HANDOFF_BYTES, MAX_SESSION_SECS, PROTOCOL_VERSION, REG_LINK_T,
    UAC_TIMEOUT, UNAVAILABLE_INSTALL,
};
use crate::db::Node;
use crate::syshelp::{command_protected, RegKind, RegValue, ServiceStart, PROTECTED_TARGET_RU};
use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS,
    ERROR_BROKEN_PIPE, ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, ERROR_INSUFFICIENT_BUFFER,
    ERROR_IO_PENDING, ERROR_MORE_DATA, ERROR_NO_DATA, ERROR_NO_MORE_ITEMS, ERROR_OPERATION_ABORTED,
    ERROR_PATH_NOT_FOUND, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, ERROR_PIPE_NOT_CONNECTED,
    ERROR_PRIVILEGE_NOT_HELD, ERROR_SERVICE_ALREADY_RUNNING, ERROR_SERVICE_DOES_NOT_EXIST,
    ERROR_SERVICE_NOT_ACTIVE, ERROR_SUCCESS, FILETIME, GENERIC_READ, GENERIC_WRITE, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
    ConvertStringSidToSidW, GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT, SE_OBJECT_TYPE,
};
use windows_sys::Win32::Security::{
    GetAce, GetSecurityDescriptorDacl, GetSecurityDescriptorOwner, GetSidSubAuthority,
    GetSidSubAuthorityCount, GetTokenInformation, IsValidSid, TokenElevation, TokenIntegrityLevel,
    TokenSessionId, TokenUser, ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, DACL_SECURITY_INFORMATION,
    INHERIT_ONLY_ACE, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES,
    TOKEN_ELEVATION, TOKEN_INFORMATION_CLASS, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateDirectoryW, CreateFileW, FileDispositionInfo, FileRenameInfo, FlushFileBuffers,
    GetDriveTypeW, GetFileInformationByHandle, GetFileSizeEx, GetFinalPathNameByHandleW, ReadFile,
    SetFileInformationByHandle, WriteFile, BY_HANDLE_FILE_INFORMATION, CREATE_NEW, DELETE,
    FILE_APPEND_DATA, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_DELETE_ON_CLOSE, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_FLAG_OVERLAPPED, FILE_FLAG_WRITE_THROUGH, FILE_LIST_DIRECTORY, FILE_NAME_NORMALIZED,
    FILE_READ_ATTRIBUTES, FILE_READ_DATA, FILE_RENAME_INFO, FILE_SHARE_DELETE, FILE_SHARE_NONE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_WRITE_DATA, OPEN_ALWAYS, OPEN_EXISTING,
    PIPE_ACCESS_DUPLEX, READ_CONTROL, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT, SYNCHRONIZE,
    VOLUME_NAME_DOS,
};
use windows_sys::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeClientProcessId, GetNamedPipeServerProcessId,
    WaitNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
#[cfg(test)]
use windows_sys::Win32::System::Registry::HKEY_USERS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW,
    RegQueryInfoKeyW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_LOCAL_MACHINE,
    KEY_CREATE_SUB_KEY, KEY_QUERY_VALUE, KEY_READ, KEY_SET_VALUE, KEY_WOW64_64KEY,
    REG_CREATED_NEW_KEY, REG_OPTION_NON_VOLATILE, REG_OPTION_OPEN_LINK,
};
use windows_sys::Win32::System::Services::{
    ChangeServiceConfig2W, ChangeServiceConfigW, CloseServiceHandle, ControlService,
    OpenSCManagerW, OpenServiceW, QueryServiceConfig2W, QueryServiceConfigW, QueryServiceStatus,
    StartServiceW, QUERY_SERVICE_CONFIGW, SC_HANDLE, SC_MANAGER_CONNECT, SERVICE_AUTO_START,
    SERVICE_CHANGE_CONFIG, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, SERVICE_CONTROL_STOP,
    SERVICE_DELAYED_AUTO_START_INFO, SERVICE_DEMAND_START, SERVICE_DISABLED, SERVICE_NO_CHANGE,
    SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS, SERVICE_START, SERVICE_START_PENDING,
    SERVICE_STATUS, SERVICE_STOP, SERVICE_STOPPED, SERVICE_STOP_PENDING,
};
use windows_sys::Win32::System::SystemInformation::{
    GetSystemDirectoryW, GetSystemWindowsDirectoryW,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, GetCurrentProcessId, GetExitCodeProcess, GetProcessId,
    GetProcessTimes, OpenProcess, OpenProcessToken, ResetEvent, TerminateProcess,
    WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::UI::Shell::{
    ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
    SEE_MASK_UNICODE, SHELLEXECUTEINFOW,
};

const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
const ACCESS_DENIED_ACE_TYPE: u8 = 1;
/// RID уровня целостности Medium: клиент канала ниже этого (Low, AppContainer) не принимается.
const MEDIUM_RID: u32 = 0x2000;
/// GetDriveTypeW: локальный несъёмный диск (WindowsProgramming не подключён ради одной константы).
const DRIVE_FIXED: u32 = 3;
/// Открытие пути, который мог подставить пользователь: если это окажется именованный канал, его сервер узнает только,
/// кто подключился, но не сможет действовать от имени помощника (администратора).
const SQOS: u32 = SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION;
/// Чтение и запись канала без FILE_CREATE_PIPE_INSTANCE (0x4): второй экземпляр канала пользователь не откроет.
const PIPE_CLIENT_MASK: &str = "0x12019b";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_REG_VALUE: usize = 1024 * 1024;
const MAX_EXPORT_KEYS: usize = 2000;
const MAX_EXPORT_DEPTH: usize = 16;
const SERVICE_WAIT: Duration = Duration::from_secs(20);
const POWERCFG_TIMEOUT: Duration = Duration::from_secs(30);
/// SetDefaultDllDirectories: только System32.
const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;

// LibraryLoader в windows-sys не подключён (фича ради одной функции); связывание — как у windows-sys (raw-dylib).
#[link(name = "kernel32.dll", kind = "raw-dylib", modifiers = "+verbatim")]
extern "system" {
    fn SetDefaultDllDirectories(flags: u32) -> i32;
}

/// Помощник, первым делом: DLL, которые процесс загрузит дальше (LoadLibrary без полного пути, отложенный импорт),
/// ищутся только в System32, не в папке программы и не в текущей. Статический импорт exe загружен ещё до `main` —
/// от подложенной рядом DLL защищает только проверка папки установки (`install_guard`).
pub(crate) fn harden_dll_search() {
    // SAFETY: без указателей; ошибка (очень старая Windows) не мешает работе.
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_path(p: &Path) -> Vec<u16> {
    p.as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn last_error() -> u32 {
    // SAFETY: без параметров.
    unsafe { GetLastError() }
}

/// Ошибка WinAPI: спокойный текст для пользователя и техническая вставка с кодом Windows (`split_technical` уносит её
/// в `details` и журналы, в `message` её нет).
fn win_err(what: &str, code: u32) -> String {
    format!(
        "{what}: {}{}",
        calm_win_error(code),
        tech(std::io::Error::from_raw_os_error(code as i32))
    )
}

fn calm_win_error(code: u32) -> &'static str {
    const SHARING_VIOLATION: u32 = 32;
    const LOCK_VIOLATION: u32 = 33;
    const FILE_EXISTS: u32 = 80;
    const DISK_FULL: u32 = 112;
    match code {
        ERROR_ACCESS_DENIED => "нет доступа",
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => "не найдено",
        SHARING_VIOLATION | LOCK_VIOLATION => "занято другой программой",
        ERROR_ALREADY_EXISTS | FILE_EXISTS => "уже существует",
        ERROR_CANCELLED => "отменено",
        DISK_FULL => "на диске нет места",
        _ => "сбой Windows",
    }
}

/// Дескриптор ядра, который закрывается при выходе из области видимости.
pub(crate) struct OwnedHandle(HANDLE);

// SAFETY: дескриптор ядра можно использовать и закрывать из любого потока.
unsafe impl Send for OwnedHandle {}
// SAFETY: см. выше; общих изменяемых данных в обёртке нет.
unsafe impl Sync for OwnedHandle {}

impl OwnedHandle {
    fn from_raw(h: HANDLE) -> Option<Self> {
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            None
        } else {
            Some(Self(h))
        }
    }

    pub(crate) fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: дескриптор открыт этим кодом и закрывается один раз.
        unsafe { CloseHandle(self.0) };
    }
}

/// Память, выделенная WinAPI через LocalAlloc (строки SID, дескрипторы безопасности).
struct LocalMem(*mut c_void);

impl Drop for LocalMem {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: указатель выдан функцией WinAPI, память которой освобождается LocalFree.
            unsafe { LocalFree(self.0) };
        }
    }
}

/// # Safety
/// `p` — null или строка UTF-16 с завершающим нулём.
unsafe fn wide_ptr_to_string(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    while *p.add(len) != 0 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
}

fn same_path(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

// ---------------------------------------------------------------------------
// Токены и SID

fn token_info(token: HANDLE, class: TOKEN_INFORMATION_CLASS) -> Result<Vec<u64>, String> {
    let mut needed = 0u32;
    // SAFETY: запрос размера: буфера нет, длина 0.
    unsafe { GetTokenInformation(token, class, null_mut(), 0, &mut needed) };
    if needed == 0 || needed > 64 * 1024 {
        return Err(win_err("сведения токена", last_error()));
    }
    let mut buf = vec![0u64; (needed as usize).div_ceil(8)];
    let len = (buf.len() * 8) as u32;
    // SAFETY: буфер не меньше `needed` байт и выровнен по 8.
    if unsafe { GetTokenInformation(token, class, buf.as_mut_ptr().cast(), len, &mut needed) } == 0
    {
        return Err(win_err("сведения токена", last_error()));
    }
    Ok(buf)
}

fn sid_string(sid: PSID) -> Result<String, String> {
    let mut text: *mut u16 = null_mut();
    // SAFETY: SID получен от WinAPI; строку освобождает LocalMem.
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
        return Err(win_err("SID", last_error()));
    }
    let _free = LocalMem(text.cast());
    // SAFETY: строка от ConvertSidToStringSidW оканчивается нулём.
    Ok(unsafe { wide_ptr_to_string(text) })
}

fn token_user_sid(token: HANDLE) -> Result<String, String> {
    let buf = token_info(token, TokenUser)?;
    // SAFETY: GetTokenInformation(TokenUser) кладёт в начало буфера TOKEN_USER, SID — внутри того же буфера.
    let user = unsafe { &*(buf.as_ptr() as *const TOKEN_USER) };
    sid_string(user.User.Sid)
}

fn token_integrity(token: HANDLE) -> Result<u32, String> {
    let buf = token_info(token, TokenIntegrityLevel)?;
    // SAFETY: TokenIntegrityLevel — TOKEN_MANDATORY_LABEL, SID метки внутри того же буфера.
    unsafe {
        let label = &*(buf.as_ptr() as *const TOKEN_MANDATORY_LABEL);
        let sid = label.Label.Sid;
        let count = *GetSidSubAuthorityCount(sid);
        if count == 0 {
            return Err("метка целостности без RID".to_string());
        }
        Ok(*GetSidSubAuthority(sid, u32::from(count) - 1))
    }
}

fn token_is_elevated(token: HANDLE) -> Result<bool, String> {
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut len = 0u32;
    let size = size_of::<TOKEN_ELEVATION>() as u32;
    // SAFETY: буфер — TOKEN_ELEVATION своего размера.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            size,
            &mut len,
        )
    };
    if ok == 0 {
        return Err(win_err("повышение токена", last_error()));
    }
    Ok(elevation.TokenIsElevated != 0)
}

fn process_token(process: HANDLE) -> Result<OwnedHandle, String> {
    let mut token: HANDLE = null_mut();
    // SAFETY: дескриптор процесса действителен; токен закрывает OwnedHandle.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return Err(win_err("токен процесса", last_error()));
    }
    OwnedHandle::from_raw(token).ok_or_else(|| "пустой токен процесса".to_string())
}

/// SID пользователя этого процесса (`S-1-5-21-…`).
pub(crate) fn current_user_sid() -> Result<String, String> {
    // SAFETY: псевдодескриптор текущего процесса закрывать не нужно.
    let token = process_token(unsafe { GetCurrentProcess() })?;
    token_user_sid(token.raw())
}

/// Повышен ли токен этого процесса (UAC).
pub(crate) fn current_elevated() -> Result<bool, String> {
    // SAFETY: см. current_user_sid.
    let token = process_token(unsafe { GetCurrentProcess() })?;
    token_is_elevated(token.raw())
}

fn token_session(token: HANDLE) -> Result<u32, String> {
    let mut session = 0u32;
    let mut len = 0u32;
    // SAFETY: буфер — u32 своего размера.
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenSessionId,
            (&mut session as *mut u32).cast(),
            size_of::<u32>() as u32,
            &mut len,
        )
    };
    if ok == 0 {
        return Err(win_err("сеанс токена", last_error()));
    }
    Ok(session)
}

/// Время создания процесса (FILETIME, интервалы по 100 нс): вместе с PID однозначно указывает на процесс — PID
/// после его завершения может достаться другому.
fn process_started(process: HANDLE) -> Result<u64, String> {
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: дескриптор процесса действителен, структуры своего размера.
    if unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) } == 0 {
        return Err(win_err("время запуска процесса", last_error()));
    }
    Ok((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
}

/// Время создания этого процесса (для handoff-файла узла).
pub(crate) fn current_process_started() -> Result<u64, String> {
    // SAFETY: псевдодескриптор текущего процесса закрывать не нужно.
    process_started(unsafe { GetCurrentProcess() })
}

fn current_session() -> Result<u32, String> {
    // SAFETY: см. current_user_sid.
    let token = process_token(unsafe { GetCurrentProcess() })?;
    token_session(token.raw())
}

/// Кто процесс `pid`: SID пользователя, RID уровня целостности, время создания и сеанс служб терминалов.
struct ProcIdentity {
    sid: String,
    rid: u32,
    started: u64,
    session: u32,
}

fn process_identity(pid: u32) -> Result<ProcIdentity, String> {
    // SAFETY: только запрос сведений; дескриптор закрывает OwnedHandle.
    let process =
        OwnedHandle::from_raw(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) })
            .ok_or_else(|| win_err("процесс", last_error()))?;
    let token = process_token(process.raw())?;
    Ok(ProcIdentity {
        sid: token_user_sid(token.raw())?,
        rid: token_integrity(token.raw())?,
        started: process_started(process.raw())?,
        session: token_session(token.raw())?,
    })
}

/// Текстовый SID, который разбирает сама Windows.
fn sid_parses(sid: &str) -> bool {
    let w = wide(sid);
    let mut p: PSID = null_mut();
    // SAFETY: строка с нулём; SID освобождает LocalMem.
    if unsafe { ConvertStringSidToSidW(w.as_ptr(), &mut p) } == 0 {
        return false;
    }
    let _free = LocalMem(p);
    // SAFETY: SID только что выделен WinAPI.
    unsafe { IsValidSid(p) != 0 }
}

// ---------------------------------------------------------------------------
// Дескрипторы безопасности

/// Дескриптор безопасности из SDDL.
pub(crate) struct Sd(LocalMem);

impl Sd {
    pub(crate) fn parse(sddl: &str) -> Result<Sd, String> {
        let w = wide(sddl);
        let mut p: PSECURITY_DESCRIPTOR = null_mut();
        // SAFETY: строка с нулём; дескриптор освобождает LocalMem.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                w.as_ptr(),
                SDDL_REVISION_1,
                &mut p,
                null_mut(),
            )
        } == 0
        {
            return Err(win_err("права доступа (SDDL)", last_error()));
        }
        Ok(Sd(LocalMem(p)))
    }

    fn attrs(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0 .0,
            bInheritHandle: 0,
        }
    }

    #[cfg(test)]
    pub(crate) fn ptr(&self) -> PSECURITY_DESCRIPTOR {
        self.0 .0
    }
}

/// Создаёт объект с DACL и меткой целостности; если метку поставить нельзя (нет привилегии), — только с DACL.
fn with_label<T>(
    dacl: &str,
    label: &str,
    mut create: impl FnMut(&SECURITY_ATTRIBUTES) -> Result<T, u32>,
) -> Result<T, String> {
    let sd = Sd::parse(&format!("{dacl}{label}"))?;
    match create(&sd.attrs()) {
        Err(ERROR_PRIVILEGE_NOT_HELD) => {
            let sd = Sd::parse(dacl)?;
            create(&sd.attrs()).map_err(|e| win_err("создание объекта", e))
        }
        other => other.map_err(|e| win_err("создание объекта", e)),
    }
}

/// Дескриптор безопасности объекта (владелец и DACL).
fn object_sd(h: HANDLE, kind: SE_OBJECT_TYPE) -> Result<LocalMem, String> {
    let mut sd: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: отдельные указатели владельца и DACL не нужны (они внутри sd); sd освобождает LocalMem.
    let rc = unsafe {
        GetSecurityInfo(
            h,
            kind,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            &mut sd,
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(win_err("права доступа объекта", rc));
    }
    Ok(LocalMem(sd))
}

/// # Safety
/// `sd` — действительный дескриптор безопасности.
unsafe fn sd_owner(sd: PSECURITY_DESCRIPTOR) -> Result<String, String> {
    let mut owner: PSID = null_mut();
    let mut defaulted = 0;
    if GetSecurityDescriptorOwner(sd, &mut owner, &mut defaulted) == 0 || owner.is_null() {
        return Err("у файла нет владельца".to_string());
    }
    sid_string(owner)
}

/// # Safety
/// `sd` — действительный дескриптор безопасности.
unsafe fn sd_has_dacl(sd: PSECURITY_DESCRIPTOR) -> bool {
    let mut present = 0;
    let mut defaulted = 0;
    let mut dacl: *mut ACL = null_mut();
    GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) != 0
        && present != 0
        && !dacl.is_null()
}

/// Владелец и DACL в виде для проверок helper.rs ([`super::acl_controlled`]); `None` вместо DACL — его нет (доступ
/// у всех). Разрешающие и запрещающие записи разбираются, прочие типы — [`AceKind::Other`].
///
/// # Safety
/// `sd` — действительный дескриптор безопасности.
pub(crate) unsafe fn sd_view(
    sd: PSECURITY_DESCRIPTOR,
) -> Result<(String, Option<Vec<AceView>>), String> {
    let owner = sd_owner(sd)?;
    let mut present = 0;
    let mut defaulted = 0;
    let mut dacl: *mut ACL = null_mut();
    if GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) == 0 {
        return Err(win_err("DACL", last_error()));
    }
    if present == 0 || dacl.is_null() {
        return Ok((owner, None));
    }
    let mut aces = Vec::new();
    for i in 0..u32::from((*dacl).AceCount) {
        let mut ace: *mut c_void = null_mut();
        if GetAce(dacl, i, &mut ace) == 0 {
            return Err(win_err("запись DACL", last_error()));
        }
        let header = &*(ace as *const ACE_HEADER);
        let inherit_only = u32::from(header.AceFlags) & INHERIT_ONLY_ACE != 0;
        let view = match header.AceType {
            // У запрещающей записи то же устройство, что у разрешающей: заголовок, маска, SID.
            t @ (ACCESS_ALLOWED_ACE_TYPE | ACCESS_DENIED_ACE_TYPE) => {
                let a = &*(ace as *const ACCESS_ALLOWED_ACE);
                let sid = sid_string(&a.SidStart as *const u32 as PSID)?;
                let kind = if t == ACCESS_ALLOWED_ACE_TYPE {
                    AceKind::Allow
                } else {
                    AceKind::Deny
                };
                AceView {
                    kind,
                    inherit_only,
                    mask: a.Mask,
                    sid,
                }
            }
            _ => AceView {
                kind: AceKind::Other,
                inherit_only,
                mask: 0,
                sid: String::new(),
            },
        };
        aces.push(view);
    }
    Ok((owner, Some(aces)))
}

fn handle_view(h: &OwnedHandle) -> Result<(String, Option<Vec<AceView>>), String> {
    let sd = object_sd(h.raw(), SE_FILE_OBJECT)?;
    // SAFETY: дескриптор безопасности только что получен.
    unsafe { sd_view(sd.0) }
}

/// Объект страховки создан помощником с правами (владелец — Администраторы или SYSTEM, писать и удалять могут только они).
fn handle_trusted(h: &OwnedHandle) -> Result<bool, String> {
    let (owner, dacl) = handle_view(h)?;
    Ok(store_object_trusted(&owner, dacl.as_deref()))
}

/// Локальный несъёмный диск (`C:\…` или `\\?\C:\…`): сетевые, съёмные и виртуальные диски — нет.
fn drive_fixed(path: &str) -> Result<(), String> {
    let plain = path.strip_prefix(r"\\?\").unwrap_or(path);
    let b = plain.as_bytes();
    if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
        return Err("путь не на локальном диске (C:\\…)".to_string());
    }
    let root = wide(&plain[..3]);
    // SAFETY: строка с нулём.
    if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
        return Err("путь не на локальном несъёмном диске".to_string());
    }
    Ok(())
}

fn strip_verbatim(p: &str) -> &str {
    p.strip_prefix(r"\\?\").unwrap_or(p)
}

// ---------------------------------------------------------------------------
// Файлы

fn create_file(
    path: &[u16],
    access: u32,
    share: u32,
    sa: *const SECURITY_ATTRIBUTES,
    disposition: u32,
    flags: u32,
) -> Result<OwnedHandle, u32> {
    // SAFETY: путь с нулём; атрибуты безопасности (если есть) живы на время вызова.
    let h = unsafe {
        CreateFileW(
            path.as_ptr(),
            access,
            share,
            sa,
            disposition,
            flags,
            null_mut(),
        )
    };
    OwnedHandle::from_raw(h).ok_or_else(last_error)
}

fn file_info(h: &OwnedHandle) -> Result<BY_HANDLE_FILE_INFORMATION, String> {
    // SAFETY: обычная структура из чисел, нули допустимы.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: дескриптор действителен, структура своего размера.
    if unsafe { GetFileInformationByHandle(h.raw(), &mut info) } == 0 {
        return Err(win_err("сведения о файле", last_error()));
    }
    Ok(info)
}

fn plain_file(h: &OwnedHandle) -> Result<(), String> {
    let info = file_info(h)?;
    if info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0
        || info.nNumberOfLinks != 1
    {
        return Err("не обычный файл (папка, ссылка или жёсткая ссылка)".to_string());
    }
    Ok(())
}

/// Файл программы: не папка и не точка повторной обработки. Другие жёсткие ссылки на exe защиту не ослабляют: права у
/// файла одни на все его имена, а запускается он по проверенному пути (у файлов System32 ссылок несколько — из WinSxS).
fn program_file(h: &OwnedHandle) -> Result<(), String> {
    let info = file_info(h)?;
    if info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        return Err("файл программы — не обычный файл (папка или ссылка)".to_string());
    }
    Ok(())
}

fn final_path(h: &OwnedHandle) -> Result<String, String> {
    let mut buf = vec![0u16; 1024];
    loop {
        // SAFETY: буфер указанной длины.
        let n = unsafe {
            GetFinalPathNameByHandleW(
                h.raw(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
            )
        } as usize;
        if n == 0 {
            return Err(win_err("настоящий путь", last_error()));
        }
        if n < buf.len() {
            return Ok(String::from_utf16_lossy(&buf[..n]));
        }
        if n > 32 * 1024 {
            return Err("путь слишком длинный".to_string());
        }
        buf.resize(n + 1, 0);
    }
}

fn read_all(h: &OwnedHandle, max: usize) -> Result<Vec<u8>, String> {
    let mut size: i64 = 0;
    // SAFETY: дескриптор действителен.
    if unsafe { GetFileSizeEx(h.raw(), &mut size) } == 0 {
        return Err(win_err("размер файла", last_error()));
    }
    if size < 0 || size as u64 > max as u64 {
        return Err(format!("файл больше {max} байт"));
    }
    let mut buf = vec![0u8; size as usize];
    let mut off = 0usize;
    while off < buf.len() {
        let mut n = 0u32;
        // SAFETY: запись в свой буфер в пределах его длины, синхронный дескриптор.
        if unsafe {
            ReadFile(
                h.raw(),
                buf[off..].as_mut_ptr(),
                (buf.len() - off) as u32,
                &mut n,
                null_mut(),
            )
        } == 0
        {
            return Err(win_err("чтение файла", last_error()));
        }
        if n == 0 {
            break;
        }
        off += n as usize;
    }
    buf.truncate(off);
    Ok(buf)
}

fn write_all(h: &OwnedHandle, data: &[u8]) -> Result<(), String> {
    let mut off = 0usize;
    while off < data.len() {
        let mut n = 0u32;
        // SAFETY: чтение своего буфера в пределах его длины, синхронный дескриптор.
        if unsafe {
            WriteFile(
                h.raw(),
                data[off..].as_ptr(),
                (data.len() - off) as u32,
                &mut n,
                null_mut(),
            )
        } == 0
            || n == 0
        {
            return Err(win_err("запись файла", last_error()));
        }
        off += n as usize;
    }
    Ok(())
}

/// Удаление файла через уже открытый дескриптор (с правом DELETE): путь второй раз не разбирается.
fn delete_by_handle(h: &OwnedHandle) {
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: структура своего размера.
    unsafe {
        SetFileInformationByHandle(
            h.raw(),
            FileDispositionInfo,
            (&info as *const FILE_DISPOSITION_INFO).cast(),
            size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    };
}

/// Папка без перехода по ссылкам: открывается сама точка повторной обработки, и тогда это не «обычная папка». Пока
/// дескриптор открыт, папку нельзя переименовать или удалить (нет FILE_SHARE_DELETE).
fn open_dir(path: &Path) -> Result<OwnedHandle, String> {
    let h = create_file(
        &wide_path(path),
        FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | READ_CONTROL | SYNCHRONIZE,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        null(),
        OPEN_EXISTING,
        FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT | SQOS,
    )
    .map_err(|e| win_err(&format!("папка {}", path.display()), e))?;
    let info = file_info(&h)?;
    if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0
        || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
    {
        return Err(format!(
            "{} — не обычная папка (ссылка или файл)",
            path.display()
        ));
    }
    Ok(h)
}

fn create_dir(path: &str, sddl: &str) -> Result<bool, String> {
    let sd = Sd::parse(sddl)?;
    let sa = sd.attrs();
    let w = wide(path);
    // SAFETY: путь с нулём, атрибуты живы на время вызова.
    if unsafe { CreateDirectoryW(w.as_ptr(), &sa) } != 0 {
        return Ok(true);
    }
    match last_error() {
        ERROR_ALREADY_EXISTS => Ok(false),
        e => Err(win_err(&format!("папка {path}"), e)),
    }
}

// ---------------------------------------------------------------------------
// Защита установки: dpp.exe и папки над ним

/// Почему проверка установки не прошла.
#[derive(Debug)]
pub(crate) enum InstallFail {
    /// exe или папка над ним доступны на запись (переименование, смену прав) без прав администратора, либо программа
    /// не на локальном несъёмном диске.
    NotProtected(String),
    /// Проверить не удалось (ошибка ввода-вывода).
    Failed(String),
}

/// dpp.exe и все папки над ним, открытые без FILE_SHARE_WRITE и FILE_SHARE_DELETE: пока дескрипторы открыты, файл
/// нельзя изменить, а его и папки — переименовать или удалить (подменить путь к программе).
pub(crate) struct InstallGuard {
    /// Путь для запуска (`C:\Program Files\…\dpp.exe`, настоящий, без ссылок).
    pub(crate) exe: String,
    _handles: Vec<OwnedHandle>,
}

fn object_protected(h: &OwnedHandle, role: InstallRole) -> Result<bool, InstallFail> {
    let (owner, dacl) = handle_view(h).map_err(InstallFail::Failed)?;
    Ok(install_object_protected(&owner, dacl.as_deref(), role))
}

/// Проверяет `exe` и папки над ним по дескрипторам (права читаются у открытого объекта, а не по пути) и держит их
/// открытыми. Ссылки по пути разрешаются один раз (GetFinalPathNameByHandle), дальше — только настоящие папки.
pub(crate) fn install_guard(exe: &Path) -> Result<InstallGuard, InstallFail> {
    let not_protected = |m: &str| InstallFail::NotProtected(m.to_string());
    let file = create_file(
        &wide_path(exe),
        GENERIC_READ | READ_CONTROL | SYNCHRONIZE,
        FILE_SHARE_READ,
        null(),
        OPEN_EXISTING,
        FILE_ATTRIBUTE_NORMAL | SQOS,
    )
    .map_err(|e| InstallFail::Failed(win_err("файл программы", e)))?;
    program_file(&file).map_err(InstallFail::Failed)?;
    let real = final_path(&file).map_err(InstallFail::Failed)?;
    let (plain, chain) = install_chain(&real).map_err(InstallFail::NotProtected)?;
    drive_fixed(&plain).map_err(InstallFail::NotProtected)?;
    if !object_protected(&file, InstallRole::Exe)? {
        return Err(not_protected(
            "файл программы доступен на запись без прав администратора",
        ));
    }
    let mut handles = vec![file];
    let app_dir = chain.first().map(|(d, _)| d.clone());
    for (dir, role) in chain {
        let h = open_dir(Path::new(&dir)).map_err(InstallFail::Failed)?;
        let real_dir = final_path(&h).map_err(InstallFail::Failed)?;
        if !same_path(strip_verbatim(&real_dir), &dir) {
            return Err(not_protected(
                "путь к программе изменился во время проверки",
            ));
        }
        if !object_protected(&h, role)? {
            return Err(not_protected(
                "папка программы доступна на запись без прав администратора",
            ));
        }
        handles.push(h);
    }
    // Папка программы защищена (новых файлов не добавить), но уже лежащая в ней библиотека, доступная на запись без
    // прав администратора, тоже была бы подменой DLL: проверяются и держатся открытыми все такие файлы.
    if let Some(dir) = app_dir {
        handles.extend(app_dir_libraries(Path::new(&dir))?);
    }
    Ok(InstallGuard {
        exe: plain,
        _handles: handles,
    })
}

/// Файлы рядом с exe, которые загрузчик Windows может взять вместо системных (`*.dll`, `dpp.exe.manifest`,
/// `dpp.exe.local`, см. `is_loader_file_name`): каждый — обычный файл (не ссылка), защищённый от записи без прав
/// администратора; дескрипторы без разделения записи и удаления держат их неизменными до ответа в окне UAC.
fn app_dir_libraries(dir: &Path) -> Result<Vec<OwnedHandle>, InstallFail> {
    let entries = std::fs::read_dir(dir)
        .map_err(|e| InstallFail::Failed(format!("папка программы не прочитана{}", tech(e))))?;
    let mut out = Vec::new();
    for entry in entries {
        let entry = entry
            .map_err(|e| InstallFail::Failed(format!("папка программы не прочитана{}", tech(e))))?;
        if !super::is_loader_file_name(&entry.file_name().to_string_lossy()) {
            continue;
        }
        let h = create_file(
            &wide_path(&entry.path()),
            GENERIC_READ | READ_CONTROL | SYNCHRONIZE,
            FILE_SHARE_READ,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT | SQOS,
        )
        .map_err(|e| InstallFail::Failed(win_err("библиотека рядом с программой", e)))?;
        let info = file_info(&h).map_err(InstallFail::Failed)?;
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(InstallFail::NotProtected(
                "рядом с программой лежит ссылка вместо библиотеки".to_string(),
            ));
        }
        if !object_protected(&h, InstallRole::Exe)? {
            return Err(InstallFail::NotProtected(
                "рядом с программой лежит библиотека (DLL), которую можно изменить без прав администратора".to_string(),
            ));
        }
        out.push(h);
    }
    Ok(out)
}

/// Помощник: его собственный exe — в защищённой папке (вторая линия после проверки узла до окна UAC).
fn check_own_install() -> Result<(), (i32, String)> {
    let fail = |m: String| (EXIT_INSTALL_NOT_PROTECTED, m);
    let exe = std::env::current_exe().map_err(|e| fail(e.to_string()))?;
    match install_guard(&exe) {
        Ok(_) => Ok(()),
        Err(InstallFail::NotProtected(m)) | Err(InstallFail::Failed(m)) => Err(fail(m)),
    }
}

// ---------------------------------------------------------------------------
// handoff-файл

/// handoff-файл узла: открыт без разделения записи и удаления (его нельзя изменить, переименовать или подменить) и с
/// удалением при закрытии — закрывается после подключения помощника, при сбое запуска или с концом процесса узла.
pub(crate) struct HandoffFile {
    _handle: OwnedHandle,
    /// Настоящий путь (`C:\…\syshelp\helper-<32 hex>.json`) — его узел передаёт помощнику.
    pub(crate) path: String,
    /// SHA-256 содержимого — тоже в командную строку помощника: подменённое содержимое он не примет.
    pub(crate) sha256: String,
}

/// Узел: файл `helper-<32 hex>.json` с ACL «пользователь, SYSTEM, Администраторы» и меткой Medium без чтения снизу
/// (процессы Low и AppContainer того же пользователя его не прочитают). Без ACL (FAT) и не на локальном несъёмном
/// диске файл не создаётся.
pub(crate) fn write_handoff(dir: &Path, handoff: &Handoff) -> Result<HandoffFile, String> {
    let path = dir.join(format!(
        "helper-{}.json",
        crate::crypto::hex(&crate::crypto::random_bytes(16))
    ));
    let body = serde_json::to_vec(handoff).map_err(|e| e.to_string())?;
    let w = wide_path(&path);
    let dacl = format!("D:P(A;;FA;;;{})(A;;FA;;;SY)(A;;FA;;;BA)", handoff.user_sid);
    let flags = FILE_ATTRIBUTE_NORMAL | FILE_FLAG_WRITE_THROUGH | FILE_FLAG_DELETE_ON_CLOSE | SQOS;
    // Закрытие дескриптора при любой ошибке ниже удаляет файл (FILE_FLAG_DELETE_ON_CLOSE).
    let file = with_label(&dacl, "S:(ML;;NRNWNX;;;ME)", |sa| {
        create_file(
            &w,
            GENERIC_WRITE | READ_CONTROL | DELETE,
            FILE_SHARE_READ,
            sa,
            CREATE_NEW,
            flags,
        )
    })
    .map_err(|e| format!("handoff-файл не создан: {e}"))?;
    // SAFETY: дескриптор безопасности только что получен.
    let has_acl = object_sd(file.raw(), SE_FILE_OBJECT)
        .map(|sd| unsafe { sd_has_dacl(sd.0) })
        .unwrap_or(false);
    if !has_acl {
        return Err(
            "на этом диске нет прав доступа к файлам (FAT?): секрет помощника записать некуда"
                .to_string(),
        );
    }
    write_all(&file, &body)?;
    // SAFETY: дескриптор файла действителен.
    if unsafe { FlushFileBuffers(file.raw()) } == 0 {
        return Err(win_err("запись handoff-файла", last_error()));
    }
    let real = final_path(&file)?;
    check_handoff_path(Path::new(&real))?;
    drive_fixed(&real)?;
    Ok(HandoffFile {
        _handle: file,
        path: strip_verbatim(&real).to_string(),
        sha256: crate::crypto::sha256_hex(&body),
    })
}

/// Помощник: читает handoff-файл, ничего не удаляя (удаляет узел, закрывая свой дескриптор). Открывается с запретом
/// олицетворения (если путь ведёт к каналу), без перехода по ссылке в последней части пути; файл должен быть обычным
/// (не папка, не ссылка, одна жёсткая ссылка), на локальном несъёмном диске и открыться ровно по своему пути.
/// Возвращает содержимое и SID владельца файла.
pub(crate) fn read_handoff(path: &Path) -> Result<(Vec<u8>, String), String> {
    let file = create_file(
        &wide_path(path),
        GENERIC_READ | READ_CONTROL | SYNCHRONIZE,
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        null(),
        OPEN_EXISTING,
        FILE_FLAG_OPEN_REPARSE_POINT | SQOS,
    )
    .map_err(|e| win_err("handoff-файл", e))?;
    plain_file(&file).map_err(|e| format!("handoff-файл: {e}"))?;
    let real = final_path(&file)?;
    let expected = path.to_string_lossy();
    if !same_path(strip_verbatim(&real), strip_verbatim(&expected)) {
        return Err("handoff-файл открылся не по своему пути (ссылка в пути)".to_string());
    }
    drive_fixed(&real)?;
    let sd = object_sd(file.raw(), SE_FILE_OBJECT)?;
    // SAFETY: дескриптор безопасности только что получен.
    let owner = unsafe { sd_owner(sd.0) }?;
    let bytes = read_all(&file, MAX_HANDOFF_BYTES)?;
    Ok((bytes, owner))
}

// ---------------------------------------------------------------------------
// Канал

fn new_event() -> Result<OwnedHandle, String> {
    // SAFETY: безымянное событие с ручным сбросом.
    OwnedHandle::from_raw(unsafe { CreateEventW(null(), 1, 0, null()) })
        .ok_or_else(|| win_err("событие", last_error()))
}

fn pipe_fail(code: u32) -> IoFail {
    match code {
        ERROR_BROKEN_PIPE | ERROR_NO_DATA | ERROR_PIPE_NOT_CONNECTED => IoFail::Closed,
        ERROR_OPERATION_ABORTED => IoFail::Timeout,
        e => IoFail::Other(win_err("канал", e)),
    }
}

fn wait_ms(deadline: Instant) -> u32 {
    deadline
        .saturating_duration_since(Instant::now())
        .as_millis()
        .min(u128::from(u32::MAX - 1)) as u32
}

/// Ждёт перекрытую операцию до срока. По сроку отменяет её и дожидается отмены: только после этого буфер и
/// OVERLAPPED свободны. `err` — `None`, если вызов завершился сразу, иначе код ошибки сразу после вызова.
fn io_finish(
    h: HANDLE,
    ov: &OVERLAPPED,
    err: Option<u32>,
    deadline: Instant,
) -> Result<u32, IoFail> {
    let mut n = 0u32;
    if let Some(e) = err {
        if e != ERROR_IO_PENDING {
            return Err(pipe_fail(e));
        }
        // SAFETY: событие из OVERLAPPED живо, пока жив вызывающий.
        if unsafe { WaitForSingleObject(ov.hEvent, wait_ms(deadline)) } != WAIT_OBJECT_0 {
            // SAFETY: отмена именно этой операции и ожидание её завершения (bWait = TRUE).
            unsafe { CancelIoEx(h, ov) };
            // SAFETY: см. выше.
            if unsafe { GetOverlappedResult(h, ov, &mut n, 1) } != 0 {
                return Ok(n);
            }
            return Err(match last_error() {
                ERROR_OPERATION_ABORTED => IoFail::Timeout,
                e => pipe_fail(e),
            });
        }
    }
    // SAFETY: операция завершена; только чтение результата.
    if unsafe { GetOverlappedResult(h, ov, &mut n, 0) } == 0 {
        return Err(pipe_fail(last_error()));
    }
    Ok(n)
}

/// Конец именованного канала (сервер или клиент), перекрытый ввод-вывод со сроками.
pub(crate) struct PipeConn {
    pipe: OwnedHandle,
    event: OwnedHandle,
}

impl PipeConn {
    pub(crate) fn new(pipe: OwnedHandle) -> Result<Self, String> {
        Ok(Self {
            pipe,
            event: new_event()?,
        })
    }

    fn overlapped(&self) -> OVERLAPPED {
        // SAFETY: сброс своего события перед новой операцией.
        unsafe { ResetEvent(self.event.raw()) };
        OVERLAPPED {
            hEvent: self.event.raw(),
            ..Default::default()
        }
    }

    pub(crate) fn raw(&self) -> HANDLE {
        self.pipe.raw()
    }
}

impl Conn for PipeConn {
    fn read_exact_until(&mut self, buf: &mut [u8], deadline: Instant) -> Result<(), IoFail> {
        let mut off = 0usize;
        while off < buf.len() {
            let mut ov = self.overlapped();
            let chunk = (buf.len() - off).min(1 << 20) as u32;
            // SAFETY: буфер и OVERLAPPED живут до завершения операции: io_finish дожидается её или её отмены.
            let ok = unsafe {
                ReadFile(
                    self.pipe.raw(),
                    buf[off..].as_mut_ptr(),
                    chunk,
                    null_mut(),
                    &mut ov,
                )
            };
            let err = if ok == 0 { Some(last_error()) } else { None };
            let n = io_finish(self.pipe.raw(), &ov, err, deadline)?;
            if n == 0 {
                return Err(IoFail::Other("пустая запись в канал".to_string()));
            }
            off += n as usize;
        }
        Ok(())
    }

    fn write_all_until(&mut self, buf: &[u8], deadline: Instant) -> Result<(), IoFail> {
        let mut off = 0usize;
        while off < buf.len() {
            let mut ov = self.overlapped();
            let chunk = (buf.len() - off).min(1 << 20) as u32;
            // SAFETY: см. read_exact_until.
            let ok = unsafe {
                WriteFile(
                    self.pipe.raw(),
                    buf[off..].as_ptr(),
                    chunk,
                    null_mut(),
                    &mut ov,
                )
            };
            let err = if ok == 0 { Some(last_error()) } else { None };
            let n = io_finish(self.pipe.raw(), &ov, err, deadline)?;
            if n == 0 {
                return Err(IoFail::Other("канал не принял данные".to_string()));
            }
            off += n as usize;
        }
        Ok(())
    }
}

/// Канал помощника: один экземпляр (FILE_FLAG_FIRST_PIPE_INSTANCE — имя не занято заранее), только локальные клиенты,
/// DACL — только чтение и запись для SID пользователя узла, метка Medium без чтения и записи снизу.
pub(crate) fn create_server_pipe(name: &str, user_sid: &str) -> Result<OwnedHandle, String> {
    if !super::pipe_name_ok(name) || !super::sid_text_ok(user_sid) {
        return Err("имя канала или SID не по образцу".to_string());
    }
    let w = wide(name);
    with_label(
        &format!("D:P(A;;{PIPE_CLIENT_MASK};;;{user_sid})"),
        "S:(ML;;NWNR;;;ME)",
        |sa| {
            // SAFETY: имя с нулём, атрибуты безопасности живы на время вызова.
            let h = unsafe {
                CreateNamedPipeW(
                    w.as_ptr(),
                    PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                    1,
                    64 * 1024,
                    64 * 1024,
                    0,
                    sa,
                )
            };
            OwnedHandle::from_raw(h).ok_or_else(last_error)
        },
    )
}

/// Ждёт подключения к каналу не дольше `timeout`.
pub(crate) fn accept(conn: &PipeConn, timeout: Duration) -> Result<(), String> {
    let mut ov = conn.overlapped();
    // SAFETY: OVERLAPPED живёт до завершения ожидания (io_finish).
    let ok = unsafe { ConnectNamedPipe(conn.raw(), &mut ov) };
    let err = if ok == 0 { Some(last_error()) } else { None };
    if err == Some(ERROR_PIPE_CONNECTED) {
        return Ok(());
    }
    io_finish(conn.raw(), &ov, err, Instant::now() + timeout)
        .map(|_| ())
        .map_err(|e| match e {
            IoFail::Timeout => "узел не подключился к каналу вовремя".to_string(),
            other => other.to_string(),
        })
}

/// Кто подключился: PID клиента канала, время создания этого процесса и SID его токена. Не прочитать, уровень ниже
/// Medium или другой сеанс служб терминалов — пустой SID (не совпадёт).
pub(crate) fn pipe_peer(conn: &PipeConn) -> PeerInfo {
    let mut pid = 0u32;
    // SAFETY: дескриптор канала действителен.
    if unsafe { GetNamedPipeClientProcessId(conn.raw(), &mut pid) } == 0 || pid == 0 {
        return PeerInfo {
            pid: 0,
            started: 0,
            sid: String::new(),
        };
    }
    let own_session = current_session().ok();
    match process_identity(pid) {
        Ok(p) if p.rid >= MEDIUM_RID && Some(p.session) == own_session => PeerInfo {
            pid,
            started: p.started,
            sid: p.sid,
        },
        Ok(p) => PeerInfo {
            pid,
            started: p.started,
            sid: String::new(),
        },
        Err(_) => PeerInfo {
            pid,
            started: 0,
            sid: String::new(),
        },
    }
}

/// Клиентский конец: чтение и запись без права создавать экземпляры; сервер может только узнать, кто клиент
/// (SECURITY_IDENTIFICATION), но не действовать от его имени.
pub(crate) fn open_client_pipe(name: &str) -> Result<OwnedHandle, u32> {
    create_file(
        &wide(name),
        FILE_READ_DATA | FILE_WRITE_DATA | FILE_READ_ATTRIBUTES | SYNCHRONIZE,
        FILE_SHARE_NONE,
        null(),
        OPEN_EXISTING,
        FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
    )
}

#[derive(Debug)]
pub(crate) enum ConnectFail {
    /// Помощник завершился, не открыв канал: код завершения.
    Exited(u32),
    Other(String),
}

/// Подключение узла к каналу помощника: ждёт, пока помощник его создаст; помощник завершился — сразу его код.
pub(crate) fn connect_client(
    name: &str,
    deadline: Instant,
    watch: Option<&WinProcess>,
) -> Result<OwnedHandle, ConnectFail> {
    let w = wide(name);
    loop {
        if let Some(code) = watch.and_then(|p| p.exit_code()) {
            return Err(ConnectFail::Exited(code));
        }
        match open_client_pipe(name) {
            Ok(h) => return Ok(h),
            Err(_) if Instant::now() >= deadline => {
                return Err(ConnectFail::Other(
                    "помощник не открыл канал вовремя".to_string(),
                ))
            }
            Err(ERROR_FILE_NOT_FOUND) => std::thread::sleep(Duration::from_millis(100)),
            Err(ERROR_PIPE_BUSY) => {
                // SAFETY: имя с нулём.
                unsafe { WaitNamedPipeW(w.as_ptr(), 500) };
            }
            Err(e) => {
                return Err(ConnectFail::Other(win_err(
                    "подключение к каналу помощника",
                    e,
                )))
            }
        }
    }
}

pub(crate) fn server_pid(h: &OwnedHandle) -> Option<u32> {
    let mut pid = 0u32;
    // SAFETY: дескриптор канала действителен.
    (unsafe { GetNamedPipeServerProcessId(h.raw(), &mut pid) } != 0 && pid != 0).then_some(pid)
}

// ---------------------------------------------------------------------------
// Запуск через UAC

// Настоящий запуск через UAC в тестах не вызывается никогда (см. `launch_helper`): отсюда `allow(dead_code)` под
// `cfg(test)` у WinProcess, shell_runas, runas_with_timeout и launch.

/// Процесс помощника, запущенный узлом (дескриптор от ShellExecuteEx).
#[cfg_attr(test, allow(dead_code))]
pub(crate) struct WinProcess {
    handle: Arc<OwnedHandle>,
    pub(crate) pid: u32,
}

#[cfg_attr(test, allow(dead_code))]
impl WinProcess {
    /// Завершает помощника (лучшее усилие: дескриптор от ShellExecuteEx может не давать на это прав; тогда помощник
    /// завершится сам — по сроку подключения, отказу в приветствии или закрытию канала).
    fn killer(&self) -> Arc<OwnedHandle> {
        Arc::clone(&self.handle)
    }
}

#[cfg_attr(test, allow(dead_code))]
fn terminate(handle: &OwnedHandle) {
    // SAFETY: дескриптор процесса действителен; ошибку (нет права) не обрабатываем — см. WinProcess::killer.
    unsafe { TerminateProcess(handle.raw(), 1) };
}

impl ProcessWatch for WinProcess {
    fn exit_code(&self) -> Option<u32> {
        // SAFETY: дескриптор процесса действителен; ожидание без блокировки.
        if unsafe { WaitForSingleObject(self.handle.raw(), 0) } != WAIT_OBJECT_0 {
            return None;
        }
        let mut code = 0u32;
        // SAFETY: см. выше.
        unsafe { GetExitCodeProcess(self.handle.raw(), &mut code) };
        Some(code)
    }
}

/// `runas` через оболочку: рабочая папка — System32 (не папка программы и не текущая папка узла).
#[cfg_attr(test, allow(dead_code))]
fn shell_runas(exe: &Path, params: &str) -> Result<WinProcess, LaunchError> {
    let verb = wide("runas");
    let file = wide_path(exe);
    let params = wide(params);
    let dir = wide_path(&system_dir().map_err(LaunchError::Failed)?);
    // SAFETY: структура из указателей и чисел, нули допустимы.
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask =
        SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI | SEE_MASK_UNICODE;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = params.as_ptr();
    info.lpDirectory = dir.as_ptr();
    info.nShow = 0; // SW_HIDE: окно консоли отладочной сборки не показывается.
                    // SAFETY: COM для оболочки в этом потоке; освобождается, только если инициализация удалась.
    let hr = unsafe {
        CoInitializeEx(
            null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        )
    };
    // SAFETY: структура заполнена, строки живут до конца вызова. Вызов ждёт ответа в окне UAC.
    let ok = unsafe { ShellExecuteExW(&mut info) };
    let err = if ok == 0 { Some(last_error()) } else { None };
    if hr >= 0 {
        // SAFETY: пара к успешному CoInitializeEx.
        unsafe { CoUninitialize() };
    }
    match err {
        Some(ERROR_CANCELLED) => Err(LaunchError::Cancelled),
        Some(e) => Err(LaunchError::Failed(win_err("запуск помощника", e))),
        None => {
            let handle = OwnedHandle::from_raw(info.hProcess).ok_or_else(|| {
                LaunchError::Failed("нет дескриптора процесса помощника".to_string())
            })?;
            // SAFETY: дескриптор процесса действителен.
            let pid = unsafe { GetProcessId(handle.raw()) };
            if pid == 0 {
                return Err(LaunchError::Failed(win_err("PID помощника", last_error())));
            }
            Ok(WinProcess {
                handle: Arc::new(handle),
                pid,
            })
        }
    }
}

/// Окно UAC в отдельном потоке: ответ ждём не дольше [`UAC_TIMEOUT`]. exe и папки над ним остаются открытыми
/// (`guard`), пока окно не закроется. Ответ пришёл после срока — запуск уже отменён (handoff-файла нет), поздний
/// помощник завершается.
#[cfg_attr(test, allow(dead_code))]
fn runas_with_timeout(guard: InstallGuard, params: String) -> Result<WinProcess, LaunchError> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("dpp-syshelp-uac".to_string())
        .spawn(move || {
            let result = shell_runas(Path::new(&guard.exe), &params);
            drop(guard);
            if let Err(std::sync::mpsc::SendError(Ok(late))) = tx.send(result) {
                terminate(&late.handle);
            }
        })
        .map_err(|e| LaunchError::Failed(format!("поток окна UAC: {e}")))?;
    match rx.recv_timeout(UAC_TIMEOUT) {
        Ok(result) => result,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err(LaunchError::TimedOut),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            Err(LaunchError::Failed("запуск помощника прерван".to_string()))
        }
    }
}

/// Запуск помощника: проверка защиты установки, handoff-файл, окно UAC (`runas`, до 2 минут), подключение к каналу,
/// проверка PID сервера и приветствие. При сбое после запуска помощник завершается. Вызов ждёт ответа владельца в
/// окне UAC (маршрут `start` выполняется в отдельном потоке).
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn launch(node: &Arc<Node>) -> Result<HelperClient, LaunchError> {
    let failed = LaunchError::Failed;
    // До окна UAC: программа в папке, куда без прав администратора не записать (иначе рядом с dpp.exe можно подложить
    // DLL, которую загрузит повышенный процесс).
    let exe = std::env::current_exe().map_err(|e| failed(e.to_string()))?;
    let guard = match install_guard(&exe) {
        Ok(g) => g,
        Err(InstallFail::NotProtected(_)) => {
            return Err(LaunchError::Unavailable(UNAVAILABLE_INSTALL))
        }
        Err(InstallFail::Failed(e)) => {
            return Err(failed(format!("проверка папки программы: {e}")))
        }
    };
    let user_sid = current_user_sid().map_err(failed)?;
    let secret = crate::crypto::random_bytes(32);
    let handoff = Handoff {
        v: PROTOCOL_VERSION,
        pipe: format!(
            r"\\.\pipe\dpp-syshelp-{}",
            crate::crypto::hex(&crate::crypto::random_bytes(16))
        ),
        secret: crate::crypto::b64url_encode(&secret),
        // SAFETY: без параметров.
        node_pid: unsafe { GetCurrentProcessId() },
        node_started: current_process_started().map_err(failed)?,
        user_sid,
        created_at: crate::syshelp::now_secs(),
    };
    let dir =
        std::path::absolute(node.data_dir.join("syshelp")).map_err(|e| failed(e.to_string()))?;
    std::fs::create_dir_all(&dir).map_err(|e| failed(format!("папка {}: {e}", dir.display())))?;
    // Папка и файл держатся открытыми до подключения помощника: их не переименовать и не подменить.
    let _dir_guard = open_dir(&dir).map_err(failed)?;
    let file = write_handoff(&dir, &handoff).map_err(failed)?;
    let params = format!(
        "{HELPER_SUBCOMMAND} --handoff \"{}\" --sha256 {}",
        file.path, file.sha256
    );
    let process = runas_with_timeout(guard, params)?;
    let killer = process.killer();
    let fail_and_kill = |e: String| {
        terminate(&killer);
        failed(e)
    };
    let pipe = match connect_client(
        &handoff.pipe,
        Instant::now() + CONNECT_TIMEOUT,
        Some(&process),
    ) {
        Ok(p) => p,
        Err(ConnectFail::Exited(code)) => return Err(exit_error(code)),
        Err(ConnectFail::Other(e)) => return Err(fail_and_kill(e)),
    };
    if server_pid(&pipe) != Some(process.pid) {
        return Err(fail_and_kill(
            "канал открыт не процессом помощника".to_string(),
        ));
    }
    let conn = PipeConn::new(pipe).map_err(&fail_and_kill)?;
    let client = HelperClient::handshake(Box::new(conn), &secret, Some(Box::new(process)))
        .map_err(&fail_and_kill)?;
    // Помощник прочитал handoff-файл и подключён: файл больше не нужен (закрытие дескриптора его удаляет).
    drop(file);
    Ok(client)
}

// ---------------------------------------------------------------------------
// Процесс помощника

/// `dpp.exe syshelp-helper --handoff <файл> --sha256 <hex>`: код завершения процесса.
pub(crate) fn run_helper(path: &Path, sha256: &str) -> i32 {
    match helper_main(path, sha256) {
        Ok(end) => end.exit_code(),
        Err((code, message)) => {
            eprintln!("syshelp-helper: {message}");
            code
        }
    }
}

fn helper_main(path: &Path, sha256: &str) -> Result<ServeEnd, (i32, String)> {
    check_handoff_path(path).map_err(|m| (EXIT_BAD_HANDOFF, m))?;
    check_own_install()?;
    helper_session(path, sha256)
}

/// Всё после проверки своей установки: handoff-файл, учётная запись, права, процесс узла, хранилище, канал, сеанс.
fn helper_session(path: &Path, sha256: &str) -> Result<ServeEnd, (i32, String)> {
    let bad = |m: String| (EXIT_BAD_HANDOFF, m);
    check_handoff_path(path).map_err(bad)?;
    let (bytes, owner) = read_handoff(path).map_err(bad)?;
    let actual = crate::crypto::sha256_hex(&bytes);
    if !super::lower_hex_ok(sha256, 64)
        || !crate::crypto::constant_time_eq(actual.as_bytes(), sha256.as_bytes())
    {
        return Err(bad(
            "содержимое handoff-файла не то, что передал узел".to_string()
        ));
    }
    let handoff: Handoff =
        serde_json::from_slice(&bytes).map_err(|e| bad(format!("handoff не разобран: {e}")))?;
    let secret = handoff.validate(crate::syshelp::now_secs())?;
    if !sid_parses(&handoff.user_sid) || !owner.eq_ignore_ascii_case(&handoff.user_sid) {
        return Err(bad("handoff-файл создан не пользователем узла".to_string()));
    }
    // Права подтвердила другая учётная запись («через плечо»): у помощника был бы чужой HKCU и чужой профиль.
    let own_sid = current_user_sid().map_err(bad)?;
    check_account(&own_sid, &handoff.user_sid)?;
    if !current_elevated().unwrap_or(false) {
        return Err((
            EXIT_NOT_ELEVATED,
            "помощник запущен без прав администратора".to_string(),
        ));
    }
    let node = process_identity(handoff.node_pid).map_err(|e| bad(format!("процесс узла: {e}")))?;
    if !node.sid.eq_ignore_ascii_case(&handoff.user_sid) || node.started != handoff.node_started {
        return Err(bad(
            "процесс узла не тот, что записал handoff-файл".to_string()
        ));
    }
    if current_session().ok() != Some(node.session) {
        return Err(bad("процесс узла в другом сеансе Windows".to_string()));
    }
    // Код выхода несёт причину до узла (24 — папка недоступна, 28 — чужую папку не удалось отложить: занята);
    // подробности — в тексте (stderr, у повышенного процесса без консоли не виден).
    let store = WinStore::open(&handoff.user_sid).map_err(|e| (e.exit_code(), e.message))?;
    let pipe = create_server_pipe(&handoff.pipe, &handoff.user_sid).map_err(|e| (EXIT_PIPE, e))?;
    let mut conn = PipeConn::new(pipe).map_err(|e| (EXIT_PIPE, e))?;
    accept(&conn, CONNECT_TIMEOUT).map_err(|e| (EXIT_NO_CLIENT, e))?;
    let peer = pipe_peer(&conn);
    let backend = WinBackend::new();
    let session = new_session_name(crate::syshelp::now_secs());
    // Отложенная чужая папка страховки — в журнал сеанса (его может прочитать пользователь и администратор).
    for moved in store.moved_aside() {
        let line = serde_json::json!({"at": crate::syshelp::now_secs(), "op": "store_moved_aside", "moved_to": moved, "ok": true});
        let _ = store.append_log(&session, &line.to_string());
    }
    let mut ctx = HelperCtx::new(&backend, &store, session, handoff.user_sid.clone());
    let cfg = ServerConfig {
        secret,
        expect_pid: handoff.node_pid,
        expect_started: handoff.node_started,
        expect_sid: handoff.user_sid.clone(),
        idle: Duration::from_secs(IDLE_SECS),
        max_session: Duration::from_secs(MAX_SESSION_SECS),
        handshake_timeout: HANDSHAKE_TIMEOUT,
        frame_timeout: FRAME_TIMEOUT,
        // SAFETY: без параметров.
        helper_pid: unsafe { GetCurrentProcessId() },
    };
    Ok(serve(&mut conn, &peer, &cfg, &mut ctx))
}

// ---------------------------------------------------------------------------
// Папка страховки: %ProgramData%\MultiStation\syshelp\<SID>

/// Папки `MultiStation` и `syshelp`: только Администраторы и SYSTEM (пользователю обход не нужен — у всех есть право
/// обхода папок).
const ADMIN_DIR_SDDL: &str = "O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)";

fn dir_sddl(elevated: bool, user_sid: &str) -> String {
    if elevated {
        // Владелец и запись — только Администраторы и SYSTEM; пользователю — чтение и обход (не создание и не удаление).
        format!("O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;{user_sid})")
    } else {
        format!("D:P(A;OICI;FA;;;{user_sid})")
    }
}

/// Снимки и журнал сеанса: пользователю только чтение (без удаления); выгрузки веток — только Администраторам.
fn file_sddl(elevated: bool, user_sid: &str, admin_only: bool) -> String {
    match (elevated, admin_only) {
        (true, true) => "O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)".to_string(),
        (true, false) => format!("O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x120089;;;{user_sid})"),
        (false, _) => format!("D:P(A;;FA;;;{user_sid})"),
    }
}

/// `%ProgramData%` без переменных окружения: диск Windows (GetSystemWindowsDirectoryW) и значение `ProgramData` из
/// HKLM ProfileList без раскрытия; поддерживаются `%SystemDrive%\…` и абсолютный путь, иначе `<диск>\ProgramData`.
fn program_data_dir() -> Result<String, String> {
    let windows = windows_dir()?.to_string_lossy().to_string();
    let drive = windows
        .get(..2)
        .filter(|d| d.as_bytes()[0].is_ascii_alphabetic() && d.as_bytes()[1] == b':')
        .ok_or("папка Windows не на диске")?
        .to_string();
    let fallback = format!(r"{drive}\ProgramData");
    let Ok(key) = reg_open(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList",
        0,
        KEY_QUERY_VALUE,
    ) else {
        return Ok(fallback);
    };
    let raw = match query_raw(key.0, "ProgramData") {
        Ok(Some((ty, bytes))) => raw_to_reg_value(ty, &bytes).ok(),
        _ => None,
    };
    let Some(value) = raw.filter(|v| matches!(v.kind, RegKind::Sz | RegKind::ExpandSz)) else {
        return Ok(fallback);
    };
    let text = value.data.trim_end_matches('\0').to_string();
    const SYSTEM_DRIVE: &str = "%SystemDrive%";
    if text
        .get(..SYSTEM_DRIVE.len())
        .is_some_and(|p| p.eq_ignore_ascii_case(SYSTEM_DRIVE))
    {
        let rest = &text[SYSTEM_DRIVE.len()..];
        if rest.starts_with('\\') && !rest.contains('%') {
            return Ok(format!("{drive}{rest}"));
        }
        return Ok(fallback);
    }
    let b = text.as_bytes();
    if b.len() > 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && b[2] == b'\\'
        && !text.contains('%')
    {
        return Ok(text);
    }
    Ok(fallback)
}

/// Снимки страховки на диске: `%ProgramData%\MultiStation\syshelp\<SID>\<сеанс>\<номер>-<операция>.json` (выгрузки
/// веток — `<номер>-export.reg`). Папки создаёт помощник с правами: владелец — Администраторы, пользователь может
/// только читать (снимки и журнал; выгрузки — нет). Пути не проходят по ссылкам: открытые папки держатся без
/// FILE_SHARE_DELETE, каждый созданный и прочитанный файл сверяется по настоящему пути (GetFinalPathNameByHandle).
pub(crate) struct WinStore {
    /// Папка `<SID>` и папки над ней до `MultiStation` (держатся открытыми).
    root: OwnedHandle,
    _parents: Vec<OwnedHandle>,
    user_sid: String,
    elevated: bool,
    session: Mutex<Option<(String, OwnedHandle)>>,
    moved_aside: Vec<String>,
}

/// Уровень хранилища страховки на диске для `prepare_level`: открытие без перехода по ссылкам, переименование чужого
/// по дескриптору (сам объект, не цель ссылки) в той же папке. Папки выше держатся открытыми без FILE_SHARE_DELETE,
/// поэтому путь к родителю подменить нельзя.
struct WinLevel<'a> {
    path: &'a str,
    sddl: &'a str,
    elevated: bool,
}

impl StoreLevel for WinLevel<'_> {
    type Handle = OwnedHandle;

    fn create(&mut self) -> Result<bool, String> {
        create_dir(self.path, self.sddl)
    }

    fn open(&mut self) -> Result<(LevelState, Option<OwnedHandle>), String> {
        let h = match create_file(
            &wide(self.path),
            FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | READ_CONTROL | SYNCHRONIZE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT | SQOS,
        ) {
            Ok(h) => h,
            // Права чужого объекта не дают даже прочитать его: отложить можно (переименование разрешает право
            // FILE_DELETE_CHILD Администраторов на папке выше).
            Err(ERROR_ACCESS_DENIED) if self.elevated => return Ok((LevelState::Untrusted, None)),
            Err(e) => return Err(win_err(&format!("папка {}", self.path), e)),
        };
        let info = file_info(&h)?;
        if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0
            || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        {
            return Ok((LevelState::NotPlainDir, Some(h)));
        }
        if !same_path(strip_verbatim(&final_path(&h)?), self.path) {
            return Err(format!("папка страховки {} подменена ссылкой", self.path));
        }
        if self.elevated && !handle_trusted(&h).unwrap_or(false) {
            return Ok((LevelState::Untrusted, Some(h)));
        }
        Ok((LevelState::Trusted, Some(h)))
    }

    fn quarantine(&mut self, handle: Option<OwnedHandle>, new_name: &str) -> Result<(), String> {
        // Свой дескриптор без FILE_SHARE_DELETE мешал бы переименованию.
        drop(handle);
        let parent = self
            .path
            .rsplit_once('\\')
            .map(|(p, _)| p)
            .ok_or("у папки страховки нет родителя")?;
        let h = create_file(
            &wide(self.path),
            DELETE | SYNCHRONIZE,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT | SQOS,
        )
        .map_err(|e| win_err("чужая папка страховки", e))?;
        rename_by_handle(&h, &format!(r"\\?\{parent}\{new_name}"))
    }
}

/// Переименование открытого объекта (FileRenameInfo, без замены существующего): путь к самому объекту второй раз не
/// разбирается, ссылка переименовывается как ссылка.
fn rename_by_handle(h: &OwnedHandle, target: &str) -> Result<(), String> {
    let name: Vec<u16> = target.encode_utf16().collect();
    let header = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let size = header + (name.len() + 1) * size_of::<u16>();
    // Буфер из u64 — выравнивание структуры; нули: ReplaceIfExists = false, RootDirectory = NULL.
    let mut buf = vec![0u64; size.div_ceil(size_of::<u64>())];
    let info = buf.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // SAFETY: буфер не меньше `size` байт и выровнен; имя копируется в хвост структуры в пределах буфера.
    let ok = unsafe {
        (*info).FileNameLength = (name.len() * size_of::<u16>()) as u32;
        std::ptr::copy_nonoverlapping(
            name.as_ptr(),
            std::ptr::addr_of_mut!((*info).FileName).cast::<u16>(),
            name.len(),
        );
        SetFileInformationByHandle(
            h.raw(),
            FileRenameInfo,
            info.cast::<c_void>().cast_const(),
            size as u32,
        )
    };
    if ok == 0 {
        return Err(win_err(
            "переименование чужой папки страховки",
            last_error(),
        ));
    }
    Ok(())
}

impl WinStore {
    /// Хранилище помощника: `%ProgramData%\MultiStation\syshelp\<SID>`.
    pub(crate) fn open(user_sid: &str) -> Result<WinStore, StoreFail> {
        let base = program_data_dir().map_err(StoreFail::other)?;
        Self::open_in(Path::new(&base), user_sid, true)
    }

    /// `<base>\MultiStation\syshelp\<SID>`; `elevated` — помощник с правами (папки Администраторов, проверка владельца);
    /// без прав (тесты) — папки пользователя. Помощник с правами откладывает в сторону чужое по имени уровня
    /// (`prepare_level`): заранее созданная пользователем или другой программой папка, ссылка или файл переименовываются
    /// в `<имя>.untrusted-<время>-<случайное>`, и создаётся своя папка с нужным ACL.
    pub(crate) fn open_in(
        base: &Path,
        user_sid: &str,
        elevated: bool,
    ) -> Result<WinStore, StoreFail> {
        if !super::sid_text_ok(user_sid) || !sid_parses(user_sid) {
            return Err(StoreFail::other("SID не по образцу"));
        }
        let base = open_dir(base).map_err(StoreFail::other)?;
        let mut path = strip_verbatim(&final_path(&base).map_err(StoreFail::other)?).to_string();
        let mut parents = vec![base];
        let user_dir = dir_sddl(elevated, user_sid);
        let levels = [
            ("MultiStation", ADMIN_DIR_SDDL),
            ("syshelp", ADMIN_DIR_SDDL),
            (user_sid, user_dir.as_str()),
        ];
        let now = crate::syshelp::now_secs();
        let mut moved_aside = Vec::new();
        for (name, sddl) in levels {
            path = format!("{path}\\{name}");
            let mut level = WinLevel {
                path: &path,
                sddl: if elevated { sddl } else { user_dir.as_str() },
                elevated,
            };
            let salt = crate::crypto::hex(&crate::crypto::random_bytes(3));
            let (h, moved) = prepare_level(&mut level, name, elevated, now, &salt)?;
            if let Some(m) = moved {
                eprintln!("syshelp-helper: чужая папка страховки {path} отложена как {m}");
                moved_aside.push(m);
            }
            parents.push(h);
        }
        let root = parents
            .pop()
            .ok_or_else(|| StoreFail::other("нет папки страховки"))?;
        Ok(WinStore {
            root,
            _parents: parents,
            user_sid: user_sid.to_string(),
            elevated,
            session: Mutex::new(None),
            moved_aside,
        })
    }

    /// Чужие объекты, отложенные при открытии (новые имена).
    pub(crate) fn moved_aside(&self) -> &[String] {
        &self.moved_aside
    }

    #[cfg(test)]
    pub(crate) fn root_path(&self) -> String {
        final_path(&self.root)
            .map(|p| strip_verbatim(&p).to_string())
            .unwrap_or_default()
    }

    /// Папка текущего сеанса (создаётся при первой записи). Писать можно только в неё.
    fn session_dir(&self, session: &str) -> Result<String, String> {
        let mut slot = self.session.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((name, handle)) = slot.as_ref() {
            if name != session {
                return Err("снимки пишутся только в папку текущего сеанса".to_string());
            }
            return final_path(handle).map(|p| strip_verbatim(&p).to_string());
        }
        if !session_name_ok(session) {
            return Err("имя сеанса не по образцу".to_string());
        }
        let path = format!("{}\\{session}", strip_verbatim(&final_path(&self.root)?));
        if !create_dir(&path, &dir_sddl(self.elevated, &self.user_sid))? {
            return Err("папка сеанса страховки уже существует".to_string());
        }
        let handle = open_dir(Path::new(&path))?;
        let real = strip_verbatim(&final_path(&handle)?).to_string();
        if !same_path(&real, &path) {
            return Err("папка сеанса страховки подменена".to_string());
        }
        if self.elevated && !handle_trusted(&handle)? {
            return Err("папка сеанса страховки не защищена".to_string());
        }
        *slot = Some((session.to_string(), handle));
        Ok(real)
    }

    fn current_session(&self) -> Option<String> {
        self.session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|(s, _)| s.clone())
    }
}

fn split_rel(rel: &str) -> Result<(&str, &str), String> {
    if !store_rel_ok(rel) {
        return Err("имя файла страховки не по образцу".to_string());
    }
    rel.split_once('/')
        .ok_or_else(|| "имя файла страховки не по образцу".to_string())
}

impl SnapshotStore for WinStore {
    fn create(&self, rel: &str, bytes: &[u8]) -> Result<(), String> {
        let (session, file) = split_rel(rel)?;
        let dir = self.session_dir(session)?;
        let path = format!("{dir}\\{file}");
        // Выгрузка ветки может содержать и другие значения раздела: её читают только Администраторы.
        let sd = Sd::parse(&file_sddl(
            self.elevated,
            &self.user_sid,
            file.ends_with("-export.reg"),
        ))?;
        let sa = sd.attrs();
        let h = create_file(
            &wide(&path),
            GENERIC_WRITE | READ_CONTROL | DELETE | SYNCHRONIZE,
            FILE_SHARE_NONE,
            &sa,
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_WRITE_THROUGH | FILE_FLAG_OPEN_REPARSE_POINT | SQOS,
        )
        .map_err(|e| win_err("файл страховки", e))?;
        let result = (|| {
            if !same_path(strip_verbatim(&final_path(&h)?), &path) {
                return Err("файл страховки оказался не в своей папке".to_string());
            }
            write_all(&h, bytes)?;
            // SAFETY: дескриптор файла действителен.
            if unsafe { FlushFileBuffers(h.raw()) } == 0 {
                return Err(win_err("запись страховки на диск", last_error()));
            }
            Ok(())
        })();
        if result.is_err() {
            delete_by_handle(&h);
        }
        result
    }

    fn read(&self, rel: &str, max: usize) -> Result<Option<(Vec<u8>, bool)>, String> {
        let (session, file) = split_rel(rel)?;
        let dir_path = format!("{}\\{session}", strip_verbatim(&final_path(&self.root)?));
        let path = format!("{dir_path}\\{file}");
        let h = match create_file(
            &wide(&path),
            GENERIC_READ | READ_CONTROL | SYNCHRONIZE,
            FILE_SHARE_READ,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT | SQOS,
        ) {
            Ok(h) => h,
            Err(ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) => return Ok(None),
            Err(e) => return Err(win_err("файл страховки", e)),
        };
        plain_file(&h).map_err(|e| format!("файл страховки: {e}"))?;
        if !same_path(strip_verbatim(&final_path(&h)?), &path) {
            return Err("файл страховки не в своей папке".to_string());
        }
        let bytes = read_all(&h, max)?;
        let dir = open_dir(Path::new(&dir_path))?;
        let admin = self.elevated
            && handle_trusted(&h)?
            && handle_trusted(&dir)?
            && same_path(strip_verbatim(&final_path(&dir)?), &dir_path);
        Ok(Some((bytes, admin)))
    }

    fn append_log(&self, session: &str, line: &str) -> Result<(), String> {
        let dir = self.session_dir(session)?;
        let path = format!("{dir}\\journal.jsonl");
        let sd = Sd::parse(&file_sddl(self.elevated, &self.user_sid, false))?;
        let sa = sd.attrs();
        let h = create_file(
            &wide(&path),
            FILE_APPEND_DATA | READ_CONTROL | SYNCHRONIZE,
            FILE_SHARE_READ,
            &sa,
            OPEN_ALWAYS,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT | SQOS,
        )
        .map_err(|e| win_err("журнал сеанса помощника", e))?;
        plain_file(&h)?;
        if !same_path(strip_verbatim(&final_path(&h)?), &path) {
            return Err("журнал сеанса не в своей папке".to_string());
        }
        write_all(&h, format!("{line}\n").as_bytes())
    }

    fn sessions(&self) -> Result<Vec<String>, String> {
        use std::os::windows::fs::MetadataExt;
        let root = strip_verbatim(&final_path(&self.root)?).to_string();
        let entries = std::fs::read_dir(&root).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !session_name_ok(&name) {
                continue;
            }
            // symlink_metadata: ссылки и точки соединения — не сеансы (их уборка не трогает).
            let Ok(meta) = std::fs::symlink_metadata(e.path()) else {
                continue;
            };
            if meta.is_dir() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
                out.push(name);
            }
        }
        Ok(out)
    }

    fn remove_session(&self, session: &str) -> Result<(), String> {
        if !session_name_ok(session) || self.current_session().as_deref() == Some(session) {
            return Err("этот сеанс не удаляется".to_string());
        }
        let path = format!("{}\\{session}", strip_verbatim(&final_path(&self.root)?));
        // Только настоящая папка внутри хранилища (не ссылка); remove_dir_all по ссылкам не ходит.
        let h = open_dir(Path::new(&path))?;
        if !same_path(strip_verbatim(&final_path(&h)?), &path) {
            return Err("папка сеанса не в хранилище".to_string());
        }
        drop(h);
        std::fs::remove_dir_all(&path).map_err(|e| e.to_string())
    }
}

// ---------------------------------------------------------------------------
// Реестр и службы

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: ключ открыт этим кодом и закрывается один раз.
        unsafe { RegCloseKey(self.0) };
    }
}

fn reg_open(parent: HKEY, sub: &str, options: u32, access: u32) -> Result<Key, u32> {
    let w = wide(sub);
    let mut out: HKEY = null_mut();
    // SAFETY: имя с нулём; ключ закрывает Key.
    match unsafe {
        RegOpenKeyExW(
            parent,
            w.as_ptr(),
            options,
            access | KEY_WOW64_64KEY,
            &mut out,
        )
    } {
        ERROR_SUCCESS => Ok(Key(out)),
        e => Err(e),
    }
}

fn query_raw(key: HKEY, name: &str) -> Result<Option<(u32, Vec<u8>)>, String> {
    let w = wide(name);
    let mut ty = 0u32;
    let mut size = 0u32;
    // SAFETY: запрос размера без буфера.
    match unsafe { RegQueryValueExW(key, w.as_ptr(), null(), &mut ty, null_mut(), &mut size) } {
        ERROR_SUCCESS | ERROR_MORE_DATA => {}
        ERROR_FILE_NOT_FOUND => return Ok(None),
        e => return Err(win_err("чтение значения реестра", e)),
    }
    for _ in 0..4 {
        if size as usize > MAX_REG_VALUE {
            return Err("значение реестра больше 1 МиБ".to_string());
        }
        let mut buf = vec![0u8; size as usize];
        let mut got = size;
        // SAFETY: буфер `size` байт.
        match unsafe {
            RegQueryValueExW(key, w.as_ptr(), null(), &mut ty, buf.as_mut_ptr(), &mut got)
        } {
            ERROR_SUCCESS => {
                buf.truncate(got as usize);
                return Ok(Some((ty, buf)));
            }
            ERROR_MORE_DATA => size = got.max(size.saturating_mul(2)).max(16),
            ERROR_FILE_NOT_FOUND => return Ok(None),
            e => return Err(win_err("чтение значения реестра", e)),
        }
    }
    Err("значение реестра меняется во время чтения".to_string())
}

/// Цель ссылки реестра (`SymbolicLinkValue` типа REG_LINK) или `None`: раздел — не ссылка.
fn link_target(key: HKEY) -> Result<Option<String>, String> {
    match query_raw(key, "SymbolicLinkValue")? {
        Some((REG_LINK_T, bytes)) => {
            let units: Vec<u16> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            Ok(Some(
                String::from_utf16_lossy(&units)
                    .trim_end_matches('\0')
                    .to_string(),
            ))
        }
        _ => Ok(None),
    }
}

/// (длина имени значения, длина данных, число подразделов, длина имени подраздела) — наибольшие.
fn key_info(key: HKEY) -> Result<(u32, u32, u32, u32), String> {
    let (mut subkeys, mut max_sub, mut values, mut max_name, mut max_data) =
        (0u32, 0u32, 0u32, 0u32, 0u32);
    // SAFETY: ненужные выходные параметры — null.
    let rc = unsafe {
        RegQueryInfoKeyW(
            key,
            null_mut(),
            null_mut(),
            null(),
            &mut subkeys,
            &mut max_sub,
            null_mut(),
            &mut values,
            &mut max_name,
            &mut max_data,
            null_mut(),
            null_mut(),
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(win_err("сведения о разделе реестра", rc));
    }
    Ok((max_name, max_data, subkeys, max_sub))
}

struct ExportBudget {
    keys: usize,
    bytes: usize,
}

struct ScHandle(SC_HANDLE);

impl Drop for ScHandle {
    fn drop(&mut self) {
        // SAFETY: дескриптор открыт этим кодом и закрывается один раз.
        unsafe { CloseServiceHandle(self.0) };
    }
}

fn open_service(name: &str, access: u32) -> Result<(ScHandle, ScHandle), String> {
    // SAFETY: локальный диспетчер служб, только подключение.
    let scm = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT) };
    if scm.is_null() {
        return Err(win_err("диспетчер служб", last_error()));
    }
    let scm = ScHandle(scm);
    let w = wide(name);
    // SAFETY: имя с нулём.
    let svc = unsafe { OpenServiceW(scm.0, w.as_ptr(), access) };
    if svc.is_null() {
        return Err(match last_error() {
            ERROR_SERVICE_DOES_NOT_EXIST => format!("службы {name} нет"),
            e => win_err(&format!("служба {name}"), e),
        });
    }
    Ok((scm, ScHandle(svc)))
}

fn service_status(svc: &ScHandle) -> Result<SERVICE_STATUS, String> {
    // SAFETY: структура из чисел, нули допустимы.
    let mut st: SERVICE_STATUS = unsafe { std::mem::zeroed() };
    // SAFETY: дескриптор службы с SERVICE_QUERY_STATUS.
    if unsafe { QueryServiceStatus(svc.0, &mut st) } == 0 {
        return Err(win_err("состояние службы", last_error()));
    }
    Ok(st)
}

/// Ждёт, пока служба выйдет из состояния `pending` (не дольше 20 с); возвращает состояние. Не вышла за срок —
/// ошибка: успехом это не считается.
fn wait_service(svc: &ScHandle, pending: u32) -> Result<u32, String> {
    let deadline = Instant::now() + SERVICE_WAIT;
    loop {
        let state = service_status(svc)?.dwCurrentState;
        if state != pending {
            return Ok(state);
        }
        if Instant::now() >= deadline {
            let what = if pending == SERVICE_START_PENDING {
                "запускается"
            } else {
                "останавливается"
            };
            return Err(format!(
                "служба всё ещё {what} через {} с",
                SERVICE_WAIT.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

fn windows_dir() -> Result<PathBuf, String> {
    let mut buf = vec![0u16; 520];
    // SAFETY: буфер указанной длины.
    let n = unsafe { GetSystemWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return Err(win_err("папка Windows", last_error()));
    }
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])))
}

fn system_dir() -> Result<PathBuf, String> {
    let mut buf = vec![0u16; 520];
    // SAFETY: буфер указанной длины.
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return Err(win_err("папка System32", last_error()));
    }
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])))
}

/// Система для помощника: реестр HKLM через WinAPI без перехода по ссылкам, службы через диспетчер служб,
/// гибернация — `powercfg /h` по полному пути из allow-list блока 4. HKCU помощник не открывает (в тестах — только
/// временный раздел этого пользователя, `HKEY_USERS\<SID>`).
pub(crate) struct WinBackend {
    #[cfg(test)]
    user_sid: String,
}

impl WinBackend {
    pub(crate) fn new() -> Self {
        Self {
            #[cfg(test)]
            user_sid: current_user_sid().unwrap_or_default(),
        }
    }

    /// Допустимые ссылки: `HKLM\SYSTEM\CurrentControlSet` → `ControlSetNNN` (и в тестах `HKCU\Software\Classes` →
    /// `<SID>_Classes`). Остальные ссылки помощник не проходит.
    fn allowed_link(&self, hive: Hive, walked: &[String], target: &str) -> bool {
        let t = target.to_ascii_lowercase();
        match hive {
            Hive::Hklm => {
                walked == ["system", "currentcontrolset"]
                    && t.strip_prefix(r"\registry\machine\system\controlset")
                        .is_some_and(|d| d.len() == 3 && d.bytes().all(|b| b.is_ascii_digit()))
            }
            #[cfg(test)]
            Hive::Hkcu => {
                let sid = self.user_sid.to_ascii_lowercase();
                walked.len() == 3
                    && walked[0] == sid
                    && walked[1] == "software"
                    && walked[2] == "classes"
                    && t == format!(r"\registry\user\{sid}_classes")
            }
        }
    }

    /// Открывает раздел по частям, не проходя по ссылкам реестра (кроме системной CurrentControlSet). `create` —
    /// недостающие разделы создаются. `Ok(None)` — раздела нет.
    fn open_key(
        &self,
        hive: Hive,
        path: &str,
        access: u32,
        create: bool,
    ) -> Result<Option<Key>, String> {
        let (root, mut comps): (HKEY, Vec<&str>) = match hive {
            Hive::Hklm => (HKEY_LOCAL_MACHINE, Vec::new()),
            #[cfg(test)]
            Hive::Hkcu => (HKEY_USERS, vec![self.user_sid.as_str()]),
        };
        // В сообщениях об ошибках — путь без SID пользователя.
        let hidden = comps.len();
        comps.extend(path.split('\\'));
        let mut cur: Option<Key> = None;
        let mut walked: Vec<String> = Vec::new();
        for (i, comp) in comps.iter().enumerate() {
            let want = if i + 1 == comps.len() {
                access | KEY_QUERY_VALUE
            } else {
                KEY_QUERY_VALUE
            };
            let parent = cur.as_ref().map_or(root, |k| k.0);
            walked.push(comp.to_lowercase());
            match self.open_step(hive, parent, comp, want, create, &walked, hidden)? {
                Some(k) => cur = Some(k),
                None => return Ok(None),
            }
        }
        Ok(cur)
    }

    /// Один раздел пути. Ошибки — без SID пользователя и без цели ссылки (она может указывать куда угодно).
    #[allow(clippy::too_many_arguments)]
    fn open_step(
        &self,
        hive: Hive,
        parent: HKEY,
        comp: &str,
        want: u32,
        create: bool,
        walked: &[String],
        hidden: usize,
    ) -> Result<Option<Key>, String> {
        let shown = || {
            format!(
                "{}\\{}",
                hive.tag(),
                walked[hidden.min(walked.len())..].join("\\")
            )
        };
        for _ in 0..3 {
            match reg_open(parent, comp, REG_OPTION_OPEN_LINK, want) {
                Ok(k) => {
                    let Some(target) = link_target(k.0)? else {
                        return Ok(Some(k));
                    };
                    if !self.allowed_link(hive, walked, &target) {
                        return Err(format!(
                            "раздел {} — ссылка реестра: помощник по ссылкам не ходит",
                            shown()
                        ));
                    }
                    drop(k);
                    let followed = reg_open(parent, comp, 0, want)
                        .map_err(|e| win_err(&format!("раздел {}", shown()), e))?;
                    if link_target(followed.0)?.is_some() {
                        return Err(format!("раздел {}: ссылка ведёт на ссылку", shown()));
                    }
                    return Ok(Some(followed));
                }
                Err(ERROR_FILE_NOT_FOUND) if !create => return Ok(None),
                Err(ERROR_FILE_NOT_FOUND) => {
                    let creator = reg_open(parent, "", 0, KEY_CREATE_SUB_KEY)
                        .map_err(|e| win_err(&format!("создание раздела {}", shown()), e))?;
                    let w = wide(comp);
                    let mut out: HKEY = null_mut();
                    let mut disposition = 0u32;
                    // SAFETY: имя с нулём; новый ключ закрывает Key.
                    let rc = unsafe {
                        RegCreateKeyExW(
                            creator.0,
                            w.as_ptr(),
                            0,
                            null(),
                            REG_OPTION_NON_VOLATILE,
                            want | KEY_WOW64_64KEY,
                            null(),
                            &mut out,
                            &mut disposition,
                        )
                    };
                    if rc != ERROR_SUCCESS {
                        return Err(win_err(&format!("создание раздела {}", shown()), rc));
                    }
                    let k = Key(out);
                    if disposition == REG_CREATED_NEW_KEY {
                        return Ok(Some(k));
                    }
                    // Раздел появился между проверкой и созданием (мог оказаться ссылкой): открываем заново с проверкой.
                    drop(k);
                }
                Err(e) => return Err(win_err(&format!("раздел {}", shown()), e)),
            }
        }
        Err(format!("раздел {} меняется во время открытия", shown()))
    }

    fn export_key(
        &self,
        key: &Key,
        name: &str,
        depth: usize,
        out: &mut Vec<RegSection>,
        notes: &mut Vec<String>,
        budget: &mut ExportBudget,
    ) -> Result<(), String> {
        budget.keys += 1;
        if budget.keys > MAX_EXPORT_KEYS {
            return Err(format!("в ветке больше {MAX_EXPORT_KEYS} разделов"));
        }
        let (max_name, max_data, subkeys, max_sub) = key_info(key.0)?;
        let mut values = Vec::new();
        let mut name_buf = vec![0u16; max_name as usize + 2];
        let mut data_buf = vec![0u8; max_data as usize + 2];
        let mut index = 0u32;
        let mut grow = 0;
        loop {
            let mut name_len = name_buf.len() as u32;
            let mut data_len = data_buf.len() as u32;
            let mut ty = 0u32;
            // SAFETY: буферы указанной длины.
            let rc = unsafe {
                RegEnumValueW(
                    key.0,
                    index,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    null(),
                    &mut ty,
                    data_buf.as_mut_ptr(),
                    &mut data_len,
                )
            };
            match rc {
                ERROR_SUCCESS => {
                    let value_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                    budget.bytes += data_len as usize + value_name.len() * 2 + 16;
                    if budget.bytes > MAX_EXPORT_BYTES {
                        return Err("ветка больше 4 МиБ".to_string());
                    }
                    values.push((value_name, ty, data_buf[..data_len as usize].to_vec()));
                    index += 1;
                    grow = 0;
                }
                ERROR_NO_MORE_ITEMS => break,
                ERROR_MORE_DATA if grow < 8 => {
                    // Значение выросло во время обхода.
                    grow += 1;
                    name_buf.resize((name_buf.len() * 2).clamp(256, 16_400), 0);
                    data_buf.resize((data_buf.len() * 2).clamp(256, MAX_REG_VALUE + 2), 0);
                }
                e => return Err(win_err(&format!("значения раздела {name}"), e)),
            }
        }
        out.push((name.to_string(), values));
        if subkeys == 0 {
            return Ok(());
        }
        if depth >= MAX_EXPORT_DEPTH {
            notes.push(format!(
                "глубже {MAX_EXPORT_DEPTH} уровней не выгружено: {name}"
            ));
            return Ok(());
        }
        let mut subs = Vec::new();
        let mut sub_buf = vec![0u16; max_sub as usize + 2];
        let mut index = 0u32;
        loop {
            let mut len = sub_buf.len() as u32;
            // SAFETY: буфер указанной длины; класс и время не нужны.
            let rc = unsafe {
                RegEnumKeyExW(
                    key.0,
                    index,
                    sub_buf.as_mut_ptr(),
                    &mut len,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            match rc {
                ERROR_SUCCESS => {
                    subs.push(String::from_utf16_lossy(&sub_buf[..len as usize]));
                    index += 1;
                }
                ERROR_NO_MORE_ITEMS => break,
                ERROR_MORE_DATA if sub_buf.len() < 512 => sub_buf.resize(512, 0),
                e => return Err(win_err(&format!("подразделы {name}"), e)),
            }
        }
        for sub in subs {
            let child_name = format!("{name}\\{sub}");
            match reg_open(key.0, &sub, REG_OPTION_OPEN_LINK, KEY_READ) {
                Ok(child) => {
                    if link_target(child.0)?.is_some() {
                        notes.push(format!("ссылка реестра не выгружена: {child_name}"));
                        continue;
                    }
                    self.export_key(&child, &child_name, depth + 1, out, notes, budget)?;
                }
                Err(ERROR_FILE_NOT_FOUND) => continue,
                Err(ERROR_ACCESS_DENIED) => {
                    notes.push(format!("нет доступа, не выгружено: {child_name}"))
                }
                Err(e) => return Err(win_err(&format!("раздел {child_name}"), e)),
            }
        }
        Ok(())
    }
}

impl Backend for WinBackend {
    fn read_value(&self, hive: Hive, path: &str, name: &str) -> Result<Option<RegValue>, String> {
        let Some(key) = self.open_key(hive, path, KEY_QUERY_VALUE, false)? else {
            return Ok(None);
        };
        match query_raw(key.0, name)? {
            None => Ok(None),
            Some((ty, bytes)) => raw_to_reg_value(ty, &bytes).map(Some),
        }
    }

    fn write_value(
        &self,
        hive: Hive,
        path: &str,
        name: &str,
        value: &RegValue,
    ) -> Result<(), String> {
        let key = self
            .open_key(hive, path, KEY_SET_VALUE, true)?
            .ok_or_else(|| "раздел реестра не создан".to_string())?;
        let (ty, bytes) = reg_value_raw(value)?;
        let w = wide(name);
        // SAFETY: имя с нулём, данные своей длины.
        match unsafe {
            RegSetValueExW(key.0, w.as_ptr(), 0, ty, bytes.as_ptr(), bytes.len() as u32)
        } {
            ERROR_SUCCESS => Ok(()),
            e => Err(win_err(&format!("запись значения {name}"), e)),
        }
    }

    fn delete_value(&self, hive: Hive, path: &str, name: &str) -> Result<(), String> {
        let Some(key) = self.open_key(hive, path, KEY_SET_VALUE, false)? else {
            return Ok(());
        };
        let w = wide(name);
        // SAFETY: имя с нулём.
        match unsafe { RegDeleteValueW(key.0, w.as_ptr()) } {
            ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
            e => Err(win_err(&format!("удаление значения {name}"), e)),
        }
    }

    fn export_branch(&self, hive: Hive, path: &str) -> Result<Option<String>, String> {
        let Some(key) = self.open_key(hive, path, KEY_READ, false)? else {
            return Ok(None);
        };
        let mut sections = Vec::new();
        let mut notes = Vec::new();
        let mut budget = ExportBudget { keys: 0, bytes: 0 };
        self.export_key(
            &key,
            &format!("{}\\{path}", hive.long()),
            0,
            &mut sections,
            &mut notes,
            &mut budget,
        )?;
        Ok(Some(reg_export_text(&sections, &notes)))
    }

    fn service_query(&self, name: &str) -> Result<ServiceState, String> {
        let (_scm, svc) = open_service(name, SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS)?;
        let mut needed = 0u32;
        // SAFETY: запрос размера без буфера.
        unsafe { QueryServiceConfigW(svc.0, null_mut(), 0, &mut needed) };
        if last_error() != ERROR_INSUFFICIENT_BUFFER || needed == 0 || needed > 64 * 1024 {
            return Err(win_err(&format!("настройки службы {name}"), last_error()));
        }
        let mut buf = vec![0u64; (needed as usize).div_ceil(8)];
        let len = (buf.len() * 8) as u32;
        // SAFETY: буфер не меньше `needed` байт и выровнен по 8.
        if unsafe { QueryServiceConfigW(svc.0, buf.as_mut_ptr().cast(), len, &mut needed) } == 0 {
            return Err(win_err(&format!("настройки службы {name}"), last_error()));
        }
        // SAFETY: в начале буфера — QUERY_SERVICE_CONFIGW.
        let (service_type, start_code) = unsafe {
            let cfg = &*(buf.as_ptr() as *const QUERY_SERVICE_CONFIGW);
            (cfg.dwServiceType, cfg.dwStartType)
        };
        let mut start = ServiceStart::from_code(start_code)
            .ok_or_else(|| format!("неизвестный тип запуска службы: {start_code}"))?;
        if start == ServiceStart::Auto {
            let mut delayed = SERVICE_DELAYED_AUTO_START_INFO {
                fDelayedAutostart: 0,
            };
            let size = size_of::<SERVICE_DELAYED_AUTO_START_INFO>() as u32;
            // SAFETY: буфер — структура своего размера.
            let ok = unsafe {
                QueryServiceConfig2W(
                    svc.0,
                    SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
                    (&mut delayed as *mut SERVICE_DELAYED_AUTO_START_INFO).cast(),
                    size,
                    &mut needed,
                )
            };
            if ok != 0 && delayed.fDelayedAutostart != 0 {
                start = ServiceStart::AutoDelayed;
            }
        }
        let running = service_status(&svc)?.dwCurrentState != SERVICE_STOPPED;
        // Драйверы ядра, файловых систем и распознаватели (0x1, 0x2, 0x8) помощник не трогает.
        Ok(ServiceState {
            start,
            running,
            driver: service_type & 0x0F != 0,
        })
    }

    fn service_set_start(&self, name: &str, start: ServiceStart) -> Result<(), String> {
        let code = match start {
            ServiceStart::Auto | ServiceStart::AutoDelayed => SERVICE_AUTO_START,
            ServiceStart::Demand => SERVICE_DEMAND_START,
            ServiceStart::Disabled => SERVICE_DISABLED,
            ServiceStart::Boot | ServiceStart::System => {
                return Err("типы boot и system помощник не ставит".to_string())
            }
        };
        let (_scm, svc) = open_service(name, SERVICE_CHANGE_CONFIG | SERVICE_QUERY_CONFIG)?;
        // SAFETY: меняется только тип запуска (остальное SERVICE_NO_CHANGE и null).
        let ok = unsafe {
            ChangeServiceConfigW(
                svc.0,
                SERVICE_NO_CHANGE,
                code,
                SERVICE_NO_CHANGE,
                null(),
                null(),
                null_mut(),
                null(),
                null(),
                null(),
                null(),
            )
        };
        if ok == 0 {
            return Err(win_err(&format!("тип запуска службы {name}"), last_error()));
        }
        if code == SERVICE_AUTO_START {
            let delayed = SERVICE_DELAYED_AUTO_START_INFO {
                fDelayedAutostart: i32::from(start == ServiceStart::AutoDelayed),
            };
            // SAFETY: структура своего размера.
            let ok = unsafe {
                ChangeServiceConfig2W(
                    svc.0,
                    SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
                    (&delayed as *const SERVICE_DELAYED_AUTO_START_INFO).cast(),
                )
            };
            if ok == 0 {
                return Err(win_err(
                    &format!("отложенный запуск службы {name}"),
                    last_error(),
                ));
            }
        }
        Ok(())
    }

    fn service_start(&self, name: &str) -> Result<(), String> {
        let (_scm, svc) = open_service(name, SERVICE_START | SERVICE_QUERY_STATUS)?;
        // SAFETY: без аргументов службы.
        if unsafe { StartServiceW(svc.0, 0, null()) } == 0 {
            let e = last_error();
            if e != ERROR_SERVICE_ALREADY_RUNNING {
                return Err(win_err(&format!("запуск службы {name}"), e));
            }
        }
        match wait_service(&svc, SERVICE_START_PENDING).map_err(|e| format!("{name}: {e}"))? {
            SERVICE_STOPPED => Err(format!("служба {name} остановилась сразу после запуска")),
            _ => Ok(()),
        }
    }

    fn service_stop(&self, name: &str) -> Result<(), String> {
        let (_scm, svc) = open_service(name, SERVICE_STOP | SERVICE_QUERY_STATUS)?;
        // SAFETY: структура из чисел, нули допустимы.
        let mut st: SERVICE_STATUS = unsafe { std::mem::zeroed() };
        // SAFETY: дескриптор с SERVICE_STOP.
        if unsafe { ControlService(svc.0, SERVICE_CONTROL_STOP, &mut st) } == 0 {
            let e = last_error();
            if e != ERROR_SERVICE_NOT_ACTIVE {
                return Err(win_err(&format!("остановка службы {name}"), e));
            }
        }
        match wait_service(&svc, SERVICE_STOP_PENDING).map_err(|e| format!("{name}: {e}"))? {
            SERVICE_STOPPED => Ok(()),
            state => Err(format!("служба {name} не остановилась (состояние {state})")),
        }
    }

    fn hibernate_enabled(&self) -> Result<bool, String> {
        const PATH: &str = r"SYSTEM\CurrentControlSet\Control\Power";
        for name in ["HibernateEnabled", "HibernateEnabledDefault"] {
            match self.read_value(Hive::Hklm, PATH, name)? {
                Some(v) if v.kind == RegKind::Dword => return Ok(v.data != "0"),
                Some(_) => return Err(format!("неожиданный тип значения {name}")),
                None => continue,
            }
        }
        Err("не удалось определить состояние гибернации".to_string())
    }

    fn set_hibernation(&self, on: bool) -> Result<(), String> {
        let argv = ["powercfg.exe", "/h", if on { "on" } else { "off" }];
        if command_protected(&argv) {
            return Err(PROTECTED_TARGET_RU.to_string());
        }
        let dir = system_dir()?;
        let windows = windows_dir()?;
        let mut cmd = std::process::Command::new(dir.join(argv[0]));
        // Окружение повышенного процесса собрано из переменных пользователя: powercfg получает только своё.
        cmd.args(&argv[1..])
            .env_clear()
            .env("SystemRoot", &windows)
            .env("windir", &windows)
            .env("PATH", &dir)
            .current_dir(&dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW);
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("powercfg не запущен: {e}"))?;
        let deadline = Instant::now() + POWERCFG_TIMEOUT;
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(100))
                }
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("powercfg не завершился за 30 с".to_string());
                }
                Err(e) => return Err(e.to_string()),
            }
        }
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(())
        } else {
            Err(format!(
                "powercfg /h {} завершился с кодом {:?}: {}",
                argv[2],
                out.status.code(),
                String::from_utf8_lossy(&out.stderr).trim()
            ))
        }
    }

    fn self_exe(&self) -> Result<String, String> {
        let path = std::env::current_exe().map_err(|e| format!("путь помощника: {e}"))?;
        let raw = path.to_string_lossy();
        let text = strip_verbatim(&raw).to_string();
        if text.contains('"') {
            return Err("путь помощника содержит кавычку".to_string());
        }
        Ok(text)
    }

    fn firewall_set(&self, rule: &FirewallRule) -> Result<(), String> {
        // Прежнее правило с тем же именем заменяется (как Remove-NetFirewallRule + New-NetFirewallRule).
        // Неудача удаления не ошибка: правила могло не быть; итог проверяет firewall_exists.
        let _ = run_netsh(&firewall_rule_args("delete", rule, false));
        let (code, text) = run_netsh(&firewall_rule_args("add", rule, true))?;
        if code == 0 {
            Ok(())
        } else {
            Err(format!(
                "netsh не создал правило «{}» (код {code}): {text}",
                rule.name
            ))
        }
    }

    fn firewall_exists(&self, name: &str) -> Result<bool, String> {
        let argv = vec![
            "advfirewall".to_string(),
            "firewall".to_string(),
            "show".to_string(),
            "rule".to_string(),
            format!("name={name}"),
        ];
        let (code, text) = run_netsh(&argv)?;
        match code {
            0 => Ok(true),
            1 => Ok(false),
            _ => Err(format!(
                "netsh не проверил правило «{name}» (код {code}): {text}"
            )),
        }
    }

    fn firewall_remove(&self, name: &str) -> Result<(), String> {
        let argv = vec![
            "advfirewall".to_string(),
            "firewall".to_string(),
            "delete".to_string(),
            "rule".to_string(),
            format!("name={name}"),
        ];
        // Правила нет (код 1 — «нет правил») — не ошибка; остальное — ошибка запуска или netsh.
        match run_netsh(&argv)? {
            (0 | 1, _) => Ok(()),
            (code, text) => Err(format!(
                "netsh не удалил правило «{name}» (код {code}): {text}"
            )),
        }
    }
}

/// Аргументы netsh для правила: имя, протокол, порт, охват, профили и программа — только из [`FirewallRule`],
/// то есть числа портов и путь самого помощника; строк из запроса здесь нет. Значения передаются отдельными
/// аргументами без встроенных кавычек: CreateProcess сам берёт в кавычки аргумент с пробелами, и netsh (проверено
/// на `show rule name=…` и `add rule`) понимает `name=MultiStation LAN TCP 4000` и `program=C:\Program Files\…`.
fn firewall_rule_args(verb: &str, rule: &FirewallRule, full: bool) -> Vec<String> {
    let mut a = vec![
        "advfirewall".to_string(),
        "firewall".to_string(),
        verb.to_string(),
        "rule".to_string(),
        format!("name={}", rule.name),
    ];
    if full {
        a.push("dir=in".to_string());
        a.push("action=allow".to_string());
        a.push(format!(
            "protocol={}",
            match rule.protocol {
                FirewallProtocol::Tcp => "TCP",
                FirewallProtocol::Udp => "UDP",
            }
        ));
        a.push(format!("localport={}", rule.port));
        a.push(format!(
            "remoteip={}",
            match rule.remote {
                FirewallRemote::LocalSubnet => "localsubnet",
                FirewallRemote::Any => "any",
            }
        ));
        a.push(format!(
            "profile={}",
            match rule.profiles {
                FirewallProfiles::PrivateDomain => "private,domain",
                FirewallProfiles::All => "any",
            }
        ));
        if let Some(p) = &rule.program {
            a.push(format!("program={p}"));
        }
    }
    a
}

/// netsh.exe из System32 с очищенным окружением (как у powercfg); возвращает код выхода и текст вывода.
fn run_netsh(args: &[String]) -> Result<(i32, String), String> {
    let dir = system_dir()?;
    let windows = windows_dir()?;
    let mut cmd = std::process::Command::new(dir.join("netsh.exe"));
    cmd.args(args)
        .env_clear()
        .env("SystemRoot", &windows)
        .env("windir", &windows)
        .env("PATH", &dir)
        .current_dir(&dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);
    let mut child = cmd.spawn().map_err(|e| format!("netsh не запущен: {e}"))?;
    let deadline = Instant::now() + POWERCFG_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(100)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("netsh не завершился за 30 с".to_string());
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok((out.status.code().unwrap_or(-1), text.trim().to_string()))
}

#[cfg(test)]
mod tests {
    //! Настоящие вызовы WinAPI без повышения прав и без окна UAC: канал в этом процессе, временный раздел
    //! `HKCU\Software\dpp-test-<случайное>` (удаляется), только чтение HKLM и служб, временные папки.
    use super::super::tests::{MemStore, MockBackend};
    use super::*;
    use serde_json::json;
    use windows_sys::Win32::Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW, SE_KERNEL_OBJECT,
    };
    use windows_sys::Win32::Security::LABEL_SECURITY_INFORMATION;
    use windows_sys::Win32::System::Registry::{
        RegDeleteTreeW, RegSetValueExW as RegSet, HKEY_CURRENT_USER, REG_OPTION_CREATE_LINK,
    };

    fn pipe_name() -> String {
        format!(
            r"\\.\pipe\dpp-syshelp-{}",
            crate::crypto::hex(&crate::crypto::random_bytes(16))
        )
    }

    fn my_pid() -> u32 {
        // SAFETY: без параметров.
        unsafe { GetCurrentProcessId() }
    }

    fn my_started() -> u64 {
        current_process_started().unwrap()
    }

    /// Помощник в потоке этого процесса на настоящем канале; `expect_pid` и `expect_started` — какой процесс он примет.
    fn spawn_server(
        name: &str,
        expect_pid: u32,
        expect_started: u64,
        secret: Vec<u8>,
    ) -> std::thread::JoinHandle<ServeEnd> {
        let sid = current_user_sid().unwrap();
        let pipe = create_server_pipe(name, &sid).unwrap();
        std::thread::spawn(move || {
            let mut conn = PipeConn::new(pipe).unwrap();
            accept(&conn, Duration::from_secs(10)).unwrap();
            let peer = pipe_peer(&conn);
            let backend = MockBackend::default();
            let store = MemStore::default();
            let mut ctx = HelperCtx::new(
                &backend,
                &store,
                new_session_name(crate::syshelp::now_secs()),
                sid.clone(),
            );
            let cfg = ServerConfig {
                secret,
                expect_pid,
                expect_started,
                expect_sid: sid,
                idle: Duration::from_secs(5),
                max_session: Duration::from_secs(60),
                handshake_timeout: Duration::from_secs(5),
                frame_timeout: Duration::from_secs(5),
                helper_pid: my_pid(),
            };
            serve(&mut conn, &peer, &cfg, &mut ctx)
        })
    }

    fn connect(name: &str) -> OwnedHandle {
        connect_client(name, Instant::now() + Duration::from_secs(10), None)
            .map_err(|e| format!("{e:?}"))
            .unwrap()
    }

    #[test]
    fn real_pipe_handshake_ping_and_shutdown() {
        let name = pipe_name();
        let secret = crate::crypto::random_bytes(32);
        let server = spawn_server(&name, my_pid(), my_started(), secret.clone());
        let handle = connect(&name);
        assert_eq!(
            server_pid(&handle),
            Some(my_pid()),
            "сервер канала — этот процесс"
        );
        let client =
            HelperClient::handshake(Box::new(PipeConn::new(handle).unwrap()), &secret, None)
                .unwrap();
        assert_eq!(client.pid, my_pid());
        assert!(
            client.expires_in() <= Duration::from_secs(60),
            "абсолютный срок сеанса из приветствия"
        );
        assert_eq!(client.call("ping", json!({})).unwrap()["pong"], true);
        client.call("shutdown", json!({})).unwrap();
        assert_eq!(server.join().unwrap(), ServeEnd::Shutdown);
    }

    #[test]
    fn real_pipe_rejects_client_with_other_pid_or_start_time_without_reply() {
        for (pid, started) in [(my_pid() + 4, my_started()), (my_pid(), my_started() + 1)] {
            let name = pipe_name();
            let secret = crate::crypto::random_bytes(32);
            let server = spawn_server(&name, pid, started, secret.clone());
            let handle = connect(&name);
            // Помощник закрывает канал, не прочитав ни байта: приветствие либо не уходит, либо остаётся без ответа.
            let err =
                HelperClient::handshake(Box::new(PipeConn::new(handle).unwrap()), &secret, None)
                    .err()
                    .unwrap();
            assert!(
                err.contains("не ответил") || err.contains("не отправлено"),
                "{err}"
            );
            assert_eq!(
                server.join().unwrap(),
                ServeEnd::WrongPeer,
                "PID {pid}, время запуска {started}"
            );
        }
    }

    #[test]
    fn real_pipe_wrong_secret_is_refused() {
        let name = pipe_name();
        let server = spawn_server(
            &name,
            my_pid(),
            my_started(),
            crate::crypto::random_bytes(32),
        );
        let handle = connect(&name);
        let err = HelperClient::handshake(
            Box::new(PipeConn::new(handle).unwrap()),
            &crate::crypto::random_bytes(32),
            None,
        )
        .err()
        .unwrap();
        assert!(err.contains("bad_secret"), "{err}");
        assert_eq!(server.join().unwrap(), ServeEnd::BadHello);
    }

    #[test]
    fn real_pipe_single_instance_second_client_and_second_server_refused() {
        let name = pipe_name();
        let sid = current_user_sid().unwrap();
        let pipe = create_server_pipe(&name, &sid).unwrap();
        // Второй сервер с тем же именем не создаётся (один экземпляр, FILE_FLAG_FIRST_PIPE_INSTANCE).
        assert!(create_server_pipe(&name, &sid).is_err());
        let conn = PipeConn::new(pipe).unwrap();
        let first = open_client_pipe(&name).unwrap();
        accept(&conn, Duration::from_secs(5)).unwrap();
        // Второй клиент — канал занят.
        assert_eq!(open_client_pipe(&name).err(), Some(ERROR_PIPE_BUSY));
        let peer = pipe_peer(&conn);
        assert_eq!(peer.pid, my_pid());
        assert_eq!(peer.started, my_started());
        assert!(peer.sid.eq_ignore_ascii_case(&sid));
        drop(first);
    }

    #[test]
    fn real_pipe_security_descriptor_allows_only_this_user() {
        let name = pipe_name();
        let sid = current_user_sid().unwrap();
        let pipe = create_server_pipe(&name, &sid).unwrap();
        let mut sd: PSECURITY_DESCRIPTOR = null_mut();
        // SAFETY: дескриптор канала действителен; sd освобождает LocalMem.
        let rc = unsafe {
            GetSecurityInfo(
                pipe.raw(),
                SE_KERNEL_OBJECT,
                DACL_SECURITY_INFORMATION | LABEL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                &mut sd,
            )
        };
        assert_eq!(rc, ERROR_SUCCESS);
        let _free = LocalMem(sd);
        let mut text: *mut u16 = null_mut();
        // SAFETY: см. выше.
        let ok = unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                sd,
                SDDL_REVISION_1,
                DACL_SECURITY_INFORMATION | LABEL_SECURITY_INFORMATION,
                &mut text,
                null_mut(),
            )
        };
        assert_ne!(ok, 0);
        let _free_text = LocalMem(text.cast());
        // SAFETY: строка с нулём.
        let sddl = unsafe { wide_ptr_to_string(text) }.to_ascii_uppercase();
        assert_eq!(sddl.matches("(A;").count(), 1, "{sddl}");
        assert!(
            sddl.contains(&format!("(A;;0X12019B;;;{})", sid.to_ascii_uppercase())),
            "{sddl}"
        );
        assert!(!sddl.contains("(D;"), "{sddl}");
    }

    fn view(sddl: &str) -> (String, Option<Vec<AceView>>) {
        let sd = Sd::parse(sddl).unwrap();
        // SAFETY: дескриптор только что разобран.
        unsafe { sd_view(sd.ptr()) }.unwrap()
    }

    #[test]
    fn sd_trust_rules_on_synthetic_descriptors() {
        let sid = current_user_sid().unwrap();
        let trusted = |sddl: &str| {
            let (owner, dacl) = view(sddl);
            store_object_trusted(&owner, dacl.as_deref())
        };
        // Снимок: пользователю только чтение.
        assert!(trusted(&format!(
            "O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x120089;;;{sid})"
        )));
        assert!(trusted(&format!(
            "O:SYD:P(A;;FA;;;SY)(A;;FR;;;BU)(D;;FA;;;{sid})"
        )));
        // Запись «только для наследования» к самому объекту не относится.
        assert!(trusted(&format!(
            "O:BAD:P(A;;FA;;;BA)(A;OICIIO;FA;;;{sid})"
        )));
        // Пользователь может удалить снимок (DELETE) — уже не «записан помощником».
        assert!(!trusted(&format!(
            "O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x130089;;;{sid})"
        )));
        // Удаление содержимого папки (FILE_DELETE_CHILD).
        assert!(!trusted(&format!(
            "O:BAD:P(A;;FA;;;BA)(A;;0x120040;;;{sid})"
        )));
        // Владелец — пользователь: может переписать права.
        assert!(!trusted(&format!("O:{sid}D:P(A;;FA;;;SY)")));
        // Пользователю дана запись.
        assert!(!trusted(&format!("O:BAD:P(A;;FA;;;{sid})")));
        assert!(!trusted("O:BAD:P(A;;FW;;;WD)"));
        assert!(!trusted(&format!("O:BAD:P(A;;WD;;;{sid})")));
        // Нет DACL — доступ всем.
        assert!(!trusted("O:BA"));
        // Записи других типов (условная) — не разбираем, не доверяем.
        assert!(!trusted(&format!(
            "O:BAD:P(A;;FA;;;BA)(XA;;FR;;;{sid};(Exists x))"
        )));
    }

    #[test]
    fn install_rules_on_synthetic_descriptors() {
        let sid = current_user_sid().unwrap();
        let ok = |sddl: &str, role: InstallRole| {
            let (owner, dacl) = view(sddl);
            install_object_protected(&owner, dacl.as_deref(), role)
        };
        let ti = super::super::SID_TRUSTED_INSTALLER;
        // Program Files: владелец TrustedInstaller, пользователям чтение и запуск, CREATOR OWNER — только наследование.
        let program_files = format!(
            "O:{ti}D:P(A;;FA;;;{ti})(A;CIIO;GA;;;{ti})(A;;0x1301bf;;;SY)(A;OICIIO;GA;;;SY)(A;;0x1301bf;;;BA)(A;OICIIO;GA;;;BA)(A;;0x1200a9;;;BU)(A;OICIIO;GXGR;;;BU)(A;OICIIO;GA;;;CO)(A;;0x1200a9;;;AC)"
        );
        for role in [
            InstallRole::Exe,
            InstallRole::AppDir,
            InstallRole::Ancestor,
            InstallRole::Root,
        ] {
            assert!(ok(&program_files, role), "{role:?}");
        }
        // Папка в профиле: владелец — пользователь.
        assert!(!ok(
            &format!("O:{sid}D:P(A;OICI;FA;;;{sid})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"),
            InstallRole::AppDir
        ));
        // Владелец — Администраторы, но пользователи могут создавать файлы (подложить DLL) в папке программы.
        let users_add_file = "O:BAD:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;;0x1200ab;;;BU)";
        assert!(!ok(users_add_file, InstallRole::AppDir));
        // ...а в папке выше создавать новые папки можно: путь к программе так не подменить.
        assert!(ok(
            "O:BAD:P(A;OICI;FA;;;BA)(A;;0x1200ad;;;AU)",
            InstallRole::Ancestor
        ));
        // Удалять и переименовывать вложенное в папке выше (FILE_DELETE_CHILD) — нельзя.
        assert!(!ok(
            "O:BAD:P(A;OICI;FA;;;BA)(A;;0x1200e9;;;AU)",
            InstallRole::Ancestor
        ));
        // Корень диска с «Изменением» для Прошедших проверку (DELETE на корне не опасен) — можно; FILE_DELETE_CHILD — нет.
        assert!(ok(
            "O:SYD:P(A;OICI;FA;;;BA)(A;OICI;FA;;;SY)(A;;0x1301bf;;;AU)(A;OICIIO;SDGXGWGR;;;AU)",
            InstallRole::Root
        ));
        assert!(!ok(
            "O:SYD:P(A;OICI;FA;;;BA)(A;;0x1301bf;;;AU)",
            InstallRole::Ancestor
        ));
        assert!(!ok(
            "O:SYD:P(A;OICI;FA;;;BA)(A;;0x1301ff;;;AU)",
            InstallRole::Root
        ));
        // Файл программы: запись атрибутов или данных пользователю — нельзя.
        assert!(!ok(
            &format!("O:BAD:P(A;;FA;;;BA)(A;;0x120116;;;{sid})"),
            InstallRole::Exe
        ));
        assert!(!ok("O:BA", InstallRole::Exe), "без DACL доступ у всех");
    }

    #[test]
    fn install_guard_on_real_files() {
        // Системный exe в System32 — защищён (владелец TrustedInstaller, пользователям только чтение).
        let cmd = system_dir().unwrap().join("cmd.exe");
        let guard = install_guard(&cmd).map_err(|e| format!("{e:?}")).unwrap();
        assert!(
            guard
                .exe
                .to_ascii_lowercase()
                .ends_with(r"\system32\cmd.exe"),
            "{}",
            guard.exe
        );
        drop(guard);
        // Копия во временной папке пользователя — нет: туда без прав администратора можно подложить DLL.
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("dpp.exe");
        std::fs::write(&exe, b"MZ").unwrap();
        assert!(matches!(
            install_guard(&exe),
            Err(InstallFail::NotProtected(_))
        ));
        // Файл, открытый так, как его держит проверка до ответа в окне UAC (только с разделением чтения), не
        // переименовать и не изменить.
        let file = create_file(
            &wide_path(&exe),
            GENERIC_READ | READ_CONTROL | SYNCHRONIZE,
            FILE_SHARE_READ,
            null(),
            OPEN_EXISTING,
            0,
        )
        .unwrap();
        assert!(
            std::fs::rename(&exe, dir.path().join("other.exe")).is_err(),
            "переименование при открытом файле"
        );
        assert!(
            std::fs::OpenOptions::new().write(true).open(&exe).is_err(),
            "запись при открытом файле"
        );
        drop(file);
        // Тестовый exe лежит в папке сборки пользователя: и сам помощник отказался бы работать.
        let own = std::env::current_exe().unwrap();
        if matches!(install_guard(&own), Err(InstallFail::NotProtected(_))) {
            let name = format!("helper-{}.json", "0".repeat(32));
            assert_eq!(
                run_helper(&dir.path().join("syshelp").join(name), &"0".repeat(64)),
                EXIT_INSTALL_NOT_PROTECTED
            );
        }
    }

    #[test]
    fn writable_library_next_to_the_program_fails_the_install_check() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("readme.txt"), b"x").unwrap();
        // Без библиотек — проверять нечего.
        assert!(app_dir_libraries(dir.path())
            .map_err(|e| format!("{e:?}"))
            .unwrap()
            .is_empty());
        // Библиотека во временной папке пользователя доступна ему на запись — подмена DLL.
        std::fs::write(dir.path().join("version.dll"), b"MZ").unwrap();
        assert!(matches!(
            app_dir_libraries(dir.path()),
            Err(InstallFail::NotProtected(_))
        ));
    }

    #[test]
    fn foreign_level_is_renamed_by_handle_without_following_it() {
        let dir = tempfile::tempdir().unwrap();
        let base = strip_verbatim(&final_path(&open_dir(dir.path()).unwrap()).unwrap()).to_string();
        let path = format!(r"{base}\MultiStation");
        std::fs::create_dir(&path).unwrap();
        std::fs::write(format!(r"{path}\planted.txt"), b"x").unwrap();
        let sid = current_user_sid().unwrap();
        let sddl = dir_sddl(false, &sid);
        let mut level = WinLevel {
            path: &path,
            sddl: &sddl,
            elevated: false,
        };
        assert!(!level.create().unwrap(), "папка уже есть");
        let (state, handle) = level.open().unwrap();
        assert_eq!(
            state,
            LevelState::Trusted,
            "без прав владелец не проверяется"
        );
        level
            .quarantine(handle, "MultiStation.untrusted-1-ab")
            .unwrap();
        assert!(
            Path::new(&format!(r"{base}\MultiStation.untrusted-1-ab\planted.txt")).is_file(),
            "чужое отложено целиком"
        );
        assert!(!Path::new(&path).exists());
        assert!(level.create().unwrap(), "своя папка создана заново");
        // Файл вместо папки — «не обычная папка».
        let file_path = format!(r"{base}\syshelp");
        std::fs::write(&file_path, b"x").unwrap();
        let mut f = WinLevel {
            path: &file_path,
            sddl: &sddl,
            elevated: false,
        };
        assert_eq!(f.open().unwrap().0, LevelState::NotPlainDir);
        f.quarantine(None, "syshelp.untrusted-1-cd").unwrap();
        assert!(Path::new(&format!(r"{base}\syshelp.untrusted-1-cd")).is_file());
    }

    fn test_handoff(sid: &str) -> Handoff {
        Handoff {
            v: PROTOCOL_VERSION,
            pipe: pipe_name(),
            secret: crate::crypto::b64url_encode(&crate::crypto::random_bytes(32)),
            node_pid: my_pid(),
            node_started: my_started(),
            user_sid: sid.to_string(),
            created_at: crate::syshelp::now_secs(),
        }
    }

    #[test]
    fn handoff_file_is_held_by_the_node_and_only_read_by_the_helper() {
        let dir = tempfile::tempdir().unwrap();
        let syshelp = dir.path().join("syshelp");
        std::fs::create_dir_all(&syshelp).unwrap();
        let sid = current_user_sid().unwrap();
        let handoff = test_handoff(&sid);
        let file = write_handoff(&syshelp, &handoff).unwrap();
        let path = PathBuf::from(&file.path);
        check_handoff_path(&path).unwrap();
        // Пока узел держит файл, его не изменить, не переименовать и не удалить.
        assert!(std::fs::OpenOptions::new().write(true).open(&path).is_err());
        assert!(std::fs::rename(&path, syshelp.join("moved.json")).is_err());
        assert!(std::fs::remove_file(&path).is_err());
        // Помощник читает (дважды — ничего не удаляя), владелец — пользователь узла, SHA-256 совпадает.
        for _ in 0..2 {
            let (bytes, owner) = read_handoff(&path).unwrap();
            assert!(
                owner.eq_ignore_ascii_case(&sid),
                "владелец — пользователь узла"
            );
            assert_eq!(crate::crypto::sha256_hex(&bytes), file.sha256);
            let back: Handoff = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(back, handoff);
            assert!(back.validate(crate::syshelp::now_secs()).is_ok());
        }
        assert!(path.exists());
        // Узел закрыл дескриптор (помощник подключился или запуск сорвался) — файла нет.
        drop(file);
        assert!(
            !path.exists(),
            "handoff-файл удаляется при закрытии дескриптора узла"
        );
        // Путь с другим регистром букв — тот же файл; путь не в настоящем виде (через `..`) — нет.
        let file = write_handoff(&syshelp, &handoff).unwrap();
        assert!(read_handoff(Path::new(&file.path.to_uppercase())).is_ok());
        let name = Path::new(&file.path).file_name().unwrap().to_owned();
        let roundabout = Path::new(&file.path)
            .parent()
            .unwrap()
            .join("..")
            .join("syshelp")
            .join(name);
        assert!(read_handoff(&roundabout)
            .unwrap_err()
            .contains("не по своему пути"));
    }

    #[test]
    fn helper_session_refuses_bad_handoff_wrong_hash_and_missing_elevation() {
        let dir = tempfile::tempdir().unwrap();
        let syshelp = dir.path().join("syshelp");
        std::fs::create_dir_all(&syshelp).unwrap();
        // Путь не по образцу и несуществующий файл.
        let zeros = "0".repeat(64);
        assert_eq!(
            run_helper(&syshelp.join("other.json"), &zeros),
            EXIT_BAD_HANDOFF
        );
        let code = |r: Result<ServeEnd, (i32, String)>| r.err().map(|(c, _)| c);
        assert_eq!(
            code(helper_session(
                &syshelp.join(format!("helper-{}.json", "0".repeat(32))),
                &zeros
            )),
            Some(EXIT_BAD_HANDOFF)
        );
        let sid = current_user_sid().unwrap();
        let file = write_handoff(&syshelp, &test_handoff(&sid)).unwrap();
        let path = PathBuf::from(&file.path);
        // Содержимое не то, что передал узел в командной строке.
        assert_eq!(code(helper_session(&path, &zeros)), Some(EXIT_BAD_HANDOFF));
        // Устаревший файл — отдельный код (окно UAC подтверждено слишком поздно).
        let mut old = test_handoff(&sid);
        old.created_at -= super::super::HANDOFF_MAX_AGE_SECS + 5;
        let old_file = write_handoff(&syshelp, &old).unwrap();
        assert_eq!(
            code(helper_session(Path::new(&old_file.path), &old_file.sha256)),
            Some(super::super::EXIT_HANDOFF_EXPIRED)
        );
        // В handoff-файле другой пользователь, чем владелец файла: не принимается (чужую учётную запись помощника
        // проверяет `check_account`, см. тесты helper/tests.rs).
        let other = test_handoff("S-1-5-21-1-2-3-1001");
        let other_file = write_handoff(&syshelp, &other).unwrap();
        assert_eq!(
            code(helper_session(
                Path::new(&other_file.path),
                &other_file.sha256
            )),
            Some(EXIT_BAD_HANDOFF)
        );
        if current_elevated().unwrap_or(true) {
            return; // с правами помощник ждал бы узел на канале
        }
        assert_eq!(
            code(helper_session(&path, &file.sha256)),
            Some(EXIT_NOT_ELEVATED)
        );
    }

    #[test]
    fn win_store_roundtrip_in_temp_dir() {
        let dir = tempfile::tempdir().unwrap();
        let sid = current_user_sid().unwrap();
        let elevated = current_elevated().unwrap_or(false);
        let store = WinStore::open_in(dir.path(), &sid, elevated).unwrap();
        let root = store.root_path();
        assert!(
            root.to_ascii_lowercase().ends_with(&format!(
                r"\multistation\syshelp\{}",
                sid.to_ascii_lowercase()
            )),
            "{root}"
        );
        let session = new_session_name(crate::syshelp::now_secs());
        let rel = super::super::snapshot_rel(&session, 1, "registry_set_dword");
        store.create(&rel, b"{\"a\":1}\n").unwrap();
        assert!(
            store.create(&rel, b"x").is_err(),
            "существующий файл не перезаписывается"
        );
        let (bytes, admin) = store.read(&rel, 1024).unwrap().unwrap();
        assert_eq!(bytes, b"{\"a\":1}\n");
        assert_eq!(
            admin, elevated,
            "без прав файл не считается записанным помощником"
        );
        assert!(store
            .read(
                &super::super::snapshot_rel(&session, 2, "registry_set_dword"),
                1024
            )
            .unwrap()
            .is_none());
        assert!(store
            .create("../x/0001-registry_set_dword.json", b"x")
            .is_err());
        assert!(store
            .create(&format!("{session}/..\\evil.json"), b"x")
            .is_err());
        assert!(
            store
                .create(
                    &super::super::snapshot_rel("h1-00000000", 1, "registry_set_dword"),
                    b"x"
                )
                .is_err(),
            "только текущий сеанс"
        );
        store
            .create(&super::super::export_rel(&session, 2), b"\xff\xfe")
            .unwrap();
        store.append_log(&session, "{\"op\":\"x\"}").unwrap();
        store.append_log(&session, "{\"op\":\"y\"}").unwrap();
        let log =
            std::fs::read_to_string(Path::new(&root).join(&session).join("journal.jsonl")).unwrap();
        assert_eq!(log.lines().count(), 2);
        // Сеансы и уборка: текущий не удаляется, старый — удаляется, ссылка вместо папки — не сеанс.
        let old = "h1000-0000abcd";
        std::fs::create_dir(Path::new(&root).join(old)).unwrap();
        std::fs::write(
            Path::new(&root)
                .join(old)
                .join("0001-registry_set_dword.json"),
            b"{}",
        )
        .unwrap();
        let mut names = store.sessions().unwrap();
        names.sort();
        assert_eq!(names, vec![old.to_string(), session.clone()]);
        assert!(
            store.remove_session(&session).is_err(),
            "текущий сеанс не удаляется"
        );
        store.remove_session(old).unwrap();
        assert_eq!(store.sessions().unwrap(), vec![session.clone()]);
        assert!(store.read(&rel, 1024).unwrap().is_some());
    }

    struct TempKey(String);

    impl Drop for TempKey {
        fn drop(&mut self) {
            let w = wide(&self.0);
            // SAFETY: удаляется только свой временный раздел HKCU\Software\dpp-test-…
            unsafe {
                RegDeleteTreeW(HKEY_CURRENT_USER, w.as_ptr());
                windows_sys::Win32::System::Registry::RegDeleteKeyW(HKEY_CURRENT_USER, w.as_ptr());
            }
        }
    }

    // Удаление раздела по дескриптору. Ссылку реестра удаляет только так: RegDeleteKey/RegDeleteTree открывают имя заново
    // с переходом по ссылке и удаляют её цель, а сама ссылка остаётся (и не даёт удалить временный раздел).
    #[link(name = "ntdll.dll", kind = "raw-dylib", modifiers = "+verbatim")]
    extern "system" {
        fn NtDeleteKey(key: HKEY) -> i32;
    }

    /// Раздел-ссылка удаляется сам (открыт с REG_OPTION_OPEN_LINK, удаляется по дескриптору), до временного раздела.
    struct TempLink(String);

    impl Drop for TempLink {
        fn drop(&mut self) {
            let w = wide(&self.0);
            // SAFETY: открывается сама своя ссылка во временном разделе (без перехода по ней) и удаляется по дескриптору.
            unsafe {
                let mut h: HKEY = null_mut();
                if RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    w.as_ptr(),
                    REG_OPTION_OPEN_LINK,
                    DELETE | KEY_WOW64_64KEY,
                    &mut h,
                ) == ERROR_SUCCESS
                {
                    NtDeleteKey(h);
                    RegCloseKey(h);
                }
            }
        }
    }

    #[test]
    fn win_backend_registry_roundtrip_on_temp_key_and_link_refusal() {
        let path = format!(
            r"Software\dpp-test-{}",
            crate::crypto::hex(&crate::crypto::random_bytes(6))
        );
        let _cleanup = TempKey(path.clone());
        let backend = WinBackend::new();
        let sub = format!(r"{path}\Inner");
        assert_eq!(backend.read_value(Hive::Hkcu, &sub, "Flag").unwrap(), None);
        backend
            .write_value(Hive::Hkcu, &sub, "Flag", &RegValue::dword(1))
            .unwrap();
        backend
            .write_value(
                Hive::Hkcu,
                &sub,
                "Text",
                &RegValue::new(RegKind::Sz, "a \"b\" c\\d"),
            )
            .unwrap();
        assert_eq!(
            backend.read_value(Hive::Hkcu, &sub, "Flag").unwrap(),
            Some(RegValue::dword(1))
        );
        let text = backend.export_branch(Hive::Hkcu, &path).unwrap().unwrap();
        assert!(
            text.contains(&format!("[HKEY_CURRENT_USER\\{sub}]")),
            "{text}"
        );
        assert!(text.contains("\"Flag\"=dword:00000001"), "{text}");
        assert!(text.contains(r#""Text"="a \"b\" c\\d""#), "{text}");
        backend.delete_value(Hive::Hkcu, &sub, "Flag").unwrap();
        backend.delete_value(Hive::Hkcu, &sub, "Flag").unwrap();
        assert_eq!(backend.read_value(Hive::Hkcu, &sub, "Flag").unwrap(), None);
        assert_eq!(
            backend
                .export_branch(Hive::Hkcu, &format!(r"{path}\Missing"))
                .unwrap(),
            None
        );

        // Ссылка реестра внутри своего временного раздела: помощник по ней не ходит и не выгружает её.
        let link = format!(r"{path}\Link");
        let wl = wide(&link);
        let mut out: HKEY = null_mut();
        let mut disposition = 0u32;
        // SAFETY: создаётся ссылка в своём временном разделе.
        let rc = unsafe {
            // 0x20 — KEY_CREATE_LINK.
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                wl.as_ptr(),
                0,
                null(),
                REG_OPTION_CREATE_LINK,
                KEY_SET_VALUE | 0x20 | KEY_WOW64_64KEY,
                null(),
                &mut out,
                &mut disposition,
            )
        };
        if rc != ERROR_SUCCESS {
            return; // ссылки в HKCU запрещены политикой: проверять нечего
        }
        let _link_cleanup = TempLink(link.clone());
        let link_key = Key(out);
        let target: Vec<u8> = format!(r"\REGISTRY\USER\{}\{sub}", current_user_sid().unwrap())
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let name = wide("SymbolicLinkValue");
        // SAFETY: данные своей длины.
        let rc = unsafe {
            RegSet(
                link_key.0,
                name.as_ptr(),
                0,
                REG_LINK_T,
                target.as_ptr(),
                target.len() as u32,
            )
        };
        drop(link_key);
        if rc != ERROR_SUCCESS {
            return;
        }
        let err = backend.read_value(Hive::Hkcu, &link, "Text").unwrap_err();
        assert!(err.contains("ссылка"), "{err}");
        // Без SID пользователя и без цели ссылки в тексте ошибки.
        let me = current_user_sid().unwrap();
        assert!(
            !err.to_ascii_lowercase().contains(&me.to_ascii_lowercase()),
            "{err}"
        );
        assert!(!err.contains("REGISTRY"), "{err}");
        assert!(backend
            .write_value(Hive::Hkcu, &link, "Flag", &RegValue::dword(1))
            .is_err());
        let text = backend.export_branch(Hive::Hkcu, &path).unwrap().unwrap();
        assert!(text.contains("ссылка реестра не выгружена"), "{text}");
        // Цель ссылки цела (её не удалила уборка ссылки), после уборки временного раздела нет совсем.
        drop(_link_cleanup);
        assert_eq!(
            backend.read_value(Hive::Hkcu, &sub, "Text").unwrap(),
            Some(RegValue::new(RegKind::Sz, "a \"b\" c\\d"))
        );
        drop(_cleanup);
        assert_eq!(
            reg_open(HKEY_CURRENT_USER, &path, 0, KEY_READ).err(),
            Some(ERROR_FILE_NOT_FOUND),
            "временный раздел удалён"
        );
    }

    #[test]
    fn win_backend_follows_current_control_set_read_only() {
        let backend = WinBackend::new();
        // Только чтение HKLM: проходит разрешённая ссылка CurrentControlSet.
        assert!(backend
            .read_value(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Control\Power",
                "HibernateEnabled"
            )
            .is_ok());
        let _ = backend.hibernate_enabled();
        assert!(backend
            .read_value(
                Hive::Hklm,
                r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
                "ProductName"
            )
            .unwrap()
            .is_some());
    }

    #[test]
    fn win_backend_service_query_read_only() {
        let backend = WinBackend::new();
        let state = backend.service_query("Winmgmt").unwrap();
        assert!(!state.driver);
        assert!(backend
            .service_query("DppNoSuchService")
            .unwrap_err()
            .contains("нет"));
    }

    #[test]
    fn program_data_without_environment() {
        // Путь не зависит от переменных окружения (их у повышенного процесса задаёт пользователь).
        let dir = program_data_dir().unwrap();
        let b = dir.as_bytes();
        assert!(
            b.len() > 3 && b[1] == b':' && b[2] == b'\\' && !dir.contains('%'),
            "{dir}"
        );
        drive_fixed(&dir).unwrap();
        assert!(drive_fixed(r"\\server\share\x").is_err());
        assert!(drive_fixed(r"\\?\UNC\server\share\x").is_err());
    }
}
