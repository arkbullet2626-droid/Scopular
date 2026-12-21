//! Scopular share codes: a crosshair as one line of text, like `SCP1-...`.
//!
//! `SCP1-` + unpadded base64 of: version, flags, the style, the name and a
//! checksum. Standard base64 has no `_` or `*`, so chat apps don't reformat it.

use crate::pixels::{PixelGrid, MAX_GRID, MIN_GRID};
use crate::style::*;

const PREFIX: &str = "SCP1-";
const VERSION: u8 = 1;
const NAME_MAX: usize = 40;
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn to_base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let v = chunk.iter().fold(0u32, |v, b| v << 8 | *b as u32) << (8 * (3 - chunk.len()));
        for i in 0..=chunk.len() {
            out.push(ALPHABET[(v >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn from_base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut acc, mut bits) = (0u32, 0);
    for c in text.bytes() {
        let v = ALPHABET.iter().position(|a| *a == c)? as u32;
        acc = (acc << 6 | v) & 0xFFFF;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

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
/// a shape without its old drawing.
pub fn encode(name: &str, style: &Style) -> String {
    let s = style.sanitized();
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
    format!("{PREFIX}{}", to_base64(&b))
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
    let len = r.num()? as usize;
    let name = String::from_utf8(r.0.get(..len)?.to_vec()).ok()?;
    Some((name, s.sanitized()))
}

/// The crosshair's name and style, or a message to show the user.
pub fn decode(code: &str) -> Result<(String, Style), &'static str> {
    const BROKEN: &str = "This Scopular code is incomplete. Copy the whole code and try again.";
    const NEWER: &str = "This code was made with a newer version of Scopular.";
    if code.get(..PREFIX.len()).is_none_or(|p| !p.eq_ignore_ascii_case(PREFIX)) {
        return Err(if code.len() > 5 && code.as_bytes()[4] == b'-' { NEWER } else { BROKEN });
    }
    let bytes = from_base64(&code[PREFIX.len()..]).ok_or(BROKEN)?;
    let split = bytes.len().checked_sub(2).ok_or(BROKEN)?;
    let (body, sum) = bytes.split_at(split);
    if checksum(body).to_be_bytes() != sum {
        return Err(BROKEN);
    }
    match body.split_first() {
        Some((&VERSION, rest)) => read(&mut Reader(rest)).ok_or(BROKEN),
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
            let code = encode(name, &style);
            let (n, s) = decode(&code).unwrap();
            assert_eq!((n.as_str(), s), (name, style), "{code}");
            assert!(code.len() < 200, "{name}: {} chars", code.len());
        }
    }

    #[test]
    fn biggest_drawing_still_fits_in_a_chat_message() {
        let mut s = Style { custom: true, pixels: PixelGrid::new(64), ..Style::default() };
        s.pixels.paint(0, 0, true, true, true);
        let code = encode(&"é".repeat(100), &s);
        assert!(code.len() < 1000);
        let (name, back) = decode(&code).unwrap();
        assert_eq!((name, back), ("é".repeat(20), s));
        // Nothing drawn is fine too.
        let empty = Style { custom: true, ..Style::default() };
        assert_eq!(decode(&encode("", &empty)).unwrap().1, empty);
    }

    #[test]
    fn damaged_codes_are_refused_and_never_panic() {
        let good = encode("Heart", &presets::builtin().into_iter().find(|p| p.0 == "heart").unwrap().2);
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
            if let Ok((_, s)) = decode(&format!("{PREFIX}{}", to_base64(&b))) {
                assert_eq!(s, s.sanitized());
            }
        }
        assert!(decode("SCP2-AAAA").unwrap_err().contains("newer"));
    }
}
