use super::atlas::Glyph;

pub(super) struct FittedText<'a> {
    pub scale: f32,
    pub line_height: f32,
    pub lines: Vec<Line<'a>>,
    ascent: f32,
    descent: f32,
}

impl<'a> FittedText<'a> {
    pub fn first_baseline(&self) -> f32 {
        self.ascent - self.height(self.lines.len()) * 0.5
    }

    fn height(&self, count: usize) -> f32 {
        self.ascent - self.descent + self.line_height * count.saturating_sub(1) as f32
    }

    fn wrap_lines(&mut self, glyphs: &'a [(char, Glyph)], bounds: [f32; 2], scale: f32) -> bool {
        self.lines.clear();
        let [width, height] = bounds.map(|length| length / scale);
        for paragraph in glyphs.split(|(character, _)| *character == '\n') {
            let end = paragraph
                .iter()
                .rposition(|(character, _)| !character.is_whitespace())
                .map_or(0, |index| index + 1);
            let mut remaining = &paragraph[..end];
            loop {
                while remaining
                    .first()
                    .is_some_and(|(character, _)| character.is_whitespace())
                {
                    remaining = &remaining[1..];
                }
                if self.height(self.lines.len() + 1) > height {
                    return false;
                }
                let Some(line) = Line::fit(remaining, width) else {
                    return false;
                };
                remaining = &remaining[line.glyphs.len()..];
                self.lines.push(line);
                if remaining.is_empty() {
                    break;
                }
            }
        }
        true
    }
}

pub(super) struct Line<'a> {
    pub glyphs: &'a [(char, Glyph)],
    span: Span,
}

impl<'a> Line<'a> {
    pub fn center_offset(&self) -> f32 {
        (self.span.left + self.span.right) * 0.5
    }

    fn fit(glyphs: &'a [(char, Glyph)], width: f32) -> Option<Self> {
        let mut span = Span::default();
        let mut last_break = None;
        let mut in_space = false;
        let mut length = glyphs.len();
        for (index, (character, glyph)) in glyphs.iter().enumerate() {
            if character.is_whitespace() && !in_space {
                last_break = Some((index, span));
            }
            in_space = character.is_whitespace();
            let next = span.append(*glyph);
            if next.right - next.left > width {
                (length, span) = last_break.unwrap_or((index, span));
                break;
            }
            span = next;
        }
        (length > 0 || glyphs.is_empty()).then(|| Self {
            glyphs: &glyphs[..length],
            span,
        })
    }
}

#[derive(Clone, Copy, Default)]
struct Span {
    advance: f32,
    left: f32,
    right: f32,
}

impl Span {
    fn append(self, glyph: Glyph) -> Self {
        let metrics = glyph.metrics;
        let advance = self.advance + metrics.advance_width;
        let ink_start = self.advance + metrics.xmin as f32;
        Self {
            advance,
            left: self.left.min(ink_start),
            right: self
                .right
                .max(advance)
                .max(ink_start + metrics.width as f32),
        }
    }
}

pub(super) fn fit_text(glyphs: &[(char, Glyph)], em: f32, bounds: [f32; 2]) -> FittedText<'_> {
    const SINGLE_LINE_MIN_SCALE: f32 = 0.8;
    let (ascent, descent) = glyphs
        .iter()
        .fold((0., 0.), |(ascent, descent), (_, glyph)| {
            let metrics = glyph.metrics;
            (
                f32::max(ascent, metrics.height as f32 + metrics.ymin as f32),
                f32::min(descent, metrics.ymin as f32),
            )
        });
    let mut text = FittedText {
        scale: 1.,
        line_height: (em * 1.13).max(ascent - descent + 1.),
        lines: Vec::new(),
        ascent,
        descent,
    };
    // Keep short names on one line when a modest reduction leaves the text readable.
    if !glyphs.iter().any(|(character, _)| *character == '\n')
        && let Some(line) = Line::fit(glyphs, bounds[0] / SINGLE_LINE_MIN_SCALE)
        && line.glyphs.len() == glyphs.len()
    {
        let scale = (bounds[0] / (line.span.right - line.span.left))
            .min(bounds[1] / text.height(1))
            .min(1.);
        if scale >= SINGLE_LINE_MIN_SCALE {
            text.scale = scale;
            text.lines.push(line);
            return text;
        }
    }
    if text.wrap_lines(glyphs, bounds, 1.) {
        return text;
    }
    // Measure the same atlas glyphs at each candidate, then scale the quads only once.
    let mut low = 0.5;
    let mut high = 1.;
    while !text.wrap_lines(glyphs, bounds, low) {
        high = low;
        low *= 0.5;
    }
    for _ in 0..8 {
        let mid = (low + high) * 0.5;
        if text.wrap_lines(glyphs, bounds, mid) {
            low = mid;
        } else {
            high = mid;
        }
    }
    text.wrap_lines(glyphs, bounds, low);
    text.scale = low;
    text
}

#[cfg(test)]
mod tests {
    use arcade_presentation::ui::FontLocale;

    use super::{super::text::DesktopFonts, *};

    #[test]
    fn fits_complete_labels_including_glyph_overhang_at_compact_sizes() {
        let fonts = DesktopFonts::load().unwrap();
        for (value, bounds) in [
            ("复制", [42., 20.]),
            ("网格线", [38., 20.]),
            ("选择时间组并对齐吸附网格 ›", [42., 24.]),
            ("Mirror ArcTap Across Track", [36., 26.]),
            ("ArcTap镜像并对齐\nSnappingPreset ›", [32., 20.]),
        ] {
            let glyphs: Vec<_> = value
                .chars()
                .map(|c| {
                    (
                        c,
                        Glyph {
                            tile: None,
                            metrics: fonts
                                .rasterize(
                                    FontLocale::ZhCn,
                                    if c == '\n' { ' ' } else { c },
                                    14,
                                    true,
                                )
                                .0,
                        },
                    )
                })
                .collect();
            let fitted = fit_text(&glyphs, 14., bounds);
            assert_eq!(
                fitted
                    .lines
                    .iter()
                    .flat_map(|line| line.glyphs.iter().map(|(c, _)| *c))
                    .filter(|c| !c.is_whitespace())
                    .collect::<String>(),
                value.replace(char::is_whitespace, ""),
            );
            match value {
                "复制" => assert_eq!(fitted.scale, 1.),
                "网格线" => {
                    assert!(fitted.lines.len() == 1 && (0.8..1.).contains(&fitted.scale))
                }
                _ => assert!(fitted.lines.len() > 1 && fitted.scale < 1.),
            }
            for line in &fitted.lines {
                assert!((line.span.right - line.span.left) * fitted.scale <= bounds[0] + 0.001);
            }
            assert!(fitted.height(fitted.lines.len()) * fitted.scale <= bounds[1] + 0.001);
        }
    }
}
