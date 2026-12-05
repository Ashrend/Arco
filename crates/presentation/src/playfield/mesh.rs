use super::{Guide, GuideAxis, NoteHit, Texture, Vertex};

/// A pixel centre lies at most half a pixel from any line, so this half-width reaches every
/// pixel a line crosses.
pub(super) const MINIMUM_HALF_PIXELS: f32 = 0.65;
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
        }));
    }

    pub fn floor(self, vertices: &mut Vec<Vertex>, x: [f32; 2], z: [f32; 2], y: f32) {
        self.quad(
            vertices,
            [
                [x[0], y, z[1]],
                [x[0], y, z[0]],
                [x[1], y, z[0]],
                [x[1], y, z[1]],
            ],
        );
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
        self.quad(
            vertices,
            [
                [x[0], y[0], z],
                [x[0], y[1], z],
                [x[1], y[1], z],
                [x[1], y[0], z],
            ],
        );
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

pub(super) fn selected_tint(alpha: f32, selected: bool) -> [f32; 4] {
    if selected {
        [0.52, 1.0, 0.72, alpha]
    } else {
        [1.0, 1.0, 1.0, alpha]
    }
}

pub(super) fn strip(center: f32, half_width: f32) -> [f32; 2] {
    [center - half_width, center + half_width]
}
