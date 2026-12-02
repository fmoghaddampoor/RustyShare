use crate::audio::ensure_com_initialized;
use image::{ImageBuffer, Rgba, RgbaImage};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows::core::PWSTR;
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFAttributes, IMFMediaBuffer, IMFMediaSource, IMFMediaType, IMFSample,
    IMFSourceReader, MFCreateAttributes, MFCreateMediaType, MFCreateSourceReaderFromMediaSource,
    MFEnumDeviceSources, MFMediaType_Video, MFShutdown, MFStartup, MFVideoFormat_RGB32,
    MFSTARTUP_FULL, MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE,
    MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_VERSION,
};
use windows::Win32::System::Com::CoTaskMemFree;

/// Enumerated Windows Media Foundation camera device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebcamDeviceInfo {
    pub index: usize,
    pub name: String,
}

/// Lists attached video capture devices (webcams). Returns empty if none or unavailable.
pub fn list_webcam_devices() -> Vec<WebcamDeviceInfo> {
    if ensure_com_initialized().is_err() {
        return Vec::new();
    }
    unsafe {
        if MFStartup(MF_VERSION, MFSTARTUP_FULL).is_err() {
            return Vec::new();
        }
        let result = enumerate_vidcap_devices_inner();
        let _ = MFShutdown();
        result
    }
}

unsafe fn enumerate_vidcap_devices_inner() -> Vec<WebcamDeviceInfo> {
    let mut attrs: Option<IMFAttributes> = None;
    if MFCreateAttributes(&mut attrs, 1).is_err() {
        return Vec::new();
    }
    let Some(attrs) = attrs else {
        return Vec::new();
    };
    if attrs
        .SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )
        .is_err()
    {
        return Vec::new();
    }

    let mut devices_ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count: u32 = 0;
    if MFEnumDeviceSources(&attrs, &mut devices_ptr, &mut count).is_err() || devices_ptr.is_null() {
        return Vec::new();
    }

    let slice = std::slice::from_raw_parts_mut(devices_ptr, count as usize);
    let mut out = Vec::with_capacity(slice.len());
    for (idx, item_opt) in slice.iter_mut().enumerate() {
        if let Some(activate) = item_opt.take() {
            let mut wide_ptr = PWSTR::null();
            let mut name_len: u32 = 0;
            let name = if activate
                .GetAllocatedString(
                    &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME,
                    &mut wide_ptr,
                    &mut name_len,
                )
                .is_ok()
                && !wide_ptr.is_null()
            {
                let s = wide_ptr.to_string().unwrap_or_else(|_| format!("Camera {}", idx + 1));
                CoTaskMemFree(Some(wide_ptr.0 as *const std::ffi::c_void));
                s
            } else {
                format!("Camera {}", idx + 1)
            };
            out.push(WebcamDeviceInfo { index: idx, name });
        }
    }
    CoTaskMemFree(Some(devices_ptr as *const std::ffi::c_void));
    out
}

/// Live webcam frame reader feeding Picture-in-Picture compositing during video recording.
pub struct WebcamCapturer {
    stop_flag: Arc<AtomicBool>,
    latest: Arc<Mutex<Option<RgbaImage>>>,
    join_handle: Option<JoinHandle<()>>,
}

impl WebcamCapturer {
    /// Starts capturing frames from `device_index` in a background Media Foundation thread.
    pub fn start(device_index: usize) -> Result<Self, String> {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let latest = Arc::new(Mutex::new(None));
        let (init_tx, init_rx) = crossbeam_channel::bounded::<Result<(), String>>(1);

        let stop_clone = Arc::clone(&stop_flag);
        let latest_clone = Arc::clone(&latest);
        let handle = thread::Builder::new()
            .name("rustyshare-webcam-pip".to_string())
            .spawn(move || {
                webcam_loop(device_index, stop_clone, latest_clone, init_tx);
            })
            .map_err(|err| format!("Failed to spawn webcam thread: {err}"))?;

        match init_rx.recv_timeout(Duration::from_secs(4)) {
            Ok(Ok(())) => Ok(Self {
                stop_flag,
                latest,
                join_handle: Some(handle),
            }),
            Ok(Err(err)) => {
                stop_flag.store(true, Ordering::Relaxed);
                let _ = handle.join();
                Err(err)
            }
            Err(_) => {
                stop_flag.store(true, Ordering::Relaxed);
                Err("Timed out initializing webcam device".to_string())
            }
        }
    }

    /// Returns a cloned snapshot of the newest decoded camera frame if available.
    pub fn latest_frame(&self) -> Option<RgbaImage> {
        self.latest.lock().ok().and_then(|g| g.clone())
    }
}

impl Drop for WebcamCapturer {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(h) = self.join_handle.take() {
            let _ = h.join();
        }
    }
}

fn webcam_loop(
    device_index: usize,
    stop_flag: Arc<AtomicBool>,
    latest: Arc<Mutex<Option<RgbaImage>>>,
    init_tx: crossbeam_channel::Sender<Result<(), String>>,
) {
    if let Err(err) = ensure_com_initialized() {
        let _ = init_tx.send(Err(err));
        return;
    }
    unsafe {
        if let Err(err) = MFStartup(MF_VERSION, MFSTARTUP_FULL) {
            let _ = init_tx.send(Err(format!("MFStartup failed: {err}")));
            return;
        }
    }

    let reader_res = unsafe { open_webcam_reader(device_index) };
    let (reader, source) = match reader_res {
        Ok(pair) => {
            let _ = init_tx.send(Ok(()));
            pair
        }
        Err(err) => {
            let _ = init_tx.send(Err(err));
            unsafe {
                let _ = MFShutdown();
            }
            return;
        }
    };

    let (mut width, mut height, mut stride, mut bottom_up) =
        unsafe { query_webcam_format(&reader) }.unwrap_or((640, 480, 640 * 4, false));

    while !stop_flag.load(Ordering::Relaxed) {
        let mut flags: u32 = 0;
        let mut sample_opt: Option<IMFSample> = None;
        let read_res = unsafe {
            reader.ReadSample(
                MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                0,
                None,
                Some(&mut flags),
                None,
                Some(&mut sample_opt),
            )
        };
        if read_res.is_err() || (flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32)) != 0 {
            break;
        }
        if (flags & (MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32)) != 0 {
            if let Ok((w, h, s, bu)) = unsafe { query_webcam_format(&reader) } {
                width = w;
                height = h;
                stride = s;
                bottom_up = bu;
            }
        }
        if let Some(sample) = sample_opt {
            if let Ok(img) =
                unsafe { sample_to_rgba(&sample, width, height, stride, bottom_up) }
            {
                if let Ok(mut guard) = latest.lock() {
                    *guard = Some(img);
                }
            }
        } else {
            thread::sleep(Duration::from_millis(8));
        }
    }

    unsafe {
        let _ = source.Shutdown();
        let _ = MFShutdown();
    }
}

unsafe fn open_webcam_reader(
    device_index: usize,
) -> Result<(IMFSourceReader, IMFMediaSource), String> {
    let mut attrs: Option<IMFAttributes> = None;
    MFCreateAttributes(&mut attrs, 1).map_err(|e| format!("MFCreateAttributes failed: {e}"))?;
    let attrs = attrs.ok_or_else(|| "MFCreateAttributes returned None".to_string())?;
    attrs
        .SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )
        .map_err(|e| format!("SetGUID(VIDCAP) failed: {e}"))?;

    let mut devices_ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count: u32 = 0;
    MFEnumDeviceSources(&attrs, &mut devices_ptr, &mut count)
        .map_err(|e| format!("MFEnumDeviceSources failed: {e}"))?;
    if devices_ptr.is_null() || count == 0 {
        return Err("No webcam video capture device found".to_string());
    }

    let slice = std::slice::from_raw_parts_mut(devices_ptr, count as usize);
    let idx = device_index.min(slice.len() - 1);
    let activate = slice[idx].take();
    for item in slice.iter_mut() {
        let _ = item.take();
    }
    CoTaskMemFree(Some(devices_ptr as *const std::ffi::c_void));

    let activate = activate.ok_or_else(|| "Webcam activation handle missing".to_string())?;
    let source: IMFMediaSource = activate
        .ActivateObject()
        .map_err(|e| format!("Webcam ActivateObject failed: {e}"))?;

    let mut r_attrs: Option<IMFAttributes> = None;
    MFCreateAttributes(&mut r_attrs, 1)
        .map_err(|e| format!("MFCreateAttributes(reader) failed: {e}"))?;
    let r_attrs = r_attrs.ok_or_else(|| "Reader attributes missing".to_string())?;
    let _ = r_attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);

    let reader = MFCreateSourceReaderFromMediaSource(&source, Some(&r_attrs))
        .map_err(|e| format!("MFCreateSourceReaderFromMediaSource failed: {e}"))?;

    let rgb32 = MFCreateMediaType().map_err(|e| format!("MFCreateMediaType failed: {e}"))?;
    let _: IMFMediaType = rgb32.clone();
    rgb32
        .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
        .map_err(|e| format!("SetGUID(Video) failed: {e}"))?;
    rgb32
        .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
        .map_err(|e| format!("SetGUID(RGB32) failed: {e}"))?;
    reader
        .SetCurrentMediaType(
            MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
            None,
            &rgb32,
        )
        .map_err(|e| format!("SetCurrentMediaType(RGB32) failed: {e}"))?;

    Ok((reader, source))
}

unsafe fn query_webcam_format(reader: &IMFSourceReader) -> Result<(u32, u32, usize, bool), String> {
    let cur = reader
        .GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)
        .map_err(|e| format!("GetCurrentMediaType failed: {e}"))?;
    let packed = cur
        .GetUINT64(&MF_MT_FRAME_SIZE)
        .map_err(|e| format!("GetUINT64(FRAME_SIZE) failed: {e}"))?;
    let w = ((packed >> 32) as u32).max(1);
    let h = ((packed & 0xFFFF_FFFF) as u32).max(1);
    let (stride, bottom_up) = cur
        .GetUINT32(&MF_MT_DEFAULT_STRIDE)
        .map(|raw| {
            let signed = raw as i32;
            ((signed.unsigned_abs() as usize).max((w as usize) * 4), signed < 0)
        })
        .unwrap_or(((w as usize) * 4, false));
    Ok((w, h, stride, bottom_up))
}

unsafe fn sample_to_rgba(
    sample: &IMFSample,
    width: u32,
    height: u32,
    src_stride: usize,
    bottom_up: bool,
) -> Result<RgbaImage, String> {
    let buf: IMFMediaBuffer = sample
        .ConvertToContiguousBuffer()
        .map_err(|e| format!("ConvertToContiguousBuffer failed: {e}"))?;
    let mut ptr: *mut u8 = std::ptr::null_mut();
    let mut cur_len: u32 = 0;
    buf.Lock(&mut ptr, None, Some(&mut cur_len))
        .map_err(|e| format!("Lock failed: {e}"))?;

    let w = width as usize;
    let h = height as usize;
    let dst_stride = w * 4;
    let len = cur_len as usize;
    let row_stride = src_stride.max(dst_stride);
    let mut rgba = vec![0u8; dst_stride * h];
    let buf_h = (len / row_stride.max(1)).max(h);

    if !ptr.is_null() && len >= dst_stride {
        let src = std::slice::from_raw_parts(ptr, len);
        for y in 0..h {
            let src_row = if bottom_up { buf_h - 1 - y } else { y };
            let src_off = src_row * row_stride;
            if src_off + dst_stride > src.len() {
                continue;
            }
            let dst_off = y * dst_stride;
            for x in 0..w {
                let s = src_off + x * 4;
                let d = dst_off + x * 4;
                rgba[d] = src[s + 2];
                rgba[d + 1] = src[s + 1];
                rgba[d + 2] = src[s];
                rgba[d + 3] = 255;
            }
        }
    }
    let _ = buf.Unlock();
    ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(width, height, rgba)
        .ok_or_else(|| "Webcam frame dimension mismatch".to_string())
}