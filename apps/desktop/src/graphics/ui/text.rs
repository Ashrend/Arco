use ab_glyph::{Font, FontVec, Glyph, ScaleFont, point};
use arco_presentation::ui::FontLocale;
use fontdue::Metrics;
use std::io;

use crate::project::assets;

struct Family {
    regular: Box<FontVec>,
    semibold: Box<FontVec>,
}

impl Family {
    fn weight(&self, semibold: bool) -> &FontVec {
        if semibold {
            &self.semibold
        } else {
            &self.regular
        }
    }
}

macro_rules! family {
    ($name:literal, $ext:literal) => {{
        Family {
            regular: load_face(concat!("fonts/", $name, "-Regular.", $ext))?,
            semibold: load_face(concat!("fonts/", $name, "-SemiBold.", $ext))?,
        }
    }};
}

pub(super) fn load_face(relative: &str) -> io::Result<Box<FontVec>> {
    // STAB-001: keep the parsed tables out of the values moved on the 1 MiB startup stack.
    Ok(Box::new(
        FontVec::try_from_vec(assets::read_bytes(relative)?).map_err(|error| {
            io::Error::new(io::ErrorKind::InvalidData, format!("{relative}: {error}"))
        })?,
    ))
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
    fn face(&self, locale: FontLocale, c: char, bold: bool) -> &FontVec {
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

    pub fn rasterize_scaled(
        &self,
        locale: FontLocale,
        character: char,
        size_x: u16,
        size_y: u16,
        semibold: bool,
        subpixel: u8,
    ) -> (Metrics, Vec<u8>) {
        let face = self.face(locale, character, semibold);
        let id = face.glyph_id(character);
        let cff = !std::ptr::eq(face, self.latin.weight(semibold));
        rasterize_outline(face, id, size_x, size_y, subpixel, cff, true)
    }
}

pub(super) fn rasterize_outline(
    face: &FontVec,
    id: ab_glyph::GlyphId,
    size_x: u16,
    size_y: u16,
    subpixel: u8,
    cff: bool,
    stem_darken: bool,
) -> (Metrics, Vec<u8>) {
    let scale_x = em_scale(face, size_x);
    let scale_y = em_scale(face, size_y);
    let scale = ab_glyph::PxScale {
        x: scale_x,
        y: scale_y,
    };
    let scaled = face.as_scaled(scale);
    let mut metrics = Metrics {
        advance_width: scaled.h_advance(id),
        ..Default::default()
    };
    let max_size = size_x.max(size_y);
    let samples = if max_size <= 48 { 4 } else { 2 };
    let factor = samples as f32;
    let Some(outline) = face.outline_glyph(Glyph {
        id,
        scale: ab_glyph::PxScale {
            x: scale_x * factor,
            y: scale_y * factor,
        },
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
    // A modest center weight preserves coverage on thin stems crossing a pixel boundary.
    let weights = [0.90, 1.10, 1.10, 0.90];
    if stem_darken {
        let sw = metrics.width * samples;
        let sh = metrics.height * samples;
        let mut sub = vec![0.0_f32; sw * sh];
        outline.draw(|x, y, coverage| {
            let sx = dx + x as usize;
            let sy = dy + y as usize;
            sub[sy * sw + sx] = coverage.clamp(0., 1.);
        });
        let step_scale = samples as f32 * 0.25;
        let hx = (if cff { 0.58 } else { 0.52 }) * step_scale;
        let hy = (if cff { 0.40 } else { 0.35 }) * step_scale;
        let mut horiz = vec![0.0_f32; sw * sh];
        for sy in 0..sh {
            let row = sy * sw;
            for sx in 0..sw {
                let center = sub[row + sx];
                let neighbor = sub[row + sx.saturating_sub(1)].max(sub[row + (sx + 1).min(sw - 1)]);
                horiz[row + sx] = center + hx * (neighbor - center).max(0.);
            }
        }
        for sy in 0..sh {
            let up = sy.saturating_sub(1) * sw;
            let row = sy * sw;
            let down = (sy + 1).min(sh - 1) * sw;
            let wy = if samples == 4 { weights[sy % 4] } else { 1. };
            let out_row = (sy / samples) * metrics.width;
            for sx in 0..sw {
                let center = horiz[row + sx];
                let neighbor = horiz[up + sx].max(horiz[down + sx]);
                let emboldened = center + hy * (neighbor - center).max(0.);
                let wx = if samples == 4 { weights[sx % 4] } else { 1. };
                sums[out_row + sx / samples] += emboldened * wx * wy;
            }
        }
    } else {
        outline.draw(|x, y, coverage| {
            let x = dx + x as usize;
            let y = dy + y as usize;
            let weight = if samples == 4 {
                weights[x % 4] * weights[y % 4]
            } else {
                1.
            };
            sums[(y / samples) * metrics.width + x / samples] += coverage.clamp(0., 1.) * weight;
        });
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
            let final_cov = if stem_darken {
                stem_coverage(sharpened, max_size, cff)
            } else {
                sharpened
            };
            (final_cov * 255.).round() as u8
        })
        .collect();
    trim_ink(metrics, coverage)
}

fn stem_coverage(coverage: f32, size: u16, cff: bool) -> f32 {
    let fade = ((36. - f32::from(size)) / 22.).clamp(0., 1.);
    let smooth = fade * fade * (3. - 2. * fade);
    let strength = if cff {
        0.30 + 0.32 * smooth
    } else {
        0.24 + 0.30 * smooth
    };
    coverage + strength * coverage * (1. - coverage)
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

pub(super) fn em_scale(face: &FontVec, size: u16) -> f32 {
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
