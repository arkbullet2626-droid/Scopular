//! Hand-drawn crosshairs: a square grid of pixels that are on or off.

use serde::{Deserialize, Serialize};

pub const MIN_GRID: u32 = 8;
pub const MAX_GRID: u32 = 64;
pub const DEFAULT_GRID: u32 = 24;

/// One bit per pixel. Even sizes are centred on a pixel corner (the true centre
/// of a 1920/2560-wide screen), odd sizes on a pixel. Fixed-size so `Style`
/// stays `Copy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelGrid {
    size: u32,
    rows: [u64; MAX_GRID as usize],
}

impl Default for PixelGrid {
    fn default() -> Self {
        Self::new(DEFAULT_GRID)
    }
}

impl PixelGrid {
    pub fn new(size: u32) -> Self {
        Self { size: size.clamp(MIN_GRID, MAX_GRID), rows: [0; MAX_GRID as usize] }
    }

    /// Builds a grid from text rows (`#` = on), centred in a grid of `size`.
    pub fn from_art(size: u32, art: &[&str]) -> Self {
        let mut g = Self::new(size);
        let top = (g.size as i32 - art.len() as i32) / 2;
        for (y, row) in art.iter().enumerate() {
            let left = (g.size as i32 - row.len() as i32) / 2;
            for (x, c) in row.bytes().enumerate() {
                if c == b'#' {
                    g.set(left + x as i32, top + y as i32, true);
                }
            }
        }
        g
    }

    pub fn size(&self) -> u32 {
        self.size
    }

    pub fn is_empty(&self) -> bool {
        self.rows.iter().all(|r| *r == 0)
    }

    pub fn get(&self, x: i32, y: i32) -> bool {
        self.contains(x, y) && self.rows[y as usize] >> x & 1 == 1
    }

    fn contains(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && x < self.size as i32 && y < self.size as i32
    }

    /// Out-of-range pixels are ignored.
    pub fn set(&mut self, x: i32, y: i32, on: bool) {
        if self.contains(x, y) {
            let bit = 1u64 << x;
            if on {
                self.rows[y as usize] |= bit;
            } else {
                self.rows[y as usize] &= !bit;
            }
        }
    }

    /// Sets a pixel plus its mirror images.
    pub fn paint(&mut self, x: i32, y: i32, on: bool, mirror_x: bool, mirror_y: bool) {
        let last = self.size as i32 - 1;
        for (px, py) in [(x, y), (last - x, y), (x, last - y), (last - x, last - y)] {
            if (px == x || mirror_x) && (py == y || mirror_y) {
                self.set(px, py, on);
            }
        }
    }

    /// Paints every pixel between two points, so fast drags leave no holes.
    pub fn paint_line(&mut self, from: (i32, i32), to: (i32, i32), on: bool, mirror_x: bool, mirror_y: bool) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let steps = dx.abs().max(dy.abs()).clamp(1, 4096);
        for i in 0..=steps {
            let at = |a: i32, d: i32| a + (d as f32 * i as f32 / steps as f32).round() as i32;
            self.paint(at(from.0, dx), at(from.1, dy), on, mirror_x, mirror_y);
        }
    }

    /// Changes the grid size around the centre. `None` if drawn pixels would be cut off.
    pub fn resized(&self, size: u32) -> Option<Self> {
        let mut out = Self::new(size);
        let shift = (out.size / 2) as i32 - (self.size / 2) as i32;
        for (x, y) in self.lit() {
            if !out.contains(x + shift, y + shift) {
                return None;
            }
            out.set(x + shift, y + shift, true);
        }
        Some(out)
    }

    /// Coordinates of every pixel that is on.
    pub fn lit(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        let n = self.size as i32;
        (0..n).flat_map(move |y| (0..n).map(move |x| (x, y))).filter(|&(x, y)| self.get(x, y))
    }
}

#[derive(Serialize, Deserialize)]
struct Saved {
    size: u32,
    rows: Vec<String>,
}

/// Saved as readable rows like `"...##..."`.
impl Serialize for PixelGrid {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let n = self.size as i32;
        let rows = (0..n).map(|y| (0..n).map(|x| if self.get(x, y) { '#' } else { '.' }).collect()).collect();
        Saved { size: self.size, rows }.serialize(s)
    }
}

impl<'de> Deserialize<'de> for PixelGrid {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let saved = Saved::deserialize(d)?;
        let mut g = Self::new(saved.size);
        for (y, row) in saved.rows.iter().enumerate().take(MAX_GRID as usize) {
            for (x, c) in row.bytes().enumerate().take(MAX_GRID as usize) {
                g.set(x as i32, y as i32, c == b'#');
            }
        }
        Ok(g)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrored_painting() {
        let mut g = PixelGrid::new(10);
        g.paint(1, 2, true, true, true);
        let lit: Vec<_> = g.lit().collect();
        assert_eq!(lit, vec![(1, 2), (8, 2), (1, 7), (8, 7)]);
        g.paint(8, 7, false, true, true);
        assert!(g.is_empty());
        g.paint(1, 2, true, false, false);
        assert_eq!(g.lit().count(), 1);
    }

    #[test]
    fn fast_drags_leave_no_holes() {
        let mut g = PixelGrid::new(20);
        g.paint_line((0, 0), (19, 7), true, false, false);
        assert_eq!(g.lit().count(), 20);
        g.paint_line((-50, 3), (90, 3), true, false, false); // off-canvas is fine
        assert!((0..20).all(|x| g.get(x, 3)));
    }

    #[test]
    fn resizing_never_loses_or_drifts() {
        let mut g = PixelGrid::new(20);
        g.set(9, 9, true);
        g.set(12, 10, true);
        let mut r = g;
        for n in [21, 24, 33, 64, 41, 20] {
            r = r.resized(n).unwrap();
        }
        assert_eq!(r, g);
        g.set(0, 0, true);
        assert!(g.resized(18).is_none());
    }

    #[test]
    fn json_round_trip_and_hostile_input() {
        let mut g = PixelGrid::new(9);
        g.set(8, 0, true);
        g.set(4, 4, true);
        let back: PixelGrid = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
        assert_eq!(back, g);
        let huge = format!(r##"{{"size":999999,"rows":["{}"]}}"##, "#".repeat(5000));
        let g: PixelGrid = serde_json::from_str(&huge).unwrap();
        assert_eq!((g.size(), g.lit().count()), (64, 64));
    }
}
