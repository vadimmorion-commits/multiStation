//! Правило брандмауэра с правами администратора без помощника (программа в папке, куда пишет сам пользователь):
//! Windows показывает запрос UAC и запускает системный `powershell.exe` из System32 с командой, которую собрал сам
//! узел. Свой exe повышенным не запускается, по PATH ничего не ищется, текст команды от клиента не принимается.

use base64::engine::general_purpose::STANDARD;
use base64::Engine;

/// Чем кончился запуск.
#[derive(Debug, Clone, PartialEq, Eq)]
// Исходы запуска есть только на Windows; в других системах их никто не создаёт.
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Outcome {
    /// Команда выполнена, PowerShell вернул код 0.
    Done,
    /// В окне UAC отказались (или Windows закрыла его сама).
    Cancelled,
    /// PowerShell вернул другой код: правило не создано.
    Failed(u32),
    /// Команда запущена, но не закончилась за отведённое время: результат неизвестен.
    TimedOut,
    /// Запустить не удалось (причина) — в том числе не Windows.
    NotStarted(String),
}

/// Сценарий целиком: модули грузятся только из папки самого PowerShell (переменную окружения пользователя
/// повышенный процесс не наследует), любая ошибка команды даёт код 1.
pub(crate) fn script(command: &str) -> String {
    format!(
        "$env:PSModulePath = \"$PSHOME\\Modules\"; $ErrorActionPreference = 'Stop'; \
         try {{ {command}; exit 0 }} catch {{ exit 1 }}"
    )
}

/// Параметры `powershell.exe`: сценарий уходит как `-EncodedCommand` (UTF-16LE в base64), поэтому кавычки, пробелы
/// и прочие знаки пути не разбираются командной строкой.
pub(crate) fn parameters(command: &str) -> String {
    let utf16: Vec<u8> = script(command)
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    format!(
        "-NoProfile -NonInteractive -EncodedCommand {}",
        STANDARD.encode(utf16)
    )
}

/// Запускает команду с правами администратора и ждёт результата. Вызов блокирующий.
#[cfg(all(windows, not(test)))]
pub(crate) fn run(command: &str) -> Outcome {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_CANCELLED, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
        SEE_MASK_UNICODE, SHELLEXECUTEINFOW,
    };

    /// Сколько ждём саму команду после ответа в окне UAC.
    const WAIT_MS: u32 = 90_000;

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    let mut buf = [0u16; 260];
    // SAFETY: буфер и его длина соответствуют друг другу.
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return Outcome::NotStarted("не найдена папка System32".to_string());
    }
    let system32 = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..n]));
    let powershell = system32.join(r"WindowsPowerShell\v1.0\powershell.exe");

    let verb = wide("runas".as_ref());
    let file = wide(powershell.as_os_str());
    let params = wide(parameters(command).as_ref());
    let dir = wide(system32.as_os_str());
    // SAFETY: структура из указателей и чисел, нули допустимы.
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    info.fMask =
        SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI | SEE_MASK_UNICODE;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = params.as_ptr();
    info.lpDirectory = dir.as_ptr();
    info.nShow = 0; // SW_HIDE
                    // SAFETY: COM для оболочки в этом потоке; освобождается, только если инициализация удалась.
    let hr = unsafe {
        CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        )
    };
    // SAFETY: структура заполнена, строки живут до конца вызова. Вызов ждёт ответа в окне UAC.
    let ok = unsafe { ShellExecuteExW(&mut info) };
    // SAFETY: без параметров; читается сразу после неудачного вызова.
    let error = (ok == 0).then(|| unsafe { GetLastError() });
    if hr >= 0 {
        // SAFETY: пара к успешному CoInitializeEx.
        unsafe { CoUninitialize() };
    }
    match error {
        Some(ERROR_CANCELLED) => return Outcome::Cancelled,
        Some(code) => return Outcome::NotStarted(format!("ошибка Windows {code}")),
        None => {}
    }
    if info.hProcess.is_null() {
        return Outcome::NotStarted("Windows не вернула запущенный процесс".to_string());
    }
    // SAFETY: дескриптор процесса получен от ShellExecuteExW и закрывается один раз.
    unsafe {
        let outcome = if WaitForSingleObject(info.hProcess, WAIT_MS) == WAIT_OBJECT_0 {
            let mut code = 1u32;
            match GetExitCodeProcess(info.hProcess, &mut code) {
                0 => Outcome::TimedOut,
                _ if code == 0 => Outcome::Done,
                _ => Outcome::Failed(code),
            }
        } else {
            Outcome::TimedOut
        };
        CloseHandle(info.hProcess);
        outcome
    }
}

/// В тестах и не на Windows окно UAC не показывается никогда.
#[cfg(any(test, not(windows)))]
pub(crate) fn run(command: &str) -> Outcome {
    let _ = parameters(command);
    Outcome::NotStarted("запуск с правами администратора здесь недоступен".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(params: &str) -> String {
        let encoded = params.rsplit(' ').next().unwrap();
        let bytes = STANDARD.decode(encoded).unwrap();
        let units: Vec<u16> = bytes
            .chunks(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16(&units).unwrap()
    }

    #[test]
    fn command_line_carries_only_fixed_switches_and_base64() {
        let exe = r#"C:\Пап ка\it's "x" & calc ‘y’\dpp.exe"#;
        let command = crate::api::lan_firewall_command(4000, 43100, Some(exe));
        let params = parameters(&command);
        let parts: Vec<&str> = params.split(' ').collect();
        assert_eq!(
            &parts[..3],
            &["-NoProfile", "-NonInteractive", "-EncodedCommand"]
        );
        assert_eq!(parts.len(), 4);
        assert!(parts[3]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c)));
        let text = decode(&params);
        assert_eq!(text, script(&command));
        assert!(text.contains(&crate::api::ps_single_quoted(exe)));
        assert!(text.starts_with("$env:PSModulePath = \"$PSHOME\\Modules\"; "));
        assert!(text.ends_with("; exit 0 } catch { exit 1 }"));
    }

    #[test]
    fn tests_never_reach_uac() {
        assert!(matches!(run("Get-Date"), Outcome::NotStarted(_)));
    }
}
