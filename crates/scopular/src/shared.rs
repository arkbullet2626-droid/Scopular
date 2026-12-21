//! State shared between the settings window (UI thread) and the overlay thread.

use scopular_core::Config;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// The one live copy of the config. Both threads edit it under the lock and
/// call [`Store::mark_dirty`]; a background thread saves it shortly after.
pub struct Store {
    cfg: Mutex<Config>,
    dirty: AtomicBool,
    path: PathBuf,
}

impl Store {
    pub fn load() -> (Arc<Store>, Option<String>) {
        let path = scopular_core::config::config_path();
        let (cfg, warning) = Config::load(&path);
        let store = Arc::new(Store { cfg: Mutex::new(cfg), dirty: AtomicBool::new(false), path });
        // First run: write the defaults so the folder exists for "Open settings folder".
        if !store.path.exists() {
            store.mark_dirty();
        }
        (store, warning)
    }

    /// A store that is never saved to disk.
    #[cfg(all(test, windows))]
    pub fn for_test(cfg: Config) -> Arc<Store> {
        Arc::new(Store { cfg: Mutex::new(cfg), dirty: AtomicBool::new(false), path: PathBuf::new() })
    }

    pub fn lock(&self) -> MutexGuard<'_, Config> {
        // A panic while holding the lock shouldn't brick the app; keep going.
        self.cfg.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Release);
    }

    pub fn save_now(&self) {
        if self.dirty.swap(false, Ordering::AcqRel) {
            let snapshot = self.lock().clone();
            if let Err(e) = snapshot.save(&self.path) {
                eprintln!("Scopular: couldn't save settings: {e}");
                self.mark_dirty();
            }
        }
    }

    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// Saves at most every 600 ms while changes keep coming (slider drags).
    pub fn spawn_saver(self: &Arc<Self>) {
        let store = Arc::downgrade(self);
        std::thread::Builder::new()
            .name("scopular-saver".into())
            .spawn(move || loop {
                std::thread::sleep(Duration::from_millis(600));
                match store.upgrade() {
                    Some(s) => s.save_now(),
                    None => break,
                }
            })
            .expect("spawn saver thread");
    }
}

/// What the overlay reports back to the window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub focused_exe: String,
    pub profile: Option<String>,
    pub crosshair: String,
    pub visible: bool,
    pub fullscreen_warning: Option<String>,
    /// Errors for the toggle / next / previous hotkeys.
    pub hotkey_errors: [Option<String>; 3],
}

#[cfg_attr(not(windows), allow(dead_code))]
pub enum UiEvent {
    Status(Status),
    /// The config was changed outside the window (hotkey or tray menu).
    ConfigChanged,
    ShowWindow,
    Quit,
}

pub type Sink = Arc<dyn Fn(UiEvent) + Send + Sync>;

pub const DISCORD_URL: &str = "https://discord.gg/u6D34HzhQx";
pub const GITHUB_URL: &str = "https://github.com/arkbullet2626-droid/Scopular";
