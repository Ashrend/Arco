use std::sync::{
    OnceLock,
    atomic::{AtomicU64, Ordering},
};

use arco_chart::TimingGroupAttributes;

use super::super::{
    NoteHit, SkinSide, Texture, Vertex,
    camera::Camera,
    mesh::{Material, draft_color, draft_tint, floor_corners, strip},
};
use super::ArcGeometry;

const SFX_OBJ: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/skins/Arco/Playfield/Note/SfxArcTap/SfxArcTap.obj"
));

#[derive(Clone, Copy)]
pub(super) struct Appearance {
    pub hit: Option<NoteHit>,
    pub side: SkinSide,
    pub rig: super::super::CameraRig,
    pub position: [f32; 3],
    pub width: f32,
    pub shadow_depth_scale: f32,
    pub alpha: f32,
    pub sfx: bool,
    pub designant: Option<[f32; 4]>,
    pub draft: bool,
}

pub(super) fn draw(
    vertices: &mut ArcGeometry,
    camera: &Camera,
    spec: Appearance,
    model: Option<&SfxMesh>,
) {
    let [x, _, z] = spec.position;
    // ArcTap shadows are black (alpha 100/255) on Light,
    // white (alpha 70/255) on Conflict.
    // Submit the shadow tint independently of model alpha.
    let shadow_alpha = match spec.rig {
        super::super::CameraRig::Native => 1.0,
        super::super::CameraRig::ArcadePlus => spec.alpha,
    };
    let shadow_z = z - if spec.rig == super::super::CameraRig::Native {
        0.6 * (spec.shadow_depth_scale - 1.0)
    } else {
        0.0
    };
    let shadow_color = match spec.side {
        SkinSide::Light => [0.0, 0.0, 0.0, shadow_alpha * (100.0 / 255.0)],
        SkinSide::Conflict => [1.0, 1.0, 1.0, shadow_alpha * (70.0 / 255.0)],
    };
    vertices.note_quad(
        camera,
        [x, 0.028, z],
        Material {
            color: shadow_color,
            ..Material::sprite(if spec.sfx {
                Texture::SfxArcTapShadow
            } else {
                Texture::ArcTapShadow
            })
        },
        floor_corners(
            strip(x, 2.125 * spec.width),
            strip(shadow_z, 0.6 * spec.shadow_depth_scale),
            0.06,
        ),
    );
    if vertices.instance_taps {
        vertices.push_tap(spec);
        return;
    }
    vertices.object(spec.position, |vertices| draw_model(vertices, &spec, model));
}

pub(super) fn draw_model(vertices: &mut Vec<Vertex>, spec: &Appearance, model: Option<&SfxMesh>) {
    if spec.sfx {
        draw_sfx(vertices, spec, model);
    } else {
        draw_box(vertices, spec);
    }
}

pub(super) fn fall_direction(attributes: Option<&TimingGroupAttributes>) -> [f32; 3] {
    let Some(attributes) = attributes else {
        return [0.0, 0.0, 1.0];
    };
    let angle_x = (attributes.angle_x().rem_euclid(3600) as f32 / 10.0).to_radians();
    let angle_y = (attributes.angle_y().rem_euclid(3600) as f32 / 10.0).to_radians();
    let (sin_x, cos_x) = angle_x.sin_cos();
    let (sin_y, cos_y) = angle_y.sin_cos();
    [sin_y * cos_x, -sin_x, cos_y * cos_x]
}

fn draw_box(vertices: &mut Vec<Vertex>, spec: &Appearance) {
    let [x, y, z] = spec.position;
    let half_w = spec.half_width();
    let x = strip(x, half_w);
    // Scale a centered cube around the model origin.
    let y = strip(y, 0.3);
    let z = strip(z, 0.6);
    let material = Material {
        note: spec.hit,
        color: spec.tint(),
        ..Material::sprite(Texture::ArcTap(spec.side))
    };
    for height in y {
        material.floor(vertices, x, z, height);
    }
    for depth in z {
        material.wall(vertices, x, y, depth);
    }
    for edge in x {
        material.quad(
            vertices,
            [
                [edge, y[0], z[1]],
                [edge, y[1], z[1]],
                [edge, y[1], z[0]],
                [edge, y[0], z[0]],
            ],
        );
    }
}

fn draw_sfx(vertices: &mut Vec<Vertex>, spec: &Appearance, model: Option<&SfxMesh>) {
    let model = model.unwrap_or_else(|| SfxMesh::bundled());
    let color = spec.tint();
    for face in &model.faces {
        let points = face.points.map(|[x, y, z]| {
            [
                spec.position[0] - x * 4.2 * spec.width,
                spec.position[1] + y * 4.2,
                spec.position[2] + z * 4.2,
            ]
        });
        Material {
            note: spec.hit,
            color,
            ..Material::sprite(Texture::SfxArcTap(spec.side, face.core))
        }
        .triangle(vertices, points, face.uv);
    }
}

struct Face {
    points: [[f32; 3]; 3],
    uv: [[f32; 2]; 3],
    core: bool,
}

#[derive(Clone, Copy)]
pub struct ArcTapInstance {
    pub position: [f32; 3],
    pub half_width: f32,
    pub color: [f32; 4],
}

impl Appearance {
    fn half_width(self) -> f32 {
        // Apply the normal ArcTap model scale, reflecting its X axis.
        match self.rig {
            super::super::CameraRig::Native => 4.4625 * 0.5 * self.width,
            super::super::CameraRig::ArcadePlus => 2.125 * self.width,
        }
    }

    fn tint(self) -> [f32; 4] {
        if let Some(mut color) = self.designant.filter(|_| !self.sfx) {
            if self.draft {
                return draft_color(color, self.alpha);
            }
            color[3] *= self.alpha;
            color
        } else if self.draft {
            draft_tint(self.alpha)
        } else {
            [1.0, 1.0, 1.0, self.alpha]
        }
    }

    pub(super) fn instance(self, mesh: &SfxMesh) -> Option<ArcTapInstance> {
        // The instanced SFX model already has its authored scale baked into
        // its vertices. Variable-width SFX and overflowing coordinates use
        // per-triangle CPU validation, as does the picking path.
        let half_width = if self.sfx { 1.0 } else { self.half_width() };
        let extent = if self.sfx {
            if self.width != 1.0 {
                return None;
            }
            mesh.extent
        } else {
            [half_width.abs(), 0.3, 0.6]
        };
        if (0..3).any(|axis| !(self.position[axis].abs() + extent[axis]).is_finite()) {
            return None;
        }
        Some(ArcTapInstance {
            position: self.position,
            half_width,
            color: self.tint(),
        })
    }
}

/// A model triangle corner in ArcTap-local coordinates.
pub struct ArcTapModelVertex {
    pub offset: [f32; 3],
    pub uv: [f32; 2],
    pub core: bool,
}

pub fn arc_tap_box_model() -> Vec<ArcTapModelVertex> {
    let mut vertices = Vec::new();
    draw_box(
        &mut vertices,
        &Appearance {
            hit: None,
            side: SkinSide::Light,
            rig: super::super::CameraRig::Native,
            position: [0.0; 3],
            width: 1.0,
            shadow_depth_scale: 1.0,
            alpha: 1.0,
            sfx: false,
            designant: None,
            draft: false,
        },
    );
    vertices
        .into_iter()
        .map(|v| ArcTapModelVertex {
            offset: [v.position[0].signum(), v.position[1], v.position[2]],
            uv: v.uv,
            core: false,
        })
        .collect()
}

pub struct SfxMesh {
    faces: Vec<Face>,
    extent: [f32; 3],
    generation: u64,
}

impl SfxMesh {
    pub fn parse(obj: &str) -> Option<Self> {
        static GENERATION: AtomicU64 = AtomicU64::new(1);
        let faces = parse_model(obj).filter(|faces| !faces.is_empty())?;
        let mut extent = [0.0_f32; 3];
        for point in faces.iter().flat_map(|face| face.points) {
            for (extent, position) in extent.iter_mut().zip(point) {
                *extent = extent.max((position * 4.2).abs());
            }
        }
        Some(Self {
            faces,
            extent,
            generation: GENERATION.fetch_add(1, Ordering::Relaxed),
        })
    }

    pub(in crate::playfield) fn bundled() -> &'static Self {
        static MODEL: OnceLock<SfxMesh> = OnceLock::new();
        MODEL.get_or_init(|| Self::parse(SFX_OBJ).expect("bundled SFX OBJ is valid"))
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn model_vertices(&self) -> impl Iterator<Item = ArcTapModelVertex> + '_ {
        self.faces.iter().flat_map(|face| {
            face.points
                .into_iter()
                .zip(face.uv)
                .map(|([x, y, z], uv)| ArcTapModelVertex {
                    offset: [-(x * 4.2), y * 4.2, z * 4.2],
                    uv,
                    core: face.core,
                })
        })
    }
}

fn parse_model(obj: &str) -> Option<Vec<Face>> {
    let mut positions = Vec::new();
    let mut coordinates = Vec::new();
    let mut faces = Vec::new();
    let mut core = false;
    let mut first_material = None;
    for line in obj.lines() {
        let mut fields = line.split_ascii_whitespace();
        match fields.next() {
            Some("v") => positions.push(read_vector::<3>(fields)?),
            Some("vt") => coordinates.push(read_vector::<2>(fields)?),
            Some("usemtl") => {
                let material = fields.next()?;
                core = material != *first_material.get_or_insert(material);
            }
            Some("f") => {
                let corners: Vec<_> = fields
                    .take_while(|field| !field.starts_with('#'))
                    .map(|field| {
                        let mut fields = field.split('/');
                        let position =
                            *positions.get(obj_index(fields.next()?, positions.len())?)?;
                        let [u, v] = match fields.next() {
                            Some(uv) if !uv.is_empty() => {
                                *coordinates.get(obj_index(uv, coordinates.len())?)?
                            }
                            _ => [0.0, 0.0],
                        };
                        Some((position, [u, 1.0 - v]))
                    })
                    .collect::<Option<_>>()?;
                for i in 1..corners.len().saturating_sub(1) {
                    let triangle = [corners[0], corners[i], corners[i + 1]];
                    faces.push(Face {
                        points: triangle.map(|corner| corner.0),
                        uv: triangle.map(|corner| corner.1),
                        core,
                    });
                }
            }
            _ => {}
        }
    }
    Some(faces)
}

fn read_vector<const N: usize>(mut fields: std::str::SplitAsciiWhitespace<'_>) -> Option<[f32; N]> {
    let mut result = [0.0; N];
    for value in &mut result {
        *value = fields
            .next()?
            .parse::<f32>()
            .ok()
            .filter(|point| point.is_finite())?;
    }
    Some(result)
}

fn obj_index(value: &str, len: usize) -> Option<usize> {
    let index = value.parse::<isize>().ok()?;
    if index > 0 {
        Some(index as usize - 1)
    } else if index < 0 {
        len.checked_sub(index.unsigned_abs())
    } else {
        None
    }
}
