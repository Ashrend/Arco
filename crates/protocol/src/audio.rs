use arcade_chart::{Chart, ChartTimeMs, EventKind};
use arcade_playback::{
    PlaybackRate, Step, Timeline,
    spectrum::{BINS, MAX_HZ, MIN_HZ, Spectrum, source_offset, spectrogram_color},
};
use arcade_presentation::playfield::SpectrumStyle;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    render::{Canvas, encode_rgba_png},
    spatial::snap_time,
};

#[cfg(test)]
#[path = "audio_checks.rs"]
mod checks;

pub(crate) const GUIDE: &str = "# Audio-guided charting\n\n\
1. Call `audio_info` to check the source, offsets, and whether spectrum data is ready. Use signed chart milliseconds for all windows. The end is exclusive.\n\
2. Call `audio_clip` on a short window to hear the music. Use `rate: 0.75` or `0.5` for closely spaced hits and `include_spectrogram_png: true` to see beats and note markers.\n\
3. Call `audio_analyze_window` to locate attacks, compare low/mid/high energy, and get snap candidates. A positive `nearest_note_delta_ms` means the note is later than the attack. Confirm suggested timing by listening.\n\
4. Use `transaction_propose`, then compare the same window with `mix_hitsounds: true, include_staging: true`. Use `include_staging: false` for the current chart or `mix_hitsounds: false` for music alone. Listening leaves the proposal pending.\n\n\
MCP `2025-03-26` delivers WAV as native audio. For `2024-11-05`, request the PNG to inspect the clip visually.";

#[derive(Clone, Debug, Serialize)]
pub struct AudioInfo {
    pub sample_rate: u32,
    pub channels: u16,
    pub duration_ms: u64,
    pub source_label: String,
    pub audio_offset_ms: i64,
    pub global_offset_ms: i32,
    pub has_hitsounds: bool,
    pub has_spectrum: bool,
}

impl AudioInfo {
    pub fn source_offset_ms(&self) -> i64 {
        source_offset(ChartTimeMs(self.audio_offset_ms), self.global_offset_ms)
    }
}

/// A read-only snapshot of the host audio. The chart passed to `clip` includes the requested
/// pending edits. The clip uses signed chart time and zero-fills outside the source audio.
pub trait AudioProvider: Send + Sync {
    fn info(&self, chart: &Chart) -> AudioInfo;
    fn clip(
        &self,
        chart: &Chart,
        timeline: &Timeline,
        request: ClipRequest,
    ) -> Result<PcmClip, String>;
    fn spectrum(&self) -> Option<&Spectrum>;
    fn spectrum_style(&self) -> SpectrumStyle {
        SpectrumStyle::default()
    }
}

#[derive(Clone, Copy, Deserialize)]
pub struct ClipRequest {
    pub start_ms: i32,
    pub end_ms: i32,
    #[serde(default)]
    pub mix_hitsounds: bool,
    #[serde(default = "yes")]
    pub include_staging: bool,
    #[serde(default = "music_gain")]
    pub music_gain: f32,
    #[serde(default = "hitsound_gain")]
    pub hitsound_gain: f32,
    #[serde(default = "one")]
    pub rate: f32,
    #[serde(default = "sample_rate")]
    pub sample_rate: u32,
    #[serde(default = "yes")]
    pub mono: bool,
    #[serde(default)]
    pub include_spectrogram_png: bool,
}

fn yes() -> bool {
    true
}
fn music_gain() -> f32 {
    0.85
}
fn hitsound_gain() -> f32 {
    0.8
}
fn one() -> f32 {
    1.
}
fn sample_rate() -> u32 {
    16_000
}

impl ClipRequest {
    pub(crate) fn parse(value: &Value) -> Result<Self, String> {
        let request: Self = serde_json::from_value(value.clone()).map_err(|err| err.to_string())?;
        validate_window(request.start_ms, request.end_ms)?;
        request.playback_rate()?;
        if !(8000..=48_000).contains(&request.sample_rate) {
            return Err("sample_rate must be between 8000 and 48000".into());
        }
        if ![request.music_gain, request.hitsound_gain]
            .into_iter()
            .all(|gain| (0.0..=3.0).contains(&gain))
        {
            return Err("music_gain and hitsound_gain must be between 0 and 3".into());
        }
        Ok(request)
    }

    pub fn playback_rate(self) -> Result<PlaybackRate, String> {
        match self.rate {
            0.5 => Ok(PlaybackRate::Half),
            0.75 => Ok(PlaybackRate::ThreeQuarters),
            1.0 => Ok(PlaybackRate::Full),
            _ => Err("rate must be 0.5, 0.75, or 1.0".into()),
        }
    }
}

pub struct PcmClip {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Vec<f32>,
    pub mixed_hitsounds: usize,
}

/// Encode interleaved, resampled PCM into a little-endian RIFF/WAVE file.
pub fn encode_wav(pcm: &PcmClip) -> Result<Vec<u8>, String> {
    let channels = pcm.channels;
    if channels == 0
        || pcm.sample_rate == 0
        || !pcm.samples.len().is_multiple_of(usize::from(channels))
    {
        return Err("invalid PCM layout".into());
    }
    let bytes = u32::try_from(pcm.samples.len())
        .ok()
        .and_then(|len| len.checked_mul(2))
        .filter(|len| *len <= u32::MAX - 36)
        .ok_or("PCM exceeds the WAV size limit")?;
    let alignment = channels.checked_mul(2).ok_or("too many PCM channels")?;
    let bytes_per_second = pcm
        .sample_rate
        .checked_mul(u32::from(alignment))
        .ok_or("WAV rate overflow")?;
    let mut wav = Vec::with_capacity(44 + bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0");
    wav.extend_from_slice(&channels.to_le_bytes());
    wav.extend_from_slice(&pcm.sample_rate.to_le_bytes());
    wav.extend_from_slice(&bytes_per_second.to_le_bytes());
    wav.extend_from_slice(&alignment.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&bytes.to_le_bytes());
    for &sample in &pcm.samples {
        let sample = sample.clamp(-1., 1.);
        let quantized = (sample * if sample < 0. { 32768. } else { 32767. }).round() as i16;
        wav.extend_from_slice(&quantized.to_le_bytes());
    }
    Ok(wav)
}

pub(crate) fn levels(samples: &[f32]) -> (f64, f64) {
    let (peak, squares) = samples
        .iter()
        .fold((0.0_f64, 0.0), |(peak, square), &sample| {
            let x = f64::from(sample.clamp(-1., 1.));
            (peak.max(x.abs()), square + x * x)
        });
    (db(peak), db((squares / samples.len().max(1) as f64).sqrt()))
}

fn db(value: f64) -> f64 {
    20. * value.max(1e-6).log10()
}

#[derive(Deserialize)]
pub(crate) struct AnalysisRequest {
    start_ms: i32,
    end_ms: i32,
    sensitivity: Option<f32>,
    snap_subdivision: Option<u32>,
}

impl AnalysisRequest {
    pub(crate) fn parse(value: &Value) -> Result<Self, String> {
        let request: Self = serde_json::from_value(value.clone()).map_err(|err| err.to_string())?;
        validate_window(request.start_ms, request.end_ms)?;
        if request
            .sensitivity
            .is_some_and(|s| !(0.1..=4.).contains(&s))
        {
            return Err("sensitivity must be between 0.1 and 4".into());
        }
        if request
            .snap_subdivision
            .is_some_and(|n| !(1..=64).contains(&n))
        {
            return Err("snap_subdivision must be between 1 and 64".into());
        }
        Ok(request)
    }

    pub(crate) fn analyze(
        &self,
        spectrum: &Spectrum,
        offset: i64,
        chart: &Chart,
        timeline: &Timeline,
        density: f32,
    ) -> Value {
        let start = f64::from(self.start_ms) + offset as f64;
        let end = f64::from(self.end_ms) + offset as f64;
        let hop = spectrum.hop_ms();
        let threshold = 0.008 / self.sensitivity.unwrap_or(1.);
        let frames: Vec<_> = spectrum.window(start - hop * 2., end + hop).collect();
        let mut peaks: Vec<(usize, f32)> = Vec::new();
        let mut squares = 0.;
        let mut peak = 0.0_f32;
        let mut bands = [0.; 3];
        let mut previous = 0.;
        for (index, &(time, frame)) in frames.iter().enumerate() {
            let coverage = ((time + hop / 2.).min(end).min(spectrum.duration_ms())
                - (time - hop / 2.).max(start).max(0.))
            .max(0.);
            if coverage > 0. {
                squares += f64::from(frame.rms.powi(2)) * coverage;
                peak = peak.max(frame.peak);
                for (total, power) in bands.iter_mut().zip(frame.bands) {
                    *total += power * coverage as f32;
                }
            }
            let strength = (frame.rms - previous).max(0.) + frame.flux * 0.12;
            previous = frame.rms;
            let attack = time + f64::from(frame.peak_offset_ms);
            if !(start..end).contains(&attack) || strength < threshold {
                continue;
            }
            if let Some(last) = peaks.last_mut()
                && time - frames[last.0].0 < 32.
            {
                if strength > last.1 {
                    *last = (index, strength);
                }
            } else {
                peaks.push((index, strength));
            }
        }
        let notes = note_times(chart);
        let density = self.snap_subdivision.map_or(density, |n| n as f32);
        let onsets: Vec<_> = peaks
            .into_iter()
            .map(|(index, strength)| {
                let (source, frame) = frames[index];
                let time =
                    (source + f64::from(frame.peak_offset_ms) - offset as f64).round() as i64;
                json!({
                    "time_ms": time,
                    "strength": strength,
                    "band_ratios": band_ratios(frame.bands),
                    "snapped_ms": snap_time(timeline, None, time, density),
                    "nearest_note_delta_ms": nearest_note_delta(&notes, time),
                })
            })
            .collect();
        json!({
            "start_ms": self.start_ms,
            "end_ms": self.end_ms,
            "hop_ms": hop,
            "onsets": onsets,
            "rms_db": db((squares / (end - start)).sqrt()),
            "peak_db": db(f64::from(peak)),
            "band_ratios": band_ratios(bands),
        })
    }
}

fn validate_window(start: i32, end: i32) -> Result<(), String> {
    if !(1..=30_000).contains(&(i64::from(end) - i64::from(start))) {
        return Err("expected end_ms > start_ms with a window of at most 30000 ms".into());
    }
    Ok(())
}

fn band_ratios(bands: [f32; 3]) -> Value {
    let sum = bands.iter().sum::<f32>().max(f32::MIN_POSITIVE);
    json!({"low": bands[0] / sum, "mid": bands[1] / sum, "high": bands[2] / sum})
}

fn note_times(chart: &Chart) -> Vec<i64> {
    let mut notes = Vec::new();
    for (_, event) in chart.entries() {
        match &event.kind {
            EventKind::Tap(tap) => notes.push(tap.timing.0),
            EventKind::Hold(hold) => notes.push(hold.timing.0),
            EventKind::Arc(arc) => {
                notes.push(arc.spec.timing.0);
                notes.extend(arc.taps().iter().map(|tap| tap.timing.0));
            }
            _ => {}
        }
    }
    notes.sort_unstable();
    notes
}

fn nearest_note_delta(notes: &[i64], time: i64) -> Option<i64> {
    let index = notes.partition_point(|&note| note < time);
    [
        index.checked_sub(1).and_then(|i| notes.get(i)),
        notes.get(index),
    ]
    .into_iter()
    .flatten()
    .min_by_key(|&&note| note.abs_diff(time))
    .map(|note| note.saturating_sub(time))
}

pub(crate) fn spectrogram_png(
    spectrum: &Spectrum,
    style: SpectrumStyle,
    offset: i64,
    request: ClipRequest,
    chart: &Chart,
    timeline: &Timeline,
) -> Result<Vec<u8>, String> {
    const WIDTH: i32 = 768;
    const HEIGHT: i32 = 316;
    const LEFT: i32 = 52;
    const SPAN: i32 = WIDTH - LEFT - 20;
    const TOP: i32 = 25;
    const BOTTOM: i32 = TOP + BINS as i32;
    let start = f64::from(request.start_ms);
    let duration = f64::from(request.end_ms) - start;
    let x_at =
        |time: i64| LEFT + ((time as f64 - start) / duration * f64::from(SPAN - 1)).round() as i32;
    let mut canvas = Canvas::new(WIDTH as usize, HEIGHT as usize, [17, 20, 32, 255]);
    for px in 0..SPAN {
        let time = start + f64::from(px) / f64::from(SPAN - 1) * duration;
        for bin in 0..BINS {
            let level = spectrum.sample_level(time + offset as f64, bin as f32 / (BINS - 1) as f32);
            let color = spectrogram_color(level, style.floor_db, style.gain_db, style.opacity);
            canvas.blend_pixel(LEFT + px, BOTTOM - 1 - bin as i32, color);
        }
    }
    let scroll = timeline.scroll(None);
    let mut beat = ChartTimeMs(i64::from(request.start_ms) - 1);
    let end = ChartTimeMs(i64::from(request.end_ms));
    let mut previous_x = i32::MIN / 2;
    while let Some(next) = scroll
        .adjacent_grid_time(beat, end, Step::Beat, true)
        .filter(|next| *next < end)
    {
        beat = next;
        let x = x_at(beat.0);
        if x - previous_x >= 3 {
            canvas.fill_rect(x, TOP, 1, BOTTOM - TOP, [196, 210, 246, 110]);
            previous_x = x;
        }
    }
    for time in note_times(chart)
        .into_iter()
        .filter(|&time| (i64::from(request.start_ms)..end.0).contains(&time))
    {
        let x = x_at(time);
        canvas.fill_rect(x, TOP - 5, 1, BOTTOM - TOP + 5, [255, 183, 78, 160]);
        canvas.fill_rect(x - 1, TOP - 5, 3, 5, [255, 183, 78, 255]);
    }
    let ink = [220, 229, 246, 255];
    for (hz, label) in [
        (16_000., "16 KHZ"),
        (8000., "8 KHZ"),
        (1000., "1 KHZ"),
        (100., "100 HZ"),
        (25., "25 HZ"),
    ] {
        let bin = ((hz / MIN_HZ).ln() / (MAX_HZ / MIN_HZ).ln() * (BINS - 1) as f32).round() as i32;
        let y = BOTTOM - 1 - bin;
        canvas.fill_rect(LEFT - 5, y, 5, 1, ink);
        canvas.draw_text(6, (y - 3).clamp(TOP, BOTTOM - 7), label, 1, ink);
    }
    canvas.draw_text(LEFT, 7, "SPECTROGRAM / BEATS / NOTES", 1, ink);
    for i in 0..=6 {
        let time = (start + duration * f64::from(i) / 6.).round() as i64;
        let x = x_at(time);
        canvas.fill_rect(x, BOTTOM, 1, 6, ink);
        let label = format!("{time} MS");
        let width = label.len() as i32 * 6;
        canvas.draw_text(
            (x - width / 2).clamp(2, WIDTH - width - 2),
            BOTTOM + 12,
            &label,
            1,
            ink,
        );
    }
    encode_rgba_png(WIDTH as u32, HEIGHT as u32, &canvas.pixels)
}
