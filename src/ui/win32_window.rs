use crate::capture::CaptureRect;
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
    GetMonitorInfoW, InvalidateRect, MonitorFromPoint, MonitorFromRect, MonitorFromWindow, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    MDT_EFFECTIVE_DPI,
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
    fn WaitForMultipleObjects(
        nCount: u32,
        lpHandles: *const *mut std::ffi::c_void,
        bWaitAll: i32,
        dwMilliseconds: u32,
    ) -> u32;
}

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(pvReserved: *const std::ffi::c_void, dwCoInit: u32) -> i32;
    fn CoUninitialize();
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
    FindWindowW, GetCursorPos, GetForegroundWindow, GetShellWindow, GetWindow, GetWindowLongW,
    GetWindowPlacement, GetWindowRect, IsIconic, IsWindowVisible, IsZoomed, PostMessageW,
    SetForegroundWindow, SetWindowDisplayAffinity, SetWindowLongW, SetWindowPlacement,
    SetWindowPos, ShowWindow, GWL_EXSTYLE, GW_HWNDNEXT, HTCAPTION, HWND_BOTTOM, HWND_NOTOPMOST,
    HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSENDCHANGING,
    SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE,
    WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WINDOWPLACEMENT, WM_CLOSE, WM_NCLBUTTONDOWN, WS_EX_APPWINDOW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

/// Enables Per-Monitor V2 DPI awareness so virtual coordinates match physical desktop pixels.
pub fn enable_per_monitor_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// Returns the display scale (1.0 = 96 DPI) of the monitor nearest to a physical screen point.
pub fn monitor_scale_at(screen_x: i32, screen_y: i32) -> f32 {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: screen_x, y: screen_y }, MONITOR_DEFAULTTONEAREST);
        let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_err() {
            dpi_x = GetDpiForSystem();
        }
        dpi_x.max(96) as f32 / 96.0
    }
}

/// Extracts the Win32 `HWND` from any window handle source (such as `&mut gpui::Window`).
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

/// Returns `true` when Windows currently holds the window in its native maximized (zoomed) state,
/// e.g. after Aero Snap or Win+Up. In that state `SetWindowPos` cannot resize the window and
/// `winit` keeps re-applying `SW_MAXIMIZE` on the next style change, so callers must leave zoom
/// before placing the window.
pub fn is_window_zoomed(raw_hwnd: isize) -> bool {
    unsafe { IsZoomed(to_hwnd(raw_hwnd)).as_bool() }
}

/// Leaves Windows' native maximized state so `SetWindowPos` sizing applies again and `winit`
/// clears its internal `MAXIMIZED` flag through the resulting `WM_SIZE`.
unsafe fn leave_native_zoom(hwnd: HWND) {
    if IsZoomed(hwnd).as_bool() {
        let _ = ShowWindow(hwnd, SW_RESTORE);
    }
}

/// Returns `true` when `bounds` covers the whole work area of the monitor it sits on, which means
/// the rectangle describes a maximized window rather than a restored size.
pub(crate) fn bounds_fill_work_area(bounds: CaptureRect) -> bool {
    unsafe {
        let rect = RECT {
            left: bounds.x,
            top: bounds.y,
            right: bounds.x.saturating_add(bounds.width.min(i32::MAX as u32) as i32),
            bottom: bounds.y.saturating_add(bounds.height.min(i32::MAX as u32) as i32),
        };
        let hmon = MonitorFromRect(&rect, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut info).as_bool() {
            return false;
        }
        let work = info.rcWork;
        rect.left <= work.left
            && rect.top <= work.top
            && rect.right >= work.right
            && rect.bottom >= work.bottom
    }
}

/// Positions a borderless topmost window across exact virtual desktop pixel coordinates.
pub fn set_overlay_window_bounds(raw_hwnd: isize, x: i32, y: i32, width: u32, height: u32) {
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        set_noactivate_style(hwnd, false);
        leave_native_zoom(hwnd);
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
        set_noactivate_style(hwnd, false);
        leave_native_zoom(hwnd);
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
        leave_native_zoom(hwnd);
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
    let updated = (current | WS_EX_APPWINDOW.0 as i32)
        & !(WS_EX_TOOLWINDOW.0 as i32)
        & !(WS_EX_NOACTIVATE.0 as i32);
    if updated != current {
        // Cycle through SW_HIDE so Explorer immediately recreates the taskbar button on the next show.
        if IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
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

/// Ensures the parked tray window is shown off-screen (`16x16` at `-32000,-32000`) and invalidates it so the UI loop runs.
pub fn wake_hidden_window_offscreen(raw_hwnd: isize) {
    park_hidden_window_offscreen(raw_hwnd);
    unsafe {
        let _ = InvalidateRect(to_hwnd(raw_hwnd), None, false);
    }
}

/// Positions and shows a compact always-on-top notification popup in the bottom-right work area without stealing focus.
pub fn show_notification_window_bottom_right(raw_hwnd: isize, logical_w: f32, logical_h: f32) {
    set_toolwindow_style(raw_hwnd, true);
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        set_noactivate_style(hwnd, false);
        leave_native_zoom(hwnd);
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
        let phys_w = (logical_w * scale).round().max(180.0) as i32;
        let phys_h = (logical_h * scale).round().max(80.0) as i32;
        let margin = (16.0 * scale).round() as i32;
        let x = (work.right - phys_w - margin).max(work.left + margin);
        let y = (work.bottom - phys_h - margin).max(work.top + margin);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            phys_w,
            phys_h,
            SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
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
        apply_borderless_hwnd(hwnd);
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
        leave_native_zoom(hwnd);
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

/// Reads visible dashboard bounds in physical pixels, including on monitors left of the primary.
pub(crate) fn dashboard_bounds(raw_hwnd: isize) -> Option<CaptureRect> {
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        if IsIconic(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return None;
        }
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).ok()?;
        let width = u32::try_from(rect.right - rect.left).ok()?;
        let height = u32::try_from(rect.bottom - rect.top).ok()?;
        (width > 0 && height > 0).then_some(CaptureRect::new(rect.left, rect.top, width, height))
    }
}

/// Restores dashboard geometry independently of the capture window's current monitor.
pub(crate) fn place_dashboard(
    raw_hwnd: isize,
    bounds: CaptureRect,
    maximized: bool,
    always_on_top: bool,
) {
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        let width = bounds.width.min(i32::MAX as u32) as i32;
        let height = bounds.height.min(i32::MAX as u32) as i32;
        let saved = RECT {
            left: bounds.x,
            top: bounds.y,
            right: bounds.x.saturating_add(width),
            bottom: bounds.y.saturating_add(height),
        };
        let monitor = if maximized {
            MonitorFromRect(&saved, MONITOR_DEFAULTTONEAREST)
        } else {
            MonitorFromPoint(
                POINT { x: saved.left, y: saved.top },
                MONITOR_DEFAULTTONEAREST,
            )
        };
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let work = if GetMonitorInfoW(monitor, &mut info).as_bool() {
            info.rcWork
        } else {
            monitor_work_area(hwnd)
        };
        let position = if maximized {
            work
        } else {
            fit_dashboard_bounds(saved, work, crate::capture::get_virtual_screen_rect())
        };
        let z_order = if always_on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
        ensure_taskbar_style(hwnd);
        apply_borderless_hwnd(hwnd);
        leave_native_zoom(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetWindowPos(
            hwnd, z_order, position.left, position.top,
            position.right - position.left, position.bottom - position.top,
            SWP_SHOWWINDOW | SWP_FRAMECHANGED,
        );
        let _ = SetForegroundWindow(hwnd);
    }
}

fn fit_dashboard_bounds(saved: RECT, work: RECT, desktop: CaptureRect) -> RECT {
    let w = saved.right.saturating_sub(saved.left);
    let h = saved.bottom.saturating_sub(saved.top);
    let desktop_right = i64::from(desktop.x) + i64::from(desktop.width);
    let desktop_bottom = i64::from(desktop.y) + i64::from(desktop.height);
    if w > 0 && h > 0 && saved.left >= work.left && saved.top >= work.top
        && saved.left.saturating_add(64) <= work.right && saved.top.saturating_add(32) <= work.bottom
        && i64::from(saved.right) <= desktop_right && i64::from(saved.bottom) <= desktop_bottom
    {
        return saved;
    }
    let w = w.clamp(800.min(work.right - work.left), work.right - work.left);
    let h = h.clamp(520.min(work.bottom - work.top), work.bottom - work.top);
    let left = saved.left.clamp(work.left, work.right - w);
    let top = saved.top.clamp(work.top, work.bottom - h);
    RECT { left, top, right: left + w, bottom: top + h }
}

#[cfg(test)]
mod dashboard_placement_tests {
    use super::*;

    #[test]
    fn dragging_a_maximized_dashboard_restores_it_under_the_pointer() {
        let maximized = CaptureRect::new(-1920, 0, 1920, 1040);
        let saved = CaptureRect::new(300, 200, 1200, 780);
        for pointer_x in [-1920, -1500, -960, -1] {
            let restored = bounds_under_pointer(maximized, saved, pointer_x);
            assert_eq!((restored.y, restored.width, restored.height), (0, 1200, 780));
            assert!(restored.contains_point(pointer_x, 10), "pointer {pointer_x}");
            assert!(restored.x >= -1920 && restored.x + 1200 <= 0);
        }
    }

    #[test]
    fn keeps_exact_dashboard_bounds_on_a_secondary_monitor() {
        let saved = RECT { left: -1480, top: 100, right: -470, bottom: 720 };
        let work = RECT { left: -1920, top: 0, right: 0, bottom: 1040 };
        let desktop = CaptureRect::new(-1920, 0, 3840, 1080);
        let rect = fit_dashboard_bounds(saved, work, desktop);
        assert_eq!((rect.left, rect.top, rect.right, rect.bottom), (-1480, 100, -470, 720));
    }

    #[test]
    fn keeps_a_dashboard_that_spans_connected_monitors() {
        let saved = RECT { left: -420, top: 100, right: 780, bottom: 720 };
        let work = RECT { left: -1920, top: 0, right: 0, bottom: 1040 };
        let desktop = CaptureRect::new(-1920, 0, 3840, 1080);
        let rect = fit_dashboard_bounds(saved, work, desktop);
        assert_eq!((rect.left, rect.top, rect.right, rect.bottom), (-420, 100, 780, 720));
    }

    #[test]
    fn moves_dashboard_back_into_view_when_the_saved_monitor_is_gone() {
        let saved = RECT { left: -1480, top: 100, right: -470, bottom: 720 };
        let work = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };
        let desktop = CaptureRect::new(0, 0, 1920, 1080);
        let rect = fit_dashboard_bounds(saved, work, desktop);
        assert_eq!((rect.left, rect.top, rect.right, rect.bottom), (0, 100, 1010, 720));
    }
}

/// Restores the borderless dashboard window centered within the monitor work area.
pub fn restore_centered_window(raw_hwnd: isize, width: u32, height: u32, always_on_top: bool) {
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        ensure_taskbar_style(hwnd);
        apply_borderless_hwnd(hwnd);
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
        leave_native_zoom(hwnd);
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

/// Wakes a hidden UI window without activating it so queued background events process immediately.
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

/// Returns `true` if `raw_hwnd` currently holds foreground activation.
pub fn is_window_foreground(raw_hwnd: isize) -> bool {
    unsafe { GetForegroundWindow() == to_hwnd(raw_hwnd) }
}

/// Parks the tray-hidden window off-screen as a visible `16x16` `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` so `eframe` still receives `WM_PAINT`.
pub fn park_hidden_window_offscreen(raw_hwnd: isize) {
    const PARK_X: i32 = -32000;
    const PARK_Y: i32 = -32000;
    const PARK_SIZE: i32 = 16;

    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        let target_rect = RECT {
            left: PARK_X,
            top: PARK_Y,
            right: PARK_X + PARK_SIZE,
            bottom: PARK_Y + PARK_SIZE,
        };
        let current_ex = GetWindowLongW(hwnd, GWL_EXSTYLE);
        let desired_ex = (current_ex | WS_EX_TOOLWINDOW.0 as i32 | WS_EX_NOACTIVATE.0 as i32)
            & !(WS_EX_APPWINDOW.0 as i32);
        let mut current_rect = RECT::default();
        let at_target_rect = GetWindowRect(hwnd, &mut current_rect).is_ok()
            && current_rect.left == target_rect.left
            && current_rect.top == target_rect.top
            && current_rect.right == target_rect.right
            && current_rect.bottom == target_rect.bottom;
        let is_already_parked = IsWindowVisible(hwnd).as_bool()
            && !IsIconic(hwnd).as_bool()
            && GetForegroundWindow() != hwnd
            && current_ex == desired_ex
            && at_target_rect;
        if is_already_parked {
            return;
        }

        if GetForegroundWindow() == hwnd {
            release_foreground_focus(hwnd);
        }
        // A natively zoomed window ignores SetWindowPos sizing, so leave zoom before parking.
        leave_native_zoom(hwnd);
        // Hide briefly before mutating extended style so Explorer removes any taskbar button cleanly.
        if IsWindowVisible(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        if IsIconic(hwnd).as_bool() {
            let mut placement = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            if GetWindowPlacement(hwnd, &mut placement).is_ok() {
                placement.showCmd = SW_HIDE.0 as u32;
                placement.rcNormalPosition = target_rect;
                let _ = SetWindowPlacement(hwnd, &placement);
            }
        }
        if desired_ex != current_ex {
            SetWindowLongW(hwnd, GWL_EXSTYLE, desired_ex);
        }
        let _ = SetWindowPos(
            hwnd,
            HWND_BOTTOM,
            PARK_X,
            PARK_Y,
            PARK_SIZE,
            PARK_SIZE,
            SWP_NOACTIVATE | SWP_NOSENDCHANGING | SWP_FRAMECHANGED,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

/// Shows and raises the window without altering size or frame state.
pub fn bring_to_foreground(raw_hwnd: isize) {
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        ensure_taskbar_style(hwnd);
        apply_borderless_hwnd(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Places `saved` inside the maximized window rectangle so its header stays under the pointer.
fn bounds_under_pointer(maximized: CaptureRect, saved: CaptureRect, pointer_x: i32) -> CaptureRect {
    let pointer_fraction =
        f64::from(pointer_x - maximized.x) / f64::from(maximized.width.max(1));
    let pointer_offset = (pointer_fraction * f64::from(saved.width)).round() as i32;
    let rightmost_x =
        (maximized.x + maximized.width as i32 - saved.width as i32).max(maximized.x);
    CaptureRect::new(
        (pointer_x - pointer_offset).clamp(maximized.x, rightmost_x),
        maximized.y,
        saved.width,
        saved.height,
    )
}

/// Returns `saved` moved under the pointer for a maximized window that is being dragged.
pub(crate) fn restored_bounds_under_cursor(raw_hwnd: isize, saved: CaptureRect) -> CaptureRect {
    let mut pointer = POINT::default();
    let mut window_rect = RECT::default();
    unsafe {
        if GetCursorPos(&mut pointer).is_err()
            || GetWindowRect(to_hwnd(raw_hwnd), &mut window_rect).is_err()
        {
            return saved;
        }
    }
    let maximized = CaptureRect::new(
        window_rect.left,
        window_rect.top,
        (window_rect.right - window_rect.left).max(1) as u32,
        (window_rect.bottom - window_rect.top).max(1) as u32,
    );
    bounds_under_pointer(maximized, saved, pointer.x)
}

/// Continues a header drag as a native move loop by posting a caption press.
///
/// Does nothing once the primary button is up: the move loop would otherwise keep the window
/// attached to the pointer until the next click.
pub fn start_window_drag(raw_hwnd: isize) {
    if raw_hwnd == 0 || !is_primary_button_down() {
        return;
    }
    let mut pt = POINT::default();
    let (x, y) = if unsafe { GetCursorPos(&mut pt) }.is_ok() {
        (pt.x, pt.y)
    } else {
        (0, 0)
    };
    let lparam = LPARAM((((y as u32 & 0xFFFF) << 16) | (x as u32 & 0xFFFF)) as isize);
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        let _ = PostMessageW(hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), lparam);
    }
}

/// Releases the mouse capture a client-area press took, so a native move loop can take it over.
///
/// Must run on the thread that owns the window.
pub(crate) fn release_mouse_capture() {
    #[link(name = "user32")]
    extern "system" {
        fn ReleaseCapture() -> i32;
    }
    unsafe {
        ReleaseCapture();
    }
}

/// Reports whether the primary mouse button is physically held, honouring swapped buttons.
fn is_primary_button_down() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};
    #[link(name = "user32")]
    extern "system" {
        fn GetAsyncKeyState(virtual_key: i32) -> i16;
    }
    const LEFT_BUTTON: i32 = 1;
    const RIGHT_BUTTON: i32 = 2;
    unsafe {
        let primary_button = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
            RIGHT_BUTTON
        } else {
            LEFT_BUTTON
        };
        GetAsyncKeyState(primary_button) < 0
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

    // Run Shell/COM folder selection off the UI thread so the toast/dashboard never freezes.
    std::thread::spawn(move || {
        let normalized = Path::new(&win_path);
        if normalized.exists() {
            let mut wide: Vec<u16> = win_path.encode_utf16().collect();
            wide.push(0);
            let selected_via_shell = unsafe {
                const COINIT_APARTMENTTHREADED: u32 = 0x2;
                let com_hr = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED);
                let pidl = ILCreateFromPathW(wide.as_ptr());
                let ok = if !pidl.is_null() {
                    let hr = SHOpenFolderAndSelectItems(pidl, 0, std::ptr::null(), 0);
                    ILFree(pidl);
                    hr >= 0
                } else {
                    false
                };
                if com_hr >= 0 {
                    CoUninitialize();
                }
                ok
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
    });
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

    /// Spawns a blocking kernel-waiter thread that invokes `on_signaled` whenever the event fires.
    pub fn spawn_waiter(self, on_signaled: impl Fn() + Send + 'static) -> Option<ShowWindowWaiter> {
        const INFINITE_WAIT: u32 = 0xFFFF_FFFF;
        const WAIT_OBJECT_0: u32 = 0;

        let stop_raw = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if stop_raw.is_null() {
            return None;
        }
        let show_raw_usize = self.0 .0 as usize;
        let stop_raw_usize = stop_raw as usize;
        let builder = std::thread::Builder::new().name("rustyshare-show-waiter".to_string());
        match builder.spawn(move || {
            let handles = [
                show_raw_usize as *mut std::ffi::c_void,
                stop_raw_usize as *mut std::ffi::c_void,
            ];
            loop {
                let wait_res =
                    unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE_WAIT) };
                if wait_res == WAIT_OBJECT_0 {
                    on_signaled();
                } else {
                    break;
                }
            }
            unsafe {
                let _ = CloseHandle(HANDLE(show_raw_usize as *mut std::ffi::c_void));
            }
        }) {
            Ok(join_handle) => {
                // Ownership of `self.0` was transferred to the spawned thread above.
                std::mem::forget(self);
                Some(ShowWindowWaiter {
                    stop_event: HANDLE(stop_raw),
                    join_handle: Some(join_handle),
                })
            }
            Err(_) => {
                unsafe {
                    let _ = CloseHandle(HANDLE(stop_raw));
                }
                None
            }
        }
    }
}

/// Background waiter thread that invokes a wake callback immediately when `ShowWindowEvent` is signaled.
pub struct ShowWindowWaiter {
    stop_event: HANDLE,
    join_handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for ShowWindowWaiter {
    fn drop(&mut self) {
        unsafe {
            let _ = SetEvent(self.stop_event.0);
        }
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
        unsafe {
            let _ = CloseHandle(self.stop_event);
        }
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
    let versioned_title = HSTRING::from(concat!("RustyShare v", env!("CARGO_PKG_VERSION")));
    let legacy_title = HSTRING::from("RustyShare");
    unsafe {
        let hwnd = FindWindowW(None, &versioned_title)
            .ok()
            .filter(|h| !h.0.is_null())
            .or_else(|| {
                FindWindowW(None, &legacy_title)
                    .ok()
                    .filter(|h| !h.0.is_null())
            });
        if let Some(hwnd) = hwnd {
            // A signalled instance shows and places its own window.
            if !signaled {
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

/// Opens a web or email link using the corresponding Windows default app.
pub fn open_url_in_browser(url: &str) {
    let trimmed = url.trim();
    let Some((scheme, destination)) = trimmed.split_once(':') else { return };
    let web = scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http");
    let email = scheme.eq_ignore_ascii_case("mailto");
    if trimmed.chars().any(char::is_control)
        || !(web && destination.strip_prefix("//").is_some_and(|host| !host.is_empty())
            || email && !destination.is_empty())
    {
        return;
    }
    let op = HSTRING::from("open");
    let target = HSTRING::from(trimmed);
    unsafe {
        ShellExecuteW(None, &op, &target, None, None, SW_SHOW);
    }
}

/// Triggers the Windows default Print verb on a saved image file.
pub fn print_image_file(path: &Path) {
    if !path.exists() {
        return;
    }
    let op = HSTRING::from("print");
    let target = HSTRING::from(path.as_os_str());
    unsafe {
        ShellExecuteW(None, &op, &target, None, None, SW_SHOW);
    }
}

/// Registers or removes Windows Explorer right-click context menu entries under `HKCU\Software\Classes`.
pub fn set_explorer_context_menu(enable: bool) -> Result<(), String> {
    let upload_key = r"HKCU\Software\Classes\*\shell\RustyShareUpload";
    let upload_cmd_key = r"HKCU\Software\Classes\*\shell\RustyShareUpload\command";
    let edit_key = r"HKCU\Software\Classes\SystemFileAssociations\image\shell\RustyShareEdit";
    let edit_cmd_key = r"HKCU\Software\Classes\SystemFileAssociations\image\shell\RustyShareEdit\command";

    if enable {
        let exe = std::env::current_exe()
            .map_err(|err| format!("Failed to locate executable path: {err}"))?;
        let exe_str = exe.display().to_string();
        let up_cmd = format!("\"{exe_str}\" --upload \"%1\"");
        let ed_cmd = format!("\"{exe_str}\" --edit \"%1\"");

        for args in [
            vec!["add", upload_key, "/ve", "/t", "REG_SZ", "/d", "Upload with RustyShare", "/f"],
            vec!["add", upload_key, "/v", "Icon", "/t", "REG_SZ", "/d", &exe_str, "/f"],
            vec!["add", upload_cmd_key, "/ve", "/t", "REG_SZ", "/d", &up_cmd, "/f"],
            vec!["add", edit_key, "/ve", "/t", "REG_SZ", "/d", "Edit with RustyShare", "/f"],
            vec!["add", edit_key, "/v", "Icon", "/t", "REG_SZ", "/d", &exe_str, "/f"],
            vec!["add", edit_cmd_key, "/ve", "/t", "REG_SZ", "/d", &ed_cmd, "/f"],
        ] {
            let out = std::process::Command::new("reg.exe")
                .args(&args)
                .output()
                .map_err(|err| format!("Failed to run reg.exe: {err}"))?;
            if !out.status.success() {
                return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
            }
        }
    } else {
        for key in [upload_key, edit_key] {
            let _ = std::process::Command::new("reg.exe")
                .args(["delete", key, "/f"])
                .output();
        }
    }
    Ok(())
}

/// Adds or removes a Windows "Send to" right-click shortcut for uploading files via RustyShare.
pub fn set_sendto_menu(enable: bool) -> Result<(), String> {
    let appdata = std::env::var_os("APPDATA")
        .ok_or_else(|| "APPDATA environment variable unavailable".to_string())?;
    let sendto_dir = std::path::PathBuf::from(appdata)
        .join("Microsoft")
        .join("Windows")
        .join("SendTo");
    let link_cmd = sendto_dir.join("RustyShare Upload.cmd");
    if enable {
        let exe = std::env::current_exe()
            .map_err(|err| format!("Failed to locate executable path: {err}"))?;
        let _ = std::fs::create_dir_all(&sendto_dir);
        let body = format!("@echo off\r\n\"{}\" --upload \"%~1\"\r\n", exe.display());
        std::fs::write(&link_cmd, body.as_bytes())
            .map_err(|err| format!("Failed to create SendTo script {}: {err}", link_cmd.display()))?;
    } else if link_cmd.exists() {
        let _ = std::fs::remove_file(&link_cmd);
    }
    Ok(())
}

/// Toggles always-on-top state on any arbitrary Win32 window handle.
pub fn set_window_always_on_top(raw_hwnd: isize, on_top: bool) {
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        let z = if on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let _ = SetWindowPos(
            hwnd,
            z,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | windows::Win32::UI::WindowsAndMessaging::SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// Removes caption/thick-frame chrome from a raw `HWND` so the client area matches the window rect.
unsafe fn apply_borderless_hwnd(hwnd: HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetWindowLongW, GWL_STYLE, SWP_NOSIZE, WS_BORDER, WS_CAPTION,
        WS_THICKFRAME,
    };
    let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
    let chrome = WS_CAPTION.0 | WS_THICKFRAME.0 | WS_BORDER.0;
    let next = style & !chrome;
    if next != style {
        let _ = SetWindowLongW(hwnd, GWL_STYLE, next as i32);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
        );
    }
}

/// Toggles borderless window style (`WS_CAPTION` / `WS_THICKFRAME`) on an arbitrary Win32 window.
pub fn toggle_window_borderless(raw_hwnd: isize, borderless: bool) {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongW, SetWindowLongW, GWL_STYLE, SWP_NOSIZE, WS_BORDER, WS_CAPTION,
        WS_THICKFRAME,
    };
    unsafe {
        let hwnd = to_hwnd(raw_hwnd);
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let chrome = WS_CAPTION.0 | WS_THICKFRAME.0 | WS_BORDER.0;
        let next = if borderless {
            style & !chrome
        } else {
            style | WS_CAPTION.0 | WS_THICKFRAME.0
        };
        let _ = SetWindowLongW(hwnd, GWL_STYLE, next as i32);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
        );
    }
}

/// Passes foreground activation to the next visible non-tool window or desktop shell before parking.
unsafe fn release_foreground_focus(hwnd: HWND) {
    let mut candidate = GetWindow(hwnd, GW_HWNDNEXT).ok();
    while let Some(next_hwnd) = candidate {
        let visible = IsWindowVisible(next_hwnd).as_bool();
        let minimized = IsIconic(next_hwnd).as_bool();
        let ex_style = GetWindowLongW(next_hwnd, GWL_EXSTYLE) as u32;
        let is_tool = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
        if visible && !minimized && !is_tool && SetForegroundWindow(next_hwnd).as_bool() {
            return;
        }
        candidate = GetWindow(next_hwnd, GW_HWNDNEXT).ok();
    }
    let shell = GetShellWindow();
    if !shell.0.is_null() {
        let _ = SetForegroundWindow(shell);
    }
}

/// Sets or clears `WS_EX_NOACTIVATE` so interactive overlay, HUD, and toast windows can receive clicks.
unsafe fn set_noactivate_style(hwnd: HWND, noactivate: bool) {
    let current = GetWindowLongW(hwnd, GWL_EXSTYLE);
    let updated = if noactivate {
        current | WS_EX_NOACTIVATE.0 as i32
    } else {
        current & !(WS_EX_NOACTIVATE.0 as i32)
    };
    if updated != current {
        SetWindowLongW(hwnd, GWL_EXSTYLE, updated);
    }
}