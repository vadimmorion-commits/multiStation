//! MPEG-DASH: список частей (`.mpd`) переписывается так, чтобы проигрыватель брал всё через узел. Имена частей в
//! таких списках составляются на ходу по шаблону, поэтому подписывается не каждая ссылка, а папка: узел отдаёт только
//! то, что лежит внутри неё (проверки адресов те же, что у остального ТВ).

use quick_xml::events::{BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};
use reqwest::Url;

/// Подписывает папку: возвращает начало ссылки узла, к которому дописывается имя внутри неё.
pub type Sign<'a> = &'a dyn Fn(&str) -> String;

/// Элементы, после которых проигрыватель пошёл бы мимо узла.
const DROPPED: [&str; 3] = ["Location", "PatchLocation", "UTCTiming"];
const ADDRESSES: [&str; 4] = ["media", "initialization", "sourceURL", "index"];

fn absolute(reference: &str) -> bool {
    let lower = reference.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://") || reference.starts_with('/')
}

/// Ссылка узла вместо адреса или шаблона. `None` — чужая схема.
pub fn link(base: &Url, reference: &str, sign: Sign) -> Option<String> {
    let reference = reference.trim();
    let fixed = reference.find(['$', '?', '#']).unwrap_or(reference.len());
    let cut = reference[..fixed].rfind('/').map_or(0, |i| i + 1);
    let (folder, rest) = reference.split_at(cut);
    let folder = base
        .join(if folder.is_empty() { "./" } else { folder })
        .ok()?;
    matches!(folder.scheme(), "http" | "https").then(|| format!("{}{rest}", sign(folder.as_str())))
}

fn element(start: &BytesStart, base: &Url, sign: Sign) -> Option<BytesStart<'static>> {
    let mut out = BytesStart::new(start.name().as_ref().to_string());
    for attribute in start.attributes() {
        let attribute = attribute.ok()?;
        let key: &str = attribute.key.as_ref();
        // xlink подгружает куски списка с чужого адреса.
        if key.starts_with("xlink:") {
            continue;
        }
        let value = quick_xml::escape::unescape(&attribute.value).ok()?;
        if ADDRESSES.contains(&key) && absolute(&value) {
            out.push_attribute((key, link(base, &value, sign).unwrap_or_default().as_str()));
        } else {
            out.push_attribute((key, value.as_ref()));
        }
    }
    Some(out)
}

/// Есть ли `BaseURL` прямо внутри `MPD`.
fn has_top_base(text: &str) -> bool {
    let mut reader = Reader::from_str(text);
    let mut depth = 0;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                if depth == 1 && e.local_name().as_ref() == "BaseURL" {
                    return true;
                }
                depth += 1;
            }
            Ok(Event::End(_)) => depth -= 1,
            Ok(Event::Eof) | Err(_) => return false,
            Ok(_) => {}
        }
    }
}

/// `base` — адрес самого списка. `None` — это не разбираемый список.
pub fn rewrite(base: &Url, text: &str, sign: Sign) -> Option<String> {
    let add_base = !has_top_base(text);
    let mut reader = Reader::from_str(text);
    let mut writer = Writer::new(Vec::new());
    let mut depth = 0usize;
    let mut skipping = 0usize;
    // Содержимое `BaseURL` собирается целиком: `&amp;` приходит отдельным событием.
    let mut address: Option<String> = None;
    let mut seen = false;
    loop {
        let event = reader.read_event().ok()?;
        if skipping > 0 {
            match event {
                Event::Start(_) => skipping += 1,
                Event::End(_) => skipping -= 1,
                Event::Eof => return None,
                _ => {}
            }
            continue;
        }
        if let Some(collected) = address.as_mut() {
            match event {
                Event::Text(t) => collected.push_str(&t),
                Event::CData(t) => collected.push_str(&t),
                Event::GeneralRef(r) => {
                    collected.push('&');
                    collected.push_str(&r);
                    collected.push(';');
                }
                Event::End(end) => {
                    let value = quick_xml::escape::unescape(collected.trim()).ok()?;
                    // Внутри `MPD` относительный адрес считается от самого списка, глубже — от родительского `BaseURL`.
                    let value = if depth == 1 || absolute(&value) {
                        link(base, &value, sign).unwrap_or_default()
                    } else {
                        value.into_owned()
                    };
                    writer
                        .write_event(Event::Text(BytesText::new(&value)))
                        .ok()?;
                    writer.write_event(Event::End(end)).ok()?;
                    address = None;
                }
                _ => return None,
            }
            continue;
        }
        match event {
            Event::Start(start) => {
                let local = start.local_name().as_ref().to_string();
                if DROPPED.contains(&local.as_str()) {
                    skipping = 1;
                    continue;
                }
                let out = element(&start, base, sign)?;
                writer.write_event(Event::Start(out)).ok()?;
                if depth == 0 {
                    if local != "MPD" {
                        return None;
                    }
                    seen = true;
                    if add_base {
                        writer
                            .create_element("BaseURL")
                            .write_text_content(BytesText::new(&link(base, "", sign)?))
                            .ok()?;
                    }
                }
                if local == "BaseURL" {
                    address = Some(String::new());
                } else {
                    depth += 1;
                }
            }
            Event::Empty(start) => {
                if !DROPPED.contains(&start.local_name().as_ref()) {
                    let out = element(&start, base, sign)?;
                    writer.write_event(Event::Empty(out)).ok()?;
                }
            }
            Event::End(end) => {
                depth = depth.checked_sub(1)?;
                writer.write_event(Event::End(end)).ok()?;
            }
            // Описания типов и сущностей проигрывателю не нужны.
            Event::DocType(_) => {}
            Event::Eof => break,
            other => writer.write_event(other).ok()?,
        }
    }
    seen.then(|| String::from_utf8(writer.into_inner()).ok())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sign(folder: &str) -> String {
        format!("/p[{folder}]/")
    }

    fn run(text: &str) -> String {
        let base = Url::parse("https://cdn.example.test/live/one/list.mpd?k=1").unwrap();
        rewrite(&base, text, &sign).unwrap()
    }

    #[test]
    fn relative_parts_go_through_the_folder_of_the_list() {
        let out = run(
            r#"<?xml version="1.0"?><MPD><Period><SegmentTemplate media="v/$Number$.m4s"/></Period></MPD>"#,
        );
        assert!(
            out.contains("<MPD><BaseURL>/p[https://cdn.example.test/live/one/]/</BaseURL><Period>"),
            "{out}"
        );
        assert!(out.contains(r#"media="v/$Number$.m4s""#), "{out}");
    }

    #[test]
    fn addresses_of_other_servers_are_signed_and_escapes_are_kept() {
        let out = run(
            r#"<MPD><BaseURL>dash/</BaseURL><Location>https://evil.test/x</Location><Period xlink:href="https://evil.test/p"><BaseURL>https://other.test/a/?t=1&amp;u=2</BaseURL><SegmentTemplate initialization="/abs/$RepresentationID$/init.mp4" media="file:///x"/></Period></MPD>"#,
        );
        assert!(
            out.contains("<BaseURL>/p[https://cdn.example.test/live/one/dash/]/</BaseURL>"),
            "{out}"
        );
        assert!(
            out.contains("<BaseURL>/p[https://other.test/a/]/?t=1&amp;u=2</BaseURL>"),
            "{out}"
        );
        assert!(
            out.contains(
                r#"initialization="/p[https://cdn.example.test/abs/]/$RepresentationID$/init.mp4""#
            ),
            "{out}"
        );
        assert!(!out.contains("evil.test"), "{out}");
        assert_eq!(out.matches("<BaseURL>").count(), 2, "{out}");
    }

    #[test]
    fn a_page_that_is_not_a_list_is_refused() {
        let base = Url::parse("https://cdn.example.test/list.mpd").unwrap();
        assert!(rewrite(&base, "<html></html>", &sign).is_none());
    }
}
