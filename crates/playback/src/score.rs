use arcade_chart::{ArcLineType, Chart, ChartTimeMs, EventKind};

use crate::{Timeline, arc_relationships::JudgeLinks};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Score {
    pub points: u64,
    pub combo: u64,
}

/// Official judgment tier from Arcaea 7.0.260c (`FUN_00a48a60`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JudgmentKind {
    ShinyPure,
    Pure,
    Far,
    Lost,
}

/// Classifies timing error in milliseconds against official windows (<26 / <51 / <=100 / <121).
pub fn judge_window(diff_ms: i64) -> Option<JudgmentKind> {
    let abs = diff_ms.unsigned_abs();
    if abs < 26 {
        Some(JudgmentKind::ShinyPure)
    } else if abs < 51 {
        Some(JudgmentKind::Pure)
    } else if abs <= 100 {
        Some(JudgmentKind::Far)
    } else if abs < 121 {
        Some(JudgmentKind::Lost)
    } else {
        None
    }
}

/// Official score formula (`FUN_00fa8df8`): `min(floor((pure*10 + far*5) * 1e6 / total), cap) + shiny`.
pub fn calc_official_score(pure: u64, far: u64, total_notes: u64, shiny_pure: u64) -> u64 {
    if total_notes == 0 {
        return 0;
    }
    let scaled = ((pure * 10 + far * 5) as f64 * 1_000_000.0 / total_notes as f64).floor() as u64;
    scaled.min(10_000_000).saturating_add(shiny_pure)
}

/// Official HP loss per missed note (`FUN_008b174c`), including the 30 HP soft floor and long-note halving.
pub fn hp_damage(
    rule_id: u32,
    is_long_note: bool,
    current_hp: f32,
    flag_b8: bool,
    flag_b9: bool,
    rule6_x: f32,
) -> f32 {
    let uses_soft_floor = matches!(rule_id, 2 | 7 | 9) || (rule_id == 10 && flag_b9);
    let mut base = match rule_id {
        1 => 0.6,
        2 | 9 => {
            if current_hp <= 30.0 {
                2.5
            } else {
                4.5
            }
        }
        5 => {
            if flag_b8 {
                4.5
            } else {
                0.6
            }
        }
        6 => 9.0 - 6.5 * rule6_x,
        7 => {
            if current_hp <= 30.0 {
                2.5
            } else {
                5.0
            }
        }
        8 => 10.0,
        10 if flag_b9 => 4.5,
        11..=14 => 4.5,
        _ => 1.0,
    };
    if is_long_note && rule_id != 7 {
        base *= 0.5;
    }
    if rule_id == 7 {
        base *= 2.0;
    }
    if uses_soft_floor && current_hp > 30.0 && current_hp - base < 30.0 {
        let above = current_hp - 30.0;
        let below = (base - above) * 0.5;
        above + below
    } else {
        base
    }
}

impl Score {
    /// Recollection Rate (0..=100) for AUTO preview, following Arcaea's Normal gauge curve.
    pub fn recollection_rate(self, total_notes: u64) -> f32 {
        if total_notes == 0 || self.combo == 0 {
            return 0.0;
        }
        let total = total_notes as f64;
        let gain_per_note = if total < 400.0 {
            80.0 / total + 0.2
        } else if total < 600.0 {
            32.0 / total + 0.2
        } else {
            96.0 / total + 0.08
        };
        (self.combo as f64 * gain_per_note).clamp(0.0, 100.0) as f32
    }
}

#[derive(Default)]
pub(crate) struct JudgeTimeline {
    points: Vec<ChartTimeMs>,
    runs: Vec<Run>,
    prefix_max_end: Vec<ChartTimeMs>,
    completed: Vec<(ChartTimeMs, u64)>,
    total: u64,
}

struct Run {
    start: ChartTimeMs,
    end: ChartTimeMs,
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

    /// Whether a Hold or Arc has at least one judgment point strictly after `previous`
    /// and at or before `now` (matching Affdata `ArcLongNote.HasJudgementBetween`).
    pub fn long_note_judged_between(
        &self,
        start: ChartTimeMs,
        end: ChartTimeMs,
        previous: ChartTimeMs,
        now: ChartTimeMs,
        density: f32,
    ) -> bool {
        if now <= previous {
            return false;
        }
        let Some(note) = LongNote::new(start, end, self.bpm_at(start), density) else {
            return false;
        };
        let count = note.count();
        if count == 1 {
            let tick = at_offset(start, note.first_offset());
            return tick > previous && tick <= now;
        }
        let run = Run {
            start,
            end,
            bpm: note.bpm,
            count,
            shift_last: false,
        };
        run.through(now) > run.through(previous)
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
        judge.index_runs();
        judge.points.sort_unstable();
        judge.total = judge.total.saturating_add(judge.points.len() as u64);
        judge
    }

    fn index_runs(&mut self) {
        self.runs.sort_unstable_by_key(|run| run.start);
        let mut max_end = ChartTimeMs(i64::MIN);
        for run in &self.runs {
            max_end = max_end.max(run.end);
            self.prefix_max_end.push(max_end);
            self.completed.push((run.end, run.count));
        }
        self.completed.sort_unstable_by_key(|&(end, _)| end);
        let mut completed = 0_u64;
        for (_, count) in &mut self.completed {
            completed = completed.saturating_add(*count);
            *count = completed;
        }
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
                end,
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
        let completed = self.completed.partition_point(|&(end, _)| end <= time);
        let count = completed
            .checked_sub(1)
            .map_or(0, |index| self.completed[index].1);
        let mut combo =
            count.saturating_add(self.points.partition_point(|tick| *tick <= time) as u64);
        let after = self.runs.partition_point(|run| run.start <= time);
        let first = self.prefix_max_end[..after].partition_point(|&end| end <= time);
        for run in &self.runs[first..after] {
            if run.end > time {
                combo = combo.saturating_add(run.through(time));
            }
        }
        let points = calc_official_score(combo, 0, self.total, combo);
        Score { combo, points }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_prefix_and_active_runs_match_linear_scoring_after_seeks() {
        let mut judge = JudgeTimeline::default();
        for (start, end, bpm, connected) in [
            (700, 1700, 120.0, true),
            (-400, 2000, 170.0, false),
            (50, 350, 240.0, false),
            (100, 1700, 150.0, true),
        ] {
            judge.add_long(
                ChartTimeMs(start),
                ChartTimeMs(end),
                bpm,
                1.0,
                JudgeLinks {
                    incoming: connected,
                    outgoing: connected,
                },
            );
        }
        judge.index_runs();
        judge.points.sort_unstable();
        judge.total += judge.points.len() as u64;
        for millis in (-500..=2100).rev() {
            let time = ChartTimeMs(millis);
            let combo = judge.points.iter().filter(|&&tick| tick <= time).count() as u64
                + judge.runs.iter().map(|run| run.through(time)).sum::<u64>();
            assert_eq!(
                judge.at(time),
                Score {
                    combo,
                    points: calc_official_score(combo, 0, judge.total, combo),
                },
                "time {millis}"
            );
        }
    }
}
