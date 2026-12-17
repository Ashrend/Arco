use arco_editor::{
    DragMode as MiddleDragMode, NoteAction, ReselectField, SelectionModifiers, Tool,
};
use arco_playback::Step;
use arco_presentation::ui::i18n::{self, Text};
use arco_presentation::ui::{
    Action, Align, Frame, Panel, RADIUS_CONTROL, Rect, ScrollKind, ScrollRegion, Sprite, tokens,
};
use std::time::{Duration, Instant};
use winit::keyboard::{KeyCode, ModifiersState};

use crate::project::ProjectResult;

use super::{
    ViewportWindow,
    motion::{scroll_bar, scroll_content},
};

const CONTROL: u8 = 1;
const ALT: u8 = 2;
const SHIFT: u8 = 4;
const MULTIPLE: &str = "multiple-selection";
const RANGE: &str = "range-selection";

#[derive(Clone, Copy)]
enum Command {
    Act(Action),
    Hold { rollback: bool },
    GridStep(Step, bool),
    Limit(bool),
    SelectionModifier,
}

struct Binding {
    id: &'static str,
    label: Text,
    key: KeyCode,
    modifiers: u8,
    command: Command,
}

use Action::*;
use Command::*;
use KeyCode::*;

macro_rules! binding {
    ($id:expr, $label:expr, $key:ident, $modifier:expr, $command:expr) => {
        Binding {
            id: $id,
            label: $label,
            key: $key,
            modifiers: $modifier,
            command: $command,
        }
    };
}

const BINDINGS: &[Binding] = &[
    binding!("save", Text::Save, KeyS, CONTROL, Act(Save)),
    binding!("undo", Text::Undo, KeyZ, CONTROL, Act(Action::Undo)),
    binding!("redo", Text::Redo, KeyY, CONTROL, Act(Redo)),
    binding!(
        "copy",
        Text::CopySelection,
        KeyC,
        CONTROL,
        Act(Note(NoteAction::Copy))
    ),
    binding!(
        "cut",
        Text::CutSelection,
        KeyX,
        CONTROL,
        Act(Note(NoteAction::Cut))
    ),
    binding!(
        "delete",
        Text::DeleteSelection,
        Delete,
        0,
        Act(Note(NoteAction::Delete))
    ),
    binding!(
        "mirror",
        Text::MirrorSelection,
        KeyM,
        CONTROL,
        Act(Note(NoteAction::Mirror))
    ),
    binding!(
        "copy-mirror",
        Text::MirrorWhileCopying,
        KeyM,
        0,
        Act(MirrorTransfer)
    ),
    binding!(
        "snap",
        Text::SnapSelection,
        KeyN,
        CONTROL,
        Act(Note(NoteAction::SnapTiming))
    ),
    binding!("play", Text::PlayStop, KeyQ, 0, Act(Play)),
    binding!(
        "hold-play",
        Text::HoldToPlay,
        Space,
        0,
        Hold { rollback: false }
    ),
    binding!(
        "hold-preview",
        Text::QuickPreview,
        Space,
        SHIFT,
        Hold { rollback: true }
    ),
    binding!(
        "tool",
        Text::ToggleCreationTools,
        Backquote,
        0,
        Act(ToggleCreation)
    ),
    binding!(
        "select",
        Text::SelectionMode,
        Digit0,
        0,
        Act(Create(Tool::Select))
    ),
    binding!("tap", Text::TapMode, Digit1, 0, Act(Create(Tool::Tap))),
    binding!("hold", Text::HoldMode, Digit2, 0, Act(Create(Tool::Hold))),
    binding!("arc", Text::ArcMode, Digit3, 0, Act(Create(Tool::Arc))),
    binding!(
        "arctap",
        Text::ArctapMode,
        Digit4,
        0,
        Act(Create(Tool::ArcTap))
    ),
    binding!(
        "arc-line",
        Text::ToggleArcType,
        KeyQ,
        SHIFT,
        Act(ToggleArcLine)
    ),
    binding!(
        "arc-color",
        Text::CycleArcColor,
        KeyW,
        0,
        Act(ToggleArcColor)
    ),
    binding!(
        "arc-curve",
        Text::CycleArcCurve,
        KeyE,
        0,
        Act(CycleArcCurve)
    ),
    binding!(
        "arctap-mode",
        Text::ToggleArctapMode,
        Backslash,
        0,
        Act(ToggleArcTap)
    ),
    binding!("grid", Text::ToggleGrid, Tab, 0, Act(ToggleGrid)),
    binding!(
        "reselect-time",
        Text::ReselectTime,
        F1,
        0,
        Act(Reselect(ReselectField::Timing))
    ),
    binding!(
        "reselect-end-time",
        Text::ReselectEndTime,
        F2,
        0,
        Act(Reselect(ReselectField::EndTiming))
    ),
    binding!(
        "reselect-start-pos",
        Text::ReselectStartPosition,
        F3,
        0,
        Act(Reselect(ReselectField::StartPosition))
    ),
    binding!(
        "reselect-end-pos",
        Text::ReselectEndPosition,
        F4,
        0,
        Act(Reselect(ReselectField::EndPosition))
    ),
    binding!(
        "reselect-lane",
        Text::ReselectLane,
        F5,
        SHIFT,
        Act(Reselect(ReselectField::Lane))
    ),
    binding!(
        "drag-time",
        Text::DragTime,
        F5,
        0,
        Act(DragMode(MiddleDragMode::Time))
    ),
    binding!(
        "drag-position",
        Text::DragPosition,
        F6,
        0,
        Act(DragMode(MiddleDragMode::Position))
    ),
    binding!("camera", Text::SwitchCamera, F6, SHIFT, Act(Camera)),
    binding!(
        "forward",
        Text::ScrollForward,
        ArrowUp,
        0,
        GridStep(Step::Subdivision(4.), true)
    ),
    binding!(
        "backward",
        Text::ScrollBack,
        ArrowDown,
        0,
        GridStep(Step::Subdivision(4.), false)
    ),
    binding!(
        "next-beat",
        Text::NextBeat,
        ArrowRight,
        0,
        GridStep(Step::Beat, true)
    ),
    binding!(
        "previous-beat",
        Text::PreviousBeat,
        ArrowLeft,
        0,
        GridStep(Step::Beat, false)
    ),
    binding!(
        "next-measure",
        Text::NextMeasure,
        PageUp,
        0,
        GridStep(Step::Measure, true)
    ),
    binding!(
        "previous-measure",
        Text::PreviousMeasure,
        PageDown,
        0,
        GridStep(Step::Measure, false)
    ),
    binding!("beginning", Text::JumpToStart, Home, 0, Limit(false)),
    binding!("ending", Text::JumpToEnd, End, 0, Limit(true)),
    binding!(
        MULTIPLE,
        Text::MultiSelect,
        ControlLeft,
        0,
        SelectionModifier
    ),
    binding!(RANGE, Text::RangeSelection, ShiftLeft, 0, SelectionModifier),
];

const HOTKEY_GROUPS: &[(Text, &[&str])] = &[
    (Text::Selection, &[MULTIPLE, RANGE]),
    (Text::EditHotkeys, &["save", "undo", "redo"]),
    (
        Text::SelectionActions,
        &["copy", "cut", "mirror", "copy-mirror", "snap", "delete"],
    ),
    (
        Text::CreationTools,
        &[
            "tool",
            "select",
            "tap",
            "hold",
            "arc",
            "arctap",
            "arc-line",
            "arc-color",
            "arc-curve",
            "arctap-mode",
        ],
    ),
    (
        Text::Reselect,
        &[
            "reselect-time",
            "reselect-end-time",
            "reselect-start-pos",
            "reselect-end-pos",
            "reselect-lane",
        ],
    ),
    (Text::Playback, &["hold-preview", "hold-play", "play"]),
    (
        Text::Navigation,
        &[
            "forward",
            "backward",
            "next-beat",
            "previous-beat",
            "next-measure",
            "previous-measure",
            "beginning",
            "ending",
        ],
    ),
    (Text::MiddleDrag, &["drag-time", "drag-position"]),
    (Text::Other, &["cancel-fixed", "grid", "camera"]),
];

impl ViewportWindow {
    pub(super) fn hotkey_panel(&self, frame: &mut Frame, rect: Rect, now: Instant) {
        const ROW: f32 = 56.;
        const HEADING: f32 = 32.;
        const GROUP_GAP: f32 = 20.;
        let locale = frame.font_locale;
        let reset = Rect::new(rect.right() - 308., rect.y, 308., 44.);
        frame.text(
            Rect::new(
                rect.x,
                rect.y,
                (reset.x - rect.x - 14.).max(0.),
                reset.height,
            ),
            Text::HotkeyHelp.get(locale),
            tokens::FONT_BODY,
            frame.colors.secondary,
            Align::Left,
        );
        frame.button(
            reset,
            ResetHotkeys,
            Text::ResetHotkeys.get(locale),
            tokens::FONT_BUTTON,
            true,
            false,
        );

        let list = Rect::new(
            rect.x,
            rect.y + 56.,
            rect.width - 22.,
            (rect.height - 56.).max(0.),
        );
        let total: f32 = HOTKEY_GROUPS
            .iter()
            .map(|(_, ids)| HEADING + ROW * ids.len() as f32 + GROUP_GAP)
            .sum::<f32>()
            - GROUP_GAP;
        let max = (total - list.height).max(0.);
        let scroll = self.ui.scroll(ScrollKind::Panel);
        let offset = scroll.paint_offset(max, frame.desktop_scale);
        frame.scroll_region(
            list,
            ScrollRegion {
                kind: ScrollKind::Panel,
                max,
                step: ROW,
            },
        );
        scroll_content(frame, list, offset, |frame| {
            let visible_top = list.y + offset;
            let visible_bottom = visible_top + list.height;
            let mut y = list.y;
            for (title, ids) in HOTKEY_GROUPS {
                let card = Rect::new(list.x, y + HEADING, list.width, ids.len() as f32 * ROW);
                if y < visible_bottom && card.bottom() > visible_top {
                    frame.section_label(
                        Rect::new(list.x + 4., y, list.width - 4., HEADING),
                        title.get(locale),
                    );
                    frame.card_section(card);
                    for (index, id) in ids.iter().enumerate() {
                        let row = Rect::new(card.x, card.y + index as f32 * ROW, card.width, ROW);
                        if index > 0 {
                            let hairline = frame.desktop_scale.recip();
                            let mut color = frame.colors.stroke;
                            color[3] = 90;
                            frame.fill(
                                Rect::new(row.x + 18., row.y, row.width - 36., hairline),
                                color,
                            );
                        }
                        if row.y < visible_bottom && row.bottom() > visible_top {
                            self.hotkey_row(frame, row, id, now);
                        }
                    }
                }
                y = card.bottom() + GROUP_GAP;
            }
        });
        scroll_bar(frame, list, HotkeyScroll, scroll, total);
    }

    fn hotkey_row(&self, frame: &mut Frame, row: Rect, id: &str, now: Instant) {
        let locale = frame.font_locale;
        let key = Rect::new(row.right() - 206., row.center()[1] - 18., 188., 36.);
        let label = Rect::new(
            row.x + 22.,
            row.y,
            (key.x - row.x - 38.).max(0.),
            row.height,
        );
        let binding = BINDINGS
            .iter()
            .enumerate()
            .find(|(_, binding)| binding.id == id);
        let title = binding.map_or(Text::Cancel, |(_, binding)| binding.label);
        frame.text(
            label,
            title.get(locale),
            tokens::FONT_BODY,
            frame.colors.text,
            Align::Left,
        );

        if let Some((index, binding)) = binding {
            let capture = self.ui.rebind == Some(index as u8);
            let display = if capture {
                Text::HotkeyCapture.get(locale).into()
            } else {
                frame.label_value(|| self.binding_display(binding))
            };
            frame.button(
                key,
                Hotkey(index as u8),
                &display,
                tokens::FONT_BUTTON,
                true,
                capture,
            );
            if capture
                && self.preferences.ui_motion
                && let Some(start) = self.ui.rebind_started
            {
                let phase = now.saturating_duration_since(start).as_secs_f32().min(0.9) / 0.9;
                let mut color = frame.colors.on_accent;
                color[3] = (140. * (std::f32::consts::PI * phase).sin().max(0.)) as u8;
                frame.ring(key.inset(1.5), RADIUS_CONTROL, 1.5, color);
            }
        } else {
            debug_assert_eq!(id, "cancel-fixed");
            frame.tint(key, Sprite::Control, frame.colors.surface);
            frame.text(
                key,
                "Esc",
                tokens::FONT_BUTTON,
                frame.colors.secondary,
                Align::Center,
            );
        }
    }

    pub(in crate::platform) fn record_hotkey(&mut self, key: KeyCode, repeat: bool) -> bool {
        let locale = self.preferences.ui_locale;
        let Some(index) = self.ui.rebind else {
            return false;
        };
        if key == Escape {
            self.ui.rebind = None;
            self.update_status();
            return true;
        }
        let Some(binding) = BINDINGS.get(index as usize) else {
            self.ui.rebind = None;
            return true;
        };
        let passive = matches!(binding.command, SelectionModifier);
        let modifier = matches!(
            key,
            ControlLeft
                | ControlRight
                | AltLeft
                | AltRight
                | ShiftLeft
                | ShiftRight
                | SuperLeft
                | SuperRight
        );
        if repeat || (!passive && modifier) {
            return true;
        }
        let code = chord(
            key,
            if passive {
                0
            } else {
                modifier_bits(self.modifiers)
            },
        );
        let mut preferences = self.preferences.clone();
        preferences.hotkeys.insert(binding.id.into(), code);
        match preferences.save(&self.preferences_path) {
            Ok(()) => self.preferences = preferences,
            Err(error) => self.announce_error(i18n::could_not_save_shortcuts(locale, error)),
        }
        self.ui.rebind = None;
        self.update_status();
        true
    }

    pub(super) fn reset_hotkeys(&mut self) -> ProjectResult<()> {
        let mut preferences = self.preferences.clone();
        preferences.hotkeys.clear();
        preferences.save(&self.preferences_path)?;
        self.preferences = preferences;
        Ok(())
    }

    fn binding_for(&self, key: KeyCode) -> Option<&'static Binding> {
        binding_for(
            key,
            modifier_bits(self.modifiers),
            &self.preferences.hotkeys,
        )
    }

    pub(in crate::platform) fn execute_hotkey(&mut self, key: KeyCode, repeat: bool) -> bool {
        let Some(binding) = self.binding_for(key) else {
            return false;
        };
        if repeat {
            return true;
        }
        match binding.command {
            Act(action) => {
                let editing = matches!(
                    action,
                    Create(_)
                        | Note(_)
                        | MirrorTransfer
                        | Reselect(_)
                        | Action::Undo
                        | Redo
                        | ToggleArcLine
                        | ToggleArcColor
                        | CycleArcCurve
                        | ToggleArcTap
                        | ToggleCreation
                        | DragMode(_)
                        | Camera
                );
                if !editing || (self.chart.document.is_some() && !self.is_player_mode()) {
                    self.invoke_ui_action(action);
                }
            }
            Hold { .. } | GridStep(..) => {} // Sampled together by update_held_input.
            Limit(end) => self.chart.seek(if end {
                self.chart.end_time()
            } else {
                self.chart.start_time().0
            }),
            SelectionModifier => {}
        }
        true
    }

    pub(in crate::platform) fn update_held_input(&mut self, now: Instant) {
        let enabled = self.messages.is_empty()
            && self.ui.focus.is_none()
            && self.ui.menu.is_none()
            && self.ui.shutter.is_none()
            && self.ui.panel.is_none_or(|p| {
                matches!(
                    p,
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
            });
        let mut preview = None;
        let mut scroll = None;
        if enabled {
            for &key in &self.ui.held_keys {
                let Some(binding) = self.binding_for(key) else {
                    continue;
                };
                match binding.command {
                    Hold { rollback } => preview = Some(preview.unwrap_or(false) || rollback),
                    GridStep(step, forward) => {
                        let rank = match step {
                            Step::Measure => 0,
                            Step::Beat => 2,
                            Step::Subdivision(_) => 4,
                        } + u8::from(!forward);
                        if scroll.is_none_or(|(r, _, _)| rank < r) {
                            scroll = Some((rank, step, forward));
                        }
                    }
                    _ => {}
                }
            }
        }
        self.sync_held_playback(preview, now);
        let Some((rank, step, forward)) = scroll else {
            self.ui.scroll_repeat = None;
            return;
        };
        if ScrollRepeat::due(&mut self.ui.scroll_repeat, rank, now) {
            let step = match step {
                Step::Subdivision(_) => Step::Subdivision(self.chart.grid_density),
                other => other,
            };
            self.chart.seek_grid(step, forward);
            self.update_pointer_draft();
            self.update_status();
        }
    }

    pub(in crate::platform) fn scroll_deadline(&self) -> Option<Instant> {
        self.ui.scroll_repeat.map(|r| r.next)
    }

    pub(in crate::platform) fn selection_modifiers(&self) -> SelectionModifiers {
        let is_held = |id, fallback| {
            self.preferences
                .hotkeys
                .get(id)
                .map_or(fallback, |expected| {
                    self.ui
                        .held_keys
                        .iter()
                        .any(|&key| chord(key, 0) == *expected)
                })
        };
        SelectionModifiers {
            multiple: is_held(MULTIPLE, self.modifiers.control_key()),
            range: is_held(RANGE, self.modifiers.shift_key()),
        }
    }

    fn binding_display(&self, binding: &Binding) -> String {
        let default;
        let code = if let Some(custom) = self.preferences.hotkeys.get(binding.id) {
            custom.as_str()
        } else {
            default = chord(binding.key, binding.modifiers);
            &default
        };
        let Some((modifiers, key)) = code.split_once(':') else {
            return code.into();
        };
        let mask = modifiers.parse::<u8>().unwrap_or_default();
        let mut label = String::new();
        for (bit, name) in [(CONTROL, "Ctrl+"), (ALT, "Alt+"), (SHIFT, "Shift+")] {
            if bit & mask != 0 {
                label.push_str(name);
            }
        }
        let key = match key {
            "ControlLeft" | "ControlRight" => "Ctrl",
            "ShiftLeft" | "ShiftRight" => "Shift",
            "AltLeft" | "AltRight" => "Alt",
            "Backquote" => "`",
            "Backslash" => "\\",
            "ArrowUp" => "Up Arrow",
            "ArrowDown" => "Down Arrow",
            "ArrowLeft" => "Left Arrow",
            "ArrowRight" => "Right Arrow",
            "PageUp" => "Page Up",
            "PageDown" => "Page Down",
            key => key
                .strip_prefix("Key")
                .or_else(|| key.strip_prefix("Digit"))
                .unwrap_or(key),
        };
        label.push_str(key);
        label
    }
}

fn binding_for(
    key: KeyCode,
    modifiers: u8,
    hotkeys: &std::collections::BTreeMap<String, String>,
) -> Option<&'static Binding> {
    let pressed = chord(key, modifiers);
    let active = BINDINGS
        .iter()
        .filter(|binding| !matches!(binding.command, SelectionModifier));
    active
        .clone()
        .find(|binding| hotkeys.get(binding.id) == Some(&pressed))
        .or_else(|| {
            active.clone().find(|binding| {
                !hotkeys.contains_key(binding.id)
                    && binding.modifiers == modifiers
                    && binding.key == key
            })
        })
}

fn modifier_bits(modifiers: ModifiersState) -> u8 {
    (u8::from(modifiers.control_key()) * CONTROL)
        | (u8::from(modifiers.alt_key()) * ALT)
        | (u8::from(modifiers.shift_key()) * SHIFT)
}

fn chord(key: KeyCode, modifiers: u8) -> String {
    format!("{modifiers}:{key:?}")
}

#[derive(Clone, Copy)]
pub(super) struct ScrollRepeat {
    rank: u8,
    next: Instant,
}

impl ScrollRepeat {
    fn due(slot: &mut Option<Self>, rank: u8, now: Instant) -> bool {
        if let Some(active) = slot
            && active.rank == rank
        {
            if now < active.next {
                return false;
            }
            active.next = now + Duration::from_millis(50);
        } else {
            let initial_ms = if rank < 4 { 500 } else { 50 };
            *slot = Some(Self {
                rank,
                next: now + Duration::from_millis(initial_ms),
            });
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn middle_drag_reselect_and_camera_use_configurable_distinct_chords() {
        let mut hotkeys = BTreeMap::new();
        for (key, mods, id) in [
            (F5, 0, "drag-time"),
            (F6, 0, "drag-position"),
            (F5, SHIFT, "reselect-lane"),
            (F6, SHIFT, "camera"),
        ] {
            let binding = binding_for(key, mods, &hotkeys).unwrap();
            assert_eq!(binding.id, id);
            assert!(HOTKEY_GROUPS.iter().any(|(_, ids)| ids.contains(&id)));
            hotkeys.insert(id.into(), chord(key, mods | ALT));
            assert!(binding_for(key, mods, &hotkeys).is_none());
            assert_eq!(binding_for(key, mods | ALT, &hotkeys).unwrap().id, id);
        }
        assert!(matches!(
            binding_for(F5, ALT, &hotkeys).unwrap().command,
            Act(DragMode(MiddleDragMode::Time))
        ));
        assert!(matches!(
            binding_for(F6, ALT, &hotkeys).unwrap().command,
            Act(DragMode(MiddleDragMode::Position))
        ));
    }
}
