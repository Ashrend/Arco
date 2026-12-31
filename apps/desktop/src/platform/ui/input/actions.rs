use arco_presentation::ui::ScrollKind;
use arco_presentation::ui::i18n::{self, Text};
use std::{path::PathBuf, time::Instant};

use arco_chart::{SceneControl, Timing};
use arco_editor::{
    Availability, CommandArgs, CommandExecContext, CommandInvocation, NoteAction, Property,
    PropertyField,
};
use arco_presentation::ui::{Action, Panel};
use arco_script::{ExecutionMode, ScriptToolKind};

use super::{ViewportWindow, camera, is_dropdown, scene_control};
use crate::{
    platform::{
        ChartView, PerformanceMonitor,
        edit_panel::parse_property,
        project_commands::invalid,
        system::open_path,
        ui::{ExternalToolDraft, PendingUnsavedAction, panels},
    },
    project::{Difficulty, ProjectResult, ShutterStyle, SkinAssets, background_folder},
};

impl ViewportWindow {
    pub(super) fn apply_ui_action(&mut self, action: Action) {
        let locale = self.preferences.ui_locale;
        if self.ui.menu.is_some_and(|menu| menu.pinned)
            && self.enter_marking_submenu(action, Instant::now())
        {
            return;
        }
        let menu_item = if let (Some(menu), Action::DynamicMenuItem(_)) = (self.ui.menu, action) {
            self.resolved_menu_item_for_action(menu, action)
        } else {
            None
        };
        self.close_marking_menu();
        if self.ui.dropdown.is_some() && action != Action::Play && !is_dropdown(action) {
            self.set_ui_dropdown(None);
        }
        let result = if let Some(item) = menu_item {
            match item.availability {
                Availability::Enabled => item
                    .item
                    .command
                    .as_ref()
                    .map_or(Ok(()), |invocation| self.execute_engine_command(invocation)),
                Availability::Disabled(reason) => Err(invalid(&reason)),
                Availability::Hidden => Ok(()),
            }
        } else {
            self.execute_ui_action(action)
        };
        match result {
            Ok(()) => self.chart.refresh_timeline(),
            Err(error) if error.is::<arco_aff::DecodeError>() => {
                self.show_load_error(error.as_ref())
            }
            Err(error)
                if matches!(
                    action,
                    Action::Show(Panel::ProjectSettings)
                        | Action::SaveProjectSettings
                        | Action::SaveSonglistSettings
                        | Action::ExportSonglist
                ) =>
            {
                self.messages.push_back(super::super::Message::error(
                    Text::ProjectSettings.get(locale),
                    &crate::project::Issue::from_error(error.as_ref()).localized(locale),
                ))
            }
            Err(error) => self.announce_error(
                crate::project::Issue::from_error(error.as_ref())
                    .localized(self.preferences.ui_locale),
            ),
        }
        self.update_pointer_draft();
        self.update_status();
    }

    pub(in crate::platform::ui) fn execute_ui_action(
        &mut self,
        action: Action,
    ) -> ProjectResult<()> {
        let locale = self.preferences.ui_locale;
        match action {
            Action::SettingsPage(page) => {
                let previous = self.ui.settings_page;
                let now = std::time::Instant::now();
                let pill = self.settings_pill(now);
                let in_settings = matches!(
                    self.ui.panel,
                    Some(
                        Panel::Settings
                            | Panel::Skin
                            | Panel::Volume
                            | Panel::Hotkeys
                            | Panel::Grid
                    )
                );
                if in_settings && previous == page {
                    return Ok(());
                }
                if in_settings {
                    self.ui.panel = Some(Panel::Settings);
                    self.ui.focus = None;
                    self.window.set_ime_allowed(false);
                    self.ui.keyboard_focus = None;
                    self.ui.rebind = None;
                    self.set_ui_dropdown(None);
                    self.ui.reset_scroll(ScrollKind::Panel);
                    self.ui.reset_scroll(ScrollKind::Options);
                    self.ui.reset_scroll(ScrollKind::Picker);
                } else {
                    self.show_ui_panel(Panel::Settings);
                }
                self.ui.settings_pill_from = if in_settings {
                    pill
                } else {
                    Self::settings_page_index(page)
                };
                self.ui.settings_transition = self.preferences.ui_motion.then_some(now);
                self.ui.settings_page = page;
                if page == arco_presentation::ui::SettingsPage::Skin {
                    self.reload_background_catalog();
                }
                if page == arco_presentation::ui::SettingsPage::RadialMenu {
                    self.open_radial_settings();
                }
            }
            Action::Radial(action) => self.apply_radial_action(action)?,
            Action::SystemAppearance
            | Action::LightAppearance
            | Action::DarkAppearance
            | Action::ToggleVsync
            | Action::ToggleAntialiasing
            | Action::ToggleSharpen
            | Action::ToggleMotion
            | Action::TogglePerformanceMonitor
            | Action::ToggleMica
            | Action::PinProperties => {
                let mut prefs = self.preferences.clone();
                match action {
                    Action::SystemAppearance => {
                        prefs.appearance = crate::project::Appearance::System
                    }
                    Action::LightAppearance => prefs.appearance = crate::project::Appearance::Light,
                    Action::DarkAppearance => prefs.appearance = crate::project::Appearance::Dark,
                    Action::ToggleMotion => prefs.ui_motion = !prefs.ui_motion,
                    Action::TogglePerformanceMonitor => {
                        prefs.performance_monitor = !prefs.performance_monitor;
                    }
                    Action::ToggleMica => prefs.mica = !prefs.mica,
                    Action::ToggleVsync => prefs.vsync = !prefs.vsync,
                    Action::ToggleAntialiasing => prefs.antialiasing = !prefs.antialiasing,
                    Action::ToggleSharpen => prefs.sharpen = !prefs.sharpen,
                    Action::PinProperties => prefs.pin_properties = !prefs.pin_properties,
                    _ => unreachable!(),
                }
                prefs.save(&self.preferences_path)?;
                self.preferences = prefs;
                if action == Action::TogglePerformanceMonitor {
                    self.performance = self
                        .preferences
                        .performance_monitor
                        .then(PerformanceMonitor::new);
                }
                if action == Action::PinProperties {
                    self.dismiss_empty_properties();
                }
                self.window.request_redraw();
            }
            Action::DragProperties | Action::ResizeProperties => {}
            Action::MessageConfirm => self.confirm_message()?,
            Action::MessageReject => {
                self.confirm_close = true;
                self.ui.exit = true;
            }
            Action::MessageScroll => {}
            Action::Play | Action::PlayInPlayer => {
                self.toggle_ui_playback(action == Action::PlayInPlayer);
            }
            Action::FullPlaybackPreview => {
                if self.chart.document.is_some()
                    && !self.is_player_mode()
                    && !self.has_playback_flow()
                {
                    self.start_player_preview(Instant::now(), false);
                }
            }
            Action::Open => self.pick_project()?,
            Action::Folder => self.run_ui_command("folder")?,
            Action::Undo => self.chart.editor.undo(),
            Action::Redo => self.chart.editor.redo(),
            Action::Save => {
                self.chart.save()?;
                self.announce_success(Text::ChartSaved.get(locale).into());
            }
            Action::Sort => self.run_ui_command(if self.preferences.chart_sort_mode == 0 {
                "sort type"
            } else {
                "sort timing"
            })?,
            Action::Watch => {
                let enabled = self.chart.toggle_watch();
                self.announce_info(
                    if enabled {
                        Text::FileWatchingEnabled.get(locale)
                    } else {
                        Text::FileWatchingDisabled.get(locale)
                    }
                    .into(),
                );
            }
            Action::Auto => self.run_ui_command(if self.preferences.auto {
                "auto off"
            } else {
                "auto on"
            })?,
            Action::DragMode(mode) => self.change_drag_mode(mode),
            Action::DismissToast(id) => {
                self.toasts
                    .dismiss(id, Instant::now(), self.preferences.ui_motion)
            }
            Action::Camera => self.playfield.camera_mode = self.playfield.camera_mode.next(),
            Action::Exit => self.ui.exit = true,
            Action::UndoClose => self.resolve_pending_unsaved(true)?,
            Action::DiscardClose => self.resolve_pending_unsaved(false)?,
            Action::ToggleTime => self.ui.chart_clock = !self.ui.chart_clock,
            Action::Rate => {
                let now = Instant::now();
                self.update_playback_flow(now);
                self.chart.cycle_rate(now);
            }
            Action::Difficulty(number) => {
                self.set_ui_dropdown(None);
                self.switch_difficulty(number)?;
            }
            Action::Show(Panel::ProjectSettings) => {
                if self.ui.panel == Some(Panel::ProjectSettings) {
                    self.close_ui_panel();
                } else {
                    self.open_project_settings()?;
                }
            }
            Action::ProjectSettingsTab(tab) => {
                self.commit_field();
                if let Some(draft) = &mut self.ui.project_settings {
                    draft.tab = tab;
                    draft.set_status(None);
                }
                self.ui.reset_scroll(ScrollKind::Panel);
            }
            Action::ProjectDifficulty(index) => {
                self.commit_field();
                if let (Some(draft), Some(difficulty)) = (
                    &mut self.ui.project_settings,
                    Difficulty::new(usize::from(index)),
                ) {
                    draft.difficulty = difficulty;
                }
            }
            Action::ProjectRatingExplicit(index) => {
                if let Some(draft) = &mut self.ui.project_settings {
                    draft.toggle_rating_explicit(index);
                }
            }
            Action::SaveProjectSettings => self.save_project_settings()?,
            Action::VideoScope(difficulty) => {
                self.commit_field();
                if let Some(draft) = &mut self.ui.project_settings {
                    draft.switch_video_scope(difficulty);
                }
                self.ui.reset_scroll(ScrollKind::Panel);
            }
            Action::VideoEnabled => {
                if let Some(draft) = &mut self.ui.project_settings {
                    let video = draft.active_video_mut();
                    video.enabled = !video.enabled;
                    draft.set_status(None);
                }
            }
            Action::VideoPickFile => self.pick_video_background_file()?,
            Action::VideoClearFile => {
                if let Some(draft) = &mut self.ui.project_settings {
                    let video = draft.active_video_mut();
                    video.path = None;
                    video.enabled = false;
                    draft.set_status(None);
                }
            }
            Action::VideoClearDifficultyOverride => {
                if let Some(draft) = &mut self.ui.project_settings {
                    draft.clear_difficulty_video_override();
                }
            }
            Action::VideoLoop => {
                if let Some(draft) = &mut self.ui.project_settings {
                    let video = draft.active_video_mut();
                    video.r#loop = !video.r#loop;
                    draft.set_status(None);
                }
            }
            Action::VideoFollowRate => {
                if let Some(draft) = &mut self.ui.project_settings {
                    let video = draft.active_video_mut();
                    video.follow_rate = !video.follow_rate;
                    draft.set_status(None);
                }
            }
            Action::SonglistPage(page) => {
                if let Some(draft) = &mut self.ui.project_settings {
                    draft.songlist.page = page;
                }
                self.ui.reset_scroll(ScrollKind::Panel);
            }
            Action::SonglistDifficulty(index) => {
                if let (Some(draft), Some(difficulty)) = (
                    &mut self.ui.project_settings,
                    Difficulty::new(usize::from(index)),
                ) {
                    draft.songlist.difficulty = difficulty;
                }
            }
            Action::SonglistInscribed => {
                if let Some(draft) = &mut self.ui.project_settings {
                    draft.songlist.toggle_inscribed();
                }
            }
            Action::SonglistFlag(flag) => {
                if let Some(draft) = &mut self.ui.project_settings {
                    draft.songlist.toggle_flag(flag);
                }
            }
            Action::SonglistDifficultyWorldUnlock(index, value) => {
                if let Some(draft) = &mut self.ui.project_settings {
                    draft.songlist.set_difficulty_world_unlock(index, value);
                }
            }
            Action::SaveSonglistSettings => self.save_songlist_settings()?,
            Action::ExportSonglist => self.export_songlist()?,
            Action::Show(panel) => {
                if self.ui.panel == Some(panel) {
                    self.close_ui_panel();
                } else {
                    self.show_ui_panel(panel);
                }
            }
            Action::RefreshTiming => {
                self.chart.refresh_timeline();
                self.ui.reset_scroll(ScrollKind::Panel);
            }
            Action::TimingTab(tab) => {
                self.commit_field();
                self.set_ui_dropdown(None);
                self.ui.reset_scroll(ScrollKind::Panel);
                self.ui.timing_tab = tab;
            }
            Action::Close | Action::DismissPanel => self.close_ui_panel(),
            Action::Create(tool) => self.chart.editor.select_creation_tool(tool),
            Action::IdleCreation => {
                self.chart
                    .editor
                    .select_creation_tool(arco_editor::Tool::Select);
            }
            Action::ToggleCreation => self.chart.editor.toggle_creation(),
            Action::ToggleArcLine => self.chart.editor.toggle_arc_line(),
            Action::ToggleArcColor => self.chart.editor.toggle_arc_color(),
            Action::CycleArcCurve => self.chart.editor.cycle_arc_curve(),
            Action::SetArcCurve(curve) => self.chart.editor.set_creation_arc_curve(curve),
            Action::ToggleArcTap => self.chart.editor.toggle_arc_tap_mode(),
            Action::SetArcTapStandalone(standalone) => {
                self.chart.editor.set_arc_tap_standalone(standalone)
            }
            Action::Reselect(field) => self.chart.editor.begin_reselect(field),
            Action::Note(action) => {
                self.chart.apply_note_action(action)?;
                if action == NoteAction::Cancel {
                    self.dismiss_empty_properties();
                }
            }
            Action::MirrorTransfer => {
                self.chart.editor.toggle_transfer_mirror()?;
            }
            Action::SelectParent => self.chart.editor.select_parent_arc()?,
            Action::SeparateArcTaps => self.chart.editor.separate_arc_taps()?,
            Action::Group(group) => {
                self.chart.editor.set_active_group(group)?;
                self.set_ui_dropdown(None);
                self.ui.reset_scroll(ScrollKind::Panel);
            }
            Action::AddGroup => {
                self.chart.editor.add_timing_group()?;
                self.ui.reset_scroll(ScrollKind::Panel);
            }
            Action::RemoveGroup(id) => {
                self.show_ui_panel(Panel::DeleteGroup);
                self.ui.confirm_group = Some(id);
            }
            Action::ConfirmRemoveGroup => {
                if let Some(id) = self.ui.confirm_group.take() {
                    self.chart.editor.remove_timing_group(id)?;
                }
                self.show_ui_panel(Panel::Timing);
            }
            Action::PropertyGroup(group) => {
                self.chart.editor.set_property(Property::Group(group))?;
                self.set_ui_dropdown(None);
            }
            Action::PropertyChoice(field, index) => {
                self.set_ui_dropdown(None);
                let property = match field {
                    PropertyField::Curve => {
                        let i = usize::from(index);
                        if let Some(name) = panels::CURVES.get(i) {
                            parse_property(field, name, &self.chart)?
                        } else if let Some(curve) =
                            self.plugins.curves.get(i - panels::CURVES.len())
                        {
                            Property::PluginCurve(curve.key)
                        } else {
                            return Ok(());
                        }
                    }
                    PropertyField::Color if index >= 4 => {
                        let Some(color) = self.plugins.colors.get(usize::from(index) - 4) else {
                            return Ok(());
                        };
                        Property::PluginColor(color.key)
                    }
                    PropertyField::Color => Property::Color(i32::from(index)),
                    PropertyField::Void => Property::Void(index != 0),
                    _ => return Ok(()),
                };
                self.chart.editor.set_property(property)?;
            }
            Action::AddTiming => {
                let group = self.chart.editor.group();
                let baseline = self
                    .chart
                    .editor
                    .timings(group)?
                    .into_iter()
                    .rfind(|(_, timing)| timing.timing <= self.chart.time());
                let (bpm, beats_per_line) =
                    baseline.map_or((100., 4.), |(_, t)| (t.bpm, t.beats_per_line));
                self.chart.editor.add_timing(
                    group,
                    Timing {
                        timing: self.chart.time(),
                        bpm,
                        beats_per_line,
                    },
                )?;
            }
            Action::CloneTiming(id) => {
                self.chart.editor.clone_timing(id)?;
            }
            Action::RemoveTiming(id) => self.chart.editor.remove_timing(id)?,
            Action::SceneControlChoice(index) => {
                if usize::from(index) < scene_control::TYPES.len() + self.plugins.controls.len() {
                    self.ui.scene_control_kind = index;
                }
                self.set_ui_dropdown(None);
            }
            Action::AddSceneControl => {
                let control = SceneControl {
                    timing: self.chart.time(),
                    action: {
                        let i = usize::from(self.ui.scene_control_kind);
                        if let Some((_, action)) = scene_control::TYPES.get(i) {
                            action.clone()
                        } else if let Some(item) =
                            self.plugins.controls.get(i - scene_control::TYPES.len())
                        {
                            item.scene_action()
                        } else {
                            return Ok(());
                        }
                    },
                };
                self.chart
                    .editor
                    .add_scene_control(self.chart.editor.group(), control)?;
            }
            Action::CycleTrackDirection(id) | Action::ToggleTrackMask(id) => {
                let Some(mut control) = self.scene_control(id).cloned() else {
                    return Ok(());
                };
                let Some(mut settings) = scene_control::Transition::from_action(&control.action)
                else {
                    return Ok(());
                };
                if action == Action::CycleTrackDirection(id) {
                    settings.cycle();
                } else {
                    settings.mask = !settings.mask;
                }
                control.action = settings.action();
                self.chart.editor.edit_scene_control(id, control)?;
            }
            Action::CloneSceneControl(id) => {
                self.chart.editor.clone_scene_control(id)?;
            }
            Action::RemoveSceneControl(id) => self.chart.editor.remove_scene_control(id)?,
            Action::CameraEaseChoice(index) => {
                if usize::from(index) < camera::EASINGS.len() + self.plugins.cameras.len() {
                    self.ui.camera_ease = index;
                }
                self.set_ui_dropdown(None);
            }
            Action::AddCamera => {
                let i = usize::from(self.ui.camera_ease);
                let cam = if i < camera::EASINGS.len() {
                    camera::default_camera(self.chart.time(), self.ui.camera_ease)
                } else if let Some(item) = self.plugins.cameras.get(i - camera::EASINGS.len()) {
                    item.camera_event(self.chart.time())
                } else {
                    return Ok(());
                };
                self.chart
                    .editor
                    .add_camera(self.chart.editor.group(), cam)?;
            }
            Action::CloneCamera(id) => {
                self.chart.editor.clone_camera(id)?;
            }
            Action::RemoveCamera(id) => self.chart.editor.remove_camera(id)?,
            Action::FontLicense => {
                self.messages
                    .push_back(crate::platform::ui::Message::font_license(
                        self.preferences.ui_locale,
                    ))
            }
            Action::OpenLog => open_path(&self.runtime_log_path())?,
            Action::ToggleFullscreen => self.run_ui_command(if self.preferences.fullscreen {
                "fullscreen off"
            } else {
                "fullscreen on"
            })?,
            Action::SetAudioSyncMode(index) => {
                if let Some(&(mode, _)) =
                    crate::project::AudioSyncMode::CHOICES.get(usize::from(index))
                {
                    let mut prefs = self.preferences.clone();
                    prefs.set_audio_sync_mode(mode);
                    prefs.save(&self.preferences_path)?;
                    self.preferences = prefs;
                    self.chart.configure(&self.preferences);
                }
            }
            Action::ToggleArcNodeEditing => {
                let mut prefs = self.preferences.clone();
                prefs.arc_node_editing = !prefs.arc_node_editing;
                prefs.save(&self.preferences_path)?;
                self.preferences = prefs;
                self.chart.configure(&self.preferences);
            }
            Action::ToggleAutoAudioLatency => {
                self.run_ui_command(if self.preferences.auto_audio_latency {
                    "auto-audio-latency off"
                } else {
                    "auto-audio-latency on"
                })?
            }
            Action::DifficultyOptions
            | Action::TimingGroupOptions
            | Action::SceneControlOptions
            | Action::CameraEaseOptions
            | Action::PropertyOptions(_)
            | Action::Language
            | Action::Resolution
            | Action::Fps
            | Action::AudioApi
            | Action::SkinSelect(_) => {
                self.set_ui_dropdown((self.ui.dropdown != Some(action)).then_some(action));
                self.ui.reset_scroll(ScrollKind::Options);
                if let Action::SkinSelect(kind @ 2..=3) = action {
                    self.ui.skin_choices = SkinAssets::choices(&self.preferences, skin_kind(kind));
                }
                if self.ui.dropdown == Some(Action::DifficultyOptions) {
                    self.ui.difficulty_files = self
                        .chart
                        .document
                        .as_ref()
                        .and_then(|document| document.project.as_ref())
                        .map_or([false; 5], |project| {
                            std::array::from_fn(|index| {
                                project.root().join(format!("{index}.aff")).is_file()
                                    || project.root().join(format!("{index}.arco")).is_file()
                            })
                        });
                }
                if action == Action::AudioApi && self.ui.dropdown.is_some() {
                    self.ui.audio_apis = crate::project::audio_api_choices();
                }
            }
            Action::SelectLanguage(language) => {
                let mut prefs = self.preferences.clone();
                prefs.ui_locale = language;
                prefs.save(&self.preferences_path)?;
                self.chart.set_locale(language);
                self.preferences = prefs;
                self.sync_agent_menu();
                self.toasts.clear();
                self.set_ui_dropdown(None);
                self.update_status();
            }
            Action::SelectAudioApi(index) => {
                self.set_ui_dropdown(None);
                if index == 0 {
                    self.run_ui_command("audio-api default")?;
                } else if let Some(choice) = self.ui.audio_apis.get(usize::from(index - 1)) {
                    let command = choice.driver.as_ref().map_or_else(
                        || format!("audio-api {}", choice.api),
                        |driver| format!("audio-api {}/{driver}", choice.api),
                    );
                    self.run_ui_command(&command)?;
                }
            }
            Action::SelectResolution(index) => {
                self.set_ui_dropdown(None);
                if let Some(resolution) = panels::resolution(index) {
                    self.run_ui_command(&format!("resolution {resolution}"))?;
                }
            }
            Action::SelectFps(index) => {
                self.set_ui_dropdown(None);
                self.run_ui_command(&format!("fps {}", panels::FPS_VALUES[index as usize]))?
            }
            Action::ToggleGrid => self.chart.show_grid = !self.chart.show_grid,
            Action::ToggleSpectrum
            | Action::ToggleSpectrumPlayback
            | Action::SpectrumFrequency(_) => {
                use crate::project::SpectrumFrequency;
                let mut prefs = self.preferences.clone();
                let spectrum = &mut prefs.spectrum;
                match action {
                    Action::ToggleSpectrum => spectrum.enabled = !spectrum.enabled,
                    Action::ToggleSpectrumPlayback => {
                        spectrum.hide_in_playback = !spectrum.hide_in_playback
                    }
                    Action::SpectrumFrequency(false) => {
                        spectrum.frequency = SpectrumFrequency::LeftToRight
                    }
                    Action::SpectrumFrequency(true) => {
                        spectrum.frequency = SpectrumFrequency::Centered
                    }
                    _ => unreachable!(),
                }
                prefs.save(&self.preferences_path)?;
                self.preferences = prefs;
                self.window.request_redraw();
            }
            Action::ToggleWall => self.show_wall = !self.show_wall,
            Action::SkinReload => {
                self.reload_skin()?;
                self.reload_background_catalog();
            }
            Action::SkinFolderPick => {
                self.start_file_dialog(
                    crate::platform::file_dialog::DialogRequest::PickFolder {
                        title: Text::ChooseASkinPackFolder.get(locale).into(),
                        directory: None,
                    },
                    crate::platform::file_dialog::DialogPurpose::PickSkinFolder,
                );
            }
            Action::SkinFolderReset => {
                let mut prefs = self.preferences.clone();
                prefs.set_skin_folder(None);
                prefs.save(&self.preferences_path)?;
                self.preferences = prefs;
                self.reload_skin()?;
                self.reload_background_catalog();
                self.announce_success(i18n::default_skin_folder_restored(
                    locale,
                    SkinAssets::pack_label(&self.preferences),
                ));
            }
            Action::SkinSide(index) => {
                self.set_ui_dropdown(None);
                self.run_ui_command(&format!("side {}", panels::SIDES[index as usize]))?
            }
            Action::SkinChoice(1, index) => {
                self.set_ui_dropdown(None);
                if let Some(side) = ["follow", "light", "conflict"].get(index as usize) {
                    self.run_ui_command(&format!("note-side {side}"))?;
                }
            }
            Action::SkinChoice(4, index) => {
                self.set_ui_dropdown(None);
                if let Some(style) = ShutterStyle::ALL.get(index as usize) {
                    let mut preferences = self.preferences.clone();
                    preferences.selected_shutter = style.preference();
                    preferences.save(&self.preferences_path)?;
                    self.preferences = preferences;
                    self.reload_skin()?;
                }
            }
            Action::SkinChoice(kind, index) => {
                self.set_ui_dropdown(None);
                if let Some(name) = self.ui.skin_choices.get(index as usize) {
                    let name = if index == 0 { "default" } else { name };
                    self.run_ui_command(&format!("{} {name}", skin_kind(kind)))?;
                }
            }
            Action::SkinBackground(index) => self.choose_background(index)?,
            Action::PluginsFolder => {
                let path = super::super::plugins::folder()?;
                std::fs::create_dir_all(&path)?;
                open_path(&path)?;
            }
            Action::PluginsReload | Action::PluginSafeMode | Action::TogglePlugin(_) => {
                self.plugin_action(action)?;
            }
            Action::BackgroundFolder => {
                let path = background_folder();
                std::fs::create_dir_all(&path)?;
                open_path(&path)?;
            }
            Action::BackgroundReload => {
                self.request_skin_background()?;
                self.graphics.reload_thumbnails();
                self.reload_background_catalog();
            }
            Action::ObsAuth => self.run_ui_command(if self.obs.settings().use_password {
                "obs-auth off"
            } else {
                "obs-auth on"
            })?,
            Action::ObsConnect => self.run_ui_command("obs-connect")?,
            Action::ObsRecord => self.run_ui_command("obs-record")?,
            Action::ObsDisconnect => self.run_ui_command("obs-disconnect")?,
            Action::ObsStop => self.run_ui_command("obs-stop")?,
            Action::FaultCheck => {
                let (path, count) = self.check_project_faults()?;
                self.ui.fault_count = Some(count);
                open_path(&path)?;
            }
            Action::Hotkey(index) => {
                self.ui.rebind = Some(index);
                self.ui.rebind_started = Some(std::time::Instant::now());
            }
            Action::ResetHotkeys => self.reset_hotkeys()?,
            Action::Recovery(index) => self.run_ui_command(if index == 0 {
                "recover autosave"
            } else {
                "recover backup"
            })?,
            Action::Reload => self.reload_ui_chart(false)?,
            Action::CreateMenu => {
                if !self.chart.editor.creation_enabled() {
                    self.chart.editor.toggle_creation();
                    self.ui.rebind_started = Some(std::time::Instant::now());
                }
            }
            Action::MoreArcCurves | Action::DynamicMenuItem(_) | Action::CloseMarkingMenu => {}
            Action::McpToggle => {
                if self.mcp_bridge.is_some() {
                    let msg = self.stop_mcp_bridge();
                    self.announce_info(msg);
                } else {
                    let msg = self.start_mcp_bridge(None)?;
                    self.announce_success(msg);
                }
            }
            Action::McpAutoStart => {
                let mut prefs = self.preferences.clone();
                prefs.mcp_auto_start = !prefs.mcp_auto_start;
                prefs.save(&self.preferences_path)?;
                let enabled = prefs.mcp_auto_start;
                self.preferences = prefs;
                self.announce_info(
                    if enabled {
                        Text::McpWillStartOnLaunch.get(locale)
                    } else {
                        Text::McpWillNotStartOnLaunch.get(locale)
                    }
                    .into(),
                );
            }
            Action::McpCopyEndpoint => {
                let port = self
                    .mcp_bridge
                    .as_ref()
                    .map_or(self.preferences.mcp_port, |b| b.port());
                let endpoint = format!("http://127.0.0.1:{port}/mcp");
                if self.ui.clipboard.is_none() {
                    self.ui.clipboard = Some(
                        arboard::Clipboard::new()
                            .map_err(|e| invalid(&i18n::clipboard_unavailable(locale, e)))?,
                    );
                }
                if let Some(clipboard) = self.ui.clipboard.as_mut() {
                    clipboard
                        .set_text(endpoint.clone())
                        .map_err(|e| invalid(&i18n::copy_failed(locale, e)))?;
                }
                self.announce_success(i18n::copied_mcp_address(locale, endpoint));
            }
            Action::AgentMode(idx) => {
                let cmd = match idx {
                    0 => "agent-mode readonly",
                    1 => "agent-mode propose",
                    _ => "agent-mode full",
                };
                self.run_ui_command(cmd)?;
            }
            Action::AgentAcceptProposal => {
                let notice = self.accept_active_proposal()?;
                self.announce_success(notice);
            }
            Action::AgentRejectProposal => {
                if self.reject_active_proposal() {
                    self.announce_info(Text::PendingProposalRejectedAndCleared.get(locale).into());
                }
            }
            Action::AgentReloadScripts => {
                self.run_ui_command("scripts-reload")?;
            }
            Action::SelectExternalTool(index) => {
                if self
                    .ui
                    .external_tool
                    .as_ref()
                    .is_some_and(|draft| draft.index == index)
                {
                    self.ui.external_tool = None;
                } else if let Some(tool) = self.scripts.tool_infos().nth(index)
                    && let ScriptToolKind::Parameterized(specs) = &tool.kind
                {
                    self.ui.external_tool = Some(ExternalToolDraft::new(index, specs));
                }
            }
            Action::RunExternalTool(index) => self.run_external_tool(index)?,
            Action::Seek
            | Action::Flow
            | Action::VolumeSlider(_)
            | Action::SpectrumGain
            | Action::SpectrumFloor
            | Action::SpectrumOpacity
            | Action::VideoOpacity
            | Action::VideoDarken
            | Action::PanelScroll
            | Action::PickerScroll
            | Action::HotkeyScroll
            | Action::SkinScroll
            | Action::SettingsOptionsScroll
            | Action::Edit(_) => {}
        }
        Ok(())
    }

    fn run_external_tool(&mut self, index: usize) -> ProjectResult<()> {
        if !self.can_run_external_tool() {
            return Ok(());
        }
        let locale = self.preferences.ui_locale;
        let Some(tool) = self.scripts.tool_infos().nth(index) else {
            return Ok(());
        };
        let args = if let ScriptToolKind::Parameterized(specs) = &tool.kind {
            let Some(draft) = self
                .ui
                .external_tool
                .as_ref()
                .filter(|draft| draft.index == index)
            else {
                return Ok(());
            };
            draft.args(locale, specs)?
        } else {
            CommandArgs::new()
        };
        let id = tool.id.clone();
        self.run_lua_tool(&id, &args, ExecutionMode::Commit)?;
        if self.chart.editor.active_prompt().is_some() {
            self.close_ui_panel();
        }
        Ok(())
    }

    pub(in crate::platform) fn reload_ui_chart(&mut self, force: bool) -> ProjectResult<()> {
        let locale = self.preferences.ui_locale;
        if !force && self.chart.has_unsaved_file() {
            return Err(invalid(Text::SaveYourEditsOrPressCtrlShift.get(locale)));
        }
        self.abort_playback_flow(Instant::now());
        self.chart.reload(false)?;
        self.check_chart_plugins();
        self.playfield.reset_judgment_animation();
        self.reload_skin()?;
        self.announce_success(Text::ChartReloaded.get(locale).into());
        Ok(())
    }

    fn pick_project(&mut self) -> ProjectResult<()> {
        if !self.guard_document_replace(PendingUnsavedAction::PickProject)? {
            return Ok(());
        }
        self.perform_pick_project()
    }

    fn perform_pick_project(&mut self) -> ProjectResult<()> {
        let locale = self.preferences.ui_locale;
        self.start_file_dialog(
            crate::platform::file_dialog::DialogRequest::PickFolder {
                title: Text::ChooseProjectFolder.get(locale).into(),
                directory: None,
            },
            crate::platform::file_dialog::DialogPurpose::OpenProject,
        );
        Ok(())
    }

    pub(in crate::platform::ui) fn finish_pick_project(
        &mut self,
        path: PathBuf,
    ) -> ProjectResult<()> {
        let locale = self.preferences.ui_locale;
        let chart = ChartView::open(Some(path))?;
        self.queue_ui_chart(chart);
        self.announce_success(Text::ProjectFolderOpened.get(locale).into());
        Ok(())
    }

    pub(in crate::platform::ui) fn finish_pick_skin_folder(
        &mut self,
        path: PathBuf,
    ) -> ProjectResult<()> {
        let locale = self.preferences.ui_locale;
        let mut prefs = self.preferences.clone();
        let normalized =
            dunce::canonicalize(&path).unwrap_or_else(|_| dunce::simplified(&path).to_path_buf());
        prefs.set_skin_folder(Some(normalized));
        prefs.save(&self.preferences_path)?;
        self.preferences = prefs;
        self.reload_skin()?;
        self.reload_background_catalog();
        self.announce_success(i18n::skin_loaded(
            locale,
            SkinAssets::pack_label(&self.preferences),
        ));
        Ok(())
    }

    fn switch_difficulty(&mut self, number: u8) -> ProjectResult<()> {
        let locale = self.preferences.ui_locale;
        let difficulty = Difficulty::new(number as usize)
            .ok_or_else(|| invalid(Text::DifficultyNotFound.get(locale)))?;
        if is_current_difficulty(&self.chart, difficulty) {
            return Ok(());
        }
        if !self.guard_document_replace(PendingUnsavedAction::SwitchDifficulty(difficulty))? {
            return Ok(());
        }
        self.perform_difficulty_switch(difficulty)
    }

    fn perform_difficulty_switch(&mut self, difficulty: Difficulty) -> ProjectResult<()> {
        let chart = self.chart.switch(difficulty)?;
        self.queue_ui_chart(chart);
        Ok(())
    }

    pub(in crate::platform) fn guard_document_replace(
        &mut self,
        pending: PendingUnsavedAction,
    ) -> ProjectResult<bool> {
        if let Some(pending) = replacement_confirmation(
            &self.chart,
            self.obs.is_recording(),
            self.preferences.ui_locale,
            pending,
        )? {
            self.show_unsaved_confirmation(pending);
            return Ok(false);
        }
        Ok(true)
    }

    pub(in crate::platform) fn open_dropped_path(&mut self, path: PathBuf) -> ProjectResult<()> {
        if self.guard_document_replace(PendingUnsavedAction::OpenPath(path.clone()))? {
            self.perform_open_path(path);
        }
        Ok(())
    }

    fn perform_open_path(&mut self, path: PathBuf) {
        match ChartView::open(Some(path)) {
            Ok(chart) => {
                self.queue_ui_chart(chart);
                self.announce_success(Text::Opened.get(self.preferences.ui_locale).into());
            }
            Err(error) => self.show_load_error(error.as_ref()),
        }
    }

    fn resolve_pending_unsaved(&mut self, save_first: bool) -> ProjectResult<()> {
        let pending = self
            .ui
            .prepare_unsaved_resolution(&mut self.chart, save_first)?;
        self.close_ui_panel();
        match pending {
            PendingUnsavedAction::Quit => {
                self.confirm_close = true;
                self.ui.exit = true;
            }
            PendingUnsavedAction::SwitchDifficulty(difficulty) => {
                self.perform_difficulty_switch(difficulty)?;
            }
            PendingUnsavedAction::PickProject => self.perform_pick_project()?,
            PendingUnsavedAction::OpenPath(path) => self.perform_open_path(path),
        }
        Ok(())
    }

    pub(in crate::platform::ui) fn execute_engine_command(
        &mut self,
        invocation: &CommandInvocation,
    ) -> ProjectResult<()> {
        let locale = self.preferences.ui_locale;
        if invocation.id.as_str() == "view.toggle_grid" {
            self.chart.show_grid = !self.chart.show_grid;
            return Ok(());
        }
        if invocation.id.as_str() == "agent.proposal.accept" {
            let notice = self.accept_active_proposal()?;
            self.announce_success(notice);
            return Ok(());
        }
        if invocation.id.as_str() == "agent.proposal.reject" {
            if self.reject_active_proposal() {
                self.announce_info(Text::PendingProposalRejected.get(locale).into());
            }
            return Ok(());
        }
        if self.scripts.tool_info(&invocation.id).is_some() {
            self.run_lua_tool(
                &invocation.id,
                &invocation.args,
                arco_script::ExecutionMode::Commit,
            )?;
            return Ok(());
        }
        let outcome = {
            let current_time = self.chart.time();
            let grid_enabled = self.chart.show_grid;
            let grid_density = self.chart.grid_density;
            let (editor, timeline) = self.chart.editor_and_timeline();
            let mut ctx = CommandExecContext {
                editor,
                timeline: Some(timeline),
                grid_enabled,
                grid_density,
                current_time,
            };
            self.commands.execute(invocation, &mut ctx)?
        };
        if let Some(message) = outcome.message {
            if invocation.id.as_str() == "proposal.accept" {
                self.announce_success(message);
            } else {
                self.announce_info(message);
            }
        }
        if matches!(
            invocation.id.as_str(),
            "proposal.accept" | "proposal.reject" | "edit.cancel"
        ) {
            self.sync_agent_menu();
        }
        Ok(())
    }

    pub(super) fn run_ui_command(&mut self, command: &str) -> ProjectResult<()> {
        let trimmed = command.trim();
        if trimmed == "recovery" {
            self.show_ui_panel(Panel::Recovery);
            return Ok(());
        }
        let notice = self.execute_project_command(command)?;
        if notice.is_empty() {
            return Ok(());
        }
        let name = trimmed.split_whitespace().next().unwrap_or("");
        if matches!(
            name,
            "open" | "folder" | "recover" | "skin-reload" | "scripts-reload" | "mcp-start"
        ) {
            self.announce_success(notice);
        } else {
            self.announce_info(notice);
        }
        Ok(())
    }
}

fn is_current_difficulty(chart: &ChartView, difficulty: Difficulty) -> bool {
    chart
        .document
        .as_ref()
        .and_then(|document| document.project.as_ref())
        .is_some_and(|project| project.difficulty == difficulty)
}

fn replacement_confirmation(
    chart: &ChartView,
    recording: bool,
    locale: arco_presentation::ui::FontLocale,
    pending: PendingUnsavedAction,
) -> ProjectResult<Option<PendingUnsavedAction>> {
    if recording {
        return Err(invalid(Text::StopObsFirst.get(locale)));
    }
    Ok(chart.has_unsaved_file().then_some(pending))
}

fn skin_kind(index: u8) -> &'static str {
    ["theme", "note"][usize::from(index) - 2]
}
