use arcade_presentation::ui::{Action, Align, Elevation, Frame, Layout, Panel, Rect, TextField};

use super::ViewportWindow;

/// Footer buttons sit at the bottom right: 16 px from the edge, 8 px apart, 120 x 32 px each.
const FOOTER_MARGIN: f32 = 24.;
const FOOTER_GAP: f32 = 12.;
const FOOTER_WIDTH: f32 = 180.;
const FOOTER_HEIGHT: f32 = 48.;

/// `index` counts from the rightmost button.
pub(in crate::platform::ui) fn footer_button(rect: Rect, index: usize) -> Rect {
    Rect::new(
        rect.right() - FOOTER_MARGIN - FOOTER_WIDTH - index as f32 * (FOOTER_WIDTH + FOOTER_GAP),
        rect.bottom() - FOOTER_MARGIN - FOOTER_HEIGHT,
        FOOTER_WIDTH,
        FOOTER_HEIGHT,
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
        let (title, height): (&str, f32) = match panel {
            Panel::Obs => ("OBS 快速预览", 490.),
            Panel::Command => ("工程命令", 232.),
            Panel::Exit => ("退出", 262.),
            Panel::DeleteGroup => ("删除时间组", 262.),
            Panel::Recovery => ("恢复谱面", 300.),
            _ => return,
        };
        let height = height.min(layout.bounds.height - 16.);
        let rect = Rect::new(
            (layout.bounds.width - 800.) / 2.,
            (layout.bounds.height - height) / 2.,
            800.,
            height,
        );
        dialog_shell(frame, layout, rect, title);
        let content = Rect::new(rect.x + 34., rect.y + 84., rect.width - 68., height - 158.);
        self.dialog_content(frame, content, panel);
    }

    fn dialog_content(&self, frame: &mut Frame, rect: Rect, panel: Panel) {
        let line = |row: usize| Rect::new(rect.x, rect.y + row as f32 * 47., rect.width, 38.);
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
                frame.button(
                    line(3),
                    Action::ObsAuth,
                    "启用密码",
                    23.,
                    editable,
                    obs.use_password,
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
                    23.,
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
                    23.,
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
                    25.,
                    frame.colors.text,
                    Align::Center,
                );
                let row = line(1);
                frame.dialog_button(
                    Rect::new(row.x, row.y, 350., 38.),
                    Action::UndoClose,
                    "保存并退出",
                    true,
                    true,
                );
                frame.dialog_button(
                    Rect::new(row.x + 380., row.y, 350., 38.),
                    Action::DiscardClose,
                    "放弃更改并退出",
                    false,
                    true,
                );
            }
            Panel::DeleteGroup => {
                frame.text(
                    line(0),
                    "删除时间组及其全部事件？此操作可以撤销。",
                    24.,
                    frame.colors.text,
                    Align::Center,
                );
                frame.button(
                    line(1),
                    Action::ConfirmRemoveGroup,
                    "删除",
                    24.,
                    true,
                    false,
                );
            }
            Panel::Recovery => {
                frame.button(
                    line(0),
                    Action::Reload,
                    "重新读取当前谱面",
                    24.,
                    has_chart,
                    false,
                );
                frame.button(
                    line(1),
                    Action::Recovery(0),
                    "恢复最近的自动保存",
                    24.,
                    self.chart.is_project(),
                    false,
                );
                frame.button(
                    line(2),
                    Action::Recovery(1),
                    "恢复最近的备份",
                    24.,
                    self.chart.is_project(),
                    false,
                );
            }
            _ => {}
        }
    }

    fn faults_dialog(&self, frame: &mut Frame, layout: &Layout) {
        let rect = Rect::new(
            (layout.bounds.width - 801.) / 2.,
            (layout.bounds.height - 246.) / 2.,
            801.,
            246.,
        );
        dialog_header(frame, layout, rect, "设计规则检查");
        let status = self.ui.fault_count.map_or_else(
            || "请点击检查".into(),
            |count| format!("检查完成，共 {count} 个错误"),
        );
        frame.text(
            Rect::new(rect.x, rect.y + 74., rect.width, 110.),
            status,
            30.,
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
    frame.block(layout.bounds);
    frame.fill(layout.bounds, [12, 10, 18, 90]);
    frame.shadow(rect, Elevation::Dialog);
    frame.surface(rect);
    frame.text(
        Rect::new(rect.x + 28., rect.y + 6., rect.width - 56., 64.),
        title,
        32.,
        frame.colors.text,
        Align::Left,
    );
}
