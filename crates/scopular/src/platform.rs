//! Small OS helpers used by both the window and the overlay. The non-Windows
//! versions are stand-ins so the UI can be built and previewed on Linux.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorInfo {
    /// Windows device name, e.g. `\\.\DISPLAY2` (what the config stores).
    pub device: String,
    pub width: i32,
    pub height: i32,
    pub primary: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningApp {
    pub exe: String,
    pub title: String,
}

#[cfg(windows)]
pub const PICK_TITLE: &str = "Choose a PNG for your crosshair";

#[cfg(windows)]
pub use win::*;

#[cfg(windows)]
mod win {
    use super::*;
    use std::collections::HashMap;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    use windows_sys::Win32::System::Registry::*;
    use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentProcessId};
    use windows_sys::Win32::UI::HiDpi::*;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    pub fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn from_wide(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }

    pub fn set_dpi_aware() {
        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    }

    /// If Scopular is already running, asks it to show its window and returns false.
    pub fn claim_single_instance() -> bool {
        unsafe {
            let name = wide("Local\\OpifexScopularSingleInstance");
            let h = CreateMutexW(null(), 0, name.as_ptr());
            if !h.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
                let class = wide(crate::overlay_win::MSG_WINDOW_CLASS);
                let other = FindWindowW(class.as_ptr(), null());
                if !other.is_null() {
                    PostMessageW(other, crate::overlay_win::WM_APP_SHOW, 0, 0);
                }
                return false;
            }
            // The mutex handle is intentionally leaked: it lives as long as the process.
            true
        }
    }

    /// pid -> exe file name for every running process. Uses a snapshot, so no
    /// process (games included) is ever opened.
    pub fn process_names() -> HashMap<u32, String> {
        let mut map = HashMap::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE {
                return map;
            }
            let mut pe: PROCESSENTRY32W = std::mem::zeroed();
            pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            if Process32FirstW(snap, &mut pe) != 0 {
                loop {
                    map.insert(pe.th32ProcessID, from_wide(&pe.szExeFile));
                    if Process32NextW(snap, &mut pe) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }
        map
    }

    unsafe extern "system" fn collect_monitor(h: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let list = &mut *(data as *mut Vec<(HMONITOR, MonitorInfo)>);
        let mut mi: MONITORINFOEXW = std::mem::zeroed();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(h, &mut mi as *mut MONITORINFOEXW as *mut MONITORINFO) != 0 {
            let r = mi.monitorInfo.rcMonitor;
            list.push((h, MonitorInfo {
                device: from_wide(&mi.szDevice),
                width: r.right - r.left,
                height: r.bottom - r.top,
                primary: mi.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
            }));
        }
        1
    }

    fn monitor_list() -> Vec<(HMONITOR, MonitorInfo)> {
        let mut list: Vec<(HMONITOR, MonitorInfo)> = Vec::new();
        unsafe {
            EnumDisplayMonitors(null_mut(), null(), Some(collect_monitor), &mut list as *mut _ as LPARAM);
        }
        list
    }

    pub fn monitors() -> Vec<MonitorInfo> {
        monitor_list().into_iter().map(|(_, m)| m).collect()
    }

    pub fn monitor_by_device(device: &str) -> Option<HMONITOR> {
        monitor_list().into_iter().find(|(_, m)| m.device.eq_ignore_ascii_case(device)).map(|(h, _)| h)
    }

    struct EnumCtx {
        own_pid: u32,
        pids: Vec<(u32, String)>,
    }

    unsafe extern "system" fn collect_window(hwnd: HWND, data: LPARAM) -> BOOL {
        let ctx = &mut *(data as *mut EnumCtx);
        if IsWindowVisible(hwnd) == 0 || !GetWindow(hwnd, GW_OWNER).is_null() {
            return 1;
        }
        if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 {
            return 1;
        }
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return 1;
        }
        let mut buf = vec![0u16; len as usize + 1];
        GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != 0 && pid != ctx.own_pid {
            ctx.pids.push((pid, from_wide(&buf)));
        }
        1
    }

    /// Apps with a visible window, for the "pick a running game" list.
    pub fn running_apps() -> Vec<RunningApp> {
        const SKIP: &[&str] = &["explorer.exe", "applicationframehost.exe", "textinputhost.exe", "systemsettings.exe"];
        let mut ctx = EnumCtx { own_pid: unsafe { GetCurrentProcessId() }, pids: Vec::new() };
        unsafe { EnumWindows(Some(collect_window), &mut ctx as *mut _ as LPARAM) };
        let names = process_names();
        let mut out: Vec<RunningApp> = Vec::new();
        for (pid, title) in ctx.pids {
            let Some(exe) = names.get(&pid) else { continue };
            if SKIP.contains(&exe.to_ascii_lowercase().as_str()) || out.iter().any(|a| a.exe.eq_ignore_ascii_case(exe)) {
                continue;
            }
            out.push(RunningApp { exe: exe.clone(), title });
        }
        out.sort_by_key(|a| a.exe.to_ascii_lowercase());
        out
    }

    const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const RUN_VALUE: &str = "Scopular";

    /// Adds/removes Scopular from "start with Windows" (current user only).
    pub fn set_autostart(on: bool) -> Result<(), String> {
        unsafe {
            let key = wide(RUN_KEY);
            let name = wide(RUN_VALUE);
            if on {
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                let cmd = wide(&format!("\"{}\" --tray", exe.display()));
                let rc = RegSetKeyValueW(
                    HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ,
                    cmd.as_ptr() as *const _, (cmd.len() * 2) as u32,
                );
                if rc != ERROR_SUCCESS {
                    return Err(format!("Windows refused (error {rc})"));
                }
            } else {
                let rc = RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr());
                if rc != ERROR_SUCCESS && rc != ERROR_FILE_NOT_FOUND {
                    return Err(format!("Windows refused (error {rc})"));
                }
            }
        }
        Ok(())
    }

    /// Asks the user for a PNG. Blocks until they choose or cancel, so call it
    /// on its own thread. `owner` is the window the dialog belongs to.
    pub fn pick_png(owner: isize) -> Option<std::path::PathBuf> {
        use std::os::windows::ffi::OsStringExt;
        use windows_sys::Win32::System::Com::*;
        use windows_sys::Win32::UI::Controls::Dialogs::*;
        // Folders from cloud drives and the like need COM on this thread.
        let com = unsafe { CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32) };
        let filter = wide("PNG pictures\0*.png\0All files\0*.*\0");
        let title = wide(PICK_TITLE);
        let mut file = vec![0u16; 32768];
        let ok = unsafe {
            let mut ofn: OPENFILENAMEW = std::mem::zeroed();
            ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
            ofn.hwndOwner = owner as HWND;
            ofn.lpstrFilter = filter.as_ptr();
            ofn.lpstrFile = file.as_mut_ptr();
            ofn.nMaxFile = file.len() as u32;
            ofn.lpstrTitle = title.as_ptr();
            ofn.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR;
            GetOpenFileNameW(&mut ofn) != 0
        };
        if com >= 0 {
            unsafe { CoUninitialize() };
        }
        let end = file.iter().position(|&c| c == 0)?;
        ok.then(|| std::ffi::OsString::from_wide(&file[..end]).into())
    }

    fn shell_open(target: &str) {
        unsafe {
            let op = wide("open");
            let t = wide(target);
            ShellExecuteW(null_mut(), op.as_ptr(), t.as_ptr(), null(), null(), SW_SHOWNORMAL);
        }
    }

    pub fn open_url(url: &str) {
        shell_open(url);
    }

    pub fn open_folder(path: &std::path::Path) {
        let _ = std::fs::create_dir_all(path);
        shell_open(&path.display().to_string());
    }
}

#[cfg(not(windows))]
pub use other::*;

#[cfg(not(windows))]
mod other {
    use super::*;

    pub fn monitors() -> Vec<MonitorInfo> {
        vec![
            MonitorInfo { device: "\\\\.\\DISPLAY1".into(), width: 2560, height: 1440, primary: true },
            MonitorInfo { device: "\\\\.\\DISPLAY2".into(), width: 1920, height: 1080, primary: false },
        ]
    }

    pub fn running_apps() -> Vec<RunningApp> {
        vec![
            RunningApp { exe: "EscapeFromTarkov.exe".into(), title: "EscapeFromTarkov".into() },
            RunningApp { exe: "Discord.exe".into(), title: "Discord".into() },
        ]
    }

    pub fn set_autostart(_on: bool) -> Result<(), String> {
        Ok(())
    }

    /// The file named in SCOPULAR_PICK, as if the user had chosen it.
    pub fn pick_png(_owner: isize) -> Option<std::path::PathBuf> {
        std::env::var_os("SCOPULAR_PICK").map(Into::into)
    }

    pub fn open_url(url: &str) {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }

    pub fn open_folder(path: &std::path::Path) {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

/// Run with `cargo test -p scopular -- --ignored --nocapture --test-threads=1`.
#[cfg(all(test, windows))]
mod picker_test {
    use super::*;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    /// Opens the picker, fills in the file name box, presses `button`.
    fn pick(text: &str, button: i32) -> Option<std::path::PathBuf> {
        let dialog = std::thread::spawn(|| pick_png(0));
        let start = Instant::now();
        let class = wide("#32770");
        let title = wide(PICK_TITLE);
        const NAME_BOX: i32 = 0x47C;
        let hwnd = loop {
            assert!(start.elapsed() < Duration::from_secs(30), "the file picker never opened");
            std::thread::sleep(Duration::from_millis(100));
            let h = unsafe { FindWindowW(class.as_ptr(), title.as_ptr()) };
            if !h.is_null() && unsafe { IsWindowVisible(h) != 0 && !GetDlgItem(h, NAME_BOX).is_null() } {
                break h;
            }
        };
        std::thread::sleep(Duration::from_millis(800));
        unsafe {
            SetDlgItemTextW(hwnd, NAME_BOX, wide(text).as_ptr());
            std::thread::sleep(Duration::from_millis(300));
            PostMessageW(hwnd, WM_COMMAND, button as usize, 0);
        }
        while !dialog.is_finished() {
            assert!(start.elapsed() < Duration::from_secs(60), "the file picker never closed");
            std::thread::sleep(Duration::from_millis(50));
        }
        dialog.join().unwrap()
    }

    #[test]
    #[ignore = "needs a real Windows desktop"]
    fn picking_a_file() {
        let dir = std::env::temp_dir().join("scopular test ünï");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("my crosshair ✚.png");
        std::fs::write(&file, b"x").unwrap();
        let before = std::env::current_dir().unwrap();
        // Compare the files themselves: Windows may spell the folder in short form.
        let picked = pick(&file.display().to_string(), IDOK).expect("a file was picked");
        assert_eq!(picked.canonicalize().unwrap(), file.canonicalize().unwrap());
        assert_eq!(pick("", IDCANCEL), None);
        assert_eq!(std::env::current_dir().unwrap(), before, "the picker must not move us to another folder");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
