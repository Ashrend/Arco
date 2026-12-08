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

/// A circular sector in UI coordinates. Angles are in radians, clockwise from the right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sector {
    pub center: [f32; 2],
    pub inner: f32,
    pub outer: f32,
    pub angle: f32,
    pub half_angle: f32,
}

impl Sector {
    pub fn contains(self, [x, y]: [f32; 2]) -> bool {
        let dx = x - self.center[0];
        let dy = y - self.center[1];
        let distance = dx.mul_add(dx, dy * dy);
        distance >= self.inner * self.inner
            && distance <= self.outer * self.outer
            && (self.half_angle >= std::f32::consts::PI
                || dx * self.angle.cos() + dy * self.angle.sin()
                    >= distance.sqrt() * self.half_angle.cos())
    }

    pub fn midpoint(self) -> [f32; 2] {
        let radius = (self.inner + self.outer) * 0.5;
        [
            self.center[0] + self.angle.cos() * radius,
            self.center[1] + self.angle.sin() * radius,
        ]
    }

    pub(super) fn scale(&mut self, scale: f32) {
        self.center = self.center.map(|value| value * scale);
        self.inner *= scale;
        self.outer *= scale;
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
    const RAIL: f32 = 100.;
    pub const PROPERTIES: f32 = 400.;
    pub const TIMING: f32 = 460.;

    pub fn new(size: [u32; 2], player: f32) -> Option<Self> {
        Self::desktop(size, player, 1., false, false)
    }

    pub fn desktop(
        size: [u32; 2],
        player: f32,
        _dpi: f32,
        properties: bool,
        timing: bool,
    ) -> Option<Self> {
        let [w, h] = size.map(|v| v as f32);
        if w == 0. || h == 0. {
            return None;
        }
        let player = player.clamp(0., 1.);
        // Scale uniformly against the 1920x1080 reference design canvas so UI proportions,
        // font legibility, and relative positions stay identical across resolutions and ratios.
        let desktop = (w / 1920.).min(h / 1080.);
        let scale = desktop + (w / 1920. - desktop) * player;
        let skin_scale = w / 1920.;
        let side_px = (Self::RAIL * desktop).round();
        let right_rail = side_px / desktop;
        let left_rail = right_rail;
        let bar_height = (64. * skin_scale.max(desktop)).round() / desktop;
        let bounds = Rect::new(0., 0., w / scale, h / scale);
        let reserved = left_rail
            + right_rail
            + if properties { Self::PROPERTIES } else { 0. }
            + if timing { Self::TIMING } else { 0. };
        let fits = bounds.width - reserved >= 860. && w >= 960.;
        Some(Self {
            bounds,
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

    /// An integral device-pixel border (at least one pixel) in desktop layout units.
    pub fn hairline(&self) -> f32 {
        (1.5 * self.scale).round().max(1.) / self.scale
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
