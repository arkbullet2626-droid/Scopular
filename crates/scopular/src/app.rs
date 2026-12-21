//! The settings window: connects the Slint UI to the config and the overlay.
#![allow(clippy::missing_const_for_thread_local)] // false positive: already const

slint::include_modules!();

use crate::overlay::Overlay;
use crate::platform::{self, MonitorInfo, RunningApp};
use crate::shared::{Status, Store, UiEvent, DISCORD_URL, GITHUB_URL};
use scopular_core::config::{exe_matches, new_id, DISPLAY_FOLLOW_GAME, DISPLAY_PRIMARY};
use scopular_core::presets::KNOWN_GAMES;
use scopular_core::style::{Arms, Circle, Dot, Lines, Outline};
use scopular_core::{render, Config, Crosshair, GameProfile, Hotkey, Rgb, Style};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

const PREVIEW_BGS: [Rgb; 4] = [
    Rgb::new(0x28, 0x2C, 0x28),
    Rgb::new(0xCD, 0xD0, 0xD4),
    Rgb::new(0x46, 0x6E, 0x32),
    Rgb::new(0x78, 0xAA, 0xDC),
];
const THUMB_BG: Rgb = Rgb::new(0x10, 0x24, 0x3F);

struct Ctx {
    ui: slint::Weak<AppWindow>,
    store: Arc<Store>,
    overlay: RefCell<Option<Overlay>>,
    presets: Rc<VecModel<PresetItem>>,
    preview_bg: RefCell<usize>,
    preview_zoom: RefCell<u32>,
    running: RefCell<Vec<RunningApp>>,
    monitors: RefCell<Vec<MonitorInfo>>,
    status: RefCell<Status>,
    /// Hotkey errors found before registering (bad key, duplicate).
    hk_local_errors: RefCell<[String; 3]>,
    notice_timer: slint::Timer,
    told_about_tray: RefCell<bool>,
}

thread_local! {
    static CTX: RefCell<Option<Rc<Ctx>>> = const { RefCell::new(None) };
}

fn ctx() -> Rc<Ctx> {
    CTX.with(|c| c.borrow().clone().expect("app context set before use"))
}

// ───────────── conversions ─────────────

fn color(c: Rgb) -> slint::Color {
    slint::Color::from_rgb_u8(c.r, c.g, c.b)
}

fn rgb(c: slint::Color) -> Rgb {
    Rgb::new(c.red(), c.green(), c.blue())
}

fn pct(v: f32) -> i32 {
    (v * 100.0).round() as i32
}

fn frac(v: i32) -> f32 {
    v.clamp(0, 100) as f32 / 100.0
}

fn to_x(s: &Style) -> XStyle {
    XStyle {
        color: color(s.color),
        color_hex: s.color.to_hex().into(),
        opacity: pct(s.opacity),
        rotation: s.rotation.round() as i32,
        inner_enabled: s.inner.enabled,
        inner_length: s.inner.length as i32,
        inner_thickness: s.inner.thickness as i32,
        inner_gap: s.inner.gap as i32,
        inner_opacity: pct(s.inner.opacity),
        arm_top: s.inner.arms.top,
        arm_bottom: s.inner.arms.bottom,
        arm_left: s.inner.arms.left,
        arm_right: s.inner.arms.right,
        dot_enabled: s.dot.enabled,
        dot_size: s.dot.size as i32,
        dot_round: s.dot.round,
        dot_opacity: pct(s.dot.opacity),
        outer_enabled: s.outer.enabled,
        outer_length: s.outer.length as i32,
        outer_thickness: s.outer.thickness as i32,
        outer_gap: s.outer.gap as i32,
        outer_opacity: pct(s.outer.opacity),
        circle_enabled: s.circle.enabled,
        circle_radius: s.circle.radius as i32,
        circle_thickness: s.circle.thickness as i32,
        circle_opacity: pct(s.circle.opacity),
        outline_enabled: s.outline.enabled,
        outline_thickness: s.outline.thickness as i32,
        outline_opacity: pct(s.outline.opacity),
        outline_color: color(s.outline.color),
        outline_hex: s.outline.color.to_hex().into(),
    }
}

fn from_x(x: &XStyle, base: &Style) -> Style {
    let u = |v: i32| v.max(0) as u32;
    Style {
        color: rgb(x.color),
        opacity: frac(x.opacity),
        rotation: x.rotation as f32,
        inner: Lines {
            enabled: x.inner_enabled,
            length: u(x.inner_length),
            thickness: u(x.inner_thickness),
            gap: u(x.inner_gap),
            opacity: frac(x.inner_opacity),
            arms: Arms { top: x.arm_top, bottom: x.arm_bottom, left: x.arm_left, right: x.arm_right },
        },
        dot: Dot { enabled: x.dot_enabled, size: u(x.dot_size), round: x.dot_round, opacity: frac(x.dot_opacity) },
        outer: Lines {
            enabled: x.outer_enabled,
            length: u(x.outer_length),
            thickness: u(x.outer_thickness),
            gap: u(x.outer_gap),
            opacity: frac(x.outer_opacity),
            arms: base.outer.arms,
        },
        circle: Circle {
            enabled: x.circle_enabled,
            radius: u(x.circle_radius),
            thickness: u(x.circle_thickness),
            opacity: frac(x.circle_opacity),
        },
        outline: Outline {
            enabled: x.outline_enabled,
            thickness: u(x.outline_thickness),
            color: rgb(x.outline_color),
            opacity: frac(x.outline_opacity),
        },
    }
    .sanitized()
}

fn image(rgba: &[u8], w: u32, h: u32) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(rgba, w, h))
}

fn thumb(style: &Style) -> Image {
    let r = render(style);
    let zoom = if r.size <= 15 { 2 } else { 1 };
    image(&r.preview(THUMB_BG, zoom, 32), 32, 32)
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

fn strings(v: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    model(v.into_iter().map(SharedString::from).collect())
}

// ───────────── refreshers ─────────────

impl Ctx {
    fn ui(&self) -> AppWindow {
        self.ui.upgrade().expect("window alive")
    }

    fn changed(&self) {
        self.store.mark_dirty();
        if let Some(o) = self.overlay.borrow().as_ref() {
            o.refresh();
        }
    }

    fn notice(&self, text: &str) {
        let ui = self.ui();
        ui.set_notice(text.into());
        let weak = self.ui.clone();
        self.notice_timer.start(slint::TimerMode::SingleShot, std::time::Duration::from_secs(5), move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_notice("".into());
            }
        });
    }

    fn refresh_all(&self) {
        let cfg = self.store.lock().clone();
        let ui = self.ui();
        ui.set_enabled(cfg.enabled);
        self.refresh_presets(&cfg);
        self.refresh_games(&cfg);
        self.refresh_hotkeys(&cfg);
        self.refresh_settings(&cfg);
        self.refresh_status(&cfg);
    }

    fn refresh_presets(&self, cfg: &Config) {
        let ui = self.ui();
        let items: Vec<PresetItem> = cfg
            .crosshairs
            .iter()
            .map(|c| PresetItem { name: c.name.clone().into(), thumb: thumb(&c.style), is_default: c.id == cfg.active })
            .collect();
        self.presets.set_vec(items);
        let idx = cfg.crosshairs.iter().position(|c| c.id == cfg.active).unwrap_or(0);
        ui.set_selected(idx as i32);
        if let Some(c) = cfg.crosshair(&cfg.active) {
            ui.set_preset_name(c.name.clone().into());
            ui.set_xstyle(to_x(&c.style));
            self.refresh_previews(&c.style);
        }
    }

    fn refresh_previews(&self, style: &Style) {
        let ui = self.ui();
        let bg = PREVIEW_BGS[*self.preview_bg.borrow()];
        let zoom = *self.preview_zoom.borrow();
        let r = render(style);
        ui.set_mixed_parity(scopular_core::render::mixed_parity(style));
        ui.set_preview_big(image(&r.preview(bg, zoom, 220), 220, 220));
        ui.set_preview_small(image(&r.preview(bg, 1, 64), 64, 64));
        ui.set_preview_bg(*self.preview_bg.borrow() as i32);
        ui.set_preview_zoom(zoom as i32);
    }

    fn refresh_games(&self, cfg: &Config) {
        let ui = self.ui();
        let choices = std::iter::once("Default crosshair".to_string())
            .chain(cfg.crosshairs.iter().map(|c| c.name.clone()));
        ui.set_crosshair_choices(strings(choices));
        let games: Vec<GameItem> = cfg
            .profiles
            .iter()
            .map(|p| GameItem {
                name: p.name.clone().into(),
                exe: p.exe.replace(';', ", ").into(),
                crosshair_index: p
                    .crosshair
                    .as_ref()
                    .and_then(|id| cfg.crosshairs.iter().position(|c| &c.id == id))
                    .map(|i| i as i32 + 1)
                    .unwrap_or(0),
                hide: p.hide,
            })
            .collect();
        ui.set_games(model(games));
        ui.set_known_games(strings(KNOWN_GAMES.iter().map(|(n, _)| n.to_string())));
        let running = self.running.borrow();
        ui.set_running_apps(strings(running.iter().map(|a| {
            if a.title.is_empty() || a.title.eq_ignore_ascii_case(a.exe.trim_end_matches(".exe")) {
                a.exe.clone()
            } else {
                format!("{}  ({})", a.exe, a.title)
            }
        })));
        if ui.get_running_pick() >= running.len() as i32 {
            ui.set_running_pick(0);
        }
    }

    fn refresh_hotkeys(&self, cfg: &Config) {
        let ui = self.ui();
        ui.set_hk_toggle(cfg.hotkeys.toggle.clone().into());
        ui.set_hk_next(cfg.hotkeys.next.clone().into());
        ui.set_hk_prev(cfg.hotkeys.prev.clone().into());
        let local = self.hk_local_errors.borrow();
        let remote = &self.status.borrow().hotkey_errors;
        let errs: Vec<String> = (0..3)
            .map(|i| if !local[i].is_empty() { local[i].clone() } else { remote[i].clone().unwrap_or_default() })
            .collect();
        ui.set_hk_errors(strings(errs));
    }

    fn refresh_settings(&self, cfg: &Config) {
        let ui = self.ui();
        let monitors = self.monitors.borrow();
        let mut labels = vec!["Primary screen".to_string(), "The screen the game is on".to_string()];
        labels.extend(monitors.iter().enumerate().map(|(i, m)| {
            format!("Screen {} · {}×{}{}", i + 1, m.width, m.height, if m.primary { " (primary)" } else { "" })
        }));
        let idx = match cfg.settings.display.as_str() {
            DISPLAY_PRIMARY => 0,
            DISPLAY_FOLLOW_GAME => 1,
            dev => match monitors.iter().position(|m| m.device.eq_ignore_ascii_case(dev)) {
                Some(i) => i + 2,
                None => {
                    labels.push(format!("{dev} (not connected, using primary)"));
                    labels.len() - 1
                }
            },
        };
        ui.set_displays(strings(labels));
        ui.set_display_index(idx as i32);
        let s = &cfg.settings;
        ui.set_center_on_window(s.center_on_window);
        ui.set_offset_x(s.offset_x);
        ui.set_offset_y(s.offset_y);
        ui.set_only_listed(s.only_listed_games);
        ui.set_start_with_windows(s.start_with_windows);
        ui.set_start_in_tray(s.start_in_tray);
        ui.set_fullscreen_tips(s.fullscreen_tips);
    }

    fn refresh_status(&self, cfg: &Config) {
        let ui = self.ui();
        let s = self.status.borrow();
        let exe = if s.focused_exe.is_empty() { "nothing".to_string() } else { s.focused_exe.clone() };
        let line = if s.visible {
            let mut t = format!("Showing “{}”", s.crosshair);
            if let Some(p) = &s.profile {
                t.push_str(&format!(" · {p} profile"));
            }
            t.push_str(&format!(" · Focused: {exe}"));
            t
        } else if !cfg.enabled {
            let hk = if cfg.hotkeys.toggle.is_empty() { String::new() } else { format!(" (or press {})", cfg.hotkeys.toggle) };
            format!("Crosshair is off. Click Crosshair OFF to turn it on{hk}.")
        } else if let Some(p) = s.profile.as_ref().filter(|_| cfg.profile_for(&s.focused_exe).is_some_and(|g| g.hide)) {
            format!("Hidden while {p} is focused (set to Hide on the Games tab)")
        } else if cfg.settings.only_listed_games {
            format!("Hidden: {exe} isn't on your Games list")
        } else {
            "Crosshair hidden".to_string()
        };
        ui.set_status_line(line.into());
        ui.set_warning(s.fullscreen_warning.clone().unwrap_or_default().into());
        let focused = match (&s.profile, s.focused_exe.is_empty()) {
            (_, true) => "Nothing is focused.".to_string(),
            (Some(p), false) => format!("{} is focused, using the {p} profile.", s.focused_exe),
            (None, false) => format!("{} is focused. It isn't on your list, so the default crosshair is used.", s.focused_exe),
        };
        ui.set_focused_text(focused.into());
    }

    /// Applies a change to the active crosshair's style from the window.
    fn apply_style(&self, x: &XStyle) {
        let style = {
            let mut cfg = self.store.lock();
            let active = cfg.active.clone();
            let Some(c) = cfg.crosshair_mut(&active) else { return };
            c.style = from_x(x, &c.style);
            c.style
        };
        self.changed();
        self.refresh_previews(&style);
        let ui = self.ui();
        let row = ui.get_selected() as usize;
        if let Some(mut item) = self.presets.row_data(row) {
            item.thumb = thumb(&style);
            self.presets.set_row_data(row, item);
        }
        // Keep the window's copy in canonical (clamped) form.
        let canon = to_x(&style);
        if canon != *x {
            ui.set_xstyle(canon);
        }
    }

    fn handle_event(&self, ev: UiEvent) {
        match ev {
            UiEvent::Status(s) => {
                *self.status.borrow_mut() = s;
                let cfg = self.store.lock().clone();
                self.refresh_status(&cfg);
                self.refresh_hotkeys(&cfg);
            }
            UiEvent::ConfigChanged => self.refresh_all(),
            UiEvent::ShowWindow => self.show_window(),
            UiEvent::Quit => {
                let _ = slint::quit_event_loop();
            }
        }
    }

    fn show_window(&self) {
        let ui = self.ui();
        // Pick up screens plugged in since last time.
        *self.monitors.borrow_mut() = platform::monitors();
        self.refresh_all();
        let _ = ui.show();
        use slint::winit_030::WinitWindowAccessor;
        ui.window().with_winit_window(|w| {
            w.set_minimized(false);
            w.focus_window();
        });
    }
}

// ───────────── key names from the hotkey box ─────────────

fn key_name(text: &str) -> Option<String> {
    use slint::platform::Key;
    let named: &[(Key, &str)] = &[
        (Key::F1, "F1"), (Key::F2, "F2"), (Key::F3, "F3"), (Key::F4, "F4"), (Key::F5, "F5"), (Key::F6, "F6"),
        (Key::F7, "F7"), (Key::F8, "F8"), (Key::F9, "F9"), (Key::F10, "F10"), (Key::F11, "F11"), (Key::F12, "F12"),
        (Key::F13, "F13"), (Key::F14, "F14"), (Key::F15, "F15"), (Key::F16, "F16"), (Key::F17, "F17"), (Key::F18, "F18"),
        (Key::F19, "F19"), (Key::F20, "F20"), (Key::F21, "F21"), (Key::F22, "F22"), (Key::F23, "F23"), (Key::F24, "F24"),
        (Key::Insert, "Insert"), (Key::Home, "Home"), (Key::End, "End"),
        (Key::PageUp, "PageUp"), (Key::PageDown, "PageDown"),
        (Key::UpArrow, "Up"), (Key::DownArrow, "Down"), (Key::LeftArrow, "Left"), (Key::RightArrow, "Right"),
        (Key::Pause, "Pause"), (Key::ScrollLock, "ScrollLock"), (Key::Space, "Space"),
    ];
    for (k, name) in named {
        if SharedString::from(*k).as_str() == text {
            return Some(name.to_string());
        }
    }
    let mut chars = text.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    // Ctrl+letter can arrive as a control character (Ctrl+A = 0x01).
    let c = match c as u32 {
        1..=26 => (b'A' + (c as u8 - 1)) as char,
        _ => c,
    };
    // Shift+digit/punctuation arrives as the shifted symbol; map back to the key.
    const SHIFTED: &[(char, char)] = &[
        ('!', '1'), ('@', '2'), ('#', '3'), ('$', '4'), ('%', '5'), ('^', '6'), ('&', '7'), ('*', '8'),
        ('(', '9'), (')', '0'), ('_', '-'), ('+', '='), ('{', '['), ('}', ']'), ('|', '\\'), (':', ';'),
        ('"', '\''), ('<', ','), ('>', '.'), ('?', '/'), ('~', '`'),
    ];
    let c = SHIFTED.iter().find(|(s, _)| *s == c).map(|(_, b)| *b).unwrap_or(c);
    scopular_core::hotkey::canonical_key(&c.to_ascii_uppercase().to_string()).map(str::to_string)
}

// ───────────── wiring ─────────────

/// The window was closed: the app keeps running in the tray. Says so once.
fn went_to_tray() {
    let c = ctx();
    c.store.save_now();
    let first = !std::mem::replace(&mut *c.told_about_tray.borrow_mut(), true);
    if first {
        if let Some(o) = c.overlay.borrow().as_ref() {
            o.notify(
                "Scopular is still running",
                "Your crosshair stays on. Click the tray icon to reopen Scopular, or right-click it to exit.",
            );
        }
    }
}

fn display_name(exe: &str) -> String {
    KNOWN_GAMES
        .iter()
        .find(|(_, exes)| exes.iter().any(|e| exe_matches(e, exe)))
        .map(|(n, _)| n.to_string())
        .unwrap_or_else(|| exe.trim_end_matches(".exe").trim_end_matches(".EXE").to_string())
}

fn add_profile(c: &Ctx, name: String, exe: String) {
    {
        let mut cfg = c.store.lock();
        let first = exe.split(';').next().unwrap_or("").to_string();
        if let Some(existing) = cfg.profiles.iter().find(|p| exe_matches(&p.exe, &first)) {
            let msg = format!("{} is already on your list.", existing.name);
            drop(cfg);
            c.notice(&msg);
            return;
        }
        cfg.profiles.push(GameProfile { id: new_id("game"), name: name.clone(), exe, crosshair: None, hide: false });
    }
    c.changed();
    c.refresh_all();
    c.notice(&format!("Added {name}. Pick its crosshair on the right."));
}

fn wire(ui: &AppWindow, c: &Rc<Ctx>) {
    ui.on_toggle_enabled(|on| {
        let c = ctx();
        c.store.lock().enabled = on;
        c.changed();
        c.ui().set_enabled(on);
    });

    ui.on_select_preset(|i| {
        let c = ctx();
        {
            let mut cfg = c.store.lock();
            let Some(x) = cfg.crosshairs.get(i as usize) else { return };
            cfg.active = x.id.clone();
        }
        c.changed();
        let cfg = c.store.lock().clone();
        c.refresh_presets(&cfg);
    });

    ui.on_new_preset(|| {
        let c = ctx();
        {
            let mut cfg = c.store.lock();
            let n = cfg.crosshairs.len() + 1;
            let xh = Crosshair { id: new_id("xh"), name: format!("My crosshair {n}"), style: Style::default() };
            cfg.active = xh.id.clone();
            cfg.crosshairs.push(xh);
        }
        c.changed();
        c.refresh_all();
    });

    ui.on_duplicate_preset(|| {
        let c = ctx();
        {
            let mut cfg = c.store.lock();
            let Some(src) = cfg.crosshair(&cfg.active).cloned() else { return };
            let pos = cfg.crosshairs.iter().position(|x| x.id == src.id).unwrap_or(0);
            let copy = Crosshair { id: new_id("xh"), name: format!("{} copy", src.name), style: src.style };
            cfg.active = copy.id.clone();
            cfg.crosshairs.insert(pos + 1, copy);
        }
        c.changed();
        c.refresh_all();
    });

    ui.on_delete_preset(|| {
        let c = ctx();
        let ok = {
            let mut cfg = c.store.lock();
            let id = cfg.active.clone();
            cfg.delete_crosshair(&id)
        };
        if ok {
            c.changed();
            c.refresh_all();
        } else {
            c.notice("You need at least one crosshair.");
        }
    });

    ui.on_restore_builtins(|| {
        let c = ctx();
        let added = c.store.lock().restore_builtins();
        if added > 0 {
            c.changed();
            c.refresh_all();
            c.notice(&format!("Added back {added} built-in crosshair{}.", if added == 1 { "" } else { "s" }));
        } else {
            c.notice("All built-in crosshairs are already in your list.");
        }
    });

    ui.on_rename_preset(|text| {
        let c = ctx();
        let name = text.trim().to_string();
        if name.is_empty() {
            return; // keep the old name until they type something
        }
        let cfg = {
            let mut cfg = c.store.lock();
            let active = cfg.active.clone();
            if let Some(x) = cfg.crosshair_mut(&active) {
                x.name = name.clone();
            }
            cfg.clone()
        };
        c.store.mark_dirty();
        let row = c.ui().get_selected() as usize;
        if let Some(mut item) = c.presets.row_data(row) {
            item.name = name.into();
            c.presets.set_row_data(row, item);
        }
        c.refresh_games(&cfg);
    });

    ui.on_style_edited(|| {
        let c = ctx();
        let x = c.ui().get_xstyle();
        c.apply_style(&x);
    });

    ui.on_color_hex(|which, text| {
        let c = ctx();
        let Some(col) = Rgb::parse(&text) else {
            c.notice("Colour codes look like #00FF00.");
            return;
        };
        let ui = c.ui();
        let mut x = ui.get_xstyle();
        if which == 0 {
            x.color = color(col);
            x.color_hex = col.to_hex().into();
        } else {
            x.outline_color = color(col);
            x.outline_hex = col.to_hex().into();
        }
        ui.set_xstyle(x.clone());
        c.apply_style(&x);
    });

    ui.on_set_preview_bg(|i| {
        let c = ctx();
        *c.preview_bg.borrow_mut() = (i.max(0) as usize).min(PREVIEW_BGS.len() - 1);
        let style = { let cfg = c.store.lock(); cfg.crosshair(&cfg.active).map(|x| x.style) };
        if let Some(s) = style {
            c.refresh_previews(&s);
        }
    });

    ui.on_set_preview_zoom(|z| {
        let c = ctx();
        *c.preview_zoom.borrow_mut() = z.clamp(1, 16) as u32;
        let style = { let cfg = c.store.lock(); cfg.crosshair(&cfg.active).map(|x| x.style) };
        if let Some(s) = style {
            c.refresh_previews(&s);
        }
    });

    // Games
    ui.on_add_known_game(|i| {
        let c = ctx();
        if let Some((name, exes)) = KNOWN_GAMES.get(i as usize) {
            add_profile(&c, name.to_string(), exes.join(";"));
        }
    });

    ui.on_add_running_app(|i| {
        let c = ctx();
        let app = c.running.borrow().get(i as usize).cloned();
        if let Some(app) = app {
            add_profile(&c, display_name(&app.exe), app.exe);
        }
    });

    ui.on_refresh_running(|| {
        let c = ctx();
        *c.running.borrow_mut() = platform::running_apps();
        let cfg = c.store.lock().clone();
        c.refresh_games(&cfg);
        let n = c.running.borrow().len();
        c.notice(&format!("Found {n} open app{}.", if n == 1 { "" } else { "s" }));
    });

    ui.on_add_exe(|text| {
        let c = ctx();
        let raw = text.trim();
        let file = raw.rsplit(['\\', '/']).next().unwrap_or("").trim().to_string();
        if file.is_empty() {
            c.notice("Type the game's .exe name, like EscapeFromTarkov.exe");
            return;
        }
        let exe = if file.to_ascii_lowercase().ends_with(".exe") { file } else { format!("{file}.exe") };
        add_profile(&c, display_name(&exe), exe);
    });

    ui.on_game_crosshair(|gi, choice| {
        let c = ctx();
        {
            let mut cfg = c.store.lock();
            let id = if choice <= 0 { None } else { cfg.crosshairs.get(choice as usize - 1).map(|x| x.id.clone()) };
            let Some(p) = cfg.profiles.get_mut(gi as usize) else { return };
            p.crosshair = id;
        }
        c.changed();
    });

    ui.on_game_hide(|gi, hide| {
        let c = ctx();
        {
            let mut cfg = c.store.lock();
            let Some(p) = cfg.profiles.get_mut(gi as usize) else { return };
            p.hide = hide;
        }
        c.changed();
        let cfg = c.store.lock().clone();
        c.refresh_games(&cfg);
    });

    ui.on_remove_game(|gi| {
        let c = ctx();
        let name = {
            let mut cfg = c.store.lock();
            if (gi as usize) < cfg.profiles.len() { Some(cfg.profiles.remove(gi as usize).name) } else { None }
        };
        if let Some(name) = name {
            c.changed();
            c.refresh_all();
            c.notice(&format!("Removed {name}."));
        }
    });

    // Hotkeys
    ui.on_hotkey_captured(|which, text, ctrl, alt, shift, meta| {
        let c = ctx();
        let w = which.clamp(0, 2) as usize;
        let Some(key) = key_name(&text) else {
            c.hk_local_errors.borrow_mut()[w] = "That key can't be used as a hotkey. Try an F-key or Ctrl/Alt + a letter.".into();
            let cfg = c.store.lock().clone();
            c.refresh_hotkeys(&cfg);
            return;
        };
        let hk = Hotkey { ctrl, alt, shift, win: meta, key };
        let text = hk.to_string();
        let err = match Hotkey::parse(&text) {
            Err(e) => Some(format!("{text}: {e}")),
            Ok(_) => {
                let cfg = c.store.lock();
                let others = [&cfg.hotkeys.toggle, &cfg.hotkeys.next, &cfg.hotkeys.prev];
                let labels = ["turn on/off", "next crosshair", "previous crosshair"];
                (0..3)
                    .find(|&i| i != w && others[i].eq_ignore_ascii_case(&text))
                    .map(|i| format!("{text} is already your {} hotkey.", labels[i]))
            }
        };
        match err {
            Some(e) => c.hk_local_errors.borrow_mut()[w] = e,
            None => {
                c.hk_local_errors.borrow_mut()[w].clear();
                {
                    let mut cfg = c.store.lock();
                    match w {
                        0 => cfg.hotkeys.toggle = text,
                        1 => cfg.hotkeys.next = text,
                        _ => cfg.hotkeys.prev = text,
                    }
                }
                c.changed();
            }
        }
        let cfg = c.store.lock().clone();
        c.refresh_hotkeys(&cfg);
    });

    ui.on_hotkey_cleared(|which| {
        let c = ctx();
        let w = which.clamp(0, 2) as usize;
        c.hk_local_errors.borrow_mut()[w].clear();
        {
            let mut cfg = c.store.lock();
            match w {
                0 => cfg.hotkeys.toggle.clear(),
                1 => cfg.hotkeys.next.clear(),
                _ => cfg.hotkeys.prev.clear(),
            }
        }
        c.changed();
        let cfg = c.store.lock().clone();
        c.refresh_hotkeys(&cfg);
    });

    // Settings
    ui.on_set_display(|i| {
        let c = ctx();
        let value = match i {
            0 => DISPLAY_PRIMARY.to_string(),
            1 => DISPLAY_FOLLOW_GAME.to_string(),
            n => match c.monitors.borrow().get(n as usize - 2) {
                Some(m) => m.device.clone(),
                None => return,
            },
        };
        c.store.lock().settings.display = value;
        c.changed();
    });

    ui.on_set_center_on_window(|v| {
        let c = ctx();
        c.store.lock().settings.center_on_window = v;
        c.changed();
        c.ui().set_center_on_window(v);
    });

    ui.on_set_offset(|x, y| {
        let c = ctx();
        {
            let mut cfg = c.store.lock();
            cfg.settings.offset_x = x.clamp(-500, 500);
            cfg.settings.offset_y = y.clamp(-500, 500);
        }
        c.changed();
        let ui = c.ui();
        ui.set_offset_x(x);
        ui.set_offset_y(y);
    });

    ui.on_set_only_listed(|v| {
        let c = ctx();
        c.store.lock().settings.only_listed_games = v;
        c.changed();
        c.ui().set_only_listed(v);
    });

    ui.on_set_fullscreen_tips(|v| {
        let c = ctx();
        c.store.lock().settings.fullscreen_tips = v;
        c.changed();
        c.ui().set_fullscreen_tips(v);
    });

    ui.on_set_start_with_windows(|v| {
        let c = ctx();
        match platform::set_autostart(v) {
            Ok(()) => {
                c.store.lock().settings.start_with_windows = v;
                c.changed();
                c.ui().set_start_with_windows(v);
            }
            Err(e) => c.notice(&format!("Couldn't change Start with Windows: {e}")),
        }
    });

    ui.on_set_start_in_tray(|v| {
        let c = ctx();
        c.store.lock().settings.start_in_tray = v;
        c.changed();
        c.ui().set_start_in_tray(v);
    });

    ui.on_open_folder(|| {
        let c = ctx();
        c.store.save_now();
        if let Some(dir) = c.store.path().parent() {
            platform::open_folder(dir);
        }
    });
    ui.on_open_discord(|| platform::open_url(DISCORD_URL));
    ui.on_open_github(|| platform::open_url(GITHUB_URL));

    // Window chrome
    ui.on_start_drag(|| {
        use slint::winit_030::WinitWindowAccessor;
        ctx().ui().window().with_winit_window(|w| {
            let _ = w.drag_window();
        });
    });

    ui.on_start_resize(|dir| {
        use slint::winit_030::{winit::window::ResizeDirection as R, WinitWindowAccessor};
        let d = match dir {
            0 => R::North,
            1 => R::East,
            2 => R::South,
            3 => R::West,
            4 => R::NorthEast,
            5 => R::SouthEast,
            6 => R::SouthWest,
            _ => R::NorthWest,
        };
        ctx().ui().window().with_winit_window(|w| {
            let _ = w.drag_resize_window(d);
        });
    });

    ui.on_minimize(|| ctx().ui().window().set_minimized(true));

    ui.on_close_to_tray(|| {
        let _ = ctx().ui().hide();
        went_to_tray();
    });
    // Alt+F4 / taskbar "Close window" behave like the ✕ button.
    ui.window().on_close_requested(|| {
        went_to_tray();
        slint::CloseRequestResponse::HideWindow
    });

    let _ = c; // all callbacks fetch the context through ctx()
}

/// Builds the window, starts the overlay and runs until the user exits.
pub fn run(store: Arc<Store>, load_warning: Option<String>, start_hidden: bool) {
    let ui = AppWindow::new().expect("create window");
    ui.set_version(concat!("v", env!("CARGO_PKG_VERSION")).into());

    let presets = Rc::new(VecModel::<PresetItem>::default());
    ui.set_presets(ModelRc::from(presets.clone()));

    let c = Rc::new(Ctx {
        ui: ui.as_weak(),
        store: store.clone(),
        overlay: RefCell::new(None),
        presets,
        preview_bg: RefCell::new(0),
        preview_zoom: RefCell::new(4),
        running: RefCell::new(platform::running_apps()),
        monitors: RefCell::new(platform::monitors()),
        status: RefCell::new(Status::default()),
        hk_local_errors: RefCell::new(Default::default()),
        notice_timer: slint::Timer::default(),
        told_about_tray: RefCell::new(false),
    });
    CTX.with(|x| *x.borrow_mut() = Some(c.clone()));
    wire(&ui, &c);

    // Keep "Start with Windows" pointing at this exe even if it was moved.
    let autostart = store.lock().settings.start_with_windows;
    if autostart {
        let _ = platform::set_autostart(true);
    }

    // Overlay -> window events hop onto the UI thread.
    let sink: crate::shared::Sink = Arc::new(move |ev: UiEvent| {
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(c) = CTX.with(|x| x.borrow().clone()) {
                c.handle_event(ev);
            }
        });
    });
    *c.overlay.borrow_mut() = Some(Overlay::start(store.clone(), sink));

    c.refresh_all();
    if let Some(w) = load_warning {
        c.notice(&w);
    }
    if !start_hidden {
        let _ = ui.show();
    }

    let _ = slint::run_event_loop_until_quit();

    let _ = ui.hide();
    if let Some(o) = c.overlay.borrow_mut().take() {
        o.quit();
    }
    store.save_now();
    CTX.with(|x| *x.borrow_mut() = None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_round_trips_through_window() {
        for (_, _, s) in scopular_core::presets::builtin() {
            let back = from_x(&to_x(&s), &s);
            assert_eq!(back, s.sanitized());
        }
    }

    /// Windows' UI font lacks many symbols (a "✕" button once showed up blank).
    /// Anything outside this known-good list must be drawn as a shape instead.
    #[test]
    fn ui_text_only_uses_characters_segoe_ui_has() {
        const OK: &str = "…°·×−";
        for (file, src) in [("app", include_str!("../ui/app.slint")), ("widgets", include_str!("../ui/widgets.slint"))] {
            for (n, line) in src.lines().enumerate() {
                let code = line.split("//").next().unwrap_or("");
                if let Some(c) = code.chars().find(|c| !c.is_ascii() && !OK.contains(*c)) {
                    panic!("{file}.slint:{}: {c:?} may be missing on Windows", n + 1);
                }
            }
        }
    }

    #[test]
    fn key_names() {
        use slint::platform::Key;
        assert_eq!(key_name(SharedString::from(Key::F7).as_str()).as_deref(), Some("F7"));
        assert_eq!(key_name("x").as_deref(), Some("X"));
        assert_eq!(key_name("\u{0018}").as_deref(), Some("X")); // Ctrl+X
        assert_eq!(key_name("!").as_deref(), Some("1"));
        assert_eq!(key_name("é"), None);
    }
}
