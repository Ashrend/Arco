use arco_chart::{ArcLineType, ArcNote, ChartTimeMs, Event, EventKind, LocatedNote, TimingGroupId};

use super::{ArcEnd, DraftNote, Editor};

#[derive(Clone, Copy, Debug)]
pub struct ArcNodeEditingConfig {
    pub enabled: bool,
    pub time_tolerance_ms: i64,
    pub position_tolerance: f32,
}

impl Default for ArcNodeEditingConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            time_tolerance_ms: 5,
            position_tolerance: 0.02,
        }
    }
}

impl Editor {
    pub fn arc_node_editing(&self) -> ArcNodeEditingConfig {
        self.arc_node_editing
    }

    pub fn set_arc_node_editing(&mut self, config: ArcNodeEditingConfig) {
        self.arc_node_editing = config;
    }
}

pub(super) struct ArcNode {
    end: ArcEnd,
    min: ChartTimeMs,
    max: ChartTimeMs,
}

impl ArcNode {
    pub fn collect(
        editor: &Editor,
        primary: &LocatedNote<'_>,
        end: ArcEnd,
    ) -> (Self, Vec<DraftNote>) {
        let EventKind::Arc(arc) = &primary.event.kind else {
            unreachable!()
        };
        let mut node = Self {
            end,
            min: ChartTimeMs(i32::MIN.into()),
            max: ChartTimeMs(i32::MAX.into()),
        };
        node.restrict(arc, end);
        let group = primary.location.group;
        let mut drafts = vec![replacement(group, primary.event.clone())];
        let config = editor.arc_node_editing();
        if config.enabled {
            let (time, position) = endpoint(arc, end);
            let opposite = opposite(end);
            for event in editor.chart().events_in(group).into_iter().flatten() {
                let EventKind::Arc(other) = &event.kind else {
                    continue;
                };
                if event.id == primary.event.id
                    || arc.spec.line_type != other.spec.line_type
                    || (arc.spec.line_type == ArcLineType::Normal
                        && arc.spec.color != other.spec.color)
                {
                    continue;
                }
                let (other_time, other_position) = endpoint(other, opposite);
                if time.0.abs_diff(other_time.0) <= config.time_tolerance_ms.max(0) as u64
                    && position
                        .into_iter()
                        .zip(other_position)
                        .all(|(a, b)| (a - b).abs() <= config.position_tolerance)
                    && node.restrict(other, opposite)
                {
                    drafts.push(replacement(group, event.clone()));
                }
            }
        }
        (node, drafts)
    }

    fn restrict(&mut self, arc: &ArcNote, end: ArcEnd) -> bool {
        let (min, max) = match end {
            ArcEnd::Start => (
                self.min,
                arc.taps()
                    .iter()
                    .map(|tap| tap.timing)
                    .fold(self.max.min(arc.spec.end_timing), ChartTimeMs::min),
            ),
            ArcEnd::End => (
                arc.taps()
                    .iter()
                    .map(|tap| tap.timing)
                    .fold(self.min.max(arc.spec.timing), ChartTimeMs::max),
                self.max,
            ),
        };
        if min > max {
            return false;
        }
        self.min = min;
        self.max = max;
        true
    }

    pub fn contains(&self, time: ChartTimeMs) -> bool {
        (self.min..=self.max).contains(&time)
    }

    pub fn retime(&self, drafts: &mut [DraftNote], time: ChartTimeMs) {
        let time = time.clamp(self.min, self.max);
        self.update(drafts, |arc, end| match end {
            ArcEnd::Start => arc.spec.timing = time,
            ArcEnd::End => arc.spec.end_timing = time,
        });
    }

    pub fn reposition(&self, drafts: &mut [DraftNote], position: [f32; 2]) {
        self.update(drafts, |arc, end| match end {
            ArcEnd::Start => arc.spec.start_position = position,
            ArcEnd::End => arc.spec.end_position = position,
        });
    }

    fn update(&self, drafts: &mut [DraftNote], mut edit: impl FnMut(&mut ArcNote, ArcEnd)) {
        for (index, draft) in drafts.iter_mut().enumerate() {
            let EventKind::Arc(arc) = &mut draft.event.kind else {
                unreachable!()
            };
            edit(
                arc,
                if index == 0 {
                    self.end
                } else {
                    opposite(self.end)
                },
            );
        }
    }
}

pub(super) fn replacement(group: Option<TimingGroupId>, event: Event) -> DraftNote {
    DraftNote {
        group,
        replaces: Some(event.id),
        event,
        only_taps: false,
    }
}

fn opposite(end: ArcEnd) -> ArcEnd {
    match end {
        ArcEnd::Start => ArcEnd::End,
        ArcEnd::End => ArcEnd::Start,
    }
}

fn endpoint(arc: &ArcNote, end: ArcEnd) -> (ChartTimeMs, [f32; 2]) {
    match end {
        ArcEnd::Start => (arc.spec.timing, arc.spec.start_position),
        ArcEnd::End => (arc.spec.end_timing, arc.spec.end_position),
    }
}
