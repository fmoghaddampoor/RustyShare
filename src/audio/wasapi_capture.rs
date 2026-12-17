use crate::audio::devices::{ensure_com_initialized, read_device_id, AudioDeviceKind};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::core::{GUID, HSTRING};
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_LOOPBACK, DEVICE_STATE_ACTIVE, WAVEFORMATEX, WAVE_FORMAT_PCM,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};

/// Fixed PCM capture/mix sample rate in Hz.
pub const AUDIO_SAMPLE_RATE: u32 = 48_000;
/// Fixed PCM stereo channel count.
pub const AUDIO_CHANNELS: u16 = 2;
/// Fixed PCM sample bit depth.
pub const AUDIO_BITS_PER_SAMPLE: u16 = 16;

const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
const KSDATAFORMAT_SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID =
    GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

const MAX_BUFFERED_SAMPLES: usize = (AUDIO_SAMPLE_RATE as usize) * (AUDIO_CHANNELS as usize) * 2;

#[derive(Debug, Clone, Copy)]
struct NativeMixFormat {
    is_float: bool,
    bits_per_sample: u16,
    channels: u16,
    sample_rate: u32,
    block_align: usize,
}

/// Returns the communications render endpoint ID (`eCommunications`) if different from `eConsole`.
pub fn get_distinct_communications_render_device_id() -> Option<String> {
    if ensure_com_initialized().is_err() {
        return None;
    }
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let console_id = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .ok()
            .and_then(|d| read_device_id(&d).ok());
        let comm_id = enumerator
            .GetDefaultAudioEndpoint(eRender, eCommunications)
            .ok()
            .and_then(|d| read_device_id(&d).ok())?;
        if console_id.as_deref() == Some(comm_id.as_str()) {
            None
        } else {
            Some(comm_id)
        }
    }
}

/// Background WASAPI stream capturing either desktop loopback audio or a microphone.
pub struct WasapiCaptureStream {
    buffer: Arc<Mutex<VecDeque<i16>>>,
    peak_bits: Arc<AtomicU32>,
    waveform: Arc<Mutex<[f32; 16]>>,
    stop_flag: Arc<AtomicBool>,
    join_handle: Option<JoinHandle<()>>,
}

impl WasapiCaptureStream {
    /// Starts capturing 48kHz stereo 16-bit PCM from the chosen device (or default endpoint).
    pub fn start(kind: AudioDeviceKind, device_id: Option<&str>) -> Result<Self, String> {
        let buffer = Arc::new(Mutex::new(VecDeque::with_capacity(48_000)));
        let peak_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let waveform = Arc::new(Mutex::new([0.0f32; 16]));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let (init_tx, init_rx) = crossbeam_channel::bounded::<Result<(), String>>(1);

        let dev_id_owned = device_id.map(|s| s.to_string());
        let buf_clone = Arc::clone(&buffer);
        let peak_clone = Arc::clone(&peak_bits);
        let wave_clone = Arc::clone(&waveform);
        let stop_clone = Arc::clone(&stop_flag);

        let handle = thread::Builder::new()
            .name(format!("wasapi-{kind:?}"))
            .spawn(move || {
                capture_thread_main(
                    kind,
                    dev_id_owned.as_deref(),
                    buf_clone,
                    peak_clone,
                    wave_clone,
                    stop_clone,
                    init_tx,
                );
            })
            .map_err(|err| format!("Failed to spawn WASAPI capture thread: {err}"))?;

        match init_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                buffer,
                peak_bits,
                waveform,
                stop_flag,
                join_handle: Some(handle),
            }),
            Ok(Err(err)) => {
                stop_flag.store(true, Ordering::Relaxed);
                let _ = handle.join();
                Err(err)
            }
            Err(_) => {
                stop_flag.store(true, Ordering::Relaxed);
                let _ = handle.join();
                Err("WASAPI capture thread terminated during initialization".to_string())
            }
        }
    }

    /// Signals this capture stream's background thread to stop.
    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }

    /// Pops up to `count` interleaved `i16` samples, padding any shortfall with silence (`0`).
    pub fn pop_samples(&self, out: &mut [i16]) {
        if let Ok(mut guard) = self.buffer.lock() {
            for slot in out.iter_mut() {
                *slot = guard.pop_front().unwrap_or(0);
            }
        } else {
            out.fill(0);
        }
    }

    pub(crate) fn discard_buffered_samples(&self) {
        if let Ok(mut buffer) = self.buffer.lock() {
            buffer.clear();
        }
    }

    /// Returns the most recent peak amplitude in `0.0..=1.0`.
    pub fn peak_level(&self) -> f32 {
        f32::from_bits(self.peak_bits.load(Ordering::Relaxed))
    }

    /// Returns a 16-bar rolling waveform history in `0.0..=1.0`.
    pub fn waveform(&self) -> [f32; 16] {
        self.waveform.lock().map(|g| *g).unwrap_or([0.0; 16])
    }
}

impl Drop for WasapiCaptureStream {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

fn push_waveform_sample(waveform: &Arc<Mutex<[f32; 16]>>, peak: f32) {
    if let Ok(mut bars) = waveform.lock() {
        bars.copy_within(1.., 0);
        bars[15] = peak.clamp(0.0, 1.0);
    }
}

fn capture_thread_main(
    kind: AudioDeviceKind,
    device_id: Option<&str>,
    buffer: Arc<Mutex<VecDeque<i16>>>,
    peak_bits: Arc<AtomicU32>,
    waveform: Arc<Mutex<[f32; 16]>>,
    stop_flag: Arc<AtomicBool>,
    init_tx: crossbeam_channel::Sender<Result<(), String>>,
) {
    let setup = unsafe { init_wasapi_client(kind, device_id) };
    let (audio_client, capture_client, native_fmt) = match setup {
        Ok(clients) => clients,
        Err(err) => {
            let _ = init_tx.send(Err(err));
            return;
        }
    };

    unsafe {
        if let Err(err) = audio_client.Start() {
            if init_tx.send(Err(format!("WASAPI IAudioClient::Start failed: {err}"))).is_err() {
                log::debug!("Capture startup receiver disconnected");
            }
            return;
        }
        if init_tx.send(Ok(())).is_err() {
            if let Err(err) = audio_client.Stop() {
                log::debug!("WASAPI stop after abandoned startup failed: {err}");
            }
            return;
        }

        let mut last_wave_push = Instant::now();
        let mut window_peak = 0.0f32;
        let mut converted_buf: Vec<i16> = Vec::with_capacity(4096);

        while !stop_flag.load(Ordering::Relaxed) {
            let mut packet_len = capture_client.GetNextPacketSize().unwrap_or(0);
            let mut had_data = false;
            while packet_len > 0 && !stop_flag.load(Ordering::Relaxed) {
                had_data = true;
                let mut data_ptr: *mut u8 = std::ptr::null_mut();
                let mut num_frames: u32 = 0;
                let mut flags: u32 = 0;
                if capture_client
                    .GetBuffer(&mut data_ptr, &mut num_frames, &mut flags, None, None)
                    .is_err()
                {
                    break;
                }
                let frames = num_frames as usize;
                if frames > 0 {
                    let is_silent = (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0;
                    converted_buf.clear();
                    if is_silent || data_ptr.is_null() {
                        let out_frames = ((frames as u64 * AUDIO_SAMPLE_RATE as u64)
                            / native_fmt.sample_rate.max(1) as u64)
                            .max(1) as usize;
                        converted_buf.resize(out_frames * (AUDIO_CHANNELS as usize), 0);
                        peak_bits.store(0.0f32.to_bits(), Ordering::Relaxed);
                    } else {
                        let byte_len = frames * native_fmt.block_align;
                        let raw_bytes = std::slice::from_raw_parts(data_ptr, byte_len);
                        let peak = convert_packet_to_stereo_48k_i16(
                            raw_bytes,
                            frames,
                            native_fmt,
                            &mut converted_buf,
                        );
                        peak_bits.store(peak.to_bits(), Ordering::Relaxed);
                        window_peak = window_peak.max(peak);
                    }
                    if let Ok(mut guard) = buffer.lock() {
                        guard.extend(&converted_buf);
                        while guard.len() > MAX_BUFFERED_SAMPLES {
                            guard.pop_front();
                        }
                    }
                }
                let _ = capture_client.ReleaseBuffer(num_frames);
                packet_len = capture_client.GetNextPacketSize().unwrap_or(0);
            }

            if last_wave_push.elapsed() >= Duration::from_millis(32) {
                let decayed = window_peak.max(0.0);
                push_waveform_sample(&waveform, decayed);
                window_peak = 0.0;
                last_wave_push = Instant::now();
            }

            if !had_data {
                thread::sleep(Duration::from_millis(5));
            }
        }
        let _ = audio_client.Stop();
    }
}

fn convert_packet_to_stereo_48k_i16(
    raw: &[u8],
    frames: usize,
    fmt: NativeMixFormat,
    out: &mut Vec<i16>,
) -> f32 {
    let ch = fmt.channels.max(1) as usize;
    let bps = fmt.bits_per_sample;
    let bytes_per_sample = ((bps as usize) / 8).max(1);
    let align = fmt.block_align.max(ch * bytes_per_sample);

    let mut stereo_src: Vec<[f32; 2]> = Vec::with_capacity(frames);
    let mut peak = 0.0f32;

    for f in 0..frames {
        let frame_off = f * align;
        if frame_off + ch * bytes_per_sample > raw.len() {
            break;
        }
        let read_chan = |c: usize| -> f32 {
            let off = frame_off + c * bytes_per_sample;
            if fmt.is_float && bps == 32 {
                let val = f32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]);
                if val.is_finite() {
                    val.clamp(-1.0, 1.0)
                } else {
                    0.0
                }
            } else if !fmt.is_float && bps == 16 {
                let s = i16::from_le_bytes([raw[off], raw[off + 1]]);
                (s as f32) / 32768.0
            } else if !fmt.is_float && bps == 24 {
                let b0 = raw[off] as i32;
                let b1 = (raw[off + 1] as i32) << 8;
                let b2 = ((raw[off + 2] as i8) as i32) << 16;
                ((b0 | b1 | b2) as f32) / 8_388_608.0
            } else if !fmt.is_float && bps == 32 {
                let s = i32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]);
                (s as f32) / 2_147_483_648.0
            } else {
                0.0
            }
        };

        let left = read_chan(0);
        let right = if ch >= 2 { read_chan(1) } else { left };
        peak = peak.max(left.abs()).max(right.abs());
        stereo_src.push([left, right]);
    }

    if stereo_src.is_empty() {
        return 0.0;
    }

    if fmt.sample_rate == AUDIO_SAMPLE_RATE || fmt.sample_rate == 0 {
        out.reserve(stereo_src.len() * 2);
        for [l, r] in stereo_src {
            out.push((l * 32767.0).round().clamp(-32768.0, 32767.0) as i16);
            out.push((r * 32767.0).round().clamp(-32768.0, 32767.0) as i16);
        }
    } else {
        let src_len = stereo_src.len();
        let out_frames = (((src_len as f64) * (AUDIO_SAMPLE_RATE as f64))
            / (fmt.sample_rate as f64))
            .round()
            .max(1.0) as usize;
        out.reserve(out_frames * 2);
        let ratio = (src_len as f64) / (out_frames as f64);
        for i in 0..out_frames {
            let pos = (i as f64) * ratio;
            let idx0 = (pos.floor() as usize).min(src_len - 1);
            let idx1 = (idx0 + 1).min(src_len - 1);
            let frac = (pos - (idx0 as f64)) as f32;
            let l = stereo_src[idx0][0] * (1.0 - frac) + stereo_src[idx1][0] * frac;
            let r = stereo_src[idx0][1] * (1.0 - frac) + stereo_src[idx1][1] * frac;
            out.push((l * 32767.0).round().clamp(-32768.0, 32767.0) as i16);
            out.push((r * 32767.0).round().clamp(-32768.0, 32767.0) as i16);
        }
    }

    peak.clamp(0.0, 1.0)
}

unsafe fn open_device_for_kind(
    enumerator: &IMMDeviceEnumerator,
    kind: AudioDeviceKind,
    device_id: Option<&str>,
) -> Result<IMMDevice, String> {
    let flow = match kind {
        AudioDeviceKind::DesktopOutput => eRender,
        AudioDeviceKind::MicrophoneInput => eCapture,
    };

    if let Some(id) = device_id.filter(|s| !s.trim().is_empty()) {
        let wide = HSTRING::from(id);
        return enumerator
            .GetDevice(&wide)
            .or_else(|_| enumerator.GetDefaultAudioEndpoint(flow, eConsole))
            .map_err(|err| format!("Failed to open audio device '{id}': {err}"));
    }

    if let Ok(dev) = enumerator.GetDefaultAudioEndpoint(flow, eConsole) {
        return Ok(dev);
    }
    if let Ok(dev) = enumerator.GetDefaultAudioEndpoint(flow, eCommunications) {
        return Ok(dev);
    }
    if let Ok(collection) = enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) {
        if collection.GetCount().unwrap_or(0) > 0 {
            if let Ok(dev) = collection.Item(0) {
                return Ok(dev);
            }
        }
    }
    Err(format!("No default {kind:?} audio device found"))
}

unsafe fn init_wasapi_client(
    kind: AudioDeviceKind,
    device_id: Option<&str>,
) -> Result<(IAudioClient, IAudioCaptureClient, NativeMixFormat), String> {
    ensure_com_initialized()?;
    let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        .map_err(|err| format!("CoCreateInstance(MMDeviceEnumerator) failed: {err}"))?;

    let device = open_device_for_kind(&enumerator, kind, device_id)?;
    let audio_client: IAudioClient = device
        .Activate(CLSCTX_ALL, None)
        .map_err(|err| format!("IMMDevice::Activate(IAudioClient) failed: {err}"))?;

    let mix_ptr: *mut WAVEFORMATEX = audio_client
        .GetMixFormat()
        .map_err(|err| format!("IAudioClient::GetMixFormat({kind:?}) failed: {err}"))?;
    if mix_ptr.is_null() {
        return Err("GetMixFormat returned null pointer".to_string());
    }

    let mix = std::ptr::read_unaligned(mix_ptr);
    let mut is_float = mix.wFormatTag == WAVE_FORMAT_IEEE_FLOAT;
    if mix.wFormatTag == WAVE_FORMAT_EXTENSIBLE && mix.cbSize >= 22 {
        let sub_ptr = (mix_ptr as *const u8).add(24) as *const GUID;
        let sub = std::ptr::read_unaligned(sub_ptr);
        if sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT {
            is_float = true;
        } else if sub == KSDATAFORMAT_SUBTYPE_PCM {
            is_float = false;
        }
    } else if mix.wFormatTag == WAVE_FORMAT_PCM as u16 {
        is_float = false;
    }

    let native_fmt = NativeMixFormat {
        is_float,
        bits_per_sample: mix.wBitsPerSample,
        channels: mix.nChannels.max(1),
        sample_rate: mix.nSamplesPerSec.max(8000),
        block_align: (mix.nBlockAlign as usize).max(
            (mix.nChannels.max(1) as usize) * ((mix.wBitsPerSample as usize / 8).max(1)),
        ),
    };

    let stream_flags = if kind == AudioDeviceKind::DesktopOutput {
        AUDCLNT_STREAMFLAGS_LOOPBACK
    } else {
        0
    };

    // Keep the native format and allow extra room for delayed Remote Audio packets.
    let init_res = audio_client.Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        stream_flags,
        5_000_000i64,
        0,
        mix_ptr,
        None,
    );
    CoTaskMemFree(Some(mix_ptr as *const _));
    init_res.map_err(|err| format!("IAudioClient::Initialize({kind:?}) failed: {err}"))?;

    let capture_client: IAudioCaptureClient = audio_client
        .GetService()
        .map_err(|err| format!("IAudioClient::GetService(IAudioCaptureClient) failed: {err}"))?;

    log::info!(
        "WASAPI {kind:?} initialized: {}Hz, {}ch, {}-bit {}",
        native_fmt.sample_rate,
        native_fmt.channels,
        native_fmt.bits_per_sample,
        if native_fmt.is_float { "float" } else { "pcm" }
    );
    Ok((audio_client, capture_client, native_fmt))
}
