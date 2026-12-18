use arco_presentation::ui::ScrollKind;
use arco_presentation::ui::i18n::{self, Text};
use std::time::{Duration, Instant};

use arco_chart::{ChartTimeMs, EventId, EventKind, SceneControl, Timing, TimingGroupAttributes};
use arco_presentation::{
    playfield::parse_grid,
    ui::{Action, EditMark, Hit, Panel, Rect, TextField},
};
use winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    keyboard::{KeyCode, ModifiersState},
};

use super::{MarkingMenu, MarkingPage, ViewportWindow, panels, scene_control};

mod actions;
use crate::{
    platform::{
        chart_view::SourceTimeMs,
        edit_panel::parse_property,
        project_commands::{invalid, parse},
    },
    project::ProjectResult,
};

pub(super) struct TextInput {
    pub field: TextField,
    text: String,
    cursor: usize,
    anchor: usize,
    dirty: bool,
    preedit: Option<(String, usize)>,
}

#[derive(Default)]
pub(super) struct TextPointer {
    drag: Option<TextField>,
    last_click: Option<(TextField, Instant, [f32; 2])>,
}

#[derive(Debug, Eq, PartialEq)]
enum TextPress {
    Focus,
    PlaceCaret,
    SelectAll,
}

impl TextPointer {
    fn press(
        &mut self,
        field: TextField,
        focused: bool,
        now: Instant,
        point: [f32; 2],
    ) -> TextPress {
        self.drag = None;
        let previous = self.last_click.replace((field, now, point));
        if !focused {
            return TextPress::Focus;
        }
        if previous.is_some_and(|(last_field, at, [x, y])| {
            last_field == field
                && now.duration_since(at) < Duration::from_millis(400)
                && (point[0] - x).hypot(point[1] - y) < 4.
        }) {
            self.last_click = None;
            return TextPress::SelectAll;
        }
        self.drag = Some(field);
        TextPress::PlaceCaret
    }

    fn dragged_field(&self, pressed: Option<Action>) -> Option<TextField> {
        self.drag
            .filter(|&field| pressed == Some(Action::Edit(field)))
    }

    fn release(&mut self) {
        self.drag = None;
    }
}

#[derive(Clone, Copy)]
pub(super) struct PropertiesGesture {
    resize: bool,
    pointer: [f32; 2],
    origin: [f32; 2],
    size: [f32; 2],
    scale: f32,
}

// X11 and Wayland serve the selection while its owner is alive.
fn clipboard_handle(slot: &mut Option<arboard::Clipboard>) -> Option<&mut arboard::Clipboard> {
    if slot.is_none() {
        *slot = arboard::Clipboard::new().ok();
    }
    slot.as_mut()
}

impl TextInput {
    pub(super) fn is_dirty(&self) -> bool {
        self.dirty
    }

    fn new(field: TextField, text: String) -> Self {
        Self {
            field,
            cursor: text.len(),
            anchor: 0,
            text,
            dirty: false,
            preedit: None,
        }
    }

    pub fn visible(&self) -> (String, EditMark) {
        let selection = self.selection();
        let mut text = self.text.clone();
        let mut mark = EditMark {
            field: self.field,
            cursor: text[..self.cursor].chars().count(),
            selection: [selection.start, selection.end].map(|byte| text[..byte].chars().count()),
            preedit: false,
        };
        if let Some((pending, caret)) = &self.preedit {
            let start = mark.selection[0];
            mark = EditMark {
                field: self.field,
                cursor: start + caret,
                selection: [start, start + pending.chars().count()],
                preedit: true,
            };
            text.replace_range(selection, pending);
        }
        if self.field == TextField::ObsPassword {
            text = "•".repeat(text.chars().count());
        } else if self.field == TextField::Command
            && let Some(("obs-password", value)) = text.trim_start().split_once(char::is_whitespace)
        {
            let start = text.len() - value.len();
            let mask = "•".repeat(value.chars().count());
            text.replace_range(start.., &mask);
        }
        (text, mark)
    }

    fn selection(&self) -> std::ops::Range<usize> {
        self.anchor.min(self.cursor)..self.anchor.max(self.cursor)
    }

    fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.text.len();
    }

    fn place_caret(&mut self, index: usize, extend: bool) {
        self.cursor = self
            .text
            .char_indices()
            .nth(index)
            .map_or(self.text.len(), |(byte, _)| byte);
        if !extend {
            self.anchor = self.cursor;
        }
    }

    fn replace_selection(&mut self, text: &str) {
        let selection = self.selection();
        self.cursor = selection.start + text.len();
        self.anchor = self.cursor;
        self.dirty |= !selection.is_empty() || !text.is_empty();
        self.text.replace_range(selection, text);
    }

    fn insert(&mut self, text: &str) {
        self.preedit = None;
        let clean: String = text
            .chars()
            .filter(|character| !character.is_control())
            .take(4096)
            .collect();
        if self.text.len().saturating_sub(self.selection().len()) + clean.len() <= 16_384 {
            self.replace_selection(&clean);
        }
    }

    fn key(
        &mut self,
        key: KeyCode,
        text: Option<&str>,
        modifiers: ModifiersState,
        clipboard: &mut Option<arboard::Clipboard>,
    ) {
        match key {
            KeyCode::KeyA if modifiers.control_key() => self.select_all(),
            KeyCode::KeyC | KeyCode::KeyX if modifiers.control_key() => {
                if self.field != TextField::ObsPassword && self.field != TextField::Command {
                    let value = &self.text[self.selection()];
                    if !value.is_empty()
                        && clipboard_handle(clipboard).is_some_and(|c| c.set_text(value).is_ok())
                        && key == KeyCode::KeyX
                    {
                        self.replace_selection("");
                    }
                }
            }
            KeyCode::KeyV if modifiers.control_key() => {
                if let Some(value) = clipboard_handle(clipboard).and_then(|c| c.get_text().ok()) {
                    self.insert(&value);
                }
            }
            KeyCode::ArrowLeft | KeyCode::ArrowRight | KeyCode::Home | KeyCode::End => {
                self.cursor = match key {
                    KeyCode::Home => 0,
                    KeyCode::End => self.text.len(),
                    KeyCode::ArrowLeft
                        if !modifiers.shift_key() && !self.selection().is_empty() =>
                    {
                        self.selection().start
                    }
                    KeyCode::ArrowRight
                        if !modifiers.shift_key() && !self.selection().is_empty() =>
                    {
                        self.selection().end
                    }
                    KeyCode::ArrowLeft => self.previous(),
                    _ => self.next(),
                };
                if !modifiers.shift_key() {
                    self.anchor = self.cursor;
                }
            }
            KeyCode::Backspace | KeyCode::Delete => {
                if self.selection().is_empty() {
                    self.anchor = if key == KeyCode::Backspace {
                        self.previous()
                    } else {
                        self.next()
                    };
                }
                self.replace_selection("");
            }
            _ => {
                if let Some(text) = text.filter(|text| !text.chars().all(char::is_control)) {
                    self.insert(text);
                }
            }
        }
    }

    fn previous(&self) -> usize {
        self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index)
    }

    fn next(&self) -> usize {
        self.text[self.cursor..]
            .chars()
            .next()
            .map_or(self.cursor, |character| self.cursor + character.len_utf8())
    }
}

impl ViewportWindow {
    pub(in crate::platform) fn ui_hit(&self) -> Option<Hit> {
        let layout = self.ui_layout(Instant::now())?;
        let point = layout.logical_point(self.pointer?);
        self.ui_hit_frame(&layout).hit(point)
    }

    pub(in crate::platform) fn playfield_pointer(
        &self,
        layout: &arco_presentation::ui::Layout,
        frame: &arco_presentation::ui::Frame,
    ) -> Option<[f64; 2]> {
        self.editor_background_pointer(layout, frame)
            .filter(|pointer| layout.permits_playfield(layout.logical_point(*pointer)))
    }

    pub(in crate::platform) fn editor_background_pointer(
        &self,
        layout: &arco_presentation::ui::Layout,
        frame: &arco_presentation::ui::Frame,
    ) -> Option<[f64; 2]> {
        let pointer = self.pointer?;
        let point = layout.logical_point(pointer);
        (layout.player == 0.
            && self.chart.document.is_some()
            && !self.is_player_mode()
            && layout.bounds.contains(point)
            && frame.hit(point).is_none())
        .then_some(pointer)
    }

    pub(in crate::platform) fn ui_left(&mut self, pressed: bool) -> bool {
        let now = Instant::now();
        if pressed {
            self.ui.keyboard_focus = None;
        } else {
            self.ui.text_pointer.release();
        }
        let (hit, keep_dropdown, point) = self.ui_layout(now).zip(self.pointer).map_or(
            (None, false, None),
            |(layout, pointer)| {
                let frame = self.ui_hit_frame(&layout);
                let point = layout.logical_point(pointer);
                let hit = frame.hit(point);
                let difficulty_background = (pressed
                    && self.ui.dropdown == Some(Action::DifficultyOptions))
                .then(|| panels::difficulty_menu_background(&layout, frame.dropdown_motion));
                (
                    hit,
                    dropdown_stays_open_on_press(hit, difficulty_background),
                    Some(point),
                )
            },
        );
        let action = hit.and_then(|h| h.action);
        if pressed
            && self.ui.panel == Some(Panel::Command)
            && self.messages.is_empty()
            && let Some((layout, pointer)) = self.ui_layout(Instant::now()).zip(self.pointer)
        {
            let now = Instant::now();
            let left = self.overlay_amount(
                super::motion::OverlayMotion::Command,
                self.ui.panel_opened,
                now,
            );
            let mut rect = panels::dialogs::command_rect(&layout);
            rect.y -= 16. * left;
            if !rect.contains(layout.logical_point(pointer)) {
                self.close_ui_panel();
                self.window.request_redraw();
                return true;
            }
        }
        if pressed && let Some(Action::DismissToast(id)) = action {
            self.apply_ui_action(Action::DismissToast(id));
            return true;
        }
        if self.chart.editor.is_dragging_note() {
            return true;
        }
        self.ui.button_motion = if pressed || action == self.ui.pressed {
            action.map(|a| super::motion::ButtonMotion::new(a, !pressed, Instant::now()))
        } else {
            None
        };
        self.window.request_redraw();
        if !self.messages.is_empty() {
            let action = hit.and_then(|hit| hit.action);
            if pressed {
                self.ui.pressed = action;
                self.ui.slider = hit
                    .filter(|hit| hit.action == Some(Action::MessageScroll))
                    .map(|hit| hit.rect);
                self.drag_ui_slider();
            } else if let Some(pressed) = self.ui.pressed.take()
                && Some(pressed) == action
            {
                self.apply_ui_action(pressed);
            }
            return true;
        }
        if pressed {
            let clear_selection = hit.is_some_and(|hit| hit.editor_chrome)
                && !self.is_player_mode()
                && self.ui.panel.is_none_or(|panel| panel == Panel::Properties)
                && self.ui.menu.is_none()
                && self.ui.dropdown.is_none()
                && !self.selection_modifiers().multiple
                && !self.chart.editor.has_operation()
                && !self.chart.editor.selection().is_empty();
            if action != Some(Action::Radial(arco_presentation::ui::RadialAction::Discard))
                && self
                    .ui
                    .focus
                    .as_ref()
                    .is_some_and(|focus| action != Some(Action::Edit(focus.field)))
            {
                self.commit_field();
            }
            if self.ui.dropdown.is_some() && !keep_dropdown {
                self.set_ui_dropdown(None);
            }
            self.ui.pressed = action;
            self.press_radial_sector(action);
            if let (Some(Action::Edit(field)), Some(hit), Some(point)) = (action, hit, point) {
                self.press_text_field(field, hit.rect, now, point);
                return true;
            }
            self.ui.text_pointer = TextPointer::default();
            if let Some(action @ (Action::DragProperties | Action::ResizeProperties)) = action {
                self.begin_properties_gesture(action == Action::ResizeProperties);
                return true;
            }
            self.ui.slider = hit
                .filter(|hit| hit.action.is_some_and(is_slider))
                .map(|hit| hit.rect);
            self.drag_ui_slider();
            if clear_selection {
                self.chart.editor.set_selection([]);
                self.dismiss_empty_properties();
            }
            return hit.is_some();
        }
        let Some(action) = self.ui.pressed.take() else {
            return hit.is_some();
        };
        if self.release_radial_sector(hit.and_then(|hit| hit.action)) {
            return true;
        }
        if !is_slider(action)
            && !matches!(action, Action::Edit(_))
            && let Some(hit) = hit.filter(|hit| hit.action == Some(action))
        {
            if let Some(from) = hit.segment_origin {
                self.ui.segment_motion = Some((action, from, Instant::now()));
            }
            self.apply_ui_action(action);
        }
        true
    }

    pub(in crate::platform) fn ui_motion(&mut self) {
        if let Some(field) = self.ui.text_pointer.dragged_field(self.ui.pressed) {
            self.move_text_caret(field, Instant::now(), true);
        }
        self.move_properties_gesture();
        self.update_radial_drag();
        self.drag_ui_slider();
        let action = (self.preferences.ui_motion || self.ui.menu.is_some())
            .then(|| self.ui_hit().and_then(|hit| hit.action))
            .flatten();
        self.update_control_hover(Instant::now(), action);
        if let Some(menu) = self.ui.menu.filter(|menu| !menu.pinned)
            && let Some(layout) = self.ui_layout(Instant::now())
            && self.marking_pointer(menu, &layout).is_some()
            && let Some(action) = action
            && self.menu_has_submenu(action)
        {
            if self
                .ui
                .menu_hover
                .is_none_or(|(previous, _)| previous != action)
            {
                self.ui.menu_hover = Some((
                    action,
                    Instant::now() + std::time::Duration::from_millis(400),
                ));
            }
        } else {
            self.ui.menu_hover = None;
        }
    }

    fn begin_properties_gesture(&mut self, resize: bool) {
        let Some((layout, pointer)) = self.ui_layout(Instant::now()).zip(self.pointer) else {
            return;
        };
        let rows = self.properties_row_count();
        let (origin, scale, _) = self.properties_geometry(&layout, rows);
        let size = panels::properties_size(&layout, rows);
        let area = panels::properties_area(&layout);
        let origin = panels::clamp_properties_origin(area, origin, size, scale);
        self.ui.properties_gesture = Some(PropertiesGesture {
            resize,
            pointer: layout.logical_point(pointer),
            origin,
            size,
            scale,
        });
        self.preferences.properties_pos = Some(origin);
        self.preferences.properties_scale = scale;
    }

    fn move_properties_gesture(&mut self) {
        let Some(gesture) = self.ui.properties_gesture else {
            return;
        };
        let Some((layout, pointer)) = self.ui_layout(Instant::now()).zip(self.pointer) else {
            return;
        };
        let [x, y] = layout.logical_point(pointer);
        let [dx, dy] = [x - gesture.pointer[0], y - gesture.pointer[1]];
        let [ox, oy] = gesture.origin;
        let area = panels::properties_area(&layout);
        if gesture.resize {
            let [width, height] = gesture.size;
            // Project the drag onto the panel diagonal so both axes use the same scale.
            let delta = (dx * width + dy * height) / (width * width + height * height);
            let max = panels::properties_max_scale(area, gesture.origin, gesture.size);
            self.preferences.properties_scale = (gesture.scale + delta)
                .clamp(crate::project::Preferences::PROPERTIES_SCALE[0], max);
        } else {
            self.preferences.properties_pos = Some(panels::clamp_properties_origin(
                area,
                [ox + dx, oy + dy],
                gesture.size,
                gesture.scale,
            ));
        }
    }

    fn drag_ui_slider(&mut self) {
        let Some(rect) = self.ui.slider else {
            return;
        };
        let Some(layout) = self.ui_layout(Instant::now()) else {
            return;
        };
        let Some(point) = self.pointer.map(|point| layout.logical_point(point)) else {
            return;
        };
        let fraction = rect.fraction_at(point[0]);
        match self.ui.pressed {
            Some(
                action @ (Action::MessageScroll
                | Action::SettingsOptionsScroll
                | Action::HotkeyScroll
                | Action::SkinScroll
                | Action::PanelScroll
                | Action::PickerScroll),
            ) => {
                let kind = match action {
                    Action::MessageScroll => ScrollKind::Message,
                    Action::SettingsOptionsScroll => ScrollKind::Options,
                    Action::PickerScroll => ScrollKind::Picker,
                    _ => ScrollKind::Panel,
                };
                if let Some(region) = self.ui_hit_frame(&layout).scroll_limits(kind) {
                    let fraction = ((point[1] - rect.y) / rect.height).clamp(0., 1.);
                    self.ui
                        .scroll_mut(kind)
                        .snap(fraction * region.max, region.max);
                }
            }
            Some(Action::Seek) => {
                let (start, end) = self.chart.seek_bar_range();
                self.chart.seek_scrub(
                    start + (f64::from(fraction) * (end - start) as f64).round() as i64,
                );
            }
            Some(Action::Flow) => {
                let velocity = 30 + (fraction * 55.).round() as u32 * 3;
                if self.preferences.velocity != velocity {
                    self.preferences.velocity = velocity;
                    self.chart.configure(&self.preferences);
                }
            }
            Some(Action::VolumeSlider(channel)) => {
                let value = (fraction * 100.).round() as u8;
                if channel == 0 {
                    self.preferences.music_volume = value;
                } else {
                    self.preferences.effect_volume = value;
                }
                self.chart.configure(&self.preferences);
            }
            Some(Action::SpectrumGain) => {
                let [min, max] = crate::project::SpectrumPreferences::GAIN;
                self.preferences.spectrum.gain_db = (min + (max - min) * fraction).round();
            }
            Some(Action::SpectrumFloor) => {
                let [min, max] = crate::project::SpectrumPreferences::FLOOR;
                self.preferences.spectrum.floor_db = (min + (max - min) * fraction).round();
            }
            Some(Action::SpectrumOpacity) => {
                let [min, max] = crate::project::SpectrumPreferences::OPACITY;
                self.preferences.spectrum.opacity =
                    ((min + (max - min) * fraction) * 100.).round() / 100.;
            }
            Some(Action::VideoOpacity) => {
                if let Some(draft) = &mut self.ui.project_settings {
                    draft.active_video_mut().opacity = (fraction * 100.).round() / 100.;
                    draft.set_status(None);
                }
            }
            Some(Action::VideoDarken) => {
                if let Some(draft) = &mut self.ui.project_settings {
                    draft.active_video_mut().darken = (fraction * 100.).round() / 100.;
                    draft.set_status(None);
                }
            }
            _ => {}
        }
    }

    pub(in crate::platform) fn ui_pointer_released(&mut self) {
        self.ui.text_pointer.release();
        let locale = self.preferences.ui_locale;
        if self.ui.properties_gesture.take().is_some() {
            self.ui.pressed = None;
            if let Err(error) = self.preferences.save(&self.preferences_path) {
                self.announce_error(i18n::could_not_save_settings(locale, error));
            }
        }
        if self.ui.slider.take().is_some() && self.ui.pressed == Some(Action::Seek) {
            self.chart.finish_scrub();
        }
        if matches!(
            self.ui.pressed,
            Some(
                Action::Flow
                    | Action::VolumeSlider(_)
                    | Action::SpectrumGain
                    | Action::SpectrumFloor
                    | Action::SpectrumOpacity
            )
        ) && let Err(error) = self.preferences.save(&self.preferences_path)
        {
            self.announce_error(i18n::could_not_save_settings(locale, error));
        }
    }

    pub(in crate::platform) fn ui_cancel_pointer(&mut self) {
        self.ui_pointer_released();
        self.ui.text_pointer = TextPointer::default();
        self.ui.button_motion = None;
        self.ui.pressed = None;
        if let Some(draft) = &mut self.ui.radial {
            draft.cancel_sector_press();
        }
        self.close_marking_menu();
    }

    pub(in crate::platform) fn permits_note_drag(&self) -> bool {
        self.chart.document.is_some()
            && !self.is_player_mode()
            && self.messages.is_empty()
            && self.ui.menu.is_none()
            && self.ui.dropdown.is_none()
            && self.ui.focus.is_none()
            && self.ui.slider.is_none()
            && self.ui.pressed.is_none()
            && self.ui.shutter.is_none()
            && self.ui.panel.is_none_or(|panel| {
                matches!(
                    panel,
                    Panel::Properties
                        | Panel::Timing
                        | Panel::Groups
                        | Panel::AgentMcp
                        | Panel::ExternalTools
                        | Panel::Faults
                        | Panel::Obs
                        | Panel::ProjectSettings
                        | Panel::Command
                )
            })
    }

    pub(in crate::platform) fn ui_right(&mut self, pressed: bool) {
        if !self.messages.is_empty() {
            return;
        }
        if pressed {
            if !self.is_player_mode() && self.chart.document.is_some() && self.ui_hit().is_none() {
                self.open_marking_menu(false);
            }
        } else if let Some(menu) = self.ui.menu.filter(|menu| !menu.pinned) {
            let action = self
                .ui_layout(Instant::now())
                .and_then(|layout| self.marking_pointer(menu, &layout))
                .and_then(|_| self.ui_hit())
                .and_then(|hit| hit.action);
            self.ui.menu_hover = None;
            if let Some(action) = action {
                self.apply_ui_action(action);
            } else {
                self.close_marking_menu();
            }
        }
        self.window.request_redraw();
    }

    pub(in crate::platform) fn open_marking_menu(&mut self, pinned: bool) {
        self.chart.editor.cancel_note_drag();
        let Some(layout) = self.ui_layout(Instant::now()) else {
            return;
        };
        let origin = self
            .pointer
            .map_or(layout.bounds.center(), |point| layout.logical_point(point));
        let index = if self.chart.editor.has_operation() {
            2
        } else {
            usize::from(self.chart.editor.creation_enabled())
        };
        let page = MarkingPage::from_page_id(
            &self.radial_menu.profile().entries[index],
            &mut self.ui.dynamic_menu_pages,
        );
        self.close_marking_menu();
        self.ui.closing_menu = None;
        let menu = MarkingMenu {
            origin,
            pinned,
            page,
            entered: Instant::now(),
        };
        self.ui.menu_items = self.resolve_marking_items(menu);
        self.ui.menu = Some(menu);
        self.sync_properties_visibility(menu.entered);
        self.window.request_redraw();
    }

    pub(in crate::platform) fn ui_has_slider(&self) -> bool {
        self.ui.slider.is_some() || self.ui.properties_gesture.is_some()
    }

    pub(in crate::platform) fn dragging_seek_bar(&self) -> bool {
        self.ui.slider.is_some() && self.ui.pressed == Some(Action::Seek)
    }

    pub(in crate::platform) fn touch_can_scroll(&self) -> bool {
        let now = Instant::now();
        self.ui_layout(now)
            .zip(self.pointer)
            .is_some_and(|(layout, pointer)| {
                self.ui_hit_frame(&layout)
                    .scroll_at(layout.logical_point(pointer))
                    .is_some_and(|(region, _)| region.max > 0.)
            })
    }

    pub(in crate::platform) fn ui_wheel(&mut self, delta: winit::event::MouseScrollDelta) -> bool {
        let now = Instant::now();
        let Some((layout, pointer)) = self.ui_layout(now).zip(self.pointer) else {
            return true;
        };
        let point = layout.logical_point(pointer);
        let frame = self.ui_hit_frame(&layout);
        let region = frame.scroll_at(point).or_else(|| {
            if self.ui.dropdown.is_some() && frame.hit(point).is_some() {
                frame
                    .scroll_limits(ScrollKind::Options)
                    .map(|region| (region, 1.))
            } else {
                None
            }
        });
        if let Some((region, layer_scale)) = region
            && (self.messages.is_empty() || region.kind == ScrollKind::Message)
        {
            let pixels = match delta {
                winit::event::MouseScrollDelta::LineDelta(_, y) => y * region.step * 1.5,
                winit::event::MouseScrollDelta::PixelDelta(point) => {
                    point.y as f32 / (layout.scale * layer_scale)
                }
            };
            self.ui.scroll_mut(region.kind).move_by(
                -pixels,
                region.max,
                now,
                self.preferences.ui_motion,
            );
            self.window.request_redraw();
            return true;
        }
        !self.messages.is_empty()
            || self.ui.menu.is_some()
            || self.ui.focus.is_some()
            || frame.hit(point).is_some()
            || !layout.permits_playfield(point)
    }

    pub(in crate::platform) fn traverse_ui(&mut self, key: KeyCode) -> bool {
        if self.ui.rebind.is_some() || self.ui.menu.is_some() || self.ui_switching_document() {
            return false;
        }
        if key == KeyCode::Tab {
            // In the viewport Tab is the user's grid shortcut. Dialogs own their focus traversal.
            if self.messages.is_empty()
                && self.ui.panel.is_none()
                && self.ui.focus.is_none()
                && self.ui.keyboard_focus.is_none()
            {
                return false;
            }
            let Some(layout) = self.ui_layout(Instant::now()) else {
                return false;
            };
            if layout.player != 0. && self.ui.panel != Some(Panel::Exit) {
                return false;
            }
            let current = self
                .ui
                .focus
                .as_ref()
                .map(|f| Action::Edit(f.field))
                .or(self.ui.keyboard_focus);
            if self.ui.focus.is_some() {
                self.commit_field();
            }
            self.ui.keyboard_focus = self
                .ui_hit_frame(&layout)
                .next_focus(current, self.modifiers.shift_key());
        } else if self.ui.focus.is_none()
            && let Some(action) = self.ui.keyboard_focus
        {
            if key == KeyCode::Escape {
                self.ui.keyboard_focus = None;
            } else if matches!(key, KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space) {
                let now = Instant::now();
                if self.preferences.ui_motion
                    && let Some(from) = self
                        .ui_layout(now)
                        .and_then(|layout| self.ui_hit_frame(&layout).segment_origin(action))
                {
                    self.ui.segment_motion = Some((action, from, now));
                }
                self.ui.button_motion = Some(super::motion::ButtonMotion::new(
                    action,
                    true,
                    Instant::now(),
                ));
                if let Action::Edit(field) = action {
                    self.focus_field(field, None);
                } else {
                    self.apply_ui_action(action);
                }
                self.ui.keyboard_focus = None;
            } else {
                return false;
            }
        } else {
            return false;
        }
        self.window.request_redraw();
        true
    }

    pub(in crate::platform) fn ui_focused_key(&mut self, key: KeyCode, text: Option<&str>) -> bool {
        if key == KeyCode::Escape
            && self.ui.dropdown.is_none()
            && self
                .ui
                .focus
                .as_ref()
                .is_some_and(|input| matches!(input.field, TextField::Property(_)))
        {
            self.clear_focus();
        }
        if self.ui.focus.is_some() {
            match key {
                KeyCode::Escape => {
                    let panel = self.ui.panel;
                    if panel.is_some_and(super::is_settings_panel) && self.ui.dropdown.is_some() {
                        self.set_ui_dropdown(None);
                        self.clear_focus();
                    } else if panel.is_some_and(|panel| {
                        panel == Panel::Command || super::is_settings_panel(panel)
                    }) {
                        self.close_ui_panel();
                    } else {
                        self.clear_focus();
                    }
                }
                KeyCode::Enter | KeyCode::NumpadEnter => self.commit_field(),
                _ => {
                    self.ui.focus.as_mut().unwrap().key(
                        key,
                        text,
                        self.modifiers,
                        &mut self.ui.clipboard,
                    );
                    self.preview_input();
                }
            }
            self.update_status();
            return true;
        }
        if key == KeyCode::Escape
            && (self.ui.panel.is_some() || self.ui.menu.is_some() || self.ui.dropdown.is_some())
        {
            if self.ui.panel == Some(Panel::Properties)
                && self.ui.menu.is_none()
                && self.ui.dropdown.is_none()
                && !self.chart.editor.selection().is_empty()
            {
                return false;
            }
            if self.ui.rebind.take().is_none() {
                if self.ui.dropdown.is_some() {
                    self.set_ui_dropdown(None);
                } else if self.ui.menu.is_some() {
                    self.close_marking_menu();
                } else {
                    self.close_ui_panel();
                }
            }
            self.update_status();
            return true;
        }
        self.ui.menu.is_some()
            || self.ui.panel.is_some_and(|panel| {
                !matches!(
                    panel,
                    Panel::Properties
                        | Panel::Timing
                        | Panel::Groups
                        | Panel::AgentMcp
                        | Panel::ExternalTools
                        | Panel::Faults
                        | Panel::Obs
                        | Panel::ProjectSettings
                        | Panel::Command
                )
            })
    }

    pub(in crate::platform) fn ui_ime(&mut self, text: &str) {
        if let Some(input) = &mut self.ui.focus {
            input.insert(text);
            self.preview_input();
            self.update_status();
        }
    }

    pub(in crate::platform) fn ui_preedit(&mut self, text: String, caret: Option<(usize, usize)>) {
        if let Some(input) = &mut self.ui.focus {
            let index = caret
                .and_then(|(_, end)| text.get(..end))
                .map_or_else(|| text.chars().count(), |before| before.chars().count());
            input.preedit = (!text.is_empty()).then_some((text, index));
            self.window.request_redraw();
        }
    }

    fn preview_input(&mut self) {
        let Some(input) = self.ui.focus.as_ref().filter(|input| input.dirty) else {
            return;
        };
        match input.field {
            TextField::Time => {
                if let Ok(time) = input.text.parse::<i32>() {
                    self.seek_displayed_time(i64::from(time));
                }
            }
            TextField::SkinSearch => {
                self.ui.skin_search.clone_from(&input.text);
                self.ui.reset_scroll(ScrollKind::Panel);
            }
            TextField::Radial(arco_presentation::ui::RadialField::Search) => {
                self.search_radial(&input.text.clone())
            }
            _ => {}
        }
    }

    fn seek_displayed_time(&mut self, value: i64) {
        if self.ui.chart_clock {
            self.chart.seek(value);
        } else {
            self.chart.seek_source(SourceTimeMs(value));
        }
    }

    fn press_text_field(&mut self, field: TextField, rect: Rect, now: Instant, point: [f32; 2]) {
        let focus = self.ui.focus.as_mut().filter(|input| input.field == field);
        match self
            .ui
            .text_pointer
            .press(field, focus.is_some(), now, point)
        {
            TextPress::Focus => self.focus_field(field, Some(rect)),
            TextPress::SelectAll => {
                if let Some(input) = focus {
                    input.preedit = None;
                    input.select_all();
                }
            }
            TextPress::PlaceCaret => {
                if let Some(input) = focus {
                    input.preedit = None;
                }
                self.move_text_caret(field, now, self.modifiers.shift_key());
            }
        }
    }

    fn move_text_caret(&mut self, field: TextField, now: Instant, extend: bool) {
        let Some((value, mark)) = self.ui_focus_value(field) else {
            return;
        };
        let Some(pointer) = self.pointer else {
            return;
        };
        let index = self
            .graphics
            .text_caret_index(&value, mark, pointer)
            .or_else(|| {
                let layout = self.ui_layout(now)?;
                let frame = self.ui_frame_at(&layout, now);
                self.graphics.measure_text_caret(
                    &layout,
                    &frame,
                    field,
                    layout.logical_point(pointer),
                )
            });
        if let Some(index) = index
            && let Some(input) = &mut self.ui.focus
        {
            input.place_caret(index, extend);
        }
    }

    fn focus_field(&mut self, field: TextField, source: Option<Rect>) {
        if self
            .ui
            .focus
            .as_ref()
            .is_some_and(|input| input.field == field)
        {
            return;
        }
        self.ui.focus = Some(TextInput::new(field, self.field_value(field)));
        self.window.set_ime_allowed(true);
        if let Some(rect) = source
            && let Some(layout) = self.ui_layout(Instant::now())
        {
            self.window.set_ime_cursor_area(
                PhysicalPosition::new(rect.x * layout.scale, rect.y * layout.scale),
                PhysicalSize::new(rect.width * layout.scale, rect.height * layout.scale),
            );
        }
    }

    fn field_value(&self, field: TextField) -> String {
        let preferences = &self.preferences;
        let project = self
            .chart
            .document
            .as_ref()
            .and_then(|doc| doc.project.as_ref());
        match field {
            TextField::Time => if self.ui.chart_clock {
                self.chart.time().0
            } else {
                self.chart.source_time().0
            }
            .to_string(),
            TextField::Velocity => format!("{:.1}", preferences.velocity as f32 / 30.),
            TextField::BaseBpm => self.chart.base_bpm().to_string(),
            TextField::Offset => self.chart.editor.chart().audio_offset.0.to_string(),
            TextField::Title => project
                .and_then(|project| project.metadata.title.clone())
                .unwrap_or_default(),
            TextField::Artist => project
                .and_then(|project| project.metadata.artist.clone())
                .unwrap_or_default(),
            TextField::Rating => project
                .map(|project| {
                    project
                        .metadata
                        .difficulty_rating_display(project.difficulty)
                        .into_owned()
                })
                .unwrap_or_default(),
            TextField::Density => self.chart.grid_density.to_string(),
            TextField::Property(field) => match self.chart.editor.property(field) {
                arco_editor::PropertyState::Uniform(value) => {
                    crate::platform::edit_panel::property_value(value, &self.chart)
                }
                _ => String::new(),
            },
            TextField::Timing(id) => self
                .timing(id)
                .as_ref()
                .map(timing_text)
                .unwrap_or_default(),
            TextField::SceneControl(id) => self
                .scene_control(id)
                .map(scene_control::row_text)
                .unwrap_or_default(),
            TextField::GroupAttributes(id) => self
                .chart
                .editor
                .chart()
                .timing_groups()
                .iter()
                .find(|group| group.id == id)
                .map(|group| group.attributes.as_str().to_string())
                .unwrap_or_default(),
            TextField::UndoLimit => preferences.undo_buffer_size.to_string(),
            TextField::ArcNodeTimeTolerance => preferences.arc_node_time_tolerance_ms.to_string(),
            TextField::ArcNodePositionTolerance => {
                preferences.arc_node_position_tolerance.to_string()
            }
            TextField::GlobalOffset => preferences.global_audio_offset.to_string(),
            TextField::ObsHost => self.obs.settings().ip.clone(),
            TextField::ObsPort => self.obs.settings().port.to_string(),
            TextField::ObsPassword => self.obs.settings().password.clone(),
            TextField::McpPort => self.preferences.mcp_port.to_string(),
            TextField::GridX => preferences.grid_x.clone(),
            TextField::GridY => preferences.grid_y.clone(),
            TextField::SkinSearch => self.ui.skin_search.clone(),
            TextField::Radial(field) => self.radial_field(field),
            TextField::ExternalToolParam(index) => self
                .ui
                .external_tool
                .as_ref()
                .and_then(|draft| draft.values.get(usize::from(index)))
                .cloned()
                .unwrap_or_default(),
            TextField::MusicVolume => volume_text(preferences.music_volume),
            TextField::EffectVolume => volume_text(preferences.effect_volume),
            TextField::AudioDeviceBuffer => preferences.audio_output.device_frames.to_string(),
            TextField::AudioInputBuffer => preferences.audio_output.input_frames.to_string(),
            TextField::Project(field) => self
                .ui
                .project_settings
                .as_ref()
                .map_or_else(String::new, |draft| draft.value(field)),
            TextField::Songlist(field) => self
                .ui
                .project_settings
                .as_ref()
                .map_or_else(String::new, |draft| draft.songlist.value(field)),
            TextField::Command => String::new(),
        }
    }

    fn commit_field(&mut self) {
        let locale = self.preferences.ui_locale;
        let Some(input) = self.ui.focus.take() else {
            return;
        };
        self.ui.text_pointer = TextPointer::default();
        self.window.set_ime_allowed(false);
        if input.field == TextField::Command {
            self.close_ui_panel();
        }
        if input.dirty
            && let Err(error) = self.apply_field(input.field, &input.text)
        {
            if matches!(
                input.field,
                TextField::AudioDeviceBuffer | TextField::AudioInputBuffer
            ) {
                self.messages.push_back(super::Message::error(
                    Text::AudioSettings.get(locale),
                    &crate::project::Issue::from_error(error.as_ref()).localized(locale),
                ));
            } else {
                self.announce_error(
                    crate::project::Issue::from_error(error.as_ref())
                        .localized(self.preferences.ui_locale),
                );
            }
        }
        self.chart.refresh_timeline();
    }

    fn apply_field(&mut self, field: TextField, input: &str) -> ProjectResult<()> {
        let locale = self.preferences.ui_locale;
        let input = if matches!(field, TextField::ExternalToolParam(_) | TextField::Rating) {
            input
        } else {
            input.trim()
        };
        match field {
            TextField::Project(field) => {
                if let Some(draft) = &mut self.ui.project_settings {
                    draft.edit(field, input);
                }
            }
            TextField::Songlist(field) => {
                if let Some(draft) = &mut self.ui.project_settings {
                    draft.songlist.edit(field, input);
                }
            }
            TextField::Command => return self.run_ui_command(input),
            TextField::SkinSearch => return Ok(()),
            TextField::Radial(field) => return self.edit_radial_field(field, input),
            TextField::ExternalToolParam(index) => {
                if let Some(value) = self
                    .ui
                    .external_tool
                    .as_mut()
                    .and_then(|draft| draft.values.get_mut(usize::from(index)))
                {
                    *value = input.to_owned();
                }
            }
            TextField::Time => self.seek_displayed_time(i64::from(parse::<i32>(input)?)),
            TextField::Velocity => {
                let velocity: f32 = parse(input)?;
                if !velocity.is_finite() {
                    return Err(invalid(Text::EnterAValidScrollSpeed.get(locale)));
                }
                self.run_ui_command(&format!(
                    "velocity {}",
                    (velocity * 30.).round().clamp(30., 195.) as u32
                ))?;
            }
            TextField::Density => {
                let density: f32 = parse(input)?;
                if !density.is_finite() || density <= 0. || density > 64. {
                    return Err(invalid(Text::SubdivisionMustBeGreaterThan0And.get(locale)));
                }
                self.chart.grid_density = density;
            }
            TextField::Property(field) => {
                let property = parse_property(field, input, &self.chart)?;
                self.chart.editor.set_property(property)?;
            }
            TextField::Timing(id) => {
                let mut timing = self
                    .timing(id)
                    .ok_or_else(|| invalid(Text::TimingNoLongerExists.get(locale)))?;
                let mut parts = input.split(',').map(str::trim);
                let [time, bpm, beats] = std::array::from_fn(|_| parts.next().unwrap_or_default());
                timing.timing = ChartTimeMs(i64::from(parse::<i32>(time)?));
                timing.bpm = parse(bpm)?;
                timing.beats_per_line = parse(beats)?;
                self.chart.editor.edit_timing(id, timing)?;
            }
            TextField::SceneControl(id) => {
                let previous = self
                    .scene_control(id)
                    .ok_or(arco_editor::EditError::UnknownEvent)?;
                let control = scene_control::parse_row(input, previous, locale)?;
                self.chart.editor.edit_scene_control(id, control)?;
            }
            TextField::GroupAttributes(id) => {
                self.chart
                    .editor
                    .set_group_attributes(id, TimingGroupAttributes::from_text(input))?;
            }
            TextField::GridX | TextField::GridY => {
                let positions = parse_grid(input)
                    .ok_or_else(|| invalid(Text::CoordinateFormat05150.get(locale)))?;
                let mut prefs = self.preferences.clone();
                if field == TextField::GridX {
                    prefs.grid_x = input.into();
                } else {
                    prefs.grid_y = input.into();
                }
                prefs.save(&self.preferences_path)?;
                self.preferences = prefs;
                if field == TextField::GridX {
                    self.playfield.grid_x = Some(positions);
                } else {
                    self.playfield.grid_y = Some(positions);
                }
            }
            TextField::ArcNodeTimeTolerance | TextField::ArcNodePositionTolerance => {
                let mut prefs = self.preferences.clone();
                if field == TextField::ArcNodeTimeTolerance {
                    prefs.arc_node_time_tolerance_ms = parse::<i32>(input)?.clamp(0, 50) as u32;
                } else {
                    let value: f32 = parse(input)?;
                    if !value.is_finite() {
                        return Err(invalid(Text::InvalidArcNodePositionTolerance.get(locale)));
                    }
                    prefs.arc_node_position_tolerance = value.clamp(0., 0.5);
                }
                prefs.save(&self.preferences_path)?;
                self.preferences = prefs;
                self.chart.configure(&self.preferences);
            }
            TextField::MusicVolume | TextField::EffectVolume => {
                let value: f32 = parse(input)?;
                if !value.is_finite() {
                    return Err(invalid(Text::EnterAValidVolume.get(locale)));
                }
                let value = (value.clamp(0., 1.) * 100.).round() as u8;
                let mut prefs = self.preferences.clone();
                match field {
                    TextField::MusicVolume => prefs.music_volume = value,
                    _ => prefs.effect_volume = value,
                }
                prefs.save(&self.preferences_path)?;
                self.preferences = prefs;
                self.chart.configure(&self.preferences);
            }
            TextField::Rating => {
                let notice = self.edit_project("rating", input)?;
                self.announce_info(notice);
            }
            field => {
                let name = match field {
                    TextField::BaseBpm => "bpm",
                    TextField::Offset => "offset",
                    TextField::Title => "title",
                    TextField::Artist => "artist",
                    TextField::UndoLimit => "undo",
                    TextField::GlobalOffset => "global-offset",
                    TextField::AudioDeviceBuffer => "audio-device-buffer",
                    TextField::AudioInputBuffer => "audio-input-buffer",
                    TextField::ObsHost => "obs-host",
                    TextField::ObsPort => "obs-port",
                    TextField::ObsPassword => "obs-password",
                    TextField::McpPort => "mcp-port",
                    _ => unreachable!(),
                };
                self.run_ui_command(&format!("{name} {input}"))?;
            }
        }
        Ok(())
    }

    pub(in crate::platform) fn open_ui_command(&mut self) {
        self.show_ui_panel(Panel::Command);
        self.focus_field(TextField::Command, None);
    }

    pub(in crate::platform) fn open_project_folder(&mut self) {
        self.apply_ui_action(Action::Open);
    }
    pub(in crate::platform) fn invoke_ui_action(&mut self, action: Action) {
        self.apply_ui_action(action);
    }

    fn timing(&self, id: EventId) -> Option<Timing> {
        let note = self.chart.editor.chart().locate_note(id)?;
        if let EventKind::Timing(timing) = &note.event.kind {
            Some(timing.clone())
        } else {
            None
        }
    }

    fn scene_control(&self, id: EventId) -> Option<&SceneControl> {
        match &self.chart.editor.chart().locate_note(id)?.event.kind {
            EventKind::SceneControl(control) => Some(control),
            _ => None,
        }
    }
}

fn dropdown_stays_open_on_press(hit: Option<Hit>, difficulty_background: Option<Rect>) -> bool {
    hit.is_some_and(|hit| match hit.action {
        Some(Action::Edit(TextField::Rating)) => difficulty_background.is_some(),
        Some(action) => is_dropdown(action),
        None => difficulty_background == Some(hit.rect),
    })
}

fn is_dropdown(action: Action) -> bool {
    matches!(
        action,
        Action::DifficultyOptions
            | Action::Difficulty(_)
            | Action::TimingGroupOptions
            | Action::SceneControlOptions
            | Action::SceneControlChoice(_)
            | Action::PropertyOptions(_)
            | Action::SelectLanguage(_)
            | Action::Language
            | Action::Resolution
            | Action::Fps
            | Action::AudioApi
            | Action::Radial(
                arco_presentation::ui::RadialAction::More
                    | arco_presentation::ui::RadialAction::ConditionOptions
                    | arco_presentation::ui::RadialAction::ParamOptions(_)
                    | arco_presentation::ui::RadialAction::ParamChoice(_, _)
                    | arco_presentation::ui::RadialAction::Condition(_)
                    | arco_presentation::ui::RadialAction::Import
                    | arco_presentation::ui::RadialAction::Export
                    | arco_presentation::ui::RadialAction::Reset
            )
            | Action::SelectAudioApi(_)
            | Action::SkinSelect(_)
            | Action::Group(_)
            | Action::PropertyGroup(_)
            | Action::PropertyChoice(_, _)
            | Action::SelectResolution(_)
            | Action::SelectFps(_)
            | Action::SettingsOptionsScroll
            | Action::SkinSide(_)
            | Action::SkinChoice(_, _)
    )
}

fn is_slider(action: Action) -> bool {
    matches!(
        action,
        Action::Seek
            | Action::Flow
            | Action::VolumeSlider(_)
            | Action::SpectrumGain
            | Action::SpectrumFloor
            | Action::SpectrumOpacity
            | Action::VideoOpacity
            | Action::VideoDarken
            | Action::HotkeyScroll
            | Action::PanelScroll
            | Action::PickerScroll
            | Action::SkinScroll
            | Action::SettingsOptionsScroll
    )
}

pub(super) fn volume_text(volume: u8) -> String {
    (f32::from(volume) / 100.).to_string()
}

pub(super) fn timing_text(timing: &Timing) -> String {
    format!(
        "{},{:.2},{:.2}",
        timing.timing.0, timing.bpm, timing.beats_per_line
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use arco_presentation::ui::Frame;

    #[test]
    fn click_drag_shift_click_and_double_click_keep_utf8_selection_boundaries() {
        let field = TextField::Title;
        let pressed = Some(Action::Edit(field));
        let mut pointer = TextPointer::default();
        let now = Instant::now();
        assert_eq!(
            pointer.press(field, false, now, [10., 10.]),
            TextPress::Focus
        );
        let mut input = TextInput::new(field, "a譜かな🙂z".into());
        assert_eq!(&input.text[input.selection()], "a譜かな🙂z");
        assert_eq!(pointer.dragged_field(pressed), None);

        assert_eq!(
            pointer.press(field, true, now + Duration::from_millis(80), [45., 10.]),
            TextPress::PlaceCaret
        );
        input.place_caret(2, false);
        assert_eq!(input.selection(), 4..4);
        assert_eq!(pointer.dragged_field(pressed), Some(field));
        assert_eq!(
            pointer.dragged_field(Some(Action::Edit(TextField::Artist))),
            None
        );
        input.place_caret(5, true);
        assert_eq!(&input.text[input.selection()], "かな🙂");
        pointer.release();
        assert_eq!(pointer.dragged_field(pressed), None);

        let shift_click = now + Duration::from_millis(600);
        assert_eq!(
            pointer.press(field, true, shift_click, [22., 10.]),
            TextPress::PlaceCaret
        );
        input.place_caret(0, true);
        assert_eq!(&input.text[input.selection()], "a譜");
        assert_eq!(input.anchor, 4);
        assert_eq!(
            pointer.press(
                field,
                true,
                shift_click + Duration::from_millis(120),
                [24., 11.]
            ),
            TextPress::SelectAll
        );
        input.select_all();
        assert_eq!(input.selection(), 0..input.text.len());
        assert_eq!(pointer.dragged_field(pressed), None);
        assert_eq!(
            pointer.press(
                field,
                true,
                shift_click + Duration::from_millis(160),
                [24., 11.]
            ),
            TextPress::PlaceCaret
        );

        let mut clipboard = None;
        input.key(
            KeyCode::ArrowRight,
            None,
            ModifiersState::empty(),
            &mut clipboard,
        );
        assert_eq!(input.cursor, input.text.len());
        input.key(
            KeyCode::ArrowLeft,
            None,
            ModifiersState::empty(),
            &mut clipboard,
        );
        assert_eq!(&input.text[input.cursor..], "z");
        input.select_all();
        input.key(
            KeyCode::ArrowLeft,
            None,
            ModifiersState::empty(),
            &mut clipboard,
        );
        assert_eq!(input.selection(), 0..0);
    }

    #[test]
    fn masked_labels_keep_the_original_character_indices() {
        let mut password = TextInput::new(TextField::ObsPassword, "x文🙂z".into());
        assert_eq!(password.visible().0, "••••");
        password.place_caret(3, false);
        assert_eq!(password.cursor, "x文🙂".len());
        assert_eq!(password.visible().1.cursor, 3);

        let prefix = "  obs-password\t";
        let command = format!("{prefix}  あ🙂 ");
        let mut input = TextInput::new(TextField::Command, command.clone());
        assert_eq!(input.visible().0, format!("{prefix}•••••"));
        input.place_caret(prefix.chars().count() + 4, false);
        assert_eq!(&command[input.cursor..], " ");
    }

    #[test]
    fn difficulty_dropdown_keeps_focusable_input_and_blank_space_open() {
        let panel = Rect::new(20., 20., 120., 80.);
        let edit = Rect::new(28., 70., 52., 20.);
        let card = Rect::new(28., 28., 30., 28.);
        let outside = Rect::new(20., 0., 120., 18.);
        let mut frame = Frame::hits_only(None, None);
        frame.block(outside);
        frame.flyout(panel);
        frame.control(edit, Action::Edit(TextField::Rating), true);
        frame.region(card, Action::Difficulty(2));
        for point in [edit.center(), card.center(), [120., 80.]] {
            assert!(dropdown_stays_open_on_press(frame.hit(point), Some(panel)));
        }
        for point in [outside.center(), [0., 0.]] {
            assert!(!dropdown_stays_open_on_press(frame.hit(point), Some(panel)));
        }
        assert!(!dropdown_stays_open_on_press(
            frame.hit(edit.center()),
            None
        ));
    }
}
