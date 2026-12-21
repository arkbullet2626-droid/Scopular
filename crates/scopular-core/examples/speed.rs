//! Times the renderer on a worst-case crosshair. Run with --release.
#![allow(clippy::field_reassign_with_default)]
use scopular_core::style::*;
fn main() {
    let mut s = Style::default();
    s.inner = Lines { enabled: true, length: 100, thickness: 20, gap: 100, opacity: 1.0, arms: Arms::default() };
    s.outer = Lines { enabled: true, length: 100, thickness: 20, gap: 100, opacity: 1.0, arms: Arms::default() };
    s.circle = Circle { enabled: true, radius: 100, thickness: 20, opacity: 1.0 };
    s.dot = Dot { enabled: true, size: 20, round: true, opacity: 1.0 };
    s.rotation = 30.0;
    let t = std::time::Instant::now();
    let r = scopular_core::render(&s);
    println!("worst case {}x{} in {:?}", r.size, r.size, t.elapsed());
    let t = std::time::Instant::now();
    for (_, _, st) in scopular_core::presets::builtin() { scopular_core::render(&st); }
    println!("all built-ins in {:?}", t.elapsed());
}
