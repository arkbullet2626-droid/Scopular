//! The crosshair design: every knob the designer exposes.
//!
//! All sizes are in physical screen pixels, so a 2 px line is exactly 2 pixels
//! on screen no matter what Windows display scaling is set to.

use crate::picture::{Picture, MAX_SIDE, MIN_SIDE};
use crate::pixels::PixelGrid;
use serde::{Deserialize, Serialize};

/// An RGB colour stored as a `#RRGGBB` string in the config file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Parses `#RRGGBB`, `RRGGBB` or the short `#RGB` form. Case-insensitive.
    pub fn parse(s: &str) -> Option<Self> {
        let h = s.trim().trim_start_matches('#');
        if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let hex = |s: &str| u8::from_str_radix(s, 16).ok();
        match h.len() {
            6 => Some(Self::new(hex(&h[0..2])?, hex(&h[2..4])?, hex(&h[4..6])?)),
            3 => {
                let d = |i: usize| hex(&h[i..i + 1]).map(|v| v * 17);
                Some(Self::new(d(0)?, d(1)?, d(2)?))
            }
            _ => None,
        }
    }

    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

impl Serialize for Rgb {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Ok(Rgb::parse(&s).unwrap_or(Rgb::new(0, 255, 0)))
    }
}

/// Which of the four arms are drawn. Turning off `top` gives a "T" crosshair.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Arms {
    pub top: bool,
    pub bottom: bool,
    pub left: bool,
    pub right: bool,
}

impl Default for Arms {
    fn default() -> Self {
        Self { top: true, bottom: true, left: true, right: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lines {
    pub enabled: bool,
    pub length: u32,
    pub thickness: u32,
    /// Empty pixels between the centre pixel and where the line starts.
    pub gap: u32,
    pub opacity: f32,
    pub arms: Arms,
}

impl Default for Lines {
    fn default() -> Self {
        Self { enabled: true, length: 6, thickness: 2, gap: 3, opacity: 1.0, arms: Arms::default() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dot {
    pub enabled: bool,
    pub size: u32,
    pub round: bool,
    pub opacity: f32,
}

impl Default for Dot {
    fn default() -> Self {
        Self { enabled: false, size: 2, round: false, opacity: 1.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Circle {
    pub enabled: bool,
    pub radius: u32,
    pub thickness: u32,
    pub opacity: f32,
}

impl Default for Circle {
    fn default() -> Self {
        Self { enabled: false, radius: 12, thickness: 1, opacity: 1.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Outline {
    pub enabled: bool,
    pub thickness: u32,
    pub color: Rgb,
    pub opacity: f32,
}

impl Default for Outline {
    fn default() -> Self {
        Self { enabled: true, thickness: 1, color: Rgb::new(0, 0, 0), opacity: 0.8 }
    }
}

/// What a style draws. The other two are kept, so switching back loses nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Shape,
    Pixels,
    Picture,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    pub color: Rgb,
    /// Multiplies every part's own opacity.
    pub opacity: f32,
    pub dot: Dot,
    pub inner: Lines,
    pub outer: Lines,
    pub circle: Circle,
    pub outline: Outline,
    /// Degrees, 0–90. 45 turns a "+" into an "x".
    pub rotation: f32,
    /// Draw `pixels` instead of the lines, dot and circle. Colour, opacity and
    /// outline still apply.
    pub custom: bool,
    #[serde(skip_serializing_if = "PixelGrid::is_empty")]
    pub pixels: PixelGrid,
    /// The user's own PNG. While it's on, it goes before `custom`.
    #[serde(skip_serializing_if = "Picture::is_none")]
    pub picture: Picture,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            color: Rgb::new(0, 255, 0),
            opacity: 1.0,
            dot: Dot::default(),
            inner: Lines::default(),
            outer: Lines { enabled: false, length: 4, thickness: 2, gap: 14, opacity: 0.6, arms: Arms::default() },
            circle: Circle::default(),
            outline: Outline::default(),
            rotation: 0.0,
            custom: false,
            pixels: PixelGrid::default(),
            picture: Picture::default(),
        }
    }
}

/// Upper limits used by the designer sliders and when loading a config, so a
/// hand-edited file can never ask for a 50,000 px overlay window.
pub mod limits {
    pub const LENGTH: u32 = 100;
    pub const THICKNESS: u32 = 20;
    pub const GAP: u32 = 100;
    pub const DOT: u32 = 20;
    pub const RADIUS: u32 = 100;
    pub const OUTLINE: u32 = 4;
}

impl Style {
    /// A crosshair that is just this picture, as it is.
    pub fn from_picture(picture: Picture) -> Self {
        let outline = Outline { enabled: false, ..Outline::default() };
        Self { outline, picture, ..Self::default() }
    }

    pub fn mode(&self) -> Mode {
        if self.picture.on && self.picture.image.is_some() {
            Mode::Picture
        } else if self.custom {
            Mode::Pixels
        } else {
            Mode::Shape
        }
    }

    /// Clamps every value into its valid range. Called after loading a config.
    pub fn sanitized(mut self) -> Self {
        use limits::*;
        let op = |v: f32| if v.is_finite() { v.clamp(0.0, 1.0) } else { 1.0 };
        self.opacity = op(self.opacity);
        for l in [&mut self.inner, &mut self.outer] {
            l.length = l.length.min(LENGTH);
            l.thickness = l.thickness.clamp(1, THICKNESS);
            l.gap = l.gap.min(GAP);
            l.opacity = op(l.opacity);
        }
        self.dot.size = self.dot.size.clamp(1, DOT);
        self.dot.opacity = op(self.dot.opacity);
        self.circle.radius = self.circle.radius.clamp(1, RADIUS);
        self.circle.thickness = self.circle.thickness.clamp(1, THICKNESS);
        self.circle.opacity = op(self.circle.opacity);
        self.outline.thickness = self.outline.thickness.clamp(1, OUTLINE);
        self.outline.opacity = op(self.outline.opacity);
        self.rotation = if self.rotation.is_finite() { self.rotation.clamp(0.0, 90.0) } else { 0.0 };
        self.picture.size = self.picture.size.clamp(MIN_SIDE, MAX_SIDE);
        self
    }

    /// True when nothing at all would be drawn.
    pub fn is_empty(&self) -> bool {
        match self.mode() {
            Mode::Picture => return false,
            Mode::Pixels => return self.pixels.is_empty(),
            Mode::Shape => {}
        }
        let lines = |l: &Lines| {
            l.enabled && l.length > 0 && (l.arms.top || l.arms.bottom || l.arms.left || l.arms.right)
        };
        !(self.dot.enabled || lines(&self.inner) || lines(&self.outer) || self.circle.enabled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_parsing() {
        assert_eq!(Rgb::parse("#00ff00"), Some(Rgb::new(0, 255, 0)));
        assert_eq!(Rgb::parse("F2B544"), Some(Rgb::new(0xF2, 0xB5, 0x44)));
        assert_eq!(Rgb::parse("#fff"), Some(Rgb::new(255, 255, 255)));
        assert_eq!(Rgb::parse("#12345"), None);
        assert_eq!(Rgb::parse("zzzzzz"), None);
        assert_eq!(Rgb::parse("#日本"), None, "six bytes, but not hex");
        assert_eq!(Rgb::parse("+1+1+1"), None);
        assert_eq!(Rgb::new(242, 181, 68).to_hex(), "#F2B544");
    }

    #[test]
    fn sanitize_clamps_hostile_values() {
        let mut s = Style::default();
        s.inner.length = 999_999;
        s.inner.thickness = 0;
        s.opacity = f32::NAN;
        s.rotation = 400.0;
        let s = s.sanitized();
        assert_eq!(s.inner.length, limits::LENGTH);
        assert_eq!(s.inner.thickness, 1);
        assert_eq!(s.opacity, 1.0);
        assert_eq!(s.rotation, 90.0);
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let s: Style = serde_json::from_str(r##"{"color":"#ff0000","dot":{"enabled":true}}"##).unwrap();
        assert_eq!(s.color, Rgb::new(255, 0, 0));
        assert!(s.dot.enabled);
        assert_eq!(s.dot.size, Dot::default().size);
        assert_eq!(s.inner, Lines::default());
    }
}
