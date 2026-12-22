//! Scopular share codes: a crosshair as one line of text, like `SCP1-...`.
//!
//! `SCP1-` + unpadded base64 of: version, flags, the style, the name and a
//! checksum. Standard base64 has no `_` or `*`, so chat apps don't reformat it.

use crate::base64;
use crate::picture::{Bitmap, Picture};
use crate::pixels::{PixelGrid, MAX_GRID, MIN_GRID};
use crate::style::*;

const PREFIX: &str = "SCP1-";
const VERSION: u8 = 1;
/// Codes with a picture in them; Scopular before 0.5 can't read these.
const PICTURE_VERSION: u8 = 2;
/// Discord's limit for one message is 2000.
const LONGEST: usize = 1900;
const NAME_MAX: usize = 40;
/// CRC-16/CCITT, to catch codes that were cut short or mistyped.
fn checksum(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0xFFFF, |mut crc, b| {
        crc ^= (*b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { crc << 1 ^ 0x1021 } else { crc << 1 };
        }
        crc
    })
}

fn pct(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 100.0).round() as u8
}

fn arms(a: &Arms) -> u8 {
    a.top as u8 | (a.bottom as u8) << 1 | (a.left as u8) << 2 | (a.right as u8) << 3
}

/// Only what is visible is shared: a drawing goes without its old shape, and
/// a shape without its old drawing. `None` when the picture is too big for a code.
pub fn encode(name: &str, style: &Style) -> Option<String> {
    let s = style.clone().sanitized();
    if s.mode() == Mode::Picture {
        return encode_picture(name, &s);
    }
    let mut b = vec![VERSION];
    b.push(
        s.custom as u8
            | (s.dot.enabled as u8) << 1
            | (s.dot.round as u8) << 2
            | (s.inner.enabled as u8) << 3
            | (s.outer.enabled as u8) << 4
            | (s.circle.enabled as u8) << 5
            | (s.outline.enabled as u8) << 6,
    );
    b.extend([s.color.r, s.color.g, s.color.b, pct(s.opacity)]);
    let o = &s.outline;
    b.extend([o.thickness as u8, o.color.r, o.color.g, o.color.b, pct(o.opacity)]);
    if s.custom {
        // Just the box that has pixels in it.
        let (mut x0, mut y0, mut x1, mut y1) = (MAX_GRID as i32, MAX_GRID as i32, -1, -1);
        for (x, y) in s.pixels.lit() {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        let (w, h) = ((x1 - x0 + 1).max(0), (y1 - y0 + 1).max(0));
        b.extend([s.pixels.size() as u8, x0 as u8, y0 as u8, w as u8, h as u8]);
        let start = b.len();
        b.resize(start + (w * h) as usize / 8 + 1, 0);
        for i in 0..w * h {
            if s.pixels.get(x0 + i % w, y0 + i / w) {
                b[start + i as usize / 8] |= 1 << (i % 8);
            }
        }
    } else {
        b.extend([s.rotation.round() as u8, arms(&s.inner.arms) | arms(&s.outer.arms) << 4]);
        b.extend([s.dot.size as u8, pct(s.dot.opacity)]);
        for l in [&s.inner, &s.outer] {
            b.extend([l.length as u8, l.thickness as u8, l.gap as u8, pct(l.opacity)]);
        }
        b.extend([s.circle.radius as u8, s.circle.thickness as u8, pct(s.circle.opacity)]);
    }
    Some(finish(b, name))
}

/// Adds the name and checksum.
fn finish(mut b: Vec<u8>, name: &str) -> String {
    let mut short = String::new();
    for c in name.trim().chars().filter(|c| !c.is_control()) {
        if short.len() + c.len_utf8() > NAME_MAX {
            break;
        }
        short.push(c);
    }
    b.push(short.len() as u8);
    b.extend(short.bytes());
    b.extend(checksum(&b).to_be_bytes());
    format!("{PREFIX}{}", base64::encode(&b))
}

fn encode_picture(name: &str, s: &Style) -> Option<String> {
    let p = &s.picture;
    let image = p.image.as_ref()?;
    let code = |image: &Bitmap| {
        let png = image.png();
        let mut b = vec![PICTURE_VERSION, p.sharp as u8 | (p.recolor as u8) << 1 | (s.outline.enabled as u8) << 6];
        b.extend([s.color.r, s.color.g, s.color.b, pct(s.opacity)]);
        let o = &s.outline;
        b.extend([o.thickness as u8, o.color.r, o.color.g, o.color.b, pct(o.opacity)]);
        b.extend((p.size as u16).to_be_bytes());
        b.extend(u16::try_from(png.len()).ok()?.to_be_bytes());
        b.extend(png);
        Some(finish(b, name)).filter(|c| c.len() <= LONGEST)
    };
    // If all of it doesn't fit, what you see on screen might, or a slightly simpler copy.
    code(image).or_else(|| {
        let shown = if p.size < image.longest() { image.shrunk(p.size) } else { image.clone() };
        code(&shown).or_else(|| code(&shown.rounded()))
    })
}

pub fn looks_like(code: &str) -> bool {
    code.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("SCP"))
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn u8(&mut self) -> Option<u8> {
        let (first, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(*first)
    }
    fn num(&mut self) -> Option<u32> {
        self.u8().map(u32::from)
    }
    fn long(&mut self) -> Option<u32> {
        Some(self.num()? << 8 | self.num()?)
    }
    fn bytes(&mut self, n: usize) -> Option<&[u8]> {
        let (first, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(first)
    }
    fn part(&mut self) -> Option<f32> {
        self.u8().map(|v| v.min(100) as f32 / 100.0)
    }
    fn rgb(&mut self) -> Option<Rgb> {
        Some(Rgb::new(self.u8()?, self.u8()?, self.u8()?))
    }
}

fn read(r: &mut Reader) -> Option<(String, Style)> {
    let flags = r.u8()?;
    let on = |bit: u8| flags >> bit & 1 == 1;
    let mut s = Style { color: r.rgb()?, opacity: r.part()?, custom: on(0), ..Style::default() };
    s.outline = Outline { enabled: on(6), thickness: r.num()?, color: r.rgb()?, opacity: r.part()? };
    if s.custom {
        let size = r.num()?;
        if !(MIN_GRID..=MAX_GRID).contains(&size) {
            return None;
        }
        s.pixels = PixelGrid::new(size);
        let (x0, y0, w, h) = (r.num()? as i32, r.num()? as i32, r.num()? as i32, r.num()? as i32);
        let bits = r.0.get(..(w * h) as usize / 8 + 1)?;
        for i in 0..w * h {
            if bits[i as usize / 8] >> (i % 8) & 1 == 1 {
                s.pixels.set(x0 + i % w, y0 + i / w, true);
            }
        }
        r.0 = &r.0[bits.len()..];
    } else {
        s.rotation = r.num()? as f32;
        let a = r.u8()?;
        let arms = |a: u8| Arms { top: a & 1 != 0, bottom: a & 2 != 0, left: a & 4 != 0, right: a & 8 != 0 };
        s.dot = Dot { enabled: on(1), round: on(2), size: r.num()?, opacity: r.part()? };
        let mut lines = |enabled, arms| {
            Some(Lines { enabled, length: r.num()?, thickness: r.num()?, gap: r.num()?, opacity: r.part()?, arms })
        };
        s.inner = lines(on(3), arms(a))?;
        s.outer = lines(on(4), arms(a >> 4))?;
        s.circle = Circle { enabled: on(5), radius: r.num()?, thickness: r.num()?, opacity: r.part()? };
    }
    Some((read_name(r)?, s.sanitized()))
}

fn read_name(r: &mut Reader) -> Option<String> {
    let len = r.num()? as usize;
    String::from_utf8(r.bytes(len)?.to_vec()).ok()
}

fn read_picture(r: &mut Reader) -> Option<(String, Style)> {
    let flags = r.u8()?;
    let on = |bit: u8| flags >> bit & 1 == 1;
    let mut s = Style { color: r.rgb()?, opacity: r.part()?, ..Style::default() };
    s.outline = Outline { enabled: on(6), thickness: r.num()?, color: r.rgb()?, opacity: r.part()? };
    let (size, len) = (r.long()?, r.long()? as usize);
    let image = Bitmap::stored(r.bytes(len)?.to_vec()).ok()?;
    s.picture = Picture { on: true, size, sharp: on(0), recolor: on(1), image: Some(image) };
    Some((read_name(r)?, s.sanitized()))
}

/// The crosshair's name and style, or a message to show the user.
pub fn decode(code: &str) -> Result<(String, Style), &'static str> {
    const BROKEN: &str = "This Scopular code is incomplete. Copy the whole code and try again.";
    const NEWER: &str = "This code was made with a newer version of Scopular.";
    if code.get(..PREFIX.len()).is_none_or(|p| !p.eq_ignore_ascii_case(PREFIX)) {
        return Err(if code.len() > 5 && code.as_bytes()[4] == b'-' { NEWER } else { BROKEN });
    }
    let bytes = base64::decode(&code[PREFIX.len()..]).ok_or(BROKEN)?;
    let split = bytes.len().checked_sub(2).ok_or(BROKEN)?;
    let (body, sum) = bytes.split_at(split);
    if checksum(body).to_be_bytes() != sum {
        return Err(BROKEN);
    }
    match body.split_first() {
        Some((&VERSION, rest)) => read(&mut Reader(rest)).ok_or(BROKEN),
        Some((&PICTURE_VERSION, rest)) => read_picture(&mut Reader(rest)).ok_or(BROKEN),
        _ => Err(NEWER),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets;

    #[test]
    fn whole_library_round_trips() {
        for (_, name, style) in presets::builtin() {
            let code = encode(name, &style).unwrap();
            let (n, s) = decode(&code).unwrap();
            assert_eq!((n.as_str(), s), (name, style), "{code}");
            assert!(code.len() < 200, "{name}: {} chars", code.len());
        }
    }

    #[test]
    fn biggest_drawing_still_fits_in_a_chat_message() {
        let mut s = Style { custom: true, pixels: PixelGrid::new(64), ..Style::default() };
        s.pixels.paint(0, 0, true, true, true);
        let code = encode(&"é".repeat(100), &s).unwrap();
        assert!(code.len() < 1000);
        let (name, back) = decode(&code).unwrap();
        assert_eq!((name, back), ("é".repeat(20), s));
        // Nothing drawn is fine too.
        let empty = Style { custom: true, ..Style::default() };
        assert_eq!(decode(&encode("", &empty).unwrap()).unwrap().1, empty);
    }

    #[test]
    fn damaged_codes_are_refused_and_never_panic() {
        let good = encode("Heart", &presets::builtin().into_iter().find(|p| p.0 == "heart").unwrap().2).unwrap();
        for cut in 0..good.len() {
            assert!(decode(&good[..cut]).is_err());
        }
        for i in PREFIX.len()..good.len() {
            let mut bad = good.clone().into_bytes();
            bad[i] = if bad[i] == b'A' { b'B' } else { b'A' };
            let _ = decode(std::str::from_utf8(&bad).unwrap());
        }
        // Valid checksum around random contents.
        let mut seed = 7u32;
        for len in 0..400 {
            let mut b = vec![VERSION];
            for _ in 0..len {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                b.push((seed >> 16) as u8);
            }
            b.extend(checksum(&b).to_be_bytes());
            if let Ok((_, s)) = decode(&format!("{PREFIX}{}", base64::encode(&b))) {
                assert_eq!(s, s.clone().sanitized());
            }
        }
        assert!(decode("SCP2-AAAA").unwrap_err().contains("newer"));
    }

    #[test]
    fn pictures_travel_too() {
        use crate::picture::tests::png_of;
        let picture = Picture { size: 40, recolor: true, ..Picture::new(Bitmap::open(&png_of(&["#.o.#", ".###.", "#.o.#"])).unwrap()) };
        let mut style = Style::from_picture(picture);
        style.color = Rgb::new(1, 2, 3);
        style.outline.enabled = true;
        let code = encode("Mine", &style).unwrap();
        assert_eq!(decode(&code).unwrap(), ("Mine".into(), style));
        for cut in 0..code.len() {
            assert!(decode(&code[..cut]).is_err());
        }
        // Damaged on purpose, with a correct checksum.
        let body = base64::decode(&code[PREFIX.len()..]).unwrap();
        for i in 1..body.len() - 2 {
            let mut b = body[..body.len() - 2].to_vec();
            b[i] ^= 0x5A;
            b.extend(checksum(&b).to_be_bytes());
            if let Ok((_, s)) = decode(&format!("{PREFIX}{}", base64::encode(&b))) {
                assert_eq!(s, s.clone().sanitized());
            }
        }
    }

    /// A big smooth crosshair, like the ones people find online, at the sizes
    /// people use.
    #[test]
    fn an_ordinary_png_fits_in_a_code() {
        let n = 600i32;
        let rgba: Vec<u8> = (0..n * n)
            .flat_map(|i| {
                let (x, y) = ((i % n - n / 2) as f32 + 0.5, (i / n - n / 2) as f32 + 0.5);
                let d = x.hypot(y);
                let edge = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
                if d < 230.0 && d > 190.0 || d >= 230.0 {
                    let line = (12.0 - x.abs().min(y.abs())).max(20.0 - (d - 210.0).abs());
                    [255, 70, 120, edge(line)]
                } else {
                    [255, 255, 255, edge(22.0 - d)]
                }
            })
            .collect();
        let mut file = Vec::new();
        let mut e = png::Encoder::new(&mut file, n as u32, n as u32);
        e.set_color(png::ColorType::Rgba);
        e.write_header().unwrap().write_image_data(&rgba).unwrap();
        let mut style = Style::from_picture(Picture::new(Bitmap::open(&file).unwrap()));
        for size in [32, 48, 64, 80] {
            style.picture.size = size;
            let code = encode("Ring", &style).unwrap_or_else(|| panic!("{size} px doesn't fit"));
            assert!(decode(&code).is_ok());
        }
    }

    #[test]
    fn detailed_pictures_are_shared_at_the_size_shown_or_not_at_all() {
        // Noise can't be compressed.
        let mut seed = 1u32;
        let mut noise = |n: usize| -> Vec<u8> {
            (0..n).map(|_| { seed = seed.wrapping_mul(1664525).wrapping_add(1013904223); (seed >> 24) as u8 | 8 }).collect()
        };
        let mut file = Vec::new();
        let mut e = png::Encoder::new(&mut file, 200, 200);
        e.set_color(png::ColorType::Rgba);
        e.write_header().unwrap().write_image_data(&noise(200 * 200 * 4)).unwrap();
        let mut style = Style::from_picture(Picture::new(Bitmap::open(&file).unwrap()));
        style.picture.size = 16;
        let code = encode("Small on screen", &style).unwrap();
        assert!(code.len() <= LONGEST);
        let back = decode(&code).unwrap().1;
        assert_eq!((back.picture.size, back.picture.image.unwrap().longest()), (16, 16));
        style.picture.size = 200;
        assert_eq!(encode("Too much", &style), None);
    }
}
