use arcade_playback::PlaybackRate;
use std::collections::VecDeque;

/// Streaming waveform-similarity overlap-add. Both channels use the same analysis window
/// so stereo transients stay aligned. At full speed the decoder bypasses this stage.
pub(super) struct Stretch<I> {
    input: I,
    channels: usize,
    hop: usize,
    search: usize,
    rate: PlaybackRate,
    window: VecDeque<f32>,
    base: usize,
    hop_index: u64,
    tail: Vec<f32>,
    grain: Vec<f32>,
    index: usize,
}

impl<I: Iterator<Item = f32>> Stretch<I> {
    pub fn new(input: I, channels: usize, hz: u32, rate: PlaybackRate) -> Self {
        let hop = (hz as usize / 50).max(1);
        Self {
            input,
            channels,
            hop,
            search: hop / 2,
            rate,
            window: VecDeque::new(),
            base: 0,
            hop_index: 0,
            tail: vec![0.; hop * channels],
            grain: vec![0.; hop * channels],
            index: hop * channels,
        }
    }

    fn grain(&mut self) {
        let nominal =
            (self.hop_index * self.hop as u64 * u64::from(self.rate.percent()) / 100) as usize;
        let low = nominal.saturating_sub(self.search);
        self.window.drain(..((low - self.base) * self.channels));
        self.base = low;
        let last = nominal + self.search - low;
        let needed = (last + 2 * self.hop) * self.channels;
        while self.window.len() < needed {
            self.window.push_back(self.input.next().unwrap_or(0.));
        }
        let mut best = nominal - low;
        if self.hop_index > 0 {
            let mut best_score = f64::NEG_INFINITY;
            for offset in (0..=last).step_by(2) {
                let mut dot = 0.;
                let mut power = 0.;
                for frame in (0..self.hop).step_by(8) {
                    let i = frame * self.channels;
                    for channel in 0..self.channels {
                        let a = f64::from(self.tail[i + channel]);
                        let b = f64::from(self.window[offset * self.channels + i + channel]);
                        dot += a * b;
                        power += b * b;
                    }
                }
                let score = dot / (power + 1e-12).sqrt();
                let nominal_offset = nominal - low;
                if score > best_score
                    || (score == best_score
                        && offset.abs_diff(nominal_offset) < best.abs_diff(nominal_offset))
                {
                    best = offset;
                    best_score = score;
                }
            }
        }
        let start = best * self.channels;
        for i in 0..self.grain.len() {
            let weight = if self.hop_index == 0 {
                1.
            } else {
                (i / self.channels) as f32 / self.hop as f32
            };
            self.grain[i] = self.tail[i] * (1. - weight) + self.window[start + i] * weight;
            self.tail[i] = self.window[start + self.grain.len() + i];
        }
        self.hop_index += 1;
        self.index = 0;
    }
}
impl<I: Iterator<Item = f32>> Iterator for Stretch<I> {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.rate == PlaybackRate::Full {
            return self.input.next();
        }
        if self.index == self.grain.len() {
            self.grain();
        }
        let sample = self.grain[self.index];
        self.index += 1;
        Some(sample)
    }
}
