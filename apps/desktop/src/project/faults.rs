use std::{collections::HashSet, fmt::Write, path::PathBuf};

use arcade_chart::{Chart, ChartTimeMs, EventId, EventKind, GroundLane};

use super::{Project, ProjectResult, write_atomic};

const REASONS: [&str; 7] = [
    "Hold 持续时间 <= 0ms",
    "Arc 持续时间 <= 0ms 且坐标相同",
    "Tap 重叠",
    "ArcTap 重叠",
    "Hold 与 Tap 重叠",
    "Hold 重叠",
    "跨越 Timing",
];

#[derive(Default)]
struct Faults {
    classes: [Vec<(EventId, ChartTimeMs)>; 7],
}

impl Project {
    pub fn write_fault_report(&self, chart: &Chart) -> ProjectResult<(PathBuf, usize)> {
        let report = scan(chart);
        let (contents, count) = report.format(chart.audio_offset);
        let path = self.root.join("Arcade/ChartFault.txt");
        write_atomic(&path, contents.as_bytes())?;
        Ok((path, count))
    }
}

fn scan(chart: &Chart) -> Faults {
    let mut faults = Faults::default();
    let mut taps = Vec::new();
    let mut arc_taps = Vec::new();
    let mut holds = Vec::new();
    let mut timing_by_group = std::collections::HashMap::<_, Vec<_>>::new();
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
            EventKind::Tap(note) => taps.push((event.id, note)),
            EventKind::Hold(note) => {
                holds.push((event.id, note));
                if note.end_timing <= note.timing {
                    faults.classes[0].push((event.id, note.timing));
                }
            }
            EventKind::Arc(note) => {
                let spec = &note.spec;
                if spec.end_timing <= spec.timing && spec.start_position == spec.end_position {
                    faults.classes[1].push((event.id, spec.timing));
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
                        faults.classes[6].push((event.id, spec.timing));
                    }
                }
                if spec.end_timing != spec.timing {
                    for tap in note.taps() {
                        let point = spec.coordinates_at(spec.fraction_at(tap.timing));
                        if point.iter().all(|coordinate| !coordinate.is_nan()) {
                            arc_taps.push((
                                tap.id,
                                tap.timing,
                                point.map(|coord| if coord == 0.0 { 0 } else { coord.to_bits() }),
                            ));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    faults.classes[2] = duplicates(
        taps.iter()
            .map(|(id, note)| {
                let lane = match note.lane {
                    GroundLane::Number(number) => (false, u32::from(number)),
                    GroundLane::Position(x) => (true, if x == 0.0 { 0 } else { x.to_bits() }),
                };
                (*id, note.timing, lane)
            })
            .rev(),
    );
    faults.classes[3] = duplicates(arc_taps.into_iter().rev());
    let mut covered_taps = HashSet::new();
    for (_, hold) in &holds {
        for (id, tap) in &taps {
            if hold.lane == tap.lane
                && (hold.timing..=hold.end_timing).contains(&tap.timing)
                && covered_taps.insert(*id)
            {
                faults.classes[4].push((*id, tap.timing));
            }
        }
    }
    let mut covered_holds = HashSet::new();
    for (index, (_, hold)) in holds.iter().enumerate() {
        for (id, later) in &holds[index + 1..] {
            if hold.lane == later.lane
                && (hold.timing..=hold.end_timing).contains(&later.timing)
                && covered_holds.insert(*id)
            {
                faults.classes[5].push((*id, later.timing));
            }
        }
    }
    faults
}

fn duplicates<Key: Eq + std::hash::Hash>(
    entries: impl Iterator<Item = (EventId, ChartTimeMs, Key)>,
) -> Vec<(EventId, ChartTimeMs)> {
    let mut seen = HashSet::new();
    let mut repeated: Vec<_> = entries
        .filter_map(|(id, time, key)| (!seen.insert((time.0, key))).then_some((id, time)))
        .collect();
    repeated.reverse();
    repeated
}

fn approximately(a: f32, b: f32) -> bool {
    (a - b).abs() < (1e-6 * a.abs().max(b.abs())).max(8.0 * f32::from_bits(1))
}

impl Faults {
    fn format(self, offset: ChartTimeMs) -> (String, usize) {
        let mut text = String::from(
            "错误报告\r\n\t时间(原始)为aff中定义的Timing，便于在aff中搜索\r\n\t时间(偏移)为偏移后时间，便于在Arcade的时间框中直接跳转定位\r\n\r\n",
        );
        let mut count = 0;
        for (reason, faults) in REASONS.into_iter().zip(self.classes) {
            if faults.is_empty() {
                continue;
            }
            let _ = write!(text, "{reason}\r\n");
            for (_, time) in faults {
                // The reference formatter concatenates the offset text here.
                let _ = write!(
                    text,
                    "\t谱面时间:{}\t音频时间:{}{}\r\n",
                    time.0, time.0, offset.0
                );
                count += 1;
            }
        }
        (text, count)
    }
}
