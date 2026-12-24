use super::ViewportWindow;
use std::time::{Duration, Instant};
use winit::event::{DeviceId, Touch, TouchPhase};

const HOLD: Duration = Duration::from_millis(500);
const TAP_SLOP: f64 = 8.;
const SCROLL_ROW: f64 = 32.;

#[derive(Clone, Copy, PartialEq)]
enum Gesture {
    Button,
    List,
    Slider,
    Playfield,
    Marking,
    Scrolling,
    Cancelled,
}

#[derive(Clone, Copy)]
pub(super) struct Contact {
    device: DeviceId,
    id: u64,
    origin: [f64; 2],
    scroll_y: f64,
    began: Instant,
    gesture: Gesture,
}

impl ViewportWindow {
    pub(super) fn touch_input(&mut self, event: Touch) {
        let point = [event.location.x, event.location.y];
        if event.phase == TouchPhase::Started {
            if self.contact.is_some() {
                return;
            }
            self.pointer = Some(point);
            let handled = self.ui_left(true);
            let gesture = if !handled {
                Gesture::Playfield
            } else if self.ui_has_slider() {
                Gesture::Slider
            } else if self.touch_can_scroll() {
                Gesture::List
            } else {
                Gesture::Button
            };
            self.contact = Some(Contact {
                device: event.device_id,
                id: event.id,
                origin: point,
                scroll_y: point[1],
                began: Instant::now(),
                gesture,
            });
            self.window.request_redraw();
            return;
        }
        let Some(mut contact) = self
            .contact
            .filter(|c| c.device == event.device_id && c.id == event.id)
        else {
            return;
        };
        if event.phase == TouchPhase::Cancelled {
            self.cancel_touch();
            return;
        }
        self.pointer = Some(point);
        let dpi = self.window.scale_factor();
        let delta = [point[0] - contact.origin[0], point[1] - contact.origin[1]];
        if delta[0].hypot(delta[1]) > TAP_SLOP * dpi
            && matches!(
                contact.gesture,
                Gesture::List | Gesture::Button | Gesture::Playfield
            )
        {
            self.ui_cancel_pointer();
            contact.gesture =
                if contact.gesture == Gesture::List && delta[1].abs() >= delta[0].abs() {
                    Gesture::Scrolling
                } else {
                    Gesture::Cancelled
                };
        }
        match contact.gesture {
            Gesture::Scrolling => {
                let step = SCROLL_ROW * dpi;
                let rows = ((point[1] - contact.scroll_y) / step).trunc() as i32;
                if rows != 0 {
                    self.ui_wheel(winit::event::MouseScrollDelta::LineDelta(0., rows as f32));
                    contact.scroll_y += f64::from(rows) * step;
                }
            }
            Gesture::Slider | Gesture::Marking => self.ui_motion(),
            _ => {}
        }
        self.contact = Some(contact);
        if event.phase == TouchPhase::Ended {
            match contact.gesture {
                Gesture::Button | Gesture::List | Gesture::Slider => {
                    self.ui_pointer_released();
                    self.ui_left(false);
                }
                Gesture::Playfield => {
                    self.click();
                }
                Gesture::Marking => self.ui_right(false),
                Gesture::Scrolling | Gesture::Cancelled => {}
            }
            self.contact = None;
            self.pointer = None;
            self.update_status();
        }
        self.update_pointer_draft();
        self.window.request_redraw();
    }

    pub(super) fn touch_deadline(&self) -> Option<Instant> {
        self.contact
            .filter(|c| {
                c.gesture == Gesture::Playfield
                    && self.chart.document.is_some()
                    && !self.is_player_mode()
            })
            .map(|c| c.began + HOLD)
    }
    pub(super) fn update_touch_hold(&mut self, now: Instant) {
        if self.touch_deadline().is_some_and(|at| at <= now) {
            self.ui_right(true);
            if let Some(contact) = &mut self.contact {
                contact.gesture = Gesture::Marking;
            }
        }
    }
    pub(super) fn cancel_touch(&mut self) {
        self.contact = None;
        self.pointer = None;
        self.ui_cancel_pointer();
        self.window.request_redraw();
    }
}
