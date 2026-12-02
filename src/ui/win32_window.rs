use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use windows::core::HSTRING;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MonitorFromWindow, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::HiDpi::{
    GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::ShellExecuteW;

#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(
        lpMutexAttributes: *const std::ffi::c_void,
        bInitialOwner: i32,
        lpName: *const u16,
    ) -> *mut std::ffi::c_void;
    fn CreateEventW(
        lpEventAttributes: *const std::ffi::c_void,
        bManualReset: i32,
        bInitialState: i32,
        lpName: *const u16,
    ) -> *mut std::ffi::c_void;
    fn OpenEventW(
        dwDesiredAccess: u32,
        bInheritHandle: i32,
        lpName: *const u16,
    ) -> *mut std::ffi::c_void;
    fn SetEvent(hEvent: *mut std::ffi::c_void) -> i32;
    fn WaitForSingleObject(hHandle: *mut std::ffi::c_void, dwMilliseconds: u32) -> u32;
}

#[link(name = "shell32")]
extern "system" {
    fn ILCreateFromPathW(pszPath: *const u16) -> *mut std::ffi::c_void;
    fn SHOpenFolderAndSelectItems(
        pidlFolder: *const std::ffi::c_void,
        cidl: u32,
        apidl: *const *const std::ffi::c_void,
        dwFlags: u32,
    ) -> i32;
    fn ILFree(pidl: *const std::ffi::c_void);
}
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowLongW, GetWindowRect, IsWindowVisible, PostMessageW, SetForegroundWindow,
    SetWindowDisplayAffinity, SetWindowLongW, SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_NOTOPMOST,
    HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SW_HIDE, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_CLOSE,
    WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

/// Enables Per-Monitor V2 DPI awareness so virtual coordinates match physical desktop pixels.
pub fn enable_per_monitor_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Extracts the Win32 `HWND` from an `eframe::CreationContext` or `eframe::Frame`.
pub fn extract_hwnd(handle_source: &impl HasWindowHandle) -> Option<isize> {
    let raw = handle_source.window_handle().ok()?.as_raw();
    match raw {
        RawWindowHandle::Win32(win32) => Some(win32.hwnd.get()),
        _ => None,
    }
}

fn to_hwnd(raw_hwnd: isize) -> HWND {
    HWND(raw_hwnd as *mut std::ffi::c_void)
}

unsafe fn monitor_work_area(hwnd: HWND) -> RECT {
    let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(hmon, &mut mi).as_bool() {
        return mi.rcWork;
    }
    let primary = crate::capture::get_primary_monitor_rect();
    RECT {
        left: primary.x,
        top: primary.y,
        right: primary.x + primary.width as i32,
        bottom: primary.y + primary.height as i32,
    }
}

/// Positions a borderless topmost window across exact virtual desktop pixel coordinates.
pub fn set_overlay_window_bounds(raw_hwnd: isize, x: i32, y: i32, width: u32, height: u32) {
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        let _ = ShowWindow(hwnd, SW_RESTORE);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            width as i32,
            height as i32,
            SWP_SHOWWINDOW,
        );
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Positions the compact floating Recording HUD without stealing focus from the target app.
pub fn set_hud_window_bounds(raw_hwnd: isize, x: i32, y: i32, width: u32, height: u32) {
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            width as i32,
            height as i32,
            SWP_SHOWWINDOW | SWP_NOACTIVATE,
        );
    }
}

/// Resizes the floating Recording HUD while keeping the user's current dragged screen position.
pub fn resize_hud_window_preserve_pos(raw_hwnd: isize, width: u32, height: u32) {
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            width as i32,
            height as i32,
            SWP_NOMOVE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

/// Excludes or includes the window in screen captures (`WDA_EXCLUDEFROMCAPTURE`).
pub fn set_exclude_from_capture(raw_hwnd: isize, exclude: bool) {
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        let affinity = if exclude {
            WDA_EXCLUDEFROMCAPTURE
        } else {
            WDA_NONE
        };
        let _ = SetWindowDisplayAffinity(hwnd, affinity);
    }
}

unsafe fn ensure_taskbar_style(hwnd: HWND) {
    let current = GetWindowLongW(hwnd, GWL_EXSTYLE);
    let updated = (current | WS_EX_APPWINDOW.0 as i32) & !(WS_EX_TOOLWINDOW.0 as i32);
    if updated != current {
        SetWindowLongW(hwnd, GWL_EXSTYLE, updated);
    }
}

/// Switches `WS_EX_TOOLWINDOW` vs `WS_EX_APPWINDOW` cleanly so hidden wakeups never flash in the taskbar.
pub fn set_toolwindow_style(raw_hwnd: isize, toolwindow: bool) {
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        let current = GetWindowLongW(hwnd, GWL_EXSTYLE);
        let updated = if toolwindow {
            (current | WS_EX_TOOLWINDOW.0 as i32) & !(WS_EX_APPWINDOW.0 as i32)
        } else {
            (current | WS_EX_APPWINDOW.0 as i32) & !(WS_EX_TOOLWINDOW.0 as i32)
        };
        if updated != current {
            SetWindowLongW(hwnd, GWL_EXSTYLE, updated);
        }
    }
}

/// Temporarily shows a 1x1 tool-window off-screen (`-32000, -32000`) so `winit`/`eframe` runs `App::update`.
pub fn wake_hidden_window_offscreen(raw_hwnd: isize) {
    set_toolwindow_style(raw_hwnd, true);
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        let _ = SetWindowPos(
            hwnd,
            HWND_NOTOPMOST,
            -32000,
            -32000,
            1,
            1,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = InvalidateRect(hwnd, None, false);
    }
}

/// Returns the primary monitor work area in logical points `(x, y, width, height)` for initial window placement.
pub fn get_primary_monitor_work_area_logical() -> (f32, f32, f32, f32) {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let work = if GetMonitorInfoW(hmon, &mut mi).as_bool() {
            mi.rcWork
        } else {
            let primary = crate::capture::get_primary_monitor_rect();
            RECT {
                left: primary.x,
                top: primary.y,
                right: primary.x + primary.width as i32,
                bottom: primary.y + primary.height as i32,
            }
        };
        let dpi = GetDpiForSystem().max(96) as f32;
        let scale = dpi / 96.0;
        let w = ((work.right - work.left).max(800) as f32) / scale;
        let h = ((work.bottom - work.top).max(520) as f32) / scale;
        (work.left as f32 / scale, work.top as f32 / scale, w, h)
    }
}

/// Maximizes the borderless dashboard window cleanly to the monitor work area (preserving the taskbar).
pub fn maximize_to_work_area(raw_hwnd: isize, always_on_top: bool) {
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        ensure_taskbar_style(hwnd);
        let work = monitor_work_area(hwnd);
        let mut cur = RECT::default();
        if GetWindowRect(hwnd, &mut cur).is_ok()
            && cur.left == work.left
            && cur.top == work.top
            && cur.right == work.right
            && cur.bottom == work.bottom
            && IsWindowVisible(hwnd).as_bool()
        {
            let _ = SetForegroundWindow(hwnd);
            return;
        }
        let work_w = (work.right - work.left).max(800);
        let work_h = (work.bottom - work.top).max(520);
        let z_order = if always_on_top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetWindowPos(
            hwnd,
            z_order,
            work.left,
            work.top,
            work_w,
            work_h,
            SWP_SHOWWINDOW | SWP_FRAMECHANGED,
        );
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Restores the borderless dashboard window centered within the monitor work area.
pub fn restore_centered_window(raw_hwnd: isize, width: u32, height: u32, always_on_top: bool) {
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        ensure_taskbar_style(hwnd);
        let work = monitor_work_area(hwnd);
        let work_w = (work.right - work.left).max(800);
        let work_h = (work.bottom - work.top).max(520);
        let w = (width as i32).min(work_w - 20).max(800);
        let h = (height as i32).min(work_h - 20).max(520);
        let x = work.left + (work_w - w) / 2;
        let y = work.top + (work_h - h) / 2;
        let z_order = if always_on_top {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetWindowPos(
            hwnd,
            z_order,
            x,
            y,
            w,
            h,
            SWP_SHOWWINDOW | SWP_FRAMECHANGED,
        );
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Hides the window cleanly to the system tray.
pub fn hide_window(raw_hwnd: isize) {
    set_toolwindow_style(raw_hwnd, true);
    unsafe {
        let _ = ShowWindow(to_hwnd(raw_hwnd), SW_HIDE);
    }
}

/// Wakes a hidden `eframe` window without activating it so `App::update` processes background events.
pub fn wake_hidden_window(raw_hwnd: isize) {
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        let _ = InvalidateRect(hwnd, None, false);
    }
}

/// Posts `WM_CLOSE` to the Win32 window so `winit` wakes immediately even when hidden in tray.
pub fn post_close_message(raw_hwnd: isize) {
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
    }
}

/// Returns `true` if the Win32 window currently has `WS_VISIBLE`.
pub fn is_window_visible(raw_hwnd: isize) -> bool {
    unsafe { IsWindowVisible(to_hwnd(raw_hwnd)).as_bool() }
}

/// Shows and raises the window without altering size or frame state.
pub fn bring_to_foreground(raw_hwnd: isize) {
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        ensure_taskbar_style(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Wakes a hidden window off-screen (`1x1` at `-32000,-32000`) so pending tray/show events process immediately.
pub fn wake_window_no_activate(raw_hwnd: isize) {
    wake_hidden_window_offscreen(raw_hwnd);
}

/// Opens a folder or launches a file using its default Windows application.
pub fn open_path_in_explorer(path: &Path) {
    let target = HSTRING::from(path.as_os_str());
    let verb = HSTRING::from("open");
    unsafe {
        ShellExecuteW(None, &verb, &target, None, None, SW_SHOW);
    }
}

/// Reveals and selects a file inside Windows Explorer using native Shell selection APIs.
pub fn reveal_file_in_explorer(path: &Path) {
    let raw_str = path.to_string_lossy().replace('/', "\\");
    let win_path = raw_str.strip_prefix(r"\\?\").unwrap_or(&raw_str).to_string();
    let normalized = Path::new(&win_path);

    if normalized.exists() {
        let mut wide: Vec<u16> = win_path.encode_utf16().collect();
        wide.push(0);
        let selected_via_shell = unsafe {
            let pidl = ILCreateFromPathW(wide.as_ptr());
            if !pidl.is_null() {
                let hr = SHOpenFolderAndSelectItems(pidl, 0, std::ptr::null(), 0);
                ILFree(pidl);
                hr >= 0
            } else {
                false
            }
        };
        if selected_via_shell {
            return;
        }
        let _ = std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{win_path}\""))
            .spawn();
    } else if let Some(parent) = normalized.parent() {
        let _ = std::fs::create_dir_all(parent);
        open_path_in_explorer(parent);
    }
}

/// Opens a media file with its default Windows application.
pub fn open_path_default(path: &Path) {
    open_path_in_explorer(path);
}

/// Locates Notepad++ on the local Windows system if installed.
pub fn find_notepad_plus_plus() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = vec![
        PathBuf::from(r"C:\Program Files\Notepad++\notepad++.exe"),
        PathBuf::from(r"C:\Program Files (x86)\Notepad++\notepad++.exe"),
    ];
    if let Some(local_app) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(local_app)
                .join("Notepad++")
                .join("notepad++.exe"),
        );
    }
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            candidates.push(dir.join("notepad++.exe"));
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// Opens a log file in Notepad++ if installed, otherwise falls back to Windows Notepad.
pub fn open_log_in_text_editor(path: &Path) -> &'static str {
    if let Some(npp) = find_notepad_plus_plus() {
        if std::process::Command::new(npp).arg(path).spawn().is_ok() {
            return "Opened log in Notepad++";
        }
    }
    let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
    "Opened log in Notepad"
}

/// Waits for the Desktop Window Manager to finish composing the current frame (replaces fixed sleep).
pub fn flush_dwm() {
    unsafe {
        let _ = DwmFlush();
    }
}

/// Named Win32 mutex guard enforcing a single running RustyShare GUI instance.
pub struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Attempts to acquire the single-instance Win32 mutex; returns `None` if already running.
pub fn acquire_single_instance_mutex() -> Option<SingleInstanceGuard> {
    let mut name: Vec<u16> = "Local\\RustyShare_SingleInstance_Mutex".encode_utf16().collect();
    name.push(0);
    unsafe {
        let raw = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if raw.is_null() {
            return None;
        }
        let handle = HANDLE(raw);
        if windows::Win32::Foundation::GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return None;
        }
        Some(SingleInstanceGuard(handle))
    }
}

/// Default named Win32 event signaled by secondary launches to unhide and show the dashboard.
pub const SHOW_WINDOW_EVENT_NAME: &str = "Local\\RustyShare_ShowWindow_Event";

/// Auto-reset Win32 event used by secondary launches to signal the tray-hidden instance to show the dashboard.
pub struct ShowWindowEvent(HANDLE);

impl Drop for ShowWindowEvent {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

impl ShowWindowEvent {
    /// Creates an auto-reset, initially non-signaled named Win32 event.
    pub fn create_named(name: &str) -> Option<Self> {
        let mut wide: Vec<u16> = name.encode_utf16().collect();
        wide.push(0);
        unsafe {
            let raw = CreateEventW(std::ptr::null(), 0, 0, wide.as_ptr());
            if raw.is_null() {
                return None;
            }
            Some(Self(HANDLE(raw)))
        }
    }

    /// Creates the default `SHOW_WINDOW_EVENT_NAME` event for the primary RustyShare instance.
    pub fn create_default() -> Option<Self> {
        Self::create_named(SHOW_WINDOW_EVENT_NAME)
    }

    /// Non-blocking check returning `true` once per signal (auto-resets cleanly).
    pub fn poll_signaled(&self) -> bool {
        unsafe { WaitForSingleObject(self.0 .0, 0) == 0 }
    }
}

/// Signals an existing `ShowWindowEvent` by name; returns `true` if opened and signaled.
pub fn signal_show_window_event(name: &str) -> bool {
    const EVENT_MODIFY_STATE: u32 = 0x0002;
    let mut wide: Vec<u16> = name.encode_utf16().collect();
    wide.push(0);
    unsafe {
        let raw = OpenEventW(EVENT_MODIFY_STATE, 0, wide.as_ptr());
        if raw.is_null() {
            return false;
        }
        let ok = SetEvent(raw) != 0;
        let _ = CloseHandle(HANDLE(raw));
        ok
    }
}

/// Brings an already-running RustyShare window back from tray/background to the foreground.
pub fn focus_existing_rustyshare_window() {
    let signaled = signal_show_window_event(SHOW_WINDOW_EVENT_NAME);
    let title = HSTRING::from("RustyShare");
    unsafe {
        if let Ok(hwnd) = FindWindowW(None, &title) {
            if !hwnd.0.is_null() {
                if signaled {
                    wake_hidden_window_offscreen(hwnd.0 as isize);
                } else {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                    let _ = SetForegroundWindow(hwnd);
                }
            }
        }
    }
}

/// Adds or removes RustyShare from Windows user login startup (`HKCU\...\Run`).
pub fn set_start_with_windows(enable: bool) -> Result<(), String> {
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    if enable {
        let exe = std::env::current_exe()
            .map_err(|err| format!("Failed to locate executable path: {err}"))?;
        let val = format!("\"{}\" --minimized", exe.display());
        let out = std::process::Command::new("reg.exe")
            .args(["add", key, "/v", "RustyShare", "/t", "REG_SZ", "/d", &val, "/f"])
            .output()
            .map_err(|err| format!("Failed to run reg.exe: {err}"))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
    } else {
        let _ = std::process::Command::new("reg.exe")
            .args(["delete", key, "/v", "RustyShare", "/f"])
            .output();
    }
    Ok(())
}

/// Launches an elevated PowerShell UAC prompt to install a Windows OCR language pack capability.
pub fn install_ocr_language_pack_elevated(tag: &str) {
    let clean: String = tag
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    if clean.is_empty() {
        return;
    }
    let script = format!(
        "Add-WindowsCapability -Online -Name 'Language.OCR~~~{clean}~0.0.1.0'; Write-Host 'Done. You can close this window.'; Start-Sleep -Seconds 3"
    );
    let file = HSTRING::from("powershell.exe");
    let verb = HSTRING::from("runas");
    let params = HSTRING::from(format!("-NoProfile -ExecutionPolicy Bypass -Command \"{script}\""));
    unsafe {
        ShellExecuteW(None, &verb, &file, &params, None, SW_SHOW);
    }
}