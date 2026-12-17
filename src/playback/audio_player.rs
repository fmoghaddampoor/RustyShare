use crate::audio::{
    ensure_com_initialized, WasapiPlaybackStream, AUDIO_BITS_PER_SAMPLE, AUDIO_CHANNELS,
    AUDIO_SAMPLE_RATE,
};
use crossbeam_channel::{Receiver, Sender};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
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

use super::noise_reduction::NoiseReduction;

const WAVEFORM_BARS: usize = 64;
const CHANNELS: usize = AUDIO_CHANNELS as usize;

enum AudioCmd {
    Play,
    Pause,
    Seek(f64),
    SetMuted(bool),
    Stop,
}

/// Decodes a WAV or M4A audio file into interleaved 48kHz stereo 16-bit PCM samples.
pub fn load_audio_pcm_stereo(path: &Path) -> Result<Vec<i16>, String> {
    let mut samples = Vec::new();
    visit_audio_pcm(path, |packet| samples.extend_from_slice(packet))?;
    Ok(samples)
}

fn visit_audio_pcm(path: &Path, visit: impl FnMut(&[i16])) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("Audio file does not exist: {}", path.display()));
    }
    ensure_com_initialized()?;
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| format!("MFStartup failed: {e}"))?;
    }
    let res = unsafe { decode_audio_via_mf(path, visit) };
    unsafe {
        let _ = MFShutdown();
    }
    res
}

unsafe fn decode_audio_via_mf(path: &Path, mut visit: impl FnMut(&[i16])) -> Result<(), String> {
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

    let mut stereo = Vec::new();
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
            stereo.clear();
            if is_float {
                let src = std::slice::from_raw_parts(ptr as *const f32, (len as usize) / 4);
                for frame in src.chunks(channels) {
                    let l = (frame[0] * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
                    let r = (*frame.get(1).unwrap_or(&frame[0]) * 32767.0)
                        .round()
                        .clamp(-32768.0, 32767.0) as i16;
                    stereo.extend([l, r]);
                }
                visit(&stereo);
            } else {
                let src = std::slice::from_raw_parts(ptr as *const i16, (len as usize) / 2);
                if channels == 2 {
                    visit(src);
                } else {
                    for frame in src.chunks(channels) {
                        stereo.extend([frame[0], *frame.get(1).unwrap_or(&frame[0])]);
                    }
                    visit(&stereo);
                }
            }
        }
        let _ = buf.Unlock();
    }
    Ok(())
}

/// Standalone audio-only replayer with WASAPI playback and precomputed 64-bar waveform peaks.
pub struct AudioPlayer {
    cmd_tx: Sender<AudioCmd>,
    is_playing: Arc<AtomicBool>,
    is_muted: Arc<AtomicBool>,
    current_time_bits: Arc<AtomicU64>,
    volume_bits: Arc<AtomicU64>,
    reduce_noise: Arc<AtomicBool>,
    duration_secs: f64,
    pcm: Arc<Vec<i16>>,
    waveform_peaks: Vec<f32>,
    filtered_waveform: Option<Arc<OnceLock<Vec<f32>>>>,
    join_handle: Option<JoinHandle<()>>,
}

impl AudioPlayer {
    /// Loads a `.wav` or `.m4a` file and starts WASAPI playback.
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::open_with_volume(path, 1.0)
    }

    pub(crate) fn open_with_volume(path: &Path, volume: f32) -> Result<Self, String> {
        let pcm = Arc::new(load_audio_pcm_stereo(path)?);
        let duration_secs = (pcm.len() as f64 / f64::from(AUDIO_SAMPLE_RATE) / CHANNELS as f64).max(0.1);
        let waveform_peaks = waveform_bars(&pcm)
            .map(|samples| f32::from(sample_peak(samples)) / 32768.0)
            .collect();

        let is_playing = Arc::new(AtomicBool::new(true));
        let is_muted = Arc::new(AtomicBool::new(false));
        let current_time_bits = Arc::new(AtomicU64::new(0.0f64.to_bits()));
        let volume_bits = Arc::new(AtomicU64::new(f64::from(volume.clamp(0.0, 1.0)).to_bits()));
        let reduce_noise = Arc::new(AtomicBool::new(false));
        let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded::<AudioCmd>();

        let p_flag = Arc::clone(&is_playing);
        let m_flag = Arc::clone(&is_muted);
        let t_bits = Arc::clone(&current_time_bits);
        let v_bits = Arc::clone(&volume_bits);
        let noise_flag = Arc::clone(&reduce_noise);
        let playback_pcm = Arc::clone(&pcm);

        let handle = thread::Builder::new()
            .name("rustyshare-audio-player".to_string())
            .spawn(move || {
                audio_player_thread(&playback_pcm, cmd_rx, p_flag, m_flag, t_bits, v_bits, noise_flag);
            })
            .map_err(|e| format!("Failed to spawn audio player thread: {e}"))?;

        Ok(Self {
            cmd_tx,
            is_playing,
            is_muted,
            current_time_bits,
            volume_bits,
            reduce_noise,
            duration_secs,
            pcm,
            waveform_peaks,
            filtered_waveform: None,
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
        if self.noise_reduction() {
            if let Some(peaks) = self.filtered_waveform.as_ref().and_then(|waveform| waveform.get()) {
                return peaks;
            }
        }
        &self.waveform_peaks
    }

    pub(crate) fn waveform_pending(&self) -> bool {
        self.noise_reduction()
            && self.filtered_waveform.as_ref().is_some_and(|waveform| waveform.get().is_none())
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
        self.volume_bits.store(f64::from(vol.clamp(0.0, 1.0)).to_bits(), Ordering::Relaxed);
    }

    /// Returns whether playback applies rumble and low-level noise reduction.
    pub fn noise_reduction(&self) -> bool {
        self.reduce_noise.load(Ordering::Relaxed)
    }

    /// Enables or bypasses noise reduction for subsequent playback samples.
    pub fn set_noise_reduction(&mut self, enabled: bool) {
        if enabled && self.filtered_waveform.is_none() {
            let waveform = Arc::new(OnceLock::new());
            let output = Arc::downgrade(&waveform);
            let pcm = Arc::clone(&self.pcm);
            match thread::Builder::new().name("rustyshare-audio-waveform".to_string()).spawn(move || {
                if let Some(peaks) = filtered_waveform_bars(&pcm, || output.strong_count() != 0) {
                    if let Some(output) = output.upgrade() {
                        let _ = output.set(peaks);
                    }
                }
            }) {
                Ok(_) => self.filtered_waveform = Some(waveform),
                Err(error) => log::warn!("Could not start filtered waveform analysis: {error}"),
            }
        }
        self.reduce_noise.store(enabled, Ordering::Relaxed);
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
    pcm: &[i16],
    cmd_rx: Receiver<AudioCmd>,
    is_playing: Arc<AtomicBool>,
    is_muted: Arc<AtomicBool>,
    current_time_bits: Arc<AtomicU64>,
    volume_bits: Arc<AtomicU64>,
    reduce_noise: Arc<AtomicBool>,
) {
    let stream = WasapiPlaybackStream::open_default().ok();
    let total_samples = pcm.len();
    let mut cursor: usize = 0;
    let mut playing = true;
    let mut muted = false;
    let chunk_size = crate::audio::CHUNK_SAMPLES_20MS;
    let mut filtered = Vec::with_capacity(chunk_size);
    let mut noise_filter = None;

    loop {
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                AudioCmd::Play => {
                    playing = true;
                    if cursor >= total_samples {
                        cursor = 0;
                        noise_filter = None;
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
                    cursor = (frame * CHANNELS).min(total_samples);
                    noise_filter = None;
                    current_time_bits.store(secs.to_bits(), Ordering::Relaxed);
                    if let Some(ref s) = stream {
                        s.flush();
                    }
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
            if stream.as_ref().is_some_and(|stream| stream.queued_frames() > 0) {
                thread::sleep(Duration::from_millis(4));
                continue;
            }
            playing = false;
            is_playing.store(false, Ordering::Relaxed);
            continue;
        }

        let end = (cursor + chunk_size).min(total_samples);
        if let Some(ref s) = stream {
            let volume = f64::from_bits(volume_bits.load(Ordering::Relaxed)) as f32;
            let eff_vol = if muted { 0.0 } else { volume };
            let samples = &pcm[cursor..end];
            let samples = if reduce_noise.load(Ordering::Relaxed) {
                noise_filter.get_or_insert_with(NoiseReduction::new).process(samples, &mut filtered);
                &filtered
            } else {
                noise_filter = None;
                samples
            };
            let _ = s.write_pcm(samples, eff_vol);
        } else {
            thread::sleep(Duration::from_millis(20));
        }
        cursor = end;
        let secs = cursor as f64 / f64::from(AUDIO_SAMPLE_RATE) / CHANNELS as f64;
        current_time_bits.store(secs.to_bits(), Ordering::Relaxed);
    }
}

fn waveform_bars(pcm: &[i16]) -> impl Iterator<Item = &[i16]> {
    let frames = pcm.len() / CHANNELS;
    (0..WAVEFORM_BARS).map(move |index| {
        let start = (index * frames / WAVEFORM_BARS) * CHANNELS;
        let end = ((index + 1) * frames / WAVEFORM_BARS) * CHANNELS;
        &pcm[start..end]
    })
}

fn sample_peak(samples: &[i16]) -> u16 {
    samples.iter().map(|sample| sample.unsigned_abs()).max().unwrap_or(0)
}

fn filtered_waveform_bars(pcm: &[i16], mut keep_running: impl FnMut() -> bool) -> Option<Vec<f32>> {
    let chunk_size = crate::audio::CHUNK_SAMPLES_20MS;
    let mut filtered = Vec::with_capacity(chunk_size);
    let mut filter = NoiseReduction::new();
    waveform_bars(pcm).map(|bar| {
        let mut peak = 0;
        for chunk in bar.chunks(chunk_size) {
            if !keep_running() { return None; }
            filter.process(chunk, &mut filtered);
            peak = peak.max(sample_peak(&filtered));
        }
        Some(f32::from(peak) / 32768.0)
    }).collect()
}

/// Extracts a compact waveform from a file without buffering the entire recording.
pub(crate) fn audio_waveform_summary(path: &Path) -> Result<Vec<f32>, String> {
    const BARS: usize = 32;
    const BUCKETS: usize = BARS * 8;
    let mut peaks = Vec::<u16>::with_capacity(BUCKETS);
    let mut width = AUDIO_SAMPLE_RATE as usize / 100 * AUDIO_CHANNELS as usize;
    let mut used = 0;
    let mut peak = 0;
    visit_audio_pcm(path, |mut packet| {
        while !packet.is_empty() {
            let take = (width - used).min(packet.len());
            let (samples, rest) = packet.split_at(take);
            peak = peak.max(sample_peak(samples));
            used += take;
            packet = rest;
            if used == width {
                peaks.push(peak);
                peak = 0;
                used = 0;
                if peaks.len() == BUCKETS {
                    // Merge adjacent buckets to cover a longer timeline in the same space.
                    for i in 0..BUCKETS / 2 {
                        peaks[i] = peaks[2 * i].max(peaks[2 * i + 1]);
                    }
                    peaks.truncate(BUCKETS / 2);
                    width *= 2;
                }
            }
        }
    })?;
    if used != 0 {
        peaks.push(peak);
    }
    let bars = peaks.len().min(BARS);
    Ok((0..bars)
        .map(|i| {
            let range = i * peaks.len() / bars..(i + 1) * peaks.len() / bars;
            let peak = peaks[range].iter().copied().max().unwrap_or(0);
            f32::from(peak) / 32768.0
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn wait_for(mut condition: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(4);
        while !condition() {
            assert!(Instant::now() < deadline, "audio player state did not update");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn waveform_summary_includes_the_end_after_merging_buckets() {
        let path = std::env::temp_dir().join(format!("rustyshare-waveform-{}.wav", uuid::Uuid::new_v4()));
        let samples_per_second = AUDIO_SAMPLE_RATE as usize * AUDIO_CHANNELS as usize;
        let mut pcm = vec![0; samples_per_second * 6];
        pcm[samples_per_second * 5..].fill(i16::MIN);
        crate::recording::audio_only::write_pcm_i16_wav(&path, &pcm, AUDIO_SAMPLE_RATE, AUDIO_CHANNELS).unwrap();
        let result = audio_waveform_summary(&path);
        let _ = std::fs::remove_file(path);
        let peaks = result.unwrap();
        assert_eq!(peaks.len(), 32);
        assert_eq!(peaks.first(), Some(&0.0));
        assert_eq!(peaks.last(), Some(&1.0));
    }

    #[test]
    fn noise_toggle_changes_waveform_and_seeking_preserves_playback_mode() {
        let path = std::env::temp_dir().join(format!("rustyshare-audio-seek-{}.wav", uuid::Uuid::new_v4()));
        let pcm: Vec<_> = (0..AUDIO_SAMPLE_RATE * 6).flat_map(|frame| {
            let phase = std::f32::consts::TAU * 1000.0 * frame as f32 / AUDIO_SAMPLE_RATE as f32;
            [(phase.sin() * 180.0) as i16; CHANNELS]
        }).collect();
        crate::recording::audio_only::write_pcm_i16_wav(&path, &pcm, AUDIO_SAMPLE_RATE, AUDIO_CHANNELS).unwrap();
        let player = AudioPlayer::open_with_volume(&path, 0.0);
        let _ = std::fs::remove_file(path);
        let mut player = player.unwrap();
        let original = player.waveform_peaks().to_vec();
        player.toggle_play();
        wait_for(|| !player.is_playing());
        player.set_noise_reduction(true);
        wait_for(|| !player.waveform_pending());
        assert!(player.waveform_peaks().iter().zip(&original).all(|(filtered, raw)| filtered < &(raw * 0.30)));
        player.set_noise_reduction(false);
        assert_eq!(player.waveform_peaks(), original);

        player.seek(3.0);
        wait_for(|| player.current_time_secs() == 3.0);
        assert!(!player.is_playing());
        player.toggle_play();
        wait_for(|| player.is_playing() && player.current_time_secs() > 3.0);
        player.seek(1.0);
        wait_for(|| (1.0..2.0).contains(&player.current_time_secs()));
        assert!(player.is_playing());
    }
}
