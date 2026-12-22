//! The Windows overlay engine.
//!
//! How it stays anti-cheat friendly: the crosshair is a separate, transparent,
//! click-through, always-on-top window owned by Scopular. Nothing is injected
//! into games, no game memory is read, no input is changed, and the focused
//! game's exe name comes from a process list snapshot, so Scopular never even
//! opens a handle to the game. Everything here is ordinary documented Win32.
//!
//! The engine runs on its own thread with a classic message loop. It only
//! redraws when the crosshair changes; otherwise a cheap 500 ms timer just
//! re-asserts "topmost" and checks which app is focused.
#![allow(clippy::missing_const_for_thread_local)] // false positive: already const

use crate::shared::{Sink, Status, Store, UiEvent, DISCORD_URL};
use crate::platform::{self, wide};
use scopular_core::config::{DISPLAY_FOLLOW_GAME, DISPLAY_PRIMARY};
use scopular_core::{render, Hotkey, Rendered, Style};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const MSG_WINDOW_CLASS: &str = "OpifexScopularMsg";
const OVERLAY_CLASS: &str = "OpifexScopularOverlay";

const WM_APP_CMD: u32 = WM_APP + 1;
const WM_APP_TRAY: u32 = WM_APP + 2;
/// Posted by a second copy of Scopular to bring this one's window up.
pub const WM_APP_SHOW: u32 = WM_APP + 3;

const TIMER_TICK: usize = 1;
const TIMER_AIM: usize = 2;
const TRAY_ID: u32 = 1;
const HK_TOGGLE: i32 = 1;
const HK_NEXT: i32 = 2;
const HK_PREV: i32 = 3;

const MENU_OPEN: usize = 1001;
const MENU_TOGGLE: usize = 1002;
const MENU_DISCORD: usize = 1003;
const MENU_EXIT: usize = 1004;

enum Cmd {
    Refresh,
    Notify(String, String),
    Quit,
}

/// Handle used by the UI thread to talk to the overlay thread.
pub struct Overlay {
    tx: Sender<Cmd>,
    msg_hwnd: usize,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Overlay {
    pub fn start(store: Arc<Store>, sink: Sink) -> Overlay {
        let (tx, rx) = channel();
        let (hwnd_tx, hwnd_rx) = channel();
        let thread = std::thread::Builder::new()
            .name("scopular-overlay".into())
            .spawn(move || run(store, sink, rx, hwnd_tx))
            .expect("spawn overlay thread");
        let msg_hwnd = hwnd_rx.recv().unwrap_or(0);
        Overlay { tx, msg_hwnd, thread: Some(thread) }
    }

    fn send(&self, cmd: Cmd) {
        if self.tx.send(cmd).is_ok() && self.msg_hwnd != 0 {
            unsafe { PostMessageW(self.msg_hwnd as HWND, WM_APP_CMD, 0, 0) };
        }
    }

    /// Re-read the config and redraw if needed. Cheap; call after every edit.
    pub fn refresh(&self) {
        self.send(Cmd::Refresh);
    }

    /// Shows a Windows notification from the tray icon.
    pub fn notify(&self, title: &str, text: &str) {
        self.send(Cmd::Notify(title.into(), text.into()));
    }

    pub fn quit(mut self) {
        self.send(Cmd::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Engine {
    store: Arc<Store>,
    sink: Sink,
    rx: Receiver<Cmd>,
    msg: HWND,
    overlay: HWND,
    hook: HWINEVENTHOOK,
    own_pid: u32,
    exe_cache: HashMap<u32, String>,
    /// Style currently drawn, and its size.
    drawn: Option<(Style, u32)>,
    pos: (i32, i32),
    shown: bool,
    /// The focused game wants the crosshair gone while aiming, so TIMER_AIM runs.
    aim_watch: bool,
    /// The right mouse button is down in such a game.
    aiming: bool,
    registered: [String; 3],
    hotkey_errors: [Option<String>; 3],
    icon: HICON,
    taskbar_created: u32,
    warned_fullscreen: HashSet<String>,
    status: Status,
}

thread_local! {
    static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) };
}

fn with_engine(f: impl FnOnce(&mut Engine)) {
    ENGINE.with(|e| {
        // try_borrow_mut: a nested message (e.g. during TrackPopupMenu) must not panic.
        if let Ok(mut guard) = e.try_borrow_mut() {
            if let Some(engine) = guard.as_mut() {
                f(engine);
            }
        }
    });
}

fn run(store: Arc<Store>, sink: Sink, rx: Receiver<Cmd>, hwnd_tx: Sender<usize>) {
    unsafe {
        let hinst = GetModuleHandleW(null());
        let msg_class = wide(MSG_WINDOW_CLASS);
        let overlay_class = wide(OVERLAY_CLASS);

        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(msg_proc);
        wc.hInstance = hinst;
        wc.lpszClassName = msg_class.as_ptr();
        RegisterClassExW(&wc);

        wc.lpfnWndProc = Some(overlay_proc);
        wc.lpszClassName = overlay_class.as_ptr();
        RegisterClassExW(&wc);

        // A hidden top-level window (not message-only) so it receives the
        // "TaskbarCreated" broadcast and a second instance can find it.
        let title = wide("Scopular");
        let msg = CreateWindowExW(
            WS_EX_TOOLWINDOW, msg_class.as_ptr(), title.as_ptr(), WS_POPUP,
            0, 0, 0, 0, null_mut(), null_mut(), hinst, null(),
        );
        let overlay = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            overlay_class.as_ptr(), title.as_ptr(), WS_POPUP,
            0, 0, 1, 1, null_mut(), null_mut(), hinst, null(),
        );
        let _ = hwnd_tx.send(msg as usize);
        if msg.is_null() || overlay.is_null() {
            return;
        }

        // Out-of-context foreground hook: Windows tells us when focus changes.
        // No DLL is loaded into any other process.
        let hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, null_mut(),
            Some(foreground_changed), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );

        let icon = load_app_icon(hinst);
        let taskbar_created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());

        ENGINE.with(|e| {
            *e.borrow_mut() = Some(Engine {
                store, sink, rx, msg, overlay, hook,
                own_pid: GetCurrentProcessId(),
                exe_cache: HashMap::new(),
                drawn: None,
                pos: (i32::MIN, i32::MIN),
                shown: false,
                aim_watch: false,
                aiming: false,
                registered: Default::default(),
                hotkey_errors: Default::default(),
                icon,
                taskbar_created,
                warned_fullscreen: HashSet::new(),
                status: Status::default(),
            })
        });

        with_engine(|e| {
            e.add_tray();
            e.sync_hotkeys();
            e.update();
        });
        SetTimer(msg, TIMER_TICK, 500, None);

        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }

        with_engine(|e| e.shutdown());
        ENGINE.with(|e| *e.borrow_mut() = None);
        DestroyWindow(overlay);
        DestroyWindow(msg);
    }
}

unsafe fn load_app_icon(hinst: HINSTANCE) -> HICON {
    // Icon resource #1 is embedded by build.rs.
    let h = LoadImageW(hinst, 1 as _, IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_DEFAULTCOLOR);
    if h.is_null() {
        LoadIconW(null_mut(), IDI_APPLICATION)
    } else {
        h as HICON
    }
}

unsafe extern "system" fn foreground_changed(
    _: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32,
) {
    with_engine(|e| e.update());
}

unsafe extern "system" fn overlay_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // Belt and braces: never take a click, even if styles get changed.
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn msg_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_APP_CMD => {
            let mut quit = false;
            with_engine(|e| quit = e.drain_commands());
            if quit {
                PostQuitMessage(0);
            }
            0
        }
        WM_APP_SHOW => {
            with_engine(|e| (e.sink)(UiEvent::ShowWindow));
            0
        }
        WM_TIMER if wp == TIMER_AIM => {
            with_engine(|e| e.check_aim());
            0
        }
        WM_TIMER if wp == TIMER_TICK => {
            with_engine(|e| e.update());
            0
        }
        WM_HOTKEY => {
            with_engine(|e| e.on_hotkey(wp as i32));
            0
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            with_engine(|e| e.update());
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_APP_TRAY => {
            // Classic (version 0) tray callback: the mouse message is in lParam.
            match lp as u32 {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => with_engine(|e| (e.sink)(UiEvent::ShowWindow)),
                WM_RBUTTONUP | WM_CONTEXTMENU => show_tray_menu(hwnd),
                _ => {}
            }
            0
        }
        _ => {
            let mut handled = false;
            with_engine(|e| {
                if msg == e.taskbar_created && e.taskbar_created != 0 {
                    e.add_tray(); // Explorer restarted: put the icon back.
                    handled = true;
                }
            });
            if handled { 0 } else { DefWindowProcW(hwnd, msg, wp, lp) }
        }
    }
}

unsafe fn show_tray_menu(hwnd: HWND) {
    let mut enabled = true;
    with_engine(|e| enabled = e.store.lock().enabled);
    let menu = CreatePopupMenu();
    AppendMenuW(menu, MF_STRING, MENU_OPEN, wide("Open Scopular").as_ptr());
    AppendMenuW(menu, MF_STRING | if enabled { MF_CHECKED } else { 0 }, MENU_TOGGLE, wide("Crosshair on").as_ptr());
    AppendMenuW(menu, MF_STRING, MENU_DISCORD, wide("Join our Discord").as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, MENU_EXIT, wide("Exit Scopular").as_ptr());
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    // Required so the menu closes when you click elsewhere.
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, pt.x, pt.y, 0, hwnd, null()) as usize;
    DestroyMenu(menu);
    match cmd {
        MENU_OPEN => with_engine(|e| (e.sink)(UiEvent::ShowWindow)),
        MENU_TOGGLE => with_engine(|e| e.toggle()),
        MENU_DISCORD => platform::open_url(DISCORD_URL),
        MENU_EXIT => with_engine(|e| (e.sink)(UiEvent::Quit)),
        _ => {}
    }
}

fn copy_into(dst: &mut [u16], text: &str) {
    let w: Vec<u16> = text.encode_utf16().take(dst.len() - 1).collect();
    dst[..w.len()].copy_from_slice(&w);
    dst[w.len()] = 0;
}

impl Engine {
    fn tray_data(&self) -> NOTIFYICONDATAW {
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.msg;
        nid.uID = TRAY_ID;
        nid
    }

    fn add_tray(&mut self) {
        let mut nid = self.tray_data();
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_APP_TRAY;
        nid.hIcon = self.icon;
        copy_into(&mut nid.szTip, "Scopular crosshair");
        unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
    }

    fn notify(&self, title: &str, text: &str) {
        let mut nid = self.tray_data();
        nid.uFlags = NIF_INFO;
        nid.dwInfoFlags = NIIF_INFO;
        copy_into(&mut nid.szInfoTitle, title);
        copy_into(&mut nid.szInfo, text);
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
    }

    fn shutdown(&mut self) {
        unsafe {
            let nid = self.tray_data();
            Shell_NotifyIconW(NIM_DELETE, &nid);
            for id in [HK_TOGGLE, HK_NEXT, HK_PREV] {
                UnregisterHotKey(self.msg, id);
            }
            if !self.hook.is_null() {
                UnhookWinEvent(self.hook);
            }
            KillTimer(self.msg, TIMER_TICK);
            KillTimer(self.msg, TIMER_AIM);
        }
    }

    /// Returns true when asked to quit.
    fn drain_commands(&mut self) -> bool {
        while let Ok(cmd) = self.rx.try_recv() {
            match cmd {
                Cmd::Refresh => {
                    self.sync_hotkeys();
                    self.update();
                }
                Cmd::Notify(t, b) => self.notify(&t, &b),
                Cmd::Quit => return true,
            }
        }
        false
    }

    fn sync_hotkeys(&mut self) {
        let wanted = {
            let c = self.store.lock();
            [c.hotkeys.toggle.clone(), c.hotkeys.next.clone(), c.hotkeys.prev.clone()]
        };
        if wanted == self.registered {
            return;
        }
        for (i, id) in [HK_TOGGLE, HK_NEXT, HK_PREV].into_iter().enumerate() {
            unsafe { UnregisterHotKey(self.msg, id) };
            self.hotkey_errors[i] = None;
            if wanted[i].trim().is_empty() {
                continue; // unbound on purpose
            }
            match Hotkey::parse(&wanted[i]) {
                Ok(hk) => {
                    let mut mods = MOD_NOREPEAT;
                    if hk.ctrl { mods |= MOD_CONTROL; }
                    if hk.alt { mods |= MOD_ALT; }
                    if hk.shift { mods |= MOD_SHIFT; }
                    if hk.win { mods |= MOD_WIN; }
                    if unsafe { RegisterHotKey(self.msg, id, mods, hk.vk()) } == 0 {
                        self.hotkey_errors[i] = Some(format!("{hk} is already used by another app. Pick a different combo."));
                    }
                }
                Err(e) => self.hotkey_errors[i] = Some(e.to_string()),
            }
        }
        self.registered = wanted;
    }

    fn toggle(&mut self) {
        {
            let mut c = self.store.lock();
            c.enabled = !c.enabled;
        }
        self.store.mark_dirty();
        self.update();
        (self.sink)(UiEvent::ConfigChanged);
    }

    fn on_hotkey(&mut self, id: i32) {
        match id {
            HK_TOGGLE => self.toggle(),
            HK_NEXT | HK_PREV => {
                let exe = self.focused().1;
                let step = if id == HK_NEXT { 1 } else { -1 };
                {
                    let mut c = self.store.lock();
                    c.cycle(exe.as_deref(), step);
                }
                self.store.mark_dirty();
                self.update();
                (self.sink)(UiEvent::ConfigChanged);
            }
            _ => {}
        }
    }

    fn exe_for_pid(&mut self, pid: u32) -> Option<String> {
        if let Some(name) = self.exe_cache.get(&pid) {
            return Some(name.clone());
        }
        // New process: take a fresh snapshot (a few hundred µs, only on misses).
        self.exe_cache = platform::process_names();
        self.exe_cache.get(&pid).cloned()
    }

    /// (foreground window, its exe name, is it Scopular's own window)
    fn focused(&mut self) -> (HWND, Option<String>, bool) {
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_null() {
                return (fg, None, false);
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(fg, &mut pid);
            let own = pid == self.own_pid;
            let exe = if pid == 0 { None } else { self.exe_for_pid(pid) };
            (fg, exe, own)
        }
    }

    /// Figures out what should be on screen and makes it so.
    fn update(&mut self) {
        let (fg, exe, own) = self.focused();
        let (resolved, style, name, settings) = {
            let c = self.store.lock();
            let r = c.resolve(exe.as_deref(), own);
            let xh = c.crosshair(&r.crosshair_id).cloned();
            (r, xh.as_ref().map(|x| x.style.clone()), xh.map(|x| x.name).unwrap_or_default(), c.settings.clone())
        };

        let mut warning = None;
        let want_visible = resolved.visible && style.as_ref().is_some_and(|s| !s.is_empty());
        self.watch_aim(want_visible && resolved.hide_on_aim);
        if want_visible {
            let style = style.unwrap();
            let size = render::canvas_size(&style);
            let (cx, cy) = self.anchor(fg, own, &settings);
            // (cx, cy) is a screen pixel's top-left corner. Odd-sized images put
            // their middle pixel on it; even-sized ones put their middle corner
            // on it, which is the true centre of an even-width screen.
            let half = (size / 2) as i32;
            let pos = (cx - half, cy - half);
            if self.drawn.as_ref().map(|d| &d.0) != Some(&style) {
                self.draw(&render(&style), pos);
                self.drawn = Some((style, size));
            } else if pos != self.pos {
                unsafe {
                    SetWindowPos(self.overlay, HWND_TOPMOST, pos.0, pos.1, 0, 0,
                        SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
                }
                self.pos = pos;
            }
            self.set_shown(!self.aiming);
            if settings.fullscreen_tips && !own && exclusive_fullscreen() {
                let game = exe.clone().unwrap_or_else(|| "This game".into());
                // Windows can report this for "fullscreen optimized" games too,
                // where overlays still show, so word it as a tip, not a fact.
                let text = format!(
                    "{game} looks like it's in exclusive fullscreen. If you can't see your crosshair, \
                     switch the game to Borderless or Windowed Fullscreen in its video settings."
                );
                if self.warned_fullscreen.insert(game.to_ascii_lowercase()) {
                    self.notify("Can't see your crosshair?", &text);
                }
                warning = Some(text);
            }
        } else {
            self.set_shown(false);
        }

        let status = Status {
            focused_exe: exe.unwrap_or_default(),
            profile: resolved.profile,
            crosshair: name,
            visible: want_visible,
            fullscreen_warning: warning,
            hotkey_errors: self.hotkey_errors.clone(),
        };
        if status != self.status {
            self.status = status.clone();
            (self.sink)(UiEvent::Status(status));
        }
    }

    fn set_shown(&mut self, show: bool) {
        unsafe {
            if show != self.shown {
                ShowWindow(self.overlay, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
                self.shown = show;
            }
            if show {
                // Games and other overlays can push us down; climb back on top.
                SetWindowPos(self.overlay, HWND_TOPMOST, 0, 0, 0, 0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
            }
        }
    }

    /// Starts or stops watching the right mouse button. It is only watched
    /// while a game with "Hide while aiming" is in front.
    fn watch_aim(&mut self, on: bool) {
        if on != self.aim_watch {
            self.aim_watch = on;
            unsafe {
                if on {
                    SetTimer(self.msg, TIMER_AIM, 10, None);
                } else {
                    KillTimer(self.msg, TIMER_AIM);
                }
            }
        }
        self.aiming = on && right_button_down();
    }

    /// Runs every 10-16 ms while watching. Asking Windows whether the button is
    /// down needs no mouse hook, so it can't slow down or change any input.
    fn check_aim(&mut self) {
        let down = right_button_down();
        if self.aim_watch && down != self.aiming {
            self.aiming = down;
            self.set_shown(!down);
        }
    }

    /// The screen pixel the crosshair's centre goes on.
    fn anchor(&self, fg: HWND, own: bool, s: &scopular_core::config::Settings) -> (i32, i32) {
        unsafe {
            let game_window = !fg.is_null() && !own && fg != GetDesktopWindow() && fg != GetShellWindow();
            let monitor = match s.display.as_str() {
                DISPLAY_FOLLOW_GAME if game_window => MonitorFromWindow(fg, MONITOR_DEFAULTTOPRIMARY),
                DISPLAY_PRIMARY | DISPLAY_FOLLOW_GAME => MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY),
                name => platform::monitor_by_device(name)
                    .unwrap_or_else(|| MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY)),
            };
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(monitor, &mut mi);
            let r = mi.rcMonitor;
            let (mut cx, mut cy) = (r.left + (r.right - r.left) / 2, r.top + (r.bottom - r.top) / 2);

            // Windowed games: optionally centre on the game's own drawing area,
            // as long as it's on the chosen screen.
            if s.center_on_window && game_window && MonitorFromWindow(fg, MONITOR_DEFAULTTONULL) == monitor {
                let mut cr: RECT = std::mem::zeroed();
                if GetClientRect(fg, &mut cr) != 0 && cr.right > 0 && cr.bottom > 0 {
                    let mut tl = POINT { x: 0, y: 0 };
                    ClientToScreen(fg, &mut tl);
                    cx = tl.x + cr.right / 2;
                    cy = tl.y + cr.bottom / 2;
                }
            }
            (cx + s.offset_x, cy + s.offset_y)
        }
    }

    /// Uploads new crosshair pixels to the layered window.
    fn draw(&mut self, img: &Rendered, pos: (i32, i32)) {
        unsafe {
            let screen = GetDC(null_mut());
            let mem = CreateCompatibleDC(screen);
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = img.size as i32;
            bmi.bmiHeader.biHeight = -(img.size as i32); // top-down rows
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut core::ffi::c_void = null_mut();
            let bmp = CreateDIBSection(mem, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if !bmp.is_null() && !bits.is_null() {
                let bgra = img.to_bgra();
                std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());
                let old = SelectObject(mem, bmp);
                let dst = POINT { x: pos.0, y: pos.1 };
                let size = SIZE { cx: img.size as i32, cy: img.size as i32 };
                let src = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                UpdateLayeredWindow(self.overlay, screen, &dst, &size, mem, &src, 0, &blend, ULW_ALPHA);
                SelectObject(mem, old);
                DeleteObject(bmp);
                self.pos = pos;
            }
            DeleteDC(mem);
            ReleaseDC(null_mut(), screen);
        }
    }
}

fn right_button_down() -> bool {
    unsafe { GetAsyncKeyState(VK_RBUTTON as i32) < 0 }
}

/// True while a Direct3D app owns the screen in exclusive fullscreen.
fn exclusive_fullscreen() -> bool {
    let mut state: QUERY_USER_NOTIFICATION_STATE = 0;
    unsafe { SHQueryUserNotificationState(&mut state) >= 0 && state == QUNS_RUNNING_D3D_FULL_SCREEN }
}

/// Runs the real overlay against real mouse and keyboard input. Needs a
/// desktop and takes over the mouse for a few seconds, so it only runs when asked:
/// `cargo test -p scopular -- --ignored --nocapture`
#[cfg(test)]
mod desktop_test {
    use super::*;
    use scopular_core::{Config, GameProfile};
    use std::time::{Duration, Instant};

    /// Keeps the test's own window responsive until `done` or the time is up.
    /// Returns how long it took, or `None`.
    fn wait(limit_ms: u64, mut done: impl FnMut() -> bool) -> Option<Duration> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(limit_ms) {
            unsafe {
                let mut m: MSG = std::mem::zeroed();
                while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            if done() {
                return Some(start.elapsed());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        None
    }

    #[test]
    #[ignore = "needs a real Windows desktop"]
    fn overlay_on_a_real_desktop() {
        platform::set_dpi_aware();
        // The "game" is a window of this test program.
        let exe = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        let mut cfg = Config::default(); // Classic: green, 2 px lines, 3 px gap
        cfg.profiles.push(GameProfile { name: "Test game".into(), exe, hide_on_aim: true, ..Default::default() });
        let store = Store::for_test(cfg);
        let overlay = Overlay::start(store.clone(), Arc::new(|_| {}));

        unsafe {
            let (w, h) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let (cx, cy) = (w / 2, h / 2);
            const SS_NOTIFY: u32 = 0x100; // plain STATIC windows let clicks fall through
            let game = CreateWindowExW(
                WS_EX_TOPMOST, wide("STATIC").as_ptr(), wide("Test game").as_ptr(), WS_POPUP | WS_VISIBLE | SS_NOTIFY,
                0, 0, w, h, null_mut(), null_mut(), GetModuleHandleW(null()), null(),
            );
            wait(500, || false);
            SetCursorPos(cx + 200, cy + 200);
            // A click is the reliable way to become the focused window.
            mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0);
            mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0);
            SetForegroundWindow(game);
            assert!(wait(3000, || GetForegroundWindow() == game).is_some(), "test window never got focus");

            let win = FindWindowW(wide(OVERLAY_CLASS).as_ptr(), null());
            assert!(!win.is_null());
            let visible = || IsWindowVisible(win) != 0;
            let press = || mouse_event(MOUSEEVENTF_RIGHTDOWN, 0, 0, 0, 0);
            let release = || mouse_event(MOUSEEVENTF_RIGHTUP, 0, 0, 0, 0);
            assert!(wait(3000, visible).is_some(), "crosshair shows");
            wait(700, || false); // let a tick pass with the game focused

            // Centred on the true middle, drawn, on top, and clicks pass through.
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(win, &mut r);
            assert_eq!(((r.left + r.right), (r.top + r.bottom)), (2 * cx, 2 * cy), "centre");
            let screen = GetDC(null_mut());
            let green = |x: i32, y: i32| GetPixel(screen, x, y) == 0x0000FF00;
            for (dx, dy) in [(3, 0), (3, -1), (-4, 0), (0, 3), (-1, 3), (0, -4)] {
                assert!(green(cx + dx, cy + dy), "line pixel at {dx},{dy}: {:06x}", GetPixel(screen, cx + dx, cy + dy));
            }
            assert!(!green(cx, cy), "gap is empty");
            assert_eq!(WindowFromPoint(POINT { x: cx + 5, y: cy }), game, "clicks reach the game");

            // Hide while aiming.
            for _ in 0..3 {
                press();
                let t = wait(500, || !visible()).expect("hides while aiming");
                wait(1200, || false);
                assert!(!visible() && !green(cx + 3, cy), "stays hidden while held");
                release();
                let u = wait(500, visible).expect("comes back");
                println!("hidden after {t:?}, back after {u:?}");
                wait(200, || false);
            }

            // A PNG crosshair: every solid pixel lands exactly where it should.
            let png = include_bytes!("../../../assets/logo/png/icon-48.png");
            let style = scopular_core::Style::from_picture(scopular_core::Picture::new(scopular_core::Bitmap::open(png).unwrap()));
            let want = render(&style);
            store.lock().add(scopular_core::Crosshair { id: "png".into(), name: "PNG".into(), style });
            overlay.refresh();
            wait(500, || false);
            let (left, top) = (cx - want.size as i32 / 2, cy - want.size as i32 / 2);
            let mut solid = 0;
            for (x, y) in (0..want.size).flat_map(|y| (0..want.size).map(move |x| (x, y))) {
                let [r, g, b, a] = want.pixel(x, y).map(u32::from);
                if a == 255 {
                    solid += 1;
                    assert_eq!(GetPixel(screen, left + x as i32, top + y as i32), r | g << 8 | b << 16, "PNG pixel at {x},{y}");
                }
            }
            println!("PNG crosshair: {solid} solid pixels match");
            assert!(solid > 100);
            store.lock().active = "lib:classic".into();
            overlay.refresh();
            assert!(wait(1000, || green(cx + 3, cy)).is_some(), "back to the first crosshair");

            // Turned off, the button does nothing.
            store.lock().profiles[0].hide_on_aim = false;
            overlay.refresh();
            wait(300, || false);
            press();
            assert!(wait(700, || !visible()).is_none(), "off means off");
            // Switched on while already holding the button.
            store.lock().profiles[0].hide_on_aim = true;
            overlay.refresh();
            assert!(wait(500, || !visible()).is_some());
            release();
            assert!(wait(500, visible).is_some());

            // Never show in this game.
            store.lock().profiles[0].hide = true;
            overlay.refresh();
            assert!(wait(500, || !visible()).is_some(), "never show");
            press();
            release();
            assert!(wait(400, visible).is_none(), "aiming doesn't bring it back");
            store.lock().profiles[0].hide = false;
            overlay.refresh();
            assert!(wait(500, visible).is_some());

            // The on/off hotkey (Ctrl+Alt+F1).
            let keys = [VK_CONTROL, VK_MENU, VK_F1].map(|k| k as u8);
            keys.iter().for_each(|k| keybd_event(*k, 0, 0, 0));
            keys.iter().rev().for_each(|k| keybd_event(*k, 0, KEYEVENTF_KEYUP, 0));
            assert!(wait(1000, || !visible()).is_some(), "hotkey turns it off");
            assert!(!store.lock().enabled);

            ReleaseDC(null_mut(), screen);
            DestroyWindow(game);
        }
        overlay.quit();
    }
}
