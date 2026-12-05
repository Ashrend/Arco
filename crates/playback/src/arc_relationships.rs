use std::collections::HashMap;

use arcade_chart::{ArcLineType, Chart, ChartTimeMs, EventId, EventKind};

pub(crate) struct ArcRelationships {
    members: HashMap<EventId, Member>,
    input_windows: Vec<Vec<[ChartTimeMs; 2]>>,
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
