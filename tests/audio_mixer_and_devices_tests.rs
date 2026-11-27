use rustyshare::audio::{
    compute_peak_level, list_desktop_output_devices, list_microphone_devices, mix_pcm_buffers,
    AudioCaptureMixer, CHUNK_SAMPLES_20MS,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[test]
fn pcm_mixer_gains_clamping_and_device_enumeration() {
    let desktop = vec![10_000i16, -10_000, 30_000, -30_000];
    let mic = vec![5_000i16, -5_000, 10_000, -10_000];
    let mut out = vec![0i16; 4];

    mix_pcm_buffers(&desktop, 1.0, &mic, 1.0, &mut out);
    assert_eq!(out, vec![15_000, -15_000, 32_767, -32_768]);

    mix_pcm_buffers(&desktop, 0.5, &mic, 0.0, &mut out);
    assert_eq!(out, vec![5_000, -5_000, 15_000, -15_000]);

    let peak = compute_peak_level(&[0, 16_384, -16_384, 0]);
    assert!((peak - 0.5).abs() < 0.01);

    // Ensure WASAPI enumeration does not panic even on headless/VM systems without physical mics
    let desktop_devs = list_desktop_output_devices();
    let mic_devs = list_microphone_devices();
    assert!(desktop_devs.is_ok());
    assert!(mic_devs.is_ok());

    // Missing mic device or mute toggles must work gracefully and never abort mixer operation
    let desktop_muted = Arc::new(AtomicBool::new(true));
    let mic_muted = Arc::new(AtomicBool::new(true));
    let mut mixer = AudioCaptureMixer::start(
        false,
        None,
        1.0,
        true,
        Some("nonexistent_mic_id"),
        1.0,
        Arc::clone(&desktop_muted),
        Arc::clone(&mic_muted),
    );
    let mut chunk = vec![99i16; CHUNK_SAMPLES_20MS];
    mixer.read_mixed_chunk(&mut chunk);
    assert!(chunk.iter().all(|&s| s == 0));
    assert_eq!(mixer.desktop_peak(), 0.0);
    assert_eq!(mixer.mic_peak(), 0.0);
    assert!(desktop_muted.load(Ordering::Relaxed));
    mixer.stop();
}