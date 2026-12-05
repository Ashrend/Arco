use arcade_chart::{ArcLineType, Chart, ChartTimeMs, EventKind};

use crate::{Timeline, arc_relationships::JudgeLinks};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Score {
    pub points: u64,
    pub combo: u64,
}

#[derive(Default)]
pub(crate) struct JudgeTimeline {
    points: Vec<ChartTimeMs>,
    runs: Vec<Run>,
    total: u64,
}

struct Run {
    start: ChartTimeMs,
    bpm: f64,
    count: u64,
    shift_last: bool,
}

impl Run {
    fn through(&self, time: ChartTimeMs) -> u64 {
        let elapsed = (i128::from(time.0) - i128::from(self.start.0)) as f64;
        let mut low = 0;
        let mut high = self.count;
        while low < high {
            let middle = low + (high - low) / 2;
            let index = middle - u64::from(self.shift_last && middle == self.count - 1);
            let offset = (index as f64 + 0.5) * 30_000.0 / self.bpm;
            if offset <= elapsed {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low
    }
}

struct LongNote {
    bpm: f64,
    beats: f64,
    duration: f64,
}

impl LongNote {
    fn new(start: ChartTimeMs, end: ChartTimeMs, bpm: f64, density: f32) -> Option<Self> {
        if end <= start {
            return None;
        }
        let absolute_bpm = bpm.abs();
        let real_bpm = if absolute_bpm >= 256.0 {
            absolute_bpm / 2.0
        } else {
            absolute_bpm
        };
        let bpm = real_bpm * f64::from(density.max(0.0));
        let bpm = if bpm.is_finite() { bpm } else { 0.0 };
        let duration = (i128::from(end.0) - i128::from(start.0)) as f64;
        Some(Self {
            bpm,
            beats: duration * bpm / 60_000.0,
            duration,
        })
    }

    fn count(&self) -> u64 {
        ((self.beats * 2.0).floor() as u64).saturating_sub(1).max(1)
    }

    fn first_offset(&self) -> f64 {
        if self.beats < 0.5 {
            0.0
        } else {
            (self.beats.min(1.0) - 0.5) * 30_000.0 / self.bpm
        }
    }

    fn shift_last(&self) -> bool {
        self.beats >= 1.0 && self.duration - (self.beats * 2.0).floor() * 30_000.0 / self.bpm <= 1.0
    }
}

fn at_offset(start: ChartTimeMs, offset: f64) -> ChartTimeMs {
    // AUTO samples whole milliseconds. A fractional point becomes due at the next sample.
    let timing = i128::from(start.0) + offset.ceil() as i128;
    ChartTimeMs(i64::try_from(timing).unwrap_or(i64::MAX))
}

impl crate::ScrollMap {
    /// First Hold judgment time, used by the fadingholds timing-group option.
    pub fn first_hold_judge(
        &self,
        start: ChartTimeMs,
        end: ChartTimeMs,
        density: f32,
    ) -> ChartTimeMs {
        LongNote::new(start, end, self.bpm_at(start), density)
            .map_or(start, |note| at_offset(start, note.first_offset()))
    }
}

impl JudgeTimeline {
    pub(crate) fn new(chart: &Chart, timeline: &Timeline) -> Self {
        let mut judge = Self::default();
        let density = chart.timing_point_density_factor;
        for (location, event) in chart.entries() {
            if location
                .group
                .and_then(|id| chart.timing_group(id))
                .is_some_and(|group| group.attributes.no_input())
            {
                continue;
            }
            let scroll = timeline.scroll(location.group);
            match &event.kind {
                EventKind::Tap(tap) => judge.points.push(tap.timing),
                EventKind::Flick(flick) => judge.points.push(flick.timing),
                EventKind::Hold(hold) => judge.add_long(
                    hold.timing,
                    hold.end_timing,
                    scroll.bpm_at(hold.timing),
                    density,
                    JudgeLinks::default(),
                ),
                EventKind::Arc(arc) if arc.spec.line_type != ArcLineType::Designant => {
                    let spec = &arc.spec;
                    judge.points.extend(arc.taps().iter().map(|tap| tap.timing));
                    if spec.line_type != ArcLineType::Normal || !arc.taps().is_empty() {
                        continue;
                    }
                    if spec.is_sized_tap() {
                        judge.points.push(spec.timing);
                    } else {
                        judge.add_long(
                            spec.timing,
                            spec.end_timing,
                            scroll.bpm_at(spec.timing),
                            density,
                            timeline.arc_relationships.judge_links(event.id),
                        );
                    }
                }
                _ => {}
            }
        }
        judge.points.sort_unstable();
        judge.total = judge.total.saturating_add(judge.points.len() as u64);
        judge
    }

    fn add_long(
        &mut self,
        start: ChartTimeMs,
        end: ChartTimeMs,
        bpm: f64,
        density: f32,
        links: JudgeLinks,
    ) {
        let Some(note) = LongNote::new(start, end, bpm, density) else {
            return;
        };
        let count = note.count();
        let extra = links.incoming && note.beats >= 1.0;
        let shift_last = links.outgoing && note.shift_last();
        if extra {
            self.points.push(start);
        }
        if count == 1 {
            let offset = if links.incoming && (!extra || shift_last) {
                0.0
            } else {
                note.first_offset()
            };
            self.points.push(at_offset(start, offset));
        } else {
            self.runs.push(Run {
                start,
                bpm: note.bpm,
                count,
                shift_last,
            });
            self.total = self.total.saturating_add(count);
        }
    }

    pub fn total(&self) -> u64 {
        self.total
    }

    pub fn at(&self, time: ChartTimeMs) -> Score {
        if self.total == 0 {
            return Score::default();
        }
        let combo = self.runs.iter().fold(
            self.points.partition_point(|tick| *tick <= time) as u64,
            |combo, run| combo.saturating_add(run.through(time)),
        );
        let points =
            (combo as f64 * (10_000_000. / self.total as f64 + 1.0)).round_ties_even() as u64;
        Score { combo, points }
    }
}
