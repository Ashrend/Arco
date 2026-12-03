use super::{NoteHit, Texture, Vertex};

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
            guide_offset: 0.,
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

    pub fn floor_guide(self, vertices: &mut Vec<Vertex>, x: [f32; 2], z: [f32; 2], y: f32) {
        let start = vertices.len();
        self.floor(vertices, x, z, y);
        let (axis, span) = if self.texture == Texture::Divider {
            (0, x)
        } else {
            (2, z)
        };
        let center = (span[0] + span[1]) * 0.5;
        for vertex in &mut vertices[start..] {
            vertex.guide_offset = vertex.position[axis] - center;
        }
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
