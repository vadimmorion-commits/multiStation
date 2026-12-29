//! Проверка путей — граница безопасности проводника.
//!
//! По сети пути операционной системы не передаются: место задаётся корнем (из списка самого узла) и именами по
//! одному. Каждое имя проверяется ([`valid_name`]), собранный путь раскрывается (`canonicalize`: ссылки, соединения
//! каталогов, короткие имена 8.3), и проверяется уже результат: он внутри корня и не в закрытом месте
//! ([`Policy`]). После открытия файла проверяется путь самого дескриптора ([`opened_inside`]).

use crate::error::{AppError, AppResult};
use axum::http::StatusCode;
use std::fs::File;
use std::path::{Component, Path, PathBuf};

/// Вложенность глубже не принимается.
pub const MAX_DEPTH: usize = 64;
const MAX_NAME_UNITS: usize = 255;
/// Окончание имени незаконченной копии: такие файлы не видны и не адресуются.
pub const PART_SUFFIX: &str = ".dpp-part";

/// Верхние папки и файлы диска Windows, которые не отдаются никому.
const SYSTEM_TOP: &[&str] = &[
    "windows",
    "windows.old",
    "program files",
    "program files (x86)",
    "programdata",
    "$recycle.bin",
    "system volume information",
    "recovery",
    "boot",
    "efi",
    "$winreagent",
    "$sysreset",
    "$windows.~bt",
    "$windows.~ws",
    "$getcurrent",
    "config.msi",
    "msocache",
    "perflogs",
    "documents and settings",
    "pagefile.sys",
    "hiberfil.sys",
    "swapfile.sys",
    "dumpstack.log",
    "dumpstack.log.tmp",
    "bootmgr",
    "bootnxt",
];

// Отказы — 400, 404 и 409, а не 401/403: те peer-ограничитель считает подбором пароля и блокирует адрес.

pub fn denied() -> AppError {
    AppError::new(StatusCode::CONFLICT, "explorer: this place is closed")
        .with_code("explorer_denied")
}

pub fn missing() -> AppError {
    AppError::new(StatusCode::NOT_FOUND, "explorer: not found").with_code("explorer_not_found")
}

pub fn bad_name() -> AppError {
    AppError::bad_request("explorer: the name is not allowed").with_code("explorer_bad_name")
}

fn device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default();
    let upper = stem.trim_end_matches(' ').to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) {
        return true;
    }
    let Some(number) = upper
        .strip_prefix("COM")
        .or_else(|| upper.strip_prefix("LPT"))
    else {
        return false;
    };
    let mut chars = number.chars();
    matches!(
        (chars.next(), chars.next()),
        (Some('0'..='9' | '¹' | '²' | '³'), None)
    )
}

/// Одно имя файла или папки, годное на любой из систем семьи: без разделителей, потоков NTFS (`:`), служебных имён
/// и хвостовых точек с пробелами (Windows их отбрасывает, и `Windows.` означало бы `Windows`).
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name.encode_utf16().count() <= MAX_NAME_UNITS
        && !name.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
        && !name.ends_with('.')
        && !name.ends_with(' ')
        && !device_name(name)
}

/// Имя, которое можно показать и по которому можно обратиться.
pub fn addressable(name: &str) -> bool {
    valid_name(name) && !name.to_ascii_lowercase().ends_with(PART_SUFFIX)
}

pub fn check_parts(parts: &[String]) -> AppResult<()> {
    if parts.len() > MAX_DEPTH || !parts.iter().all(|p| addressable(p)) {
        return Err(bad_name());
    }
    Ok(())
}

/// Путь по частям для сравнения: без приставки `\\?\`, на Windows без учёта регистра. `None` — путь, которому здесь
/// не место: не абсолютный, сетевой (UNC) или путь устройства.
pub fn key(path: &Path) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut rooted = false;
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => {
                use std::path::Prefix;
                match prefix.kind() {
                    Prefix::Disk(d) | Prefix::VerbatimDisk(d) => {
                        out.push(format!("{}:", (d as char).to_ascii_lowercase()))
                    }
                    _ => return None,
                }
            }
            Component::RootDir => {
                rooted = true;
                if out.is_empty() {
                    out.push("/".to_string());
                }
            }
            Component::Normal(name) => {
                let name = name.to_str()?;
                out.push(if cfg!(windows) {
                    name.to_lowercase()
                } else {
                    name.to_string()
                });
            }
            Component::CurDir | Component::ParentDir => return None,
        }
    }
    (rooted && !out.is_empty()).then_some(out)
}

/// Системное место диска Windows: `rest` — части пути от корня диска, в нижнем регистре.
pub fn windows_system(rest: &[String]) -> bool {
    let Some(first) = rest.first() else {
        return false;
    };
    if SYSTEM_TOP.contains(&first.as_str()) {
        return true;
    }
    // Профиль пользователя: настройки и ключи программ (в том числе `.ssh` и прочие с точкой), автозагрузка, реестр.
    first == "users"
        && rest.get(2).is_some_and(|inside| {
            inside == "appdata" || inside.starts_with("ntuser.") || inside.starts_with('.')
        })
}

/// Что закрыто на этом узле.
#[derive(Clone, Debug, Default)]
pub struct Policy {
    /// Папки и файлы, закрытые целиком (каталог данных программы, сама программа, системные папки из окружения).
    deny: Vec<Vec<String>>,
    /// Что считать «корнем диска» для [`windows_system`]; пусто — букву диска. Задаётся только тестами.
    bases: Vec<Vec<String>>,
    windows_rules: bool,
}

impl Policy {
    pub fn new(windows_rules: bool) -> Self {
        Policy {
            deny: Vec::new(),
            bases: Vec::new(),
            windows_rules,
        }
    }

    /// Закрыть путь (и его раскрытый вид, если он есть).
    pub fn deny(&mut self, path: &Path) {
        for candidate in [Some(path.to_path_buf()), std::fs::canonicalize(path).ok()]
            .into_iter()
            .flatten()
        {
            // Корень диска в списке запретов закрыл бы всё: так бывает только из-за пустой переменной окружения.
            if let Some(k) = key(&candidate).filter(|k| k.len() > 1) {
                if !self.deny.contains(&k) {
                    self.deny.push(k);
                }
            }
        }
    }

    /// Считать `path` корнем диска для правил Windows (тестовые корни во временной папке).
    pub fn treat_as_drive(&mut self, path: &Path) {
        if let Some(k) = std::fs::canonicalize(path).ok().and_then(|p| key(&p)) {
            self.bases.push(k);
        }
    }

    fn below_drive<'a>(&self, k: &'a [String]) -> &'a [String] {
        let skip = self
            .bases
            .iter()
            .filter(|b| k.starts_with(b))
            .map(Vec::len)
            .max()
            .unwrap_or(1);
        &k[skip.min(k.len())..]
    }

    /// Часть ниже корня диска в нижнем регистре: правила Windows не различают регистр на любой системе.
    fn windows_rest(&self, k: &[String]) -> Vec<String> {
        self.below_drive(k)
            .iter()
            .map(|s| s.to_lowercase())
            .collect()
    }

    /// Раскрытый путь в закрытом месте.
    pub fn is_denied(&self, path: &Path) -> bool {
        let Some(k) = key(path) else {
            return true;
        };
        self.deny.iter().any(|d| k.starts_with(d))
            || (self.windows_rules && windows_system(&self.windows_rest(&k)))
    }

    /// Внутри этой папки есть закрытое место: такую папку нельзя переносить и отправлять в корзину целиком.
    pub fn holds_denied(&self, path: &Path) -> bool {
        let Some(k) = key(path) else {
            return true;
        };
        if self.deny.iter().any(|d| d.starts_with(&k)) {
            return true;
        }
        if !self.windows_rules {
            return false;
        }
        // Диск целиком, `Users` и сам профиль содержат системные места и `AppData`.
        let rest = self.windows_rest(&k);
        rest.is_empty() || (rest[0] == "users" && rest.len() <= 2)
    }
}

/// `path` — это `root` или что-то внутри него (оба раскрыты).
pub fn inside(root: &Path, path: &Path) -> bool {
    match (key(root), key(path)) {
        (Some(root), Some(path)) => path.starts_with(&root),
        _ => false,
    }
}

pub fn permitted(policy: &Policy, root: &Path, real: &Path) -> AppResult<()> {
    if !inside(root, real) || policy.is_denied(real) {
        return Err(denied());
    }
    Ok(())
}

/// Существующее место под корнем `root` (раскрытым). Возвращает раскрытый путь.
pub fn resolve(policy: &Policy, root: &Path, parts: &[String]) -> AppResult<PathBuf> {
    check_parts(parts)?;
    let mut path = root.to_path_buf();
    path.extend(parts);
    let real = std::fs::canonicalize(&path).map_err(|_| missing())?;
    permitted(policy, root, &real)?;
    Ok(real)
}

/// Место для создания: папка должна существовать, самого имени может не быть. Ссылка под этим именем не
/// принимается.
pub fn resolve_new(policy: &Policy, root: &Path, parts: &[String]) -> AppResult<PathBuf> {
    check_parts(parts)?;
    let Some((name, parent)) = parts.split_last() else {
        return Err(bad_name());
    };
    let parent = resolve(policy, root, parent)?;
    if !parent.is_dir() {
        return Err(missing());
    }
    let target = parent.join(name);
    permitted(policy, root, &target)?;
    if let Ok(meta) = std::fs::symlink_metadata(&target) {
        if meta.file_type().is_symlink() {
            return Err(denied());
        }
        // Имя уже занято: это мог быть короткий вариант 8.3 закрытой папки.
        let real = std::fs::canonicalize(&target).map_err(|_| denied())?;
        permitted(policy, root, &real)?;
        return Ok(real);
    }
    Ok(target)
}

/// Настоящий путь открытого файла по его дескриптору.
#[cfg(windows)]
fn handle_path(file: &File) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    let mut buf = vec![0u16; 1024];
    loop {
        // SAFETY: дескриптор открыт, пока жив `file`; длина буфера передана верно.
        let len = unsafe {
            GetFinalPathNameByHandleW(file.as_raw_handle(), buf.as_mut_ptr(), buf.len() as u32, 0)
        } as usize;
        if len == 0 {
            return None;
        }
        if len < buf.len() {
            return Some(std::ffi::OsString::from_wide(&buf[..len]).into());
        }
        buf.resize(len + 1, 0);
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn handle_path(file: &File) -> Option<PathBuf> {
    use std::os::fd::AsRawFd;
    std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())).ok()
}

#[cfg(not(any(windows, target_os = "linux", target_os = "android")))]
fn handle_path(_file: &File) -> Option<PathBuf> {
    None
}

/// Открытый файл действительно лежит там, где разрешено (подмена папки ссылкой между проверкой и открытием).
pub fn opened_inside(policy: &Policy, root: &Path, file: &File) -> AppResult<()> {
    match handle_path(file) {
        Some(real) => permitted(policy, root, &real),
        // Системы без способа узнать путь дескриптора: остаётся проверка до открытия.
        None if cfg!(any(windows, target_os = "linux", target_os = "android")) => Err(denied()),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn lower(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_lowercase()).collect()
    }

    #[test]
    fn hostile_names_are_rejected() {
        for bad in [
            "",
            ".",
            "..",
            "a/b",
            "a\\b",
            "C:",
            "file.txt:stream",
            "file.txt::$DATA",
            "\\\\server",
            "\\\\?\\C:",
            "x\0y",
            "x\ny",
            "Windows.",
            "Windows ",
            "...",
            "CON",
            "nul.txt",
            "COM1",
            "lpt9.log",
            "a*",
            "a?",
            "a|b",
            "\"q\"",
        ] {
            assert!(!valid_name(bad), "{bad:?}");
        }
        for good in [
            "файл.txt",
            ".ssh",
            "Новая папка (2)",
            "PROGRA~1",
            "COM10",
            "console",
            "a.b.c",
        ] {
            assert!(valid_name(good), "{good:?}");
        }
        assert!(!addressable("movie.mkv.1234.dpp-part"));
        assert!(check_parts(&parts(&["a", ".."])).is_err());
        assert!(check_parts(&vec!["a".to_string(); MAX_DEPTH + 1]).is_err());
    }

    #[test]
    fn system_places_of_a_windows_drive() {
        for bad in [
            &["Windows"][..],
            &["WINDOWS", "System32", "config", "SAM"],
            &["Program Files"],
            &["Program Files (x86)", "x"],
            &["ProgramData"],
            &["$Recycle.Bin"],
            &["System Volume Information"],
            &["pagefile.sys"],
            &["Users", "bob", "AppData"],
            &["Users", "bob", ".ssh"],
            &["Users", "bob", "AppData", "Roaming", "key"],
            &["Users", "bob", "NTUSER.DAT"],
        ] {
            assert!(windows_system(&lower(bad)), "{bad:?}");
        }
        for good in [
            &["Users", "bob", "Documents"][..],
            &["Users", "bob"],
            &["Work", "Windows"],
            &["Фото"],
            &["AppData"],
        ] {
            assert!(!windows_system(&lower(good)), "{good:?}");
        }
    }

    #[test]
    fn network_and_device_paths_have_no_key() {
        assert!(key(Path::new("relative/path")).is_none());
        #[cfg(windows)]
        {
            assert!(key(Path::new("\\\\server\\share\\x")).is_none());
            assert!(key(Path::new("\\\\?\\UNC\\server\\share")).is_none());
            assert!(key(Path::new("\\\\.\\PhysicalDrive0")).is_none());
            assert!(key(Path::new("\\\\?\\GLOBALROOT\\Device")).is_none());
            assert!(key(Path::new("C:relative")).is_none());
            assert_eq!(
                key(Path::new("\\\\?\\C:\\Users")),
                key(Path::new("c:\\users"))
            );
        }
    }

    fn tree() -> (tempfile::TempDir, PathBuf, Policy) {
        let dir = tempfile::tempdir().unwrap();
        for sub in [
            "open/inner",
            "outside",
            "open/Windows",
            "open/Users/bob/AppData",
            "open/Users/bob/.ssh",
            "open/inner/.git",
            "open/appdir",
        ] {
            std::fs::create_dir_all(dir.path().join(sub)).unwrap();
        }
        std::fs::write(dir.path().join("outside/secret.txt"), b"secret").unwrap();
        std::fs::write(dir.path().join("open/appdir/dpp.db"), b"keys").unwrap();
        std::fs::write(dir.path().join("open/inner/a.txt"), b"a").unwrap();
        let root = std::fs::canonicalize(dir.path().join("open")).unwrap();
        let mut policy = Policy::new(true);
        policy.treat_as_drive(&root);
        policy.deny(&root.join("appdir"));
        (dir, root, policy)
    }

    #[test]
    fn closed_places_are_refused_even_inside_a_root() {
        let (_dir, root, policy) = tree();
        assert!(resolve(&policy, &root, &parts(&["inner", "a.txt"])).is_ok());
        for bad in [
            &["Windows"][..],
            &["Users", "bob", "AppData"],
            &["appdir"],
            &["appdir", "dpp.db"],
        ] {
            assert_eq!(
                resolve(&policy, &root, &parts(bad)).unwrap_err().code,
                Some("explorer_denied"),
                "{bad:?}"
            );
        }
        // папки с точкой закрыты только прямо в профиле: в проектах они копируются
        assert!(resolve(&policy, &root, &parts(&["inner", ".git"])).is_ok());
        assert!(resolve_new(&policy, &root, &parts(&["appdir", "new"])).is_err());
        assert!(resolve_new(&policy, &root, &parts(&["inner", "new"])).is_ok());
        assert!(resolve_new(&policy, &root, &parts(&[])).is_err());
        assert!(policy.holds_denied(&root));
        assert!(policy.holds_denied(&root.join("Users")));
        assert!(!policy.holds_denied(&root.join("inner")));
    }

    #[cfg(windows)]
    #[test]
    fn junctions_and_short_names_do_not_escape() {
        let (dir, root, policy) = tree();
        let junction = |link: &Path, target: &Path| {
            let output = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .output()
                .unwrap();
            assert!(output.status.success(), "mklink /J");
        };
        let plain = dir.path().join("open");
        junction(&plain.join("way-out"), &dir.path().join("outside"));
        junction(&plain.join("way-in"), &plain.join("appdir"));
        junction(&plain.join("shortcut"), &plain.join("inner"));
        for bad in [
            &["way-out"][..],
            &["way-out", "secret.txt"],
            &["way-in", "dpp.db"],
        ] {
            assert!(resolve(&policy, &root, &parts(bad)).is_err(), "{bad:?}");
        }
        assert!(resolve_new(&policy, &root, &parts(&["way-out", "new.txt"])).is_err());
        assert!(resolve_new(&policy, &root, &parts(&["way-out"])).is_err());
        // Ссылка внутри корня на открытое место работает.
        assert!(resolve(&policy, &root, &parts(&["shortcut", "a.txt"])).is_ok());

        // Короткое имя 8.3 (если том их создаёт) ведёт туда же, куда длинное, и так же закрыто.
        std::fs::create_dir(plain.join("Program Files")).unwrap();
        if std::fs::metadata(plain.join("PROGRA~1")).is_ok() {
            assert!(resolve(&policy, &root, &parts(&["PROGRA~1"])).is_err());
            assert!(resolve_new(&policy, &root, &parts(&["PROGRA~1"])).is_err());
        }

        // Дескриптор файла, открытого через ссылку наружу, не проходит проверку.
        let outside = File::open(plain.join("way-out").join("secret.txt")).unwrap();
        assert!(opened_inside(&policy, &root, &outside).is_err());
        let ok = File::open(plain.join("inner").join("a.txt")).unwrap();
        assert!(opened_inside(&policy, &root, &ok).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_do_not_escape() {
        let (dir, root, policy) = tree();
        std::os::unix::fs::symlink(dir.path().join("outside"), root.join("way-out")).unwrap();
        std::os::unix::fs::symlink(root.join("appdir"), root.join("way-in")).unwrap();
        assert!(resolve(&policy, &root, &parts(&["way-out", "secret.txt"])).is_err());
        assert!(resolve(&policy, &root, &parts(&["way-in", "dpp.db"])).is_err());
        assert!(resolve_new(&policy, &root, &parts(&["way-out"])).is_err());
        let outside = File::open(root.join("way-out").join("secret.txt")).unwrap();
        assert!(opened_inside(&policy, &root, &outside).is_err());
    }
}
