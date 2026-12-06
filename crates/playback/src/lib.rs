mod arc_relationships;
mod scene;
mod score;
mod sounds;
pub mod spectrum;
mod timing;
mod transport;
pub use sounds::{HitSound, SoundCue};
pub use transport::{OutputTiming, PlaybackRate, Transport};

use std::collections::HashMap;

use arcade_chart::{Chart, ChartTimeMs, EventId, EventKind, GroundLane, TimingGroupId};

pub use scene::{CameraFrame, SceneFrame};
pub use score::{JudgmentKind, Score, calc_official_score, hp_damage, judge_window};
pub use timing::{BeatLine, ScrollMap, Step};

pub struct Timeline {
    velocity_per_base: f64,
    explicit_end: Option<ChartTimeMs>,
    root: ScrollMap,
    groups: HashMap<TimingGroupId, ScrollMap>,
    end: ChartTimeMs,
    scene: scene::SceneTimeline,
    arc_relationships: arc_relationships::ArcRelationships,
    ground_taps: Vec<GroundTap>,
    judge: score::JudgeTimeline,
    sounds: std::sync::Arc<[SoundCue]>,
}

#[derive(Clone, Copy)]
pub struct GroundTap {
    pub id: EventId,
    pub time: ChartTimeMs,
    pub lane: GroundLane,
    pub group: Option<TimingGroupId>,
}

impl Timeline {
    /// Arcade-Plus uses a base BPM of 100 and a speed setting of 30 without project metadata.
    pub fn for_aff(chart: &Chart) -> Self {
        Self::new(chart, 100.0, 30)
    }

    pub fn new(chart: &Chart, base_bpm: f32, speed_setting: u32) -> Self {
        let velocity = f64::from(speed_setting / 3) * 2.65 / 1000.0;
        let base = if base_bpm.is_finite() && base_bpm != 0.0 {
            f64::from(base_bpm)
        } else {
            100.0
        };
        let velocity_per_base = velocity / base;
        let groups = chart
            .timing_groups()
            .iter()
            .map(|group| (group.id, ScrollMap::new(group.events(), velocity_per_base)))
            .collect();
        let mut timeline = Self {
            velocity_per_base,
            explicit_end: None,
            root: ScrollMap::new(chart.events(), velocity_per_base),
            groups,
            end: compute_chart_end(chart),
            scene: scene::SceneTimeline::new(chart),
            arc_relationships: arc_relationships::ArcRelationships::new(chart),
            ground_taps: collect_ground_taps(chart),
            judge: score::JudgeTimeline::default(),
            sounds: sounds::schedule(chart),
        };
        timeline.judge = score::JudgeTimeline::new(chart, &timeline);
        timeline
    }

    /// Incrementally updates timeline caches using dirty flags from a chart `ChangeSet`.
    pub fn refresh(
        &mut self,
        chart: &Chart,
        timing_changed: bool,
        scene_changed: bool,
        affected_groups: &[Option<TimingGroupId>],
    ) {
        if timing_changed {
            if affected_groups.is_empty() || affected_groups.contains(&None) {
                self.root = ScrollMap::new(chart.events(), self.velocity_per_base);
            }
            self.groups
                .retain(|id, _| chart.timing_group(*id).is_some());
            if affected_groups.is_empty() {
                for group in chart.timing_groups() {
                    self.groups.insert(
                        group.id,
                        ScrollMap::new(group.events(), self.velocity_per_base),
                    );
                }
            } else {
                for group_id in affected_groups.iter().flatten().copied() {
                    if let Some(group) = chart.timing_group(group_id) {
                        self.groups.insert(
                            group_id,
                            ScrollMap::new(group.events(), self.velocity_per_base),
                        );
                    }
                }
            }
        }
        if scene_changed {
            self.scene = scene::SceneTimeline::new(chart);
        }
        if self.explicit_end.is_none() {
            self.end = compute_chart_end(chart);
        }
        self.ground_taps = collect_ground_taps(chart);
        self.arc_relationships = arc_relationships::ArcRelationships::new(chart);
        self.sounds = sounds::schedule(chart);
        self.judge = score::JudgeTimeline::new(chart, self);
    }

    pub fn scroll(&self, group: Option<TimingGroupId>) -> &ScrollMap {
        group
            .and_then(|id| self.groups.get(&id))
            .unwrap_or(&self.root)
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
        let start = self
            .ground_taps
            .partition_point(|tap| tap.time.0 < time.0.saturating_sub(1));
        let end = self
            .ground_taps
            .partition_point(|tap| tap.time.0 <= time.0.saturating_add(1));
        &self.ground_taps[start..end]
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

fn collect_ground_taps(chart: &Chart) -> Vec<GroundTap> {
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
            Some(GroundTap {
                id: event.id,
                time: tap.timing,
                lane: tap.lane,
                group: location.group,
            })
        })
        .collect();
    ground_taps.sort_by_key(|tap| tap.time);
    ground_taps
}
