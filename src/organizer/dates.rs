//! Даты файлов для шаблонов путей: из метаданных (EXIF, теги, `mvhd`), из имени файла и из времени изменения.
//!
//! Всё чистые функции без доступа к диску. Время считается по UTC, поэтому план одинаков при повторном построении.
//! Приоритет источников: метаданные (`exif` у фото и видео, `tags` у аудио) → имя файла (`name`) → время изменения (`mtime`).

/// Допустимый диапазон годов: всё за его пределами считается мусором (нулевые даты камер, случайные числа в имени).
pub const MIN_YEAR: i32 = 1970;
pub const MAX_YEAR: i32 = 2100;

/// Секунд между 1904-01-01 (начало эпохи QuickTime/MP4) и 1970-01-01.
pub const MAC_EPOCH_OFFSET: i64 = 2_082_844_800;

/// Календарная дата. `month` или `day` равны 0, когда известен только год (теги аудио).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ymd {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

pub fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

impl Ymd {
    /// Полная дата; `None`, если год вне диапазона или такого дня нет в календаре.
    pub fn new(year: i32, month: u32, day: u32) -> Option<Ymd> {
        if !(MIN_YEAR..=MAX_YEAR).contains(&year) || !(1..=12).contains(&month) {
            return None;
        }
        if day == 0 || day > days_in_month(year, month) {
            return None;
        }
        Some(Ymd { year, month, day })
    }

    /// Только год (теги аудио): месяц и день неизвестны.
    pub fn year_only(year: i32) -> Option<Ymd> {
        if (MIN_YEAR..=MAX_YEAR).contains(&year) {
            Some(Ymd {
                year,
                month: 0,
                day: 0,
            })
        } else {
            None
        }
    }

    /// `2024-03-15` (или `2024`, если месяц неизвестен) для показа и журнала.
    pub fn iso(&self) -> String {
        if self.month == 0 {
            format!("{:04}", self.year)
        } else if self.day == 0 {
            format!("{:04}-{:02}", self.year, self.month)
        } else {
            format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
        }
    }
}

/// Откуда взята дата файла (поле `date_source` в плане).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DateSource {
    /// Метаданные фото или видео (EXIF, `mvhd`).
    Exif,
    /// Год из тегов аудио.
    Tags,
    /// Дата из имени файла.
    Name,
    /// Время изменения файла.
    Mtime,
}

impl DateSource {
    pub fn as_str(self) -> &'static str {
        match self {
            DateSource::Exif => "exif",
            DateSource::Tags => "tags",
            DateSource::Name => "name",
            DateSource::Mtime => "mtime",
        }
    }
}

/// Дата из секунд Unix (UTC); `None` вне допустимого диапазона годов.
pub fn from_unix(secs: i64) -> Option<Ymd> {
    let days = secs.div_euclid(86_400);
    // Алгоритм civil_from_days (Говард Хиннант).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    if !(i32::MIN as i64..=i32::MAX as i64).contains(&y) {
        return None;
    }
    Ymd::new(y as i32, m as u32, d as u32)
}

/// Дата из секунд эпохи QuickTime (с 1904 года), как в атоме `mvhd`. Ноль означает «не задано».
pub fn from_mac_epoch(secs: u64) -> Option<Ymd> {
    if secs == 0 || secs > i64::MAX as u64 {
        return None;
    }
    from_unix((secs as i64).checked_sub(MAC_EPOCH_OFFSET)?)
}

fn digits(c: &[char], from: usize, n: usize) -> Option<u32> {
    if from + n > c.len() {
        return None;
    }
    let mut v: u32 = 0;
    for ch in &c[from..from + n] {
        v = v * 10 + ch.to_digit(10).filter(|_| ch.is_ascii_digit())?;
    }
    Some(v)
}

fn is_digit_at(c: &[char], i: usize) -> bool {
    c.get(i).map(|x| x.is_ascii_digit()).unwrap_or(false)
}

fn is_sep(ch: char) -> bool {
    matches!(ch, '-' | '.' | '_')
}

/// Дата из «EXIF»-строки `2024:03:15 10:15:00` (также `2024-03-15 ...`). Нулевые даты камер (`0000:00:00`) дают `None`.
pub fn parse_exif_datetime(s: &str) -> Option<Ymd> {
    let c: Vec<char> = s.trim().chars().take(32).collect();
    let y = digits(&c, 0, 4)?;
    let sep1 = *c.get(4)?;
    if sep1 != ':' && sep1 != '-' && sep1 != '.' {
        return None;
    }
    let m = digits(&c, 5, 2)?;
    if *c.get(7)? != sep1 {
        return None;
    }
    let d = digits(&c, 8, 2)?;
    Ymd::new(y as i32, m, d)
}

/// Дата из имени файла. Распознаются `IMG_20240315_101500`, `VID-20240315-WA0001`, `PXL_20240315_101500123`,
/// `20240315_101500`, `2024-03-15`, `Screenshot_2024-03-15-10-15-00`, `15.03.2024`. Некорректные даты (месяц 13,
/// 30 февраля, год вне 1970–2100) не принимаются. Порядок проверки: год-месяц-день с разделителями, затем подряд
/// идущие 8 цифр (также 14 и 17 цифр: с временем), затем день.месяц.год.
pub fn from_file_name(name: &str) -> Option<Ymd> {
    let c: Vec<char> = name.chars().take(512).collect();
    let n = c.len();

    // 1. ГГГГ-ММ-ДД с одинаковыми разделителями.
    let mut i = 0;
    while i + 10 <= n {
        if !is_digit_at(&c, i.wrapping_sub(1)) || i == 0 {
            if let (Some(y), Some(m), Some(d)) =
                (digits(&c, i, 4), digits(&c, i + 5, 2), digits(&c, i + 8, 2))
            {
                let s1 = c[i + 4];
                if is_sep(s1) && c[i + 7] == s1 && !is_digit_at(&c, i + 10) {
                    if let Some(v) = Ymd::new(y as i32, m, d) {
                        return Some(v);
                    }
                }
            }
        }
        i += 1;
    }

    // 2. Серия цифр длиной 8, 14 или 17: ГГГГММДД[ЧЧММСС[ммм]].
    let mut i = 0;
    while i < n {
        if c[i].is_ascii_digit() {
            let start = i;
            while i < n && c[i].is_ascii_digit() {
                i += 1;
            }
            let len = i - start;
            if matches!(len, 8 | 14 | 17) {
                if let (Some(y), Some(m), Some(d)) = (
                    digits(&c, start, 4),
                    digits(&c, start + 4, 2),
                    digits(&c, start + 6, 2),
                ) {
                    if let Some(v) = Ymd::new(y as i32, m, d) {
                        return Some(v);
                    }
                }
            }
        } else {
            i += 1;
        }
    }

    // 3. ДД.ММ.ГГГГ.
    let mut i = 0;
    while i + 10 <= n {
        if i == 0 || !is_digit_at(&c, i - 1) {
            if let (Some(d), Some(m), Some(y)) =
                (digits(&c, i, 2), digits(&c, i + 3, 2), digits(&c, i + 6, 4))
            {
                let s1 = c[i + 2];
                if is_sep(s1) && c[i + 5] == s1 && !is_digit_at(&c, i + 10) {
                    if let Some(v) = Ymd::new(y as i32, m, d) {
                        return Some(v);
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// Выбирает дату по приоритету: метаданные → имя → время изменения. `None`, если ничего подходящего нет.
pub fn choose(
    meta: Option<(Ymd, DateSource)>,
    name: Option<Ymd>,
    mtime: i64,
) -> Option<(Ymd, DateSource)> {
    if let Some(m) = meta {
        return Some(m);
    }
    if let Some(n) = name {
        return Some((n, DateSource::Name));
    }
    if mtime > 0 {
        if let Some(d) = from_unix(mtime) {
            return Some((d, DateSource::Mtime));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ymd(y: i32, m: u32, d: u32) -> Option<Ymd> {
        Some(Ymd {
            year: y,
            month: m,
            day: d,
        })
    }

    #[test]
    fn names_with_dates() {
        assert_eq!(from_file_name("IMG_20240315_101500.jpg"), ymd(2024, 3, 15));
        assert_eq!(from_file_name("VID-20240315-WA0001.mp4"), ymd(2024, 3, 15));
        assert_eq!(
            from_file_name("PXL_20240315_101500123.jpg"),
            ymd(2024, 3, 15)
        );
        assert_eq!(from_file_name("20240315_101500.jpg"), ymd(2024, 3, 15));
        assert_eq!(
            from_file_name("Screenshot_2024-03-15-10-15-00.png"),
            ymd(2024, 3, 15)
        );
        assert_eq!(
            from_file_name("Screenshot_2024-03-15.png"),
            ymd(2024, 3, 15)
        );
        assert_eq!(from_file_name("2024-03-15 отпуск.jpg"), ymd(2024, 3, 15));
        assert_eq!(from_file_name("Фото 2024.03.15 море.jpg"), ymd(2024, 3, 15));
        assert_eq!(from_file_name("скан 15.03.2024.pdf"), ymd(2024, 3, 15));
        assert_eq!(from_file_name("20240315101500.mp4"), ymd(2024, 3, 15));
        assert_eq!(from_file_name("v20240229.txt"), ymd(2024, 2, 29));
    }

    #[test]
    fn names_without_valid_dates() {
        for n in [
            "IMG_0001.jpg",
            "IMG_20241315_101500.jpg", // месяц 13
            "2024-02-30.jpg",          // нет такого дня
            "19600101.jpg",            // год вне диапазона
            "21010101.jpg",
            "20230229.jpg",     // не високосный
            "123456789012.jpg", // длинная серия не той длины
            "photo.jpg",
            "",
            "2024-3-5.jpg",
        ] {
            assert_eq!(from_file_name(n), None, "{n}");
        }
    }

    #[test]
    fn exif_strings() {
        assert_eq!(parse_exif_datetime("2024:03:15 10:15:00"), ymd(2024, 3, 15));
        assert_eq!(parse_exif_datetime("2024-03-15T10:15:00"), ymd(2024, 3, 15));
        assert_eq!(parse_exif_datetime("0000:00:00 00:00:00"), None);
        assert_eq!(parse_exif_datetime("    :  :     "), None);
        assert_eq!(parse_exif_datetime("2024:13:15 10:15:00"), None);
        assert_eq!(parse_exif_datetime("garbage"), None);
        assert_eq!(parse_exif_datetime(""), None);
    }

    #[test]
    fn unix_and_mac_epoch() {
        assert_eq!(from_unix(0), ymd(1970, 1, 1));
        assert_eq!(from_unix(1_710_497_700), ymd(2024, 3, 15));
        assert_eq!(from_unix(951_782_400), ymd(2000, 2, 29));
        assert_eq!(from_unix(-86_400), None);
        assert_eq!(from_unix(i64::MAX), None);
        assert_eq!(from_mac_epoch(0), None);
        assert_eq!(
            from_mac_epoch(1_710_497_700 + MAC_EPOCH_OFFSET as u64),
            ymd(2024, 3, 15)
        );
        assert_eq!(from_mac_epoch(100), None); // 1904 год
        assert_eq!(from_mac_epoch(u64::MAX), None);
    }

    #[test]
    fn source_priority() {
        let exif = Some((Ymd::new(2020, 1, 2).unwrap(), DateSource::Exif));
        let name = Ymd::new(2021, 5, 6);
        let (d, s) = choose(exif, name, 1_710_497_700).unwrap();
        assert_eq!((d, s.as_str()), (Ymd::new(2020, 1, 2).unwrap(), "exif"));
        let (d, s) = choose(None, name, 1_710_497_700).unwrap();
        assert_eq!((d, s.as_str()), (Ymd::new(2021, 5, 6).unwrap(), "name"));
        let (d, s) = choose(None, None, 1_710_497_700).unwrap();
        assert_eq!((d, s.as_str()), (Ymd::new(2024, 3, 15).unwrap(), "mtime"));
        assert!(choose(None, None, 0).is_none());
        assert_eq!(Ymd::year_only(1999).unwrap().iso(), "1999");
        assert_eq!(Ymd::new(2024, 3, 5).unwrap().iso(), "2024-03-05");
    }
}
