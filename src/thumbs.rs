//! Готовые миниатюры фото на Windows: картинку делает система (тот же кэш, что у Проводника, с учётом
//! поворота из EXIF), узел сохраняет маленький JPEG в `<данные>/thumbs`. На Android миниатюры даёт MediaStore.

use std::path::Path;

/// Сторона миниатюры в точках.
const SIDE: i32 = 960;

/// Миниатюра файла из кэша или новая. `None` — система сделать её не смогла (или это не Windows).
pub fn get(data_dir: &Path, file: &Path) -> Option<Vec<u8>> {
    use sha2::{Digest, Sha256};
    let meta = std::fs::metadata(file).ok()?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let key = format!("{}|{mtime}|{}|{SIDE}", file.to_string_lossy(), meta.len());
    let dir = data_dir.join("thumbs");
    let cached = dir.join(format!(
        "{}.jpg",
        Sha256::digest(key.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    ));
    if let Ok(bytes) = std::fs::read(&cached) {
        if !bytes.is_empty() {
            return Some(bytes);
        }
    }
    std::fs::create_dir_all(&dir).ok()?;
    // Два запроса одной миниатюры не должны читать недописанный файл: пишем рядом и переименовываем.
    let part = dir.join(format!("{}.part", uuid::Uuid::new_v4().simple()));
    let made = render(file, &part);
    if made && std::fs::rename(&part, &cached).is_err() {
        let _ = std::fs::remove_file(&part);
    }
    if !made {
        let _ = std::fs::remove_file(&part);
        return None;
    }
    std::fs::read(&cached).ok().filter(|b| !b.is_empty())
}

#[cfg(not(windows))]
fn render(_file: &Path, _out: &Path) -> bool {
    false
}

#[cfg(windows)]
fn render(file: &Path, out: &Path) -> bool {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::OnceLock;
    use windows_sys::core::{GUID, HRESULT};
    use windows_sys::Win32::Foundation::SIZE;
    use windows_sys::Win32::Graphics::Gdi::{DeleteObject, HBITMAP};
    use windows_sys::Win32::Graphics::GdiPlus as gp;
    use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    use windows_sys::Win32::UI::Shell::SHCreateItemFromParsingName;

    const IID_IMAGE_FACTORY: GUID = GUID::from_u128(0xbcc18b79_ba16_442f_80c4_8a59c30c463b);
    const JPEG_ENCODER: GUID = GUID::from_u128(0x557cf401_1a04_11d3_9a73_0000f81ef32e);
    const THUMBNAIL_ONLY: i32 = 0x8;

    #[repr(C)]
    struct FactoryVtbl {
        query_interface: *const c_void,
        add_ref: *const c_void,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
        get_image: unsafe extern "system" fn(*mut c_void, SIZE, i32, *mut HBITMAP) -> HRESULT,
    }

    static GDIPLUS: OnceLock<bool> = OnceLock::new();
    let ready = *GDIPLUS.get_or_init(|| {
        let input = gp::GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        let mut token = 0usize;
        // SAFETY: структуры заполнены по документации; GDI+ живёт до конца процесса.
        unsafe { gp::GdiplusStartup(&mut token, &input, std::ptr::null_mut()) == 0 }
    });
    if !ready {
        return false;
    }
    let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain(Some(0)).collect() };
    // Оболочка не понимает путь с префиксом `\\?\`, который даёт canonicalize.
    let text = file.to_string_lossy();
    let plain = text
        .strip_prefix(r"\\?\")
        .unwrap_or(&text)
        .replace('/', "\\");
    let source = wide(Path::new(&plain));
    let target = wide(out);
    // SAFETY: строки заканчиваются нулём и живут до конца блока; все полученные объекты освобождаются здесь же.
    unsafe {
        let com = CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED as u32);
        let mut saved = false;
        let mut factory: *mut c_void = std::ptr::null_mut();
        if SHCreateItemFromParsingName(
            source.as_ptr(),
            std::ptr::null_mut(),
            &IID_IMAGE_FACTORY,
            &mut factory,
        ) >= 0
            && !factory.is_null()
        {
            let vtbl = &**(factory as *const *const FactoryVtbl);
            let mut bitmap: HBITMAP = std::ptr::null_mut();
            let size = SIZE { cx: SIDE, cy: SIDE };
            if (vtbl.get_image)(factory, size, THUMBNAIL_ONLY, &mut bitmap) >= 0
                && !bitmap.is_null()
            {
                let mut image: *mut gp::GpBitmap = std::ptr::null_mut();
                if gp::GdipCreateBitmapFromHBITMAP(bitmap, std::ptr::null_mut(), &mut image) == 0 {
                    saved = gp::GdipSaveImageToFile(
                        image.cast(),
                        target.as_ptr(),
                        &JPEG_ENCODER,
                        std::ptr::null(),
                    ) == 0;
                    gp::GdipDisposeImage(image.cast());
                }
                DeleteObject(bitmap);
            }
            (vtbl.release)(factory);
        }
        if com >= 0 {
            CoUninitialize();
        }
        saved
    }
}

#[cfg(all(test, windows))]
mod tests {
    /// Несжатая картинка 4000×3000: миниатюра должна получиться маленьким JPEG и со второго раза браться из кэша.
    #[test]
    fn makes_a_small_cached_jpeg() {
        let dir = tempfile::tempdir().unwrap();
        let (w, h) = (4000u32, 3000u32);
        let data = w * h * 3;
        let mut bmp = b"BM".to_vec();
        for v in [54 + data, 0, 54, 40, w, h] {
            bmp.extend_from_slice(&v.to_le_bytes());
        }
        bmp.extend_from_slice(&[1, 0, 24, 0]);
        bmp.resize(54, 0);
        bmp.extend((0..data).map(|i| (i / 4000) as u8));
        let file = dir.path().join("big.bmp");
        std::fs::write(&file, &bmp).unwrap();
        let start = std::time::Instant::now();
        let first = super::get(dir.path(), &file).expect("thumbnail");
        let made = start.elapsed();
        let start = std::time::Instant::now();
        let second = super::get(dir.path(), &file).expect("cached thumbnail");
        println!(
            "source {} bytes, thumbnail {} bytes, made in {made:?}, cached in {:?}",
            bmp.len(),
            first.len(),
            start.elapsed()
        );
        assert_eq!(&first[..2], &[0xff, 0xd8]);
        assert_eq!(first, second);
        assert!(first.len() < 300_000);
    }
}
