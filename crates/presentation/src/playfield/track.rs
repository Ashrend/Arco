use arcade_chart::GroundLane;

use super::{
    GuideAxis, SkinSide, Texture, Vertex, Viewport,
    camera::Ray,
    mesh::{DIVIDER_HALF_PIXELS, MEASURE_HALF_PIXELS, MINIMUM_HALF_PIXELS, Material, strip},
};

const LANE_WIDTH: f32 = 4.25;
const TRACK_EDGE: f32 = LANE_WIDTH * 2.0;
pub(super) const TRACK_END: f32 = -100.0;
const JUDGMENT_Z: f32 = 0.0;
const JUDGMENT_SPRITE_DEPTH: [f32; 2] = [-0.5, 0.5];
const MAX_HIT_DISTANCE: f64 = 120.0;
const TRACK_TAIL: f32 = 53.5;
const TRACK_REPEAT: f32 = 4.571_429;
const TRACK_TEXELS: f32 = 1024.0;
const CURSOR: [f32; 4] = [0.055, 0.62, 0.95, 1.0];

#[derive(Clone, Copy, Debug)]
pub struct TrackStyle {
    pub opacity: f32,
    pub lane_widen: f32,
    pub camera_widen: f32,
    pub background_darken: f32,
    pub background_aspect: Option<f32>,
    pub phase: f32,
}

impl Default for TrackStyle {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            lane_widen: 0.0,
            camera_widen: 0.0,
            background_darken: 0.0,
            background_aspect: None,
            phase: 0.0,
        }
    }
}

impl TrackStyle {
    pub fn edge(self) -> f32 {
        TRACK_EDGE * (1.0 + self.lane_widen * 0.5)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackHit {
    /// Position on the ground plane in world units.
    pub position: [f32; 3],
    /// AFF lane number increasing from left to right.
    pub lane: u8,
}

pub(super) fn hit(ray: Ray, style: TrackStyle) -> Option<TrackHit> {
    // The reference collider is a front-facing, 17 by 100 unit ground quad.
    if ray.direction[1] >= 0.0 {
        return None;
    }
    let distance = -ray.origin[1] / ray.direction[1];
    if !(0.0..=MAX_HIT_DISTANCE).contains(&distance) {
        return None;
    }
    let x = ray.origin[0] + distance * ray.direction[0];
    let z = ray.origin[2] + distance * ray.direction[2];
    let edge = f64::from(style.edge());
    if !(-edge..=edge).contains(&x) || !(f64::from(TRACK_END)..=f64::from(JUDGMENT_Z)).contains(&z)
    {
        return None;
    }
    let lane = lane_at(x);
    Some(TrackHit {
        position: [x as f32, 0.0, z as f32],
        lane: if style.lane_widen > 0.0 {
            lane
        } else {
            lane.clamp(1, 4)
        },
    })
}

pub(super) fn lane_at(x: f64) -> u8 {
    ((x / f64::from(LANE_WIDTH) + 3.0) as u8).min(5)
}

pub(super) fn lane_center(lane: GroundLane) -> f32 {
    (lane.arc_x() - 0.5) * (2.0 * LANE_WIDTH)
}

pub(super) fn draw(
    vertices: &mut Vec<Vertex>,
    viewport: Viewport,
    side: SkinSide,
    style: TrackStyle,
    beat_distances: &[f32],
) {
    draw_surface(vertices, viewport, side, style);
    draw_guides(vertices, style, beat_distances);
    draw_judgment_line(vertices, false, style);
    if style.lane_widen > 0.0 {
        draw_extra_lanes(vertices, side, style);
    }
}

pub(super) fn draw_surface(
    vertices: &mut Vec<Vertex>,
    viewport: Viewport,
    side: SkinSide,
    style: TrackStyle,
) {
    draw_background(vertices, viewport.backdrop(), side, style);
    let length = [TRACK_END, TRACK_TAIL];
    track_material(side, [36.0, 988.0], style.opacity, style.phase).floor(
        vertices,
        [-TRACK_EDGE, TRACK_EDGE],
        length,
        0.0,
    );
    let border_alpha = (1.0 - style.lane_widen) * style.opacity;
    if border_alpha > 0.0 {
        draw_borders(vertices, side, TRACK_EDGE, border_alpha, style.phase);
    }
}

pub(super) fn draw_guides(vertices: &mut Vec<Vertex>, style: TrackStyle, beat_distances: &[f32]) {
    let gray = 120.0 / 255.0;
    let line = Material {
        color: [gray, gray, gray, 100.0 / 255.0],
        ..Material::sprite(Texture::Bar)
    };
    for &distance in beat_distances {
        // Beatline.prefab is a 1 px sprite at 100 px per world unit. The
        // manager scales its depth by 20 + distance and widens it with the track.
        line.floor_guide(
            vertices,
            [-style.edge(), style.edge()],
            [-distance - (20.0 + distance) * 0.01, -distance],
            0.01,
            GuideAxis::Beat,
            MEASURE_HALF_PIXELS,
        );
    }
    for boundary in [-LANE_WIDTH, 0.0, LANE_WIDTH] {
        draw_divider(vertices, boundary, style.opacity);
    }
}

pub(super) fn draw_expanded_surface(vertices: &mut Vec<Vertex>, side: SkinSide, style: TrackStyle) {
    let edge = style.edge();
    let alpha = style.lane_widen * style.opacity;
    if alpha <= 0. {
        return;
    }
    for x in [[-edge, -TRACK_EDGE], [TRACK_EDGE, edge]] {
        tint(Texture::ExtraLane(side), alpha).floor(vertices, x, [TRACK_END, TRACK_TAIL], 0.003);
    }
    draw_borders(vertices, side, edge, alpha, style.phase);
}

pub(super) fn draw_expanded_dividers(vertices: &mut Vec<Vertex>, style: TrackStyle) {
    if style.lane_widen > 0. {
        for edge in [-TRACK_EDGE, TRACK_EDGE] {
            draw_divider(vertices, edge, style.lane_widen * style.opacity);
        }
    }
}

pub(super) fn draw_judgment_line(vertices: &mut Vec<Vertex>, expanded: bool, style: TrackStyle) {
    draw_critical_line(
        vertices,
        [-TRACK_EDGE, TRACK_EDGE],
        Texture::CriticalLine,
        1.,
    );
    if expanded && style.lane_widen > 0. {
        let width = style.edge();
        for x in [[-width, -TRACK_EDGE], [TRACK_EDGE, width]] {
            draw_critical_line(vertices, x, Texture::ExtraCriticalLine, style.lane_widen);
        }
    }
}

pub(super) fn draw_sky_input(vertices: &mut Vec<Vertex>, viewport: Viewport, style: TrackStyle) {
    let sky_y = 5.5 + style.camera_widen * 2.745;
    Material::sprite(Texture::SkyInputLine).wall(
        vertices,
        [-24_000.0, 24_000.0],
        strip(sky_y, 0.255),
        JUDGMENT_Z,
    );
    let label_x = if viewport.is_wide() { 7.1 } else { 6.5 };
    Material::sprite(Texture::SkyInputLabel).wall(
        vertices,
        strip(label_x, 0.65),
        strip(sky_y + 0.1, 0.195),
        JUDGMENT_Z + 0.01,
    );
}

fn draw_background(
    vertices: &mut Vec<Vertex>,
    viewport: Viewport,
    side: SkinSide,
    style: TrackStyle,
) {
    let aspect = viewport.aspect() / style.background_aspect.unwrap_or(1286.0 / 965.0);
    let width = 1.0_f32.min(aspect);
    let height = 1.0_f32.min(aspect.recip());
    let screen = [
        [-1.0, -1.0, 1.0],
        [-1.0, 1.0, 1.0],
        [1.0, 1.0, 1.0],
        [1.0, -1.0, 1.0],
    ];
    Material {
        uv: [
            [0.5 - width * 0.5, 0.5 + height * 0.5],
            [0.5 + width * 0.5, 0.5 - height * 0.5],
        ],
        screen_space: true,
        ..Material::sprite(Texture::Background(side))
    }
    .quad(vertices, screen);
    if style.background_darken > 0.0 {
        Material {
            color: [0.0, 0.0, 0.0, style.background_darken],
            screen_space: true,
            ..Material::sprite(Texture::BackgroundDarken)
        }
        .quad(vertices, screen);
    }
}

pub(super) fn draw_cover(vertices: &mut Vec<Vertex>, viewport: Viewport) {
    let left = -0.96;
    let top = 0.94;
    let height = 0.25;
    let right = left + height / viewport.aspect();
    Material {
        screen_space: true,
        ..Material::sprite(Texture::Cover)
    }
    .quad(
        vertices,
        [
            [left, top - height, 0.0],
            [left, top, 0.0],
            [right, top, 0.0],
            [right, top - height, 0.0],
        ],
    );
}

fn draw_borders(vertices: &mut Vec<Vertex>, side: SkinSide, edge: f32, alpha: f32, phase: f32) {
    track_material(side, [0.0, 36.0], alpha, phase).floor(
        vertices,
        [-edge - 0.642_857, -edge],
        [TRACK_END, TRACK_TAIL],
        0.0,
    );
    track_material(side, [988.0, 1024.0], alpha, phase).floor(
        vertices,
        [edge, edge + 0.642_857],
        [TRACK_END, TRACK_TAIL],
        0.0,
    );
}

fn draw_extra_lanes(vertices: &mut Vec<Vertex>, side: SkinSide, style: TrackStyle) {
    let width = style.edge();
    let alpha = style.lane_widen * style.opacity;
    for x in [[-width, -TRACK_EDGE], [TRACK_EDGE, width]] {
        tint(Texture::ExtraLane(side), alpha).floor(vertices, x, [TRACK_END, TRACK_TAIL], 0.003);
        draw_critical_line(vertices, x, Texture::ExtraCriticalLine, style.lane_widen);
    }
    for edge in [-TRACK_EDGE, TRACK_EDGE] {
        draw_divider(vertices, edge, alpha);
    }
    draw_borders(vertices, side, width, alpha, style.phase);
}

fn draw_critical_line(vertices: &mut Vec<Vertex>, x: [f32; 2], texture: Texture, alpha: f32) {
    // The bottom-pivot sprite turns about X by +90° in ArcEditor.
    Material {
        uv: [[0., 0.], [1., 1.]],
        ..tint(texture, alpha)
    }
    .floor(vertices, x, JUDGMENT_SPRITE_DEPTH, 0.02);
}

fn draw_divider(vertices: &mut Vec<Vertex>, boundary: f32, alpha: f32) {
    // The scene places two bottom-pivot sprites back to back at Unity Z = 3.
    let width = strip(boundary, 0.06);
    let material = tint(Texture::Divider, alpha);
    material.floor_guide(
        vertices,
        width,
        [-96., 3.],
        0.015,
        GuideAxis::Lane,
        DIVIDER_HALF_PIXELS,
    );
    Material {
        uv: [[0., 0.], [1., 1.]],
        ..material
    }
    .floor_guide(
        vertices,
        width,
        [3., 102.],
        0.015,
        GuideAxis::Lane,
        DIVIDER_HALF_PIXELS,
    );
}

fn tint(texture: Texture, alpha: f32) -> Material {
    Material {
        color: [1.0, 1.0, 1.0, alpha],
        ..Material::sprite(texture)
    }
}

fn track_material(side: SkinSide, x: [f32; 2], opacity: f32, phase: f32) -> Material {
    let bottom = 1.0 - phase;
    Material {
        uv: [
            [x[0] / TRACK_TEXELS, bottom],
            [
                x[1] / TRACK_TEXELS,
                bottom - (TRACK_TAIL - TRACK_END) / TRACK_REPEAT,
            ],
        ],
        ..tint(Texture::Track(side), opacity)
    }
}

pub(super) fn draw_cursor(vertices: &mut Vec<Vertex>, style: TrackStyle, cursor: Option<TrackHit>) {
    if let Some(hit) = cursor {
        let [x, _, z] = hit.position;
        let edge = style.edge();
        Material::solid(CURSOR).floor_guide(
            vertices,
            [-edge, edge],
            strip(z, 0.05),
            0.06,
            GuideAxis::Beat,
            MINIMUM_HALF_PIXELS,
        );
        let [left, right] = strip(x, 0.045);
        Material::solid(CURSOR).floor_guide(
            vertices,
            [left.max(-edge), right.min(edge)],
            [TRACK_END, JUDGMENT_Z],
            0.06,
            GuideAxis::Lane,
            MINIMUM_HALF_PIXELS,
        );
    }
}
