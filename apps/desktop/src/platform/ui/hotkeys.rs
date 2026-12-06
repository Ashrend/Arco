use arcade_editor::{NoteAction, ReselectField, SelectionModifiers, Tool};
use arcade_playback::Step;
use arcade_presentation::ui::{Action, Align, Frame, Panel, Rect};
use std::time::{Duration, Instant};
use winit::keyboard::{KeyCode, ModifiersState};

use crate::project::ProjectResult;

use super::ViewportWindow;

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
    label: &'static str,
    key: KeyCode,
    modifiers: u8,
    command: Command,
}

use Action::*;
use Command::*;
use KeyCode::*;

macro_rules! binding {
    ($id:expr, $label:literal, $key:ident, $modifier:expr, $command:expr) => {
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
    binding!("save", "保存", KeyS, CONTROL, Act(Save)),
    binding!("undo", "撤销", KeyZ, CONTROL, Act(Action::Undo)),
    binding!("redo", "重做", KeyY, CONTROL, Act(Redo)),
    binding!(
        "copy",
        "复制所选",
        KeyC,
        CONTROL,
        Act(Note(NoteAction::Copy))
    ),
    binding!("cut", "剪切所选", KeyX, CONTROL, Act(Note(NoteAction::Cut))),
    binding!(
        "delete",
        "删除所选",
        Delete,
        0,
        Act(Note(NoteAction::Delete))
    ),
    binding!(
        "mirror",
        "镜像所选",
        KeyM,
        CONTROL,
        Act(Note(NoteAction::Mirror))
    ),
    binding!(
        "snap",
        "时间对齐所选",
        KeyN,
        CONTROL,
        Act(Note(NoteAction::SnapTiming))
    ),
    binding!("play", "播放 / 停止", KeyQ, 0, Act(Play)),
    binding!(
        "hold-play",
        "仅在按下时播放",
        Space,
        0,
        Hold { rollback: false }
    ),
    binding!(
        "hold-preview",
        "快速预览",
        Space,
        SHIFT,
        Hold { rollback: true }
    ),
    binding!("tool", "切换点立得", Backquote, 0, Act(ToggleCreation)),
    binding!("select", "不创建模式", Digit0, 0, Act(Create(Tool::Select))),
    binding!("tap", "Tap模式", Digit1, 0, Act(Create(Tool::Tap))),
    binding!("hold", "Hold模式", Digit2, 0, Act(Create(Tool::Hold))),
    binding!("arc", "Arc模式", Digit3, 0, Act(Create(Tool::Arc))),
    binding!("arctap", "ArcTap模式", Digit4, 0, Act(Create(Tool::ArcTap))),
    binding!("arc-line", "切换Arc虚实", KeyQ, SHIFT, Act(ToggleArcLine)),
    binding!("arc-color", "切换Arc颜色", KeyW, 0, Act(ToggleArcColor)),
    binding!("arc-curve", "切换Arc曲线类型", KeyE, 0, Act(CycleArcCurve)),
    binding!(
        "arctap-mode",
        "切换 ArcTap 模式",
        Backslash,
        0,
        Act(ToggleArcTap)
    ),
    binding!("grid", "切换网格线", Tab, 0, Act(ToggleGrid)),
    binding!(
        "reselect-time",
        "重新选择时间",
        F1,
        0,
        Act(Reselect(ReselectField::Timing))
    ),
    binding!(
        "reselect-end-time",
        "重新选择结束时间",
        F2,
        0,
        Act(Reselect(ReselectField::EndTiming))
    ),
    binding!(
        "reselect-start-pos",
        "重新选择开始位置",
        F3,
        0,
        Act(Reselect(ReselectField::StartPosition))
    ),
    binding!(
        "reselect-end-pos",
        "重新选择结束位置",
        F4,
        0,
        Act(Reselect(ReselectField::EndPosition))
    ),
    binding!(
        "reselect-lane",
        "重新选择轨道",
        F5,
        0,
        Act(Reselect(ReselectField::Lane))
    ),
    binding!(
        "forward",
        "向前滚动",
        ArrowUp,
        0,
        GridStep(Step::Subdivision(4.), true)
    ),
    binding!(
        "backward",
        "向后滚动",
        ArrowDown,
        0,
        GridStep(Step::Subdivision(4.), false)
    ),
    binding!(
        "next-beat",
        "跳转到下一拍",
        ArrowRight,
        0,
        GridStep(Step::Beat, true)
    ),
    binding!(
        "previous-beat",
        "跳转到上一拍",
        ArrowLeft,
        0,
        GridStep(Step::Beat, false)
    ),
    binding!(
        "next-measure",
        "跳转到下一小节",
        PageUp,
        0,
        GridStep(Step::Measure, true)
    ),
    binding!(
        "previous-measure",
        "跳转到上一小节",
        PageDown,
        0,
        GridStep(Step::Measure, false)
    ),
    binding!("beginning", "跳转到开头", Home, 0, Limit(false)),
    binding!("ending", "跳转到结尾", End, 0, Limit(true)),
    binding!(MULTIPLE, "多选", ControlLeft, 0, SelectionModifier),
    binding!(RANGE, "段落选择", ShiftLeft, 0, SelectionModifier),
    binding!("player-play", "整窗播放", Enter, 0, Act(PlayInPlayer)),
];

const HOTKEY_VISIBLE_ROWS: usize = 12;

const HOTKEY_GROUPS: &[(&str, &[&str])] = &[
    ("选择", &[MULTIPLE, RANGE]),
    ("编辑", &["save", "undo", "redo"]),
    ("操作所选", &["copy", "cut", "mirror", "snap", "delete"]),
    (
        "点立得",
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
        "重新选择",
        &[
            "reselect-time",
            "reselect-end-time",
            "reselect-start-pos",
            "reselect-end-pos",
            "reselect-lane",
        ],
    ),
    (
        "播放控制",
        &["hold-preview", "hold-play", "play", "player-play"],
    ),
    (
        "时间跳转",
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
    ("其他", &["cancel-fixed", "grid"]),
];

enum HotkeyRow<'a> {
    Heading(&'a str),
    Binding(&'a str),
    Reset,
}

impl ViewportWindow {
    pub(super) fn hotkey_panel(&self, frame: &mut Frame, rect: Rect) {
        let ink = frame.colors.text;
        let start = self.ui.scroll.min(Self::hotkey_last_row());
        let groups = HOTKEY_GROUPS.iter().flat_map(|(title, ids)| {
            std::iter::once(HotkeyRow::Heading(title))
                .chain(ids.iter().map(|id| HotkeyRow::Binding(id)))
        });
        let rows = groups.chain(std::iter::once(HotkeyRow::Reset));
        for (row, item) in rows.skip(start).take(HOTKEY_VISIBLE_ROWS).enumerate() {
            let y = rect.y + 99. + row as f32 * 49.;
            let label = Rect::new(rect.x + 118., y, 265., 45.);
            let key = Rect::new(rect.x + 386., y + 7., 278., 31.);
            match item {
                HotkeyRow::Heading(title) => frame.text(
                    Rect::new(label.x, y, key.right() - label.x, label.height),
                    title,
                    30.,
                    ink,
                    Align::Center,
                ),
                HotkeyRow::Reset => frame.button(key, ResetHotkeys, "重置", 23., true, false),
                HotkeyRow::Binding("cancel-fixed") => {
                    frame.text(label, "取消", 30., ink, Align::Left);
                    frame.text(key, "Esc", 30., ink, Align::Right);
                }
                HotkeyRow::Binding(id) => {
                    let (index, binding) = BINDINGS
                        .iter()
                        .enumerate()
                        .find(|(_, binding)| binding.id == id)
                        .expect("hotkey group refers to a binding");
                    let action = Hotkey(index as u8);
                    let capture = self.ui.rebind == Some(index as u8);
                    let display = if capture {
                        "<>".into()
                    } else {
                        self.binding_display(binding)
                    };
                    frame.text(label, binding.label, 30., ink, Align::Left);
                    if matches!(binding.command, SelectionModifier) {
                        frame.text(key, display, 30., ink, Align::Right);
                        frame.region(key, action);
                    } else {
                        frame.button(key, action, &display, 23., true, false);
                    }
                }
            }
        }
        frame.scrollbar(
            Rect::new(rect.right() - 25., rect.y + 74., 19., rect.height - 140.),
            HotkeyScroll,
            start as f32 / Self::hotkey_last_row() as f32,
            HOTKEY_VISIBLE_ROWS as f32 / Self::hotkey_row_count() as f32,
        );
    }

    fn hotkey_row_count() -> usize {
        HOTKEY_GROUPS
            .iter()
            .map(|(_, ids)| ids.len() + 1)
            .sum::<usize>()
            + 1
    }

    pub(super) fn hotkey_last_row() -> usize {
        Self::hotkey_row_count() - HOTKEY_VISIBLE_ROWS
    }

    pub(in crate::platform) fn record_hotkey(&mut self, key: KeyCode, repeat: bool) -> bool {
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
            Err(error) => self.announce(format!("快捷键保存失败 · {error}")),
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
        let modifiers = modifier_bits(self.modifiers);
        let pressed = chord(key, modifiers);
        let active = BINDINGS
            .iter()
            .filter(|binding| !matches!(binding.command, SelectionModifier));
        let rebound = active
            .clone()
            .find(|binding| self.preferences.hotkeys.get(binding.id) == Some(&pressed));
        let ordinary = || {
            active.clone().find(|binding| {
                !self.preferences.hotkeys.contains_key(binding.id)
                    && binding.modifiers == modifiers
                    && (binding.key == key || (binding.key == Enter && key == NumpadEnter))
            })
        };
        rebound.or_else(ordinary)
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
                        | Reselect(_)
                        | Action::Undo
                        | Redo
                        | ToggleArcLine
                        | ToggleArcColor
                        | CycleArcCurve
                        | ToggleArcTap
                        | ToggleCreation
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
                    Panel::Properties | Panel::Timing | Panel::Groups | Panel::AgentMcp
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
