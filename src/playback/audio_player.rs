use crate::audio::{
    ensure_com_initialized, WasapiPlaybackStream, AUDIO_BITS_PER_SAMPLE, AUDIO_CHANNELS,
    AUDIO_SAMPLE_RATE,
};
use crossbeam_channel::{Receiver, Sender};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows::core::HSTRING;
use windows::Win32::Media::MediaFoundation::{
    IMFMediaBuffer, IMFSample, IMFSourceReader, MFAudioFormat_Float, MFAudioFormat_PCM,
    MFCreateMediaType, MFCreateSourceReaderFromURL, MFMediaType_Audio, MFShutdown, MFStartup,
    MFSTARTUP_FULL, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_NUM_CHANNELS,
    MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READER_FIRST_AUDIO_STREAM, MF_VERSION,
};

enum AudioCmd {
    Play,
    Pause,
    Seek(f64),
    SetVolume(f32),
    SetMuted(bool),
    Stop,
}

/// Decodes a WAV or M4A audio file into interleaved 48kHz stereo 16-bit PCM samples.
pub fn load_audio_pcm_stereo(path: &Path) -> Result<Vec<i16>, String> {
    if !path.exists() {
        return Err(format!("Audio file does not exist: {}", path.display()));
    }
    ensure_com_initialized()?;
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| format!("MFStartup failed: {e}"))?;
    }
    let res = unsafe { decode_audio_via_mf(path) };
    unsafe {
        let _ = MFShutdown();
    }
    res
}

unsafe fn decode_audio_via_mf(path: &Path) -> Result<Vec<i16>, String> {
    let wide = HSTRING::from(path.as_os_str());
    let reader: IMFSourceReader = MFCreateSourceReaderFromURL(&wide, None)
        .map_err(|e| format!("Failed to open audio file: {e}"))?;
    let a_idx = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

    let pcm = MFCreateMediaType().map_err(|e| format!("MFCreateMediaType: {e}"))?;
    let _ = pcm.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio);
    let _ = pcm.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM);
    let _ = pcm.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, AUDIO_BITS_PER_SAMPLE as u32);
    let _ = pcm.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_SAMPLE_RATE);
    let _ = pcm.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS as u32);
    reader
        .SetCurrentMediaType(a_idx, None, &pcm)
        .map_err(|e| format!("SetCurrentMediaType(PCM) failed: {e}"))?;

    let cur = reader
        .GetCurrentMediaType(a_idx)
        .map_err(|e| format!("GetCurrentMediaType failed: {e}"))?;
    let channels = cur.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(2).max(1) as usize;
    let is_float = cur
        .GetGUID(&MF_MT_SUBTYPE)
        .is_ok_and(|g| g == MFAudioFormat_Float);

    let mut samples = Vec::new();
    loop {
        let mut flags = 0u32;
        let mut sample_opt: Option<IMFSample> = None;
        reader
            .ReadSample(a_idx, 0, None, Some(&mut flags), None, Some(&mut sample_opt))
            .map_err(|e| format!("Audio ReadSample failed: {e}"))?;
        if (flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32)) != 0 {
            break;
        }
        let Some(sample) = sample_opt else {
            continue;
        };
        let buf: IMFMediaBuffer = sample
            .ConvertToContiguousBuffer()
            .map_err(|e| format!("ConvertToContiguousBuffer: {e}"))?;
        let mut ptr: *mut u8 = std::ptr::null_mut();
        let mut len: u32 = 0;
        buf.Lock(&mut ptr, None, Some(&mut len))
            .map_err(|e| format!("Lock: {e}"))?;
        if len > 0 && !ptr.is_null() {
            if is_float {
                let src = std::slice::from_raw_parts(ptr as *const f32, (len as usize) / 4);
                for frame in src.chunks(channels) {
                    let l = (frame[0] * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
                    let r = (*frame.get(1).unwrap_or(&frame[0]) * 32767.0)
                        .round()
                        .clamp(-32768.0, 32767.0) as i16;
                    samples.push(l);
                    samples.push(r);
                }
            } else {
                let src = std::slice::from_raw_parts(ptr as *const i16, (len as usize) / 2);
                if channels == 2 {
                    samples.extend_from_slice(src);
                } else {
                    for frame in src.chunks(channels) {
                        samples.push(frame[0]);
                        samples.push(*frame.get(1).unwrap_or(&frame[0]));
                    }
                }
            }
        }
        let _ = buf.Unlock();
    }
    Ok(samples)
}

/// Standalone audio-only replayer with WASAPI playback and precomputed 64-bar waveform peaks.
pub struct AudioPlayer {
    cmd_tx: Sender<AudioCmd>,
    is_playing: Arc<AtomicBool>,
    is_muted: Arc<AtomicBool>,
    current_time_bits: Arc<AtomicU64>,
    volume_bits: Arc<AtomicU64>,
    duration_secs: f64,
    waveform_peaks: Vec<f32>,
    join_handle: Option<JoinHandle<()>>,
}

impl AudioPlayer {
    /// Loads a `.wav` or `.m4a` file and starts WASAPI playback.
    pub fn open(path: &Path) -> Result<Self, String> {
        let pcm = load_audio_pcm_stereo(path)?;
        let duration_secs = ((pcm.len() as f64) / ((AUDIO_SAMPLE_RATE as f64) * 2.0)).max(0.1);
        let waveform_peaks = compute_waveform_bars(&pcm, 64);

        let is_playing = Arc::new(AtomicBool::new(true));
        let is_muted = Arc::new(AtomicBool::new(false));
        let current_time_bits = Arc::new(AtomicU64::new(0.0f64.to_bits()));
        let volume_bits = Arc::new(AtomicU64::new(1.0f64.to_bits()));
        let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded::<AudioCmd>();

        let p_flag = Arc::clone(&is_playing);
        let m_flag = Arc::clone(&is_muted);
        let t_bits = Arc::clone(&current_time_bits);
        let v_bits = Arc::clone(&volume_bits);

        let handle = thread::Builder::new()
            .name("rustyshare-audio-player".to_string())
            .spawn(move || {
                audio_player_thread(pcm, cmd_rx, p_flag, m_flag, t_bits, v_bits);
            })
            .map_err(|e| format!("Failed to spawn audio player thread: {e}"))?;

        Ok(Self {
            cmd_tx,
            is_playing,
            is_muted,
            current_time_bits,
            volume_bits,
            duration_secs,
            waveform_peaks,
            join_handle: Some(handle),
        })
    }

    pub fn is_playing(&self) -> bool {
        self.is_playing.load(Ordering::Relaxed)
    }

    pub fn is_muted(&self) -> bool {
        self.is_muted.load(Ordering::Relaxed)
    }

    pub fn current_time_secs(&self) -> f64 {
        f64::from_bits(self.current_time_bits.load(Ordering::Relaxed))
    }

    pub fn duration_secs(&self) -> f64 {
        self.duration_secs
    }

    pub fn volume(&self) -> f32 {
        f64::from_bits(self.volume_bits.load(Ordering::Relaxed)) as f32
    }

    pub fn waveform_peaks(&self) -> &[f32] {
        &self.waveform_peaks
    }

    pub fn toggle_play(&self) {
        if self.is_playing() {
            let _ = self.cmd_tx.send(AudioCmd::Pause);
        } else {
            let _ = self.cmd_tx.send(AudioCmd::Play);
        }
    }

    pub fn restart(&self) {
        let _ = self.cmd_tx.send(AudioCmd::Seek(0.0));
        let _ = self.cmd_tx.send(AudioCmd::Play);
    }

    pub fn seek(&self, secs: f64) {
        let _ = self.cmd_tx.send(AudioCmd::Seek(secs.clamp(0.0, self.duration_secs)));
    }

    pub fn set_volume(&self, vol: f32) {
        let _ = self.cmd_tx.send(AudioCmd::SetVolume(vol));
    }

    pub fn set_muted(&self, muted: bool) {
        let _ = self.cmd_tx.send(AudioCmd::SetMuted(muted));
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(AudioCmd::Stop);
        if let Some(h) = self.join_handle.take() {
            let _ = h.join();
        }
    }
}

fn audio_player_thread(
    pcm: Vec<i16>,
    cmd_rx: Receiver<AudioCmd>,
    is_playing: Arc<AtomicBool>,
    is_muted: Arc<AtomicBool>,
    current_time_bits: Arc<AtomicU64>,
    volume_bits: Arc<AtomicU64>,
) {
    let stream = WasapiPlaybackStream::open_default().ok();
    let total_samples = pcm.len();
    let mut cursor: usize = 0;
    let mut playing = true;
    let mut muted = false;
    let mut volume = 1.0f32;
    let chunk_size = crate::audio::CHUNK_SAMPLES_20MS;

    loop {
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                AudioCmd::Play => {
                    playing = true;
                    if cursor >= total_samples {
                        cursor = 0;
                    }
                    is_playing.store(true, Ordering::Relaxed);
                }
                AudioCmd::Pause => {
                    playing = false;
                    is_playing.store(false, Ordering::Relaxed);
                    if let Some(ref s) = stream {
                        s.flush();
                    }
                }
                AudioCmd::Seek(secs) => {
                    let frame = (secs * (AUDIO_SAMPLE_RATE as f64)).round() as usize;
                    cursor = (frame * 2).min(total_samples);
                    current_time_bits.store(secs.to_bits(), Ordering::Relaxed);
                    if let Some(ref s) = stream {
                        s.flush();
                    }
                }
                AudioCmd::SetVolume(v) => {
                    volume = v.clamp(0.0, 1.0);
                    volume_bits.store((volume as f64).to_bits(), Ordering::Relaxed);
                }
                AudioCmd::SetMuted(m) => {
                    muted = m;
                    is_muted.store(m, Ordering::Relaxed);
                }
                AudioCmd::Stop => return,
            }
        }

        if !playing {
            thread::sleep(Duration::from_millis(15));
            continue;
        }

        if cursor >= total_samples {
            playing = false;
            is_playing.store(false, Ordering::Relaxed);
            if let Some(ref s) = stream {
                s.flush();
            }
            continue;
        }

        let end = (cursor + chunk_size).min(total_samples);
        if let Some(ref s) = stream {
            let eff_vol = if muted { 0.0 } else { volume };
            let _ = s.write_pcm(&pcm[cursor..end], eff_vol);
        } else {
            thread::sleep(Duration::from_millis(20));
        }
        cursor = end;
        let secs = (cursor as f64) / ((AUDIO_SAMPLE_RATE as f64) * 2.0);
        current_time_bits.store(secs.to_bits(), Ordering::Relaxed);
    }
}

fn compute_waveform_bars(pcm: &[i16], bars: usize) -> Vec<f32> {
    if pcm.is_empty() || bars == 0 {
        return vec![0.1; bars];
    }
    let step = (pcm.len() / bars).max(1);
    let mut out = Vec::with_capacity(bars);
    for b in 0..bars {
        let start = b * step;
        let end = ((b + 1) * step).min(pcm.len());
        if start >= pcm.len() {
            out.push(0.05);
            continue;
        }
        let max_amp = pcm[start..end]
            .iter()
            .map(|&s| (s as i32).abs())
            .max()
            .unwrap_or(0) as f32;
        out.push((max_amp / 32767.0).clamp(0.05, 1.0));
    }
    out
}