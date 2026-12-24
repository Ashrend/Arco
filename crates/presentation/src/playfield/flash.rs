use std::time::Instant;

use arco_chart::{ChartTimeMs, EventId};
use rustc_hash::FxHashMap;

#[derive(Default)]
pub(super) struct LongFlashes {
    notes: FxHashMap<EventId, NoteFlash>,
    sample_time: Option<Instant>,
    last_global_time: Option<ChartTimeMs>,
    arcs: FxHashMap<EventId, ArcVisualState>,
    pub active: bool,
}

struct NoteFlash {
    started: Instant,
    brightness: f32,
}

impl LongFlashes {
    pub fn begin_sample(&mut self, timing: ChartTimeMs, time: Option<Instant>) {
        if self.last_global_time.is_some_and(|last| timing < last) {
            self.notes.clear();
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
        if time.is_some() {
            self.active = false;
        }
    }

    pub fn arc_count(&self) -> usize {
        self.arcs.len()
    }

    pub fn brightness(&mut self, id: EventId, period: u8) -> f32 {
        let Some(now) = self.sample_time else {
            return self.current_brightness(id);
        };
        self.active = true;
        let flash = self.notes.entry(id).or_insert(NoteFlash {
            started: now,
            brightness: 1.0,
        });
        // Keep the official 60 Hz frame cadence at any render rate or chart speed.
        let ticks =
            (now.saturating_duration_since(flash.started).as_nanos() * 60 / 1_000_000_000) as u64;
        let phase = (ticks + 1) % u64::from(period);
        flash.brightness = if phase == 0 { 0.85 } else { 1.0 };
        flash.brightness
    }

    pub fn current_brightness(&self, id: EventId) -> f32 {
        self.notes.get(&id).map_or(1.0, |flash| flash.brightness)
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
    /// Clipping and retirement latch until a seek back.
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

    /// Retain the last trace cap for a 70 ms wall-time fade.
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
