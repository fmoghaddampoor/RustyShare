use crate::audio::{
    ensure_com_initialized, AudioCaptureMixer, AudioControlCmd, AUDIO_BITS_PER_SAMPLE,
    AUDIO_CHANNELS, AUDIO_SAMPLE_RATE, CHUNK_SAMPLES_20MS,
};
use crate::config::{AudioOnlyFormat, VideoSettings};
use crate::recording::{CompletedRecording, RecordingMode, RecordingState};
use crossbeam_channel::Receiver;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFMediaBuffer, IMFMediaType, IMFSample, IMFSinkWriter, MFAudioFormat_AAC,
    MFAudioFormat_PCM, MFCreateAttributes, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
    MFCreateSinkWriterFromURL, MFMediaType_Audio, MFShutdown, MFStartup,
    MFTranscodeContainerType_MPEG4, MFSTARTUP_FULL, MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
    MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS,
    MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, MF_TRANSCODE_CONTAINERTYPE, MF_VERSION,
};

/// Shared runtime handles for the background audio-only recording loop.
pub struct AudioOnlyThreadState {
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
    pub audio_cmd_rx: Receiver<AudioControlCmd>,
}

/// Builds an `AudioOnlyThreadState` sharing atomics/waveforms with `RecordingState`.
pub fn build_audio_thread_state(
    shared: &RecordingState,
    audio_cmd_rx: Receiver<AudioControlCmd>,
) -> Arc<AudioOnlyThreadState> {
    Arc::new(AudioOnlyThreadState {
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
        audio_cmd_rx,
    })
}

/// Spawns a background audio-only recording thread capturing desktop + microphone WASAPI audio.
pub fn run_audio_only_recording_thread(
    output_path: PathBuf,
    video_settings: VideoSettings,
    max_duration_secs: Option<f64>,
    state: Arc<AudioOnlyThreadState>,
) -> JoinHandle<Result<CompletedRecording, String>> {
    thread::Builder::new()
        .name("rustyshare-audio-rec".to_string())
        .spawn(move || record_audio_only_loop(output_path, video_settings, max_duration_secs, state))
        .expect("Failed to spawn audio recording thread")
}

/// Writes interleaved 16-bit PCM samples as a valid RIFF WAV file.
pub fn write_pcm_i16_wav(
    output_path: &Path,
    samples: &[i16],
    sample_rate: u32,
    channels: u16,
) -> Result<(), String> {
    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("Failed to create audio output directory: {err}"))?;
    }
    let ch = channels.max(1);
    let data_bytes = (samples.len() * std::mem::size_of::<i16>()) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = sample_rate * (ch as u32) * 2;
    let block_align = ch * 2;

    let file = File::create(output_path)
        .map_err(|err| format!("Failed to create WAV {}: {err}", output_path.display()))?;
    let mut w = BufWriter::new(file);
    let write_err = |res: std::io::Result<()>| res.map_err(|e| format!("WAV write error: {e}"));
    write_err(w.write_all(b"RIFF"))?;
    write_err(w.write_all(&riff_size.to_le_bytes()))?;
    write_err(w.write_all(b"WAVE"))?;
    write_err(w.write_all(b"fmt "))?;
    write_err(w.write_all(&16u32.to_le_bytes()))?;
    write_err(w.write_all(&1u16.to_le_bytes()))?; // PCM
    write_err(w.write_all(&ch.to_le_bytes()))?;
    write_err(w.write_all(&sample_rate.to_le_bytes()))?;
    write_err(w.write_all(&byte_rate.to_le_bytes()))?;
    write_err(w.write_all(&block_align.to_le_bytes()))?;
    write_err(w.write_all(&16u16.to_le_bytes()))?;
    write_err(w.write_all(b"data"))?;
    write_err(w.write_all(&data_bytes.to_le_bytes()))?;
    for &sample in samples {
        write_err(w.write_all(&sample.to_le_bytes()))?;
    }
    write_err(w.flush())?;
    Ok(())
}

/// Encodes interleaved 48kHz stereo 16-bit PCM samples as an AAC audio-only `.m4a` file.
pub fn write_pcm_i16_m4a(output_path: &Path, samples: &[i16]) -> Result<(), String> {
    ensure_com_initialized()?;
    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("Failed to create M4A output directory: {err}"))?;
    }
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_FULL)
            .map_err(|err| format!("MFStartup failed: {err}"))?;
    }
    let res = unsafe { write_m4a_inner(output_path, samples) };
    unsafe {
        let _ = MFShutdown();
    }
    res
}

unsafe fn write_m4a_inner(output_path: &Path, samples: &[i16]) -> Result<(), String> {
    let mut attrs: Option<IMFAttributes> = None;
    MFCreateAttributes(&mut attrs, 2).map_err(|e| format!("MFCreateAttributes failed: {e}"))?;
    let attrs = attrs.ok_or_else(|| "MFCreateAttributes returned None".to_string())?;
    let _ = attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 0);
    let _ = attrs.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4);

    let wide = HSTRING::from(output_path.as_os_str());
    let writer: IMFSinkWriter = MFCreateSinkWriterFromURL(&wide, None, Some(&attrs))
        .map_err(|e| format!("MFCreateSinkWriterFromURL(M4A) failed: {e}"))?;

    let aac: IMFMediaType = MFCreateMediaType().map_err(|e| format!("MFCreateMediaType: {e}"))?;
    let _ = aac.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio);
    let _ = aac.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_AAC);
    let _ = aac.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, AUDIO_BITS_PER_SAMPLE as u32);
    let _ = aac.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_SAMPLE_RATE);
    let _ = aac.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS as u32);
    let _ = aac.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 24_000);
    let stream_idx = writer
        .AddStream(&aac)
        .map_err(|e| format!("AddStream(AAC) failed: {e}"))?;

    let block_align = (AUDIO_CHANNELS * (AUDIO_BITS_PER_SAMPLE / 8)) as u32;
    let pcm: IMFMediaType = MFCreateMediaType().map_err(|e| format!("MFCreateMediaType: {e}"))?;
    let _ = pcm.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio);
    let _ = pcm.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM);
    let _ = pcm.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, AUDIO_BITS_PER_SAMPLE as u32);
    let _ = pcm.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_SAMPLE_RATE);
    let _ = pcm.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS as u32);
    let _ = pcm.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, block_align);
    let _ = pcm.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, AUDIO_SAMPLE_RATE * block_align);
    writer
        .SetInputMediaType(stream_idx, &pcm, None)
        .map_err(|e| format!("SetInputMediaType(PCM) failed: {e}"))?;

    writer
        .BeginWriting()
        .map_err(|e| format!("BeginWriting(M4A) failed: {e}"))?;

    let dur_hns: i64 = 200_000; // 20ms
    let mut padded = samples.to_vec();
    let min_samples = CHUNK_SAMPLES_20MS * 4;
    if padded.len() < min_samples {
        padded.resize(min_samples, 0);
    }
    let mut ts_hns: i64 = 0;
    for chunk in padded.chunks(CHUNK_SAMPLES_20MS) {
        let mut exact = chunk.to_vec();
        if exact.len() < CHUNK_SAMPLES_20MS {
            exact.resize(CHUNK_SAMPLES_20MS, 0);
        }
        let byte_len = exact.len() * std::mem::size_of::<i16>();
        let bytes = std::slice::from_raw_parts(exact.as_ptr() as *const u8, byte_len);
        let buf: IMFMediaBuffer =
            MFCreateMemoryBuffer(byte_len as u32).map_err(|e| format!("MFCreateMemoryBuffer: {e}"))?;
        let mut ptr: *mut u8 = std::ptr::null_mut();
        buf.Lock(&mut ptr, None, None).map_err(|e| format!("Lock: {e}"))?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, byte_len);
        let _ = buf.Unlock();
        let _ = buf.SetCurrentLength(byte_len as u32);
        let sample: IMFSample = MFCreateSample().map_err(|e| format!("MFCreateSample: {e}"))?;
        let _ = sample.AddBuffer(&buf);
        let _ = sample.SetSampleTime(ts_hns);
        let _ = sample.SetSampleDuration(dur_hns);
        writer
            .WriteSample(stream_idx, &sample)
            .map_err(|e| format!("WriteSample(M4A): {e}"))?;
        ts_hns += dur_hns;
    }
    writer
        .Finalize()
        .map_err(|e| format!("Finalize(M4A) failed: {e}"))?;
    Ok(())
}

fn record_audio_only_loop(
    output_path: PathBuf,
    video_settings: VideoSettings,
    max_duration_secs: Option<f64>,
    state: Arc<AudioOnlyThreadState>,
) -> Result<CompletedRecording, String> {
    let mut mixer = AudioCaptureMixer::start_monitored(
        video_settings.desktop_audio_device.as_deref(),
        video_settings.desktop_volume,
        video_settings.microphone_device.as_deref(),
        video_settings.microphone_volume,
        Arc::clone(&state.desktop_muted),
        Arc::clone(&state.mic_muted),
    );
    state
        .desktop_available
        .store(mixer.has_desktop(), Ordering::Relaxed);
    state
        .mic_available
        .store(mixer.has_microphone(), Ordering::Relaxed);

    let mut chunk_buf = vec![0i16; CHUNK_SAMPLES_20MS];
    let mut all_samples: Vec<i16> = Vec::with_capacity(AUDIO_SAMPLE_RATE as usize * 2 * 10);
    let chunk_interval = Duration::from_millis(20);
    let mut active_elapsed = Duration::ZERO;
    let mut next_chunk_at = Duration::ZERO;
    let mut last_tick = Instant::now();

    while !state.stop_flag.load(Ordering::Relaxed) {
        while let Ok(cmd) = state.audio_cmd_rx.try_recv() {
            mixer.apply_command(cmd);
            state
                .desktop_available
                .store(mixer.has_desktop(), Ordering::Relaxed);
            state
                .mic_available
                .store(mixer.has_microphone(), Ordering::Relaxed);
        }

        let now = Instant::now();
        let delta = now.saturating_duration_since(last_tick);
        last_tick = now;

        state
            .desktop_peak_bits
            .store(mixer.desktop_peak().to_bits(), Ordering::Relaxed);
        state
            .mic_peak_bits
            .store(mixer.mic_peak().to_bits(), Ordering::Relaxed);
        state
            .desktop_raw_peak_bits
            .store(mixer.desktop_raw_peak().to_bits(), Ordering::Relaxed);
        state
            .mic_raw_peak_bits
            .store(mixer.mic_raw_peak().to_bits(), Ordering::Relaxed);
        if let Ok(mut dw) = state.desktop_wave.lock() {
            *dw = mixer.desktop_waveform();
        }
        if let Ok(mut mw) = state.mic_wave.lock() {
            *mw = mixer.mic_waveform();
        }

        if state.paused_flag.load(Ordering::Relaxed) {
            mixer.read_mixed_chunk(&mut chunk_buf);
            thread::sleep(Duration::from_millis(15));
            continue;
        }

        active_elapsed += delta;
        state
            .elapsed_ms
            .store(active_elapsed.as_millis() as u64, Ordering::Relaxed);

        if let Some(limit) = max_duration_secs {
            if active_elapsed.as_secs_f64() >= limit {
                break;
            }
        }

        let mut chunks_this_tick = 0u32;
        while next_chunk_at <= active_elapsed && chunks_this_tick < 4 {
            mixer.read_mixed_chunk(&mut chunk_buf);
            all_samples.extend_from_slice(&chunk_buf);
            next_chunk_at += chunk_interval;
            chunks_this_tick += 1;
        }
        if next_chunk_at + chunk_interval * 4 < active_elapsed {
            next_chunk_at = active_elapsed;
        }
        thread::sleep(Duration::from_millis(5));
    }

    mixer.stop();
    if all_samples.is_empty() {
        all_samples.resize(CHUNK_SAMPLES_20MS * 4, 0);
    }

    match video_settings.audio_only_format {
        AudioOnlyFormat::Wav => {
            write_pcm_i16_wav(&output_path, &all_samples, AUDIO_SAMPLE_RATE, AUDIO_CHANNELS)?;
        }
        AudioOnlyFormat::M4a => {
            write_pcm_i16_m4a(&output_path, &all_samples)?;
        }
    }

    let duration_secs = (all_samples.len() as f64)
        / ((AUDIO_SAMPLE_RATE as f64) * (AUDIO_CHANNELS as f64));
    Ok(CompletedRecording {
        mode: RecordingMode::Audio,
        file_path: output_path,
        thumbnail_path: None,
        width: 0,
        height: 0,
        duration_secs: duration_secs.max(0.1),
    })
}