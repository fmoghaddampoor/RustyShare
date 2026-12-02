use std::sync::OnceLock;

const SND_ASYNC: u32 = 0x0001;
const SND_NODEFAULT: u32 = 0x0002;
const SND_MEMORY: u32 = 0x0004;

#[link(name = "winmm")]
extern "system" {
    fn PlaySoundW(pszSound: *const u8, hmod: isize, fdwSound: u32) -> i32;
}

static SHUTTER_WAV: OnceLock<Vec<u8>> = OnceLock::new();
static START_WAV: OnceLock<Vec<u8>> = OnceLock::new();
static STOP_WAV: OnceLock<Vec<u8>> = OnceLock::new();

fn encode_mono_pcm_wav(samples: &[i16], sample_rate: u32) -> Vec<u8> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36u32 + data_bytes;
    let byte_rate = sample_rate * 2;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // Mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes()); // Block align
    out.extend_from_slice(&16u16.to_le_bytes()); // Bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// Builds a crisp 65 ms synthesized shutter click WAV buffer in memory.
pub fn build_shutter_wav() -> Vec<u8> {
    let sr = 44_100u32;
    let total = (sr * 65 / 1000) as usize;
    let mut samples = Vec::with_capacity(total);
    for i in 0..total {
        let t = i as f32 / sr as f32;
        let env1 = (-t * 140.0).exp();
        let env2 = if t > 0.024 {
            (-(t - 0.024) * 160.0).exp() * 0.75
        } else {
            0.0
        };
        let tone1 = (t * 1650.0 * std::f32::consts::TAU).sin() * env1;
        let tone2 = (t * 1120.0 * std::f32::consts::TAU).sin() * env2;
        let sample = ((tone1 + tone2) * 0.35 * 32767.0).clamp(-32767.0, 32767.0) as i16;
        samples.push(sample);
    }
    encode_mono_pcm_wav(&samples, sr)
}

/// Builds a gentle ascending two-note WAV buffer for recording start.
pub fn build_record_start_wav() -> Vec<u8> {
    let sr = 44_100u32;
    let total = (sr * 150 / 1000) as usize;
    let mut samples = Vec::with_capacity(total);
    for i in 0..total {
        let t = i as f32 / sr as f32;
        let (freq, local_t) = if t < 0.075 {
            (660.0f32, t)
        } else {
            (880.0f32, t - 0.075)
        };
        let env = (-local_t * 28.0).exp() * (local_t * 180.0).min(1.0);
        let v = (local_t * freq * std::f32::consts::TAU).sin() * env;
        samples.push((v * 0.30 * 32767.0).clamp(-32767.0, 32767.0) as i16);
    }
    encode_mono_pcm_wav(&samples, sr)
}

/// Builds a gentle descending two-note WAV buffer for recording stop.
pub fn build_record_stop_wav() -> Vec<u8> {
    let sr = 44_100u32;
    let total = (sr * 150 / 1000) as usize;
    let mut samples = Vec::with_capacity(total);
    for i in 0..total {
        let t = i as f32 / sr as f32;
        let (freq, local_t) = if t < 0.075 {
            (880.0f32, t)
        } else {
            (587.3f32, t - 0.075)
        };
        let env = (-local_t * 28.0).exp() * (local_t * 180.0).min(1.0);
        let v = (local_t * freq * std::f32::consts::TAU).sin() * env;
        samples.push((v * 0.30 * 32767.0).clamp(-32767.0, 32767.0) as i16);
    }
    encode_mono_pcm_wav(&samples, sr)
}

fn play_wav_bytes_async(bytes: &'static [u8]) {
    unsafe {
        let _ = PlaySoundW(bytes.as_ptr(), 0, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

/// Plays the synthesized camera shutter click asynchronously.
pub fn play_capture_shutter() {
    let wav = SHUTTER_WAV.get_or_init(build_shutter_wav);
    play_wav_bytes_async(wav.as_slice());
}

/// Plays the recording-started chime asynchronously.
pub fn play_record_start() {
    let wav = START_WAV.get_or_init(build_record_start_wav);
    play_wav_bytes_async(wav.as_slice());
}

/// Plays the recording-stopped chime asynchronously.
pub fn play_record_stop() {
    let wav = STOP_WAV.get_or_init(build_record_stop_wav);
    play_wav_bytes_async(wav.as_slice());
}