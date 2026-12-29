//! Помощник с правами администратора для «Мой ПК» (волна 5, блок 5).
//!
//! Узел работает без прав администратора. Если твику они нужны (HKLM, службы, гибернация), владелец явно запускает
//! помощника из веба (`POST /api/syshelp/helper/start`): узел один раз за сеанс показывает окно UAC и запускает
//! `dpp.exe syshelp-helper --handoff <файл> --sha256 <hex>` с повышенными правами. Дальше такие изменения идут через
//! помощника; без него — как раньше, `needs_admin`.
//!
//! Граница помощника — allow-list, вшитый в exe ([`HELPER_ALLOW`]): точные значения HKLM из каталога (раздел, имя,
//! тип DWORD, допустимые данные), служба DiagTrack и гибернация. Всё прочее — `not_allowed`, что бы ни прислал узел;
//! deny-list блока 4 остаётся второй линией. Настройки пользователя (HKCU) помощник не пишет вовсе: их меняет сам узел.
//! Откат — только к «до», которое записал сам помощник (снимок в его папке или этого сеанса), и только для целей
//! allow-list. Подпись записей журнала ключом узла обнаруживает случайную порчу и ошибки, но не защищает от того, кто
//! может писать в базу узла (ключ в той же базе): граница — allow-list помощника, а не подпись.
//!
//! Связь — именованный канал с неугадываемым именем: один экземпляр, только локальные клиенты, доступ только SID
//! пользователя узла; клиент должен быть процессом узла (PID, время создания процесса и SID из handoff-файла) и знать
//! одноразовый секрет. Помощник принимает фиксированный набор операций и проверяет каждую сам, не доверяя узлу.
//! Перед каждым изменением он записывает снимок прежнего состояния (страховку) в свою папку
//! `%ProgramData%\MultiStation\syshelp\<SID>` (писать туда могут только Администраторы и SYSTEM); не записан снимок —
//! изменения нет. Внешних программ помощник не запускает, кроме `powercfg /h on|off` по полному пути из allow-list
//! блока 4 (реестр и службы — через WinAPI).
//!
//! Запуск через UAC разрешён, только если dpp.exe и все папки над ним защищены от записи без прав администратора
//! (установка для всех пользователей в Program Files): иначе любой процесс пользователя подложил бы свою DLL рядом с
//! exe, которую загрузит повышенный процесс. Проверка — до окна UAC, файлы держатся открытыми до ответа в нём.
//!
//! Протокол, модель угроз и решения по откату — в отчёте блока 5 (docs/plans/wave-5-blocks-2026-12-23.md).

// Вне Windows (Linux CI) канал, сервер и хранилище помощника не собираются: их части, нужные только Windows-коду,
// там не используются.
#![cfg_attr(not(windows), allow(dead_code))]

use super::{
    command_protected, execute_restore, is_hive_name, is_service_start_target, lower, program_name,
    registry_export_protected, registry_target_protected, registry_write_protected, require_adult,
    service_protected, start_value_changeable, suspicious_name, PowerReading, RegKind, RegValue,
    ServiceInfo, ServiceStart, StepFail, SystemOps, Tweak, TweakKind, PROTECTED_TARGET_CODE,
    PROTECTED_TARGET_RU,
};
use crate::db::Node;
use crate::error::AppResult;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::path::{Component, Path};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[cfg(windows)]
pub(crate) mod win;

#[cfg(test)]
mod tests;

// ---------------------------------------------------------------------------
// Константы протокола

/// Версия протокола канала. Узел и помощник — один exe, но версия всё равно сверяется в каждом сообщении.
pub const PROTOCOL_VERSION: u64 = 1;
/// Наибольшее тело кадра в байтах (в обе стороны).
pub const MAX_FRAME: usize = 64 * 1024;
/// Помощник завершается сам после стольких секунд без сообщений от узла. Константа кода: из handoff-файла (его пишет
/// процесс пользователя) срок не берётся.
pub const IDLE_SECS: u64 = 900;
/// Наибольший простой, который узел примет в приветствии помощника.
pub const MAX_IDLE_SECS: u64 = 3600;
/// Абсолютный срок сеанса помощника: после него помощник завершается, даже если узел обращается к нему (ping и
/// операции продлевают только простой, но не этот срок).
pub const MAX_SESSION_SECS: u64 = 3600;
/// Узел ждёт ответа в окне UAC не дольше этого; дальше запуск считается несостоявшимся, handoff-файл удаляется.
pub(crate) const UAC_TIMEOUT: Duration = Duration::from_secs(120);
/// Приветствие должно прийти за это время после подключения.
pub(crate) const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// Начатый кадр должен дойти целиком за это время (медленная или оборванная запись — конец сеанса).
pub(crate) const FRAME_TIMEOUT: Duration = Duration::from_secs(10);
/// Помощник ждёт подключения узла не дольше этого.
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(60);
/// Узел ждёт ответа на одну операцию (запуск и остановка службы ждут до 30 с).
pub(crate) const CALL_TIMEOUT: Duration = Duration::from_secs(90);
/// handoff-файл старше этого не принимается (окно UAC ждёт до 120 с, остальное — запас на запуск), из будущего —
/// больше чем на 30 с.
pub(crate) const HANDOFF_MAX_AGE_SECS: i64 = 150;
const HANDOFF_CLOCK_SKEW_SECS: i64 = 30;
pub(crate) const MAX_HANDOFF_BYTES: usize = 4096;
pub(crate) const MAX_SNAPSHOT_BYTES: usize = 64 * 1024;
pub(crate) const MAX_EXPORT_BYTES: usize = 4 * 1024 * 1024;
/// Все выгрузки веток одного сеанса помощника вместе — не больше этого.
pub(crate) const MAX_EXPORT_SESSION_BYTES: usize = 64 * 1024 * 1024;
/// Сеансы страховки: хранятся не меньше 20 последних; более старые удаляются, когда им больше 90 дней и на них не
/// ссылается ни один применённый твик (список присылает узел, см. `prune_snapshots`).
pub(crate) const KEEP_SESSIONS: usize = 20;
pub(crate) const KEEP_SECS: i64 = 90 * 24 * 3600;
const MAX_KEEP_LIST: usize = 1000;
/// Папка страховки помощника для показа в интерфейсе (без пути пользователя).
pub(crate) const SNAPSHOT_DIR_SHOWN: &str = r"%ProgramData%\MultiStation\syshelp";
const MAX_PATH_CHARS: usize = 512;
const MAX_COMPONENT_CHARS: usize = 255;
const MAX_NAME_CHARS: usize = 255;
const MAX_STRING_CHARS: usize = 2048;
const MAX_SEQ: u32 = 9999;
pub(crate) const SNAPSHOT_FORMAT: &str = "dpp-syshelp-snapshot";
const PROOF_LABEL: &[u8] = b"dpp-syshelp-proof/v1";
const JOURNAL_SIG_LABEL: &str = "dpp-syshelp-journal/v1";

pub(crate) const CODE_BAD_FRAME: &str = "bad_frame";
pub(crate) const CODE_BAD_VERSION: &str = "bad_version";
pub(crate) const CODE_BAD_SECRET: &str = "bad_secret";
pub(crate) const CODE_NOT_ALLOWED: &str = "not_allowed";
pub(crate) const CODE_INVALID: &str = "invalid_argument";
pub(crate) const CODE_UNSUPPORTED: &str = "unsupported";
pub(crate) const CODE_SNAPSHOT_FAILED: &str = "snapshot_failed";
pub(crate) const CODE_SNAPSHOT_MISMATCH: &str = "snapshot_mismatch";
pub(crate) const CODE_SNAPSHOT_UNTRUSTED: &str = "snapshot_untrusted";
pub(crate) const CODE_NOT_FOUND: &str = "not_found";
pub(crate) const CODE_CONFLICT: &str = "conflict";
pub(crate) const CODE_FAILED: &str = "failed";

/// Коды завершения процесса помощника. Узел показывает понятную причину, если помощник завершился до приветствия.
pub const EXIT_OK: i32 = 0;
pub const EXIT_WRONG_PEER: i32 = 10;
pub const EXIT_BAD_HELLO: i32 = 11;
pub const EXIT_PROTOCOL: i32 = 12;
pub const EXIT_BAD_HANDOFF: i32 = 20;
pub const EXIT_NOT_ELEVATED: i32 = 21;
pub const EXIT_PIPE: i32 = 22;
pub const EXIT_NO_CLIENT: i32 = 23;
pub const EXIT_SNAPSHOT_DIR: i32 = 24;
/// Права подтвердила другая учётная запись («через плечо»): помощник работает только от имени пользователя узла.
pub const EXIT_OTHER_ACCOUNT: i32 = 25;
/// dpp.exe или папка над ним доступны на запись без прав администратора.
pub const EXIT_INSTALL_NOT_PROTECTED: i32 = 26;
/// handoff-файл старше [`HANDOFF_MAX_AGE_SECS`]: окно UAC подтверждено слишком поздно.
pub const EXIT_HANDOFF_EXPIRED: i32 = 27;
/// Папку страховки заранее создал не помощник (другая программа или учётная запись), и отложить её в сторону
/// (переименовать в `<имя>.untrusted-<время>`) не удалось: она занята.
pub const EXIT_SNAPSHOT_DIR_BUSY: i32 = 28;
pub const EXIT_UNSUPPORTED: i32 = 30;

/// Начало технической вставки в тексте ошибки: `… [тех.: <подробности>]`. Пользователю показывается текст без неё
/// ([`split_technical`]), подробности — в поле `details` и журналах.
const TECH_OPEN: &str = " [тех.: ";

/// Техническая вставка для текста ошибки (код Windows, код выхода и т. п.).
pub(crate) fn tech(detail: impl std::fmt::Display) -> String {
    format!("{TECH_OPEN}{detail}]")
}

/// Делит текст ошибки на спокойный текст для пользователя и технические подробности: вставки [`tech`] и прежний вид
/// `(os error N)` уходят в подробности.
pub(crate) fn split_technical(text: &str) -> (String, Option<String>) {
    let mut calm = String::with_capacity(text.len());
    let mut details: Vec<String> = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(TECH_OPEN) {
        calm.push_str(&rest[..start]);
        let after = &rest[start + TECH_OPEN.len()..];
        match after.find(']') {
            Some(end) => {
                details.push(after[..end].to_string());
                rest = &after[end + 1..];
            }
            None => {
                details.push(after.to_string());
                rest = "";
            }
        }
    }
    calm.push_str(rest);
    while let Some(start) = calm.find(" (os error ") {
        let Some(len) = calm[start..].find(')') else {
            break;
        };
        details.push(calm[start + 2..start + len].to_string());
        calm.replace_range(start..start + len + 1, "");
    }
    let calm = calm.trim().to_string();
    (calm, (!details.is_empty()).then(|| details.join("; ")))
}

/// Текст для пользователя без технических вставок.
pub(crate) fn calm_text(text: &str) -> String {
    split_technical(text).0
}

pub(crate) fn exit_reason(code: u32) -> String {
    match code as i32 {
        EXIT_OK => "помощник завершился".to_string(),
        EXIT_WRONG_PEER => "к каналу помощника подключился не процесс узла, помощник завершился".to_string(),
        EXIT_BAD_HELLO => "приветствие не прошло проверку, помощник завершился".to_string(),
        EXIT_PROTOCOL => "нарушение протокола канала, помощник завершился".to_string(),
        EXIT_BAD_HANDOFF => "файл передачи настроек повреждён или подменён".to_string(),
        EXIT_NOT_ELEVATED => "помощник запущен без прав администратора".to_string(),
        EXIT_PIPE => "не удалось открыть канал (имя занято другим процессом?)".to_string(),
        EXIT_NO_CLIENT => "узел не подключился к помощнику вовремя".to_string(),
        EXIT_SNAPSHOT_DIR => format!("папка страховки помощника ({SNAPSHOT_DIR_SHOWN}) недоступна"),
        EXIT_OTHER_ACCOUNT => "права администратора подтвердила другая учётная запись".to_string(),
        EXIT_INSTALL_NOT_PROTECTED => "программа лежит в папке, куда можно писать без прав администратора".to_string(),
        EXIT_HANDOFF_EXPIRED => "окно UAC подтверждено слишком поздно".to_string(),
        EXIT_SNAPSHOT_DIR_BUSY => format!(
            "папку страховки помощника ({SNAPSHOT_DIR_SHOWN}) заранее создала другая программа или учётная запись, и сейчас \
             она занята, поэтому помощник не смог отложить её в сторону и создать свою. Закройте программы, которые могут \
             её использовать, или перезагрузите компьютер и запустите помощника ещё раз"
        ),
        EXIT_UNSUPPORTED => "помощник есть только в Windows".to_string(),
        other => format!("помощник неожиданно завершился{}", tech(format!("код выхода {other}"))),
    }
}

const NOT_WINDOWS_RU: &str = "Помощник администратора есть только в Windows.";
const NOT_WINDOWS_EN: &str = "The administrator helper is available on Windows only.";
const ELEVATED_RU: &str = "DPP уже запущен с правами администратора: помощник не нужен.";
const ELEVATED_EN: &str = "DPP already runs as administrator: the helper is not needed.";
const CANCELLED_RU: &str =
    "Запрос прав администратора отклонён. Изменения, которым нужны права, не применяются.";
const CANCELLED_EN: &str = "The administrator request was declined. Changes that need administrator rights are not applied.";
const STARTING_RU: &str = "Помощник уже запускается: ответьте в окне UAC.";
const STARTING_EN: &str = "The helper is already starting: answer the UAC prompt.";
const INSTALL_NOT_PROTECTED_RU: &str = "Права администратора доступны, когда программа установлена для всех пользователей в Program Files. Сейчас она установлена только для вас, поэтому запуск помощника отключён ради безопасности. Установите программу для всех пользователей, и помощник станет доступен.";
const INSTALL_NOT_PROTECTED_EN: &str = "Administrator rights are available when the program is installed for all users in Program Files. Right now it is installed only for you, so starting the helper is disabled for safety. Install the program for all users and the helper becomes available.";
const OTHER_ACCOUNT_RU: &str = "Окно UAC подтвердила другая учётная запись. Помощник работает только от имени того пользователя, под которым запущен DPP, поэтому он не запущен. Чтобы применить такие изменения, войдите в Windows под учётной записью администратора и запустите DPP в ней.";
const OTHER_ACCOUNT_EN: &str = "The UAC prompt was confirmed by another account. The helper runs only as the user who runs DPP, so it was not started. To apply such changes, sign in to Windows with an administrator account and run DPP there.";
const UAC_TIMEOUT_RU: &str = "Окно UAC не подтверждено за 2 минуты, помощник не запущен. Запустите его ещё раз и ответьте в окне.";
const UAC_TIMEOUT_EN: &str = "The UAC prompt was not answered within 2 minutes, so the helper was not started. Start it again and answer the prompt.";
const UNAVAILABLE_EN: &str = "The administrator helper is not available here.";
const FAILED_EN: &str =
    "The administrator helper did not start (the details are in the Russian message).";
const TAMPERED_RU: &str = "Запись журнала или снимок страховки изменены после применения: откат по ним не выполнен. Верните настройку вручную (файл .reg из снимка).";
const TAMPERED_EN: &str = "The journal entry or the insurance snapshot was changed after the tweak was applied: the rollback was not performed. Restore the setting manually (the .reg file from the snapshot).";
const CONFLICT_RU: &str =
    "Значение изменила другая программа после применения: откат не перезаписывает чужое изменение.";
const CONFLICT_EN: &str = "Another program changed the value after the tweak was applied: the rollback does not overwrite someone else's change.";
pub(crate) const NOT_ALLOWED_EN: &str = "The administrator helper did not make this change: it changes only the settings from its built-in list, within their allowed values. Nothing was changed.";
const HKCU_NOT_ALLOWED_RU: &str = "Настройки пользователя (HKCU) помощник не меняет: их меняет сам DPP, права администратора для них не нужны.";
const TARGET_NOT_ALLOWED_RU: &str = "Помощник администратора меняет только настройки из своего списка (твики «Мой ПК»), эту — нет. Ничего не изменено.";
const DATA_NOT_ALLOWED_RU: &str = "Такое значение помощник не записывает: для этой настройки допустимы только значения из его списка. Ничего не изменено.";
const SERVICE_NOT_ALLOWED_RU: &str = "Помощник администратора управляет только службами из своего списка, этой — нет. Ничего не изменено.";

// ---------------------------------------------------------------------------
// Канал и кадры

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum IoFail {
    Timeout,
    Closed,
    Other(String),
}

impl std::fmt::Display for IoFail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IoFail::Timeout => write!(f, "нет ответа вовремя"),
            IoFail::Closed => write!(f, "канал закрыт"),
            IoFail::Other(e) => write!(f, "{e}"),
        }
    }
}

/// Двусторонний байтовый канал со сроками. Настоящий — именованный канал Windows (`win::PipeConn`), в тестах — пара
/// каналов в памяти.
pub(crate) trait Conn: Send {
    /// Заполняет `buf` целиком до срока.
    fn read_exact_until(&mut self, buf: &mut [u8], deadline: Instant) -> Result<(), IoFail>;
    fn write_all_until(&mut self, buf: &[u8], deadline: Instant) -> Result<(), IoFail>;
}

/// Кто подключился к каналу: PID (`GetNamedPipeClientProcessId`), время создания этого процесса и SID пользователя
/// его токена.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PeerInfo {
    pub pid: u32,
    pub started: u64,
    pub sid: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FrameError {
    /// Ни одного байта до срока (простой).
    Idle,
    Closed,
    /// Кадр начат, но не дошёл целиком за [`FRAME_TIMEOUT`].
    Stalled,
    TooLarge(usize),
    Empty,
    Io(String),
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FrameError::Idle => write!(f, "нет сообщения вовремя"),
            FrameError::Closed => write!(f, "канал закрыт"),
            FrameError::Stalled => write!(f, "сообщение пришло не целиком"),
            FrameError::TooLarge(n) => write!(f, "сообщение {n} байт больше предела {MAX_FRAME}"),
            FrameError::Empty => write!(f, "пустое сообщение"),
            FrameError::Io(e) => write!(f, "{e}"),
        }
    }
}

/// Кадр: длина `u32` little-endian и тело (JSON). Первый байт ждётся до `first_deadline`, остальное — не дольше
/// `frame_timeout`.
pub(crate) fn read_frame(
    conn: &mut dyn Conn,
    first_deadline: Instant,
    frame_timeout: Duration,
) -> Result<Vec<u8>, FrameError> {
    let mut head = [0u8; 4];
    match conn.read_exact_until(&mut head[..1], first_deadline) {
        Ok(()) => {}
        Err(IoFail::Timeout) => return Err(FrameError::Idle),
        Err(IoFail::Closed) => return Err(FrameError::Closed),
        Err(IoFail::Other(e)) => return Err(FrameError::Io(e)),
    }
    let deadline = Instant::now() + frame_timeout;
    let map = |e: IoFail| match e {
        IoFail::Timeout => FrameError::Stalled,
        IoFail::Closed => FrameError::Closed,
        IoFail::Other(e) => FrameError::Io(e),
    };
    conn.read_exact_until(&mut head[1..], deadline)
        .map_err(map)?;
    let len = u32::from_le_bytes(head) as usize;
    if len == 0 {
        return Err(FrameError::Empty);
    }
    if len > MAX_FRAME {
        return Err(FrameError::TooLarge(len));
    }
    let mut body = vec![0u8; len];
    conn.read_exact_until(&mut body, deadline).map_err(map)?;
    Ok(body)
}

pub(crate) fn write_frame(
    conn: &mut dyn Conn,
    body: &[u8],
    deadline: Instant,
) -> Result<(), IoFail> {
    if body.is_empty() || body.len() > MAX_FRAME {
        return Err(IoFail::Other(format!(
            "сообщение {} байт вне допустимого размера",
            body.len()
        )));
    }
    let mut frame = Vec::with_capacity(body.len() + 4);
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(body);
    conn.write_all_until(&frame, deadline)
}

// ---------------------------------------------------------------------------
// Конверт сообщений

pub(crate) struct Request {
    pub id: u64,
    pub op: String,
    pub args: Map<String, Value>,
}

#[derive(Debug)]
pub(crate) struct Reject {
    pub id: Option<u64>,
    pub code: &'static str,
    pub message: String,
}

/// Запрос: ровно `{"v":1,"id":<u64>,"op":"<a-z_>","args":{…}}`. Лишние поля, другой тип, другая версия — отказ.
pub(crate) fn parse_request(body: &[u8]) -> Result<Request, Reject> {
    let garbage = |id: Option<u64>, m: &str| Reject {
        id,
        code: CODE_BAD_FRAME,
        message: m.to_string(),
    };
    let value: Value = serde_json::from_slice(body)
        .map_err(|_| garbage(None, "сообщение не разобрано (ожидался JSON)"))?;
    let Value::Object(mut obj) = value else {
        return Err(garbage(None, "сообщение должно быть объектом JSON"));
    };
    let id = obj.get("id").and_then(Value::as_u64);
    let fields = ["v", "id", "op", "args"];
    if !fields.iter().all(|k| obj.contains_key(*k))
        || obj.keys().any(|k| !fields.contains(&k.as_str()))
    {
        return Err(garbage(id, "конверт: ровно поля v, id, op, args"));
    }
    if obj.get("v").and_then(Value::as_u64) != Some(PROTOCOL_VERSION) {
        return Err(Reject {
            id,
            code: CODE_BAD_VERSION,
            message: format!("версия протокола не поддерживается (нужна {PROTOCOL_VERSION})"),
        });
    }
    let id = id.ok_or_else(|| garbage(None, "id — целое неотрицательное число"))?;
    let op = match obj.get("op").and_then(Value::as_str) {
        Some(op)
            if (1..=40).contains(&op.len())
                && op.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') =>
        {
            op.to_string()
        }
        _ => return Err(garbage(Some(id), "op — имя операции строчной латиницей")),
    };
    let args = match obj.remove("args") {
        Some(Value::Object(m)) => m,
        _ => return Err(garbage(Some(id), "args — объект")),
    };
    Ok(Request { id, op, args })
}

fn response_ok(id: u64, result: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({"v": PROTOCOL_VERSION, "id": id, "ok": true, "result": result}))
        .unwrap_or_default()
}

fn response_err(id: Option<u64>, code: &str, message: &str) -> Vec<u8> {
    serde_json::to_vec(
        &json!({"v": PROTOCOL_VERSION, "id": id, "ok": false, "code": code, "error": message}),
    )
    .unwrap_or_default()
}

/// Ответ помощника: `Ok(Ok(result))`, `Ok(Err((code, message)))` или `Err` — ответ не по протоколу.
pub(crate) fn parse_response(
    body: &[u8],
    expect_id: u64,
) -> Result<Result<Value, (String, String)>, String> {
    let value: Value =
        serde_json::from_slice(body).map_err(|_| "ответ помощника не разобран".to_string())?;
    let Value::Object(mut obj) = value else {
        return Err("ответ помощника не объект".to_string());
    };
    if obj.get("v").and_then(Value::as_u64) != Some(PROTOCOL_VERSION) {
        return Err("версия протокола помощника не совпадает".to_string());
    }
    if obj.get("id").and_then(Value::as_u64) != Some(expect_id) {
        return Err("ответ помощника не на этот запрос".to_string());
    }
    match obj.get("ok").and_then(Value::as_bool) {
        Some(true) if obj.len() == 4 => {
            Ok(Ok(obj.remove("result").ok_or("в ответе нет result")?))
        }
        Some(false) if obj.len() == 5 => {
            let code = obj
                .get("code")
                .and_then(Value::as_str)
                .ok_or("в ответе нет code")?
                .to_string();
            let message = obj
                .get("error")
                .and_then(Value::as_str)
                .ok_or("в ответе нет error")?
                .to_string();
            Ok(Err((code, message)))
        }
        _ => Err("ответ помощника не по протоколу".to_string()),
    }
}

fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok())
        .collect()
}

fn lower_hex_ok(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn proof_message(nonce: &[u8], session: &str) -> Vec<u8> {
    let mut msg = Vec::with_capacity(PROOF_LABEL.len() + nonce.len() + session.len() + 2);
    msg.extend_from_slice(PROOF_LABEL);
    msg.push(0);
    msg.extend_from_slice(nonce);
    msg.push(0);
    msg.extend_from_slice(session.as_bytes());
    msg
}

/// Доказательство помощника: HMAC-SHA256 секретом по одноразовому числу узла и имени сеанса.
fn hello_proof(secret: &[u8], nonce: &[u8], session: &str) -> Vec<u8> {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret);
    ring::hmac::sign(&key, &proof_message(nonce, session))
        .as_ref()
        .to_vec()
}

// ---------------------------------------------------------------------------
// Проверки параметров (внутри помощника, независимо от узла)

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OpError {
    pub code: &'static str,
    pub message: String,
}

impl OpError {
    pub(crate) fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
    pub(crate) fn protected() -> Self {
        Self::new(PROTECTED_TARGET_CODE, PROTECTED_TARGET_RU)
    }
    pub(crate) fn invalid(m: impl Into<String>) -> Self {
        Self::new(CODE_INVALID, m)
    }
    pub(crate) fn failed(m: impl Into<String>) -> Self {
        Self::new(CODE_FAILED, m)
    }
    pub(crate) fn snapshot(m: impl Into<String>) -> Self {
        Self::new(CODE_SNAPSHOT_FAILED, m)
    }
    pub(crate) fn not_allowed(m: impl Into<String>) -> Self {
        Self::new(CODE_NOT_ALLOWED, m)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Hive {
    Hklm,
    /// Только для тестов: подмена системы узла в памяти и проверка WinAPI на временном разделе
    /// `HKCU\Software\dpp-test-…` (`win::tests`). В рабочей сборке помощник HKCU не открывает вовсе.
    #[cfg(test)]
    Hkcu,
}

impl Hive {
    pub(crate) fn tag(self) -> &'static str {
        match self {
            Hive::Hklm => "HKLM",
            #[cfg(test)]
            Hive::Hkcu => "HKCU",
        }
    }
    pub(crate) fn long(self) -> &'static str {
        match self {
            Hive::Hklm => "HKEY_LOCAL_MACHINE",
            #[cfg(test)]
            Hive::Hkcu => "HKEY_CURRENT_USER",
        }
    }
}

/// Куст из запроса: только `HKLM`, буквально. `HKCU` — `not_allowed` (настройки пользователя меняет сам узел, а у
/// повышенного процесса «через плечо» это был бы другой пользователь), прочее — ошибка параметров.
pub(crate) fn parse_hive(s: &str) -> Result<Hive, OpError> {
    match s {
        "HKLM" => Ok(Hive::Hklm),
        "HKCU" => Err(OpError::not_allowed(HKCU_NOT_ALLOWED_RU)),
        _ => Err(OpError::invalid("куст — HKLM")),
    }
}

/// Верхние разделы, в которые помощник вообще пишет; остальное (SAM, SECURITY, BCD, HARDWARE) закрыто.
const HKLM_ROOTS: &[&str] = &["software", "system"];

fn path_component_bad(c: &str) -> bool {
    c.is_empty()
        || c.trim() != c
        || c.chars().all(|ch| ch == '.')
        || c.chars().any(|ch| {
            ch.is_control() || matches!(ch, '/' | '*' | '?' | '"' | '<' | '>' | '|' | ':')
        })
        || suspicious_name(c)
}

/// Строгий синтаксис пути раздела: части через один `\`, без пустых частей, `.`/`..`, `/`, префиксов, повтора куста,
/// `Wow6432Node`, `ControlSetNNN`, управляющих символов и «двойников» ASCII; первая часть — из короткого списка.
/// Подозрительное — `protected_target` (как в блоке 4: что нельзя однозначно разобрать, то защищено).
pub(crate) fn check_key_path(hive: Hive, path: &str) -> Result<(), OpError> {
    if path.is_empty() || path.chars().count() > MAX_PATH_CHARS {
        return Err(OpError::invalid(
            "путь раздела пустой или длиннее 512 символов",
        ));
    }
    let comps: Vec<&str> = path.split('\\').collect();
    for (i, c) in comps.iter().enumerate() {
        if c.chars().count() > MAX_COMPONENT_CHARS {
            return Err(OpError::invalid("имя раздела длиннее 255 символов"));
        }
        if path_component_bad(c) {
            return Err(OpError::protected());
        }
        let l = lower(c);
        if is_hive_name(&l) || l == "wow6432node" || l == "wowaa32node" {
            return Err(OpError::protected());
        }
        if hive == Hive::Hklm && i == 1 && lower(comps[0]) == "system" {
            if let Some(d) = l.strip_prefix("controlset") {
                if !d.is_empty() && d.chars().all(|x| x.is_ascii_digit()) {
                    return Err(OpError::protected());
                }
            }
        }
    }
    if hive != Hive::Hklm || !HKLM_ROOTS.contains(&lower(comps[0]).as_str()) {
        return Err(OpError::protected());
    }
    // Вторая линия — тот же разбор, что у deny-list блока 4.
    if super::reg_candidates(hive.tag(), path).is_none() {
        return Err(OpError::protected());
    }
    Ok(())
}

pub(crate) fn check_value_name(name: &str) -> Result<(), OpError> {
    if name.is_empty() {
        return Err(OpError::invalid(
            "значение по умолчанию (без имени) помощник не меняет",
        ));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(OpError::invalid("имя значения длиннее 255 символов"));
    }
    if name.trim() != name || name.chars().any(char::is_control) || suspicious_name(name) {
        return Err(OpError::protected());
    }
    Ok(())
}

/// Имя службы (имя раздела, не отображаемое имя): латиница, цифры, `_`, `-`, `.`; не из защищённого списка.
pub(crate) fn check_service_name(name: &str) -> Result<(), OpError> {
    if name.is_empty()
        || name.len() > 80
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err(OpError::invalid(
            "имя службы: только латинские буквы, цифры, «_», «-», «.»",
        ));
    }
    if service_protected(name)
        || registry_target_protected(
            "HKLM",
            &format!(r"SYSTEM\CurrentControlSet\Services\{name}"),
            None,
        )
    {
        return Err(OpError::protected());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Allow-list помощника: всё, что он вообще может изменить (вшито в exe)

/// Значение реестра, которое помощник может менять: точный раздел HKLM и имя (без учёта регистра букв ASCII, после
/// строгой проверки синтаксиса), тип DWORD и допустимые данные.
pub(crate) struct AllowedValue {
    pub path: &'static str,
    pub name: &'static str,
    /// Данные DWORD, которые помощник записывает (применение и откат).
    pub dwords: &'static [u32],
    /// Можно ли удалить значение (откат к «значения не было»: политика возвращается к поведению по умолчанию).
    pub delete: bool,
}

impl AllowedValue {
    /// Допустимо ли такое состояние значения: `None` — значения нет.
    pub(crate) fn permits(&self, value: Option<&RegValue>) -> bool {
        match value {
            None => self.delete,
            Some(v) => {
                v.kind == RegKind::Dword
                    && v.data
                        .parse::<u32>()
                        .is_ok_and(|d| self.dwords.contains(&d))
            }
        }
    }
}

pub(crate) struct HelperAllow {
    pub values: &'static [AllowedValue],
    /// Имена служб (имя раздела службы).
    pub services: &'static [&'static str],
    pub hibernation: bool,
}

/// Allow-list помощника — ровно цели каталога «Мой ПК», которым нужны права администратора:
/// - `disable_telemetry_policy`: `AllowTelemetry` (0–3 — все уровни политики DataCollection);
/// - `disable_delivery_optimization`: `DODownloadMode` (0, 1, 2, 3, 99, 100 — все режимы политики);
/// - `disable_cortana_policy`: `AllowCortana` (0, 1);
/// - `disable_diagtrack`: служба DiagTrack (тип запуска и запуск/остановка);
/// - `disable_hibernation`: `powercfg /h on|off`.
///
/// Как расширять (блок 8 и дальше): добавить запись сюда вместе с твиком каталога; данные — только те, что твик
/// пишет, и те, к которым возможен откат (прежние значения, которые помощник должен уметь вернуть). Цель не должна
/// попадать в deny-list блока 4 (это проверяет тест `allow_list_matches_the_catalog_and_avoids_the_deny_list`).
/// Строковые значения, HKCU и «значения, которые можно только вернуть, но не записать» (например, ослабление защиты
/// обратно после усиления) сюда не добавляются без нового решения: для последних нужен отдельный вид правила и журнал
/// использованных снимков, чтобы старый снимок нельзя было применить повторно.
pub(crate) const HELPER_ALLOW: HelperAllow = HelperAllow {
    values: &[
        AllowedValue {
            path: r"SOFTWARE\Policies\Microsoft\Windows\DataCollection",
            name: "AllowTelemetry",
            dwords: &[0, 1, 2, 3],
            delete: true,
        },
        AllowedValue {
            path: r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization",
            name: "DODownloadMode",
            dwords: &[0, 1, 2, 3, 99, 100],
            delete: true,
        },
        AllowedValue {
            path: r"SOFTWARE\Policies\Microsoft\Windows\Windows Search",
            name: "AllowCortana",
            dwords: &[0, 1],
            delete: true,
        },
    ],
    services: &["DiagTrack"],
    hibernation: true,
};

impl HelperAllow {
    pub(crate) fn value(
        &self,
        hive: Hive,
        path: &str,
        name: &str,
    ) -> Option<&'static AllowedValue> {
        if hive != Hive::Hklm {
            return None;
        }
        self.values
            .iter()
            .find(|v| v.path.eq_ignore_ascii_case(path) && v.name.eq_ignore_ascii_case(name))
    }

    /// Выгрузка ветки — только разделы значений из списка.
    pub(crate) fn export_ok(&self, hive: Hive, path: &str) -> bool {
        hive == Hive::Hklm
            && self
                .values
                .iter()
                .any(|v| v.path.eq_ignore_ascii_case(path))
    }

    pub(crate) fn service_ok(&self, name: &str) -> bool {
        self.services.iter().any(|s| s.eq_ignore_ascii_case(name))
    }
}

/// Выполнит ли помощник этот твик (узел проверяет заранее, помощник — ещё раз у себя).
pub(crate) fn helper_allows(tweak: &Tweak) -> bool {
    match &tweak.kind {
        TweakKind::Registry {
            hive,
            path,
            name,
            kind,
            on,
        } => {
            hive.eq_ignore_ascii_case("HKLM")
                && HELPER_ALLOW
                    .value(Hive::Hklm, path, name)
                    .is_some_and(|a| a.permits(Some(&RegValue::new(*kind, *on))))
        }
        TweakKind::Service { name } => HELPER_ALLOW.service_ok(name),
        TweakKind::Hibernation => HELPER_ALLOW.hibernation,
    }
}

/// Имя сеанса помощника: `h<секунды>-<8 hex>`.
pub(crate) fn session_name_ok(s: &str) -> bool {
    let Some(rest) = s.strip_prefix('h') else {
        return false;
    };
    let Some((secs, tag)) = rest.split_once('-') else {
        return false;
    };
    (1..=12).contains(&secs.len())
        && secs.bytes().all(|b| b.is_ascii_digit())
        && lower_hex_ok(tag, 8)
}

pub(crate) fn new_session_name(now: i64) -> String {
    format!(
        "h{}-{}",
        now.max(0),
        crate::crypto::hex(&crate::crypto::random_bytes(4))
    )
}

/// Операции, перед которыми пишется снимок (имя снимка — `<номер>-<операция>.json`).
const SNAPSHOT_OPS: &[&str] = &[
    "registry_set_dword",
    "registry_set_string",
    "registry_delete_value",
    "service_set_start",
    "service_start",
    "service_stop",
    "hibernation_set",
    "firewall_lan",
    "firewall_external",
    "restore_snapshot",
];

const SNAPSHOT_SEQ_WIDTH: usize = 4;

/// Состояние правил брандмауэра для своей сети в снимке: оба правила (TCP и UDP) на месте.
const FIREWALL_LAN_ON: &str = "firewall:lan:on";

fn check_firewall_port(port: u16) -> Result<(), OpError> {
    if port == 0 {
        Err(OpError::invalid("порт 0 недопустим"))
    } else {
        Ok(())
    }
}

pub(crate) fn snapshot_rel(session: &str, seq: u32, op: &str) -> String {
    format!("{session}/{seq:0w$}-{op}.json", w = SNAPSHOT_SEQ_WIDTH)
}

pub(crate) fn export_rel(session: &str, seq: u32) -> String {
    format!("{session}/{seq:0w$}-export.reg", w = SNAPSHOT_SEQ_WIDTH)
}

/// Номер в имени файла — только каноническая запись с ведущими нулями (та, что пишут [`snapshot_rel`]/[`export_rel`]) и
/// не больше [`MAX_SEQ`]: ровно четыре цифры, без знака и лишних нулей.
fn parse_seq(seq: &str) -> Option<u32> {
    let n: u32 = seq.parse().ok()?;
    (n <= MAX_SEQ && format!("{n:0w$}", w = SNAPSHOT_SEQ_WIDTH) == seq).then_some(n)
}

/// `<сеанс>/<номер>-<операция>.json` → (сеанс, номер, операция). Всё прочее (`..`, `\`, другие имена) — `None`.
pub(crate) fn parse_snapshot_rel(rel: &str) -> Option<(&str, u32, &'static str)> {
    let (session, file) = rel.split_once('/')?;
    if !session_name_ok(session) {
        return None;
    }
    let stem = file.strip_suffix(".json")?;
    let (seq, op) = stem.split_once('-')?;
    let seq = parse_seq(seq)?;
    let op = SNAPSHOT_OPS.iter().copied().find(|o| *o == op)?;
    Some((session, seq, op))
}

/// Файлы, которые хранилище страховки создаёт и читает: снимки, выгрузки веток, журнал сеанса.
pub(crate) fn store_rel_ok(rel: &str) -> bool {
    if parse_snapshot_rel(rel).is_some() {
        return true;
    }
    let Some((session, file)) = rel.split_once('/') else {
        return false;
    };
    session_name_ok(session)
        && (file == "journal.jsonl"
            || file
                .strip_suffix("-export.reg")
                .and_then(parse_seq)
                .is_some())
}

// ---------------------------------------------------------------------------
// handoff: что узел передаёт помощнику при запуске

/// Содержимое handoff-файла. Секрет не попадает в командную строку (её видят другие процессы того же пользователя):
/// узел пишет файл с ACL «пользователь, SYSTEM, Администраторы» и меткой Medium без чтения снизу и держит его
/// открытым (без разделения записи и удаления, с удалением при закрытии) до подключения помощника; помощник файл
/// только читает и ничего не удаляет. Наследуемый дескриптор и stdin через UAC не проходят: процесс создаёт служба
/// AppInfo, а `ShellExecuteEx` не перенаправляет потоки. Сроки сеанса здесь не передаются: это константы кода.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Handoff {
    pub v: u64,
    pub pipe: String,
    pub secret: String,
    pub node_pid: u32,
    /// Время создания процесса узла (FILETIME, интервалы по 100 нс): PID после завершения узла может достаться
    /// другому процессу, время создания — нет.
    pub node_started: u64,
    pub user_sid: String,
    pub created_at: i64,
}

pub(crate) fn pipe_name_ok(name: &str) -> bool {
    name.strip_prefix(r"\\.\pipe\dpp-syshelp-")
        .is_some_and(|t| lower_hex_ok(t, 32))
}

/// Текстовый SID: `S-1-…`, только цифры и дефисы.
pub(crate) fn sid_text_ok(sid: &str) -> bool {
    let Some(rest) = sid.strip_prefix("S-1-") else {
        return false;
    };
    sid.len() <= 184
        && rest
            .split('-')
            .all(|p| !p.is_empty() && p.len() <= 10 && p.bytes().all(|b| b.is_ascii_digit()))
}

impl Handoff {
    /// Проверяет все поля; возвращает секрет (32 байта). Ошибка — (код завершения помощника, причина): устаревший
    /// файл (окно UAC подтверждено слишком поздно) — отдельный код, не «файл повреждён».
    pub(crate) fn validate(&self, now: i64) -> Result<Vec<u8>, (i32, String)> {
        let bad = |m: &str| (EXIT_BAD_HANDOFF, m.to_string());
        if self.v != PROTOCOL_VERSION {
            return Err(bad("версия handoff не совпадает"));
        }
        if !pipe_name_ok(&self.pipe) {
            return Err(bad("имя канала не по образцу"));
        }
        if self.node_pid == 0 || self.node_started == 0 {
            return Err(bad("нет PID или времени запуска узла"));
        }
        if !sid_text_ok(&self.user_sid) {
            return Err(bad("SID пользователя не по образцу"));
        }
        if self.created_at - now > HANDOFF_CLOCK_SKEW_SECS {
            return Err(bad("handoff-файл из будущего"));
        }
        if now - self.created_at > HANDOFF_MAX_AGE_SECS {
            return Err((
                EXIT_HANDOFF_EXPIRED,
                "handoff-файл устарел: окно UAC подтверждено слишком поздно".to_string(),
            ));
        }
        let secret =
            crate::crypto::b64url_decode(&self.secret).map_err(|_| bad("секрет не разобран"))?;
        if secret.len() != 32 {
            return Err(bad("секрет не 32 байта"));
        }
        Ok(secret)
    }
}

/// Путь handoff-файла: абсолютный, на локальном диске (`C:\…` или `\\?\C:\…`), `…\syshelp\helper-<32 hex>.json`, без
/// `.` и `..`. Сам файл помощник ещё сверяет по настоящему пути (`win::read_handoff`).
pub(crate) fn check_handoff_path(path: &Path) -> Result<(), String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("у handoff-файла нет имени")?;
    if !handoff_name_ok(name) {
        return Err("имя handoff-файла не по образцу".to_string());
    }
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, Component::CurDir | Component::ParentDir))
    {
        return Err("путь handoff-файла не абсолютный или с . и ..".to_string());
    }
    #[cfg(windows)]
    {
        // Только буква диска (`C:\…` или `\\?\C:\…`): сетевые пути и устройства — нет.
        match path.components().next() {
            Some(Component::Prefix(p))
                if matches!(
                    p.kind(),
                    std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)
                ) => {}
            _ => return Err("handoff-файл не на локальном диске (C:\\…)".to_string()),
        }
    }
    let dir = path.parent().ok_or("у handoff-файла нет папки")?;
    if dir.file_name().and_then(|n| n.to_str()) != Some("syshelp") {
        return Err("handoff-файл не в папке syshelp".to_string());
    }
    Ok(())
}

fn handoff_name_ok(name: &str) -> bool {
    name.strip_prefix("helper-")
        .and_then(|n| n.strip_suffix(".json"))
        .is_some_and(|t| lower_hex_ok(t, 32))
}

/// При старте узла (владелец каталога данных): удаляет оставшиеся handoff-файлы `syshelp\helper-<32 hex>.json` —
/// только обычные файлы с таким именем (не папки и не ссылки). Живой handoff-файл есть только у запускающего узла и
/// удаляется при закрытии его дескриптора, так что здесь это остатки после сбоя. Возвращает число удалённых.
pub fn startup_cleanup(data_dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(data_dir.join("syshelp")) else {
        return 0;
    };
    let mut removed = 0;
    for e in entries.flatten() {
        let name = e.file_name();
        if !name.to_str().is_some_and(handoff_name_ok) {
            continue;
        }
        // symlink_metadata не переходит по ссылкам: ссылка и папка — не «обычный файл».
        let is_plain = std::fs::symlink_metadata(e.path()).is_ok_and(|m| m.file_type().is_file());
        if is_plain && std::fs::remove_file(e.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Проверка, что помощник работает от имени пользователя узла (п. C ревью): повышение «через плечо» (окно UAC
/// подтвердил другой, администратор) даёт процесс другой учётной записи — такой помощник не работает.
pub(crate) fn check_account(own_sid: &str, handoff_sid: &str) -> Result<(), (i32, String)> {
    if own_sid.eq_ignore_ascii_case(handoff_sid) {
        Ok(())
    } else {
        Err((
            EXIT_OTHER_ACCOUNT,
            "права администратора подтвердила другая учётная запись: помощник не работает"
                .to_string(),
        ))
    }
}

// ---------------------------------------------------------------------------
// Защита установки: dpp.exe и папки над ним (проверка узла до окна UAC и самого помощника при старте)

pub(crate) const SID_ADMINS: &str = "S-1-5-32-544";
pub(crate) const SID_SYSTEM: &str = "S-1-5-18";
pub(crate) const SID_TRUSTED_INSTALLER: &str =
    "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AceKind {
    Allow,
    Deny,
    /// Условные, объектные и прочие записи: в проверке — отказ (не разбираем — не доверяем).
    Other,
}

/// Запись DACL в удобном для проверки виде: настоящая — из дескриптора файла (`win::sd_view`), в тестах — подмена.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AceView {
    pub kind: AceKind,
    /// INHERIT_ONLY_ACE: запись только для наследования, к самому объекту не относится.
    pub inherit_only: bool,
    pub mask: u32,
    pub sid: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InstallRole {
    /// Сам dpp.exe.
    Exe,
    /// Папка с dpp.exe: Windows ищет DLL сначала в ней.
    AppDir,
    /// Папки выше, кроме корня диска.
    Ancestor,
    /// Корень диска (`C:\`): его самого не удалить и не переименовать, поэтому право DELETE на нём (так бывает у
    /// «Прошедших проверку» на дополнительных дисках) не опасно; удалять и переименовывать вложенное — опасно.
    Root,
}

const ACCESS_DELETE: u32 = 0x0001_0000;
const ACCESS_WRITE_DAC: u32 = 0x0004_0000;
const ACCESS_WRITE_OWNER: u32 = 0x0008_0000;
const ACCESS_MAXIMUM_ALLOWED: u32 = 0x0200_0000;
const ACCESS_GENERIC_ALL: u32 = 0x1000_0000;
const ACCESS_GENERIC_WRITE: u32 = 0x4000_0000;
/// FILE_WRITE_DATA / FILE_ADD_FILE.
const FILE_ADD_FILE_BIT: u32 = 0x2;
/// FILE_APPEND_DATA / FILE_ADD_SUBDIRECTORY.
const FILE_ADD_SUBDIR_BIT: u32 = 0x4;
const FILE_WRITE_EA_BIT: u32 = 0x10;
const FILE_DELETE_CHILD_BIT: u32 = 0x40;
const FILE_WRITE_ATTRIBUTES_BIT: u32 = 0x100;
const ACCESS_TAKEOVER: u32 = ACCESS_DELETE
    | ACCESS_WRITE_DAC
    | ACCESS_WRITE_OWNER
    | ACCESS_MAXIMUM_ALLOWED
    | ACCESS_GENERIC_ALL;
/// Права записи в папку страховки помощника: у «чужих» (не Администраторы и не SYSTEM) их быть не должно, удаления
/// тоже (папка в ProgramData принадлежит помощнику целиком).
pub(crate) const STORE_FORBIDDEN: u32 = ACCESS_TAKEOVER
    | ACCESS_GENERIC_WRITE
    | FILE_ADD_FILE_BIT
    | FILE_ADD_SUBDIR_BIT
    | FILE_WRITE_EA_BIT
    | FILE_DELETE_CHILD_BIT
    | FILE_WRITE_ATTRIBUTES_BIT;

impl InstallRole {
    /// Права, которых у не-администраторов быть не должно.
    pub(crate) fn forbidden(self) -> u32 {
        match self {
            // Файл: ни записи, ни дописывания, ни атрибутов, ни удаления и переименования, ни смены прав.
            InstallRole::Exe => {
                ACCESS_TAKEOVER
                    | ACCESS_GENERIC_WRITE
                    | FILE_ADD_FILE_BIT
                    | FILE_ADD_SUBDIR_BIT
                    | FILE_WRITE_EA_BIT
                    | FILE_WRITE_ATTRIBUTES_BIT
            }
            // Папка программы: ни новых файлов (DLL, dpp.exe.manifest), ни папок (dpp.exe.local), ни удаления содержимого.
            InstallRole::AppDir => STORE_FORBIDDEN,
            // Папки выше: нельзя переименовать или удалить путь к программе и сменить права; создавать новые папки
            // можно (так у корня диска для «Прошедших проверку»), подменить путь этим нельзя.
            InstallRole::Ancestor => ACCESS_TAKEOVER | FILE_DELETE_CHILD_BIT,
            InstallRole::Root => (ACCESS_TAKEOVER & !ACCESS_DELETE) | FILE_DELETE_CHILD_BIT,
        }
    }
}

fn sid_in(sid: &str, list: &[&str]) -> bool {
    list.iter().any(|s| s.eq_ignore_ascii_case(sid))
}

/// Владелец и DACL «под контролем `trusted`»: владелец из `trusted`, DACL есть (без DACL доступ у всех), ни одна
/// разрешающая запись для других не даёт прав из `forbidden`. Записи «только для наследования» к объекту не
/// относятся; запрещающие не учитываются (проверка строже, чем у Windows); записи других типов — отказ.
pub(crate) fn acl_controlled(
    owner: &str,
    dacl: Option<&[AceView]>,
    forbidden: u32,
    trusted: &[&str],
) -> bool {
    if !sid_in(owner, trusted) {
        return false;
    }
    let Some(aces) = dacl else { return false };
    aces.iter().all(|a| {
        a.inherit_only
            || match a.kind {
                AceKind::Deny => true,
                AceKind::Allow => sid_in(&a.sid, trusted) || a.mask & forbidden == 0,
                AceKind::Other => false,
            }
    })
}

/// Защищён ли объект установки от подмены без прав администратора (Администраторы, SYSTEM, TrustedInstaller).
pub(crate) fn install_object_protected(
    owner: &str,
    dacl: Option<&[AceView]>,
    role: InstallRole,
) -> bool {
    acl_controlled(
        owner,
        dacl,
        role.forbidden(),
        &[SID_ADMINS, SID_SYSTEM, SID_TRUSTED_INSTALLER],
    )
}

/// Файл в папке программы, который загрузчик Windows может использовать при запуске повышенного процесса: библиотеки
/// (`*.dll`), манифест (`*.manifest`) и перенаправление DLL (`*.local`).
pub(crate) fn is_loader_file_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".dll", ".manifest", ".local"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

/// Создан ли объект страховки помощником с правами: владелец — Администраторы или SYSTEM, писать и удалять могут только
/// они.
pub(crate) fn store_object_trusted(owner: &str, dacl: Option<&[AceView]>) -> bool {
    acl_controlled(owner, dacl, STORE_FORBIDDEN, &[SID_ADMINS, SID_SYSTEM])
}

/// Настоящий путь exe (`\\?\C:\…\dpp.exe`, из GetFinalPathNameByHandle) → путь для запуска (`C:\…\dpp.exe`) и
/// папки над ним с ролями, от папки программы до корня диска. Только локальная буква диска: сетевые пути (UNC) и
/// устройства — отказ.
pub(crate) fn install_chain(
    final_exe: &str,
) -> Result<(String, Vec<(String, InstallRole)>), String> {
    let plain = final_exe.strip_prefix(r"\\?\").unwrap_or(final_exe);
    let b = plain.as_bytes();
    if b.len() < 4 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
        return Err("программа не на локальном диске (C:\\…)".to_string());
    }
    let comps: Vec<&str> = plain[3..].split('\\').collect();
    if comps.len() < 2
        || comps
            .iter()
            .any(|c| c.is_empty() || *c == "." || *c == "..")
    {
        return Err("путь программы не по образцу".to_string());
    }
    let mut chain = Vec::new();
    for depth in (0..comps.len()).rev() {
        let dir = format!("{}{}", &plain[..3], comps[..depth].join("\\"));
        let role = match depth {
            0 => InstallRole::Root,
            d if d + 1 == comps.len() => InstallRole::AppDir,
            _ => InstallRole::Ancestor,
        };
        chain.push((dir, role));
    }
    Ok((plain.to_string(), chain))
}

// ---------------------------------------------------------------------------
// Данные реестра: значения как есть и текст `.reg`

pub(crate) const REG_SZ_T: u32 = 1;
pub(crate) const REG_EXPAND_SZ_T: u32 = 2;
pub(crate) const REG_BINARY_T: u32 = 3;
pub(crate) const REG_DWORD_T: u32 = 4;
pub(crate) const REG_LINK_T: u32 = 6;
pub(crate) const REG_MULTI_SZ_T: u32 = 7;
pub(crate) const REG_QWORD_T: u32 = 11;

fn utf16_of(bytes: &[u8]) -> Result<Vec<u16>, String> {
    if !bytes.len().is_multiple_of(2) {
        return Err("строковое значение нечётной длины".to_string());
    }
    Ok(bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect())
}

/// Значение из реестра (тип и байты) → [`RegValue`]. Неизвестные типы и битые строки — ошибка (не трогаем).
pub(crate) fn raw_to_reg_value(ty: u32, bytes: &[u8]) -> Result<RegValue, String> {
    match ty {
        REG_DWORD_T => {
            let b: [u8; 4] = bytes.try_into().map_err(|_| "DWORD не 4 байта")?;
            Ok(RegValue::dword(u32::from_le_bytes(b)))
        }
        REG_QWORD_T => {
            let b: [u8; 8] = bytes.try_into().map_err(|_| "QWORD не 8 байт")?;
            Ok(RegValue::new(
                RegKind::Qword,
                u64::from_le_bytes(b).to_string(),
            ))
        }
        REG_SZ_T | REG_EXPAND_SZ_T => {
            let mut units = utf16_of(bytes)?;
            while units.last() == Some(&0) {
                units.pop();
            }
            if units.contains(&0) {
                return Err("строка со встроенным нулевым символом".to_string());
            }
            let s = String::from_utf16(&units)
                .map_err(|_| "строка с некорректными символами UTF-16")?;
            Ok(RegValue::new(
                if ty == REG_SZ_T {
                    RegKind::Sz
                } else {
                    RegKind::ExpandSz
                },
                s,
            ))
        }
        REG_MULTI_SZ_T => {
            let mut units = utf16_of(bytes)?;
            while units.last() == Some(&0) {
                units.pop();
            }
            let parts: Result<Vec<String>, _> =
                units.split(|u| *u == 0).map(String::from_utf16).collect();
            Ok(RegValue::new(
                RegKind::MultiSz,
                parts
                    .map_err(|_| "строка с некорректными символами UTF-16")?
                    .join("\\0"),
            ))
        }
        REG_BINARY_T => Ok(RegValue::new(
            RegKind::Binary,
            bytes.iter().map(|b| format!("{b:02X}")).collect::<String>(),
        )),
        other => Err(format!("тип значения {other} не поддерживается")),
    }
}

fn wide_z(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// [`RegValue`] → тип и байты для `RegSetValueExW` и `.reg`.
pub(crate) fn reg_value_raw(v: &RegValue) -> Result<(u32, Vec<u8>), String> {
    Ok(match v.kind {
        RegKind::Dword => (
            REG_DWORD_T,
            v.data
                .trim()
                .parse::<u32>()
                .map_err(|_| "DWORD не число")?
                .to_le_bytes()
                .to_vec(),
        ),
        RegKind::Qword => (
            REG_QWORD_T,
            v.data
                .trim()
                .parse::<u64>()
                .map_err(|_| "QWORD не число")?
                .to_le_bytes()
                .to_vec(),
        ),
        RegKind::Sz => (REG_SZ_T, wide_z(&v.data)),
        RegKind::ExpandSz => (REG_EXPAND_SZ_T, wide_z(&v.data)),
        RegKind::MultiSz => {
            let mut b: Vec<u8> = Vec::new();
            for part in v.data.split("\\0") {
                b.extend(wide_z(part));
            }
            b.extend([0, 0]);
            (REG_MULTI_SZ_T, b)
        }
        RegKind::Binary => (
            REG_BINARY_T,
            hex_decode(&v.data).ok_or("двоичное значение не разобрано")?,
        ),
    })
}

fn reg_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// `hex…:` с переносами, как у regedit (строки до ~80 символов, продолжение через `\`).
fn reg_hex_line(prefix: String, bytes: &[u8]) -> String {
    let mut out = prefix;
    let mut col = out.chars().count();
    for (i, b) in bytes.iter().enumerate() {
        out.push_str(&format!("{b:02x}"));
        col += 2;
        if i + 1 < bytes.len() {
            out.push(',');
            col += 1;
            if col > 76 {
                out.push_str("\\\r\n  ");
                col = 2;
            }
        }
    }
    out.push_str("\r\n");
    out
}

/// Строка значения `.reg`: `"имя"="текст"`, `"имя"=dword:…`, `"имя"=hex(N):…`; `None` — `"имя"=-` (удалить).
pub(crate) fn reg_value_line(name: &str, raw: Option<(u32, &[u8])>) -> String {
    let n = if name.is_empty() {
        "@".to_string()
    } else {
        format!("\"{}\"", reg_escape(name))
    };
    let Some((ty, bytes)) = raw else {
        return format!("{n}=-\r\n");
    };
    match ty {
        REG_DWORD_T if bytes.len() == 4 => {
            format!(
                "{n}=dword:{:08x}\r\n",
                u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
            )
        }
        REG_SZ_T => {
            let text = utf16_of(bytes)
                .ok()
                .map(|mut u| {
                    if u.last() == Some(&0) {
                        u.pop();
                    }
                    u
                })
                .filter(|u| !u.contains(&0))
                .and_then(|u| String::from_utf16(&u).ok());
            match text {
                Some(t) if !t.chars().any(char::is_control) => {
                    format!("{n}=\"{}\"\r\n", reg_escape(&t))
                }
                _ => reg_hex_line(format!("{n}=hex(1):"), bytes),
            }
        }
        REG_BINARY_T => reg_hex_line(format!("{n}=hex:"), bytes),
        other => reg_hex_line(format!("{n}=hex({other:x}):"), bytes),
    }
}

pub(crate) const REG_FILE_HEADER: &str = "Windows Registry Editor Version 5.00\r\n";

/// Раздел для выгрузки: полный путь и значения как есть (имя, тип, байты).
pub(crate) type RegSection = (String, Vec<(String, u32, Vec<u8>)>);

/// Текст `.reg` ветки. `notes` — комментарии (`; …`): пропущенные ссылки и разделы без доступа.
pub(crate) fn reg_export_text(sections: &[RegSection], notes: &[String]) -> String {
    let mut s = String::from(REG_FILE_HEADER);
    for (key, values) in sections {
        s.push_str(&format!("\r\n[{key}]\r\n"));
        for (name, ty, bytes) in values {
            s.push_str(&reg_value_line(name, Some((*ty, bytes))));
        }
    }
    for note in notes {
        s.push_str(&format!("\r\n; {}", note.replace(['\r', '\n'], " ")));
    }
    s.push_str("\r\n");
    s
}

/// `.reg` одного значения (прежнее состояние в снимке): импорт двойным щелчком возвращает его вручную.
pub(crate) fn reg_fragment(hive: Hive, path: &str, name: &str, value: Option<&RegValue>) -> String {
    let raw = value.and_then(|v| reg_value_raw(v).ok());
    let mut s = String::from(REG_FILE_HEADER);
    s.push_str(&format!("\r\n[{}\\{}]\r\n", hive.long(), path));
    s.push_str(&reg_value_line(
        name,
        raw.as_ref().map(|(t, b)| (*t, b.as_slice())),
    ));
    s.push_str("\r\n");
    s
}

/// Файл `.reg` как у regedit: UTF-16LE с BOM.
pub(crate) fn utf16le_bom(text: &str) -> Vec<u8> {
    let mut out = vec![0xFF, 0xFE];
    out.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    out
}

fn enc(v: &Option<RegValue>) -> Option<String> {
    v.as_ref().map(RegValue::encode)
}

fn show(v: &Option<RegValue>) -> String {
    v.as_ref()
        .map(RegValue::display)
        .unwrap_or_else(|| "нет значения".to_string())
}

// ---------------------------------------------------------------------------
// Система и хранилище страховки (подменяются в тестах)

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ServiceState {
    pub start: ServiceStart,
    pub running: bool,
    /// Драйвер ядра или файловой системы: такие помощник не меняет.
    pub driver: bool,
}

/// Действия с системой внутри помощника. Настоящая — `win::WinBackend` (WinAPI), в тестах — подмена в памяти.
pub(crate) trait Backend: Send + Sync {
    /// `Ok(None)` — значения (или раздела) нет.
    fn read_value(&self, hive: Hive, path: &str, name: &str) -> Result<Option<RegValue>, String>;
    /// Создаёт недостающие разделы.
    fn write_value(
        &self,
        hive: Hive,
        path: &str,
        name: &str,
        value: &RegValue,
    ) -> Result<(), String>;
    /// Нет значения — не ошибка.
    fn delete_value(&self, hive: Hive, path: &str, name: &str) -> Result<(), String>;
    /// Текст `.reg` ветки или `None`, если раздела нет.
    fn export_branch(&self, hive: Hive, path: &str) -> Result<Option<String>, String>;
    fn service_query(&self, name: &str) -> Result<ServiceState, String>;
    fn service_set_start(&self, name: &str, start: ServiceStart) -> Result<(), String>;
    fn service_start(&self, name: &str) -> Result<(), String>;
    fn service_stop(&self, name: &str) -> Result<(), String>;
    fn hibernate_enabled(&self) -> Result<bool, String>;
    fn set_hibernation(&self, on: bool) -> Result<(), String>;
    /// Путь самого помощника (он же узел): им ограничиваются правила брандмауэра.
    fn self_exe(&self) -> Result<String, String>;
    /// Создаёт правило брандмауэра; прежнее с тем же именем заменяется.
    fn firewall_set(&self, rule: &FirewallRule) -> Result<(), String>;
    /// Есть ли правило брандмауэра с таким именем.
    fn firewall_exists(&self, name: &str) -> Result<bool, String>;
    /// Удаляет правило брандмауэра с таким именем; правила нет — не ошибка.
    fn firewall_remove(&self, name: &str) -> Result<(), String>;
}

/// Протокол правила брандмауэра Windows, которое создаёт помощник.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FirewallProtocol {
    Tcp,
    Udp,
}

/// Откуда правило пускает входящие: только своя подсеть или любой адрес (в том числе интернет).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FirewallRemote {
    LocalSubnet,
    Any,
}

/// Профили сети, в которых действует правило.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FirewallProfiles {
    PrivateDomain,
    All,
}

/// Входящее правило брандмауэра. Имя, протокол, порт, охват и профили собирает сам помощник по номерам портов
/// (строк из запроса в правило не попадает, кроме пути программы — это путь самого помощника).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FirewallRule {
    pub name: String,
    pub protocol: FirewallProtocol,
    pub port: u16,
    pub remote: FirewallRemote,
    pub profiles: FirewallProfiles,
    pub program: Option<String>,
}

impl FirewallRule {
    /// Своя сеть: TCP peer-порт только из локальной подсети, профили Private,Domain.
    pub(crate) fn lan_tcp(port: u16, program: Option<String>) -> Self {
        Self {
            name: format!("MultiStation LAN TCP {port}"),
            protocol: FirewallProtocol::Tcp,
            port,
            remote: FirewallRemote::LocalSubnet,
            profiles: FirewallProfiles::PrivateDomain,
            program,
        }
    }

    /// Своя сеть: UDP-обнаружение только из локальной подсети, профили Private,Domain.
    pub(crate) fn lan_udp(port: u16, program: Option<String>) -> Self {
        Self {
            name: format!("MultiStation Discovery UDP {port}"),
            protocol: FirewallProtocol::Udp,
            port,
            remote: FirewallRemote::LocalSubnet,
            profiles: FirewallProfiles::PrivateDomain,
            program,
        }
    }

    /// Доступ снаружи: TCP peer-порт для любого адреса и всех профилей (имя — как у копируемой команды).
    pub(crate) fn external_tcp(port: u16, program: Option<String>) -> Self {
        Self {
            name: format!("MultiStation external TCP {port}"),
            protocol: FirewallProtocol::Tcp,
            port,
            remote: FirewallRemote::Any,
            profiles: FirewallProfiles::All,
            program,
        }
    }
}

/// Папка страховки. Настоящая — `win::WinStore` (`%ProgramData%\MultiStation\syshelp\<SID>`, файлы с ACL), в тестах —
/// подмена в памяти.
pub(crate) trait SnapshotStore: Send + Sync {
    /// Создаёт новый файл `<сеанс>/<имя>` (существующий не перезаписывается) и записывает его на диск. Снимки и журнал
    /// пользователь может читать, выгрузки веток (`*-export.reg`) — только Администраторы.
    fn create(&self, rel: &str, bytes: &[u8]) -> Result<(), String>;
    /// Файл и признак «создан помощником с правами администратора» (владелец — Администраторы или SYSTEM, запись и
    /// удаление другим запрещены). `Ok(None)` — файла нет.
    fn read(&self, rel: &str, max: usize) -> Result<Option<(Vec<u8>, bool)>, String>;
    /// Строка журнала сеанса помощника (`<сеанс>/journal.jsonl`).
    fn append_log(&self, session: &str, line: &str) -> Result<(), String>;
    /// Имена сеансов в хранилище (папки `h<секунды>-<8 hex>`).
    fn sessions(&self) -> Result<Vec<String>, String>;
    /// Удаляет сеанс целиком.
    fn remove_session(&self, session: &str) -> Result<(), String>;
}

/// Что лежит по имени уровня хранилища страховки (`MultiStation`, `syshelp`, `<SID>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LevelState {
    /// Обычная папка, созданная помощником: владелец — Администраторы (или SYSTEM), писать и удалять могут только они.
    Trusted,
    /// Обычная папка, но создана не помощником (другой владелец или запись разрешена другим) либо её права не прочитать.
    Untrusted,
    /// Не обычная папка: ссылка (точка повторной обработки) или файл.
    NotPlainDir,
}

/// Отказ открыть хранилище страховки: код выхода помощника и подробный текст (для журнала помощника).
#[derive(Debug)]
pub(crate) struct StoreFail {
    /// Чужую папку не удалось отложить в сторону (занята): [`EXIT_SNAPSHOT_DIR_BUSY`].
    pub busy: bool,
    pub message: String,
}

impl StoreFail {
    pub(crate) fn other(message: impl Into<String>) -> Self {
        StoreFail {
            busy: false,
            message: message.into(),
        }
    }

    pub(crate) fn exit_code(&self) -> i32 {
        if self.busy {
            EXIT_SNAPSHOT_DIR_BUSY
        } else {
            EXIT_SNAPSHOT_DIR
        }
    }
}

impl std::fmt::Display for StoreFail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

/// Один уровень хранилища страховки. Настоящий — `win::WinLevel` (дескрипторы без перехода по ссылкам), в тестах —
/// подмена.
pub(crate) trait StoreLevel {
    type Handle;
    /// Создаёт папку уровня с ACL помощника; `false` — по этому имени уже что-то есть (ничего не изменено).
    fn create(&mut self) -> Result<bool, String>;
    /// Открывает то, что лежит по имени уровня, не проходя по ссылкам, и оценивает его. Дескриптор — для `Trusted`
    /// обязательно (держится открытым без права удаления: папку не переименовать, пока помощник работает).
    fn open(&mut self) -> Result<(LevelState, Option<Self::Handle>), String>;
    /// Переименовывает сам объект по имени уровня (ссылку, а не её цель) в `new_name` в той же папке.
    fn quarantine(&mut self, handle: Option<Self::Handle>, new_name: &str) -> Result<(), String>;
}

/// Новое имя чужой папки уровня: `<имя>.untrusted-<секунды>-<случайное>`.
pub(crate) fn quarantine_name(name: &str, now: i64, salt: &str) -> String {
    format!("{name}.untrusted-{now}-{salt}")
}

/// Готовит уровень хранилища: создаёт папку; если по имени уже лежит чужое (заранее созданная пользователем или другой
/// программой папка, ссылка, файл) и `may_quarantine` (помощник с правами администратора), откладывает его в сторону
/// (переименование по дескриптору в той же папке, без перехода по ссылкам) и создаёт свою папку заново. Так
/// заранее созданная `%ProgramData%\MultiStation` не отключает помощника навсегда. Возвращает дескриптор уровня и
/// новое имя отложенного объекта, если он был.
pub(crate) fn prepare_level<L: StoreLevel>(
    level: &mut L,
    name: &str,
    may_quarantine: bool,
    now: i64,
    salt: &str,
) -> Result<(L::Handle, Option<String>), StoreFail> {
    level.create().map_err(StoreFail::other)?;
    let (state, handle) = level.open().map_err(StoreFail::other)?;
    if state == LevelState::Trusted {
        let h =
            handle.ok_or_else(|| StoreFail::other(format!("папка страховки {name} не открыта")))?;
        return Ok((h, None));
    }
    if !may_quarantine {
        return Err(StoreFail::other(format!(
            "папка страховки {name} создана не помощником или это не папка; удалите её, помощник создаст новую"
        )));
    }
    let moved = quarantine_name(name, now, salt);
    level.quarantine(handle, &moved).map_err(|e| StoreFail {
        busy: true,
        message: format!(
            "папка страховки {name} создана не помощником, и отложить её в сторону не удалось: {e}"
        ),
    })?;
    if !level.create().map_err(StoreFail::other)? {
        return Err(StoreFail::other(format!(
            "папку страховки {name} сразу снова создал кто-то другой"
        )));
    }
    match level.open().map_err(StoreFail::other)? {
        (LevelState::Trusted, Some(h)) => Ok((h, Some(moved))),
        _ => Err(StoreFail::other(format!(
            "новая папка страховки {name} не защищена"
        ))),
    }
}

/// Какие сеансы удалить: последние [`KEEP_SESSIONS`] остаются всегда, остальные — пока им меньше 90 дней; сеансы из
/// `keep` (на них ссылаются применённые твики) и текущий не удаляются никогда.
pub(crate) fn sessions_to_prune(
    mut sessions: Vec<String>,
    now: i64,
    keep: &HashSet<String>,
) -> Vec<String> {
    let secs = |s: &str| -> i64 {
        s[1..]
            .split('-')
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or(0)
    };
    sessions.retain(|s| session_name_ok(s));
    sessions.sort_by_key(|s| std::cmp::Reverse(secs(s)));
    sessions
        .into_iter()
        .skip(KEEP_SESSIONS)
        .filter(|s| now - secs(s) > KEEP_SECS && !keep.contains(s))
        .collect()
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct SnapTarget {
    /// `registry`, `service`, `hibernation` или `firewall`.
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hive: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl SnapTarget {
    fn registry(hive: Hive, path: &str, name: &str) -> Self {
        Self {
            kind: "registry".into(),
            hive: Some(hive.tag().into()),
            path: Some(path.into()),
            name: Some(name.into()),
        }
    }
    fn service(name: &str) -> Self {
        Self {
            kind: "service".into(),
            hive: None,
            path: None,
            name: Some(name.into()),
        }
    }
    fn hibernation() -> Self {
        Self {
            kind: "hibernation".into(),
            hive: None,
            path: None,
            name: None,
        }
    }
    fn firewall(name: &str) -> Self {
        Self {
            kind: "firewall".into(),
            hive: None,
            path: None,
            name: Some(name.into()),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct SnapSource {
    pub file: String,
    pub sha256: String,
}

/// Снимок перед изменением: что было (`before`) и что будет (`after`) в виде записей журнала ([`RegValue::encode`],
/// `service:…`, `hibernate:…`), плюс `.reg` прежнего значения для ручного возврата.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Snapshot {
    pub format: String,
    pub version: u32,
    pub session: String,
    pub seq: u32,
    pub created_at: i64,
    pub user_sid: String,
    pub op: String,
    pub target: SnapTarget,
    pub before: Option<String>,
    pub after: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<SnapSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reg: Option<String>,
}

// ---------------------------------------------------------------------------
// Операции помощника

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HelloArgs {
    secret: String,
    client_nonce: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TargetArgs {
    hive: String,
    path: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetDwordArgs {
    hive: String,
    path: String,
    name: String,
    data: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetStringArgs {
    hive: String,
    path: String,
    name: String,
    data: String,
    #[serde(default)]
    expand: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ServiceArgs {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ServiceStartArgs {
    name: String,
    start: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HibernationArgs {
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FirewallLanArgs {
    peer_port: u16,
    discovery_port: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FirewallExternalArgs {
    peer_port: u16,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExportArgs {
    hive: String,
    path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RestoreArgs {
    file: String,
    sha256: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PruneArgs {
    keep: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoArgs {}

fn from_args<T: serde::de::DeserializeOwned>(args: Map<String, Value>) -> Result<T, OpError> {
    serde_json::from_value(Value::Object(args))
        .map_err(|e| OpError::invalid(format!("параметры операции: {e}")))
}

/// Состояние сеанса помощника: система, хранилище страховки и снимки этого сеанса (им доверие без проверки владельца).
pub(crate) struct HelperCtx<'a> {
    backend: &'a dyn Backend,
    store: &'a dyn SnapshotStore,
    pub(crate) session: String,
    user_sid: String,
    seq: u32,
    trusted: HashSet<(String, String)>,
    exported_bytes: usize,
}

impl<'a> HelperCtx<'a> {
    pub(crate) fn new(
        backend: &'a dyn Backend,
        store: &'a dyn SnapshotStore,
        session: String,
        user_sid: String,
    ) -> Self {
        Self {
            backend,
            store,
            session,
            user_sid,
            seq: 0,
            trusted: HashSet::new(),
            exported_bytes: 0,
        }
    }

    /// Одна операция из фиксированного набора. Всё проверяется здесь, узлу помощник не доверяет: синтаксис, deny-list
    /// блока 4 и allow-list [`HELPER_ALLOW`].
    pub(crate) fn dispatch(
        &mut self,
        op: &str,
        args: Map<String, Value>,
    ) -> Result<Value, OpError> {
        match op {
            "registry_set_dword" => {
                let a: SetDwordArgs = from_args(args)?;
                self.set_value(
                    "registry_set_dword",
                    &a.hive,
                    &a.path,
                    &a.name,
                    Some(RegValue::dword(a.data)),
                )
            }
            "registry_set_string" => {
                let a: SetStringArgs = from_args(args)?;
                if a.data.chars().count() > MAX_STRING_CHARS || a.data.contains('\0') {
                    return Err(OpError::invalid(
                        "строка длиннее 2048 символов или с нулевым символом",
                    ));
                }
                let kind = if a.expand {
                    RegKind::ExpandSz
                } else {
                    RegKind::Sz
                };
                self.set_value(
                    "registry_set_string",
                    &a.hive,
                    &a.path,
                    &a.name,
                    Some(RegValue::new(kind, a.data)),
                )
            }
            "registry_delete_value" => {
                let a: TargetArgs = from_args(args)?;
                self.set_value("registry_delete_value", &a.hive, &a.path, &a.name, None)
            }
            "service_set_start" => {
                let a: ServiceStartArgs = from_args(args)?;
                self.service_set_start(&a.name, &a.start)
            }
            "service_start" => {
                let a: ServiceArgs = from_args(args)?;
                self.service_run(&a.name, true)
            }
            "service_stop" => {
                let a: ServiceArgs = from_args(args)?;
                self.service_run(&a.name, false)
            }
            "hibernation_set" => {
                let a: HibernationArgs = from_args(args)?;
                self.hibernation_set(a.enabled)
            }
            "firewall_lan" => {
                let a: FirewallLanArgs = from_args(args)?;
                self.firewall_lan(a.peer_port, a.discovery_port)
            }
            "firewall_external" => {
                let a: FirewallExternalArgs = from_args(args)?;
                self.firewall_external(a.peer_port, a.enabled)
            }
            "export_registry_branch" => {
                let a: ExportArgs = from_args(args)?;
                self.export(&a.hive, &a.path)
            }
            "restore_snapshot" => {
                let a: RestoreArgs = from_args(args)?;
                self.restore(&a.file, &a.sha256)
            }
            "prune_snapshots" => {
                let a: PruneArgs = from_args(args)?;
                self.prune(a.keep)
            }
            _ => Err(OpError::new(
                CODE_UNSUPPORTED,
                "такой операции у помощника нет",
            )),
        }
    }

    /// Уборка старых сеансов страховки (п. G3 ревью): узел присылает сеансы, на которые ссылаются применённые твики, —
    /// их помощник не трогает; что считать старым, решает сам помощник ([`sessions_to_prune`]), узел может только
    /// уберечь сеанс от удаления.
    fn prune(&mut self, keep: Vec<String>) -> Result<Value, OpError> {
        if keep.len() > MAX_KEEP_LIST || !keep.iter().all(|s| session_name_ok(s)) {
            return Err(OpError::invalid(
                "keep — до 1000 имён сеансов h<секунды>-<8 hex>",
            ));
        }
        let mut keep: HashSet<String> = keep.into_iter().collect();
        keep.insert(self.session.clone());
        let sessions = self
            .store
            .sessions()
            .map_err(|e| OpError::failed(format!("список сеансов страховки: {e}")))?;
        let mut removed = 0usize;
        for s in sessions_to_prune(sessions, super::now_secs(), &keep) {
            if self.store.remove_session(&s).is_ok() {
                removed += 1;
            }
        }
        self.log("prune_snapshots", None, None);
        Ok(json!({"removed": removed}))
    }

    fn log(&self, op: &str, file: Option<&str>, error: Option<&str>) {
        let line = json!({"at": super::now_secs(), "op": op, "snapshot": file, "ok": error.is_none(), "error": error});
        let _ = self.store.append_log(&self.session, &line.to_string());
    }

    fn write_snapshot(
        &mut self,
        op: &'static str,
        target: SnapTarget,
        before: Option<String>,
        after: Option<String>,
        source: Option<SnapSource>,
        reg: Option<String>,
    ) -> Result<(String, String), OpError> {
        if self.seq >= MAX_SEQ {
            return Err(OpError::snapshot(
                "в сеансе помощника слишком много изменений: перезапустите помощника",
            ));
        }
        self.seq += 1;
        let snap = Snapshot {
            format: SNAPSHOT_FORMAT.to_string(),
            version: 1,
            session: self.session.clone(),
            seq: self.seq,
            created_at: super::now_secs(),
            user_sid: self.user_sid.clone(),
            op: op.to_string(),
            target,
            before,
            after,
            source,
            reg,
        };
        let mut bytes =
            serde_json::to_vec_pretty(&snap).map_err(|e| OpError::snapshot(e.to_string()))?;
        bytes.push(b'\n');
        if bytes.len() > MAX_SNAPSHOT_BYTES {
            return Err(OpError::snapshot(
                "снимок больше 64 КиБ, изменение не выполнено",
            ));
        }
        let rel = snapshot_rel(&self.session, self.seq, op);
        self.store.create(&rel, &bytes).map_err(|e| {
            OpError::snapshot(format!("страховка не записана, ничего не изменено: {e}"))
        })?;
        let sha = crate::crypto::sha256_hex(&bytes);
        self.trusted.insert((rel.clone(), sha.clone()));
        Ok((rel, sha))
    }

    fn finish(
        &self,
        op: &str,
        file: &str,
        sha: &str,
        outcome: Result<(), String>,
        result: Value,
    ) -> Result<Value, OpError> {
        match outcome {
            Ok(()) => {
                self.log(op, Some(file), None);
                let mut result = result;
                result["snapshot"] = json!({"file": file, "sha256": sha});
                Ok(result)
            }
            Err(e) => {
                self.log(op, Some(file), Some(&e));
                Err(OpError::failed(format!("{e} (страховка записана: {file})")))
            }
        }
    }

    fn set_value(
        &mut self,
        op: &'static str,
        hive: &str,
        path: &str,
        name: &str,
        value: Option<RegValue>,
    ) -> Result<Value, OpError> {
        let hive = parse_hive(hive)?;
        check_key_path(hive, path)?;
        check_value_name(name)?;
        // deny-list блока 4 — те же функции, что у узла, но заново, здесь (вторая линия).
        if registry_write_protected(hive.tag(), path, name, value.as_ref()) {
            return Err(OpError::protected());
        }
        // allow-list: только значения из списка и только допустимые данные.
        let rule = HELPER_ALLOW
            .value(hive, path, name)
            .ok_or_else(|| OpError::not_allowed(TARGET_NOT_ALLOWED_RU))?;
        if !rule.permits(value.as_ref()) {
            return Err(OpError::not_allowed(DATA_NOT_ALLOWED_RU));
        }
        let current = self.backend.read_value(hive, path, name).map_err(|e| {
            OpError::failed(format!(
                "не удалось прочитать текущее значение, ничего не изменено: {e}"
            ))
        })?;
        // Тип запуска службы — только поверх 2–4 (как у твиков служб).
        if is_service_start_target(hive.tag(), path, name)
            && !current.as_ref().is_some_and(start_value_changeable)
        {
            return Err(OpError::protected());
        }
        // Что помощник меняет, то он должен уметь вернуть в пределах своего списка.
        if !rule.permits(current.as_ref()) {
            return Err(OpError::not_allowed(format!(
                "Сейчас у настройки {name} необычное значение ({}): вернуть его точно помощник не сможет, поэтому ничего не меняет.",
                show(&current)
            )));
        }
        let reg = reg_fragment(hive, path, name, current.as_ref());
        let (file, sha) = self.write_snapshot(
            op,
            SnapTarget::registry(hive, path, name),
            enc(&current),
            enc(&value),
            None,
            Some(reg),
        )?;
        let outcome = match &value {
            Some(v) => self.backend.write_value(hive, path, name, v),
            None => self.backend.delete_value(hive, path, name),
        }
        .and_then(|_| self.backend.read_value(hive, path, name))
        .and_then(|now| {
            if now == value {
                Ok(())
            } else {
                Err(format!(
                    "после изменения значение {name}: {}, ожидалось {}",
                    show(&now),
                    show(&value)
                ))
            }
        });
        self.finish(
            op,
            &file,
            &sha,
            outcome,
            json!({"before": enc(&current), "after": enc(&value), "changed": true}),
        )
    }

    fn service_target(&self, name: &str) -> Result<ServiceState, OpError> {
        check_service_name(name)?;
        if !HELPER_ALLOW.service_ok(name) {
            return Err(OpError::not_allowed(SERVICE_NOT_ALLOWED_RU));
        }
        let state = self
            .backend
            .service_query(name)
            .map_err(|e| OpError::failed(format!("служба {name}: {e}")))?;
        // Драйверы и службы с типом запуска boot/system помощник не трогает.
        if state.driver || !state.start.restorable() {
            return Err(OpError::protected());
        }
        Ok(state)
    }

    fn service_set_start(&mut self, name: &str, start: &str) -> Result<Value, OpError> {
        let target = ServiceStart::from_tag(start).ok_or_else(|| {
            OpError::invalid("тип запуска: auto, delayed-auto, demand или disabled")
        })?;
        if !target.restorable() {
            return Err(OpError::protected());
        }
        let state = self.service_target(name)?;
        let before = ServiceInfo {
            start: state.start,
            running: state.running,
        }
        .encode();
        let after = format!("start:{}", target.tag());
        let (file, sha) = self.write_snapshot(
            "service_set_start",
            SnapTarget::service(name),
            Some(before.clone()),
            Some(after.clone()),
            None,
            None,
        )?;
        let outcome = self
            .backend
            .service_set_start(name, target)
            .and_then(|_| self.backend.service_query(name))
            .and_then(|s| {
                if s.start == target {
                    Ok(())
                } else {
                    Err(format!("тип запуска после изменения: {}", s.start.tag()))
                }
            });
        self.finish(
            "service_set_start",
            &file,
            &sha,
            outcome,
            json!({"before": before, "after": after, "changed": true}),
        )
    }

    fn service_run(&mut self, name: &str, run: bool) -> Result<Value, OpError> {
        let state = self.service_target(name)?;
        let op = if run { "service_start" } else { "service_stop" };
        let before = ServiceInfo {
            start: state.start,
            running: state.running,
        }
        .encode();
        if state.running == run {
            return Ok(
                json!({"before": before, "after": before, "changed": false, "snapshot": null}),
            );
        }
        if run && state.start == ServiceStart::Disabled {
            return Err(OpError::failed(format!(
                "служба {name} отключена: сначала верните тип запуска"
            )));
        }
        let after = format!("state:{}", if run { "running" } else { "stopped" });
        let (file, sha) = self.write_snapshot(
            op,
            SnapTarget::service(name),
            Some(before.clone()),
            Some(after.clone()),
            None,
            None,
        )?;
        let outcome = if run {
            self.backend.service_start(name)
        } else {
            self.backend.service_stop(name)
        };
        self.finish(
            op,
            &file,
            &sha,
            outcome,
            json!({"before": before, "after": after, "changed": true}),
        )
    }

    fn hibernation_set(&mut self, enabled: bool) -> Result<Value, OpError> {
        if !HELPER_ALLOW.hibernation {
            return Err(OpError::not_allowed(TARGET_NOT_ALLOWED_RU));
        }
        let tag = |on: bool| if on { "hibernate:on" } else { "hibernate:off" };
        let current = self
            .backend
            .hibernate_enabled()
            .map_err(|e| OpError::failed(format!("состояние гибернации не прочитано: {e}")))?;
        if current == enabled {
            return Ok(
                json!({"before": tag(current), "after": tag(enabled), "changed": false, "snapshot": null}),
            );
        }
        let (file, sha) = self.write_snapshot(
            "hibernation_set",
            SnapTarget::hibernation(),
            Some(tag(current).into()),
            Some(tag(enabled).into()),
            None,
            None,
        )?;
        let outcome = self
            .backend
            .set_hibernation(enabled)
            .and_then(|_| self.backend.hibernate_enabled())
            .and_then(|now| {
                if now == enabled {
                    Ok(())
                } else {
                    Err("состояние гибернации не изменилось".to_string())
                }
            });
        self.finish(
            "hibernation_set",
            &file,
            &sha,
            outcome,
            json!({"before": tag(current), "after": tag(enabled), "changed": true}),
        )
    }

    /// Правило брандмауэра для своей сети (волна 5, блок 3): TCP peer-порт и UDP-обнаружение только из локальной
    /// подсети и только для программы помощника (она же узел). Порт 0 недопустим; строк из запроса, кроме портов,
    /// в правило не попадает.
    fn firewall_lan(&mut self, peer_port: u16, discovery_port: u16) -> Result<Value, OpError> {
        check_firewall_port(peer_port)?;
        check_firewall_port(discovery_port)?;
        let program = self.firewall_program()?;
        let tcp = FirewallRule::lan_tcp(peer_port, Some(program.clone()));
        let udp = FirewallRule::lan_udp(discovery_port, Some(program));
        let before = self.firewall_lan_state(&tcp, &udp)?;
        let names = vec![tcp.name.clone(), udp.name.clone()];
        let (file, sha) = self.write_snapshot(
            "firewall_lan",
            SnapTarget::firewall("lan"),
            Some(before.clone()),
            Some(FIREWALL_LAN_ON.into()),
            None,
            None,
        )?;
        let outcome = self.firewall_reconcile(&[&tcp, &udp]);
        self.finish(
            "firewall_lan",
            &file,
            &sha,
            outcome,
            json!({"before": before, "after": FIREWALL_LAN_ON, "changed": true, "rules": names}),
        )
    }

    /// Правило «доступ снаружи» (волна 5, блок 3): TCP peer-порт для любого адреса и всех профилей, только для
    /// программы помощника. `enabled: false` удаляет правило; правила нет — `changed: false`, снимок не пишется.
    fn firewall_external(&mut self, peer_port: u16, enabled: bool) -> Result<Value, OpError> {
        check_firewall_port(peer_port)?;
        let program = self.firewall_program()?;
        let rule = FirewallRule::external_tcp(peer_port, Some(program));
        let present = self
            .backend
            .firewall_exists(&rule.name)
            .map_err(|e| OpError::failed(format!("правило брандмауэра не проверено: {e}")))?;
        let tag = |on: bool| {
            if on {
                "firewall:external:on"
            } else {
                "firewall:external:off"
            }
        };
        if !enabled && !present {
            return Ok(
                json!({"before": tag(false), "after": tag(false), "changed": false, "snapshot": null}),
            );
        }
        let (file, sha) = self.write_snapshot(
            "firewall_external",
            SnapTarget::firewall("external"),
            Some(tag(present).into()),
            Some(tag(enabled).into()),
            None,
            None,
        )?;
        let outcome = if enabled {
            self.firewall_reconcile(&[&rule])
        } else {
            self.backend
                .firewall_remove(&rule.name)
                .and_then(|_| self.backend.firewall_exists(&rule.name))
                .and_then(|still| {
                    if still {
                        Err(format!("правило брандмауэра «{}» не удалено", rule.name))
                    } else {
                        Ok(())
                    }
                })
        };
        let rules = if enabled {
            vec![rule.name.clone()]
        } else {
            Vec::new()
        };
        self.finish(
            "firewall_external",
            &file,
            &sha,
            outcome,
            json!({"before": tag(present), "after": tag(enabled), "changed": true, "rules": rules}),
        )
    }

    fn firewall_program(&self) -> Result<String, OpError> {
        self.backend
            .self_exe()
            .map_err(|e| OpError::failed(format!("путь помощника не определён: {e}")))
    }

    fn firewall_lan_state(
        &self,
        tcp: &FirewallRule,
        udp: &FirewallRule,
    ) -> Result<String, OpError> {
        let tcp_on = self
            .backend
            .firewall_exists(&tcp.name)
            .map_err(|e| OpError::failed(format!("правило брандмауэра не проверено: {e}")))?;
        let udp_on = self
            .backend
            .firewall_exists(&udp.name)
            .map_err(|e| OpError::failed(format!("правило брандмауэра не проверено: {e}")))?;
        Ok(match (tcp_on, udp_on) {
            (true, true) => FIREWALL_LAN_ON,
            (false, false) => "firewall:lan:off",
            _ => "firewall:lan:partial",
        }
        .to_string())
    }

    fn firewall_reconcile(&self, rules: &[&FirewallRule]) -> Result<(), String> {
        for rule in rules {
            self.backend.firewall_set(rule)?;
            if !self.backend.firewall_exists(&rule.name)? {
                return Err(format!("правило брандмауэра «{}» не появилось", rule.name));
            }
        }
        Ok(())
    }

    /// Выгрузка ветки в `.reg` (страховка целого раздела) — только разделы значений из allow-list. Защищённые ветки и
    /// ветки, содержащие защищённые, — `protected_target`; раздела нет — `missing: true`, файл не создаётся. Файл
    /// читают только Администраторы (в ветке могут быть и другие значения).
    fn export(&mut self, hive: &str, path: &str) -> Result<Value, OpError> {
        let hive = parse_hive(hive)?;
        check_key_path(hive, path)?;
        if registry_export_protected(hive.tag(), path) {
            return Err(OpError::protected());
        }
        if !HELPER_ALLOW.export_ok(hive, path) {
            return Err(OpError::not_allowed("Выгрузку этого раздела помощник не делает: только разделы настроек из своего списка."));
        }
        let text = match self.backend.export_branch(hive, path) {
            Ok(None) => return Ok(json!({"missing": true, "file": null})),
            Ok(Some(t)) => t,
            Err(e) => return Err(OpError::snapshot(format!("выгрузка ветки не удалась: {e}"))),
        };
        let bytes = utf16le_bom(&text);
        if bytes.len() > MAX_EXPORT_BYTES {
            return Err(OpError::snapshot(
                "ветка больше 4 МиБ, выгрузка не записана",
            ));
        }
        if self.exported_bytes + bytes.len() > MAX_EXPORT_SESSION_BYTES {
            return Err(OpError::snapshot(
                "выгрузки этого сеанса помощника больше 64 МиБ: перезапустите помощника",
            ));
        }
        if self.seq >= MAX_SEQ {
            return Err(OpError::snapshot(
                "в сеансе помощника слишком много изменений: перезапустите помощника",
            ));
        }
        self.seq += 1;
        let rel = export_rel(&self.session, self.seq);
        self.store
            .create(&rel, &bytes)
            .map_err(|e| OpError::snapshot(format!("выгрузка ветки не записана: {e}")))?;
        self.exported_bytes += bytes.len();
        let sha = crate::crypto::sha256_hex(&bytes);
        self.log("export_registry_branch", Some(&rel), None);
        Ok(json!({"missing": false, "file": rel, "sha256": sha, "bytes": bytes.len()}))
    }

    /// Откат значения по снимку. Снимок должен быть записан самим помощником (файл Администраторов в его папке или
    /// снимок этого сеанса), его цель — из allow-list, «до» и «после» — допустимые для неё состояния; SHA-256, формат и
    /// пользователь сверяются, цель заново проходит все проверки. Текущее значение должно быть тем, что записал
    /// помощник (иначе `conflict`). Перед возвратом — новый снимок.
    fn restore(&mut self, file: &str, sha256: &str) -> Result<Value, OpError> {
        let (session, _seq, op) =
            parse_snapshot_rel(file).ok_or_else(|| OpError::invalid("имя снимка не по образцу"))?;
        if !matches!(
            op,
            "registry_set_dword" | "registry_set_string" | "registry_delete_value"
        ) {
            return Err(OpError::invalid("из этого снимка откат не выполняется"));
        }
        if !lower_hex_ok(sha256, 64) {
            return Err(OpError::invalid("sha256 — 64 шестнадцатеричных символа"));
        }
        let untrusted = |m: &str| OpError::new(CODE_SNAPSHOT_UNTRUSTED, m.to_string());
        let (bytes, admin_owned) = match self.store.read(file, MAX_SNAPSHOT_BYTES) {
            Ok(Some(x)) => x,
            Ok(None) => return Err(OpError::new(CODE_NOT_FOUND, "снимок не найден")),
            Err(e) => return Err(untrusted(&format!("снимок не прочитан: {e}"))),
        };
        let actual = crate::crypto::sha256_hex(&bytes);
        if !crate::crypto::constant_time_eq(actual.as_bytes(), sha256.as_bytes()) {
            return Err(OpError::new(
                CODE_SNAPSHOT_MISMATCH,
                "снимок изменён после записи: откат по нему не выполняется",
            ));
        }
        // Откат — только к «до», которое записал сам помощник: файл Администраторов в его папке или снимок этого сеанса.
        if !admin_owned && !self.trusted.contains(&(file.to_string(), actual)) {
            return Err(untrusted(
                "снимок записан не помощником (не Администраторами): откат по нему не выполняется",
            ));
        }
        let snap: Snapshot =
            serde_json::from_slice(&bytes).map_err(|_| untrusted("снимок не разобран"))?;
        if snap.format != SNAPSHOT_FORMAT
            || snap.version != 1
            || snap.session != session
            || snap.op != op
            || snap.user_sid != self.user_sid
            || snap.source.is_some()
            || snap.target.kind != "registry"
        {
            return Err(untrusted(
                "снимок не от помощника этого пользователя или не для отката значения",
            ));
        }
        let (Some(hive), Some(path), Some(name)) = (
            snap.target.hive.as_deref(),
            snap.target.path.as_deref(),
            snap.target.name.as_deref(),
        ) else {
            return Err(untrusted("в снимке нет цели"));
        };
        let hive = parse_hive(hive)?;
        check_key_path(hive, path)?;
        check_value_name(name)?;
        let rule = HELPER_ALLOW.value(hive, path, name).ok_or_else(|| {
            OpError::not_allowed(
                "Откат по этому снимку помощник не выполняет: его цель не из списка помощника.",
            )
        })?;
        let decode = |e: &Option<String>| -> Result<Option<RegValue>, OpError> {
            match e {
                None => Ok(None),
                Some(t) => RegValue::decode(t)
                    .map(Some)
                    .ok_or_else(|| untrusted("значение в снимке не разобрано")),
            }
        };
        let before = decode(&snap.before)?;
        let after = decode(&snap.after)?;
        let after_fits = match op {
            "registry_delete_value" => after.is_none(),
            "registry_set_dword" => after.as_ref().is_some_and(|v| v.kind == RegKind::Dword),
            _ => after
                .as_ref()
                .is_some_and(|v| matches!(v.kind, RegKind::Sz | RegKind::ExpandSz)),
        };
        // «После» записал помощник — оно допустимо для цели; «до» помощник проверял перед изменением.
        if !after_fits || !rule.permits(after.as_ref()) {
            return Err(untrusted(
                "снимок противоречит своей операции или списку помощника",
            ));
        }
        if !rule.permits(before.as_ref()) {
            return Err(OpError::not_allowed(DATA_NOT_ALLOWED_RU));
        }
        // deny-list блока 4 — вторая линия и для отката.
        if registry_write_protected(hive.tag(), path, name, before.as_ref()) {
            return Err(OpError::protected());
        }
        let current = self.backend.read_value(hive, path, name).map_err(|e| {
            OpError::failed(format!(
                "текущее значение не прочитано, ничего не изменено: {e}"
            ))
        })?;
        if current == before {
            return Ok(json!({"restored": enc(&before), "noop": true, "snapshot": null}));
        }
        if current != after {
            return Err(OpError::new(
                CODE_CONFLICT,
                format!("сейчас: {}", show(&current)),
            ));
        }
        let reg = reg_fragment(hive, path, name, current.as_ref());
        let source = Some(SnapSource {
            file: file.to_string(),
            sha256: sha256.to_string(),
        });
        let (rfile, rsha) = self.write_snapshot(
            "restore_snapshot",
            SnapTarget::registry(hive, path, name),
            enc(&current),
            enc(&before),
            source,
            Some(reg),
        )?;
        let outcome = match &before {
            Some(v) => self.backend.write_value(hive, path, name, v),
            None => self.backend.delete_value(hive, path, name),
        }
        .and_then(|_| self.backend.read_value(hive, path, name))
        .and_then(|now| {
            if now == before {
                Ok(())
            } else {
                Err(format!("после отката значение {name}: {}", show(&now)))
            }
        });
        self.finish(
            "restore_snapshot",
            &rfile,
            &rsha,
            outcome,
            json!({"restored": enc(&before), "noop": false}),
        )
    }
}

// ---------------------------------------------------------------------------
// Сервер (помощник)

pub(crate) struct ServerConfig {
    pub secret: Vec<u8>,
    pub expect_pid: u32,
    /// Время создания процесса узла из handoff-файла: подключиться может только он, не процесс с тем же PID позже.
    pub expect_started: u64,
    pub expect_sid: String,
    pub idle: Duration,
    /// Абсолютный срок сеанса от подключения ([`MAX_SESSION_SECS`]).
    pub max_session: Duration,
    pub handshake_timeout: Duration,
    pub frame_timeout: Duration,
    pub helper_pid: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ServeEnd {
    /// Подключился не процесс узла (PID, время создания или SID): ни одного байта не прочитано.
    WrongPeer,
    /// Приветствие не пришло вовремя, не то или с неверным секретом.
    BadHello,
    /// Кадр больше предела, мусор, обрыв посреди кадра, не та версия.
    Protocol,
    Idle,
    /// Истёк абсолютный срок сеанса.
    Expired,
    Closed,
    Shutdown,
}

impl ServeEnd {
    pub(crate) fn exit_code(self) -> i32 {
        match self {
            ServeEnd::WrongPeer => EXIT_WRONG_PEER,
            ServeEnd::BadHello => EXIT_BAD_HELLO,
            ServeEnd::Protocol => EXIT_PROTOCOL,
            ServeEnd::Idle | ServeEnd::Expired | ServeEnd::Closed | ServeEnd::Shutdown => EXIT_OK,
        }
    }
}

fn send(conn: &mut dyn Conn, body: &[u8], timeout: Duration) -> bool {
    write_frame(conn, body, Instant::now() + timeout).is_ok()
}

/// Один сеанс: проверка подключившегося, приветствие, затем запросы по одному до `shutdown`, простоя или ошибки
/// протокола. Второго подключения нет: после сеанса процесс помощника завершается.
pub(crate) fn serve(
    conn: &mut dyn Conn,
    peer: &PeerInfo,
    cfg: &ServerConfig,
    ctx: &mut HelperCtx,
) -> ServeEnd {
    if peer.pid != cfg.expect_pid
        || peer.started != cfg.expect_started
        || !peer.sid.eq_ignore_ascii_case(&cfg.expect_sid)
    {
        return ServeEnd::WrongPeer;
    }
    let session_end = Instant::now() + cfg.max_session;
    let reply = cfg.frame_timeout;
    let body = match read_frame(
        conn,
        Instant::now() + cfg.handshake_timeout,
        cfg.frame_timeout,
    ) {
        Ok(b) => b,
        Err(FrameError::TooLarge(_) | FrameError::Empty) => {
            send(
                conn,
                &response_err(None, CODE_BAD_FRAME, "сообщение вне допустимого размера"),
                reply,
            );
            return ServeEnd::Protocol;
        }
        Err(_) => return ServeEnd::BadHello,
    };
    let req = match parse_request(&body) {
        Ok(r) => r,
        Err(rej) => {
            send(conn, &response_err(rej.id, rej.code, &rej.message), reply);
            return ServeEnd::Protocol;
        }
    };
    if req.op != "hello" {
        send(
            conn,
            &response_err(Some(req.id), CODE_NOT_ALLOWED, "сначала приветствие"),
            reply,
        );
        return ServeEnd::BadHello;
    }
    let hello: HelloArgs = match from_args(req.args) {
        Ok(h) => h,
        Err(e) => {
            send(conn, &response_err(Some(req.id), e.code, &e.message), reply);
            return ServeEnd::BadHello;
        }
    };
    let secret_ok = crate::crypto::b64url_decode(&hello.secret)
        .map(|s| crate::crypto::constant_time_eq(&s, &cfg.secret))
        .unwrap_or(false);
    if !secret_ok {
        send(
            conn,
            &response_err(Some(req.id), CODE_BAD_SECRET, "секрет не совпал"),
            reply,
        );
        return ServeEnd::BadHello;
    }
    let nonce = match crate::crypto::b64url_decode(&hello.client_nonce) {
        Ok(n) if (16..=64).contains(&n.len()) => n,
        _ => {
            send(
                conn,
                &response_err(Some(req.id), CODE_INVALID, "client_nonce — 16..64 байт"),
                reply,
            );
            return ServeEnd::BadHello;
        }
    };
    let proof = crate::crypto::hex(&hello_proof(&cfg.secret, &nonce, &ctx.session));
    let hello_result = json!({
        "protocol": PROTOCOL_VERSION,
        "helper_pid": cfg.helper_pid,
        "session": ctx.session,
        "idle_ms": cfg.idle.as_millis() as u64,
        "max_ms": session_end.saturating_duration_since(Instant::now()).as_millis() as u64,
        "proof": proof,
    });
    if !send(conn, &response_ok(req.id, hello_result), reply) {
        return ServeEnd::Closed;
    }
    loop {
        // Простой продлевается каждым сообщением, абсолютный срок — нет.
        let now = Instant::now();
        if now >= session_end {
            return ServeEnd::Expired;
        }
        let body = match read_frame(conn, (now + cfg.idle).min(session_end), cfg.frame_timeout) {
            Ok(b) => b,
            Err(FrameError::Idle) if Instant::now() >= session_end => return ServeEnd::Expired,
            Err(FrameError::Idle) => return ServeEnd::Idle,
            Err(FrameError::Closed | FrameError::Io(_)) => return ServeEnd::Closed,
            Err(FrameError::Stalled) => return ServeEnd::Protocol,
            Err(FrameError::TooLarge(_) | FrameError::Empty) => {
                send(
                    conn,
                    &response_err(None, CODE_BAD_FRAME, "сообщение вне допустимого размера"),
                    reply,
                );
                return ServeEnd::Protocol;
            }
        };
        let req = match parse_request(&body) {
            Ok(r) => r,
            Err(rej) => {
                send(conn, &response_err(rej.id, rej.code, &rej.message), reply);
                return ServeEnd::Protocol;
            }
        };
        let response = match req.op.as_str() {
            "shutdown" => {
                send(conn, &response_ok(req.id, json!({"bye": true})), reply);
                return ServeEnd::Shutdown;
            }
            "ping" => match from_args::<NoArgs>(req.args) {
                Ok(_) => response_ok(req.id, json!({"pong": true, "session": ctx.session})),
                Err(e) => response_err(Some(req.id), e.code, &e.message),
            },
            "hello" => response_err(Some(req.id), CODE_NOT_ALLOWED, "приветствие уже было"),
            op => match ctx.dispatch(op, req.args) {
                Ok(v) => response_ok(req.id, v),
                Err(e) => response_err(Some(req.id), e.code, &e.message),
            },
        };
        if !send(conn, &response, reply) {
            return ServeEnd::Closed;
        }
    }
}

// ---------------------------------------------------------------------------
// Клиент (узел)

/// Наблюдение за процессом помощника: код завершения, если он уже завершился.
pub(crate) trait ProcessWatch: Send + Sync {
    fn exit_code(&self) -> Option<u32>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CallError {
    /// Помощник ответил отказом.
    Remote { code: String, message: String },
    /// Запрос не отправлен (канал уже закрыт): изменения точно не было.
    NotSent(String),
    /// Запрос отправлен, ответа нет (помощник упал или завис): было ли изменение — неизвестно.
    Lost(String),
}

pub(crate) fn call_error_text(e: &CallError) -> String {
    match e {
        CallError::Remote { code, .. } if code == PROTECTED_TARGET_CODE => {
            PROTECTED_TARGET_RU.to_string()
        }
        // Технические вставки (коды Windows) остаются в журнале сеанса помощника, пользователю — спокойный текст.
        CallError::Remote { message, .. } => calm_text(message),
        CallError::NotSent(m) | CallError::Lost(m) => {
            format!("помощник администратора не отвечает ({})", calm_text(m))
        }
    }
}

/// Связь узла с запущенным помощником. Запросы идут строго по одному (замок на канале): параллельные вызовы из
/// разных потоков ждут очереди.
pub struct HelperClient {
    conn: Mutex<Box<dyn Conn>>,
    next_id: AtomicU64,
    dead: AtomicBool,
    /// Остановка запрошена, пока шла операция: `shutdown` отправит тот, кто держит канал, сразу после неё.
    stop_requested: AtomicBool,
    /// `shutdown` уже отправлен (один раз).
    shutdown_sent: AtomicBool,
    pub(crate) pid: u32,
    pub(crate) session: String,
    pub(crate) idle: Duration,
    pub(crate) started_at: i64,
    /// Абсолютный конец сеанса помощника (из приветствия, не больше [`MAX_SESSION_SECS`]): обращения его не продлевают.
    ends_at: Instant,
    last_sent: Mutex<Instant>,
    /// Разделы, ветка которых уже выгружена в этом сеансе помощника (`HKLM\путь` в нижнем регистре).
    exported: Mutex<HashSet<String>>,
    process: Option<Box<dyn ProcessWatch>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl HelperClient {
    /// Приветствие: секрет и одноразовое число узла; помощник доказывает знание секрета (HMAC), сообщает PID и сеанс.
    pub(crate) fn handshake(
        mut conn: Box<dyn Conn>,
        secret: &[u8],
        process: Option<Box<dyn ProcessWatch>>,
    ) -> Result<HelperClient, String> {
        let nonce = crate::crypto::random_bytes(32);
        let req = json!({
            "v": PROTOCOL_VERSION,
            "id": 1,
            "op": "hello",
            "args": {"secret": crate::crypto::b64url_encode(secret), "client_nonce": crate::crypto::b64url_encode(&nonce)},
        });
        let body = serde_json::to_vec(&req).map_err(|e| e.to_string())?;
        write_frame(conn.as_mut(), &body, Instant::now() + HANDSHAKE_TIMEOUT)
            .map_err(|e| format!("приветствие не отправлено: {e}"))?;
        let resp = read_frame(
            conn.as_mut(),
            Instant::now() + HANDSHAKE_TIMEOUT,
            FRAME_TIMEOUT,
        )
        .map_err(|e| format!("помощник не ответил на приветствие: {e}"))?;
        let result = parse_response(&resp, 1)?
            .map_err(|(code, m)| format!("помощник отклонил приветствие ({code}): {m}"))?;
        let r = result.as_object().ok_or("ответ на приветствие не объект")?;
        if r.len() != 6 || r.get("protocol").and_then(Value::as_u64) != Some(PROTOCOL_VERSION) {
            return Err("ответ на приветствие не по протоколу".to_string());
        }
        let pid = r
            .get("helper_pid")
            .and_then(Value::as_u64)
            .and_then(|p| u32::try_from(p).ok())
            .filter(|p| *p != 0);
        let session = r
            .get("session")
            .and_then(Value::as_str)
            .filter(|s| session_name_ok(s));
        let idle_ms = r
            .get("idle_ms")
            .and_then(Value::as_u64)
            .filter(|ms| (1..=MAX_IDLE_SECS * 1000).contains(ms));
        let max_ms = r
            .get("max_ms")
            .and_then(Value::as_u64)
            .filter(|ms| (1..=MAX_SESSION_SECS * 1000).contains(ms));
        let proof = r
            .get("proof")
            .and_then(Value::as_str)
            .filter(|p| lower_hex_ok(p, 64))
            .and_then(hex_decode);
        let (Some(pid), Some(session), Some(idle_ms), Some(max_ms), Some(proof)) =
            (pid, session, idle_ms, max_ms, proof)
        else {
            return Err("ответ на приветствие не по протоколу".to_string());
        };
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, secret);
        if ring::hmac::verify(&key, &proof_message(&nonce, session), &proof).is_err() {
            return Err("помощник не подтвердил секрет".to_string());
        }
        Ok(HelperClient {
            conn: Mutex::new(conn),
            next_id: AtomicU64::new(2),
            dead: AtomicBool::new(false),
            stop_requested: AtomicBool::new(false),
            shutdown_sent: AtomicBool::new(false),
            pid,
            session: session.to_string(),
            idle: Duration::from_millis(idle_ms),
            started_at: super::now_secs(),
            ends_at: Instant::now() + Duration::from_millis(max_ms),
            last_sent: Mutex::new(Instant::now()),
            exported: Mutex::new(HashSet::new()),
            process,
        })
    }

    pub(crate) fn call(&self, op: &str, args: Value) -> Result<Value, CallError> {
        self.call_timeout(op, args, CALL_TIMEOUT)
    }

    pub(crate) fn call_timeout(
        &self,
        op: &str,
        args: Value,
        timeout: Duration,
    ) -> Result<Value, CallError> {
        let mut conn = lock(&self.conn);
        let result = self.exchange(conn.as_mut(), op, args, timeout);
        // Остановку запросили, пока шла эта операция: помощник завершается сразу после неё (даже если `stop` уже
        // перестал ждать и отметил связь завершённой).
        if self.stop_requested.load(Ordering::SeqCst) && op != "shutdown" {
            self.send_shutdown(conn.as_mut());
        }
        result
    }

    /// `shutdown` после остановки владельцем — один раз, без проверки `dead` (новых операций после него нет). Ответ ждётся
    /// не дольше секунды: помощник завершится и сам, когда узел закроет канал.
    fn send_shutdown(&self, conn: &mut dyn Conn) {
        if !self.shutdown_sent.swap(true, Ordering::SeqCst) {
            let id = self.next_id.fetch_add(1, Ordering::SeqCst);
            if let Ok(body) = serde_json::to_vec(
                &json!({"v": PROTOCOL_VERSION, "id": id, "op": "shutdown", "args": {}}),
            ) {
                if write_frame(conn, &body, Instant::now() + Duration::from_secs(1)).is_ok() {
                    let _ = read_frame(
                        conn,
                        Instant::now() + Duration::from_secs(1),
                        Duration::from_secs(1),
                    );
                }
            }
        }
        self.mark_dead();
    }

    fn exchange(
        &self,
        conn: &mut dyn Conn,
        op: &str,
        args: Value,
        timeout: Duration,
    ) -> Result<Value, CallError> {
        if self.dead.load(Ordering::SeqCst) {
            return Err(CallError::NotSent("помощник уже завершён".to_string()));
        }
        if Instant::now() >= self.ends_at {
            self.mark_dead();
            return Err(CallError::NotSent(
                "срок сеанса помощника истёк".to_string(),
            ));
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let body =
            serde_json::to_vec(&json!({"v": PROTOCOL_VERSION, "id": id, "op": op, "args": args}))
                .map_err(|e| CallError::NotSent(e.to_string()))?;
        // Слишком большой запрос не уходит, но канал цел: сеанс помощника не обрывается.
        if body.len() > MAX_FRAME {
            return Err(CallError::NotSent(format!(
                "запрос {} байт больше предела {MAX_FRAME}",
                body.len()
            )));
        }
        if let Err(e) = write_frame(conn, &body, Instant::now() + FRAME_TIMEOUT) {
            self.mark_dead();
            return Err(CallError::NotSent(e.to_string()));
        }
        *lock(&self.last_sent) = Instant::now();
        let resp = match read_frame(conn, Instant::now() + timeout, FRAME_TIMEOUT) {
            Ok(b) => b,
            Err(e) => {
                self.mark_dead();
                return Err(CallError::Lost(e.to_string()));
            }
        };
        match parse_response(&resp, id) {
            Ok(Ok(v)) => Ok(v),
            Ok(Err((code, message))) => Err(CallError::Remote { code, message }),
            Err(e) => {
                self.mark_dead();
                Err(CallError::Lost(e))
            }
        }
    }

    /// Остановка, которая не ждёт идущую операцию дольше `wait`: канал свободен — `shutdown` сразу; занят (операция
    /// до 90 с) — новых операций уже не будет, а `shutdown` отправит текущая сразу после завершения.
    pub(crate) fn shutdown(&self, wait: Duration) {
        self.stop_requested.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + wait;
        loop {
            match self.conn.try_lock() {
                Ok(mut conn) => return self.send_shutdown(conn.as_mut()),
                Err(std::sync::TryLockError::Poisoned(e)) => {
                    return self.send_shutdown(e.into_inner().as_mut())
                }
                Err(std::sync::TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                // Операция ещё идёт: новых уже не будет, `shutdown` отправит она сама (`call_timeout`).
                Err(std::sync::TryLockError::WouldBlock) => return self.mark_dead(),
            }
        }
    }

    fn expired(&self) -> bool {
        let margin = (self.idle / 10).min(Duration::from_secs(5));
        lock(&self.last_sent).elapsed() + margin >= self.idle
            || Instant::now() + margin >= self.ends_at
    }

    /// Жив ли помощник — без обращения к нему (опрос статуса не продлевает простой).
    pub(crate) fn alive(&self) -> bool {
        !self.dead.load(Ordering::SeqCst)
            && self
                .process
                .as_ref()
                .is_none_or(|p| p.exit_code().is_none())
            && !self.expired()
    }

    /// Сколько осталось до конца сеанса: меньшее из простоя и абсолютного срока.
    pub(crate) fn expires_in(&self) -> Duration {
        self.idle
            .saturating_sub(lock(&self.last_sent).elapsed())
            .min(self.ends_at.saturating_duration_since(Instant::now()))
    }

    fn end_reason(&self) -> String {
        if let Some(code) = self.process.as_ref().and_then(|p| p.exit_code()) {
            return exit_reason(code);
        }
        if Instant::now() >= self.ends_at {
            return format!(
                "сеанс помощника завершён: прошло {} мин (наибольший срок)",
                MAX_SESSION_SECS / 60
            );
        }
        if self.dead.load(Ordering::SeqCst) {
            return "связь с помощником потеряна".to_string();
        }
        "помощник завершился после простоя".to_string()
    }

    pub(crate) fn mark_dead(&self) {
        self.dead.store(true, Ordering::SeqCst);
    }
}

// ---------------------------------------------------------------------------
// Слот узла: запуск, состояние, остановка

pub(crate) enum LaunchError {
    /// Окно UAC закрыто отказом.
    Cancelled,
    /// В окне UAC не ответили за [`UAC_TIMEOUT`].
    TimedOut,
    /// Запуск здесь невозможен; причина — код: `not_windows`, `install_not_protected` (программа не в защищённой
    /// папке), `other_account` (права подтвердила другая учётная запись), в тестах — `no_test_launcher`.
    Unavailable(&'static str),
    Failed(String),
}

pub(crate) const UNAVAILABLE_NOT_WINDOWS: &str = "not_windows";
pub(crate) const UNAVAILABLE_INSTALL: &str = "install_not_protected";
pub(crate) const UNAVAILABLE_OTHER_ACCOUNT: &str = "other_account";

/// Код завершения помощника, после которого запуск — «недоступно» с понятной причиной, а не «сбой».
pub(crate) fn exit_unavailable(code: u32) -> Option<&'static str> {
    match code as i32 {
        EXIT_OTHER_ACCOUNT => Some(UNAVAILABLE_OTHER_ACCOUNT),
        EXIT_INSTALL_NOT_PROTECTED => Some(UNAVAILABLE_INSTALL),
        _ => None,
    }
}

/// Помощник завершился до приветствия с кодом `code` (уже после ответа в окне UAC): «недоступно» с понятной причиной
/// (другая учётная запись, незащищённая установка) или «сбой» с текстом причины.
pub(crate) fn exit_error(code: u32) -> LaunchError {
    match exit_unavailable(code) {
        Some(reason) => LaunchError::Unavailable(reason),
        None => LaunchError::Failed(exit_reason(code)),
    }
}

/// Подменённый запуск в тестах: помощник в потоке этого процесса. Настоящий запуск — `win::launch` (UAC).
#[cfg(test)]
pub(crate) trait Launcher: Send + Sync {
    fn launch(&self, node: &Arc<Node>) -> Result<HelperClient, LaunchError>;
}

#[derive(Default)]
enum SlotState {
    #[default]
    Never,
    Starting,
    Running(Arc<HelperClient>),
    Stopped(String),
}

/// Помощник этого узла (поле [`Node`]): не больше одного на узел.
#[derive(Default)]
pub struct HelperSlot {
    state: Mutex<SlotState>,
    #[cfg(test)]
    pub(crate) test_launcher: Mutex<Option<Arc<dyn Launcher>>>,
}

enum Begin {
    Go,
    Running,
    Starting,
}

impl HelperSlot {
    /// Живой помощник (без обращения к нему) или `None`; умерший переводится в «остановлен» с причиной.
    pub(crate) fn current(&self) -> Option<Arc<HelperClient>> {
        let mut st = lock(&self.state);
        if let SlotState::Running(c) = &*st {
            if c.alive() {
                return Some(Arc::clone(c));
            }
            let reason = c.end_reason();
            *st = SlotState::Stopped(reason);
        }
        None
    }

    /// Для шага твика: помощник жив и отвечает на `ping`.
    pub(crate) fn ready(&self) -> Option<Arc<HelperClient>> {
        let c = self.current()?;
        match c.call_timeout("ping", json!({}), FRAME_TIMEOUT) {
            Ok(_) => Some(c),
            Err(e) => {
                self.mark_stopped(&c, call_error_text(&e));
                None
            }
        }
    }

    pub(crate) fn mark_stopped(&self, client: &Arc<HelperClient>, reason: String) {
        client.mark_dead();
        let mut st = lock(&self.state);
        if let SlotState::Running(c) = &*st {
            if Arc::ptr_eq(c, client) {
                *st = SlotState::Stopped(reason);
            }
        }
    }

    fn begin_start(&self) -> Begin {
        let mut st = lock(&self.state);
        match &*st {
            SlotState::Running(c) if c.alive() => Begin::Running,
            SlotState::Starting => Begin::Starting,
            _ => {
                *st = SlotState::Starting;
                Begin::Go
            }
        }
    }

    fn finish_start(&self, result: Result<Arc<HelperClient>, String>) {
        *lock(&self.state) = match result {
            Ok(c) => SlotState::Running(c),
            Err(reason) => SlotState::Stopped(reason),
        };
    }

    /// Останавливает помощника (`shutdown`). `Err(())` — помощник ещё запускается (окно UAC открыто).
    pub(crate) fn stop(&self) -> Result<bool, ()> {
        let taken = {
            let mut st = lock(&self.state);
            match std::mem::take(&mut *st) {
                SlotState::Starting => {
                    *st = SlotState::Starting;
                    return Err(());
                }
                SlotState::Running(c) => {
                    *st = SlotState::Stopped("остановлен владельцем".to_string());
                    Some(c)
                }
                other => {
                    *st = other;
                    None
                }
            }
        };
        match taken {
            Some(c) => {
                // Идущую операцию (до 90 с) не ждём дольше 3 с: помощник завершится сразу после неё.
                c.shutdown(Duration::from_secs(3));
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// (`running` | `starting` | `stopped`, последняя причина остановки).
    fn describe(&self) -> (&'static str, Option<String>) {
        match &*lock(&self.state) {
            SlotState::Never => ("stopped", None),
            SlotState::Starting => ("starting", None),
            SlotState::Running(_) => ("running", None),
            SlotState::Stopped(r) => ("stopped", Some(r.clone())),
        }
    }

    #[cfg(test)]
    pub(crate) fn set_test_launcher(&self, l: Arc<dyn Launcher>) {
        *lock(&self.test_launcher) = Some(l);
    }
}

impl Drop for HelperSlot {
    fn drop(&mut self) {
        // Узел закрывается — помощник тоже (иначе он ждал бы простоя). Канал закроется и при завершении процесса узла.
        if let SlotState::Running(c) = &*lock(&self.state) {
            c.shutdown(Duration::from_secs(2));
        }
    }
}

fn launch_helper(node: &Arc<Node>) -> Result<HelperClient, LaunchError> {
    #[cfg(test)]
    {
        // В тестах окно UAC не показывается никогда: только подменённый запуск.
        let launcher = lock(&node.syshelp_helper.test_launcher).clone();
        match launcher {
            Some(l) => l.launch(node),
            None => Err(LaunchError::Unavailable("no_test_launcher")),
        }
    }
    #[cfg(all(windows, not(test)))]
    {
        win::launch(node)
    }
    #[cfg(all(not(windows), not(test)))]
    {
        let _ = node;
        Err(LaunchError::Unavailable(UNAVAILABLE_NOT_WINDOWS))
    }
}

/// Сеансы страховки помощника, на которые ссылаются применённые твики (снимки и выгрузки в журнале): их уборка не
/// трогает. `None` — список не прочитан или слишком велик (тогда уборки нет вовсе).
fn referenced_sessions(node: &Node) -> Option<Vec<String>> {
    let conn = node.db.lock().expect("db lock");
    let mut stmt = conn
        .prepare(
            "SELECT j.snapshot_file, j.export_file FROM syshelp_tweaks_state s JOIN syshelp_journal j ON j.id = s.journal_id
             WHERE s.enabled = 1",
        )
        .ok()?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, Option<String>>(1)?,
            ))
        })
        .ok()?;
    let mut keep = HashSet::new();
    for row in rows {
        let (snapshot, export) = row.ok()?;
        for rel in [snapshot, export].into_iter().flatten() {
            if let Some((session, _)) = rel.split_once('/').filter(|(s, _)| session_name_ok(s)) {
                keep.insert(session.to_string());
            }
        }
    }
    (keep.len() <= MAX_KEEP_LIST).then(|| keep.into_iter().collect())
}

/// Состояние помощника для `GET /api/syshelp/helper/status` и сводки «Мой ПК».
pub(crate) fn status_value(node: &Arc<Node>, ops: &dyn SystemOps) -> Value {
    let windows = ops.is_windows();
    let elevated = windows && ops.is_elevated();
    let slot = &node.syshelp_helper;
    let client = slot.current();
    let (status, last_error) = slot.describe();
    let (last_error, last_error_details) = match last_error.as_deref().map(split_technical) {
        Some((calm, details)) => (Some(calm), details),
        None => (None, None),
    };
    json!({
        "available": windows,
        "running": client.is_some(),
        "status": status,
        "elevated_node": elevated,
        "protocol_version": PROTOCOL_VERSION,
        "pid": client.as_ref().map(|c| c.pid),
        "session": client.as_ref().map(|c| c.session.clone()),
        "started_at": client.as_ref().map(|c| c.started_at),
        "idle_timeout_secs": client.as_ref().map(|c| c.idle.as_secs()),
        "max_session_secs": MAX_SESSION_SECS,
        "expires_in_secs": client.as_ref().map(|c| c.expires_in().as_secs()),
        "last_error": last_error,
        "last_error_details": last_error_details,
        // Без пути профиля пользователя: страховку пишет помощник в свою папку ProgramData.
        "snapshot_dir": SNAPSHOT_DIR_SHOWN,
    })
}

/// Отмечает запуск, даже если он прервался паникой: слот не остаётся «запускается» навсегда.
struct StartGuard<'a> {
    slot: &'a HelperSlot,
    done: bool,
}

impl Drop for StartGuard<'_> {
    fn drop(&mut self) {
        if !self.done {
            self.slot
                .finish_start(Err("запуск помощника прерван".to_string()));
        }
    }
}

/// Можно ли вообще запустить помощника: Windows, узел не повышен сам, программа в папке, закрытой от записи без
/// прав администратора. Окна UAC не показывает.
pub(crate) fn can_be_started() -> bool {
    #[cfg(windows)]
    {
        !crate::syshelp::real_ops().is_elevated()
            && std::env::current_exe().is_ok_and(|exe| win::install_guard(&exe).is_ok())
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Ответ «помощник недоступен» с понятной причиной.
fn unavailable_json(reason: &str) -> Value {
    let (ru, en) = match reason {
        UNAVAILABLE_NOT_WINDOWS => (NOT_WINDOWS_RU.to_string(), NOT_WINDOWS_EN.to_string()),
        UNAVAILABLE_INSTALL => (
            INSTALL_NOT_PROTECTED_RU.to_string(),
            INSTALL_NOT_PROTECTED_EN.to_string(),
        ),
        UNAVAILABLE_OTHER_ACCOUNT => (OTHER_ACCOUNT_RU.to_string(), OTHER_ACCOUNT_EN.to_string()),
        other => (
            format!("Помощник администратора недоступен ({other})."),
            UNAVAILABLE_EN.to_string(),
        ),
    };
    json!({"status": "unavailable", "reason": reason, "running": false, "message": ru, "message_en": en})
}

/// `POST /api/syshelp/helper/start`: только взрослый профиль и только по явному действию владельца. Ответ всегда
/// 200 со статусом: `running`, `already_running`, `starting`, `elevated` (узел и так с правами), `cancelled` (UAC
/// отклонён), `timeout` (в окне UAC не ответили за 2 минуты), `unavailable` (не Windows; программа установлена не
/// для всех пользователей — `install_not_protected`; права подтвердила другая учётная запись — `other_account`),
/// `failed`.
pub fn start(node: &Arc<Node>, ops: &dyn SystemOps) -> AppResult<Value> {
    require_adult(node)?;
    if !ops.is_windows() {
        return Ok(unavailable_json(UNAVAILABLE_NOT_WINDOWS));
    }
    if ops.is_elevated() {
        return Ok(
            json!({"status": "elevated", "running": false, "message": ELEVATED_RU, "message_en": ELEVATED_EN}),
        );
    }
    let slot = &node.syshelp_helper;
    match slot.begin_start() {
        Begin::Running => {
            let mut v = status_value(node, ops);
            v["status"] = json!("already_running");
            return Ok(v);
        }
        Begin::Starting => {
            return Ok(
                json!({"status": "starting", "running": false, "message": STARTING_RU, "message_en": STARTING_EN}),
            );
        }
        Begin::Go => {}
    }
    let mut guard = StartGuard { slot, done: false };
    let result = launch_helper(node);
    guard.done = true;
    match result {
        Ok(client) => {
            let client = Arc::new(client);
            slot.finish_start(Ok(Arc::clone(&client)));
            // Уборка старых сеансов страховки: помощник не удаляет те, на которые ссылаются применённые твики.
            if let Some(keep) = referenced_sessions(node) {
                let _ = client.call("prune_snapshots", json!({"keep": keep}));
            }
            let mut v = status_value(node, ops);
            v["status"] = json!("running");
            Ok(v)
        }
        Err(LaunchError::Cancelled) => {
            slot.finish_start(Err("запрос прав отклонён в окне UAC".to_string()));
            Ok(
                json!({"status": "cancelled", "running": false, "message": CANCELLED_RU, "message_en": CANCELLED_EN}),
            )
        }
        Err(LaunchError::TimedOut) => {
            slot.finish_start(Err("в окне UAC не ответили за 2 минуты".to_string()));
            Ok(
                json!({"status": "timeout", "running": false, "message": UAC_TIMEOUT_RU, "message_en": UAC_TIMEOUT_EN}),
            )
        }
        Err(LaunchError::Unavailable(reason)) => {
            let v = unavailable_json(reason);
            slot.finish_start(Err(v["message"].as_str().unwrap_or(reason).to_string()));
            Ok(v)
        }
        Err(LaunchError::Failed(e)) => {
            slot.finish_start(Err(e.clone()));
            // Пользователю — спокойный текст; коды Windows и выхода — в `details`.
            let (calm, details) = split_technical(&e);
            Ok(json!({
                "status": "failed",
                "running": false,
                "message": format!("Помощник не запущен: {calm}"),
                "message_en": FAILED_EN,
                "details": details,
            }))
        }
    }
}

/// `GET /api/syshelp/helper/status`.
pub fn status(node: &Arc<Node>, ops: &dyn SystemOps) -> AppResult<Value> {
    require_adult(node)?;
    Ok(status_value(node, ops))
}

/// `POST /api/syshelp/helper/stop`: повторный вызов безопасен.
pub fn stop(node: &Arc<Node>) -> AppResult<Value> {
    require_adult(node)?;
    match node.syshelp_helper.stop() {
        Ok(was_running) => {
            Ok(json!({"status": "stopped", "running": false, "was_running": was_running}))
        }
        Err(()) => Ok(
            json!({"status": "starting", "running": false, "message": STARTING_RU, "message_en": STARTING_EN}),
        ),
    }
}

// ---------------------------------------------------------------------------
// Твики через помощника

/// Снимок, который помощник записал перед изменением (для журнала узла).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SnapRef {
    pub op: String,
    pub file: String,
    pub sha256: String,
    pub before: Option<String>,
}

/// [`SystemOps`] для шагов твика через помощника: чтение — как у узла (без прав), запись HKLM и команды твиков
/// (`sc config/stop/start`, `powercfg /h`) — операциями помощника, HKCU узел пишет сам. Узел проверяет deny-list и
/// allow-list заранее (`admin_route`), помощник — ещё раз у себя.
pub(crate) struct HelperOps<'a> {
    base: &'a dyn SystemOps,
    client: Arc<HelperClient>,
    snapshots: Mutex<Vec<SnapRef>>,
    exports: Mutex<Vec<String>>,
    /// «До» из ответа первой изменяющей операции (и при `changed: false`): помощник прочитал его прямо перед ней.
    first_before: Mutex<Option<Option<String>>>,
    /// Сколько изменяющих операций помощник выполнил.
    changes: AtomicU64,
    /// Отказ по правилам (`protected_target` или `not_allowed`) и текст: этой операцией ничего не изменено.
    refusal: Mutex<Option<(&'static str, String)>>,
}

/// Операции помощника, которые меняют систему (их ответ содержит `before`).
const CHANGING_OPS: &[&str] = &[
    "registry_set_dword",
    "registry_set_string",
    "registry_delete_value",
    "service_set_start",
    "service_start",
    "service_stop",
    "hibernation_set",
];

impl<'a> HelperOps<'a> {
    pub(crate) fn new(base: &'a dyn SystemOps, client: Arc<HelperClient>) -> Self {
        Self {
            base,
            client,
            snapshots: Mutex::new(Vec::new()),
            exports: Mutex::new(Vec::new()),
            first_before: Mutex::new(None),
            changes: AtomicU64::new(0),
            refusal: Mutex::new(None),
        }
    }

    fn note_refusal(&self, code: &str, message: &str) {
        let code = match code {
            c if c == PROTECTED_TARGET_CODE => PROTECTED_TARGET_CODE,
            c if c == CODE_NOT_ALLOWED => CODE_NOT_ALLOWED,
            _ => return,
        };
        lock(&self.refusal).get_or_insert_with(|| (code, message.to_string()));
    }

    fn call(&self, op: &str, args: Value) -> Result<Value, String> {
        let res = match self.client.call(op, args) {
            Ok(r) => r,
            Err(e) => {
                if let CallError::Remote { code, message } = &e {
                    self.note_refusal(code, message);
                }
                return Err(call_error_text(&e));
            }
        };
        if CHANGING_OPS.contains(&op) {
            lock(&self.first_before)
                .get_or_insert_with(|| res["before"].as_str().map(str::to_string));
            if res["changed"] != json!(false) {
                self.changes.fetch_add(1, Ordering::SeqCst);
            }
        }
        if let (Some(file), Some(sha)) = (
            res["snapshot"]["file"].as_str(),
            res["snapshot"]["sha256"].as_str(),
        ) {
            lock(&self.snapshots).push(SnapRef {
                op: op.to_string(),
                file: file.to_string(),
                sha256: sha.to_string(),
                before: res["before"].as_str().map(str::to_string),
            });
        }
        Ok(res)
    }

    /// Ветка раздела выгружается один раз за сеанс помощника, до первого изменения в ней. Раздела нет — выгружать
    /// нечего; ветка закрыта для выгрузки (содержит защищённые разделы или не из списка помощника) — остаётся снимок
    /// значения.
    fn ensure_export(&self, hive: Hive, path: &str) -> Result<(), String> {
        let key = format!("{}\\{}", hive.tag(), lower(path));
        if lock(&self.client.exported).contains(&key) {
            return Ok(());
        }
        match self.client.call(
            "export_registry_branch",
            json!({"hive": hive.tag(), "path": path}),
        ) {
            Ok(res) => {
                if let Some(file) = res["file"].as_str() {
                    lock(&self.exports).push(file.to_string());
                }
            }
            Err(CallError::Remote { code, .. })
                if code == PROTECTED_TARGET_CODE || code == CODE_NOT_ALLOWED => {}
            Err(e) => {
                return Err(format!(
                    "страховка ветки не записана, ничего не изменено: {}",
                    call_error_text(&e)
                ))
            }
        }
        lock(&self.client.exported).insert(key);
        Ok(())
    }

    pub(crate) fn first_snapshot(&self) -> Option<SnapRef> {
        lock(&self.snapshots).first().cloned()
    }

    pub(crate) fn first_export(&self) -> Option<String> {
        lock(&self.exports).first().cloned()
    }

    /// «До», которое сообщил помощник (`None` — изменяющих операций не было).
    pub(crate) fn first_before(&self) -> Option<Option<String>> {
        lock(&self.first_before).clone()
    }

    pub(crate) fn changes(&self) -> u64 {
        self.changes.load(Ordering::SeqCst)
    }

    /// Отказ по правилам как причина шага: deny-list — 422 `protected_target`, allow-list помощника — 422 `not_allowed`.
    pub(super) fn refusal_fail(&self) -> Option<StepFail> {
        lock(&self.refusal).as_ref().map(|(code, message)| {
            if *code == PROTECTED_TARGET_CODE {
                StepFail::Protected
            } else {
                StepFail::NotAllowed(message.clone())
            }
        })
    }
}

impl SystemOps for HelperOps<'_> {
    fn is_windows(&self) -> bool {
        self.base.is_windows()
    }
    fn passport(&self) -> super::passport::Passport {
        self.base.passport()
    }
    fn is_elevated(&self) -> bool {
        true
    }
    fn read_registry(
        &self,
        hive: &str,
        path: &str,
        name: &str,
    ) -> Result<Option<RegValue>, String> {
        self.base.read_registry(hive, path, name)
    }
    fn write_registry(
        &self,
        hive: &str,
        path: &str,
        name: &str,
        value: Option<&RegValue>,
    ) -> Result<(), String> {
        if registry_write_protected(hive, path, name, value) {
            self.note_refusal(PROTECTED_TARGET_CODE, PROTECTED_TARGET_RU);
            return Err(PROTECTED_TARGET_RU.to_string());
        }
        // Настройки пользователя (HKCU) узел пишет сам, своими правами: помощник их не принимает вовсе.
        if hive.eq_ignore_ascii_case("HKCU") || hive.eq_ignore_ascii_case("HKEY_CURRENT_USER") {
            return self.base.write_registry(hive, path, name, value);
        }
        let hive = match parse_hive(&hive.to_ascii_uppercase()) {
            Ok(h) => h,
            Err(e) => return Err(e.message),
        };
        let (op, args) = match value {
            None => (
                "registry_delete_value",
                json!({"hive": hive.tag(), "path": path, "name": name}),
            ),
            Some(v) if v.kind == RegKind::Dword => {
                let data: u32 = v
                    .data
                    .trim()
                    .parse()
                    .map_err(|_| "DWORD не число".to_string())?;
                (
                    "registry_set_dword",
                    json!({"hive": hive.tag(), "path": path, "name": name, "data": data}),
                )
            }
            Some(v) if matches!(v.kind, RegKind::Sz | RegKind::ExpandSz) => (
                "registry_set_string",
                json!({"hive": hive.tag(), "path": path, "name": name, "data": v.data, "expand": v.kind == RegKind::ExpandSz}),
            ),
            Some(v) => {
                return Err(format!(
                    "значение типа {} помощник не записывает",
                    v.kind.reg_type()
                ))
            }
        };
        self.ensure_export(hive, path)?;
        self.call(op, args).map(|_| ())
    }
    fn run_command(&self, argv: &[&str]) -> Result<(), String> {
        if command_protected(argv) {
            return Err(PROTECTED_TARGET_RU.to_string());
        }
        let program = argv.first().and_then(|p| program_name(p));
        let (op, args) = match (program.as_deref(), &argv[1..]) {
            (Some("sc"), [sub, name, eq, start])
                if sub.eq_ignore_ascii_case("config") && eq.eq_ignore_ascii_case("start=") =>
            {
                (
                    "service_set_start",
                    json!({"name": name, "start": start.to_ascii_lowercase()}),
                )
            }
            (Some("sc"), [sub, name]) if sub.eq_ignore_ascii_case("stop") => {
                ("service_stop", json!({"name": name}))
            }
            (Some("sc"), [sub, name]) if sub.eq_ignore_ascii_case("start") => {
                ("service_start", json!({"name": name}))
            }
            (Some("powercfg"), [h, state]) if h.eq_ignore_ascii_case("/h") => (
                "hibernation_set",
                json!({"enabled": state.eq_ignore_ascii_case("on")}),
            ),
            _ => return Err("эту команду помощник не выполняет".to_string()),
        };
        self.call(op, args).map(|_| ())
    }
    fn service_info(&self, name: &str) -> Result<ServiceInfo, String> {
        self.base.service_info(name)
    }
    fn hibernate_enabled(&self) -> Result<bool, String> {
        self.base.hibernate_enabled()
    }
    fn battery(&self) -> PowerReading {
        self.base.battery()
    }
    fn problem_devices(&self) -> Result<Vec<(String, String, String)>, String> {
        self.base.problem_devices()
    }
}

/// Подписываемая часть записи журнала, применённой через помощника (JSON-массив: границы полей однозначны). В неё
/// входят номер записи, твик, сеанс узла, `via`, «до» и ссылка на снимок (если он есть): изменить любое из них, не
/// сломав подпись, нельзя.
///
/// Чего подпись НЕ даёт (честно): ключ узла лежит в той же базе, что и журнал, поэтому тот, кто может писать в базу
/// (процесс того же пользователя), может и переподписать запись. Подпись обнаруживает случайную порчу, ошибки кода и
/// правки базы «вручную» без ключа, но не защищает от того, кто пишет в базу. Граница безопасности — allow-list внутри
/// помощника ([`HELPER_ALLOW`]): какой бы ни была запись журнала, откат через помощника возможен только для целей из
/// списка и только к допустимым значениям.
pub(crate) fn journal_sig_message(
    journal_id: i64,
    tweak_id: &str,
    session: &str,
    via: &str,
    before: Option<&str>,
    file: Option<&str>,
    sha256: Option<&str>,
) -> Vec<u8> {
    serde_json::to_vec(&json!([
        JOURNAL_SIG_LABEL,
        journal_id,
        tweak_id,
        session,
        via,
        before,
        file,
        sha256
    ]))
    .unwrap_or_default()
}

/// После применения через помощника: «до» — то, что помощник прочитал прямо перед первой изменяющей операцией (оно
/// точнее чтения узла; изменений не было — чтение узла), ссылка на снимок с SHA-256 и подпись ключом узла (всегда,
/// даже без снимка). Возвращает «до», записанное в журнал; ошибка записи — ошибка шага (изменение уже сделано).
pub(crate) fn attach_to_journal(
    node: &Arc<Node>,
    hops: &HelperOps,
    journal_id: i64,
    tweak: &Tweak,
    session: &str,
    node_before: &Option<String>,
) -> Result<Option<String>, String> {
    let snap = hops.first_snapshot();
    let before = hops.first_before().unwrap_or_else(|| node_before.clone());
    let file = snap.as_ref().map(|s| s.file.as_str());
    let sha = snap.as_ref().map(|s| s.sha256.as_str());
    let sk = crate::db::signing_key(&node.identity())
        .map_err(|e| format!("ключ узла недоступен: {}", e.message))?;
    let sig = crate::crypto::sign(
        &sk,
        &journal_sig_message(
            journal_id,
            tweak.id,
            session,
            "helper",
            before.as_deref(),
            file,
            sha,
        ),
    );
    let conn = node.db.lock().expect("db lock");
    let updated = conn
        .execute(
            "UPDATE syshelp_journal SET via = 'helper', before_value = ?2, snapshot_file = ?3, snapshot_sha256 = ?4,
             snapshot_sig = ?5, export_file = ?6 WHERE id = ?1",
            rusqlite::params![journal_id, before, file, sha, sig, hops.first_export()],
        )
        .map_err(|e| e.to_string())?;
    if updated != 1 {
        return Err("запись журнала не найдена".to_string());
    }
    Ok(before)
}

/// Запись журнала применённого твика (без фильтра по `via`: признак помощника тоже может быть подменён).
struct JournalEntry {
    id: i64,
    session: String,
    via: Option<String>,
    before: Option<String>,
    file: Option<String>,
    sha256: Option<String>,
    sig: Option<String>,
}

fn journal_entry(node: &Arc<Node>, tweak_id: &str) -> Option<JournalEntry> {
    let conn = node.db.lock().expect("db lock");
    conn.query_row(
        "SELECT j.id, j.session_id, j.via, j.before_value, j.snapshot_file, j.snapshot_sha256, j.snapshot_sig
         FROM syshelp_tweaks_state s JOIN syshelp_journal j ON j.id = s.journal_id WHERE s.tweak_id = ?1 AND s.enabled = 1",
        rusqlite::params![tweak_id],
        |r| {
            Ok(JournalEntry {
                id: r.get(0)?,
                session: r.get(1)?,
                via: r.get(2)?,
                before: r.get(3)?,
                file: r.get(4)?,
                sha256: r.get(5)?,
                sig: r.get(6)?,
            })
        },
    )
    .ok()
}

fn tampered() -> StepFail {
    StepFail::Refused(TAMPERED_RU.to_string(), TAMPERED_EN.to_string())
}

/// Откат через помощника. Запись журнала с признаком помощника (`via = 'helper'` или ссылка на снимок) должна быть
/// подписана ключом узла и совпадать с подписью, иначе — 409 без изменений. Значение реестра возвращается по снимку
/// (`restore_snapshot`): помощник сверяет SHA-256, владельца файла, цель (allow-list) и текущее значение сам. Снимка
/// нет (удалён, служба, гибернация) — откат по журналу операциями помощника; «до» значения реестра должно быть того
/// типа, что у твика.
pub(super) fn rollback_via_helper(
    node: &Arc<Node>,
    base: &dyn SystemOps,
    client: Arc<HelperClient>,
    tweak: &Tweak,
    before: &Option<String>,
) -> Result<Vec<String>, StepFail> {
    if let Some(e) = journal_entry(node, tweak.id) {
        let helper_row = e.via.as_deref() == Some("helper")
            || e.file.is_some()
            || e.sha256.is_some()
            || e.sig.is_some();
        if helper_row {
            let message = journal_sig_message(
                e.id,
                tweak.id,
                &e.session,
                "helper",
                e.before.as_deref(),
                e.file.as_deref(),
                e.sha256.as_deref(),
            );
            let signed = e.sig.as_deref().is_some_and(|sig| {
                crate::crypto::verify(&node.identity().public_key, &message, sig)
            });
            if !signed || e.before != *before {
                return Err(tampered());
            }
        }
        if let (TweakKind::Registry { .. }, Some(file), Some(sha)) =
            (&tweak.kind, &e.file, &e.sha256)
        {
            match client.call("restore_snapshot", json!({"file": file, "sha256": sha})) {
                Ok(_) => return Ok(Vec::new()),
                Err(CallError::Remote { code, message }) => match code.as_str() {
                    // Снимок удалён — откат по подписанной записи журнала (ниже).
                    CODE_NOT_FOUND => {}
                    PROTECTED_TARGET_CODE => return Err(StepFail::Protected),
                    CODE_NOT_ALLOWED => return Err(StepFail::NotAllowed(message)),
                    CODE_SNAPSHOT_MISMATCH | CODE_SNAPSHOT_UNTRUSTED => {
                        return Err(StepFail::Refused(
                            format!("{TAMPERED_RU} ({message})"),
                            TAMPERED_EN.to_string(),
                        ))
                    }
                    CODE_CONFLICT => {
                        return Err(StepFail::Refused(
                            format!("{CONFLICT_RU} ({message})"),
                            CONFLICT_EN.to_string(),
                        ))
                    }
                    _ => return Err(StepFail::Error(message)),
                },
                Err(e) => return Err(StepFail::Error(call_error_text(&e))),
            }
        }
    }
    if let (TweakKind::Registry { kind, .. }, Some(enc)) = (&tweak.kind, before) {
        if !super::registry_before(tweak, enc).is_some_and(|v| v.kind == *kind) {
            return Err(tampered());
        }
    }
    let hops = HelperOps::new(base, client);
    execute_restore(&hops, tweak, before).map_err(|fail| hops.refusal_fail().unwrap_or(fail))
}

/// Вход процесса помощника — до запуска tokio и всего остального (`main`): если это `dpp.exe syshelp-helper --handoff
/// <файл> --sha256 <hex>`, процесс сразу ограничивает поиск DLL папкой System32, проверяет, что его exe в защищённой
/// папке, и работает помощником; возвращает код завершения. Иначе — `None` (обычный запуск).
pub fn early_helper_entry() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new(HELPER_SUBCOMMAND)) {
        return None;
    }
    #[cfg(windows)]
    {
        win::harden_dll_search();
        let rest: Vec<std::ffi::OsString> = args.collect();
        let (handoff, sha) = match rest.as_slice() {
            [f1, path, f2, sha] if f1 == "--handoff" && f2 == "--sha256" => (
                std::path::PathBuf::from(path),
                sha.to_string_lossy().to_string(),
            ),
            _ => {
                eprintln!("syshelp-helper: ожидается ровно --handoff <файл> --sha256 <hex>");
                return Some(EXIT_BAD_HANDOFF);
            }
        };
        Some(win::run_helper(&handoff, &sha))
    }
    #[cfg(not(windows))]
    {
        let _ = args;
        eprintln!("syshelp-helper: недоступно, помощник «Мой ПК» есть только в Windows");
        Some(EXIT_UNSUPPORTED)
    }
}

/// Подкоманда процесса помощника (скрытая, только для запуска узлом через UAC).
pub(crate) const HELPER_SUBCOMMAND: &str = "syshelp-helper";
