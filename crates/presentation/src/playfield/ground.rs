use arco_chart::{ChartTimeMs, Event, EventKind, TimingGroupAttributes};
use arco_playback::flick_world as flick_center;
use arco_playback::{BeatLine, IndexedGround, SceneFrame, ScrollMap};

use super::{
    CameraMode, CameraRig, GuideAxis, NoteHit, NoteQuad, Preview, SkinSide, Texture, Vertex,
    flash::LongFlashes,
    mesh::{
        EDITOR_GRID_HALF_PIXELS, EDITOR_GRID_MAJOR_HALF_PIXELS, MINIMUM_HALF_PIXELS, Material,
        draft_tint, floor_corners, strip,
    },
    track::lane_center,
};

const NOTE_HALF_WIDTH: f32 = 2.47 * 1.53 * 0.5;
const NATIVE_TAP_HALF_WIDTH: f32 = 3.82 * 0.5;
const NATIVE_HOLD_HALF_WIDTH: f32 = 3.825 * 0.5;

/// Fade notes in across world distance `90..100`.
pub(super) fn tap_alpha(distance: f32) -> f32 {
    ((90.0 - distance) / 10.0).clamp(0.0, 1.0)
}

fn approach_opacity(now: ChartTimeMs, note: ChartTimeMs) -> f32 {
    ((9000.0 - note.0.saturating_sub(now.0) as f32) / 1000.0).clamp(0.0, 1.0)
}

/// Scale tap depth by distance and scroll speed.
fn tap_length(distance: f32, velocity: f32) -> f32 {
    let speed_factor = (velocity.abs() * 0.015).clamp(1.0, 1.5);
    (2.0 + 3.4 * (distance / 100.0) * speed_factor).max(0.0)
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
        let half_width = 0.115 - 0.010 * f32::from(line.importance);
        let distance = ((line.distance - 15.0) / 70.0).clamp(0.0, 1.0);
        let fade = distance * distance * (3.0 - 2.0 * distance);
        let mut color = colors[usize::from(line.importance)];
        let (near, far) = if line.importance <= 1 {
            (EDITOR_GRID_MAJOR_HALF_PIXELS, MINIMUM_HALF_PIXELS)
        } else {
            color[3] *= 1.0 - 0.52 * fade;
            (EDITOR_GRID_HALF_PIXELS, 0.50)
        };
        Material::solid(color).floor_guide(
            vertices,
            [-edge, edge],
            strip(-line.distance, half_width),
            0.025,
            GuideAxis::Beat,
            near + (far - near) * fade,
        );
    }
}

#[cfg(test)]
#[test]
fn editor_grid_uses_wider_primary_beats() {
    let lines = [1, 2].map(|importance| BeatLine {
        time: ChartTimeMs(100),
        distance: 10.0,
        importance,
    });
    let mut vertices = Vec::new();
    draw_grid(&mut vertices, 8.5, &lines);
    assert_eq!(vertices[0].guide.minimum, EDITOR_GRID_MAJOR_HALF_PIXELS);
    assert_eq!(vertices[6].guide.minimum, EDITOR_GRID_HALF_PIXELS);
    assert!(vertices[0].guide.offset.abs() > vertices[6].guide.offset.abs());
}

#[cfg(test)]
#[test]
fn distant_subdivision_guides_are_thinner_and_less_opaque() {
    let lines = [15.0, 50.0, 85.0].map(|distance| BeatLine {
        time: ChartTimeMs(100),
        distance,
        importance: 2,
    });
    let mut vertices = Vec::new();
    draw_grid(&mut vertices, 8.5, &lines);
    assert_eq!(
        vertices[6].guide.minimum,
        (EDITOR_GRID_HALF_PIXELS + 0.50) * 0.5
    );
    assert_eq!(vertices[12].guide.minimum, 0.50);
    assert!(vertices[12].color[3] < vertices[6].color[3]);
}

#[derive(Clone, Copy)]
pub(super) struct GroundStyle {
    pub side: SkinSide,
    pub camera: CameraMode,
    pub rig: CameraRig,
    pub hold_opacity: f32,
}

pub(super) fn draw_notes(
    mut layers: Layers<'_>,
    preview: &Preview<'_>,
    style: GroundStyle,
    scene: &SceneFrame,
    flashes: &mut LongFlashes,
    scratch: &mut super::NoteScratch,
) {
    let style = Style {
        side: style.side,
        camera: style.camera,
        rig: style.rig,
        is_draft: false,
        hold_opacity: style.hold_opacity,
    };
    let timeline = preview.timeline;
    layers.flicks.clear();
    layers.flick_quads.clear();
    for (slot, index) in timeline.render_index().groups.iter().enumerate() {
        if !index.has_ground_notes() || index.id.is_some_and(|id| scene.is_group_hidden(id)) {
            continue;
        }
        let group = slot
            .checked_sub(1)
            .map(|index| &preview.chart.timing_groups()[index]);
        let attributes = group.map(|group| &group.attributes);
        let events = group.map_or_else(|| preview.chart.events(), |group| group.events());
        let now_offset = scratch.offsets[index.scroll_slot];
        let no_input = attributes.is_some_and(TimingGroupAttributes::no_input);
        let oldest = if preview.auto_judge && !no_input {
            preview.time
        } else {
            ChartTimeMs(preview.time.0.saturating_sub(120))
        };
        index.ground_candidates(
            preview.time,
            now_offset,
            preview.auto_judge || no_input,
            oldest,
            &mut scratch.ground,
        );
        draw_group(
            &mut layers,
            preview,
            style,
            (timeline.scroll_by_slot(index.scroll_slot), now_offset),
            scratch
                .ground
                .iter()
                .map(|note| (&events[note.event_index], Some(note))),
            attributes,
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
        let slot = timeline.scroll_slot(draft.group);
        draw_group(
            &mut layers,
            preview,
            Style {
                is_draft: true,
                ..style
            },
            (timeline.scroll_by_slot(slot), scratch.offsets[slot]),
            std::iter::once((&draft.event, None)),
            attributes,
            flashes,
        );
    }
    // Official Arcaea drawNotes draws Holds (-1_000_003), then Taps (-1_000_002 Pass 3), then Flicks (-1_000_002 Pass 4).
    layers.foreground.append(layers.flicks);
    if let Some(quads) = layers.quads.as_deref_mut() {
        quads[1].append(layers.flick_quads);
    }
    layers.holds.append(layers.foreground);
}

pub(super) struct Layers<'a> {
    pub holds: &'a mut Vec<Vertex>,
    pub foreground: &'a mut Vec<Vertex>,
    pub flicks: &'a mut Vec<Vertex>,
    pub quads: Option<&'a mut [Vec<NoteQuad>; 2]>,
    pub flick_quads: &'a mut Vec<NoteQuad>,
}

#[derive(Clone, Copy)]
enum GroundBucket {
    Hold,
    Tap,
    Flick,
}

impl Layers<'_> {
    fn quad(&mut self, material: Material, corners: [[f32; 3]; 4], bucket: GroundBucket) {
        if let Some(quads) = &mut self.quads {
            if corners.iter().flatten().all(|value| value.is_finite()) {
                let target = match bucket {
                    GroundBucket::Hold => &mut quads[0],
                    GroundBucket::Tap => &mut quads[1],
                    GroundBucket::Flick => &mut self.flick_quads,
                };
                target.push(material.note_quad(corners));
            }
        } else {
            let vertices = match bucket {
                GroundBucket::Hold => &mut *self.holds,
                GroundBucket::Tap => &mut *self.foreground,
                GroundBucket::Flick => &mut *self.flicks,
            };
            material.quad(vertices, corners);
        }
    }
}

#[derive(Clone, Copy)]
struct Style {
    side: SkinSide,
    camera: CameraMode,
    rig: CameraRig,
    is_draft: bool,
    hold_opacity: f32,
}

fn draw_group<'a>(
    layers: &mut Layers<'_>,
    preview: &Preview<'_>,
    Style {
        side,
        camera,
        rig,
        is_draft,
        hold_opacity,
    }: Style,
    (scroll, now_offset): (&ScrollMap, f64),
    events: impl IntoIterator<Item = (&'a Event, Option<&'a IndexedGround>)>,
    attributes: Option<&TimingGroupAttributes>,
    flashes: &mut LongFlashes,
) {
    let now = preview.time;
    let no_input = attributes.is_some_and(TimingGroupAttributes::no_input);
    for (event, indexed) in events {
        if !is_draft && preview.draft.is_some_and(|draft| draft.hides(event.id)) {
            continue;
        }
        let hit = (!is_draft).then_some(NoteHit {
            id: event.id,
            parent_arc: None,
        });
        match &event.kind {
            EventKind::Tap(note)
                if note.lane.is_valid() && preview.note_visible(note.timing, no_input) =>
            {
                let offset =
                    indexed.map_or_else(|| scroll.offset_at(note.timing), |entry| entry.offsets[0]);
                let distance = (offset - now_offset) as f32;
                if !(-100.0..100.0).contains(&distance) {
                    continue;
                }
                let length = if camera == CameraMode::Gameplay {
                    tap_length(
                        distance,
                        indexed.map_or_else(
                            || scroll.velocity_at(note.timing) as f32,
                            |entry| entry.velocity as f32,
                        ),
                    )
                } else {
                    2.0
                };
                let alpha = tap_alpha(distance);
                if alpha == 0.0 {
                    continue;
                }
                let tap_half_width = match rig {
                    CameraRig::Native => NATIVE_TAP_HALF_WIDTH,
                    CameraRig::ArcadePlus => NOTE_HALF_WIDTH,
                };
                let material = Material {
                    color: tap_tint(alpha, is_draft),
                    note: hit,
                    ..Material::sprite(Texture::Tap(side))
                };
                layers.quad(
                    material,
                    floor_corners(
                        strip(lane_center(note.lane), tap_half_width),
                        [-distance - length, -distance],
                        0.04,
                    ),
                    GroundBucket::Tap,
                );
            }
            EventKind::Hold(note)
                if note.lane.is_valid() && preview.note_visible(note.end_timing, no_input) =>
            {
                let judging = !is_draft && preview.auto_judge && !no_input && note.timing <= now;
                let offsets = indexed.map_or_else(
                    || {
                        [
                            scroll.offset_at(note.timing),
                            scroll.offset_at(note.end_timing),
                        ]
                    },
                    |entry| entry.offsets,
                );
                let span = hold_span(
                    offsets.map(|offset| (offset - now_offset) as f32),
                    (no_input || judging) && note.timing <= now,
                );
                let fade_after = if attributes.is_some_and(TimingGroupAttributes::fading_holds) {
                    indexed.map_or_else(
                        || {
                            scroll.first_hold_judge(
                                note.timing,
                                note.end_timing,
                                preview.chart.timing_point_density_factor,
                            )
                        },
                        |entry| entry.first_hold_judge,
                    )
                } else {
                    note.timing
                };
                if let Some(bounds) = span {
                    let brightness = if is_draft {
                        1.0
                    } else if judging {
                        flashes.brightness(event.id, 4)
                    } else if !judging && fade_after < now {
                        0.5
                    } else {
                        1.0
                    };
                    let hold_half_width = match rig {
                        CameraRig::Native => NATIVE_HOLD_HALF_WIDTH,
                        CameraRig::ArcadePlus => NOTE_HALF_WIDTH,
                    };
                    // Official RenderHoldNote::slot_163 modulates opacity with flash (0.85/1.0), not RGB.
                    let mut color = [1.0, 1.0, 1.0, hold_opacity * brightness];
                    if is_draft {
                        color = draft_tint(0.72);
                    }
                    if color[3] == 0.0 {
                        continue;
                    }
                    let material = Material {
                        color,
                        note: hit,
                        ..Material::sprite(Texture::Hold(side, judging))
                    };
                    layers.quad(
                        material,
                        floor_corners(strip(lane_center(note.lane), hold_half_width), bounds, 0.03),
                        GroundBucket::Hold,
                    );
                }
            }
            EventKind::Flick(note) if preview.note_visible(note.timing, no_input) => {
                let offset =
                    indexed.map_or_else(|| scroll.offset_at(note.timing), |entry| entry.offsets[0]);
                let distance = (offset - now_offset) as f32;
                let alpha = approach_opacity(now, note.timing);
                if (-100.0..100.0).contains(&distance) && alpha > 0.0 {
                    let material = Material {
                        note: hit,
                        color: tap_tint(alpha, is_draft),
                        ..Material::sprite(Texture::Flick)
                    };
                    layers.quad(
                        material,
                        flick_quad(note.position, note.velocity, -distance),
                        GroundBucket::Flick,
                    );
                }
            }
            _ => {}
        }
    }
}

fn tap_tint(alpha: f32, is_draft: bool) -> [f32; 4] {
    if is_draft {
        draft_tint(alpha * 0.78)
    } else {
        [1.0, 1.0, 1.0, alpha]
    }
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

fn hold_span([mut near, mut far]: [f32; 2], clip_start: bool) -> Option<[f32; 2]> {
    if clip_start {
        near = 0.0;
    }
    if far < near {
        std::mem::swap(&mut near, &mut far);
    }
    let [start, end] = [near.max(-100.0), far.min(100.0)];
    (near.is_finite() && far.is_finite() && start < end).then_some([-end, -start])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passed_taps_shrink_with_signed_distance() {
        // Past the judgment plane, the note
        // continues shrinking, including under negative BPM.
        assert!((tap_length(-25.0, 100.0) - 0.725).abs() < 1e-6);
        assert_eq!(tap_length(-100.0, 100.0), 0.0);
        assert_eq!(tap_length(-25.0, -100.0), tap_length(-25.0, 100.0));
        assert_eq!(tap_length(0.0, 100.0), 2.0);
    }

    #[test]
    fn hold_clipped_to_judgment_is_visible_with_both_endpoints_outside_the_offset_window() {
        use crate::playfield::{Playfield, Viewport};
        use arco_playback::Timeline;
        let chart = arco_aff::decode(b"-\ntiming(0,10000,4);timing(1000,-10000,4);hold(0,2000,1);")
            .unwrap()
            .chart;
        let timeline = Timeline::for_aff(&chart);
        let mut playfield = Playfield::default();
        let viewport = Viewport::new([0, 0], [1280, 720]).unwrap();
        let preview = Preview {
            chart: &chart,
            timeline: &timeline,
            time: ChartTimeMs(1000),
            group: None,
            grid_density: 0.0,
            selected: &[],
            draft: None,
            auto_judge: true,
            play_start: None,
        };
        let frame = playfield.prepare_preview(viewport, None, preview);
        assert!(frame.vertices.iter().any(|v| {
            v.texture == Texture::Hold(SkinSide::Light, true) && v.position[2] == 0.0
        }));
        let frame = playfield.prepare_preview(
            viewport,
            None,
            Preview {
                auto_judge: false,
                ..preview
            },
        );
        assert!(
            !frame
                .vertices
                .iter()
                .any(|v| matches!(v.texture, Texture::Hold(_, _)))
        );
    }
}
