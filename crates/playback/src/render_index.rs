use std::ops::Range;

use arco_chart::{
    ArcCurve, ArcLineType, ArcNote, ArcSpec, Chart, ChartTimeMs, Event, EventId, EventKind,
    EventLocation, GroundLane, TimingGroupId,
};

use crate::{ScrollMap, Timeline};

#[derive(Default)]
pub struct RenderIndex {
    pub groups: Vec<RenderGroup>,
    connections: Vec<Vec<Connection>>,
    connectable: Vec<ConnectionCandidate>,
    pub judge: JudgeEventIndex,
    pub static_traces: StaticTraceData,
}

#[derive(Default)]
pub struct RenderGroup {
    pub id: Option<TimingGroupId>,
    pub scroll_slot: usize,
    pub event_base: u32,
    taps: Vec<IndexedGround>,
    flicks: Vec<IndexedGround>,
    holds: Vec<IndexedGround>,
    hold_ranges: OffsetRanges,
    clipped_holds: TimeIndex<usize>,
    pub arcs: Vec<IndexedArc>,
    native_points: Vec<[f32; 2]>,
    native_order: OffsetRanges,
    dynamic_native_order: OffsetRanges,
    static_native_order: OffsetRanges,
    flat_shadow_order: OffsetRanges,
    static_arcs: Vec<IndexedStaticArc>,
    forward_scroll: bool,
    active_traces: TimeIndex<usize>,
    plus_order: OffsetRanges,
    pub arctaps: Vec<IndexedArcTap>,
    snap_order: Vec<usize>,
    pub has_arctaps: bool,
}

#[derive(Clone, Copy)]
pub struct IndexedGround {
    pub event_index: usize,
    pub id: EventId,
    pub timing: ChartTimeMs,
    pub end_timing: ChartTimeMs,
    pub offsets: [f64; 2],
    pub velocity: f64,
    pub first_hold_judge: ChartTimeMs,
}

#[derive(Default)]
pub struct StaticTraceData {
    pub generation: u64,
    /// Ratio between current scroll offsets and the offsets at this generation's creation.
    pub velocity_scale: f64,
    pub traces: Vec<StaticTrace>,
    pub slopes: Vec<StaticSlope>,
    /// For segment-dominated charts: sorted slope ranks and the bits still needing GPU depth culling.
    pub segment_ranks: Vec<[u32; 2]>,
    pub depth_masks: Vec<u32>,
}

pub struct StaticTrace {
    pub world_start: [f32; 2],
    pub world_end: [f32; 2],
    pub start_offset: f64,
    pub native_travel: f64,
    pub timing_ms: i32,
    pub group_slot: u32,
    pub flags: u32,
    pub zero_length_end_ms: i32,
    pub normal_start_height: f32,
    pub normal_height: f32,
}

impl StaticTrace {
    const NORMAL: u32 = 1 << 4;
    const COLOR_SHIFT: u32 = 5;
    const TAP_TRACE: u32 = 1 << 7;

    pub fn is_normal(&self) -> bool {
        self.flags & Self::NORMAL != 0
    }

    /// Segments visited by the CPU carry a per-frame inclusion bit; whole noinput
    /// traces instead use the compute shader's time/depth visibility test.
    pub fn cpu_visible_segment(&self) -> bool {
        self.is_normal() || self.flags & Self::TAP_TRACE != 0
    }

    pub fn native_depths(&self, now_offset: f64) -> [f32; 2] {
        let start = self.start_offset - now_offset;
        [-(start as f32), -((start + self.native_travel) as f32)]
    }
}

impl StaticTraceData {
    fn push_indexed_segments(
        &mut self,
        points: &[[f32; 2]],
        arc: &IndexedArc,
        spec: &ArcSpec,
        group_key: i32,
        group_slot: usize,
        event: u32,
    ) -> Range<u32> {
        let start = self.traces.len() as u32;
        let duration = i128::from(spec.end_timing.0) - i128::from(spec.timing.0);
        let sample = NativeArcSampling::new(spec, duration);
        let color = if (0..=2).contains(&spec.color) {
            spec.color as u32
        } else {
            3
        };
        for (segment, pair) in points.windows(2).enumerate() {
            let points = [pair[0], pair[1]].map(|point| {
                let [x, y, _] = arc_world(point, 0.0);
                [x, y]
            });
            let [start_travel, end_travel] = [segment, segment + 1].map(|index| {
                (index as f64 * sample.step).min(duration as f64) * arc.scroll.start_velocity
                    / 1000.0
            });
            let instance = self.traces.len() as u32;
            self.traces.push(StaticTrace {
                world_start: points[0],
                world_end: points[1],
                start_offset: arc.scroll.start_offset + start_travel,
                native_travel: end_travel - start_travel,
                timing_ms: 0,
                group_slot: group_slot as u32,
                flags: if arc.is_void {
                    StaticTrace::TAP_TRACE
                } else {
                    StaticTrace::NORMAL | (color << StaticTrace::COLOR_SHIFT)
                },
                zero_length_end_ms: 0,
                normal_start_height: pair[0][1],
                normal_height: pair[1][1],
            });
            let key = arc_sort_key(group_key, spec, segment as i32);
            for slope in 0..2 {
                let (normal, order) = arc_slope_order(spec, points[1][1], slope);
                self.slopes.push(StaticSlope {
                    sort: ArcSortKey {
                        normal,
                        order,
                        key,
                        event,
                    },
                    instance: instance * 2 + slope as u32,
                });
            }
        }
        start..self.traces.len() as u32
    }
}

#[derive(Clone, Copy)]
pub struct IndexedStaticArc {
    pub trace: u32,
    pub arc_index: u32,
    pub event_index: u32,
}

pub struct StaticSlope {
    pub sort: ArcSortKey,
    /// Low bit is the slope, remaining bits index the trace.
    pub instance: u32,
}

#[derive(Clone, Copy)]
pub enum ArcCandidatePath {
    ArcadePlus,
    Native,
    NativeGpu,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ArcSortKey {
    pub normal: bool,
    pub order: i32,
    pub key: i32,
    pub event: u32,
}

pub fn arc_slope_order(spec: &ArcSpec, end_y: f32, slope: i32) -> (bool, i32) {
    if spec.line_type == ArcLineType::Normal {
        (
            true,
            500_i32
                .wrapping_add(arc_base_order(spec.color, end_y))
                .wrapping_add(slope.wrapping_mul(500)),
        )
    } else {
        (false, spec.color)
    }
}

pub fn arc_sort_key(group: i32, spec: &ArcSpec, segment: i32) -> i32 {
    [
        group,
        spec.timing.0 as i32,
        spec.end_timing.0 as i32,
        spec.color,
        segment,
        i32::from(spec.line_type != ArcLineType::Normal),
    ]
    .into_iter()
    .fold(17_i32, |key, value| {
        key.wrapping_mul(31).wrapping_add(value)
    })
}

pub fn arc_base_order(color: i32, end_y: f32) -> i32 {
    3_i32
        .wrapping_mul(color)
        .wrapping_add(4_i32.wrapping_mul((end_y * 100.0) as i32))
}

pub fn split_offset(value: f64) -> [f32; 2] {
    let hi = value as f32;
    [hi, (value - f64::from(hi)) as f32]
}

fn is_static_trace(note: &ArcNote, no_input: bool) -> bool {
    let spec = &note.spec;
    no_input
        && spec.line_type == ArcLineType::Void
        && (spec.end_timing == spec.timing
            || (spec.end_timing > spec.timing && spec.curve == ArcCurve::S))
        && note.taps().is_empty()
}

pub struct IndexedArc {
    pub event_index: usize,
    pub id: EventId,
    end_timing: ChartTimeMs,
    pub scroll: ArcScroll,
    pub zero_length_end: Option<ChartTimeMs>,
    pub has_head: bool,
    pub has_trace_successor: bool,
    pub shadow_successor: Option<EventLocation>,
    pub gpu_trace: Option<u32>,
    pub gpu_segments: Range<u32>,
    pub is_void: bool,
    pub is_sized_tap: bool,
    native_points: Range<u32>,
}

/// Native Arc boundaries use fractional milliseconds until geometry is built.
#[derive(Clone, Copy)]
pub struct NativeArcSampling {
    pub count: i128,
    pub step: f64,
}

impl NativeArcSampling {
    pub fn new(spec: &ArcSpec, duration: i128) -> Self {
        let rate = if duration < 1000 { 14.0 } else { 7.0 };
        let smoothness = f64::from(spec.smoothness.unwrap_or(1.0).max(1.0));
        let straight_trace = spec.line_type != ArcLineType::Normal && spec.curve == ArcCurve::S;
        let step = if straight_trace {
            duration.max(1) as f64
        } else {
            1000.0 / (rate * smoothness)
        };
        Self {
            count: ((duration as f64 / step).ceil() as i128).max(1),
            step,
        }
    }
}

#[derive(Clone, Copy)]
pub struct ArcScroll {
    pub start_offset: f64,
    pub start_velocity: f64,
    pub end_offset_plus: f64,
    native_travel: f64,
}

impl ArcScroll {
    pub fn new(spec: &arco_chart::ArcSpec, scroll: &ScrollMap) -> Self {
        let (start_offset, start_velocity) = scroll.offset_and_velocity_at(spec.timing);
        let duration = i128::from(spec.end_timing.0) - i128::from(spec.timing.0);
        Self {
            start_offset,
            start_velocity,
            end_offset_plus: scroll.offset_at(spec.end_timing),
            native_travel: duration as f64 * start_velocity / 1000.0,
        }
    }

    /// Preserve the order of operations used by Native segment sampling.
    pub fn in_range(self, now_offset: f64, native: bool) -> bool {
        let start = self.start_offset - now_offset;
        let end = if native {
            start + self.native_travel
        } else {
            self.end_offset_plus - now_offset
        };
        start.min(end) <= 100.0 && start.max(end) >= -100.0
    }

    fn scale_velocity(&mut self, factor: f64) {
        self.start_offset *= factor;
        self.start_velocity *= factor;
        self.end_offset_plus *= factor;
        self.native_travel *= factor;
    }
}

pub struct IndexedArcTap {
    pub parent_event_index: usize,
    pub parent_id: EventId,
    pub tap_id: EventId,
    pub timing: ChartTimeMs,
    pub offset: f64,
    pub velocity: f64,
    pub coordinates: [f32; 2],
    pub width: f32,
    pub is_sized_tap: bool,
    ordinal: usize,
    connects: bool,
    ground_range: Range<u32>,
}

impl IndexedArcTap {
    pub(super) fn ground_range(&self) -> Range<usize> {
        self.ground_range.start as usize..self.ground_range.end as usize
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ArcCandidate {
    pub event_index: usize,
    ordinal: usize,
    pub index: usize,
}

impl ArcCandidate {
    pub fn is_body(self) -> bool {
        self.ordinal == 0
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ConnectionCandidate {
    group_slot: usize,
    tap_index: usize,
}

struct Connection {
    offset: f64,
    taps: Range<usize>,
}

#[derive(Default)]
pub struct JudgeEventIndex {
    instant_hits: Vec<IndexedInstantHit>,
    input_holds: TimeIndex<IndexedInputHold>,
    pub normal_arcs: TimeIndex<IndexedNormalArc>,
}

#[derive(Clone, Copy)]
pub struct IndexedInstantHit {
    pub order: (usize, usize, usize),
    pub group: Option<TimingGroupId>,
    pub timing: ChartTimeMs,
    pub anchor: [f32; 3],
    pub sfx: bool,
}

#[derive(Clone, Copy)]
pub struct IndexedInputHold {
    pub order: (usize, usize, usize),
    pub group: Option<TimingGroupId>,
    pub id: EventId,
    pub timing: ChartTimeMs,
    pub end_timing: ChartTimeMs,
    pub anchor: [f32; 3],
}

#[derive(Clone, Copy)]
pub struct IndexedNormalArc {
    pub order: (usize, usize, usize),
    pub group: Option<TimingGroupId>,
    pub id: EventId,
    pub no_input: bool,
    pub scroll: ArcScroll,
}

pub struct TimeIndex<T> {
    entries: Vec<TimeEntry<T>>,
    prefix_max_end: Vec<ChartTimeMs>,
}

struct TimeEntry<T> {
    timing: ChartTimeMs,
    end: ChartTimeMs,
    value: T,
}

impl<T> Default for TimeIndex<T> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            prefix_max_end: Vec::new(),
        }
    }
}

impl<T> TimeIndex<T> {
    fn push(&mut self, timing: ChartTimeMs, end: ChartTimeMs, value: T) {
        self.entries.push(TimeEntry { timing, end, value });
    }

    fn finish(&mut self) {
        self.entries.sort_unstable_by_key(|entry| entry.timing);
        let mut end = ChartTimeMs(i64::MIN);
        self.prefix_max_end.extend(self.entries.iter().map(|entry| {
            end = end.max(entry.end);
            end
        }));
    }

    pub fn active(&self, time: ChartTimeMs) -> impl Iterator<Item = &T> {
        let after = self.entries.partition_point(|entry| entry.timing <= time);
        let first = self.prefix_max_end[..after].partition_point(|end| *end < time);
        self.entries[first..after]
            .iter()
            .filter_map(move |entry| (entry.end >= time).then_some(&entry.value))
    }
}

#[derive(Default)]
struct OffsetRanges {
    order: Vec<RangeKey>,
    prefix_max: Vec<f64>,
}

struct RangeKey {
    index: usize,
    min: f64,
    max: f64,
}

impl OffsetRanges {
    fn scale_velocity(&mut self, factor: f64) {
        for key in &mut self.order {
            key.min *= factor;
            key.max *= factor;
        }
        for max in &mut self.prefix_max {
            *max *= factor;
        }
    }

    fn new(ranges: impl Iterator<Item = [f64; 2]>) -> Self {
        Self::indexed(ranges.enumerate())
    }

    fn indexed(ranges: impl Iterator<Item = (usize, [f64; 2])>) -> Self {
        let mut order: Vec<_> = ranges
            .map(|(index, [min, max])| RangeKey { index, min, max })
            .collect();
        order.sort_unstable_by(|a, b| a.min.total_cmp(&b.min));
        let mut max = f64::NEG_INFINITY;
        let prefix_max = order
            .iter()
            .map(|key| {
                max = max.max(key.max);
                max
            })
            .collect();
        Self { order, prefix_max }
    }

    fn overlapping(&self, [low, high]: [f64; 2]) -> impl Iterator<Item = usize> + '_ {
        let after = self.order.partition_point(|key| key.min <= high);
        let first = self.prefix_max[..after].partition_point(|max| *max < low);
        self.order[first..after]
            .iter()
            .filter_map(move |key| (key.max >= low).then_some(key.index))
    }
}

fn point_indices<T>(
    entries: &[T],
    offset: impl Fn(&T) -> f64,
    [low, high]: [f64; 2],
) -> Range<usize> {
    let after = entries.partition_point(|entry| offset(entry) <= high);
    let first = entries[..after].partition_point(|entry| offset(entry) < low);
    first..after
}

fn native_bounds(arc: &IndexedArc) -> [f64; 2] {
    let start = arc.scroll.start_offset;
    let travel = arc.scroll.native_travel;
    let [min, max] = bounds([start, start + travel]);
    // (start - now) + travel and (start + travel) - now round differently.
    let pad = (start.abs() + travel.abs()) * (4.0 * f64::EPSILON);
    [min - pad, max + pad]
}

fn visible_offsets(now: f64) -> [f64; 2] {
    // The final visibility checks still work in relative coordinates. Include
    // rounding at +/-100 (including f32 casts) in this broad-phase query.
    let margin = 100.000_01 + now.abs() * (4.0 * f64::EPSILON);
    [now - margin, now + margin]
}

impl RenderGroup {
    pub fn static_arcs(
        &self,
        now_offset: f64,
        flat_shadows: bool,
    ) -> impl Iterator<Item = IndexedStaticArc> + '_ {
        // Future traces in a monotone group start at or ahead of the judgment plane.
        let pad = now_offset.abs() * (4.0 * f64::EPSILON);
        let far = now_offset + 90.150_01 + pad;
        let near = if self.forward_scroll {
            now_offset - pad
        } else {
            now_offset - 90.000_01 - pad
        };
        let shadows = (!flat_shadows)
            .then(|| self.flat_shadow_order.overlapping([near, far]))
            .into_iter()
            .flatten();
        self.static_native_order
            .overlapping([near, far])
            .chain(shadows)
            .map(|index| self.static_arcs[index])
    }

    pub fn has_ground_notes(&self) -> bool {
        !(self.taps.is_empty() && self.flicks.is_empty() && self.holds.is_empty())
    }

    pub fn native_points(&self, arc: &IndexedArc) -> &[[f32; 2]] {
        &self.native_points[arc.native_points.start as usize..arc.native_points.end as usize]
    }

    pub fn ground_candidates(
        &self,
        now: ChartTimeMs,
        now_offset: f64,
        clip_holds: bool,
        oldest: ChartTimeMs,
        output: &mut Vec<IndexedGround>,
    ) {
        output.clear();
        let range = visible_offsets(now_offset);
        output.extend_from_slice(
            &self.taps[point_indices(&self.taps, |note| note.offsets[0], range)],
        );
        output.extend_from_slice(
            &self.flicks[point_indices(&self.flicks, |note| note.offsets[0], range)],
        );
        output.extend(
            self.hold_ranges
                .overlapping(range)
                .map(|index| self.holds[index]),
        );
        // An active Hold clipped to the judgment plane can cross the visible
        // window even when both authored endpoints lie outside it.
        if clip_holds {
            output.extend(
                self.clipped_holds
                    .active(now)
                    .map(|&index| self.holds[index])
                    .filter(|note| {
                        let [low, high] = bounds(note.offsets);
                        !(low <= range[1] && high >= range[0])
                    }),
            );
        }
        // Passed notes have no geometry. Remove them before restoring chart order.
        output.retain(|note| note.end_timing >= oldest);
        output.sort_unstable_by_key(|note| note.event_index);
    }

    pub fn arc_candidates(
        &self,
        now: ChartTimeMs,
        now_offset: Option<f64>,
        path: ArcCandidatePath,
        snap: bool,
        connections: &[ConnectionCandidate],
        output: &mut Vec<ArcCandidate>,
    ) {
        output.clear();
        if let Some(offset) = now_offset {
            let range = visible_offsets(offset);
            let ranges = match path {
                ArcCandidatePath::ArcadePlus => &self.plus_order,
                ArcCandidatePath::Native => &self.native_order,
                ArcCandidatePath::NativeGpu => &self.dynamic_native_order,
            };
            output.extend(ranges.overlapping(range).filter_map(|index| {
                let arc = &self.arcs[index];
                (!snap || arc.is_void || arc.end_timing >= now).then_some(ArcCandidate {
                    event_index: arc.event_index,
                    ordinal: 0,
                    index,
                })
            }));
            if matches!(path, ArcCandidatePath::NativeGpu) {
                output.extend(self.active_traces.active(now).filter_map(|&index| {
                    let arc = &self.arcs[index];
                    arc.scroll.in_range(offset, true).then_some(ArcCandidate {
                        event_index: arc.event_index,
                        ordinal: 0,
                        index,
                    })
                }));
            }
            let visible = point_indices(&self.arctaps, |tap| tap.offset, range);
            output.extend(
                visible
                    .filter(|&index| {
                        !snap || self.arctaps[index].timing.0 >= now.0.saturating_sub(9)
                    })
                    .map(|index| self.tap_candidate(index)),
            );
            if snap {
                let lower = now.0.saturating_sub(9);
                let after = self
                    .snap_order
                    .partition_point(|&index| self.arctaps[index].timing < now);
                let first = self.snap_order[..after]
                    .partition_point(|&index| self.arctaps[index].timing.0 < lower);
                output.extend(
                    self.snap_order[first..after]
                        .iter()
                        .map(|&index| self.tap_candidate(index)),
                );
            }
        }
        // Connections follow the matched ground Tap, including when the air
        // group is hidden or its ArcTap falls outside its own scroll window.
        // A ground connection's time differs by at most one ms.
        // Keep the entire nine-ms ArcTap snap window.
        output.extend(
            connections
                .iter()
                .map(|connection| connection.tap_index)
                .filter(|&index| !snap || self.arctaps[index].timing.0 >= now.0.saturating_sub(9))
                .map(|index| self.tap_candidate(index)),
        );
        // Preserve event order and body-before-child order for ArcGeometry ties.
        output.sort_unstable();
        output.dedup();
    }

    fn tap_candidate(&self, index: usize) -> ArcCandidate {
        let tap = &self.arctaps[index];
        ArcCandidate {
            event_index: tap.parent_event_index,
            ordinal: tap.ordinal,
            index,
        }
    }
}

impl RenderIndex {
    pub(crate) fn scale_velocity(&mut self, factor: f64) {
        for group in &mut self.groups {
            for note in group
                .taps
                .iter_mut()
                .chain(&mut group.flicks)
                .chain(&mut group.holds)
            {
                note.offsets = note.offsets.map(|offset| offset * factor);
                note.velocity *= factor;
            }
            for ranges in [
                &mut group.hold_ranges,
                &mut group.native_order,
                &mut group.dynamic_native_order,
                &mut group.static_native_order,
                &mut group.flat_shadow_order,
                &mut group.plus_order,
            ] {
                ranges.scale_velocity(factor);
            }
            for arc in &mut group.arcs {
                arc.scroll.scale_velocity(factor);
            }
            for tap in &mut group.arctaps {
                tap.offset *= factor;
                tap.velocity *= factor;
            }
        }
        for connection in self.connections.iter_mut().flatten() {
            connection.offset *= factor;
        }
        for entry in &mut self.judge.normal_arcs.entries {
            entry.value.scroll.scale_velocity(factor);
        }
        self.static_traces.velocity_scale *= factor;
        for trace in &mut self.static_traces.traces {
            trace.start_offset *= factor;
            trace.native_travel *= factor;
        }
    }

    pub(crate) fn new(chart: &Chart, timeline: &Timeline) -> Self {
        let mut result = Self::default();
        static NEXT_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        result.static_traces.generation =
            NEXT_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        result.static_traces.velocity_scale = 1.0;
        let mut connectable = Vec::new();
        let mut event_base = 0_u32;
        let groups = std::iter::once((None, chart.events(), false, false)).chain(
            chart.timing_groups().iter().map(|group| {
                (
                    Some(group.id),
                    group.events(),
                    group.attributes.no_input(),
                    group.attributes.trace_col(),
                )
            }),
        );
        for (slot, (id, events, no_input, gold)) in groups.enumerate() {
            let scroll_slot = timeline.scroll_slot(id);
            let scroll = timeline.scroll_by_slot(scroll_slot);
            let mut group = RenderGroup {
                id,
                scroll_slot,
                event_base,
                forward_scroll: scroll.is_forward_only(),
                ..RenderGroup::default()
            };
            let mut dynamic_arcs = Vec::new();
            let mut static_arcs = Vec::new();
            let mut flat_shadows = Vec::new();
            for (index, event) in events.iter().enumerate() {
                let order = (slot, index, 0);
                let timing = event.kind.timing();
                let mut hit = None;
                match &event.kind {
                    EventKind::Tap(note) if note.lane.is_valid() => {
                        group.taps.push(index_ground(index, event, timing, scroll));
                        hit = Some(ground_anchor(note.lane));
                    }
                    EventKind::Flick(note) => {
                        group
                            .flicks
                            .push(index_ground(index, event, timing, scroll));
                        hit = Some(flick_world(note.position, 0.0));
                    }
                    EventKind::Hold(note) if note.lane.is_valid() => {
                        let mut entry = index_ground(index, event, note.end_timing, scroll);
                        entry.first_hold_judge = scroll.first_hold_judge(
                            timing,
                            note.end_timing,
                            chart.timing_point_density_factor,
                        );
                        group.clipped_holds.push(
                            timing,
                            ChartTimeMs(note.end_timing.0.saturating_add(120)),
                            group.holds.len(),
                        );
                        group.holds.push(entry);
                        if !no_input {
                            result.judge.input_holds.push(
                                timing,
                                note.end_timing,
                                IndexedInputHold {
                                    order,
                                    group: id,
                                    id: event.id,
                                    timing,
                                    end_timing: note.end_timing,
                                    anchor: ground_anchor(note.lane),
                                },
                            );
                        }
                    }
                    EventKind::Arc(note) => {
                        let spec = &note.spec;
                        let is_void = spec.line_type != ArcLineType::Normal;
                        let is_sized_tap = spec.is_sized_tap();
                        let points_start = group.native_points.len() as u32;
                        let duration = i128::from(spec.end_timing.0) - i128::from(timing.0);
                        let tap_trace =
                            spec.line_type == ArcLineType::Void && !note.taps().is_empty() && !gold;
                        if (!is_void || tap_trace) && !is_sized_tap && duration > 0 {
                            let sample = NativeArcSampling::new(spec, duration);
                            // Leave exceptionally long or finely sampled spans on the
                            // visible-window path instead of allocating for their full duration.
                            if sample.count <= 64 {
                                group.native_points.extend((0..=sample.count).map(|i| {
                                    let offset = (i as f64 * sample.step).min(duration as f64);
                                    spec.coordinates_at((offset / duration as f64) as f32)
                                }));
                            }
                        }
                        let mut arc = IndexedArc {
                            event_index: index,
                            id: event.id,
                            end_timing: spec.end_timing,
                            scroll: ArcScroll::new(spec, scroll),
                            zero_length_end: if !is_sized_tap && timing == spec.end_timing {
                                scroll.zero_length_arc_end(timing)
                            } else {
                                None
                            },
                            has_head: timeline.arc_has_head(event.id),
                            has_trace_successor: timeline.arc_has_trace_successor(event.id),
                            shadow_successor: timeline.arc_shadow_successor(event.id),
                            gpu_trace: None,
                            gpu_segments: 0..0,
                            is_void,
                            is_sized_tap,
                            native_points: points_start..group.native_points.len() as u32,
                        };
                        if !is_void && !is_sized_tap {
                            result.judge.normal_arcs.push(
                                timing,
                                spec.end_timing,
                                IndexedNormalArc {
                                    order,
                                    group: id,
                                    id: event.id,
                                    no_input,
                                    scroll: arc.scroll,
                                },
                            );
                        }
                        let arc_index = group.arcs.len();
                        let points = group.native_points(&arc);
                        if !points.is_empty() {
                            arc.gpu_segments = result.static_traces.push_indexed_segments(
                                points,
                                &arc,
                                spec,
                                id.map_or(0, |id| id.raw() as i32),
                                slot,
                                event_base + index as u32,
                            );
                        }
                        let zero_length = spec.end_timing == timing;
                        let start_offset = split_offset(arc.scroll.start_offset);
                        let end_offset =
                            split_offset(arc.scroll.start_offset + arc.scroll.native_travel);
                        if is_static_trace(note, no_input)
                            && let Ok(timing_ms) = i32::try_from(timing.0)
                            && start_offset
                                .into_iter()
                                .chain(end_offset)
                                .all(f32::is_finite)
                        {
                            let [start, end] = if zero_length {
                                [spec.start_position, spec.end_position]
                            } else {
                                [spec.coordinates_at(0.0), spec.coordinates_at(1.0)]
                            };
                            let [x0, y0, _] = arc_world(start, 0.0);
                            let [x1, y1, _] = arc_world(end, 0.0);
                            let event_order = event_base + index as u32;
                            let trace = result.static_traces.traces.len() as u32;
                            arc.gpu_trace = Some(trace);
                            let entry = (group.static_arcs.len(), native_bounds(&arc));
                            if arc.scroll.native_travel == 0.0 && !arc.has_head {
                                flat_shadows.push(entry);
                            } else {
                                static_arcs.push(entry);
                            }
                            group.static_arcs.push(IndexedStaticArc {
                                trace,
                                arc_index: arc_index as u32,
                                event_index: index as u32,
                            });
                            result.static_traces.traces.push(StaticTrace {
                                world_start: [x0, y0],
                                world_end: [x1, y1],
                                start_offset: arc.scroll.start_offset,
                                native_travel: arc.scroll.native_travel,
                                timing_ms,
                                group_slot: slot as u32,
                                flags: u32::from(gold)
                                    | (u32::from(arc.has_head) << 1)
                                    | (u32::from(zero_length) << 2)
                                    | (u32::from(arc.zero_length_end.is_some()) << 3),
                                zero_length_end_ms: arc.zero_length_end.map_or(0, |time| {
                                    time.0.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
                                }),
                                normal_start_height: 0.0,
                                normal_height: 0.0,
                            });
                            let key = arc_sort_key(id.map_or(0, |id| id.raw() as i32), spec, 0);
                            for slope in 0..2 {
                                let (normal, order) = arc_slope_order(spec, y1, slope);
                                result.static_traces.slopes.push(StaticSlope {
                                    sort: ArcSortKey {
                                        normal,
                                        order,
                                        key,
                                        event: event_order,
                                    },
                                    instance: trace * 2 + slope as u32,
                                });
                            }
                            if !zero_length {
                                group.active_traces.push(
                                    timing,
                                    ChartTimeMs(spec.end_timing.0.saturating_add(120)),
                                    arc_index,
                                );
                            }
                        } else {
                            dynamic_arcs.push((arc_index, native_bounds(&arc)));
                        }
                        group.arcs.push(arc);
                        let connects = !no_input
                            && spec.line_type != ArcLineType::Designant
                            && (timing < spec.end_timing || is_sized_tap);
                        let sfx = spec.effect.ends_with("_wav");
                        let mut push_tap =
                            |timing, tap_id, coordinates, width, is_sized_tap, ordinal| {
                                let (offset, velocity) = scroll.offset_and_velocity_at(timing);
                                group.arctaps.push(IndexedArcTap {
                                    parent_event_index: index,
                                    parent_id: event.id,
                                    tap_id,
                                    timing,
                                    offset,
                                    velocity,
                                    coordinates,
                                    width,
                                    is_sized_tap,
                                    ordinal,
                                    connects,
                                    ground_range: if connects {
                                        let range = timeline.ground_tap_range(timing);
                                        range.start as u32..range.end as u32
                                    } else {
                                        0..0
                                    },
                                });
                                if !no_input {
                                    result.judge.instant_hits.push(IndexedInstantHit {
                                        order: (slot, index, ordinal),
                                        group: id,
                                        timing,
                                        anchor: arc_world(coordinates, 0.0),
                                        sfx,
                                    });
                                }
                            };
                        if is_sized_tap {
                            let [start, height] = spec.start_position;
                            let end = spec.end_position[0];
                            push_tap(
                                timing,
                                event.id,
                                [(start + end) * 0.5, height],
                                (end - start).abs() * 2.0,
                                true,
                                1,
                            );
                        }
                        for (ordinal, child) in note.taps().iter().enumerate() {
                            let coordinates = spec.coordinates_at(spec.fraction_at(child.timing));
                            push_tap(child.timing, child.id, coordinates, 1.0, false, ordinal + 2);
                        }
                    }
                    _ => {}
                }
                if !no_input && let Some(anchor) = hit {
                    result.judge.instant_hits.push(IndexedInstantHit {
                        order,
                        group: id,
                        timing,
                        anchor,
                        sfx: false,
                    });
                }
            }
            group
                .taps
                .sort_unstable_by(|a, b| a.offsets[0].total_cmp(&b.offsets[0]));
            group
                .flicks
                .sort_unstable_by(|a, b| a.offsets[0].total_cmp(&b.offsets[0]));
            group.hold_ranges =
                OffsetRanges::new(group.holds.iter().map(|note| bounds(note.offsets)));
            group.clipped_holds.finish();
            group.native_order = OffsetRanges::new(group.arcs.iter().map(native_bounds));
            group.dynamic_native_order = OffsetRanges::indexed(dynamic_arcs.into_iter());
            group.static_native_order = OffsetRanges::indexed(static_arcs.into_iter());
            group.flat_shadow_order = OffsetRanges::indexed(flat_shadows.into_iter());
            group.active_traces.finish();
            event_base += events.len() as u32;
            group.plus_order = OffsetRanges::new(
                group
                    .arcs
                    .iter()
                    .map(|arc| bounds([arc.scroll.start_offset, arc.scroll.end_offset_plus])),
            );
            group.has_arctaps = !group.arctaps.is_empty();
            group
                .arctaps
                .sort_unstable_by(|a, b| a.offset.total_cmp(&b.offset));
            group.snap_order = (0..group.arctaps.len()).collect();
            group
                .snap_order
                .sort_unstable_by_key(|&index| group.arctaps[index].timing);
            connectable.extend(
                group
                    .arctaps
                    .iter()
                    .enumerate()
                    .filter_map(|(tap_index, tap)| {
                        tap.connects.then_some((
                            tap.timing,
                            ConnectionCandidate {
                                group_slot: slot,
                                tap_index,
                            },
                        ))
                    }),
            );
            result.groups.push(group);
        }
        result
            .judge
            .instant_hits
            .sort_unstable_by_key(|hit| hit.timing);
        result.judge.input_holds.finish();
        result.judge.normal_arcs.finish();
        connectable.sort_unstable_by_key(|&(timing, _)| timing);
        result.connections = (0..timeline.scroll_count()).map(|_| Vec::new()).collect();
        for tap in &timeline.ground_taps {
            let low =
                connectable.partition_point(|&(time, _)| time.0 < tap.time.0.saturating_sub(1));
            let high =
                connectable.partition_point(|&(time, _)| time.0 <= tap.time.0.saturating_add(1));
            if low == high {
                continue;
            }
            let taps = low..high;
            let entries = &mut result.connections[tap.scroll_slot];
            if entries
                .last()
                .is_none_or(|previous| previous.taps != taps || previous.offset != tap.offset)
            {
                entries.push(Connection {
                    offset: tap.offset,
                    taps,
                });
            }
        }
        result.connectable = connectable
            .into_iter()
            .map(|(_, candidate)| candidate)
            .collect();
        for connections in &mut result.connections {
            connections.sort_unstable_by(|a, b| a.offset.total_cmp(&b.offset));
        }
        let data = &mut result.static_traces;
        data.slopes
            .sort_unstable_by_key(|slope| (slope.sort, slope.instance));
        // One lane per 32 slopes pays off when most visibility was already decided by
        // the CPU segment walk. Keep the parallel per-slope culler on trace-heavy charts.
        if !data.traces.is_empty()
            && data
                .traces
                .iter()
                .filter(|t| !t.cpu_visible_segment())
                .count()
                <= data.traces.len() / 8
        {
            data.segment_ranks.resize(data.traces.len(), [0; 2]);
            data.depth_masks.resize(data.slopes.len().div_ceil(32), 0);
            for (rank, slope) in data.slopes.iter().enumerate() {
                let id = slope.instance as usize / 2;
                if data.traces[id].cpu_visible_segment() {
                    data.segment_ranks[id][(slope.instance % 2) as usize] = rank as u32;
                } else {
                    data.depth_masks[rank / 32] |= 1 << (rank % 32);
                }
            }
        }
        result
    }

    pub fn connection_candidates(
        &self,
        offsets: &[f64],
        ranges: &mut Vec<Range<usize>>,
        output: &mut Vec<ConnectionCandidate>,
    ) {
        ranges.clear();
        output.clear();
        for (entries, &offset) in self.connections.iter().zip(offsets) {
            ranges.extend(
                entries[point_indices(entries, |entry| entry.offset, visible_offsets(offset))]
                    .iter()
                    .map(|entry| entry.taps.clone()),
            );
        }
        // Several lanes and timing groups can refer to the same dense cluster
        // of ArcTaps. Union the ranges before expanding into group order.
        for range in union_connection_ranges(ranges) {
            output.extend_from_slice(&self.connectable[range]);
        }
        output.sort_unstable();
    }

    pub fn take_connections<'a>(
        candidates: &mut &'a [ConnectionCandidate],
        slot: usize,
    ) -> &'a [ConnectionCandidate] {
        let after = candidates.partition_point(|candidate| candidate.group_slot <= slot);
        let (group, rest) = candidates.split_at(after);
        *candidates = rest;
        group
    }
}

fn union_connection_ranges(ranges: &mut [Range<usize>]) -> impl Iterator<Item = Range<usize>> {
    ranges.sort_unstable_by_key(|range| range.start);
    let mut ranges = ranges.iter().peekable();
    std::iter::from_fn(move || {
        let mut range = ranges.next()?.clone();
        while let Some(next) = ranges.next_if(|next| next.start <= range.end) {
            range.end = range.end.max(next.end);
        }
        Some(range)
    })
}

impl JudgeEventIndex {
    pub fn instant_hits(&self, since: ChartTimeMs, until: ChartTimeMs) -> &[IndexedInstantHit] {
        let after = self.instant_hits.partition_point(|hit| hit.timing < until);
        let first = self.instant_hits[..after].partition_point(|hit| hit.timing < since);
        &self.instant_hits[first..after]
    }

    pub fn active_holds(&self, time: ChartTimeMs) -> impl Iterator<Item = &IndexedInputHold> {
        self.input_holds.active(time)
    }
}

fn bounds([a, b]: [f64; 2]) -> [f64; 2] {
    [a.min(b), a.max(b)]
}

fn index_ground(
    index: usize,
    event: &Event,
    end: ChartTimeMs,
    scroll: &ScrollMap,
) -> IndexedGround {
    let timing = event.kind.timing();
    let (offset, velocity) = scroll.offset_and_velocity_at(timing);
    IndexedGround {
        event_index: index,
        id: event.id,
        timing,
        end_timing: end,
        offsets: [
            offset,
            if timing == end {
                offset
            } else {
                scroll.offset_at(end)
            },
        ],
        velocity,
        first_hold_judge: timing,
    }
}

pub fn ground_anchor(lane: GroundLane) -> [f32; 3] {
    [(lane.arc_x() - 0.5) * (2.0 * 4.25), 0.0, 0.0]
}

pub fn arc_world([x, y]: [f32; 2], z: f32) -> [f32; 3] {
    [x * 8.5 - 4.25, y * 4.5 + 1.0, z]
}

pub fn flick_world([x, y]: [f32; 2], z: f32) -> [f32; 3] {
    [x * 8.5 - 4.25, y * 5.5 + 0.02, z]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn velocity_scaling_matches_a_fresh_timeline() {
        use arco_chart::{Flick, Hold, Tap, Timing, TimingGroupAttributes};

        let mut chart = Chart::default();
        let group = chart.push_timing_group(TimingGroupAttributes::default());
        for (group, bpm) in [(None, 120.0), (Some(group), 180.0)] {
            chart.push_event_in(
                group,
                EventKind::Timing(Timing {
                    timing: ChartTimeMs(0),
                    bpm,
                    beats_per_line: 4.0,
                }),
            );
        }
        let timing = ChartTimeMs(375);
        let lane = GroundLane::Number(2);
        chart.push_event(EventKind::Tap(Tap { timing, lane }));
        chart.push_event(EventKind::Flick(Flick {
            timing,
            position: [0.5, 0.5],
            velocity: [1.0, 0.0],
        }));
        chart.push_event(EventKind::Hold(Hold {
            timing,
            end_timing: ChartTimeMs(700),
            lane,
        }));
        chart.push_group_arc(
            group,
            ArcSpec {
                timing: ChartTimeMs(200),
                end_timing: ChartTimeMs(600),
                start_position: [0.0, 0.0],
                end_position: [1.0, 1.0],
                curve: ArcCurve::B,
                color: 0,
                effect: "none".into(),
                line_type: ArcLineType::Normal,
                smoothness: None,
            },
            [timing],
        );
        let mut timeline = Timeline::for_aff(&chart);
        let generation = timeline.render_index().static_traces.generation;
        assert!(timeline.set_velocity(100.0, 51));
        assert!(!timeline.set_velocity(100.0, 51));
        let fresh = Timeline::new(&chart, 100.0, 51);
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-6, "{a} != {b}");
        for slot in [None, Some(group)] {
            near(
                timeline.scroll(slot).offset_at(timing),
                fresh.scroll(slot).offset_at(timing),
            );
        }
        let actual = timeline.render_index();
        let expected = fresh.render_index();
        assert_eq!(actual.static_traces.generation, generation);
        for (a, b) in actual.groups[0]
            .taps
            .iter()
            .chain(&actual.groups[0].flicks)
            .chain(&actual.groups[0].holds)
            .zip(
                expected.groups[0]
                    .taps
                    .iter()
                    .chain(&expected.groups[0].flicks)
                    .chain(&expected.groups[0].holds),
            )
        {
            near(a.offsets[0], b.offsets[0]);
            near(a.offsets[1], b.offsets[1]);
        }
        let a = actual.groups[1].arcs[0].scroll;
        let b = expected.groups[1].arcs[0].scroll;
        near(a.start_offset, b.start_offset);
        near(a.native_travel, b.native_travel);
        near(a.end_offset_plus, b.end_offset_plus);
        let judgment = actual.judge.normal_arcs.active(timing).next().unwrap();
        near(judgment.scroll.start_offset, b.start_offset);
        near(judgment.scroll.native_travel, b.native_travel);
        near(
            actual.groups[1].arctaps[0].offset,
            expected.groups[1].arctaps[0].offset,
        );
        assert!(!actual.static_traces.traces.is_empty());
        for (a, b) in actual
            .static_traces
            .traces
            .iter()
            .zip(&expected.static_traces.traces)
        {
            near(a.start_offset, b.start_offset);
            near(a.native_travel, b.native_travel);
        }
    }

    #[test]
    fn connection_ranges_union_across_groups_without_filling_gaps() {
        let mut ranges = [6..7, 1..3, 1..3, 3..5, 2..4, 8..11, 7..9];
        let union: Vec<_> = union_connection_ranges(&mut ranges).collect();
        assert_eq!(union, [1..5, 6..11]);
        assert_eq!(union_connection_ranges(&mut []).next(), None);
    }

    #[test]
    fn auto_judge_prunes_expired_bodies_and_keeps_the_full_arc_tap_snap_window() {
        let mut chart = Chart::default();
        let arc = ArcSpec {
            timing: ChartTimeMs(50),
            end_timing: ChartTimeMs(200),
            start_position: [0.0, 0.0],
            end_position: [1.0, 1.0],
            curve: ArcCurve::S,
            color: 0,
            effect: "none".into(),
            line_type: ArcLineType::Void,
            smoothness: None,
        };
        chart.push_arc(
            ArcSpec {
                line_type: ArcLineType::Normal,
                end_timing: ChartTimeMs(99),
                ..arc.clone()
            },
            [],
        );
        chart.push_arc(arc, [ChartTimeMs(90), ChartTimeMs(91), ChartTimeMs(100)]);
        let timeline = Timeline::for_aff(&chart);
        let group = &timeline.render_index().groups[0];
        let now = ChartTimeMs(100);
        let mut candidates = Vec::new();
        group.arc_candidates(
            now,
            Some(timeline.scroll(None).offset_at(now)),
            ArcCandidatePath::Native,
            true,
            &[],
            &mut candidates,
        );
        let taps: Vec<_> = candidates
            .iter()
            .filter(|candidate| !candidate.is_body())
            .map(|candidate| group.arctaps[candidate.index].timing)
            .collect();
        assert_eq!(taps, [ChartTimeMs(91), ChartTimeMs(100)]);
        assert!(
            candidates
                .iter()
                .all(|candidate| candidate.event_index == 1)
        );
    }
}
