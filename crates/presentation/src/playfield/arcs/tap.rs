use std::sync::OnceLock;

use arcade_chart::TimingGroupAttributes;

use super::super::{
    NoteHit, SkinSide, Texture, Vertex,
    mesh::{Material, selected_tint, strip},
};
use super::ArcGeometry;

const SFX_OBJ: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/skins/Arcade-Go/Playfield/Note/SfxArcTap/SfxArcTap.obj"
));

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
    pub selected: bool,
}

pub(super) fn draw(vertices: &mut ArcGeometry, spec: Appearance, model: Option<&SfxMesh>) {
    let [x, _, z] = spec.position;
    // Affdata `ArcSkinManager.GetArcTapShadowTint`: black (alpha 100/255) on Light,
    // white (alpha 70/255) on Conflict.
    // ArcNoteRenderer submits the shadow tint independently of model alpha.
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
    vertices.object([x, 0.028, z], |vertices| {
        Material {
            color: shadow_color,
            ..Material::sprite(if spec.sfx {
                Texture::SfxArcTapShadow
            } else {
                Texture::ArcTapShadow
            })
        }
        .floor(
            vertices,
            strip(x, 2.125 * spec.width),
            strip(shadow_z, 0.6 * spec.shadow_depth_scale),
            0.06,
        );
    });
    vertices.object(spec.position, |vertices| {
        if spec.sfx {
            draw_sfx(vertices, &spec, model);
        } else {
            draw_box(vertices, &spec);
        }
    });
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
    // Affdata `ArcArcTap.NormalArcTapScale = (-4.4625, 0.6, -1.2)`.
    let half_w = match spec.rig {
        super::super::CameraRig::Native => 4.4625 * 0.5 * spec.width,
        super::super::CameraRig::ArcadePlus => 2.125 * spec.width,
    };
    let x = strip(x, half_w);
    // The prefab scales a centered Unity cube, whose origin is Model.localPosition.
    let y = strip(y, 0.3);
    let z = strip(z, 0.6);
    let material = Material {
        note: spec.hit,
        color: if let Some(mut color) = spec.designant
            && !spec.selected
        {
            color[3] *= spec.alpha;
            color
        } else {
            selected_tint(spec.alpha, spec.selected)
        },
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
    static MODEL: OnceLock<SfxMesh> = OnceLock::new();
    let model = model.unwrap_or_else(|| {
        MODEL.get_or_init(|| SfxMesh::parse(SFX_OBJ).expect("bundled SFX OBJ is valid"))
    });
    for face in &model.0 {
        let points = face.points.map(|[x, y, z]| {
            [
                spec.position[0] - x * 4.2 * spec.width,
                spec.position[1] + y * 4.2,
                spec.position[2] + z * 4.2,
            ]
        });
        Material {
            note: spec.hit,
            color: selected_tint(spec.alpha, spec.selected),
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

pub struct SfxMesh(Vec<Face>);

impl SfxMesh {
    pub fn parse(obj: &str) -> Option<Self> {
        parse_model(obj).filter(|faces| !faces.is_empty()).map(Self)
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
