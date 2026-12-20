//! Scopular: a lightweight, anti-cheat-friendly crosshair overlay for Windows.
//! Made by Opifex Studios. MIT licensed.

// No console window in release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod overlay;
#[cfg(windows)]
mod overlay_win;
mod platform;
mod shared;

fn main() {
    #[cfg(windows)]
    {
        platform::set_dpi_aware();
        if !platform::claim_single_instance() {
            return; // the running copy was asked to show its window
        }
    }
    let launched_for_tray = std::env::args().any(|a| a == "--tray");
    let (store, warning) = shared::Store::load();
    store.spawn_saver();
    let start_hidden = launched_for_tray || store.lock().settings.start_in_tray;
    app::run(store.clone(), warning, start_hidden);
    store.save_now();
}
