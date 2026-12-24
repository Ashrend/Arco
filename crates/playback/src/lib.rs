mod arc_relationships;
mod render_index;
mod scene;
mod score;
mod sounds;
pub mod spectrum;
mod timing;
mod transport;
pub use sounds::{HitSound, SoundCue};
pub use transport::{OutputTiming, PlaybackRate, Transport};

use arc_relationships::ArcSuccessors;
use arco_chart::{
    ArcSpec, Chart, ChartTimeMs, EventId, EventKind, EventLocation, GroundLane, TimingGroupId,
};

pub use render_index::{
    ArcCandidate, ArcCandidatePath, ArcScroll, ArcSortKey, ConnectionCandidate, IndexedArc,
    IndexedGround, IndexedInputHold, IndexedInstantHit, IndexedNormalArc, NativeArcSampling,
    RenderGroup, RenderIndex, StaticTraceData, arc_base_order, arc_slope_order, arc_sort_key,
    arc_world, flick_world, ground_anchor, split_offset,
};

pub use scene::{CameraFrame, RedlineCue, SceneFrame, TrackWipe};
pub use score::{JudgmentKind, Score, calc_official_score, hp_damage, judge_window};
pub use timing::{BeatLine, ScrollMap, Step};

pub struct Timeline {
    // Source events for the uncommon zero-speed and direction-change rebuilds.
    chart: Chart,
    render_chart: Option<Chart>,
    velocity_per_base: f64,
    explicit_end: Option<ChartTimeMs>,
    root: ScrollMap,
    groups: Vec<(TimingGroupId, ScrollMap)>,
    end: ChartTimeMs,
    scene: scene::SceneTimeline,
    arc_relationships: arc_relationships::ArcRelationships,
    ground_taps: Vec<GroundTap>,
    render: RenderIndex,
    render_successors: Option<ArcSuccessors>,
    judge: score::JudgeTimeline,
    sounds: std::sync::Arc<[SoundCue]>,
}

#[derive(Clone, Copy)]
pub struct GroundTap {
    pub id: EventId,
    pub time: ChartTimeMs,
    pub lane: GroundLane,
    pub group: Option<TimingGroupId>,
    pub scroll_slot: usize,
    pub offset: f64,
}

impl Timeline {
    /// Official Arcaea defaults to base BPM 100 and flow speed 1.0 (setting 30) without metadata.
    pub fn for_aff(chart: &Chart) -> Self {
        Self::new(chart, 100.0, 30)
    }

    pub fn new(chart: &Chart, base_bpm: f32, speed_setting: u32) -> Self {
        Self::build(chart.clone(), base_bpm, speed_setting)
    }

    fn build(chart: Chart, base_bpm: f32, speed_setting: u32) -> Self {
        let velocity_per_base = velocity_per_base(base_bpm, speed_setting);
        let groups = chart
            .timing_groups()
            .iter()
            .map(|group| (group.id, ScrollMap::new(group.events(), velocity_per_base)))
            .collect();
        let mut timeline = Self {
            chart: Chart::default(),
            render_chart: None,
            velocity_per_base,
            explicit_end: None,
            root: ScrollMap::new(chart.events(), velocity_per_base),
            groups,
            end: compute_chart_end(&chart),
            scene: scene::SceneTimeline::new(&chart),
            arc_relationships: arc_relationships::ArcRelationships::new(&chart),
            ground_taps: Vec::new(),
            render: RenderIndex::default(),
            render_successors: None,
            judge: score::JudgeTimeline::default(),
            sounds: sounds::schedule(&chart),
        };
        timeline.ground_taps = collect_ground_taps(&chart, &timeline);
        timeline.render = RenderIndex::new(&chart, &timeline);
        timeline.judge = score::JudgeTimeline::new(&chart, &timeline);
        timeline.chart = chart;
        timeline
    }

    /// Changes scroll speed, reusing sampled geometry and sorted indexes when direction is unchanged.
    pub fn set_velocity(&mut self, base_bpm: f32, speed_setting: u32) -> bool {
        let velocity = velocity_per_base(base_bpm, speed_setting);
        if velocity == self.velocity_per_base {
            return false;
        }
        let factor = velocity / self.velocity_per_base;
        if factor.is_finite() && factor > 0.0 {
            self.root.scale_velocity(factor);
            for (_, scroll) in &mut self.groups {
                scroll.scale_velocity(factor);
            }
            for tap in &mut self.ground_taps {
                tap.offset *= factor;
            }
            self.render.scale_velocity(factor);
            self.velocity_per_base = velocity;
        } else {
            let mut timeline =
                Self::build(std::mem::take(&mut self.chart), base_bpm, speed_setting);
            if let Some(chart) = self.render_chart.take() {
                timeline.index_render_chart(chart);
            }
            if let Some(end) = self.explicit_end {
                timeline = timeline.with_end(end);
            }
            *self = timeline;
        }
        true
    }

    /// Incrementally updates timeline caches using dirty flags from a chart `ChangeSet`.
    pub fn refresh(
        &mut self,
        chart: &Chart,
        timing_changed: bool,
        scene_changed: bool,
        affected_groups: &[Option<TimingGroupId>],
    ) {
        if timing_changed && (affected_groups.is_empty() || affected_groups.contains(&None)) {
            self.root = ScrollMap::new(chart.events(), self.velocity_per_base);
        }
        let mut old_groups = std::mem::take(&mut self.groups).into_iter().peekable();
        self.groups = chart
            .timing_groups()
            .iter()
            .map(|group| {
                while old_groups.peek().is_some_and(|(id, _)| *id < group.id) {
                    old_groups.next();
                }
                let prior = old_groups.next_if(|(id, _)| *id == group.id);
                let dirty = timing_changed
                    && (affected_groups.is_empty() || affected_groups.contains(&Some(group.id)));
                let scroll = match prior {
                    Some((_, map)) if !dirty => map,
                    _ => ScrollMap::new(group.events(), self.velocity_per_base),
                };
                (group.id, scroll)
            })
            .collect();
        if scene_changed {
            self.scene = scene::SceneTimeline::new(chart);
        }
        if self.explicit_end.is_none() {
            self.end = compute_chart_end(chart);
        }
        self.ground_taps = collect_ground_taps(chart, self);
        self.arc_relationships = arc_relationships::ArcRelationships::new(chart);
        self.render_successors = None;
        self.render = RenderIndex::new(chart, self);
        self.sounds = sounds::schedule(chart);
        self.judge = score::JudgeTimeline::new(chart, self);
        self.chart.clone_from(chart);
        self.render_chart = None;
    }

    pub fn scroll(&self, group: Option<TimingGroupId>) -> &ScrollMap {
        self.scroll_by_slot(self.scroll_slot(group))
    }

    pub fn scroll_slot(&self, group: Option<TimingGroupId>) -> usize {
        group
            .and_then(|id| self.groups.binary_search_by_key(&id, |(key, _)| *key).ok())
            .map_or(0, |index| index + 1)
    }

    pub fn scroll_count(&self) -> usize {
        self.groups.len() + 1
    }

    pub fn scroll_by_slot(&self, slot: usize) -> &ScrollMap {
        if slot == 0 {
            &self.root
        } else {
            &self.groups[slot - 1].1
        }
    }

    pub fn render_index(&self) -> &RenderIndex {
        &self.render
    }

    /// Index the committed events when staged timing and scene state drives a draft preview.
    pub fn with_render_chart(mut self, chart: &Chart) -> Self {
        self.index_render_chart(chart.clone());
        self
    }

    fn index_render_chart(&mut self, chart: Chart) {
        self.render_successors = Some(ArcSuccessors::new(&chart));
        self.render = RenderIndex::new(&chart, self);
        self.render_chart = Some(chart);
    }

    fn arc_successors(&self) -> &ArcSuccessors {
        self.render_successors
            .as_ref()
            .unwrap_or(&self.arc_relationships.successors)
    }

    pub fn arc_has_trace_successor(&self, id: EventId) -> bool {
        self.arc_successors().has_trace(id)
    }

    pub fn arc_shadow_successor(&self, id: EventId) -> Option<EventLocation> {
        self.arc_successors().shadow(id)
    }

    pub fn draft_has_trace_successor(&self, id: EventId, spec: &ArcSpec) -> bool {
        self.arc_successors().trace_for(id, spec)
    }

    pub fn arc_shadow_successor_for_spec(
        &self,
        id: EventId,
        spec: &ArcSpec,
    ) -> Option<EventLocation> {
        self.arc_successors().shadow_for(id, spec)
    }

    pub fn end(&self) -> ChartTimeMs {
        self.end
    }

    pub fn sounds(&self) -> std::sync::Arc<[SoundCue]> {
        self.sounds.clone()
    }

    pub fn score_at(&self, time: ChartTimeMs) -> Score {
        self.judge.at(time)
    }

    /// Recollection Rate (0..=100) at `time` under AUTO preview.
    pub fn recollection_at(&self, time: ChartTimeMs) -> f32 {
        self.judge.at(time).recollection_rate(self.judge.total())
    }

    /// Total scoring points, including each eligible long-note judgment.
    pub fn total_notes(&self) -> u64 {
        self.judge.total()
    }

    /// Whether the Arc begins its own chain and renders a start head.
    pub fn arc_has_head(&self, id: EventId) -> bool {
        self.arc_relationships.has_head(id)
    }

    /// AUTO judges the entire chain once any input member enters judgment.
    pub fn arc_is_judging(
        &self,
        id: EventId,
        running_from: Option<ChartTimeMs>,
        time: ChartTimeMs,
    ) -> bool {
        self.arc_relationships
            .is_judging(id, running_from.unwrap_or(time), time)
    }

    pub fn with_end(mut self, end: ChartTimeMs) -> Self {
        self.explicit_end = Some(end);
        self.end = end;
        self
    }

    pub fn sample_scene(&self, time: ChartTimeMs, frame: &mut SceneFrame) {
        self.scene.sample(time, frame);
    }

    pub fn ground_taps_at(&self, time: ChartTimeMs) -> &[GroundTap] {
        &self.ground_taps[self.ground_tap_range(time)]
    }

    pub fn connected_ground_taps(&self, tap: &render_index::IndexedArcTap) -> &[GroundTap] {
        &self.ground_taps[tap.ground_range()]
    }

    fn ground_tap_range(&self, time: ChartTimeMs) -> std::ops::Range<usize> {
        let start = self
            .ground_taps
            .partition_point(|tap| tap.time.0 < time.0.saturating_sub(1));
        let end = self
            .ground_taps
            .partition_point(|tap| tap.time.0 <= time.0.saturating_add(1));
        start..end
    }
}

fn compute_chart_end(chart: &Chart) -> ChartTimeMs {
    let end = chart
        .events()
        .iter()
        .chain(
            chart
                .timing_groups()
                .iter()
                .flat_map(|group| group.events()),
        )
        .map(|event| match &event.kind {
            EventKind::Hold(note) => note.end_timing,
            EventKind::Arc(note) => note.spec.timing.max(note.spec.end_timing),
            _ => event.kind.timing(),
        })
        .max()
        .unwrap_or_default();
    // AFF has no audio length. Keep the last event reachable when scrubbing a bare file.
    ChartTimeMs(end.0.max(0).saturating_add(4_000))
}

fn velocity_per_base(base_bpm: f32, speed_setting: u32) -> f64 {
    // Official Arcaea 7.3.1c: speedFactor = highspeed * 180 / BaseBpm, offset_cocos step =
    // dt_ms * bpm * speedFactor / 60 = dt_ms * 3.0 * highspeed * (bpm / BaseBpm).
    // At 100 Cocos units per world unit and speed_setting = highspeed * 30, this is
    // 0.03 * (speed_setting / 30) = speed_setting / 1000 world units per ms.
    let velocity = f64::from(speed_setting) / 1000.0;
    let base = if base_bpm.is_finite() && base_bpm != 0.0 {
        f64::from(base_bpm)
    } else {
        100.0
    };
    velocity / base
}

fn collect_ground_taps(chart: &Chart, timeline: &Timeline) -> Vec<GroundTap> {
    let mut ground_taps: Vec<GroundTap> = chart
        .entries()
        .filter_map(|(location, event)| {
            let EventKind::Tap(tap) = &event.kind else {
                return None;
            };
            if !tap.lane.is_valid()
                || location
                    .group
                    .is_some_and(|group| chart.timing_group(group).unwrap().attributes.no_input())
            {
                return None;
            }
            let scroll_slot = timeline.scroll_slot(location.group);
            Some(GroundTap {
                id: event.id,
                time: tap.timing,
                lane: tap.lane,
                group: location.group,
                scroll_slot,
                offset: timeline.scroll_by_slot(scroll_slot).offset_at(tap.timing),
            })
        })
        .collect();
    ground_taps.sort_by_key(|tap| tap.time);
    ground_taps
}
