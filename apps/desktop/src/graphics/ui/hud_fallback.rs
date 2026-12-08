//! Preserve the default skin's song-info fallback independently of desktop settings.
use super::text::{em_scale, trim_ink};
use ab_glyph::{Font, FontRef, ScaleFont};
use fontdue::Metrics;
use std::io;

pub(super) struct HudFallback(FontRef<'static>);
impl HudFallback {
    pub fn load() -> io::Result<Self> {
        FontRef::try_from_slice(include_bytes!(
            "../../../../../assets/hud/SongInfoFallback.otf"
        ))
        .map(Self)
        .map_err(io::Error::other)
    }
    pub fn line_bounds(&self, size: u16) -> [f32; 2] {
        let scaled = self.0.as_scaled(em_scale(&self.0, size));
        [-scaled.ascent(), -scaled.descent()]
    }
    pub fn rasterize(&self, character: char, size: u16, semibold: bool) -> (Metrics, Vec<u8>) {
        let face = &self.0;
        let id = face.glyph_id(character);
        let scale = em_scale(face, size);
        let scaled = face.as_scaled(scale);
        let radius = if semibold {
            (f32::from(size) * 0.018).min(0.5)
        } else {
            0.
        };
        let mut metrics = Metrics {
            advance_width: scaled.h_advance(id) + 2. * radius,
            ..Default::default()
        };
        // Integrate small HUD glyphs over 2x2 samples on atlas misses. The stored tile
        // retains its exact device-pixel dimensions and advance at every window scale.
        let samples = if size <= 24 || semibold { 2 } else { 1 };
        let factor = samples as f32;
        let Some(outline) = face.outline_glyph(id.with_scale(scale * factor)) else {
            return (metrics, Vec::new());
        };
        let bounds = outline.px_bounds();
        let sample_margin = if semibold { 1. } else { 0. };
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
        let mut sums = vec![0.; metrics.width * metrics.height];
        for (y, row) in mask.chunks_exact(stride).enumerate() {
            let start = (y / samples) * metrics.width;
            for (x, &coverage) in row.iter().enumerate() {
                // Expand both sides equally on the supersample grid before integrating.
                let mut ink = coverage;
                if semibold {
                    let left = row[x.saturating_sub(1)];
                    let right = row[(x + 1).min(stride - 1)];
                    ink += (ink.max(left).max(right) - ink) * radius * factor;
                }
                sums[start + x / samples] += ink;
            }
        }
        let norm = 255. / (factor * factor);
        let coverage = sums
            .into_iter()
            .map(|sum| (sum * norm).round() as u8)
            .collect();
        trim_ink(metrics, coverage)
    }
}
