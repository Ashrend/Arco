use arcade_presentation::ui::{
    Action, Align, Frame, Layout, Panel, Rect, TextField, dialog_rect, split_horizontal, tokens,
};

use super::ViewportWindow;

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

impl ViewportWindow {
    pub(super) fn draw_dialog(&self, frame: &mut Frame, layout: &Layout, panel: Panel) {
        if matches!(
            panel,
            Panel::Settings | Panel::Volume | Panel::Skin | Panel::Hotkeys | Panel::Grid
        ) {
            self.settings_window(frame, layout);
            return;
        }
        if panel == Panel::Faults {
            self.faults_dialog(frame, layout);
            return;
        }
        if panel == Panel::Songlist {
            self.draw_songlist_dialog(frame, layout);
            return;
        }
        let (title, ideal_w, height): (&str, f32, f32) = match panel {
            Panel::Obs => ("OBS 快速预览", 920., 580.),
            Panel::Command => ("工程命令", 860., 280.),
            Panel::Exit => ("退出", 860., 316.),
            Panel::DeleteGroup => ("删除时间组", 860., 316.),
            Panel::Recovery => ("恢复谱面", 860., 380.),
            _ => return,
        };
        let rect = dialog_rect(layout, ideal_w, height);
        dialog_shell(frame, layout, rect, title);
        let content = Rect::new(
            rect.x + tokens::DIALOG_PAD,
            rect.y + 100.,
            rect.width - tokens::DIALOG_PAD * 2.,
            (rect.height - 186.).max(0.),
        );
        self.dialog_content(frame, content, panel);
    }

    fn dialog_content(&self, frame: &mut Frame, rect: Rect, panel: Panel) {
        let line = |row: usize| Rect::new(rect.x, rect.y + row as f32 * 58., rect.width, 46.);
        let has_chart = self.chart.document.is_some();
        match panel {
            Panel::Obs => {
                let obs = self.obs.settings();
                let editable = !self.obs.needs_poll();
                self.labeled_field(
                    frame,
                    line(0),
                    "服务器 IP",
                    TextField::ObsHost,
                    &obs.ip,
                    editable,
                );
                self.labeled_field(
                    frame,
                    line(1),
                    "服务器端口",
                    TextField::ObsPort,
                    &obs.port.to_string(),
                    editable,
                );
                self.labeled_field(
                    frame,
                    line(2),
                    "服务器密码",
                    TextField::ObsPassword,
                    &"•".repeat(obs.password.chars().count()),
                    editable && obs.use_password,
                );
                frame.toggle_row(
                    line(3),
                    "启用密码",
                    Action::ObsAuth,
                    obs.use_password,
                    editable,
                );
                let online = self.obs.is_online();
                frame.button(
                    line(4),
                    if online {
                        Action::ObsDisconnect
                    } else {
                        Action::ObsConnect
                    },
                    if online {
                        "断开 OBS"
                    } else {
                        "连接到 OBS"
                    },
                    tokens::FONT_BODY,
                    online || editable,
                    false,
                );
                frame.button(
                    line(5),
                    if self.obs.is_recording() {
                        Action::ObsStop
                    } else {
                        Action::ObsRecord
                    },
                    if self.obs.is_recording() {
                        "停止录制"
                    } else {
                        "快速预览"
                    },
                    tokens::FONT_BODY,
                    online && self.chart.is_project(),
                    false,
                );
            }
            Panel::Command => {
                self.draw_field(frame, line(0), TextField::Command, "", true);
            }
            Panel::Exit => {
                frame.text(
                    line(0),
                    "当前谱面尚有未保存的更改。",
                    tokens::FONT_CARD_TITLE,
                    frame.colors.text,
                    Align::Center,
                );
                let btns = split_horizontal(line(1), 2, 16.);
                frame.dialog_button(btns[0], Action::UndoClose, "保存并退出", true, true);
                frame.dialog_button(btns[1], Action::DiscardClose, "放弃更改并退出", false, true);
            }
            Panel::DeleteGroup => {
                frame.text(
                    line(0),
                    "删除时间组及其全部事件？此操作可以撤销。",
                    tokens::FONT_CARD_TITLE,
                    frame.colors.text,
                    Align::Center,
                );
                frame.button(
                    line(1),
                    Action::ConfirmRemoveGroup,
                    "删除",
                    tokens::FONT_BODY,
                    true,
                    false,
                );
            }
            Panel::Recovery => {
                frame.button(
                    line(0),
                    Action::Reload,
                    "重新读取当前谱面",
                    tokens::FONT_BODY,
                    has_chart,
                    false,
                );
                frame.button(
                    line(1),
                    Action::Recovery(0),
                    "恢复最近的自动保存",
                    tokens::FONT_BODY,
                    self.chart.is_project(),
                    false,
                );
                frame.button(
                    line(2),
                    Action::Recovery(1),
                    "恢复最近的备份",
                    tokens::FONT_BODY,
                    self.chart.is_project(),
                    false,
                );
            }
            _ => {}
        }
    }

    fn faults_dialog(&self, frame: &mut Frame, layout: &Layout) {
        let rect = dialog_rect(layout, 860., 310.);
        dialog_header(frame, layout, rect, "设计规则检查");
        let status = self.ui.fault_count.map_or_else(
            || "请点击检查".into(),
            |count| format!("检查完成，共 {count} 个错误"),
        );
        frame.strong_text(
            Rect::new(rect.x + 32., rect.y + 100., rect.width - 64., 116.),
            status,
            28.,
            frame.colors.text,
            Align::Center,
        );
        frame.dialog_button(
            footer_button(rect, 1),
            Action::FaultCheck,
            "检查",
            true,
            self.chart.is_project(),
        );
        frame.dialog_button(footer_button(rect, 0), Action::Close, "关闭", false, true);
    }
}

pub(super) fn dialog_shell(frame: &mut Frame, layout: &Layout, rect: Rect, title: &str) {
    dialog_header(frame, layout, rect, title);
    frame.dialog_button(footer_button(rect, 0), Action::Close, "确定", true, true);
}

pub(in crate::platform::ui) fn dialog_header(
    frame: &mut Frame,
    layout: &Layout,
    rect: Rect,
    title: &str,
) {
    frame.dialog_backdrop(layout, rect, title, true);
}
