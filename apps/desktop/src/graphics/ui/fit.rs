use super::atlas;
use arco_presentation::ui::Align;

#[derive(Clone, Copy)]
pub(super) struct Glyph {
    pub character: char,
    pub printable: char,
    pub raster: atlas::Glyph,
    pub kern_before: f32,
    pub desktop: bool,
    pub digit_cell: Option<f32>,
}

pub(super) struct FittedText<'a> {
    pub scale: f32,
    pub line_height: f32,
    pub lines: Vec<Line<'a>>,
    vertical: VerticalBounds,
}

impl<'a> FittedText<'a> {
    pub fn first_baseline(&self) -> f32 {
        self.vertical.center_offset()
    }

    fn wrap_lines(
        &mut self,
        glyphs: &'a [Glyph],
        bounds: [f32; 2],
        scale: f32,
        blank: [f32; 2],
    ) -> bool {
        self.lines.clear();
        self.vertical = VerticalBounds::default();
        let [width, height] = bounds.map(|length| length / scale);
        for paragraph in paragraphs(glyphs) {
            let end = paragraph
                .iter()
                .rposition(|glyph| !glyph.character.is_whitespace())
                .map_or(0, |index| index + 1);
            let mut remaining = &paragraph[..end];
            loop {
                while remaining
                    .first()
                    .is_some_and(|glyph| glyph.character.is_whitespace())
                {
                    remaining = &remaining[1..];
                }
                let Some(line) = Line::fit(remaining, width) else {
                    return false;
                };
                self.vertical.include(
                    line.span.vertical.unwrap_or(blank),
                    self.lines.len() as f32 * self.line_height,
                );
                if self.vertical.height() > height {
                    return false;
                }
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

pub(super) fn paragraphs(glyphs: &[Glyph]) -> impl Iterator<Item = &[Glyph]> {
    glyphs.split(|glyph| glyph.character == '\n')
}

pub(super) struct Line<'a> {
    glyphs: &'a [Glyph],
    pub span: Span,
}

impl<'a> Line<'a> {
    pub fn measure(glyphs: &'a [Glyph]) -> Self {
        let mut span = Span::default();
        for (index, &glyph) in glyphs.iter().enumerate() {
            span = span.append(glyph, index == 0);
        }
        Self { glyphs, span }
    }

    pub fn glyphs(&self) -> impl Iterator<Item = (f32, Glyph)> + '_ {
        let mut advance = 0.;
        self.glyphs.iter().enumerate().map(move |(i, &glyph)| {
            let (origin, end) = glyph.place(advance, i == 0);
            advance = end;
            (origin, glyph)
        })
    }

    pub fn advance_at(&self, index: usize) -> f32 {
        self.glyphs()
            .nth(index)
            .map_or(self.span.advance, |(x, _)| x)
    }

    pub fn caret_midpoints(&self) -> impl Iterator<Item = f32> + '_ {
        let positions = || self.glyphs().map(|(x, _)| x.round());
        positions()
            .zip(
                positions()
                    .skip(1)
                    .chain(std::iter::once(self.span.advance.round())),
            )
            .map(|(left, right)| (left + right) * 0.5)
    }

    pub fn origin(&self, align: Align, edges: [f32; 2], round: bool) -> f32 {
        let origin = self.span.origin(align, edges);
        if round { origin.round() } else { origin }
    }

    fn fit(glyphs: &'a [Glyph], width: f32) -> Option<Self> {
        let mut span = Span::default();
        let mut last_break = None;
        let mut in_space = false;
        let mut length = glyphs.len();
        for (index, &glyph) in glyphs.iter().enumerate() {
            if glyph.character.is_whitespace() && !in_space {
                last_break = Some((index, span));
            }
            in_space = glyph.character.is_whitespace();
            let next = span.append(glyph, index == 0);
            if next.width(Align::Center) > width {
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

pub(super) fn edit_origin(origin: f32, cursor: f32, bounds: [f32; 2]) -> f32 {
    let right = bounds[1].floor() - 1.;
    let left = bounds[0].ceil().min(right);
    origin.clamp(left - cursor, right - cursor)
}

impl Glyph {
    pub(super) fn ink_offset(self) -> f32 {
        self.digit_cell
            .map_or(0., |cell| (cell - self.raster.metrics.advance_width) * 0.5)
    }

    fn place(self, advance: f32, first: bool) -> (f32, f32) {
        let x = advance + if first { 0. } else { self.kern_before };
        let end = x + self.digit_cell.unwrap_or(self.raster.metrics.advance_width);
        (if self.desktop { x } else { x.round() }, end)
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Span {
    advance: f32,
    pub(super) horizontal: Option<[f32; 2]>,
    pub vertical: Option<[f32; 2]>,
}

impl Span {
    fn append(mut self, glyph: Glyph, first: bool) -> Self {
        let metrics = glyph.raster.metrics;
        let (origin, end) = glyph.place(self.advance, first);
        self.advance = end;
        if metrics.width > 0 && metrics.height > 0 {
            let left = origin + metrics.xmin as f32 + glyph.ink_offset();
            let horizontal = if glyph.digit_cell.is_some() {
                [origin, end]
            } else {
                [left, left + metrics.width as f32]
            };
            self.horizontal = Some(union(self.horizontal, horizontal));
            let bottom = -(metrics.ymin as f32);
            self.vertical = Some(union(
                self.vertical,
                [bottom - metrics.height as f32, bottom],
            ));
        } else if glyph.character.is_whitespace() {
            self.horizontal = Some(union(
                self.horizontal,
                [origin, if glyph.desktop { end } else { end.round() }],
            ));
        }
        self
    }

    pub fn width(self, align: Align) -> f32 {
        let [left, right] = self.horizontal.unwrap_or_default();
        match align {
            Align::Left => right - left.min(0.),
            Align::Center | Align::Right => right - left,
        }
    }

    pub fn origin(self, align: Align, edges: [f32; 2]) -> f32 {
        let [left, right] = self.horizontal.unwrap_or_default();
        match align {
            Align::Left => edges[0] - left.min(0.),
            Align::Center => (edges[0] + edges[1] - left - right) * 0.5,
            Align::Right => edges[1] - right,
        }
    }
}

#[derive(Default)]
pub(super) struct VerticalBounds(Option<[f32; 2]>);

impl VerticalBounds {
    pub fn include(&mut self, edges: [f32; 2], baseline: f32) {
        self.0 = Some(union(self.0, edges.map(|edge| edge + baseline)));
    }

    fn height(&self) -> f32 {
        let [top, bottom] = self.0.unwrap_or_default();
        bottom - top
    }

    pub fn center_offset(&self) -> f32 {
        let [top, bottom] = self.0.unwrap_or_default();
        -(top + bottom) * 0.5
    }
}

fn union(range: Option<[f32; 2]>, [start, end]: [f32; 2]) -> [f32; 2] {
    range.map_or([start, end], |[left, right]| {
        [left.min(start), right.max(end)]
    })
}

pub(super) fn fit_text<'a>(
    glyphs: &'a [Glyph],
    em: f32,
    bounds: [f32; 2],
    blank: [f32; 2],
) -> FittedText<'a> {
    const SINGLE_LINE_MIN_SCALE: f32 = 0.8;
    let mut all_ink = VerticalBounds::default();
    for paragraph in paragraphs(glyphs) {
        all_ink.include(Line::measure(paragraph).span.vertical.unwrap_or(blank), 0.);
    }
    let mut text = FittedText {
        scale: 1.,
        line_height: (em * 1.18).max(all_ink.height() + 1.),
        lines: Vec::new(),
        vertical: VerticalBounds::default(),
    };
    // Keep short names on one line if a modest reduction fits the available space.
    if !glyphs.iter().any(|glyph| glyph.character == '\n') {
        let line = Line::measure(glyphs);
        text.vertical
            .include(line.span.vertical.unwrap_or(blank), 0.);
        let scale = (bounds[0] / line.span.width(Align::Center))
            .min(bounds[1] / text.vertical.height())
            .min(1.);
        if scale >= SINGLE_LINE_MIN_SCALE {
            text.scale = scale;
            text.lines.push(line);
            return text;
        }
    }
    if text.wrap_lines(glyphs, bounds, 1., blank) {
        return text;
    }
    let mut low = 0.5;
    let mut high = 1.;
    while !text.wrap_lines(glyphs, bounds, low, blank) {
        high = low;
        low *= 0.5;
    }
    for _ in 0..8 {
        let mid = (low + high) * 0.5;
        if text.wrap_lines(glyphs, bounds, mid, blank) {
            low = mid;
        } else {
            high = mid;
        }
    }
    text.wrap_lines(glyphs, bounds, low, blank);
    text.scale = low;
    text
}

#[cfg(test)]
mod tests {
    use super::{super::text::DesktopFonts, *};
    use arco_presentation::ui::FontLocale;
    use fontdue::Metrics;

    fn measured(character: char, metrics: Metrics) -> Glyph {
        Glyph {
            character,
            printable: character,
            raster: atlas::Glyph {
                metrics,
                tile: None,
            },
            kern_before: 0.,
            desktop: true,
            digit_cell: None,
        }
    }

    fn raster(fonts: &DesktopFonts, locale: FontLocale, c: char, semibold: bool) -> Glyph {
        let (metrics, _) =
            fonts.rasterize(locale, if c == '\n' { ' ' } else { c }, 14, semibold, 0);
        measured(c, metrics)
    }

    #[test]
    fn centers_ink_with_asymmetric_bearings_and_reserves_explicit_spaces() {
        let sample = measured(
            'A',
            Metrics {
                xmin: 2,
                width: 5,
                height: 7,
                advance_width: 10.,
                ..Metrics::default()
            },
        );
        let space = measured(
            ' ',
            Metrics {
                advance_width: 4.,
                ..Metrics::default()
            },
        );
        let without_spaces = Line::measure(std::slice::from_ref(&sample)).span;
        assert_eq!(without_spaces.width(Align::Center), 5.);
        assert_eq!(without_spaces.origin(Align::Center, [0., 20.]), 5.5);
        assert_eq!(without_spaces.origin(Align::Center, [0., 4.]), -2.5);
        let with_spaces = Line::measure(&[space, sample, space]).span;
        assert_eq!(with_spaces.width(Align::Center), 18.);
        assert_eq!(with_spaces.origin(Align::Center, [0., 20.]), 1.);
    }

    #[test]
    fn centers_ink_for_latin_cjk_digits_and_mixed_lines() {
        let fonts = DesktopFonts::load().unwrap();
        let cy = 40.25;
        for (locale, value, semibold) in [
            (FontLocale::EnUs, "HAT", false),
            (FontLocale::EnUs, "gy", true),
            (FontLocale::ZhCn, "谱面", false),
            (FontLocale::ZhHk, "邨嘅", true),
            (FontLocale::JaJp, "設定かな", true),
            (FontLocale::EnUs, "0247", false),
            (FontLocale::JaJp, "HAT\n\n設定gy\n42", true),
        ] {
            let glyphs: Vec<_> = value
                .chars()
                .map(|c| raster(&fonts, locale, c, semibold))
                .collect();
            let blank = fonts.line_bounds(locale, 14, semibold);
            let fitted = fit_text(&glyphs, 14., [140., 160.], blank);
            assert_eq!(fitted.scale, 1.);
            assert_eq!(fitted.lines.len(), value.lines().count());
            let mut top = f32::INFINITY;
            let mut bottom = f32::NEG_INFINITY;
            for (index, line) in fitted.lines.iter().enumerate() {
                let baseline =
                    (cy + fitted.first_baseline() + index as f32 * fitted.line_height).round();
                let [y0, y1] = line.span.vertical.unwrap_or(blank);
                top = top.min(baseline + y0);
                bottom = bottom.max(baseline + y1);
                if let Some([left, right]) = line.span.horizontal {
                    let origin = line.span.origin(Align::Center, [0., 140.]).round();
                    assert!(
                        (origin + (left + right) * 0.5 - 70.).abs() <= 0.5,
                        "{value}"
                    );
                }
            }
            assert!(((top + bottom) * 0.5 - cy).abs() <= 0.5, "{value}");
        }
    }

    #[test]
    fn locale_switch_rebuilds_welcome_copy_and_fits_control_labels() {
        use arco_presentation::ui::{Frame, Layout, Paint, i18n::Text, welcome_card};
        let fonts = DesktopFonts::load().unwrap();
        for width in [800, 1280, 2560] {
            let layout = Layout::new([width, width * 9 / 16], 0.).unwrap();
            let mut frame = Frame::default();
            for locale in FontLocale::ALL {
                frame.font_locale = locale;
                frame.paint.clear();
                welcome_card(&mut frame, &layout);
                assert!(frame.paint.iter().any(|p|matches!(p,Paint::Label{value,..} if value==Text::OpenChartFolder.get(locale))));
                for paint in &frame.paint {
                    if let Paint::Label {
                        rect,
                        value,
                        size,
                        font,
                        ..
                    } = paint
                    {
                        let size = arco_presentation::ui::Font::physical_size(*size, layout.scale);
                        let bold = *font == arco_presentation::ui::Font::Semibold;
                        let glyphs: Vec<_> = value
                            .chars()
                            .map(|c| {
                                let (metrics, _) = fonts.rasterize(locale, c, size, bold, 0);
                                measured(c, metrics)
                            })
                            .collect();
                        let bounds = [rect.width * layout.scale, rect.height * layout.scale];
                        let fitted = fit_text(
                            &glyphs,
                            f32::from(size),
                            bounds,
                            fonts.line_bounds(locale, size, bold),
                        );
                        assert!(fitted.scale >= 0.85, "{value} at {width}");
                        assert_eq!(fitted.lines.len(), 1, "{value} at {width}");
                    }
                }
            }
        }
    }

    #[test]
    fn fits_complete_labels_including_glyph_overhang_at_compact_sizes() {
        let fonts = DesktopFonts::load().unwrap();
        let locale = FontLocale::ZhCn;
        for (value, bounds) in [
            ("复制", [42., 20.]),
            ("网格线", [38., 20.]),
            ("选择时间组并对齐吸附网格 ›", [42., 24.]),
            ("Mirror ArcTap Across Track", [36., 26.]),
            ("ArcTap镜像并对齐\nSnappingPreset ›", [32., 20.]),
        ] {
            let glyphs: Vec<_> = value
                .chars()
                .map(|c| raster(&fonts, locale, c, true))
                .collect();
            let fitted = fit_text(&glyphs, 14., bounds, fonts.line_bounds(locale, 14, true));
            assert_eq!(
                fitted
                    .lines
                    .iter()
                    .flat_map(|line| line.glyphs.iter().map(|glyph| glyph.character))
                    .filter(|c| !c.is_whitespace())
                    .collect::<String>(),
                value.replace(char::is_whitespace, "")
            );
            match value {
                "复制" => assert_eq!(fitted.scale, 1.),
                "网格线" => {
                    assert!(fitted.lines.len() == 1 && (0.8..1.).contains(&fitted.scale))
                }
                _ => assert!(fitted.lines.len() > 1 && fitted.scale < 1.),
            }
            for line in &fitted.lines {
                assert!(line.span.width(Align::Center) * fitted.scale <= bounds[0] + 0.001);
            }
            assert!(fitted.vertical.height() * fitted.scale <= bounds[1] + 0.001);
        }
    }
}
