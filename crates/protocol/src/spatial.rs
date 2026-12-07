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
- **Chart Review & Dynamic Multi-Speed Occlusion Auditing**:
  1. Run `chart_diagnose` for the 7-class Arcade-Plus AFF fault checks.
  2. Run `spatial_occlusion` to detect exact 3D camera-projected visual blocking across representative player note speeds (defaults to **`[3.5, 4.5, 5.5]`**, customizable in `1.0..=6.5` or `"current"`), optionally across both `16:9` (phone) and `4:3` (tablet) cameras (`aspect: "both"`).
  3. Interpret the occlusion summary dynamically:
     - `speed_sensitivity`: `"all_speeds"` = structural occlusion present across low/mid/high speeds (highest priority to fix); `"low_speed_only"` = crowding only at slow speeds (`<= 4.0`); `"high_speed_only"` / `"speed_specific"` = velocity-dependent overlap.
     - `final_clear_lead_ms`: remaining reaction time after the note finally emerges from behind the occluder (`<= 220ms` is severe "jump-scare" blind-hit risk; `>= 500ms` usually leaves plenty of read time).
     - `duration_ms` & `occluded_window_ratio`: how long the occlusion persists relative to the note's visible approach window at that speed.
  4. Inspect flagged timestamps with `viewport_capture_frame` (Gameplay view) and `viewport_capture_cross_section`.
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

/// Representative Arcaea player note-speed presets used by default for multi-speed occlusion sweeps.
pub const DEFAULT_OCCLUSION_SPEEDS: [f32; 3] = [3.5, 4.5, 5.5];

/// Playfield aspect ratio profile matching Arcade-Go's wide (16:9) vs tablet (4:3) camera switch.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd)]
pub enum OcclusionAspect {
    #[default]
    Wide16x9,
    Tablet4x3,
}

impl OcclusionAspect {
    pub fn label(self) -> &'static str {
        match self {
            Self::Wide16x9 => "16:9",
            Self::Tablet4x3 => "4:3",
        }
    }

    pub fn viewport_size(self) -> [u32; 2] {
        match self {
            Self::Wide16x9 => [1280, 720],
            Self::Tablet4x3 => [1024, 768],
        }
    }

    pub fn raster_size(self) -> (usize, usize) {
        match self {
            Self::Wide16x9 => (240, 135),
            Self::Tablet4x3 => (208, 156),
        }
    }
}

pub fn parse_occlusion_aspects(raw: Option<&str>) -> Result<Vec<OcclusionAspect>, String> {
    match raw
        .map(str::trim)
        .unwrap_or("16:9")
        .to_ascii_lowercase()
        .as_str()
    {
        "" | "16:9" | "wide" | "phone" => Ok(vec![OcclusionAspect::Wide16x9]),
        "4:3" | "tablet" | "ipad" => Ok(vec![OcclusionAspect::Tablet4x3]),
        "both" | "all" => Ok(vec![OcclusionAspect::Wide16x9, OcclusionAspect::Tablet4x3]),
        other => Err(format!("未知画幅模式: {other}（可选: 16:9 / 4:3 / both）")),
    }
}

/// Converts an Arcaea game note speed (`1.0..=6.5`) to `Timeline`'s internal `speed_setting` (`30..=195`).
pub fn speed_to_setting(note_speed: f32) -> u32 {
    if !note_speed.is_finite() {
        return 135;
    }
    (note_speed * 30.0).round().clamp(30.0, 195.0) as u32
}

/// Converts `Timeline`'s internal `speed_setting` (`30..=195`) back to a rounded Arcaea note speed (`1.0..=6.5`).
pub fn setting_to_speed(setting: u32) -> f32 {
    ((setting.clamp(30, 195) as f32 / 30.0) * 10.0).round() / 10.0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OcclusionEvent {
    pub note_speed: f32,
    pub aspect: String,
    pub sample_time_ms: i64,
    pub first_sample_ms: i64,
    pub last_sample_ms: i64,
    pub occluded_frames: usize,
    pub duration_ms: i64,
    pub final_clear_lead_ms: i64,
    pub visible_window_ms: i64,
    pub occluded_window_ratio: f32,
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
    pub note_speed: f32,
    pub speed_setting: u32,
    pub aspect: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub step_ms: i64,
    pub camera_mode: String,
    pub sampled_frames: usize,
    pub total_events: usize,
    pub events: Vec<OcclusionEvent>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CrossSpeedOcclusionSummary {
    pub occluded_id: u64,
    pub occluded_kind: String,
    pub occluded_time_ms: i64,
    pub occluder_id: u64,
    pub occluder_kind: String,
    pub affected_speeds: Vec<f32>,
    pub affected_aspects: Vec<String>,
    pub speed_sensitivity: String,
    pub worst_speed: f32,
    pub worst_aspect: String,
    pub peak_covered_ratio: f32,
    pub max_duration_ms: i64,
    pub min_final_clear_lead_ms: i64,
    pub worst_severity: String,
    pub screen_region: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MultiSpeedOcclusionReport {
    pub start_ms: i64,
    pub end_ms: i64,
    pub step_ms: i64,
    pub camera_mode: String,
    pub base_bpm: f32,
    pub speeds_tested: Vec<f32>,
    pub aspects_tested: Vec<String>,
    pub total_unique_pairs: usize,
    pub total_events: usize,
    pub summary: Vec<CrossSpeedOcclusionSummary>,
    pub events: Vec<OcclusionEvent>,
    pub per_profile: Vec<OcclusionReport>,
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

fn severity_rank(severity: &str) -> u8 {
    match severity {
        "high" => 3,
        "medium" => 2,
        "low" => 1,
        _ => 0,
    }
}

fn classify_occlusion_severity(
    covered_ratio: f32,
    duration_ms: i64,
    final_clear_lead_ms: i64,
    occluded_window_ratio: f32,
) -> &'static str {
    if (covered_ratio >= 0.45
        && (final_clear_lead_ms <= 280 || duration_ms >= 150 || occluded_window_ratio >= 0.30))
        || (covered_ratio >= 0.30 && final_clear_lead_ms <= 180)
    {
        "high"
    } else if (covered_ratio >= 0.22 && (final_clear_lead_ms <= 450 || duration_ms >= 100))
        || covered_ratio >= 0.45
    {
        "medium"
    } else {
        "low"
    }
}

struct OcclusionTracker {
    first_sample_ms: i64,
    last_sample_ms: i64,
    occluded_frames: usize,
    peak_sample_ms: i64,
    peak_lead_ms: i64,
    peak_ratio: f32,
    peak_ndc: [f32; 2],
    peak_region: String,
    occluded_kind: &'static str,
    occluded_time_ms: i64,
    occluder_kind: &'static str,
}

/// Software rasterization of `Playfield::build` 3D geometry to detect true camera-projected visual occlusion
/// for a single `Timeline` (single speed, 16:9 aspect).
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
    analyze_occlusion_profile(
        chart,
        timeline,
        draft,
        start_ms,
        end_ms,
        step_ms,
        camera_mode,
        min_covered_ratio,
        0,
        include_void_occluders,
        135,
        OcclusionAspect::Wide16x9,
    )
}

/// Core single-profile dynamic occlusion sweep that tracks continuous occlusion windows,
/// remaining reaction time after final emergence (`final_clear_lead_ms`), and visible approach ratio.
#[allow(clippy::too_many_arguments)]
pub fn analyze_occlusion_profile(
    chart: &Chart,
    timeline: &Timeline,
    draft: Option<DraftPreview<'_>>,
    start_ms: i64,
    end_ms: i64,
    step_ms: i64,
    camera_mode: CameraMode,
    min_covered_ratio: f32,
    min_duration_ms: i64,
    include_void_occluders: bool,
    speed_setting: u32,
    aspect: OcclusionAspect,
) -> OcclusionReport {
    let (raster_w, raster_h) = aspect.raster_size();
    let note_speed = setting_to_speed(speed_setting);
    let aspect_label = aspect.label();

    let start = start_ms.min(end_ms);
    let end = start_ms.max(end_ms);
    let step = step_ms.clamp(25, 1_000);
    let threshold = min_covered_ratio.clamp(0.05, 0.95);
    let min_dur = min_duration_ms.max(0);
    let meta = collect_note_meta(chart);

    let mut playfield = Playfield::default();
    playfield.camera_mode = camera_mode;
    playfield.hide_track_cursor = true;
    let viewport = Viewport::new([0, 0], aspect.viewport_size()).expect("valid viewport");

    // Track continuous occlusion timeline per (occluded_id, occluder_id) and visible window per note.
    let mut trackers: BTreeMap<(u64, u64), OcclusionTracker> = BTreeMap::new();
    let mut visible_bounds: HashMap<u64, (i64, i64)> = HashMap::new();
    let mut sampled_frames = 0usize;

    let mut depth_buf = vec![f32::INFINITY; raster_w * raster_h];
    let mut winner_buf: Vec<Option<EventId>> = vec![None; raster_w * raster_h];

    let mut t = start;
    while sampled_frames < 160 {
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
                    (p[0] * 0.5 + 0.5) * (raster_w as f32),
                    (0.5 - p[1] * 0.5) * (raster_h as f32),
                    p[2],
                ]
            });
            // Rasterize into combined front-most z-buffer.
            rasterize_tri(screen, raster_w, raster_h, |idx, z| {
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
            if !(-50..=3_000).contains(&lead_ms) {
                continue;
            }

            let mut total_pixels = 0u32;
            let mut sum_x = 0.0f32;
            let mut sum_y = 0.0f32;
            let mut occluded_by: HashMap<EventId, u32> = HashMap::new();
            let mut visited = HashMap::<usize, f32>::new();

            for &tri in tris {
                rasterize_tri(tri, raster_w, raster_h, |idx, z| {
                    visited
                        .entry(idx)
                        .and_modify(|prev| *prev = prev.min(z))
                        .or_insert(z);
                });
            }

            for (&idx, &note_z) in &visited {
                total_pixels += 1;
                let px = (idx % raster_w) as f32;
                let py = (idx / raster_w) as f32;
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
            visible_bounds
                .entry(note_id.raw())
                .and_modify(|(first_v, last_v)| {
                    *first_v = (*first_v).min(t);
                    *last_v = (*last_v).max(t);
                })
                .or_insert((t, t));

            let avg_x = sum_x / total_pixels as f32;
            let avg_y = sum_y / total_pixels as f32;
            let ndc = [
                (avg_x / raster_w as f32) * 2.0 - 1.0,
                1.0 - (avg_y / raster_h as f32) * 2.0,
            ];

            for (occluder_id, blocked_pixels) in occluded_by {
                let ratio = blocked_pixels as f32 / total_pixels as f32;
                if ratio < threshold {
                    continue;
                }
                let Some(occ_meta) = meta.get(&occluder_id) else {
                    continue;
                };
                let key = (note_id.raw(), occluder_id.raw());
                trackers
                    .entry(key)
                    .and_modify(|tr| {
                        tr.first_sample_ms = tr.first_sample_ms.min(t);
                        tr.last_sample_ms = tr.last_sample_ms.max(t);
                        tr.occluded_frames += 1;
                        if ratio > tr.peak_ratio {
                            tr.peak_ratio = ratio;
                            tr.peak_sample_ms = t;
                            tr.peak_lead_ms = lead_ms;
                            tr.peak_ndc = ndc;
                            tr.peak_region = screen_region_label(ndc);
                        }
                    })
                    .or_insert_with(|| OcclusionTracker {
                        first_sample_ms: t,
                        last_sample_ms: t,
                        occluded_frames: 1,
                        peak_sample_ms: t,
                        peak_lead_ms: lead_ms,
                        peak_ratio: ratio,
                        peak_ndc: ndc,
                        peak_region: screen_region_label(ndc),
                        occluded_kind: target_meta.kind,
                        occluded_time_ms: target_meta.time_ms,
                        occluder_kind: occ_meta.kind,
                    });
            }
        }

        if t >= end {
            break;
        }
        t = (t + step).min(end);
    }

    let mut events = Vec::new();
    for ((occluded_id, occluder_id), tr) in trackers {
        let duration_ms = (tr.occluded_frames as i64) * step;
        if duration_ms < min_dur {
            continue;
        }
        let final_clear_lead_ms = (tr.occluded_time_ms - tr.last_sample_ms).max(0);
        let visible_window_ms = visible_bounds
            .get(&occluded_id)
            .map(|&(first_v, last_v)| (last_v.max(tr.occluded_time_ms) - first_v).max(step))
            .unwrap_or_else(|| duration_ms.max(step));
        let occluded_window_ratio =
            ((duration_ms as f32 / visible_window_ms.max(1) as f32).clamp(0.0, 1.0) * 1000.0)
                .round()
                / 1000.0;
        let covered_ratio = (tr.peak_ratio * 1000.0).round() / 1000.0;
        let severity = classify_occlusion_severity(
            covered_ratio,
            duration_ms,
            final_clear_lead_ms,
            occluded_window_ratio,
        );
        events.push(OcclusionEvent {
            note_speed,
            aspect: aspect_label.into(),
            sample_time_ms: tr.peak_sample_ms,
            first_sample_ms: tr.first_sample_ms,
            last_sample_ms: tr.last_sample_ms,
            occluded_frames: tr.occluded_frames,
            duration_ms,
            final_clear_lead_ms,
            visible_window_ms,
            occluded_window_ratio,
            occluded_id,
            occluded_kind: tr.occluded_kind.into(),
            occluded_time_ms: tr.occluded_time_ms,
            lead_ms: tr.peak_lead_ms,
            occluder_id,
            occluder_kind: tr.occluder_kind.into(),
            covered_ratio,
            screen_ndc: [
                (tr.peak_ndc[0] * 1000.0).round() / 1000.0,
                (tr.peak_ndc[1] * 1000.0).round() / 1000.0,
            ],
            screen_region: tr.peak_region,
            severity: severity.into(),
        });
    }

    events.sort_by(|a, b| {
        severity_rank(&b.severity)
            .cmp(&severity_rank(&a.severity))
            .then_with(|| a.final_clear_lead_ms.cmp(&b.final_clear_lead_ms))
            .then_with(|| b.covered_ratio.total_cmp(&a.covered_ratio))
            .then_with(|| a.sample_time_ms.cmp(&b.sample_time_ms))
    });

    OcclusionReport {
        note_speed,
        speed_setting,
        aspect: aspect_label.into(),
        start_ms: start,
        end_ms: end,
        step_ms: step,
        camera_mode: camera_mode_name(camera_mode).into(),
        sampled_frames,
        total_events: events.len(),
        events,
    }
}

/// Runs dynamic occlusion detection across multiple player note speeds (default `[3.5, 4.5, 5.5]`)
/// and optional aspect ratios (`16:9` phone / `4:3` tablet), then aggregates cross-speed sensitivity.
#[allow(clippy::too_many_arguments)]
pub fn analyze_occlusion_multi_speed(
    chart: &Chart,
    current_timeline: &Timeline,
    base_bpm: f32,
    current_speed_setting: u32,
    draft: Option<DraftPreview<'_>>,
    start_ms: i64,
    end_ms: i64,
    step_ms: i64,
    camera_mode: CameraMode,
    min_covered_ratio: f32,
    min_duration_ms: i64,
    include_void_occluders: bool,
    note_speeds: &[f32],
    aspects: &[OcclusionAspect],
) -> MultiSpeedOcclusionReport {
    let start = start_ms.min(end_ms);
    let end = start_ms.max(end_ms);
    let step = step_ms.clamp(25, 1_000);

    // Deduplicate and sort requested speed settings (capped to 6 profiles for responsive MCP latency).
    let mut settings: Vec<u32> = if note_speeds.is_empty() {
        DEFAULT_OCCLUSION_SPEEDS
            .iter()
            .map(|&s| speed_to_setting(s))
            .collect()
    } else {
        note_speeds
            .iter()
            .filter(|s| s.is_finite())
            .map(|&s| speed_to_setting(s))
            .collect()
    };
    settings.sort_unstable();
    settings.dedup();
    settings.truncate(6);
    if settings.is_empty() {
        settings.push(speed_to_setting(4.5));
    }

    let mut aspect_list: Vec<OcclusionAspect> = if aspects.is_empty() {
        vec![OcclusionAspect::Wide16x9]
    } else {
        aspects.to_vec()
    };
    aspect_list.sort();
    aspect_list.dedup();

    let speeds_tested: Vec<f32> = settings.iter().map(|&s| setting_to_speed(s)).collect();
    let aspects_tested: Vec<String> = aspect_list.iter().map(|a| a.label().into()).collect();

    let mut per_profile = Vec::with_capacity(settings.len() * aspect_list.len());
    for &setting in &settings {
        let owned_timeline = (setting != current_speed_setting).then(|| {
            if let Some(staged) = draft.and_then(|draft| draft.chart) {
                Timeline::new(staged, base_bpm, setting).with_render_chart(chart)
            } else {
                Timeline::new(chart, base_bpm, setting)
            }
        });
        let timeline_ref = owned_timeline.as_ref().unwrap_or(current_timeline);
        for &aspect in &aspect_list {
            let report = analyze_occlusion_profile(
                chart,
                timeline_ref,
                draft,
                start,
                end,
                step,
                camera_mode,
                min_covered_ratio,
                min_duration_ms,
                include_void_occluders,
                setting,
                aspect,
            );
            per_profile.push(report);
        }
    }

    // Aggregate per (occluded_id, occluder_id) across all speed/aspect profiles.
    let mut grouped: BTreeMap<(u64, u64), Vec<OcclusionEvent>> = BTreeMap::new();
    let mut total_events = 0usize;
    for profile in &per_profile {
        total_events += profile.events.len();
        for ev in &profile.events {
            grouped
                .entry((ev.occluded_id, ev.occluder_id))
                .or_default()
                .push(ev.clone());
        }
    }

    let mut summary = Vec::with_capacity(grouped.len());
    let mut representative_events = Vec::with_capacity(grouped.len());
    let tested_count = speeds_tested.len();
    let has_fast_tested = speeds_tested.iter().any(|&s| s > 4.0);
    let has_slow_mid_tested = speeds_tested.iter().any(|&s| s < 5.0);

    for ((occluded_id, occluder_id), group) in grouped {
        let mut affected_speeds: Vec<f32> = group.iter().map(|e| e.note_speed).collect();
        affected_speeds.sort_by(f32::total_cmp);
        affected_speeds.dedup_by(|a, b| (*a - *b).abs() < 0.05);

        let mut affected_aspects: Vec<String> = group.iter().map(|e| e.aspect.clone()).collect();
        affected_aspects.sort();
        affected_aspects.dedup();

        let speed_sensitivity = if tested_count <= 1 {
            "single_speed"
        } else if affected_speeds.len() >= tested_count {
            "all_speeds"
        } else if has_fast_tested
            && affected_speeds
                .last()
                .copied()
                .is_some_and(|max_s| max_s <= 4.0)
        {
            "low_speed_only"
        } else if has_slow_mid_tested
            && affected_speeds
                .first()
                .copied()
                .is_some_and(|min_s| min_s >= 5.0)
        {
            "high_speed_only"
        } else {
            "speed_specific"
        };

        let worst = group
            .iter()
            .max_by(|a, b| {
                severity_rank(&a.severity)
                    .cmp(&severity_rank(&b.severity))
                    .then_with(|| b.final_clear_lead_ms.cmp(&a.final_clear_lead_ms))
                    .then_with(|| a.covered_ratio.total_cmp(&b.covered_ratio))
            })
            .expect("non-empty group");

        let peak_covered_ratio = group.iter().map(|e| e.covered_ratio).fold(0.0f32, f32::max);
        let max_duration_ms = group.iter().map(|e| e.duration_ms).max().unwrap_or(0);
        let min_final_clear_lead_ms = group
            .iter()
            .map(|e| e.final_clear_lead_ms)
            .min()
            .unwrap_or(0);

        summary.push(CrossSpeedOcclusionSummary {
            occluded_id,
            occluded_kind: worst.occluded_kind.clone(),
            occluded_time_ms: worst.occluded_time_ms,
            occluder_id,
            occluder_kind: worst.occluder_kind.clone(),
            affected_speeds,
            affected_aspects,
            speed_sensitivity: speed_sensitivity.into(),
            worst_speed: worst.note_speed,
            worst_aspect: worst.aspect.clone(),
            peak_covered_ratio,
            max_duration_ms,
            min_final_clear_lead_ms,
            worst_severity: worst.severity.clone(),
            screen_region: worst.screen_region.clone(),
        });
        representative_events.push(worst.clone());
    }

    summary.sort_by(|a, b| {
        severity_rank(&b.worst_severity)
            .cmp(&severity_rank(&a.worst_severity))
            .then_with(|| b.affected_speeds.len().cmp(&a.affected_speeds.len()))
            .then_with(|| a.min_final_clear_lead_ms.cmp(&b.min_final_clear_lead_ms))
            .then_with(|| b.peak_covered_ratio.total_cmp(&a.peak_covered_ratio))
    });
    representative_events.sort_by(|a, b| {
        severity_rank(&b.severity)
            .cmp(&severity_rank(&a.severity))
            .then_with(|| a.final_clear_lead_ms.cmp(&b.final_clear_lead_ms))
            .then_with(|| b.covered_ratio.total_cmp(&a.covered_ratio))
    });

    MultiSpeedOcclusionReport {
        start_ms: start,
        end_ms: end,
        step_ms: step,
        camera_mode: camera_mode_name(camera_mode).into(),
        base_bpm,
        speeds_tested,
        aspects_tested,
        total_unique_pairs: summary.len(),
        total_events,
        summary,
        events: representative_events,
        per_profile,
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
