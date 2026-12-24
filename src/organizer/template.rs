//! Шаблоны путей упорядочивания: `{год}/{месяц}/{исполнитель}/{альбом}`.
//!
//! Чистые функции без доступа к диску. Синтаксис:
//! - `/` или `\` разделяют папки; `{имя}` подставляет значение; `{имя|Текст}` подставляет «Текст», когда значения нет;
//! - переменная без значения и без текста по умолчанию даёт пустую часть: если вся папка получилась пустой, она
//!   пропускается (так сегменты «необязательные»), а лишние `-` и пробелы по краям убираются;
//! - если последняя часть содержит `{имя_файла}` (`{name}`/`{имя}`), она задаёт имя файла, иначе шаблон описывает только
//!   папки, а файл сохраняет своё имя;
//! - подставленные значения и литералы проходят [`sanitize_segment`]: запрещённые символы Windows, зарезервированные
//!   имена, точки и пробелы в конце, предел длины сегмента.
//!
//! Переменные (русские названия и английские алиасы) перечислены в [`VARIABLES`].

use super::io::sanitize_segment;
use std::fmt;

/// Путь длиннее этого числа символов получает предупреждение (Проводник и многие программы плохо работают после 260).
pub const PATH_WARN_CHARS: usize = 240;
/// Предел длины самого шаблона.
pub const MAX_TEMPLATE_CHARS: usize = 400;

/// Ошибка шаблона: позиция (с 1, в символах) и русский текст.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateError {
    pub pos: usize,
    pub message: String,
}

impl fmt::Display for TemplateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Шаблон, позиция {}: {}", self.pos, self.message)
    }
}

impl std::error::Error for TemplateError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Var {
    Year,
    Month,
    MonthName,
    Day,
    Artist,
    Album,
    Track,
    Type,
    Project,
    Name,
    Ext,
}

/// Переменная: значение, русское название, английский алиас, описание. Другие записи этого же значения — [`Var::parse`].
pub const VARIABLES: &[(Var, &str, &str, &str)] = &[
    (Var::Year, "год", "year", "Год: 2024"),
    (Var::Month, "месяц", "month", "Месяц числом: 03"),
    (
        Var::MonthName,
        "месяц_имя",
        "month_name",
        "Название месяца: Март",
    ),
    (Var::Day, "день", "day", "День месяца: 15"),
    (
        Var::Artist,
        "исполнитель",
        "artist",
        "Исполнитель из тегов аудио",
    ),
    (Var::Album, "альбом", "album", "Альбом из тегов аудио"),
    (
        Var::Track,
        "трек",
        "track",
        "Номер трека из тегов, две цифры: 07",
    ),
    (
        Var::Type,
        "тип",
        "type",
        "Тип файла: Музыка, Фото, Видео, Документы",
    ),
    (
        Var::Project,
        "проект",
        "project",
        "Название проекта из профиля",
    ),
    (
        Var::Name,
        "имя",
        "name",
        "Имя файла без расширения; задаёт имя файла, если стоит в последней части",
    ),
    (Var::Ext, "расширение", "ext", "Расширение без точки: mp3"),
];

const EXTRA_ALIASES: &[(&str, Var)] = &[
    ("название_месяца", Var::MonthName),
    ("имя_месяца", Var::MonthName),
    ("ext", Var::Ext),
];

impl Var {
    pub fn parse(name: &str) -> Option<Var> {
        let n = name.trim().to_lowercase();
        for (v, ru, en, _) in VARIABLES {
            if n == *ru || n == *en {
                return Some(*v);
            }
        }
        EXTRA_ALIASES.iter().find(|(a, _)| *a == n).map(|(_, v)| *v)
    }

    /// Русское название переменной.
    pub fn name_ru(self) -> &'static str {
        VARIABLES
            .iter()
            .find(|(v, ..)| *v == self)
            .map(|(_, ru, ..)| *ru)
            .unwrap_or("")
    }

    pub fn is_date(self) -> bool {
        matches!(self, Var::Year | Var::Month | Var::MonthName | Var::Day)
    }

    pub fn is_tag(self) -> bool {
        matches!(self, Var::Artist | Var::Album | Var::Track)
    }
}

/// Названия месяцев в именительном падеже.
pub const MONTH_NAMES_RU: [&str; 12] = [
    "Январь",
    "Февраль",
    "Март",
    "Апрель",
    "Май",
    "Июнь",
    "Июль",
    "Август",
    "Сентябрь",
    "Октябрь",
    "Ноябрь",
    "Декабрь",
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Lit(String),
    Var { var: Var, default: Option<String> },
}

/// Разобранный шаблон.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    source: String,
    segments: Vec<Vec<Part>>,
}

/// Свойства шаблона для предупреждений и редактора.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TemplateInfo {
    pub uses_date: bool,
    pub uses_tags: bool,
    /// Последняя часть задаёт имя файла (`{имя}`).
    pub has_filename: bool,
}

/// Значения для подстановки. Пустая строка и `None` означают «нет данных».
#[derive(Debug, Clone, Default)]
pub struct FileCtx {
    /// Дата; `month` и `day` равны 0, когда известен только год.
    pub date: Option<super::dates::Ymd>,
    pub artist: String,
    pub album: String,
    pub track: Option<u32>,
    /// Название типа: «Музыка», «Фото», «Видео», «Документы».
    pub kind: String,
    pub project: String,
    /// Имя файла без расширения.
    pub name: String,
    /// Расширение без точки.
    pub ext: String,
}

/// Результат подстановки.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    /// Папки сверху вниз, уже очищенные для Windows.
    pub dirs: Vec<String>,
    /// Имя файла, если шаблон его задаёт.
    pub file_name: Option<String>,
    /// Переменные, у которых не было значения и текста по умолчанию.
    pub empty_vars: Vec<Var>,
}

impl Rendered {
    /// Относительный путь из папок и имени файла (или `fallback_name`, когда шаблон имя не задаёт), через `/`.
    pub fn rel_path(&self, fallback_name: &str) -> String {
        let mut parts: Vec<&str> = self.dirs.iter().map(String::as_str).collect();
        parts.push(self.file_name.as_deref().unwrap_or(fallback_name));
        parts.join("/")
    }
}

fn err(pos: usize, message: impl Into<String>) -> TemplateError {
    TemplateError {
        pos,
        message: message.into(),
    }
}

fn var_list_ru() -> String {
    VARIABLES
        .iter()
        .map(|(_, ru, en, _)| format!("{{{ru}}} ({en})"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Разбирает шаблон. Ошибка содержит позицию и понятный текст.
pub fn parse(src: &str) -> Result<Template, TemplateError> {
    let chars: Vec<char> = src.chars().collect();
    if chars.iter().all(|c| c.is_whitespace()) {
        return Err(err(1, "шаблон пустой. Пример: {год}/{месяц}"));
    }
    if chars.len() > MAX_TEMPLATE_CHARS {
        return Err(err(
            MAX_TEMPLATE_CHARS + 1,
            format!("шаблон длиннее {MAX_TEMPLATE_CHARS} символов"),
        ));
    }
    let mut segments: Vec<Vec<Part>> = Vec::new();
    let mut cur: Vec<Part> = Vec::new();
    let mut lit = String::new();
    let mut seg_start = 1usize;
    let mut i = 0usize;

    fn flush_lit(lit: &mut String, cur: &mut Vec<Part>) {
        if !lit.is_empty() {
            cur.push(Part::Lit(std::mem::take(lit)));
        }
    }

    // Закрывает текущий сегмент; литерал `.` пропускается, `..` запрещён.
    fn end_segment(
        segments: &mut Vec<Vec<Part>>,
        cur: &mut Vec<Part>,
        lit: &mut String,
        seg_start: usize,
    ) -> Result<(), TemplateError> {
        flush_lit(lit, cur);
        let only_lit: Option<String> = if cur.iter().all(|p| matches!(p, Part::Lit(_))) {
            Some(
                cur.iter()
                    .map(|p| if let Part::Lit(s) = p { s.as_str() } else { "" })
                    .collect(),
            )
        } else {
            None
        };
        if let Some(l) = only_lit {
            let t = l.trim();
            if t == ".." {
                return Err(err(
                    seg_start,
                    "часть «..» запрещена: путь не может выходить из папки назначения",
                ));
            }
            if t.is_empty() || t == "." {
                cur.clear();
                return Ok(());
            }
        }
        segments.push(std::mem::take(cur));
        Ok(())
    }

    while i < chars.len() {
        let c = chars[i];
        match c {
            '/' | '\\' => {
                end_segment(&mut segments, &mut cur, &mut lit, seg_start)?;
                seg_start = i + 2;
                i += 1;
            }
            '{' => {
                let open = i + 1;
                let mut j = i + 1;
                let mut body = String::new();
                loop {
                    match chars.get(j) {
                        None => {
                            return Err(err(
                                open,
                                "не закрыта скобка «{». Добавьте «}» после имени переменной",
                            ))
                        }
                        Some('{') => return Err(err(j + 1, "вложенные скобки не поддерживаются")),
                        Some('}') => break,
                        Some(ch) => body.push(*ch),
                    }
                    j += 1;
                }
                let (name, default) = match body.split_once('|') {
                    Some((n, d)) => (n.to_string(), Some(d.to_string())),
                    None => (body.clone(), None),
                };
                if name.trim().is_empty() {
                    return Err(err(open, "пустое имя переменной в «{}». Пример: {год}"));
                }
                let Some(var) = Var::parse(&name) else {
                    return Err(err(
                        open + 1,
                        format!(
                            "неизвестная переменная «{{{}}}». Доступны: {}",
                            name.trim(),
                            var_list_ru()
                        ),
                    ));
                };
                flush_lit(&mut lit, &mut cur);
                let default = default
                    .map(|d| d.trim().to_string())
                    .filter(|d| !d.is_empty());
                cur.push(Part::Var { var, default });
                i = j + 1;
            }
            '}' => return Err(err(i + 1, "лишняя скобка «}» без открывающей «{»")),
            _ => {
                lit.push(c);
                i += 1;
            }
        }
    }
    end_segment(&mut segments, &mut cur, &mut lit, seg_start)?;
    if segments.is_empty() {
        return Err(err(
            1,
            "в шаблоне нет ни одной папки. Пример: {год}/{месяц}",
        ));
    }
    Ok(Template {
        source: src.to_string(),
        segments,
    })
}

impl Template {
    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn info(&self) -> TemplateInfo {
        let mut uses_date = false;
        let mut uses_tags = false;
        for seg in &self.segments {
            for p in seg {
                if let Part::Var { var, .. } = p {
                    uses_date |= var.is_date();
                    uses_tags |= var.is_tag();
                }
            }
        }
        let has_filename = self
            .segments
            .last()
            .map(|s| {
                s.iter()
                    .any(|p| matches!(p, Part::Var { var: Var::Name, .. }))
            })
            .unwrap_or(false);
        TemplateInfo {
            uses_date,
            uses_tags,
            has_filename,
        }
    }
}

fn value_of(var: Var, ctx: &FileCtx) -> String {
    match var {
        Var::Year => ctx
            .date
            .map(|d| format!("{:04}", d.year))
            .unwrap_or_default(),
        Var::Month => ctx
            .date
            .filter(|d| d.month != 0)
            .map(|d| format!("{:02}", d.month))
            .unwrap_or_default(),
        Var::MonthName => ctx
            .date
            .filter(|d| (1..=12).contains(&d.month))
            .map(|d| MONTH_NAMES_RU[d.month as usize - 1].to_string())
            .unwrap_or_default(),
        Var::Day => ctx
            .date
            .filter(|d| d.day != 0)
            .map(|d| format!("{:02}", d.day))
            .unwrap_or_default(),
        Var::Artist => ctx.artist.trim().to_string(),
        Var::Album => ctx.album.trim().to_string(),
        Var::Track => ctx
            .track
            .filter(|t| *t > 0)
            .map(|t| format!("{t:02}"))
            .unwrap_or_default(),
        Var::Type => ctx.kind.trim().to_string(),
        Var::Project => ctx.project.trim().to_string(),
        Var::Name => ctx.name.trim().to_string(),
        Var::Ext => ctx.ext.trim().trim_start_matches('.').to_lowercase(),
    }
}

const EDGE_TRIM: &[char] = &[' ', '-', '_', '.', ',', '–', '—'];

/// Подставляет значения. Возвращает папки и (при `{имя}` в последней части) имя файла.
pub fn render(t: &Template, ctx: &FileCtx) -> Rendered {
    let mut dirs = Vec::new();
    let mut file_name = None;
    let mut empty_vars: Vec<Var> = Vec::new();
    let last = t.segments.len().saturating_sub(1);
    let info = t.info();
    for (idx, seg) in t.segments.iter().enumerate() {
        let mut s = String::new();
        let mut had_empty = false;
        for part in seg {
            match part {
                Part::Lit(l) => s.push_str(l),
                Part::Var { var, default } => {
                    let v = value_of(*var, ctx);
                    if !v.is_empty() {
                        s.push_str(&v);
                    } else if let Some(d) = default {
                        s.push_str(d);
                    } else {
                        had_empty = true;
                        if !empty_vars.contains(var) {
                            empty_vars.push(*var);
                        }
                    }
                }
            }
        }
        let is_file = info.has_filename && idx == last;
        let mut text = s.trim().to_string();
        if had_empty {
            text = text.trim_matches(EDGE_TRIM).to_string();
        }
        if text.is_empty() {
            continue; // пустая часть схлопывается
        }
        if is_file {
            let ext = value_of(Var::Ext, ctx);
            if !ext.is_empty() && !text.to_lowercase().ends_with(&format!(".{ext}")) {
                text.push('.');
                text.push_str(&ext);
            }
            file_name = Some(sanitize_segment(&text));
        } else {
            dirs.push(sanitize_segment(&text));
        }
    }
    Rendered {
        dirs,
        file_name,
        empty_vars,
    }
}

/// Предупреждение о длине полного пути (в символах) или `None`.
pub fn long_path_warning(total_chars: usize) -> Option<String> {
    if total_chars > PATH_WARN_CHARS {
        Some(format!("путь длиннее {PATH_WARN_CHARS} символов ({total_chars}): часть программ не сможет открыть такой файл"))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::organizer::dates::Ymd;

    fn ctx() -> FileCtx {
        FileCtx {
            date: Ymd::new(2024, 3, 5),
            artist: "Queen".into(),
            album: "A Night at the Opera".into(),
            track: Some(7),
            kind: "Музыка".into(),
            project: "Дача".into(),
            name: "Bohemian Rhapsody".into(),
            ext: "MP3".into(),
        }
    }

    fn rel(t: &str, c: &FileCtx) -> String {
        let t = parse(t).unwrap();
        render(&t, c).rel_path("orig.mp3")
    }

    #[test]
    fn every_variable_ru_and_en() {
        let c = ctx();
        let cases = [
            ("{год}", "2024"),
            ("{year}", "2024"),
            ("{месяц}", "03"),
            ("{month}", "03"),
            ("{месяц_имя}", "Март"),
            ("{month_name}", "Март"),
            ("{день}", "05"),
            ("{day}", "05"),
            ("{исполнитель}", "Queen"),
            ("{artist}", "Queen"),
            ("{альбом}", "A Night at the Opera"),
            ("{album}", "A Night at the Opera"),
            ("{трек}", "07"),
            ("{track}", "07"),
            ("{тип}", "Музыка"),
            ("{type}", "Музыка"),
            ("{проект}", "Дача"),
            ("{project}", "Дача"),
            ("{расширение}", "mp3"),
            ("{ext}", "mp3"),
            ("{ГОД}", "2024"),
            ("{ Year }", "2024"),
        ];
        for (t, want) in cases {
            assert_eq!(rel(t, &c), format!("{want}/orig.mp3"), "{t}");
        }
    }

    #[test]
    fn full_example_and_filename_part() {
        let c = ctx();
        assert_eq!(
            rel("{год}/{месяц}/{исполнитель}/{альбом}", &c),
            "2024/03/Queen/A Night at the Opera/orig.mp3"
        );
        assert_eq!(rel(r"{year}\{month}", &c), "2024/03/orig.mp3");
        // `{имя}` в последней части задаёт имя файла, расширение дописывается.
        let t = parse("{исполнитель}/{трек} - {имя}").unwrap();
        assert!(t.info().has_filename);
        let r = render(&t, &c);
        assert_eq!(r.dirs, vec!["Queen"]);
        assert_eq!(r.file_name.as_deref(), Some("07 - Bohemian Rhapsody.mp3"));
        // Расширение не дублируется, если задано явно.
        let t = parse("{имя}.{ext}").unwrap();
        assert_eq!(
            render(&t, &c).file_name.as_deref(),
            Some("Bohemian Rhapsody.mp3")
        );
        // Без {имя} файл сохраняет имя.
        assert!(!parse("{год}").unwrap().info().has_filename);
        // {ext} как папка не задаёт имя файла.
        let t = parse("{тип}/{ext}").unwrap();
        assert!(!t.info().has_filename);
        assert_eq!(render(&t, &c).dirs, vec!["Музыка", "mp3"]);
    }

    #[test]
    fn defaults_and_collapsing() {
        let mut c = ctx();
        c.artist = String::new();
        c.album = "  ".into();
        assert_eq!(
            rel("{исполнитель|Неизвестен}/{альбом|Без альбома}", &c),
            "Неизвестен/Без альбома/orig.mp3"
        );
        // Без текста по умолчанию часть пропускается.
        assert_eq!(rel("{год}/{исполнитель}/{альбом}", &c), "2024/orig.mp3");
        assert_eq!(rel("{исполнитель}", &c), "orig.mp3");
        // Лишние разделители по краям убираются, когда значение отсутствует.
        assert_eq!(rel("{исполнитель} - {альбом} - {год}", &c), "2024/orig.mp3");
        c.artist = "Queen".into();
        assert_eq!(rel("{исполнитель} - {альбом}", &c), "Queen/orig.mp3");
        // Пустые части шаблона и точки схлопываются.
        assert_eq!(rel("//{год}///./{месяц}/", &c), "2024/03/orig.mp3");
        // Пустой текст по умолчанию равен отсутствию.
        c.artist.clear();
        assert_eq!(rel("{исполнитель|}/x", &c), "x/orig.mp3");
        let r = render(&parse("{исполнитель}/{год}").unwrap(), &c);
        assert_eq!(r.empty_vars, vec![Var::Artist]);
    }

    #[test]
    fn year_only_date_drops_month_and_day() {
        let mut c = ctx();
        c.date = Ymd::year_only(1975);
        assert_eq!(rel("{год}/{месяц}/{день}/{месяц_имя}", &c), "1975/orig.mp3");
        c.date = None;
        assert_eq!(rel("{год|Без даты}", &c), "Без даты/orig.mp3");
    }

    #[test]
    fn cyrillic_and_emoji_survive() {
        let mut c = ctx();
        c.artist = "Земфира 🎸".into();
        c.album = "Прости меня моя любовь ♥".into();
        assert_eq!(
            rel("{исполнитель}/{альбом}", &c),
            "Земфира 🎸/Прости меня моя любовь ♥/orig.mp3"
        );
        let t = parse("Мои файлы 📁/{год}").unwrap();
        assert_eq!(render(&t, &c).dirs, vec!["Мои файлы 📁", "2024"]);
    }

    #[test]
    fn dangerous_values_are_sanitized() {
        let mut c = ctx();
        c.artist = "AC/DC".into();
        c.album = "What?: <Live> |*".into();
        assert_eq!(
            rel("{исполнитель}/{альбом}", &c),
            "AC_DC/What__ _Live_ __/orig.mp3"
        );
        c.artist = "CON".into();
        c.album = "nul.txt".into();
        assert_eq!(rel("{исполнитель}/{альбом}", &c), "_CON/_nul.txt/orig.mp3");
        c.artist = "Dots...".into();
        c.album = "..".into();
        assert_eq!(rel("{исполнитель}/{альбом}", &c), "Dots/_/orig.mp3");
        // Попытка выйти из папки через значение.
        c.artist = "../../Windows".into();
        c.album = String::new();
        let r = render(&parse("{исполнитель}").unwrap(), &c);
        assert_eq!(r.dirs.len(), 1);
        assert!(!r.dirs[0].contains('/') && !r.dirs[0].contains('\\'));
        // Очень длинное значение обрезается до предела сегмента.
        c.artist = "Я".repeat(500);
        let r = render(&parse("{исполнитель}").unwrap(), &c);
        assert_eq!(
            r.dirs[0].chars().count(),
            crate::organizer::io::MAX_SEGMENT_CHARS
        );
    }

    #[test]
    fn long_path_warning_threshold() {
        assert!(long_path_warning(240).is_none());
        assert!(long_path_warning(241).unwrap().contains("241"));
        assert!(long_path_warning(300).is_some());
    }

    #[test]
    fn errors_have_position_and_russian_text() {
        let e = parse("{год}/{foo}").unwrap_err();
        assert_eq!(e.pos, 8);
        assert!(
            e.message.contains("неизвестная переменная «{foo}»"),
            "{}",
            e.message
        );
        assert!(e.message.contains("{год}"), "список доступных переменных");
        assert!(e.to_string().starts_with("Шаблон, позиция 8:"));

        let e = parse("{год}/{месяц").unwrap_err();
        assert_eq!(e.pos, 7);
        assert!(e.message.contains("не закрыта скобка"));

        let e = parse("{год}}").unwrap_err();
        assert_eq!(e.pos, 6);
        assert!(e.message.contains("лишняя скобка"));

        let e = parse("{год/{месяц}}").unwrap_err();
        assert!(e.message.contains("вложенные"));

        assert!(parse("{}").unwrap_err().message.contains("пустое имя"));
        assert!(parse("").unwrap_err().message.contains("пустой"));
        assert!(parse("   ").is_err());
        assert!(parse("///").is_err());
        let e = parse("{год}/../x").unwrap_err();
        assert!(e.message.contains(".."));
        assert_eq!(e.pos, 7);
        assert!(parse(&"a".repeat(MAX_TEMPLATE_CHARS + 1)).is_err());
    }

    #[test]
    fn info_flags() {
        let i = parse("{год}/{месяц}").unwrap().info();
        assert!(i.uses_date && !i.uses_tags && !i.has_filename);
        let i = parse("{исполнитель}/{альбом}").unwrap().info();
        assert!(!i.uses_date && i.uses_tags);
        let i = parse("{тип}").unwrap().info();
        assert!(!i.uses_date && !i.uses_tags);
    }

    #[test]
    fn literals_and_mixed_segments() {
        let c = ctx();
        assert_eq!(
            rel("Архив/{год}-{месяц} {месяц_имя}", &c),
            "Архив/2024-03 Март/orig.mp3"
        );
        assert_eq!(rel("{проект|Общее}/{тип}", &c), "Дача/Музыка/orig.mp3");
    }
}
