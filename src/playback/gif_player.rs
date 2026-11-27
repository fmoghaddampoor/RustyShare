use image::codecs::gif::GifDecoder;
use image::{AnimationDecoder, RgbaImage};
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

/// Single decoded frame of an animated GIF with its display duration in seconds.
#[derive(Debug, Clone)]
pub struct GifFrameData {
    pub image: RgbaImage,
    pub delay_secs: f64,
}

/// Built-in animated GIF decoder and frame-accurate replayer.
pub struct GifPlayer {
    frames: Vec<GifFrameData>,
    cumulative_secs: Vec<f64>,
    total_duration_secs: f64,
    current_index: usize,
    frame_timer_secs: f64,
    pub is_playing: bool,
    pub looping: bool,
    pub speed: f32,
}

impl GifPlayer {
    /// Loads and decodes all frames of an animated GIF from `path`.
    pub fn load(path: &Path) -> Result<Self, String> {
        let file = File::open(path)
            .map_err(|err| format!("Failed to open GIF {}: {err}", path.display()))?;
        let reader = BufReader::new(file);
        let decoder = GifDecoder::new(reader)
            .map_err(|err| format!("Failed to decode GIF header {}: {err}", path.display()))?;
        let raw_frames = decoder
            .into_frames()
            .collect_frames()
            .map_err(|err| format!("Failed to decode GIF frames {}: {err}", path.display()))?;

        if raw_frames.is_empty() {
            return Err("GIF contains zero frames".to_string());
        }

        let mut frames = Vec::with_capacity(raw_frames.len());
        let mut cumulative_secs = Vec::with_capacity(raw_frames.len());
        let mut running = 0.0f64;

        for frame in raw_frames {
            let (num, den) = frame.delay().numer_denom_ms();
            let ms = if den == 0 {
                100.0
            } else {
                (num as f64) / (den as f64)
            };
            let delay_secs = (ms / 1000.0).max(0.02);
            cumulative_secs.push(running);
            running += delay_secs;
            frames.push(GifFrameData {
                image: frame.into_buffer(),
                delay_secs,
            });
        }

        Ok(Self {
            frames,
            cumulative_secs,
            total_duration_secs: running.max(0.02),
            current_index: 0,
            frame_timer_secs: 0.0,
            is_playing: true,
            looping: true,
            speed: 1.0,
        })
    }

    /// Advances playback by `dt_secs`; returns true if the visible frame index changed.
    pub fn tick(&mut self, dt_secs: f64) -> bool {
        if !self.is_playing || self.frames.len() <= 1 {
            return false;
        }
        let scaled_dt = dt_secs.max(0.0) * (self.speed.clamp(0.25, 4.0) as f64);
        self.frame_timer_secs += scaled_dt;

        let mut changed = false;
        while self.frame_timer_secs >= self.frames[self.current_index].delay_secs {
            self.frame_timer_secs -= self.frames[self.current_index].delay_secs;
            if self.current_index + 1 < self.frames.len() {
                self.current_index += 1;
                changed = true;
            } else if self.looping {
                self.current_index = 0;
                changed = true;
            } else {
                self.is_playing = false;
                self.frame_timer_secs = 0.0;
                break;
            }
        }
        changed
    }

    /// Toggles between playing and paused.
    pub fn toggle_play(&mut self) {
        if !self.is_playing && self.current_index + 1 >= self.frames.len() && !self.looping {
            self.current_index = 0;
            self.frame_timer_secs = 0.0;
        }
        self.is_playing = !self.is_playing;
    }

    /// Restarts playback from frame 0.
    pub fn restart(&mut self) {
        self.current_index = 0;
        self.frame_timer_secs = 0.0;
        self.is_playing = true;
    }

    /// Seeks to an exact frame index.
    pub fn seek_frame(&mut self, index: usize) {
        if self.frames.is_empty() {
            return;
        }
        self.current_index = index.min(self.frames.len() - 1);
        self.frame_timer_secs = 0.0;
    }

    /// Returns the currently displayed RGBA frame.
    pub fn current_frame(&self) -> &RgbaImage {
        &self.frames[self.current_index].image
    }

    /// Returns the zero-based current frame index.
    pub fn current_frame_index(&self) -> usize {
        self.current_index
    }

    /// Returns total decoded frame count.
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// Returns approximate elapsed playback time in seconds.
    pub fn elapsed_secs(&self) -> f64 {
        self.cumulative_secs
            .get(self.current_index)
            .copied()
            .unwrap_or(0.0)
            + self.frame_timer_secs
    }

    /// Returns total animation duration in seconds.
    pub fn total_duration_secs(&self) -> f64 {
        self.total_duration_secs
    }

    /// Returns frame dimensions `(width, height)`.
    pub fn dimensions(&self) -> (u32, u32) {
        let img = self.current_frame();
        (img.width(), img.height())
    }
}