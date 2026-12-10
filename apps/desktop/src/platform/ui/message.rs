use arco_presentation::ui::i18n::{self, Text};
use arco_presentation::ui::{FontLocale, ScrollKind, tokens};
use std::{collections::VecDeque, error::Error, io, time::Instant};

use arco_aff::{DecodeError, Diagnostic, DiagnosticKind};
use arco_presentation::ui::{Action, Align, Font, Frame, Layout, Rect};

use super::{
    ViewportWindow,
    panels::dialogs::{dialog_header, footer_button},
};
use crate::project::{Preferences, ProjectResult, assets};

pub(super) const AGREEMENT_VERSION: u32 = 2;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Agreement,
    Diagnostics,
}

pub(in crate::platform) struct Message {
    pub(super) appeared: Instant,
    kind: Kind,
    title: &'static str,
    rows: Vec<String>,
}

impl Message {
    pub(super) fn error(title: &'static str, body: &str) -> Self {
        Self::new(Kind::Diagnostics, title, body)
    }

    fn new(kind: Kind, title: &'static str, body: &str) -> Self {
        let mut rows = Vec::new();
        let row_cells = if kind == Kind::Agreement { 46 } else { 50 };
        for line in body.trim_start_matches('\u{feff}').lines() {
            let mut row = String::new();
            let mut cells = 0;
            for ch in line.chars() {
                let width = if ch.is_ascii() { 1 } else { 2 };
                if cells + width > row_cells {
                    if let Some(at) = row.rfind(' ') {
                        let remainder = row.split_off(at + 1);
                        row.pop();
                        rows.push(row);
                        row = remainder;
                        cells = row.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
                    } else {
                        rows.push(std::mem::take(&mut row));
                        cells = 0;
                    }
                }
                row.push(ch);
                cells += width;
            }
            rows.push(row);
        }
        Self {
            appeared: Instant::now(),
            kind,
            title,
            rows,
        }
    }

    pub(in crate::platform) fn startup(prefs: &Preferences) -> io::Result<VecDeque<Self>> {
        let locale = prefs.ui_locale;
        let mut messages = VecDeque::new();
        if prefs.agreed_user_agreement_version < AGREEMENT_VERSION {
            let relative = match locale {
                FontLocale::ZhCn => "user-agreement.txt",
                FontLocale::ZhHk => "user-agreement.zh_hk.txt",
                FontLocale::JaJp => "user-agreement.ja_jp.txt",
                FontLocale::EnUs => "user-agreement.en_us.txt",
            };
            let body = assets::read_to_string(relative)?;
            messages.push_back(Self::new(
                Kind::Agreement,
                Text::UserAgreement.get(locale),
                &body,
            ));
        }
        Ok(messages)
    }

    pub(super) fn font_license(locale: arco_presentation::ui::FontLocale) -> Self {
        let files = [
            "fonts/README.md",
            "fonts/OFL-Inter.txt",
            "fonts/OFL-IBMPlex.txt",
            "hud/NOTICE.txt",
            "skins/Arco/Fonts/OFL-NotoSans.txt",
        ];
        let body = files
            .map(|relative| {
                assets::read_to_string(relative).unwrap_or_else(|error| error.to_string())
            })
            .join("\n");
        Self::new(Kind::Diagnostics, Text::FontLicenses.get(locale), &body)
    }
    fn diagnostics(
        locale: arco_presentation::ui::FontLocale,
        title: &'static str,
        intro: &str,
        items: &[Diagnostic],
    ) -> Self {
        let mut text = String::from(intro);
        if items.len() > 256 {
            text.push_str(Text::First256Issues.get(locale));
        }
        for item in items.iter().take(256) {
            let line = item.position.line;
            if let Some(header) = &item.header {
                if locale == arco_presentation::ui::FontLocale::ZhCn {
                    text.push_str(&i18n::diagnostic_line(locale, line, &item.message));
                } else {
                    let reason = match item.kind {
                        DiagnosticKind::MalformedHeader => Text::MalformedHeader.get(locale),
                        DiagnosticKind::DuplicateHeader => Text::DuplicateHeader.get(locale),
                        _ => i18n::builtin(&item.message, locale),
                    };
                    text.push_str(&i18n::diagnostic_line(
                        locale,
                        line,
                        format_args!("{reason}: {header}"),
                    ));
                }
            } else {
                text.push_str(&i18n::diagnostic_location(
                    locale,
                    line,
                    item.position.column,
                    &item.message,
                ));
            }
        }
        Self::new(Kind::Diagnostics, title, &text)
    }

    pub(in crate::platform) fn load_error(
        locale: arco_presentation::ui::FontLocale,
        error: &(dyn Error + 'static),
    ) -> Self {
        if let Some(decode) = error.downcast_ref::<DecodeError>() {
            Self::diagnostics(
                locale,
                Text::ChartParsingFailed.get(locale),
                Text::FormatIssues.get(locale),
                &decode.diagnostics,
            )
        } else {
            Self::new(
                Kind::Diagnostics,
                Text::ChartReadError.get(locale),
                &crate::project::Issue::from_error(error).localized(locale),
            )
        }
    }

    pub(super) fn rect(&self, layout: &Layout) -> Rect {
        // A 74-unit title, up to 619 units of content and a 72-unit footer with right-aligned buttons.
        let content = (self.rows.len() as f32 * 36.).clamp(64., 619.);
        let height = (152. + content).min(layout.bounds.height - 12.).max(200.);
        Rect::new(
            (layout.bounds.width - 795.) / 2.,
            (layout.bounds.height - height) / 2.,
            795.,
            height,
        )
    }
}

impl ViewportWindow {
    pub(in crate::platform) fn collect_import_warnings(&mut self) {
        let locale = self.preferences.ui_locale;
        let warnings = std::mem::take(&mut self.chart.import_warnings);
        if !warnings.is_empty() {
            self.messages.push_back(Message::diagnostics(
                self.preferences.ui_locale,
                Text::ChartImportWarnings.get(locale),
                Text::ArcoFoundTheFollowingIssuesDuringImport.get(locale),
                &warnings,
            ));
            self.window.request_redraw();
        }
    }
    pub(in crate::platform) fn show_load_error(&mut self, error: &(dyn Error + 'static)) {
        self.messages
            .push_back(Message::load_error(self.preferences.ui_locale, error));
        self.window.request_redraw();
    }
    pub(in crate::platform) fn confirm_message(&mut self) -> ProjectResult<()> {
        if self
            .messages
            .front()
            .is_some_and(|msg| msg.kind == Kind::Agreement)
        {
            let mut prefs = self.preferences.clone();
            prefs.agreed_user_agreement_version = AGREEMENT_VERSION;
            prefs.save(&self.preferences_path)?;
            self.preferences = prefs;
        }
        let now = Instant::now();
        if self.preferences.ui_motion
            && let Some((layout, message)) = self.ui_layout(now).zip(self.messages.front())
        {
            let mut frame = Frame::new(None, None);
            self.configure_ui_frame(&mut frame, &layout);
            self.draw_message(&mut frame, &layout);
            self.ui.closing_message = Some(super::motion::ClosingOverlay {
                start: now,
                motion: super::motion::OverlayMotion::Modal,
                center: message.rect(&layout).center(),
                paint: frame.paint,
            });
        }
        self.messages.pop_front();
        self.ui.reset_scroll(ScrollKind::Message);
        if let Some(next) = self.messages.front_mut() {
            next.appeared = now;
        }
        self.window.request_redraw();
        Ok(())
    }
    pub(in crate::platform) fn scroll_message(&mut self, delta: isize) {
        let now = Instant::now();
        if let Some((layout, msg)) = self.ui_layout(now).zip(self.messages.front()) {
            let max = (msg.rows.len() as f32 * MESSAGE_ROW
                - message_list(msg.rect(&layout)).height)
                .max(0.);
            self.ui.scroll_mut(ScrollKind::Message).move_by(
                delta as f32 * MESSAGE_ROW,
                max,
                now,
                self.preferences.ui_motion,
            );
            self.window.request_redraw();
        }
    }
    pub(super) fn draw_message(&self, frame: &mut Frame, layout: &Layout) {
        let locale = frame.font_locale;
        let Some(msg) = self.messages.front() else {
            return;
        };
        let rect = msg.rect(layout);
        dialog_header(frame, rect, msg.title);
        frame.dialog_footer(rect, 72.);
        let list = message_list(rect);
        let max = (msg.rows.len() as f32 * MESSAGE_ROW - list.height).max(0.);
        let scroll = self.ui.scroll(ScrollKind::Message);
        let centered = msg.kind == Kind::Agreement;
        super::motion::scroll_rows(
            frame,
            list,
            ScrollKind::Message,
            scroll,
            msg.rows.len(),
            MESSAGE_ROW,
            |frame, index, y| {
                let row = Rect::new(list.x, y, list.width, MESSAGE_ROW);
                let line = &msg.rows[index];
                if centered {
                    frame.fitted_text(
                        row,
                        line,
                        tokens::FONT_CARD_TITLE,
                        frame.colors.text,
                        Font::Regular,
                    );
                } else {
                    frame.text(
                        row,
                        line,
                        tokens::FONT_CARD_TITLE,
                        frame.colors.text,
                        Align::Left,
                    );
                }
            },
        );
        if max > 0. {
            frame.scrollbar(
                Rect::new(rect.right() - 24., list.y, 19., list.height),
                Action::MessageScroll,
                scroll.offset(max) / max,
                list.height / (msg.rows.len() as f32 * MESSAGE_ROW),
            );
        }
        if msg.kind == Kind::Agreement {
            frame.dialog_button(
                footer_button(rect, 1),
                Action::MessageConfirm,
                Text::Agree.get(locale),
                true,
                true,
            );
            frame.dialog_button(
                footer_button(rect, 0),
                Action::MessageReject,
                Text::Decline.get(locale),
                false,
                true,
            );
        } else {
            frame.dialog_button(
                footer_button(rect, 0),
                Action::MessageConfirm,
                Text::OkMessage.get(locale),
                true,
                true,
            );
        }
    }
}

const MESSAGE_ROW: f32 = 36.;

fn message_list(rect: Rect) -> Rect {
    Rect::new(
        rect.x + 20.,
        rect.y + 79.,
        rect.width - 48.,
        (rect.height - 153.).max(0.),
    )
}
