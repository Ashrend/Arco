use std::time::Instant;

use arco_presentation::ui::i18n::{self, Text};
use arco_presentation::ui::{
    Action, Align, Elevation, Frame, Layout, Panel, Rect, TextField, dialog_rect, drawer_rect,
    split_horizontal, tokens,
};

use super::{ViewportWindow, properties_origin, timing_panel};
use crate::platform::ui::PendingUnsavedAction;

/// `index` counts from the rightmost button.
pub(in crate::platform::ui) fn footer_button(rect: Rect, index: usize) -> Rect {
    Rect::new(
        rect.right()
            - tokens::FOOTER_MARGIN
            - tokens::FOOTER_WIDTH
            - index as f32 * (tokens::FOOTER_WIDTH + tokens::FOOTER_GAP),
        rect.bottom() - tokens::FOOTER_MARGIN - tokens::FOOTER_HEIGHT,
        tokens::FOOTER_WIDTH,
        tokens::FOOTER_HEIGHT,
    )
}

pub(in crate::platform::ui) fn command_rect(layout: &Layout) -> Rect {
    let width = 640_f32.min(layout.bounds.width - 20.);
    Rect::new(
        (layout.bounds.width - width) * 0.5,
        layout.bar_height + 10.,
        width,
        104.,
    )
}

impl ViewportWindow {
    pub(super) fn draw_dialog(
        &self,
        frame: &mut Frame,
        layout: &Layout,
        panel: Panel,
        now: Instant,
    ) {
        let locale = frame.font_locale;
        if matches!(
            panel,
            Panel::Settings | Panel::Volume | Panel::Skin | Panel::Hotkeys | Panel::Grid
        ) {
            self.settings_window(frame, layout, now);
            return;
        }
        if panel == Panel::Faults {
            self.faults_dialog(frame, layout);
            return;
        }
        if panel == Panel::ProjectSettings {
            self.draw_project_settings_drawer(frame, layout);
            return;
        }
        if panel == Panel::Obs {
            let rect = drawer_rect(layout, 440., properties_origin(layout)[1], true);
            let body = frame.drawer_side(rect, Text::ObsPreview.get(locale), true);
            self.obs_content(frame, body);
            return;
        }
        if panel == Panel::Command {
            let rect = command_rect(layout);
            frame.shadow(rect, Elevation::Dialog);
            frame.acrylic(rect);
            frame.block(rect);
            let input = Rect::new(rect.x + 18., rect.y + 14., rect.width - 36., 46.);
            self.draw_left_field(frame, input, TextField::Command, "", true);
            if self
                .ui_focus_value(TextField::Command)
                .is_none_or(|(value, _)| value.is_empty())
            {
                frame.text(
                    input.inset(10.),
                    Text::ProjectCommand.get(locale),
                    tokens::FONT_BODY,
                    frame.colors.secondary,
                    Align::Left,
                );
            }
            frame.text(
                Rect::new(input.x, input.bottom() + 5., input.width, 30.),
                Text::CommandPaletteHint.get(locale),
                tokens::FONT_CAPTION,
                frame.colors.secondary,
                Align::Left,
            );
            return;
        }
        if panel == Panel::Exit {
            let current = self
                .chart
                .document
                .as_ref()
                .and_then(|document| document.project.as_ref())
                .map(|project| project.difficulty);
            draw_unsaved_dialog(frame, layout, self.ui.pending_unsaved.as_ref(), current);
            return;
        }
        let (title, ideal_w, height): (&str, f32, f32) = match panel {
            Panel::DeleteGroup => (Text::DeleteGroup.get(locale), 860., 316.),
            Panel::Recovery => (Text::RecoverChart.get(locale), 860., 380.),
            _ => return,
        };
        let rect = dialog_rect(layout, ideal_w, height);
        dialog_header(frame, rect, title);
        frame.dialog_footer(rect, 88.);
        let content = Rect::new(
            rect.x + tokens::DIALOG_PAD,
            rect.y + 100.,
            rect.width - tokens::DIALOG_PAD * 2.,
            (rect.height - 186.).max(0.),
        );
        self.dialog_content(frame, content, panel);
        let actions = Rect::new(content.x, rect.bottom() - 66., content.width, 46.);
        let buttons = split_horizontal(actions, 2, 16.);
        match panel {
            Panel::DeleteGroup => {
                frame.dialog_button(
                    buttons[0],
                    Action::Close,
                    Text::Cancel.get(locale),
                    true,
                    true,
                );
                frame.danger_button(
                    buttons[1],
                    Action::ConfirmRemoveGroup,
                    Text::Delete.get(locale),
                );
            }
            Panel::Recovery => {
                frame.dialog_button(
                    buttons[0],
                    Action::Recovery(0),
                    Text::RestoreLatestAutosave.get(locale),
                    true,
                    self.chart.is_project(),
                );
                frame.dialog_button(
                    buttons[1],
                    Action::Recovery(1),
                    Text::RestoreLatestBackup.get(locale),
                    false,
                    self.chart.is_project(),
                );
            }
            _ => {}
        }
    }

    fn dialog_content(&self, frame: &mut Frame, rect: Rect, panel: Panel) {
        let locale = frame.font_locale;
        let line = |row: usize| Rect::new(rect.x, rect.y + row as f32 * 58., rect.width, 46.);
        let has_chart = self.chart.document.is_some();
        match panel {
            Panel::DeleteGroup => {
                frame.text(
                    line(0),
                    Text::DeleteThisGroupAndAllItsEvents.get(locale),
                    tokens::FONT_CARD_TITLE,
                    frame.colors.text,
                    Align::Center,
                );
            }
            Panel::Recovery => {
                frame.button(
                    line(0),
                    Action::Reload,
                    Text::ReloadChart.get(locale),
                    tokens::FONT_BODY,
                    has_chart,
                    false,
                );
            }
            _ => {}
        }
    }

    fn obs_content(&self, frame: &mut Frame, body: Rect) {
        let locale = frame.font_locale;
        let obs = self.obs.settings();
        let editable = !self.obs.needs_poll();
        let online = self.obs.is_online();
        let mut column = arco_presentation::ui::FluentColumn::new(body, 14.);
        let settings = column.next(304.);
        frame.card_section(settings);
        let mut fields = arco_presentation::ui::FluentColumn::new(settings.inset(16.), 12.);
        frame.section_label(fields.next(30.), Text::ObsConnectionSettings.get(locale));
        self.labeled_field(
            frame,
            fields.next(46.),
            Text::ServerIp.get(locale),
            TextField::ObsHost,
            &obs.ip,
            editable,
        );
        self.labeled_field(
            frame,
            fields.next(46.),
            Text::ServerPort.get(locale),
            TextField::ObsPort,
            &obs.port.to_string(),
            editable,
        );
        self.labeled_field(
            frame,
            fields.next(46.),
            Text::Password.get(locale),
            TextField::ObsPassword,
            &"•".repeat(obs.password.chars().count()),
            editable && obs.use_password,
        );
        frame.toggle_row(
            fields.next(46.),
            Text::UsePassword.get(locale),
            Action::ObsAuth,
            obs.use_password,
            editable,
        );
        let mut actions = arco_presentation::ui::FluentColumn::new(
            Rect::new(
                body.x,
                (body.bottom() - 124.).max(settings.bottom() + 16.),
                body.width,
                124.,
            ),
            10.,
        );
        frame.divider(actions.next(1.5));
        frame.button(
            actions.next(46.),
            if online {
                Action::ObsDisconnect
            } else {
                Action::ObsConnect
            },
            if online {
                Text::DisconnectObs
            } else {
                Text::ConnectToObs
            }
            .get(locale),
            tokens::FONT_BUTTON,
            online || editable,
            true,
        );
        let recording = self.obs.is_recording();
        frame.button(
            actions.next(46.),
            if recording {
                Action::ObsStop
            } else {
                Action::ObsRecord
            },
            if recording {
                Text::StopRecording
            } else {
                Text::QuickPreview
            }
            .get(locale),
            tokens::FONT_BUTTON,
            online && self.chart.is_project(),
            false,
        );
    }

    fn faults_dialog(&self, frame: &mut Frame, layout: &Layout) {
        let locale = frame.font_locale;
        let rect = timing_panel(layout);
        let body = frame.drawer_side(rect, Text::ChartChecks.get(locale), false);
        let status_card = Rect::new(body.x, body.y, body.width, 116.);
        frame.card_section(status_card);
        let status = self.ui.fault_count.map_or_else(
            || Text::RunACheckToSeeResults.get(locale).into(),
            |count| i18n::check_complete_errors(locale, count),
        );
        frame.strong_text(
            status_card.inset(12.),
            status,
            tokens::FONT_CARD_TITLE,
            frame.colors.text,
            Align::Center,
        );
        frame.dialog_button(
            Rect::new(body.x, body.bottom() - 46., body.width, 46.),
            Action::FaultCheck,
            Text::StartChartCheck.get(locale),
            true,
            self.chart.is_project(),
        );
    }
}

fn draw_unsaved_dialog(
    frame: &mut Frame,
    layout: &Layout,
    pending: Option<&PendingUnsavedAction>,
    current_difficulty: Option<crate::project::Difficulty>,
) {
    let locale = frame.font_locale;
    let (title, save, discard) = match pending {
        None | Some(PendingUnsavedAction::Quit) => {
            (Text::Quit, Text::SaveAndQuit, Text::DiscardAndQuit)
        }
        Some(PendingUnsavedAction::SwitchDifficulty(_)) => (
            Text::SwitchDifficulty,
            Text::SaveAndSwitch,
            Text::DiscardAndSwitch,
        ),
        Some(PendingUnsavedAction::PickProject | PendingUnsavedAction::OpenPath(_)) => {
            (Text::OpenChart, Text::SaveAndOpen, Text::DiscardAndOpen)
        }
    };
    let target = match pending {
        Some(PendingUnsavedAction::SwitchDifficulty(difficulty)) => {
            Some(match current_difficulty {
                Some(current) => format!("{} → {}", current.label(), difficulty.label()).into(),
                None => difficulty.label().into(),
            })
        }
        Some(PendingUnsavedAction::OpenPath(path)) => {
            path.file_name().map(|name| name.to_string_lossy())
        }
        _ => None,
    };
    let rect = dialog_rect(layout, 860., 316.);
    dialog_header(frame, rect, title.get(locale));
    frame.dialog_footer(rect, 88.);
    let x = rect.x + tokens::DIALOG_PAD;
    let width = rect.width - 2. * tokens::DIALOG_PAD;
    frame.text(
        Rect::new(x, rect.y + 100., width, 46.),
        Text::ThisChartHasUnsavedChanges.get(locale),
        tokens::FONT_CARD_TITLE,
        frame.colors.text,
        Align::Center,
    );
    if let Some(target) = target {
        frame.text(
            Rect::new(x, rect.y + 150., width, 38.),
            target,
            tokens::FONT_BODY,
            frame.colors.secondary,
            Align::Center,
        );
    }
    let actions = Rect::new(x, rect.bottom() - 66., width, 46.);
    let buttons = split_horizontal(actions, 3, 12.);
    frame.dialog_button(buttons[0], Action::UndoClose, save.get(locale), true, true);
    frame.danger_button(buttons[1], Action::DiscardClose, discard.get(locale));
    frame.dialog_button(
        buttons[2],
        Action::Close,
        Text::Cancel.get(locale),
        false,
        true,
    );
}

pub(in crate::platform::ui) fn dialog_header(frame: &mut Frame, rect: Rect, title: &str) {
    frame.dialog_backdrop(rect, title, true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use arco_presentation::ui::{FontLocale, Paint};

    #[test]
    fn unsaved_buttons_have_distinct_hits() {
        let actions = [Action::UndoClose, Action::DiscardClose, Action::Close];
        for size in [[800, 450], [1280, 720]] {
            let layout = Layout::new(size, 0.).unwrap();
            for locale in FontLocale::ALL {
                let mut frame = Frame::new(None, None);
                frame.font_locale = locale;
                frame.scrim(layout.bounds);
                let pending =
                    PendingUnsavedAction::SwitchDifficulty(crate::project::Difficulty::FUTURE);
                draw_unsaved_dialog(
                    &mut frame,
                    &layout,
                    Some(&pending),
                    crate::project::Difficulty::new(3),
                );
                assert!(frame.paint.iter().any(|paint| matches!(
                    paint,
                    Paint::Label { value, .. } if value == "Beyond → Future"
                )));
                let buttons = actions.map(|action| frame.control_rect(action).unwrap());
                for (action, button) in actions.into_iter().zip(buttons) {
                    assert_eq!(frame.hit(button.center()).unwrap().action, Some(action));
                }
                for pair in buttons.windows(2) {
                    assert!(pair[0].right() < pair[1].x);
                    assert_eq!(
                        frame
                            .hit([(pair[0].right() + pair[1].x) * 0.5, pair[0].center()[1]])
                            .unwrap()
                            .action,
                        None
                    );
                }
            }
        }
    }
}
