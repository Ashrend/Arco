use arcade_chart::{ChartTimeMs, Event, EventKind, TimingGroupAttributes, TimingGroupId};
use arcade_playback::{BeatLine, SceneFrame, ScrollMap};

use super::{
    CameraMode, GuideAxis, NoteHit, Preview, SkinSide, Texture, Vertex,
    flash::LongFlashes,
    mesh::{MINIMUM_HALF_PIXELS, Material, selected_tint, strip},
    track::lane_center,
};

const NOTE_HALF_WIDTH: f32 = 2.47 * 1.53 * 0.5;

pub(super) fn approach_opacity(now: ChartTimeMs, note: ChartTimeMs) -> f32 {
    ((9000.0 - note.0.saturating_sub(now.0) as f32) / 1000.0).clamp(0.0, 1.0)
}

pub(super) fn draw_grid(vertices: &mut Vec<Vertex>, edge: f32, lines: &[BeatLine]) {
    let colors = [
        [0.047, 0.831, 0.831, 1.0],
        [0.25, 0.840, 0.339, 0.941],
        [1.0, 0.490, 0.490, 0.882],
        [0.667, 0.329, 0.627, 0.824],
        [1.0, 0.624, 0.0, 0.824],
        [0.593, 0.562, 0.651, 0.765],
    ];
    for line in lines {
        if line.distance.abs() < 0.001 {
            continue;
        }
        let half_width = 0.1 - 0.0105 * f32::from(line.importance);
        Material::solid(colors[usize::from(line.importance)]).floor_guide(
            vertices,
            [-edge, edge],
            strip(-line.distance, half_width),
            0.025,
            GuideAxis::Beat,
            MINIMUM_HALF_PIXELS,
        );
    }
}

#[derive(Clone, Copy)]
pub(super) struct GroundStyle {
    pub side: SkinSide,
    pub camera: CameraMode,
    pub hold_opacity: f32,
}

pub(super) fn draw_notes(
    vertices: &mut Vec<Vertex>,
    foreground: &mut Vec<Vertex>,
    preview: &Preview<'_>,
    style: GroundStyle,
    scene: &SceneFrame,
    flashes: &mut LongFlashes,
) {
    let mut layers = Layers {
        holds: vertices,
        foreground,
    };
    let style = Style {
        side: style.side,
        camera: style.camera,
        is_draft: false,
        hold_opacity: style.hold_opacity,
    };
    draw_group(
        &mut layers,
        preview,
        style,
        None,
        preview.chart.events(),
        None,
        flashes,
    );
    for group in preview.chart.timing_groups() {
        if scene.is_group_hidden(group.id) {
            continue;
        }
        draw_group(
            &mut layers,
            preview,
            style,
            Some(group.id),
            group.events(),
            Some(&group.attributes),
            flashes,
        );
    }
    for draft in preview.draft.into_iter().flat_map(|draft| draft.notes) {
        if draft
            .group
            .is_some_and(|group| scene.is_group_hidden(group))
        {
            continue;
        }
        let attributes = draft.group.and_then(|id| {
            preview
                .draft
                .and_then(|d| d.group_attributes(preview.chart, id))
                .or_else(|| preview.chart.timing_group(id).map(|g| &g.attributes))
        });
        draw_group(
            &mut layers,
            preview,
            Style {
                is_draft: true,
                ..style
            },
            draft.group,
            std::slice::from_ref(&draft.event),
            attributes,
            flashes,
        );
    }
    layers.holds.append(layers.foreground);
}

struct Layers<'a> {
    holds: &'a mut Vec<Vertex>,
    foreground: &'a mut Vec<Vertex>,
}

#[derive(Clone, Copy)]
struct Style {
    side: SkinSide,
    camera: CameraMode,
    is_draft: bool,
    hold_opacity: f32,
}

fn draw_group(
    layers: &mut Layers<'_>,
    preview: &Preview<'_>,
    Style {
        side,
        camera,
        is_draft,
        hold_opacity,
    }: Style,
    group: Option<TimingGroupId>,
    events: &[Event],
    attributes: Option<&TimingGroupAttributes>,
    flashes: &mut LongFlashes,
) {
    let scroll = preview.timeline.scroll(group);
    let now = preview.time;
    let no_input = attributes.is_some_and(TimingGroupAttributes::no_input);
    for event in events {
        if !is_draft && preview.draft.is_some_and(|draft| draft.hides(event.id)) {
            continue;
        }
        let selected = is_draft;
        let hit = (!is_draft).then_some(NoteHit {
            id: event.id,
            parent_arc: None,
        });
        match &event.kind {
            EventKind::Tap(note)
                if note.lane.is_valid() && preview.note_visible(note.timing, no_input) =>
            {
                let distance = scroll.distance(now, note.timing) as f32;
                if !(-100.0..100.0).contains(&distance) {
                    continue;
                }
                let depth_scale = if camera == CameraMode::Gameplay {
                    (2.0 + 5.1 * (distance / 100.0).max(0.0)) * 1.53
                } else {
                    2.0
                };
                let length = 0.64 * depth_scale;
                let alpha = approach_opacity(now, note.timing);
                if alpha == 0.0 {
                    continue;
                }
                Material {
                    color: selected_tint(if is_draft { alpha * 0.65 } else { alpha }, selected),
                    note: hit,
                    ..Material::sprite(Texture::Tap(side))
                }
                .floor(
                    layers.foreground,
                    strip(lane_center(note.lane), NOTE_HALF_WIDTH),
                    [-distance - length, -distance],
                    0.04,
                );
            }
            EventKind::Hold(note)
                if note.lane.is_valid() && preview.note_visible(note.end_timing, no_input) =>
            {
                let judging = preview.auto_judge && !no_input && note.timing <= now;
                let span = hold_span(
                    scroll,
                    now,
                    [note.timing, note.end_timing],
                    no_input || judging,
                );
                let fade_after = if attributes.is_some_and(TimingGroupAttributes::fading_holds) {
                    scroll.first_hold_judge(
                        note.timing,
                        note.end_timing,
                        preview.chart.timing_point_density_factor,
                    )
                } else {
                    note.timing
                };
                if let Some(bounds) = span {
                    let brightness = if judging && !is_draft {
                        flashes.brightness(event.id, 4)
                    } else if !judging && fade_after < now {
                        0.5
                    } else {
                        1.0
                    };
                    let alpha = approach_opacity(now, note.timing)
                        * hold_opacity
                        * if is_draft { 0.65 } else { 1.0 };
                    if alpha == 0.0 {
                        continue;
                    }
                    let mut color = selected_tint(alpha, selected);
                    for channel in &mut color[..3] {
                        *channel *= brightness;
                    }
                    Material {
                        color,
                        note: hit,
                        ..Material::sprite(Texture::Hold(side, selected || judging))
                    }
                    .floor(
                        layers.holds,
                        strip(lane_center(note.lane), NOTE_HALF_WIDTH),
                        bounds,
                        0.03,
                    );
                }
            }
            EventKind::Flick(note) if preview.note_visible(note.timing, no_input) => {
                let distance = scroll.distance(now, note.timing) as f32;
                let alpha = approach_opacity(now, note.timing);
                if (-100.0..100.0).contains(&distance) && alpha > 0.0 {
                    Material {
                        note: hit,
                        color: selected_tint(alpha * if is_draft { 0.65 } else { 1.0 }, selected),
                        ..Material::sprite(Texture::Flick)
                    }
                    .quad(
                        layers.foreground,
                        flick_quad(note.position, note.velocity, -distance),
                    );
                }
            }
            _ => {}
        }
    }
}

pub(super) fn flick_center([x, y]: [f32; 2], z: f32) -> [f32; 3] {
    [x * 8.5 - 4.25, y * 5.5 + 0.02, z]
}

fn flick_quad(position: [f32; 2], [dx, dy]: [f32; 2], z: f32) -> [[f32; 3]; 4] {
    // The source sprite points up. atan2 also gives a vertical arrow for zero velocity.
    let [x, y, z] = flick_center(position, z);
    let (sin, cos) = dx.atan2(dy).sin_cos();
    let half_w = 82.0 * 3.0 / 200.0;
    let half_h = 99.0 * 4.0 / 200.0;
    [
        [-half_w, -half_h],
        [-half_w, half_h],
        [half_w, half_h],
        [half_w, -half_h],
    ]
    .map(|[u, v]| [x + u * cos + v * sin, y - u * sin + v * cos, z])
}

fn hold_span(
    scroll: &ScrollMap,
    now: ChartTimeMs,
    times: [ChartTimeMs; 2],
    clip_start: bool,
) -> Option<[f32; 2]> {
    let mut near = if clip_start && times[0] <= now {
        0.0
    } else {
        scroll.distance(now, times[0]) as f32
    };
    let mut far = scroll.distance(now, times[1]) as f32;
    if far < near {
        std::mem::swap(&mut near, &mut far);
    }
    let [start, end] = [near.max(-100.0), far.min(100.0)];
    (near.is_finite() && far.is_finite() && start < end).then_some([-end, -start])
}
