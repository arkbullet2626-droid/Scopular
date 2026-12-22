//! Scopular core: the crosshair model, renderer, presets and saved settings.
//! Platform-independent so it can be unit-tested anywhere.

#![cfg_attr(test, allow(clippy::field_reassign_with_default))]

mod base64;
pub mod config;
pub mod flow;
pub mod hotkey;
pub mod import;
pub mod picture;
pub mod pixels;
pub mod presets;
pub mod render;
pub mod share;
pub mod style;

pub use config::{Config, Crosshair, GameProfile, Resolved};
pub use flow::Flow;
pub use hotkey::Hotkey;
pub use picture::{Bitmap, Picture};
pub use pixels::PixelGrid;
pub use render::{render, Rendered};
pub use style::{Rgb, Style};
