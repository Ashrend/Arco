use std::time::Instant;

use arcade_chart::{ChartTimeMs, EventId};
use rustc_hash::FxHashMap;

#[derive(Default)]
pub(super) struct LongFlashes {
    counts: FxHashMap<EventId, u8>,
    advance: bool,
    sample_time: Option<Instant>,
    last_global_time: Option<ChartTimeMs>,
    arcs: FxHashMap<EventId, ArcVisualState>,
    pub active: bool,
}

impl LongFlashes {
    pub fn begin_sample(&mut self, timing: ChartTimeMs, time: Option<Instant>) {
        if self.last_global_time.is_some_and(|last| timing < last) {
            self.arcs.clear();
        }
        self.last_global_time = Some(timing);
        self.arcs.retain(|_, state| {
            if let Some(end) = state.height_end {
                // LostDelay also applies to noinput arcs.
                timing.0.saturating_sub(end.0) <= 120
            } else if let Some(start) = state.cap_fade.or(state.last_frame) {
                time.is_none_or(|now| now.saturating_duration_since(start).as_secs_f32() < 0.07)
            } else {
                // A readback without a wall-time sample cannot animate a fade.
                timing <= state.trace_end
            }
        });
        self.sample_time = time;
        self.advance = time.is_some();
        if self.advance {
            self.active = false;
        }
    }

    pub fn arc_count(&self) -> usize {
        self.arcs.len()
    }

    pub fn brightness(&mut self, id: EventId, period: u8) -> f32 {
        // Unity increments FlashCount on renderer updates, independent of chart
        // speed. Pointer hit tests and other readbacks must not advance it.
        if self.advance {
            self.active = true;
            let count = self.counts.entry(id).or_default();
            *count = (*count + 1) % period;
            if *count == 0 { 0.85 } else { 1.0 }
        } else {
            self.current_brightness(id)
        }
    }

    pub fn current_brightness(&self, id: EventId) -> f32 {
        if self.counts.get(&id) == Some(&0) {
            0.85
        } else {
            1.0
        }
    }
}

#[derive(Default)]
struct ArcVisualState {
    last_timing: Option<ChartTimeMs>,
    height_end: Option<ChartTimeMs>,
    trace_end: ChartTimeMs,
    retired: bool,
    has_clipped: bool,
    cap: Option<([f32; 3], f32, f32)>,
    cap_fade: Option<Instant>,
    last_frame: Option<Instant>,
}

impl LongFlashes {
    /// Affdata Core HeightIndicatorClipState: clipping and retirement latch until a seek back.
    pub fn height_indicator(
        &mut self,
        id: EventId,
        input: HeightIndicatorInput,
    ) -> Option<[f32; 3]> {
        let HeightIndicatorInput {
            timing,
            end,
            past_start,
            clipping,
            velocity,
            start,
            end_z,
            judgment,
        } = input;
        let retiring = past_start && velocity > 0.0 && end_z > 7.0;
        if !(clipping || retiring || self.arcs.contains_key(&id)) {
            return Some(start);
        }
        let state = self.arcs.entry(id).or_default();
        state.height_end = Some(end);
        if state.last_timing.is_some_and(|last| timing < last) {
            state.retired = false;
            state.has_clipped = false;
        }
        state.last_timing = Some(timing);
        state.has_clipped |= clipping;
        state.retired |= retiring;
        if state.has_clipped {
            let direction = if velocity >= 0.0 { 1.0 } else { -1.0 };
            state.retired |= end_z * direction >= 0.1 * direction;
        }
        (!state.retired).then_some(if state.has_clipped {
            [judgment[0], judgment[1], 0.0]
        } else {
            start
        })
    }

    /// Affdata ArcArcVisual.UpdateTraceCap: retain the last cap for a 70 ms wall-time fade.
    pub fn trace_cap(
        &mut self,
        id: EventId,
        timing: ChartTimeMs,
        end: ChartTimeMs,
        successor: bool,
        current: Option<([f32; 3], f32, f32)>,
    ) -> Option<([f32; 3], f32, f32)> {
        let ended = timing > end;
        if (!ended && current.is_none()) || (ended && successor) {
            self.arcs.remove(&id);
            return None;
        }
        let state = if ended {
            let state = self.arcs.get_mut(&id)?;
            if state.last_timing.is_some_and(|last| timing < last) {
                self.arcs.remove(&id);
                return None;
            }
            state
        } else {
            self.arcs.entry(id).or_default()
        };
        state.last_timing = Some(timing);
        let previous_frame = state.last_frame;
        if let Some(now) = self.sample_time {
            state.last_frame = Some(now);
        }
        if !ended {
            state.trace_end = end;
            state.cap = current;
            state.cap_fade = None;
            return current;
        }
        let (point, alpha, scale) = state.cap?;
        let now = self.sample_time.or(state.last_frame)?;
        let started = *state.cap_fade.get_or_insert(previous_frame.unwrap_or(now));
        let fade = (1.0 - now.saturating_duration_since(started).as_secs_f32() / 0.07).max(0.0);
        if fade <= 0.0 {
            self.arcs.remove(&id);
            return None;
        }
        self.active = true;
        Some((point, alpha * fade, scale))
    }
}

pub(super) struct HeightIndicatorInput {
    pub timing: ChartTimeMs,
    pub end: ChartTimeMs,
    pub past_start: bool,
    pub clipping: bool,
    pub velocity: f32,
    pub start: [f32; 3],
    pub end_z: f32,
    pub judgment: [f32; 3],
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn trace_cap_fades_in_wall_time_and_connected_successors_hide_it() {
        let mut flashes = LongFlashes::default();
        let id = EventId::from_raw(1);
        let start = Instant::now();
        let cap = ([1.0, 2.0, 0.0], 0.5, 0.21);
        flashes.begin_sample(ChartTimeMs(1000), Some(start));
        assert_eq!(
            flashes.trace_cap(id, ChartTimeMs(1000), ChartTimeMs(1000), false, Some(cap)),
            Some(cap)
        );
        flashes.begin_sample(ChartTimeMs(1001), Some(start + Duration::from_millis(35)));
        let fading = flashes
            .trace_cap(id, ChartTimeMs(1001), ChartTimeMs(1000), false, None)
            .unwrap();
        assert!((fading.1 - 0.25).abs() < 0.00001);
        flashes.begin_sample(ChartTimeMs(1001), None);
        assert_eq!(
            flashes.trace_cap(id, ChartTimeMs(1001), ChartTimeMs(1000), false, None),
            Some(fading)
        );
        flashes.begin_sample(ChartTimeMs(1002), Some(start + Duration::from_millis(70)));
        assert!(
            flashes
                .trace_cap(id, ChartTimeMs(1002), ChartTimeMs(1000), false, None)
                .is_none()
        );
        flashes.begin_sample(ChartTimeMs(900), Some(start + Duration::from_millis(80)));
        flashes.trace_cap(id, ChartTimeMs(900), ChartTimeMs(1000), false, Some(cap));
        assert!(
            flashes
                .trace_cap(id, ChartTimeMs(1001), ChartTimeMs(1000), true, None)
                .is_none()
        );
    }

    #[test]
    fn trace_state_is_lazy_and_expired_caps_are_reclaimed_across_loops() {
        let mut flashes = LongFlashes::default();
        let start = Instant::now();
        let cap = ([1.0, 2.0, 0.0], 0.5, 0.21);
        for round in 0..10 {
            for i in 0..4000 {
                let timing = ChartTimeMs(i);
                let now = start + Duration::from_millis(round * 40_000 + i as u64 * 10);
                flashes.begin_sample(timing, Some(now));
                let upcoming = EventId::from_raw(10_000 + i as u64);
                assert_eq!(
                    flashes.trace_cap(upcoming, timing, timing, false, None),
                    None
                );
                let id = EventId::from_raw(i as u64);
                assert_eq!(
                    flashes.trace_cap(id, timing, timing, false, Some(cap)),
                    Some(cap)
                );
                assert!(flashes.arcs.len() <= 8);
            }
        }
        flashes.begin_sample(ChartTimeMs(0), Some(start + Duration::from_secs(401)));
        assert!(flashes.arcs.is_empty());
    }

    #[test]
    fn height_indicator_latches_clipping_and_retirement_until_seek_back() {
        let mut flashes = LongFlashes::default();
        let id = EventId::from_raw(2);
        let make_input = |timing, clipping, end_z| HeightIndicatorInput {
            timing: ChartTimeMs(timing),
            end: ChartTimeMs(150),
            past_start: true,
            clipping,
            velocity: 26.5,
            start: [1.0, 5.0, -2.0],
            end_z,
            judgment: [2.0, 4.0, 1.0],
        };
        assert_eq!(
            flashes.height_indicator(id, make_input(100, true, -1.0)),
            Some([2.0, 4.0, 0.0])
        );
        assert_eq!(
            flashes.height_indicator(id, make_input(101, false, -0.5)),
            Some([2.0, 4.0, 0.0])
        );
        assert!(
            flashes
                .height_indicator(id, make_input(102, false, 0.1))
                .is_none()
        );
        assert!(
            flashes
                .height_indicator(id, make_input(103, false, -1.0))
                .is_none()
        );
        assert_eq!(
            flashes.height_indicator(id, make_input(99, false, -1.0)),
            Some([1.0, 5.0, -2.0])
        );
    }
}
