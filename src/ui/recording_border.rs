use crate::capture::CaptureRect;
use std::mem::size_of;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW,
    RegisterClassExW, SetWindowDisplayAffinity, TranslateMessage, UpdateLayeredWindow, MSG,
    PM_REMOVE, ULW_ALPHA, WDA_EXCLUDEFROMCAPTURE, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const PAD: i32 = 8;

/// Click-through, capture-excluded bluish glowing border wrapping a recording region.
/// Blinks with a bluish glowing pulse during countdown and every 5 seconds while recording.
pub struct RecordingBorderOverlay {
    stop_flag: Arc<AtomicBool>,
    countdown_flag: Arc<AtomicBool>,
    join_handle: Option<JoinHandle<()>>,
}

impl RecordingBorderOverlay {
    /// Starts the floating border overlay around `rect`.
    pub fn start(rect: CaptureRect, countdown: bool) -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let countdown_flag = Arc::new(AtomicBool::new(countdown));
        let stop_bg = Arc::clone(&stop_flag);
        let cd_bg = Arc::clone(&countdown_flag);

        let join_handle = thread::Builder::new()
            .name("rustyshare-rec-border".to_string())
            .spawn(move || {
                border_thread_main(rect, stop_bg, cd_bg);
            })
            .ok();

        Self {
            stop_flag,
            countdown_flag,
            join_handle,
        }
    }

    /// Switches between countdown mode (continuous pulse) and recording mode (every-5s blink).
    pub fn set_countdown(&self, countdown: bool) {
        self.countdown_flag.store(countdown, Ordering::Relaxed);
    }
}

impl Drop for RecordingBorderOverlay {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

unsafe extern "system" fn border_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn border_thread_main(
    rect: CaptureRect,
    stop_flag: Arc<AtomicBool>,
    countdown_flag: Arc<AtomicBool>,
) {
    let win_x = rect.x - PAD;
    let win_y = rect.y - PAD;
    let win_w = (rect.width as i32) + PAD * 2;
    let win_h = (rect.height as i32) + PAD * 2;
    if win_w <= PAD * 2 || win_h <= PAD * 2 {
        return;
    }

    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        let class_name: Vec<u16> = "RustyShareRecBorderClass\0".encode_utf16().collect();
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(border_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc);

        let ex_style = WS_EX_LAYERED
            | WS_EX_TRANSPARENT
            | WS_EX_TOPMOST
            | WS_EX_TOOLWINDOW
            | WS_EX_NOACTIVATE;
        let Ok(hwnd) = CreateWindowExW(
            ex_style,
            PCWSTR(class_name.as_ptr()),
            PCWSTR::null(),
            WS_POPUP,
            win_x,
            win_y,
            win_w,
            win_h,
            None,
            None,
            hinstance,
            None,
        ) else {
            return;
        };
        if hwnd.0.is_null() {
            return;
        }
        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);

        let screen_dc: HDC = GetDC(None);
        let mem_dc: HDC = CreateCompatibleDC(screen_dc);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: win_w,
                biHeight: -win_h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            bmiColors: [Default::default()],
        };
        let mut bits_raw: *mut std::ffi::c_void = ptr::null_mut();
        let Ok(bitmap): Result<HBITMAP, _> =
            CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_raw, None, 0)
        else {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
            let _ = DestroyWindow(hwnd);
            return;
        };
        if bitmap.0.is_null() || bits_raw.is_null() {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
            let _ = DestroyWindow(hwnd);
            return;
        }
        let old_obj: HGDIOBJ = SelectObject(mem_dc, bitmap);
        let pixels =
            std::slice::from_raw_parts_mut(bits_raw as *mut u8, (win_w * win_h * 4) as usize);

        let mut start = Instant::now();
        let mut was_countdown = countdown_flag.load(Ordering::Relaxed);
        let mut msg = MSG::default();

        while !stop_flag.load(Ordering::Relaxed) {
            while PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
            }

            let is_countdown = countdown_flag.load(Ordering::Relaxed);
            if was_countdown && !is_countdown {
                // Reset 5-second cadence right when recording begins
                start = Instant::now();
            }
            was_countdown = is_countdown;

            let secs = start.elapsed().as_secs_f32();
            let intensity = if is_countdown {
                let wave = ((secs * std::f32::consts::TAU * 1.6).sin() + 1.0) * 0.5;
                0.35 + 0.65 * wave
            } else {
                // Blink with bright bluish glowing light during the first 1.3s of every 5-second interval
                let phase = secs % 5.0;
                if phase < 1.3 {
                    let s = ((phase / 1.3) * std::f32::consts::PI).sin();
                    0.22 + 0.78 * s
                } else {
                    0.22
                }
            };

            paint_bluish_glow(pixels, win_w as usize, win_h as usize, PAD as usize, intensity);

            let dst_pt = POINT { x: win_x, y: win_y };
            let size = SIZE {
                cx: win_w,
                cy: win_h,
            };
            let src_pt = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                screen_dc,
                Some(&dst_pt),
                Some(&size),
                mem_dc,
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );

            thread::sleep(Duration::from_millis(33));
        }

        let _ = SelectObject(mem_dc, old_obj);
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(mem_dc);
        ReleaseDC(None, screen_dc);
        let _ = DestroyWindow(hwnd);
    }
}

fn paint_bluish_glow(pixels: &mut [u8], w: usize, h: usize, pad: usize, intensity: f32) {
    let inten = intensity.clamp(0.0, 1.0);
    for y in 0..h {
        let dy_out = if y < pad {
            pad - y
        } else if y >= h - pad {
            y - (h - pad - 1)
        } else {
            0
        };
        for x in 0..w {
            let off = (y * w + x) * 4;
            let dx_out = if x < pad {
                pad - x
            } else if x >= w - pad {
                x - (w - pad - 1)
            } else {
                0
            };
            if dy_out == 0 && dx_out == 0 {
                // Capture area interior stays 100% transparent
                pixels[off] = 0;
                pixels[off + 1] = 0;
                pixels[off + 2] = 0;
                pixels[off + 3] = 0;
                continue;
            }
            let d = if dy_out > 0 && dx_out > 0 {
                ((dx_out * dx_out + dy_out * dy_out) as f32).sqrt()
            } else {
                dx_out.max(dy_out) as f32
            };

            let falloff = ((pad as f32 + 0.5 - d) / (pad as f32)).clamp(0.0, 1.0);
            let (r, g, b, base_a) = if d <= 2.2 {
                // Crisp luminous ice-blue inner border
                (147.0f32, 197.0f32, 253.0f32, 245.0f32)
            } else if d <= 4.5 {
                // Vivid electric blue core
                (56.0, 189.0, 248.0, 210.0 * falloff)
            } else {
                // Soft sky-blue outer halo
                (37.0, 99.0, 235.0, 165.0 * falloff * falloff)
            };

            let alpha_f = (base_a * inten).clamp(0.0, 255.0);
            let a_scale = alpha_f / 255.0;
            // Windows UpdateLayeredWindow with AC_SRC_ALPHA requires premultiplied BGRA
            pixels[off] = (b * a_scale).round() as u8;
            pixels[off + 1] = (g * a_scale).round() as u8;
            pixels[off + 2] = (r * a_scale).round() as u8;
            pixels[off + 3] = alpha_f.round() as u8;
        }
    }
}