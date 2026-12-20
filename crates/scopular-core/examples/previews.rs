//! Writes a contact sheet of every built-in crosshair to previews/presets.png.
//! Run: cargo run -p scopular-core --example previews
use scopular_core::{presets, render, Rgb};

fn main() {
    let cell = 120u32;
    let list = presets::builtin();
    let bgs = [Rgb::new(40, 44, 40), Rgb::new(200, 205, 210)];
    let w = cell * list.len() as u32;
    let h = cell * bgs.len() as u32;
    let mut sheet = tiny_skia::Pixmap::new(w, h).unwrap();
    for (row, bg) in bgs.iter().enumerate() {
        for (col, (_, _, style)) in list.iter().enumerate() {
            let img = render(style).preview(*bg, 4, cell);
            for y in 0..cell {
                for x in 0..cell {
                    let i = ((y * cell + x) * 4) as usize;
                    let px = tiny_skia::PremultipliedColorU8::from_rgba(img[i], img[i + 1], img[i + 2], 255).unwrap();
                    let (sx, sy) = (col as u32 * cell + x, row as u32 * cell + y);
                    sheet.pixels_mut()[(sy * w + sx) as usize] = px;
                }
            }
        }
    }
    std::fs::create_dir_all("previews").unwrap();
    sheet.save_png("previews/presets.png").unwrap();
    println!("{}", list.iter().map(|p| p.1).collect::<Vec<_>>().join(" | "));
}
