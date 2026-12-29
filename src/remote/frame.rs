//! Кадры: какие плитки изменились и как они упакованы для передачи.

use serde_json::json;

/// Сторона плитки в точках.
pub const TILE: u32 = 128;

/// Снимок экрана: 4 байта на точку (BGRX), строки подряд сверху вниз.
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

fn tile_changed(a: &Image, b: &Image, r: Rect) -> bool {
    let stride = a.width as usize * 4;
    (r.y..r.y + r.h).any(|y| {
        let from = y as usize * stride + r.x as usize * 4;
        let to = from + r.w as usize * 4;
        a.pixels.get(from..to) != b.pixels.get(from..to)
    })
}

/// Изменившиеся прямоугольники: соседние плитки строки объединяются, одинаковые полосы соседних строк — тоже.
/// Без прежнего кадра (или при другом размере) — весь экран.
pub fn changed(previous: Option<&Image>, current: &Image) -> Vec<Rect> {
    let (width, height) = (current.width, current.height);
    let Some(previous) = previous.filter(|p| p.width == width && p.height == height) else {
        return vec![Rect {
            x: 0,
            y: 0,
            w: width,
            h: height,
        }];
    };
    let mut done: Vec<Rect> = Vec::new();
    let mut y = 0;
    while y < height {
        let h = TILE.min(height - y);
        let mut runs: Vec<Rect> = Vec::new();
        let mut x = 0;
        while x < width {
            let w = TILE.min(width - x);
            if tile_changed(previous, current, Rect { x, y, w, h }) {
                match runs.last_mut() {
                    Some(last) if last.x + last.w == x => last.w += w,
                    _ => runs.push(Rect { x, y, w, h }),
                }
            }
            x += w;
        }
        for run in runs {
            match done
                .iter_mut()
                .find(|r| r.x == run.x && r.w == run.w && r.y + r.h == run.y)
            {
                Some(above) => above.h += run.h,
                None => done.push(run),
            }
        }
        y += h;
    }
    done
}

/// Пакет кадра: длина заголовка (u32 LE), заголовок JSON, затем картинки JPEG подряд в порядке `tiles`.
pub fn pack(
    width: u32,
    height: u32,
    monitor: usize,
    full: bool,
    available: bool,
    tiles: &[(Rect, Vec<u8>)],
) -> Vec<u8> {
    let header = json!({
        "w": width,
        "h": height,
        "monitor": monitor,
        "full": full,
        "available": available,
        "tiles": tiles
            .iter()
            .map(|(r, jpeg)| json!([r.x, r.y, r.w, r.h, jpeg.len()]))
            .collect::<Vec<_>>(),
    })
    .to_string();
    let body: usize = tiles.iter().map(|(_, j)| j.len()).sum();
    let mut out = Vec::with_capacity(4 + header.len() + body);
    out.extend_from_slice(&(header.len() as u32).to_le_bytes());
    out.extend_from_slice(header.as_bytes());
    for (_, jpeg) in tiles {
        out.extend_from_slice(jpeg);
    }
    out
}

/// Заголовок пакета кадра.
pub fn header(packet: &[u8]) -> Option<serde_json::Value> {
    let len = u32::from_le_bytes(packet.get(..4)?.try_into().ok()?) as usize;
    serde_json::from_slice(packet.get(4..4 + len)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32) -> Image {
        Image {
            width,
            height,
            pixels: vec![0; (width * height * 4) as usize],
        }
    }

    #[test]
    fn only_changed_tiles_are_sent_and_neighbours_merge() {
        let a = image(300, 300);
        assert_eq!(
            changed(None, &a),
            vec![Rect {
                x: 0,
                y: 0,
                w: 300,
                h: 300
            }]
        );
        assert!(changed(Some(&a), &image(300, 300)).is_empty());
        let mut b = image(300, 300);
        let put = |img: &mut Image, x: u32, y: u32| {
            img.pixels[((y * img.width + x) * 4) as usize] = 9;
        };
        put(&mut b, 299, 299);
        assert_eq!(
            changed(Some(&a), &b),
            vec![Rect {
                x: 256,
                y: 256,
                w: 44,
                h: 44
            }]
        );
        let mut c = image(300, 300);
        for (x, y) in [(0, 0), (130, 0), (0, 130), (130, 130)] {
            put(&mut c, x, y);
        }
        assert_eq!(
            changed(Some(&a), &c),
            vec![Rect {
                x: 0,
                y: 0,
                w: 256,
                h: 256
            }]
        );
        // Другой размер — кадр целиком.
        assert_eq!(changed(Some(&a), &image(10, 10)).len(), 1);
    }

    #[test]
    fn packet_header_lists_tiles() {
        let r = Rect {
            x: 1,
            y: 2,
            w: 3,
            h: 4,
        };
        let packet = pack(10, 20, 1, true, true, &[(r, vec![7, 7])]);
        let h = header(&packet).unwrap();
        assert_eq!(h["w"], 10);
        assert_eq!(h["tiles"][0], json!([1, 2, 3, 4, 2]));
        assert!(packet.ends_with(&[7, 7]));
    }
}
