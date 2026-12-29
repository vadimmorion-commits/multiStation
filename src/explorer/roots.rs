//! Корни и запреты этого устройства.
//!
//! Windows — локальные и съёмные диски без системных мест и быстрые переходы в «Загрузки», «Рабочий стол»
//! и «Документы»; Android — только «Фото», «Камера», «Документы»,
//! «Загрузки»; прочие системы — домашняя папка.

use super::access::{Level, Share};
use super::paths::{self, Policy};
use crate::db::Node;
use crate::error::AppResult;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Root {
    pub id: String,
    pub name: String,
    /// `drive`, `photos`, `camera`, `documents`, `downloads`, `desktop`, `home`, `folder` или `share`.
    pub kind: &'static str,
    /// Раскрытый путь.
    pub path: PathBuf,
    /// Можно добавлять файлы и папки.
    pub write: bool,
    /// Можно заменять существующие файлы.
    pub replace: bool,
    /// Можно отправлять в корзину (и переносить).
    pub trash: bool,
}

pub struct Env {
    pub policy: Policy,
    pub roots: Vec<Root>,
}

impl Env {
    pub fn root(&self, id: &str) -> AppResult<&Root> {
        self.roots
            .iter()
            .find(|r| r.id == id)
            .ok_or_else(paths::denied)
    }
}

/// Что закрыто всегда: каталог данных программы, сама программа и системные папки.
pub fn policy(node: &Node) -> Policy {
    let test = node.explorer.test_roots();
    let mut policy = Policy::new(cfg!(windows) || test.is_some());
    policy.deny(&node.data_dir);
    if let Ok(exe) = std::env::current_exe() {
        policy.deny(&exe);
    }
    for path in crate::organizer::io::system_paths() {
        policy.deny(&path);
    }
    match test {
        Some(roots) => roots.iter().for_each(|r| policy.treat_as_drive(r)),
        // Профиль, перенесённый на другой диск или в другую папку: правило по именам его бы не узнало.
        None if cfg!(windows) => {
            for var in ["APPDATA", "LOCALAPPDATA"] {
                if let Some(value) = std::env::var_os(var) {
                    policy.deny(Path::new(&value));
                }
            }
        }
        None => {}
    }
    policy
}

/// Тестовый процесс cargo настоящие диски не отдаёт никогда.
fn test_process() -> bool {
    cfg!(test) || std::env::current_exe().is_ok_and(|exe| crate::tray::is_cargo_test_exe(&exe))
}

#[cfg(windows)]
fn system_roots() -> Vec<(String, String, &'static str, PathBuf)> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    // Съёмный, жёсткий и диск в памяти. Сетевые (4) не отдаются: они ведут на другие компьютеры.
    const LOCAL: [u32; 3] = [2, 3, 6];
    // SAFETY: вызов без аргументов.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .filter_map(|i| {
            let letter = (b'A' + i) as char;
            let path = format!("{letter}:\\");
            let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
            // SAFETY: строка UTF-16 с завершающим нулём живёт до конца вызова.
            let kind = unsafe { GetDriveTypeW(wide.as_ptr()) };
            LOCAL.contains(&kind).then(|| {
                (
                    letter.to_ascii_lowercase().to_string(),
                    format!("{letter}:"),
                    "drive",
                    PathBuf::from(path),
                )
            })
        })
        .chain(user_folders())
        .collect()
}

/// Быстрые переходы: те же файлы, что и на дисках, но без поиска по профилю. Где папка лежит на самом деле,
/// говорит Windows (её могли перенести, например в OneDrive).
#[cfg(windows)]
fn user_folders() -> impl Iterator<Item = (String, String, &'static str, PathBuf)> {
    use windows_sys::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads};
    [
        ("downloads", "Загрузки", &FOLDERID_Downloads),
        ("desktop", "Рабочий стол", &FOLDERID_Desktop),
        ("documents", "Документы", &FOLDERID_Documents),
    ]
    .into_iter()
    .filter_map(|(id, name, folder)| {
        let path = crate::desktop_tidy::known_folder(folder)?;
        Some((id.to_string(), name.to_string(), id, path))
    })
}

#[cfg(target_os = "android")]
fn system_roots() -> Vec<(String, String, &'static str, PathBuf)> {
    [
        ("photos", "Фото", "Pictures"),
        ("camera", "Камера", "DCIM"),
        ("documents", "Документы", "Documents"),
        ("downloads", "Загрузки", "Download"),
    ]
    .into_iter()
    .map(|(id, name, dir)| {
        (
            id.to_string(),
            name.to_string(),
            id,
            Path::new("/storage/emulated/0").join(dir),
        )
    })
    .collect()
}

#[cfg(not(any(windows, target_os = "android")))]
fn system_roots() -> Vec<(String, String, &'static str, PathBuf)> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(|h| {
            vec![(
                "home".to_string(),
                "Домашняя папка".to_string(),
                "home",
                PathBuf::from(h),
            )]
        })
        .unwrap_or_default()
}

/// Все корни этого устройства с полными правами: для самого владельца и его устройств.
fn full_roots(node: &Node, policy: &Policy) -> Vec<Root> {
    let list = match node.explorer.test_roots() {
        Some(folders) => folders
            .into_iter()
            .enumerate()
            .map(|(i, path)| {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                (format!("t{i}"), name, "folder", path)
            })
            .collect(),
        None if test_process() => Vec::new(),
        None => system_roots(),
    };
    list.into_iter()
        .filter_map(|(id, name, kind, path)| {
            // Сетевой или недоступный диск не раскрывается или раскрывается в UNC.
            let real = std::fs::canonicalize(path).ok()?;
            paths::key(&real)?;
            (!policy.is_denied(&real)).then(|| Root {
                id,
                name,
                kind,
                trash: super::trash::available_on(&real),
                path: real,
                write: true,
                replace: true,
            })
        })
        .collect()
}

/// Открытая папка годится, пока она внутри разрешённых корней, не в закрытом месте и остаётся той самой: если на
/// её месте появилась ссылка в другую папку, доступ за ссылкой не открывается.
pub fn share_root(env: &Env, share: &Share) -> Option<Root> {
    let real = std::fs::canonicalize(&share.path).ok()?;
    let allowed = paths::key(&real) == paths::key(Path::new(&share.path))
        && env.roots.iter().any(|r| paths::inside(&r.path, &real));
    (allowed && real.is_dir() && !env.policy.is_denied(&real)).then(|| Root {
        id: format!("share-{}", share.id),
        name: share.name.clone(),
        kind: "share",
        path: real,
        write: share.write,
        replace: false,
        trash: false,
    })
}

/// Окружение самого владельца.
pub fn owner(node: &Node) -> Env {
    let policy = policy(node);
    let roots = full_roots(node, &policy);
    Env { policy, roots }
}

/// Окружение устройства семьи с правами `level`.
pub fn for_level(node: &Node, level: &Level) -> Env {
    let env = owner(node);
    match level {
        Level::Full => env,
        Level::Shares(shares) => {
            let roots = shares.iter().filter_map(|s| share_root(&env, s)).collect();
            Env {
                policy: env.policy,
                roots,
            }
        }
    }
}
