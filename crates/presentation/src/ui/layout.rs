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

/// ArcEditor uses width matching against a 1920×1080 reference canvas.
pub struct Layout {
    pub bounds: Rect,
    pub scale: f32,
    pub player: f32,
    pub size: [u32; 2],
}

impl Layout {
    pub fn new(size: [u32; 2], player: f32) -> Option<Self> {
        let [width, height] = size;
        if width == 0 || height == 0 {
            return None;
        }
        let scale = width as f32 / 1920.;
        Some(Self {
            bounds: Rect::new(0., 0., 1920., height as f32 / scale),
            scale,
            player: player.clamp(0., 1.),
            size,
        })
    }

    pub fn viewport(&self) -> Option<Viewport> {
        let height = self.bounds.height;
        let editor_height = (height - 128.).max(1.);
        let editor_width = (1920_f32 - 200.).max(editor_height / 0.75).min(1920.);
        let inset_x = (1920. - editor_width) * (1. - self.player) * 0.5;
        let inset_y = 64_f32.min((height - 1.).max(0.) * 0.5) * (1. - self.player);
        let [x, y] = [
            (inset_x * self.scale).round() as u32,
            (inset_y * self.scale).round() as u32,
        ];
        Viewport::new([x, y], [self.size[0] - 2 * x, self.size[1] - 2 * y])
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
