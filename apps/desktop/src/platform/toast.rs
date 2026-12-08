use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use arco_presentation::ui::{ToastKind, ToastView};

const FRAME: Duration = Duration::from_nanos(16_666_667);
const SLIDE: Duration = Duration::from_millis(160);

#[derive(Default)]
pub(super) struct Toasts {
    entries: VecDeque<Toast>,
    next_id: u8,
    sampled_at: Option<Instant>,
    deadline: Option<Instant>,
}

struct Toast {
    id: u8,
    kind: ToastKind,
    message: String,
    appeared: Instant,
    expires: Instant,
    paused_at: Option<Instant>,
}

impl Toast {
    fn lifetime(kind: ToastKind) -> Duration {
        Duration::from_secs(if kind == ToastKind::Error { 5 } else { 3 })
    }

    fn remaining(&self, now: Instant) -> Duration {
        self.expires
            .saturating_duration_since(self.paused_at.unwrap_or(now))
    }

    fn view(&self, now: Instant, motion: bool) -> ToastView<'_> {
        let remaining = self.remaining(now);
        let animation = if motion {
            let age = now.saturating_duration_since(self.appeared);
            (age.min(remaining).as_secs_f32() / SLIDE.as_secs_f32()).clamp(0., 1.)
        } else {
            1.
        };
        let alpha = 1. - (1. - animation).powi(2);
        ToastView {
            id: self.id,
            kind: self.kind,
            message: &self.message,
            progress: remaining.as_secs_f32() / Self::lifetime(self.kind).as_secs_f32(),
            alpha,
            offset_y: 7. * (1. - alpha),
        }
    }
}

impl Toasts {
    pub fn push(&mut self, kind: ToastKind, message: String, now: Instant, motion: bool) {
        self.remove_expired(now);
        if self.entries.len() == 3 {
            self.entries.pop_front();
        }
        self.entries.push_back(Toast {
            id: self.next_id,
            kind,
            message,
            appeared: now,
            expires: now + Toast::lifetime(kind),
            paused_at: None,
        });
        self.next_id = self.next_id.wrapping_add(1);
        self.sample(now, motion);
    }

    pub fn dismiss(&mut self, id: u8, now: Instant, motion: bool) {
        self.entries.retain(|toast| toast.id != id);
        self.sample(now, motion);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.deadline = None;
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    pub fn tick(&mut self, now: Instant, motion: bool) -> bool {
        if self.deadline.is_none_or(|deadline| now < deadline) {
            return false;
        }
        self.remove_expired(now);
        self.sample(now, motion);
        true
    }

    pub fn hover(&mut self, id: Option<u8>, now: Instant, motion: bool) {
        let mut changed = false;
        for toast in &mut self.entries {
            match (id == Some(toast.id), toast.paused_at) {
                (true, None) if toast.expires > now => toast.paused_at = Some(now),
                (false, Some(paused_at)) => {
                    toast.expires += now.saturating_duration_since(paused_at);
                    toast.paused_at = None;
                }
                _ => continue,
            }
            changed = true;
        }
        if changed {
            self.sample(now, motion);
        }
    }

    pub fn views(&self, motion: bool) -> impl DoubleEndedIterator<Item = ToastView<'_>> {
        self.entries
            .iter()
            .filter_map(move |toast| self.sampled_at.map(|now| toast.view(now, motion)))
    }

    fn remove_expired(&mut self, now: Instant) {
        self.entries.retain(|toast| !toast.remaining(now).is_zero());
    }

    fn sample(&mut self, now: Instant, motion: bool) {
        self.sampled_at = Some(now);
        self.deadline = self
            .entries
            .iter()
            .filter_map(|toast| {
                if toast.paused_at.is_none() {
                    Some((now + FRAME).min(toast.expires))
                } else if motion && now < toast.appeared + SLIDE {
                    Some((now + FRAME).min(toast.appeared + SLIDE))
                } else {
                    None
                }
            })
            .min();
    }
}
