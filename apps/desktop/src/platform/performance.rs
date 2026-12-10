use arco_presentation::ui::i18n::Text;
mod system;

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use arco_presentation::ui::{Align, Elevation, Frame, Layout, Rect};

use self::system::{ResourceSample, ResourceSampler};

const REFRESH_INTERVAL: Duration = Duration::from_millis(500);
const FPS_WINDOW: Duration = Duration::from_secs(1);
const HISTORY_WINDOW: Duration = Duration::from_secs(30);
const HISTORY_CAPACITY: usize = 8192;
const GRAPH_CAPACITY: usize = 120;

pub(super) struct PerformanceMonitor {
    resources: ResourceSampler,
    frames: FrameHistory,
    snapshot: Snapshot,
    next_refresh: Instant,
}

impl PerformanceMonitor {
    pub(super) fn new() -> Self {
        Self {
            resources: ResourceSampler::start(),
            frames: FrameHistory::default(),
            snapshot: Snapshot::default(),
            next_refresh: Instant::now(),
        }
    }

    pub(super) fn deadline(&self) -> Instant {
        self.next_refresh
    }

    pub(super) fn record_present(&mut self, at: Instant, continuous: bool) {
        self.frames.record(at, continuous);
    }

    pub(super) fn clear_frames(&mut self) {
        self.frames.presented.clear();
        self.frames.previous = None;
        self.snapshot.fps = 0;
        self.snapshot.low = None;
        self.snapshot.graph.clear();
    }

    fn refresh(&mut self, now: Instant) {
        if now < self.next_refresh {
            return;
        }
        self.next_refresh = now + REFRESH_INTERVAL;
        if let Some(sample) = self.resources.latest() {
            self.snapshot.resources = sample;
        }
        self.frames.snapshot(now, &mut self.snapshot);
    }

    pub(super) fn paint(
        &mut self,
        frame: &mut Frame,
        layout: &Layout,
        api: &str,
        now: Instant,
    ) -> usize {
        let start = frame.paint.len();
        self.refresh(now);
        self.snapshot.draw(frame, layout, api);
        start
    }
}

#[derive(Default)]
struct FrameHistory {
    previous: Option<Instant>,
    presented: VecDeque<(Instant, Option<Duration>)>,
    sorted: Vec<Duration>,
}

impl FrameHistory {
    fn record(&mut self, at: Instant, continuous: bool) {
        let elapsed = self.previous.replace(at).map(|last| at - last);
        if !continuous && elapsed.is_some_and(|gap| gap > FPS_WINDOW) {
            self.presented.clear();
        }
        let elapsed = elapsed.filter(|gap| !gap.is_zero() && (continuous || *gap <= FPS_WINDOW));
        if self.presented.len() == HISTORY_CAPACITY {
            self.presented.pop_front();
        }
        self.presented.push_back((at, elapsed));
    }

    fn snapshot(&mut self, now: Instant, snapshot: &mut Snapshot) {
        while self
            .presented
            .front()
            .is_some_and(|(at, _)| now - *at > HISTORY_WINDOW)
        {
            self.presented.pop_front();
        }
        snapshot.fps = self
            .presented
            .iter()
            .rev()
            .take_while(|(at, _)| now - *at < FPS_WINDOW)
            .count();
        self.sorted.clear();
        self.sorted
            .extend(self.presented.iter().filter_map(|(_, interval)| *interval));
        snapshot.graph.clear();
        let start = self.sorted.len().saturating_sub(GRAPH_CAPACITY);
        snapshot.graph.extend(
            self.sorted[start..]
                .iter()
                .map(|interval| interval.as_secs_f32() * 1000.),
        );
        // Round up to include the slowest frame even when fewer than 1000 intervals fit.
        let count = self.sorted.len().div_ceil(1000);
        snapshot.low = (count > 0).then(|| {
            let cutoff = self.sorted.len() - count;
            self.sorted.select_nth_unstable(cutoff);
            let seconds: f64 = self.sorted[cutoff..]
                .iter()
                .map(Duration::as_secs_f64)
                .sum();
            count as f64 / seconds
        });
    }
}

#[derive(Default)]
struct Snapshot {
    resources: ResourceSample,
    fps: usize,
    low: Option<f64>,
    graph: Vec<f32>,
}

impl Snapshot {
    fn draw(&self, frame: &mut Frame, layout: &Layout, api: &str) {
        let locale = frame.font_locale;
        let bounds = layout.bounds;
        let scale = (bounds.width / 344.).min(bounds.height / 294.).min(1.);
        let width = 320. * scale;
        let height = 270. * scale;
        let margin = 12. * scale;
        let panel = Rect::new(
            bounds.right() - width - margin,
            bounds.bottom() - height - margin,
            width,
            height,
        );
        let row = |left: f32, top: f32, width: f32, height: f32| {
            Rect::new(
                panel.x + left * scale,
                panel.y + top * scale,
                width * scale,
                height * scale,
            )
        };
        frame.shadow(panel, Elevation::Flyout);
        frame.acrylic(panel);
        let labels = [
            ("CPU", percent(self.resources.cpu)),
            ("GPU", percent(self.resources.gpu)),
            (
                Text::AppRam.get(locale),
                self.resources.ram.map_or_else(
                    || "—".into(),
                    |bytes| format!("{:.0} MiB", bytes as f64 / 1_048_576.),
                ),
            ),
            (Text::RenderApi.get(locale), api.into()),
            (Text::FrameRate.get(locale), format!("{} FPS", self.fps)),
            (
                "0.1% Low",
                self.low
                    .map_or_else(|| "—".into(), |fps| format!("{fps:.1} FPS")),
            ),
        ];
        for (index, (label, value)) in labels.into_iter().enumerate() {
            let y = 10. + index as f32 * 24.;
            frame.tabular_text(
                row(14., y, 132., 24.),
                label,
                19. * scale,
                frame.colors.secondary,
                Align::Left,
            );
            frame.tabular_text(
                row(150., y, 156., 24.),
                value,
                19. * scale,
                frame.colors.text,
                Align::Right,
            );
        }

        let chart = row(14., 183., 292., 72.);
        let max_ms = (self.graph.iter().copied().fold(16.7, f32::max) / 10.).ceil() * 10.;
        frame.tabular_text(
            row(14., 153., 156., 26.),
            Text::FrameTime.get(locale),
            19. * scale,
            frame.colors.secondary,
            Align::Left,
        );
        frame.tabular_text(
            row(150., 153., 156., 26.),
            format!("0–{max_ms:.0} ms"),
            18. * scale,
            frame.colors.secondary,
            Align::Right,
        );
        for y in [chart.y, chart.center()[1], chart.bottom()] {
            frame.line([chart.x, y], [chart.right(), y], scale, frame.colors.stroke);
        }
        let step = chart.width / (GRAPH_CAPACITY - 1) as f32;
        let left = chart.right() - self.graph.len().saturating_sub(1) as f32 * step;
        let mut points = self.graph.iter().enumerate().map(|(i, ms)| {
            [
                left + i as f32 * step,
                chart.bottom() - ms / max_ms * chart.height,
            ]
        });
        if let Some(mut from) = points.next() {
            for to in points {
                frame.line(from, to, 2. * scale, frame.colors.accent);
                from = to;
            }
        }
    }
}

fn percent(value: Option<f32>) -> String {
    value.map_or_else(|| "—".into(), |usage| format!("{usage:.0}%"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_rolling_fps_and_uses_the_slowest_intervals_for_low() {
        let mut history = FrameHistory::default();
        let mut snapshot = Snapshot::default();
        let mut now = Instant::now();
        history.record(now, false);
        for index in 0..1001 {
            now += Duration::from_millis(match index {
                500 => 100,
                501 => 50,
                _ => 10,
            });
            history.record(now, true);
        }
        history.snapshot(now, &mut snapshot);
        assert_eq!(snapshot.fps, 100);
        assert!((snapshot.low.unwrap() - 2. / 0.15).abs() < 1e-9);
        assert_eq!(snapshot.graph.len(), GRAPH_CAPACITY);
        assert!(snapshot.graph.iter().all(|ms| (*ms - 10.).abs() < 1e-3));

        now += Duration::from_secs(2);
        history.snapshot(now, &mut snapshot);
        assert_eq!(snapshot.fps, 0);
        history.record(now, false);
        history.snapshot(now, &mut snapshot);
        assert_eq!(snapshot.fps, 1);
        assert_eq!(snapshot.low, None);
        assert!(snapshot.graph.is_empty());

        now += Duration::from_millis(50);
        history.record(now, true);
        history.snapshot(now, &mut snapshot);
        assert_eq!(snapshot.low, Some(20.));
    }
}
