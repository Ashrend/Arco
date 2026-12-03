use arcade_presentation::ui::{Action, Align, Frame, Layout, Panel, Rect, Sprite, TextField};

use super::{INK, RESOLUTIONS, ViewportWindow, below, fit_dropdown};
use crate::platform::ui::input::volume_text;

pub(in crate::platform::ui) const SINGLE: [Sprite; 3] = [
    Sprite::DialogButton,
    Sprite::DialogButtonDown,
    Sprite::DialogButtonDisabled,
];
pub(in crate::platform::ui) const LEFT: [Sprite; 3] = [
    Sprite::DialogLeft,
    Sprite::DialogLeftDown,
    Sprite::DialogLeftDisabled,
];
pub(in crate::platform::ui) const RIGHT: [Sprite; 3] = [
    Sprite::DialogRight,
    Sprite::DialogRightDown,
    Sprite::DialogRightDisabled,
];
const SETTINGS_VISIBLE_ROWS: usize = 4;
const FPS_LABELS: [&str; 6] = ["自动确定", "30", "60", "90", "120", "144"];

impl ViewportWindow {
    pub(super) fn draw_dialog(&self, frame: &mut Frame, layout: &Layout, panel: Panel) {
        if panel == Panel::Settings {
            self.settings_dialog(frame, layout);
            return;
        }
        if matches!(panel, Panel::Grid | Panel::Volume) {
            self.preview_settings_dialog(frame, layout, panel);
            return;
        }
        if panel == Panel::Faults {
            self.faults_dialog(frame, layout);
            return;
        }
        if panel == Panel::Hotkeys {
            let rect = Rect::new(559.5, (layout.bounds.height - 760.) / 2., 801., 760.);
            dialog_shell(frame, layout, rect, "快捷键");
            self.hotkey_panel(frame, rect);
            return;
        }
        if panel == Panel::Skin {
            self.skin_dialog(frame, layout);
            return;
        }
        let (title, height): (&str, f32) = match panel {
            Panel::Obs => ("OBS 快速预览", 490.),
            Panel::Command => ("工程命令", 232.),
            Panel::Exit => ("退出", 238.),
            Panel::DeleteGroup => ("删除时间组", 238.),
            Panel::Recovery => ("恢复谱面", 286.),
            _ => return,
        };
        let height = height.min(layout.bounds.height - 16.);
        let rect = Rect::new(560., (layout.bounds.height - height) / 2., 800., height);
        dialog_shell(frame, layout, rect, title);
        let content = Rect::new(rect.x + 34., rect.y + 86., rect.width - 68., height - 146.);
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
                    INK,
                    Align::Center,
                );
                let row = line(1);
                frame.dialog_button(
                    Rect::new(row.x, row.y, 350., 38.),
                    Action::UndoClose,
                    "保存并退出",
                    LEFT,
                    true,
                );
                frame.dialog_button(
                    Rect::new(row.x + 380., row.y, 350., 38.),
                    Action::DiscardClose,
                    "放弃更改并退出",
                    RIGHT,
                    true,
                );
            }
            Panel::DeleteGroup => {
                frame.text(
                    line(0),
                    "删除时间组及其全部事件？此操作可以撤销。",
                    24.,
                    INK,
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

    fn settings_dialog(&self, frame: &mut Frame, layout: &Layout) {
        let prefs = &self.preferences;
        let rect = Rect::new(
            559.5,
            (layout.bounds.height - 658.).max(0.) / 2.,
            801.,
            658.,
        );
        dialog_shell(frame, layout, rect, "设置");

        let row = |index| {
            Rect::new(
                rect.x + 348.,
                rect.y + 107. + index as f32 * 56.5,
                300.,
                38.,
            )
        };
        for (index, name) in [
            "窗口分辨率",
            "全屏",
            "目标帧率",
            "撤销次数限制",
            "强制音画同步",
            "全局音频偏移",
        ]
        .into_iter()
        .enumerate()
        {
            let y = row(index).y;
            frame.text(
                Rect::new(rect.x + 76., y, 257., 38.),
                name,
                30.,
                INK,
                Align::Right,
            );
        }
        let resolution = row(0);
        frame.dropdown(
            resolution,
            Action::Resolution,
            &prefs.screen_resolution,
            !prefs.fullscreen,
        );
        let checkbox = |index| {
            let r = row(index);
            Rect::new(r.x, r.y, r.height, r.height)
        };
        frame.checkbox(checkbox(1), Action::ToggleFullscreen, prefs.fullscreen);
        let fps = row(2);
        let fps_text = if prefs.target_frame_rate < 0 {
            "自动确定".into()
        } else {
            prefs.target_frame_rate.to_string()
        };
        frame.dropdown(fps, Action::Fps, &fps_text, true);
        self.draw_left_field(
            frame,
            row(3),
            TextField::UndoLimit,
            &prefs.undo_buffer_size.to_string(),
            true,
        );
        frame.checkbox(checkbox(4), Action::ToggleSync, prefs.playback_sync);
        self.draw_left_field(
            frame,
            row(5),
            TextField::GlobalOffset,
            &prefs.global_audio_offset.to_string(),
            true,
        );
        frame.button(
            row(6),
            Action::OpenLog,
            "查看运行日志文件",
            22.,
            true,
            false,
        );
        frame.text(
            Rect::new(rect.x + 152., rect.y + 489., 284., 45.),
            "Arcade-Go",
            36.,
            INK,
            Align::Center,
        );
        frame.text(
            Rect::new(rect.x + 425., rect.y + 501., 220., 38.),
            env!("CARGO_PKG_LICENSE"),
            20.,
            INK,
            Align::Left,
        );
        frame.text(
            Rect::new(rect.x + 100., rect.y + 535., rect.width - 200., 28.),
            env!("CARGO_PKG_VERSION"),
            15.,
            INK,
            Align::Center,
        );
        if self.ui.dropdown == Some(Action::Resolution) {
            self.draw_settings_options(
                frame,
                layout,
                below(resolution),
                &RESOLUTIONS,
                &prefs.screen_resolution,
                Action::SelectResolution,
            );
        } else if self.ui.dropdown == Some(Action::Fps) {
            self.draw_settings_options(
                frame,
                layout,
                below(fps),
                &FPS_LABELS,
                &fps_text,
                Action::SelectFps,
            );
        }
    }

    pub(in crate::platform::ui) fn settings_option_last_row(&self) -> usize {
        match self.ui.dropdown {
            Some(Action::Resolution) => RESOLUTIONS.len() - SETTINGS_VISIBLE_ROWS,
            Some(Action::Fps) => FPS_LABELS.len() - SETTINGS_VISIBLE_ROWS,
            _ => 0,
        }
    }

    fn draw_settings_options(
        &self,
        frame: &mut Frame,
        layout: &Layout,
        anchor: Rect,
        labels: &[&str],
        selected: &str,
        choose: impl Fn(u8) -> Action,
    ) {
        let start = self.ui.scroll.min(self.settings_option_last_row());
        let rect = fit_dropdown(layout, anchor, SETTINGS_VISIBLE_ROWS);
        frame.tint(rect, Sprite::Control, [242, 242, 242, 255]);
        frame.block(rect);
        for (row, &label) in labels
            .iter()
            .skip(start)
            .take(SETTINGS_VISIBLE_ROWS)
            .enumerate()
        {
            let entry = Rect::new(
                rect.x + 1.,
                rect.y + row as f32 * 35.,
                rect.width - 21.,
                35.,
            );
            frame.dropdown_option(entry, choose((start + row) as u8), label, label == selected);
        }
        frame.scrollbar(
            Rect::new(rect.right() - 19., rect.y, 19., rect.height),
            Action::SettingsOptionsScroll,
            start as f32 / self.settings_option_last_row().max(1) as f32,
            SETTINGS_VISIBLE_ROWS as f32 / labels.len() as f32,
        );
    }

    fn preview_settings_dialog(&self, frame: &mut Frame, layout: &Layout, panel: Panel) {
        let rect = Rect::new(559.5, (layout.bounds.height - 300.) / 2., 801., 300.);
        let row_y = |index| rect.y + 107. + index as f32 * 56.5;
        if panel == Panel::Grid {
            dialog_shell(frame, layout, rect, "垂直网格");
            for (index, (label, field, value)) in [
                ("X", TextField::GridX, &self.preferences.grid_x),
                ("Y", TextField::GridY, &self.preferences.grid_y),
            ]
            .into_iter()
            .enumerate()
            {
                let y = row_y(index);
                frame.text(
                    Rect::new(rect.x + 136., y, 54., 38.),
                    label,
                    30.,
                    INK,
                    Align::Right,
                );
                self.draw_left_field(
                    frame,
                    Rect::new(rect.x + 205., y, 420., 38.),
                    field,
                    value,
                    true,
                );
            }
        } else {
            dialog_shell(frame, layout, rect, "声音");
            for (index, (label, field, value)) in [
                (
                    "谱面音量",
                    TextField::MusicVolume,
                    self.preferences.music_volume,
                ),
                (
                    "判定音量",
                    TextField::EffectVolume,
                    self.preferences.effect_volume,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let y = row_y(index);
                frame.text(
                    Rect::new(rect.x + 122., y, 180., 38.),
                    label,
                    30.,
                    INK,
                    Align::Right,
                );
                frame.slider(
                    Rect::new(rect.x + 309., y + 9., 216., 20.),
                    Action::VolumeSlider(index as u8),
                    f32::from(value) / 100.,
                    true,
                    false,
                );
                self.draw_field(
                    frame,
                    Rect::new(rect.x + 536., y, 82., 38.),
                    field,
                    &volume_text(value),
                    true,
                );
            }
        }
    }

    fn faults_dialog(&self, frame: &mut Frame, layout: &Layout) {
        let rect = Rect::new(559.5, (layout.bounds.height - 246.) / 2., 801., 246.);
        dialog_header(frame, layout, rect, "设计规则检查");
        let status = self.ui.fault_count.map_or_else(
            || "请点击检查".into(),
            |count| format!("检查完成，共 {count} 个错误"),
        );
        frame.text(
            Rect::new(rect.x, rect.y + 74., rect.width, 110.),
            status,
            30.,
            INK,
            Align::Center,
        );
        let width = (rect.width - 6.) / 2.;
        let y = rect.bottom() - 62.;
        frame.dialog_button(
            Rect::new(rect.x + 3., y, width, 62.),
            Action::FaultCheck,
            "检查",
            LEFT,
            self.chart.is_project(),
        );
        frame.dialog_button(
            Rect::new(rect.x + 3. + width, y, width, 62.),
            Action::Close,
            "关闭",
            RIGHT,
            true,
        );
    }
}

pub(super) fn dialog_shell(frame: &mut Frame, layout: &Layout, rect: Rect, title: &str) {
    dialog_header(frame, layout, rect, title);
    let close = Rect::new(rect.x + 6.5, rect.bottom() - 62., rect.width - 13., 62.);
    frame.dialog_button(close, Action::Close, "", SINGLE, true);
    frame.text(close, "确定", 32., [255; 4], Align::Center);
}

pub(in crate::platform::ui) fn dialog_header(
    frame: &mut Frame,
    layout: &Layout,
    rect: Rect,
    title: &str,
) {
    frame.block(layout.bounds);
    frame.image(
        Rect::new(rect.x, rect.y + 74., rect.width, rect.height - 68.),
        Sprite::Dialog,
    );
    let header = Rect::new(rect.x, rect.y, rect.width, 74.);
    frame.image(
        Rect::new(header.x, header.y, header.width, 159.),
        Sprite::DialogTop,
    );
    frame.text(header, title, 36., [255; 4], Align::Center);
}
