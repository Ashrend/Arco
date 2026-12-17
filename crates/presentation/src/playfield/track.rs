use arco_chart::GroundLane;
use arco_playback::RedlineCue;

use super::{
    CameraRig, GuideAxis, SkinSide, Texture, Vertex, Viewport,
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoBackgroundStyle {
    pub aspect: f32,
    pub opacity: f32,
    pub darken: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct TrackStyle {
    pub opacity: f32,
    pub lane_widen: f32,
    pub camera_widen: f32,
    pub background_darken: f32,
    pub background_darken_scale: f32,
    pub arcahv_distort: f32,
    pub arcahv_debris: f32,
    pub arcahv_debris_time: f32,
    pub background_aspect: Option<f32>,
    pub video_background: Option<VideoBackgroundStyle>,
    pub phase: f32,
}

impl Default for TrackStyle {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            lane_widen: 0.0,
            camera_widen: 0.0,
            background_darken: 0.0,
            background_darken_scale: 0.0,
            arcahv_distort: 0.0,
            arcahv_debris: 0.0,
            arcahv_debris_time: 0.0,
            background_aspect: None,
            video_background: None,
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
    arco_playback::ground_anchor(lane)[0]
}

pub(super) fn draw(
    vertices: &mut Vec<Vertex>,
    viewport: Viewport,
    side: SkinSide,
    rig: CameraRig,
    style: TrackStyle,
    redlines: &[RedlineCue],
    beat_distances: &[f32],
) {
    draw_surface(vertices, viewport, side, rig, style, redlines);
    if style.lane_widen > 0.0 {
        draw_expanded_surface(vertices, side, style);
    }
    draw_dividers(vertices, style);
    draw_expanded_dividers(vertices, style);
    draw_judgment_line(vertices, true, style);
    draw_guides(vertices, rig, style, beat_distances);
}

pub(super) fn draw_surface(
    vertices: &mut Vec<Vertex>,
    viewport: Viewport,
    side: SkinSide,
    rig: CameraRig,
    style: TrackStyle,
    redlines: &[RedlineCue],
) {
    draw_background(vertices, viewport.backdrop(), side, rig, style, redlines);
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

pub(super) fn draw_guides(
    vertices: &mut Vec<Vertex>,
    rig: CameraRig,
    style: TrackStyle,
    beat_distances: &[f32],
) {
    let gray = 120.0 / 255.0;
    // Use 70/255 for the gameplay beatline; Arcade-Plus uses 100/255.
    let alpha = match rig {
        CameraRig::Native => 70.0 / 255.0,
        CameraRig::ArcadePlus => 100.0 / 255.0,
    };
    let line = Material {
        color: [gray, gray, gray, alpha],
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
}

pub(super) fn draw_dividers(vertices: &mut Vec<Vertex>, style: TrackStyle) {
    for boundary in [-LANE_WIDTH, 0.0, LANE_WIDTH] {
        draw_divider(vertices, boundary, style.opacity);
    }
}

pub(super) fn draw_expanded_surface(vertices: &mut Vec<Vertex>, side: SkinSide, style: TrackStyle) {
    if style.lane_widen <= 0. {
        return;
    }
    let alpha = style.lane_widen * style.opacity;
    // Extra lanes 0 and 5 stay at full lane width
    // `[-12.75, -8.5]` / `[8.5, 12.75]` and extend forward in Z (`53.5 + 100 * ratio`).
    let outer = TRACK_EDGE + LANE_WIDTH;
    let z_span = [TRACK_END * style.lane_widen, TRACK_TAIL];
    for x in [[-outer, -TRACK_EDGE], [TRACK_EDGE, outer]] {
        tint(Texture::ExtraLane(side), alpha).floor(vertices, x, z_span, 0.003);
    }
    draw_borders(vertices, side, outer, alpha, style.phase);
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
        let outer = TRACK_EDGE + LANE_WIDTH;
        for x in [[-outer, -TRACK_EDGE], [TRACK_EDGE, outer]] {
            draw_critical_line(vertices, x, Texture::ExtraCriticalLine, style.lane_widen);
        }
    }
}

pub(super) fn draw_sky_input(
    vertices: &mut Vec<Vertex>,
    viewport: Viewport,
    style: TrackStyle,
    pulse: f32,
) {
    // The base world height of 5.5 corresponds to Arc y = 1.611; widening increases it.
    let sky_y = 5.5 * (1.0 + style.camera_widen * 0.5);
    let pulse = pulse.clamp(200.0 / 255.0, 1.0);
    tint(Texture::SkyInputLine, pulse).wall(
        vertices,
        [-24_000.0, 24_000.0],
        strip(sky_y, 0.255),
        JUDGMENT_Z,
    );
    // Anchor SkyInputLabel to the design edge.
    // `SkyInputLabel` sprite bounds are 1.30 × 0.39 scaled by 0.6667 => half-extents (0.4333, 0.13).
    let design = viewport.design_resolution();
    let blend = viewport.aspect_blend() as f32;
    let label_x = design[0] as f32 * 0.5 / 100.0 + (0.7 + (-0.1 - 0.7) * blend);
    tint(Texture::SkyInputLabel, pulse * (200.0 / 255.0)).wall(
        vertices,
        strip(label_x, 0.65 * 0.6667),
        strip(sky_y + 0.13, 0.195 * 0.6667),
        JUDGMENT_Z + 0.01,
    );
}

fn draw_background(
    vertices: &mut Vec<Vertex>,
    viewport: Viewport,
    side: SkinSide,
    rig: CameraRig,
    style: TrackStyle,
    redlines: &[RedlineCue],
) {
    let screen = [
        [-1.0, -1.0, 1.0],
        [-1.0, 1.0, 1.0],
        [1.0, 1.0, 1.0],
        [1.0, -1.0, 1.0],
    ];
    let standard_4_3 = style
        .background_aspect
        .is_none_or(|a| (1.25..=1.45).contains(&a));
    let uv = if rig == CameraRig::Native && standard_4_3 {
        // Place the 1280×960 background in design space with an aspect-dependent
        // vertical offset and clamp-to-edge horizontal extension.
        let [dw, dh] = viewport.design_resolution();
        let (dw, dh) = (dw as f32, dh as f32);
        let offset_y = if (dh - 720.0).abs() < 0.001 && dw > 1280.0 {
            -dw * 50.0 / 1560.0
        } else {
            0.0
        };
        let half_u = dw / 2560.0;
        let v_top = 0.5 + (offset_y - dh * 0.5) / 960.0;
        let v_bottom = 0.5 + (offset_y + dh * 0.5) / 960.0;
        [[0.5 - half_u, v_bottom], [0.5 + half_u, v_top]]
    } else {
        let aspect = viewport.aspect() / style.background_aspect.unwrap_or(1286.0 / 965.0);
        let width = 1.0_f32.min(aspect);
        let height = 1.0_f32.min(aspect.recip());
        [
            [0.5 - width * 0.5, 0.5 + height * 0.5],
            [0.5 + width * 0.5, 0.5 - height * 0.5],
        ]
    };
    Material {
        uv,
        screen_space: true,
        ..Material::sprite(Texture::Background(side))
    }
    .quad(vertices, screen);

    if let Some(video) = style.video_background {
        let opacity = video.opacity.clamp(0.0, 1.0);
        if opacity > 0.002 {
            let video_aspect = if video.aspect.is_finite() && video.aspect > 0.0 {
                video.aspect
            } else {
                16.0 / 9.0
            };
            let aspect = viewport.aspect() / video_aspect;
            let width = 1.0_f32.min(aspect);
            let height = 1.0_f32.min(aspect.recip());
            let video_uv = [
                [0.5 - width * 0.5, 0.5 + height * 0.5],
                [0.5 + width * 0.5, 0.5 - height * 0.5],
            ];
            Material {
                uv: video_uv,
                color: [1.0, 1.0, 1.0, opacity],
                screen_space: true,
                ..Material::sprite(Texture::VideoBackground)
            }
            .quad(vertices, screen);
        }
        let darken = video.darken.clamp(0.0, 1.0);
        if darken > 0.002 {
            Material {
                color: [0.0, 0.0, 0.0, darken],
                screen_space: true,
                ..Material::sprite(Texture::Solid)
            }
            .quad(vertices, screen);
        }
    }

    // Anomaly overlays and redline warnings sit behind the darken layer and 3D track.
    if style.arcahv_distort > 0.0 {
        Material {
            uv,
            color: [1.0, 1.0, 1.0, style.arcahv_distort.clamp(0.0, 1.0)],
            screen_space: true,
            ..Material::sprite(Texture::ArcahvDistort)
        }
        .quad(vertices, screen);
    }
    if style.arcahv_debris > 0.0 {
        // Official `img/bg/1080/arcahv-debris.png` is 1918x743 (~2.581 aspect) spanning full width.
        let t = style.arcahv_debris_time;
        let dx = 0.014 * (t * 2.7).sin() + 0.007 * (t * 6.3).cos();
        let dy = 0.018 * (t * 2.1).cos() + 0.008 * (t * 5.1).sin();
        let half_w = 1.04_f32;
        let half_h = (half_w * viewport.aspect() / (1918.0 / 743.0)).min(1.04);
        Material {
            color: [1.0, 1.0, 1.0, style.arcahv_debris.clamp(0.0, 1.0)],
            screen_space: true,
            ..Material::sprite(Texture::ArcahvDebris)
        }
        .quad(
            vertices,
            [
                [-half_w + dx, -half_h + dy, 1.0],
                [-half_w + dx, half_h + dy, 1.0],
                [half_w + dx, half_h + dy, 1.0],
                [half_w + dx, -half_h + dy, 1.0],
            ],
        );
    }
    for cue in redlines {
        let fade_in = (cue.elapsed / 0.15).clamp(0.0, 1.0);
        let fade_out_window = (cue.duration * 0.25).clamp(0.02, 0.15);
        let remaining = (cue.duration - cue.elapsed).max(0.0);
        let fade_out = (remaining / fade_out_window).clamp(0.0, 1.0);
        let alpha = fade_in * fade_out;
        if alpha <= 0.002 {
            continue;
        }
        let seed = cue.seed as f32 * 0.73;
        let shake_phase = (cue.elapsed - 0.15).max(0.0);
        let jitter = if shake_phase > 0.0 {
            0.011 * (shake_phase * 48.0 + seed).sin()
                + 0.006 * (shake_phase * 83.0 + seed * 1.7).cos()
        } else {
            0.0
        };
        let center_y = 1.0 - 2.0 * cue.y + jitter;
        // Official `img/redline.png` is 44px tall at 1080p -> 44/1080 half-height in NDC.
        let half_h = 44.0 / 1080.0;
        Material {
            color: [1.0, 1.0, 1.0, alpha],
            screen_space: true,
            ..Material::sprite(Texture::Redline)
        }
        .quad(
            vertices,
            [
                [-1.05, center_y - half_h, 1.0],
                [-1.05, center_y + half_h, 1.0],
                [1.05, center_y + half_h, 1.0],
                [1.05, center_y - half_h, 1.0],
            ],
        );
    }

    if style.background_darken > 0.0 {
        // Background darken layer:
        // max alpha 240/255, width 0.96 * backdrop, vertical scale 0.2/1.2 -> (1.2..1.5)/1.2.
        let blend = viewport.aspect_blend() as f32;
        let shown_scale_y = 1.2 + (1.5 - 1.2) * blend;
        let scale_t = style.background_darken_scale.clamp(0.0, 1.0);
        let scale_y = (0.2 + (shown_scale_y - 0.2) * scale_t) / 1.2;
        let half_w = 0.96_f32;
        let half_h = (half_w * viewport.aspect() * scale_y).max(0.15);
        Material {
            color: [
                0.0,
                0.0,
                0.0,
                style.background_darken.clamp(0.0, 1.0) * (240.0 / 255.0),
            ],
            screen_space: true,
            ..Material::sprite(Texture::BackgroundDarken)
        }
        .quad(
            vertices,
            [
                [-half_w, -half_h, 1.0],
                [-half_w, half_h, 1.0],
                [half_w, half_h, 1.0],
                [half_w, -half_h, 1.0],
            ],
        );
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

fn draw_critical_line(vertices: &mut Vec<Vertex>, x: [f32; 2], texture: Texture, alpha: f32) {
    // The bottom-pivot sprite turns about X by +90° in ArcEditor.
    Material {
        uv: [[0., 0.], [1., 1.]],
        ..tint(texture, alpha)
    }
    .floor(vertices, x, JUDGMENT_SPRITE_DEPTH, 0.02);
}

fn draw_divider(vertices: &mut Vec<Vertex>, boundary: f32, alpha: f32) {
    // Place two bottom-pivot sprites back to back at reference Z = 3.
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
