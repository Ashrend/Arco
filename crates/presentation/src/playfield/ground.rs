use arcade_chart::{ChartTimeMs, Event, EventKind, TimingGroupAttributes, TimingGroupId};
use arcade_playback::{BeatLine, SceneFrame, ScrollMap};

use super::{
    CameraMode, NoteHit, Preview, SkinSide, Texture, Vertex,
    flash::LongFlashes,
    mesh::{Material, selected_tint, strip},
    track::lane_center,
};

const NOTE_HALF_WIDTH: f32 = 2.47 * 1.53 * 0.5;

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
        );
    }
}

pub(super) fn draw_notes(
    vertices: &mut Vec<Vertex>,
    preview: &Preview<'_>,
    side: SkinSide,
    camera: CameraMode,
    scene: &SceneFrame,
    flashes: &mut LongFlashes,
) {
    let style = Style {
        side,
        camera,
        is_draft: false,
    };
    draw_group(
        vertices,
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
            vertices,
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
        let attributes = draft
            .group
            .and_then(|id| preview.chart.timing_group(id))
            .map(|group| &group.attributes);
        draw_group(
            vertices,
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
}

#[derive(Clone, Copy)]
struct Style {
    side: SkinSide,
    camera: CameraMode,
    is_draft: bool,
}

fn draw_group(
    vertices: &mut Vec<Vertex>,
    preview: &Preview<'_>,
    Style {
        side,
        camera,
        is_draft,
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
                if note.lane <= 5 && preview.note_visible(note.timing, no_input) =>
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
                let alpha = (100.0 - distance).min(10.0) / 10.0;
                Material {
                    color: selected_tint(if is_draft { alpha * 0.65 } else { alpha }, selected),
                    note: hit,
                    ..Material::sprite(Texture::Tap(side))
                }
                .floor(
                    vertices,
                    strip(lane_center(note.lane), NOTE_HALF_WIDTH),
                    [-distance - length, -distance],
                    0.085,
                );
            }
            EventKind::Hold(note)
                if note.lane <= 5 && preview.note_visible(note.end_timing, no_input) =>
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
                    let opacity = if judging && !is_draft {
                        flashes.opacity(event.id, 4)
                    } else if !judging && fade_after < now {
                        0.5
                    } else {
                        1.0
                    };
                    let alpha = (220.0 / 255.0) * opacity;
                    Material {
                        color: selected_tint(if is_draft { alpha * 0.65 } else { alpha }, selected),
                        note: hit,
                        ..Material::sprite(Texture::Hold(side, selected || judging))
                    }
                    .floor(
                        vertices,
                        strip(lane_center(note.lane), NOTE_HALF_WIDTH),
                        bounds,
                        0.070,
                    );
                }
            }
            _ => {}
        }
    }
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
