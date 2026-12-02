use rustyshare::audio::{build_record_start_wav, build_record_stop_wav, build_shutter_wav};

#[test]
fn synthesized_capture_sounds_emit_valid_riff_wav_headers() {
    for wav in [
        build_shutter_wav(),
        build_record_start_wav(),
        build_record_stop_wav(),
    ] {
        assert!(wav.len() > 100);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(&wav[36..40], b"data");
    }
}