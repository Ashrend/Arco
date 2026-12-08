use arcade_chart::{ArcSpec, ChartTimeMs};
use arcade_playback::{ArcScroll, NativeArcSampling, ScrollMap};

use super::world;

pub(super) struct Shape<'a> {
    spec: &'a ArcSpec,
    scroll: &'a ScrollMap,
    now: ChartTimeMs,
    duration: i128,
    count: i128,
    native_step: Option<f64>,
    native_points: &'a [[f32; 2]],
    now_offset: f64,
    start_distance: f64,
    start_velocity: f64,
}

pub(super) struct Segment {
    pub index: i128,
    pub times: [ChartTimeMs; 2],
    pub points: [[f32; 3]; 2],
    pub heights: [f32; 2],
}

impl<'shape> Shape<'shape> {
    pub fn new<'a>(
        spec: &'a ArcSpec,
        scroll: &'a ScrollMap,
        now: ChartTimeMs,
        now_offset: f64,
    ) -> Shape<'a> {
        let duration = elapsed(spec.end_timing, spec.timing);
        // FUN_0131efdc: 15 segments per second, dropping to 7 once the arc runs longer
        // than 999 ms. Runtime measured 667 ms -> 10 segments, 666 ms -> 10, 334 ms -> 5
        // and 333 ms -> 5, which is round(duration * rate / 1000) rather than a fixed
        // step with a dropped tail. A fixed step over-counts by one at 999 ms and at
        // every duration that is an exact multiple of the step.
        let rate = if duration > 999 { 7.0 } else { 15.0 };
        let smoothness = f64::from(spec.smoothness.unwrap_or(1.0).max(1.0));
        let count = ((duration as f64) * rate / 1000.0 * smoothness)
            .round()
            .max(1.0) as i128;
        Shape {
            spec,
            scroll,
            now,
            duration,
            count,
            native_step: None,
            native_points: &[],
            now_offset,
            start_distance: 0.0,
            start_velocity: 0.0,
        }
    }

    /// Affdata Core `ArcSampling.FillProgress`: fixed 14/7 Hz boundaries and a
    /// final partial segment; straight traces remain a single segment.
    pub fn native<'a>(
        spec: &'a ArcSpec,
        scroll: &'a ScrollMap,
        now: ChartTimeMs,
        now_offset: f64,
        arc: ArcScroll,
    ) -> Shape<'a> {
        let duration = elapsed(spec.end_timing, spec.timing);
        let sample = NativeArcSampling::new(spec, duration);
        Shape {
            spec,
            scroll,
            now,
            duration,
            count: sample.count,
            native_step: Some(sample.step),
            native_points: &[],
            now_offset,
            start_distance: arc.start_offset - now_offset,
            start_velocity: arc.start_velocity,
        }
    }

    pub fn with_native_points(mut self, points: &'shape [[f32; 2]]) -> Self {
        self.native_points = points;
        self
    }

    fn native_depth(&self, offset: f64) -> f32 {
        // Preserve the subtraction before adding the fractional boundary's travel.
        -((self.start_distance + offset * self.start_velocity / 1000.0) as f32)
    }

    /// Offset from the arc's start, in milliseconds, of the boundary before `index`.
    fn offset_at(&self, index: i128) -> i128 {
        if self.duration <= 0 {
            return 0;
        }
        if let Some(step) = self.native_step {
            return (index.clamp(0, self.count) as f64 * step).min(self.duration as f64) as i128;
        }
        (index.clamp(0, self.count) * self.duration) / self.count
    }

    /// The segment that contains the offset `offset` from the arc's start.
    fn index_of(&self, offset: i128) -> i128 {
        if self.duration <= 0 {
            return 0;
        }
        if let Some(step) = self.native_step {
            return ((offset.max(0) as f64 / step) as i128).min(self.count - 1);
        }
        (offset.max(0) * self.count / self.duration).min(self.count - 1)
    }

    pub fn segment(&self, index: i128) -> Segment {
        let offsets = if let Some(step) = self.native_step {
            [index, index + 1].map(|i| (i as f64 * step).min(self.duration as f64))
        } else {
            [
                self.offset_at(index),
                self.offset_at(index + 1).min(self.duration),
            ]
            .map(|v| v as f64)
        };
        let [start, end] = offsets;
        let times = [start, end]
            .map(|offset| ChartTimeMs((i128::from(self.spec.timing.0) + offset as i128) as i64));
        let coordinates = if self.duration == 0 {
            [self.spec.start_position, self.spec.end_position]
        } else if !self.native_points.is_empty() {
            let index = index as usize;
            [self.native_points[index], self.native_points[index + 1]]
        } else {
            [start, end].map(|offset| {
                self.spec
                    .coordinates_at((offset / self.duration as f64) as f32)
            })
        };
        let points = std::array::from_fn(|i| {
            world(
                coordinates[i],
                if self.native_step.is_some() {
                    // Affdata default AllowCrossTiming=false: each Arc retains its
                    // starting velocity, including fractional sampling boundaries.
                    self.native_depth(offsets[i])
                } else {
                    -((self.scroll.offset_at(times[i]) - self.now_offset) as f32)
                },
            )
        });
        Segment {
            index,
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
        let index = self.index_of(if self.native_step.is_some() {
            elapsed
        } else {
            elapsed - 1
        });
        Some((index, self.segment(index)))
    }

    pub fn visit_visible(&self, mut visit: impl FnMut(Segment)) {
        if self.duration == 0 {
            visit(self.segment(0));
        } else if self.duration > 0 {
            if let Some(step) = self.native_step {
                let start = self.native_depth(0.0);
                let end = self.native_depth((self.count as f64 * step).min(self.duration as f64));
                let Some([entry, exit]) = clip_depth([f64::from(start), f64::from(end)]) else {
                    return;
                };
                let first = self.index_of((entry * self.duration as f64).floor() as i128);
                let last = self.index_of((exit * self.duration as f64).ceil() as i128);
                let stride = ((last - first) / 1024 + 1) as usize;
                for index in (first..=last).step_by(stride) {
                    let mut segment = self.segment(index);
                    if stride > 1 {
                        let end = self.segment((index + stride as i128 - 1).min(last));
                        segment.times[1] = end.times[1];
                        segment.points[1] = end.points[1];
                        segment.heights[1] = end.heights[1];
                    }
                    visit(segment);
                }
                return;
            }
            // Search the visible time ranges in the scroll map, then snap to the Arc's
            // authored segment boundaries. Crossing a Timing point doesn't retessellate it.
            let mut next = 0;
            let last = self.count - 1;
            self.scroll
                .for_each_segment(self.spec.timing, self.spec.end_timing, |from, to| {
                    let z = [from, to].map(|time| -(self.scroll.offset_at(time) - self.now_offset));
                    let Some([entry, exit]) = clip_depth(z) else {
                        return;
                    };
                    let start = elapsed(from, self.spec.timing);
                    let length = elapsed(to, from) as f64;
                    let first = self
                        .index_of(start + (entry * length).floor() as i128)
                        .max(next);
                    let end = self
                        .index_of(start + (exit * length).ceil() as i128)
                        .min(last);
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
    if from.abs() <= 100.0 && to.abs() <= 100.0 {
        return Some([0.0, 1.0]);
    }
    if from == to {
        return None;
    }
    let first = (-100.0 - from) / (to - from);
    let last = (100.0 - from) / (to - from);
    let range = [first.min(last).max(0.0), first.max(last).min(1.0)];
    (range[0] <= range[1]).then_some(range)
}

fn elapsed(later: ChartTimeMs, earlier: ChartTimeMs) -> i128 {
    i128::from(later.0) - i128::from(earlier.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcade_chart::{ArcCurve, ArcLineType, Chart};
    use arcade_playback::Timeline;

    fn native<'a>(spec: &'a ArcSpec, scroll: &'a ScrollMap) -> Shape<'a> {
        let now = ChartTimeMs(0);
        Shape::native(
            spec,
            scroll,
            now,
            scroll.offset_at(now),
            ArcScroll::new(spec, scroll),
        )
    }

    fn spec(duration: i64, line_type: ArcLineType, curve: ArcCurve) -> ArcSpec {
        ArcSpec {
            timing: ChartTimeMs(0),
            end_timing: ChartTimeMs(duration),
            start_position: [0.0, 0.0],
            end_position: [1.0, 1.0],
            curve,
            color: 0,
            effect: String::new(),
            line_type,
            smoothness: None,
        }
    }

    #[test]
    fn affdata_sampling_keeps_fixed_boundaries_and_short_final_segment() {
        let timeline = Timeline::for_aff(&Chart::default());
        for (duration, count) in [(334, 5), (999, 14), (1000, 7), (1001, 8)] {
            let spec = spec(duration, ArcLineType::Normal, ArcCurve::S);
            let shape = native(&spec, timeline.scroll(None));
            assert_eq!(shape.count, count);
            let rate = if duration < 1000 { 14.0 } else { 7.0 };
            let expected_x = 8.5 * (1000.0 / rate / duration as f64) as f32 - 4.25;
            assert!((shape.segment(0).points[1][0] - expected_x).abs() < 0.00001);
            assert_eq!(shape.segment(count - 1).points[1][0], 4.25);
            assert_eq!(shape.segment(count - 1).times[1], ChartTimeMs(duration));
        }
    }

    #[test]
    fn affdata_straight_trace_uses_one_segment_but_curved_trace_is_sampled() {
        let timeline = Timeline::for_aff(&Chart::default());
        let mut spec = spec(999, ArcLineType::Void, ArcCurve::S);
        assert_eq!(native(&spec, timeline.scroll(None)).count, 1);
        spec.curve = ArcCurve::Si;
        assert_eq!(native(&spec, timeline.scroll(None)).count, 14);
    }
}
