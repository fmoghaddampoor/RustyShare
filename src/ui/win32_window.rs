use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::mem::size_of;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, InvalidateRect, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::ShellExecuteW;

#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(
        lpMutexAttributes: *const std::ffi::c_void,
        bInitialOwner: i32,
        lpName: *const u16,
    ) -> *mut std::ffi::c_void;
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
    FindWindowW, GetWindowLongW, PostMessageW, SetForegroundWindow, SetWindowDisplayAffinity,
    SetWindowLongW, SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_NOTOPMOST, HWND_TOPMOST,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, SW_RESTORE, SW_SHOW,
    SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_CLOSE, WS_EX_APPWINDOW,
    WS_EX_TOOLWINDOW,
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

/// Maximizes the borderless dashboard window cleanly to the monitor work area (preserving the taskbar).
pub fn maximize_to_work_area(raw_hwnd: isize, always_on_top: bool) {
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        ensure_taskbar_style(hwnd);
        let work = monitor_work_area(hwnd);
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

/// Briefly wakes a hidden window without stealing focus so tray clicks trigger an immediate `update`.
pub fn wake_window_no_activate(raw_hwnd: isize) {
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = InvalidateRect(hwnd, None, false);
    }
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

/// Brings an already-running RustyShare window back from tray/background to the foreground.
pub fn focus_existing_rustyshare_window() {
    let title = HSTRING::from("RustyShare");
    unsafe {
        if let Ok(hwnd) = FindWindowW(None, &title) {
            if !hwnd.0.is_null() {
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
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