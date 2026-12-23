use crate::capture::monitors::{enumerate_monitors, get_cursor_screen_pos, CaptureRect};
use crate::capture::screen::GdiRegionCapturer;
use std::mem::size_of;
use windows::core::Interface;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::Win32::Graphics::Dxgi::{
    IDXGIAdapter, IDXGIDevice, IDXGIOutput, IDXGIOutput1, IDXGIOutputDuplication,
    IDXGIResource, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
};

/// DXGI Desktop Duplication capturer for a region residing within a single monitor.
pub struct DxgiRegionCapturer {
    rect: CaptureRect,
    mon_rect: CaptureRect,
    _device: ID3D11Device,
    context: ID3D11DeviceContext,
    duplication: IDXGIOutputDuplication,
    staging: ID3D11Texture2D,
    bgra_bottom_up: Vec<u8>,
    has_cached_frame: bool,
}

impl DxgiRegionCapturer {
    /// Initializes DXGI Desktop Duplication for the monitor containing `rect`.
    pub fn new(rect: CaptureRect) -> Result<Self, String> {
        if rect.width == 0 || rect.height == 0 {
            return Err("Capture rectangle must have non-zero width and height".to_string());
        }
        let monitors = enumerate_monitors();
        let right = rect.x.saturating_add(rect.width as i32);
        let bottom = rect.y.saturating_add(rect.height as i32);
        let target_mon = monitors
            .iter()
            .find(|m| {
                let mr = m.rect.x.saturating_add(m.rect.width as i32);
                let mb = m.rect.y.saturating_add(m.rect.height as i32);
                rect.x >= m.rect.x && rect.y >= m.rect.y && right <= mr && bottom <= mb
            })
            .ok_or_else(|| "DXGI requires capture rect within a single monitor".to_string())?;

        unsafe {
            let mut device_opt: Option<ID3D11Device> = None;
            let mut context_opt: Option<ID3D11DeviceContext> = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device_opt),
                None,
                Some(&mut context_opt),
            )
            .map_err(|err| format!("D3D11CreateDevice failed: {err}"))?;
            let device = device_opt.ok_or_else(|| "D3D11 device missing".to_string())?;
            let context = context_opt.ok_or_else(|| "D3D11 context missing".to_string())?;

            let dxgi_device: IDXGIDevice = device
                .cast()
                .map_err(|err| format!("Cast IDXGIDevice failed: {err}"))?;
            let adapter: IDXGIAdapter = dxgi_device
                .GetAdapter()
                .map_err(|err| format!("IDXGIAdapter failed: {err}"))?;

            let mut matched_output: Option<IDXGIOutput> = None;
            let mut idx = 0u32;
            while let Ok(output) = adapter.EnumOutputs(idx) {
                if let Ok(desc) = output.GetDesc() {
                    let r = desc.DesktopCoordinates;
                    if r.left == target_mon.rect.x
                        && r.top == target_mon.rect.y
                        && (r.right - r.left) as u32 == target_mon.rect.width
                        && (r.bottom - r.top) as u32 == target_mon.rect.height
                    {
                        matched_output = Some(output);
                        break;
                    }
                }
                idx += 1;
            }
            let output = matched_output
                .or_else(|| adapter.EnumOutputs(target_mon.index as u32).ok())
                .ok_or_else(|| "Matching IDXGIOutput not found".to_string())?;
            let output1: IDXGIOutput1 = output
                .cast()
                .map_err(|err| format!("Cast IDXGIOutput1 failed: {err}"))?;
            let duplication = output1
                .DuplicateOutput(&device)
                .map_err(|err| format!("DuplicateOutput failed (expected on RDP/WARP): {err}"))?;

            let out_desc = duplication.GetDesc();
            let tex_desc = D3D11_TEXTURE2D_DESC {
                Width: out_desc.ModeDesc.Width.max(1),
                Height: out_desc.ModeDesc.Height.max(1),
                MipLevels: 1,
                ArraySize: 1,
                Format: out_desc.ModeDesc.Format,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_STAGING,
                BindFlags: 0,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                MiscFlags: 0,
            };
            let mut staging_opt: Option<ID3D11Texture2D> = None;
            device
                .CreateTexture2D(&tex_desc, None, Some(&mut staging_opt))
                .map_err(|err| format!("CreateTexture2D staging failed: {err}"))?;
            let staging = staging_opt.ok_or_else(|| "Staging texture missing".to_string())?;

            let byte_len = (rect.width as usize) * (rect.height as usize) * 4;
            Ok(Self {
                rect,
                mon_rect: target_mon.rect,
                _device: device,
                context,
                duplication,
                staging,
                bgra_bottom_up: vec![0u8; byte_len],
                has_cached_frame: false,
            })
        }
    }

    /// Captures a bottom-up BGRA slice for the target region (reusing previous frame on idle timeout).
    pub fn capture_bgra_bottom_up(&mut self) -> Result<&[u8], String> {
        self.refresh_frame()?;
        Ok(&self.bgra_bottom_up)
    }

    /// Copies the newest desktop image into `bgra_bottom_up`, keeping the old one while idle.
    fn refresh_frame(&mut self) -> Result<(), String> {
        let timeout_ms = if self.has_cached_frame { 8 } else { 120 };
        unsafe {
            let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut resource_opt: Option<IDXGIResource> = None;
            match self
                .duplication
                .AcquireNextFrame(timeout_ms, &mut frame_info, &mut resource_opt)
            {
                Ok(()) => {
                    if let Some(resource) = resource_opt {
                        if let Ok(src_tex) = resource.cast::<ID3D11Texture2D>() {
                            self.context.CopyResource(&self.staging, &src_tex);
                            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                            if self
                                .context
                                .Map(&self.staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                                .is_ok()
                            {
                                let rel_x = (self.rect.x - self.mon_rect.x).max(0) as usize;
                                let rel_y = (self.rect.y - self.mon_rect.y).max(0) as usize;
                                let w = self.rect.width as usize;
                                let h = self.rect.height as usize;
                                let dst_stride = w * 4;
                                let src_pitch = mapped.RowPitch as usize;
                                let src_ptr = mapped.pData as *const u8;
                                if !src_ptr.is_null() {
                                    for y in 0..h {
                                        let src_off = (rel_y + y) * src_pitch + rel_x * 4;
                                        let dst_off = (h - 1 - y) * dst_stride;
                                        let src_row = std::slice::from_raw_parts(
                                            src_ptr.add(src_off),
                                            dst_stride,
                                        );
                                        self.bgra_bottom_up[dst_off..dst_off + dst_stride]
                                            .copy_from_slice(src_row);
                                    }
                                    self.has_cached_frame = true;
                                }
                                self.context.Unmap(&self.staging, 0);
                            }
                        }
                    }
                    let _ = self.duplication.ReleaseFrame();
                    Ok(())
                }
                Err(err) if err.code() == DXGI_ERROR_WAIT_TIMEOUT && self.has_cached_frame => {
                    Ok(())
                }
                Err(err) if err.code() == DXGI_ERROR_ACCESS_LOST => {
                    Err("DXGI desktop duplication access lost".to_string())
                }
                Err(err) => Err(format!("DXGI AcquireNextFrame failed: {err}")),
            }
        }
    }
}

/// Failed reconnections in a row after which a recording stays on GDI.
const MAX_FAILED_RECONNECTIONS: u32 = 3;

/// Unified screen region capturer using DXGI Desktop Duplication with automatic GDI fallback.
pub enum ScreenRegionCapturer {
    Dxgi {
        dxgi: DxgiRegionCapturer,
        fallback_gdi: GdiRegionCapturer,
        use_fallback: bool,
        failed_reconnections: u32,
    },
    Gdi(GdiRegionCapturer),
}

impl ScreenRegionCapturer {
    /// Creates a DXGI capturer when `prefer_dxgi` is enabled and supported, otherwise falls back to GDI.
    pub fn new(rect: CaptureRect, prefer_dxgi: bool) -> Result<Self, String> {
        let gdi = GdiRegionCapturer::new(rect)?;
        if prefer_dxgi {
            match DxgiRegionCapturer::new(rect) {
                Ok(dxgi) => {
                    log::info!("Initialized DXGI Desktop Duplication capturer for {}x{}", rect.width, rect.height);
                    return Ok(Self::Dxgi {
                        dxgi,
                        fallback_gdi: gdi,
                        use_fallback: false,
                        failed_reconnections: 0,
                    });
                }
                Err(err) => {
                    log::info!("DXGI unavailable ({err}); using GDI BitBlt capturer");
                }
            }
        }
        Ok(Self::Gdi(gdi))
    }

    /// Returns true if currently using DXGI Desktop Duplication.
    pub fn is_dxgi(&self) -> bool {
        matches!(self, Self::Dxgi { use_fallback: false, .. })
    }

    /// Captures a bottom-up BGRA slice suitable for Media Foundation `MFVideoFormat_RGB32`.
    pub fn capture_bgra_bottom_up(&mut self) -> Result<&[u8], String> {
        match self {
            Self::Gdi(gdi) => gdi.capture_bgra_bottom_up(),
            Self::Dxgi {
                dxgi,
                fallback_gdi,
                use_fallback,
                failed_reconnections,
            } => {
                if !*use_fallback {
                    match dxgi.refresh_frame() {
                        Ok(()) => {
                            *failed_reconnections = 0;
                            return Ok(&dxgi.bgra_bottom_up);
                        }

                        // Windows drops the duplication on every display change, such as an overlay
                        // closing or a resolution switch, and expects the capturer to reconnect.
                        Err(err) => {
                            *failed_reconnections += 1;
                            let reconnected = if *failed_reconnections <= MAX_FAILED_RECONNECTIONS {
                                DxgiRegionCapturer::new(dxgi.rect)
                            } else {
                                Err("too many failed reconnections".to_string())
                            };
                            match reconnected {
                                Ok(new_dxgi) => {
                                    log::info!("DXGI frame failed ({err}); reconnected to the desktop");
                                    *dxgi = new_dxgi;
                                }
                                Err(reconnect_err) => {
                                    log::warn!("DXGI frame failed ({err}; {reconnect_err}); switching seamlessly to GDI");
                                    *use_fallback = true;
                                }
                            }
                        }
                    }
                }
                fallback_gdi.capture_bgra_bottom_up()
            }
        }
    }
}

/// Draws a crisp high-contrast mouse pointer onto a top-down `RgbaImage` when `capture_cursor` is enabled.
pub fn draw_cursor_onto_rgba(img: &mut image::RgbaImage, origin_x: i32, origin_y: i32) {
    let Some((cx, cy)) = get_cursor_screen_pos() else {
        return;
    };
    let lx = cx - origin_x;
    let ly = cy - origin_y;
    let w = img.width() as i32;
    let h = img.height() as i32;
    if lx < 0 || ly < 0 || lx >= w || ly >= h {
        return;
    }
    let arrow_rows: [(i32, i32); 14] = [
        (0, 1),
        (0, 2),
        (0, 3),
        (0, 4),
        (0, 5),
        (0, 6),
        (0, 7),
        (0, 8),
        (0, 9),
        (0, 10),
        (0, 6),
        (3, 7),
        (4, 8),
        (5, 8),
    ];
    for (dy, max_dx) in arrow_rows.iter().enumerate() {
        let py = ly + dy as i32;
        if py < 0 || py >= h {
            continue;
        }
        for dx in max_dx.0..=max_dx.1 {
            let px = lx + dx;
            if px < 0 || px >= w {
                continue;
            }
            let is_edge = dx == max_dx.0 || dx == max_dx.1 || dy == 0 || dy == 13;
            let color = if is_edge {
                image::Rgba([20, 20, 24, 255])
            } else {
                image::Rgba([255, 255, 255, 255])
            };
            img.put_pixel(px as u32, py as u32, color);
        }
    }
    let _ = size_of::<ID3D11Device>();
}