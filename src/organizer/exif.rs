//! Метаданные фото и видео без внешних библиотек: EXIF из JPEG (сегмент APP1) и из TIFF, дата создания из атома
//! `mvhd` файлов MP4/MOV.
//!
//! Правила безопасности: любая ошибка (обрезанный файл, выход за границы, зацикленные или огромные счётчики) даёт
//! «нет данных», паники нет. Пределы: сегменты JPEG, записи IFD, длина строк, число атомов и глубина проходятся
//! ограниченно. JPEG читается по сегментам до начала данных изображения (SOS) и не дальше [`JPEG_SCAN_LIMIT`];
//! TIFF/RAW — только начало файла ([`MAX_TIFF_BYTES`]); для TIFF с таблицей в конце файла данных не будет.

use super::dates::{self, Ymd};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Сколько байт начала файла читается для разбора EXIF в памяти (тесты, [`parse_image`]).
pub const MAX_PHOTO_BYTES: usize = 4 * 1024 * 1024;
/// JPEG: сегменты ищутся не дальше этого смещения (EXIF всегда в начале, до данных изображения).
pub const JPEG_SCAN_LIMIT: u64 = 256 * 1024;
/// TIFF и RAW (DNG, NEF, CR2, ARW...): сколько байт начала файла читается. IFD0 и EXIF IFD у них в начале.
pub const MAX_TIFF_BYTES: usize = 1024 * 1024;
const MAX_JPEG_SEGMENTS: usize = 256;
const MAX_IFD_ENTRIES: usize = 512;
const MAX_ASCII: usize = 1024;
const MAX_RATIONALS: u32 = 8;
const MAX_TOP_ATOMS: usize = 512;
const MAX_MOOV_CHILDREN: usize = 256;

/// Что удалось прочитать из фото.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct PhotoMeta {
    /// Тег 0x9003 `DateTimeOriginal`: момент съёмки.
    pub date_original: Option<String>,
    /// Тег 0x9004 `DateTimeDigitized` (в новых версиях стандарта `CreateDate`).
    pub create_date: Option<String>,
    /// Тег 0x0132 `DateTime` (изменение файла): в выбор даты съёмки не входит.
    pub date_modified: Option<String>,
    pub make: Option<String>,
    pub model: Option<String>,
    /// Широта и долгота в градусах (юг и запад отрицательные).
    pub gps: Option<(f64, f64)>,
}

impl PhotoMeta {
    pub fn is_empty(&self) -> bool {
        *self == PhotoMeta::default()
    }

    /// Дата съёмки: `DateTimeOriginal`, затем `CreateDate`.
    pub fn taken(&self) -> Option<Ymd> {
        self.date_original
            .as_deref()
            .and_then(dates::parse_exif_datetime)
            .or_else(|| {
                self.create_date
                    .as_deref()
                    .and_then(dates::parse_exif_datetime)
            })
    }
}

// ---------------------------------------------------------------- TIFF

struct Tiff<'a> {
    d: &'a [u8],
    le: bool,
}

#[derive(Clone, Copy)]
struct Entry {
    tag: u16,
    typ: u16,
    count: u32,
    /// Смещение 4-байтового поля значения внутри записи.
    field: usize,
}

fn type_size(t: u16) -> Option<usize> {
    Some(match t {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 | 13 => 4,
        5 | 10 | 12 => 8,
        _ => return None,
    })
}

impl<'a> Tiff<'a> {
    fn new(d: &'a [u8]) -> Option<Tiff<'a>> {
        if d.len() < 8 {
            return None;
        }
        let le = match &d[..2] {
            b"II" => true,
            b"MM" => false,
            _ => return None,
        };
        let t = Tiff { d, le };
        if t.u16(2)? != 42 {
            return None;
        }
        Some(t)
    }

    fn u16(&self, off: usize) -> Option<u16> {
        let b = self.d.get(off..off.checked_add(2)?)?;
        Some(if self.le {
            u16::from_le_bytes([b[0], b[1]])
        } else {
            u16::from_be_bytes([b[0], b[1]])
        })
    }

    fn u32(&self, off: usize) -> Option<u32> {
        let b = self.d.get(off..off.checked_add(4)?)?;
        let a = [b[0], b[1], b[2], b[3]];
        Some(if self.le {
            u32::from_le_bytes(a)
        } else {
            u32::from_be_bytes(a)
        })
    }

    /// Записи IFD по смещению; число записей ограничено, обрезанная таблица читается до границы данных.
    fn entries(&self, ifd: usize) -> Vec<Entry> {
        let Some(n) = self.u16(ifd) else {
            return Vec::new();
        };
        let n = (n as usize).min(MAX_IFD_ENTRIES);
        let mut out = Vec::with_capacity(n.min(64));
        for i in 0..n {
            let Some(base) = ifd.checked_add(2).and_then(|b| b.checked_add(i * 12)) else {
                break;
            };
            let (Some(tag), Some(typ), Some(count)) =
                (self.u16(base), self.u16(base + 2), self.u32(base + 4))
            else {
                break;
            };
            out.push(Entry {
                tag,
                typ,
                count,
                field: base + 8,
            });
        }
        out
    }

    /// Где лежит значение: (смещение, размер). До 4 байт лежат в самой записи, больше — по смещению.
    /// Общий размер и границы проверяются.
    fn locate(&self, e: &Entry, max: usize) -> Option<(usize, usize)> {
        let size = type_size(e.typ)?.checked_mul(e.count as usize)?;
        if size == 0 || size > max {
            return None;
        }
        let off = if size <= 4 {
            e.field
        } else {
            self.u32(e.field)? as usize
        };
        let end = off.checked_add(size)?;
        if end > self.d.len() {
            return None;
        }
        Some((off, size))
    }

    fn bytes(&self, e: &Entry, max: usize) -> Option<&'a [u8]> {
        let (off, size) = self.locate(e, max)?;
        self.d.get(off..off + size)
    }

    fn ascii(&self, e: &Entry) -> Option<String> {
        if e.typ != 2 && e.typ != 7 {
            return None;
        }
        let b = self.bytes(e, MAX_ASCII)?;
        let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        let s = String::from_utf8_lossy(&b[..end]).trim().to_string();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }

    fn long(&self, e: &Entry) -> Option<u32> {
        match (e.typ, e.count) {
            (4, 1) => self.u32(e.field),
            (3, 1) => self.u16(e.field).map(u32::from),
            _ => None,
        }
    }

    /// Беззнаковые рациональные числа (числитель/знаменатель); нулевой знаменатель — «нет данных».
    fn rationals(&self, e: &Entry) -> Option<Vec<f64>> {
        if e.typ != 5 || e.count == 0 || e.count > MAX_RATIONALS {
            return None;
        }
        let (off, _) = self.locate(e, 8 * MAX_RATIONALS as usize)?;
        let mut out = Vec::new();
        for i in 0..e.count as usize {
            let num = self.u32(off + i * 8)?;
            let den = self.u32(off + i * 8 + 4)?;
            if den == 0 {
                return None;
            }
            out.push(num as f64 / den as f64);
        }
        Some(out)
    }

    fn gps_coord(
        &self,
        ifd: &[Entry],
        tag_ref: u16,
        tag_val: u16,
        neg: u8,
        limit: f64,
    ) -> Option<f64> {
        let r = ifd.iter().find(|e| e.tag == tag_ref)?;
        let reference = self.ascii(r)?.to_ascii_uppercase();
        let v = self.rationals(ifd.iter().find(|e| e.tag == tag_val)?)?;
        let deg = v.first().copied()?
            + v.get(1).copied().unwrap_or(0.0) / 60.0
            + v.get(2).copied().unwrap_or(0.0) / 3600.0;
        if !deg.is_finite() || deg > limit {
            return None;
        }
        Some(if reference.as_bytes().first() == Some(&neg) {
            -deg
        } else {
            deg
        })
    }
}

/// Разбор TIFF-заголовка и IFD (формат EXIF). Любая ошибка — `None`.
pub fn parse_tiff(d: &[u8]) -> Option<PhotoMeta> {
    let t = Tiff::new(d)?;
    let ifd0_off = t.u32(4)? as usize;
    let mut meta = PhotoMeta::default();
    // Каждый IFD читается не более одного раза: зацикленные указатели невозможны, вложенность не рекурсивна.
    let mut visited: Vec<usize> = vec![ifd0_off];
    let ifd0 = t.entries(ifd0_off);
    let mut exif_ifd: Vec<Entry> = Vec::new();
    let mut gps_ifd: Vec<Entry> = Vec::new();
    for e in &ifd0 {
        match e.tag {
            0x010F => meta.make = t.ascii(e),
            0x0110 => meta.model = t.ascii(e),
            0x0132 => meta.date_modified = t.ascii(e),
            0x9003 => meta.date_original = t.ascii(e),
            0x9004 => meta.create_date = t.ascii(e),
            0x8769 => {
                if let Some(off) = t.long(e).map(|v| v as usize) {
                    if !visited.contains(&off) {
                        visited.push(off);
                        exif_ifd = t.entries(off);
                    }
                }
            }
            0x8825 => {
                if let Some(off) = t.long(e).map(|v| v as usize) {
                    if !visited.contains(&off) {
                        visited.push(off);
                        gps_ifd = t.entries(off);
                    }
                }
            }
            _ => {}
        }
    }
    for e in &exif_ifd {
        match e.tag {
            0x9003 => meta.date_original = t.ascii(e).or(meta.date_original.take()),
            0x9004 => meta.create_date = t.ascii(e).or(meta.create_date.take()),
            _ => {}
        }
    }
    if !gps_ifd.is_empty() {
        let lat = t.gps_coord(&gps_ifd, 1, 2, b'S', 90.0);
        let lon = t.gps_coord(&gps_ifd, 3, 4, b'W', 180.0);
        if let (Some(lat), Some(lon)) = (lat, lon) {
            // (0, 0) — типичное «координат нет» у камер без приёмника.
            if lat != 0.0 || lon != 0.0 {
                meta.gps = Some((lat, lon));
            }
        }
    }
    if meta.is_empty() {
        None
    } else {
        Some(meta)
    }
}

// ---------------------------------------------------------------- JPEG

/// Разбор JPEG: ищет сегмент APP1 `Exif\0\0` до начала данных изображения.
pub fn parse_jpeg(d: &[u8]) -> Option<PhotoMeta> {
    if d.len() < 4 || d[0] != 0xFF || d[1] != 0xD8 {
        return None;
    }
    let mut pos = 2usize;
    for _ in 0..MAX_JPEG_SEGMENTS {
        // Пропуск байтов-заполнителей 0xFF.
        while d.get(pos) == Some(&0xFF) && d.get(pos + 1) == Some(&0xFF) {
            pos += 1;
        }
        if d.get(pos)? != &0xFF {
            return None;
        }
        let marker = *d.get(pos + 1)?;
        match marker {
            0xD9 | 0xDA => return None, // конец изображения или начало данных
            0x01 | 0xD0..=0xD7 => {
                pos += 2;
                continue;
            }
            _ => {}
        }
        let len = u16::from_be_bytes([*d.get(pos + 2)?, *d.get(pos + 3)?]) as usize;
        if len < 2 {
            return None;
        }
        let start = pos + 4;
        // Обрезанный сегмент читается до конца данных: таблицы IFD сами проверяют границы.
        let end = (pos + 2 + len).min(d.len());
        if marker == 0xE1 && end > start {
            let seg = &d[start..end];
            if seg.len() > 6 && &seg[..6] == b"Exif\0\0" {
                if let Some(m) = parse_tiff(&seg[6..]) {
                    return Some(m);
                }
            }
        }
        pos = pos.checked_add(2 + len)?;
        if pos >= d.len() {
            return None;
        }
    }
    None
}

/// Определяет формат по заголовку: JPEG или TIFF (в том числе DNG, NEF, CR2, ARW).
pub fn parse_image(d: &[u8]) -> Option<PhotoMeta> {
    if d.len() >= 2 && d[0] == 0xFF && d[1] == 0xD8 {
        parse_jpeg(d)
    } else if d.len() >= 4 && (&d[..4] == b"II*\0" || &d[..4] == b"MM\0*") {
        parse_tiff(d)
    } else {
        None
    }
}

/// Читает EXIF из файла. JPEG — по сегментам: заголовок каждого сегмента, тело только у APP1, остальные
/// пропускаются переходом; чтение останавливается на начале данных изображения (SOS) или после
/// [`JPEG_SCAN_LIMIT`]. TIFF/RAW — первые [`MAX_TIFF_BYTES`]. Нет файла, нет EXIF или ошибка — `None`.
pub fn read_photo(path: &Path) -> Option<PhotoMeta> {
    let f = File::open(super::io::long_path(path)).ok()?;
    let mut r = std::io::BufReader::with_capacity(16 * 1024, f);
    let mut head = [0u8; 4];
    r.read_exact(&mut head).ok()?;
    if head[0] == 0xFF && head[1] == 0xD8 {
        return read_jpeg_stream(&mut r, &head);
    }
    if &head == b"II*\0" || &head == b"MM\0*" {
        let mut buf = head.to_vec();
        r.take((MAX_TIFF_BYTES - 4) as u64)
            .read_to_end(&mut buf)
            .ok()?;
        return parse_tiff(&buf);
    }
    None
}

/// Потоковый разбор JPEG: `head` — первые 4 байта (SOI и начало первого маркера), читатель стоит после них.
fn read_jpeg_stream<R: Read + Seek>(r: &mut R, head: &[u8; 4]) -> Option<PhotoMeta> {
    let mut pos: u64 = 2;
    // Первый маркер уже прочитан вместе с SOI.
    let mut marker_bytes = [head[2], head[3]];
    for _ in 0..MAX_JPEG_SEGMENTS {
        if pos > JPEG_SCAN_LIMIT {
            return None;
        }
        // Байты-заполнители 0xFF перед маркером.
        while marker_bytes[0] == 0xFF && marker_bytes[1] == 0xFF {
            let mut b = [0u8; 1];
            r.read_exact(&mut b).ok()?;
            marker_bytes = [0xFF, b[0]];
            pos += 1;
        }
        if marker_bytes[0] != 0xFF {
            return None;
        }
        let marker = marker_bytes[1];
        match marker {
            0xD9 | 0xDA => return None, // конец изображения или начало данных
            0x01 | 0xD0..=0xD7 => {
                pos += 2;
                r.read_exact(&mut marker_bytes).ok()?;
                continue;
            }
            _ => {}
        }
        let mut len_bytes = [0u8; 2];
        r.read_exact(&mut len_bytes).ok()?;
        let len = u16::from_be_bytes(len_bytes) as u64;
        if len < 2 {
            return None;
        }
        let body_len = len - 2;
        if marker == 0xE1 {
            // Тело сегмента не длиннее 64 КиБ (длина — u16); обрезанный сегмент читается до конца файла.
            let mut seg = Vec::with_capacity(body_len as usize);
            r.by_ref().take(body_len).read_to_end(&mut seg).ok()?;
            if seg.len() > 6 && &seg[..6] == b"Exif\0\0" {
                if let Some(m) = parse_tiff(&seg[6..]) {
                    return Some(m);
                }
            }
            if (seg.len() as u64) < body_len {
                return None;
            }
        } else {
            r.seek(SeekFrom::Current(body_len as i64)).ok()?;
        }
        pos = pos.checked_add(2 + len)?;
        if r.read_exact(&mut marker_bytes).is_err() {
            return None;
        }
    }
    None
}

// ---------------------------------------------------------------- MP4 / MOV

/// Что известно о видеофайле из `mvhd`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoMeta {
    /// Сырое значение «дата создания» в секундах от 1904 года (0 — не задано).
    pub created_mac: u64,
    /// Дата создания, если она в допустимом диапазоне годов.
    pub created: Option<Ymd>,
}

fn read_at<R: Read + Seek>(r: &mut R, pos: u64, buf: &mut [u8]) -> Option<()> {
    r.seek(SeekFrom::Start(pos)).ok()?;
    r.read_exact(buf).ok()
}

/// Заголовок атома: (размер всего атома, длина заголовка, тип). Размер 0 означает «до конца контейнера».
fn atom_header<R: Read + Seek>(r: &mut R, pos: u64, end: u64) -> Option<(u64, u64, [u8; 4])> {
    if pos.checked_add(8)? > end {
        return None;
    }
    let mut h = [0u8; 8];
    read_at(r, pos, &mut h)?;
    let size32 = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64;
    let typ = [h[4], h[5], h[6], h[7]];
    if !typ.iter().all(|b| (0x20..0x7F).contains(b) || *b == 0xA9) {
        return None; // это не атом: мусор
    }
    match size32 {
        0 => Some((end - pos, 8, typ)),
        1 => {
            let mut b = [0u8; 8];
            read_at(r, pos + 8, &mut b)?;
            let size = u64::from_be_bytes(b);
            if size < 16 {
                return None;
            }
            Some((size, 16, typ))
        }
        s if s < 8 => None,
        s => Some((s, 8, typ)),
    }
}

fn read_mvhd<R: Read + Seek>(r: &mut R, content: u64, end: u64) -> Option<VideoMeta> {
    let mut v = [0u8; 4];
    if content.checked_add(4)? > end {
        return None;
    }
    read_at(r, content, &mut v)?;
    let created = match v[0] {
        0 => {
            let mut b = [0u8; 4];
            if content + 8 > end {
                return None;
            }
            read_at(r, content + 4, &mut b)?;
            u32::from_be_bytes(b) as u64
        }
        1 => {
            let mut b = [0u8; 8];
            if content + 12 > end {
                return None;
            }
            read_at(r, content + 4, &mut b)?;
            u64::from_be_bytes(b)
        }
        _ => return None,
    };
    Some(VideoMeta {
        created_mac: created,
        created: dates::from_mac_epoch(created),
    })
}

/// Проходит атомы верхнего уровня до `moov`, внутри него ищет `mvhd`. Содержимое `mdat` не читается (только перемотка).
pub fn parse_mp4<R: Read + Seek>(r: &mut R) -> Option<VideoMeta> {
    let len = r.seek(SeekFrom::End(0)).ok()?;
    let mut pos = 0u64;
    for _ in 0..MAX_TOP_ATOMS {
        let (size, hl, typ) = atom_header(r, pos, len)?;
        let atom_end = pos.checked_add(size)?.min(len); // обрезанный файл: до конца данных
        if &typ == b"moov" {
            let mut cpos = pos + hl;
            for _ in 0..MAX_MOOV_CHILDREN {
                let (csize, chl, ctyp) = atom_header(r, cpos, atom_end)?;
                let cend = cpos.checked_add(csize)?.min(atom_end);
                if &ctyp == b"mvhd" {
                    return read_mvhd(r, cpos + chl, cend);
                }
                cpos = cend;
                if cpos >= atom_end {
                    return None;
                }
            }
            return None;
        }
        if atom_end <= pos {
            return None;
        }
        pos = atom_end;
        if pos >= len {
            return None;
        }
    }
    None
}

/// Метаданные видеофайла по пути; не MP4/MOV, битый файл или нет `mvhd` — `None`.
pub fn read_video(path: &Path) -> Option<VideoMeta> {
    let mut f = File::open(super::io::long_path(path)).ok()?;
    parse_mp4(&mut f)
}

// ---------------------------------------------------------------- тесты

#[doc(hidden)]
pub mod testdata {
    //! Мини-файлы для тестов (модульных и интеграционных `tests/organizer.rs`): TIFF с EXIF, JPEG с APP1, MP4 с `mvhd`.

    fn ascii_entry(le: bool, tag: u16, off: u32, count: u32) -> Vec<u8> {
        entry(le, tag, 2, count, off)
    }

    fn entry(le: bool, tag: u16, typ: u16, count: u32, val: u32) -> Vec<u8> {
        let mut v = Vec::new();
        for x in [tag as u32, typ as u32] {
            let b = (x as u16).to_le_bytes();
            if le {
                v.extend_from_slice(&b);
            } else {
                v.extend_from_slice(&[b[1], b[0]]);
            }
        }
        for x in [count, val] {
            v.extend_from_slice(&if le { x.to_le_bytes() } else { x.to_be_bytes() });
        }
        v
    }

    fn p16(le: bool, x: u16) -> [u8; 2] {
        if le {
            x.to_le_bytes()
        } else {
            x.to_be_bytes()
        }
    }
    fn p32(le: bool, x: u32) -> [u8; 4] {
        if le {
            x.to_le_bytes()
        } else {
            x.to_be_bytes()
        }
    }

    /// TIFF с IFD0 (Make, Model, Exif IFD, GPS IFD), Exif IFD (DateTimeOriginal) и GPS IFD.
    pub fn tiff(
        le: bool,
        date: &str,
        lat: (u32, u32, u32),
        lat_ref: &str,
        lon: (u32, u32, u32),
        lon_ref: &str,
    ) -> Vec<u8> {
        let mut d: Vec<u8> = Vec::new();
        d.extend_from_slice(if le { b"II" } else { b"MM" });
        d.extend_from_slice(&p16(le, 42));
        d.extend_from_slice(&p32(le, 8));
        // IFD0 по смещению 8: 4 записи.
        let ifd0 = 8usize;
        let ifd0_len = 2 + 4 * 12 + 4;
        let exif_off = ifd0 + ifd0_len;
        let exif_len = 2 + 1 * 12 + 4;
        let gps_off = exif_off + exif_len;
        let gps_len = 2 + 4 * 12 + 4;
        let data_off = gps_off + gps_len;
        let make = b"TestCam\0";
        let model = b"X100\0";
        let mut data: Vec<u8> = Vec::new();
        let make_off = data_off + data.len();
        data.extend_from_slice(make);
        let model_off = data_off + data.len();
        data.extend_from_slice(model);
        let mut date_b = date.as_bytes().to_vec();
        date_b.push(0);
        let date_off = data_off + data.len();
        data.extend_from_slice(&date_b);
        let lat_off = data_off + data.len();
        for (n, dn) in [(lat.0, 1u32), (lat.1, 1), (lat.2, 100)] {
            data.extend_from_slice(&p32(le, n));
            data.extend_from_slice(&p32(le, dn));
        }
        let lon_off = data_off + data.len();
        for (n, dn) in [(lon.0, 1u32), (lon.1, 1), (lon.2, 100)] {
            data.extend_from_slice(&p32(le, n));
            data.extend_from_slice(&p32(le, dn));
        }
        d.extend_from_slice(&p16(le, 4));
        d.extend(ascii_entry(le, 0x010F, make_off as u32, make.len() as u32));
        d.extend(ascii_entry(
            le,
            0x0110,
            model_off as u32,
            model.len() as u32,
        ));
        d.extend(entry(le, 0x8769, 4, 1, exif_off as u32));
        d.extend(entry(le, 0x8825, 4, 1, gps_off as u32));
        d.extend_from_slice(&p32(le, 0));
        // Exif IFD.
        d.extend_from_slice(&p16(le, 1));
        d.extend(ascii_entry(
            le,
            0x9003,
            date_off as u32,
            date_b.len() as u32,
        ));
        d.extend_from_slice(&p32(le, 0));
        // GPS IFD: LatRef (ASCII, значение прямо в записи), Lat, LonRef, Lon.
        d.extend_from_slice(&p16(le, 4));
        let mut e = entry(le, 1, 2, 2, 0);
        e[8] = lat_ref.as_bytes()[0];
        e[9] = 0;
        d.extend(e);
        d.extend(entry(le, 2, 5, 3, lat_off as u32));
        let mut e = entry(le, 3, 2, 2, 0);
        e[8] = lon_ref.as_bytes()[0];
        e[9] = 0;
        d.extend(e);
        d.extend(entry(le, 4, 5, 3, lon_off as u32));
        d.extend_from_slice(&p32(le, 0));
        assert_eq!(d.len(), data_off);
        d.extend(data);
        d
    }

    /// Минимальный JPEG: SOI, APP0 (JFIF), APP1 (Exif), SOS и EOI.
    pub fn jpeg_with_exif(tiff: &[u8]) -> Vec<u8> {
        let mut j = vec![0xFF, 0xD8];
        j.extend_from_slice(&[0xFF, 0xE0, 0x00, 0x10]);
        j.extend_from_slice(b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
        let seg_len = 2 + 6 + tiff.len();
        j.extend_from_slice(&[0xFF, 0xE1]);
        j.extend_from_slice(&(seg_len as u16).to_be_bytes());
        j.extend_from_slice(b"Exif\0\0");
        j.extend_from_slice(tiff);
        j.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x02, 0x11, 0x22, 0xFF, 0xD9]);
        j
    }

    fn atom(typ: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut a = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        a.extend_from_slice(typ);
        a.extend_from_slice(body);
        a
    }

    /// Минимальный MP4: ftyp, mdat (заглушка), moov{mvhd}.
    pub fn mp4(created_mac: u64, v1: bool) -> Vec<u8> {
        let mut mvhd = Vec::new();
        if v1 {
            mvhd.extend_from_slice(&[1, 0, 0, 0]);
            mvhd.extend_from_slice(&created_mac.to_be_bytes());
            mvhd.extend_from_slice(&created_mac.to_be_bytes());
            mvhd.extend_from_slice(&1000u32.to_be_bytes());
            mvhd.extend_from_slice(&5000u64.to_be_bytes());
        } else {
            mvhd.extend_from_slice(&[0, 0, 0, 0]);
            mvhd.extend_from_slice(&(created_mac as u32).to_be_bytes());
            mvhd.extend_from_slice(&(created_mac as u32).to_be_bytes());
            mvhd.extend_from_slice(&1000u32.to_be_bytes());
            mvhd.extend_from_slice(&5000u32.to_be_bytes());
        }
        mvhd.extend_from_slice(&[0u8; 80]);
        let mut f = atom(b"ftyp", b"isom\0\0\x02\0isomiso2mp41");
        f.extend(atom(b"mdat", &[0xAB; 64]));
        f.extend(atom(b"moov", &atom(b"mvhd", &mvhd)));
        f
    }
}

#[cfg(test)]
mod tests {
    use super::testdata::*;
    use super::*;
    use std::io::Cursor;

    fn lcg(seed: &mut u64) -> u8 {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (*seed >> 33) as u8
    }

    #[test]
    fn tiff_both_byte_orders() {
        for le in [true, false] {
            let t = tiff(
                le,
                "2024:03:15 10:15:00",
                (55, 45, 3000),
                "N",
                (37, 37, 1500),
                "E",
            );
            let m = parse_tiff(&t).unwrap_or_else(|| panic!("le={le}"));
            assert_eq!(m.date_original.as_deref(), Some("2024:03:15 10:15:00"));
            assert_eq!(m.make.as_deref(), Some("TestCam"));
            assert_eq!(m.model.as_deref(), Some("X100"));
            let (lat, lon) = m.gps.unwrap();
            assert!(
                (lat - (55.0 + 45.0 / 60.0 + 30.0 / 3600.0)).abs() < 1e-9,
                "{lat}"
            );
            assert!(
                (lon - (37.0 + 37.0 / 60.0 + 15.0 / 3600.0)).abs() < 1e-9,
                "{lon}"
            );
            assert_eq!(m.taken(), Ymd::new(2024, 3, 15));
        }
    }

    #[test]
    fn gps_south_and_west_are_negative_and_bad_values_dropped() {
        let t = tiff(
            true,
            "2020:01:02 03:04:05",
            (33, 52, 0),
            "S",
            (151, 12, 0),
            "W",
        );
        let (lat, lon) = parse_tiff(&t).unwrap().gps.unwrap();
        assert!(lat < 0.0 && lon < 0.0);
        // Широта 95 градусов невозможна: координаты отбрасываются, остальное остаётся.
        let t = tiff(
            true,
            "2020:01:02 03:04:05",
            (95, 0, 0),
            "N",
            (10, 0, 0),
            "E",
        );
        let m = parse_tiff(&t).unwrap();
        assert!(m.gps.is_none());
        assert!(m.date_original.is_some());
        // (0, 0) — «нет координат».
        let t = tiff(true, "2020:01:02 03:04:05", (0, 0, 0), "N", (0, 0, 0), "E");
        assert!(parse_tiff(&t).unwrap().gps.is_none());
    }

    #[test]
    fn jpeg_with_app1() {
        let t = tiff(
            false,
            "2019:12:31 23:59:59",
            (10, 0, 0),
            "N",
            (20, 0, 0),
            "E",
        );
        let j = jpeg_with_exif(&t);
        let m = parse_image(&j).unwrap();
        assert_eq!(m.taken(), Ymd::new(2019, 12, 31));
        assert_eq!(m.model.as_deref(), Some("X100"));
        // Без APP1: нет данных.
        assert!(parse_jpeg(&[0xFF, 0xD8, 0xFF, 0xDA, 0x00, 0x02, 0xFF, 0xD9]).is_none());
    }

    #[test]
    fn zero_date_means_no_date() {
        let t = tiff(true, "0000:00:00 00:00:00", (1, 0, 0), "N", (1, 0, 0), "E");
        let m = parse_tiff(&t).unwrap();
        assert!(m.taken().is_none());
    }

    #[test]
    fn truncated_jpeg_never_panics() {
        let t = tiff(
            true,
            "2024:03:15 10:15:00",
            (55, 45, 3000),
            "N",
            (37, 37, 1500),
            "E",
        );
        let j = jpeg_with_exif(&t);
        for n in 0..j.len() {
            let _ = parse_image(&j[..n]);
        }
        assert!(parse_image(&j).is_some());
    }

    #[test]
    fn corrupted_data_never_panics() {
        let t = tiff(
            true,
            "2024:03:15 10:15:00",
            (55, 45, 3000),
            "N",
            (37, 37, 1500),
            "E",
        );
        let j = jpeg_with_exif(&t);
        let mut seed = 42u64;
        for _ in 0..3000 {
            let mut x = j.clone();
            for _ in 0..4 {
                let i = lcg(&mut seed) as usize * 7 % x.len();
                x[i] = lcg(&mut seed);
            }
            let _ = parse_image(&x);
            let mut y = t.clone();
            let i = lcg(&mut seed) as usize % y.len();
            y[i] = lcg(&mut seed);
            let _ = parse_image(&y);
        }
        // Случайный мусор разной длины.
        for len in [0usize, 1, 2, 3, 7, 8, 9, 64, 1000] {
            for _ in 0..50 {
                let mut r: Vec<u8> = (0..len).map(|_| lcg(&mut seed)).collect();
                let _ = parse_image(&r);
                if len >= 2 {
                    r[0] = 0xFF;
                    r[1] = 0xD8;
                    let _ = parse_image(&r);
                }
                if len >= 8 {
                    r[..4].copy_from_slice(b"II*\0");
                    let _ = parse_image(&r);
                    let _ = parse_mp4(&mut Cursor::new(r.clone()));
                }
            }
        }
    }

    #[test]
    fn huge_counts_and_ifd_loops_are_bounded() {
        // IFD0 с одной записью: тип ASCII, счётчик 4 ГБ, смещение за границей.
        let mut d = b"II*\0".to_vec();
        d.extend_from_slice(&8u32.to_le_bytes());
        d.extend_from_slice(&1u16.to_le_bytes());
        d.extend_from_slice(&0x010Fu16.to_le_bytes());
        d.extend_from_slice(&2u16.to_le_bytes());
        d.extend_from_slice(&u32::MAX.to_le_bytes());
        d.extend_from_slice(&0xFFFF_FFF0u32.to_le_bytes());
        d.extend_from_slice(&0u32.to_le_bytes());
        assert!(parse_tiff(&d).is_none());
        // Указатель Exif IFD ссылается на сам IFD0: цикл не раскручивается.
        let mut d = b"II*\0".to_vec();
        d.extend_from_slice(&8u32.to_le_bytes());
        d.extend_from_slice(&1u16.to_le_bytes());
        d.extend_from_slice(&0x8769u16.to_le_bytes());
        d.extend_from_slice(&4u16.to_le_bytes());
        d.extend_from_slice(&1u32.to_le_bytes());
        d.extend_from_slice(&8u32.to_le_bytes());
        d.extend_from_slice(&0u32.to_le_bytes());
        assert!(parse_tiff(&d).is_none());
        // Число записей 65535 при коротких данных.
        let mut d = b"MM\0*".to_vec();
        d.extend_from_slice(&8u32.to_be_bytes());
        d.extend_from_slice(&0xFFFFu16.to_be_bytes());
        assert!(parse_tiff(&d).is_none());
    }

    #[test]
    fn mp4_mvhd_v0_and_v1() {
        let secs = 1_710_497_700u64 + dates::MAC_EPOCH_OFFSET as u64;
        for v1 in [false, true] {
            let f = mp4(secs, v1);
            let m = parse_mp4(&mut Cursor::new(f)).unwrap();
            assert_eq!(m.created, Ymd::new(2024, 3, 15), "v1={v1}");
            assert_eq!(m.created_mac, secs);
        }
        // Дата 0 (камера без часов): атом найден, даты нет.
        let m = parse_mp4(&mut Cursor::new(mp4(0, false))).unwrap();
        assert!(m.created.is_none());
        // Дата 1904 года: вне диапазона.
        let m = parse_mp4(&mut Cursor::new(mp4(1000, false))).unwrap();
        assert!(m.created.is_none());
    }

    #[test]
    fn mp4_truncated_and_garbage_never_panic() {
        let secs = 1_710_497_700u64 + dates::MAC_EPOCH_OFFSET as u64;
        let f = mp4(secs, false);
        for n in 0..f.len() {
            let _ = parse_mp4(&mut Cursor::new(f[..n].to_vec()));
        }
        let mut seed = 7u64;
        for _ in 0..3000 {
            let mut x = f.clone();
            for _ in 0..3 {
                let i = lcg(&mut seed) as usize % x.len();
                x[i] = lcg(&mut seed);
            }
            let _ = parse_mp4(&mut Cursor::new(x));
        }
        // Атом с размером 0 и 1 без продолжения, огромный размер.
        let mut x = vec![0, 0, 0, 1];
        x.extend_from_slice(b"moov");
        assert!(parse_mp4(&mut Cursor::new(x)).is_none());
        let mut x = u32::MAX.to_be_bytes().to_vec();
        x.extend_from_slice(b"free");
        x.extend_from_slice(&[0u8; 32]);
        assert!(parse_mp4(&mut Cursor::new(x)).is_none());
        let mut x = vec![0, 0, 0, 0];
        x.extend_from_slice(b"free");
        assert!(parse_mp4(&mut Cursor::new(x)).is_none());
    }

    #[test]
    fn mp4_loop_of_tiny_atoms_is_bounded() {
        // Тысячи атомов по 8 байт: проход останавливается по лимиту.
        let mut x = Vec::new();
        for _ in 0..5000 {
            x.extend_from_slice(&8u32.to_be_bytes());
            x.extend_from_slice(b"free");
        }
        assert!(parse_mp4(&mut Cursor::new(x)).is_none());
    }
}
