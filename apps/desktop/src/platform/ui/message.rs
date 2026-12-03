use std::{collections::VecDeque, error::Error, time::Instant};

use arcade_aff::{DecodeError, Diagnostic, DiagnosticKind};
use arcade_presentation::ui::{Action, Align, Frame, Layout, Rect};

use super::{
    ViewportWindow,
    panels::dialogs::{LEFT, RIGHT, SINGLE, dialog_header},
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
    kind: Kind,
    title: &'static str,
    rows: Vec<String>,
    top: usize,
}

impl Message {
    fn new(kind: Kind, title: &'static str, body: &str) -> Self {
        let mut rows = Vec::new();
        for line in body.trim_start_matches('\u{feff}').lines() {
            let mut row = String::new();
            let mut cells = 0;
            for ch in line.chars() {
                let width = if ch.is_ascii() { 1 } else { 2 };
                if cells + width > 50 {
                    rows.push(std::mem::take(&mut row));
                    cells = 0;
                }
                row.push(ch);
                cells += width;
            }
            rows.push(row);
        }
        Self {
            kind,
            title,
            rows,
            top: 0,
        }
    }

    pub(in crate::platform) fn startup(prefs: &Preferences) -> VecDeque<Self> {
        let mut messages = VecDeque::new();
        if prefs.agreed_user_agreement_version < AGREEMENT_VERSION {
            messages.push_back(Self::new(Kind::Agreement, "用户协议", AGREEMENT));
        }
        messages
    }

    fn diagnostics(title: &'static str, intro: &str, items: &[Diagnostic]) -> Self {
        let mut text = String::from(intro);
        if items.len() > 256 {
            text.push_str("\n仅显示前 256 条");
        }
        for item in items.iter().take(256) {
            use std::fmt::Write;
            match item.kind {
                DiagnosticKind::MalformedHeader
                | DiagnosticKind::DuplicateHeader
                | DiagnosticKind::InvalidHeaderValue => {
                    let _ = write!(text, "\n- 第 {} 行：{}", item.position.line, item.message);
                }
                _ => {
                    let _ = write!(
                        text,
                        "\n- 第 {} 行第 {} 列，{}",
                        item.position.line, item.position.column, item.message
                    );
                }
            }
        }
        Self::new(Kind::Diagnostics, title, &text)
    }

    pub(in crate::platform) fn load_error(error: &(dyn Error + 'static)) -> Self {
        if let Some(decode) = error.downcast_ref::<DecodeError>() {
            Self::diagnostics("谱面解析失败", "格式问题：", &decode.diagnostics)
        } else {
            Self::new(Kind::Diagnostics, "谱面读取错误", &error.to_string())
        }
    }

    fn rect(&self, layout: &Layout) -> Rect {
        // CommonSingle/CommonDual: 74 px title, up to 619 px of content and 66 px buttons.
        let content = (self.rows.len() as f32 * 36.).clamp(64., 619.);
        let height = (140. + content).min(layout.bounds.height - 12.).max(170.);
        Rect::new(
            (1920. - 795.) / 2.,
            (layout.bounds.height - height) / 2.,
            795.,
            height,
        )
    }
    fn visible(&self, layout: &Layout) -> usize {
        ((self.rect(layout).height - 140.) / 36.).max(1.) as usize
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
        let warnings = std::mem::take(&mut self.chart.import_warnings);
        if !warnings.is_empty() {
            self.messages.push_back(Message::diagnostics(
                "谱面解析出现问题",
                "Arcade-Go 导入谱面时发现以下问题：",
                &warnings,
            ));
            self.window.request_redraw();
        }
    }
    pub(in crate::platform) fn show_load_error(&mut self, error: &(dyn Error + 'static)) {
        self.messages.push_back(Message::load_error(error));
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
        let Some(msg) = self.messages.front() else {
            return;
        };
        let rect = msg.rect(layout);
        dialog_header(frame, layout, rect, msg.title);
        let visible = msg.visible(layout);
        let last = msg.max_top(layout);
        let top = msg.top.min(last);
        for (i, line) in msg.rows.iter().skip(top).take(visible).enumerate() {
            frame.text(
                Rect::new(
                    rect.x + 8.,
                    rect.y + 74. + 36. * i as f32,
                    rect.width - 33.,
                    36.,
                ),
                line,
                30.,
                [50, 50, 50, 255],
                if msg.kind == Kind::Agreement {
                    Align::Center
                } else {
                    Align::Left
                },
            );
        }
        if last > 0 {
            frame.scrollbar(
                Rect::new(rect.right() - 26., rect.y + 82., 19., rect.height - 152.),
                Action::MessageScroll,
                top as f32 / last as f32,
                visible as f32 / msg.rows.len() as f32,
            );
        }
        let y = rect.bottom() - 62.;
        if msg.kind == Kind::Agreement {
            frame.dialog_button(
                Rect::new(rect.x + 3., y, 395., 58.),
                Action::MessageConfirm,
                "同意",
                LEFT,
                true,
            );
            frame.dialog_button(
                Rect::new(rect.x + 397., y, 395., 58.),
                Action::MessageReject,
                "拒绝",
                RIGHT,
                true,
            );
        } else {
            frame.dialog_button(
                Rect::new(rect.x + 6., y, rect.width - 12., 58.),
                Action::MessageConfirm,
                "确认",
                SINGLE,
                true,
            );
        }
    }
}
