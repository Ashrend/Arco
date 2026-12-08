use ab_glyph::{Font, FontRef, Glyph, ScaleFont, point};
use arco_presentation::ui::FontLocale;
use fontdue::Metrics;
use std::io;

struct Family {
    regular: FontRef<'static>,
    semibold: FontRef<'static>,
}

impl Family {
    fn weight(&self, semibold: bool) -> &FontRef<'static> {
        if semibold {
            &self.semibold
        } else {
            &self.regular
        }
    }
}

macro_rules! family {
    ($name:literal, $ext:literal) => {{
        let load = FontRef::try_from_slice;
        Family {
            regular: load(include_bytes!(concat!(
                "../../../../../assets/fonts/",
                $name,
                "-Regular.",
                $ext
            )))
            .map_err(io::Error::other)?,
            semibold: load(include_bytes!(concat!(
                "../../../../../assets/fonts/",
                $name,
                "-SemiBold.",
                $ext
            )))
            .map_err(io::Error::other)?,
        }
    }};
}

pub(super) struct DesktopFonts {
    latin: Family,
    sc: Family,
    tc: Family,
    jp: Family,
}
impl DesktopFonts {
    pub fn load() -> io::Result<Self> {
        Ok(Self {
            latin: family!("Inter", "ttf"),
            sc: family!("IBMPlexSansSC", "otf"),
            tc: family!("IBMPlexSansTC", "otf"),
            jp: family!("IBMPlexSansJP", "otf"),
        })
    }
    fn regional(&self, locale: FontLocale) -> &Family {
        match locale {
            FontLocale::ZhCn | FontLocale::EnUs => &self.sc,
            FontLocale::ZhHk => &self.tc,
            FontLocale::JaJp => &self.jp,
        }
    }
    fn face(&self, locale: FontLocale, c: char, bold: bool) -> &FontRef<'static> {
        let latin = self.latin.weight(bold);
        if latin.glyph_id(c).0 != 0 {
            return latin;
        }
        let regional = self.regional(locale).weight(bold);
        if regional.glyph_id(c).0 != 0 {
            regional
        } else {
            self.sc.weight(bold)
        }
    }
    pub fn line_bounds(&self, locale: FontLocale, size: u16, bold: bool) -> [f32; 2] {
        let bounds = |family: &Family| {
            let face = family.weight(bold);
            let scaled = face.as_scaled(em_scale(face, size));
            [-scaled.ascent(), -scaled.descent()]
        };
        let a = bounds(&self.latin);
        let b = bounds(self.regional(locale));
        [a[0].min(b[0]), a[1].max(b[1])]
    }

    pub fn kern(
        &self,
        locale: FontLocale,
        left: char,
        right: char,
        size: u16,
        semibold: bool,
    ) -> f32 {
        let face = self.face(locale, left, semibold);
        if !std::ptr::eq(face, self.face(locale, right, semibold)) {
            return 0.;
        }
        face.as_scaled(em_scale(face, size))
            .kern(face.glyph_id(left), face.glyph_id(right))
    }

    pub fn rasterize(
        &self,
        locale: FontLocale,
        character: char,
        size: u16,
        semibold: bool,
        subpixel: u8,
    ) -> (Metrics, Vec<u8>) {
        let face = self.face(locale, character, semibold);
        let id = face.glyph_id(character);
        let scale = em_scale(face, size);
        let scaled = face.as_scaled(scale);
        let mut metrics = Metrics {
            advance_width: scaled.h_advance(id),
            ..Default::default()
        };
        let samples = if size <= 48 { 4 } else { 2 };
        let factor = samples as f32;
        let Some(outline) = face.outline_glyph(Glyph {
            id,
            scale: (scale * factor).into(),
            position: point(f32::from(subpixel) * 0.25 * factor, 0.),
        }) else {
            return (metrics, Vec::new());
        };
        let bounds = outline.px_bounds();
        let left = (bounds.min.x / factor).floor();
        let right = (bounds.max.x / factor).ceil();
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
        let mut sums = vec![0.; metrics.width * metrics.height];
        outline.draw(|x, y, coverage| {
            let col = (dx + x as usize) / samples;
            let row = (dy + y as usize) / samples;
            sums[row * metrics.width + col] += coverage.clamp(0., 1.);
        });
        let cff = !std::ptr::eq(face, self.latin.weight(semibold));
        let norm = 1. / (factor * factor);
        let coverage = sums
            .into_iter()
            .map(|sum| (stem_coverage(sum * norm, size, cff) * 255.).round() as u8)
            .collect();
        trim_ink(metrics, coverage)
    }
}

fn stem_coverage(coverage: f32, size: u16, cff: bool) -> f32 {
    let fade = ((32. - f32::from(size)) / 20.).clamp(0., 1.);
    let strength = if cff { 0.28 } else { 0.18 };
    coverage + strength * fade * fade * (3. - 2. * fade) * coverage * (1. - coverage)
}

pub(super) fn subpixel_x(x: f32) -> (f32, u8) {
    let pixel = x.floor();
    let phase = ((x - pixel) * 4.).round() as u8;
    if phase == 4 {
        (pixel + 1., 0)
    } else {
        (pixel, phase)
    }
}

pub(super) fn em_scale(face: &FontRef<'_>, size: u16) -> f32 {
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
    fn script_and_weight_select_the_face_even_when_multiple_fonts_cover_a_glyph() {
        let fonts = DesktopFonts::load().unwrap();
        for bold in [false, true] {
            for locale in FontLocale::ALL {
                assert!(std::ptr::eq(
                    fonts.face(locale, '7', bold),
                    fonts.latin.weight(bold)
                ));
            }
            for (locale, family) in [
                (FontLocale::ZhCn, &fonts.sc),
                (FontLocale::ZhHk, &fonts.tc),
                (FontLocale::JaJp, &fonts.jp),
            ] {
                assert!(std::ptr::eq(
                    fonts.face(locale, '直', bold),
                    family.weight(bold)
                ));
            }
            let missing = (0x4e00..0x9fff)
                .filter_map(char::from_u32)
                .find(|&c| {
                    fonts.tc.weight(bold).glyph_id(c).0 == 0
                        && fonts.sc.weight(bold).glyph_id(c).0 != 0
                })
                .unwrap();
            assert!(std::ptr::eq(
                fonts.face(FontLocale::ZhHk, missing, bold),
                fonts.sc.weight(bold)
            ));
            assert_eq!(
                fonts.rasterize(FontLocale::ZhHk, missing, 16, bold, 0).1,
                fonts.rasterize(FontLocale::ZhCn, missing, 16, bold, 0).1
            );
        }
    }

    #[test]
    fn regional_faces_and_real_weights_cover_mixed_ui_text() {
        let fonts = DesktopFonts::load().unwrap();
        for (locale, sample) in [
            (FontLocale::ZhCn, "谱面设置"),
            (FontLocale::ZhHk, "繁體設定"),
            (FontLocale::JaJp, "設定かな"),
            (FontLocale::EnUs, "English中文"),
        ] {
            for size in [12, 24, 36] {
                for c in sample.chars().chain("Ágj7".chars()) {
                    for bold in [false, true] {
                        assert_ne!(fonts.face(locale, c, bold).glyph_id(c).0, 0);
                        let (m, pixels) = fonts.rasterize(locale, c, size, bold, 0);
                        assert!(pixels.iter().any(|&v| v > 0));
                        assert_eq!(pixels.len(), m.width * m.height);
                        let [top, bottom] = fonts.line_bounds(locale, size, bold);
                        assert!(-(m.ymin + m.height as i32) as f32 >= top.floor());
                        assert!(-m.ymin as f32 <= bottom.ceil());
                        if c.is_ascii() {
                            assert_eq!(
                                pixels,
                                fonts.rasterize(FontLocale::EnUs, c, size, bold, 0).1
                            );
                        }
                    }
                }
                for c in ['H', '直'] {
                    let regular = fonts.rasterize(locale, c, size, false, 0).1;
                    let bold = fonts.rasterize(locale, c, size, true, 0).1;
                    let ink = |pixels: &[u8]| pixels.iter().map(|&v| u32::from(v)).sum::<u32>();
                    assert!(ink(&bold) > ink(&regular), "{locale:?}: {c} at {size}px");
                }
            }
        }
    }
}
