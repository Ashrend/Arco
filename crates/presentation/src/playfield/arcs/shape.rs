use arcade_chart::{ArcSpec, ChartTimeMs};
use arcade_playback::ScrollMap;

use super::world;

pub(super) struct Shape<'a> {
    spec: &'a ArcSpec,
    scroll: &'a ScrollMap,
    now: ChartTimeMs,
    duration: i128,
    step: i128,
}

pub(super) struct Segment {
    pub times: [ChartTimeMs; 2],
    pub points: [[f32; 3]; 2],
    pub heights: [f32; 2],
}

impl Shape<'_> {
    pub fn new<'a>(spec: &'a ArcSpec, scroll: &'a ScrollMap, now: ChartTimeMs) -> Shape<'a> {
        let duration = elapsed(spec.end_timing, spec.timing);
        let rate = if duration < 1000 { 14.0 } else { 7.0 };
        let smoothness = spec.smoothness.unwrap_or(1.0).max(1.0);
        let step = (1000.0 / (rate * smoothness)).max(1.0) as i128;
        Shape {
            spec,
            scroll,
            now,
            duration,
            step,
        }
    }

    pub fn segment(&self, index: i128) -> Segment {
        let start = index * self.step;
        let end = (start + self.step).min(self.duration);
        let times = [start, end]
            .map(|offset| ChartTimeMs((i128::from(self.spec.timing.0) + offset) as i64));
        let coordinates = if self.duration == 0 {
            [self.spec.start_position, self.spec.end_position]
        } else {
            [start, end].map(|offset| {
                self.spec
                    .coordinates_at((offset as f64 / self.duration as f64) as f32)
            })
        };
        let points = std::array::from_fn(|i| {
            world(
                coordinates[i],
                -self.scroll.distance(self.now, times[i]) as f32,
            )
        });
        Segment {
            times,
            points,
            heights: coordinates.map(|point| point[1]),
        }
    }

    pub fn at_judgment(&self) -> Option<(i128, Segment)> {
        let elapsed = elapsed(self.now, self.spec.timing);
        if elapsed <= 0 || elapsed > self.duration {
            return None;
        }
        let index = (elapsed - 1) / self.step;
        Some((index, self.segment(index)))
    }

    pub fn visit_visible(&self, mut visit: impl FnMut(Segment)) {
        if self.duration == 0 {
            visit(self.segment(0));
        } else if self.duration > 0 {
            // Search the visible time ranges in the scroll map, then snap to the Arc's
            // authored segment boundaries. Crossing a Timing point doesn't retessellate it.
            let mut next = 0;
            let last = (self.duration - 1) / self.step;
            self.scroll
                .for_each_segment(self.spec.timing, self.spec.end_timing, |from, to| {
                    let z = [from, to].map(|time| -self.scroll.distance(self.now, time));
                    let Some([entry, exit]) = clip_depth(z) else {
                        return;
                    };
                    let start = elapsed(from, self.spec.timing);
                    let length = elapsed(to, from) as f64;
                    let first = ((start + (entry * length).floor() as i128) / self.step).max(next);
                    let end = ((start + (exit * length).ceil() as i128) / self.step).min(last);
                    if first > end {
                        return;
                    }
                    // Bound per-frame work for malformed or extremely dense AFF spans.
                    // The stride uses whole segments, so scrubbing does not shift normal meshes.
                    let stride = ((end - first) / 1024 + 1) as usize;
                    for index in (first..=end).step_by(stride) {
                        let mut segment = self.segment(index);
                        if stride > 1 {
                            let last = self.segment((index + stride as i128 - 1).min(end));
                            segment.times[1] = last.times[1];
                            segment.points[1] = last.points[1];
                            segment.heights[1] = last.heights[1];
                        }
                        visit(segment);
                    }
                    next = end + 1;
                });
        }
    }
}

impl Segment {
    pub fn at(&self, fraction: f32) -> [f32; 3] {
        let [from, to] = self.points;
        std::array::from_fn(|axis| from[axis] + (to[axis] - from[axis]) * fraction)
    }

    pub fn depth_range(&self) -> Option<[f32; 2]> {
        clip_depth(self.points.map(|point| f64::from(point[2])))
            .map(|range| range.map(|value| value as f32))
    }

    pub fn judgment_fraction(&self, time: ChartTimeMs) -> f32 {
        let [from, to] = self.points.map(|point| point[2]);
        if from == to {
            elapsed(time, self.times[0]) as f32 / elapsed(self.times[1], self.times[0]) as f32
        } else {
            -from / (to - from)
        }
    }
}

fn clip_depth([from, to]: [f64; 2]) -> Option<[f64; 2]> {
    if !from.is_finite() || !to.is_finite() {
        return None;
    }
    if from == to {
        return (-100.0..=100.0).contains(&from).then_some([0.0, 1.0]);
    }
    let first = (-100.0 - from) / (to - from);
    let last = (100.0 - from) / (to - from);
    let range = [first.min(last).max(0.0), first.max(last).min(1.0)];
    (range[0] <= range[1]).then_some(range)
}

fn elapsed(later: ChartTimeMs, earlier: ChartTimeMs) -> i128 {
    i128::from(later.0) - i128::from(earlier.0)
}
