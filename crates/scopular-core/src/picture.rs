//! Crosshairs made from the user's own PNG.
//!
//! The picture's middle is the aim point. It is kept inside the settings file
//! (as a PNG in base64), so moving or deleting the original changes nothing.

use crate::base64;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Longest side on screen, and the most that is stored.
pub const MAX_SIDE: u32 = 256;
pub const MIN_SIDE: u32 = 4;
/// Bigger files are refused before they are read.
pub const MAX_FILE: u64 = 20 * 1024 * 1024;
const MAX_SOURCE_SIDE: u32 = 4096;
/// Up to this size a picture is probably pixel art, so it stays sharp when enlarged.
const PIXEL_ART: u32 = 64;
/// Larger pictures start at this size instead of filling the screen's middle.
const START_SIDE: u32 = 64;
/// Fainter than this counts as see-through when trimming empty edges.
const FAINT: u8 = 3;

struct Pixels {
    width: u32,
    height: u32,
    /// Not premultiplied, 4 bytes per pixel.
    rgba: Vec<u8>,
    /// The same picture as it is saved.
    png: Vec<u8>,
}

/// A decoded picture. Cheap to copy around: the pixels are shared.
#[derive(Clone)]
pub struct Bitmap(Arc<Pixels>);

impl PartialEq for Bitmap {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0.png == other.0.png
    }
}

impl std::fmt::Debug for Bitmap {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Bitmap({}x{})", self.0.width, self.0.height)
    }
}

/// How a style shows its picture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Picture {
    /// Show the picture instead of the shape or drawing.
    pub on: bool,
    /// Longest side in screen pixels.
    pub size: u32,
    /// Keep hard pixel edges when enlarging.
    pub sharp: bool,
    /// Draw it all in the crosshair's colour.
    pub recolor: bool,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "damaged_is_none")]
    pub image: Option<Bitmap>,
}

impl Default for Picture {
    fn default() -> Self {
        Self { on: false, size: START_SIDE, sharp: false, recolor: false, image: None }
    }
}

impl Picture {
    pub fn is_none(&self) -> bool {
        self.image.is_none()
    }

    /// A picture at a sensible starting size.
    pub fn new(image: Bitmap) -> Self {
        let side = image.longest();
        let size = if side <= 2 * START_SIDE { side.max(MIN_SIDE) } else { START_SIDE };
        Self { on: true, size, sharp: side <= PIXEL_ART, recolor: false, image: Some(image) }
    }

    /// Width and height on screen. Both odd or both even, so one centre fits
    /// both, except at the picture's own size, where no pixel is touched.
    pub(crate) fn shown_size(&self) -> (u32, u32) {
        let Some(b) = &self.image else { return (0, 0) };
        let (w, h) = (b.0.width, b.0.height);
        if self.size == b.longest() {
            return (w, h);
        }
        let fit = |side: u32| {
            let exact = side as f32 * self.size as f32 / b.longest() as f32;
            let odd = (self.size % 2) as f32;
            ((((exact - odd) / 2.0).round() * 2.0 + odd).max(2.0 - odd) as u32).min(self.size)
        };
        (fit(w), fit(h))
    }

    /// The picture at its size on screen, premultiplied, 0 to 1.
    pub(crate) fn scaled(&self) -> Vec<[f32; 4]> {
        let Some(b) = &self.image else { return Vec::new() };
        let (w, h) = self.shown_size();
        resample(&b.0, w, h, self.sharp)
    }
}

/// A damaged picture must not take the rest of the settings down with it.
fn damaged_is_none<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Bitmap>, D::Error> {
    let text = Option::<String>::deserialize(d)?;
    Ok(text.and_then(|t| base64::decode(&t)).and_then(|png| Bitmap::stored(png).ok()))
}

impl Serialize for Bitmap {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&base64::encode(&self.0.png))
    }
}

type Rgba = (u32, u32, Vec<u8>);

fn read_png(bytes: &[u8]) -> Result<Rgba, String> {
    const BROKEN: &str = "That PNG is damaged and can't be opened.";
    if let Some(kind) = other_format(bytes) {
        return Err(format!("That's a {kind}, not a PNG. Save it as a PNG with a see-through background."));
    }
    if !bytes.starts_with(b"\x89PNG") {
        return Err("That file isn't a PNG picture.".into());
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    decoder.set_limits(png::Limits { bytes: 128 * 1024 * 1024 });
    let mut reader = decoder.read_info().map_err(|_| BROKEN)?;
    let (w, h) = reader.info().size();
    if w == 0 || h == 0 || w > MAX_SOURCE_SIDE || h > MAX_SOURCE_SIDE {
        return Err(format!("That picture is too big ({w} x {h}). The most is {MAX_SOURCE_SIDE} x {MAX_SOURCE_SIDE}."));
    }
    let mut buf = vec![0; reader.output_buffer_size().ok_or(BROKEN)?];
    let frame = reader.next_frame(&mut buf).map_err(|_| BROKEN)?;
    buf.truncate(frame.buffer_size());
    let rgba: Vec<u8> = match frame.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::GrayscaleAlpha => buf.as_chunks::<2>().0.iter().flat_map(|&[v, a]| [v, v, v, a]).collect(),
        png::ColorType::Rgb => buf.as_chunks::<3>().0.iter().flat_map(|&[r, g, b]| [r, g, b, 255]).collect(),
        _ => return Err(BROKEN.into()),
    };
    if rgba.len() != (w * h * 4) as usize {
        return Err(BROKEN.into());
    }
    Ok((w, h, rgba))
}

/// Pictures people are likely to try that aren't PNGs, whatever they're named.
fn other_format(b: &[u8]) -> Option<&'static str> {
    let head = |p: &[u8]| b.starts_with(p);
    if head(b"\xFF\xD8\xFF") {
        Some("JPG")
    } else if head(b"GIF8") {
        Some("GIF")
    } else if head(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        Some("WebP picture")
    } else if head(b"BM") {
        Some("BMP")
    } else if head(b"<svg") || head(b"<?xml") {
        Some("SVG")
    } else {
        None
    }
}

/// The smaller of two ways to pack it: crosshairs are mostly flat colour, which
/// usually packs best unfiltered.
fn write_png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let [a, b] = [png::Filter::NoFilter, png::Filter::Adaptive].map(|f| pack_png(w, h, rgba, f));
    if a.len() <= b.len() { a } else { b }
}

fn pack_png(w: u32, h: u32, rgba: &[u8], filter: png::Filter) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.set_compression(png::Compression::High);
    e.set_filter(filter);
    let mut writer = e.write_header().expect("writing to memory");
    writer.write_image_data(rgba).expect("writing to memory");
    writer.finish().expect("writing to memory");
    out
}

/// Takes the same number of empty columns off the left and right, and rows off
/// the top and bottom, so the picture's middle stays where it was.
fn trim((w, h, rgba): Rgba) -> Option<Rgba> {
    let seen = |x: u32, y: u32| rgba[((y * w + x) * 4 + 3) as usize] >= FAINT;
    let (mut mx, mut my) = (w, h);
    for y in 0..h {
        for x in 0..w {
            if seen(x, y) {
                mx = mx.min(x).min(w - 1 - x);
                my = my.min(y).min(h - 1 - y);
            }
        }
    }
    if mx == w {
        return None; // nothing to see
    }
    let (nw, nh) = (w - 2 * mx, h - 2 * my);
    let row = |y: u32| {
        let start = (((y + my) * w + mx) * 4) as usize;
        &rgba[start..start + (nw * 4) as usize]
    };
    Some((nw, nh, (0..nh).flat_map(row).copied().collect()))
}

/// For each output pixel, which input pixels it is made of and how much of each.
fn weights(from: u32, to: u32, sharp: bool) -> Vec<Vec<(usize, f32)>> {
    let step = from as f32 / to as f32;
    let last = from as i32 - 1;
    (0..to)
        .map(|o| {
            let middle = (o as f32 + 0.5) * step;
            if to < from {
                // Shrinking: average everything the output pixel covers.
                let (a, b) = (o as f32 * step, (o + 1) as f32 * step);
                (a.floor() as i32..b.ceil() as i32)
                    .filter_map(|i| {
                        let part = (b.min(i as f32 + 1.0) - a.max(i as f32)) / step;
                        (part > 1e-4 && i <= last).then_some((i as usize, part))
                    })
                    .collect()
            } else if sharp || to == from {
                vec![((middle as i32).min(last) as usize, 1.0)]
            } else {
                let i = (middle - 0.5).floor();
                let t = middle - 0.5 - i;
                let at = |i: i32| i.clamp(0, last) as usize;
                vec![(at(i as i32), 1.0 - t), (at(i as i32 + 1), t)]
            }
        })
        .collect()
}

/// Scales to `w` x `h`; the result is premultiplied, so see-through pixels
/// don't leave dark or light fringes.
fn resample(p: &Pixels, w: u32, h: u32, sharp: bool) -> Vec<[f32; 4]> {
    let (cols, rows) = (weights(p.width, w, sharp), weights(p.height, h, sharp));
    let source: Vec<[f32; 4]> = p
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[r, g, b, a]| {
            let a = a as f32 / 255.0;
            [r as f32 / 255.0 * a, g as f32 / 255.0 * a, b as f32 / 255.0 * a, a]
        })
        .collect();
    let mix = |parts: &[(usize, f32)], get: &dyn Fn(usize) -> [f32; 4]| {
        parts.iter().fold([0.0; 4], |mut sum, &(i, part)| {
            sum.iter_mut().zip(get(i)).for_each(|(s, v)| *s += v * part);
            sum
        })
    };
    let across: Vec<[f32; 4]> = (0..p.height as usize)
        .flat_map(|y| cols.iter().map(move |c| (y, c)))
        .map(|(y, c)| mix(c, &|x| source[y * p.width as usize + x]))
        .collect();
    rows.iter()
        .flat_map(|r| (0..w as usize).map(move |x| (x, r)))
        .map(|(x, r)| mix(r, &|y| across[y * w as usize + x]))
        .collect()
}

impl Bitmap {
    fn from_pixels((width, height, rgba): Rgba) -> Self {
        let png = write_png(width, height, &rgba);
        Bitmap(Arc::new(Pixels { width, height, rgba, png }))
    }

    /// Reads a picture the user picked: trims empty edges and shrinks it to
    /// what can be shown. The error is a message for the user.
    pub fn open(bytes: &[u8]) -> Result<Self, String> {
        let trimmed = trim(read_png(bytes)?).ok_or("That picture is completely see-through.")?;
        let full = Self::from_pixels(trimmed);
        Ok(if full.longest() > MAX_SIDE { full.shrunk(MAX_SIDE) } else { full })
    }

    /// Reads a picture Scopular saved or shared itself.
    pub(crate) fn stored(png: Vec<u8>) -> Result<Self, String> {
        let (width, height, rgba) = read_png(&png)?;
        if width.max(height) > MAX_SIDE {
            return Self::open(&png);
        }
        Ok(Bitmap(Arc::new(Pixels { width, height, rgba, png })))
    }

    pub fn longest(&self) -> u32 {
        self.0.width.max(self.0.height)
    }

    pub(crate) fn png(&self) -> &[u8] {
        &self.0.png
    }

    /// A smaller copy with `side` as the longest side.
    pub(crate) fn shrunk(&self, side: u32) -> Self {
        let p = Picture { on: true, size: side, sharp: false, recolor: false, image: Some(self.clone()) };
        let (w, h) = p.shown_size();
        let to8 = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
        let rgba = p
            .scaled()
            .into_iter()
            .flat_map(|[r, g, b, a]| {
                let un = |v: f32| if a > 0.0 { to8(v / a) } else { 0 };
                [un(r), un(g), un(b), to8(a)]
            })
            .collect();
        Self::from_pixels((w, h, rgba))
    }

    /// A copy with only 16 steps per colour channel. Looks almost the same and
    /// packs about twice as small.
    pub(crate) fn rounded(&self) -> Self {
        let mut rgba = self.0.rgba.clone();
        for p in rgba.as_chunks_mut::<4>().0 {
            *p = p.map(|v| ((v as u16 + 8) / 17 * 17) as u8);
            if p[3] == 0 {
                *p = [0; 4];
            }
        }
        Self::from_pixels((self.0.width, self.0.height, rgba))
    }

    /// True when nothing is see-through, so it would cover what you aim at.
    pub fn is_solid(&self) -> bool {
        self.0.rgba.as_chunks::<4>().0.iter().all(|p| p[3] > 250)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A PNG file made of text rows: `#` red, `o` half see-through white, else empty.
    pub(crate) fn png_of(art: &[&str]) -> Vec<u8> {
        let rgba: Vec<u8> = art
            .iter()
            .flat_map(|r| r.bytes())
            .flat_map(|c| match c {
                b'#' => [255, 0, 0, 255],
                b'o' => [255, 255, 255, 128],
                _ => [0, 0, 0, 0],
            })
            .collect();
        write_png(art[0].len() as u32, art.len() as u32, &rgba)
    }

    fn size(b: &Bitmap) -> (u32, u32) {
        (b.0.width, b.0.height)
    }

    #[test]
    fn trimming_keeps_the_middle() {
        // One pixel right of the middle: the trim must stay lopsided.
        let b = Bitmap::open(&png_of(&["........", "........", ".....#..", "........", "........"])).unwrap();
        assert_eq!(size(&b), (4, 1));
        assert_eq!(&b.0.rgba[12..], [255, 0, 0, 255], "still off to the right");
        let b = Bitmap::open(&png_of(&["......", "..##..", "..##..", "......"])).unwrap();
        assert_eq!(size(&b), (2, 2));
    }

    #[test]
    fn big_pictures_are_shrunk_but_keep_their_proportions() {
        let rgba = [10, 200, 30, 255].repeat(1000 * 500);
        let b = Bitmap::open(&write_png(1000, 500, &rgba)).unwrap();
        assert_eq!(size(&b), (256, 128));
        assert!(b.0.rgba.as_chunks::<4>().0.iter().all(|p| *p == [10, 200, 30, 255]), "colour unchanged");
        assert!(b.is_solid());
        assert_eq!(Picture::new(b).size, START_SIDE);
    }

    #[test]
    fn every_kind_of_png_opens() {
        use png::{BitDepth::*, ColorType::*};
        let cases: [(png::ColorType, png::BitDepth, Vec<u8>); 6] = [
            (Rgba, Eight, vec![255, 0, 0, 255]),
            (Rgb, Eight, vec![255, 0, 0]),
            (Grayscale, Eight, vec![200]),
            (GrayscaleAlpha, Eight, vec![200, 255]),
            (Rgba, Sixteen, vec![255, 255, 0, 0, 0, 0, 255, 255]),
            (Indexed, One, vec![0]),
        ];
        for (color, depth, data) in cases {
            let mut file = Vec::new();
            let mut e = png::Encoder::new(&mut file, 1, 1);
            e.set_color(color);
            e.set_depth(depth);
            if color == Indexed {
                e.set_palette(vec![255, 0, 0, 0, 255, 0]);
            }
            e.write_header().unwrap().write_image_data(&data).unwrap();
            let b = Bitmap::open(&file).unwrap_or_else(|m| panic!("{color:?} {depth:?}: {m}"));
            let gray = matches!(color, Grayscale | GrayscaleAlpha);
            assert_eq!(b.0.rgba, if gray { [200, 200, 200, 255] } else { [255, 0, 0, 255] }, "{color:?} {depth:?}");
        }
    }

    #[test]
    fn bad_files_get_a_clear_message() {
        let msg = |b: &[u8]| Bitmap::open(b).unwrap_err();
        assert!(msg(b"\xFF\xD8\xFF\xE0 jpeg").contains("JPG"));
        assert!(msg(b"RIFF1234WEBPVP8 ").contains("WebP"));
        assert!(msg(b"hello").contains("isn't a PNG"));
        assert!(msg(b"").contains("isn't a PNG"));
        assert!(msg(&png_of(&["...", "..."])).contains("see-through"));
        let good = png_of(&["##o", "o##"]);
        for cut in [9, 20, 40, good.len() / 2] {
            assert!(msg(&good[..cut]).contains("damaged"), "cut at {cut}");
        }
        // Claims to be enormous: refused without setting the memory aside.
        let mut huge = good.clone();
        huge[16..24].copy_from_slice(&[0x7F, 0xFF, 0xFF, 0xFF, 0x7F, 0xFF, 0xFF, 0xFF]);
        assert!(Bitmap::open(&huge).is_err());
    }

    #[test]
    fn random_damage_never_crashes() {
        let good = png_of(&["##o#", "o##.", "#..#"]);
        for i in 0..good.len() {
            for v in [0, 1, 0x7F, 0xFF] {
                let mut bad = good.clone();
                bad[i] = v;
                let _ = Bitmap::open(&bad);
            }
        }
    }

    #[test]
    fn scaling_is_even_on_both_sides() {
        let b = Bitmap::open(&png_of(&["#.##.#", ".####.", "##oo##", "##oo##", ".####.", "#.##.#"])).unwrap();
        for size in MIN_SIDE..=80 {
            for sharp in [false, true] {
                let p = Picture { size, sharp, ..Picture::new(b.clone()) };
                let (w, h) = p.shown_size();
                assert_eq!((w, h), (size, size));
                let px = p.scaled();
                if sharp && size > 6 && size % 2 == 1 {
                    continue; // an odd size can't split 6 hard columns evenly
                }
                for y in 0..h {
                    for x in 0..w {
                        let (a, m) = (px[(y * w + x) as usize], px[(y * w + w - 1 - x) as usize]);
                        assert!((0..4).all(|k| (a[k] - m[k]).abs() < 0.004), "{size} sharp={sharp} at {x},{y}");
                    }
                }
            }
        }
    }

    #[test]
    fn both_sides_share_a_centre_when_scaled() {
        let b = Bitmap::open(&png_of(&["#######", "#######", "#######"])).unwrap(); // 7 x 3
        for size in MIN_SIDE..=MAX_SIDE {
            let (w, h) = Picture { size, ..Picture::new(b.clone()) }.shown_size();
            assert_eq!(w, size);
            assert_eq!(w % 2, h % 2, "{w} x {h}");
            assert!(h >= 1 && (h as f32 - size as f32 * 3.0 / 7.0).abs() <= 1.01);
        }
    }

    #[test]
    fn rounding_barely_changes_a_picture() {
        let rgba: Vec<u8> = (0..=255u8).flat_map(|v| [v, 255 - v, 128, v]).collect();
        let b = Bitmap::from_pixels((16, 16, rgba));
        let r = b.rounded();
        for (a, b) in b.0.rgba.as_chunks::<4>().0.iter().zip(r.0.rgba.as_chunks::<4>().0) {
            assert!(b[3] == 0 || (0..4).all(|k| a[k].abs_diff(b[k]) <= 8), "{a:?} {b:?}");
        }
    }

    #[test]
    fn saved_and_loaded_unchanged() {
        let p = Picture { size: 40, recolor: true, ..Picture::new(Bitmap::open(&png_of(&["#o#", "o#o"])).unwrap()) };
        let json = serde_json::to_string(&p).unwrap();
        let back: Picture = serde_json::from_str(&json).unwrap();
        assert_eq!(back, p);
        assert_eq!(back.image.unwrap().0.rgba, p.image.unwrap().0.rgba);
        // A damaged picture is dropped; the rest survives.
        let p: Picture = serde_json::from_str(r#"{"on":true,"size":40,"image":"AAAA"}"#).unwrap();
        assert!(p.image.is_none() && p.size == 40);
        let p: Picture = serde_json::from_str(r#"{"image":null}"#).unwrap();
        assert!(p.image.is_none());
    }
}
