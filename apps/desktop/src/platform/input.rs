use arco_editor::NoteAction;
use arco_presentation::ui::{Action, Panel};
use winit::keyboard::KeyCode;

use super::ViewportWindow;

impl ViewportWindow {
    pub(super) fn key(&mut self, key: KeyCode, repeat: bool, text: Option<&str>) {
        if self.has_playback_flow() || self.obs.is_recording() {
            if !repeat && matches!(key, KeyCode::Escape | KeyCode::Enter | KeyCode::NumpadEnter) {
                self.exit_fullscreen_preview();
                self.update_status();
                return;
            }
            if self.playback_transition_active() || self.obs.is_recording() {
                return;
            }
        }
        if key == KeyCode::Escape && self.messages.is_empty() && self.cancel_unsaved_confirmation()
        {
            return;
        }
        if key == KeyCode::Escape && self.chart.editor.cancel_note_drag() {
            self.update_status();
            return;
        }
        if !repeat && self.traverse_ui(key) {
            return;
        }
        if !self.messages.is_empty() {
            match key {
                KeyCode::ArrowDown => self.scroll_message(1),
                KeyCode::ArrowUp => self.scroll_message(-1),
                _ => {}
            }
            return;
        }
        if self.ui_switching_document() {
            return;
        }
        if self.record_hotkey(key, repeat) || self.ui_focused_key(key, text) {
            return;
        }
        if self.execute_hotkey(key, repeat) {
            self.update_pointer_draft();
            self.update_status();
            return;
        }
        if repeat {
            return;
        }
        if self.modifiers.control_key() {
            if !self.is_player_mode() {
                self.extension_hotkey(key);
            }
        } else {
            if key == KeyCode::Escape && self.is_player_mode() {
                self.exit_fullscreen_preview();
                self.update_status();
                return;
            }
            if self.is_player_mode() {
                return;
            }
            match key {
                KeyCode::Escape => self.invoke_ui_action(Action::Note(NoteAction::Cancel)),
                KeyCode::Enter | KeyCode::NumpadEnter => {
                    self.invoke_ui_action(Action::PlayInPlayer)
                }
                KeyCode::KeyV => self.invoke_ui_action(Action::ToggleWall),
                KeyCode::F7 => {
                    let next = match self.playfield.side {
                        arco_presentation::playfield::SkinSide::Light => 1,
                        arco_presentation::playfield::SkinSide::Conflict => 0,
                    };
                    self.invoke_ui_action(Action::SkinSide(next));
                }
                KeyCode::F8 => self.chart.editor.next_group(),
                KeyCode::F9 => self.show_ui_panel(Panel::Properties),
                KeyCode::F10 => self.show_ui_panel(Panel::Timing),
                KeyCode::F11 => self.show_ui_panel(Panel::Groups),
                KeyCode::F12 => self.open_marking_menu(true),
                _ => return,
            }
            self.update_pointer_draft();
            self.update_status();
        }
    }

    fn extension_hotkey(&mut self, key: KeyCode) {
        match key {
            KeyCode::KeyO => self.open_project_folder(),
            KeyCode::KeyP => self.open_ui_command(),
            KeyCode::KeyW => self.invoke_ui_action(Action::Watch),
            KeyCode::KeyR => {
                if let Err(error) = self.reload_ui_chart(self.modifiers.shift_key()) {
                    self.announce_error(
                        crate::project::Issue::from_error(error.as_ref())
                            .localized(self.preferences.ui_locale),
                    );
                }
            }
            KeyCode::KeyA | KeyCode::KeyB if self.modifiers.alt_key() => {
                let snapshot = if key == KeyCode::KeyA {
                    "autosave"
                } else {
                    "backup"
                };
                let force = if self.modifiers.shift_key() { " !" } else { "" };
                match self.execute_project_command(&format!("recover {snapshot}{force}")) {
                    Ok(message) => self.announce_success(message),
                    Err(error) => self.announce_error(
                        crate::project::Issue::from_error(error.as_ref())
                            .localized(self.preferences.ui_locale),
                    ),
                }
            }
            KeyCode::KeyI => {
                if let Some(status) = self.chart.resource_status() {
                    self.announce_info(status);
                }
            }
            KeyCode::Digit0 => self.invoke_ui_action(Action::Difficulty(0)),
            KeyCode::Digit1 => self.invoke_ui_action(Action::Difficulty(1)),
            KeyCode::Digit2 => self.invoke_ui_action(Action::Difficulty(2)),
            KeyCode::Digit3 => self.invoke_ui_action(Action::Difficulty(3)),
            KeyCode::Digit4 => self.invoke_ui_action(Action::Difficulty(4)),
            _ => {}
        }
    }
}
