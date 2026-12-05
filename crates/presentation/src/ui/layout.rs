use crate::playfield::Viewport;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(self) -> f32 {
        self.x + self.width
    }
    pub fn bottom(self) -> f32 {
        self.y + self.height
    }
    pub fn center(self) -> [f32; 2] {
        [self.x + self.width * 0.5, self.y + self.height * 0.5]
    }
    pub fn outset(self, value: f32) -> Self {
        self.inset(-value)
    }
    pub fn inset(self, value: f32) -> Self {
        Self::new(
            self.x + value,
            self.y + value,
            self.width - value * 2.,
            self.height - value * 2.,
        )
    }
    pub fn contains(self, [x, y]: [f32; 2]) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn fraction_at(self, x: f32) -> f32 {
        ((x - self.x) / self.width).clamp(0., 1.)
    }
    pub fn intersect(self, other: Self) -> Self {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        Self::new(
            x,
            y,
            (self.right().min(other.right()) - x).max(0.),
            (self.bottom().min(other.bottom()) - y).max(0.),
        )
    }
}

/// Desktop metrics use 1.5 design units per logical pixel. Playback uses the skin's 1920-wide canvas.
pub struct Layout {
    pub bounds: Rect,
    pub scale: f32,
    pub player: f32,
    pub size: [u32; 2],
    pub left_rail: f32,
    pub right_rail: f32,
    pub bar_height: f32,
    pub properties_docked: bool,
    pub timing_docked: bool,
}

impl Layout {
    const RAIL: f32 = 84.;
    pub const PROPERTIES: f32 = 340.;
    pub const TIMING: f32 = 392.;

    pub fn new(size: [u32; 2], player: f32) -> Option<Self> {
        Self::desktop(size, player, 1., false, false)
    }

    pub fn desktop(
        size: [u32; 2],
        player: f32,
        dpi: f32,
        properties: bool,
        timing: bool,
    ) -> Option<Self> {
        let [w, h] = size.map(|v| v as f32);
        if w == 0. || h == 0. {
            return None;
        }
        let player = player.clamp(0., 1.);
        let desktop = (dpi / 1.5).min(w / 1360.).min(h / 825.);
        let scale = desktop + (w / 1920. - desktop) * player;
        // Match the skin's frame while reserving enough physical pixels for desktop controls.
        let skin_scale = w / 1920.;
        let skin_width = ((h / skin_scale - 128.) / 0.75).clamp(1720., 1920.);
        let side_px = (1920. - skin_width) * 0.5 * skin_scale;
        let right_px = side_px.max(Self::RAIL * desktop);
        let right_rail = right_px.round() / desktop;
        let left_rail = right_px.max(52.).round() / desktop;
        let bar_height = (64. * skin_scale.max(desktop)).round() / desktop;
        let reserved = left_rail
            + right_rail
            + if properties { Self::PROPERTIES } else { 0. }
            + if timing { Self::TIMING } else { 0. };
        let fits = (w - reserved * desktop) / dpi >= 640.;
        Some(Self {
            bounds: Rect::new(0., 0., w / scale, h / scale),
            scale,
            player,
            size,
            left_rail,
            right_rail,
            bar_height,
            properties_docked: properties && fits,
            timing_docked: timing && fits,
        })
    }

    pub fn viewport(&self) -> Option<Viewport> {
        let factor = (1. - self.player) * self.scale;
        let inset = |rail, docked, panel| {
            let width: f32 = rail + if docked { panel } else { 0. };
            (width * factor).round() as u32
        };
        let left = inset(self.left_rail, self.properties_docked, Self::PROPERTIES);
        let right = inset(self.right_rail, self.timing_docked, Self::TIMING);
        let y = (self.bar_height * factor).round() as u32;
        Viewport::new(
            [left, y],
            [
                self.size[0].saturating_sub(left + right).max(1),
                self.size[1].saturating_sub(2 * y).max(1),
            ],
        )
        .map(|view| view.with_window_backdrop(self.size))
    }

    pub fn logical_point(&self, [x, y]: [f64; 2]) -> [f32; 2] {
        [x as f32 / self.scale, y as f32 / self.scale]
    }

    pub fn permits_playfield(&self, point: [f32; 2]) -> bool {
        let Some(view) = self.viewport() else {
            return false;
        };
        let [x, y] = view.origin();
        let [width, height] = view.size();
        Rect::new(x as f32, y as f32, width as f32, height as f32)
            .contains(point.map(|value| value * self.scale))
    }
}
