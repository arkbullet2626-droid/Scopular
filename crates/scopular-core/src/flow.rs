//! The window's background: contour lines of an invented landscape. The mouse
//! drags them along like a finger through water, then they drift back.
//!
//! Nothing here runs unless the mouse has just moved: `step` says when the
//! lines have settled, and the caller stops asking for frames.

use std::sync::OnceLock;

/// Centre x, centre y, width, height, stretch and turn of each hill.
const HILLS: [[f32; 6]; 26] = [
    [172.6, 599.0, 280.4, -0.931, 0.748, 2.915],
    [49.3, 81.7, 367.1, 0.493, 0.969, 1.606],
    [1305.2, 285.4, 164.5, 0.891, 1.270, 1.609],
    [1631.5, 668.7, 375.2, -0.509, 1.154, 1.519],
    [648.9, 728.2, 188.8, 0.925, 1.467, 0.404],
    [890.2, 288.0, 150.8, 1.150, 1.030, 0.464],
    [1327.5, 183.1, 355.4, -0.479, 0.633, 0.630],
    [633.0, 556.5, 356.5, 0.674, 0.939, 0.053],
    [238.8, 1295.0, 244.9, 0.658, 0.655, 0.107],
    [1693.3, 723.0, 207.2, -0.238, 0.689, 0.542],
    [-47.9, 1074.8, 246.6, -0.695, 1.339, 0.614],
    [31.3, 737.7, 353.9, -0.935, 1.405, 0.597],
    [97.0, -74.9, 203.2, 0.745, 1.093, 2.678],
    [360.5, 341.3, 194.5, 1.348, 1.541, 1.070],
    [824.3, 340.0, 316.6, -0.904, 0.667, 1.269],
    [419.6, 1083.3, 315.5, 0.310, 1.261, 2.174],
    [1555.8, 1198.5, 167.4, 0.503, 0.744, 1.391],
    [1566.9, 1152.6, 319.8, -0.915, 0.959, 0.512],
    [2017.5, 101.6, 191.1, -0.143, 0.661, 2.733],
    [1249.1, 123.6, 254.6, -0.811, 1.211, 0.727],
    [-18.1, 61.3, 268.8, 0.529, 0.925, 2.020],
    [646.4, 82.9, 208.8, -0.051, 1.513, 0.363],
    [82.7, 686.1, 370.8, 1.177, 1.300, 0.210],
    [1609.6, 856.7, 166.0, 0.116, 0.649, 2.518],
    [1423.5, 1026.5, 320.1, -0.359, 1.390, 0.782],
    [192.3, 446.5, 254.5, -0.314, 1.206, 1.892],
];

const MAP_W: f32 = 1920.0;
const MAP_H: f32 = 1200.0;
/// The map is stored this far past its edges, for lines dragged into view.
const MARGIN: f32 = 240.0;
const SPACING: f32 = 8.0;
/// Heights are scaled so a line falls on every whole number from 1 to this.
const LINES: f32 = 28.0;

const BACKGROUND: [f32; 3] = [7.0, 18.0, 34.0]; // Theme.bg
const LINE: [f32; 3] = [31.0, 224.0, 255.0]; // Theme.accent
const STILL_OPACITY: f32 = 0.2;
const MOVING_OPACITY: f32 = 0.42;

// Sizes and speeds are in unscaled pixels and seconds.
const MESH: f32 = 8.0;
const REACH: f32 = 90.0;
const DRAG: f32 = 2.6;
const MAX_SHIFT: f32 = 64.0;
const SPRING: f32 = 9.0;
const FRICTION: f32 = 3.4;
const RIPPLE_SPEED: f32 = 190.0;
const STEP: f32 = 0.008;

struct Map {
    cols: usize,
    rows: usize,
    heights: Vec<f32>,
}

impl Map {
    fn get() -> &'static Map {
        static MAP: OnceLock<Map> = OnceLock::new();
        MAP.get_or_init(|| {
            let cols = ((MAP_W + 2.0 * MARGIN) / SPACING) as usize + 1;
            let rows = ((MAP_H + 2.0 * MARGIN) / SPACING) as usize + 1;
            let hills = HILLS.map(|[x, y, size, height, stretch, turn]| {
                (x, y, 2.0 * size * size, height, stretch, turn.sin(), turn.cos())
            });
            let mut heights = Vec::with_capacity(cols * rows);
            let (mut low, mut high) = (f32::MAX, f32::MIN);
            for r in 0..rows {
                for c in 0..cols {
                    let (x, y) = (c as f32 * SPACING - MARGIN, r as f32 * SPACING - MARGIN);
                    let z: f32 = hills
                        .iter()
                        .map(|&(hx, hy, spread, height, stretch, sin, cos)| {
                            let (dx, dy) = (x - hx, y - hy);
                            let (u, v) = (dx * cos + dy * sin, dy * cos - dx * sin);
                            height * (-(u * u * stretch + v * v / stretch) / spread).exp()
                        })
                        .sum();
                    if (0.0..=MAP_W).contains(&x) && (0.0..=MAP_H).contains(&y) {
                        low = low.min(z);
                        high = high.max(z);
                    }
                    heights.push(z);
                }
            }
            for z in &mut heights {
                *z = (*z - low) / (high - low) * (LINES + 1.0);
            }
            Map { cols, rows, heights }
        })
    }

    fn height(&self, x: f32, y: f32) -> f32 {
        let gx = ((x + MARGIN) / SPACING).clamp(0.0, self.cols as f32 - 1.001);
        let gy = ((y + MARGIN) / SPACING).clamp(0.0, self.rows as f32 - 1.001);
        let (c, r) = (gx as usize, gy as usize);
        let (fx, fy) = (gx - c as f32, gy - r as f32);
        let at = |c: usize, r: usize| self.heights[r * self.cols + c];
        lerp(lerp(at(c, r), at(c + 1, r), fx), lerp(at(c, r + 1), at(c + 1, r + 1), fx), fy)
    }
}

/// `f32::hypot` guards against overflow we can't reach, and is far slower.
fn length(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The background of one window. Positions are in real screen pixels.
pub struct Flow {
    width: usize,
    height: usize,
    scale: f32,
    /// Mesh square size in screen pixels.
    cell: usize,
    cols: usize,
    rows: usize,
    shift: Vec<[f32; 2]>,
    speed: Vec<[f32; 2]>,
    moving: bool,
    /// Time not yet simulated.
    owed: f32,
}

impl Flow {
    pub fn new(width: u32, height: u32, scale: f32) -> Self {
        let scale = scale.clamp(0.5, 8.0);
        let cell = (MESH * scale).round().max(4.0) as usize;
        let (width, height) = (width as usize, height as usize);
        let (cols, rows) = (width.div_ceil(cell) + 1, height.div_ceil(cell) + 1);
        Self {
            width,
            height,
            scale,
            cell,
            cols,
            rows,
            shift: vec![[0.0; 2]; cols * rows],
            speed: vec![[0.0; 2]; cols * rows],
            moving: false,
            owed: 0.0,
        }
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width as u32, self.height as u32)
    }

    pub fn is_moving(&self) -> bool {
        self.moving
    }

    /// The mouse went from one point to another: drag nearby lines along.
    pub fn stir(&mut self, from: (f32, f32), to: (f32, f32)) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let travel = length(dx, dy);
        if travel < 0.5 {
            return;
        }
        let reach = REACH * self.scale;
        let cell = self.cell as f32;
        let range = |a: f32, b: f32, n: usize| {
            let first = ((a.min(b) - 2.5 * reach) / cell).floor().max(0.0) as usize;
            let last = ((a.max(b) + 2.5 * reach) / cell).ceil().max(0.0) as usize;
            first..(last + 1).min(n)
        };
        for r in range(from.1, to.1, self.rows) {
            for c in range(from.0, to.0, self.cols) {
                let (x, y) = (c as f32 * cell, r as f32 * cell);
                // Distance to the stretch the mouse covered, so fast moves leave no gaps.
                let t = (((x - from.0) * dx + (y - from.1) * dy) / (travel * travel)).clamp(0.0, 1.0);
                let away = length(x - from.0 - dx * t, y - from.1 - dy * t) / reach;
                // A long jump covers more points once, not one point harder.
                let push = DRAG * (-away * away).exp() * (reach / travel).min(1.0);
                let v = &mut self.speed[r * self.cols + c];
                v[0] += dx * push;
                v[1] += dy * push;
            }
        }
        self.moving = true;
    }

    /// Moves time forward. False once every line is back in place.
    pub fn step(&mut self, seconds: f32) -> bool {
        if !self.moving {
            return false;
        }
        self.owed += seconds.clamp(0.0, 0.05);
        while self.owed >= STEP {
            self.owed -= STEP;
            self.tick();
        }
        let still = |v: &[f32; 2], limit: f32| v[0].abs() < limit && v[1].abs() < limit;
        if self.shift.iter().all(|d| still(d, 0.25)) && self.speed.iter().all(|v| still(v, 2.0)) {
            self.settle();
        }
        self.moving
    }

    /// Puts every line back at once.
    pub fn settle(&mut self) {
        self.shift.fill([0.0; 2]);
        self.speed.fill([0.0; 2]);
        self.moving = false;
        self.owed = 0.0;
    }

    fn tick(&mut self) {
        let ripple = (RIPPLE_SPEED * self.scale / self.cell as f32).powi(2);
        let (cols, rows) = (self.cols, self.rows);
        for r in 0..rows {
            for c in 0..cols {
                let i = r * cols + c;
                let left = self.shift[if c > 0 { i - 1 } else { i }];
                let right = self.shift[if c + 1 < cols { i + 1 } else { i }];
                let up = self.shift[if r > 0 { i - cols } else { i }];
                let down = self.shift[if r + 1 < rows { i + cols } else { i }];
                let here = self.shift[i];
                let v = &mut self.speed[i];
                for k in 0..2 {
                    let bend = left[k] + right[k] + up[k] + down[k] - 4.0 * here[k];
                    v[k] += (ripple * bend - SPRING * here[k] - FRICTION * v[k]) * STEP;
                }
            }
        }
        let max = MAX_SHIFT * self.scale;
        for (d, v) in self.shift.iter_mut().zip(&mut self.speed) {
            d[0] += v[0] * STEP;
            d[1] += v[1] * STEP;
            let far = length(d[0], d[1]);
            if far > max {
                *d = d.map(|k| k * max / far);
                *v = v.map(|k| k * 0.5);
            }
        }
    }

    /// The picture right now: opaque RGB, row by row.
    pub fn draw(&self) -> Vec<u8> {
        let map = Map::get();
        let still = BACKGROUND.map(|c| c as u8);
        let row = still.repeat(self.width);
        let mut out = Vec::with_capacity(row.len() * self.height);
        for _ in 0..self.height {
            out.extend_from_slice(&row);
        }
        if out.is_empty() {
            return out;
        }
        // The map covers the whole window, centred.
        let zoom = (self.width as f32 / MAP_W).max(self.height as f32 / MAP_H);
        let (mid_x, mid_y) = (self.width as f32 / 2.0, self.height as f32 / 2.0);
        let cell = self.cell as f32;
        let mesh: Vec<[f32; 2]> = self
            .shift
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let (x, y) = ((i % self.cols) as f32 * cell, (i / self.cols) as f32 * cell);
                let height = map.height((x - d[0] - mid_x) / zoom + MAP_W / 2.0, (y - d[1] - mid_y) / zoom + MAP_H / 2.0);
                let lively = (length(d[0], d[1]) / (30.0 * self.scale)).min(1.0);
                [height, lerp(STILL_OPACITY, MOVING_OPACITY, lively)]
            })
            .collect();
        let thin = 0.36 * self.scale;
        let bold = 0.68 * self.scale;
        for r in 0..self.rows - 1 {
            for c in 0..self.cols - 1 {
                let i = r * self.cols + c;
                let corners = [mesh[i], mesh[i + 1], mesh[i + self.cols], mesh[i + self.cols + 1]];
                let [a, b, d, e] = corners.map(|p| p[0]);
                let (low, high) = (a.min(b).min(d).min(e), a.max(b).max(d).max(e));
                // Lines just outside the square still reach into it.
                let reach = (high - low) / cell * (bold + 1.0) * 1.5;
                if (low - reach).ceil() > (high + reach).floor() {
                    continue;
                }
                let [oa, ob, od, oe] = corners.map(|p| p[1]);
                let (x0, x1) = (c * self.cell, ((c + 1) * self.cell).min(self.width));
                for y in r * self.cell..((r + 1) * self.cell).min(self.height) {
                    let fy = (y - r * self.cell) as f32 / cell;
                    let (left, right) = (lerp(a, d, fy), lerp(b, e, fy));
                    // How fast the height changes from one pixel to the next.
                    let slope_x = (right - left) / cell;
                    let slope_y = lerp(d - a, e - b, 0.5) / cell;
                    let slope = length(slope_x, slope_y).max(1e-4);
                    let widest = (bold + 0.5) * slope;
                    let row = &mut out[(y * self.width + x0) * 3..(y * self.width + x1) * 3];
                    for (i, pixel) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                        let height = left + slope_x * i as f32;
                        let line = (height + 100.5) as i32 - 100;
                        let off = (height - line as f32).abs();
                        if off >= widest || !(1..=LINES as i32).contains(&line) {
                            continue;
                        }
                        let half = if line % 5 == 1 { bold } else { thin };
                        let cover = (half + 0.5 - off / slope).clamp(0.0, (2.0 * half).min(1.0));
                        let fx = i as f32 / cell;
                        let alpha = cover * lerp(lerp(oa, ob, fx), lerp(od, oe, fx), fy);
                        for k in 0..3 {
                            pixel[k] = (lerp(BACKGROUND[k], LINE[k], alpha) + 0.5) as u8;
                        }
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stirred() -> Flow {
        let mut f = Flow::new(700, 400, 1.0);
        for i in 0..10 {
            f.stir((200.0 + i as f32 * 20.0, 200.0), (220.0 + i as f32 * 20.0, 200.0));
            f.step(0.016);
        }
        f
    }

    #[test]
    fn draws_lines_and_stays_faint() {
        let f = Flow::new(700, 400, 1.0);
        let img = f.draw();
        assert_eq!(img.len(), 700 * 400 * 3);
        let lit = img.chunks(3).filter(|p| p[1] > 24).count();
        assert!((3_000..80_000).contains(&lit), "{lit} line pixels");
        assert!(img.chunks(3).all(|p| p[1] <= 60), "lines too bright behind text");
    }

    #[test]
    fn mouse_drags_lines_and_they_come_back() {
        let still = Flow::new(700, 400, 1.0).draw();
        let mut f = stirred();
        assert!(f.is_moving());
        let most = f.shift.iter().map(|d| d[0]).fold(0.0, f32::max);
        assert!((15.0..=MAX_SHIFT).contains(&most), "dragged {most} px");
        assert_ne!(f.draw(), still);
        let mut frames = 0;
        while f.step(0.016) {
            frames += 1;
            assert!(frames < 400, "never settles");
        }
        assert!(frames > 30, "stops too abruptly");
        assert_eq!(f.draw(), still);
    }

    #[test]
    fn wild_shaking_stays_in_bounds() {
        for scale in [1.0, 1.25, 1.5, 3.0] {
            let mut f = Flow::new(900, 600, scale);
            for i in 0..300 {
                let x = if i % 2 == 0 { -500.0 } else { 4000.0 };
                f.stir((x, 10.0 * i as f32), (3500.0 - x, 0.0));
                f.step(0.05);
            }
            let max = MAX_SHIFT * scale + 0.1;
            assert!(f.shift.iter().all(|d| d[0].hypot(d[1]) <= max));
            f.draw();
        }
    }

    #[test]
    fn tiny_windows_are_fine() {
        for (w, h) in [(0, 0), (0, 9), (1, 1), (3, 200)] {
            let mut f = Flow::new(w, h, 1.25);
            f.stir((0.0, 0.0), (50.0, 50.0));
            f.step(0.016);
            assert_eq!(f.draw().len(), (w * h * 3) as usize);
        }
    }
}
