//! Удаление только в корзину. Где корзины нет или файл в неё не поместится, ничего не удаляется.
//!
//! Windows — `SHFileOperationW` с «отменой»; перед этим проверяется, что оболочка не удалит навсегда (не жёсткий
//! диск, корзина выключена, файл больше корзины, слишком длинный путь). Linux — `gio trash`. Android — пока нет:
//! системная корзина требует подтверждения на самом телефоне.

use super::fsops::refused;
use crate::error::AppResult;
use std::path::Path;

/// Папка вместо корзины для тестов — только в сборках разработчика.
fn test_dir() -> Option<std::path::PathBuf> {
    if cfg!(any(
        debug_assertions,
        feature = "test-hooks",
        feature = "dev-unofficial"
    )) {
        std::env::var_os("DPP_TRASH_DIR")
            .filter(|v| !v.is_empty())
            .map(Into::into)
    } else {
        None
    }
}

pub fn supported() -> bool {
    test_dir().is_some() || cfg!(not(target_os = "android"))
}

/// Есть ли корзина там, где лежит `root`: на Windows — только на несъёмных дисках.
pub fn available_on(root: &Path) -> bool {
    if test_dir().is_some() {
        return true;
    }
    #[cfg(windows)]
    {
        windows::fixed(root)
    }
    #[cfg(not(windows))]
    {
        let _ = root;
        supported()
    }
}

/// Отправить файл или папку в корзину. Путь уже проверен вызывающим.
pub fn move_to_trash(path: &Path) -> AppResult<()> {
    if let Some(dir) = test_dir() {
        std::fs::create_dir_all(&dir)?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let target = dir.join(format!("{}-{name}", uuid::Uuid::new_v4().simple()));
        return std::fs::rename(path, target).map_err(super::fsops::io_error);
    }
    system(path)
}

#[cfg(windows)]
mod windows {
    use super::*;
    use windows_sys::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeNameForVolumeMountPointW,
    };
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
    use windows_sys::Win32::UI::Shell::{
        SHFileOperationW, SHQueryRecycleBinW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI,
        FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW, SHQUERYRBINFO,
    };

    const DRIVE_FIXED: u32 = 3;
    const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    fn registry(subkey: &str, value: &str) -> Option<u32> {
        let (subkey, value) = (wide(subkey), wide(value));
        let mut data = 0u32;
        let mut size = 4u32;
        // SAFETY: строки с завершающим нулём; буфер и его размер соответствуют REG_DWORD.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                value.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&mut data as *mut u32).cast(),
                &mut size,
            )
        };
        (status == 0).then_some(data)
    }

    pub fn fixed(path: &Path) -> bool {
        let plain = crate::organizer::io::strip_long_path(path);
        let Some(drive) = plain.to_str().and_then(|t| t.get(..3)) else {
            return false;
        };
        // SAFETY: строка с завершающим нулём живёт до конца вызова.
        unsafe { GetDriveTypeW(wide(drive).as_ptr()) == DRIVE_FIXED }
    }

    /// Сколько байт принимает корзина диска `drive` (`C:\`); 0 — корзины нет.
    fn capacity(drive: &str) -> u64 {
        let root = wide(drive);
        // SAFETY: строка с завершающим нулём; структуре задан её размер.
        unsafe {
            if GetDriveTypeW(root.as_ptr()) != DRIVE_FIXED {
                return 0;
            }
            let mut info: SHQUERYRBINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<SHQUERYRBINFO>() as u32;
            if SHQueryRecycleBinW(root.as_ptr(), &mut info) != 0 {
                return 0;
            }
        }
        if registry(&format!(r"{EXPLORER}\Policies\Explorer"), "NoRecycleFiles") == Some(1) {
            return 0;
        }
        let mut volume = [0u16; 64];
        // SAFETY: длина буфера передана верно.
        let ok = unsafe {
            GetVolumeNameForVolumeMountPointW(
                root.as_ptr(),
                volume.as_mut_ptr(),
                volume.len() as u32,
            )
        };
        if ok != 0 {
            let name = String::from_utf16_lossy(&volume);
            if let (Some(from), Some(to)) = (name.find('{'), name.find('}')) {
                let key = format!(r"{EXPLORER}\Explorer\BitBucket\Volume\{}", &name[from..=to]);
                if registry(&key, "NukeOnDelete") == Some(1) {
                    return 0;
                }
                if let Some(megabytes) = registry(&key, "MaxCapacity") {
                    return u64::from(megabytes) * 1024 * 1024;
                }
            }
        }
        // Настройки ещё нет: берётся с запасом двадцатая часть диска.
        let mut total = 0u64;
        // SAFETY: строка с завершающим нулём, `total` живёт до конца вызова.
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                root.as_ptr(),
                std::ptr::null_mut(),
                &mut total,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            0
        } else {
            total / 20
        }
    }

    /// Размер файла или папки; `None` — слишком много файлов, чтобы ручаться.
    fn size_of(path: &Path, budget: &mut u32) -> Option<u64> {
        let meta = std::fs::symlink_metadata(path).ok()?;
        if !meta.is_dir() {
            return Some(meta.len());
        }
        let mut total = 0u64;
        for item in std::fs::read_dir(path).ok()? {
            *budget = budget.checked_sub(1)?;
            total = total.saturating_add(size_of(&item.ok()?.path(), budget)?);
        }
        Some(total)
    }

    pub fn recycle(path: &Path) -> AppResult<()> {
        let plain = crate::organizer::io::strip_long_path(path);
        let text = plain.to_str().ok_or_else(|| refused("explorer_no_trash"))?;
        // Оболочка не понимает длинные пути и удалила бы такой файл мимо корзины или не тот.
        let drive = text
            .get(..3)
            .filter(|d| d.ends_with(":\\") && text.encode_utf16().count() < 250)
            .ok_or_else(|| refused("explorer_no_trash"))?;
        let mut budget = 200_000;
        let size = size_of(path, &mut budget).ok_or_else(|| refused("explorer_no_trash"))?;
        if size >= capacity(drive) {
            return Err(refused("explorer_no_trash"));
        }
        // Список путей заканчивается двумя нулями.
        let from: Vec<u16> = text.encode_utf16().chain([0, 0]).collect();
        let flags = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT;
        // SAFETY: структура обнулена, `from` живёт до конца вызова и заканчивается двумя нулями.
        let (status, aborted) = unsafe {
            let mut op: SHFILEOPSTRUCTW = std::mem::zeroed();
            op.wFunc = FO_DELETE;
            op.pFrom = from.as_ptr();
            op.fFlags = flags as u16;
            let status = SHFileOperationW(&mut op);
            (status, op.fAnyOperationsAborted)
        };
        if status != 0 || aborted != 0 || std::fs::symlink_metadata(path).is_ok() {
            return Err(refused("explorer_busy"));
        }
        Ok(())
    }
}

#[cfg(windows)]
fn system(path: &Path) -> AppResult<()> {
    // Тестовый процесс cargo настоящую корзину не трогает.
    if cfg!(test) || std::env::current_exe().is_ok_and(|exe| crate::tray::is_cargo_test_exe(&exe)) {
        return Err(refused("explorer_no_trash"));
    }
    windows::recycle(path)
}

#[cfg(not(windows))]
fn system(path: &Path) -> AppResult<()> {
    let ok = cfg!(not(target_os = "android"))
        && std::process::Command::new("gio")
            .arg("trash")
            .arg("--")
            .arg(path)
            .status()
            .is_ok_and(|s| s.success());
    if ok {
        Ok(())
    } else {
        Err(refused("explorer_no_trash"))
    }
}
