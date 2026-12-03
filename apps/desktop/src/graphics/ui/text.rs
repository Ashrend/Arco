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
    pub fn rasterize(&self, locale: FontLocale, character: char, size: u16) -> (Metrics, Vec<u8>) {
        let mut face = self.face(locale);
        let mut id = face.glyph_id(character);
        if id.0 == 0 {
            face = &self.simplified;
            id = face.glyph_id(character);
        }
        let scale = f32::from(size) * face.height_unscaled()
            / face
                .units_per_em()
                .expect("bundled OpenType face has an em size");
        let scaled = face.as_scaled(scale);
        let mut metrics = Metrics {
            advance_width: scaled.h_advance(id),
            ..Default::default()
        };
        // Integrate small desktop glyphs over 2x2 samples on atlas misses. The stored tile
        // retains its exact device-pixel dimensions and advance at every window scale.
        let samples = if size <= 24 { 2usize } else { 1 };
        let factor = samples as f32;
        let Some(outline) = face.outline_glyph(id.with_scale(scale * factor)) else {
            return (metrics, Vec::new());
        };
        let bounds = outline.px_bounds();
        let left = (bounds.min.x / factor).floor();
        let top = (bounds.min.y / factor).floor();
        let bottom = (bounds.max.y / factor).ceil();
        metrics.xmin = left as i32;
        metrics.ymin = -(bottom as i32);
        metrics.width = ((bounds.max.x / factor).ceil() - left) as usize;
        metrics.height = (bottom - top) as usize;
        let dx = (bounds.min.x - left * factor) as usize;
        let dy = (bounds.min.y - top * factor) as usize;
        let mut sums = vec![0.; metrics.width * metrics.height];
        outline.draw(|x, y, coverage| {
            let col = (dx + x as usize) / samples;
            let row = (dy + y as usize) / samples;
            sums[row * metrics.width + col] += coverage;
        });
        let coverage = sums
            .into_iter()
            .map(|sum| (sum * (255. / (factor * factor))).round() as u8)
            .collect();
        (metrics, coverage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
                assert!(fonts.rasterize(locale, c, 16).1.iter().any(|v| *v > 0));
            }
        }
        for locale in [FontLocale::ZhCn, FontLocale::JaJp] {
            assert_ne!(
                fonts.rasterize(locale, '直', 36).1,
                fonts.rasterize(FontLocale::ZhHk, '直', 36).1
            );
        }
    }
}
