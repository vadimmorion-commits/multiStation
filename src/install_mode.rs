//! Режим установки на Windows (волна 5, блок 28): установка в Program Files установщиком Inno Setup
//! (`installer/multistation.iss`), прежняя установка 0.2.x в `%LOCALAPPDATA%\MultiStation` и запуск без установки
//! (portable).
//!
//! - **Установленная** (`installed`): папка exe совпадает с `HKLM\Software\MultiStation\InstallDir`, которую пишет
//!   установщик (пользователь без прав администратора её не подделает). Данные — `%LOCALAPPDATA%\MultiStation\data`
//!   (то же место, что у 0.2.x, поэтому перенос данных не нужен), обновление — только через подписанный установщик
//!   с окном UAC: в Program Files без прав писать нельзя.
//! - **Прежняя** (`legacy`): exe лежит в `%LOCALAPPDATA%\MultiStation` (установка `install.cmd` или самоустановка 0.2.x).
//!   Работает как раньше (обновление заменой файла), показывает предложение установить программу.
//! - **Portable**: exe в любой другой папке. Запуск без параметров берёт данные из `data` рядом с exe, явный `ui`/`serve`
//!   без `--data-dir` — из `data` в текущей папке (как раньше). С установленной версией данные не смешиваются.
//! - **Другая система** (`other`): Linux, macOS, Android — режима установки нет.
//!
//! Запуск установщика ([`run_installer`]) — защита от подмены файла между проверкой и запуском: файл записывается,
//! открывается без разделения записи и удаления, содержимое заново хешируется через этот дескриптор и сравнивается
//! с подписанным манифестом, а процесс установщика создаётся (без повышения прав) с наследованием ровно этого
//! дескриптора. Inno Setup сам запрашивает UAC и перезапускает тот же файл с правами; пока жив неповышенный процесс
//! установщика (вся установка), файл нельзя изменить, переименовать или удалить. Узел выключается, только когда
//! установщик сообщил именованным событием, что установка началась (`PrepareToInstall`); отмена в окне UAC оставляет
//! узел работать.

use crate::db::Node;
use crate::error::{AppError, AppResult};
use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Имя папки программы и данных (`%ProgramFiles%\MultiStation`, `%LOCALAPPDATA%\MultiStation`).
pub const APP_DIR: &str = "MultiStation";
/// Ключ HKLM (64-битное представление), который пишет установщик: значение `InstallDir` — папка программы.
pub const REGISTRY_KEY: &str = r"Software\MultiStation";
pub const REGISTRY_VALUE: &str = "InstallDir";
/// Предупреждение о работе без установки показано и закрыто (значение — режим, для которого закрыто).
pub const NOTICE_SETTING: &str = "install_notice_seen";
/// Файл установщика в релизе: `MultiStation-Setup-<версия>.exe`.
pub const SETUP_PREFIX: &str = "MultiStation-Setup-";
/// Файлы прежней установки рядом с её exe (данные `data\` не трогаются: это папка данных установленной версии).
const LEGACY_FILES: [&str; 7] = [
    "dpp.exe",
    "dpp.exe.old",
    "install.cmd",
    "uninstall.cmd",
    "README.txt",
    crate::release::MANIFEST_FILE,
    crate::release::SIGNATURE_FILE,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallMode {
    Installed,
    Legacy,
    Portable,
    Other,
}

impl InstallMode {
    pub fn as_str(self) -> &'static str {
        match self {
            InstallMode::Installed => "installed",
            InstallMode::Legacy => "legacy",
            InstallMode::Portable => "portable",
            InstallMode::Other => "other",
        }
    }
}

/// Путь Windows для сравнения как строка: без `\\?\`, `/` → `\`, без завершающих разделителей, без учёта регистра.
/// Работает одинаково на любой ОС (тесты CI идут на Linux).
pub fn norm_win_path(p: &str) -> String {
    let s = p.strip_prefix(r"\\?\").unwrap_or(p).replace('/', "\\");
    s.trim_end_matches('\\').to_lowercase()
}

/// Режим по папке exe, папке из реестра установщика и `%LOCALAPPDATA%`.
pub fn classify(
    exe_dir: &str,
    registered: Option<&str>,
    local_app_data: Option<&str>,
) -> InstallMode {
    let dir = norm_win_path(exe_dir);
    if dir.is_empty() {
        return InstallMode::Portable;
    }
    if registered
        .map(norm_win_path)
        .is_some_and(|r| !r.is_empty() && r == dir)
    {
        return InstallMode::Installed;
    }
    if let Some(lad) = local_app_data.filter(|l| !l.trim().is_empty()) {
        if norm_win_path(&format!("{lad}\\{APP_DIR}")) == dir {
            return InstallMode::Legacy;
        }
    }
    InstallMode::Portable
}

fn exe_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
    exe.parent().map(Path::to_path_buf)
}

fn local_app_data() -> Option<String> {
    std::env::var("LOCALAPPDATA")
        .ok()
        .filter(|v| !v.trim().is_empty())
}

/// Режим этого процесса (определяется один раз).
pub fn current() -> InstallMode {
    static MODE: OnceLock<InstallMode> = OnceLock::new();
    *MODE.get_or_init(|| {
        if !cfg!(windows) {
            return InstallMode::Other;
        }
        let Some(dir) = exe_dir() else {
            return InstallMode::Portable;
        };
        let registered = registered_install_dir().map(|r| {
            let p = PathBuf::from(&r);
            std::fs::canonicalize(&p)
                .map(|c| c.to_string_lossy().to_string())
                .unwrap_or(r)
        });
        classify(
            &dir.to_string_lossy(),
            registered.as_deref(),
            local_app_data().as_deref(),
        )
    })
}

/// Папка данных установленной версии: `%LOCALAPPDATA%\MultiStation\data`.
pub fn installed_data_dir_in(local_app_data: &str) -> PathBuf {
    PathBuf::from(local_app_data).join(APP_DIR).join("data")
}

/// Папка данных для `ui`/`serve`/`info` без `--data-dir`: у установленной — в профиле пользователя (в папку программы
/// писать нельзя), иначе `data` в текущей папке, как было всегда.
pub fn default_data_dir() -> PathBuf {
    if current() == InstallMode::Installed {
        if let Some(lad) = local_app_data() {
            return installed_data_dir_in(&lad);
        }
    }
    PathBuf::from("data")
}

/// Папка данных при запуске без параметров (двойной щелчок): установленная — как [`default_data_dir`], прежняя и
/// portable — `data` рядом с exe (у прежней это и есть её папка данных).
pub fn launch_data_dir() -> PathBuf {
    match current() {
        InstallMode::Installed => default_data_dir(),
        _ => exe_dir()
            .map(|d| d.join("data"))
            .unwrap_or_else(|| PathBuf::from("data")),
    }
}

/// Свежескачанный `exe`, запущенный двойным щелчком при уже установленной программе, не должен открывать пустую
/// копию: открываем установленную. Копия со своей папкой `data` рядом (сознательный portable, флешка) работает сама.
pub fn should_open_installed(mode: InstallMode, has_own_data: bool, installed: bool) -> bool {
    mode == InstallMode::Portable && !has_own_data && installed
}

/// Запускает установленную программу вместо этой копии; `true` — запущена, этому процессу пора выйти.
pub fn open_installed_instead() -> bool {
    let installed = registered_install_dir()
        .map(|d| PathBuf::from(d).join("dpp.exe"))
        .filter(|p| p.is_file());
    let has_own_data = launch_data_dir().exists();
    if !should_open_installed(current(), has_own_data, installed.is_some()) {
        return false;
    }
    installed.is_some_and(|exe| std::process::Command::new(exe).spawn().is_ok())
}

#[cfg(windows)]
fn registered_install_dir() -> Option<String> {
    win::read_reg_string(true, REGISTRY_KEY, REGISTRY_VALUE)
}

#[cfg(not(windows))]
fn registered_install_dir() -> Option<String> {
    None
}

// ---------- Перенос прежней установки (0.2.x, `%LOCALAPPDATA%\MultiStation`) ----------

/// Команда автозапуска после переноса: путь прежней копии заменяется путём установленной (ASCII без учёта регистра,
/// остальная команда — параметры и папка данных — сохраняется). `None` — команда не про прежнюю копию.
pub fn rewrite_run_command(cmd: &str, old_exe: &str, new_exe: &str) -> Option<String> {
    let (hay, needle) = (cmd.as_bytes(), old_exe.as_bytes());
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    let pos = (0..=hay.len() - needle.len()).find(|&i| {
        cmd.is_char_boundary(i)
            && cmd.is_char_boundary(i + needle.len())
            && hay[i..i + needle.len()].eq_ignore_ascii_case(needle)
    })?;
    Some(format!(
        "{}{}{}",
        &cmd[..pos],
        new_exe,
        &cmd[pos + needle.len()..]
    ))
}

/// Есть ли что переносить: exe прежней установки существует и это не тот exe, что работает сейчас.
pub fn legacy_install_present() -> bool {
    let Some(lad) = local_app_data() else {
        return false;
    };
    let legacy_dir = PathBuf::from(&lad).join(APP_DIR);
    if !legacy_dir.join("dpp.exe").is_file() {
        return false;
    }
    exe_dir().is_none_or(|d| {
        norm_win_path(&d.to_string_lossy()) != norm_win_path(&legacy_dir.to_string_lossy())
    })
}

/// Переносит прежнюю установку на установленную версию (от имени пользователя: `dpp.exe migrate-legacy` из
/// установщика и при старте установленной версии). Останавливает прежний узел (через его API, затем принудительно),
/// удаляет его exe и служебные файлы, ярлыки, которые ведут на него, запись в HKCU «Программы и компоненты»;
/// команду автозапуска переводит на новый exe. Данные (`data\`) остаются на месте — это папка данных установленной
/// версии. Повторный вызов ничего не делает. Возвращает строки отчёта.
pub async fn migrate_legacy() -> Vec<String> {
    let mut report = Vec::new();
    if !cfg!(windows) || current() != InstallMode::Installed {
        report.push("перенос не нужен: это не установленная версия".to_string());
        return report;
    }
    let (Some(lad), Ok(new_exe)) = (local_app_data(), std::env::current_exe()) else {
        report.push("перенос пропущен: нет LOCALAPPDATA или пути программы".to_string());
        return report;
    };
    let legacy_dir = PathBuf::from(&lad).join(APP_DIR);
    let legacy_exe = legacy_dir.join("dpp.exe");
    if legacy_exe.is_file() {
        stop_legacy_node(&legacy_dir.join("data"), &legacy_exe, &mut report).await;
    }
    for name in LEGACY_FILES {
        let p = legacy_dir.join(name);
        if p.is_file() {
            match remove_with_retry(&p, 10) {
                Ok(()) => report.push(format!("удалён {}", p.display())),
                Err(e) => report.push(format!("не удалён {}: {e}", p.display())),
            }
        }
    }
    #[cfg(windows)]
    win::migrate_shell_and_registry(&legacy_dir, &legacy_exe, &new_exe, &mut report);
    #[cfg(not(windows))]
    let _ = new_exe;
    report
}

fn remove_with_retry(p: &Path, attempts: u32) -> std::io::Result<()> {
    let mut last = None;
    for _ in 0..attempts.max(1) {
        match std::fs::remove_file(p) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => last = Some(e),
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    Err(last.unwrap_or_else(|| std::io::Error::other("remove failed")))
}

/// Прежний узел, если работает: просьба выключиться через его локальный API (файл сеанса в его папке данных), ожидание
/// до 25 с, затем принудительная остановка процесса именно этого exe.
async fn stop_legacy_node(data_dir: &Path, legacy_exe: &Path, report: &mut Vec<String>) {
    if let Ok(text) = std::fs::read_to_string(data_dir.join(crate::desktop::SESSION_FILE)) {
        if let Ok(v) = serde_json::from_str::<Value>(&text) {
            if let (Some(port), Some(token)) = (v["port"].as_u64(), v["token"].as_str()) {
                let sent = reqwest::Client::new()
                    .post(format!("http://127.0.0.1:{port}/api/app/shutdown"))
                    .header("x-dpp-token", token)
                    .timeout(std::time::Duration::from_secs(3))
                    .send()
                    .await
                    .map(|r| r.status().is_success())
                    .unwrap_or(false);
                if sent {
                    report.push("прежний узел попрошен выключиться".to_string());
                }
            }
        }
    }
    #[cfg(windows)]
    {
        for _ in 0..50 {
            if !win::process_running(legacy_exe) {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        win::stop_process(legacy_exe);
        report.push("прежний узел остановлен принудительно".to_string());
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    #[cfg(not(windows))]
    let _ = legacy_exe;
}

/// При старте установленной версии (до поиска работающего узла по папке данных): перенос прежней установки, если она
/// осталась (другой пользователь этого компьютера, «через плечо» администратора, сбой переноса в установщике).
pub async fn migrate_on_start(data_dir: &Path) {
    if current() != InstallMode::Installed || !legacy_install_present() {
        return;
    }
    let report = migrate_legacy().await;
    eprintln!(
        "migrate-legacy ({}): {}",
        data_dir.display(),
        report.join("; ")
    );
}

// ---------- Запуск установщика ----------

/// Состояние последнего запуска установщика (для интерфейса).
#[derive(Clone, Debug, Default)]
struct InstallerRun {
    state: &'static str,
    version: String,
    silent: bool,
    exit_code: Option<u32>,
}

static RUN: Mutex<Option<InstallerRun>> = Mutex::new(None);

#[cfg_attr(not(windows), allow(dead_code))]
fn set_run(f: impl FnOnce(&mut InstallerRun)) {
    let mut g = RUN.lock().unwrap_or_else(|e| e.into_inner());
    let run = g.get_or_insert_with(InstallerRun::default);
    f(run);
}

/// Имя файла установщика из манифеста: `MultiStation-Setup-<версия>.exe`, только латиница, цифры, `.`, `-`, `_`.
pub fn is_setup_asset(name: &str) -> bool {
    name.len() <= 120
        && name.starts_with(SETUP_PREFIX)
        && name.ends_with(".exe")
        && name.len() > SETUP_PREFIX.len() + 4
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// Параметр `/RELAUNCH` для установщика: аргументы перезапуска (JSON-массив) в шестнадцатеричном виде (только 0-9a-f,
/// без кавычек и пробелов — их нельзя испортить разбором командной строки). Пустые аргументы — `["ui"]`.
pub fn relaunch_param(args: &[String]) -> String {
    let args: Vec<String> = if args.is_empty() {
        vec!["ui".to_string()]
    } else {
        args.to_vec()
    };
    let json = serde_json::to_string(&args).unwrap_or_else(|_| "[\"ui\"]".to_string());
    json.bytes().map(|b| format!("{b:02x}")).collect()
}

/// Обратное к [`relaunch_param`] (`dpp.exe relaunch --args-hex …` из установщика): только `ui` и `serve`.
pub fn decode_relaunch(hex: &str) -> Result<Vec<String>, String> {
    if hex.is_empty() || hex.len() > 16_384 || !hex.len().is_multiple_of(2) {
        return Err("bad relaunch arguments".to_string());
    }
    let bytes = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
        .collect::<Result<Vec<u8>, _>>()
        .map_err(|_| "bad relaunch arguments".to_string())?;
    let args: Vec<String> =
        serde_json::from_slice(&bytes).map_err(|_| "bad relaunch arguments".to_string())?;
    match args.first().map(String::as_str) {
        Some("ui") | Some("serve") => Ok(args),
        _ => Err("relaunch is allowed only for ui and serve".to_string()),
    }
}

/// Аргументы узла для перезапуска после обновления: узел, уже перезапущенный установщиком (`relaunch --args-hex …`),
/// передаёт дальше исходные аргументы, иначе следующее тихое обновление не смогло бы его перезапустить.
pub fn node_args_for_relaunch(args: &[String]) -> Vec<String> {
    if args.first().map(String::as_str) != Some("relaunch") {
        return args.to_vec();
    }
    let hex = args.iter().enumerate().skip(1).find_map(|(i, a)| {
        a.strip_prefix("--args-hex=")
            .map(str::to_string)
            .or_else(|| (a == "--args-hex").then(|| args.get(i + 1).cloned())?)
    });
    hex.and_then(|h| decode_relaunch(&h).ok())
        .unwrap_or_default()
}

/// Параметры командной строки установщика. Тихое обновление — без мастера, с перезапуском узла с теми же аргументами;
/// установка из portable — обычный мастер. `/CLOSEEVENT` — случайная часть имени события «установка началась».
pub fn installer_params(silent: bool, event_hex: &str, relaunch_args: &[String]) -> String {
    let mut p = String::new();
    if silent {
        p.push_str("/SILENT /SUPPRESSMSGBOXES /NORESTART ");
        p.push_str(&format!("/RELAUNCH={} ", relaunch_param(relaunch_args)));
    }
    p.push_str(&format!("/CLOSEEVENT={event_hex}"));
    p
}

/// Проверенный установщик: записать, запереть, перепроверить хеш и запустить (без повышения прав: UAC запрашивает сам
/// Inno Setup). Когда установщик сообщит, что установка началась, узел закрывает окна и выключается; отмена — узел
/// остаётся работать (состояние — в `GET /api/update/installer`).
pub fn run_installer(
    node: &Arc<Node>,
    bytes: &[u8],
    asset_name: &str,
    version: &str,
    silent: bool,
) -> AppResult<()> {
    if !is_setup_asset(asset_name) {
        return Err(AppError::forbidden("release installer name is not valid"));
    }
    #[cfg(not(windows))]
    {
        let _ = (node, bytes, version, silent);
        Err(AppError::bad_request(
            "the installer can be started on Windows only",
        ))
    }
    #[cfg(windows)]
    {
        let base = PathBuf::from(&node.data_dir).join("update");
        // Прежние копии установщика (их держит только завершившийся установщик) убираются.
        if let Ok(entries) = std::fs::read_dir(&base) {
            for e in entries.flatten() {
                if e.file_name().to_string_lossy().starts_with("installer-") {
                    let _ = std::fs::remove_dir_all(e.path());
                }
            }
        }
        let rand = crate::crypto::random_bytes(16)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let dir = base.join(format!("installer-{}", &rand[..12]));
        std::fs::create_dir_all(&dir)
            .map_err(|e| AppError::internal(format!("installer dir: {e}")))?;
        let path = dir.join(asset_name);
        std::fs::write(&path, bytes)
            .map_err(|e| AppError::internal(format!("write installer: {e}")))?;
        let expected = crate::crypto::sha256_hex(bytes);
        let args = node_args_for_relaunch(&std::env::args().skip(1).collect::<Vec<_>>());
        let event_hex = crate::crypto::random_bytes(16)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let params = installer_params(silent, &event_hex, &args);
        let launched = win::launch_locked(&path, &expected, &params, &event_hex)
            .map_err(|e| AppError::internal(format!("start installer: {e}")))?;
        set_run(|r| {
            *r = InstallerRun {
                state: "waiting",
                version: version.to_string(),
                silent,
                exit_code: None,
            }
        });
        crate::applog::important(
            node,
            "info",
            "update",
            if silent {
                "Установщик обновления запущен: подтвердите установку в окне Windows"
            } else {
                "Установщик программы запущен"
            },
            version,
        );
        let watch = Arc::clone(node);
        let spawned = std::thread::Builder::new()
            .name("installer-watch".into())
            .spawn(move || match launched.wait() {
                win::InstallerOutcome::Started => {
                    set_run(|r| r.state = "installing");
                    crate::applog::important(
                        &watch,
                        "info",
                        "update",
                        "Установка началась: приложение закрывается",
                        "",
                    );
                    crate::desktop::close_ui_windows(&watch.data_dir);
                    crate::desktop::shutdown_node(&watch);
                }
                win::InstallerOutcome::Exited(code) => {
                    let state = if matches!(code, 1 | 2 | 5) {
                        "cancelled"
                    } else if code == 0 {
                        "finished"
                    } else {
                        "failed"
                    };
                    set_run(|r| {
                        r.state = state;
                        r.exit_code = Some(code);
                    });
                    crate::applog::important(
                        &watch,
                        "info",
                        "update",
                        "Установщик завершился без установки (отменено или ошибка)",
                        &format!("код {code}"),
                    );
                }
            });
        if let Err(e) = spawned {
            eprintln!("installer: ожидание установщика не запущено: {e}");
        }
        Ok(())
    }
}

/// GET /api/update/installer — состояние последнего запуска установщика: `none`, `waiting` (ждёт подтверждения в окне
/// Windows), `installing` (приложение закрывается), `cancelled`, `failed`, `finished`.
pub async fn installer_status(State(_node): State<Arc<Node>>) -> Json<Value> {
    let g = RUN.lock().unwrap_or_else(|e| e.into_inner());
    Json(match g.as_ref() {
        None => json!({ "state": "none" }),
        Some(r) => json!({
            "state": r.state,
            "version": r.version,
            "silent": r.silent,
            "exit_code": r.exit_code,
        }),
    })
}

// ---------- API: режим установки и предупреждение ----------

fn notice_needed(node: &Node, mode: InstallMode) -> bool {
    matches!(mode, InstallMode::Portable | InstallMode::Legacy)
        && node.get_setting(NOTICE_SETTING).ok().flatten().as_deref() != Some(mode.as_str())
}

/// Тексты предупреждения (RU, EN) для режима: спокойно, что недоступно и что даёт установка.
pub fn notice_text(mode: InstallMode) -> (&'static str, &'static str) {
    match mode {
        InstallMode::Portable => (
            "Вы запустили программу без установки. Недоступны права администратора для «Мой ПК»; обновления и \
             автозапуск работают только для этого файла в этой папке, данные хранятся рядом с ним (папка data). \
             Установите программу, чтобы получить всё. Установленная программа начнёт с пустыми данными; перенести их можно через резервную копию.",
            "You started the program without installing it. Administrator rights for “My PC” are not available; \
             updates and autostart work only for this file in this folder, and its data is kept next to it (the data \
             folder). Install the program to get everything. The installed program starts with empty data; you can move yours with a backup.",
        ),
        InstallMode::Legacy => (
            "Программа установлена по старой схеме: только для вас, в папку профиля. Права администратора для «Мой ПК» \
             в такой установке недоступны. Установите программу в Program Files: ваши данные и настройки останутся \
             на месте, старая копия будет удалена.",
            "The program is installed the old way: for you only, in your profile folder. Administrator rights for \
             “My PC” are not available in this setup. Install the program into Program Files: your data and settings \
             stay where they are, and the old copy is removed.",
        ),
        _ => ("", ""),
    }
}

fn info_json(node: &Node) -> Value {
    let mode = current();
    let (ru, en) = notice_text(mode);
    json!({
        "mode": mode.as_str(),
        "windows": cfg!(windows),
        "notice": notice_needed(node, mode),
        "message": ru,
        "message_en": en,
        "can_install": cfg!(windows) && matches!(mode, InstallMode::Portable | InstallMode::Legacy),
        "update_via_installer": mode == InstallMode::Installed,
        "exe_dir": exe_dir().map(|d| d.display().to_string()),
        "data_dir": std::path::absolute(&node.data_dir)
            .unwrap_or_else(|_| node.data_dir.clone())
            .display()
            .to_string(),
    })
}

/// GET /api/app/install — режим установки, нужно ли показать предупреждение, его текст.
pub async fn install_info(State(node): State<Arc<Node>>) -> Json<Value> {
    Json(info_json(&node))
}

/// POST /api/app/install/notice-seen — предупреждение закрыто (показывается один раз для этого режима).
pub async fn notice_seen(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    node.set_setting(NOTICE_SETTING, current().as_str())?;
    Ok(Json(info_json(&node)))
}

/// POST /api/app/install — установить программу (из portable или прежней установки): скачать последний подписанный
/// установщик, проверить подпись, хеш и отзыв, запустить мастер установки (окно UAC покажет Windows).
pub async fn install_app(State(node): State<Arc<Node>>) -> AppResult<Json<Value>> {
    crate::update::require_adult_for_update(&node)?;
    let mode = current();
    if !cfg!(windows) || !matches!(mode, InstallMode::Portable | InstallMode::Legacy) {
        return Err(AppError::bad_request(
            "the program is already installed or installing is not supported here",
        ));
    }
    let rel = crate::update::download_setup(true).await?;
    crate::status::check_not_revoked(&node, &rel.version)?;
    run_installer(&node, &rel.bytes, &rel.asset_name, &rel.version, false)?;
    Ok(Json(
        json!({ "ok": true, "version": rel.version, "state": "waiting" }),
    ))
}

#[cfg(windows)]
mod win {
    use std::path::Path;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, LocalFree, SetHandleInformation, ERROR_ALREADY_EXISTS,
        GENERIC_READ, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, GetFileInformationByHandle, GetFinalPathNameByHandleW, ReadFile,
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Registry::{
        RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY,
    };
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    use windows_sys::Win32::System::Threading::{
        CreateEventW, CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess,
        InitializeProcThreadAttributeList, UpdateProcThreadAttribute, WaitForMultipleObjects,
        EXTENDED_STARTUPINFO_PRESENT, INFINITE, LPPROC_THREAD_ATTRIBUTE_LIST, PROCESS_INFORMATION,
        PROC_THREAD_ATTRIBUTE_HANDLE_LIST, STARTUPINFOEXW,
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn wide_path(p: &Path) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        p.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    struct Handle(HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                // SAFETY: дескриптор принадлежит этой обёртке и закрывается один раз.
                unsafe { CloseHandle(self.0) };
            }
        }
    }

    // SAFETY: дескрипторы ядра можно использовать из любого потока.
    unsafe impl Send for Handle {}

    /// Строковое значение реестра (HKLM в 64-битном представлении или HKCU).
    pub(super) fn read_reg_string(machine: bool, key: &str, value: &str) -> Option<String> {
        let (k, v) = (wide(key), wide(value));
        let root = if machine {
            HKEY_LOCAL_MACHINE
        } else {
            HKEY_CURRENT_USER
        };
        let mut buf = vec![0u16; 2048];
        let mut size = (buf.len() * 2) as u32;
        // SAFETY: строки с нулём в конце, буфер и его размер в байтах верны.
        let rc = unsafe {
            RegGetValueW(
                root,
                k.as_ptr(),
                v.as_ptr(),
                RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
                null_mut(),
                buf.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if rc != 0 {
            return None;
        }
        let len = (size as usize / 2).min(buf.len());
        buf.truncate(len);
        while buf.last() == Some(&0) {
            buf.pop();
        }
        let s = String::from_utf16(&buf).ok()?;
        (!s.trim().is_empty()).then_some(s)
    }

    fn system_dir() -> Vec<u16> {
        let mut buf = vec![0u16; 520];
        // SAFETY: буфер указанной длины.
        let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
        buf.truncate(n.min(buf.len()));
        buf.push(0);
        buf
    }

    pub(super) enum InstallerOutcome {
        /// Установщик сообщил, что установка началась (узел должен выйти).
        Started,
        /// Процесс установщика завершился раньше (отмена в окне UAC или мастере, ошибка), код выхода.
        Exited(u32),
    }

    pub(super) struct Launched {
        process: Handle,
        event: Handle,
    }

    impl Launched {
        pub(super) fn wait(self) -> InstallerOutcome {
            let handles = [self.event.0, self.process.0];
            // SAFETY: два действительных дескриптора, ждём любой.
            let r = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
            if r == WAIT_OBJECT_0 {
                return InstallerOutcome::Started;
            }
            let mut code = 1u32;
            // SAFETY: дескриптор процесса действителен.
            unsafe { GetExitCodeProcess(self.process.0, &mut code) };
            InstallerOutcome::Exited(code)
        }
    }

    fn final_path(h: HANDLE) -> Result<String, String> {
        let mut buf = vec![0u16; 1024];
        // SAFETY: буфер указанной длины, флаги 0 — нормализованный путь с буквой диска.
        let n =
            unsafe { GetFinalPathNameByHandleW(h, buf.as_mut_ptr(), buf.len() as u32, 0) } as usize;
        if n == 0 || n >= buf.len() {
            return Err("путь установщика не получен".to_string());
        }
        buf.truncate(n);
        let s = String::from_utf16(&buf).map_err(|_| "путь установщика не прочитан".to_string())?;
        let plain = s.strip_prefix(r"\\?\").unwrap_or(&s).to_string();
        let b = plain.as_bytes();
        if b.len() < 4 || !b[0].is_ascii_alphabetic() || b[1] != b':' || b[2] != b'\\' {
            return Err("установщик не на локальном диске".to_string());
        }
        Ok(plain)
    }

    /// Открывает установщик без разделения записи и удаления, проверяет, что это обычный файл с ожидаемым SHA-256
    /// (читается через тот же дескриптор), создаёт событие «установка началась» и запускает установщик, передав ему
    /// по наследованию только этот дескриптор: файл заперт, пока жив процесс установщика.
    pub(super) fn launch_locked(
        path: &Path,
        expected_sha256: &str,
        params: &str,
        event_hex: &str,
    ) -> Result<Launched, String> {
        let p = wide_path(path);
        // SAFETY: путь с нулём в конце; дескриптор проверяется ниже.
        let raw = unsafe {
            CreateFileW(
                p.as_ptr(),
                GENERIC_READ,
                FILE_SHARE_READ,
                null(),
                OPEN_EXISTING,
                FILE_FLAG_OPEN_REPARSE_POINT,
                null_mut(),
            )
        };
        if raw == INVALID_HANDLE_VALUE {
            // SAFETY: без параметров.
            return Err(format!(
                "установщик не открыт (ошибка {})",
                unsafe { GetLastError() }
            ));
        }
        let file = Handle(raw);
        // SAFETY: структура заполняется функцией.
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: дескриптор и структура действительны.
        if unsafe { GetFileInformationByHandle(file.0, &mut info) } == 0
            || info.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY)
                != 0
        {
            return Err("установщик — не обычный файл".to_string());
        }
        let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
        let mut buf = vec![0u8; 1 << 16];
        loop {
            let mut read = 0u32;
            // SAFETY: буфер указанной длины, синхронное чтение.
            let ok = unsafe {
                ReadFile(
                    file.0,
                    buf.as_mut_ptr(),
                    buf.len() as u32,
                    &mut read,
                    null_mut(),
                )
            };
            if ok == 0 {
                return Err("установщик не прочитан".to_string());
            }
            if read == 0 {
                break;
            }
            sha2::Digest::update(&mut hasher, &buf[..read as usize]);
        }
        let actual: String = sha2::Digest::finalize(hasher)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if !actual.eq_ignore_ascii_case(expected_sha256) {
            return Err("файл установщика изменился после проверки подписи".to_string());
        }
        let exe = final_path(file.0)?;
        let name = wide(&format!("Local\\MultiStation-Setup-{event_hex}"));
        // Установщик с правами может работать от другой учётной записи (стандартный пользователь вводит пароль
        // администратора в окне UAC): DACL по умолчанию ему событие открыть не даст. Поэтому сигналить
        // (EVENT_MODIFY_STATE | SYNCHRONIZE) разрешено ещё Администраторам и SYSTEM.
        let sddl = wide("D:(A;;0x1F0003;;;OW)(A;;0x1F0003;;;SY)(A;;0x100002;;;BA)");
        let mut sd: PSECURITY_DESCRIPTOR = null_mut();
        // SAFETY: строка с нулём в конце; дескриптор освобождается LocalFree ниже.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                null_mut(),
            )
        } == 0
        {
            return Err("права события установщика не заданы".to_string());
        }
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };
        // SAFETY: событие с ручным сбросом, имя с нулём в конце, атрибуты живут до конца вызова.
        let ev = unsafe { CreateEventW(&sa, 1, 0, name.as_ptr()) };
        // SAFETY: без параметров.
        let already = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        // SAFETY: дескриптор выделен ConvertStringSecurityDescriptorToSecurityDescriptorW и больше не нужен.
        unsafe { LocalFree(sd) };
        let event = Handle(ev);
        if ev.is_null() || already {
            return Err("событие установщика не создано".to_string());
        }
        // SAFETY: дескриптор файла действителен; наследуемым он становится только для списка ниже.
        if unsafe { SetHandleInformation(file.0, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) } == 0 {
            return Err("дескриптор установщика не передан".to_string());
        }
        let mut size = 0usize;
        // SAFETY: первый вызов узнаёт размер списка атрибутов (ошибка ожидаема).
        unsafe { InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size) };
        let mut attr_buf = vec![0u8; size.max(64)];
        let attrs: LPPROC_THREAD_ATTRIBUTE_LIST = attr_buf.as_mut_ptr().cast();
        // SAFETY: буфер нужного размера.
        if unsafe { InitializeProcThreadAttributeList(attrs, 1, 0, &mut size) } == 0 {
            return Err("список атрибутов не создан".to_string());
        }
        let inherit = [file.0];
        // SAFETY: список инициализирован, массив дескрипторов живёт до CreateProcessW.
        let updated = unsafe {
            UpdateProcThreadAttribute(
                attrs,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                inherit.as_ptr().cast(),
                std::mem::size_of_val(&inherit),
                null_mut(),
                null(),
            )
        };
        if updated == 0 {
            // SAFETY: список инициализирован.
            unsafe { DeleteProcThreadAttributeList(attrs) };
            return Err("список наследуемых дескрипторов не задан".to_string());
        }
        // SAFETY: структуры из чисел и указателей, нули допустимы.
        let mut si: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
        si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
        si.lpAttributeList = attrs;
        // SAFETY: см. выше.
        let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
        let app = wide(&exe);
        let mut cmdline = wide(&format!("\"{exe}\" {params}"));
        let cwd = system_dir();
        // SAFETY: строки с нулём в конце, командная строка изменяемая, наследуется только дескриптор из списка.
        let ok = unsafe {
            CreateProcessW(
                app.as_ptr(),
                cmdline.as_mut_ptr(),
                null(),
                null(),
                1,
                EXTENDED_STARTUPINFO_PRESENT,
                null(),
                cwd.as_ptr(),
                &si.StartupInfo,
                &mut pi,
            )
        };
        // SAFETY: без параметров.
        let err = unsafe { GetLastError() };
        // SAFETY: список инициализирован и больше не нужен.
        unsafe { DeleteProcThreadAttributeList(attrs) };
        drop(attr_buf);
        if ok == 0 {
            return Err(format!("установщик не запущен (ошибка {err})"));
        }
        drop(Handle(pi.hThread));
        // Свой дескриптор файла закрывается: копия в процессе установщика держит файл запертым.
        drop(file);
        Ok(Launched {
            process: Handle(pi.hProcess),
            event,
        })
    }

    fn powershell(script: &str) -> Option<String> {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                script,
            ])
            .creation_flags(0x0800_0000)
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
    }

    fn ps_quote(s: &str) -> String {
        format!("'{}'", s.replace('\'', "''"))
    }

    /// Работает ли процесс именно этого exe (сравнение полного пути).
    pub(super) fn process_running(exe: &Path) -> bool {
        let script = format!(
            "@(Get-Process dpp -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -ieq {} }}).Count",
            ps_quote(&exe.display().to_string())
        );
        powershell(&script)
            .and_then(|o| o.trim().parse::<u32>().ok())
            .is_some_and(|n| n > 0)
    }

    pub(super) fn stop_process(exe: &Path) {
        let script = format!(
            "Get-Process dpp -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -ieq {} }} | Stop-Process -Force",
            ps_quote(&exe.display().to_string())
        );
        let _ = powershell(&script);
    }

    /// Ярлыки (только ведущие на прежний exe), запись HKCU «Программы и компоненты» прежней установки и команда
    /// автозапуска HKCU\…\Run\MultiStation (путь прежнего exe → путь установленного).
    pub(super) fn migrate_shell_and_registry(
        legacy_dir: &Path,
        legacy_exe: &Path,
        new_exe: &Path,
        report: &mut Vec<String>,
    ) {
        let script = format!(
            "$old = {old}; $dir = {dir}; $ws = New-Object -ComObject WScript.Shell; \
             $progs = [Environment]::GetFolderPath('Programs') + '\\MultiStation'; \
             foreach ($l in @(([Environment]::GetFolderPath('Desktop') + '\\MultiStation.lnk'), ($progs + '\\MultiStation.lnk'))) {{ \
               if (Test-Path -LiteralPath $l) {{ try {{ if ($ws.CreateShortcut($l).TargetPath -ieq $old) {{ Remove-Item -LiteralPath $l -Force; 'ярлык удалён: ' + $l }} }} catch {{}} }} }}; \
             if ((Test-Path -LiteralPath $progs) -and -not (Get-ChildItem -LiteralPath $progs -Force)) {{ Remove-Item -LiteralPath $progs -Force }}; \
             $u = 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\MultiStation'; \
             if (Test-Path -LiteralPath $u) {{ $loc = (Get-ItemProperty -LiteralPath $u -ErrorAction SilentlyContinue).InstallLocation; \
               if ($loc -and ($loc.TrimEnd('\\') -ieq $dir.TrimEnd('\\'))) {{ Remove-Item -LiteralPath $u -Recurse -Force; 'запись в «Программах и компонентах» удалена' }} }}",
            old = ps_quote(&legacy_exe.display().to_string()),
            dir = ps_quote(&legacy_dir.display().to_string()),
        );
        if let Some(out) = powershell(&script) {
            report.extend(
                out.lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(String::from),
            );
        }
        let run_key = r"Software\Microsoft\Windows\CurrentVersion\Run";
        if let Some(cmd) = read_reg_string(false, run_key, "MultiStation") {
            if let Some(new_cmd) = super::rewrite_run_command(
                &cmd,
                &legacy_exe.display().to_string(),
                &new_exe.display().to_string(),
            ) {
                use std::os::windows::process::CommandExt;
                let ok = std::process::Command::new("reg")
                    .args([
                        "add",
                        &format!("HKCU\\{run_key}"),
                        "/v",
                        "MultiStation",
                        "/t",
                        "REG_SZ",
                        "/d",
                        &new_cmd,
                        "/f",
                    ])
                    .creation_flags(0x0800_0000)
                    .status()
                    .is_ok_and(|s| s.success());
                report.push(if ok {
                    "автозапуск переведён на установленную программу".to_string()
                } else {
                    "автозапуск не переведён".to_string()
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_mode_is_classified_by_registry_and_profile_folder() {
        let lad = r"C:\Users\Анна\AppData\Local";
        let pf = r"C:\Program Files\MultiStation";
        assert_eq!(
            classify(pf, Some(r"c:\program files\multistation\"), Some(lad)),
            InstallMode::Installed
        );
        assert_eq!(
            classify(r"\\?\C:\Program Files\MultiStation", Some(pf), Some(lad)),
            InstallMode::Installed
        );
        // Без записи установщика Program Files — не «установлено» (скопировано вручную).
        assert_eq!(classify(pf, None, Some(lad)), InstallMode::Portable);
        assert_eq!(
            classify(
                r"C:\Users\Анна\AppData\Local\MultiStation",
                Some(pf),
                Some(lad)
            ),
            InstallMode::Legacy
        );
        assert_eq!(
            classify(r"C:\Users\Анна\Downloads", Some(pf), Some(lad)),
            InstallMode::Portable
        );
        assert_eq!(classify("", Some(pf), Some(lad)), InstallMode::Portable);
        assert_eq!(classify(pf, Some(""), None), InstallMode::Portable);
    }

    #[test]
    fn only_a_fresh_download_hands_over_to_the_installed_program() {
        assert!(should_open_installed(InstallMode::Portable, false, true));
        assert!(!should_open_installed(InstallMode::Portable, true, true));
        assert!(!should_open_installed(InstallMode::Portable, false, false));
        for mode in [
            InstallMode::Installed,
            InstallMode::Legacy,
            InstallMode::Other,
        ] {
            assert!(!should_open_installed(mode, false, true));
        }
    }

    #[test]
    fn installed_data_lives_in_the_profile_where_0_2_kept_it() {
        let lad = r"C:\Users\x\AppData\Local";
        assert_eq!(
            norm_win_path(&installed_data_dir_in(lad).to_string_lossy()),
            norm_win_path(r"C:\Users\x\AppData\Local\MultiStation\data")
        );
    }

    #[test]
    fn autostart_command_moves_to_the_installed_program() {
        let old = r"C:\Users\Анна\AppData\Local\MultiStation\dpp.exe";
        let new = r"C:\Program Files\MultiStation\dpp.exe";
        let cmd = format!(
            "\"{}\" ui --no-window --data-dir \"C:\\Users\\Анна\\AppData\\Local\\MultiStation\\data\" --port 3900",
            old.to_uppercase().replace("АННА", "Анна")
        );
        let got = rewrite_run_command(&cmd, old, new).unwrap();
        assert!(got.starts_with(&format!("\"{new}\" ui --no-window")));
        assert!(got.ends_with("--port 3900"));
        assert!(got.contains(r"\MultiStation\data"));
        assert_eq!(
            rewrite_run_command("\"D:\\other\\dpp.exe\" ui", old, new),
            None
        );
        assert_eq!(rewrite_run_command("", old, new), None);
    }

    #[test]
    fn relaunch_arguments_survive_the_installer_command_line() {
        let args = vec![
            "ui".to_string(),
            "--data-dir".to_string(),
            r#"D:\Мои данные\"x" y"#.to_string(),
        ];
        let hex = relaunch_param(&args);
        assert!(hex.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(decode_relaunch(&hex).unwrap(), args);
        assert_eq!(decode_relaunch(&relaunch_param(&[])).unwrap(), vec!["ui"]);
        // Только ui и serve: установщик не запускает служебные команды.
        let bad = relaunch_param(&["release-sign".to_string()]);
        assert!(decode_relaunch(&bad).is_err());
        for junk in ["", "zz", "abc", &"00".repeat(9000)] {
            assert!(decode_relaunch(junk).is_err(), "{junk:.10}");
        }
        // Узел, перезапущенный установщиком, при следующем обновлении передаёт исходные аргументы, а не `relaunch`.
        let relaunched = vec![
            "relaunch".to_string(),
            "--args-hex".to_string(),
            hex.clone(),
        ];
        assert_eq!(node_args_for_relaunch(&relaunched), args);
        let eq_form = vec!["relaunch".to_string(), format!("--args-hex={hex}")];
        assert_eq!(node_args_for_relaunch(&eq_form), args);
        assert_eq!(
            decode_relaunch(&relaunch_param(&node_args_for_relaunch(&relaunched))).unwrap(),
            args
        );
        assert!(node_args_for_relaunch(&["relaunch".to_string()]).is_empty());
        assert_eq!(node_args_for_relaunch(&args), args);
    }

    #[test]
    fn installer_parameters_and_asset_names_are_strict() {
        assert!(is_setup_asset("MultiStation-Setup-0.3.0.exe"));
        for bad in [
            "MultiStation-Setup-.exe",
            "dpp-windows-x64.exe",
            "MultiStation-Setup-0.3.0.exe\" /DIR=x",
            "MultiStation-Setup-..\\x.exe",
            "MultiStation-Setup-0.3.0.msi",
        ] {
            assert!(!is_setup_asset(bad), "{bad}");
        }
        let p = installer_params(true, "ab12", &["ui".to_string()]);
        assert!(p.starts_with("/SILENT /SUPPRESSMSGBOXES /NORESTART /RELAUNCH="));
        assert!(p.ends_with("/CLOSEEVENT=ab12"));
        assert!(!p.contains('"'));
        assert_eq!(installer_params(false, "ab12", &[]), "/CLOSEEVENT=ab12");
    }

    #[test]
    fn notice_is_shown_once_per_mode_and_never_for_installed() {
        assert!(notice_text(InstallMode::Installed).0.is_empty());
        assert!(notice_text(InstallMode::Portable)
            .0
            .contains("без установки"));
        assert!(notice_text(InstallMode::Legacy).1.contains("Program Files"));
    }
}
