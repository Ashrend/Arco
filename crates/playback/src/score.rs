use arcade_chart::{ArcLineType, Chart, ChartTimeMs, EventKind};

use crate::Timeline;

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
    interval: f64,
    first: u32,
    end: u32,
}

impl Run {
    fn time(&self, tick: u32) -> i64 {
        (self.start.0 as f64 + f64::from(tick) * self.interval) as i64
    }

    fn through(&self, timing: i64) -> u32 {
        let mut first = self.first;
        let mut end = self.end;
        while first < end {
            let middle = first + (end - first) / 2;
            if self.time(middle) <= timing {
                first = middle + 1;
            } else {
                end = middle;
            }
        }
        first - self.first
    }
}

impl crate::ScrollMap {
    /// First Hold judgment time, used by the fadingholds timing-group option.
    pub fn first_hold_judge(
        &self,
        start: ChartTimeMs,
        end: ChartTimeMs,
        density: f32,
    ) -> ChartTimeMs {
        let interval = judge_interval(self.bpm_at(start), f64::from(density));
        let duration = end.0.saturating_sub(start.0);
        if judge_count(duration, interval) <= 1 {
            midpoint(start, duration)
        } else {
            ChartTimeMs((start.0 as f64 + interval) as i64)
        }
    }
}

fn judge_interval(bpm: f64, density: f64) -> f64 {
    let bpm = bpm.abs();
    60000. / bpm / if bpm >= 255. { 1. } else { 2. } / density
}

fn judge_count(duration: i64, interval: f64) -> u32 {
    if interval.is_finite() && interval > 0. {
        (duration as f64 / interval).min(f64::from(i32::MAX)) as u32
    } else {
        0
    }
}

fn midpoint(start: ChartTimeMs, duration: i64) -> ChartTimeMs {
    ChartTimeMs((start.0 as f32 + duration as f32 * 0.5) as i64)
}

impl JudgeTimeline {
    pub(crate) fn new(chart: &Chart, timeline: &Timeline) -> Self {
        let mut judge = Self::default();
        let density = f64::from(chart.timing_point_density_factor);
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
                EventKind::Hold(hold) => {
                    judge.add_long(
                        hold.timing,
                        hold.end_timing,
                        scroll.bpm_at(hold.timing),
                        density,
                        1,
                    );
                }
                EventKind::Arc(arc) if arc.spec.line_type != ArcLineType::Designant => {
                    let spec = &arc.spec;
                    if spec.is_sized_tap() {
                        judge.points.push(spec.timing);
                    }
                    judge.points.extend(arc.taps().iter().map(|tap| tap.timing));
                    if spec.line_type != ArcLineType::Normal || spec.timing == spec.end_timing {
                        continue;
                    }
                    let bpm = scroll.bpm_at(spec.timing);
                    if bpm == 0. {
                        judge.points.push(spec.timing);
                        continue;
                    }
                    judge.add_long(
                        spec.timing,
                        spec.end_timing,
                        bpm,
                        density,
                        u32::from(timeline.arc_has_head(event.id)),
                    );
                }
                _ => {}
            }
        }
        judge.points.sort_unstable();
        judge.total += judge.points.len() as u64;
        judge
    }

    fn add_long(
        &mut self,
        start: ChartTimeMs,
        end: ChartTimeMs,
        bpm: f64,
        density: f64,
        first: u32,
    ) {
        let interval = judge_interval(bpm, density);
        let duration = end.0.saturating_sub(start.0);
        let count = judge_count(duration, interval);
        if first >= count {
            self.points.push(midpoint(start, duration));
            return;
        }
        let mut run = Run {
            start,
            interval,
            first,
            end: count,
        };
        run.end = first + run.through(end.0.saturating_sub(1));
        self.total += u64::from(run.end - first);
        self.runs.push(run);
    }

    pub fn at(&self, time: ChartTimeMs) -> Score {
        if self.total == 0 {
            return Score::default();
        }
        let combo = self.points.partition_point(|tick| *tick <= time) as u64
            + self
                .runs
                .iter()
                .map(|run| u64::from(run.through(time.0)))
                .sum::<u64>();
        let points =
            (combo as f64 * (10_000_000. / self.total as f64 + 1.)).round_ties_even() as u64;
        Score { combo, points }
    }
}
