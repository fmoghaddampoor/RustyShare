//! Native click-through pointer indicator for live demonstrations.

use crossbeam_channel::{bounded, Receiver, Sender};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, POINT, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const SIZE_PX: i32 = 72;

#[link(name = "user32")]
extern "system" {
    fn GetAsyncKeyState(vkey: i32) -> i16;
}

pub(crate) struct MouseHighlighter {
    stop: Arc<AtomicBool>,
    task: Option<JoinHandle<()>>,
    errors: Receiver<String>,
}

impl MouseHighlighter {
    pub(crate) fn start() -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let (send, errors) = bounded(1);
        let task = thread::Builder::new()
            .name("rustyshare-pointer-highlight".into())
            .spawn(move || run(flag, send))?;
        Ok(Self {
            stop,
            task: Some(task),
            errors,
        })
    }

    pub(crate) fn error(&self) -> Option<String> {
        self.errors.try_recv().ok()
    }
}

impl Drop for MouseHighlighter {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(task) = self.task.take() {
            let _ = task.join();
        }
    }
}

fn run(stop: Arc<AtomicBool>, errors: Sender<String>) {
    unsafe {
        let ex =
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let window = CreateWindowExW(
            ex,
            w!("STATIC"),
            w!("RustyShare Pointer Highlight"),
            WS_POPUP,
            0,
            0,
            SIZE_PX,
            SIZE_PX,
            None,
            None,
            None,
            None,
        );
        let Ok(window) = window else {
            let _ = errors.send("Could not create the pointer highlight window".into());
            return;
        };
        let dc = GetDC(None);
        let memory = CreateCompatibleDC(dc);
        let mut bits = std::ptr::null_mut();
        let bitmap_info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: SIZE_PX,
                biHeight: -SIZE_PX,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        match CreateDIBSection(memory, &bitmap_info, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(bitmap) if !bits.is_null() => {
                let previous = SelectObject(memory, bitmap);
                let pixels = std::slice::from_raw_parts_mut(
                    bits.cast::<u8>(),
                    (SIZE_PX * SIZE_PX * 4) as usize,
                );
                let size = SIZE {
                    cx: SIZE_PX,
                    cy: SIZE_PX,
                };
                let origin = POINT::default();
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let mut message = MSG::default();
                let mut shown = false;
                let mut last_click = None;
                let mut last_position = None;
                while !stop.load(Ordering::Relaxed) {
                    while PeekMessageW(&mut message, window, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&message);
                        DispatchMessageW(&message);
                    }
                    let click = if GetAsyncKeyState(1) < 0 {
                        1
                    } else if GetAsyncKeyState(2) < 0 {
                        2
                    } else {
                        0
                    };
                    if last_click != Some(click) {
                        draw_ring(pixels, click);
                        last_click = Some(click);
                        last_position = None;
                    }
                    let mut target = POINT::default();
                    if GetCursorPos(&mut target).is_ok()
                        && last_position != Some((target.x, target.y))
                    {
                        last_position = Some((target.x, target.y));
                        target.x -= SIZE_PX / 2;
                        target.y -= SIZE_PX / 2;
                        let _ = UpdateLayeredWindow(
                            window,
                            dc,
                            Some(&target),
                            Some(&size),
                            memory,
                            Some(&origin),
                            COLORREF(0),
                            Some(&blend),
                            ULW_ALPHA,
                        );
                        if !shown {
                            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                            shown = true;
                        }
                    }
                    thread::sleep(Duration::from_millis(16));
                }
                let _ = SelectObject(memory, previous);
                let _ = DeleteObject(bitmap);
            }
            _ => {
                let _ = errors.send("Could not allocate the pointer highlight image".into());
            }
        }
        let _ = DeleteDC(memory);
        ReleaseDC(None, dc);
        let _ = DestroyWindow(window);
    }
}

fn draw_ring(pixels: &mut [u8], click: i32) {
    let [r, g, b] = match click {
        1 => [255, 114, 62],
        2 => [73, 163, 255],
        _ => [255, 208, 42],
    };
    let center = SIZE_PX as f32 * 0.5 - 0.5;
    for (index, pixel) in pixels.chunks_exact_mut(4).enumerate() {
        let x = (index as i32 % SIZE_PX) as f32 - center;
        let y = (index as i32 / SIZE_PX) as f32 - center;
        let distance = x.hypot(y);
        let ring = (2.8 - (distance - 26.0).abs()).clamp(0.0, 1.0);
        let alpha = if distance < 25.0 {
            ring.max(0.15)
        } else {
            ring
        };
        pixel.copy_from_slice(&[
            (b as f32 * alpha) as u8,
            (g as f32 * alpha) as u8,
            (r as f32 * alpha) as u8,
            (255.0 * alpha) as u8,
        ]);
    }
}
