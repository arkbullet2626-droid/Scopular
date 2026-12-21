//! Built-in crosshairs and the list of known games.

use crate::pixels::PixelGrid;
use crate::style::*;

/// Ids of the library crosshairs a new user starts with.
pub const STARTERS: &[&str] = &["classic", "dot", "plus-dot", "circle-dot"];

/// The crosshair library shown on the Presets tab. `(id, name, style)`.
pub fn builtin() -> Vec<(&'static str, &'static str, Style)> {
    let green = Rgb::new(0, 255, 0);
    let cyan = Rgb::new(0, 255, 255);
    let yellow = Rgb::new(255, 255, 0);
    let white = Rgb::new(255, 255, 255);
    let magenta = Rgb::new(255, 0, 255);
    let red = Rgb::new(255, 40, 40);
    let amber = Rgb::new(0xF2, 0xB5, 0x44);
    let off = Lines { enabled: false, ..Lines::default() };
    let thin_outline = Outline { enabled: true, thickness: 1, color: Rgb::new(0, 0, 0), opacity: 0.8 };

    vec![
        ("classic", "Classic", Style {
            color: green,
            inner: Lines { enabled: true, length: 6, thickness: 2, gap: 3, opacity: 1.0, arms: Arms::default() },
            outer: off,
            outline: thin_outline,
            ..Style::default()
        }),
        ("dot", "Tiny dot", Style {
            color: cyan,
            dot: Dot { enabled: true, size: 2, round: false, opacity: 1.0 },
            inner: off,
            outer: off,
            outline: thin_outline,
            ..Style::default()
        }),
        ("round-dot", "Round dot", Style {
            color: amber,
            dot: Dot { enabled: true, size: 5, round: true, opacity: 1.0 },
            inner: off,
            outer: off,
            outline: thin_outline,
            ..Style::default()
        }),
        ("tight-plus", "Tight plus", Style {
            color: cyan,
            inner: Lines { enabled: true, length: 4, thickness: 1, gap: 1, opacity: 1.0, arms: Arms::default() },
            outer: off,
            outline: thin_outline,
            ..Style::default()
        }),
        ("plus-dot", "Plus + dot", Style {
            color: yellow,
            dot: Dot { enabled: true, size: 2, round: false, opacity: 1.0 },
            inner: Lines { enabled: true, length: 5, thickness: 2, gap: 4, opacity: 1.0, arms: Arms::default() },
            outer: off,
            outline: thin_outline,
            ..Style::default()
        }),
        ("t-shape", "T-shape", Style {
            color: green,
            inner: Lines {
                enabled: true, length: 7, thickness: 2, gap: 3, opacity: 1.0,
                arms: Arms { top: false, ..Arms::default() },
            },
            outer: off,
            outline: thin_outline,
            ..Style::default()
        }),
        ("x-shape", "X-shape", Style {
            color: white,
            inner: Lines { enabled: true, length: 6, thickness: 2, gap: 3, opacity: 1.0, arms: Arms::default() },
            outer: off,
            outline: thin_outline,
            rotation: 45.0,
            ..Style::default()
        }),
        ("circle-dot", "Circle + dot", Style {
            color: magenta,
            dot: Dot { enabled: true, size: 2, round: false, opacity: 1.0 },
            inner: off,
            outer: off,
            circle: Circle { enabled: true, radius: 10, thickness: 1, opacity: 0.9 },
            outline: thin_outline,
            ..Style::default()
        }),
        ("double", "Double lines", Style {
            color: green,
            inner: Lines { enabled: true, length: 4, thickness: 2, gap: 3, opacity: 1.0, arms: Arms::default() },
            outer: Lines { enabled: true, length: 4, thickness: 2, gap: 11, opacity: 0.55, arms: Arms::default() },
            outline: thin_outline,
            ..Style::default()
        }),
        ("wide-cross", "Wide cross", Style {
            color: white,
            inner: Lines { enabled: true, length: 10, thickness: 2, gap: 9, opacity: 1.0, arms: Arms::default() },
            outer: off,
            outline: thin_outline,
            ..Style::default()
        }),
        ("solid-plus", "Solid plus", Style {
            color: green,
            inner: Lines { enabled: true, length: 5, thickness: 2, gap: 0, opacity: 1.0, arms: Arms::default() },
            outer: off,
            outline: thin_outline,
            ..Style::default()
        }),
        ("ring", "Ring", Style {
            color: cyan,
            inner: off,
            outer: off,
            circle: Circle { enabled: true, radius: 7, thickness: 2, opacity: 1.0 },
            outline: thin_outline,
            ..Style::default()
        }),
        ("ring-cross", "Ring + lines", Style {
            color: green,
            inner: Lines { enabled: true, length: 5, thickness: 2, gap: 9, opacity: 1.0, arms: Arms::default() },
            outer: off,
            circle: Circle { enabled: true, radius: 8, thickness: 1, opacity: 1.0 },
            outline: thin_outline,
            ..Style::default()
        }),
        ("sides", "Side bars", Style {
            color: cyan,
            dot: Dot { enabled: true, size: 2, round: false, opacity: 1.0 },
            inner: Lines {
                enabled: true, length: 8, thickness: 2, gap: 5, opacity: 1.0,
                arms: Arms { top: false, bottom: false, ..Arms::default() },
            },
            outer: off,
            outline: thin_outline,
            ..Style::default()
        }),
        drawn("brackets", "Brackets", green, &[
            "####......####",
            "####......####",
            "##..........##",
            "##..........##",
            "..............",
            "..............",
            "......##......",
            "......##......",
            "..............",
            "..............",
            "##..........##",
            "##..........##",
            "####......####",
            "####......####",
        ]),
        drawn("box", "Box", white, &[
            "##########",
            "##########",
            "##......##",
            "##......##",
            "##......##",
            "##......##",
            "##......##",
            "##......##",
            "##########",
            "##########",
        ]),
        drawn("diamond", "Diamond", magenta, &[
            ".....##.....",
            "....####....",
            "...##..##...",
            "..##....##..",
            ".##......##.",
            "##........##",
            "##........##",
            ".##......##.",
            "..##....##..",
            "...##..##...",
            "....####....",
            ".....##.....",
        ]),
        // The tip is the aim point.
        drawn("chevron", "Chevron", red, &[
            "..............",
            "..............",
            "..............",
            "..............",
            "..............",
            "..............",
            "..............",
            "......##......",
            ".....####.....",
            "....######....",
            "...###..###...",
            "..###....###..",
            ".###......###.",
            "###........###",
        ]),
        drawn("triangle", "Triangle", yellow, &[
            "............",
            "............",
            "............",
            "............",
            "............",
            "............",
            ".....##.....",
            "....####....",
            "....####....",
            "...######...",
            "...######...",
            "..########..",
        ]),
        drawn("four-dots", "Four dots", cyan, &[
            "....##....",
            "....##....",
            "..........",
            "..........",
            "##......##",
            "##......##",
            "..........",
            "..........",
            "....##....",
            "....##....",
        ]),
        drawn("clover", "Clover", green, &[
            ".###..###.",
            "####..####",
            "####..####",
            ".###..###.",
            "..........",
            "..........",
            ".###..###.",
            "####..####",
            "####..####",
            ".###..###.",
        ]),
        drawn("heart", "Heart", red, &[
            ".###..###.",
            "##########",
            "##########",
            "##########",
            ".########.",
            ".########.",
            "..######..",
            "...####...",
            "....##....",
            "..........",
        ]),
        drawn("smile", "Smile", yellow, &[
            "..............",
            "...##....##...",
            "...##....##...",
            "...##....##...",
            "..............",
            "..............",
            "......##......",
            "......##......",
            "..............",
            ".##........##.",
            ".###......###.",
            "..##########..",
            "....######....",
            "..............",
        ]),
        drawn("star", "Star", amber, &[
            "......##......",
            "......##......",
            ".....####.....",
            ".....####.....",
            "....######....",
            "..##########..",
            "##############",
            "##############",
            "..##########..",
            "....######....",
            ".....####.....",
            ".....####.....",
            "......##......",
            "......##......",
        ]),
    ]
}

fn drawn(id: &'static str, name: &'static str, color: Rgb, art: &[&str]) -> (&'static str, &'static str, Style) {
    let pixels = PixelGrid::from_art(24, art);
    (id, name, Style { color, custom: true, pixels, ..Style::default() })
}

/// Games people are likely to add. Exe names are compared case-insensitively.
/// `(display name, exe names)`.
pub const KNOWN_GAMES: &[(&str, &[&str])] = &[
    ("Escape from Tarkov", &["EscapeFromTarkov.exe", "EscapeFromTarkov_BE.exe"]),
    ("Valorant", &["VALORANT-Win64-Shipping.exe"]),
    ("Overwatch 2", &["Overwatch.exe"]),
    ("Apex Legends", &["r5apex.exe", "r5apex_dx12.exe"]),
    ("Counter-Strike 2", &["cs2.exe"]),
    ("Fortnite", &["FortniteClient-Win64-Shipping.exe"]),
    ("Rust", &["RustClient.exe"]),
    ("Rainbow Six Siege", &["RainbowSix.exe", "RainbowSix_Vulkan.exe"]),
    ("PUBG: Battlegrounds", &["TslGame.exe"]),
    ("Marvel Rivals", &["Marvel-Win64-Shipping.exe"]),
    ("Call of Duty", &["cod.exe"]),
    ("Hunt: Showdown 1896", &["HuntGame.exe"]),
    ("The Finals", &["Discovery.exe"]),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_ids_and_names_are_unique_and_starters_exist() {
        let lib = builtin();
        for (i, a) in lib.iter().enumerate() {
            assert!(!a.2.is_empty(), "{} draws nothing", a.0);
            assert_eq!(a.2, a.2.sanitized(), "{} is out of range", a.0);
            for b in &lib[i + 1..] {
                assert!(a.0 != b.0 && a.1 != b.1 && a.2 != b.2, "{} duplicates {}", a.0, b.0);
            }
        }
        assert!(STARTERS.iter().all(|s| lib.iter().any(|l| l.0 == *s)));
    }
}
