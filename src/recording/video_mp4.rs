use crate::audio::{
    ensure_com_initialized, AudioCaptureMixer, AudioControlCmd, AUDIO_BITS_PER_SAMPLE,
    AUDIO_CHANNELS, AUDIO_SAMPLE_RATE, CHUNK_SAMPLES_20MS,
};
use crate::capture::{
    generate_thumbnail, get_cursor_screen_pos, CaptureRect, ScreenRegionCapturer,
};
use crate::config::{AppSettings, VideoCodec, VideoContainer, VideoSettings};
use crate::recording::overlays::{
    paint_webcam_pip_on_bgra_bottom_up, InputOverlayTracker, LiveDrawingStroke,
};
use crate::recording::webcam::WebcamCapturer;
use crate::recording::{CompletedRecording, RecordingMode, RecordingState};
use crossbeam_channel::Receiver;
use image::{ImageBuffer, Rgba};
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{GUID, HSTRING};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFMediaBuffer, IMFMediaType, IMFSample, IMFSinkWriter, MFAudioFormat_AAC,
    MFAudioFormat_PCM, MFCreateAttributes, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
    MFCreateSinkWriterFromURL, MFMediaType_Audio, MFMediaType_Video, MFShutdown, MFStartup,
    MFTranscodeContainerType_MPEG4, MFVideoFormat_H264, MFVideoFormat_RGB32,
    MFVideoInterlace_Progressive, MFSTARTUP_FULL, MF_MT_ALL_SAMPLES_INDEPENDENT,
    MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT,
    MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_AVG_BITRATE,
    MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE,
    MF_MT_MAJOR_TYPE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SAMPLE_SIZE, MF_MT_SUBTYPE,
    MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_SINK_WRITER_DISABLE_THROTTLING,
    MF_TRANSCODE_CONTAINERTYPE, MF_VERSION,
};

const HNS_PER_SEC: i64 = 10_000_000;
const MF_VIDEO_FORMAT_HEVC: GUID = GUID::from_u128(0x43564548_0000_0010_8000_00aa00389b71);
const MF_VIDEO_FORMAT_VP90: GUID = GUID::from_u128(0x30395056_0000_0010_8000_00aa00389b71);

/// Packs two 32-bit values into a Media Foundation `UINT64` attribute (e.g. frame size or rate).
fn pack_u32_pair(high: u32, low: u32) -> u64 {
    ((high as u64) << 32) | (low as u64)
}

/// Windows Media Foundation `IMFSinkWriter` wrapper encoding H.264/HEVC/VP9 video + AAC audio.
pub struct Mp4SinkWriter {
    writer: IMFSinkWriter,
    video_stream_index: u32,
    audio_stream_index: Option<u32>,
    mf_started: bool,
    finalized: bool,
}

impl Mp4SinkWriter {
    /// Creates and initializes an MP4 writer at `output_path` with H.264 video and optional AAC audio.
    pub fn create(
        output_path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        bitrate_kbps: u32,
        with_audio: bool,
    ) -> Result<Self, String> {
        Self::create_with_codec(
            output_path,
            width,
            height,
            fps,
            bitrate_kbps,
            with_audio,
            VideoContainer::Mp4,
            VideoCodec::H264,
        )
    }

    /// Creates a sink writer with explicit container (`Mp4`/`Webm`) and codec (`H264`/`Hevc`/`Vp9`).
    #[allow(clippy::too_many_arguments)]
    pub fn create_with_codec(
        output_path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        bitrate_kbps: u32,
        with_audio: bool,
        container: VideoContainer,
        codec: VideoCodec,
    ) -> Result<Self, String> {
        Self::create_with_options(
            output_path,
            width,
            height,
            fps,
            bitrate_kbps,
            with_audio,
            container,
            codec,
            false,
        )
    }

    /// Creates a sink writer with optional hardware MFT acceleration and automatic software fallback.
    #[allow(clippy::too_many_arguments)]
    pub fn create_with_options(
        output_path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        bitrate_kbps: u32,
        with_audio: bool,
        container: VideoContainer,
        codec: VideoCodec,
        use_hardware_encoder: bool,
    ) -> Result<Self, String> {
        ensure_com_initialized()?;
        let even_w = (width.max(2) / 2) * 2;
        let even_h = (height.max(2) / 2) * 2;
        let clamped_fps = fps.clamp(5, 60);
        let bitrate_bps = bitrate_kbps.clamp(500, 50_000) * 1000;

        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_FULL)
                .map_err(|err| format!("MFStartup failed: {err}"))?;
        }

        let init_result = if use_hardware_encoder {
            match unsafe {
                Self::init_writer(
                    output_path,
                    even_w,
                    even_h,
                    clamped_fps,
                    bitrate_bps,
                    with_audio,
                    container,
                    codec,
                    true,
                )
            } {
                Ok(res) => {
                    log::info!("Media Foundation hardware encoder enabled for {}", codec.label());
                    Ok(res)
                }
                Err(hw_err) => {
                    log::info!("Hardware encoder unavailable ({hw_err}); falling back to software MFT");
                    unsafe {
                        Self::init_writer(
                            output_path,
                            even_w,
                            even_h,
                            clamped_fps,
                            bitrate_bps,
                            with_audio,
                            container,
                            codec,
                            false,
                        )
                    }
                }
            }
        } else {
            unsafe {
                Self::init_writer(
                    output_path,
                    even_w,
                    even_h,
                    clamped_fps,
                    bitrate_bps,
                    with_audio,
                    container,
                    codec,
                    false,
                )
            }
        };
        match init_result {
            Ok((writer, video_stream_index, audio_stream_index)) => Ok(Self {
                writer,
                video_stream_index,
                audio_stream_index,
                mf_started: true,
                finalized: false,
            }),
            Err(err) => {
                unsafe {
                    let _ = MFShutdown();
                }
                Err(err)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn init_writer(
        output_path: &Path,
        width: u32,
        height: u32,
        fps: u32,
        bitrate_bps: u32,
        with_audio: bool,
        container: VideoContainer,
        codec: VideoCodec,
        enable_hw: bool,
    ) -> Result<(IMFSinkWriter, u32, Option<u32>), String> {
        if let Some(parent) = output_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 3)
            .map_err(|err| format!("MFCreateAttributes failed: {err}"))?;
        let attrs = attrs.ok_or_else(|| "MFCreateAttributes returned None".to_string())?;
        let _ = attrs.SetUINT32(
            &MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
            if enable_hw { 1 } else { 0 },
        );
        if enable_hw {
            // Capture is already paced. Sink-writer throttling can block WriteSample
            // indefinitely while the hardware encoder is waiting for its next input.
            attrs.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)
                .map_err(|err| format!("Disabling sink writer throttling failed: {err}"))?;
        }
        if container == VideoContainer::Mp4 {
            let _ = attrs.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4);
        }

        let wide_path = HSTRING::from(output_path.as_os_str());
        let writer = MFCreateSinkWriterFromURL(&wide_path, None, Some(&attrs)).map_err(|err| {
            format!(
                "MFCreateSinkWriterFromURL ({}) failed: {err}. If WebM/VP9 is selected and not installed on Windows, switch container to MP4.",
                container.label()
            )
        })?;

        let subtype = match (container, codec) {
            (VideoContainer::Webm, _) | (_, VideoCodec::Vp9) => MF_VIDEO_FORMAT_VP90,
            (_, VideoCodec::Hevc) => MF_VIDEO_FORMAT_HEVC,
            (_, VideoCodec::H264) => MFVideoFormat_H264,
        };
        let video_out = create_video_type(&subtype, width, height, fps, Some(bitrate_bps))?;
        let video_stream_index = writer.AddStream(&video_out).map_err(|err| {
            format!(
                "AddStream({}) failed: {err}. Install Windows HEVC/VP9 extension or use H.264.",
                codec.label()
            )
        })?;

        let video_in = create_video_type(&MFVideoFormat_RGB32, width, height, fps, None)?;
        writer
            .SetInputMediaType(video_stream_index, &video_in, None)
            .map_err(|err| format!("SetInputMediaType(RGB32) failed: {err}"))?;

        let audio_stream_index = if with_audio {
            let audio_out = create_aac_output_type()?;
            let idx = writer
                .AddStream(&audio_out)
                .map_err(|err| format!("AddStream(AAC) failed: {err}"))?;
            let audio_in = create_pcm_input_type()?;
            writer
                .SetInputMediaType(idx, &audio_in, None)
                .map_err(|err| format!("SetInputMediaType(PCM) failed: {err}"))?;
            Some(idx)
        } else {
            None
        };

        writer
            .BeginWriting()
            .map_err(|err| format!("IMFSinkWriter::BeginWriting failed: {err}"))?;

        Ok((writer, video_stream_index, audio_stream_index))
    }

    /// Writes a bottom-up BGRA video frame (`width * height * 4` bytes) at `timestamp_100ns`.
    pub fn write_video_frame(
        &self,
        bgra_bottom_up: &[u8],
        timestamp_100ns: i64,
        duration_100ns: i64,
    ) -> Result<(), String> {
        unsafe {
            write_sample_bytes(
                &self.writer,
                self.video_stream_index,
                bgra_bottom_up,
                timestamp_100ns,
                duration_100ns,
            )
        }
    }

    /// Writes interleaved 48kHz stereo 16-bit PCM audio samples at `timestamp_100ns`.
    pub fn write_audio_pcm(
        &self,
        pcm_i16: &[i16],
        timestamp_100ns: i64,
        duration_100ns: i64,
    ) -> Result<(), String> {
        let Some(audio_idx) = self.audio_stream_index else {
            return Ok(());
        };
        let byte_len = pcm_i16.len() * std::mem::size_of::<i16>();
        let bytes = unsafe { std::slice::from_raw_parts(pcm_i16.as_ptr() as *const u8, byte_len) };
        unsafe {
            write_sample_bytes(&self.writer, audio_idx, bytes, timestamp_100ns, duration_100ns)
        }
    }

    /// Finalizes the MP4 container headers and flushes all encoders to disk.
    pub fn finalize(mut self) -> Result<(), String> {
        self.finalized = true;
        unsafe {
            self.writer
                .Finalize()
                .map_err(|err| format!("IMFSinkWriter::Finalize failed: {err}"))
        }
    }
}

impl Drop for Mp4SinkWriter {
    fn drop(&mut self) {
        if !self.finalized {
            unsafe {
                let _ = self.writer.Finalize();
            }
        }
        if self.mf_started {
            unsafe {
                let _ = MFShutdown();
            }
        }
    }
}

unsafe fn create_video_type(
    subtype: &GUID,
    width: u32,
    height: u32,
    fps: u32,
    bitrate_bps: Option<u32>,
) -> Result<IMFMediaType, String> {
    let media_type =
        MFCreateMediaType().map_err(|err| format!("MFCreateMediaType failed: {err}"))?;
    media_type
        .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
        .map_err(|err| format!("SetGUID(MF_MT_MAJOR_TYPE) failed: {err}"))?;
    media_type
        .SetGUID(&MF_MT_SUBTYPE, subtype)
        .map_err(|err| format!("SetGUID(MF_MT_SUBTYPE) failed: {err}"))?;
    media_type
        .SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
        .map_err(|err| format!("SetUINT32(INTERLACE) failed: {err}"))?;
    media_type
        .SetUINT64(&MF_MT_FRAME_SIZE, pack_u32_pair(width, height))
        .map_err(|err| format!("SetUINT64(FRAME_SIZE) failed: {err}"))?;
    media_type
        .SetUINT64(&MF_MT_FRAME_RATE, pack_u32_pair(fps, 1))
        .map_err(|err| format!("SetUINT64(FRAME_RATE) failed: {err}"))?;
    media_type
        .SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack_u32_pair(1, 1))
        .map_err(|err| format!("SetUINT64(PIXEL_ASPECT_RATIO) failed: {err}"))?;
    if *subtype == MFVideoFormat_RGB32 {
        // Explicit negative bottom-up stride prevents skewed/noisy frames on non-16-aligned widths (e.g. 1326px).
        let stride = (-(width as i32 * 4)) as u32;
        let _ = media_type.SetUINT32(&MF_MT_DEFAULT_STRIDE, stride);
        let _ = media_type.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1);
        let _ = media_type.SetUINT32(&MF_MT_SAMPLE_SIZE, width * height * 4);
    }
    if let Some(bitrate) = bitrate_bps {
        media_type
            .SetUINT32(&MF_MT_AVG_BITRATE, bitrate)
            .map_err(|err| format!("SetUINT32(AVG_BITRATE) failed: {err}"))?;
    }
    Ok(media_type)
}

unsafe fn create_aac_output_type() -> Result<IMFMediaType, String> {
    let media_type =
        MFCreateMediaType().map_err(|err| format!("MFCreateMediaType(AAC) failed: {err}"))?;
    media_type
        .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
        .map_err(|err| format!("SetGUID(Audio) failed: {err}"))?;
    media_type
        .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC)
        .map_err(|err| format!("SetGUID(AAC) failed: {err}"))?;
    media_type
        .SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, AUDIO_BITS_PER_SAMPLE as u32)
        .map_err(|err| format!("SetUINT32(AAC bits) failed: {err}"))?;
    media_type
        .SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_SAMPLE_RATE)
        .map_err(|err| format!("SetUINT32(AAC rate) failed: {err}"))?;
    media_type
        .SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS as u32)
        .map_err(|err| format!("SetUINT32(AAC channels) failed: {err}"))?;
    media_type
        .SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24_000)
        .map_err(|err| format!("SetUINT32(AAC bitrate) failed: {err}"))?;
    Ok(media_type)
}

unsafe fn create_pcm_input_type() -> Result<IMFMediaType, String> {
    let block_align = (AUDIO_CHANNELS * (AUDIO_BITS_PER_SAMPLE / 8)) as u32;
    let media_type =
        MFCreateMediaType().map_err(|err| format!("MFCreateMediaType(PCM) failed: {err}"))?;
    media_type
        .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
        .map_err(|err| format!("SetGUID(Audio) failed: {err}"))?;
    media_type
        .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)
        .map_err(|err| format!("SetGUID(PCM) failed: {err}"))?;
    media_type
        .SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, AUDIO_BITS_PER_SAMPLE as u32)
        .map_err(|err| format!("SetUINT32(PCM bits) failed: {err}"))?;
    media_type
        .SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_SAMPLE_RATE)
        .map_err(|err| format!("SetUINT32(PCM rate) failed: {err}"))?;
    media_type
        .SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS as u32)
        .map_err(|err| format!("SetUINT32(PCM channels) failed: {err}"))?;
    media_type
        .SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, block_align)
        .map_err(|err| format!("SetUINT32(PCM align) failed: {err}"))?;
    media_type
        .SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, AUDIO_SAMPLE_RATE * block_align)
        .map_err(|err| format!("SetUINT32(PCM avg bytes) failed: {err}"))?;
    Ok(media_type)
}

unsafe fn write_sample_bytes(
    writer: &IMFSinkWriter,
    stream_index: u32,
    data: &[u8],
    timestamp_100ns: i64,
    duration_100ns: i64,
) -> Result<(), String> {
    let buffer: IMFMediaBuffer = MFCreateMemoryBuffer(data.len() as u32)
        .map_err(|err| format!("MFCreateMemoryBuffer failed: {err}"))?;
    let mut dst_ptr: *mut u8 = std::ptr::null_mut();
    buffer
        .Lock(&mut dst_ptr, None, None)
        .map_err(|err| format!("IMFMediaBuffer::Lock failed: {err}"))?;
    std::ptr::copy_nonoverlapping(data.as_ptr(), dst_ptr, data.len());
    buffer
        .Unlock()
        .map_err(|err| format!("IMFMediaBuffer::Unlock failed: {err}"))?;
    buffer
        .SetCurrentLength(data.len() as u32)
        .map_err(|err| format!("SetCurrentLength failed: {err}"))?;

    let sample: IMFSample =
        MFCreateSample().map_err(|err| format!("MFCreateSample failed: {err}"))?;
    sample
        .AddBuffer(&buffer)
        .map_err(|err| format!("IMFSample::AddBuffer failed: {err}"))?;
    sample
        .SetSampleTime(timestamp_100ns)
        .map_err(|err| format!("SetSampleTime failed: {err}"))?;
    sample
        .SetSampleDuration(duration_100ns)
        .map_err(|err| format!("SetSampleDuration failed: {err}"))?;

    writer
        .WriteSample(stream_index, &sample)
        .map_err(|err| format!("IMFSinkWriter::WriteSample(stream={stream_index}) failed: {err}"))
}

/// Spawns a background video+audio recording loop controlled by `state`.
pub fn run_video_recording_thread(
    rect: CaptureRect,
    output_path: PathBuf,
    thumbnail_path: PathBuf,
    video_settings: VideoSettings,
    use_dxgi_capture: bool,
    max_duration_secs: Option<f64>,
    state: Arc<VideoThreadState>,
) -> thread::JoinHandle<Result<CompletedRecording, String>> {
    thread::Builder::new()
        .name("rustyshare-mp4-rec".to_string())
        .spawn(move || {
            let recorded_path = output_path.clone();
            let result = record_video_loop(
                rect,
                output_path,
                thumbnail_path,
                video_settings,
                use_dxgi_capture,
                max_duration_secs,
                state,
            );

            // A recording that failed before its first frame leaves an empty file behind.
            if result.is_err() && std::fs::metadata(&recorded_path).is_ok_and(|metadata| metadata.len() == 0) {
                let _ = std::fs::remove_file(&recorded_path);
            }
            result
        })
        .expect("Failed to spawn MP4 recording thread")
}

/// Shared runtime state between the UI/MCP controller and the MP4 recording thread.
pub struct VideoThreadState {
    pub stop_flag: Arc<AtomicBool>,
    pub paused_flag: Arc<AtomicBool>,
    pub elapsed_ms: Arc<AtomicU64>,
    pub desktop_peak_bits: Arc<AtomicU32>,
    pub mic_peak_bits: Arc<AtomicU32>,
    pub desktop_raw_peak_bits: Arc<AtomicU32>,
    pub mic_raw_peak_bits: Arc<AtomicU32>,
    pub desktop_muted: Arc<AtomicBool>,
    pub mic_muted: Arc<AtomicBool>,
    pub desktop_available: Arc<AtomicBool>,
    pub mic_available: Arc<AtomicBool>,
    pub desktop_wave: Arc<Mutex<[f32; 16]>>,
    pub mic_wave: Arc<Mutex<[f32; 16]>>,
    pub live_strokes: Arc<Mutex<Vec<LiveDrawingStroke>>>,
    pub highlight_clicks: Arc<AtomicBool>,
    pub show_keystrokes: Arc<AtomicBool>,
    pub audio_cmd_rx: Receiver<AudioControlCmd>,
}

fn record_video_loop(
    rect: CaptureRect,
    output_path: PathBuf,
    thumbnail_path: PathBuf,
    video_settings: VideoSettings,
    use_dxgi_capture: bool,
    max_duration_secs: Option<f64>,
    state: Arc<VideoThreadState>,
) -> Result<CompletedRecording, String> {
    let even_rect = rect.clamp_to_even();
    let ffmpeg_exe = if video_settings.ffmpeg_use_for_recording
        || video_settings.container == VideoContainer::Mkv
    {
        Some(resolve_ffmpeg_exe(&video_settings.ffmpeg_custom_path)
            .ok_or_else(|| "FFmpeg executable not found. Set its path in Recording settings or install it on PATH.".to_string())?)
    } else {
        None
    };
    let mut capturer = ScreenRegionCapturer::new(even_rect, use_dxgi_capture)?;
    let mut input_tracker = InputOverlayTracker::new();
    let webcam_capturer = if video_settings.webcam_pip_enabled {
        match WebcamCapturer::start(video_settings.webcam_device_index) {
            Ok(cam) => Some(cam),
            Err(err) => {
                log::warn!("Webcam PiP unavailable, continuing without webcam: {err}");
                None
            }
        }
    } else {
        None
    };

    let mut audio_mixer = AudioCaptureMixer::start_monitored(
        video_settings.desktop_audio_device.as_deref(),
        video_settings.desktop_volume,
        video_settings.microphone_device.as_deref(),
        video_settings.microphone_volume,
        Arc::clone(&state.desktop_muted),
        Arc::clone(&state.mic_muted),
    );
    state
        .desktop_available
        .store(audio_mixer.has_desktop(), Ordering::Relaxed);
    state
        .mic_available
        .store(audio_mixer.has_microphone(), Ordering::Relaxed);

    // Always include AAC audio track so users can unmute or plug/enable mic mid-recording cleanly.
    let with_audio = true;
    let fps = video_settings.fps.clamp(5, 60);
    log::info!(
        "Starting {} recording ({}): {}x{} @ {}fps, desktop_avail={}, mic_avail={}",
        video_settings.container.label(),
        video_settings.codec.label(),
        even_rect.width,
        even_rect.height,
        fps,
        audio_mixer.has_desktop(),
        audio_mixer.has_microphone()
    );
    let mut writer = if let Some(exe) = ffmpeg_exe {
        VideoWriter::Ffmpeg(FfmpegWriter::new(exe, &output_path, even_rect, &video_settings)?)
    } else {
        VideoWriter::Native(Mp4SinkWriter::create_with_options(
            &output_path,
            even_rect.width,
            even_rect.height,
            fps,
            video_settings.bitrate_kbps,
            with_audio,
            video_settings.container,
            video_settings.codec,
            video_settings.use_hardware_encoder,
        )?)
    };

    let frame_interval = Duration::from_secs_f64(1.0 / (fps as f64));
    let frame_duration_hns = HNS_PER_SEC / (fps as i64);
    let audio_chunk_duration_hns = HNS_PER_SEC / 50; // 20ms
    let audio_chunk_interval = Duration::from_millis(20);
    let mut audio_buf = vec![0i16; CHUNK_SAMPLES_20MS];
    let mut source_audio = (matches!(writer, VideoWriter::Ffmpeg(_))
        && video_settings.ffmpeg_separate_audio_tracks)
        .then(|| (vec![0i16; CHUNK_SAMPLES_20MS], vec![0i16; CHUNK_SAMPLES_20MS]));

    // WASAPI delivers packets asynchronously. Leave time for a complete PCM chunk
    // to arrive before reading it, even when the video side runs ahead.
    let audio_capture_delay = Duration::from_millis(180);
    audio_mixer.discard_buffered_audio();
    let mut active_elapsed = Duration::ZERO;
    let mut last_tick = Instant::now();
    let mut was_paused = false;
    let mut next_video_at = Duration::ZERO;
    let mut video_frames_written: u64 = 0;
    let mut audio_chunks_written: u64 = 0;
    let mut last_bgra: Vec<u8> = Vec::new();
    let mut first_frame_bgra: Option<Vec<u8>> = None;

    loop {
        while let Ok(cmd) = state.audio_cmd_rx.try_recv() {
            audio_mixer.apply_command(cmd);
            state
                .desktop_available
                .store(audio_mixer.has_desktop(), Ordering::Relaxed);
            state
                .mic_available
                .store(audio_mixer.has_microphone(), Ordering::Relaxed);
        }

        let now = Instant::now();
        let delta = now.saturating_duration_since(last_tick);
        last_tick = now;

        state
            .desktop_peak_bits
            .store(audio_mixer.desktop_peak().to_bits(), Ordering::Relaxed);
        state
            .mic_peak_bits
            .store(audio_mixer.mic_peak().to_bits(), Ordering::Relaxed);
        state
            .desktop_raw_peak_bits
            .store(audio_mixer.desktop_raw_peak().to_bits(), Ordering::Relaxed);
        state
            .mic_raw_peak_bits
            .store(audio_mixer.mic_raw_peak().to_bits(), Ordering::Relaxed);
        if let Ok(mut dw) = state.desktop_wave.lock() {
            *dw = audio_mixer.desktop_waveform();
        }
        if let Ok(mut mw) = state.mic_wave.lock() {
            *mw = audio_mixer.mic_waveform();
        }

        let paused = state.paused_flag.load(Ordering::Relaxed);
        let stopping = state.stop_flag.load(Ordering::Relaxed);
        if !was_paused {
            active_elapsed += delta;
        } else if !paused {
            audio_mixer.discard_buffered_audio();
        }
        let limit_reached = max_duration_secs.filter(|limit| active_elapsed.as_secs_f64() >= *limit);
        if let Some(limit) = limit_reached {
            active_elapsed = Duration::from_secs_f64(limit.max(0.0));
        }
        let at_limit = limit_reached.is_some();

        let elapsed_ms = active_elapsed.as_millis() as u64;
        state.elapsed_ms.store(elapsed_ms, Ordering::Relaxed);

        let audio_elapsed = if stopping || at_limit || (paused && !was_paused) {
            if !was_paused {
                // Let the device deliver the final packets while keeping the output
                // timestamps anchored to the stop or pause time.
                thread::sleep(audio_capture_delay);
            }
            let finish = stopping || at_limit;
            active_elapsed + if finish {
                audio_chunk_interval - Duration::from_nanos(1)
            } else {
                Duration::ZERO
            }
        } else if paused {
            active_elapsed
        } else {
            active_elapsed.saturating_sub(audio_capture_delay)
        };
        let chunks_due = (audio_elapsed.as_millis() / audio_chunk_interval.as_millis()) as u64;
        while audio_chunks_written < chunks_due {
            audio_mixer.read_recording_chunk(&mut audio_buf, source_audio.as_mut().map(|(d, m)| (d.as_mut_slice(), m.as_mut_slice())));
            let ts_hns = audio_chunks_written as i64 * audio_chunk_duration_hns;
            writer.write_audio_pcm(&audio_buf, source_audio.as_ref().map(|(d, m)| (d.as_slice(), m.as_slice())), ts_hns, audio_chunk_duration_hns)?;
            audio_chunks_written += 1;
        }
        if stopping || at_limit {
            break;
        }
        was_paused = paused;
        if paused {
            audio_mixer.discard_buffered_audio();
            thread::sleep(Duration::from_millis(15));
            continue;
        }

        if active_elapsed >= next_video_at {
            input_tracker.poll();
            let ts_hns = (next_video_at.as_nanos() / 100) as i64;
            let bgra = capturer.capture_bgra_bottom_up()?;
            last_bgra.clear();
            last_bgra.extend_from_slice(bgra);
            let show_clicks = state.highlight_clicks.load(Ordering::Relaxed);
            let show_keys = state.show_keystrokes.load(Ordering::Relaxed);
            let strokes_snapshot = state
                .live_strokes
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
            if show_clicks || show_keys || !strokes_snapshot.is_empty() {
                input_tracker.paint_on_bgra_bottom_up(
                    &mut last_bgra,
                    even_rect,
                    show_clicks,
                    show_keys,
                    &strokes_snapshot,
                );
            }
            if let Some(ref cam) = webcam_capturer {
                if let Some(cam_img) = cam.latest_frame() {
                    paint_webcam_pip_on_bgra_bottom_up(
                        &mut last_bgra,
                        even_rect,
                        &cam_img,
                        video_settings.webcam_corner,
                        video_settings.webcam_width_px,
                    );
                }
            }
            if video_settings.show_cursor {
                paint_cursor_on_bgra_bottom_up(&mut last_bgra, even_rect);
            }
            writer.write_video_frame(&last_bgra, ts_hns, frame_duration_hns)?;
            video_frames_written += 1;
            if first_frame_bgra.is_none() {
                first_frame_bgra = Some(last_bgra.clone());
            }
            next_video_at += frame_interval;
            if matches!(writer, VideoWriter::Native(_)) && next_video_at + frame_interval < active_elapsed {
                next_video_at = active_elapsed;
            }
        }

        thread::sleep(Duration::from_millis(4));
    }

    // Guarantee minimum video and AAC-flush audio samples before Finalize() so 0xC00D4A44 never occurs on short stops.
    if video_frames_written == 0 {
        let bgra = capturer.capture_bgra_bottom_up()?;
        last_bgra.clear();
        last_bgra.extend_from_slice(bgra);
        if first_frame_bgra.is_none() {
            first_frame_bgra = Some(last_bgra.clone());
        }
    }
    while video_frames_written < 2 {
        let ts_hns = (video_frames_written as i64) * frame_duration_hns;
        writer.write_video_frame(&last_bgra, ts_hns, frame_duration_hns)?;
        video_frames_written += 1;
    }
    while audio_chunks_written < 4 {
        audio_buf.fill(0);
        if let Some((desktop, mic)) = &mut source_audio {
            desktop.fill(0);
            mic.fill(0);
        }
        let ts_hns = (audio_chunks_written as i64) * audio_chunk_duration_hns;
        writer.write_audio_pcm(&audio_buf, source_audio.as_ref().map(|(d, m)| (d.as_slice(), m.as_slice())), ts_hns, audio_chunk_duration_hns)?;
        audio_chunks_written += 1;
    }

    log::info!(
        "Finalizing MP4: video_frames={}, audio_chunks={}, path={}",
        video_frames_written,
        audio_chunks_written,
        output_path.display()
    );
    drop(webcam_capturer);
    audio_mixer.stop();
    writer.finalize(&output_path)?;

    let thumb_saved = first_frame_bgra
        .and_then(|bgra| {
            bgra_bottom_up_to_rgba_image(&bgra, even_rect.width, even_rect.height)
        })
        .and_then(|img| generate_thumbnail(&img, &thumbnail_path, 480, 300).ok());

    let duration_secs = active_elapsed.as_secs_f64().max(0.1);
    Ok(CompletedRecording {
        mode: RecordingMode::Video,
        file_path: output_path,
        thumbnail_path: thumb_saved,
        width: even_rect.width,
        height: even_rect.height,
        duration_secs,
    })
}

fn paint_cursor_on_bgra_bottom_up(bgra: &mut [u8], rect: CaptureRect) {
    let Some((cx, cy)) = get_cursor_screen_pos() else {
        return;
    };
    let lx = cx - rect.x;
    let ly = cy - rect.y;
    let w = rect.width as i32;
    let h = rect.height as i32;
    if lx < 0 || ly < 0 || lx >= w || ly >= h {
        return;
    }
    let stride = (rect.width as usize) * 4;
    // Simple high-contrast arrow cursor glyph (white fill + dark outline)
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
        let buf_row = (h - 1 - py) as usize;
        for dx in max_dx.0..=max_dx.1 {
            let px = lx + dx;
            if px < 0 || px >= w {
                continue;
            }
            let off = buf_row * stride + (px as usize) * 4;
            if off + 3 < bgra.len() {
                let is_edge = dx == max_dx.0 || dx == max_dx.1 || dy == 0 || dy == 13;
                if is_edge {
                    bgra[off] = 20;
                    bgra[off + 1] = 20;
                    bgra[off + 2] = 24;
                    bgra[off + 3] = 255;
                } else {
                    bgra[off] = 255;
                    bgra[off + 1] = 255;
                    bgra[off + 2] = 255;
                    bgra[off + 3] = 255;
                }
            }
        }
    }
}

fn bgra_bottom_up_to_rgba_image(
    bgra: &[u8],
    width: u32,
    height: u32,
) -> Option<ImageBuffer<Rgba<u8>, Vec<u8>>> {
    let w = width as usize;
    let h = height as usize;
    let row_bytes = w.checked_mul(4)?;
    if bgra.len() < row_bytes * h {
        return None;
    }
    let mut rgba = vec![0u8; row_bytes * h];
    for y in 0..h {
        let src_row = (h - 1 - y) * row_bytes;
        let dst_row = y * row_bytes;
        for x in 0..w {
            let s = src_row + x * 4;
            let d = dst_row + x * 4;
            rgba[d] = bgra[s + 2];
            rgba[d + 1] = bgra[s + 1];
            rgba[d + 2] = bgra[s];
            rgba[d + 3] = 255;
        }
    }
    ImageBuffer::from_raw(width, height, rgba)
}

/// Helper to create shared recording state from `AppSettings` and `RecordingState`.
pub fn build_video_thread_state(
    shared: &RecordingState,
    audio_cmd_rx: Receiver<AudioControlCmd>,
) -> Arc<VideoThreadState> {
    Arc::new(VideoThreadState {
        stop_flag: Arc::clone(&shared.stop_flag),
        paused_flag: Arc::clone(&shared.paused_flag),
        elapsed_ms: Arc::clone(&shared.elapsed_ms),
        desktop_peak_bits: Arc::clone(&shared.desktop_peak_bits),
        mic_peak_bits: Arc::clone(&shared.mic_peak_bits),
        desktop_raw_peak_bits: Arc::clone(&shared.desktop_raw_peak_bits),
        mic_raw_peak_bits: Arc::clone(&shared.mic_raw_peak_bits),
        desktop_muted: Arc::clone(&shared.desktop_muted),
        mic_muted: Arc::clone(&shared.mic_muted),
        desktop_available: Arc::clone(&shared.desktop_available),
        mic_available: Arc::clone(&shared.mic_available),
        desktop_wave: Arc::clone(&shared.desktop_wave),
        mic_wave: Arc::clone(&shared.mic_wave),
        live_strokes: Arc::clone(&shared.live_strokes),
        highlight_clicks: Arc::clone(&shared.highlight_clicks),
        show_keystrokes: Arc::clone(&shared.show_keystrokes),
        audio_cmd_rx,
    })
}

/// Resolves the configured FFmpeg binary path or checks `ffmpeg` on PATH.
pub fn resolve_ffmpeg_exe(custom_path: &str) -> Option<String> {
    let trimmed = custom_path.trim().trim_matches('"');
    if !trimmed.is_empty() {
        let p = Path::new(trimmed);
        if p.is_file() {
            return Some(trimmed.to_string());
        }
        return None;
    }
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    if Command::new("ffmpeg")
        .arg("-version")
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
    {
        return Some("ffmpeg".to_string());
    }
    None
}

/// Builds FFmpeg CLI arguments for gdigrab desktop recording (`x264`/`x265`/`nvenc`/`amf`/`qsv`/`vp9`/`av1`).
pub fn build_ffmpeg_record_args(
    rect: CaptureRect,
    output_path: &Path,
    settings: &VideoSettings,
) -> Vec<String> {
    let even = rect.clamp_to_even();
    let fps = settings.fps.clamp(5, 60);
    let mut args = vec![
        "-y".to_string(),
        "-f".to_string(),
        "gdigrab".to_string(),
        "-framerate".to_string(),
        fps.to_string(),
        "-draw_mouse".to_string(),
        if settings.show_cursor { "1" } else { "0" }.to_string(),
        "-offset_x".to_string(),
        even.x.to_string(),
        "-offset_y".to_string(),
        even.y.to_string(),
        "-video_size".to_string(),
        format!("{}x{}", even.width, even.height),
        "-i".to_string(),
        "desktop".to_string(),
    ];
    args.extend(ffmpeg_video_output_args(settings));
    args.extend(settings.ffmpeg_custom_args.split_whitespace().map(str::to_string));
    args.push(output_path.to_string_lossy().to_string());
    args
}

fn ffmpeg_video_output_args(settings: &VideoSettings) -> Vec<String> {
    use crate::config::FfmpegVideoCodec::*;
    let codec = settings.ffmpeg_codec;
    let mut args = vec![
        "-c:v".to_string(),
        codec.ffmpeg_name().to_string(),
    ];
    let preset = settings.ffmpeg_preset.trim();
    if !preset.is_empty() && matches!(codec, Libx264 | Libx265) {
        args.push("-preset".to_string());
        args.push(preset.to_string());
    }
    if matches!(codec, Libx264 | Libx265 | Vp9 | Av1) {
        args.push("-crf".to_string());
        let max_crf = if matches!(codec, Vp9 | Av1) { 63 } else { 51 };
        args.push(settings.ffmpeg_crf.min(max_crf).to_string());
        if matches!(codec, Vp9 | Av1) {
            args.extend(["-b:v".to_string(), "0".to_string()]);
        }
    } else {
        args.push("-b:v".to_string());
        args.push(format!("{}k", settings.bitrate_kbps.clamp(300, 50_000)));
    }
    args.push("-pix_fmt".to_string());
    args.push("yuv420p".to_string());
    args
}

enum VideoWriter {
    Native(Mp4SinkWriter),
    Ffmpeg(FfmpegWriter),
}

impl VideoWriter {
    fn write_video_frame(&mut self, bgra: &[u8], timestamp: i64, duration: i64) -> Result<(), String> {
        match self {
            Self::Native(writer) => writer.write_video_frame(bgra, timestamp, duration),
            Self::Ffmpeg(writer) => writer.write_frame(bgra),
        }
    }

    fn write_audio_pcm(&mut self, samples: &[i16], sources: Option<(&[i16], &[i16])>, timestamp: i64, duration: i64) -> Result<(), String> {
        match self {
            Self::Native(writer) => writer.write_audio_pcm(samples, timestamp, duration),
            Self::Ffmpeg(writer) => writer.write_audio(samples, sources),
        }
    }

    fn finalize(self, output: &Path) -> Result<(), String> {
        match self {
            Self::Native(writer) => writer.finalize(),
            Self::Ffmpeg(writer) => writer.finalize(output),
        }
    }
}

struct FfmpegWriter {
    exe: String,
    directory: PathBuf,
    container: VideoContainer,
    encoder: Option<Child>,
    input: Option<ChildStdin>,
    audio: Vec<BufWriter<File>>,
}

const FFMPEG_AUDIO_TRACKS: [&str; 3] = ["Mixed", "Desktop", "Microphone"];

impl FfmpegWriter {
    fn new(exe: String, output: &Path, rect: CaptureRect, settings: &VideoSettings) -> Result<Self, String> {
        use crate::config::FfmpegVideoCodec::{Av1, Vp9};
        if settings.container == VideoContainer::Webm && !matches!(settings.ffmpeg_codec, Av1 | Vp9) {
            return Err("WebM recording requires the VP9 or AV1 FFmpeg encoder".to_string());
        }
        let directory = output.with_file_name(format!(".rustyshare-recording-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&directory).map_err(|err| format!("Failed to create FFmpeg workspace: {err}"))?;
        let mut writer = Self {
            exe,
            directory,
            container: settings.container,
            encoder: None,
            input: None,
            audio: Vec::new(),
        };
        let tracks = if settings.ffmpeg_separate_audio_tracks { 3 } else { 1 };
        for name in &FFMPEG_AUDIO_TRACKS[..tracks] {
            let track = File::create(writer.directory.join(format!("{name}.pcm")))
                .map_err(|err| format!("Failed to open FFmpeg audio track: {err}"))?;
            writer.audio.push(BufWriter::new(track));
        }
        let mut command = writer.command()?;
        command.args(["-f", "rawvideo", "-pixel_format", "bgra", "-video_size"])
            .arg(format!("{}x{}", rect.width, rect.height))
            .arg("-framerate").arg(settings.fps.clamp(5, 60).to_string())
            .args(["-i", "pipe:0", "-vf", "vflip", "-an"])
            .args(ffmpeg_video_output_args(settings));
        if !settings.ffmpeg_custom_args.trim().is_empty() {
            command.raw_arg(settings.ffmpeg_custom_args.trim());
        }
        let mut child = command.arg(writer.directory.join("video.mkv"))
            .stdin(Stdio::piped())
            .spawn().map_err(|err| format!("Failed to start FFmpeg: {err}"))?;
        writer.input = child.stdin.take();
        writer.encoder = Some(child);
        Ok(writer)
    }

    fn command(&self) -> Result<Command, String> {
        let log = File::create(self.directory.join("ffmpeg.log"))
            .map_err(|err| format!("Failed to open FFmpeg log: {err}"))?;
        let mut command = Command::new(&self.exe);
        command.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-n"])
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(log)
            .creation_flags(0x08000000);
        Ok(command)
    }

    fn write_frame(&mut self, bgra: &[u8]) -> Result<(), String> {
        self.input.as_mut().expect("FFmpeg input is open").write_all(bgra)
            .map_err(|err| self.error(&format!("FFmpeg stopped accepting frames: {err}")))
    }

    fn write_audio(&mut self, samples: &[i16], sources: Option<(&[i16], &[i16])>) -> Result<(), String> {
        let (desktop, mic) = sources.unwrap_or((&[], &[]));
        for (track, samples) in self.audio.iter_mut().zip([samples, desktop, mic]) {
            // Windows i16 samples already have the little-endian layout FFmpeg expects.
            let bytes = unsafe { std::slice::from_raw_parts(samples.as_ptr().cast(), std::mem::size_of_val(samples)) };
            track.write_all(bytes).map_err(|err| format!("Failed to save recording audio: {err}"))?;
        }
        Ok(())
    }

    fn finalize(mut self, output: &Path) -> Result<(), String> {
        self.input.take();
        let tracks = &FFMPEG_AUDIO_TRACKS[..self.audio.len()];
        for mut track in self.audio.drain(..) {
            track.flush().map_err(|err| format!("Failed to finalize recording audio: {err}"))?;
        }
        self.wait_for_encoder()?;
        let final_file = self.directory.join(format!("final.{}", self.container.extension()));
        let mut command = self.command()?;
        command.arg("-i").arg(self.directory.join("video.mkv"));
        for name in tracks {
            command.args(["-f", "s16le", "-ar"]).arg(AUDIO_SAMPLE_RATE.to_string())
                .arg("-ac").arg(AUDIO_CHANNELS.to_string())
                .arg("-i").arg(self.directory.join(format!("{name}.pcm")));
        }
        command.args(["-map", "0:v:0", "-c:v", "copy", "-c:a",
                if self.container == VideoContainer::Webm { "libopus" } else { "aac" },
                "-af", "apad", "-shortest"]);
        for (i, name) in tracks.iter().enumerate() {
            command.arg("-map").arg(format!("{}:a:0", i + 1))
                .arg(format!("-metadata:s:a:{i}")).arg(format!("title={name}"))
                .arg(format!("-disposition:a:{i}")).arg(if i == 0 { "default" } else { "0" });
        }
        self.encoder = Some(command.arg(&final_file).spawn()
            .map_err(|err| format!("Failed to start FFmpeg audio mux: {err}"))?);
        self.wait_for_encoder()?;
        if !fs::metadata(&final_file).is_ok_and(|file| file.len() > 0) {
            return Err("FFmpeg produced no recording data".to_string());
        }
        if output.exists() {
            return Err(format!("Recording destination already exists: {}", output.display()));
        }
        fs::rename(final_file, output).map_err(|err| format!("Failed to publish recording: {err}"))
    }

    fn wait_for_encoder(&mut self) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(300);
        loop {
            let status = self.encoder.as_mut().expect("FFmpeg process is running").try_wait()
                .map_err(|err| format!("Failed to wait for FFmpeg: {err}"))?;
            if let Some(status) = status {
                self.encoder.take();
                return if status.success() { Ok(()) } else { Err(self.error(&format!("FFmpeg failed ({status})"))) };
            }
            if Instant::now() >= deadline {
                return Err(self.error("FFmpeg timed out while finalizing the recording"));
            }
            thread::sleep(Duration::from_millis(40));
        }
    }

    fn error(&self, message: &str) -> String {
        let log = fs::read_to_string(self.directory.join("ffmpeg.log")).unwrap_or_default();
        let last_line = log.lines().rev().find(|line| !line.trim().is_empty());
        last_line.map_or_else(|| message.to_string(), |line| format!("{message}: {line}"))
    }
}

impl Drop for FfmpegWriter {
    fn drop(&mut self) {
        self.input.take();
        self.audio.clear();
        if let Some(mut child) = self.encoder.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_dir_all(&self.directory);
    }
}

/// Validates that `AppSettings` output path can be generated for `"mp4"`.
pub fn allocate_mp4_output_path(settings: &AppSettings) -> Result<PathBuf, String> {
    settings.generate_output_path("mp4")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires FFmpeg and ffprobe on PATH or RUSTYSHARE_TEST_FFMPEG"]
    fn ffmpeg_writer_finalizes_video_and_separate_audio_tracks() {
        let configured = std::env::var("RUSTYSHARE_TEST_FFMPEG").unwrap_or_default();
        let exe = resolve_ffmpeg_exe(&configured).expect("FFmpeg executable");
        let probe = Path::new(&exe).with_file_name("ffprobe.exe");
        let output = std::env::temp_dir().join(format!("rustyshare-test-{}.mkv", uuid::Uuid::new_v4()));
        let rect = CaptureRect::new(0, 0, 32, 32);
        let settings = VideoSettings {
            container: VideoContainer::Mkv,
            ffmpeg_separate_audio_tracks: true,
            ffmpeg_custom_args: "-metadata title=\"RustyShare test recording\"".to_string(),
            ..VideoSettings::default()
        };
        let mut writer = FfmpegWriter::new(exe, &output, rect, &settings).expect("start FFmpeg");
        let frame = vec![127; 32 * 32 * 4];
        let audio = vec![0; CHUNK_SAMPLES_20MS];
        for _ in 0..6 {
            writer.write_frame(&frame).expect("write video frame");
            writer.write_audio(&audio, Some((&audio, &audio))).expect("write audio tracks");
        }
        writer.finalize(&output).expect("finalize recording");
        let metadata = Command::new(probe)
            .args(["-v", "error", "-show_streams", "-of", "json"])
            .arg(&output)
            .output().expect("run ffprobe");
        let _ = fs::remove_file(output);
        assert!(metadata.status.success());
        let json: serde_json::Value = serde_json::from_slice(&metadata.stdout).expect("ffprobe JSON");
        let streams = json["streams"].as_array().expect("recording streams");
        assert_eq!(streams.len(), 4);
        assert_eq!(streams[0]["codec_type"], "video");
        for (stream, title) in streams[1..].iter().zip(FFMPEG_AUDIO_TRACKS) {
            assert_eq!(stream["codec_type"], "audio");
            assert_eq!(stream["tags"]["title"], title);
        }
    }
}
