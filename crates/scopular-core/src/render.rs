//! Turns a [`Style`] into pixels.
//!
//! Pixel-perfect symmetry needs the centre in the right place: an odd-width
//! line (1, 3, 5 px) can sit exactly on a centre *pixel*, but an even-width
//! line (2, 4 px) can only be symmetric around a pixel *corner*. So every
//! crosshair picks its centring from its main part's thickness:
//!
//! - odd  → the image has an odd size and the aim point is the middle pixel;
//! - even → the image has an even size and the aim point is the middle corner.
//!
//! The overlay window is then placed so that aim point lands on the screen's
//! centre. Unrotated shapes are drawn without anti-aliasing so lines stay razor
//! sharp; round dots, circles and rotated shapes use anti-aliasing.

use crate::pixels::{PixelGrid, DEFAULT_GRID, MAX_GRID};
use crate::style::{Lines, Mode, Rgb, Style};

/// A rendered crosshair: `size` x `size` premultiplied RGBA pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rendered {
    pub size: u32,
    /// Premultiplied RGBA, row-major, `size * size * 4` bytes.
    pub rgba: Vec<u8>,
    /// True when the aim point is a pixel corner (even-width crosshair).
    pub corner: bool,
}

impl Rendered {
    /// Index of the middle pixel (for corner-centred images, the pixel just
    /// right of / below the aim corner).
    pub fn center(&self) -> u32 {
        self.size / 2
    }

    /// The aim point in image coordinates (x.5 = middle of a pixel, x.0 = a corner).
    pub fn aim(&self) -> f32 {
        self.size as f32 / 2.0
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
    /// nearest-neighbour so each screen pixel becomes a `zoom` x `zoom` block,
    /// with the aim point exactly in the middle of the output. Returns opaque RGBA.
    pub fn preview(&self, bg: Rgb, zoom: u32, out_size: u32) -> Vec<u8> {
        let mut out = self.zoomed(zoom, out_size);
        for p in out.as_chunks_mut::<4>().0 {
            let clear = 255 - p[3] as u32;
            for (c, b) in p.iter_mut().zip([bg.r, bg.g, bg.b, 255]) {
                *c = (*c as u32 + (b as u32 * clear + 127) / 255).min(255) as u8;
            }
        }
        out
    }

    /// The same without a background: premultiplied RGBA.
    pub fn zoomed(&self, zoom: u32, out_size: u32) -> Vec<u8> {
        let z = zoom.max(1) as f32;
        let half_out = out_size as f32 / 2.0;
        let aim = self.aim();
        let mut out = vec![0u8; (out_size * out_size * 4) as usize];
        let src_index = |o: u32| ((o as f32 + 0.5 - half_out) / z + aim).floor() as i64;
        for oy in 0..out_size {
            let sy = src_index(oy);
            for ox in 0..out_size {
                let sx = src_index(ox);
                if sx >= 0 && sy >= 0 && (sx as u32) < self.size && (sy as u32) < self.size {
                    let i = ((oy * out_size + ox) * 4) as usize;
                    out[i..i + 4].copy_from_slice(&self.pixel(sx as u32, sy as u32));
                }
            }
        }
        out
    }
}

/// Should this crosshair be centred on a pixel corner? On an even-width screen
/// (1920, 2560…) the corner between the four middle pixels is the true centre,
/// and that's where games draw their own crosshair. Lines with an odd
/// thickness can't be centred there without blurring, so those use the middle
/// pixel instead. Decided by inner lines, else outer lines, else the dot.
pub fn corner_centered(style: &Style) -> bool {
    match style.mode() {
        Mode::Pixels => return style.pixels.size().is_multiple_of(2),
        Mode::Picture => return picture_side(style).is_multiple_of(2),
        Mode::Shape => {}
    }
    let on = |l: &Lines| l.enabled && l.length > 0 && (l.arms.top || l.arms.bottom || l.arms.left || l.arms.right);
    if on(&style.inner) {
        style.inner.thickness.is_multiple_of(2)
    } else if on(&style.outer) {
        style.outer.thickness.is_multiple_of(2)
    } else if style.dot.enabled {
        // Round dots are anti-aliased, so they can sit on the corner at any size.
        style.dot.round || style.dot.size.is_multiple_of(2)
    } else {
        // Circle only: also free to use the corner, the screen's true centre.
        true
    }
}

/// True when some part has the other odd/even thickness than the main part,
/// so it can't be perfectly centred (the designer shows a tip).
pub fn mixed_parity(style: &Style) -> bool {
    if style.mode() != Mode::Shape {
        return false;
    }
    let corner = corner_centered(style);
    let odd_even = |w: u32| w.is_multiple_of(2) != corner;
    let on = |l: &Lines| l.enabled && l.length > 0;
    (on(&style.inner) && odd_even(style.inner.thickness))
        || (on(&style.outer) && odd_even(style.outer.thickness))
        || (style.dot.enabled && !style.dot.round && odd_even(style.dot.size))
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

/// Longest side of the picture on screen.
fn picture_side(style: &Style) -> u32 {
    let (w, h) = style.picture.shown_size();
    w.max(h)
}

/// Side length of the overlay image: odd for pixel-centred crosshairs, even
/// for corner-centred ones.
pub fn canvas_size(style: &Style) -> u32 {
    let o = if style.outline.enabled { style.outline.thickness } else { 0 };
    match style.mode() {
        Mode::Pixels => return style.pixels.size() + 2 * (o + 1),
        Mode::Picture => return picture_side(style) + 2 * (o + 1),
        Mode::Shape => {}
    }
    let mut r = extent(style);
    if style.rotation != 0.0 {
        r *= std::f32::consts::SQRT_2;
    }
    let half = r.ceil() as u32 + 2;
    if corner_centered(style) { half * 2 } else { half * 2 + 1 }
}

/// One shape to draw. Rectangles are in image coordinates (before rotation);
/// discs and rings are always centred on the aim point.
#[derive(Clone, Copy)]
enum Shape {
    Rect { x: f32, y: f32, w: f32, h: f32 },
    Disc { r: f32 },
    Ring { r: f32, w: f32 },
}

/// A tiny rasterizer whose anti-aliasing is mirror-symmetric by construction:
/// coverage comes from exact area (axis-aligned rectangles) or from an 8x8
/// grid of samples placed symmetrically in each pixel. That's what makes a
/// round dot or a rotated X look identical on every side.
struct Raster {
    n: u32,
    c: f32,
    /// cos/sin of the rotation, if any.
    rot: Option<(f32, f32)>,
}

const SS: u32 = 8;

impl Raster {
    fn expand(shape: Shape, o: f32) -> Shape {
        match shape {
            Shape::Rect { x, y, w, h } => Shape::Rect { x: x - o, y: y - o, w: w + 2.0 * o, h: h + 2.0 * o },
            Shape::Disc { r } => Shape::Disc { r: r + o },
            Shape::Ring { r, w } => Shape::Ring { r, w: w + 2.0 * o },
        }
    }

    /// Is the (already un-rotated) point inside the shape?
    fn inside(&self, shape: Shape, x: f32, y: f32) -> bool {
        match shape {
            Shape::Rect { x: rx, y: ry, w, h } => x >= rx && x < rx + w && y >= ry && y < ry + h,
            Shape::Disc { r } => {
                let (dx, dy) = (x - self.c, y - self.c);
                dx * dx + dy * dy <= r * r
            }
            Shape::Ring { r, w } => {
                let (dx, dy) = (x - self.c, y - self.c);
                let d2 = dx * dx + dy * dy;
                let (lo, hi) = ((r - w / 2.0).max(0.0), r + w / 2.0);
                d2 >= lo * lo && d2 <= hi * hi
            }
        }
    }

    /// Pixel bounds (inclusive start, exclusive end) the shape can touch.
    fn bounds(&self, shape: Shape) -> (u32, u32, u32, u32) {
        let (x0, y0, x1, y1) = match (shape, self.rot) {
            (Shape::Rect { x, y, w, h }, None) => (x, y, x + w, y + h),
            (Shape::Rect { x, y, w, h }, Some(_)) => {
                // Any rotation about c stays within the circle through the far corner.
                let far = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)]
                    .iter()
                    .map(|(px, py)| ((px - self.c).powi(2) + (py - self.c).powi(2)).sqrt())
                    .fold(0.0f32, f32::max);
                (self.c - far, self.c - far, self.c + far, self.c + far)
            }
            (Shape::Disc { r }, _) => (self.c - r, self.c - r, self.c + r, self.c + r),
            (Shape::Ring { r, w }, _) => {
                let e = r + w / 2.0;
                (self.c - e, self.c - e, self.c + e, self.c + e)
            }
        };
        let clamp = |v: f32| v.max(0.0).min(self.n as f32);
        (
            clamp(x0.floor() - 1.0) as u32,
            clamp(y0.floor() - 1.0) as u32,
            clamp(x1.ceil() + 1.0) as u32,
            clamp(y1.ceil() + 1.0) as u32,
        )
    }

    /// Fraction of pixel (px, py) covered by the shape, 0..=1.
    fn coverage(&self, shape: Shape, px: u32, py: u32) -> f32 {
        let (fx, fy) = (px as f32, py as f32);
        match (shape, self.rot) {
            // Exact overlap area: crisp edges for whole-pixel rectangles.
            (Shape::Rect { x, y, w, h }, None) => {
                let ox = ((x + w).min(fx + 1.0) - x.max(fx)).max(0.0);
                let oy = ((y + h).min(fy + 1.0) - y.max(fy)).max(0.0);
                ox * oy
            }
            _ => {
                // Quick answer far from any edge (distance of pixel centre).
                if let Shape::Disc { .. } | Shape::Ring { .. } = shape {
                    let (dx, dy) = (fx + 0.5 - self.c, fy + 0.5 - self.c);
                    let d = (dx * dx + dy * dy).sqrt();
                    let edges: &[f32] = &match shape {
                        Shape::Disc { r } => [r, r],
                        Shape::Ring { r, w } => [(r - w / 2.0).max(0.0), r + w / 2.0],
                        _ => unreachable!(),
                    };
                    if edges.iter().all(|e| (d - e).abs() > 0.75) {
                        return if self.inside(shape, fx + 0.5, fy + 0.5) { 1.0 } else { 0.0 };
                    }
                }
                // Same shortcut for rotated rectangles, measured in the rectangle's own frame.
                if let (Shape::Rect { x, y, w, h }, Some((cos, sin))) = (shape, self.rot) {
                    let (dx, dy) = (fx + 0.5 - self.c, fy + 0.5 - self.c);
                    let (qx, qy) = (self.c + dx * cos + dy * sin, self.c - dx * sin + dy * cos);
                    let ex = (x - qx).max(qx - (x + w));
                    let ey = (y - qy).max(qy - (y + h));
                    if ex.max(ey) > 0.75 {
                        return 0.0;
                    }
                    if ex < -0.75 && ey < -0.75 {
                        return 1.0;
                    }
                }
                let mut hits = 0u32;
                for j in 0..SS {
                    for i in 0..SS {
                        let sx = fx + (i as f32 + 0.5) / SS as f32;
                        let sy = fy + (j as f32 + 0.5) / SS as f32;
                        let (qx, qy) = match self.rot {
                            // Rotate the sample backwards instead of the shape forwards.
                            Some((cos, sin)) => {
                                let (dx, dy) = (sx - self.c, sy - self.c);
                                (self.c + dx * cos + dy * sin, self.c - dx * sin + dy * cos)
                            }
                            None => (sx, sy),
                        };
                        if self.inside(shape, qx, qy) {
                            hits += 1;
                        }
                    }
                }
                hits as f32 / (SS * SS) as f32
            }
        }
    }
}

/// The three layers being drawn: the coloured fill (premultiplied RGBA),
/// where the fill is, and where the outline is.
struct Layers {
    raster: Raster,
    fill: Vec<[f32; 4]>,
    fill_cov: Vec<f32>,
    outline_cov: Vec<f32>,
}

impl Layers {
    fn new(raster: Raster) -> Self {
        let len = (raster.n * raster.n) as usize;
        Layers { raster, fill: vec![[0.0; 4]; len], fill_cov: vec![0.0; len], outline_cov: vec![0.0; len] }
    }

    /// Draws one shape in `rgb` at `alpha`, plus its outline coverage of width `o`.
    fn add(&mut self, shape: Shape, rgb: Rgb, alpha: f32, o: f32) {
        let n = self.raster.n;
        let (x0, y0, x1, y1) = self.raster.bounds(shape);
        let col = [rgb.r as f32 / 255.0, rgb.g as f32 / 255.0, rgb.b as f32 / 255.0];
        for py in y0..y1 {
            for px in x0..x1 {
                let cov = self.raster.coverage(shape, px, py);
                if cov <= 0.0 {
                    continue;
                }
                let i = (py * n + px) as usize;
                let a = (alpha * cov).clamp(0.0, 1.0);
                let f = &mut self.fill[i];
                let keep = 1.0 - a;
                *f = [col[0] * a + f[0] * keep, col[1] * a + f[1] * keep, col[2] * a + f[2] * keep, a + f[3] * keep];
                self.fill_cov[i] = cov + self.fill_cov[i] * (1.0 - cov);
            }
        }
        if o > 0.0 {
            let wide = Raster::expand(shape, o);
            let (x0, y0, x1, y1) = self.raster.bounds(wide);
            for py in y0..y1 {
                for px in x0..x1 {
                    let cov = self.raster.coverage(wide, px, py);
                    let i = (py * n + px) as usize;
                    self.outline_cov[i] = cov + self.outline_cov[i] * (1.0 - cov);
                }
            }
        }
    }

    /// Draws the user's picture around the aim point, plus its outline.
    fn add_picture(&mut self, style: &Style, o: u32) {
        let n = self.raster.n as usize;
        let (w, h) = style.picture.shown_size();
        let (w, h) = (w as usize, h as usize);
        // When only one side is odd, that one leans up/left by half a pixel.
        let (left, top) = ((n - w) / 2, (n - h) / 2);
        let c = [style.color.r, style.color.g, style.color.b].map(|v| v as f32 / 255.0);
        for (i, p) in style.picture.scaled().into_iter().enumerate() {
            let at = (top + i / w) * n + left + i % w;
            let a = p[3];
            let p = if style.picture.recolor { [c[0] * a, c[1] * a, c[2] * a, a] } else { p };
            self.fill[at] = p.map(|v| v * style.opacity);
            self.fill_cov[at] = a;
        }
        if o == 0 {
            return;
        }
        // Spread the solid parts by `o` pixels, sideways and then up and down.
        let near = |i: usize| i.saturating_sub(o as usize)..(i + o as usize + 1).min(n);
        let across: Vec<f32> = (0..n * n)
            .map(|i| near(i % n).map(|x| self.fill_cov[i / n * n + x]).fold(0.0, f32::max))
            .collect();
        for (i, out) in self.outline_cov.iter_mut().enumerate() {
            *out = near(i / n).map(|y| across[y * n + i % n]).fold(0.0, f32::max);
        }
    }

    fn finish(&self, style: &Style, corner: bool) -> Rendered {
        let size = self.raster.n;
        let g = style.opacity;
        // Combine: fill drawn over the outline, with the outline cut away wherever
        // the fill sits so a see-through fill never shows the outline beneath it.
        let ol = style.outline;
        let ol_alpha = if style.outline.enabled { ol.opacity * g } else { 0.0 };
        let olc = [ol.color.r as f32 / 255.0, ol.color.g as f32 / 255.0, ol.color.b as f32 / 255.0];
        let mut rgba = vec![0u8; (size * size * 4) as usize];
        let to8 = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
        for i in 0..(size * size) as usize {
            let f = self.fill[i];
            let oa = self.outline_cov[i] * (1.0 - self.fill_cov[i]) * ol_alpha;
            let under = oa * (1.0 - f[3]);
            let j = i * 4;
            rgba[j] = to8(f[0] + olc[0] * under);
            rgba[j + 1] = to8(f[1] + olc[1] * under);
            rgba[j + 2] = to8(f[2] + olc[2] * under);
            rgba[j + 3] = to8(f[3] + under);
        }
        Rendered { size, rgba, corner }
    }
}

/// Adds the four arms around the aim point `c`. `k` is 0.5 when the aim point
/// is a pixel centre (the centre pixel itself stays clear) and 0 at a corner.
fn draw_lines(layers: &mut Layers, l: &Lines, c: f32, k: f32, rgb: Rgb, alpha: f32, o: f32) {
    if !l.enabled || l.length == 0 {
        return;
    }
    let th = l.thickness as f32;
    let len = l.length as f32;
    let gap = l.gap as f32;
    // Exactly centred when the thickness matches the centring; otherwise it
    // leans up/left by half a pixel (the designer warns about that case).
    let across = (c - th / 2.0).floor();
    let near = c + k + gap; // first pixel edge of the right / bottom arm
    let far = c - k - gap - len; // first pixel edge of the left / top arm
    if l.arms.right {
        layers.add(Shape::Rect { x: near, y: across, w: len, h: th }, rgb, alpha, o);
    }
    if l.arms.left {
        layers.add(Shape::Rect { x: far, y: across, w: len, h: th }, rgb, alpha, o);
    }
    if l.arms.bottom {
        layers.add(Shape::Rect { x: across, y: near, w: th, h: len }, rgb, alpha, o);
    }
    if l.arms.top {
        layers.add(Shape::Rect { x: across, y: far, w: th, h: len }, rgb, alpha, o);
    }
}

/// Renders the crosshair. Never fails: an empty style gives a transparent image.
pub fn render(style: &Style) -> Rendered {
    let style = style.clone().sanitized();
    let size = canvas_size(&style);
    let corner = corner_centered(&style);
    let c = size as f32 / 2.0; // the aim point (pixel centre or corner)
    let k = if corner { 0.0 } else { 0.5 };
    let rot = (style.rotation != 0.0 && style.mode() == Mode::Shape).then(|| {
        let r = style.rotation.to_radians();
        (r.cos(), r.sin())
    });
    let mut layers = Layers::new(Raster { n: size, c, rot });
    let o = if style.outline.enabled { style.outline.thickness as f32 } else { 0.0 };
    let g = style.opacity;

    if style.mode() == Mode::Picture {
        layers.add_picture(&style, if style.outline.enabled { style.outline.thickness } else { 0 });
        return layers.finish(&style, corner);
    }
    if style.mode() == Mode::Pixels {
        let edge = (size - style.pixels.size()) as f32 / 2.0;
        for (x, y) in style.pixels.lit() {
            let shape = Shape::Rect { x: edge + x as f32, y: edge + y as f32, w: 1.0, h: 1.0 };
            layers.add(shape, style.color, g, o);
        }
        return layers.finish(&style, corner);
    }

    if style.circle.enabled {
        let ci = &style.circle;
        layers.add(Shape::Ring { r: ci.radius as f32, w: ci.thickness as f32 }, style.color, ci.opacity * g, o);
    }
    draw_lines(&mut layers, &style.outer, c, k, style.color, style.outer.opacity * g, o);
    draw_lines(&mut layers, &style.inner, c, k, style.color, style.inner.opacity * g, o);
    if style.dot.enabled {
        let d = &style.dot;
        let shape = if d.round {
            Shape::Disc { r: d.size as f32 / 2.0 }
        } else {
            let start = (c - d.size as f32 / 2.0).floor();
            Shape::Rect { x: start, y: start, w: d.size as f32, h: d.size as f32 }
        };
        layers.add(shape, style.color, d.opacity * g, o);
    }

    layers.finish(&style, corner)
}

/// Turns the slider-made shape into pixels, as a starting point for drawing.
/// The flag is true when the shape was too big for the grid and got cropped.
pub fn trace(style: &Style) -> (PixelGrid, bool) {
    let mut s = style.clone();
    s.custom = false;
    s.picture.on = false;
    s.outline.enabled = false;
    for o in [&mut s.opacity, &mut s.dot.opacity, &mut s.inner.opacity, &mut s.outer.opacity, &mut s.circle.opacity] {
        *o = 1.0;
    }
    let r = render(&s);
    let odd = r.size % 2;
    // Leave some room around the shape to draw in.
    let n = (r.size + 4).clamp(DEFAULT_GRID + odd, MAX_GRID - odd);
    let shift = (r.size as i32 - n as i32) / 2;
    let mut grid = PixelGrid::new(n);
    let mut cropped = false;
    for y in 0..r.size {
        for x in 0..r.size {
            if r.pixel(x, y)[3] >= 128 {
                let (gx, gy) = (x as i32 - shift, y as i32 - shift);
                grid.set(gx, gy, true);
                cropped |= !grid.get(gx, gy);
            }
        }
    }
    (grid, cropped)
}

impl Rendered {
    /// Side of the smallest centred square that holds everything drawn.
    pub fn drawn_size(&self) -> u32 {
        let n = self.size;
        let margin = (0..n * n)
            .filter(|i| self.rgba[(i * 4 + 3) as usize] > 0)
            .map(|i| (i % n).min(n - 1 - i % n).min(i / n).min(n - 1 - i / n))
            .min();
        margin.map_or(0, |m| n - 2 * m)
    }

    /// The design canvas: `n` x `n` screen pixels, each drawn as a `cell`-sized
    /// block with grid lines and stronger centre lines. `n` must be odd/even
    /// like the image, so both share the same centre. Returns opaque RGBA.
    pub fn canvas(&self, bg: Rgb, n: u32, cell: u32) -> Vec<u8> {
        debug_assert_eq!(n % 2, self.size % 2);
        let cell = cell.max(1);
        let side = n * cell;
        let shift = (self.size as i32 - n as i32) / 2;
        let light = bg.r as u32 + bg.g as u32 + bg.b as u32 > 380;
        let ink = if light { 0.0 } else { 255.0 };
        // Edges either side of the centre pixel, or the one centre line.
        let mid = [n / 2, n / 2 + n % 2];
        let mut out = vec![255u8; (side * side * 4) as usize];
        for y in 0..side {
            for x in 0..side {
                let (cx, cy) = (x / cell, y / cell);
                let (sx, sy) = (cx as i32 + shift, cy as i32 + shift);
                let inside = sx >= 0 && sy >= 0 && sx < self.size as i32 && sy < self.size as i32;
                let p = if inside { self.pixel(sx as u32, sy as u32) } else { [0; 4] };
                let on_x = x % cell == 0 && cx > 0;
                let on_y = y % cell == 0 && cy > 0;
                let line = if cell < 5 {
                    0.0
                } else if (on_x && mid.contains(&cx)) || (on_y && mid.contains(&cy)) {
                    0.38
                } else if on_x || on_y {
                    0.09
                } else {
                    0.0
                };
                let i = ((y * side + x) * 4) as usize;
                let keep = 1.0 - p[3] as f32 / 255.0;
                for (ch, b) in [bg.r, bg.g, bg.b].into_iter().enumerate() {
                    let v = p[ch] as f32 + b as f32 * keep;
                    out[i + ch] = (v + (ink - v) * line).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        out
    }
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
    fn canvas_parity_follows_thickness() {
        for th in 1..=8u32 {
            let mut s = Style::default();
            s.inner.thickness = th;
            let r = render(&s);
            assert_eq!(r.corner, th % 2 == 0);
            assert_eq!(r.size % 2, if th % 2 == 0 { 0 } else { 1 }, "thickness {th}");
        }
    }

    /// Every pixel matches its mirror image left/right, top/bottom and
    /// across the diagonal (allowing `tol` of anti-aliasing noise).
    fn assert_symmetric(r: &Rendered, tol: u8, what: &str) {
        let n = r.size;
        for y in 0..n {
            for x in 0..n {
                let p = r.pixel(x, y);
                for (mx, my, kind) in [(n - 1 - x, y, "left/right"), (x, n - 1 - y, "up/down"), (y, x, "diagonal")] {
                    let q = r.pixel(mx, my);
                    for ch in 0..4 {
                        assert!(
                            p[ch].abs_diff(q[ch]) <= tol,
                            "{what}: not {kind} symmetric at ({x},{y}) {p:?} vs ({mx},{my}) {q:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn every_size_combination_is_perfectly_symmetric() {
        for th in 1..=6u32 {
            for gap in 0..=5u32 {
                for len in [1u32, 2, 3, 6, 11] {
                    for outline in [false, true] {
                        for with_dot in [false, true] {
                            let mut s = Style::default();
                            s.inner = Lines { enabled: true, length: len, thickness: th, gap, opacity: 1.0, arms: Arms::default() };
                            s.outer = Lines { enabled: true, length: 3, thickness: th, gap: gap + len + 3, opacity: 0.5, arms: Arms::default() };
                            // Same odd/even as the lines so it can sit dead centre.
                            s.dot = Dot { enabled: with_dot, size: th, round: false, opacity: 1.0 };
                            s.circle = Circle { enabled: true, radius: gap + len + 8, thickness: 1, opacity: 0.8 };
                            s.outline.enabled = outline;
                            let what = format!("th {th} gap {gap} len {len} outline {outline} dot {with_dot}");
                            assert!(!mixed_parity(&s), "{what}");
                            assert_symmetric(&render(&s), 0, &what);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn dots_alone_are_symmetric() {
        for size in 1..=8u32 {
            for round in [false, true] {
                let mut s = Style::default();
                s.inner.enabled = false;
                s.dot = Dot { enabled: true, size, round, opacity: 1.0 };
                assert_symmetric(&render(&s), 0, &format!("dot {size} round {round}"));
            }
        }
    }

    #[test]
    fn built_in_crosshairs_are_symmetric() {
        for (id, _, style) in crate::presets::builtin() {
            assert!(!mixed_parity(&style), "{id} mixes odd and even sizes");
            let a = style.inner.arms;
            if !style.custom && a.top && a.bottom && a.left && a.right {
                assert_symmetric(&render(&style), 0, id);
            } else {
                let r = render(&style);
                let n = r.size;
                for y in 0..n {
                    for x in 0..n {
                        assert_eq!(r.pixel(x, y), r.pixel(n - 1 - x, y), "{id} left/right");
                    }
                }
            }
        }
    }

    #[test]
    fn t_shape_is_still_left_right_symmetric() {
        let mut s = plain();
        s.inner.arms.top = false;
        let r = render(&s);
        let n = r.size;
        for y in 0..n {
            for x in 0..n {
                assert_eq!(r.pixel(x, y), r.pixel(n - 1 - x, y));
            }
        }
    }

    #[test]
    fn round_shapes_sit_on_the_true_centre() {
        for size in 1..=9u32 {
            let mut s = Style::default();
            s.inner.enabled = false;
            s.dot = Dot { enabled: true, size, round: true, opacity: 1.0 };
            assert!(render(&s).corner, "round dot {size}");
        }
        let mut s = Style::default();
        s.inner.enabled = false;
        s.circle.enabled = true;
        assert!(render(&s).corner, "circle only");
    }

    #[test]
    fn drawn_pixels_land_exactly_and_get_an_outline() {
        for n in [16u32, 17] {
            let mut s = Style::default();
            s.custom = true;
            s.rotation = 45.0; // ignored while drawing
            s.pixels = PixelGrid::new(n);
            s.pixels.set(0, 0, true);
            s.pixels.set(n as i32 - 1, n as i32 - 1, true);
            s.outline = Outline { enabled: true, thickness: 2, color: Rgb::new(0, 0, 0), opacity: 1.0 };
            let r = render(&s);
            assert_eq!(r.corner, n == 16);
            assert_eq!(r.size % 2, n % 2);
            assert_eq!(r.drawn_size(), n + 4);
            assert_eq!(r.pixel(3, 3), [0, 255, 0, 255]);
            assert_eq!(r.pixel(1, 1), [0, 0, 0, 255]);
            assert_eq!(r.pixel(0, 0), [0; 4]);
            assert_eq!(r.pixel(r.size - 4, r.size - 4), [0, 255, 0, 255]);
        }
    }

    #[test]
    fn tracing_a_shape_draws_the_same_pixels() {
        for (id, _, style) in crate::presets::builtin() {
            if style.custom || style.rotation != 0.0 || style.circle.enabled || style.dot.round {
                continue; // smooth shapes can't match exactly
            }
            let mut a = style.clone();
            a.outline.enabled = false;
            for o in [&mut a.inner.opacity, &mut a.outer.opacity] {
                *o = 1.0;
            }
            let (grid, cropped) = trace(&style);
            assert!(!cropped, "{id}");
            let mut b = a.clone();
            b.custom = true;
            b.pixels = grid;
            let (a, b) = (render(&a), render(&b));
            assert_eq!(a.corner, b.corner, "{id}");
            let n = 80 + a.size % 2;
            assert_eq!(a.canvas(Rgb::new(0, 0, 0), n, 1), b.canvas(Rgb::new(0, 0, 0), n, 1), "{id}");
        }
        let mut big = Style::default();
        big.inner.length = 100;
        assert!(trace(&big).1);
    }

    #[test]
    fn mixed_parity_is_detected() {
        let mut s = Style::default(); // 2 px lines
        s.dot = Dot { enabled: true, size: 1, round: false, opacity: 1.0 };
        assert!(mixed_parity(&s));
        s.dot.size = 2;
        assert!(!mixed_parity(&s));
        s.dot.round = true;
        s.dot.size = 3;
        assert!(!mixed_parity(&s), "round dots are anti-aliased, so they always centre");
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

    fn picture(art: &[&str]) -> Style {
        use crate::picture::{tests::png_of, Bitmap, Picture};
        Style::from_picture(Picture::new(Bitmap::open(&png_of(art)).unwrap()))
    }

    #[test]
    fn picture_is_drawn_pixel_for_pixel_around_the_centre() {
        for (art, corner) in [(vec!["#..#", ".oo.", ".oo.", "#..#"], true), (vec!["#...#", "..o..", "#...#"], false)] {
            let mut s = picture(&art);
            s.picture.size = s.picture.image.as_ref().unwrap().longest();
            let r = render(&s);
            assert_eq!(r.corner, corner);
            assert_eq!(r.size, canvas_size(&s));
            assert_eq!(r.size.is_multiple_of(2), corner);
            let (left, top) = ((r.size as usize - art[0].len()) / 2, (r.size as usize - art.len()) / 2);
            for y in 0..r.size as usize {
                for x in 0..r.size as usize {
                    let c = y.checked_sub(top).and_then(|y| art.get(y)).and_then(|row| row.as_bytes().get(x.checked_sub(left)?));
                    let want = match c {
                        Some(b'#') => [255, 0, 0, 255],
                        Some(b'o') => [128, 128, 128, 128],
                        _ => [0; 4],
                    };
                    assert_eq!(r.pixel(x as u32, y as u32), want, "{x},{y}");
                }
            }
        }
    }

    #[test]
    fn picture_opacity_colour_and_outline() {
        let mut s = picture(&["##", "##"]);
        s.picture.size = 4; // enlarged, sharp
        s.opacity = 0.5;
        s.picture.recolor = true;
        s.color = Rgb::new(0, 0, 255);
        s.outline = Outline { enabled: true, thickness: 2, color: Rgb::new(0, 255, 0), opacity: 1.0 };
        let r = render(&s);
        assert_eq!(r.size, 4 + 2 * 3);
        assert_eq!(r.pixel(3, 3), [0, 0, 128, 128], "half see-through, no outline beneath");
        assert_eq!(r.pixel(2, 3), [0, 128, 0, 128]);
        assert_eq!(r.pixel(1, 1), [0, 128, 0, 128], "outline is two wide, corners too");
        assert_eq!(r.pixel(0, 3), [0; 4]);
        assert_eq!(r.drawn_size(), 8);
    }

    #[test]
    fn picture_only_shows_while_it_is_on() {
        let mut s = picture(&["##", "##"]);
        assert!(!s.is_empty());
        let shape = render(&Style { outline: s.outline, ..Style::default() });
        s.picture.on = false;
        assert_eq!(render(&s), shape);
        s.picture.on = true;
        s.picture.image = None; // was damaged
        assert_eq!(render(&s), shape);
    }
}
