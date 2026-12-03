use std::time::Instant;

use arcade_chart::ChartTimeMs;

/// Paused positions use chart milliseconds. Each continuous run has its own effect boundary.
#[derive(Default)]
pub struct Transport {
    time: ChartTimeMs,
    run: Option<Run>,
    rate: PlaybackRate,
    source_zero: ChartTimeMs,
}

#[derive(Clone, Copy)]
struct Run {
    since: Instant,
    anchor: ChartTimeMs,
    start: ChartTimeMs,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PlaybackRate {
    #[default]
    Full,
    ThreeQuarters,
    Half,
    Quarter,
}

impl PlaybackRate {
    pub fn percent(self) -> u16 {
        match self {
            Self::Full => 100,
            Self::ThreeQuarters => 75,
            Self::Half => 50,
            Self::Quarter => 25,
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Full => Self::ThreeQuarters,
            Self::ThreeQuarters => Self::Half,
            Self::Half => Self::Quarter,
            Self::Quarter => Self::Full,
        }
    }
    /// Output frames at device rate, including time stretching. Round only at the chart boundary.
    pub fn frame_millis(self, frames: u64, hz: u32) -> i64 {
        let n = u128::from(frames) * 10 * u128::from(self.percent());
        let d = u128::from(hz);
        let q = n / d;
        let r = n % d;
        (q + u128::from(r * 2 > d || (r * 2 == d && q % 2 == 1))).min(i64::MAX as u128) as i64
    }
    pub fn frames_until(self, delta_ms: i64, hz: u32) -> u64 {
        (u128::from(delta_ms.max(0) as u64) * u128::from(hz))
            .div_ceil(10 * u128::from(self.percent()))
            .min(u128::from(u64::MAX)) as u64
    }
}

/// The scheduled delay before source frame zero runs in real time at every playback speed.
#[derive(Clone, Copy)]
pub struct OutputTiming {
    rate: PlaybackRate,
    lead_ms: i64,
}
impl OutputTiming {
    pub fn new(rate: PlaybackRate, source_ms: i64) -> Self {
        Self {
            rate,
            lead_ms: source_ms.saturating_neg().max(0),
        }
    }
    pub fn first_music_frame(self, hz: u32) -> u64 {
        PlaybackRate::Full.frames_until(self.lead_ms, hz)
    }
    pub fn frames_until(self, delta_ms: i64, hz: u32) -> u64 {
        PlaybackRate::Full
            .frames_until(delta_ms.min(self.lead_ms), hz)
            .saturating_add(
                self.rate
                    .frames_until(delta_ms.saturating_sub(self.lead_ms), hz),
            )
    }
    pub fn elapsed_ms(self, frames: u64, hz: u32) -> i64 {
        let lead = self.first_music_frame(hz);
        if frames < lead {
            PlaybackRate::Full.frame_millis(frames, hz)
        } else {
            self.lead_ms
                .saturating_add(self.rate.frame_millis(frames - lead, hz))
        }
    }
}

impl Transport {
    pub fn paused(time: ChartTimeMs) -> Self {
        Self {
            time,
            ..Self::default()
        }
    }
    pub fn time(&self) -> ChartTimeMs {
        self.time
    }
    pub fn rate(&self) -> PlaybackRate {
        self.rate
    }
    pub fn start(&self) -> Option<ChartTimeMs> {
        self.run.map(|run| run.start)
    }
    pub fn set_source_zero(&mut self, time: ChartTimeMs) {
        self.source_zero = time;
    }
    pub fn play(&mut self, now: Instant) {
        self.run = Some(Run {
            since: now,
            anchor: self.time,
            start: self.time,
        });
    }
    pub fn pause(&mut self) {
        self.run = None;
    }
    pub fn seek(&mut self, time: ChartTimeMs, now: Instant) {
        self.time = time;
        if self.run.is_some() {
            self.play(now);
        }
    }
    pub fn set_rate(&mut self, rate: PlaybackRate, now: Instant) {
        self.rate = rate;
        self.reanchor(now);
    }
    fn reanchor(&mut self, now: Instant) {
        if let Some(run) = &mut self.run {
            run.anchor = self.time;
            run.since = now;
        }
    }
    pub fn advance(
        &mut self,
        now: Instant,
        device_chart_time: Option<ChartTimeMs>,
        end: ChartTimeMs,
    ) {
        if let Some(run) = self.run {
            let time = device_chart_time.unwrap_or_else(|| {
                let elapsed = now
                    .saturating_duration_since(run.since)
                    .as_micros()
                    .min(u128::from(u64::MAX)) as u64;
                let timing =
                    OutputTiming::new(self.rate, run.anchor.0.saturating_sub(self.source_zero.0));
                ChartTimeMs(
                    run.anchor
                        .0
                        .saturating_add(timing.elapsed_ms(elapsed, 1_000_000)),
                )
            });
            self.time = time.max(self.time).min(end);
            // A failed device can hand off to the monotonic clock at the last audible sample.
            if device_chart_time.is_some() {
                self.reanchor(now);
            }
            if self.time == end {
                self.pause();
            }
        }
    }
}
