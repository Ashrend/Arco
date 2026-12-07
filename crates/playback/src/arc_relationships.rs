use std::collections::HashMap;

use arcade_chart::{ArcLineType, ArcSpec, Chart, ChartTimeMs, EventId, EventKind, EventLocation};

pub(crate) struct ArcRelationships {
    members: HashMap<EventId, Member>,
    input_windows: Vec<Vec<[ChartTimeMs; 2]>>,
    pub(super) successors: ArcSuccessors,
}

struct Member {
    chain: usize,
    has_head: bool,
    judge_links: JudgeLinks,
}

#[derive(Clone, Copy, Default)]
pub(super) struct JudgeLinks {
    pub incoming: bool,
    pub outgoing: bool,
}

impl ArcRelationships {
    pub fn new(chart: &Chart) -> Self {
        let mut arcs: Vec<_> = chart
            .entries()
            .filter_map(|(location, event)| {
                let EventKind::Arc(arc) = &event.kind else {
                    return None;
                };
                (!arc.spec.is_sized_tap()).then_some((event.id, &arc.spec, location.group))
            })
            .collect();
        arcs.sort_by_key(|(_, spec, _)| spec.end_timing);

        // ArcArcManager.CalculateArcRelationship suppresses the head on the
        // downstream member and unites the chains in either direction.
        let mut parent: Vec<_> = (0..arcs.len()).collect();
        let mut has_heads = vec![true; arcs.len()];
        let mut judge_links = vec![JudgeLinks::default(); arcs.len()];
        for (index, &(_, spec, _)) in arcs.iter().enumerate() {
            let lower = spec.timing.0.saturating_sub(9);
            let upper = spec.timing.0.saturating_add(9);
            let low = arcs.partition_point(|(_, other, _)| other.end_timing.0 < lower);
            let high = arcs.partition_point(|(_, other, _)| other.end_timing.0 <= upper);
            for (offset, &(_, other, _)) in arcs[low..high].iter().enumerate() {
                let other_index = low + offset;
                if index == other_index {
                    continue;
                }
                let dx = (other.end_position[0] - spec.start_position[0]).abs();
                let dy = (other.end_position[1] - spec.start_position[1]).abs();
                if dx < 0.1 && dy == 0.0 && other.line_type == spec.line_type {
                    judge_links[index].incoming = true;
                    judge_links[other_index].outgoing = true;
                }
                if !(dx < 0.1 && dy < 0.01)
                    || (other.line_type == ArcLineType::Normal)
                        != (spec.line_type == ArcLineType::Normal)
                {
                    continue;
                }
                has_heads[index] = false;
                let left = root(&mut parent, index);
                let right = root(&mut parent, other_index);
                parent[left.max(right)] = left.min(right);
            }
        }

        let mut members = HashMap::with_capacity(arcs.len());
        let mut input_windows = vec![Vec::new(); arcs.len()];
        for (index, (id, spec, group)) in arcs.into_iter().enumerate() {
            let chain = root(&mut parent, index);
            members.insert(
                id,
                Member {
                    chain,
                    has_head: has_heads[index],
                    judge_links: judge_links[index],
                },
            );
            if spec.line_type == ArcLineType::Normal
                && spec.timing < spec.end_timing
                && !group
                    .and_then(|group| chart.timing_group(group))
                    .is_some_and(|group| group.attributes.no_input())
            {
                input_windows[chain].push([ChartTimeMs(spec.timing.0 + 1), spec.end_timing]);
            }
        }
        // Windows are already sorted by ending time. Keep the earliest start
        // in each suffix for an interval-intersection query after one search.
        for windows in &mut input_windows {
            let mut earliest = ChartTimeMs(i64::MAX);
            for [start, _] in windows.iter_mut().rev() {
                earliest = earliest.min(*start);
                *start = earliest;
            }
        }
        Self {
            members,
            input_windows,
            successors: ArcSuccessors::new(chart),
        }
    }

    pub fn has_head(&self, id: EventId) -> bool {
        self.members.get(&id).is_none_or(|member| member.has_head)
    }

    pub(super) fn judge_links(&self, id: EventId) -> JudgeLinks {
        self.members
            .get(&id)
            .map_or_else(JudgeLinks::default, |member| member.judge_links)
    }

    pub fn is_judging(&self, id: EventId, start: ChartTimeMs, now: ChartTimeMs) -> bool {
        let Some(member) = self.members.get(&id) else {
            return false;
        };
        let windows = &self.input_windows[member.chain];
        let first = windows.partition_point(|window| window[1] < start);
        windows.get(first).is_some_and(|window| window[0] <= now)
    }
}

fn root(parent: &mut [usize], mut index: usize) -> usize {
    while parent[index] != index {
        parent[index] = parent[parent[index]];
        index = parent[index];
    }
    index
}

pub(super) struct ArcSuccessors {
    starts: Vec<ArcStart>,
    trace: std::collections::HashSet<EventId>,
    shadow: HashMap<EventId, EventLocation>,
}

struct ArcStart {
    id: EventId,
    location: EventLocation,
    timing: ChartTimeMs,
    position: [f32; 2],
    is_void: bool,
}

impl ArcSuccessors {
    pub fn new(chart: &Chart) -> Self {
        let arcs: Vec<_> = chart
            .entries()
            .filter_map(|(location, event)| {
                let EventKind::Arc(arc) = &event.kind else {
                    return None;
                };
                Some((location, event.id, &arc.spec))
            })
            .collect();
        let mut starts: Vec<_> = arcs
            .iter()
            .filter_map(|&(location, id, spec)| {
                (!spec.is_sized_tap()).then_some(ArcStart {
                    id,
                    location,
                    timing: spec.timing,
                    position: spec.start_position,
                    is_void: spec.line_type != ArcLineType::Normal,
                })
            })
            .collect();
        // Stable sorting retains chart order for equal start times.
        starts.sort_by_key(|start| start.timing);
        let mut result = Self {
            starts,
            trace: Default::default(),
            shadow: Default::default(),
        };
        for (_, id, spec) in arcs {
            if result.trace_for(id, spec) {
                result.trace.insert(id);
            }
            if spec.timing == spec.end_timing
                && spec.line_type == ArcLineType::Normal
                && !spec.is_sized_tap()
                && let Some(location) = result.shadow_for(id, spec)
            {
                result.shadow.insert(id, location);
            }
        }
        result
    }

    pub fn has_trace(&self, id: EventId) -> bool {
        self.trace.contains(&id)
    }

    pub fn shadow(&self, id: EventId) -> Option<EventLocation> {
        self.shadow.get(&id).copied()
    }

    pub fn trace_for(&self, id: EventId, spec: &ArcSpec) -> bool {
        self.matches(id, spec, true).next().is_some()
    }

    pub fn shadow_for(&self, id: EventId, spec: &ArcSpec) -> Option<EventLocation> {
        self.matches(id, spec, false)
            .next_back()
            .map(|start| start.location)
    }

    fn matches(
        &self,
        id: EventId,
        spec: &ArcSpec,
        is_void: bool,
    ) -> impl DoubleEndedIterator<Item = &ArcStart> {
        let lower = spec.end_timing.0.saturating_sub(9);
        let upper = spec.end_timing.0.saturating_add(9);
        let low = self.starts.partition_point(|other| other.timing.0 < lower);
        let high = self.starts.partition_point(|other| other.timing.0 <= upper);
        let end = spec.end_position;
        self.starts[low..high].iter().filter(move |other| {
            other.id != id
                && other.is_void == is_void
                && (end[0] - other.position[0]).abs() < 0.1
                && (end[1] - other.position[1]).abs() < 0.00001
        })
    }
}
