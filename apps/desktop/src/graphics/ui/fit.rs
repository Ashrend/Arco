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
