use super::{FLYOUT_PADDING, FLYOUT_ROW, RESOLUTIONS, ViewportWindow, below, fit_dropdown};
use crate::{
    platform::ui::input::volume_text,
    project::{Appearance, SpectrumFrequency, SpectrumPreferences},
};
use arco_presentation::ui::i18n::{self, Text};
use arco_presentation::ui::{
    Action, Align, Elevation, Frame, Layout, Rect, SegmentedItem, SettingsPage, Sprite, TextField,
    dialog_rect, tokens,
};
use arco_protocol::AgentPermissionMode;
const SETTINGS_VISIBLE_ROWS: usize = 4;

impl ViewportWindow {
    pub(in crate::platform::ui) fn settings_option_last_row(&self) -> usize {
        match self.ui.dropdown {
            Some(Action::Resolution) => RESOLUTIONS.len() - SETTINGS_VISIBLE_ROWS,
            Some(Action::Fps) => super::FPS_VALUES.len() - SETTINGS_VISIBLE_ROWS,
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
const PAGES: [(SettingsPage, Text, Sprite); 11] = [
    (SettingsPage::Appearance, Text::Appearance, Sprite::Settings),
    (SettingsPage::Video, Text::Video, Sprite::Camera),
    (
        SettingsPage::Editing,
        Text::EditingPlayback,
        Sprite::Timeline,
    ),
    (SettingsPage::Skin, Text::Skin, Sprite::Skin),
    (SettingsPage::Volume, Text::Audio, Sprite::Volume),
    (SettingsPage::Hotkeys, Text::Shortcuts, Sprite::Hotkeys),
    (SettingsPage::Grid, Text::Grid, Sprite::Grid),
    (SettingsPage::Spectrum, Text::Spectrum, Sprite::Volume),
    (SettingsPage::RadialMenu, Text::RadialMenu, Sprite::Settings),
    (SettingsPage::Agent, Text::AiMcp, Sprite::Agent),
    (SettingsPage::About, Text::About, Sprite::Folder),
];

impl ViewportWindow {
    pub(super) fn settings_window(&self, frame: &mut Frame, layout: &Layout) {
        let locale = frame.font_locale;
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
            Text::Settings.get(locale),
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
            let label = label.get(locale);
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
                    Text::AppTheme.get(locale),
                    Text::ColorsForTheEditorAndItsControls.get(locale),
                    404.,
                );
                frame.segmented_control(
                    Rect::new(card.right() - 404., card.y + 25., 378., 50.),
                    &[
                        SegmentedItem::new(
                            Action::SystemAppearance,
                            Text::System.get(locale),
                            self.preferences.appearance == Appearance::System,
                        ),
                        SegmentedItem::new(
                            Action::LightAppearance,
                            Text::Light.get(locale),
                            self.preferences.appearance == Appearance::Light,
                        ),
                        SegmentedItem::new(
                            Action::DarkAppearance,
                            Text::Dark.get(locale),
                            self.preferences.appearance == Appearance::Dark,
                        ),
                    ],
                    tokens::FONT_BUTTON,
                );
                let material = frame.setting_card_reserved(
                    body,
                    1,
                    Text::MicaTexture.get(locale),
                    Text::AddASubtleTextureToTheWindow.get(locale),
                    118.,
                );
                toggle(frame, material, Action::ToggleMica, self.preferences.mica);
                let motion = frame.setting_card_reserved(
                    body,
                    2,
                    Text::Motion.get(locale),
                    Text::AnimateButtonsAndWindowTransitions.get(locale),
                    118.,
                );
                toggle(
                    frame,
                    motion,
                    Action::ToggleMotion,
                    self.preferences.ui_motion,
                );
                let card = setting_card(
                    frame,
                    body,
                    3,
                    Text::Language.get(locale),
                    Text::LanguageHint.get(locale),
                );
                let anchor = value_rect(card);
                frame.dropdown(anchor, Action::Language, locale.native_name(), true);
                if self.ui.dropdown == Some(Action::Language) {
                    let choices = arco_presentation::ui::FontLocale::ALL;
                    self.draw_settings_options(
                        frame,
                        layout,
                        below(anchor),
                        &choices.map(|l| l.native_name()),
                        locale.native_name(),
                        |i| Action::SelectLanguage(choices[usize::from(i)]),
                    );
                }
            }
            SettingsPage::Editing => {
                self.number_setting(
                    frame,
                    body,
                    0,
                    (
                        Text::UndoHistory.get(locale),
                        Text::NumberOfEditsToKeep.get(locale),
                    ),
                    TextField::UndoLimit,
                    self.preferences.undo_buffer_size.to_string(),
                );
                let card = setting_card(
                    frame,
                    body,
                    1,
                    Text::SyncToAudio.get(locale),
                    Text::MatchPreviewTimingToTheAudioDevice.get(locale),
                );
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
                    (
                        Text::GlobalAudioOffset.get(locale),
                        Text::Milliseconds.get(locale),
                    ),
                    TextField::GlobalOffset,
                    self.preferences.global_audio_offset.to_string(),
                );
                let card = setting_card(
                    frame,
                    body,
                    3,
                    Text::ArcadeCompatibilityMode.get(locale),
                    Text::CompatibilityDescription.get(locale),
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
                    (
                        Text::HorizontalGrid.get(locale),
                        TextField::GridX,
                        &self.preferences.grid_x,
                    ),
                    (
                        Text::VerticalGrid.get(locale),
                        TextField::GridY,
                        &self.preferences.grid_y,
                    ),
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
                            Text::XAxisRangeAndSpacing.get(locale)
                        } else {
                            Text::YAxisRangeAndSpacing.get(locale)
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
                    Text::AiPermissions.get(locale),
                    Text::ChooseHowAgentsMayEditChartsDefault.get(locale),
                    404.,
                );
                frame.segmented_control(
                    Rect::new(perm.right() - 404., perm.y + 25., 378., 50.),
                    &[
                        SegmentedItem::new(
                            Action::AgentMode(0),
                            Text::ReadOnly.get(locale),
                            self.agent_mode == AgentPermissionMode::ReadOnly,
                        ),
                        SegmentedItem::new(
                            Action::AgentMode(1),
                            Text::Propose.get(locale),
                            self.agent_mode == AgentPermissionMode::ProposeOnly,
                        ),
                        SegmentedItem::new(
                            Action::AgentMode(2),
                            Text::Edit.get(locale),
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
                    Text::LiveMcpServer.get(locale),
                    if running {
                        &endpoint
                    } else {
                        Text::LocalConnectionsAndGpuPreviewsOn127.get(locale)
                    },
                    324.,
                );
                frame.button(
                    Rect::new(svc.right() - 318., svc.y + 26., 140., 48.),
                    Action::McpToggle,
                    if running {
                        Text::StopServer.get(locale)
                    } else {
                        Text::StartServer.get(locale)
                    },
                    tokens::FONT_BUTTON,
                    true,
                    running,
                );
                frame.button(
                    Rect::new(svc.right() - 166., svc.y + 26., 140., 48.),
                    Action::McpCopyEndpoint,
                    Text::CopyAddress.get(locale),
                    tokens::FONT_BUTTON,
                    true,
                    false,
                );
                let auto = frame.setting_card_reserved(
                    body,
                    2,
                    Text::StartMcpOnLaunch.get(locale),
                    Text::ListenOnTheLocalMcpPortWhen.get(locale),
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
                    (
                        Text::McpPort.get(locale),
                        Text::LocalPortOn127001.get(locale),
                    ),
                    TextField::McpPort,
                    self.preferences.mcp_port.to_string(),
                );
                let script_count = self.scripts.tools().len();
                let scripts_sub = i18n::loaded_externaltools_lua_scripts(locale, script_count);
                let scripts_card = frame.setting_card_reserved(
                    body,
                    4,
                    Text::LuaTools.get(locale),
                    &scripts_sub,
                    264.,
                );
                frame.button(
                    value_rect(scripts_card),
                    Action::AgentReloadScripts,
                    Text::ReloadScripts.get(locale),
                    tokens::FONT_BUTTON,
                    true,
                    false,
                );
            }
            SettingsPage::About => {
                let fonts = setting_card(
                    frame,
                    body,
                    2,
                    Text::InterfaceFonts.get(locale),
                    "Inter · IBM Plex Sans SC / TC / JP",
                );
                frame.button(
                    value_rect(fonts),
                    Action::FontLicense,
                    Text::FontLicenses.get(locale),
                    22.,
                    true,
                    false,
                );

                setting_card(
                    frame,
                    body,
                    0,
                    "Arco",
                    &format!(
                        "{}{}   ·   {}",
                        Text::VersionPrefix.get(locale),
                        env!("CARGO_PKG_VERSION"),
                        env!("CARGO_PKG_LICENSE")
                    ),
                );
                let card = setting_card(
                    frame,
                    body,
                    1,
                    Text::RuntimeLog.get(locale),
                    Text::WindowGraphicsAndProjectEvents.get(locale),
                );
                frame.button(
                    value_rect(card),
                    Action::OpenLog,
                    Text::OpenLog.get(locale),
                    22.,
                    true,
                    false,
                );
                let monitor = setting_card(
                    frame,
                    body,
                    3,
                    Text::PerformanceMonitor.get(locale),
                    Text::ShowDeviceLoadAndRenderingStatsIn.get(locale),
                );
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
        let locale = frame.font_locale;
        let prefs = &self.preferences;
        let resolution = value_rect(setting_card(
            frame,
            body,
            0,
            Text::WindowResolution.get(locale),
            Text::ContentSizeInWindowedMode.get(locale),
        ));
        frame.dropdown(
            resolution,
            Action::Resolution,
            &prefs.screen_resolution,
            !prefs.fullscreen,
        );
        let screen = setting_card(
            frame,
            body,
            1,
            Text::FullScreen.get(locale),
            Text::UseTheCurrentDisplayResolution.get(locale),
        );
        toggle(frame, screen, Action::ToggleFullscreen, prefs.fullscreen);
        let fps = value_rect(setting_card(
            frame,
            body,
            2,
            Text::FrameLimit.get(locale),
            Text::MaximumFrameRateDuringPlaybackAndRedraws.get(locale),
        ));
        let fps_labels = [Text::Auto.get(locale), "30", "60", "90", "120", "144"];
        let rate = if prefs.target_frame_rate < 0 {
            fps_labels[0].into()
        } else {
            prefs.target_frame_rate.to_string()
        };
        frame.dropdown(fps, Action::Fps, &rate, true);
        for (i, (label, description, action, enabled)) in [
            (
                Text::Vsync.get(locale),
                Text::PresentFramesInSyncWithTheDisplay.get(locale),
                Action::ToggleVsync,
                prefs.vsync,
            ),
            (
                Text::Antialiasing.get(locale),
                Text::SmoothHighContrastEdgesInTheViewport.get(locale),
                Action::ToggleAntialiasing,
                prefs.antialiasing,
            ),
            (
                Text::PostProcessing.get(locale),
                Text::ApplyLightSharpeningToTheViewport.get(locale),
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
                &fps_labels,
                &rate,
                Action::SelectFps,
            ),
            _ => {}
        }
    }

    fn spectrum_settings(&self, frame: &mut Frame, body: Rect) {
        let locale = frame.font_locale;
        let prefs = self.preferences.spectrum;
        for (i, (title, description, action, value)) in [
            (
                Text::TrackSpectrum.get(locale),
                Text::ShowTheSongSLogFrequencySpectrum.get(locale),
                Action::ToggleSpectrum,
                prefs.enabled,
            ),
            (
                Text::HideDuringPlayback.get(locale),
                Text::AlsoHideInPreviewAndObsRecordings.get(locale),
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
        let frequency = frame.setting_card_reserved(
            body,
            2,
            Text::FrequencyLayout.get(locale),
            Text::ChooseWhereLowFrequenciesAppear.get(locale),
            382.,
        );
        frame.segmented_control(
            Rect::new(frequency.right() - 380., frequency.y + 25., 354., 50.),
            &[
                SegmentedItem::new(
                    Action::SpectrumFrequency(false),
                    Text::BassLeft.get(locale),
                    prefs.frequency == SpectrumFrequency::LeftToRight,
                ),
                SegmentedItem::new(
                    Action::SpectrumFrequency(true),
                    Text::Centered.get(locale),
                    prefs.frequency == SpectrumFrequency::Centered,
                ),
            ],
            tokens::FONT_BUTTON,
        );
        for (i, (title, description, action, value, [min, max])) in [
            (
                Text::NoiseFloor.get(locale),
                Text::HideFrequenciesBelowThisThreshold.get(locale),
                Action::SpectrumFloor,
                prefs.floor_db,
                SpectrumPreferences::FLOOR,
            ),
            (
                Text::Gain.get(locale),
                Text::AdjustSpectrumIntensity.get(locale),
                Action::SpectrumGain,
                prefs.gain_db,
                SpectrumPreferences::GAIN,
            ),
            (
                Text::Opacity.get(locale),
                Text::AdjustHowMuchOfTheTrackShows.get(locale),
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
        let locale = frame.font_locale;
        let prefs = &self.preferences;
        for (i, (label, description, field, value)) in [
            (
                Text::MusicVolume.get(locale),
                Text::SongPlaybackLevel.get(locale),
                TextField::MusicVolume,
                prefs.music_volume,
            ),
            (
                Text::HitVolume.get(locale),
                Text::NoteHitSoundLevel.get(locale),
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
                return error;
            }
            status.map_or_else(
                || Text::DefaultOutputHint.get(locale).into(),
                |status| i18n::output_hz(locale, status.api, status.sample_rate),
            )
        });
        let card = frame.setting_card_reserved(body, 2, Text::AudioApi.get(locale), &device, 368.);
        let api = Rect::new(card.right() - 366., card.y + 26., 340., 48.);
        let selected = frame.label_value(|| prefs.audio_output.api_label(locale));
        frame.dropdown(api, Action::AudioApi, &selected, true);

        let buffer = frame.label_value(|| {
            status.map_or_else(
                || Text::BufferUnits.get(locale).into(),
                |status| {
                    i18n::device_frames_pcm_input_frames(
                        locale,
                        status.device_frames,
                        status.input_frames,
                    )
                },
            )
        });
        let card =
            frame.setting_card_reserved(body, 3, Text::BufferSize.get(locale), &buffer, 434.);
        for (i, (name, field, size)) in [
            (
                Text::DeviceBuffer.get(locale),
                TextField::AudioDeviceBuffer,
                prefs.audio_output.device_frames,
            ),
            (
                Text::PcmInputBuffer.get(locale),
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
            Text::ForceAudioSync.get(locale),
            Text::PauseTheClockWhileTheDeviceWaits.get(locale),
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
                        i18n::output_delay_ms_underruns(
                            locale,
                            delay.as_secs_f64() * 1000.,
                            status.underruns,
                        )
                    })
                })
                .unwrap_or_else(|| Text::OutputTimeHint.get(locale).into())
        });
        let card = setting_card(
            frame,
            body,
            5,
            Text::CompensateOutputLatency.get(locale),
            &latency,
        );
        toggle(
            frame,
            card,
            Action::ToggleAutoAudioLatency,
            prefs.auto_audio_latency,
        );

        if self.ui.dropdown == Some(Action::AudioApi) {
            let mut labels = vec![Text::SystemDefault.get(locale).to_owned()];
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
