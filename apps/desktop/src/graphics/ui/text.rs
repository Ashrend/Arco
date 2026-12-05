use ab_glyph::{Font, FontRef, ScaleFont};
use arcade_presentation::ui::FontLocale;
use fontdue::Metrics;
use std::io;

const COLLECTION: &[u8] = include_bytes!("../../../../../assets/fonts/NotoSansCJK-Regular.ttc");
const LATIN: &[u8] =
    include_bytes!("../../../../../assets/skins/Arcade-Go/Fonts/NotoSans-Regular.ttf");

/// All CJK faces borrow the same immutable collection. Only visible glyphs are rasterized.
pub(super) struct DesktopFonts {
    simplified: FontRef<'static>,
    hong_kong: FontRef<'static>,
    japanese: FontRef<'static>,
    english: FontRef<'static>,
}
impl DesktopFonts {
    pub fn load() -> io::Result<Self> {
        let face =
            |index| FontRef::try_from_slice_and_index(COLLECTION, index).map_err(io::Error::other);
        Ok(Self {
            simplified: face(2)?,
            hong_kong: face(4)?,
            japanese: face(0)?,
            english: FontRef::try_from_slice(LATIN).map_err(io::Error::other)?,
        })
    }
    fn face(&self, locale: FontLocale) -> &FontRef<'static> {
        match locale {
            FontLocale::ZhCn => &self.simplified,
            FontLocale::ZhHk => &self.hong_kong,
            FontLocale::JaJp => &self.japanese,
            FontLocale::EnUs => &self.english,
        }
    }
    pub fn line_bounds(&self, locale: FontLocale, size: u16) -> [f32; 2] {
        let face = self.face(locale);
        let scaled = face.as_scaled(em_scale(face, size));
        [-scaled.ascent(), -scaled.descent()]
    }

    pub fn rasterize(
        &self,
        locale: FontLocale,
        character: char,
        size: u16,
        semibold: bool,
    ) -> (Metrics, Vec<u8>) {
        let mut face = self.face(locale);
        let mut id = face.glyph_id(character);
        if id.0 == 0 {
            face = &self.simplified;
            id = face.glyph_id(character);
        }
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
        // Integrate small desktop glyphs over 2x2 samples on atlas misses. The stored tile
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

fn em_scale(face: &FontRef<'_>, size: u16) -> f32 {
    // ab_glyph scales by ascender-to-descender height. Convert the same em used by fontdue.
    f32::from(size) * face.height_unscaled()
        / face
            .units_per_em()
            .expect("bundled OpenType face has an em size")
}

pub(super) fn trim_ink(mut metrics: Metrics, coverage: Vec<u8>) -> (Metrics, Vec<u8>) {
    let width = metrics.width;
    let height = metrics.height;
    if width == 0 || height == 0 {
        return (metrics, coverage);
    }
    let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
    for (y, row) in coverage.chunks_exact(width).enumerate() {
        if let Some(first) = row.iter().position(|&alpha| alpha != 0) {
            left = left.min(first);
            right = right.max(row.iter().rposition(|&alpha| alpha != 0).unwrap() + 1);
            top = top.min(y);
            bottom = y + 1;
        }
    }
    if bottom == 0 {
        metrics.width = 0;
        metrics.height = 0;
        return (metrics, Vec::new());
    }
    if [left, top, right, bottom] == [0, 0, width, height] {
        return (metrics, coverage);
    }
    metrics.xmin += left as i32;
    metrics.ymin += (height - bottom) as i32;
    metrics.width = right - left;
    metrics.height = bottom - top;
    let ink = coverage
        .chunks_exact(width)
        .skip(top)
        .take(metrics.height)
        .flat_map(|row| &row[left..right])
        .copied()
        .collect();
    (metrics, ink)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semibold_expansion_preserves_stroke_centers() {
        let fonts = DesktopFonts::load().unwrap();
        for size in [8, 12, 16, 24, 32, 48] {
            for (locale, c) in [(FontLocale::EnUs, 'H'), (FontLocale::ZhCn, '口')] {
                let center = |semibold| {
                    let (metrics, coverage) = fonts.rasterize(locale, c, size, semibold);
                    let mut total = 0.;
                    let mut moment = 0.;
                    for (i, alpha) in coverage.into_iter().enumerate() {
                        let x = metrics.xmin as f32 + (i % metrics.width) as f32 + 0.5;
                        total += f32::from(alpha);
                        moment += x * f32::from(alpha);
                    }
                    (moment / total, total)
                };
                let (normal_center, normal_ink) = center(false);
                let (bold_center, bold_ink) = center(true);
                assert!(
                    (normal_center - bold_center).abs() <= 0.15,
                    "{c} at {size}px"
                );
                assert!(bold_ink > normal_ink, "{c} at {size}px");
            }
        }
    }

    #[test]
    fn uses_a_common_em_for_desktop_and_skin_digits() {
        let fonts = DesktopFonts::load().unwrap();
        let skin = fontdue::Font::from_bytes(LATIN, fontdue::FontSettings::default()).unwrap();
        let score = fontdue::Font::from_bytes(
            include_bytes!("../../../../../assets/skins/Arcade-Go/Fonts/Exo-Regular.ttf")
                .as_slice(),
            fontdue::FontSettings::default(),
        )
        .unwrap();
        for size in [5, 8, 16, 27, 48, 96] {
            for c in ['0', '5', 'H'] {
                let latin = fonts.rasterize(FontLocale::EnUs, c, size, false).0;
                for locale in [FontLocale::ZhCn, FontLocale::ZhHk, FontLocale::JaJp] {
                    let cjk = fonts.rasterize(locale, c, size, false).0;
                    assert!(
                        latin.height.abs_diff(cjk.height) as f32 <= 2. + f32::from(size) * 0.025
                    );
                }
                for face in [&skin, &score] {
                    let (metrics, coverage) = face.rasterize(c, f32::from(size));
                    let (metrics, _) = trim_ink(metrics, coverage);
                    assert!(
                        latin.height.abs_diff(metrics.height) as f32 <= 2. + f32::from(size) * 0.03
                    );
                }
            }
        }
    }

    #[test]
    fn four_locales_have_readable_glyphs_and_regional_forms() {
        let fonts = DesktopFonts::load().unwrap();
        for (locale, text) in [
            (FontLocale::ZhCn, "谱面简体设置"),
            (FontLocale::ZhHk, "譜面繁體香港粵語邨嘅"),
            (FontLocale::JaJp, "譜面設定ひらがなカタカナ"),
            (FontLocale::EnUs, "Editor Aa09"),
        ] {
            for c in text.chars().filter(|c| !c.is_whitespace()) {
                assert_ne!(fonts.face(locale).glyph_id(c).0, 0);
                let (_, regular) = fonts.rasterize(locale, c, 16, false);
                let (_, bold) = fonts.rasterize(locale, c, 16, true);
                assert!(regular.iter().any(|v| *v > 0));
                let reg_ink: u64 = regular.iter().map(|&v| u64::from(v)).sum();
                let bold_ink: u64 = bold.iter().map(|&v| u64::from(v)).sum();
                assert!(bold_ink > reg_ink, "semibold should add ink for '{c}'");
            }
        }
        for locale in [FontLocale::ZhCn, FontLocale::JaJp] {
            assert_ne!(
                fonts.rasterize(locale, '直', 36, false).1,
                fonts.rasterize(FontLocale::ZhHk, '直', 36, false).1
            );
        }
    }
}
