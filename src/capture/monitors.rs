use serde::{Deserialize, Serialize};
use std::mem::size_of;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowLongW,
    GetWindowRect, GetWindowTextW, IsIconic, IsWindowVisible, GWL_EXSTYLE, MONITORINFOF_PRIMARY,
    SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, WS_EX_TOOLWINDOW,
};

/// Screen-space rectangle in virtual desktop pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureRect {
    /// Left coordinate in virtual desktop pixels.
    pub x: i32,
    /// Top coordinate in virtual desktop pixels.
    pub y: i32,
    /// Number of horizontal pixels in the rectangle.
    pub width: u32,
    /// Number of vertical pixels in the rectangle.
    pub height: u32,
}

impl CaptureRect {
    /// Creates a new `CaptureRect`.
    pub fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Ensures width and height are even and at least 2x2 (required by H.264 encoders).
    pub fn clamp_to_even(self) -> Self {
        let even_w = (self.width.max(2) / 2) * 2;
        let even_h = (self.height.max(2) / 2) * 2;
        Self {
            x: self.x,
            y: self.y,
            width: even_w.max(2),
            height: even_h.max(2),
        }
    }

    /// Normalizes two corner points into a non-zero `CaptureRect`.
    pub fn from_points(x1: i32, y1: i32, x2: i32, y2: i32) -> Self {
        let left = x1.min(x2);
        let top = y1.min(y2);
        let width = x1.abs_diff(x2).max(1);
        let height = y1.abs_diff(y2).max(1);
        Self {
            x: left,
            y: top,
            width,
            height,
        }
    }

    /// Returns true if `(px, py)` lies inside this rectangle.
    pub fn contains_point(self, px: i32, py: i32) -> bool {
        px >= self.x && self.x.abs_diff(px) < self.width
            && py >= self.y && self.y.abs_diff(py) < self.height
    }

    /// Returns the intersection of `self` and `other`, or `None` if disjoint.
    pub fn intersect(self, other: CaptureRect) -> Option<CaptureRect> {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let r_self = i64::from(self.x) + i64::from(self.width);
        let b_self = i64::from(self.y) + i64::from(self.height);
        let r_other = i64::from(other.x) + i64::from(other.width);
        let b_other = i64::from(other.y) + i64::from(other.height);
        let x1 = r_self.min(r_other);
        let y1 = b_self.min(b_other);
        if x1 <= i64::from(x0) || y1 <= i64::from(y0) {
            return None;
        }
        Some(CaptureRect::new(
            x0,
            y0,
            (x1 - i64::from(x0)) as u32,
            (y1 - i64::from(y0)) as u32,
        ))
    }
}

/// Metadata describing a visible desktop window in top-to-bottom Z-order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowInfo {
    pub title: String,
    pub rect: CaptureRect,
}

/// Metadata describing an attached physical/virtual monitor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub index: usize,
    pub name: String,
    pub rect: CaptureRect,
    pub is_primary: bool,
}

unsafe extern "system" fn enum_monitor_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let monitors = &mut *(lparam.0 as *mut Vec<MonitorInfo>);
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(hmonitor, &mut info.monitorInfo as *mut _).as_bool() {
        let r = info.monitorInfo.rcMonitor;
        let width = (r.right - r.left).max(1) as u32;
        let height = (r.bottom - r.top).max(1) as u32;
        let end = info
            .szDevice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szDevice.len());
        let name = String::from_utf16_lossy(&info.szDevice[..end]);
        let is_primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;
        let index = monitors.len();
        monitors.push(MonitorInfo {
            index,
            name,
            rect: CaptureRect::new(r.left, r.top, width, height),
            is_primary,
        });
    }
    BOOL(1)
}

/// Enumerates all active Windows display monitors.
pub fn enumerate_monitors() -> Vec<MonitorInfo> {
    let mut monitors: Vec<MonitorInfo> = Vec::new();
    let ptr = &mut monitors as *mut Vec<MonitorInfo> as isize;
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(enum_monitor_proc), LPARAM(ptr));
    }
    if monitors.is_empty() {
        let rect = get_virtual_screen_rect();
        monitors.push(MonitorInfo {
            index: 0,
            name: "Primary".to_string(),
            rect,
            is_primary: true,
        });
    }
    monitors
}

/// Returns the bounding rectangle covering all monitors in virtual screen coordinates.
pub fn get_virtual_screen_rect() -> CaptureRect {
    unsafe {
        let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let mut w = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let mut h = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if w <= 0 || h <= 0 {
            w = GetSystemMetrics(SM_CXSCREEN).max(1920);
            h = GetSystemMetrics(SM_CYSCREEN).max(1080);
            return CaptureRect::new(0, 0, w as u32, h as u32);
        }
        CaptureRect::new(x, y, w as u32, h as u32)
    }
}

/// Returns the primary monitor's rectangle.
pub fn get_primary_monitor_rect() -> CaptureRect {
    let monitors = enumerate_monitors();
    monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| monitors.first())
        .map(|m| m.rect)
        .unwrap_or_else(get_virtual_screen_rect)
}

/// Returns the screen rectangle of the current foreground window.
pub fn get_active_window_rect() -> Result<CaptureRect, String> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return Err("No active foreground window found".to_string());
        }
        let mut rect = RECT::default();
        let dwm_res = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rect as *mut RECT as *mut _,
            size_of::<RECT>() as u32,
        );
        if dwm_res.is_err() {
            GetWindowRect(hwnd, &mut rect)
                .map_err(|err| format!("GetWindowRect failed: {err}"))?;
        }
        let width = (rect.right - rect.left).max(1) as u32;
        let height = (rect.bottom - rect.top).max(1) as u32;
        Ok(CaptureRect::new(rect.left, rect.top, width, height))
    }
}

/// Returns the current Win32 cursor position in virtual screen coordinates.
pub fn get_cursor_screen_pos() -> Option<(i32, i32)> {
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_ok() {
            Some((pt.x, pt.y))
        } else {
            None
        }
    }
}

struct EnumWindowsState {
    exclude_hwnd: Option<isize>,
    virtual_rect: CaptureRect,
    windows: Vec<WindowInfo>,
}

unsafe extern "system" fn enum_window_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let state = &mut *(lparam.0 as *mut EnumWindowsState);
    if state.exclude_hwnd == Some(hwnd.0 as isize) {
        return BOOL(1);
    }
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return BOOL(1);
    }

    let mut cloaked: u32 = 0;
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut _,
        size_of::<u32>() as u32,
    )
    .is_ok()
        && cloaked != 0
    {
        return BOOL(1);
    }

    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
    if (ex_style & WS_EX_TOOLWINDOW.0 as i32) != 0 {
        return BOOL(1);
    }

    let mut buf = [0u16; 256];
    let len = GetWindowTextW(hwnd, &mut buf);
    if len <= 0 {
        return BOOL(1);
    }
    let title = String::from_utf16_lossy(&buf[..len as usize]);
    let trimmed = title.trim();
    if trimmed.is_empty()
        || matches!(
            trimmed,
            "Program Manager"
                | "Windows Input Experience"
                | "Default IME"
                | "MSCTFIME UI"
                | "RustyShare"
        )
    {
        return BOOL(1);
    }

    let mut rect = RECT::default();
    let dwm_res = DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut rect as *mut RECT as *mut _,
        size_of::<RECT>() as u32,
    );
    if dwm_res.is_err() && GetWindowRect(hwnd, &mut rect).is_err() {
        return BOOL(1);
    }

    let raw_w = rect.right - rect.left;
    let raw_h = rect.bottom - rect.top;
    if raw_w < 24 || raw_h < 24 {
        return BOOL(1);
    }

    let raw_rect = CaptureRect::new(rect.left, rect.top, raw_w as u32, raw_h as u32);
    if let Some(clamped) = raw_rect.intersect(state.virtual_rect) {
        if clamped.width >= 24 && clamped.height >= 24 {
            state.windows.push(WindowInfo {
                title: trimmed.to_string(),
                rect: clamped,
            });
        }
    }

    BOOL(1)
}

/// Enumerates visible, non-cloaked desktop windows in top-to-bottom Z-order.
pub fn enumerate_visible_windows(exclude_hwnd: Option<isize>) -> Vec<WindowInfo> {
    let mut state = EnumWindowsState {
        exclude_hwnd,
        virtual_rect: get_virtual_screen_rect(),
        windows: Vec::new(),
    };
    let ptr = &mut state as *mut EnumWindowsState as isize;
    unsafe {
        let _ = EnumWindows(Some(enum_window_proc), LPARAM(ptr));
    }
    state.windows
}

#[link(name = "user32")]
extern "system" {
    fn GetWindowThreadProcessId(hWnd: *mut std::ffi::c_void, lpdwProcessId: *mut u32) -> u32;
}

#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(dwDesiredAccess: u32, bInheritHandle: i32, dwProcessId: u32) -> *mut std::ffi::c_void;
    fn QueryFullProcessImageNameW(
        hProcess: *mut std::ffi::c_void,
        dwFlags: u32,
        lpExeName: *mut u16,
        lpdwSize: *mut u32,
    ) -> i32;
    fn CloseHandle(hObject: *mut std::ffi::c_void) -> i32;
}

/// Returns `(foreground_window_title, foreground_process_name)` for filename template tokens `%t` and `%pn`.
pub fn get_foreground_window_meta() -> (Option<String>, Option<String>) {
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return (None, None);
        }

        let mut title_buf = [0u16; 256];
        let t_len = GetWindowTextW(hwnd, &mut title_buf);
        let title = if t_len > 0 {
            let s = String::from_utf16_lossy(&title_buf[..t_len as usize])
                .trim()
                .to_string();
            if s.is_empty() {
                None
            } else {
                Some(s)
            }
        } else {
            None
        };

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd.0, &mut pid);
        let proc_name = if pid != 0 {
            let hproc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if !hproc.is_null() {
                let mut path_buf = [0u16; 512];
                let mut sz = path_buf.len() as u32;
                let ok = QueryFullProcessImageNameW(hproc, 0, path_buf.as_mut_ptr(), &mut sz);
                let _ = CloseHandle(hproc);
                if ok != 0 && sz > 0 {
                    let full = String::from_utf16_lossy(&path_buf[..sz as usize]);
                    std::path::Path::new(&full)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .map(|s| s.to_string())
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        (title, proc_name)
    }
}

/// Detailed desktop window metadata used by the Window Inspector utility.
#[derive(Debug, Clone)]
pub struct DetailedWindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub class_name: String,
    pub pid: u32,
    pub rect: CaptureRect,
}

#[link(name = "user32")]
extern "system" {
    fn WindowFromPoint(Point: POINT) -> HWND;
    fn GetClassNameW(hWnd: HWND, lpClassName: *mut u16, nMaxCount: i32) -> i32;
}

/// Returns the child control / sub-window rectangle under `(vx, vy)` for `Ctrl`-hover snapping.
pub fn get_child_control_rect_at(vx: i32, vy: i32) -> Option<(String, CaptureRect)> {
    unsafe {
        let hwnd = WindowFromPoint(POINT { x: vx, y: vy });
        if hwnd.0.is_null() {
            return None;
        }
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return None;
        }
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w < 8 || h < 8 {
            return None;
        }
        let mut cls_buf = [0u16; 128];
        let clen = GetClassNameW(hwnd, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
        let cls = if clen > 0 {
            String::from_utf16_lossy(&cls_buf[..clen as usize])
        } else {
            "Control".to_string()
        };
        let mut txt_buf = [0u16; 128];
        let tlen = GetWindowTextW(hwnd, &mut txt_buf);
        let txt = if tlen > 0 {
            String::from_utf16_lossy(&txt_buf[..tlen as usize])
                .trim()
                .to_string()
        } else {
            String::new()
        };
        let label = if txt.is_empty() {
            format!("[{cls}]")
        } else {
            format!("{txt} [{cls}]")
        };
        Some((label, CaptureRect::new(rect.left, rect.top, w as u32, h as u32)))
    }
}

struct EnumDetailedState {
    exclude_hwnd: Option<isize>,
    windows: Vec<DetailedWindowInfo>,
}

unsafe extern "system" fn enum_detailed_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let state = &mut *(lparam.0 as *mut EnumDetailedState);
    if state.exclude_hwnd == Some(hwnd.0 as isize) {
        return BOOL(1);
    }
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return BOOL(1);
    }
    let mut cloaked: u32 = 0;
    if DwmGetWindowAttribute(
        hwnd,
        DWMWA_CLOAKED,
        &mut cloaked as *mut u32 as *mut _,
        size_of::<u32>() as u32,
    )
    .is_ok()
        && cloaked != 0
    {
        return BOOL(1);
    }
    let mut buf = [0u16; 256];
    let len = GetWindowTextW(hwnd, &mut buf);
    if len <= 0 {
        return BOOL(1);
    }
    let title = String::from_utf16_lossy(&buf[..len as usize]).trim().to_string();
    if title.is_empty() {
        return BOOL(1);
    }
    let mut cls_buf = [0u16; 128];
    let clen = GetClassNameW(hwnd, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
    let class_name = if clen > 0 {
        String::from_utf16_lossy(&cls_buf[..clen as usize])
    } else {
        String::new()
    };
    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_err() {
        return BOOL(1);
    }
    let w = (rect.right - rect.left).max(1) as u32;
    let h = (rect.bottom - rect.top).max(1) as u32;
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd.0, &mut pid);
    state.windows.push(DetailedWindowInfo {
        hwnd: hwnd.0 as isize,
        title,
        class_name,
        pid,
        rect: CaptureRect::new(rect.left, rect.top, w, h),
    });
    BOOL(1)
}

/// Enumerates visible windows with HWND, class name, PID, and bounds for Window Inspector.
pub fn enumerate_detailed_windows(exclude_hwnd: Option<isize>) -> Vec<DetailedWindowInfo> {
    let mut state = EnumDetailedState {
        exclude_hwnd,
        windows: Vec::new(),
    };
    let ptr = &mut state as *mut EnumDetailedState as isize;
    unsafe {
        let _ = EnumWindows(Some(enum_detailed_proc), LPARAM(ptr));
    }
    state.windows
}
