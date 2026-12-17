use crate::audio::{
    ensure_com_initialized, WasapiPlaybackStream, AUDIO_BITS_PER_SAMPLE, AUDIO_CHANNELS,
    AUDIO_SAMPLE_RATE,
};
use crossbeam_channel::{Receiver, Sender};
use image::{ImageBuffer, Rgba, RgbaImage};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::core::{GUID, HSTRING, PROPVARIANT};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFMediaBuffer, IMFMediaType, IMFSample, IMFSourceReader, MFAudioFormat_Float,
    MFAudioFormat_PCM, MFCreateAttributes, MFCreateMediaType, MFCreateSourceReaderFromURL,
    MFMediaType_Audio, MFMediaType_Video, MFShutdown, MFStartup, MFVideoFormat_RGB32,
    MFSTARTUP_FULL, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_NUM_CHANNELS,
    MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE,
    MF_MT_SUBTYPE, MF_PD_DURATION, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READER_ANY_STREAM,
    MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
    MF_SOURCE_READER_MEDIASOURCE, MF_VERSION,
};

const HNS_PER_SEC: f64 = 10_000_000.0;

enum PlayerCmd {
    Play,
    Pause,
    Seek(f64),
    SetVolume(f32),
    SetMuted(bool),
    SetLooping(bool),
    Stop,
}

struct SharedFrameState {
    latest_frame: Option<RgbaImage>,
    generation: u64,
    last_error: Option<String>,
}

/// Extracted audio waveform summary across an entire video timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoAudioWaveform {
    /// Normalized peak amplitude (`0.0..=1.0`) per timeline bucket; `0.0` indicates silence.
    pub peaks: Vec<f32>,
    /// Whether the container exposes a decodable audio stream.
    pub has_audio_stream: bool,
    /// Whether any bucket contains audible signal above the noise floor.
    pub has_audible_sound: bool,
    /// Maximum normalized amplitude (`0.0..=1.0`) found across the audio track.
    pub peak_level: f32,
    /// Total duration of the video container in seconds.
    pub duration_secs: f64,
}

const MF_ALL_STREAMS_INDEX: u32 = 0xFFFF_FFFE;
const WAVEFORM_SILENCE_FLOOR: f32 = 0.0003;
const WAVEFORM_AUDIBLE_THRESHOLD: f32 = WAVEFORM_SILENCE_FLOOR;
const WAVEFORM_DEFAULT_BARS: usize = 240;

/// Built-in MP4 video+audio replayer powered by Windows Media Foundation `IMFSourceReader` + WASAPI.
pub struct VideoPlayer {
    cmd_tx: Sender<PlayerCmd>,
    shared: Arc<Mutex<SharedFrameState>>,
    is_playing: Arc<AtomicBool>,
    is_looping: Arc<AtomicBool>,
    is_muted: Arc<AtomicBool>,
    has_audio: bool,
    width: u32,
    height: u32,
    duration_secs: f64,
    current_time_bits: Arc<AtomicU64>,
    volume_bits: Arc<AtomicU64>,
    live_audio_level_bits: Arc<AtomicU32>,
    waveform: Arc<Mutex<Option<VideoAudioWaveform>>>,
    join_handle: Option<JoinHandle<()>>,
}

impl VideoPlayer {
    /// Opens an MP4/video file and prepares live frame + WASAPI audio playback.
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::open_with_volume(path, 1.0)
    }

    pub(crate) fn open_with_volume(path: &Path, volume: f32) -> Result<Self, String> {
        let (first_img, duration_secs) = decode_video_first_frame(path)?;
        let width = first_img.width();
        let height = first_img.height();

        let shared = Arc::new(Mutex::new(SharedFrameState {
            latest_frame: Some(first_img),
            generation: 1,
            last_error: None,
        }));
        let is_playing = Arc::new(AtomicBool::new(true));
        let is_looping = Arc::new(AtomicBool::new(false));
        let is_muted = Arc::new(AtomicBool::new(false));
        let current_time_bits = Arc::new(AtomicU64::new(0.0f64.to_bits()));
        let volume_bits = Arc::new(AtomicU64::new(f64::from(volume.clamp(0.0, 1.0)).to_bits()));
        let live_audio_level_bits = Arc::new(AtomicU32::new(0.0f32.to_bits()));
        let waveform = Arc::new(Mutex::new(None));

        let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded::<PlayerCmd>();
        let (init_tx, init_rx) = crossbeam_channel::bounded::<Result<bool, String>>(1);

        let path_owned = path.to_path_buf();
        let shared_clone = Arc::clone(&shared);
        let playing_clone = Arc::clone(&is_playing);
        let looping_clone = Arc::clone(&is_looping);
        let muted_clone = Arc::clone(&is_muted);
        let time_clone = Arc::clone(&current_time_bits);
        let vol_clone = Arc::clone(&volume_bits);
        let level_clone = Arc::clone(&live_audio_level_bits);

        let handle = thread::Builder::new()
            .name("rustyshare-video-player".to_string())
            .spawn(move || {
                player_thread_main(
                    path_owned,
                    cmd_rx,
                    shared_clone,
                    playing_clone,
                    looping_clone,
                    muted_clone,
                    time_clone,
                    vol_clone,
                    level_clone,
                    init_tx,
                );
            })
            .map_err(|err| format!("Failed to spawn video player thread: {err}"))?;

        let has_audio = match init_rx.recv() {
            Ok(Ok(audio)) => audio,
            Ok(Err(err)) => {
                let _ = cmd_tx.send(PlayerCmd::Stop);
                let _ = handle.join();
                return Err(err);
            }
            Err(_) => {
                let _ = handle.join();
                return Err("Video player thread terminated during startup".to_string());
            }
        };

        if has_audio {
            spawn_waveform_extractor_thread(path.to_path_buf(), Arc::clone(&waveform));
        } else if let Ok(mut guard) = waveform.lock() {
            *guard = Some(VideoAudioWaveform {
                peaks: vec![0.0; WAVEFORM_DEFAULT_BARS],
                has_audio_stream: false,
                has_audible_sound: false,
                peak_level: 0.0,
                duration_secs,
            });
        }

        Ok(Self {
            cmd_tx,
            shared,
            is_playing,
            is_looping,
            is_muted,
            has_audio,
            width,
            height,
            duration_secs,
            current_time_bits,
            volume_bits,
            live_audio_level_bits,
            waveform,
            join_handle: Some(handle),
        })
    }

    /// Toggles between playing and paused.
    pub fn toggle_play(&self) {
        let next = !self.is_playing.load(Ordering::Relaxed);
        let _ = self.cmd_tx.send(if next {
            PlayerCmd::Play
        } else {
            PlayerCmd::Pause
        });
    }

    /// Starts or resumes playback.
    pub fn play(&self) {
        let _ = self.cmd_tx.send(PlayerCmd::Play);
    }

    /// Pauses playback.
    pub fn pause(&self) {
        let _ = self.cmd_tx.send(PlayerCmd::Pause);
    }

    /// Restarts playback from `0.0` seconds.
    pub fn restart(&self) {
        let _ = self.cmd_tx.send(PlayerCmd::Seek(0.0));
        let _ = self.cmd_tx.send(PlayerCmd::Play);
    }

    /// Seeks to `time_secs`.
    pub fn seek(&self, time_secs: f64) {
        let clamped = time_secs.clamp(0.0, self.duration_secs.max(0.0));
        let _ = self.cmd_tx.send(PlayerCmd::Seek(clamped));
    }

    /// Sets playback volume (`0.0..=1.0`).
    pub fn set_volume(&self, volume: f32) {
        let clamped = volume.clamp(0.0, 1.0);
        let _ = self.cmd_tx.send(PlayerCmd::SetVolume(clamped));
    }

    /// Sets muted state.
    pub fn set_muted(&self, muted: bool) {
        let _ = self.cmd_tx.send(PlayerCmd::SetMuted(muted));
    }

    /// Sets loop-on-end state.
    pub fn set_looping(&self, looping: bool) {
        let _ = self.cmd_tx.send(PlayerCmd::SetLooping(looping));
    }

    pub fn is_playing(&self) -> bool {
        self.is_playing.load(Ordering::Relaxed)
    }

    pub fn is_looping(&self) -> bool {
        self.is_looping.load(Ordering::Relaxed)
    }

    pub fn is_muted(&self) -> bool {
        self.is_muted.load(Ordering::Relaxed)
    }

    pub fn has_audio(&self) -> bool {
        self.has_audio
    }

    pub fn volume(&self) -> f32 {
        f64::from_bits(self.volume_bits.load(Ordering::Relaxed)) as f32
    }

    pub fn current_time_secs(&self) -> f64 {
        f64::from_bits(self.current_time_bits.load(Ordering::Relaxed))
    }

    pub fn duration_secs(&self) -> f64 {
        self.duration_secs
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Returns `(generation, latest_frame)` when `known_generation` is outdated.
    pub fn take_new_frame(&self, known_generation: u64) -> Option<(u64, RgbaImage)> {
        let guard = self.shared.lock().ok()?;
        if guard.generation == known_generation {
            return None;
        }
        let img = guard.latest_frame.clone()?;
        Some((guard.generation, img))
    }

    /// Grabs the currently displayed frame so it can be opened in the ShareX annotation editor.
    pub fn grab_current_frame(&self) -> Option<RgbaImage> {
        let guard = self.shared.lock().ok()?;
        guard.latest_frame.clone()
    }

    /// Returns the extracted full-timeline audio waveform once background scanning completes.
    pub fn waveform_snapshot(&self) -> Option<VideoAudioWaveform> {
        self.waveform.lock().ok().and_then(|guard| guard.clone())
    }

    /// Returns the live normalized audio level (`0.0..=1.0`) even when playback is muted.
    pub fn live_audio_level(&self) -> f32 {
        f32::from_bits(self.live_audio_level_bits.load(Ordering::Relaxed))
    }

    /// Returns any non-fatal playback error reported by the decoder thread.
    pub fn last_error(&self) -> Option<String> {
        self.shared
            .lock()
            .ok()
            .and_then(|g| g.last_error.clone())
    }
}

impl Drop for VideoPlayer {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(PlayerCmd::Stop);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

/// Decodes frame 0 and total duration (`seconds`) from a video file using Media Foundation.
pub fn decode_video_first_frame(path: &Path) -> Result<(RgbaImage, f64), String> {
    ensure_com_initialized()?;
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_FULL)
            .map_err(|err| format!("MFStartup failed: {err}"))?;
    }
    let result = unsafe { decode_first_frame_inner(path) };
    unsafe {
        let _ = MFShutdown();
    }
    result
}

unsafe fn decode_first_frame_inner(path: &Path) -> Result<(RgbaImage, f64), String> {
    let reader = open_source_reader(path)?;
    let (video_idx, _) = find_stream_indices(&reader);
    configure_video_stream(&reader, video_idx)?;
    let (width, height, mut src_stride, mut bottom_up) = query_video_format(&reader, video_idx)?;
    let duration_secs = query_duration_secs(&reader).unwrap_or(0.0);

    loop {
        let mut flags: u32 = 0;
        let mut sample_opt: Option<IMFSample> = None;
        reader
            .ReadSample(
                MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                0,
                None,
                Some(&mut flags),
                None,
                Some(&mut sample_opt),
            )
            .map_err(|err| format!("ReadSample(frame 0) failed: {err}"))?;

        if (flags & (MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32)) != 0 {
            // Preserve original display dimensions while adopting H.264 macroblock-padded stride.
            if let Ok((coded_w, _coded_h, s, bu)) = query_video_format(&reader, video_idx) {
                src_stride = s.max((coded_w as usize) * 4);
                bottom_up = bu;
            }
        }
        if let Some(sample) = sample_opt {
            let img = sample_to_rgba_image(&sample, width, height, src_stride, bottom_up)?;
            return Ok((img, duration_secs));
        }
        if (flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32)) != 0 {
            return Err("Video contains no decodable frames".to_string());
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct AudioFormatInfo {
    is_float: bool,
    channels: u16,
}

struct AudioFeederHandle {
    queue: Arc<Mutex<VecDeque<i16>>>,
    playing: Arc<AtomicBool>,
    muted: Arc<AtomicBool>,
    gain_bits: Arc<AtomicU32>,
    stop: Arc<AtomicBool>,
    flush: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl AudioFeederHandle {
    fn clear_and_set_playing(&self, play: bool) {
        self.playing.store(play, Ordering::Relaxed);
        if let Ok(mut q) = self.queue.lock() {
            q.clear();
            self.flush.store(true, Ordering::Relaxed);
        }
    }
}

impl Drop for AudioFeederHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

fn spawn_audio_feeder(live_audio_level_bits: Arc<AtomicU32>, volume: f32) -> Option<AudioFeederHandle> {
    let queue = Arc::new(Mutex::new(VecDeque::with_capacity(57_600)));
    let playing = Arc::new(AtomicBool::new(true));
    let muted = Arc::new(AtomicBool::new(false));
    let gain_bits = Arc::new(AtomicU32::new(volume.to_bits()));
    let stop = Arc::new(AtomicBool::new(false));
    let flush = Arc::new(AtomicBool::new(false));

    let (ready_tx, ready_rx) = crossbeam_channel::bounded::<bool>(1);
    let q_bg = Arc::clone(&queue);
    let play_bg = Arc::clone(&playing);
    let mute_bg = Arc::clone(&muted);
    let gain_bg = Arc::clone(&gain_bits);
    let stop_bg = Arc::clone(&stop);
    let flush_bg = Arc::clone(&flush);

    let join = thread::Builder::new()
        .name("rustyshare-audio-feeder".to_string())
        .spawn(move || {
            if ensure_com_initialized().is_err() {
                let _ = ready_tx.send(false);
                return;
            }
            let Ok(out) = WasapiPlaybackStream::open_default() else {
                let _ = ready_tx.send(false);
                return;
            };
            let _ = ready_tx.send(true);
            let chunk_frames = AUDIO_SAMPLE_RATE / 100;
            let mut buf = vec![0i16; chunk_frames as usize * 2];
            while !stop_bg.load(Ordering::Relaxed) {
                let mut count = 0;
                if let Ok(mut q) = q_bg.lock() {
                    if flush_bg.swap(false, Ordering::Relaxed) {
                        out.flush();
                    }
                    let frames = (chunk_frames * 3)
                        .saturating_sub(out.queued_frames())
                        .min(chunk_frames);
                    if play_bg.load(Ordering::Relaxed) {
                        count = q.len().min(frames as usize * 2);
                        for (slot, sample) in buf.iter_mut().zip(q.drain(..count)) {
                            *slot = sample;
                        }
                    }
                }
                if count == 0 {
                    if out.queued_frames() == 0 {
                        live_audio_level_bits.store(0.0f32.to_bits(), Ordering::Relaxed);
                    }
                    thread::sleep(Duration::from_millis(3));
                    continue;
                }
                let samples = &buf[..count];
                live_audio_level_bits.store(normalized_pcm_peak(samples).to_bits(), Ordering::Relaxed);
                let gain = if mute_bg.load(Ordering::Relaxed) {
                    0.0
                } else {
                    f32::from_bits(gain_bg.load(Ordering::Relaxed))
                };
                if out.write_pcm(samples, gain).is_err() {
                    thread::sleep(Duration::from_millis(10));
                }
            }
            live_audio_level_bits.store(0.0f32.to_bits(), Ordering::Relaxed);
        })
        .ok()?;

    if ready_rx.recv().unwrap_or(false) {
        Some(AudioFeederHandle {
            queue,
            playing,
            muted,
            gain_bits,
            stop,
            flush,
            join: Some(join),
        })
    } else {
        stop.store(true, Ordering::Relaxed);
        let _ = join.join();
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn player_thread_main(
    path: PathBuf,
    cmd_rx: Receiver<PlayerCmd>,
    shared: Arc<Mutex<SharedFrameState>>,
    is_playing: Arc<AtomicBool>,
    is_looping: Arc<AtomicBool>,
    is_muted: Arc<AtomicBool>,
    current_time_bits: Arc<AtomicU64>,
    volume_bits: Arc<AtomicU64>,
    live_audio_level_bits: Arc<AtomicU32>,
    init_tx: Sender<Result<bool, String>>,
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

    let setup = unsafe { setup_reader_and_audio(&path) };
    let (
        reader,
        video_stream_idx,
        audio_stream_idx,
        mut audio_fmt,
        width,
        height,
        mut src_stride,
        mut bottom_up,
        duration_secs,
    ) = match setup {
        Ok(res) => res,
        Err(err) => {
            let _ = init_tx.send(Err(err));
            unsafe {
                let _ = MFShutdown();
            }
            return;
        }
    };

    let has_audio = audio_stream_idx.is_some();
    let audio_feeder = if has_audio {
        spawn_audio_feeder(
            Arc::clone(&live_audio_level_bits),
            f64::from_bits(volume_bits.load(Ordering::Relaxed)) as f32,
        )
    } else {
        None
    };
    let _ = init_tx.send(Ok(has_audio));

    let mut playing = true;
    let mut looping = false;
    let mut clock_anchor = Instant::now();
    let mut media_anchor_secs = 0.0f64;
    let mut seek_on_resume = false;
    let mut video_ended = false;
    let mut audio_ended = !has_audio;
    let mut drain_until = None;

    loop {
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                PlayerCmd::Play => {
                    if !playing {
                        if seek_on_resume {
                            let prop = PROPVARIANT::from((media_anchor_secs * HNS_PER_SEC) as i64);
                            unsafe { let _ = reader.SetCurrentPosition(&GUID::zeroed(), &prop); }
                            (video_ended, audio_ended) = (false, !has_audio);
                            seek_on_resume = false;
                        }
                        playing = true;
                        is_playing.store(true, Ordering::Relaxed);
                        if let Some(ref feeder) = audio_feeder {
                            feeder.playing.store(true, Ordering::Relaxed);
                        }
                        clock_anchor = Instant::now();
                    }
                }
                PlayerCmd::Pause => {
                    if playing {
                        media_anchor_secs = f64::from_bits(current_time_bits.load(Ordering::Relaxed));
                        seek_on_resume = true;
                        drain_until = None;
                        playing = false;
                        is_playing.store(false, Ordering::Relaxed);
                        live_audio_level_bits.store(0.0f32.to_bits(), Ordering::Relaxed);
                        if let Some(ref feeder) = audio_feeder {
                            feeder.clear_and_set_playing(false);
                        }
                    }
                }
                PlayerCmd::Seek(target_secs) => {
                    let pos_hns = (target_secs * HNS_PER_SEC) as i64;
                    let prop = PROPVARIANT::from(pos_hns);
                    unsafe {
                        let _ = reader.SetCurrentPosition(&GUID::zeroed(), &prop);
                    }
                    if let Some(ref feeder) = audio_feeder {
                        feeder.clear_and_set_playing(playing);
                    }
                    (video_ended, audio_ended) = (false, !has_audio);
                    drain_until = None;
                    seek_on_resume = !playing;
                    media_anchor_secs = target_secs;
                    clock_anchor = Instant::now();
                    current_time_bits.store(target_secs.to_bits(), Ordering::Relaxed);
                    if !playing {
                        if let Ok(Some(img)) = unsafe {
                            read_next_video_frame_only(
                                &reader,
                                video_stream_idx,
                                width,
                                height,
                                src_stride,
                                bottom_up,
                            )
                        } {
                            if let Ok(mut guard) = shared.lock() {
                                guard.latest_frame = Some(img);
                                guard.generation += 1;
                            }
                        }
                    }
                }
                PlayerCmd::SetVolume(v) => {
                    let volume = v.clamp(0.0, 1.0);
                    volume_bits.store((volume as f64).to_bits(), Ordering::Relaxed);
                    if let Some(ref feeder) = audio_feeder {
                        feeder.gain_bits.store(volume.to_bits(), Ordering::Relaxed);
                    }
                }
                PlayerCmd::SetMuted(m) => {
                    is_muted.store(m, Ordering::Relaxed);
                    if let Some(ref feeder) = audio_feeder {
                        feeder.muted.store(m, Ordering::Relaxed);
                    }
                }
                PlayerCmd::SetLooping(l) => {
                    looping = l;
                    is_looping.store(l, Ordering::Relaxed);
                }
                PlayerCmd::Stop => {
                    drop(audio_feeder);
                    unsafe {
                        let _ = MFShutdown();
                    }
                    return;
                }
            }
        }

        if !playing {
            thread::sleep(Duration::from_millis(15));
            continue;
        }

        if video_ended && audio_ended {
            let finish_at = *drain_until.get_or_insert_with(|| {
                let queued_secs = audio_feeder.as_ref()
                    .and_then(|feeder| feeder.queue.lock().ok())
                    .map_or(0.0, |queue| queue.len() as f64 / (2.0 * f64::from(AUDIO_SAMPLE_RATE)));
                Instant::now() + Duration::from_secs_f64(queued_secs + 0.04)
            });
            if Instant::now() < finish_at {
                thread::sleep(Duration::from_millis(4));
                continue;
            }
            if looping && duration_secs >= 0.25 {
                let prop = PROPVARIANT::from(0i64);
                unsafe { let _ = reader.SetCurrentPosition(&GUID::zeroed(), &prop); }
                if let Some(ref feeder) = audio_feeder {
                    feeder.clear_and_set_playing(true);
                }
                (video_ended, audio_ended) = (false, !has_audio);
                drain_until = None;
                media_anchor_secs = 0.0;
                clock_anchor = Instant::now();
                current_time_bits.store(0.0f64.to_bits(), Ordering::Relaxed);
            } else {
                playing = false;
                seek_on_resume = true;
                media_anchor_secs = 0.0;
                is_playing.store(false, Ordering::Relaxed);
                live_audio_level_bits.store(0.0f32.to_bits(), Ordering::Relaxed);
                current_time_bits.store(duration_secs.to_bits(), Ordering::Relaxed);
                if let Some(ref feeder) = audio_feeder {
                    feeder.clear_and_set_playing(false);
                }
            }
            continue;
        }

        let mut stream_idx: u32 = 0;
        let mut flags: u32 = 0;
        let mut timestamp_hns: i64 = 0;
        let mut sample_opt: Option<IMFSample> = None;

        let requested_stream = if video_ended {
            audio_stream_idx.unwrap_or(video_stream_idx)
        } else if audio_ended {
            video_stream_idx
        } else {
            MF_SOURCE_READER_ANY_STREAM.0 as u32
        };
        let read_res = unsafe {
            reader.ReadSample(
                requested_stream,
                0,
                Some(&mut stream_idx),
                Some(&mut flags),
                Some(&mut timestamp_hns),
                Some(&mut sample_opt),
            )
        };

        if let Err(err) = read_res {
            if let Ok(mut guard) = shared.lock() {
                guard.last_error = Some(format!("ReadSample error: {err}"));
            }
            playing = false;
            is_playing.store(false, Ordering::Relaxed);
            if let Some(ref feeder) = audio_feeder {
                feeder.clear_and_set_playing(false);
            }
            continue;
        }

        if (flags & (MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32)) != 0 {
            if stream_idx == video_stream_idx {
                if let Ok((coded_w, _coded_h, s, bu)) =
                    unsafe { query_video_format(&reader, video_stream_idx) }
                {
                    src_stride = s.max((coded_w as usize) * 4);
                    bottom_up = bu;
                }
            } else if Some(stream_idx) == audio_stream_idx {
                if let Ok(fmt) = unsafe { query_audio_format(&reader, stream_idx) } {
                    audio_fmt = fmt;
                }
            }
        }

        if (flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32)) != 0 {
            video_ended |= stream_idx == video_stream_idx;
            audio_ended |= Some(stream_idx) == audio_stream_idx;
        }

        let Some(sample) = sample_opt else {
            continue;
        };

        let sample_secs = (timestamp_hns as f64) / HNS_PER_SEC;
        if stream_idx == video_stream_idx {
            if sample_secs < media_anchor_secs {
                continue;
            }
            let elapsed_since_anchor = clock_anchor.elapsed().as_secs_f64();
            let target_clock = sample_secs - media_anchor_secs;
            if target_clock > elapsed_since_anchor {
                let wait = target_clock - elapsed_since_anchor;
                if wait > 0.002 && wait < 1.0 {
                    thread::sleep(Duration::from_secs_f64(wait));
                }
            }
            current_time_bits.store(sample_secs.to_bits(), Ordering::Relaxed);
            if let Ok(img) =
                unsafe { sample_to_rgba_image(&sample, width, height, src_stride, bottom_up) }
            {
                if let Ok(mut guard) = shared.lock() {
                    guard.latest_frame = Some(img);
                    guard.generation += 1;
                }
            }
        } else if Some(stream_idx) == audio_stream_idx {
            if let Ok(pcm) = unsafe { sample_to_pcm_i16_stereo(&sample, audio_fmt) } {
                let skip = ((media_anchor_secs - sample_secs).max(0.0)
                    * f64::from(AUDIO_SAMPLE_RATE)).ceil() as usize * 2;
                let pcm = &pcm[skip.min(pcm.len())..];
                if let Some(ref feeder) = audio_feeder {
                    // Prevent unbounded audio queue growth when reading ahead of video clock
                    loop {
                        let q_len = feeder.queue.lock().map(|q| q.len()).unwrap_or(0);
                        if q_len < 48_000 || feeder.stop.load(Ordering::Relaxed) || !playing {
                            break;
                        }
                        thread::sleep(Duration::from_millis(8));
                    }
                    if let Ok(mut q) = feeder.queue.lock() {
                        q.extend(pcm);
                        while q.len() > 57_600 {
                            q.pop_front();
                        }
                    }
                } else {
                    let level = normalized_pcm_peak(pcm);
                    live_audio_level_bits.store(level.to_bits(), Ordering::Relaxed);
                }
            }
        }
    }
}

unsafe fn find_stream_indices(reader: &IMFSourceReader) -> (u32, Option<u32>) {
    let mut video_idx = 0u32;
    let mut found_video = false;
    let mut audio_idx = None;
    for idx in 0..8u32 {
        let Ok(mt) = reader.GetNativeMediaType(idx, 0) else {
            break;
        };
        if let Ok(major) = mt.GetGUID(&MF_MT_MAJOR_TYPE) {
            if major == MFMediaType_Video && !found_video {
                video_idx = idx;
                found_video = true;
            } else if major == MFMediaType_Audio && audio_idx.is_none() {
                audio_idx = Some(idx);
            }
        }
    }
    (video_idx, audio_idx)
}

unsafe fn setup_reader_and_audio(
    path: &Path,
) -> Result<
    (
        IMFSourceReader,
        u32,
        Option<u32>,
        AudioFormatInfo,
        u32,
        u32,
        usize,
        bool,
        f64,
    ),
    String,
> {
    let reader = open_source_reader(path)?;
    let (video_idx, raw_audio_idx) = find_stream_indices(&reader);
    configure_video_stream(&reader, video_idx)?;
    let (width, height, src_stride, bottom_up) = query_video_format(&reader, video_idx)?;
    let duration_secs = query_duration_secs(&reader).unwrap_or(0.0);

    let mut audio_idx = None;
    let mut audio_fmt = AudioFormatInfo {
        is_float: false,
        channels: AUDIO_CHANNELS,
    };
    if let Some(a_idx) = raw_audio_idx {
        if let Ok(fmt) = configure_audio_stream(&reader, a_idx) {
            audio_idx = Some(a_idx);
            audio_fmt = fmt;
        }
    }
    Ok((
        reader,
        video_idx,
        audio_idx,
        audio_fmt,
        width,
        height,
        src_stride,
        bottom_up,
        duration_secs,
    ))
}

unsafe fn open_source_reader(path: &Path) -> Result<IMFSourceReader, String> {
    let mut attrs: Option<IMFAttributes> = None;
    MFCreateAttributes(&mut attrs, 1)
        .map_err(|err| format!("MFCreateAttributes failed: {err}"))?;
    let attrs = attrs.ok_or_else(|| "MFCreateAttributes returned None".to_string())?;
    let _ = attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);

    let wide = HSTRING::from(path.as_os_str());
    MFCreateSourceReaderFromURL(&wide, Some(&attrs))
        .map_err(|err| format!("MFCreateSourceReaderFromURL({}) failed: {err}", path.display()))
}

unsafe fn configure_video_stream(reader: &IMFSourceReader, stream_idx: u32) -> Result<(), String> {
    let media_type: IMFMediaType =
        MFCreateMediaType().map_err(|err| format!("MFCreateMediaType failed: {err}"))?;
    media_type
        .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
        .map_err(|err| format!("SetGUID(Video) failed: {err}"))?;
    media_type
        .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
        .map_err(|err| format!("SetGUID(RGB32) failed: {err}"))?;
    reader
        .SetCurrentMediaType(stream_idx, None, &media_type)
        .map_err(|err| format!("SetCurrentMediaType(Video RGB32) failed: {err}"))
}

unsafe fn configure_audio_stream(
    reader: &IMFSourceReader,
    stream_idx: u32,
) -> Result<AudioFormatInfo, String> {
    let media_type: IMFMediaType =
        MFCreateMediaType().map_err(|err| format!("MFCreateMediaType failed: {err}"))?;
    media_type
        .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
        .map_err(|err| format!("SetGUID(Audio) failed: {err}"))?;
    media_type
        .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)
        .map_err(|err| format!("SetGUID(PCM) failed: {err}"))?;
    media_type
        .SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_SAMPLE_RATE)
        .map_err(|err| format!("SetUINT32(rate) failed: {err}"))?;
    media_type
        .SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS as u32)
        .map_err(|err| format!("SetUINT32(channels) failed: {err}"))?;
    media_type
        .SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, AUDIO_BITS_PER_SAMPLE as u32)
        .map_err(|err| format!("SetUINT32(bits) failed: {err}"))?;
    reader
        .SetCurrentMediaType(stream_idx, None, &media_type)
        .map_err(|err| format!("SetCurrentMediaType(Audio PCM) failed: {err}"))?;

    query_audio_format(reader, stream_idx)
}

unsafe fn query_audio_format(
    reader: &IMFSourceReader,
    stream_idx: u32,
) -> Result<AudioFormatInfo, String> {
    let actual = reader
        .GetCurrentMediaType(stream_idx)
        .map_err(|err| format!("GetCurrentMediaType(Audio) failed: {err}"))?;
    let subtype = actual.GetGUID(&MF_MT_SUBTYPE).unwrap_or(MFAudioFormat_PCM);
    let channels = actual
        .GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)
        .unwrap_or(AUDIO_CHANNELS as u32) as u16;
    Ok(AudioFormatInfo {
        is_float: subtype == MFAudioFormat_Float,
        channels: channels.max(1),
    })
}

unsafe fn query_video_format(
    reader: &IMFSourceReader,
    stream_idx: u32,
) -> Result<(u32, u32, usize, bool), String> {
    let current = reader
        .GetCurrentMediaType(stream_idx)
        .map_err(|err| format!("GetCurrentMediaType failed: {err}"))?;
    let packed_size = current
        .GetUINT64(&MF_MT_FRAME_SIZE)
        .map_err(|err| format!("GetUINT64(FRAME_SIZE) failed: {err}"))?;
    let width = ((packed_size >> 32) as u32).max(1);
    let height = ((packed_size & 0xFFFF_FFFF) as u32).max(1);
    // In Media Foundation, signed MF_MT_DEFAULT_STRIDE < 0 means bottom-up and abs value is the row stride in bytes.
    let (src_stride, bottom_up) = current
        .GetUINT32(&MF_MT_DEFAULT_STRIDE)
        .map(|raw| {
            let signed = raw as i32;
            (
                (signed.unsigned_abs() as usize).max((width as usize) * 4),
                signed < 0,
            )
        })
        .unwrap_or(((width as usize) * 4, false));
    Ok((width, height, src_stride, bottom_up))
}

unsafe fn query_duration_secs(reader: &IMFSourceReader) -> Result<f64, String> {
    let prop = reader
        .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
        .map_err(|err| format!("GetPresentationAttribute(MF_PD_DURATION) failed: {err}"))?;
    let hns = i64::try_from(&prop)
        .or_else(|_| u64::try_from(&prop).map(|v| v as i64))
        .map_err(|err| format!("Invalid MF_PD_DURATION value: {err}"))?;
    Ok((hns as f64) / HNS_PER_SEC)
}

unsafe fn read_next_video_frame_only(
    reader: &IMFSourceReader,
    stream_idx: u32,
    width: u32,
    height: u32,
    mut src_stride: usize,
    mut bottom_up: bool,
) -> Result<Option<RgbaImage>, String> {
    for _ in 0..32 {
        let mut flags: u32 = 0;
        let mut sample_opt: Option<IMFSample> = None;
        reader
            .ReadSample(
                stream_idx,
                0,
                None,
                Some(&mut flags),
                None,
                Some(&mut sample_opt),
            )
            .map_err(|err| format!("Seek preview ReadSample failed: {err}"))?;
        if (flags & (MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32)) != 0 {
            if let Ok((coded_w, _coded_h, s, bu)) = query_video_format(reader, stream_idx) {
                src_stride = s.max((coded_w as usize) * 4);
                bottom_up = bu;
            }
        }
        if let Some(sample) = sample_opt {
            return sample_to_rgba_image(&sample, width, height, src_stride, bottom_up).map(Some);
        }
        if (flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32)) != 0 {
            return Ok(None);
        }
    }
    Ok(None)
}

unsafe fn sample_to_rgba_image(
    sample: &IMFSample,
    width: u32,
    height: u32,
    src_stride: usize,
    bottom_up: bool,
) -> Result<RgbaImage, String> {
    let buffer: IMFMediaBuffer = sample
        .ConvertToContiguousBuffer()
        .map_err(|err| format!("ConvertToContiguousBuffer failed: {err}"))?;
    let mut ptr: *mut u8 = std::ptr::null_mut();
    let mut cur_len: u32 = 0;
    buffer
        .Lock(&mut ptr, None, Some(&mut cur_len))
        .map_err(|err| format!("Buffer Lock failed: {err}"))?;

    let w = width as usize;
    let h = height as usize;
    let dst_stride = w * 4;
    let buf_len = cur_len as usize;
    let row_stride = if src_stride >= dst_stride && buf_len >= src_stride * h {
        src_stride
    } else if h > 0 && buf_len >= dst_stride * h {
        buf_len / h
    } else {
        dst_stride
    };
    let mut rgba = vec![0u8; dst_stride * h];
    let buf_h = (buf_len / row_stride.max(1)).max(h);

    if h > 0 && buf_len >= dst_stride && !ptr.is_null() {
        let src = std::slice::from_raw_parts(ptr, buf_len);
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
    let _ = buffer.Unlock();

    ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(width, height, rgba)
        .ok_or_else(|| "Decoded video frame buffer size mismatch".to_string())
}

unsafe fn sample_to_pcm_i16_stereo(
    sample: &IMFSample,
    fmt: AudioFormatInfo,
) -> Result<Vec<i16>, String> {
    let buffer: IMFMediaBuffer = sample
        .ConvertToContiguousBuffer()
        .map_err(|err| format!("ConvertToContiguousBuffer(audio) failed: {err}"))?;
    let mut ptr: *mut u8 = std::ptr::null_mut();
    let mut cur_len: u32 = 0;
    buffer
        .Lock(&mut ptr, None, Some(&mut cur_len))
        .map_err(|err| format!("Audio buffer Lock failed: {err}"))?;

    let mut out = Vec::new();
    if cur_len > 0 && !ptr.is_null() {
        let channels = fmt.channels.max(1) as usize;
        if fmt.is_float {
            let f_count = (cur_len as usize) / std::mem::size_of::<f32>();
            let src = std::slice::from_raw_parts(ptr as *const f32, f_count);
            out.reserve((f_count / channels) * 2 + 2);
            if channels == 1 {
                for &v in src {
                    let s = (v * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
                    out.push(s);
                    out.push(s);
                }
            } else {
                for frame in src.chunks_exact(channels) {
                    let l = (frame[0] * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
                    let r = (frame[1] * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
                    out.push(l);
                    out.push(r);
                }
            }
        } else {
            let i_count = (cur_len as usize) / std::mem::size_of::<i16>();
            let src = std::slice::from_raw_parts(ptr as *const i16, i_count);
            if channels == 2 {
                out.extend_from_slice(src);
            } else if channels == 1 {
                out.reserve(i_count * 2);
                for &s in src {
                    out.push(s);
                    out.push(s);
                }
            } else {
                out.reserve((i_count / channels) * 2);
                for frame in src.chunks_exact(channels) {
                    out.push(frame[0]);
                    out.push(frame[1]);
                }
            }
        }
    }
    let _ = buffer.Unlock();
    Ok(out)
}

/// Fast audio-only scan extracting normalized waveform peaks (`0.0..=1.0`) across a video file.
pub fn extract_video_audio_waveform(
    path: &Path,
    bars: usize,
) -> Result<VideoAudioWaveform, String> {
    let bar_count = bars.max(1);
    ensure_com_initialized()?;
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_FULL)
            .map_err(|err| format!("MFStartup failed: {err}"))?;
    }
    let result = unsafe { extract_video_audio_waveform_inner(path, bar_count) };
    unsafe {
        let _ = MFShutdown();
    }
    result
}

unsafe fn extract_video_audio_waveform_inner(
    path: &Path,
    bar_count: usize,
) -> Result<VideoAudioWaveform, String> {
    let reader = open_source_reader(path)?;
    let (_video_idx, raw_audio_idx) = find_stream_indices(&reader);
    let duration_secs = query_duration_secs(&reader).unwrap_or(0.0).max(0.0);

    let Some(audio_idx) = raw_audio_idx else {
        return Ok(VideoAudioWaveform {
            peaks: vec![0.0; bar_count],
            has_audio_stream: false,
            has_audible_sound: false,
            peak_level: 0.0,
            duration_secs,
        });
    };

    let Ok(mut audio_fmt) = configure_audio_stream(&reader, audio_idx) else {
        return Ok(VideoAudioWaveform {
            peaks: vec![0.0; bar_count],
            has_audio_stream: false,
            has_audible_sound: false,
            peak_level: 0.0,
            duration_secs,
        });
    };

    // Disable video stream decoding so waveform scanning only touches AAC/PCM audio packets.
    let _ = reader.SetStreamSelection(MF_ALL_STREAMS_INDEX, false);
    let _ = reader.SetStreamSelection(audio_idx, true);

    let mut peaks = vec![0.0f32; bar_count];
    let mut fallback_peaks = Vec::new();
    let mut max_overall = 0.0f32;
    let mut observed_end_secs = duration_secs;

    loop {
        let mut stream_idx: u32 = 0;
        let mut flags: u32 = 0;
        let mut timestamp_hns: i64 = 0;
        let mut sample_opt: Option<IMFSample> = None;

        reader
            .ReadSample(
                audio_idx,
                0,
                Some(&mut stream_idx),
                Some(&mut flags),
                Some(&mut timestamp_hns),
                Some(&mut sample_opt),
            )
            .map_err(|err| format!("ReadSample(audio waveform) failed: {err}"))?;

        if (flags & (MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32)) != 0 {
            if let Ok(fmt) = query_audio_format(&reader, audio_idx) {
                audio_fmt = fmt;
            }
        }

        if let Some(sample) = sample_opt {
            if let Ok(pcm) = sample_to_pcm_i16_stereo(&sample, audio_fmt) {
                let sample_start = (timestamp_hns as f64 / HNS_PER_SEC).max(0.0);
                let total_frames = pcm.len() / 2;
                let sample_dur = (total_frames as f64) / (AUDIO_SAMPLE_RATE as f64);
                observed_end_secs = observed_end_secs.max(sample_start + sample_dur);

                if duration_secs > 0.01 {
                    accumulate_pcm_peaks_into_bins(
                        &pcm,
                        sample_start,
                        duration_secs,
                        &mut peaks,
                        &mut max_overall,
                    );
                } else {
                    let peak = normalized_pcm_peak(&pcm);
                    max_overall = max_overall.max(peak);
                    fallback_peaks.push(peak);
                }
            }
        }

        if (flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32)) != 0 {
            break;
        }
    }

    if duration_secs <= 0.01 && !fallback_peaks.is_empty() {
        resample_peaks_into(&fallback_peaks, &mut peaks);
    }

    for p in &mut peaks {
        if *p < WAVEFORM_SILENCE_FLOOR {
            *p = 0.0;
        } else {
            *p = p.clamp(0.0, 1.0);
        }
    }

    Ok(VideoAudioWaveform {
        peaks,
        has_audio_stream: true,
        has_audible_sound: max_overall >= WAVEFORM_AUDIBLE_THRESHOLD,
        peak_level: max_overall.clamp(0.0, 1.0),
        duration_secs: observed_end_secs,
    })
}

fn spawn_waveform_extractor_thread(
    path: PathBuf,
    target: Arc<Mutex<Option<VideoAudioWaveform>>>,
) {
    let _ = thread::Builder::new()
        .name("rustyshare-video-waveform".to_string())
        .spawn(move || {
            let extracted = extract_video_audio_waveform(&path, WAVEFORM_DEFAULT_BARS)
                .unwrap_or(VideoAudioWaveform {
                    peaks: vec![0.0; WAVEFORM_DEFAULT_BARS],
                    has_audio_stream: false,
                    has_audible_sound: false,
                    peak_level: 0.0,
                    duration_secs: 0.0,
                });
            if let Ok(mut guard) = target.lock() {
                *guard = Some(extracted);
            }
        });
}

fn normalized_pcm_peak(pcm: &[i16]) -> f32 {
    let max_abs = pcm
        .iter()
        .map(|&s| (s as i32).abs())
        .max()
        .unwrap_or(0) as f32;
    (max_abs / 32767.0).clamp(0.0, 1.0)
}

fn accumulate_pcm_peaks_into_bins(
    pcm: &[i16],
    sample_start_secs: f64,
    duration_secs: f64,
    bins: &mut [f32],
    max_overall: &mut f32,
) {
    let bar_count = bins.len();
    if bar_count == 0 || duration_secs <= 0.0 {
        return;
    }
    const CHUNK_STEREO_SAMPLES: usize = 128;
    let mut frame_offset = 0usize;
    for chunk in pcm.chunks(CHUNK_STEREO_SAMPLES) {
        let peak = normalized_pcm_peak(chunk);
        *max_overall = max_overall.max(peak);
        let mid_frame = frame_offset + (chunk.len() / 4);
        let t_secs = sample_start_secs + (mid_frame as f64) / (AUDIO_SAMPLE_RATE as f64);
        let norm = (t_secs / duration_secs).clamp(0.0, 0.999_999);
        let bin = (norm * (bar_count as f64)) as usize;
        if let Some(slot) = bins.get_mut(bin) {
            if peak > *slot {
                *slot = peak;
            }
        }
        frame_offset += chunk.len() / 2;
    }
}

fn resample_peaks_into(src: &[f32], dst: &mut [f32]) {
    if src.is_empty() || dst.is_empty() {
        return;
    }
    let n_dst = dst.len();
    for (idx, slot) in dst.iter_mut().enumerate() {
        let start = (idx * src.len()) / n_dst;
        let end = (((idx + 1) * src.len()) / n_dst).max(start + 1).min(src.len());
        let peak = src[start..end].iter().copied().fold(0.0f32, f32::max);
        *slot = peak;
    }
}
