use super::{Guide, GuideAxis, NoteHit, NoteQuad, Texture, Vertex};

/// A pixel centre lies at most half a pixel from any line, so this half-width reaches every
/// pixel a line crosses.
pub(super) const MINIMUM_HALF_PIXELS: f32 = 0.65;
pub(super) const EDITOR_GRID_HALF_PIXELS: f32 = 1.35;
pub(super) const EDITOR_GRID_MAJOR_HALF_PIXELS: f32 = 1.75;
/// The divider skin paints only the middle half of its quad, so the quad needs twice the width.
pub(super) const DIVIDER_HALF_PIXELS: f32 = 1.3;
/// Measure bands stay twice as wide as the editor grid line drawn inside them.
pub(super) const MEASURE_HALF_PIXELS: f32 = 1.3;

#[derive(Clone, Copy)]
pub(super) struct Material {
    pub texture: Texture,
    pub color: [f32; 4],
    pub uv: [[f32; 2]; 2],
    pub screen_space: bool,
    pub note: Option<NoteHit>,
}

impl Material {
    pub fn sprite(texture: Texture) -> Self {
        Self {
            texture,
            color: [1.0; 4],
            uv: [[0.0, 1.0], [1.0, 0.0]],
            screen_space: false,
            note: None,
        }
    }

    pub fn solid(color: [f32; 4]) -> Self {
        Self {
            color,
            ..Self::sprite(Texture::Solid)
        }
    }

    pub fn quad(self, vertices: &mut Vec<Vertex>, corners: [[f32; 3]; 4]) {
        let [[left, bottom], [right, top]] = self.uv;
        let coordinates = [[left, bottom], [left, top], [right, top], [right, bottom]];
        if corners.iter().flatten().all(|value| value.is_finite()) {
            let [a, b, c, d] = std::array::from_fn(|index| Vertex {
                position: corners[index],
                color: self.color,
                uv: coordinates[index],
                texture: self.texture,
                screen_space: self.screen_space,
                guide: Guide::default(),
                note: self.note,
                selected: false,
                quad_start: false,
            });
            vertices.extend([
                Vertex {
                    quad_start: true,
                    ..a
                },
                b,
                c,
                a,
                c,
                d,
            ]);
            return;
        }
        self.triangle(
            vertices,
            [corners[0], corners[1], corners[2]],
            [coordinates[0], coordinates[1], coordinates[2]],
        );
        self.triangle(
            vertices,
            [corners[0], corners[2], corners[3]],
            [coordinates[0], coordinates[2], coordinates[3]],
        );
    }

    pub fn note_quad(self, corners: [[f32; 3]; 4]) -> NoteQuad {
        debug_assert_eq!(self.uv, [[0., 1.], [1., 0.]]);
        debug_assert!(!self.screen_space);
        NoteQuad {
            corners,
            color: self.color,
            texture: self.texture,
        }
    }

    pub fn triangle(self, vertices: &mut Vec<Vertex>, positions: [[f32; 3]; 3], uv: [[f32; 2]; 3]) {
        if !positions.iter().flatten().all(|value| value.is_finite()) {
            return;
        }
        vertices.extend(std::array::from_fn::<_, 3, _>(|index| Vertex {
            position: positions[index],
            color: self.color,
            uv: uv[index],
            texture: self.texture,
            screen_space: self.screen_space,
            guide: Guide::default(),
            note: self.note,
            selected: false,
            quad_start: false,
        }));
    }

    pub fn floor(self, vertices: &mut Vec<Vertex>, x: [f32; 2], z: [f32; 2], y: f32) {
        self.quad(vertices, floor_corners(x, z, y));
    }

    pub fn floor_guide(
        self,
        vertices: &mut Vec<Vertex>,
        x: [f32; 2],
        z: [f32; 2],
        y: f32,
        axis: GuideAxis,
        minimum: f32,
    ) {
        let start = vertices.len();
        self.floor(vertices, x, z, y);
        stamp_guide(&mut vertices[start..], axis, minimum);
    }

    pub fn wall(self, vertices: &mut Vec<Vertex>, x: [f32; 2], y: [f32; 2], z: f32) {
        self.quad(vertices, wall_corners(x, y, z));
    }

    pub fn wall_guide(
        self,
        vertices: &mut Vec<Vertex>,
        x: [f32; 2],
        y: [f32; 2],
        z: f32,
        axis: GuideAxis,
        minimum: f32,
    ) {
        let start = vertices.len();
        self.wall(vertices, x, y, z);
        stamp_guide(&mut vertices[start..], axis, minimum);
    }

    pub fn slanted_wall_guide(
        self,
        vertices: &mut Vec<Vertex>,
        [bottom, top]: [[f32; 3]; 2],
        axis: GuideAxis,
        minimum: f32,
    ) {
        let half_width = 0.045;
        let [left, right] = strip(bottom[0], half_width);
        let [top_left, top_right] = strip(top[0], half_width);
        let start = vertices.len();
        self.quad(
            vertices,
            [
                [left, bottom[1], bottom[2]],
                [top_left, top[1], top[2]],
                [top_right, top[1], top[2]],
                [right, bottom[1], bottom[2]],
            ],
        );
        for (vertex, offset) in vertices[start..].iter_mut().zip([
            -half_width,
            -half_width,
            half_width,
            -half_width,
            half_width,
            half_width,
        ]) {
            vertex.guide = Guide {
                axis,
                offset,
                minimum,
            };
        }
    }
}

pub(super) fn wall_corners(x: [f32; 2], y: [f32; 2], z: f32) -> [[f32; 3]; 4] {
    [
        [x[0], y[0], z],
        [x[0], y[1], z],
        [x[1], y[1], z],
        [x[1], y[0], z],
    ]
}

pub(super) fn floor_corners(x: [f32; 2], z: [f32; 2], y: f32) -> [[f32; 3]; 4] {
    [
        [x[0], y, z[1]],
        [x[0], y, z[0]],
        [x[1], y, z[0]],
        [x[1], y, z[1]],
    ]
}

/// Records how far each vertex of a thin quad sits from its centre across `axis`.
fn stamp_guide(vertices: &mut [Vertex], axis: GuideAxis, minimum: f32) {
    let Some(index) = axis.across() else {
        return;
    };
    let mut span = [f32::MAX, f32::MIN];
    for vertex in vertices.iter() {
        span[0] = span[0].min(vertex.position[index]);
        span[1] = span[1].max(vertex.position[index]);
    }
    let center = (span[0] + span[1]) * 0.5;
    for vertex in vertices.iter_mut() {
        vertex.guide = Guide {
            axis,
            offset: vertex.position[index] - center,
            minimum,
        };
    }
}

pub(super) fn draft_tint(alpha: f32) -> [f32; 4] {
    [0.92, 0.97, 1.0, alpha]
}

pub(super) fn draft_color(mut color: [f32; 4], alpha: f32) -> [f32; 4] {
    for (channel, tint) in color[..3].iter_mut().zip(draft_tint(alpha)) {
        *channel += (tint - *channel) * 0.22;
    }
    color[3] = alpha;
    color
}

pub(super) fn strip(center: f32, half_width: f32) -> [f32; 2] {
    [center - half_width, center + half_width]
}
