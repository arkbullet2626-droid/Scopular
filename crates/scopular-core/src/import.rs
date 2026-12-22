//! Reads a crosshair from a pasted code: Scopular's own, Valorant's or CS2's.
//!
//! Games move and spread their crosshairs while you shoot or run. Scopular's
//! crosshair stands still, so the resting shape is what gets imported.

use crate::render::trace;
use crate::style::*;
use crate::{share, style::limits};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Scopular,
    Valorant,
    Cs2,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Imported {
    pub source: Source,
    pub name: String,
    pub style: Style,
}

/// `screen_height` is only used by CS2 codes, which scale with resolution.
/// Errors are messages to show the user.
pub fn parse(text: &str, screen_height: u32) -> Result<Imported, String> {
    // Chat apps add quotes, backticks and line breaks around codes.
    let code: String = text.chars().filter(|c| !c.is_whitespace() && !"`\"'<>".contains(*c)).collect();
    if code.is_empty() {
        return Err(String::new());
    }
    let (source, name, style) = if share::looks_like(&code) {
        let (name, style) = share::decode(&code)?;
        (Source::Scopular, name, style)
    } else if code.starts_with("CS") {
        (Source::Cs2, "CS2 crosshair".into(), cs2(&code, screen_height)?)
    } else if code == "0" || code.starts_with("0;") {
        (Source::Valorant, "Valorant crosshair".into(), valorant(&code)?)
    } else {
        return Err("That isn't a Scopular, Valorant or CS2 crosshair code.".into());
    };
    if style.is_empty() {
        return Err("This code has nothing to show: every part is switched off.".into());
    }
    let name = if name.is_empty() { "Imported crosshair".into() } else { name };
    Ok(Imported { source, name, style })
}

// ───────────── Valorant ─────────────

/// `0;P;c;5;h;0;0l;4...`: key/value pairs, where a missing key means the
/// game's default. Only the primary (`P`) section is used.
fn valorant(code: &str) -> Result<Style, String> {
    let mut keys: HashMap<&str, &str> = HashMap::new();
    let mut section = "";
    let mut tokens = code.split(';').skip(1);
    while let Some(t) = tokens.next() {
        if t.len() == 1 && t.as_bytes()[0].is_ascii_uppercase() {
            section = t;
        } else if !t.is_empty() {
            let v = tokens.next().ok_or("This Valorant code is incomplete. Copy the whole code and try again.")?;
            if section == "P" {
                keys.insert(t, v);
            }
        }
    }
    let num = |k: &str, default: f32, max: f32| {
        keys.get(k).and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite()).unwrap_or(default).clamp(0.0, max)
    };
    let px = |k: &str, default: f32, max: u32| num(k, default, max as f32).round() as u32;
    let on = |k: &str, default: bool| num(k, default as u8 as f32, 1.0) != 0.0;

    const PRESETS: [Rgb; 8] = [
        Rgb::new(255, 255, 255),
        Rgb::new(0, 255, 0),
        Rgb::new(127, 255, 0),
        Rgb::new(223, 255, 0),
        Rgb::new(255, 255, 0),
        Rgb::new(0, 255, 255),
        Rgb::new(255, 0, 255),
        Rgb::new(255, 0, 0),
    ];
    let c = px("c", 0.0, 8) as usize;
    let color = if c == 8 || on("b", false) {
        // RRGGBBAA; the game ignores the alpha part.
        keys.get("u").and_then(|u| Rgb::parse(u.get(..6)?)).unwrap_or(PRESETS[0])
    } else {
        PRESETS[c]
    };
    let mut style = Style {
        color,
        dot: Dot { enabled: on("d", false), size: px("z", 2.0, limits::DOT).max(1), round: false, opacity: num("a", 1.0, 1.0) },
        outline: Outline {
            enabled: on("h", true),
            thickness: px("t", 1.0, limits::OUTLINE).max(1),
            color: Rgb::new(0, 0, 0),
            opacity: num("o", 0.5, 1.0),
        },
        ..Style::default()
    };
    // (horizontal, vertical) length of each set of lines.
    let mut lengths = [(0, 0); 2];
    for (i, (length, gap, opacity)) in [(6.0, 3.0, 0.8), (2.0, 10.0, 0.35)].into_iter().enumerate() {
        let k = |s: &str| format!("{i}{s}");
        let thickness = px(&k("t"), 2.0, limits::THICKNESS);
        let across = px(&k("l"), length, limits::LENGTH);
        let down = if on(&k("g"), false) { px(&k("v"), length, limits::LENGTH) } else { across };
        lengths[i] = (across, down);
        let lines = Lines {
            enabled: on(&k("b"), true) && thickness > 0 && across + down > 0,
            length: across.max(down),
            thickness: thickness.max(1),
            gap: px(&k("o"), gap, limits::GAP),
            opacity: num(&k("a"), opacity, 1.0),
            arms: Arms { left: across > 0, right: across > 0, top: down > 0, bottom: down > 0 },
        };
        if i == 0 { style.inner = lines } else { style.outer = lines }
    }
    let uneven = |l: &Lines, (a, b): (u32, u32)| l.enabled && a > 0 && b > 0 && a != b;
    if uneven(&style.inner, lengths[0]) || uneven(&style.outer, lengths[1]) {
        style = draw_uneven(&style, lengths);
    }
    Ok(style.sanitized())
}

/// Lines longer one way than the other can't be made with the sliders, so
/// they become a drawing.
fn draw_uneven(style: &Style, lengths: [(u32, u32); 2]) -> Style {
    let part = |down: bool| {
        let mut s = style.clone();
        for (l, len) in [&mut s.inner, &mut s.outer].into_iter().zip(lengths) {
            l.length = if down { len.1 } else { len.0 };
            l.arms = Arms { top: down, bottom: down, left: !down, right: !down };
        }
        trace(&s).0
    };
    let (a, b) = (part(false), part(true));
    let n = a.size().max(b.size());
    let mut pixels = a.resized(n).unwrap_or(a);
    for (x, y) in b.resized(n).unwrap_or(b).lit() {
        pixels.set(x, y, true);
    }
    Style { custom: true, pixels, ..style.clone() }
}

// ───────────── CS2 ─────────────

const CS_ALPHABET: &str = "ABCDEFGHJKLMNOPQRSTUVWXYZabcdefhijkmnopqrstuvwxyz23456789";

/// A big number in base 57, least significant character first.
fn cs_bytes(chars: &str, len: usize) -> Option<Vec<u8>> {
    let mut out = vec![0u8; len];
    for c in chars.chars().rev() {
        let mut carry = CS_ALPHABET.find(c)? as u32;
        for b in out.iter_mut().rev() {
            carry += *b as u32 * 57;
            *b = carry as u8;
            carry >>= 8;
        }
        if carry != 0 {
            return None;
        }
    }
    let sum = out[1..].iter().fold(0u8, |s, b| s.wrapping_add(*b));
    (sum == out[0]).then_some(out)
}

/// Sizes in pixels at the player's screen height; `gap` is from the centre.
struct Cs {
    style: u8,
    color: Rgb,
    alpha: f32,
    length: f32,
    thickness: f32,
    gap: f32,
    dot: bool,
    t: bool,
    outline: Option<(Rgb, f32)>,
}

fn cs2(code: &str, screen_height: u32) -> Result<Style, String> {
    const BROKEN: &str = "This CS2 code is incomplete or mistyped. Copy the whole code and try again.";
    let screen = screen_height.clamp(480, 8640) as f32;
    let part = |v: u8| v as f32 / 255.0;
    let black = (Rgb::new(0, 0, 0), 1.0);
    let cs = if let Some(old) = code.strip_prefix("CSGO-") {
        // The old container: CS:GO's own units (1), then pixels (3 and 4).
        let chars: String = old.split('-').collect();
        let b = (chars.len() == 25).then(|| cs_bytes(&chars, 18)).flatten().ok_or(BROKEN)?;
        match b[1] {
            1 => {
                const COLORS: [Rgb; 5] = [
                    Rgb::new(250, 50, 50),
                    Rgb::new(50, 250, 50),
                    Rgb::new(250, 250, 50),
                    Rgb::new(50, 50, 250),
                    Rgb::new(50, 250, 250),
                ];
                let unit = screen / 480.0;
                Cs {
                    style: 4,
                    color: COLORS.get((b[10] & 7) as usize).copied().unwrap_or(Rgb::new(b[4], b[5], b[6])),
                    alpha: if b[13] & 0x40 != 0 { part(b[7]) } else { 1.0 },
                    length: b[14] as f32 / 10.0 * unit,
                    thickness: b[12] as f32 / 10.0 * unit,
                    gap: 4.0 + b[2] as i8 as f32 / 10.0,
                    dot: b[13] & 0x10 != 0,
                    t: b[13] & 0x80 != 0,
                    outline: (b[10] & 8 != 0 && b[3] > 0).then_some(black),
                }
            }
            v @ (3 | 4) => {
                let scale = screen / u16::from_le_bytes([b[14], b[15]]).max(240) as f32;
                let bits = u32::from_le_bytes([b[10], b[11], b[12], b[13]]);
                let outlined = if v == 3 { b[2] & 0x20 != 0 } else { b[13] >> 4 & 3 != 0 };
                Cs {
                    style: b[2] & 0xF,
                    color: Rgb::new(b[3], b[4], b[5]),
                    alpha: part(b[6]),
                    length: b[8] as f32 * scale,
                    thickness: (bits >> 23 & 0x1F) as f32 * scale,
                    gap: b[7] as f32 * scale,
                    dot: b[2] & 0x40 != 0,
                    t: b[2] & 0x80 != 0,
                    outline: outlined.then_some(black),
                }
            }
            _ => return Err(BROKEN.into()),
        }
    } else {
        // Today's codes (since 30 September 2026): "CS" and 44 characters.
        let b = (code.len() == 46).then(|| cs_bytes(&code[2..], 32)).flatten().ok_or(BROKEN)?;
        if b[1] != 1 {
            return Err("This CS2 code uses a newer format that Scopular can't read yet.".into());
        }
        let scale = screen / u16::from_le_bytes([b[2], b[3]]).max(240) as f32;
        Cs {
            style: b[4] & 0x1F,
            color: Rgb::new(b[5], b[6], b[7]),
            alpha: part(b[8]),
            length: b[16] as f32 * scale,
            thickness: (b[13] & 0x3F) as f32 * scale,
            gap: i16::from_le_bytes([b[14], b[15]]) as f32 * scale,
            dot: b[4] & 0x40 != 0,
            t: b[4] & 0x80 != 0,
            outline: (b[13] >> 6 != 0).then_some((Rgb::new(b[9], b[10], b[11]), part(b[12]))),
        }
    };
    let dot_only = cs.style == 6;
    if !dot_only && ![0, 2, 4, 5].contains(&cs.style) {
        return Err("CS2's circle, square and quad styles can't be imported yet. Crosses and dots can.".into());
    }
    let thickness = (cs.thickness.round() as u32).clamp(1, limits::THICKNESS);
    // An odd line sits on a centre pixel, which already takes up the first step.
    let gap = (cs.gap.round().max(0.0) as u32).saturating_sub(thickness % 2);
    let length = cs.length.round() as u32;
    let (outline, outline_opacity) = cs.outline.unwrap_or(black);
    Ok(Style {
        color: cs.color,
        opacity: cs.alpha,
        dot: Dot { enabled: cs.dot || dot_only, size: thickness, round: false, opacity: 1.0 },
        inner: Lines {
            enabled: !dot_only && length > 0,
            length,
            thickness,
            gap,
            opacity: 1.0,
            arms: Arms { top: !cs.t, ..Arms::default() },
        },
        outline: Outline { enabled: cs.outline.is_some(), thickness: 1, color: outline, opacity: outline_opacity },
        ..Style::default()
    }
    .sanitized())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pixels::PixelGrid;
    use crate::render::render;

    /// Does this style draw exactly these pixels?
    fn draws(style: &Style, grid: &PixelGrid) -> bool {
        let r = render(&Style { outline: Outline { enabled: false, ..style.outline }, ..style.clone() });
        let shift = (r.size as i32 - grid.size() as i32) / 2;
        (0..r.size as i32).all(|y| {
            (0..r.size as i32).all(|x| (r.pixel(x as u32, y as u32)[3] > 0) == grid.get(x - shift, y - shift))
        })
    }

    fn get(code: &str, h: u32) -> Style {
        parse(code, h).unwrap_or_else(|e| panic!("{code}: {e}")).style
    }

    #[test]
    fn valorant_codes() {
        // TenZ's old crosshair, cyan 1-4-2-2, plus chat formatting.
        let s = get(" `0;s;1;P;c;5;h;0;m;1;0l;4;0o;2;0a;1;0f;0;1b;0` ", 1440);
        assert_eq!(s.color, Rgb::new(0, 255, 255));
        assert!(!s.outline.enabled && !s.dot.enabled && !s.outer.enabled);
        assert_eq!((s.inner.length, s.inner.thickness, s.inner.gap, s.inner.opacity), (4, 2, 2, 1.0));
        // "0" is the game's default: every value comes from the defaults.
        let s = get("0", 1440);
        assert_eq!((s.inner.length, s.inner.gap, s.outer.length, s.outer.gap), (6, 3, 2, 10));
        assert_eq!((s.inner.opacity, s.outer.opacity, s.outline.opacity), (0.8, 0.35, 0.5));
        // Dot only, custom colour; sniper section ignored.
        let s = get("0;s;1;P;c;8;u;FF8000FF;o;1;d;1;z;3;b;1;0b;0;1b;0;S;c;6;o;1", 1440);
        assert_eq!((s.color, s.dot.size, s.inner.enabled), (Rgb::new(255, 128, 0), 3, false));
        // A leftover custom colour is ignored while a preset is picked.
        assert_eq!(get("0;P;c;7;u;64AAE6FF;1b;0", 1440).color, Rgb::new(255, 0, 0));
        // Vertical lines only.
        let s = get("0;P;h;0;0l;0;0v;4;0g;1;0o;2;1b;0", 1440);
        assert_eq!((s.custom, s.inner.length, s.inner.arms.top, s.inner.arms.left), (false, 4, true, false));
        assert!(parse("0;P;c", 1440).unwrap_err().contains("incomplete"));
        assert!(parse("0;P;0b;0;1b;0", 1440).unwrap_err().contains("nothing"));
    }

    #[test]
    fn valorant_uneven_lengths_become_a_drawing() {
        let s = get("0;P;h;0;0t;2;0l;5;0v;2;0g;1;0o;1;0a;1;1b;0", 1440);
        assert!(s.custom);
        let art = [
            ".....##.....",
            ".....##.....",
            "#####..#####",
            "#####..#####",
            ".....##.....",
            ".....##.....",
        ];
        assert!(draws(&s, &PixelGrid::from_art(24, &art)));
    }

    /// Codes and length/thickness/gap published for real players, October 2026.
    #[test]
    fn cs2_player_codes() {
        for (code, height, (l, t, g), dot, color) in [
            ("CSH2Rx7cGRU5apQ4VSnZwjsr9RyLEiOrCAaVYWYvW6dz7H", 768, (2, 2, 2), false, (0, 255, 255)),
            ("CSyyzoL6p5V6viP9XbXtuCmROKZpkeYRZPY6wiOTjxnRcU", 960, (2, 2, 1), false, (255, 250, 11)),
            ("CSyAqUtN69wWNvDFi89hfa9qHCnj5JURoPsvD99oC8V6wL", 1080, (8, 3, 3), false, (0, 255, 135)),
            ("CSCTWJSVydL9ecJ292AFNuNd7tj4qfJTDzV34iQqryCjhj", 960, (3, 1, 2), true, (0, 229, 255)),
        ] {
            let s = get(code, height);
            assert_eq!((s.inner.length, s.inner.thickness, s.inner.gap + t % 2), (l, t, g), "{code}");
            assert_eq!((s.dot.enabled, s.color), (dot, Rgb::new(color.0, color.1, color.2)), "{code}");
            assert!(!s.outline.enabled);
        }
        // Built at 768p, shown at 1536p: everything doubles.
        let s = get("CSH2Rx7cGRU5apQ4VSnZwjsr9RyLEiOrCAaVYWYvW6dz7H", 1536);
        assert_eq!((s.inner.length, s.inner.thickness, s.inner.gap), (4, 4, 4));
    }

    /// Codes made with the csgo-sharecode library.
    #[test]
    fn cs2_other_formats() {
        let s = get("CSFMVSyVrhTuF4DHJXEsXQrnaOq42k6JuAZSvdbh4YMASc", 1440);
        assert_eq!((s.inner.length, s.inner.thickness, s.inner.gap), (6, 2, 3));
        assert!(s.outline.enabled && (s.opacity - 200.0 / 255.0).abs() < 1e-6);
        let s = get("CSzPn9VQAuBNYuuqSPf6ueAHM9JJokF3JzLwS2szXiisUS", 1440); // gap -2, dot, T
        assert!(s.dot.enabled && !s.inner.arms.top && s.inner.gap == 0);
        let s = get("CSbTeZrdwHAsQw42u936L8zarSuXpV46WseLiiEqBS8Ssc", 1440); // dot only
        assert_eq!((s.inner.enabled, s.dot.enabled, s.dot.size), (false, true, 3));
        assert!(parse("CSniEiV6sUiwcMLNhY3fk22S9Tf4D2F4zcZU9OhKMwQ4Jc", 1440).unwrap_err().contains("circle"));
        let s = get("CSGO-i4MCE-oHZZY-EZd5H-Y6qeY-KxFdH", 1080); // size 2, gap -3, thickness 0.5, green
        assert_eq!((s.color, s.inner.length, s.inner.thickness, s.inner.gap), (Rgb::new(50, 250, 50), 5, 1, 0));
        let s = get("CSGO-JXOvH-vEWC7-8PGKw-BvYHi-7YkaB", 1080);
        assert_eq!((s.color, s.inner.length, s.inner.thickness, s.inner.gap), (Rgb::new(255, 0, 255), 4, 2, 2));
        assert!(s.dot.enabled && s.outline.enabled);
    }

    #[test]
    fn junk_gets_a_message_not_a_crash() {
        for t in ["hello", "CS", "CSGO-", "CSGO-aaaaa-aaaaa-aaaaa-aaaaa-aaaaa", "0;;;;", "0;P;0l;NaN;c;-9;1b;x", "SCP", "SCP1-", "日本語", "CS日本", "0;P;c;8;u;日本"] {
            if let Ok(i) = parse(t, 0) {
                assert_eq!(i.style, i.style.clone().sanitized(), "{t}");
            }
        }
        assert!(parse("CSH2Rx7cGRU5apQ4VSnZwjsr9RyLEiOrCAaVYWYvW6dz7J", 1080).is_err(), "checksum");
        assert_eq!(parse("  ", 1080), Err(String::new()));
    }
}
