use arcade_chart::ChartTimeMs;
use std::f32::consts::TAU;

mod magma;
pub use magma::MAGMA;

pub const BINS: usize = 256;
pub const MIN_HZ: f32 = 25.;
pub const MAX_HZ: f32 = 16_000.;
pub const MIN_DB: f32 = -96.;
pub const DEFAULT_FLOOR_DB: f32 = -72.;
pub const CEILING_DB: f32 = -6.;
const WINDOW: usize = 2048;
const BASS_WINDOW: usize = 4096;
const HOP: usize = 256;
const BASS_BLEND: [f32; 2] = [180., 320.];

#[derive(Clone, Copy, Default)]
pub struct SpectrumFrame {
    /// Power below 250 Hz, between 250 Hz and 2 kHz, and above 2 kHz.
    pub bands: [f32; 3],
    pub rms: f32,
    pub peak: f32,
    /// Position of the strongest PCM sample relative to the center of the hop.
    pub peak_offset_ms: f32,
    /// Positive spectral flux on the linear FFT axis, before visualization gain and tilt.
    pub flux: f32,
}

pub struct Spectrum {
    frames: Vec<SpectrumFrame>,
    levels: Vec<[u8; BINS]>,
    hop_ms: f64,
    duration_ms: f64,
}

/// The same offset convention as the playback clock: source = chart + both offsets.
pub fn source_offset(audio_offset: ChartTimeMs, global_offset: i32) -> i64 {
    audio_offset.0.saturating_add(i64::from(global_offset))
}

pub fn frequency_at(column: f32) -> f32 {
    MIN_HZ * (MAX_HZ / MIN_HZ).powf(column / (BINS - 1) as f32)
}

/// The same normalization and alpha transfer used by the track shader.
pub fn spectrogram_color(raw: f32, floor_db: f32, gain_db: f32, opacity: f32) -> [u8; 4] {
    if raw <= 0. {
        return [0; 4];
    }
    let db = MIN_DB * (1. - raw) + gain_db;
    let norm = ((db - floor_db) / (CEILING_DB - floor_db)).clamp(0., 1.);
    let index = norm * 255.;
    let left = index as usize;
    let right = (left + 1).min(255);
    let t = (norm / 0.22).min(1.);
    let alpha = t * t * (3. - 2. * t) * opacity;
    std::array::from_fn(|i| {
        if i == 3 {
            (alpha * 255.).round() as u8
        } else {
            (f32::from(MAGMA[left][i]) * (1. - index.fract())
                + f32::from(MAGMA[right][i]) * index.fract())
            .round() as u8
        }
    })
}

impl Spectrum {
    /// Samples both Hann transforms at the same centered timestamp, zero-padding the PCM edges.
    pub fn analyze(
        pcm: &[f32],
        channels: u16,
        rate: u32,
        cancelled: impl Fn() -> bool,
    ) -> Option<Self> {
        let channels = usize::from(channels);
        if rate < 1000 || channels == 0 || pcm.len() < channels {
            return None;
        }
        let sample_frames = pcm.len() / channels;
        let last_center = (sample_frames - 1 + HOP / 2) / HOP * HOP;
        let rows = last_center / HOP + 1;
        let mut frames = Vec::with_capacity(rows);
        let mut levels = Vec::with_capacity(rows);
        let mut short = Fft::new(WINDOW);
        let mut bass = Fft::new(BASS_WINDOW);
        let mut previous = vec![0.; WINDOW / 2 + 1];
        let spacing = rate as f32 / WINDOW as f32;
        let columns: [Column; BINS] = std::array::from_fn(|i| Column::new(i, rate));
        for center in (0..=last_center).step_by(HOP) {
            if cancelled() {
                return None;
            }
            let start = center.saturating_sub(HOP / 2);
            let end = (center + HOP / 2).min(sample_frames);
            let segment = &pcm[start * channels..end * channels];
            let mut frame = SpectrumFrame::default();
            let mut squares = 0.;
            for (i, &sample) in segment.iter().enumerate() {
                squares += sample * sample;
                if sample.abs() > frame.peak {
                    frame.peak = sample.abs();
                    frame.peak_offset_ms = ((start + i / channels) as f64 - center as f64) as f32
                        * 1000.
                        / rate as f32;
                }
            }
            frame.rms = (squares / segment.len() as f32).sqrt();
            short.power(pcm, channels, center);
            bass.power(pcm, channels, center);
            let mut flux = 0.;
            for (i, (&power, old)) in short.power.iter().zip(&mut previous).enumerate() {
                let hz = i as f32 * spacing;
                let band = usize::from(hz >= 250.) + usize::from(hz >= 2000.);
                let edge = if i == 0 || i == WINDOW / 2 { 0.5 } else { 1. };
                // Hann's coherent magnitude and its equivalent noise bandwidth are distinct.
                frame.bands[band] += power * edge / 3.;
                let amplitude = power.sqrt();
                flux += (amplitude - *old).max(0.).powi(2) * edge / 3.;
                *old = amplitude;
            }
            if center != 0 {
                frame.flux = flux.sqrt();
            }
            short.log_power();
            bass.log_power();
            levels.push(columns.map(|column| column.level(&short.power, &bass.power)));
            frames.push(frame);
        }
        Some(Self {
            frames,
            levels,
            hop_ms: 1000. * HOP as f64 / f64::from(rate),
            duration_ms: 1000. * sample_frames as f64 / f64::from(rate),
        })
    }

    pub fn levels(&self) -> &[[u8; BINS]] {
        &self.levels
    }
    pub fn hop_ms(&self) -> f64 {
        self.hop_ms
    }
    pub fn duration_ms(&self) -> f64 {
        self.duration_ms
    }

    pub fn window(
        &self,
        start_ms: f64,
        end_ms: f64,
    ) -> impl Iterator<Item = (f64, &SpectrumFrame)> {
        let index = |ms: f64| ((ms / self.hop_ms).ceil() as usize).min(self.frames.len());
        let start = index(start_ms);
        let end = index(end_ms).max(start);
        self.frames[start..end]
            .iter()
            .enumerate()
            .map(move |(i, frame)| ((start + i) as f64 * self.hop_ms, frame))
    }

    /// Bilinear sampling of the stored dB values, with the same texel centers as the GPU.
    pub fn sample_level(&self, ms: f64, frequency: f32) -> f32 {
        if !(0.0..=self.duration_ms).contains(&ms) {
            return 0.;
        }
        let row = (ms / self.hop_ms).min((self.levels.len() - 1) as f64);
        let x = frequency.clamp(0., 1.) * (BINS - 1) as f32;
        let read = |i: usize| {
            let values = &self.levels[i.min(self.levels.len() - 1)];
            let l = x as usize;
            f32::from(values[l]) * (1. - x.fract())
                + f32::from(values[(l + 1).min(BINS - 1)]) * x.fract()
        };
        let y = row.fract() as f32;
        (read(row as usize) * (1. - y) + read(row as usize + 1) * y) / 255.
    }
}

#[derive(Clone, Copy)]
struct Column {
    hz: f32,
    bin: f32,
    interval: [f32; 2],
    bass_mix: f32,
    tilt_db: f32,
}

impl Column {
    fn new(i: usize, rate: u32) -> Self {
        let hz = frequency_at(i as f32);
        let scale = WINDOW as f32 / rate as f32;
        Self {
            hz,
            bin: hz * scale,
            interval: [
                frequency_at(i as f32 - 0.5) * scale,
                frequency_at(i as f32 + 0.5) * scale,
            ],
            bass_mix: ((BASS_BLEND[1] - hz) / (BASS_BLEND[1] - BASS_BLEND[0])).clamp(0., 1.),
            tilt_db: 3.5 * (hz / 1000.).log2(),
        }
    }

    fn level(self, short: &[f32], bass: &[f32]) -> u8 {
        if self.bin > (short.len() - 1) as f32 {
            return 0;
        }
        let mut db = interpolate(short, self.bin);
        if self.hz >= BASS_BLEND[1] {
            let [low, high] = self.interval.map(|bin| bin.min((short.len() - 1) as f32));
            db = db
                .max(interpolate(short, low))
                .max(interpolate(short, high));
            for i in low.floor() as usize..=high.ceil() as usize {
                if (low..=high).contains(&(i as f32)) {
                    db = db.max(short[i]);
                }
                if let Some([center, slope, curve]) = peak_curve(short, i) {
                    let x = -slope / curve;
                    if (low..=high).contains(&(i as f32 + x)) {
                        db = db.max(center + x * (slope + x * curve * 0.5));
                    }
                }
            }
        }
        if self.bass_mix > 0. {
            let low = interpolate(bass, self.bin * (BASS_WINDOW / WINDOW) as f32);
            db += (low - db) * self.bass_mix;
        }
        (((db + self.tilt_db - MIN_DB) / -MIN_DB).clamp(0., 1.) * 255.).round() as u8
    }
}

fn interpolate(db: &[f32], bin: f32) -> f32 {
    let i = bin as usize;
    let a = db[i];
    let b = db[(i + 1).min(db.len() - 1)];
    let t = bin.fract();
    // A Hann main lobe is approximately quadratic in dB. Refine its sub-bin peak, while
    // interpolating monotonically elsewhere so valleys and the Nyquist boundary don't ring.
    let peak = if a >= b { i } else { i + 1 };
    if let Some([center, slope, curve]) = peak_curve(db, peak) {
        let x = bin - peak as f32;
        return center + x * (slope + x * curve * 0.5);
    }
    a + t * (b - a)
}

fn peak_curve(db: &[f32], i: usize) -> Option<[f32; 3]> {
    let left = *db.get(i.checked_sub(1)?)?;
    let right = *db.get(i + 1)?;
    let center = db[i];
    (center > left && center > right).then_some([
        center,
        0.5 * (right - left),
        left + right - 2. * center,
    ])
}

struct Fft {
    window: Vec<f32>,
    reversed: Vec<usize>,
    twiddles: Vec<(f32, f32)>,
    data: Vec<(f32, f32)>,
    power: Vec<f32>,
}

impl Fft {
    fn new(size: usize) -> Self {
        Self {
            window: (0..size)
                .map(|i| 0.5 - 0.5 * (TAU * i as f32 / size as f32).cos())
                .collect(),
            reversed: (0..size)
                .map(|i| i.reverse_bits() >> (usize::BITS - size.ilog2()))
                .collect(),
            twiddles: (0..size / 2)
                .map(|i| {
                    let (sin, cos) = (-TAU * i as f32 / size as f32).sin_cos();
                    (cos, sin)
                })
                .collect(),
            data: vec![(0., 0.); size],
            power: vec![0.; size / 2 + 1],
        }
    }

    fn power(&mut self, pcm: &[f32], channels: usize, center: usize) {
        let size = self.data.len();
        let scale = (4. / size as f32).powi(2) / channels as f32;
        self.power.fill(0.);
        // Pack consecutive real channels into the real and imaginary components. The
        // conjugate pair's mean power is |L|² + |R|², including for anti-phase stereo.
        for channel in (0..channels).step_by(2) {
            for (bin, &sample) in self.data.iter_mut().zip(&self.reversed) {
                let input = (center + sample)
                    .checked_sub(size / 2)
                    .and_then(|i| pcm.get(i * channels..(i + 1) * channels));
                let l = input.map_or(0., |frame| frame[channel]);
                let r = input
                    .and_then(|frame| frame.get(channel + 1))
                    .copied()
                    .unwrap_or(0.);
                *bin = (l * self.window[sample], r * self.window[sample]);
            }
            self.transform();
            for (i, power) in self.power.iter_mut().enumerate() {
                let (r, im) = self.data[i];
                let (mr, mi) = self.data[(size - i) % size];
                *power += (r * r + im * im + mr * mr + mi * mi) * (0.5 * scale);
            }
        }
    }

    fn log_power(&mut self) {
        for power in &mut self.power {
            *power = 10. * power.max(1e-14).log10();
        }
    }

    fn transform(&mut self) {
        let length = self.data.len();
        for stage in 1..=length.ilog2() {
            let size = 1 << stage;
            let stride = length / size;
            for chunk in self.data.chunks_exact_mut(size) {
                let (left, right) = chunk.split_at_mut(size / 2);
                for (i, (a, b)) in left.iter_mut().zip(right).enumerate() {
                    let (wr, wi) = self.twiddles[i * stride];
                    let re = b.0 * wr - b.1 * wi;
                    let im = b.0 * wi + b.1 * wr;
                    *b = (a.0 - re, a.1 - im);
                    *a = (a.0 + re, a.1 + im);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracks_logarithmic_peaks_and_preserves_stereo_power() {
        for rate in [44_100, 48_000] {
            for (band, hz) in [100., 1000., 8000.].into_iter().enumerate() {
                let signal: Vec<_> = (0..8192)
                    .flat_map(|i| {
                        let value = (TAU * hz * i as f32 / rate as f32).sin() * 0.25;
                        [value, -value]
                    })
                    .collect();
                let spectrum = Spectrum::analyze(&signal, 2, rate, || false).unwrap();
                let row = &spectrum.levels[16];
                let expected = ((hz / MIN_HZ).ln() / (MAX_HZ / MIN_HZ).ln() * (BINS - 1) as f32)
                    .round() as usize;
                let strongest = *row.iter().max().unwrap();
                assert!(
                    row[expected - 1..=expected + 1].contains(&strongest),
                    "{hz} Hz at {rate} Hz: expected {expected}, max {:?}",
                    row.iter().position(|&val| val == strongest)
                );
                let db = MIN_DB + f32::from(strongest) / 255. * -MIN_DB;
                let target = 20. * 0.25_f32.log10() + 3.5 * (hz / 1000.).log2();
                assert!((db - target).abs() < 0.8, "{hz} Hz: {db} dB vs {target} dB");
                let frame = spectrum.frames[16];
                assert!(frame.bands[band] > 0.03);
                assert!(frame.bands.iter().sum::<f32>() - frame.bands[band] < 0.001);
                assert!((frame.rms - 0.25 / 2_f32.sqrt()).abs() < 0.02);
            }
        }
    }

    #[test]
    fn pulse_peak_aligns_and_silent_rows_are_transparent() {
        let mut pcm = vec![0.; 96_000];
        pcm[48_000] = 1.;
        let spectrum = Spectrum::analyze(&pcm, 1, 48_000, || false).unwrap();
        let energy = |row: &[u8; BINS]| row[128..].iter().map(|&x| u32::from(x)).sum::<u32>();
        let (row, _) = spectrum
            .levels()
            .iter()
            .enumerate()
            .max_by_key(|(_, values)| energy(values))
            .unwrap();
        assert!((row as f64 * spectrum.hop_ms() - 1000.).abs() <= 6.);
        let (time, frame) = spectrum
            .window(980., 1024.)
            .max_by(|a, b| a.1.peak.total_cmp(&b.1.peak))
            .unwrap();
        assert!((time + f64::from(frame.peak_offset_ms) - 1000.).abs() < 1e-5);
        assert_eq!(spectrum.sample_level(500., 0.5), 0.);
        for db in [-84., -72., -42.] {
            assert_eq!(spectrogram_color(0., db, 0., 0.65)[3], 0);
            assert_eq!(spectrogram_color(0., db, 18., 0.95)[3], 0);
        }
        assert!(Spectrum::analyze(&pcm, 1, 48_000, || true).is_none());
    }
}
