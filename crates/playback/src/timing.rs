use arco_chart::{ChartTimeMs, Event, EventKind};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeatLine {
    pub time: ChartTimeMs,
    pub distance: f32,
    pub importance: u8,
}

#[derive(Clone, Copy)]
pub enum Step {
    Subdivision(f32),
    Beat,
    Measure,
}

pub struct ScrollMap {
    points: Vec<Point>,
}

#[derive(Clone, Copy)]
struct Point {
    time: ChartTimeMs,
    bpm: f64,
    beats_per_line: f64,
    offset: f64,
    rate: f64,
}

impl ScrollMap {
    pub(crate) fn new(events: &[Event], scale: f64) -> Self {
        let mut points: Vec<Point> = events
            .iter()
            .filter_map(|event| match &event.kind {
                EventKind::Timing(timing) if timing.bpm.is_finite() => {
                    let bpm = f64::from(timing.bpm);
                    Some(Point {
                        time: timing.timing,
                        bpm,
                        beats_per_line: f64::from(timing.beats_per_line),
                        offset: 0.0,
                        rate: bpm * scale,
                    })
                }
                _ => None,
            })
            .collect();
        points.sort_by_key(|point| point.time);
        let mut previous = None::<Point>;
        for point in &mut points {
            if let Some(previous) = previous {
                point.offset = previous.offset + delta(point.time, previous.time) * previous.rate;
            }
            previous = Some(*point);
        }
        Self { points }
    }

    pub(crate) fn scale_velocity(&mut self, factor: f64) {
        for point in &mut self.points {
            point.offset *= factor;
            point.rate *= factor;
        }
    }

    /// Signed world units from the judgment plane. Future positive-BPM notes have positive distance.
    pub fn distance(&self, from: ChartTimeMs, to: ChartTimeMs) -> f64 {
        self.offset(to) - self.offset(from)
    }

    /// Integrated scroll offset in world units at a chart time.
    pub fn offset_at(&self, time: ChartTimeMs) -> f64 {
        self.offset(time)
    }

    pub(crate) fn is_forward_only(&self) -> bool {
        self.points.iter().all(|point| point.rate >= 0.0)
    }

    /// Integrated offset and velocity (world units per second) at a chart time.
    pub fn offset_and_velocity_at(&self, time: ChartTimeMs) -> (f64, f64) {
        self.points
            .get(self.index_at(time).unwrap_or_default())
            .map_or((0.0, 0.0), |point| {
                (
                    point.offset + delta(time, point.time) * point.rate,
                    point.rate * 1000.0,
                )
            })
    }

    /// Scroll velocity in world units per second at `time`.
    pub fn velocity_at(&self, time: ChartTimeMs) -> f64 {
        let index = self.index_at(time).unwrap_or_default();
        self.points
            .get(index)
            .map_or(0.0, |point| point.rate * 1000.0)
    }

    /// Track texture phase at the current BPM. The reference's TrackBase::update
    /// advances texel offset by `2.0 * dt * trackSpeed` (with `trackSpeed = 6 * units_per_second`)
    /// modulo the 256 px track texture height, even when chart playback is slowed.
    pub fn advance_track_phase(&self, phase: f32, now: ChartTimeMs, elapsed_seconds: f64) -> f32 {
        let index = self.index_at(now).unwrap_or_default();
        let units_per_second = self
            .points
            .get(index)
            .map_or(0.0, |point| point.rate * 1000.0);
        (f64::from(phase) + units_per_second * elapsed_seconds * (12.0 / 256.0)).rem_euclid(1.0)
            as f32
    }

    /// Last chart instant at which a zero-length Void or noinput Arc may remain visible.
    /// A stationary or reversed ending can keep the Arc alive indefinitely.
    pub fn zero_length_arc_end(&self, start: ChartTimeMs) -> Option<ChartTimeMs> {
        // A zero-length trace remains visible until its disappearance time.
        let Some(first) = self.points.first() else {
            return Some(start);
        };
        let direction = if first.bpm == 0.0 {
            self.distance(ChartTimeMs(0), start)
        } else {
            first.bpm
        };
        let direction = if direction < 0.0 { -1.0 } else { 1.0 };
        let first_change = self.points.partition_point(|point| point.time <= start);
        let mut time = start;
        let mut rate = self.points[first_change.saturating_sub(1)].rate * direction;
        let mut distance: f64 = 0.0;
        for next in &self.points[first_change..] {
            let duration = delta(next.time, time);
            if distance < 0.0 {
                return Some(time);
            }
            let crossing = (distance / rate).ceil();
            if rate > 0.0 && crossing < duration {
                return Some(ChartTimeMs(time.0.saturating_add(crossing as i64)));
            }
            distance -= duration * rate;
            time = next.time;
            rate = next.rate * direction;
        }
        if distance < 0.0 {
            return Some(time);
        }
        (rate > 0.0).then(|| ChartTimeMs(time.0.saturating_add((distance / rate).ceil() as i64)))
    }

    pub fn bpm_at(&self, time: ChartTimeMs) -> f64 {
        let index = self
            .points
            .partition_point(|point| point.time <= time)
            .saturating_sub(1);
        self.points.get(index).map_or(0., |point| point.bpm)
    }

    /// Visits the time spans with a linear scroll rate between the two times.
    pub fn for_each_segment(
        &self,
        start: ChartTimeMs,
        end: ChartTimeMs,
        mut visit: impl FnMut(ChartTimeMs, ChartTimeMs),
    ) {
        let first_change = self.points.partition_point(|point| point.time <= start);
        let mut from = start;
        for point in &self.points[first_change..] {
            if point.time >= end {
                break;
            }
            if point.time > from {
                visit(from, point.time);
                from = point.time;
            }
        }
        if end > from {
            visit(from, end);
        }
    }

    /// First future crossing in chart order, matching the editor's forward ground ray.
    pub fn time_at_distance(
        &self,
        from: ChartTimeMs,
        end: ChartTimeMs,
        distance: f64,
    ) -> ChartTimeMs {
        if self.points.is_empty() {
            return ChartTimeMs(0);
        }
        if distance <= 0.0 || from >= end {
            return from;
        }
        let mut remaining = distance;
        let mut start = from;
        let first_index = self.index_at(from).unwrap_or_default();
        for (i, point) in self.points.iter().enumerate().skip(first_index) {
            let stop = self
                .points
                .get(i + 1)
                .map_or(end, |point| point.time.min(end));
            if let Some(time) = time_in_segment(start, stop, point.rate, &mut remaining) {
                return time;
            }
            start = stop;
            if start >= end {
                return end;
            }
        }
        end
    }

    pub fn adjacent_grid_time(
        &self,
        time: ChartTimeMs,
        end: ChartTimeMs,
        step: Step,
        forward: bool,
    ) -> Option<ChartTimeMs> {
        let first = *self.points.first()?;
        let before =
            || Self::grid_candidate(first, ChartTimeMs(0), first.time, time, step, forward);
        let candidate = |i: usize| {
            let point = self.points[i];
            let stop = self.points.get(i + 1).map_or(end, |next| next.time);
            Self::grid_candidate(point, point.time, stop, time, step, forward)
        };
        let index = self.index_at(time);
        // Candidates are constrained to disjoint, ordered half-open segments.
        // Once a segment yields a tick, every unvisited segment is farther away.
        if forward {
            index
                .is_none()
                .then(before)
                .flatten()
                .or_else(|| (index.unwrap_or_default()..self.points.len()).find_map(candidate))
        } else {
            index
                .and_then(|i| (0..=i).rev().find_map(candidate))
                .or_else(before)
        }
    }

    fn grid_candidate(
        point: Point,
        start: ChartTimeMs,
        stop: ChartTimeMs,
        time: ChartTimeMs,
        step: Step,
        forward: bool,
    ) -> Option<ChartTimeMs> {
        if start >= stop {
            return None;
        }
        let beat = 60_000.0 / point.bpm.abs();
        let period = match step {
            Step::Subdivision(density) => beat / f64::from(density.max(f32::MIN_POSITIVE)),
            Step::Beat => beat,
            Step::Measure => beat * point.beats_per_line,
        };
        let period = if !period.is_finite() || period < 1.0 {
            delta(stop, start)
        } else {
            period
        };
        let limit = if forward {
            delta(time, point.time) + 0.500_001
        } else {
            delta(time, point.time) - 0.500_001
        };
        let index = if forward {
            (limit.max(delta(start, point.time)) / period).ceil()
        } else {
            (limit.min(delta(stop, point.time) - 1.0) / period).floor()
        };
        let tick = ChartTimeMs((point.time.0 as f64 + index * period).round_ties_even() as i64);
        (start <= tick && tick < stop && if forward { tick > time } else { tick < time })
            .then_some(tick)
    }

    /// The editing grid evaluates each tick with the reference editor's Single arithmetic.
    /// Returns the nearest tick (earlier on a tie) and the first tick strictly after the query.
    pub fn edit_grid_times(
        &self,
        time: ChartTimeMs,
        end: ChartTimeMs,
        density: f32,
    ) -> (Option<ChartTimeMs>, Option<ChartTimeMs>) {
        // AFF's Int32 domain has at most this many ticks at the minimum 1 ms spacing.
        const TICK_LIMIT: i64 = u32::MAX as i64 + 2;
        let Some(first) = self.points.first() else {
            return (None, None);
        };
        let mut before = None;
        let mut after = None;
        let mut visit = |point: Point, stop: ChartTimeMs, backwards| {
            let span = if backwards {
                point.time.0 as f32
            } else {
                delta(stop, point.time) as f32
            };
            let period = edit_grid_period(point.bpm as f32, span, density);
            let value = |index| point.time.0 as f32 + index as f32 * period;
            let (start, end) = if backwards {
                (first_at(-TICK_LIMIT, 0, |index| value(index) >= 0.0), 0)
            } else {
                (
                    0,
                    first_at(0, TICK_LIMIT, |index| value(index) + 1.0 >= stop.0 as f32),
                )
            };
            let tick = |index| ChartTimeMs(i64::from(value(index).round_ties_even() as i32));
            let first_later = first_at(start, end, |index| tick(index) > time);
            if first_later > start {
                before = before.into_iter().chain([tick(first_later - 1)]).max();
            }
            if first_later < end {
                after = after.into_iter().chain([tick(first_later)]).min();
            }
        };
        if first.time.0 > 0 {
            visit(*first, first.time, true);
        }
        for (index, point) in self.points.iter().enumerate() {
            let stop = self.points.get(index + 1).map_or(end, |next| next.time);
            if stop > point.time {
                visit(*point, stop, false);
            }
        }
        let nearest = before
            .into_iter()
            .chain(after)
            .min_by_key(|candidate| candidate.0.abs_diff(time.0));
        (nearest, after)
    }

    /// Adds editor beat lines in visible world space. Density is subdivisions per beat.
    pub fn beat_lines(
        &self,
        now: ChartTimeMs,
        end: ChartTimeMs,
        density: f32,
        lines: &mut Vec<BeatLine>,
    ) {
        let Some(first) = self.points.first() else {
            return;
        };
        if density <= 0. || !density.is_finite() {
            return;
        }
        let origin = self.offset(now);
        if first.time.0 > 0 {
            let period = interval(first.bpm, density, first.time.0 as f64);
            let start = ChartTimeMs(0);
            add_grid(
                *first, start, first.time, -1, period, origin, density, lines,
            );
        }
        for (index, point) in self.points.iter().enumerate() {
            let stop = self.points.get(index + 1).map_or(end, |next| next.time);
            if point.time >= stop {
                continue;
            }
            let span = delta(stop, point.time);
            add_grid(
                *point,
                point.time,
                stop,
                0,
                interval(point.bpm, density, span),
                origin,
                density,
                lines,
            );
        }
        lines.sort_by_key(|line| line.time);
        lines.dedup_by(|right, left| {
            if right.time == left.time {
                left.importance = left.importance.min(right.importance);
                true
            } else {
                false
            }
        });
    }

    /// Gameplay measure lines use root Timing points and persist with the editor grid off.
    pub fn track_beat_lines(
        &self,
        now: ChartTimeMs,
        begin: ChartTimeMs,
        length: ChartTimeMs,
        distances: &mut Vec<f32>,
    ) {
        let Some(first) = self.points.first() else {
            return;
        };
        // Anchor the count-in at 0 and truncate each
        // floating-point line time to a millisecond before scrolling it.
        let mut add = |time| {
            let distance = self.distance(now, time);
            if (-100.0..=100.0).contains(&distance) {
                distances.push(distance as f32);
            }
        };
        if begin.0 < 0
            && let Some(period) = first.measure_period()
        {
            self.for_each_segment(begin, ChartTimeMs(0), |start, stop| {
                let rate = self.distance(start, stop) / delta(stop, start);
                visit_track_lines(
                    ChartTimeMs(0),
                    period,
                    [start, stop],
                    self.distance(now, start),
                    rate,
                    &mut add,
                );
            });
        }
        for (index, point) in self.points.iter().enumerate() {
            if point.beats_per_line <= 0.0 {
                if index == 0 && point.time == ChartTimeMs(0) {
                    add(point.time);
                }
                continue;
            }
            if point.bpm == 0.0 {
                add(point.time);
                continue;
            }
            let Some(period) = point.measure_period() else {
                continue;
            };
            let stop = self.points.get(index + 1).map_or(length, |next| next.time);
            visit_track_lines(
                point.time,
                period,
                [point.time, stop],
                self.distance(now, point.time),
                point.rate,
                &mut add,
            );
        }
    }

    fn index_at(&self, time: ChartTimeMs) -> Option<usize> {
        self.points
            .partition_point(|point| point.time <= time)
            .checked_sub(1)
    }

    fn offset(&self, time: ChartTimeMs) -> f64 {
        self.points
            .get(self.index_at(time).unwrap_or_default())
            .map_or(0.0, |point| {
                point.offset + delta(time, point.time) * point.rate
            })
    }
}

impl Point {
    fn measure_period(self) -> Option<f32> {
        let period = 60_000.0 / (self.bpm.abs() as f32) * self.beats_per_line as f32;
        (period.is_finite() && period > 0.0).then_some(period)
    }
}

fn visit_track_lines(
    anchor: ChartTimeMs,
    period: f32,
    [start, stop]: [ChartTimeMs; 2],
    distance_at_start: f64,
    rate: f64,
    add: &mut impl FnMut(ChartTimeMs),
) {
    let (low, high) = if rate != 0.0 {
        let first = (-100.0 - distance_at_start) / rate;
        let last = (100.0 - distance_at_start) / rate;
        // Include the neighboring millisecond because the reference casts f32 time to int.
        (first.min(last) - 1.0, first.max(last) + 1.0)
    } else if (-100.0..=100.0).contains(&distance_at_start) {
        (0.0, 0.0)
    } else {
        return;
    };
    let start_offset = delta(start, anchor);
    let period64 = f64::from(period);
    let first = ((start_offset + low.max(0.0)) / period64).ceil() as i64;
    let last = ((start_offset + high.min(delta(stop, start))) / period64).floor() as i64;
    let stride = (last.saturating_sub(first) / 2048 + 1).max(1) as usize;
    let mut previous = None;
    for index in (first..=last).step_by(stride) {
        let sample = anchor.0 as f32 + index as f32 * period;
        let time = ChartTimeMs(sample as i64);
        if sample >= start.0 as f32 && sample < stop.0 as f32 && previous != Some(time) {
            add(time);
            previous = Some(time);
        }
    }
}

fn edit_grid_period(bpm: f32, span: f32, density: f32) -> f32 {
    let period = if bpm == 0.0 {
        span
    } else {
        60_000.0 / bpm.abs() / density.max(f32::MIN_POSITIVE)
    };
    if !period.is_finite() || period < 1.0 {
        span.max(1.0)
    } else {
        period
    }
}

fn first_at(mut low: i64, mut high: i64, matches: impl Fn(i64) -> bool) -> i64 {
    while low < high {
        let middle = low + (high - low) / 2;
        if matches(middle) {
            high = middle;
        } else {
            low = middle + 1;
        }
    }
    low
}

fn time_in_segment(
    start: ChartTimeMs,
    stop: ChartTimeMs,
    rate: f64,
    distance: &mut f64,
) -> Option<ChartTimeMs> {
    let length = delta(stop, start) * rate;
    if length < *distance {
        *distance -= length;
        return None;
    }
    if length == 0.0 {
        return Some(start);
    }
    Some(ChartTimeMs(
        (start.0 as f64 + *distance / rate).round_ties_even() as i64,
    ))
}

fn interval(bpm: f64, density: f32, span: f64) -> f64 {
    let regular = 60_000.0 / bpm.abs() / f64::from(density);
    if !regular.is_finite() || regular < 1.0 {
        span.max(1.0)
    } else {
        regular
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "timing segment bounds and current viewport are independent"
)]
fn add_grid(
    point: Point,
    start: ChartTimeMs,
    stop: ChartTimeMs,
    last: i64,
    period: f64,
    origin: f64,
    density: f32,
    lines: &mut Vec<BeatLine>,
) {
    let base = point.offset - origin;
    let window = if point.rate == 0.0 {
        if !(-8.0..=100.0).contains(&base) {
            return;
        }
        [0.0, 0.0]
    } else {
        let near = (-8.0 - base) / point.rate;
        let far = (100.0 - base) / point.rate;
        [near.min(far), near.max(far)]
    };
    let low = delta(start, point.time).max(window[0]);
    let high = (delta(stop, point.time) - 1.0).min(window[1]);
    let first_index = (low / period).ceil() as i64;
    let mut last_index = (high / period).floor() as i64;
    if last < 0 {
        last_index = last_index.min(last);
    }
    // Limit display density when a valid but extreme base BPM packs multiple subdivisions per pixel.
    let stride = ((last_index.saturating_sub(first_index) as f64) / 2048.0)
        .ceil()
        .max(1.0) as usize;
    for index in (first_index..=last_index).step_by(stride) {
        let offset = index as f64 * period;
        if offset >= delta(stop, point.time) - 1.0 {
            continue;
        }
        let time = ChartTimeMs((point.time.0 as f64 + offset).round_ties_even() as i64);
        lines.push(BeatLine {
            time,
            distance: (base + delta(time, point.time) * point.rate) as f32,
            importance: importance(index, density),
        });
    }
}

fn importance(index: i64, density: f32) -> u8 {
    [1, 2, 4, 6, 8]
        .into_iter()
        .position(|factor| (index as f32) % (density / factor as f32) == 0.)
        .unwrap_or(5) as u8
}

fn delta(later: ChartTimeMs, earlier: ChartTimeMs) -> f64 {
    (i128::from(later.0) - i128::from(earlier.0)) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjacent_grid_matches_the_full_scan_across_timing_boundaries() {
        for first_time in [-500, 513] {
            let points = (0..14_765)
                .map(|i| {
                    let bpm = [123.5, -240., 0., 4_000_000., -0.001, 90.][i % 6];
                    Point {
                        time: ChartTimeMs(first_time + (i / 2) as i64 * 137),
                        bpm,
                        beats_per_line: [4., 3.5, 0., -1., 0.5][i % 5],
                        offset: 0.,
                        rate: bpm,
                    }
                })
                .collect();
            let map = ScrollMap { points };
            let first = map.points[0];
            let last = map.points.last().unwrap().time.0;
            let query_times = [
                -1000,
                -1,
                0,
                1,
                first_time - 1,
                first_time,
                first_time + 1,
                last,
                last + 99,
            ]
            .into_iter()
            .chain(map.points.iter().step_by(101).flat_map(|point| {
                [
                    point.time.0 - 1,
                    point.time.0,
                    point.time.0 + 1,
                    point.time.0 + 67,
                ]
            }));
            for time in query_times.map(ChartTimeMs) {
                let end = ChartTimeMs(last + 100);
                for step in [Step::Beat, Step::Measure, Step::Subdivision(3.5)] {
                    for forward in [true, false] {
                        let all = map
                            .points
                            .iter()
                            .enumerate()
                            .filter_map(|(i, &point)| {
                                let stop = map.points.get(i + 1).map_or(end, |next| next.time);
                                ScrollMap::grid_candidate(
                                    point, point.time, stop, time, step, forward,
                                )
                            })
                            .chain(ScrollMap::grid_candidate(
                                first,
                                ChartTimeMs(0),
                                first.time,
                                time,
                                step,
                                forward,
                            ));
                        let expected = if forward { all.min() } else { all.max() };
                        assert_eq!(
                            map.adjacent_grid_time(time, end, step, forward),
                            expected,
                            "query {time:?}, forward={forward}",
                        );
                    }
                }
            }
        }
    }
}
