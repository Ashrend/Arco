use arcade_presentation::ui::Action;
use std::time::{Duration, Instant};

pub(super) const ENTRANCE: Duration = Duration::from_millis(200);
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn press_hold_and_release_have_visible_intermediate_frames_and_stop() {
        let t = Instant::now();
        let down = ButtonMotion::new(Action::Save, false, t);
        let up = ButtonMotion::new(Action::Save, true, t);
        for motion in [down, up] {
            assert!(motion.active(t + Duration::from_millis(35)));
            assert!(!motion.active(t + Duration::from_millis(220)));
        }
        assert!(down.sample(t + DOWN / 2).1 > down.sample(t).1);
        assert_eq!(down.sample(t + DOWN).1, 1.);
        assert!(up.sample(t + UP / 2).1 < up.sample(t).1);
        assert_eq!(up.sample(t + UP).1, 0.);
    }
}
