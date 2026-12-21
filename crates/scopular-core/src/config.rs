//! Everything Scopular saves: crosshairs, game profiles, hotkeys and settings.
//! Stored as JSON in `%AppData%\Opifex\Scopular\config.json`.

use crate::presets;
use crate::style::Style;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

pub const CONFIG_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Crosshair {
    pub id: String,
    pub name: String,
    pub style: Style,
}

impl Default for Crosshair {
    fn default() -> Self {
        Self { id: new_id("xh"), name: "Crosshair".into(), style: Style::default() }
    }
}

/// Per-game behaviour, matched on the focused window's exe name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameProfile {
    pub id: String,
    pub name: String,
    pub exe: String,
    /// Crosshair to show in this game. `None` = use the default crosshair.
    pub crosshair: Option<String>,
    /// Hide the crosshair entirely while this game is focused.
    pub hide: bool,
}

impl Default for GameProfile {
    fn default() -> Self {
        Self { id: new_id("game"), name: String::new(), exe: String::new(), crosshair: None, hide: false }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hotkeys {
    pub toggle: String,
    pub next: String,
    pub prev: String,
}

impl Default for Hotkeys {
    fn default() -> Self {
        Self { toggle: "Ctrl+Alt+F1".into(), next: "Ctrl+Alt+F2".into(), prev: "Ctrl+Alt+F3".into() }
    }
}

/// Which screen the crosshair goes on.
pub const DISPLAY_PRIMARY: &str = "primary";
/// The screen the focused game is on.
pub const DISPLAY_FOLLOW_GAME: &str = "game";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `primary`, `game`, or a Windows display device name like `\\.\DISPLAY2`.
    pub display: String,
    /// Centre on the focused game window instead of the whole screen
    /// (helps windowed-mode games whose window isn't screen-centred).
    pub center_on_window: bool,
    pub offset_x: i32,
    pub offset_y: i32,
    /// Only show the crosshair while a game from the Games list is focused.
    pub only_listed_games: bool,
    pub start_with_windows: bool,
    /// Launch straight to the tray (used for Start with Windows).
    pub start_in_tray: bool,
    /// Warn when a game is in exclusive fullscreen (overlays can't show there).
    pub fullscreen_tips: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            display: DISPLAY_PRIMARY.into(),
            center_on_window: false,
            offset_x: 0,
            offset_y: 0,
            only_listed_games: false,
            start_with_windows: false,
            start_in_tray: false,
            fullscreen_tips: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    /// Master on/off.
    pub enabled: bool,
    /// The default crosshair (used when no game profile picks one).
    pub active: String,
    pub crosshairs: Vec<Crosshair>,
    pub profiles: Vec<GameProfile>,
    pub hotkeys: Hotkeys,
    pub settings: Settings,
}

impl Default for Config {
    fn default() -> Self {
        let crosshairs: Vec<Crosshair> = presets::builtin()
            .into_iter()
            .filter(|(id, ..)| presets::STARTERS.contains(id))
            .map(|(id, name, style)| Crosshair { id: id.into(), name: name.into(), style })
            .collect();
        Self {
            version: CONFIG_VERSION,
            enabled: true,
            active: crosshairs[0].id.clone(),
            crosshairs,
            profiles: Vec::new(),
            hotkeys: Hotkeys::default(),
            settings: Settings::default(),
        }
    }
}

static ID_COUNTER: AtomicU32 = AtomicU32::new(0);

/// A short id that is unique within this config file.
pub fn new_id(prefix: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let n = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{:x}{:x}", nanos & 0xffff_ffff_ffff, n)
}

/// What the overlay should be showing right now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolved {
    pub visible: bool,
    pub crosshair_id: String,
    /// Name of the matched game profile, if any.
    pub profile: Option<String>,
}

/// File name only, lower-case: `C:\\Games\\Foo.EXE` -> `foo.exe`.
fn exe_name(s: &str) -> String {
    s.trim().rsplit(['\\', '/']).next().unwrap_or("").trim().to_ascii_lowercase()
}

/// `pattern` may list several exe names separated by `;` (e.g. a game with a
/// DX11 and a DX12 exe). Matching ignores case and folders.
pub fn exe_matches(pattern: &str, exe: &str) -> bool {
    let exe = exe_name(exe);
    !exe.is_empty() && pattern.split(';').map(exe_name).any(|p| p == exe)
}

fn exe_eq(pattern: &str, exe: &str) -> bool {
    exe_matches(pattern, exe)
}

impl Config {
    pub fn crosshair(&self, id: &str) -> Option<&Crosshair> {
        self.crosshairs.iter().find(|c| c.id == id)
    }

    pub fn crosshair_mut(&mut self, id: &str) -> Option<&mut Crosshair> {
        self.crosshairs.iter_mut().find(|c| c.id == id)
    }

    pub fn profile_for(&self, exe: &str) -> Option<&GameProfile> {
        self.profiles.iter().find(|p| exe_eq(&p.exe, exe))
    }

    /// Decides what to draw given the focused app's exe name.
    /// `own_app_focused` keeps the crosshair visible while editing in Scopular.
    pub fn resolve(&self, focused_exe: Option<&str>, own_app_focused: bool) -> Resolved {
        let profile = focused_exe.and_then(|e| self.profile_for(e));
        let crosshair_id = profile
            .and_then(|p| p.crosshair.clone())
            .filter(|id| self.crosshair(id).is_some())
            .unwrap_or_else(|| self.active.clone());
        let visible = self.enabled
            && match profile {
                Some(p) => !p.hide,
                None => own_app_focused || !self.settings.only_listed_games,
            };
        Resolved { visible, crosshair_id, profile: profile.map(|p| p.name.clone()) }
    }

    /// Steps to the next (`+1`) or previous (`-1`) crosshair. If the focused
    /// game's profile has its own crosshair, that one is changed, so cycling
    /// in-game always changes what you see. Returns the new crosshair's name.
    pub fn cycle(&mut self, focused_exe: Option<&str>, step: i32) -> Option<String> {
        if self.crosshairs.is_empty() {
            return None;
        }
        let n = self.crosshairs.len() as i32;
        let profile_idx = focused_exe.and_then(|e| {
            self.profiles.iter().position(|p| exe_eq(&p.exe, e) && p.crosshair.is_some())
        });
        let current = match profile_idx {
            Some(i) => self.profiles[i].crosshair.clone().unwrap_or_default(),
            None => self.active.clone(),
        };
        let pos = self.crosshairs.iter().position(|c| c.id == current).unwrap_or(0) as i32;
        let next = &self.crosshairs[(pos + step).rem_euclid(n) as usize];
        let (id, name) = (next.id.clone(), next.name.clone());
        match profile_idx {
            Some(i) => self.profiles[i].crosshair = Some(id),
            None => self.active = id,
        }
        Some(name)
    }

    /// Repairs anything a hand edit or older version could have broken.
    pub fn sanitize(&mut self) {
        self.version = CONFIG_VERSION;
        if self.crosshairs.is_empty() {
            self.crosshairs = Config::default().crosshairs;
        }
        let mut seen = std::collections::HashSet::new();
        for c in &mut self.crosshairs {
            if c.id.is_empty() || !seen.insert(c.id.clone()) {
                c.id = new_id("xh");
                seen.insert(c.id.clone());
            }
            if c.name.trim().is_empty() {
                c.name = "Crosshair".into();
            }
            c.style = c.style.sanitized();
        }
        if self.crosshair(&self.active).is_none() {
            self.active = self.crosshairs[0].id.clone();
        }
        let ids: std::collections::HashSet<String> = self.crosshairs.iter().map(|c| c.id.clone()).collect();
        let mut seen = std::collections::HashSet::new();
        for p in &mut self.profiles {
            if p.id.is_empty() || !seen.insert(p.id.clone()) {
                p.id = new_id("game");
                seen.insert(p.id.clone());
            }
            if p.crosshair.as_ref().is_some_and(|id| !ids.contains(id)) {
                p.crosshair = None;
            }
        }
        self.settings.offset_x = self.settings.offset_x.clamp(-500, 500);
        self.settings.offset_y = self.settings.offset_y.clamp(-500, 500);
    }

    /// Makes a library crosshair the default, adding it to the user's list
    /// unless an identical one is already there.
    pub fn use_library(&mut self, name: &str, style: Style) {
        if let Some(c) = self.crosshairs.iter().find(|c| c.style == style) {
            self.active = c.id.clone();
            return;
        }
        let c = Crosshair { id: new_id("xh"), name: name.into(), style };
        self.active = c.id.clone();
        self.crosshairs.push(c);
    }

    /// Removes a crosshair; game profiles using it fall back to the default.
    /// Refuses to delete the last one.
    pub fn delete_crosshair(&mut self, id: &str) -> bool {
        if self.crosshairs.len() <= 1 {
            return false;
        }
        let Some(pos) = self.crosshairs.iter().position(|c| c.id == id) else { return false };
        self.crosshairs.remove(pos);
        if self.active == id {
            self.active = self.crosshairs[pos.min(self.crosshairs.len() - 1)].id.clone();
        }
        for p in &mut self.profiles {
            if p.crosshair.as_deref() == Some(id) {
                p.crosshair = None;
            }
        }
        true
    }

    // ---------- files ----------

    pub fn from_json(text: &str) -> Result<Config, serde_json::Error> {
        let mut cfg: Config = serde_json::from_str(text)?;
        cfg.sanitize();
        Ok(cfg)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("config always serializes")
    }

    /// Loads the config. A missing file gives defaults; a corrupt file is
    /// kept as `config.broken.json` and defaults are used, so the app always starts.
    pub fn load(path: &Path) -> (Config, Option<String>) {
        match std::fs::read_to_string(path) {
            Ok(text) => match Config::from_json(&text) {
                Ok(cfg) => (cfg, None),
                Err(e) => {
                    let backup = path.with_file_name("config.broken.json");
                    let _ = std::fs::rename(path, &backup);
                    (Config::default(), Some(format!("Settings file was damaged ({e}); started fresh. Old file kept as config.broken.json")))
                }
            },
            Err(_) => (Config::default(), None),
        }
    }

    /// Writes atomically (temp file + rename) so a crash never leaves half a file.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, self.to_json())?;
        std::fs::rename(&tmp, path)
    }
}

/// `%AppData%\Opifex\Scopular` on Windows; a local folder elsewhere (dev only).
pub fn data_dir() -> PathBuf {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Opifex")
        .join("Scopular")
}

pub fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_profile(hide: bool, crosshair: Option<&str>) -> Config {
        let mut c = Config::default();
        c.profiles.push(GameProfile {
            name: "Tarkov".into(),
            exe: "EscapeFromTarkov.exe".into(),
            crosshair: crosshair.map(str::to_string),
            hide,
            ..GameProfile::default()
        });
        c
    }

    #[test]
    fn default_config_is_valid() {
        let mut c = Config::default();
        let before = c.clone();
        c.sanitize();
        assert_eq!(c, before);
        assert!(c.crosshairs.len() >= 3);
    }

    #[test]
    fn profile_picks_crosshair_case_insensitively() {
        let c = with_profile(false, Some("dot"));
        let r = c.resolve(Some("C:\\Games\\EFT\\escapefromtarkov.EXE"), false);
        assert!(r.visible);
        assert_eq!(r.crosshair_id, "dot");
        assert_eq!(r.profile.as_deref(), Some("Tarkov"));
        let r = c.resolve(Some("explorer.exe"), false);
        assert_eq!(r.crosshair_id, c.active);
        assert_eq!(r.profile, None);
    }

    #[test]
    fn multi_exe_profiles() {
        assert!(exe_matches("r5apex.exe;r5apex_dx12.exe", "R5Apex_DX12.exe"));
        assert!(exe_matches("r5apex.exe; r5apex_dx12.exe", "D:\\Apex\\r5apex.exe"));
        assert!(!exe_matches("r5apex.exe", "r5apex"));
        assert!(!exe_matches("", ""));
        assert!(!exe_matches(";", "x.exe"));
    }

    #[test]
    fn hide_profile_and_master_switch() {
        let mut c = with_profile(true, None);
        assert!(!c.resolve(Some("EscapeFromTarkov.exe"), false).visible);
        assert!(c.resolve(Some("explorer.exe"), false).visible);
        c.enabled = false;
        assert!(!c.resolve(Some("explorer.exe"), true).visible);
    }

    #[test]
    fn only_listed_games() {
        let mut c = with_profile(false, None);
        c.settings.only_listed_games = true;
        assert!(c.resolve(Some("EscapeFromTarkov.exe"), false).visible);
        assert!(!c.resolve(Some("chrome.exe"), false).visible);
        assert!(c.resolve(Some("Scopular.exe"), true).visible, "visible while editing");
        assert!(!c.resolve(None, false).visible);
    }

    #[test]
    fn cycle_wraps_and_targets_game_profile() {
        let mut c = Config::default();
        let n = c.crosshairs.len();
        let first = c.active.clone();
        for _ in 0..n {
            c.cycle(None, 1);
        }
        assert_eq!(c.active, first, "full loop returns to start");
        c.cycle(None, -1);
        assert_eq!(c.active, c.crosshairs[n - 1].id);

        let mut c = with_profile(false, Some("classic"));
        let active = c.active.clone();
        c.cycle(Some("EscapeFromTarkov.exe"), 1);
        assert_eq!(c.profiles[0].crosshair.as_deref(), Some(c.crosshairs[1].id.as_str()));
        assert_eq!(c.active, active, "default untouched");
    }

    #[test]
    fn deleting_crosshair_repairs_references() {
        let mut c = with_profile(false, Some("dot"));
        c.active = "dot".into();
        assert!(c.delete_crosshair("dot"));
        assert!(c.crosshair(&c.active).is_some());
        assert_eq!(c.profiles[0].crosshair, None);
        while c.crosshairs.len() > 1 {
            let id = c.crosshairs[0].id.clone();
            c.delete_crosshair(&id);
        }
        let id = c.crosshairs[0].id.clone();
        assert!(!c.delete_crosshair(&id), "never deletes the last one");
    }

    #[test]
    fn library_adds_once_then_selects() {
        let mut c = Config::default();
        let n = c.crosshairs.len();
        let (_, name, style) = presets::builtin().into_iter().find(|p| p.0 == "heart").unwrap();
        c.use_library(name, style);
        assert_eq!(c.crosshairs.len(), n + 1);
        let heart = c.active.clone();
        c.active = c.crosshairs[0].id.clone();
        c.use_library(name, style);
        assert_eq!((c.crosshairs.len(), &c.active), (n + 1, &heart));
        assert_eq!(Config::from_json(&c.to_json()).unwrap(), c, "drawn pixels survive saving");
    }

    #[test]
    fn json_round_trip_and_repair() {
        let c = with_profile(false, Some("dot"));
        let back = Config::from_json(&c.to_json()).unwrap();
        assert_eq!(back, c);

        let broken = r#"{"active":"nope","crosshairs":[{"id":"a","name":""},{"id":"a","name":"dup"}],
            "profiles":[{"exe":"x.exe","crosshair":"gone"}]}"#;
        let c = Config::from_json(broken).unwrap();
        assert_eq!(c.active, "a");
        assert_ne!(c.crosshairs[0].id, c.crosshairs[1].id);
        assert_eq!(c.crosshairs[0].name, "Crosshair");
        assert_eq!(c.profiles[0].crosshair, None);
        assert!(!c.profiles[0].id.is_empty());
    }

    #[test]
    fn save_and_load_files() {
        let dir = std::env::temp_dir().join(format!("scopular-test-{}", new_id("t")));
        let path = dir.join("config.json");
        let (c, warn) = Config::load(&path);
        assert!(warn.is_none());
        c.save(&path).unwrap();
        assert_eq!(Config::load(&path).0, c);
        std::fs::write(&path, "{ not json").unwrap();
        let (c2, warn) = Config::load(&path);
        assert!(warn.is_some());
        assert_eq!(c2, Config::default());
        assert!(dir.join("config.broken.json").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
