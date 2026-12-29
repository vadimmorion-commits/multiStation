//! Теги локальных медиафайлов: исполнитель, альбом, название, год, номер, длительность и обложка.
//!
//! Свой небольшой разбор без внешних библиотек: MP3 (ID3v2/ID3v1), FLAC, Ogg Vorbis/Opus, M4A/MP4.
//! Любая ошибка разбора даёт «нет данных», а не сбой: файл остаётся в медиатеке с именем из файла.

use crate::db::Node;
use rusqlite::params;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Теги и обложка больше этого размера не читаются (защита от «бомб» в заголовках).
const MAX_TAG_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug, Default, Clone)]
pub struct Cover {
    pub mime: String,
    pub data: Vec<u8>,
}

#[derive(Debug, Default, Clone)]
pub struct Tags {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub year: Option<u32>,
    pub track: Option<u32>,
    pub duration_sec: Option<f64>,
    pub cover: Option<Cover>,
}

impl Tags {
    fn is_empty(&self) -> bool {
        self.title.is_empty()
            && self.artist.is_empty()
            && self.album.is_empty()
            && self.year.is_none()
            && self.track.is_none()
            && self.duration_sec.is_none()
            && self.cover.is_none()
    }
}

/// Читает теги файла. `want_cover=false` не держит картинку в памяти.
pub fn read(path: &Path, want_cover: bool) -> Option<Tags> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let mut head = [0u8; 12];
    let n = f.read(&mut head).ok()?;
    if n < 4 {
        return None;
    }
    f.seek(SeekFrom::Start(0)).ok()?;
    let tags = if &head[..3] == b"ID3" || is_mp3_sync(&head) {
        read_mp3(&mut f, len, want_cover)
    } else if &head[..4] == b"fLaC" {
        read_flac(&mut f, len, want_cover)
    } else if &head[..4] == b"OggS" {
        read_ogg(&mut f, len)
    } else if n >= 8 && &head[4..8] == b"ftyp" {
        read_mp4(&mut f, len, want_cover)
    } else {
        None
    }?;
    if tags.is_empty() {
        None
    } else {
        Some(tags)
    }
}

fn is_mp3_sync(b: &[u8]) -> bool {
    b.len() >= 2 && b[0] == 0xFF && (b[1] & 0xE0) == 0xE0
}

// ---------------------------------------------------------------- общие помощники

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}
fn le32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

fn clean(s: &str) -> String {
    s.trim_matches(|c: char| c == '\0' || c.is_whitespace())
        .to_string()
}

fn parse_year(s: &str) -> Option<u32> {
    let digits: String = s.trim().chars().take(4).collect();
    let y: u32 = digits.parse().ok()?;
    if (1000..=2999).contains(&y) {
        Some(y)
    } else {
        None
    }
}

fn parse_track(s: &str) -> Option<u32> {
    s.split('/').next()?.trim().parse().ok()
}

fn utf16(bytes: &[u8], big_endian: bool) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| {
            if big_endian {
                u16::from_be_bytes([c[0], c[1]])
            } else {
                u16::from_le_bytes([c[0], c[1]])
            }
        })
        .collect();
    String::from_utf16_lossy(&units)
}

fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

/// Текст ID3 по номеру кодировки.
fn decode_text(enc: u8, bytes: &[u8]) -> String {
    match enc {
        0 => latin1(bytes),
        1 => {
            if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
                utf16(&bytes[2..], false)
            } else if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
                utf16(&bytes[2..], true)
            } else {
                utf16(bytes, false)
            }
        }
        2 => utf16(bytes, true),
        _ => String::from_utf8_lossy(bytes).to_string(),
    }
}

/// Позиция конца строки с учётом ширины терминатора кодировки.
fn find_term(enc: u8, b: &[u8]) -> Option<(usize, usize)> {
    if enc == 1 || enc == 2 {
        let mut i = 0;
        while i + 1 < b.len() {
            if b[i] == 0 && b[i + 1] == 0 {
                return Some((i, i + 2));
            }
            i += 2;
        }
        None
    } else {
        b.iter().position(|&c| c == 0).map(|i| (i, i + 1))
    }
}

fn read_at(f: &mut File, pos: u64, n: usize) -> Option<Vec<u8>> {
    f.seek(SeekFrom::Start(pos)).ok()?;
    let mut buf = vec![0u8; n];
    f.read_exact(&mut buf).ok()?;
    Some(buf)
}

// ---------------------------------------------------------------- MP3

fn syncsafe(b: &[u8]) -> u32 {
    ((b[0] as u32 & 0x7F) << 21)
        | ((b[1] as u32 & 0x7F) << 14)
        | ((b[2] as u32 & 0x7F) << 7)
        | (b[3] as u32 & 0x7F)
}

fn read_mp3(f: &mut File, len: u64, want_cover: bool) -> Option<Tags> {
    let mut tags = Tags::default();
    let mut audio_start = 0u64;
    let head = read_at(f, 0, 10)?;
    if &head[..3] == b"ID3" {
        let ver = head[3];
        let flags = head[5];
        let size = syncsafe(&head[6..10]) as u64;
        audio_start = 10 + size;
        if size <= MAX_TAG_BYTES && size + 10 <= len && (2..=4).contains(&ver) {
            let mut body = read_at(f, 10, size as usize)?;
            if flags & 0x80 != 0 && ver < 4 {
                body = un_unsync(&body);
            }
            parse_id3_frames(&mut tags, &body, ver, flags, want_cover);
        }
    }
    // ID3v1 в конце файла как запасной вариант.
    if len >= 128 && (tags.title.is_empty() || tags.artist.is_empty()) {
        if let Some(t) = read_at(f, len - 128, 128) {
            if &t[..3] == b"TAG" {
                let field = |a: usize, b: usize| clean(&latin1(&t[a..b]));
                if tags.title.is_empty() {
                    tags.title = field(3, 33);
                }
                if tags.artist.is_empty() {
                    tags.artist = field(33, 63);
                }
                if tags.album.is_empty() {
                    tags.album = field(63, 93);
                }
                if tags.year.is_none() {
                    tags.year = parse_year(&field(93, 97));
                }
            }
        }
    }
    tags.duration_sec = mp3_duration(f, audio_start, len);
    Some(tags)
}

fn un_unsync(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        out.push(b[i]);
        if b[i] == 0xFF && i + 1 < b.len() && b[i + 1] == 0 {
            i += 1;
        }
        i += 1;
    }
    out
}

fn parse_id3_frames(tags: &mut Tags, body: &[u8], ver: u8, flags: u8, want_cover: bool) {
    let mut pos = 0usize;
    if flags & 0x40 != 0 && body.len() >= 4 {
        // Расширенный заголовок пропускается.
        let ext = if ver == 4 {
            syncsafe(&body[..4]) as usize
        } else {
            be32(body) as usize + 4
        };
        pos = ext.min(body.len());
    }
    let (id_len, hdr_len) = if ver == 2 { (3, 6) } else { (4, 10) };
    while pos + hdr_len <= body.len() {
        let id = &body[pos..pos + id_len];
        if id[0] == 0 {
            break;
        }
        let size = match ver {
            2 => {
                ((body[pos + 3] as usize) << 16)
                    | ((body[pos + 4] as usize) << 8)
                    | body[pos + 5] as usize
            }
            4 => syncsafe(&body[pos + 4..pos + 8]) as usize,
            _ => be32(&body[pos + 4..pos + 8]) as usize,
        };
        let start = pos + hdr_len;
        let end = start.saturating_add(size);
        if end > body.len() {
            break;
        }
        let data = &body[start..end];
        let id_s = String::from_utf8_lossy(id).to_string();
        let text = |d: &[u8]| -> String {
            if d.is_empty() {
                return String::new();
            }
            // Несколько значений разделены нулём: берём первое.
            let t = decode_text(d[0], &d[1..]);
            clean(t.split('\0').next().unwrap_or(""))
        };
        match id_s.as_str() {
            "TIT2" | "TT2" => tags.title = text(data),
            "TPE1" | "TP1" => tags.artist = text(data),
            "TPE2" | "TP2" => {
                if tags.artist.is_empty() {
                    tags.artist = text(data);
                }
            }
            "TALB" | "TAL" => tags.album = text(data),
            "TYER" | "TYE" | "TDRC" | "TDRL" => {
                if tags.year.is_none() {
                    tags.year = parse_year(&text(data));
                }
            }
            "TRCK" | "TRK" => tags.track = parse_track(&text(data)),
            "APIC" | "PIC" if want_cover && tags.cover.is_none() => {
                tags.cover = parse_apic(data, ver == 2);
            }
            _ => {}
        }
        pos = end;
    }
}

fn parse_apic(d: &[u8], v22: bool) -> Option<Cover> {
    if d.len() < 4 {
        return None;
    }
    let enc = d[0];
    let (mime, mut p) = if v22 {
        let m = match &d[1..4] {
            b"PNG" => "image/png",
            _ => "image/jpeg",
        };
        (m.to_string(), 4)
    } else {
        let end = d[1..].iter().position(|&c| c == 0)? + 1;
        let m = latin1(&d[1..end]).to_lowercase();
        let m = if m.is_empty() || m == "image/jpg" {
            "image/jpeg".to_string()
        } else {
            m
        };
        (m, end + 1)
    };
    p += 1; // тип картинки
    if p > d.len() {
        return None;
    }
    let (_, after) = find_term(enc, &d[p..])?;
    let data = d.get(p + after..)?;
    if data.is_empty() {
        return None;
    }
    Some(Cover {
        mime: sniff_image(data).unwrap_or(mime),
        data: data.to_vec(),
    })
}

fn sniff_image(d: &[u8]) -> Option<String> {
    if d.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg".into())
    } else if d.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("image/png".into())
    } else if d.starts_with(b"GIF8") {
        Some("image/gif".into())
    } else if d.len() > 12 && &d[..4] == b"RIFF" && &d[8..12] == b"WEBP" {
        Some("image/webp".into())
    } else {
        None
    }
}

/// Длительность MP3: по заголовку Xing/Info, иначе по размеру и битрейту первого кадра.
fn mp3_duration(f: &mut File, audio_start: u64, len: u64) -> Option<f64> {
    // Ищем первый кадр в ближайших 64 КБ после тега.
    let buf = read_at(
        f,
        audio_start,
        65536.min((len.saturating_sub(audio_start)) as usize),
    )?;
    let mut i = 0;
    while i + 4 <= buf.len() {
        if buf[i] == 0xFF && (buf[i + 1] & 0xE0) == 0xE0 {
            let h = &buf[i..i + 4];
            let version = (h[1] >> 3) & 3; // 3 = MPEG1, 2 = MPEG2, 0 = MPEG2.5
            let layer = (h[1] >> 1) & 3; // 1 = Layer III
            let br_idx = (h[2] >> 4) as usize;
            let sr_idx = ((h[2] >> 2) & 3) as usize;
            if version != 1 && layer != 0 && br_idx != 0 && br_idx != 15 && sr_idx != 3 {
                let mpeg1 = version == 3;
                let sr_table: [u32; 3] = match version {
                    3 => [44100, 48000, 32000],
                    2 => [22050, 24000, 16000],
                    _ => [11025, 12000, 8000],
                };
                let sr = sr_table[sr_idx] as f64;
                let kbps = match (mpeg1, layer) {
                    (true, 3) => [
                        0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448,
                    ],
                    (true, 2) => [
                        0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384,
                    ],
                    (true, _) => [
                        0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
                    ],
                    (false, 3) => [
                        0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256,
                    ],
                    (false, _) => [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
                }[br_idx] as f64;
                let samples_per_frame = match (layer, mpeg1) {
                    (3, _) => 384.0,
                    (2, _) => 1152.0,
                    (_, true) => 1152.0,
                    (_, false) => 576.0,
                };
                let channels_mono = (h[3] >> 6) == 3;
                // Xing/Info внутри первого кадра.
                let side = match (mpeg1, channels_mono) {
                    (true, false) => 32,
                    (true, true) => 17,
                    (false, false) => 17,
                    (false, true) => 9,
                };
                let x = i + 4 + side;
                if x + 12 <= buf.len() && (&buf[x..x + 4] == b"Xing" || &buf[x..x + 4] == b"Info") {
                    let fl = be32(&buf[x + 4..x + 8]);
                    if fl & 1 != 0 {
                        let frames = be32(&buf[x + 8..x + 12]) as f64;
                        return Some(frames * samples_per_frame / sr);
                    }
                }
                let audio_bytes = len.saturating_sub(audio_start + i as u64) as f64;
                return Some(audio_bytes * 8.0 / (kbps * 1000.0));
            }
        }
        i += 1;
    }
    None
}

// ---------------------------------------------------------------- Vorbis comments (FLAC, Ogg)

fn parse_vorbis_comments(tags: &mut Tags, d: &[u8]) {
    if d.len() < 8 {
        return;
    }
    let vlen = le32(d) as usize;
    let mut p = 4usize.saturating_add(vlen);
    if p + 4 > d.len() {
        return;
    }
    let count = le32(&d[p..]) as usize;
    p += 4;
    for _ in 0..count.min(512) {
        if p + 4 > d.len() {
            break;
        }
        let l = le32(&d[p..]) as usize;
        p += 4;
        if p + l > d.len() {
            break;
        }
        let item = String::from_utf8_lossy(&d[p..p + l]).to_string();
        p += l;
        if let Some((k, v)) = item.split_once('=') {
            let v = clean(v);
            match k.to_ascii_uppercase().as_str() {
                "TITLE" => tags.title = v,
                "ARTIST" => tags.artist = v,
                "ALBUMARTIST" => {
                    if tags.artist.is_empty() {
                        tags.artist = v
                    }
                }
                "ALBUM" => tags.album = v,
                "DATE" | "YEAR" => {
                    if tags.year.is_none() {
                        tags.year = parse_year(&v)
                    }
                }
                "TRACKNUMBER" => tags.track = parse_track(&v),
                _ => {}
            }
        }
    }
}

// ---------------------------------------------------------------- FLAC

fn read_flac(f: &mut File, len: u64, want_cover: bool) -> Option<Tags> {
    let mut tags = Tags::default();
    let mut pos = 4u64;
    loop {
        let h = read_at(f, pos, 4)?;
        let last = h[0] & 0x80 != 0;
        let kind = h[0] & 0x7F;
        let size = ((h[1] as u64) << 16) | ((h[2] as u64) << 8) | h[3] as u64;
        pos += 4;
        if size > MAX_TAG_BYTES || pos + size > len {
            break;
        }
        match kind {
            0 if size >= 18 => {
                let d = read_at(f, pos, 18)?;
                let rate = ((d[10] as u32) << 12) | ((d[11] as u32) << 4) | ((d[12] as u32) >> 4);
                let total = (((d[13] & 0x0F) as u64) << 32) | be32(&d[14..18]) as u64;
                if rate > 0 && total > 0 {
                    tags.duration_sec = Some(total as f64 / rate as f64);
                }
            }
            4 => {
                let d = read_at(f, pos, size as usize)?;
                parse_vorbis_comments(&mut tags, &d);
            }
            6 if want_cover && tags.cover.is_none() => {
                let d = read_at(f, pos, size as usize)?;
                tags.cover = parse_flac_picture(&d);
            }
            _ => {}
        }
        pos += size;
        if last {
            break;
        }
    }
    Some(tags)
}

fn parse_flac_picture(d: &[u8]) -> Option<Cover> {
    let mut p = 4usize; // тип картинки
    let mlen = be32(d.get(p..p + 4)?) as usize;
    p += 4;
    let mime = String::from_utf8_lossy(d.get(p..p + mlen)?).to_string();
    p += mlen;
    let dlen = be32(d.get(p..p + 4)?) as usize;
    p += 4 + dlen + 16; // описание и размеры
    let n = be32(d.get(p..p + 4)?) as usize;
    p += 4;
    let data = d.get(p..p + n)?;
    Some(Cover {
        mime: sniff_image(data).unwrap_or(mime),
        data: data.to_vec(),
    })
}

// ---------------------------------------------------------------- Ogg

fn read_ogg(f: &mut File, len: u64) -> Option<Tags> {
    let head = read_at(f, 0, 262_144.min(len as usize))?;
    let mut packets: Vec<Vec<u8>> = Vec::new();
    let mut cur: Vec<u8> = Vec::new();
    let mut p = 0usize;
    while p + 27 <= head.len() && packets.len() < 2 {
        if &head[p..p + 4] != b"OggS" {
            break;
        }
        let nseg = head[p + 26] as usize;
        if p + 27 + nseg > head.len() {
            break;
        }
        let table = &head[p + 27..p + 27 + nseg];
        let mut q = p + 27 + nseg;
        for &s in table {
            let s = s as usize;
            if q + s > head.len() {
                return None;
            }
            cur.extend_from_slice(&head[q..q + s]);
            q += s;
            if s < 255 {
                packets.push(std::mem::take(&mut cur));
            }
        }
        p = q;
    }
    let ident = packets.first()?;
    let comments = packets.get(1)?;
    let mut tags = Tags::default();
    let rate: u32;
    if ident.starts_with(b"\x01vorbis") && ident.len() >= 16 {
        rate = le32(&ident[12..16]);
        if comments.starts_with(b"\x03vorbis") {
            parse_vorbis_comments(&mut tags, &comments[7..]);
        }
    } else if ident.starts_with(b"OpusHead") {
        rate = 48000;
        if comments.starts_with(b"OpusTags") {
            parse_vorbis_comments(&mut tags, &comments[8..]);
        }
    } else {
        return None;
    }
    // Длительность: гранульная позиция последней страницы.
    let tail_len = 65536.min(len as usize);
    let tail = read_at(f, len - tail_len as u64, tail_len)?;
    if let Some(i) = tail.windows(4).rposition(|w| w == b"OggS") {
        if i + 14 <= tail.len() {
            let g = i64::from_le_bytes(tail[i + 6..i + 14].try_into().ok()?);
            if g > 0 && rate > 0 {
                tags.duration_sec = Some(g as f64 / rate as f64);
            }
        }
    }
    Some(tags)
}

// ---------------------------------------------------------------- MP4 / M4A

/// Заголовок атома: (тип, начало данных, конец атома).
fn atom_at(b: &[u8], pos: usize) -> Option<([u8; 4], usize, usize)> {
    let size = be32(b.get(pos..pos + 4)?) as usize;
    let kind: [u8; 4] = b.get(pos + 4..pos + 8)?.try_into().ok()?;
    let (data, end) = if size == 1 {
        let big = u64::from_be_bytes(b.get(pos + 8..pos + 16)?.try_into().ok()?) as usize;
        (pos + 16, pos.checked_add(big)?)
    } else if size == 0 {
        (pos + 8, b.len())
    } else {
        (pos + 8, pos.checked_add(size)?)
    };
    if end > b.len() || end < data {
        return None;
    }
    Some((kind, data, end))
}

fn read_mp4(f: &mut File, len: u64, want_cover: bool) -> Option<Tags> {
    // Ищем moov на верхнем уровне, не читая mdat.
    let mut pos = 0u64;
    while pos + 8 <= len {
        let h = read_at(f, pos, 16.min((len - pos) as usize))?;
        if h.len() < 8 {
            break;
        }
        let size32 = be32(&h) as u64;
        let kind = &h[4..8];
        let (hdr, size) = if size32 == 1 && h.len() >= 16 {
            (16u64, u64::from_be_bytes(h[8..16].try_into().ok()?))
        } else if size32 == 0 {
            (8u64, len - pos)
        } else {
            (8u64, size32)
        };
        if size < hdr {
            break;
        }
        if kind == b"moov" {
            if size > MAX_TAG_BYTES {
                return None;
            }
            let body = read_at(f, pos + hdr, (size - hdr) as usize)?;
            let mut tags = Tags::default();
            walk_mp4(&body, &mut tags, want_cover);
            return Some(tags);
        }
        pos += size;
    }
    None
}

fn walk_mp4(b: &[u8], tags: &mut Tags, want_cover: bool) {
    let mut pos = 0;
    while let Some((kind, data, end)) = atom_at(b, pos) {
        let body = &b[data..end];
        match &kind {
            b"mvhd" => {
                if let Some(&ver) = body.first() {
                    let (ts, dur) = if ver == 1 && body.len() >= 32 {
                        (
                            be32(&body[20..24]) as f64,
                            u64::from_be_bytes(body[24..32].try_into().unwrap()) as f64,
                        )
                    } else if body.len() >= 20 {
                        (be32(&body[12..16]) as f64, be32(&body[16..20]) as f64)
                    } else {
                        (0.0, 0.0)
                    };
                    if ts > 0.0 && dur > 0.0 {
                        tags.duration_sec = Some(dur / ts);
                    }
                }
            }
            b"udta" | b"trak" => walk_mp4(body, tags, want_cover),
            b"meta" => {
                if body.len() > 4 {
                    walk_mp4(&body[4..], tags, want_cover)
                }
            }
            b"ilst" => parse_ilst(body, tags, want_cover),
            _ => {}
        }
        pos = end;
    }
}

fn parse_ilst(b: &[u8], tags: &mut Tags, want_cover: bool) {
    let mut pos = 0;
    while let Some((kind, data, end)) = atom_at(b, pos) {
        let item = &b[data..end];
        // Внутри элемента: атом `data` = версия/флаги (4), локаль (4), содержимое.
        if let Some((k2, d2, e2)) = atom_at(item, 0) {
            if &k2 == b"data" && e2 - d2 >= 8 {
                let flags = be32(&item[d2..d2 + 4]) & 0x00FF_FFFF;
                let payload = &item[d2 + 8..e2];
                let text = || clean(&String::from_utf8_lossy(payload));
                match &kind {
                    [0xA9, b'n', b'a', b'm'] => tags.title = text(),
                    [0xA9, b'A', b'R', b'T'] => tags.artist = text(),
                    b"aART" => {
                        if tags.artist.is_empty() {
                            tags.artist = text()
                        }
                    }
                    [0xA9, b'a', b'l', b'b'] => tags.album = text(),
                    [0xA9, b'd', b'a', b'y'] => tags.year = parse_year(&text()),
                    b"trkn" if payload.len() >= 4 => {
                        tags.track = Some(u16::from_be_bytes([payload[2], payload[3]]) as u32)
                    }
                    b"covr" if want_cover && tags.cover.is_none() && !payload.is_empty() => {
                        let mime = match flags {
                            14 => "image/png",
                            _ => "image/jpeg",
                        };
                        tags.cover = Some(Cover {
                            mime: sniff_image(payload).unwrap_or_else(|| mime.into()),
                            data: payload.to_vec(),
                        });
                    }
                    _ => {}
                }
            }
        }
        pos = end;
    }
}

// ---------------------------------------------------------------- база данных

static BACKFILL_RUNNING: AtomicBool = AtomicBool::new(false);

/// Сколько записей ещё ждут разбора тегов.
pub fn pending(node: &Node) -> i64 {
    let conn = node.db.lock().expect("db lock");
    conn.query_row(
        "SELECT COUNT(*) FROM local_media WHERE tags_done=0 AND path NOT LIKE 'content:%'",
        [],
        |r| r.get(0),
    )
    .unwrap_or(0)
}

/// Теги одного файла для записи в базу: название, исполнитель, альбом, год, номер, длительность, обложка.
type TagRow = (String, String, String, Option<i64>, Option<i64>, f64, bool);

/// Разбирает теги новых и изменившихся файлов в фоне. Повторный запуск при работающем разборе ничего не делает.
pub fn spawn_backfill(node: Arc<Node>) {
    if BACKFILL_RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    tokio::task::spawn_blocking(move || {
        loop {
            let batch: Vec<(String, String, String)> = {
                let conn = node.db.lock().expect("db lock");
                let Ok(mut stmt) = conn.prepare(
                    "SELECT id, path, kind FROM local_media WHERE tags_done=0 AND path NOT LIKE 'content:%' LIMIT 200",
                ) else {
                    break;
                };
                let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)));
                match rows {
                    Ok(rows) => rows.filter_map(|r| r.ok()).collect(),
                    Err(_) => break,
                }
            };
            if batch.is_empty() {
                break;
            }
            // Файлы читаются без блокировки базы; обложка не хранится в памяти дольше одного файла.
            let parsed: Vec<(String, Option<TagRow>)> = batch
                .into_iter()
                .map(|(id, path, kind)| {
                    let audio = kind == "audio";
                    let tags = read(Path::new(&path), audio);
                    let has_cover = audio && tags.as_ref().is_some_and(|t| t.cover.is_some());
                    let row = tags.map(|t| {
                        (
                            t.title,
                            t.artist,
                            t.album,
                            t.year.map(|v| v as i64),
                            t.track.map(|v| v as i64),
                            t.duration_sec.unwrap_or(0.0),
                            has_cover,
                        )
                    });
                    (id, row)
                })
                .collect();
            let mut conn = node.db.lock().expect("db lock");
            let Ok(tx) = conn.transaction() else {
                break;
            };
            for (id, tags) in &parsed {
                match tags {
                    Some((title, artist, album, year, track, duration, has_cover)) => {
                        let _ = tx.execute(
                            "UPDATE local_media SET tag_title=?2, artist=?3, album=?4, year=?5, track=?6, duration=?7, has_cover=?8, tags_done=1 WHERE id=?1",
                            params![id, title, artist, album, year, track, duration, *has_cover as i64],
                        );
                    }
                    None => {
                        let _ = tx.execute(
                            "UPDATE local_media SET tags_done=1 WHERE id=?1",
                            params![id],
                        );
                    }
                }
            }
            let _ = tx.commit();
        }
        BACKFILL_RUNNING.store(false, Ordering::SeqCst);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn syncsafe_bytes(n: u32) -> [u8; 4] {
        [
            ((n >> 21) & 0x7F) as u8,
            ((n >> 14) & 0x7F) as u8,
            ((n >> 7) & 0x7F) as u8,
            (n & 0x7F) as u8,
        ]
    }

    fn id3_frame(id: &str, payload: &[u8]) -> Vec<u8> {
        let mut v = id.as_bytes().to_vec();
        v.extend_from_slice(&syncsafe_bytes(payload.len() as u32));
        v.extend_from_slice(&[0, 0]);
        v.extend_from_slice(payload);
        v
    }

    fn text_frame_utf8(id: &str, s: &str) -> Vec<u8> {
        let mut p = vec![3u8];
        p.extend_from_slice(s.as_bytes());
        id3_frame(id, &p)
    }

    fn temp(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let p =
            std::env::temp_dir().join(format!("dpp-tags-{}-{name}", crate::crypto::random_token()));
        std::fs::write(&p, bytes).unwrap();
        p
    }

    #[test]
    fn mp3_id3v24_with_cover_and_xing() {
        let png = [0x89, b'P', b'N', b'G', 1, 2, 3, 4];
        let mut apic = vec![0u8];
        apic.extend_from_slice(b"image/png\0");
        apic.push(3);
        apic.extend_from_slice(b"cover\0");
        apic.extend_from_slice(&png);
        let mut frames = Vec::new();
        frames.extend(text_frame_utf8("TIT2", "Ночной драйв"));
        frames.extend(text_frame_utf8("TPE1", "Демо Артист"));
        frames.extend(text_frame_utf8("TALB", "Rock"));
        frames.extend(text_frame_utf8("TDRC", "2021-05-01"));
        frames.extend(text_frame_utf8("TRCK", "3/10"));
        frames.extend(id3_frame("APIC", &apic));
        let mut file = b"ID3".to_vec();
        file.extend_from_slice(&[4, 0, 0]);
        file.extend_from_slice(&syncsafe_bytes(frames.len() as u32));
        file.extend(frames);
        // Кадр MPEG1 Layer III 128 кбит/с 44100 Гц, стерео, с Xing на 100 кадров.
        let mut frame = vec![0xFF, 0xFB, 0x90, 0x00];
        frame.extend(vec![0u8; 32]);
        frame.extend_from_slice(b"Xing");
        frame.extend_from_slice(&1u32.to_be_bytes());
        frame.extend_from_slice(&100u32.to_be_bytes());
        frame.extend(vec![0u8; 400]);
        file.extend(frame);
        let p = temp("a.mp3", &file);
        let t = read(&p, true).expect("tags");
        std::fs::remove_file(&p).ok();
        assert_eq!(t.title, "Ночной драйв");
        assert_eq!(t.artist, "Демо Артист");
        assert_eq!(t.album, "Rock");
        assert_eq!(t.year, Some(2021));
        assert_eq!(t.track, Some(3));
        let c = t.cover.expect("cover");
        assert_eq!(c.mime, "image/png");
        assert_eq!(c.data, png);
        let d = t.duration_sec.unwrap();
        assert!((d - 100.0 * 1152.0 / 44100.0).abs() < 0.01, "duration {d}");
    }

    #[test]
    fn mp3_id3v1_fallback_and_untagged_file() {
        let mut file = vec![0xFF, 0xFB, 0x90, 0x00];
        file.extend(vec![0u8; 4000]);
        let mut v1 = b"TAG".to_vec();
        let mut field = |s: &str, n: usize| {
            let mut b = s.as_bytes().to_vec();
            b.resize(n, 0);
            v1.extend(b);
        };
        field("Old Song", 30);
        field("Old Band", 30);
        field("Old Album", 30);
        field("1999", 4);
        v1.extend(vec![0u8; 30]);
        v1.push(0);
        file.extend(v1);
        let p = temp("b.mp3", &file);
        let t = read(&p, false).expect("tags");
        std::fs::remove_file(&p).ok();
        assert_eq!(
            (
                t.title.as_str(),
                t.artist.as_str(),
                t.album.as_str(),
                t.year
            ),
            ("Old Song", "Old Band", "Old Album", Some(1999))
        );
        // Файл без тегов и неизвестный формат дают «нет данных», а не панику.
        let junk = temp("c.bin", &[1, 2, 3, 4, 5, 6, 7, 8]);
        assert!(read(&junk, true).is_none());
        std::fs::remove_file(&junk).ok();
    }

    #[test]
    fn flac_vorbis_comments_and_streaminfo() {
        let mut vc = Vec::new();
        vc.extend_from_slice(&4u32.to_le_bytes());
        vc.extend_from_slice(b"test");
        let items = [
            "TITLE=Утро",
            "ARTIST=Группа",
            "ALBUM=Chill",
            "DATE=2019",
            "TRACKNUMBER=7",
        ];
        vc.extend_from_slice(&(items.len() as u32).to_le_bytes());
        for i in items {
            vc.extend_from_slice(&(i.len() as u32).to_le_bytes());
            vc.extend_from_slice(i.as_bytes());
        }
        // STREAMINFO: 44100 Гц, 441000 сэмплов = 10 секунд.
        let mut si = vec![0u8; 34];
        let rate: u32 = 44100;
        si[10] = (rate >> 12) as u8;
        si[11] = (rate >> 4) as u8;
        si[12] = ((rate & 0xF) << 4) as u8;
        let total: u64 = 441_000;
        si[13] = ((total >> 32) & 0x0F) as u8;
        si[14..18].copy_from_slice(&(total as u32).to_be_bytes());
        let mut file = b"fLaC".to_vec();
        file.push(0);
        file.extend_from_slice(&[0, 0, 34]);
        file.extend(si);
        file.push(0x80 | 4);
        file.extend_from_slice(&[
            (vc.len() >> 16) as u8,
            (vc.len() >> 8) as u8,
            vc.len() as u8,
        ]);
        file.extend(vc);
        let p = temp("d.flac", &file);
        let t = read(&p, true).expect("tags");
        std::fs::remove_file(&p).ok();
        assert_eq!(
            (t.title.as_str(), t.artist.as_str(), t.album.as_str()),
            ("Утро", "Группа", "Chill")
        );
        assert_eq!((t.year, t.track), (Some(2019), Some(7)));
        assert!((t.duration_sec.unwrap() - 10.0).abs() < 0.001);
    }

    #[test]
    fn mp4_ilst_tags_cover_and_duration() {
        fn atom(kind: &[u8], body: &[u8]) -> Vec<u8> {
            let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
            v.extend_from_slice(kind);
            v.extend_from_slice(body);
            v
        }
        fn data_atom(flags: u32, payload: &[u8]) -> Vec<u8> {
            let mut b = flags.to_be_bytes().to_vec();
            b.extend_from_slice(&[0, 0, 0, 0]);
            b.extend_from_slice(payload);
            atom(b"data", &b)
        }
        let jpeg = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2];
        let mut ilst = Vec::new();
        ilst.extend(atom(
            &[0xA9, b'n', b'a', b'm'],
            &data_atom(1, "Вечер".as_bytes()),
        ));
        ilst.extend(atom(&[0xA9, b'A', b'R', b'T'], &data_atom(1, b"Band")));
        ilst.extend(atom(&[0xA9, b'a', b'l', b'b'], &data_atom(1, b"Album")));
        ilst.extend(atom(
            &[0xA9, b'd', b'a', b'y'],
            &data_atom(1, b"2020-01-01"),
        ));
        ilst.extend(atom(b"trkn", &data_atom(0, &[0, 0, 0, 5, 0, 12, 0, 0])));
        ilst.extend(atom(b"covr", &data_atom(13, &jpeg)));
        let mut meta_body = vec![0u8; 4];
        meta_body.extend(atom(b"ilst", &ilst));
        let udta = atom(b"udta", &atom(b"meta", &meta_body));
        let mut mvhd = vec![0u8; 20];
        mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
        mvhd[16..20].copy_from_slice(&65_000u32.to_be_bytes());
        let mut moov_body = atom(b"mvhd", &mvhd);
        moov_body.extend(udta);
        let mut file = atom(b"ftyp", b"M4A \0\0\0\0M4A isom");
        file.extend(atom(b"mdat", &[0u8; 64]));
        file.extend(atom(b"moov", &moov_body));
        let p = temp("e.m4a", &file);
        let t = read(&p, true).expect("tags");
        std::fs::remove_file(&p).ok();
        assert_eq!(
            (t.title.as_str(), t.artist.as_str(), t.album.as_str()),
            ("Вечер", "Band", "Album")
        );
        assert_eq!((t.year, t.track), (Some(2020), Some(5)));
        assert_eq!(t.cover.unwrap().mime, "image/jpeg");
        assert!((t.duration_sec.unwrap() - 65.0).abs() < 0.001);
    }

    #[test]
    fn ogg_vorbis_comments() {
        fn page(seq: u32, packet: &[u8], granule: i64, last: bool) -> Vec<u8> {
            let mut segs = Vec::new();
            let mut n = packet.len();
            while n >= 255 {
                segs.push(255u8);
                n -= 255;
            }
            segs.push(n as u8);
            let mut v = b"OggS".to_vec();
            v.extend_from_slice(&[0, if last { 4 } else { 0 }]);
            v.extend_from_slice(&granule.to_le_bytes());
            v.extend_from_slice(&1u32.to_le_bytes());
            v.extend_from_slice(&seq.to_le_bytes());
            v.extend_from_slice(&[0; 4]);
            v.push(segs.len() as u8);
            v.extend(segs);
            v.extend_from_slice(packet);
            v
        }
        let mut ident = b"\x01vorbis".to_vec();
        ident.extend_from_slice(&0u32.to_le_bytes());
        ident.push(2);
        ident.extend_from_slice(&48000u32.to_le_bytes());
        ident.extend(vec![0u8; 10]);
        let mut comment = b"\x03vorbis".to_vec();
        comment.extend_from_slice(&1u32.to_le_bytes());
        comment.push(b'x');
        comment.extend_from_slice(&2u32.to_le_bytes());
        for i in ["TITLE=Ogg песня", "ARTIST=Ogg Band"] {
            comment.extend_from_slice(&(i.len() as u32).to_le_bytes());
            comment.extend_from_slice(i.as_bytes());
        }
        let mut file = page(0, &ident, 0, false);
        file.extend(page(1, &comment, 0, false));
        file.extend(page(2, &[0u8; 20], 96_000, true));
        let p = temp("f.ogg", &file);
        let t = read(&p, false).expect("tags");
        std::fs::remove_file(&p).ok();
        assert_eq!(
            (t.title.as_str(), t.artist.as_str()),
            ("Ogg песня", "Ogg Band")
        );
        assert!((t.duration_sec.unwrap() - 2.0).abs() < 0.001);
    }
}
