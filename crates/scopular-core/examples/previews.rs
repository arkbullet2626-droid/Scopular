//! Writes a contact sheet of the crosshair library to previews/presets.png.
//! Run: cargo run -p scopular-core --example previews
use scopular_core::{presets, render, Rgb};

fn main() {
    let (cell, cols) = (160u32, 8u32);
    let list = presets::builtin();
    let rows = (list.len() as u32).div_ceil(cols);
    let mut sheet = tiny_skia::Pixmap::new(cell * cols, cell * rows).unwrap();
    for (i, (_, _, style)) in list.iter().enumerate() {
        let img = render(style).preview(Rgb::new(40, 44, 40), 4, cell);
        let (ox, oy) = (i as u32 % cols * cell, i as u32 / cols * cell);
        for (k, p) in img.chunks(4).enumerate() {
            let (x, y) = (k as u32 % cell, k as u32 / cell);
            sheet.pixels_mut()[((oy + y) * cell * cols + ox + x) as usize] =
                tiny_skia::PremultipliedColorU8::from_rgba(p[0], p[1], p[2], 255).unwrap();
        }
    }
    std::fs::create_dir_all("previews").unwrap();
    sheet.save_png("previews/presets.png").unwrap();
}
