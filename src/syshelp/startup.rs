//! «Мой ПК»: автозагрузка и службы. Список только читается; отключение идёт обычным механизмом твиков (журнал,
//! откат, deny-list). Идентификатор пункта сам описывает цель, поэтому откат работает и после перезапуска узла:
//! `startup.<место>.<имя>` — пометка «выключено» в `StartupApproved` (как в Диспетчере задач, сама запись
//! автозапуска остаётся), `service.<имя>` — тип запуска службы. Применить можно только то, что есть в последнем
//! списке и помечено как отключаемое.

use super::{powershell_argv, tweak_protected, RegKind, Risk, Tweak, TweakKind, WindowsOps};
use crate::{AppError, AppResult};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

/// Только одинарные кавычки: двойные при передаче через `-Command` теряются.
pub(super) const STARTUP_PS: &str = r#"[Console]::OutputEncoding=[Text.Encoding]::UTF8
$r = @{ run = @(); tasks = @(); services = @(); errors = @() }
$cv = 'Software\Microsoft\Windows\CurrentVersion'
function Test-On($hive, $sub, $name) {
  try {
    $k = Get-Item -LiteralPath ($hive + ':\' + $cv + '\Explorer\StartupApproved\' + $sub) -ErrorAction Stop
    $v = $k.GetValue($name)
    if ($v -and $v.Length -gt 0) { return (($v[0] -band 1) -eq 0) }
  } catch {}
  return $true
}
function Get-Exe($line) {
  $t = [Environment]::ExpandEnvironmentVariables([string]$line)
  if ($t.StartsWith([string][char]34)) { return $t.Split([char]34)[1] }
  return ($t -split '(?<=\.exe)\s')[0]
}
function Get-Company($exe) {
  try {
    if (-not $exe -or $exe.StartsWith('\\')) { return '' }
    return [string](Get-Item -LiteralPath $exe -ErrorAction Stop).VersionInfo.CompanyName
  } catch { return '' }
}
$places = @(
  @{ loc = 'hkcu_run'; hive = 'HKCU'; key = 'HKCU:\' + $cv + '\Run'; sub = 'Run' },
  @{ loc = 'hklm_run'; hive = 'HKLM'; key = 'HKLM:\' + $cv + '\Run'; sub = 'Run' },
  @{ loc = 'hklm_run32'; hive = 'HKLM'; key = 'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run'; sub = 'Run32' }
)
foreach ($p in $places) {
  if (-not (Test-Path -LiteralPath $p.key)) { continue }
  try {
    $k = Get-Item -LiteralPath $p.key -ErrorAction Stop
    foreach ($n in $k.GetValueNames()) {
      if ($n) {
        $c = [string]$k.GetValue($n)
        $r.run += @{ loc = $p.loc; name = [string]$n; command = $c; company = (Get-Company (Get-Exe $c)); enabled = (Test-On $p.hive $p.sub $n) }
      }
    }
  } catch { $r.errors += $p.loc }
}
$shell = New-Object -ComObject WScript.Shell
foreach ($p in @(@{ loc = 'hkcu_folder'; hive = 'HKCU'; dir = [Environment]::GetFolderPath('Startup') }, @{ loc = 'hklm_folder'; hive = 'HKLM'; dir = [Environment]::GetFolderPath('CommonStartup') })) {
  if (-not $p.dir) { continue }
  try {
    Get-ChildItem -LiteralPath $p.dir -File -ErrorAction Stop | Where-Object { $_.Name -ne 'desktop.ini' } | ForEach-Object {
      $target = $_.FullName
      if ($_.Extension -eq '.lnk') { $t = $shell.CreateShortcut($_.FullName).TargetPath; if ($t) { $target = $t } }
      $r.run += @{ loc = $p.loc; name = [string]$_.Name; command = [string]$target; company = (Get-Company $target); enabled = (Test-On $p.hive 'StartupFolder' $_.Name) }
    }
  } catch { $r.errors += $p.loc }
}
try {
  Get-ScheduledTask -ErrorAction Stop | Where-Object { $_.TaskPath -notlike '\Microsoft\*' -and ($_.Triggers | Where-Object { $_.CimClass.CimClassName -in 'MSFT_TaskLogonTrigger','MSFT_TaskBootTrigger' }) } | ForEach-Object {
    $a = $_.Actions | Select-Object -First 1
    $r.tasks += @{ name = [string]$_.TaskName; command = [string]$a.Execute; enabled = ([string]$_.State -ne 'Disabled') }
  }
} catch { $r.errors += 'tasks' }
try {
  Get-CimInstance Win32_Service -Filter 'StartMode=''Auto''' -ErrorAction Stop | ForEach-Object {
    $path = [string]$_.PathName
    $r.services += @{ name = [string]$_.Name; title = [string]$_.DisplayName; command = $path; company = (Get-Company (Get-Exe $path)); running = ($_.State -eq 'Running') }
  }
} catch { $r.errors += 'services' }
ConvertTo-Json -Compress -Depth 4 $r"#;

/// Пометка «выключено» в `StartupApproved`: первый байт 3, дальше время отключения (нули — неизвестно).
const DISABLED_MARK: &str = "030000000000000000000000";

/// `место`, куст, раздел пометок.
const PLACES: &[(&str, &str, &str)] = &[
    (
        "hkcu_run",
        "HKCU",
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
    ),
    (
        "hkcu_folder",
        "HKCU",
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder",
    ),
    (
        "hklm_run",
        "HKLM",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
    ),
    (
        "hklm_run32",
        "HKLM",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32",
    ),
    (
        "hklm_folder",
        "HKLM",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder",
    ),
];

/// Части названий и издателей защитных и корпоративных программ (защита, VPN, управление компьютером): их запуск не
/// предлагается отключать.
const SECURITY_MARKS: &[&str] = &[
    // антивирусы и защита рабочих мест
    "antivirus",
    "defender",
    "securityhealth",
    "firewall",
    "kaspersky",
    "avast",
    "avg technologies",
    "bitdefender",
    "mcafee",
    "trellix",
    "norton",
    "symantec",
    "sophos",
    "crowdstrike",
    "sentinel",
    "trend micro",
    "malwarebytes",
    "doctor web",
    "drweb",
    "avira",
    "f-secure",
    "withsecure",
    "comodo",
    "webroot",
    "cylance",
    "cybereason",
    "cortex xdr",
    "palo alto",
    "carbon black",
    "elastic agent",
    "elastic-agent",
    "elastic endpoint",
    "elastic-endpoint",
    "elasticendpoint",
    "\\elastic\\agent",
    "\\elastic\\endpoint",
    // наблюдение и поиск уязвимостей
    "tanium",
    "qualys",
    "rapid7",
    "wazuh",
    "osquery",
    "sysmon",
    "splunkforwarder",
    "proofpoint",
    "forcepoint",
    "digital guardian",
    "beyondtrust",
    "cyberark",
    // VPN и корпоративный доступ
    "globalprotect",
    "pangps",
    "pangpa",
    "netskope",
    "stagentsvc",
    "stagentui",
    "zscaler",
    "check point",
    "tracsrvwrapper",
    "anyconnect",
    "cisco secure",
    "cisco umbrella",
    "pulse secure",
    "pulsesecure",
    "sonicwall",
    "citrix secure access",
    "openvpn",
    "wireguard",
    // управление компьютером из организации
    "airwatch",
    "workspace one",
    "ccmexec",
    "configuration manager",
    "manageengine",
    "bigfix",
];

/// Короткие названия, которые встречаются внутри обычных слов («reset», «preset», «logdata»): считаются только в
/// начале слова.
const SECURITY_WORDS: &[&str] = &[
    "eset", "forti", "intune", "ivanti", "jamf", "kace", "gdata", "g data",
];

/// `low` — текст пункта в нижнем регистре.
fn is_security(low: &str) -> bool {
    SECURITY_MARKS.iter().any(|m| low.contains(m))
        || SECURITY_WORDS.iter().any(|w| {
            low.match_indices(w)
                .any(|(i, _)| !low[..i].ends_with(char::is_alphabetic))
        })
}

/// Предел динамических пунктов: они живут до конца процесса.
const MAX_DYNAMIC: usize = 2000;

#[derive(Default, Clone)]
struct Listed {
    path: Option<PathBuf>,
    /// Предложено ли отключение.
    can_disable: bool,
}

fn listed() -> MutexGuard<'static, HashMap<String, Listed>> {
    static LISTED: std::sync::OnceLock<Mutex<HashMap<String, Listed>>> = std::sync::OnceLock::new();
    LISTED
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

pub(super) fn is_dynamic(id: &str) -> bool {
    id.starts_with("startup.") || id.starts_with("service.")
}

fn name_ok(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= 255
        && !name.starts_with(['/', '-'])
        && !name.chars().any(char::is_control)
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn build(id: &str) -> Option<Tweak> {
    if let Some(name) = id.strip_prefix("service.") {
        if !name_ok(name) || name.contains(['\\', '/', '"']) {
            return None;
        }
        return Some(Tweak {
            id: leak(id.to_string()),
            title: leak(format!("Служба: {name}")),
            title_en: leak(format!("Service: {name}")),
            what: "Служба переводится в отключённые и останавливается.",
            what_en: "The service is stopped and set to disabled.",
            benefit: "Меньше фоновой нагрузки и быстрее запуск.",
            benefit_en: "Less background load and a faster start.",
            risk: Risk::High,
            risk_note: "Программа, которой принадлежит служба, может перестать обновляться или работать; откат возвращает прежний тип запуска.",
            risk_note_en: "The program that owns the service may stop updating or working; rollback restores the previous start type.",
            caveat: "",
            caveat_en: "",
            reversible: true,
            duration_secs: 20,
            kind: TweakKind::Service {
                name: leak(name.to_string()),
            },
        });
    }
    let (loc, name) = id.strip_prefix("startup.")?.split_once('.')?;
    let (_, hive, path) = PLACES.iter().find(|p| p.0 == loc)?;
    if !name_ok(name) {
        return None;
    }
    Some(Tweak {
        id: leak(id.to_string()),
        title: leak(format!("Автозагрузка: {name}")),
        title_en: leak(format!("Startup: {name}")),
        what: "Программа помечается выключенной в автозагрузке, как в Диспетчере задач. Сама программа и запись остаются.",
        what_en: "The program is marked as disabled at startup, as Task Manager does. The program and its entry stay.",
        benefit: "Компьютер быстрее загружается.",
        benefit_en: "The computer starts faster.",
        risk: Risk::Low,
        risk_note: "Программа не запустится сама при входе; запустить вручную можно как обычно.",
        risk_note_en: "The program will not start by itself at sign-in; you can still start it by hand.",
        caveat: "",
        caveat_en: "",
        reversible: true,
        duration_secs: 5,
        kind: TweakKind::Registry {
            hive,
            path,
            name: leak(name.to_string()),
            kind: RegKind::Binary,
            on: DISABLED_MARK,
        },
    })
}

/// Твик для пункта списка; `None` — это не пункт автозагрузки или имя непригодно.
pub(super) fn dynamic_tweak(id: &str) -> Option<&'static Tweak> {
    static MADE: std::sync::OnceLock<Mutex<HashMap<String, &'static Tweak>>> =
        std::sync::OnceLock::new();
    if !is_dynamic(id) {
        return None;
    }
    let mut made = MADE
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(t) = made.get(id) {
        return Some(t);
    }
    if made.len() >= MAX_DYNAMIC {
        return None;
    }
    let t: &'static Tweak = Box::leak(Box::new(build(id)?));
    made.insert(id.to_string(), t);
    Some(t)
}

/// Применение и предпросмотр — только для пунктов из последнего списка: произвольную службу или значение по id
/// из запроса отключить нельзя. Откат сюда не заходит (ему достаточно записи журнала).
pub(super) fn refuse_unlisted(id: &str) -> AppResult<()> {
    if is_dynamic(id) && !listed().get(id).is_some_and(|l| l.can_disable) {
        return Err(AppError::not_found(
            "this item is not in the current list; refresh the list",
        ));
    }
    Ok(())
}

/// Путь программы из строки запуска (для кнопки «Показать в папке»; ничего не запускается).
fn program_path(command: &str) -> Option<PathBuf> {
    let c = expand_env(command.trim());
    let raw = match c.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?.to_string(),
        None => match c.to_ascii_lowercase().find(".exe") {
            Some(i) => c[..i + 4].to_string(),
            None => c.clone(),
        },
    };
    let p = PathBuf::from(raw);
    (p.is_absolute() && !p.to_string_lossy().starts_with(r"\\")).then_some(p)
}

fn expand_env(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        let Some(len) = rest[start + 1..].find('%') else {
            break;
        };
        out.push_str(&rest[..start]);
        match std::env::var(&rest[start + 1..start + 1 + len]) {
            Ok(v) => out.push_str(&v),
            Err(_) => out.push_str(&rest[start..start + len + 2]),
        }
        rest = &rest[start + len + 2..];
    }
    out.push_str(rest);
    out
}

/// Стоит ли пометка `StartupApproved` на «выключено»: младший бит первого байта (так читает и Диспетчер задач).
pub(super) fn marked_disabled(data: &str) -> bool {
    data.get(..2)
        .and_then(|b| u8::from_str_radix(b, 16).ok())
        .is_some_and(|b| b & 1 == 1)
}

/// Почему пункт нельзя отключить отсюда (`None` — можно).
fn blocked(id: &str, text: &str, service_command: Option<&str>) -> Option<&'static str> {
    let low = text.to_lowercase();
    if low.contains("multistation") || low.contains("dpp.exe") {
        return Some("self");
    }
    if is_security(&low) {
        return Some("security");
    }
    let Some(tweak) = dynamic_tweak(id) else {
        return Some("unsupported");
    };
    if tweak_protected(tweak) {
        return Some("protected");
    }
    // Службы самой Windows (svchost и всё из её папки) не предлагаются.
    if let Some(cmd) = service_command {
        let c = cmd.to_lowercase().replace('/', "\\");
        if c.is_empty()
            || c.contains("\\windows\\")
            || c.contains("%systemroot%")
            || c.contains("%windir%")
            || c.starts_with("system32\\")
        {
            return Some("system");
        }
    }
    None
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

/// Разбор ответа скрипта в список; заодно запоминается, что из него можно отключать.
pub(super) fn parse_inventory(raw: &Value, elevated: bool) -> Value {
    let mut known: HashMap<String, Listed> = HashMap::new();
    let mut items: Vec<Value> = Vec::new();
    let empty = Vec::new();
    let list = |key: &str| raw[key].as_array().unwrap_or(&empty).clone();
    let mut push = |kind: &str,
                    id: Option<String>,
                    name: &str,
                    command: &str,
                    enabled: bool,
                    reason: Option<&'static str>,
                    needs_admin: bool| {
        let path = program_path(command);
        let key = id.clone().unwrap_or_else(|| format!("{kind}.{name}"));
        // Пункт без возможности отключения тоже запоминается: его папку можно открыть.
        known.insert(
            key.clone(),
            Listed {
                path: path.clone(),
                can_disable: id.is_some() && reason.is_none(),
            },
        );
        items.push(json!({
            "key": key,
            "id": id.filter(|_| reason.is_none()),
            "kind": kind,
            "name": name,
            "command": command,
            "enabled": enabled,
            "reason": reason,
            "needs_admin": needs_admin && !elevated,
            "has_folder": path.is_some(),
        }));
    };
    for e in list("run") {
        let (loc, name, command) = (text(&e, "loc"), text(&e, "name"), text(&e, "command"));
        let id = format!("startup.{loc}.{name}");
        let all = format!("{name} {command} {}", text(&e, "company"));
        let reason = blocked(&id, &all, None);
        push(
            "startup",
            Some(id),
            name,
            command,
            e["enabled"].as_bool().unwrap_or(true),
            reason,
            !loc.starts_with("hkcu"),
        );
    }
    for e in list("services") {
        let (name, command) = (text(&e, "name"), text(&e, "command"));
        let title = text(&e, "title");
        let id = format!("service.{name}");
        let all = format!("{name} {title} {command} {}", text(&e, "company"));
        let reason = blocked(&id, &all, Some(command));
        let shown = if title.is_empty() { name } else { title };
        push("service", Some(id), shown, command, true, reason, true);
    }
    for e in list("tasks") {
        let name = text(&e, "name");
        push(
            "task",
            None,
            name,
            text(&e, "command"),
            e["enabled"].as_bool().unwrap_or(true),
            Some("task"),
            false,
        );
    }
    *listed() = known;
    json!({
        "supported": true,
        "elevated": elevated,
        "incomplete": raw["errors"].as_array().is_some_and(|e| !e.is_empty()),
        "items": items,
    })
}

/// Список автозагрузки и автоматических служб. Только чтение.
pub fn inventory(elevated: bool) -> Value {
    if !cfg!(windows) {
        return json!({ "supported": false, "items": [] });
    }
    let raw = WindowsOps::output(&powershell_argv(STARTUP_PS))
        .ok()
        .and_then(|o| serde_json::from_slice::<Value>(&o.stdout).ok());
    match raw {
        Some(raw) => parse_inventory(&raw, elevated),
        None => json!({ "supported": true, "failed": true, "items": [] }),
    }
}

/// Папка программы пункта из последнего списка.
pub(super) fn file_of(key: &str) -> Option<PathBuf> {
    listed().get(key).and_then(|l| l.path.clone())
}

/// Список пунктов общий на процесс: тесты, которые его заменяют, идут по одному.
#[cfg(test)]
pub(super) static TEST_LIST: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        json!({
            "run": [
                { "loc": "hkcu_run", "name": "Chat App", "command": "\"C:\\Apps\\chat.exe\" --hidden", "enabled": true },
                { "loc": "hklm_run", "name": "SecurityHealth", "command": "%windir%\\system32\\SecurityHealthSystray.exe", "enabled": true },
                { "loc": "hkcu_run", "name": "MultiStation", "command": "C:\\x\\dpp.exe", "enabled": true }
            ],
            "services": [
                { "name": "VendorUpdater", "title": "Vendor Updater", "command": "C:\\Program Files\\Vendor\\u.exe", "company": "Vendor" },
                { "name": "Spooler", "title": "Print Spooler", "command": "C:\\Windows\\System32\\spoolsv.exe", "company": "Microsoft" },
                { "name": "WinDefend", "title": "x", "command": "C:\\ProgramData\\y.exe", "company": "" },
                { "name": "AvSvc", "title": "Some", "command": "C:\\Program Files\\A\\a.exe", "company": "Kaspersky Lab" }
            ],
            "tasks": [ { "name": "Updater", "command": "C:\\u.exe", "enabled": true } ],
            "errors": []
        })
    }

    #[test]
    fn only_third_party_items_can_be_disabled() {
        let _serial = TEST_LIST.lock().unwrap_or_else(|e| e.into_inner());
        let v = parse_inventory(&sample(), false);
        let items = v["items"].as_array().unwrap();
        let by = |name: &str| items.iter().find(|i| i["name"] == name).unwrap();
        assert_eq!(by("Chat App")["id"], "startup.hkcu_run.Chat App");
        assert_eq!(by("Chat App")["needs_admin"], false);
        assert_eq!(by("MultiStation")["reason"], "self");
        assert_eq!(by("SecurityHealth")["reason"], "security");
        assert_eq!(by("Vendor Updater")["id"], "service.VendorUpdater");
        assert_eq!(by("Vendor Updater")["needs_admin"], true);
        assert_eq!(by("Print Spooler")["reason"], "system");
        assert_eq!(by("x")["reason"], "protected");
        assert_eq!(by("Some")["reason"], "security");
        assert_eq!(by("Updater")["reason"], "task");
        for name in ["SecurityHealth", "Print Spooler", "x", "Some", "Updater"] {
            assert!(by(name)["id"].is_null(), "{name}");
        }
        assert!(refuse_unlisted("startup.hkcu_run.Chat App").is_ok());
        assert!(refuse_unlisted("service.Spooler").is_err());
        assert!(refuse_unlisted("service.NeverListed").is_err());
        assert!(refuse_unlisted("disable_game_bar").is_ok());
    }

    #[test]
    fn corporate_protection_is_recognised_by_name_path_or_publisher() {
        for protected in [
            r"c:\program files\palo alto networks\globalprotect\pangps.exe",
            "pangpa",
            "stagentui netskope, inc.",
            "trellix agent",
            "fortiedr collector",
            r"c:\program files\fortinet\forticlient\fortitray.exe",
            "tanium client",
            "qualys cloud agent",
            "rapid7 insight agent",
            "elastic agent",
            "check point endpoint security",
            "microsoft intune management extension",
            "egui eset, spol. s r.o.",
            r"c:\program files\eset\x.exe",
            "cisco anyconnect",
        ] {
            assert!(is_security(protected), "{protected}");
        }
        for ordinary in [
            "monitor reset tool",
            "presetmanager",
            r"c:\apps\logdata\sync.exe",
            "logging data collector",
            "comfortinput",
            "elasticsearch-like game",
        ] {
            assert!(!is_security(ordinary), "{ordinary}");
        }
    }

    #[test]
    fn publisher_of_a_startup_entry_protects_it() {
        let _serial = TEST_LIST.lock().unwrap_or_else(|e| e.into_inner());
        let v = parse_inventory(
            &json!({ "run": [
                { "loc": "hkcu_run", "name": "egui", "command": "C:\\x\\egui.exe", "company": "ESET", "enabled": true },
                { "loc": "hkcu_run", "name": "Preset", "command": "C:\\x\\preset.exe", "company": "Vendor", "enabled": true },
            ] }),
            false,
        );
        assert_eq!(v["items"][0]["reason"], "security");
        assert!(v["items"][1]["reason"].is_null());
        assert!(marked_disabled(DISABLED_MARK) && marked_disabled("0100AA"));
        assert!(!marked_disabled("020000000000000000000000") && !marked_disabled(""));
    }

    #[test]
    fn ids_describe_only_known_places_and_clean_names() {
        assert!(build("startup.hkcu_run.A.b c").is_some());
        assert!(build("startup.elsewhere.x").is_none());
        assert!(build("startup.hkcu_run./f").is_none());
        assert!(build(r"service.a\b").is_none());
        assert!(build("service.").is_none());
        let t = build("startup.hklm_folder.a.lnk").unwrap();
        assert!(t.needs_admin());
        assert!(!tweak_protected(&t));
        assert!(!super::super::command_protected(&powershell_argv(
            STARTUP_PS
        )));
        assert!(!STARTUP_PS.contains('"'));
    }

    #[test]
    fn program_path_comes_from_the_command_line() {
        let p = |s: &str| program_path(s).map(|p| p.to_string_lossy().into_owned());
        if cfg!(windows) {
            assert_eq!(p(r#""C:\A B\x.exe" -q"#).as_deref(), Some(r"C:\A B\x.exe"));
            assert_eq!(p(r"C:\A B\x.EXE /s").as_deref(), Some(r"C:\A B\x.EXE"));
            assert_eq!(p(r"\\host\share\x.exe"), None);
        }
        assert_eq!(p("relative.exe"), None);
    }
}
