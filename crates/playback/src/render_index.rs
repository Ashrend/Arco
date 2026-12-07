use std::ops::Range;

use arcade_chart::{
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
    native_order: OffsetRanges,
    dynamic_native_order: OffsetRanges,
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
    pub velocity: f32,
    pub first_hold_judge: ChartTimeMs,
}

#[derive(Default)]
pub struct StaticTraceData {
    pub generation: u64,
    pub traces: Vec<StaticTrace>,
    pub slopes: Vec<StaticSlope>,
}

pub struct StaticTrace {
    pub world_start: [f32; 2],
    pub world_end: [f32; 2],
    pub start_offset: [f32; 2],
    pub end_offset: [f32; 2],
    pub timing_ms: i32,
    pub group_slot: u32,
    pub flags: u32,
    pub event_order: u32,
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
    pub order: i32,
    pub key: i32,
    pub event: u32,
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
        && spec.curve == ArcCurve::S
        && spec.end_timing > spec.timing
        && note.taps().is_empty()
}

pub struct IndexedArc {
    pub event_index: usize,
    pub id: EventId,
    pub scroll: ArcScroll,
    pub zero_length_end: Option<ChartTimeMs>,
    pub has_head: bool,
    pub has_trace_successor: bool,
    pub shadow_successor: Option<EventLocation>,
    pub gpu_static: bool,
    pub is_void: bool,
    pub is_sized_tap: bool,
}

#[derive(Clone, Copy)]
pub struct ArcScroll {
    pub start_offset: f64,
    pub start_velocity: f64,
    pub end_offset_plus: f64,
    native_travel: f64,
}

impl ArcScroll {
    pub fn new(spec: &arcade_chart::ArcSpec, scroll: &ScrollMap) -> Self {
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
}

pub struct IndexedArcTap {
    pub parent_event_index: usize,
    pub parent_id: EventId,
    pub tap_id: EventId,
    pub timing: ChartTimeMs,
    pub offset: f64,
    pub velocity: f32,
    pub coordinates: [f32; 2],
    pub width: f32,
    pub is_sized_tap: bool,
    ordinal: usize,
    connects: bool,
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
    pub fn ground_candidates(
        &self,
        now: ChartTimeMs,
        now_offset: f64,
        clip_holds: bool,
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
                    .map(|&index| self.holds[index]),
            );
        }
        output.sort_unstable_by_key(|note| note.event_index);
        output.dedup_by_key(|note| note.event_index);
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
            output.extend(ranges.overlapping(range).map(|index| ArcCandidate {
                event_index: self.arcs[index].event_index,
                ordinal: 0,
                index,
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
            output.extend(visible.map(|index| self.tap_candidate(index)));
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
        output.extend(
            connections
                .iter()
                .map(|connection| self.tap_candidate(connection.tap_index)),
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
    pub(crate) fn new(chart: &Chart, timeline: &Timeline) -> Self {
        let mut result = Self::default();
        static NEXT_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        result.static_traces.generation =
            NEXT_GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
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
                ..RenderGroup::default()
            };
            let mut dynamic_arcs = Vec::new();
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
                        let mut arc = IndexedArc {
                            event_index: index,
                            id: event.id,
                            scroll: ArcScroll::new(spec, scroll),
                            zero_length_end: if !is_sized_tap && timing == spec.end_timing {
                                scroll.zero_length_arc_end(timing)
                            } else {
                                None
                            },
                            has_head: timeline.arc_has_head(event.id),
                            has_trace_successor: timeline.arc_has_trace_successor(event.id),
                            shadow_successor: timeline.arc_shadow_successor(event.id),
                            gpu_static: false,
                            is_void,
                            is_sized_tap,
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
                            arc.gpu_static = true;
                            let [x0, y0, _] = arc_world(spec.coordinates_at(0.0), 0.0);
                            let [x1, y1, _] = arc_world(spec.coordinates_at(1.0), 0.0);
                            let event_order = event_base + index as u32;
                            let trace = result.static_traces.traces.len() as u32;
                            result.static_traces.traces.push(StaticTrace {
                                world_start: [x0, y0],
                                world_end: [x1, y1],
                                start_offset,
                                end_offset,
                                timing_ms,
                                group_slot: slot as u32,
                                flags: u32::from(gold) | (u32::from(arc.has_head) << 1),
                                event_order,
                            });
                            let key = arc_sort_key(id.map_or(0, |id| id.raw() as i32), spec, 0);
                            let base = arc_base_order(spec.color, y1);
                            for slope in 0..2 {
                                result.static_traces.slopes.push(StaticSlope {
                                    sort: ArcSortKey {
                                        order: base.wrapping_add(slope * 500),
                                        key,
                                        event: event_order,
                                    },
                                    instance: trace * 2 + slope as u32,
                                });
                            }
                            group.active_traces.push(
                                timing,
                                ChartTimeMs(spec.end_timing.0.saturating_add(120)),
                                arc_index,
                            );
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
                                    velocity: velocity as f32,
                                    coordinates,
                                    width,
                                    is_sized_tap,
                                    ordinal,
                                    connects,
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
        result
            .static_traces
            .slopes
            .sort_unstable_by_key(|slope| slope.sort);
        result
    }

    pub fn connection_candidates(&self, offsets: &[f64], output: &mut Vec<ConnectionCandidate>) {
        output.clear();
        for (entries, &offset) in self.connections.iter().zip(offsets) {
            output.extend(
                entries[point_indices(entries, |entry| entry.offset, visible_offsets(offset))]
                    .iter()
                    .flat_map(|entry| self.connectable[entry.taps.clone()].iter().copied()),
            );
        }
        output.sort_unstable();
        output.dedup();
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
        velocity: velocity as f32,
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
