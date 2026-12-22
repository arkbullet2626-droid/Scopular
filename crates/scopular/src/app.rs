//! The settings window: connects the Slint UI to the config and the overlay.
#![allow(clippy::missing_const_for_thread_local)] // false positive: already const

slint::include_modules!();

use crate::overlay::Overlay;
use crate::platform::{self, MonitorInfo, RunningApp};
use crate::shared::{Status, Store, UiEvent, DISCORD_URL, GITHUB_URL};
use scopular_core::config::{exe_matches, is_library, library, new_id, DISPLAY_FOLLOW_GAME, DISPLAY_PRIMARY};
use scopular_core::pixels::PixelGrid;
use scopular_core::presets::KNOWN_GAMES;
use scopular_core::style::{Arms, Circle, Dot, Lines, Mode, Outline};
use scopular_core::{
    import, picture, render, share, Bitmap, Config, Crosshair, Flow, GameProfile, Hotkey, Picture, Rendered, Rgb, Style,
};
use slint::{ComponentHandle, Image, Model, ModelRc, Rgb8Pixel, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// `page` value of the Design tab, whose canvas covers the background.
const DESIGN_PAGE: i32 = 1;
const PREVIEW_BGS: [Rgb; 4] = [
    Rgb::new(0x28, 0x2C, 0x28),
    Rgb::new(0xCD, 0xD0, 0xD4),
    Rgb::new(0x46, 0x6E, 0x32),
    Rgb::new(0x78, 0xAA, 0xDC),
];
/// Undo steps kept for the crosshair being drawn.
const UNDO_LIMIT: usize = 200;

/// While the mouse is held on the canvas: turning pixels on or off, the last
/// pixel touched, and the drawing as it was before.
type Stroke = (bool, (i32, i32), PixelGrid);

struct Ctx {
    ui: slint::Weak<AppWindow>,
    store: Arc<Store>,
    overlay: RefCell<Option<Overlay>>,
    presets: Rc<VecModel<PresetItem>>,
    preview_bg: RefCell<usize>,
    /// Space for the design canvas, in real screen pixels.
    canvas_area: Cell<(i32, i32)>,
    /// Which crosshair the undo history belongs to.
    drawing: RefCell<String>,
    undo: RefCell<Vec<PixelGrid>>,
    redo: RefCell<Vec<PixelGrid>>,
    stroke: Cell<Option<Stroke>>,
    running: RefCell<Vec<RunningApp>>,
    monitors: RefCell<Vec<MonitorInfo>>,
    status: RefCell<Status>,
    /// Hotkey errors found before registering (bad key, duplicate).
    hk_local_errors: RefCell<[String; 3]>,
    notice_timer: slint::Timer,
    flow: RefCell<Flow>,
    /// Top of the page area in the window, in real screen pixels.
    flow_top: Cell<i32>,
    flow_timer: slint::Timer,
    flow_time: Cell<Instant>,
    /// Where the mouse last was over the page area.
    mouse: Cell<Option<(f32, f32)>>,
    told_about_tray: RefCell<bool>,
    /// The file picker is open.
    picking: Cell<bool>,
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
        picture_size: s.picture.size as i32,
        picture_sharp: s.picture.sharp,
        picture_recolor: s.picture.recolor,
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
        // Drawn pixels and the PNG itself aren't part of the window's copy.
        custom: base.custom,
        pixels: base.pixels,
        picture: Picture {
            size: u(x.picture_size),
            sharp: x.picture_sharp,
            recolor: x.picture_recolor,
            ..base.picture.clone()
        },
    }
    .sanitized()
}

fn image(rgba: &[u8], w: u32, h: u32) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(rgba, w, h))
}

/// Rounds to an even number of real pixels, so crosshairs can sit dead centre.
fn even(v: f32) -> u32 {
    ((v / 2.0).round() as u32 * 2).max(2)
}

/// Renders a style. A PNG that can't be shown at double size or more is scaled
/// to fill the box instead, so it's neither cut off nor tiny.
fn render_to_fit(style: &Style, px: u32) -> Rendered {
    let r = render(style);
    let drawn = r.drawn_size();
    if style.mode() != Mode::Picture || drawn * 2 <= px {
        return r;
    }
    let mut fitted = style.clone();
    // Even, like the box it goes in, and with room for the outline.
    fitted.picture.size = px.saturating_sub(12) & !1;
    render(&fitted)
}

/// `px` real screen pixels square. Only even zooms, so every side matches.
fn thumb(style: &Style, px: u32, scale: f32) -> Image {
    let r = render_to_fit(style, px);
    let drawn = r.drawn_size();
    let mut zoom = even(4.0 * scale);
    while zoom > 2 && drawn * zoom > px {
        zoom -= 2;
    }
    if drawn * zoom > px {
        zoom = 1;
    }
    Image::from_rgba8_premultiplied(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&r.zoomed(zoom, px), px, px))
}

/// The app window's handle, for dialogs that belong to it.
fn platform_window(ui: &AppWindow) -> isize {
    use slint::winit_030::{winit::raw_window_handle::*, WinitWindowAccessor};
    let handle = |w: &slint::winit_030::winit::window::Window| match w.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    };
    ui.window().with_winit_window(handle).flatten().unwrap_or(0)
}

/// Loads a PNG file, or says what's wrong with it.
fn read_png(path: &Path) -> Result<Bitmap, String> {
    let size = std::fs::metadata(path).map_err(|e| format!("Couldn't open that file: {e}"))?;
    if size.is_dir() {
        return Err("That's a folder. Drop a PNG picture instead.".into());
    }
    if size.len() > picture::MAX_FILE {
        return Err("That file is too big for a crosshair.".into());
    }
    Bitmap::open(&std::fs::read(path).map_err(|e| format!("Couldn't open that file: {e}"))?)
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

fn strings(v: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    model(v.into_iter().map(SharedString::from).collect())
}

/// Yours, then the library: the order of the crosshair lists on the Games tab.
fn all_crosshairs(cfg: &Config) -> impl Iterator<Item = &Crosshair> {
    cfg.crosshairs.iter().chain(library())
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
        self.notice_timer.start(slint::TimerMode::SingleShot, Duration::from_secs(5), move || {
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

    fn backdrop(&self) -> Rgb {
        PREVIEW_BGS[*self.preview_bg.borrow()]
    }

    fn preset_item(&self, name: &str, style: &Style) -> PresetItem {
        let scale = self.ui().window().scale_factor();
        PresetItem { name: name.into(), thumb: thumb(style, even(104.0 * scale), scale) }
    }

    // Background lines

    fn resize_flow(&self, w: u32, h: u32) {
        *self.flow.borrow_mut() = Flow::new(w, h, self.ui().window().scale_factor());
        self.draw_flow();
    }

    fn draw_flow(&self) {
        let flow = self.flow.borrow();
        let (w, h) = flow.size();
        self.ui().set_flow_image(Image::from_rgb8(SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(&flow.draw(), w, h)));
    }

    /// The mouse moved in the window, or left it.
    fn mouse_moved(&self, at: Option<(f32, f32)>) {
        let ui = self.ui();
        let at = at.map(|(x, y)| (x, y - self.flow_top.get() as f32));
        let (Some(from), Some(to)) = (self.mouse.replace(at), at) else { return };
        if !ui.get_moving_background() || ui.get_page() == DESIGN_PAGE {
            return;
        }
        self.flow.borrow_mut().stir(from, to);
        if self.flow.borrow().is_moving() && !self.flow_timer.running() {
            self.flow_time.set(Instant::now());
            // Runs only until the lines settle.
            self.flow_timer.start(slint::TimerMode::Repeated, Duration::from_millis(16), || ctx().flow_frame());
        }
    }

    fn flow_frame(&self) {
        let now = Instant::now();
        let moving = self.flow.borrow_mut().step((now - self.flow_time.replace(now)).as_secs_f32());
        if !moving {
            self.flow_timer.stop();
        }
        self.draw_flow();
    }

    fn refresh_presets(&self, cfg: &Config) {
        let ui = self.ui();
        ui.set_thumb_px(even(104.0 * ui.window().scale_factor()) as i32);
        ui.set_preview_bg(*self.preview_bg.borrow() as i32);
        ui.set_backdrop(color(self.backdrop()));
        self.presets.set_vec(cfg.crosshairs.iter().map(|c| self.preset_item(&c.name, &c.style)).collect::<Vec<_>>());
        let row = |list: &[Crosshair]| list.iter().position(|c| c.id == cfg.active).map_or(-1, |i| i as i32);
        ui.set_selected(row(&cfg.crosshairs));
        ui.set_library_selected(row(library()));
        if *self.drawing.borrow() != cfg.active {
            *self.drawing.borrow_mut() = cfg.active.clone();
            self.undo.borrow_mut().clear();
            self.redo.borrow_mut().clear();
            self.stroke.set(None);
        }
        if let Some(c) = cfg.crosshair(&cfg.active) {
            ui.set_preset_name(c.name.clone().into());
            ui.set_xstyle(to_x(&c.style));
            self.refresh_design(&c.style);
        }
    }

    /// The library only changes with the display scale.
    fn refresh_library(&self) {
        let items = library().iter().map(|c| self.preset_item(&c.name, &c.style)).collect();
        self.ui().set_library(model(items));
    }

    /// Redraws the canvas and the controls that depend on the drawing.
    fn refresh_design(&self, style: &Style) {
        let ui = self.ui();
        let r = render(style);
        let n = if style.mode() == Mode::Pixels {
            style.pixels.size()
        } else {
            // Zoom out in steps, so the view doesn't jump on every slider move.
            let need = r.size + 2;
            let step = [32, 48, 64, 96, 128, 192, 256, 384, 512].into_iter().find(|s| *s >= need).unwrap_or(need & !1);
            step + r.size % 2
        };
        let (w, h) = self.canvas_area.get();
        let cell = (w.min(h).max(0) as u32 / n).max(1);
        ui.set_canvas_image(image(&r.canvas(self.backdrop(), n, cell), n * cell, n * cell));
        ui.set_canvas_n(n as i32);
        ui.set_canvas_cell(cell as i32);
        let px = even(48.0 * ui.window().scale_factor());
        ui.set_actual_image(image(&r.preview(self.backdrop(), 1, px), px, px));
        ui.set_actual_px(px as i32);
        ui.set_mode(match style.mode() {
            Mode::Shape => 0,
            Mode::Pixels => 1,
            Mode::Picture => 2,
        });
        ui.set_picture_native(style.picture.image.as_ref().map_or(0, |i| i.longest() as i32));
        ui.set_grid_size(style.pixels.size() as i32);
        ui.set_mixed_parity(render::mixed_parity(style));
        ui.set_can_undo(!self.undo.borrow().is_empty());
        ui.set_can_redo(!self.redo.borrow().is_empty());
    }

    /// Reads a pasted code. CS2 sizes depend on the screen height.
    fn read_code(&self, text: &str) -> Result<import::Imported, String> {
        let height = self.monitors.borrow().iter().find(|m| m.primary).map_or(1080, |m| m.height.max(0) as u32);
        import::parse(text, height)
    }

    fn active_style(&self) -> Option<Style> {
        let cfg = self.store.lock();
        cfg.crosshair(&cfg.active).map(|c| c.style.clone())
    }

    /// Changes the active crosshair and saves it. A library crosshair becomes a
    /// new one in Yours first; returns true when that happened.
    fn change_active(&self, f: impl FnOnce(&mut Crosshair)) -> bool {
        let (cfg, copied) = {
            let mut cfg = self.store.lock();
            let copied = is_library(&cfg.active);
            f(cfg.active_mut());
            (cfg.clone(), copied)
        };
        self.changed();
        if copied {
            // Same drawing under a new id: keep the undo history.
            *self.drawing.borrow_mut() = cfg.active.clone();
            self.refresh_presets(&cfg);
            self.refresh_games(&cfg);
            if let Some(c) = cfg.crosshair(&cfg.active) {
                self.notice(&format!("Saved as {} in Yours.", c.name));
            }
        }
        copied
    }

    /// Saves a new style for the active crosshair and redraws what shows it.
    fn put_style(&self, style: Style) {
        if self.active_style().as_ref() == Some(&style) || self.change_active(|c| c.style = style.clone()) {
            return;
        }
        self.refresh_design(&style);
        let ui = self.ui();
        let row = ui.get_selected();
        if row >= 0 {
            self.presets.set_row_data(row as usize, self.preset_item(&ui.get_preset_name(), &style));
        }
    }

    fn put_pixels(&self, pixels: PixelGrid) {
        if let Some(style) = self.active_style() {
            self.put_style(Style { pixels, ..style });
        }
    }

    /// Remembers `before` so the change that follows can be undone.
    fn remember(&self, before: PixelGrid) {
        let mut undo = self.undo.borrow_mut();
        if undo.len() >= UNDO_LIMIT {
            undo.remove(0);
        }
        undo.push(before);
        self.redo.borrow_mut().clear();
    }

    /// One undoable change to the drawing.
    fn edit_pixels(&self, f: impl FnOnce(&Style) -> PixelGrid) {
        let Some(style) = self.active_style() else { return };
        let next = f(&style);
        if next != style.pixels {
            self.remember(style.pixels);
            self.put_pixels(next);
        }
    }

    /// Undo (`back`) or redo.
    fn step_history(&self, back: bool) {
        let Some(style) = self.active_style() else { return };
        let (from, to) = if back { (&self.undo, &self.redo) } else { (&self.redo, &self.undo) };
        let Some(pixels) = from.borrow_mut().pop() else { return };
        to.borrow_mut().push(style.pixels);
        self.put_pixels(pixels);
    }

    /// A mouse press, drag or release on the canvas. Pressing a lit pixel with
    /// the pencil turns pixels off for the rest of that drag.
    fn paint(&self, phase: i32, at: (i32, i32), erase: bool) {
        let ui = self.ui();
        let (mx, my) = (ui.get_mirror_x(), ui.get_mirror_y());
        let Some(style) = self.active_style() else { return };
        let mut p = style.pixels;
        match (phase, self.stroke.get()) {
            (0, _) => {
                let on = !erase && !p.get(at.0, at.1);
                self.stroke.set(Some((on, at, p)));
                p.paint(at.0, at.1, on, mx, my);
            }
            (1, Some((on, last, before))) if last != at => {
                self.stroke.set(Some((on, at, before)));
                p.paint_line(last, at, on, mx, my);
            }
            (2, Some((_, _, before))) => {
                self.stroke.set(None);
                if before != p {
                    self.remember(before);
                    self.refresh_design(&style);
                }
                return;
            }
            _ => return,
        }
        if p != style.pixels {
            self.put_pixels(p);
        }
    }

    fn refresh_games(&self, cfg: &Config) {
        let ui = self.ui();
        let choices = std::iter::once("Default crosshair".to_string())
            .chain(all_crosshairs(cfg).map(|c| c.name.clone()));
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
                    .and_then(|id| all_crosshairs(cfg).position(|c| &c.id == id))
                    .map(|i| i as i32 + 1)
                    .unwrap_or(0),
                show: if p.hide { 2 } else { p.hide_on_aim as i32 },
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
            format!("Screen {}, {}×{}{}", i + 1, m.width, m.height, if m.primary { " (primary)" } else { "" })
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
        ui.set_moving_background(s.moving_background);
    }

    fn refresh_status(&self, cfg: &Config) {
        let ui = self.ui();
        let s = self.status.borrow();
        let exe = if s.focused_exe.is_empty() { "nothing".to_string() } else { s.focused_exe.clone() };
        let line = if s.visible {
            match &s.profile {
                Some(p) => format!("Showing {} in {p}", s.crosshair),
                None => format!("Showing {}. {exe} is in front.", s.crosshair),
            }
        } else if !cfg.enabled {
            let hk = if cfg.hotkeys.toggle.is_empty() { String::new() } else { format!(" (or press {})", cfg.hotkeys.toggle) };
            format!("Crosshair is off. Use the switch at the top to turn it on{hk}.")
        } else if let Some(p) = s.profile.as_ref().filter(|_| cfg.profile_for(&s.focused_exe).is_some_and(|g| g.hide)) {
            format!("Hidden while {p} is focused (set to Never show on the Games tab)")
        } else if cfg.settings.only_listed_games {
            format!("Hidden: {exe} isn't on your Games list")
        } else {
            "Crosshair hidden".to_string()
        };
        ui.set_status_line(line.into());
        ui.set_warning(s.fullscreen_warning.clone().unwrap_or_default().into());
    }

    /// Applies the sliders and colours from the window.
    fn apply_style(&self, x: &XStyle) {
        let Some(old) = self.active_style() else { return };
        let style = from_x(x, &old);
        // Keep the window's copy in canonical (clamped) form.
        let canon = to_x(&style);
        self.put_style(style);
        if canon != *x {
            self.ui().set_xstyle(canon);
        }
    }

    /// Uses a PNG as a new crosshair in Yours, or for the one being edited.
    fn use_png(&self, path: &Path, replace: bool) {
        let bitmap = match read_png(path) {
            Ok(b) => b,
            Err(e) => return self.notice(&e),
        };
        let solid = bitmap.is_solid();
        let picture = Picture::new(bitmap);
        let ui = self.ui();
        if replace {
            let Some(mut style) = self.active_style() else { return };
            if style.picture.image.is_none() {
                style.outline.enabled = false; // PNGs usually have their own edges
            }
            style.picture = picture;
            ui.set_xstyle(to_x(&style));
            self.put_style(style);
            ui.set_page(DESIGN_PAGE);
        } else {
            let name: String = path.file_stem().unwrap_or_default().to_string_lossy().trim().chars().take(40).collect();
            let name = if name.is_empty() { "My PNG".to_string() } else { name };
            self.store.lock().add(Crosshair { id: new_id("xh"), name: name.clone(), style: Style::from_picture(picture) });
            self.changed();
            self.refresh_all();
            ui.set_page(DESIGN_PAGE);
            self.notice(&format!("Added {name} to Yours."));
        }
        if solid {
            self.notice("This PNG has no see-through parts, so it will cover what you aim at.");
        }
    }

    /// Opens the file picker on its own thread, so the window keeps drawing.
    fn pick_png(&self, replace: bool) {
        if self.picking.replace(true) {
            return;
        }
        let owner = platform_window(&self.ui());
        std::thread::spawn(move || {
            let path = platform::pick_png(owner);
            let _ = slint::invoke_from_event_loop(move || {
                let c = ctx();
                c.picking.set(false);
                if let Some(path) = path {
                    c.use_png(&path, replace);
                }
            });
        });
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
        cfg.profiles.push(GameProfile { id: new_id("game"), name: name.clone(), exe, ..GameProfile::default() });
    }
    c.changed();
    c.refresh_all();
    c.notice(&format!("Added {name}."));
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
            let name = (1..).map(|n| format!("My crosshair {n}")).find(|n| cfg.crosshairs.iter().all(|c| c.name != *n));
            cfg.add(Crosshair { id: new_id("xh"), name: name.unwrap_or_default(), style: Style::default() });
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
        }
    });

    ui.on_use_library(|i| {
        let c = ctx();
        let Some(x) = library().get(i as usize) else { return };
        let cfg = {
            let mut cfg = c.store.lock();
            cfg.active = x.id.clone();
            cfg.clone()
        };
        c.changed();
        c.refresh_presets(&cfg);
    });

    // Codes
    ui.on_share_code(|| {
        let c = ctx();
        let code = {
            let cfg = c.store.lock();
            cfg.crosshair(&cfg.active).map(|x| (x.name.clone(), share::encode(&x.name, &x.style)))
        };
        let Some((name, code)) = code else { return SharedString::default() };
        let Some(code) = code else {
            c.notice("This PNG is too detailed for a code. Make it smaller, or send the PNG file instead.");
            return SharedString::default();
        };
        c.notice(&format!("Copied the code for {name}. Paste it anywhere to share it."));
        code.into()
    });

    ui.on_check_import(|text| {
        let c = ctx();
        let ui = c.ui();
        match c.read_code(&text) {
            Ok(i) => {
                let px = even(48.0 * ui.window().scale_factor());
                let r = render_to_fit(&i.style, px);
                let zoom = if r.drawn_size() * 2 <= px { 2 } else { 1 };
                ui.set_import_thumb(image(&r.preview(c.backdrop(), zoom, px), px, px));
                ui.set_import_message(i.name.into());
                ui.set_import_ok(true);
            }
            Err(e) => {
                ui.set_import_message(e.into());
                ui.set_import_ok(false);
            }
        }
    });

    ui.on_import_code(|text| {
        let c = ctx();
        let Ok(i) = c.read_code(&text) else { return false };
        c.store.lock().add(Crosshair { id: new_id("xh"), name: i.name.clone(), style: i.style });
        c.changed();
        c.refresh_all();
        c.notice(&format!("Added {} to Yours.", i.name));
        true
    });

    ui.on_rename_preset(|text| {
        let c = ctx();
        let name = text.trim().to_string();
        if name.is_empty() {
            return; // keep the old name until they type something
        }
        let copied = c.change_active(|x| x.name = name.clone());
        c.ui().set_preset_name(text);
        if copied {
            return;
        }
        let row = c.ui().get_selected();
        if let Some(mut item) = c.presets.row_data(row.max(0) as usize) {
            item.name = name.into();
            c.presets.set_row_data(row as usize, item);
        }
        let cfg = c.store.lock().clone();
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
        let cfg = c.store.lock().clone();
        c.refresh_presets(&cfg);
    });

    ui.on_scale_changed(|| {
        let c = ctx();
        let (w, h) = c.flow.borrow().size();
        c.resize_flow(w, h);
        let cfg = c.store.lock().clone();
        c.refresh_presets(&cfg);
        c.refresh_library();
    });

    // Background lines
    ui.on_page_resized(|w, h, top| {
        let c = ctx();
        c.flow_top.set(top);
        let size = (w.max(0) as u32, h.max(0) as u32);
        if c.flow.borrow().size() != size {
            c.resize_flow(size.0, size.1);
        }
    });
    {
        use slint::winit_030::{winit::event::WindowEvent, EventResult, WinitWindowAccessor};
        // Buttons take mouse moves for themselves, so listen to the whole window.
        ui.window().on_winit_window_event(|_, event| {
            match event {
                WindowEvent::CursorMoved { position, .. } => ctx().mouse_moved(Some((position.x as f32, position.y as f32))),
                WindowEvent::CursorLeft { .. } => ctx().mouse_moved(None),
                WindowEvent::HoveredFile(_) => ctx().ui().set_dropping(true),
                WindowEvent::HoveredFileCancelled => ctx().ui().set_dropping(false),
                WindowEvent::DroppedFile(path) => {
                    let c = ctx();
                    c.ui().set_dropping(false);
                    c.use_png(path, false);
                }
                _ => {}
            }
            EventResult::Propagate
        });
    }

    // Design canvas
    ui.on_canvas_resized(|w, h| {
        let c = ctx();
        if c.canvas_area.replace((w, h)) != (w, h) {
            if let Some(s) = c.active_style() {
                c.refresh_design(&s);
            }
        }
    });

    ui.on_pick_png(|replace| ctx().pick_png(replace));

    ui.on_set_mode(|mode| {
        let c = ctx();
        let Some(mut style) = c.active_style() else { return };
        if mode == 2 {
            if style.picture.image.is_none() {
                return c.pick_png(true);
            }
            style.picture.on = true;
            return c.put_style(style);
        }
        style.picture.on = false;
        style.custom = mode == 1;
        if style.custom && style.pixels.is_empty() {
            let (pixels, cropped) = render::trace(&style);
            style.pixels = pixels;
            if cropped {
                c.notice("Your shape is bigger than 64 px, so only the middle was copied.");
            }
        }
        c.put_style(style);
    });

    ui.on_paint(|phase, x, y, erase| ctx().paint(phase, (x, y), erase));
    ui.on_undo(|| ctx().step_history(true));
    ui.on_redo(|| ctx().step_history(false));
    ui.on_clear_pixels(|| ctx().edit_pixels(|s| PixelGrid::new(s.pixels.size())));
    ui.on_trace_shape(|| ctx().edit_pixels(|s| render::trace(s).0));

    ui.on_set_grid_size(|n| {
        let c = ctx();
        let Some(style) = c.active_style() else { return };
        match style.pixels.resized(n.max(0) as u32) {
            Some(p) => c.edit_pixels(|_| p),
            None => c.notice("That would cut off part of your drawing. Erase the edges first."),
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
            let id = if choice <= 0 { None } else { all_crosshairs(&cfg).nth(choice as usize - 1).map(|x| x.id.clone()) };
            let Some(p) = cfg.profiles.get_mut(gi as usize) else { return };
            p.crosshair = id;
        }
        c.changed();
    });

    ui.on_game_show(|gi, show| {
        let c = ctx();
        {
            let mut cfg = c.store.lock();
            let Some(p) = cfg.profiles.get_mut(gi as usize) else { return };
            p.hide = show == 2;
            p.hide_on_aim = show == 1;
        }
        c.changed();
        // Update just this row: replacing the list would close its open menu.
        let games = c.ui().get_games();
        if let Some(mut g) = games.row_data(gi as usize) {
            g.show = show;
            games.set_row_data(gi as usize, g);
        }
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

    ui.on_set_moving_background(|v| {
        let c = ctx();
        c.store.lock().settings.moving_background = v;
        c.changed();
        c.ui().set_moving_background(v);
        if !v {
            c.flow_timer.stop();
            c.flow.borrow_mut().settle();
            c.draw_flow();
        }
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
        canvas_area: Cell::new((0, 0)),
        drawing: RefCell::default(),
        undo: RefCell::default(),
        redo: RefCell::default(),
        stroke: Cell::new(None),
        running: RefCell::new(platform::running_apps()),
        monitors: RefCell::new(platform::monitors()),
        status: RefCell::new(Status::default()),
        hk_local_errors: RefCell::new(Default::default()),
        notice_timer: slint::Timer::default(),
        flow: RefCell::new(Flow::new(0, 0, 1.0)),
        flow_top: Cell::new(0),
        flow_timer: slint::Timer::default(),
        flow_time: Cell::new(Instant::now()),
        mouse: Cell::new(None),
        told_about_tray: RefCell::new(false),
        picking: Cell::new(false),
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
    c.refresh_library();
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
        for s in library().iter().map(|c| c.style.clone()) {
            let back = from_x(&to_x(&s), &s);
            assert_eq!(back, s.clone().sanitized());
        }
    }

    /// Windows' UI font lacks many symbols (a "✕" button once showed up blank).
    /// Anything outside this known-good list must be drawn as a shape instead.
    #[test]
    fn ui_text_only_uses_characters_segoe_ui_has() {
        const OK: &str = "°";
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
