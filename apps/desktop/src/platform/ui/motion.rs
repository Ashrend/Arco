use arco_presentation::ui::{Action, Frame, Layout, Paint, Panel, Rect, ScrollKind, ScrollRegion};
use std::time::{Duration, Instant};

pub(super) const ENTRANCE: Duration = Duration::from_millis(200);
pub(super) const DROPDOWN_ENTRANCE: Duration = Duration::from_millis(150);
const DOWN: Duration = Duration::from_millis(80);
const UP: Duration = Duration::from_millis(165);

/// The finished frame consumes no further redraws. A held button stays depressed.
pub(super) fn remaining(start: Option<Instant>, now: Instant, duration: Duration) -> f32 {
    start.map_or(0., |at| {
        (1. - now.saturating_duration_since(at).as_secs_f32() / duration.as_secs_f32())
            .clamp(0., 1.)
    })
}

#[derive(Clone, Copy)]
pub(super) struct ButtonMotion {
    action: Action,
    start: Instant,
    released: bool,
}
impl ButtonMotion {
    pub(super) fn new(action: Action, released: bool, now: Instant) -> Self {
        Self {
            action,
            start: now,
            released,
        }
    }
    fn time_left(self, now: Instant) -> f32 {
        remaining(Some(self.start), now, if self.released { UP } else { DOWN })
    }
    pub(super) fn active(self, now: Instant) -> bool {
        self.time_left(now) > 0.
    }
    pub(super) fn toggle_sample(self, now: Instant) -> Option<(Action, f32)> {
        self.released.then(|| {
            (
                self.action,
                remaining(Some(self.start), now, Duration::from_millis(150)).powi(3),
            )
        })
    }

    pub(super) fn sample(self, now: Instant) -> (Action, f32, bool) {
        let t = self.time_left(now);
        (
            self.action,
            if self.released {
                t * t
            } else {
                1. - 0.75 * t * t
            },
            self.released,
        )
    }
}

#[derive(Clone, Copy)]
struct HoverFade {
    action: Action,
    start: Instant,
    from: f32,
    entering: bool,
}

impl HoverFade {
    fn remaining(self, now: Instant) -> f32 {
        let ms = if matches!(
            self.action,
            Action::HotkeyScroll
                | Action::SkinScroll
                | Action::MessageScroll
                | Action::SettingsOptionsScroll
                | Action::PanelScroll
                | Action::PickerScroll
        ) {
            120
        } else if self.entering {
            90
        } else {
            130
        };
        remaining(Some(self.start), now, Duration::from_millis(ms))
    }

    fn sample(self, now: Instant) -> f32 {
        let left = self.remaining(now);
        let end = f32::from(u8::from(self.entering));
        end + (self.from - end) * left
    }
}

#[derive(Default)]
pub(super) struct HoverMotion {
    current: Option<HoverFade>,
    previous: Option<HoverFade>,
}

impl HoverMotion {
    pub(super) fn set(&mut self, action: Option<Action>, now: Instant) {
        if self.current.map(|fade| fade.action) == action {
            return;
        }
        let amount = self
            .previous
            .filter(|fade| Some(fade.action) == action)
            .map_or(0., |fade| fade.sample(now));
        self.previous = self
            .current
            .map(|fade| HoverFade {
                entering: false,
                from: fade.sample(now),
                start: now,
                ..fade
            })
            .filter(|fade| fade.from > 0.);
        self.current = action.map(|action| HoverFade {
            action,
            start: now,
            from: amount,
            entering: true,
        });
    }

    pub(super) fn active(&self, now: Instant) -> bool {
        [self.current, self.previous]
            .into_iter()
            .flatten()
            .any(|fade| fade.remaining(now) > 0.)
    }

    pub(super) fn sample(&self, now: Instant) -> [(Option<Action>, f32); 2] {
        [self.current, self.previous]
            .map(|fade| fade.map_or((None, 0.), |fade| (Some(fade.action), fade.sample(now))))
    }

    pub(super) fn expire(&mut self, now: Instant) {
        if self.previous.is_some_and(|fade| fade.remaining(now) <= 0.) {
            self.previous = None;
        }
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct SmoothScroll {
    current: f32,
    target: f32,
    max: f32,
    last_tick: Option<Instant>,
}

impl SmoothScroll {
    pub(super) fn offset(self, max: f32) -> f32 {
        self.current.min(max)
    }

    pub(super) fn paint_offset(self, max: f32, scale: f32) -> f32 {
        let offset = self.offset(max);
        if self.is_animating() || scale <= 0. {
            offset
        } else {
            (offset * scale).round() / scale
        }
    }

    pub(super) fn move_by(&mut self, delta: f32, max: f32, now: Instant, animate: bool) {
        self.max = max;
        self.current = self.current.min(max);
        self.target = (self.target.min(max) + delta).clamp(0., max);
        if !animate {
            self.snap(self.target, max);
        } else if self.is_animating() {
            self.last_tick.get_or_insert(now);
        }
    }

    pub(super) fn snap(&mut self, value: f32, max: f32) {
        self.max = max;
        self.current = value.clamp(0., max);
        self.target = self.current;
        self.last_tick = None;
    }

    pub(super) fn is_animating(self) -> bool {
        self.current != self.target
    }

    pub(super) fn tick(&mut self, now: Instant, animate: bool) {
        if !self.is_animating() {
            self.last_tick = None;
            return;
        }
        if !animate {
            self.snap(self.target, self.max);
        } else if let Some(previous) = self.last_tick {
            let dt = now.saturating_duration_since(previous).as_secs_f32();
            self.current += (self.target - self.current) * (1. - (-18. * dt).exp());
            if (self.target - self.current).abs() < 0.35 {
                self.snap(self.target, self.max);
            } else {
                self.last_tick = Some(now);
            }
        }
    }
}

pub(super) fn scroll_rows(
    frame: &mut Frame,
    rect: Rect,
    kind: ScrollKind,
    scroll: SmoothScroll,
    count: usize,
    pitch: f32,
    mut row: impl FnMut(&mut Frame, usize, f32),
) {
    let max = (count as f32 * pitch - rect.height).max(0.);
    let offset = scroll.paint_offset(max, frame.desktop_scale);
    frame.scroll_region(
        rect,
        ScrollRegion {
            kind,
            max,
            step: pitch,
        },
    );
    scroll_content(frame, rect, offset, |frame| {
        let first = (offset / pitch).floor() as usize;
        let end = (((offset + rect.height) / pitch).ceil() as usize).min(count);
        for index in first..end {
            row(frame, index, rect.y + pitch * index as f32);
        }
    });
}

pub(super) fn scroll_content(
    frame: &mut Frame,
    viewport: Rect,
    offset: f32,
    draw: impl FnOnce(&mut Frame),
) {
    frame.clip_layer(viewport, |frame| {
        frame.motion_layer([0., -offset], [0.; 2], 1., 1., true, draw);
    });
}

pub(super) fn scroll_bar(
    frame: &mut Frame,
    viewport: Rect,
    action: Action,
    scroll: SmoothScroll,
    content_height: f32,
) {
    let max = (content_height - viewport.height).max(0.);
    if max > 0. && viewport.height > 0. {
        frame.scrollbar(
            Rect::new(viewport.right() + 2., viewport.y, 17., viewport.height),
            action,
            scroll.offset(max) / max,
            viewport.height / content_height,
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OverlayMotion {
    Right,
    Left,
    Command,
    Modal,
    Utility,
    Wheel,
    DropdownAbove,
    DropdownBelow,
}

impl OverlayMotion {
    pub(super) fn panel(panel: Panel) -> Self {
        match panel {
            Panel::Timing
            | Panel::Groups
            | Panel::AgentMcp
            | Panel::ExternalTools
            | Panel::Faults
            | Panel::ProjectSettings => Self::Right,
            Panel::Obs => Self::Left,
            Panel::Command => Self::Command,
            Panel::Properties => Self::Utility,
            _ => Self::Modal,
        }
    }

    pub(super) fn entrance_duration(self) -> Duration {
        Duration::from_millis(match self {
            Self::Right | Self::Left | Self::Modal => 210,
            Self::Command | Self::Utility => 180,
            Self::Wheel => 150,
            Self::DropdownAbove | Self::DropdownBelow => return DROPDOWN_ENTRANCE,
        })
    }

    pub(super) fn draw(
        self,
        frame: &mut Frame,
        layout: &Layout,
        center: [f32; 2],
        amount: f32,
        closing: bool,
        draw: impl FnOnce(&mut Frame),
    ) {
        let (offset, scale) = match self {
            Self::Right => ([24. * amount, 0.], 1.),
            Self::Left => ([-24. * amount, 0.], 1.),
            Self::DropdownAbove => ([0., 6. * amount], 1.),
            Self::DropdownBelow => ([0., -6. * amount], 1.),
            _ if closing => ([0.; 2], 1. - 0.03 * amount),
            Self::Command | Self::Utility => ([0.; 2], 1. - 0.04 * amount),
            Self::Modal => ([0.; 2], 1. - 0.06 * amount),
            Self::Wheel => ([0.; 2], 1. - 0.10 * amount),
        };
        let paint = |frame: &mut Frame| {
            frame.motion_layer(offset, center, scale, 1. - amount, !closing, draw);
        };
        if matches!(self, Self::Left | Self::Right) {
            frame.clip_layer(
                Rect::new(
                    if self == Self::Left {
                        layout.left_rail
                    } else {
                        0.
                    },
                    layout.bar_height,
                    layout.bounds.width
                        - if self == Self::Left {
                            layout.left_rail
                        } else {
                            layout.right_rail
                        },
                    (layout.bounds.height - 2. * layout.bar_height).max(0.),
                ),
                paint,
            );
        } else {
            paint(frame);
        }
    }
}

pub(super) struct ClosingOverlay {
    last_tick: Instant,
    exit_progress: f32,
    motion: OverlayMotion,
    center: [f32; 2],
    paint: Vec<Paint>,
}

impl ClosingOverlay {
    pub(super) fn new(
        now: Instant,
        motion: OverlayMotion,
        center: [f32; 2],
        mut paint: Vec<Paint>,
    ) -> Self {
        for command in &mut paint {
            if let Paint::Label { edit, .. } = command {
                *edit = None;
            }
        }
        Self {
            last_tick: now,
            exit_progress: 0.,
            motion,
            center,
            paint,
        }
    }

    pub(super) fn tick(&mut self, now: Instant, animate: bool) -> bool {
        let dt = now.saturating_duration_since(self.last_tick);
        self.last_tick = self.last_tick.max(now);
        self.exit_progress = (self.exit_progress + dt.as_secs_f32() / 0.145).min(1.);
        animate && self.exit_progress < 1.
    }

    pub(super) fn draw(&self, frame: &mut Frame, layout: &Layout) {
        if !frame.paints() || self.exit_progress >= 1. {
            return;
        }
        let amount = 1. - (1. - self.exit_progress).powi(3);
        if self.motion == OverlayMotion::Modal {
            frame.motion_layer([0.; 2], [0.; 2], 1., 1. - amount, false, |frame| {
                frame.scrim(layout.bounds);
            });
        }
        self.motion
            .draw(frame, layout, self.center, amount, true, |frame| {
                frame.replay_paint(&self.paint);
            });
    }
}
