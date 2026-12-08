use super::{FLYOUT_PADDING, FLYOUT_ROW, RESOLUTIONS, ViewportWindow, below, fit_dropdown};
use crate::{
    platform::ui::input::volume_text,
    project::{Appearance, SpectrumFrequency, SpectrumPreferences},
};
use arco_presentation::ui::{
    Action, Align, Elevation, Frame, Layout, Rect, SegmentedItem, SettingsPage, Sprite, TextField,
    dialog_rect, tokens,
};
use arco_protocol::AgentPermissionMode;
const SETTINGS_VISIBLE_ROWS: usize = 4;
const FPS_LABELS: [&str; 6] = ["自动确定", "30", "60", "90", "120", "144"];

impl ViewportWindow {
    pub(in crate::platform::ui) fn settings_option_last_row(&self) -> usize {
        match self.ui.dropdown {
            Some(Action::Resolution) => RESOLUTIONS.len() - SETTINGS_VISIBLE_ROWS,
            Some(Action::Fps) => FPS_LABELS.len() - SETTINGS_VISIBLE_ROWS,
            Some(Action::AudioApi) => {
                (1 + self.ui.audio_apis.len()).saturating_sub(SETTINGS_VISIBLE_ROWS)
            }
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
        let visible = SETTINGS_VISIBLE_ROWS.min(labels.len());
        let rect = fit_dropdown(layout, anchor, visible);
        frame.flyout(rect);
        for (row, &label) in labels
            .iter()
            .skip(start)
            .take(SETTINGS_VISIBLE_ROWS)
            .enumerate()
        {
            let entry = Rect::new(
                rect.x + 3.,
                rect.y + FLYOUT_PADDING * 0.5 + row as f32 * FLYOUT_ROW,
                rect.width - 25.,
                FLYOUT_ROW - 1.,
            );
            frame.menu_item(entry, choose((start + row) as u8), label, label == selected);
        }
        if labels.len() > visible {
            frame.scrollbar(
                Rect::new(
                    rect.right() - 19.,
                    rect.y + FLYOUT_PADDING * 0.5,
                    19.,
                    rect.height - FLYOUT_PADDING,
                ),
                Action::SettingsOptionsScroll,
                start as f32 / self.settings_option_last_row().max(1) as f32,
                visible as f32 / labels.len() as f32,
            );
        }
    }
}
const PAGES: [(SettingsPage, &str, Sprite); 11] = [
    (SettingsPage::Appearance, "外观", Sprite::Settings),
    (SettingsPage::Video, "视频", Sprite::Camera),
    (SettingsPage::Editing, "编辑与播放", Sprite::Timeline),
    (SettingsPage::Skin, "皮肤", Sprite::Skin),
    (SettingsPage::Volume, "音频", Sprite::Volume),
    (SettingsPage::Hotkeys, "快捷键", Sprite::Hotkeys),
    (SettingsPage::Grid, "网格线", Sprite::Grid),
    (SettingsPage::Spectrum, "轨道频谱", Sprite::Volume),
    (SettingsPage::RadialMenu, "右键轮盘", Sprite::Settings),
    (SettingsPage::Agent, "AI 与 MCP", Sprite::Agent),
    (SettingsPage::About, "关于", Sprite::Folder),
];

impl ViewportWindow {
    pub(super) fn settings_window(&self, frame: &mut Frame, layout: &Layout) {
        let page = self.ui.settings_page;
        let rect = dialog_rect(layout, 1440., 880.);
        frame.block(layout.bounds);
        frame.fill(layout.bounds, tokens::SCRIM);
        frame.shadow(rect, Elevation::Dialog);
        frame.surface(rect);
        let nav_w = (rect.width * 0.215).clamp(240., 304.);
        let nav = Rect::new(rect.x + 14., rect.y + 14., nav_w, rect.height - 28.);
        frame.tint(nav, Sprite::Card, frame.colors.surface);
        frame.strong_text(
            Rect::new(nav.x + 26., nav.y + 22., nav.width - 52., 54.),
            "设置",
            42.,
            frame.colors.text,
            Align::Left,
        );
        let mut heading = "";
        let nav_top = nav.y + 96.;
        let nav_pitch = ((nav.bottom() - nav_top - 14.) / PAGES.len() as f32).clamp(52., 72.);
        let nav_row_h = (nav_pitch - 8.).max(44.);
        let icon_sz = (nav_row_h * 0.48).clamp(24., 32.);
        for (i, (item, label, icon)) in PAGES.into_iter().enumerate() {
            let selected = item == page;
            let row = Rect::new(
                nav.x + 12.,
                nav_top + i as f32 * nav_pitch,
                nav.width - 24.,
                nav_row_h,
            );
            frame.tool_button(row, Action::SettingsPage(item), selected, true);
            frame.tint(
                Rect::new(
                    row.x + 18.,
                    row.center()[1] - icon_sz * 0.5,
                    icon_sz,
                    icon_sz,
                ),
                icon,
                if selected {
                    frame.colors.accent
                } else {
                    frame.colors.secondary
                },
            );
            let label_rect = Rect::new(row.x + 64., row.y, (row.width - 76.).max(0.), row.height);
            if selected {
                frame.strong_text(label_rect, label, 24., frame.colors.accent, Align::Left);
            } else {
                frame.text(label_rect, label, 24., frame.colors.text, Align::Left);
            }
            if selected {
                heading = label;
            }
        }
        let body_x = nav.right() + 34.;
        let body = Rect::new(
            body_x,
            rect.y + 106.,
            (rect.right() - body_x - 34.).max(260.),
            (rect.height - 134.).max(220.),
        );
        frame.strong_text(
            Rect::new(body.x, rect.y + 26., (body.width - 72.).max(0.), 58.),
            heading,
            tokens::FONT_PAGE_TITLE,
            frame.colors.text,
            Align::Left,
        );
        frame.close_button(Rect::new(rect.right() - 66., rect.y + 24., 46., 46.));
        let legacy = Rect::new(body.x + (body.width - 801.) / 2., body.y - 80., 801., 760.);
        let first_paint = frame.paint.len();
        match page {
            SettingsPage::Skin => self.skin_content(frame, layout, legacy),
            SettingsPage::Hotkeys => self.hotkey_panel(frame, legacy),
            SettingsPage::Video => self.video_settings(frame, layout, body),
            SettingsPage::RadialMenu => self.radial_settings(frame, body),
            SettingsPage::Appearance => {
                let card = frame.setting_card_reserved(
                    body,
                    0,
                    "应用主题",
                    "选择编辑器窗口和控件的颜色",
                    404.,
                );
                frame.segmented_control(
                    Rect::new(card.right() - 404., card.y + 25., 378., 50.),
                    &[
                        SegmentedItem::new(
                            Action::SystemAppearance,
                            "跟随系统",
                            self.preferences.appearance == Appearance::System,
                        ),
                        SegmentedItem::new(
                            Action::LightAppearance,
                            "浅色",
                            self.preferences.appearance == Appearance::Light,
                        ),
                        SegmentedItem::new(
                            Action::DarkAppearance,
                            "深色",
                            self.preferences.appearance == Appearance::Dark,
                        ),
                    ],
                    tokens::FONT_BUTTON,
                );
                let material = frame.setting_card_reserved(
                    body,
                    1,
                    "云母材质",
                    "为窗口背景添加柔和色差与细纹",
                    118.,
                );
                toggle(frame, material, Action::ToggleMica, self.preferences.mica);
                let motion = frame.setting_card_reserved(
                    body,
                    2,
                    "界面动效",
                    "按钮反馈和窗口打开过渡",
                    118.,
                );
                toggle(
                    frame,
                    motion,
                    Action::ToggleMotion,
                    self.preferences.ui_motion,
                );
            }
            SettingsPage::Editing => {
                self.number_setting(
                    frame,
                    body,
                    0,
                    ("撤销次数", "保留的编辑历史步数"),
                    TextField::UndoLimit,
                    self.preferences.undo_buffer_size.to_string(),
                );
                let card = setting_card(frame, body, 1, "音画同步", "根据音频设备输出时刻同步预览");
                toggle(
                    frame,
                    card,
                    Action::ToggleSync,
                    self.preferences.playback_sync,
                );
                self.number_setting(
                    frame,
                    body,
                    2,
                    ("全局音频偏移", "毫秒"),
                    TextField::GlobalOffset,
                    self.preferences.global_audio_offset.to_string(),
                );
                let card = setting_card(
                    frame,
                    body,
                    3,
                    "Arcade 兼容模式",
                    "开启：新建与保存使用 Arcade；关闭：使用 project.arco",
                );
                toggle(
                    frame,
                    card,
                    Action::ToggleArcadeCompat,
                    self.preferences.arcade_compat_mode,
                );
            }
            SettingsPage::Volume => self.audio_settings(frame, layout, body),
            SettingsPage::Spectrum => self.spectrum_settings(frame, body),
            SettingsPage::Grid => {
                for (i, (label, field, value)) in [
                    ("横向网格", TextField::GridX, &self.preferences.grid_x),
                    ("纵向网格", TextField::GridY, &self.preferences.grid_y),
                ]
                .into_iter()
                .enumerate()
                {
                    let card = setting_card(
                        frame,
                        body,
                        i,
                        label,
                        if i == 0 {
                            "X 轴范围与间隔"
                        } else {
                            "Y 轴范围与间隔"
                        },
                    );
                    self.draw_left_field(
                        frame,
                        Rect::new(card.right() - 422., card.y + 22., 398., 44.),
                        field,
                        value,
                        true,
                    );
                }
            }
            SettingsPage::Agent => {
                let perm = frame.setting_card_reserved(
                    body,
                    0,
                    "AI 权限模式",
                    "控制 AI Agent 编辑谱面的权限（默认仅提案）",
                    404.,
                );
                frame.segmented_control(
                    Rect::new(perm.right() - 404., perm.y + 25., 378., 50.),
                    &[
                        SegmentedItem::new(
                            Action::AgentMode(0),
                            "只读",
                            self.agent_mode == AgentPermissionMode::ReadOnly,
                        ),
                        SegmentedItem::new(
                            Action::AgentMode(1),
                            "仅提案",
                            self.agent_mode == AgentPermissionMode::ProposeOnly,
                        ),
                        SegmentedItem::new(
                            Action::AgentMode(2),
                            "直接编辑",
                            self.agent_mode == AgentPermissionMode::FullEdit,
                        ),
                    ],
                    tokens::FONT_BUTTON,
                );
                let running = self.mcp_bridge.is_some();
                let active_port = self
                    .mcp_bridge
                    .as_ref()
                    .map_or(self.preferences.mcp_port, |b| b.port());
                let endpoint = format!("http://127.0.0.1:{active_port}/mcp");
                let svc = frame.setting_card_reserved(
                    body,
                    1,
                    "实时 MCP 服务",
                    if running {
                        &endpoint
                    } else {
                        "仅监听本机 127.0.0.1，支持实时联动与 GPU 预览"
                    },
                    324.,
                );
                frame.button(
                    Rect::new(svc.right() - 318., svc.y + 26., 140., 48.),
                    Action::McpToggle,
                    if running {
                        "停止服务"
                    } else {
                        "启动服务"
                    },
                    tokens::FONT_BUTTON,
                    true,
                    running,
                );
                frame.button(
                    Rect::new(svc.right() - 166., svc.y + 26., 140., 48.),
                    Action::McpCopyEndpoint,
                    "复制地址",
                    tokens::FONT_BUTTON,
                    true,
                    false,
                );
                let auto = frame.setting_card_reserved(
                    body,
                    2,
                    "启动时自动开启 MCP",
                    "打开桌面编辑器时自动监听本地 MCP 端口",
                    118.,
                );
                toggle(
                    frame,
                    auto,
                    Action::McpAutoStart,
                    self.preferences.mcp_auto_start,
                );
                self.number_setting(
                    frame,
                    body,
                    3,
                    ("MCP 监听端口", "本机 127.0.0.1 端口号（1024–65535）"),
                    TextField::McpPort,
                    self.preferences.mcp_port.to_string(),
                );
                let script_count = self.scripts.tools().len();
                let scripts_sub = format!("已加载 {script_count} 个 ExternalTools Lua 脚本");
                let scripts_card =
                    frame.setting_card_reserved(body, 4, "Lua 脚本工具", &scripts_sub, 264.);
                frame.button(
                    value_rect(scripts_card),
                    Action::AgentReloadScripts,
                    "重载脚本",
                    tokens::FONT_BUTTON,
                    true,
                    false,
                );
            }
            SettingsPage::About => {
                let fonts = setting_card(frame, body, 2, "界面字体", "Noto Sans CJK · Noto Sans");
                frame.button(
                    value_rect(fonts),
                    Action::FontLicense,
                    "字体许可",
                    22.,
                    true,
                    false,
                );

                setting_card(
                    frame,
                    body,
                    0,
                    "Arco",
                    concat!(
                        "版本 ",
                        env!("CARGO_PKG_VERSION"),
                        "   ·   ",
                        env!("CARGO_PKG_LICENSE")
                    ),
                );
                let card =
                    setting_card(frame, body, 1, "运行日志", "查看窗口、图形与工程的运行记录");
                frame.button(
                    value_rect(card),
                    Action::OpenLog,
                    "打开日志",
                    22.,
                    true,
                    false,
                );
                let monitor =
                    setting_card(frame, body, 3, "性能监视", "在右下角显示设备负载与渲染统计");
                toggle(
                    frame,
                    monitor,
                    Action::TogglePerformanceMonitor,
                    self.preferences.performance_monitor,
                );
            }
        }
        let now = std::time::Instant::now();
        if self.settings_animates(now)
            && let Some(start) = self.ui.settings_transition
        {
            let t = (now - start).as_secs_f32() / 0.14;
            frame.fade_from(first_paint, 1. - 0.42 * (1. - t).powi(2));
        }
    }
    fn number_setting(
        &self,
        frame: &mut Frame,
        body: Rect,
        index: usize,
        labels: (&str, &str),
        field: TextField,
        value: String,
    ) {
        let card = setting_card(frame, body, index, labels.0, labels.1);
        self.draw_left_field(frame, value_rect(card), field, &value, true);
    }
    fn video_settings(&self, frame: &mut Frame, layout: &Layout, body: Rect) {
        let prefs = &self.preferences;
        let resolution = value_rect(setting_card(
            frame,
            body,
            0,
            "窗口分辨率",
            "窗口模式下的客户区尺寸",
        ));
        frame.dropdown(
            resolution,
            Action::Resolution,
            &prefs.screen_resolution,
            !prefs.fullscreen,
        );
        let screen = setting_card(frame, body, 1, "全屏", "使用显示器的当前分辨率");
        toggle(frame, screen, Action::ToggleFullscreen, prefs.fullscreen);
        let fps = value_rect(setting_card(
            frame,
            body,
            2,
            "帧数限制",
            "播放及连续刷新时的最高帧率",
        ));
        let rate = if prefs.target_frame_rate < 0 {
            FPS_LABELS[0].into()
        } else {
            prefs.target_frame_rate.to_string()
        };
        frame.dropdown(fps, Action::Fps, &rate, true);
        for (i, (label, description, action, enabled)) in [
            (
                "垂直同步",
                "与显示器刷新同步呈现",
                Action::ToggleVsync,
                prefs.vsync,
            ),
            (
                "抗锯齿",
                "平滑视口内的高对比边缘",
                Action::ToggleAntialiasing,
                prefs.antialiasing,
            ),
            (
                "后处理",
                "对视口画面应用轻度锐化",
                Action::ToggleSharpen,
                prefs.sharpen,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let card = setting_card(frame, body, i + 3, label, description);
            toggle(frame, card, action, enabled);
        }
        match self.ui.dropdown {
            Some(Action::Resolution) => self.draw_settings_options(
                frame,
                layout,
                below(resolution),
                &RESOLUTIONS,
                &prefs.screen_resolution,
                Action::SelectResolution,
            ),
            Some(Action::Fps) => self.draw_settings_options(
                frame,
                layout,
                below(fps),
                &FPS_LABELS,
                &rate,
                Action::SelectFps,
            ),
            _ => {}
        }
    }

    fn spectrum_settings(&self, frame: &mut Frame, body: Rect) {
        let prefs = self.preferences.spectrum;
        for (i, (title, description, action, value)) in [
            (
                "启用轨道频谱",
                "在轨道上显示歌曲的对数频谱",
                Action::ToggleSpectrum,
                prefs.enabled,
            ),
            (
                "播放与录制时隐藏",
                "纯预览和 OBS 录制也使用此设置",
                Action::ToggleSpectrumPlayback,
                prefs.hide_in_playback,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let card = frame.setting_card_reserved(body, i, title, description, 118.);
            toggle(frame, card, action, value);
        }
        let frequency =
            frame.setting_card_reserved(body, 2, "频率分布", "选择低频在轨道上的位置", 382.);
        frame.segmented_control(
            Rect::new(frequency.right() - 380., frequency.y + 25., 354., 50.),
            &[
                SegmentedItem::new(
                    Action::SpectrumFrequency(false),
                    "左低右高",
                    prefs.frequency == SpectrumFrequency::LeftToRight,
                ),
                SegmentedItem::new(
                    Action::SpectrumFrequency(true),
                    "中心对称",
                    prefs.frequency == SpectrumFrequency::Centered,
                ),
            ],
            tokens::FONT_BUTTON,
        );
        for (i, (title, description, action, value, [min, max])) in [
            (
                "噪底阈值",
                "低于阈值的频谱完全透明",
                Action::SpectrumFloor,
                prefs.floor_db,
                SpectrumPreferences::FLOOR,
            ),
            (
                "增益",
                "调整频谱的显示强度",
                Action::SpectrumGain,
                prefs.gain_db,
                SpectrumPreferences::GAIN,
            ),
            (
                "透明度",
                "调整频谱覆盖轨道的浓淡",
                Action::SpectrumOpacity,
                prefs.opacity,
                SpectrumPreferences::OPACITY,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let card = frame.setting_card_reserved(body, i + 3, title, description, 474.);
            frame.slider(
                Rect::new(card.right() - 466., card.y + 32., 304., 36.),
                action,
                (value - min) / (max - min),
                true,
                false,
            );
            let label = frame.label_value(|| match action {
                Action::SpectrumOpacity => format!("{:.0}%", value * 100.),
                Action::SpectrumGain if value > 0. => format!("{value:+.0} dB"),
                _ => format!("{value:.0} dB"),
            });
            frame.text(
                Rect::new(card.right() - 148., card.y + 26., 122., 48.),
                &label,
                tokens::FONT_BUTTON,
                frame.colors.text,
                Align::Center,
            );
        }
    }

    fn audio_settings(&self, frame: &mut Frame, layout: &Layout, body: Rect) {
        let prefs = &self.preferences;
        for (i, (label, description, field, value)) in [
            (
                "谱面音量",
                "歌曲播放音量",
                TextField::MusicVolume,
                prefs.music_volume,
            ),
            (
                "判定音量",
                "音符判定音效音量",
                TextField::EffectVolume,
                prefs.effect_volume,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let card = frame.setting_card_reserved(body, i, label, description, 444.);
            frame.slider(
                Rect::new(card.right() - 442., card.y + 32., 284., 36.),
                Action::VolumeSlider(i as u8),
                f32::from(value) / 100.,
                true,
                false,
            );
            self.draw_field(
                frame,
                Rect::new(card.right() - 142., card.y + 26., 116., 48.),
                field,
                &volume_text(value),
                true,
            );
        }
        let status = self.chart.audio_status();
        let device = frame.label_value(|| {
            if let Some(error) = self.chart.audio_output_error() {
                return error.to_owned();
            }
            status.map_or_else(
                || "使用所选 API 的默认输出设备".into(),
                |status| format!("当前输出 {} · {} Hz", status.api, status.sample_rate),
            )
        });
        let card = frame.setting_card_reserved(body, 2, "音频 API", &device, 368.);
        let api = Rect::new(card.right() - 366., card.y + 26., 340., 48.);
        let selected = frame.label_value(|| prefs.audio_output.api_label());
        frame.dropdown(api, Action::AudioApi, &selected, true);

        let buffer = frame.label_value(|| {
            status.map_or_else(
                || "单位为帧，0 为自动".into(),
                |status| {
                    format!(
                        "有效设备 {} 帧 · PCM 输入 {} 帧",
                        status.device_frames, status.input_frames
                    )
                },
            )
        });
        let card = frame.setting_card_reserved(body, 3, "缓冲大小", &buffer, 434.);
        for (i, (name, field, size)) in [
            (
                "设备缓冲",
                TextField::AudioDeviceBuffer,
                prefs.audio_output.device_frames,
            ),
            (
                "PCM 输入缓冲",
                TextField::AudioInputBuffer,
                prefs.audio_output.input_frames,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let x = card.right() - 432. + i as f32 * 210.;
            frame.text(
                Rect::new(x, card.y + 8., 196., 30.),
                name,
                21.,
                frame.colors.secondary,
                Align::Left,
            );
            self.draw_left_field(
                frame,
                Rect::new(x, card.y + 42., 196., 44.),
                field,
                &frame.label_value(|| size.to_string()),
                true,
            );
        }
        let force = setting_card(
            frame,
            body,
            4,
            "强制音画同步",
            "设备等待 PCM 或恢复期间暂停画面时钟",
        );
        toggle(
            frame,
            force,
            Action::ToggleForceAudioSync,
            prefs.force_audio_sync,
        );
        let latency = frame.label_value(|| {
            status
                .and_then(|status| {
                    status.output_latency.map(|delay| {
                        format!(
                            "预计出声延迟 {:.1} ms · 欠载 {} 次",
                            delay.as_secs_f64() * 1000.,
                            status.underruns
                        )
                    })
                })
                .unwrap_or_else(|| "使用音频设备报告的预计出声时刻".into())
        });
        let card = setting_card(frame, body, 5, "自动补偿输出延迟", &latency);
        toggle(
            frame,
            card,
            Action::ToggleAutoAudioLatency,
            prefs.auto_audio_latency,
        );

        if self.ui.dropdown == Some(Action::AudioApi) {
            let mut labels = vec!["系统默认".to_owned()];
            labels.extend(self.ui.audio_apis.iter().map(|api| api.label()));
            let labels: Vec<_> = labels.iter().map(String::as_str).collect();
            self.draw_settings_options(
                frame,
                layout,
                below(api),
                &labels,
                &selected,
                Action::SelectAudioApi,
            );
        }
    }
}
fn setting_card(
    frame: &mut Frame,
    body: Rect,
    index: usize,
    title: &str,
    description: &str,
) -> Rect {
    frame.setting_card(body, index, title, description)
}
fn value_rect(card: Rect) -> Rect {
    Rect::new(
        card.right() - 252.,
        card.y + (card.height - 48.) * 0.5,
        226.,
        48.,
    )
}
fn toggle(frame: &mut Frame, card: Rect, action: Action, on: bool) {
    frame.setting_toggle(card, action, on);
}
