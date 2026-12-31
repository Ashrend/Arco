//! Preserve the default skin's song-info fallback independently of desktop settings.
use super::text::{em_scale, load_face, rasterize_outline, trim_ink};
use ab_glyph::{Font, FontVec, Glyph, PxScale, ScaleFont, point};
use fontdue::Metrics;
use std::io;

pub(super) struct HudFallback(Box<FontVec>);
impl HudFallback {
    pub fn load() -> io::Result<Self> {
        load_face("hud/SongInfoFallback.otf").map(Self)
    }
    pub fn line_bounds(&self, size: u16) -> [f32; 2] {
        let scaled = self.0.as_scaled(em_scale(&self.0, size));
        [-scaled.ascent(), -scaled.descent()]
    }
    pub fn rasterize_scaled(
        &self,
        character: char,
        size_x: u16,
        size_y: u16,
        semibold: bool,
        subpixel: u8,
    ) -> (Metrics, Vec<u8>) {
        let face = self.0.as_ref();
        let id = face.glyph_id(character);
        if !semibold {
            return rasterize_outline(face, id, size_x, size_y, subpixel, false, false);
        }
        let scale_x = em_scale(face, size_x);
        let scale_y = em_scale(face, size_y);
        let scale = PxScale {
            x: scale_x,
            y: scale_y,
        };
        let scaled = face.as_scaled(scale);
        let radius = (f32::from(size_x) * 0.018).min(0.5);
        let mut metrics = Metrics {
            advance_width: scaled.h_advance(id) + 2. * radius,
            ..Default::default()
        };
        let max_size = size_x.max(size_y);
        let samples = if max_size <= 48 { 4 } else { 2 };
        let factor = samples as f32;
        let Some(outline) = face.outline_glyph(Glyph {
            id,
            scale: PxScale {
                x: scale_x * factor,
                y: scale_y * factor,
            },
            position: point(f32::from(subpixel) * 0.25 * factor, 0.),
        }) else {
            return (metrics, Vec::new());
        };
        let bounds = outline.px_bounds();
        let sample_margin = (radius * factor).ceil().max(1.);
        let left = ((bounds.min.x - sample_margin) / factor).floor();
        let right = ((bounds.max.x + sample_margin) / factor).ceil();
        let top = (bounds.min.y / factor).floor();
        let bottom = (bounds.max.y / factor).ceil();
        metrics.xmin = left as i32;
        metrics.ymin = -(bottom as i32);
        metrics.width = (right - left) as usize;
        metrics.height = (bottom - top) as usize;
        if metrics.width == 0 || metrics.height == 0 {
            return (metrics, Vec::new());
        }
        let dx = (bounds.min.x - left * factor) as usize;
        let dy = (bounds.min.y - top * factor) as usize;
        let stride = metrics.width * samples;
        let mut mask = vec![0.; stride * metrics.height * samples];
        outline.draw(|x, y, coverage| {
            let col = dx + x as usize;
            let row = dy + y as usize;
            mask[row * stride + col] = coverage.clamp(0., 1.);
        });
        let span = (radius * factor).ceil() as usize;
        let blend = (radius * factor / span.max(1) as f32).clamp(0., 1.);
        let weights = [0.90, 1.10, 1.10, 0.90];
        let mut sums = vec![0.; metrics.width * metrics.height];
        for (y, row) in mask.chunks_exact(stride).enumerate() {
            let start = (y / samples) * metrics.width;
            let wy = if samples == 4 { weights[y % 4] } else { 1. };
            for (x, &coverage) in row.iter().enumerate() {
                // Expand both sides equally on the supersample grid before integrating.
                let mut neighbor = coverage;
                for step in 1..=span {
                    neighbor = neighbor
                        .max(row[x.saturating_sub(step)])
                        .max(row[(x + step).min(stride - 1)]);
                }
                let ink = coverage + (neighbor - coverage) * blend;
                let weight = if samples == 4 {
                    weights[x % 4] * wy
                } else {
                    1.
                };
                sums[start + x / samples] += ink * weight;
            }
        }
        let norm = 1. / (factor * factor);
        let coverage = sums
            .iter()
            .enumerate()
            .map(|(index, &sum)| {
                let x = index % metrics.width;
                let y = index / metrics.width;
                let center = sum * norm;
                let mut adjacent = 0.;
                for (col, row) in [
                    (x.saturating_sub(1), y),
                    ((x + 1).min(metrics.width - 1), y),
                    (x, y.saturating_sub(1)),
                    (x, (y + 1).min(metrics.height - 1)),
                ] {
                    adjacent += sums[row * metrics.width + col] * norm;
                }
                let strength = if samples == 4 { 0.13 } else { 0. };
                let sharpened = (center + strength * (center - adjacent * 0.25)).clamp(0., 1.);
                (sharpened * 255.).round() as u8
            })
            .collect();
        trim_ink(metrics, coverage)
    }
}
