use std::collections::{BTreeMap, HashMap};

use arcade_chart::{
    ArcLineType, Chart, ChartTimeMs, EventId, EventKind, GroundLane, Timing, TimingGroupAttributes,
    TimingGroupId,
};
use arcade_editor::DraftPreview;
use arcade_playback::Timeline;
use arcade_presentation::playfield::{CameraMode, Playfield, Preview, Viewport};
use serde::{Deserialize, Serialize};

/// Concise Arcaea spatial reference served as MCP resource `arcade://guide/spatial`.
pub const ARCAEA_SPATIAL_GUIDE: &str = r#"# Arcaea Spatial & AFF Reference (Arcade-Go)

## 1. Unified Coordinate System (Arc Coordinates)
- **Horizontal X (`arc_x`)**:
  - Track left outer edge = `-0.50`, Track right outer edge = `1.50` (total 4-lane track span = `2.0`).
  - **4 Ground Lanes** (each lane width = `0.50`):
    - Lane 1 center = `-0.25` (range `[-0.50, 0.00]`)
    - Lane 2 center = ` 0.25` (range `[ 0.00, 0.50]`)
    - Lane 3 center = ` 0.75` (range `[ 0.50, 1.00]`)
    - Lane 4 center = ` 1.25` (range `[ 1.00, 1.50]`)
    - Extra Lanes (when widened): Lane 0 center = `-0.75`, Lane 5 center = `1.75`.
  - Formula: `arc_x = (lane - 1.5) / 2.0`, decimal ground position `p` maps to `arc_x = 2.0 * p - 0.5`.
  - Center of playfield = `X = 0.50`.
- **Vertical Y (`arc_y`)**:
  - Ground judgment plane = `Y = 0.00` (Taps and Holds sit at `Y = 0.00`).
  - Standard Sky Input Line = `Y = 1.00` (typical playable sky range `Y in [0.00, 1.00]`; decorative/void art may extend beyond).
- **World 3D Mapping**:
  - `world_x = arc_x * 8.5 - 4.25` (center at `0.0`, each lane `4.25` wide).
  - `world_y = arc_y * 4.5 + 1.0` for arcs/arctaps (`0.0` for ground notes).
  - `world_z = -scroll_distance(now, note_time)` (future notes approach from negative Z toward judgment line `Z = 0`).

## 2. Note Types & Visual Effects
- **Solid Arcs (`line_type = Normal`)**: `color = 0` (Blue), `1` (Red), `2` (Green), `3` (Sized tap).
- **Void / Trace Arcs (`line_type = Void`)**: Thin translucent sky trace lines used to host `ArcTap` sky notes or draw geometric art / animations.
- **Designant Arcs (`line_type = Designant`)**: Special styled trace lines.
- **Arc Curves**: `s` (linear), `b` (cubic smoothstep), `si` / `so` (sine in/out on X, linear Y), `sisi` / `siso` / `sosi` / `soso` (independent sine in/out on X and Y).
- **Timing Groups**: Use `noinput` groups for non-playable visual effects / geometric art / camera animations so they never interfere with gameplay scoring.

## 3. Recommended Workflows
- **Visual Effects & Geometric Art**:
  1. Use `timeline_math` (`beat_to_ms`, `snap_time`, `ease_eval`) to align keyframes cleanly to beats.
  2. Put decorative traces in a `noinput` timing group unless meant to carry playable `ArcTap`s.
  3. Stage edits via `transaction_propose` (default `ProposeOnly` mode), then inspect with `viewport_capture_cross_section`, `viewport_capture_orthographic`, and `viewport_capture_frame` / `viewport_capture_strip` before presenting to the charter.
- **Chart Review & Occlusion Auditing**:
  1. Run `chart_diagnose` for the 7-class Arcade-Plus AFF fault checks.
  2. Run `spatial_occlusion` to detect exact camera-projected visual blocking (e.g., high/front arcs or arctaps obscuring ground taps/holds or rear sky notes from the player's camera view).
  3. Inspect flagged timestamps with `viewport_capture_frame` (Gameplay view) and `viewport_capture_cross_section`.
"#;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SpatialObject {
    pub id: u64,
    pub parent_arc_id: Option<u64>,
    pub kind: String,
    pub group_id: Option<u64>,
    pub time_ms: i64,
    pub end_time_ms: Option<i64>,
    pub arc_x: f32,
    pub arc_y: f32,
    pub world_pos: [f32; 3],
    pub lane_hint: String,
    pub color: Option<String>,
    pub no_input: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PairwiseSpacing {
    pub a_id: u64,
    pub b_id: u64,
    pub dx: f32,
    pub dy: f32,
    pub distance_2d: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SpatialSlice {
    pub time_ms: i64,
    pub window_ms: i64,
    pub bpm: f32,
    pub objects: Vec<SpatialObject>,
    pub simultaneous_spacing: Vec<PairwiseSpacing>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrajectoryPoint {
    pub time_ms: i64,
    pub arc_x: f32,
    pub arc_y: f32,
    pub world_pos: [f32; 3],
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ObjectTrajectory {
    pub id: u64,
    pub kind: String,
    pub group_id: Option<u64>,
    pub color: Option<String>,
    pub no_input: bool,
    pub start_ms: i64,
    pub end_ms: i64,
    pub points: Vec<TrajectoryPoint>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SpatialTrajectoryReport {
    pub start_ms: i64,
    pub end_ms: i64,
    pub step_ms: i64,
    pub trajectories: Vec<ObjectTrajectory>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OcclusionEvent {
    pub sample_time_ms: i64,
    pub occluded_id: u64,
    pub occluded_kind: String,
    pub occluded_time_ms: i64,
    pub lead_ms: i64,
    pub occluder_id: u64,
    pub occluder_kind: String,
    pub covered_ratio: f32,
    pub screen_ndc: [f32; 2],
    pub screen_region: String,
    pub severity: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OcclusionReport {
    pub start_ms: i64,
    pub end_ms: i64,
    pub step_ms: i64,
    pub camera_mode: String,
    pub sampled_frames: usize,
    pub total_events: usize,
    pub events: Vec<OcclusionEvent>,
}

pub fn arc_to_world_sky(arc_x: f32, arc_y: f32, z: f32) -> [f32; 3] {
    [arc_x * 8.5 - 4.25, arc_y * 4.5 + 1.0, z]
}

pub fn arc_to_world_ground(arc_x: f32, z: f32) -> [f32; 3] {
    [arc_x * 8.5 - 4.25, 0.0, z]
}

pub fn lane_to_arc_x(lane: f32) -> f32 {
    (lane - 1.5) / 2.0
}

pub fn arc_x_to_lane(arc_x: f32) -> f32 {
    arc_x * 2.0 + 1.5
}

pub fn lane_hint(arc_x: f32, arc_y: f32, is_ground: bool) -> String {
    let horizontal = if arc_x < -0.5 {
        "左轨外"
    } else if arc_x <= 0.0 {
        "1轨"
    } else if arc_x <= 0.5 {
        "2轨"
    } else if arc_x <= 1.0 {
        "3轨"
    } else if arc_x <= 1.5 {
        "4轨"
    } else {
        "右轨外"
    };
    if is_ground {
        format!("地面/{horizontal}")
    } else if (arc_y - 1.0).abs() <= 0.08 {
        format!("天键判定线/{horizontal}")
    } else if arc_y < 0.25 {
        format!("低空/{horizontal}")
    } else if arc_y <= 1.08 {
        format!("空中/{horizontal}")
    } else {
        format!("高空/{horizontal}")
    }
}

pub fn arc_color_label(color: i32, line_type: ArcLineType) -> String {
    match line_type {
        ArcLineType::Void => "void".into(),
        ArcLineType::Designant => "designant".into(),
        ArcLineType::Normal => match color {
            0 => "blue".into(),
            1 => "red".into(),
            2 => "green".into(),
            3 => "sized".into(),
            other => format!("color_{other}"),
        },
    }
}

pub fn arc_kind_label(line_type: ArcLineType) -> &'static str {
    match line_type {
        ArcLineType::Normal => "arc",
        ArcLineType::Void => "void_arc",
        ArcLineType::Designant => "designant_arc",
    }
}

pub fn bpm_at(chart: &Chart, group: Option<TimingGroupId>, time: ChartTimeMs) -> f32 {
    let events = group
        .and_then(|id| chart.timing_group(id))
        .map_or_else(|| chart.events(), |g| g.events());
    let mut timings: Vec<&Timing> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::Timing(t) => Some(t),
            _ => None,
        })
        .collect();
    timings.sort_by_key(|t| t.timing);
    let idx = timings
        .partition_point(|t| t.timing <= time)
        .saturating_sub(1);
    timings.get(idx).map_or(100.0, |t| t.bpm)
}

/// Computes all active objects at `time_ms` (plus instant notes within `±window_ms`).
pub fn spatial_slice(
    chart: &Chart,
    timeline: &Timeline,
    time: ChartTimeMs,
    window_ms: i64,
) -> SpatialSlice {
    let window = window_ms.max(0);
    let mut objects = Vec::new();

    let mut visit_events = |group: Option<TimingGroupId>,
                            events: &[arcade_chart::Event],
                            attrs: Option<&TimingGroupAttributes>| {
        let no_input = attrs.is_some_and(TimingGroupAttributes::no_input);
        let scroll = timeline.scroll(group);
        for event in events {
            match &event.kind {
                EventKind::Tap(tap) if (tap.timing.0 - time.0).abs() <= window => {
                    let x = tap.lane.arc_x();
                    let z = -scroll.distance(time, tap.timing) as f32;
                    objects.push(SpatialObject {
                        id: event.id.raw(),
                        parent_arc_id: None,
                        kind: "tap".into(),
                        group_id: group.map(|g| g.raw() as u64),
                        time_ms: tap.timing.0,
                        end_time_ms: None,
                        arc_x: x,
                        arc_y: 0.0,
                        world_pos: arc_to_world_ground(x, z),
                        lane_hint: lane_hint(x, 0.0, true),
                        color: None,
                        no_input,
                    });
                }
                EventKind::Hold(hold)
                    if hold.timing.0 - window <= time.0 && time.0 <= hold.end_timing.0 + window =>
                {
                    let x = hold.lane.arc_x();
                    let z = -scroll.distance(time, hold.timing.max(time)) as f32;
                    objects.push(SpatialObject {
                        id: event.id.raw(),
                        parent_arc_id: None,
                        kind: "hold".into(),
                        group_id: group.map(|g| g.raw() as u64),
                        time_ms: hold.timing.0,
                        end_time_ms: Some(hold.end_timing.0),
                        arc_x: x,
                        arc_y: 0.0,
                        world_pos: arc_to_world_ground(x, z),
                        lane_hint: lane_hint(x, 0.0, true),
                        color: None,
                        no_input,
                    });
                }
                EventKind::Arc(arc) => {
                    let spec = &arc.spec;
                    if spec.timing.0 - window <= time.0 && time.0 <= spec.end_timing.0 + window {
                        let sample_t = ChartTimeMs(time.0.clamp(spec.timing.0, spec.end_timing.0));
                        let [x, y] = spec.coordinates_at(spec.fraction_at(sample_t));
                        let z = -scroll.distance(time, sample_t) as f32;
                        objects.push(SpatialObject {
                            id: event.id.raw(),
                            parent_arc_id: None,
                            kind: arc_kind_label(spec.line_type).into(),
                            group_id: group.map(|g| g.raw() as u64),
                            time_ms: spec.timing.0,
                            end_time_ms: Some(spec.end_timing.0),
                            arc_x: x,
                            arc_y: y,
                            world_pos: arc_to_world_sky(x, y, z),
                            lane_hint: lane_hint(x, y, false),
                            color: Some(arc_color_label(spec.color, spec.line_type)),
                            no_input,
                        });
                    }
                    for tap in arc.taps() {
                        if (tap.timing.0 - time.0).abs() <= window {
                            let [x, y] = spec.coordinates_at(spec.fraction_at(tap.timing));
                            let z = -scroll.distance(time, tap.timing) as f32;
                            objects.push(SpatialObject {
                                id: tap.id.raw(),
                                parent_arc_id: Some(event.id.raw()),
                                kind: "arctap".into(),
                                group_id: group.map(|g| g.raw() as u64),
                                time_ms: tap.timing.0,
                                end_time_ms: None,
                                arc_x: x,
                                arc_y: y,
                                world_pos: arc_to_world_sky(x, y, z),
                                lane_hint: lane_hint(x, y, false),
                                color: None,
                                no_input,
                            });
                        }
                    }
                }
                EventKind::Flick(flick) if (flick.timing.0 - time.0).abs() <= window => {
                    let [x, y] = flick.position;
                    let z = -scroll.distance(time, flick.timing) as f32;
                    objects.push(SpatialObject {
                        id: event.id.raw(),
                        parent_arc_id: None,
                        kind: "flick".into(),
                        group_id: group.map(|g| g.raw() as u64),
                        time_ms: flick.timing.0,
                        end_time_ms: None,
                        arc_x: x,
                        arc_y: y,
                        world_pos: arc_to_world_sky(x, y, z),
                        lane_hint: lane_hint(x, y, false),
                        color: None,
                        no_input,
                    });
                }
                _ => {}
            }
        }
    };

    visit_events(None, chart.events(), None);
    for group in chart.timing_groups() {
        visit_events(Some(group.id), group.events(), Some(&group.attributes));
    }

    objects.sort_by_key(|o| (o.time_ms, o.id));

    // Compute pairwise 2D spacing for playable / active objects (capped to avoid O(N^2) blowup).
    let mut spacing = Vec::new();
    let active_limit = objects.len().min(24);
    for i in 0..active_limit {
        for j in (i + 1)..active_limit {
            let a = &objects[i];
            let b = &objects[j];
            if a.parent_arc_id == Some(b.id) || b.parent_arc_id == Some(a.id) {
                continue;
            }
            let dx = b.arc_x - a.arc_x;
            let dy = b.arc_y - a.arc_y;
            spacing.push(PairwiseSpacing {
                a_id: a.id,
                b_id: b.id,
                dx,
                dy,
                distance_2d: dx.hypot(dy),
            });
        }
    }

    SpatialSlice {
        time_ms: time.0,
        window_ms: window,
        bpm: bpm_at(chart, None, time),
        objects,
        simultaneous_spacing: spacing,
    }
}

/// Samples spatial trajectories of arcs/holds within `[start_ms, end_ms]`.
pub fn spatial_trajectory(
    chart: &Chart,
    timeline: &Timeline,
    start_ms: i64,
    end_ms: i64,
    step_ms: i64,
    filter_ids: Option<&[u64]>,
) -> SpatialTrajectoryReport {
    let start = start_ms.min(end_ms);
    let end = start_ms.max(end_ms);
    let step = step_ms.clamp(10, 2_000);
    let mut trajectories = Vec::new();

    let mut visit = |group: Option<TimingGroupId>,
                     events: &[arcade_chart::Event],
                     attrs: Option<&TimingGroupAttributes>| {
        let no_input = attrs.is_some_and(TimingGroupAttributes::no_input);
        let scroll = timeline.scroll(group);
        for event in events {
            if let Some(ids) = filter_ids
                && !ids.contains(&event.id.raw())
            {
                continue;
            }
            let EventKind::Arc(arc) = &event.kind else {
                continue;
            };
            let spec = &arc.spec;
            if spec.end_timing.0 < start || spec.timing.0 > end {
                continue;
            }
            let seg_start = spec.timing.0.max(start);
            let seg_end = spec.end_timing.0.min(end);
            let mut points = Vec::new();
            let mut t = seg_start;
            loop {
                let ct = ChartTimeMs(t);
                let [x, y] = spec.coordinates_at(spec.fraction_at(ct));
                let z = -scroll.distance(ChartTimeMs(start), ct) as f32;
                points.push(TrajectoryPoint {
                    time_ms: t,
                    arc_x: x,
                    arc_y: y,
                    world_pos: arc_to_world_sky(x, y, z),
                });
                if t >= seg_end || points.len() >= 128 {
                    break;
                }
                t = (t + step).min(seg_end);
            }
            trajectories.push(ObjectTrajectory {
                id: event.id.raw(),
                kind: arc_kind_label(spec.line_type).into(),
                group_id: group.map(|g| g.raw() as u64),
                color: Some(arc_color_label(spec.color, spec.line_type)),
                no_input,
                start_ms: spec.timing.0,
                end_ms: spec.end_timing.0,
                points,
            });
        }
    };

    visit(None, chart.events(), None);
    for group in chart.timing_groups() {
        visit(Some(group.id), group.events(), Some(&group.attributes));
    }

    SpatialTrajectoryReport {
        start_ms: start,
        end_ms: end,
        step_ms: step,
        trajectories,
    }
}

#[derive(Clone, Debug)]
struct NoteMeta {
    kind: &'static str,
    time_ms: i64,
    parent_arc: Option<EventId>,
    no_input: bool,
    is_void: bool,
}

fn collect_note_meta(chart: &Chart) -> HashMap<EventId, NoteMeta> {
    let mut map = HashMap::new();
    let mut visit = |events: &[arcade_chart::Event], attrs: Option<&TimingGroupAttributes>| {
        let no_input = attrs.is_some_and(TimingGroupAttributes::no_input);
        for event in events {
            match &event.kind {
                EventKind::Tap(t) => {
                    map.insert(
                        event.id,
                        NoteMeta {
                            kind: "tap",
                            time_ms: t.timing.0,
                            parent_arc: None,
                            no_input,
                            is_void: false,
                        },
                    );
                }
                EventKind::Hold(h) => {
                    map.insert(
                        event.id,
                        NoteMeta {
                            kind: "hold",
                            time_ms: h.timing.0,
                            parent_arc: None,
                            no_input,
                            is_void: false,
                        },
                    );
                }
                EventKind::Flick(f) => {
                    map.insert(
                        event.id,
                        NoteMeta {
                            kind: "flick",
                            time_ms: f.timing.0,
                            parent_arc: None,
                            no_input,
                            is_void: false,
                        },
                    );
                }
                EventKind::Arc(a) => {
                    let is_void = a.spec.line_type != ArcLineType::Normal;
                    map.insert(
                        event.id,
                        NoteMeta {
                            kind: arc_kind_label(a.spec.line_type),
                            time_ms: a.spec.timing.0,
                            parent_arc: None,
                            no_input,
                            is_void,
                        },
                    );
                    for tap in a.taps() {
                        map.insert(
                            tap.id,
                            NoteMeta {
                                kind: "arctap",
                                time_ms: tap.timing.0,
                                parent_arc: Some(event.id),
                                no_input,
                                is_void: false,
                            },
                        );
                    }
                }
                _ => {}
            }
        }
    };
    visit(chart.events(), None);
    for group in chart.timing_groups() {
        visit(group.events(), Some(&group.attributes));
    }
    map
}

fn project_clip(vp: &[[f32; 4]; 4], pos: [f32; 3]) -> Option<[f32; 3]> {
    let x = vp[0][0] * pos[0] + vp[1][0] * pos[1] + vp[2][0] * pos[2] + vp[3][0];
    let y = vp[0][1] * pos[0] + vp[1][1] * pos[1] + vp[2][1] * pos[2] + vp[3][1];
    let z = vp[0][2] * pos[0] + vp[1][2] * pos[1] + vp[2][2] * pos[2] + vp[3][2];
    let w = vp[0][3] * pos[0] + vp[1][3] * pos[1] + vp[2][3] * pos[2] + vp[3][3];
    if w <= 1e-4 {
        return None;
    }
    let inv = 1.0 / w;
    Some([x * inv, y * inv, z * inv])
}

fn screen_region_label(ndc: [f32; 2]) -> String {
    let horiz = if ndc[0] < -0.33 {
        "左"
    } else if ndc[0] > 0.33 {
        "右"
    } else {
        "中"
    };
    let vert = if ndc[1] > 0.25 {
        "上"
    } else if ndc[1] < -0.25 {
        "下"
    } else {
        "中"
    };
    if horiz == "中" && vert == "中" {
        "正中".into()
    } else {
        format!("{horiz}{vert}")
    }
}

/// Software rasterization of `Playfield::build` 3D geometry to detect true camera-projected visual occlusion.
#[allow(clippy::too_many_arguments)]
pub fn analyze_occlusion(
    chart: &Chart,
    timeline: &Timeline,
    draft: Option<DraftPreview<'_>>,
    start_ms: i64,
    end_ms: i64,
    step_ms: i64,
    camera_mode: CameraMode,
    min_covered_ratio: f32,
    include_void_occluders: bool,
) -> OcclusionReport {
    const RASTER_W: usize = 240;
    const RASTER_H: usize = 135;

    let start = start_ms.min(end_ms);
    let end = start_ms.max(end_ms);
    let step = step_ms.clamp(25, 1_000);
    let threshold = min_covered_ratio.clamp(0.05, 0.95);
    let meta = collect_note_meta(chart);

    let mut playfield = Playfield::default();
    playfield.camera_mode = camera_mode;
    playfield.hide_track_cursor = true;
    let viewport = Viewport::new([0, 0], [1280, 720]).expect("valid viewport");

    // Deduplicate by (occluded_id, occluder_id), keeping peak covered_ratio across sample frames.
    let mut best_events: BTreeMap<(u64, u64), OcclusionEvent> = BTreeMap::new();
    let mut sampled_frames = 0usize;

    let mut depth_buf = vec![f32::INFINITY; RASTER_W * RASTER_H];
    let mut winner_buf: Vec<Option<EventId>> = vec![None; RASTER_W * RASTER_H];

    let mut t = start;
    while sampled_frames < 120 {
        sampled_frames += 1;
        let sample_time = ChartTimeMs(t);
        let preview = Preview {
            chart,
            timeline,
            time: sample_time,
            group: None,
            grid_density: 0.0,
            selected: &[],
            draft,
            auto_judge: false,
            play_start: None,
        };
        let frame = playfield.prepare_preview(viewport, None, preview);
        let vp = frame.view_projection;

        depth_buf.fill(f32::INFINITY);
        winner_buf.fill(None);

        // Collect screen-space triangles per note.
        let mut note_tris: HashMap<EventId, Vec<[[f32; 3]; 3]>> = HashMap::new();
        for tri in frame.vertices.chunks_exact(3) {
            if tri[0].screen_space {
                continue;
            }
            let Some(hit) = tri[0].note else {
                continue;
            };
            let Some(m) = meta.get(&hit.id) else {
                continue;
            };
            if !include_void_occluders && m.is_void {
                continue;
            }
            let (Some(a), Some(b), Some(c)) = (
                project_clip(&vp, tri[0].position),
                project_clip(&vp, tri[1].position),
                project_clip(&vp, tri[2].position),
            ) else {
                continue;
            };
            if a[2] < 0.0 || b[2] < 0.0 || c[2] < 0.0 || a[2] > 1.0 || b[2] > 1.0 || c[2] > 1.0 {
                continue;
            }
            let screen = [a, b, c].map(|p| {
                [
                    (p[0] * 0.5 + 0.5) * (RASTER_W as f32),
                    (0.5 - p[1] * 0.5) * (RASTER_H as f32),
                    p[2],
                ]
            });
            // Rasterize into combined front-most z-buffer.
            rasterize_tri(screen, RASTER_W, RASTER_H, |idx, z| {
                if z < depth_buf[idx] {
                    depth_buf[idx] = z;
                    winner_buf[idx] = Some(hit.id);
                }
            });
            note_tris.entry(hit.id).or_default().push(screen);
        }

        // For every playable target note, measure how many of its pixels are occluded by a strictly closer different note.
        for (&note_id, tris) in &note_tris {
            let Some(target_meta) = meta.get(&note_id) else {
                continue;
            };
            if target_meta.no_input || target_meta.is_void {
                continue;
            }
            let lead_ms = target_meta.time_ms - t;
            // Focus on notes currently approaching judgment (skip already-passed notes).
            if !(-50..=2_500).contains(&lead_ms) {
                continue;
            }

            let mut total_pixels = 0u32;
            let mut sum_x = 0.0f32;
            let mut sum_y = 0.0f32;
            let mut occluded_by: HashMap<EventId, u32> = HashMap::new();
            let mut visited = HashMap::<usize, f32>::new();

            for &tri in tris {
                rasterize_tri(tri, RASTER_W, RASTER_H, |idx, z| {
                    visited
                        .entry(idx)
                        .and_modify(|prev| *prev = prev.min(z))
                        .or_insert(z);
                });
            }

            for (&idx, &note_z) in &visited {
                total_pixels += 1;
                let px = (idx % RASTER_W) as f32;
                let py = (idx / RASTER_W) as f32;
                sum_x += px;
                sum_y += py;
                if let Some(winner) = winner_buf[idx]
                    && winner != note_id
                    && depth_buf[idx] + 1e-4 < note_z
                {
                    let is_related = target_meta.parent_arc == Some(winner)
                        || meta.get(&winner).and_then(|m| m.parent_arc) == Some(note_id);
                    if !is_related {
                        *occluded_by.entry(winner).or_insert(0) += 1;
                    }
                }
            }

            if total_pixels < 4 {
                continue;
            }
            let avg_x = sum_x / total_pixels as f32;
            let avg_y = sum_y / total_pixels as f32;
            let ndc = [
                (avg_x / RASTER_W as f32) * 2.0 - 1.0,
                1.0 - (avg_y / RASTER_H as f32) * 2.0,
            ];

            for (occluder_id, blocked_pixels) in occluded_by {
                let ratio = blocked_pixels as f32 / total_pixels as f32;
                if ratio < threshold {
                    continue;
                }
                let Some(occ_meta) = meta.get(&occluder_id) else {
                    continue;
                };
                let severity = if ratio >= 0.45 {
                    "high"
                } else if ratio >= 0.22 {
                    "medium"
                } else {
                    "low"
                };
                let key = (note_id.raw(), occluder_id.raw());
                let candidate = OcclusionEvent {
                    sample_time_ms: t,
                    occluded_id: note_id.raw(),
                    occluded_kind: target_meta.kind.into(),
                    occluded_time_ms: target_meta.time_ms,
                    lead_ms,
                    occluder_id: occluder_id.raw(),
                    occluder_kind: occ_meta.kind.into(),
                    covered_ratio: (ratio * 1000.0).round() / 1000.0,
                    screen_ndc: [
                        (ndc[0] * 1000.0).round() / 1000.0,
                        (ndc[1] * 1000.0).round() / 1000.0,
                    ],
                    screen_region: screen_region_label(ndc),
                    severity: severity.into(),
                };
                best_events
                    .entry(key)
                    .and_modify(|existing| {
                        if candidate.covered_ratio > existing.covered_ratio {
                            *existing = candidate.clone();
                        }
                    })
                    .or_insert(candidate);
            }
        }

        if t >= end {
            break;
        }
        t = (t + step).min(end);
    }

    let mut events: Vec<OcclusionEvent> = best_events.into_values().collect();
    events.sort_by(|a, b| {
        b.covered_ratio
            .total_cmp(&a.covered_ratio)
            .then_with(|| a.sample_time_ms.cmp(&b.sample_time_ms))
    });

    OcclusionReport {
        start_ms: start,
        end_ms: end,
        step_ms: step,
        camera_mode: camera_mode_name(camera_mode).into(),
        sampled_frames,
        total_events: events.len(),
        events,
    }
}

pub fn camera_mode_name(mode: CameraMode) -> &'static str {
    match mode {
        CameraMode::Gameplay => "gameplay",
        CameraMode::Overhead => "overhead",
        CameraMode::Side => "side",
    }
}

pub fn parse_camera_mode(s: &str) -> Result<CameraMode, String> {
    match s.trim().to_ascii_lowercase().as_str() {
        "gameplay" | "perspective" | "3d" | "default" => Ok(CameraMode::Gameplay),
        "overhead" | "ortho_top" | "top" | "orthographic" => Ok(CameraMode::Overhead),
        "side" | "ortho_side" => Ok(CameraMode::Side),
        other => Err(format!(
            "未知相机模式: {other}（可选: gameplay / overhead / side）"
        )),
    }
}

pub fn rasterize_tri(
    tri: [[f32; 3]; 3],
    width: usize,
    height: usize,
    mut plot: impl FnMut(usize, f32),
) {
    let [a, b, c] = tri;
    let area = edge(a, b, c);
    if area.abs() < 1e-4 {
        return;
    }
    let min_x = a[0].min(b[0]).min(c[0]).floor().max(0.0) as usize;
    let max_x = a[0].max(b[0]).max(c[0]).ceil().min(width as f32) as usize;
    let min_y = a[1].min(b[1]).min(c[1]).floor().max(0.0) as usize;
    let max_y = a[1].max(b[1]).max(c[1]).ceil().min(height as f32) as usize;
    if min_x >= max_x || min_y >= max_y {
        return;
    }
    let inv_area = 1.0 / area;
    for py in min_y..max_y {
        let fy = py as f32 + 0.5;
        for px in min_x..max_x {
            let fx = px as f32 + 0.5;
            let p = [fx, fy, 0.0];
            let w0 = edge(b, c, p) * inv_area;
            let w1 = edge(c, a, p) * inv_area;
            let w2 = edge(a, b, p) * inv_area;
            if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                let z = w0 * a[2] + w1 * b[2] + w2 * c[2];
                plot(py * width + px, z);
            }
        }
    }
}

fn edge(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 {
    (c[0] - a[0]) * (b[1] - a[1]) - (c[1] - a[1]) * (b[0] - a[0])
}

/// Evaluates `beat_to_ms` using the active timing list for `group`.
pub fn beat_to_ms(chart: &Chart, group: Option<TimingGroupId>, beat: f64) -> i64 {
    let timings = sorted_timings(chart, group);
    if timings.is_empty() {
        return (beat * 600.0).round() as i64;
    }
    let mut acc_beats = 0.0f64;
    for (idx, t) in timings.iter().enumerate() {
        let bpm = f64::from(t.bpm).abs().max(1e-6);
        let ms_per_beat = 60_000.0 / bpm;
        if let Some(next) = timings.get(idx + 1) {
            let span_ms = (next.timing.0 - t.timing.0) as f64;
            let span_beats = span_ms / ms_per_beat;
            if beat <= acc_beats + span_beats {
                return (t.timing.0 as f64 + (beat - acc_beats) * ms_per_beat).round() as i64;
            }
            acc_beats += span_beats;
        } else {
            return (t.timing.0 as f64 + (beat - acc_beats) * ms_per_beat).round() as i64;
        }
    }
    0
}

/// Evaluates `ms_to_beat` using the active timing list for `group`.
pub fn ms_to_beat(chart: &Chart, group: Option<TimingGroupId>, time_ms: i64) -> f64 {
    let timings = sorted_timings(chart, group);
    if timings.is_empty() {
        return time_ms as f64 / 600.0;
    }
    let mut acc_beats = 0.0f64;
    for (idx, t) in timings.iter().enumerate() {
        let bpm = f64::from(t.bpm).abs().max(1e-6);
        let ms_per_beat = 60_000.0 / bpm;
        if let Some(next) = timings.get(idx + 1)
            && time_ms >= next.timing.0
        {
            acc_beats += (next.timing.0 - t.timing.0) as f64 / ms_per_beat;
            continue;
        }
        return acc_beats + (time_ms - t.timing.0) as f64 / ms_per_beat;
    }
    acc_beats
}

pub fn snap_time(
    timeline: &Timeline,
    group: Option<TimingGroupId>,
    time_ms: i64,
    density: f32,
) -> i64 {
    let scroll = timeline.scroll(group);
    let end = timeline
        .end()
        .max(ChartTimeMs(time_ms.saturating_add(10_000)));
    let (nearest, _) = scroll.edit_grid_times(ChartTimeMs(time_ms), end, density.max(0.25));
    nearest.map_or(time_ms, |t| t.0)
}

pub fn sample_arc(chart: &Chart, id: EventId, time_ms: i64) -> Result<serde_json::Value, String> {
    let located = chart
        .locate_note(id)
        .ok_or_else(|| format!("未找到事件 ID {}", id.raw()))?;
    let EventKind::Arc(arc) = &located.event.kind else {
        return Err(format!("ID {} 不是 Arc 事件", id.raw()));
    };
    let fraction = arc.spec.fraction_at(ChartTimeMs(time_ms));
    let [x, y] = arc.spec.coordinates_at(fraction);
    Ok(serde_json::json!({
        "id": id.raw(),
        "time_ms": time_ms,
        "fraction": fraction,
        "arc_x": x,
        "arc_y": y,
        "lane_equivalent": arc_x_to_lane(x),
        "lane_hint": lane_hint(x, y, false),
    }))
}

pub fn eval_ease(name: &str, t: f64) -> Result<f64, String> {
    let t = t.clamp(0.0, 1.0);
    let pi = std::f64::consts::PI;
    let value = match name.trim().to_ascii_lowercase().as_str() {
        "linear" | "s" => t,
        "b" | "smoothstep" => t * t * (3.0 - 2.0 * t),
        "insine" | "si" => 1.0 - (t * pi * 0.5).cos(),
        "outsine" | "so" => (t * pi * 0.5).sin(),
        "inoutsine" => -((pi * t).cos() - 1.0) * 0.5,
        "inquad" => t * t,
        "outquad" => 1.0 - (1.0 - t) * (1.0 - t),
        "inoutquad" => {
            if t < 0.5 {
                2.0 * t * t
            } else {
                1.0 - (-2.0 * t + 2.0).powi(2) * 0.5
            }
        }
        "incubic" => t * t * t,
        "outcubic" => 1.0 - (1.0 - t).powi(3),
        "inoutcubic" => {
            if t < 0.5 {
                4.0 * t * t * t
            } else {
                1.0 - (-2.0 * t + 2.0).powi(3) * 0.5
            }
        }
        "inquart" => t.powi(4),
        "outquart" => 1.0 - (1.0 - t).powi(4),
        "inoutquart" => {
            if t < 0.5 {
                8.0 * t.powi(4)
            } else {
                1.0 - (-2.0 * t + 2.0).powi(4) * 0.5
            }
        }
        "inquint" => t.powi(5),
        "outquint" => 1.0 - (1.0 - t).powi(5),
        "inoutquint" => {
            if t < 0.5 {
                16.0 * t.powi(5)
            } else {
                1.0 - (-2.0 * t + 2.0).powi(5) * 0.5
            }
        }
        "inexpo" => {
            if t == 0.0 {
                0.0
            } else {
                2.0f64.powf(10.0 * t - 10.0)
            }
        }
        "outexpo" => {
            if t == 1.0 {
                1.0
            } else {
                1.0 - 2.0f64.powf(-10.0 * t)
            }
        }
        "inoutexpo" => {
            if t == 0.0 {
                0.0
            } else if t == 1.0 {
                1.0
            } else if t < 0.5 {
                2.0f64.powf(20.0 * t - 10.0) * 0.5
            } else {
                (2.0 - 2.0f64.powf(-20.0 * t + 10.0)) * 0.5
            }
        }
        "incirc" => 1.0 - (1.0 - t * t).sqrt(),
        "outcirc" => (1.0 - (t - 1.0).powi(2)).sqrt(),
        "inoutcirc" => {
            if t < 0.5 {
                (1.0 - (1.0 - (2.0 * t).powi(2)).sqrt()) * 0.5
            } else {
                (((1.0 - (-2.0 * t + 2.0).powi(2)).sqrt()) + 1.0) * 0.5
            }
        }
        "inback" => {
            let c1 = 1.70158;
            let c3 = c1 + 1.0;
            c3 * t * t * t - c1 * t * t
        }
        "outback" => {
            let c1 = 1.70158;
            let c3 = c1 + 1.0;
            1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
        }
        other => return Err(format!("未知缓动曲线: {other}")),
    };
    Ok(value)
}

fn sorted_timings(chart: &Chart, group: Option<TimingGroupId>) -> Vec<Timing> {
    let events = group
        .and_then(|id| chart.timing_group(id))
        .map_or_else(|| chart.events(), |g| g.events());
    let mut timings: Vec<Timing> = events
        .iter()
        .filter_map(|e| match &e.kind {
            EventKind::Timing(t) => Some(t.clone()),
            _ => None,
        })
        .collect();
    timings.sort_by_key(|t| t.timing);
    timings
}

/// Converts a `GroundLane` to Arc X coordinate.
pub fn ground_lane_arc_x(lane: GroundLane) -> f32 {
    lane.arc_x()
}
