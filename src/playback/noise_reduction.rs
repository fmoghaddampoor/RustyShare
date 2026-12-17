use crate::audio::{AUDIO_CHANNELS, AUDIO_SAMPLE_RATE};

const CHANNELS: usize = AUDIO_CHANNELS as usize;
const PCM_SCALE: f32 = 32768.0;
const MIN_GAIN: f32 = 0.22;

/// A high-pass filter followed by a stereo-linked downward expander.
pub(super) struct NoiseReduction {
    previous_input: [f32; CHANNELS],
    previous_output: [f32; CHANNELS],
    high_pass: f32,
    envelope: f32,
    decay: f32,
    attack: f32,
    release: f32,
    gain: f32,
}

impl NoiseReduction {
    pub(super) fn new() -> Self {
        let sample_rate = AUDIO_SAMPLE_RATE as f32;
        let response = |seconds: f32| 1.0 - (-1.0 / (sample_rate * seconds)).exp();
        Self {
            previous_input: [0.0; CHANNELS],
            previous_output: [0.0; CHANNELS],
            high_pass: (-std::f32::consts::TAU * 80.0 / sample_rate).exp(),
            envelope: 0.0,
            decay: 1.0 - response(0.040),
            attack: response(0.002),
            release: response(0.035),
            gain: MIN_GAIN,
        }
    }

    pub(super) fn process(&mut self, samples: &[i16], output: &mut Vec<i16>) {
        output.clear();
        for frame in samples.chunks_exact(CHANNELS) {
            let mut peak = 0.0_f32;
            for (channel, &sample) in frame.iter().enumerate() {
                let input = f32::from(sample) / PCM_SCALE;
                let filtered = self.high_pass
                    * (self.previous_output[channel] + input - self.previous_input[channel]);
                self.previous_input[channel] = input;
                self.previous_output[channel] = filtered;
                peak = peak.max(filtered.abs());
            }
            self.envelope = peak.max(self.envelope * self.decay);
            // Open smoothly between roughly -42 dBFS and -30 dBFS.
            let knee = ((self.envelope - 0.008) / 0.024).clamp(0.0, 1.0);
            let target = MIN_GAIN + knee * (1.0 - MIN_GAIN);
            let rate = if target > self.gain { self.attack } else { self.release };
            self.gain += (target - self.gain) * rate;
            output.extend(self.previous_output.map(|sample| {
                (sample * self.gain * PCM_SCALE).round() as i16
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attenuates_quiet_noise_and_rumble_while_passing_louder_audio() {
        let peak_ratio = |frequency: f32, amplitude: f32| {
            let input: Vec<_> = (0..AUDIO_SAMPLE_RATE / 4)
                .flat_map(|frame| {
                    let phase = std::f32::consts::TAU * frequency * frame as f32 / AUDIO_SAMPLE_RATE as f32;
                    [(amplitude * phase.sin()) as i16; CHANNELS]
                })
                .collect();
            let mut filtered = Vec::new();
            NoiseReduction::new().process(&input, &mut filtered);
            assert_eq!(filtered.len(), input.len());
            let peak = filtered[filtered.len() / 2..]
                .iter().map(|sample| f32::from(*sample).abs()).fold(0.0, f32::max);
            peak / amplitude
        };
        assert!(peak_ratio(1000.0, 180.0) < 0.30);
        assert!(peak_ratio(30.0, 10_000.0) < 0.40);
        assert!(peak_ratio(1000.0, 10_000.0) > 0.95);
    }
}
