use std::collections::{HashMap, HashSet};

use crate::{Chart, ChartTimeMs, EventId, EventKind, GroundLane, TimingGroupId};

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum FaultKind {
    HoldDurationNonPositive,
    ArcDegenerate,
    DuplicateTap,
    DuplicateArcTap,
    HoldTapOverlap,
    HoldOverlap,
    ArcCrossesTiming,
}

impl FaultKind {
    pub const ALL: [Self; 7] = [
        Self::HoldDurationNonPositive,
        Self::ArcDegenerate,
        Self::DuplicateTap,
        Self::DuplicateArcTap,
        Self::HoldTapOverlap,
        Self::HoldOverlap,
        Self::ArcCrossesTiming,
    ];

    const fn index(self) -> usize {
        match self {
            Self::HoldDurationNonPositive => 0,
            Self::ArcDegenerate => 1,
            Self::DuplicateTap => 2,
            Self::DuplicateArcTap => 3,
            Self::HoldTapOverlap => 4,
            Self::HoldOverlap => 5,
            Self::ArcCrossesTiming => 6,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChartFault {
    pub kind: FaultKind,
    pub event_id: EventId,
    pub timing: ChartTimeMs,
    pub group: Option<TimingGroupId>,
}

/// Scans a chart for the seven structural fault classes checked by Arcade-Plus.
pub fn scan_faults(chart: &Chart) -> Vec<ChartFault> {
    let mut classes: [Vec<(EventId, ChartTimeMs, Option<TimingGroupId>)>; 7] = Default::default();
    let mut taps = Vec::new();
    let mut arc_taps = Vec::new();
    let mut holds = Vec::new();
    let mut timing_by_group = HashMap::<Option<TimingGroupId>, Vec<ChartTimeMs>>::new();

    for (location, event) in chart.entries() {
        if let EventKind::Timing(timing) = &event.kind {
            timing_by_group
                .entry(location.group)
                .or_default()
                .push(timing.timing);
        }
    }
    for timings in timing_by_group.values_mut() {
        timings.sort_unstable();
    }

    for (location, event) in chart.entries() {
        match &event.kind {
            EventKind::Tap(note) => taps.push((event.id, location.group, note)),
            EventKind::Hold(note) => {
                holds.push((event.id, location.group, note));
                if note.end_timing <= note.timing {
                    classes[FaultKind::HoldDurationNonPositive.index()].push((
                        event.id,
                        note.timing,
                        location.group,
                    ));
                }
            }
            EventKind::Arc(note) => {
                let spec = &note.spec;
                if spec.end_timing <= spec.timing && spec.start_position == spec.end_position {
                    classes[FaultKind::ArcDegenerate.index()].push((
                        event.id,
                        spec.timing,
                        location.group,
                    ));
                }
                if let Some(timings) = timing_by_group.get(&location.group) {
                    let split = timings.partition_point(|time| *time <= spec.timing);
                    if timings
                        .get(split)
                        .is_some_and(|time| *time < spec.end_timing)
                        && !spec
                            .start_position
                            .into_iter()
                            .zip(spec.end_position)
                            .all(|(a, b)| approximately(a, b))
                    {
                        classes[FaultKind::ArcCrossesTiming.index()].push((
                            event.id,
                            spec.timing,
                            location.group,
                        ));
                    }
                }
                if spec.end_timing != spec.timing {
                    for tap in note.taps() {
                        let point = spec.coordinates_at(spec.fraction_at(tap.timing));
                        if point.iter().all(|coordinate| !coordinate.is_nan()) {
                            arc_taps.push((
                                tap.id,
                                tap.timing,
                                location.group,
                                point.map(|coord| if coord == 0.0 { 0 } else { coord.to_bits() }),
                            ));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    classes[FaultKind::DuplicateTap.index()] = duplicates(
        taps.iter()
            .map(|(id, group, note)| {
                let lane = match note.lane {
                    GroundLane::Number(number) => (false, u32::from(number)),
                    GroundLane::Position(x) => (true, if x == 0.0 { 0 } else { x.to_bits() }),
                };
                (*id, note.timing, *group, lane)
            })
            .rev(),
    );
    classes[FaultKind::DuplicateArcTap.index()] = duplicates(arc_taps.into_iter().rev());

    let mut covered_taps = HashSet::new();
    for (_, _, hold) in &holds {
        for (id, group, tap) in &taps {
            if hold.lane == tap.lane
                && (hold.timing..=hold.end_timing).contains(&tap.timing)
                && covered_taps.insert(*id)
            {
                classes[FaultKind::HoldTapOverlap.index()].push((*id, tap.timing, *group));
            }
        }
    }

    let mut covered_holds = HashSet::new();
    for (index, (_, _, hold)) in holds.iter().enumerate() {
        for (id, group, later) in &holds[index + 1..] {
            if hold.lane == later.lane
                && (hold.timing..=hold.end_timing).contains(&later.timing)
                && covered_holds.insert(*id)
            {
                classes[FaultKind::HoldOverlap.index()].push((*id, later.timing, *group));
            }
        }
    }

    let mut faults = Vec::new();
    for (kind, entries) in FaultKind::ALL.into_iter().zip(classes) {
        for (event_id, timing, group) in entries {
            faults.push(ChartFault {
                kind,
                event_id,
                timing,
                group,
            });
        }
    }
    faults
}

fn duplicates<Key: Eq + std::hash::Hash>(
    entries: impl Iterator<Item = (EventId, ChartTimeMs, Option<TimingGroupId>, Key)>,
) -> Vec<(EventId, ChartTimeMs, Option<TimingGroupId>)> {
    let mut seen = HashSet::new();
    let mut repeated: Vec<_> = entries
        .filter_map(|(id, time, group, key)| {
            (!seen.insert((time.0, key))).then_some((id, time, group))
        })
        .collect();
    repeated.reverse();
    repeated
}

fn approximately(a: f32, b: f32) -> bool {
    (a - b).abs() < (1e-6 * a.abs().max(b.abs())).max(8.0 * f32::from_bits(1))
}
