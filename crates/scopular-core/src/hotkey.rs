//! Global hotkeys stored as text like `Ctrl+Alt+F1`.

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// Canonical key name from [`KEYS`].
    pub key: String,
}

/// `(canonical name, Windows virtual-key code)`.
pub const KEYS: &[(&str, u32)] = &[
    ("F1", 0x70), ("F2", 0x71), ("F3", 0x72), ("F4", 0x73), ("F5", 0x74), ("F6", 0x75),
    ("F7", 0x76), ("F8", 0x77), ("F9", 0x78), ("F10", 0x79), ("F11", 0x7A), ("F12", 0x7B),
    ("F13", 0x7C), ("F14", 0x7D), ("F15", 0x7E), ("F16", 0x7F), ("F17", 0x80), ("F18", 0x81),
    ("F19", 0x82), ("F20", 0x83), ("F21", 0x84), ("F22", 0x85), ("F23", 0x86), ("F24", 0x87),
    ("Insert", 0x2D), ("Delete", 0x2E), ("Home", 0x24), ("End", 0x23),
    ("PageUp", 0x21), ("PageDown", 0x22),
    ("Left", 0x25), ("Up", 0x26), ("Right", 0x27), ("Down", 0x28),
    ("Pause", 0x13), ("ScrollLock", 0x91),
    ("Numpad0", 0x60), ("Numpad1", 0x61), ("Numpad2", 0x62), ("Numpad3", 0x63), ("Numpad4", 0x64),
    ("Numpad5", 0x65), ("Numpad6", 0x66), ("Numpad7", 0x67), ("Numpad8", 0x68), ("Numpad9", 0x69),
    ("NumpadMultiply", 0x6A), ("NumpadAdd", 0x6B), ("NumpadSubtract", 0x6D),
    ("NumpadDecimal", 0x6E), ("NumpadDivide", 0x6F),
    ("Space", 0x20),
    ("`", 0xC0), ("-", 0xBD), ("=", 0xBB), ("[", 0xDB), ("]", 0xDD), ("\\", 0xDC),
    (";", 0xBA), ("'", 0xDE), (",", 0xBC), (".", 0xBE), ("/", 0xBF),
    ("A", 0x41), ("B", 0x42), ("C", 0x43), ("D", 0x44), ("E", 0x45), ("F", 0x46), ("G", 0x47),
    ("H", 0x48), ("I", 0x49), ("J", 0x4A), ("K", 0x4B), ("L", 0x4C), ("M", 0x4D), ("N", 0x4E),
    ("O", 0x4F), ("P", 0x50), ("Q", 0x51), ("R", 0x52), ("S", 0x53), ("T", 0x54), ("U", 0x55),
    ("V", 0x56), ("W", 0x57), ("X", 0x58), ("Y", 0x59), ("Z", 0x5A),
    ("0", 0x30), ("1", 0x31), ("2", 0x32), ("3", 0x33), ("4", 0x34),
    ("5", 0x35), ("6", 0x36), ("7", 0x37), ("8", 0x38), ("9", 0x39),
];

/// Canonical spelling of a key name, accepting any case.
pub fn canonical_key(name: &str) -> Option<&'static str> {
    KEYS.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(k, _)| *k)
}

pub fn vk_code(name: &str) -> Option<u32> {
    KEYS.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| *v)
}

/// Keys that are fine to bind with no modifier (they don't type text).
fn standalone_ok(key: &str) -> bool {
    let k = key.to_ascii_uppercase();
    (k.starts_with('F') && k.len() > 1 && k[1..].chars().all(|c| c.is_ascii_digit()))
        || matches!(key, "Insert" | "Home" | "End" | "PageUp" | "PageDown" | "Pause" | "ScrollLock")
        || key.starts_with("Numpad")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HotkeyError {
    Empty,
    UnknownKey(String),
    NeedsModifier(String),
}

impl fmt::Display for HotkeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HotkeyError::Empty => write!(f, "no key set"),
            HotkeyError::UnknownKey(k) => write!(f, "unknown key \"{k}\""),
            HotkeyError::NeedsModifier(k) => write!(f, "{k} needs Ctrl, Alt or Shift so it doesn't block typing"),
        }
    }
}

impl Hotkey {
    pub fn parse(text: &str) -> Result<Hotkey, HotkeyError> {
        let mut hk = Hotkey::default();
        let text = text.trim();
        if text.is_empty() {
            return Err(HotkeyError::Empty);
        }
        // Split on '+', but allow the key itself to be "+"-less punctuation.
        for part in text.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => hk.ctrl = true,
                "alt" => hk.alt = true,
                "shift" => hk.shift = true,
                "win" | "windows" | "meta" | "super" => hk.win = true,
                _ => {
                    let k = canonical_key(part).ok_or_else(|| HotkeyError::UnknownKey(part.to_string()))?;
                    hk.key = k.to_string();
                }
            }
        }
        if hk.key.is_empty() {
            return Err(HotkeyError::Empty);
        }
        if !(hk.ctrl || hk.alt || hk.win) && !standalone_ok(&hk.key) {
            return Err(HotkeyError::NeedsModifier(hk.key));
        }
        Ok(hk)
    }

    pub fn vk(&self) -> u32 {
        vk_code(&self.key).unwrap_or(0)
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts: Vec<&str> = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.win {
            parts.push("Win");
        }
        parts.push(&self.key);
        write!(f, "{}", parts.join("+"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let hk = Hotkey::parse("ctrl + alt + f1").unwrap();
        assert!(hk.ctrl && hk.alt && !hk.shift);
        assert_eq!(hk.to_string(), "Ctrl+Alt+F1");
        assert_eq!(hk.vk(), 0x70);
    }

    #[test]
    fn plain_letters_need_a_modifier() {
        assert_eq!(Hotkey::parse("X"), Err(HotkeyError::NeedsModifier("X".into())));
        assert_eq!(Hotkey::parse("Shift+X"), Err(HotkeyError::NeedsModifier("X".into())));
        assert!(Hotkey::parse("Alt+X").is_ok());
        assert!(Hotkey::parse("F8").is_ok());
        assert!(Hotkey::parse("Numpad5").is_ok());
    }

    #[test]
    fn rejects_unknown() {
        assert!(matches!(Hotkey::parse("Ctrl+Banana"), Err(HotkeyError::UnknownKey(_))));
        assert_eq!(Hotkey::parse("Ctrl+"), Err(HotkeyError::Empty));
        assert_eq!(Hotkey::parse(""), Err(HotkeyError::Empty));
    }
}
