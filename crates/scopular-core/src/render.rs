//! Turns a [`Style`] into pixels.
//!
//! The output is a small square image whose exact middle pixel is the aim
//! point. The overlay window is centred on that pixel, so the crosshair lands
//! pixel-perfect on the game's centre.
//!
//! Unrotated rectangles are drawn without anti-aliasing so 1–2 px lines stay
//! razor sharp. Round dots, circles and rotated shapes use anti-aliasing.

use crate::style::{Lines, Rgb, Style};
use tiny_skia::{
    Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

/// A rendered crosshair: `size` x `size` premultiplied RGBA pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rendered {
    pub size: u32,
    /// Premultiplied RGBA, row-major, `size * size * 4` bytes.
    pub rgba: Vec<u8>,
}

impl Rendered {
    /// Index of the aim pixel on both axes.
    pub fn center(&self) -> u32 {
        (self.size - 1) / 2
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.size + x) * 4) as usize;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2], self.rgba[i + 3]]
    }

    /// Premultiplied BGRA, the layout Windows layered windows expect.
    pub fn to_bgra(&self) -> Vec<u8> {
        let mut out = self.rgba.clone();
        for i in (0..out.len()).step_by(4) {
            out.swap(i, i + 2);
        }
        out
    }

    /// Flattens the crosshair onto a solid background and scales it up with
    /// nearest-neighbour so each screen pixel becomes a `zoom` x `zoom` block.
    /// Returns straight (opaque) RGBA.
    pub fn preview(&self, bg: Rgb, zoom: u32, out_size: u32) -> Vec<u8> {
        let zoom = zoom.max(1);
        let mut out = vec![0u8; (out_size * out_size * 4) as usize];
        // Centre of the output maps to the centre of the aim pixel.
        let half_out = out_size as i64 / 2;
        let c = self.center() as i64;
        let z = zoom as i64;
        for oy in 0..out_size as i64 {
            for ox in 0..out_size as i64 {
                // Which source pixel lands here (floor division so negatives work).
                let sx = c + (ox - half_out + z / 2).div_euclid(z);
                let sy = c + (oy - half_out + z / 2).div_euclid(z);
                let src = if sx >= 0 && sy >= 0 && (sx as u32) < self.size && (sy as u32) < self.size {
                    self.pixel(sx as u32, sy as u32)
                } else {
                    [0, 0, 0, 0]
                };
                let a = src[3] as u32;
                let blend = |s: u8, b: u8| (s as u32 + (b as u32 * (255 - a) + 127) / 255).min(255) as u8;
                let i = ((oy * out_size as i64 + ox) * 4) as usize;
                out[i] = blend(src[0], bg.r);
                out[i + 1] = blend(src[1], bg.g);
                out[i + 2] = blend(src[2], bg.b);
                out[i + 3] = 255;
            }
        }
        out
    }
}

/// The furthest any drawn pixel can be from the centre, before rotation.
fn extent(style: &Style) -> f32 {
    let mut r: f32 = 1.0;
    let line = |l: &Lines| (l.gap + l.length + 1) as f32 + l.thickness as f32 / 2.0;
    if style.dot.enabled {
        r = r.max(style.dot.size as f32 / 2.0 + 1.0);
    }
    if style.inner.enabled {
        r = r.max(line(&style.inner));
    }
    if style.outer.enabled {
        r = r.max(line(&style.outer));
    }
    if style.circle.enabled {
        r = r.max(style.circle.radius as f32 + style.circle.thickness as f32 / 2.0 + 1.0);
    }
    if style.outline.enabled {
        r += style.outline.thickness as f32;
    }
    r
}

/// Side length of the overlay image for this style (always odd).
pub fn canvas_size(style: &Style) -> u32 {
    let mut r = extent(style);
    if style.rotation != 0.0 {
        r *= std::f32::consts::SQRT_2;
    }
    let half = r.ceil() as u32 + 2;
    half * 2 + 1
}

struct Layers {
    fill: Pixmap,
    fill_cov: Pixmap,
    outline_cov: Pixmap,
}

fn paint(rgb: Rgb, alpha: f32, aa: bool) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(Color::from_rgba8(rgb.r, rgb.g, rgb.b, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8));
    p.anti_alias = aa;
    p
}

#[allow(clippy::too_many_arguments)]
impl Layers {
    /// Fills a rectangle on all three layers. `o` is the outline thickness (0 = none).
    fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, rgb: Rgb, alpha: f32, o: f32, t: Transform, aa: bool) {
        if let Some(r) = Rect::from_xywh(x, y, w, h) {
            self.fill.fill_rect(r, &paint(rgb, alpha, aa), t, None);
            self.fill_cov.fill_rect(r, &paint(Rgb::new(255, 255, 255), 1.0, aa), t, None);
        }
        if o > 0.0 {
            if let Some(r) = Rect::from_xywh(x - o, y - o, w + 2.0 * o, h + 2.0 * o) {
                self.outline_cov.fill_rect(r, &paint(Rgb::new(255, 255, 255), 1.0, aa), t, None);
            }
        }
    }

    fn disc(&mut self, cx: f32, cy: f32, radius: f32, rgb: Rgb, alpha: f32, o: f32, t: Transform) {
        if let Some(p) = PathBuilder::from_circle(cx, cy, radius) {
            self.fill.fill_path(&p, &paint(rgb, alpha, true), FillRule::Winding, t, None);
            self.fill_cov.fill_path(&p, &paint(Rgb::new(255, 255, 255), 1.0, true), FillRule::Winding, t, None);
        }
        if o > 0.0 {
            if let Some(p) = PathBuilder::from_circle(cx, cy, radius + o) {
                self.outline_cov.fill_path(&p, &paint(Rgb::new(255, 255, 255), 1.0, true), FillRule::Winding, t, None);
            }
        }
    }

    fn ring(&mut self, cx: f32, cy: f32, radius: f32, width: f32, rgb: Rgb, alpha: f32, o: f32, t: Transform) {
        let Some(p) = PathBuilder::from_circle(cx, cy, radius) else { return };
        let stroke = Stroke { width, ..Stroke::default() };
        self.fill.stroke_path(&p, &paint(rgb, alpha, true), &stroke, t, None);
        self.fill_cov.stroke_path(&p, &paint(Rgb::new(255, 255, 255), 1.0, true), &stroke, t, None);
        if o > 0.0 {
            let wide = Stroke { width: width + 2.0 * o, ..Stroke::default() };
            self.outline_cov.stroke_path(&p, &paint(Rgb::new(255, 255, 255), 1.0, true), &wide, t, None);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_lines(layers: &mut Layers, l: &Lines, m: f32, rgb: Rgb, alpha: f32, o: f32, t: Transform, aa: bool) {
    if !l.enabled || l.length == 0 {
        return;
    }
    let th = l.thickness as f32;
    let len = l.length as f32;
    let gap = l.gap as f32;
    // Even thickness can't be centred on one pixel; it leans right/down by half
    // a pixel, the same convention Valorant and CS2 use.
    let start = m - ((l.thickness - 1) / 2) as f32;
    if l.arms.right {
        layers.rect(m + 1.0 + gap, start, len, th, rgb, alpha, o, t, aa);
    }
    if l.arms.left {
        layers.rect(m - gap - len, start, len, th, rgb, alpha, o, t, aa);
    }
    if l.arms.bottom {
        layers.rect(start, m + 1.0 + gap, th, len, rgb, alpha, o, t, aa);
    }
    if l.arms.top {
        layers.rect(start, m - gap - len, th, len, rgb, alpha, o, t, aa);
    }
}

/// Renders the crosshair. Never fails: an empty style gives a transparent image.
pub fn render(style: &Style) -> Rendered {
    let style = style.sanitized();
    let size = canvas_size(&style);
    let new = || Pixmap::new(size, size).expect("canvas size is always > 0");
    let mut layers = Layers { fill: new(), fill_cov: new(), outline_cov: new() };

    let m = ((size - 1) / 2) as f32; // top-left corner of the aim pixel
    let c = m + 0.5; // exact centre of the aim pixel
    let rotated = style.rotation != 0.0;
    let t = if rotated { Transform::from_rotate_at(style.rotation, c, c) } else { Transform::identity() };
    let aa = rotated;
    let o = if style.outline.enabled { style.outline.thickness as f32 } else { 0.0 };
    let g = style.opacity;

    if style.circle.enabled {
        let ci = &style.circle;
        layers.ring(c, c, ci.radius as f32, ci.thickness as f32, style.color, ci.opacity * g, o, t);
    }
    draw_lines(&mut layers, &style.outer, m, style.color, style.outer.opacity * g, o, t, aa);
    draw_lines(&mut layers, &style.inner, m, style.color, style.inner.opacity * g, o, t, aa);
    if style.dot.enabled {
        let d = &style.dot;
        if d.round {
            layers.disc(c, c, d.size as f32 / 2.0, style.color, d.opacity * g, o, t);
        } else {
            let start = m - ((d.size - 1) / 2) as f32;
            layers.rect(start, start, d.size as f32, d.size as f32, style.color, d.opacity * g, o, t, aa);
        }
    }

    // Combine: fill drawn over the outline, with the outline cut away wherever
    // the fill sits so a see-through fill never shows the outline beneath it.
    let ol = style.outline;
    let ol_alpha = if style.outline.enabled { ol.opacity * g } else { 0.0 };
    let fill = layers.fill.data();
    let fill_cov = layers.fill_cov.data();
    let out_cov = layers.outline_cov.data();
    let mut rgba = vec![0u8; fill.len()];
    for i in (0..fill.len()).step_by(4) {
        let fc = fill_cov[i + 3] as f32 / 255.0;
        let oc = out_cov[i + 3] as f32 / 255.0;
        let oa = oc * (1.0 - fc) * ol_alpha;
        let fa = fill[i + 3] as f32 / 255.0;
        let under = oa * (1.0 - fa);
        let mix = |f: u8, o: u8| (f as f32 + o as f32 * under).round().min(255.0) as u8;
        rgba[i] = mix(fill[i], ol.color.r);
        rgba[i + 1] = mix(fill[i + 1], ol.color.g);
        rgba[i + 2] = mix(fill[i + 2], ol.color.b);
        rgba[i + 3] = ((fa + under) * 255.0).round().min(255.0) as u8;
    }
    Rendered { size, rgba }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::*;

    fn plain() -> Style {
        let mut s = Style::default();
        s.outline.enabled = false;
        s
    }

    #[test]
    fn canvas_is_odd_and_fits() {
        for len in [0, 1, 7, 50, 100] {
            let mut s = Style::default();
            s.inner.length = len;
            let n = canvas_size(&s);
            assert_eq!(n % 2, 1);
            assert!(n >= 3);
        }
    }

    #[test]
    fn lines_are_symmetric_and_pixel_exact() {
        let mut s = plain();
        s.inner = Lines { enabled: true, length: 5, thickness: 1, gap: 2, opacity: 1.0, arms: Arms::default() };
        let r = render(&s);
        let m = r.center();
        // Centre pixel and the gap are empty.
        for d in 0..=2 {
            assert_eq!(r.pixel(m + d, m)[3], 0, "gap right {d}");
            assert_eq!(r.pixel(m - d, m)[3], 0, "gap left {d}");
        }
        // Arms start right after the gap and are exactly 5 px long.
        for d in 3..=7 {
            assert_eq!(r.pixel(m + d, m), [0, 255, 0, 255]);
            assert_eq!(r.pixel(m - d, m), [0, 255, 0, 255]);
            assert_eq!(r.pixel(m, m + d), [0, 255, 0, 255]);
            assert_eq!(r.pixel(m, m - d), [0, 255, 0, 255]);
        }
        assert_eq!(r.pixel(m + 8, m)[3], 0);
        // 1 px thick: the rows above and below are empty.
        assert_eq!(r.pixel(m + 4, m + 1)[3], 0);
        assert_eq!(r.pixel(m + 4, m - 1)[3], 0);
    }

    #[test]
    fn t_style_drops_top_arm() {
        let mut s = plain();
        s.inner.arms.top = false;
        let r = render(&s);
        let m = r.center();
        let d = s.inner.gap + 1;
        assert_eq!(r.pixel(m, m - d)[3], 0);
        assert!(r.pixel(m, m + d)[3] > 0);
    }

    #[test]
    fn dot_sits_on_centre() {
        let mut s = plain();
        s.inner.enabled = false;
        s.dot = Dot { enabled: true, size: 1, round: false, opacity: 1.0 };
        let r = render(&s);
        let m = r.center();
        assert_eq!(r.pixel(m, m), [0, 255, 0, 255]);
        assert_eq!(r.pixel(m + 1, m)[3], 0);
        assert_eq!(r.pixel(m, m - 1)[3], 0);
    }

    #[test]
    fn outline_surrounds_but_never_covers_fill() {
        let mut s = Style::default();
        s.outline = Outline { enabled: true, thickness: 1, color: Rgb::new(0, 0, 0), opacity: 1.0 };
        s.inner = Lines { enabled: true, length: 4, thickness: 1, gap: 2, opacity: 0.5, arms: Arms::default() };
        let r = render(&s);
        let m = r.center();
        // Half-transparent fill: premultiplied green ~128, no black mixed in.
        let p = r.pixel(m + 4, m);
        assert!((p[1] as i32 - 128).abs() <= 1 && (p[3] as i32 - 128).abs() <= 1, "{p:?}");
        // Pixel just above the arm is solid black outline.
        assert_eq!(r.pixel(m + 4, m - 1), [0, 0, 0, 255]);
    }

    #[test]
    fn opacity_scales_alpha() {
        let mut s = plain();
        s.opacity = 0.5;
        let r = render(&s);
        let m = r.center();
        let a = r.pixel(m + s.inner.gap + 1, m)[3];
        assert!((a as i32 - 128).abs() <= 1, "{a}");
    }

    #[test]
    fn empty_style_is_transparent() {
        let mut s = plain();
        s.inner.enabled = false;
        assert!(s.is_empty());
        let r = render(&s);
        assert!(r.rgba.iter().all(|&b| b == 0));
    }

    #[test]
    fn rotated_style_fits_canvas() {
        let mut s = Style::default();
        s.inner.length = 100;
        s.inner.gap = 100;
        s.rotation = 45.0;
        let r = render(&s);
        // Nothing should touch the outer border (it would mean clipping).
        let n = r.size;
        for i in 0..n {
            for (x, y) in [(i, 0), (i, n - 1), (0, i), (n - 1, i)] {
                assert_eq!(r.pixel(x, y)[3], 0, "edge pixel ({x},{y}) drawn");
            }
        }
    }

    #[test]
    fn preview_zoom_keeps_centre() {
        let mut s = plain();
        s.inner.enabled = false;
        s.dot = Dot { enabled: true, size: 1, round: false, opacity: 1.0 };
        let r = render(&s);
        let out = r.preview(Rgb::new(0, 0, 0), 4, 64);
        let px = |x: u32, y: u32| {
            let i = ((y * 64 + x) * 4) as usize;
            [out[i], out[i + 1], out[i + 2]]
        };
        assert_eq!(px(32, 32), [0, 255, 0]);
        assert_eq!(px(31, 31), [0, 255, 0]);
        assert_eq!(px(26, 32), [0, 0, 0]);
    }
}
