use arco_presentation::ui::i18n::{self, Text};
use std::{collections::VecDeque, error::Error, time::Instant};

use arco_aff::{DecodeError, Diagnostic, DiagnosticKind};
use arco_presentation::ui::{Action, Align, Font, Frame, Layout, Rect};

use super::{
    ViewportWindow,
    panels::dialogs::{dialog_header, footer_button},
};
use crate::project::{Preferences, ProjectResult};

pub(super) const AGREEMENT_VERSION: u32 = 2;
const AGREEMENT: &str = include_str!("../../../../../assets/user-agreement.txt");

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
    top: usize,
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
            top: 0,
        }
    }

    pub(in crate::platform) fn startup(prefs: &Preferences) -> VecDeque<Self> {
        let locale = prefs.ui_locale;
        let mut messages = VecDeque::new();
        if prefs.agreed_user_agreement_version < AGREEMENT_VERSION {
            messages.push_back(Self::new(
                Kind::Agreement,
                Text::UserAgreement.get(locale),
                match locale {
                    arco_presentation::ui::FontLocale::ZhCn => AGREEMENT,
                    arco_presentation::ui::FontLocale::ZhHk => {
                        include_str!("../../../../../assets/user-agreement.zh_hk.txt")
                    }
                    arco_presentation::ui::FontLocale::JaJp => {
                        include_str!("../../../../../assets/user-agreement.ja_jp.txt")
                    }
                    arco_presentation::ui::FontLocale::EnUs => {
                        include_str!("../../../../../assets/user-agreement.en_us.txt")
                    }
                },
            ));
        }
        messages
    }

    pub(super) fn font_license(locale: arco_presentation::ui::FontLocale) -> Self {
        Self::new(
            Kind::Diagnostics,
            Text::FontLicenses.get(locale),
            concat!(
                include_str!("../../../../../assets/fonts/README.md"),
                "\n",
                include_str!("../../../../../assets/fonts/OFL-Inter.txt"),
                "\n",
                include_str!("../../../../../assets/fonts/OFL-IBMPlex.txt"),
                "\n",
                include_str!("../../../../../assets/hud/NOTICE.txt"),
                "\n",
                include_str!("../../../../../assets/skins/Arco/Fonts/OFL-NotoSans.txt")
            ),
        )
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

    fn rect(&self, layout: &Layout) -> Rect {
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
    fn visible(&self, layout: &Layout) -> usize {
        ((self.rect(layout).height - 152.) / 36.).max(1.) as usize
    }
    fn max_top(&self, layout: &Layout) -> usize {
        self.rows.len().saturating_sub(self.visible(layout))
    }
    pub(super) fn set_fraction(&mut self, value: f32, layout: &Layout) {
        self.top = (value * self.max_top(layout) as f32).round() as usize;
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
        self.messages.pop_front();
        if let Some(next) = self.messages.front_mut() {
            next.appeared = Instant::now();
        }
        self.window.request_redraw();
        Ok(())
    }
    pub(in crate::platform) fn scroll_message(&mut self, delta: isize) {
        if let Some(layout) = self.ui_layout(Instant::now())
            && let Some(msg) = self.messages.front_mut()
        {
            msg.top = msg
                .top
                .saturating_add_signed(delta)
                .min(msg.max_top(&layout));
            self.window.request_redraw();
        }
    }
    pub(super) fn draw_message(&self, frame: &mut Frame, layout: &Layout) {
        let locale = frame.font_locale;
        let Some(msg) = self.messages.front() else {
            return;
        };
        let rect = msg.rect(layout);
        dialog_header(frame, layout, rect, msg.title);
        let visible = msg.visible(layout);
        let last = msg.max_top(layout);
        let top = msg.top.min(last);
        let centered = msg.kind == Kind::Agreement;
        let right_pad = if last > 0 { 33. } else { 8. };
        let left_pad = if centered { right_pad } else { 8. };
        for (i, line) in msg.rows.iter().skip(top).take(visible).enumerate() {
            let row = Rect::new(
                rect.x + left_pad,
                rect.y + 74. + 36. * i as f32,
                rect.width - left_pad - right_pad,
                36.,
            );
            if centered {
                frame.fitted_text(row, line, 30., frame.colors.text, Font::Regular);
            } else {
                frame.text(row, line, 30., frame.colors.text, Align::Left);
            }
        }
        if last > 0 {
            frame.scrollbar(
                Rect::new(rect.right() - 26., rect.y + 82., 19., rect.height - 164.),
                Action::MessageScroll,
                top as f32 / last as f32,
                visible as f32 / msg.rows.len() as f32,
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
