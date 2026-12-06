use std::sync::Arc;

use arcade_chart::ChartTimeMs;
use arcade_playback::{
    ScrollMap,
    spectrum::{BINS, Spectrum},
};

use super::track::TRACK_END;

pub const SPECTRUM_BLOCK_ROWS: usize = 2048;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SpectrumStyle {
    pub centered: bool,
    pub floor_db: f32,
    pub gain_db: f32,
    pub opacity: f32,
}

impl Default for SpectrumStyle {
    fn default() -> Self {
        Self {
            centered: false,
            floor_db: arcade_playback::spectrum::DEFAULT_FLOOR_DB,
            gain_db: 0.,
            opacity: 0.65,
        }
    }
}

pub struct SpectrumLayer {
    pub data: Arc<Spectrum>,
    pub generation: u64,
    pub source_offset_ms: i64,
    pub style: SpectrumStyle,
}

/// An affine strip in world Z, sampling a single block of the source spectrogram.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpectrumSpan {
    pub block: usize,
    pub z: [f32; 2],
    pub v: [f32; 2],
}

pub struct TrackSpectrum<'a> {
    pub data: &'a Spectrum,
    pub generation: u64,
    pub style: SpectrumStyle,
    pub spans: &'a [SpectrumSpan],
    pub half_width: f32,
    pub after_surface: usize,
}

impl SpectrumLayer {
    pub(super) fn visible_spans(
        &self,
        scroll: &ScrollMap,
        now: ChartTimeMs,
        spans: &mut Vec<SpectrumSpan>,
    ) {
        spans.clear();
        let first = ChartTimeMs(self.source_offset_ms.saturating_neg());
        let last = ChartTimeMs(
            first
                .0
                .saturating_add(self.data.duration_ms().ceil() as i64),
        );
        let hop = self.data.hop_ms();
        let source_end = self.data.duration_ms() / hop;
        scroll.for_each_segment(first, last, |from, to| {
            let [near, far] = [-scroll.distance(now, from), -scroll.distance(now, to)];
            let delta = far - near;
            if delta == 0. {
                return;
            }
            let mut cuts = [(f64::from(TRACK_END) - near) / delta, -near / delta];
            if delta < 0. {
                cuts.swap(0, 1);
            }
            let low = cuts[0].max(0.);
            let high = cuts[1].min(1.);
            if high <= low {
                return;
            }
            let begin = from.0.saturating_sub(first.0) as f64 / hop;
            let length = to.0.saturating_sub(from.0) as f64 / hop;
            let mut row = begin + length * low;
            let end = (begin + length * high).min(source_end);
            while row < end {
                let block = row as usize / SPECTRUM_BLOCK_ROWS;
                let block_start = block * SPECTRUM_BLOCK_ROWS;
                let count = (self.data.levels().len() - block_start).min(SPECTRUM_BLOCK_ROWS);
                let next = end.min((block_start + SPECTRUM_BLOCK_ROWS) as f64);
                spans.push(SpectrumSpan {
                    block,
                    z: [row, next].map(|r| (near + delta * (r - begin) / length) as f32),
                    // One guard texel on each side and the half-texel center of row zero.
                    v: [row, next]
                        .map(|r| ((r - block_start as f64 + 1.5) / (count + 2) as f64) as f32),
                });
                row = next;
            }
        });
        // On overlapping reverse sections, earlier source time is composited last.
        spans.reverse();
    }
}

/// Append a block with its neighboring rows, so linear filtering is continuous at the seam.
pub fn spectrum_block(levels: &[[u8; BINS]], block: usize, out: &mut Vec<u8>) -> u32 {
    let start = block * SPECTRUM_BLOCK_ROWS;
    let end = (start + SPECTRUM_BLOCK_ROWS).min(levels.len());
    out.clear();
    out.extend_from_slice(&levels[start.saturating_sub(1)]);
    for row in &levels[start..end] {
        out.extend_from_slice(row);
    }
    out.extend_from_slice(&levels[end.min(levels.len() - 1)]);
    (end - start + 2) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcade_playback::{Timeline, spectrum::source_offset};

    #[test]
    fn texture_rows_align_to_the_scroll_integral_including_stops_reversals_and_seams() {
        let chart = arcade_aff::decode(b"AudioOffset:100\n-\ntiming(0,100,4);\ntiming(1000,200,4);\ntiming(2000,0,4);\ntiming(10000,-50,4);\n").unwrap().chart;
        let scroll_map = Timeline::for_aff(&chart);
        let scroll = scroll_map.scroll(None);
        let mut pcm = vec![0.; 12 * 48_000];
        pcm[48_000] = 1.;
        let layer = SpectrumLayer {
            data: Arc::new(Spectrum::analyze(&pcm, 1, 48_000, || false).unwrap()),
            generation: 1,
            source_offset_ms: source_offset(chart.audio_offset, 15),
            style: SpectrumStyle {
                centered: false,
                floor_db: -72.,
                gain_db: 0.,
                opacity: 0.65,
            },
        };
        let now = ChartTimeMs(500);
        let mut spans = Vec::new();
        layer.visible_spans(scroll, now, &mut spans);
        assert!(spans.iter().any(|span| span.block == 1));
        for (time, visible) in [
            (885, true),
            (1500, true),
            (7000, false),
            (10_500, true),
            (11_000, true),
        ] {
            let source_row = (time + 115) as f64 / layer.data.hop_ms();
            let mut covered = false;
            for span in &spans {
                let block_start = span.block * SPECTRUM_BLOCK_ROWS;
                let rows = (layer.data.levels().len() - block_start).min(SPECTRUM_BLOCK_ROWS) + 2;
                let target_v = ((source_row - block_start as f64 + 1.5) / rows as f64) as f32;
                if (span.v[0]..=span.v[1]).contains(&target_v) {
                    let k = (target_v - span.v[0]) / (span.v[1] - span.v[0]);
                    let z = span.z[0] + k * (span.z[1] - span.z[0]);
                    assert!((f64::from(z) + scroll.distance(now, ChartTimeMs(time))).abs() < 1e-4);
                    covered = true;
                }
            }
            assert_eq!(covered, visible, "chart time {time}");
        }
        let rows = [[0; BINS], [1; BINS], [2; BINS]].repeat(800);
        let mut a = Vec::new();
        let mut b = Vec::new();
        let height = spectrum_block(&rows, 0, &mut a) as usize;
        spectrum_block(&rows, 1, &mut b);
        assert_eq!(&a[(height - 2) * BINS..], &b[..2 * BINS]);
    }
}
