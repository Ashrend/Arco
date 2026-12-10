use arco_presentation::ui::i18n::{self, Text};
use std::{io, path::PathBuf, str::FromStr};

use crate::project::{
    AudioOutputSettings, AudioSyncMode, Preferences, ProjectResult, SnapshotKind,
    audio_api_choices, available_audio_apis, parse_resolution, resolve_background,
};

use super::{ViewportWindow, system::open_path};

impl ViewportWindow {
    pub(super) fn execute_project_command(&mut self, input: &str) -> ProjectResult<String> {
        let locale = self.preferences.ui_locale;
        let (name, value) = split(input.trim());
        let value = value.trim_matches('"');
        match name {
            "open" => {
                if value.is_empty() {
                    return Err(invalid(Text::EnterAProjectFolderOrAffPath.get(locale)));
                }
                if !self.guard_document_replace(super::ui::PendingUnsavedAction::OpenPath(
                    PathBuf::from(value),
                ))? {
                    return Ok(String::new());
                }
                let chart = super::ChartView::open(Some(PathBuf::from(value)))?;
                self.install_chart(chart);
                Ok(Text::Opened.get(locale).into())
            }
            "folder" => {
                let document = self
                    .chart
                    .document
                    .as_ref()
                    .ok_or_else(|| invalid(Text::OpenAChartFirst.get(locale)))?;
                let root = document
                    .project
                    .as_ref()
                    .map(|project| project.root())
                    .or_else(|| document.path().parent())
                    .ok_or_else(|| invalid(Text::DirectoryNotFound.get(locale)))?;
                open_path(root)?;
                Ok(Text::DirectoryOpened.get(locale).into())
            }
            "info" => self
                .chart
                .resource_status()
                .ok_or_else(|| invalid(Text::OpenAProjectFolderFirst.get(locale))),
            "faults" => {
                let (path, count) = self.check_project_faults()?;
                if value == "open" {
                    open_path(&path)?;
                }
                Ok(i18n::check_complete_issues(locale, path.display(), count))
            }
            "title" | "artist" | "rating" | "bpm" | "offset" => self.edit_project(name, value),
            "recover" => {
                let (kind, index) = split(value);
                let kind = match kind {
                    "autosave" => SnapshotKind::Autosave,
                    "backup" => SnapshotKind::Backup,
                    _ => return Err(invalid(Text::UseRecoverAutosaveOrRecoverBackup.get(locale))),
                };
                let (index, force) = index
                    .strip_suffix('!')
                    .map_or((index, false), |index| (index.trim(), true));
                if self.chart.has_unsaved_file() && !force {
                    return Err(invalid(Text::SaveYourEditsOrAppendToThe.get(locale)));
                }
                self.obs.cancel(&mut self.chart, std::time::Instant::now());
                self.chart
                    .restore(kind, if index.is_empty() { 0 } else { parse(index)? })
            }
            "skin-reload" => {
                self.reload_skin()?;
                Ok(Text::SkinReloaded.get(locale).into())
            }
            "scripts-reload" => {
                let count = self.reload_scripts()?;
                Ok(i18n::reloaded_lua_tools(locale, count))
            }
            "lua" | "lua-preview" => {
                let mode = if name == "lua-preview" {
                    arco_script::ExecutionMode::Preview
                } else {
                    arco_script::ExecutionMode::Commit
                };
                let (target, tail) = split(value);
                if target.is_empty() {
                    return Err(invalid(Text::UsageLuaToolIdOrNameParam.get(locale)));
                }
                let tool = self
                    .scripts
                    .tools()
                    .into_iter()
                    .find(|t| t.id.as_str() == target || t.name == target)
                    .ok_or_else(|| invalid(Text::LuaToolNotFound.get(locale)))?;
                let mut args = arco_editor::CommandArgs::new();
                for token in tail.split_whitespace() {
                    if let Some((k, v)) = token.split_once('=') {
                        args.insert(k.to_owned(), arco_editor::ParamValue::String(v.to_owned()));
                    }
                }
                self.run_lua_tool(&tool.id, &args, mode)?;
                self.chart.refresh_timeline();
                Ok(i18n::script_executed(locale, tool.name))
            }
            "agent-mode" => {
                if value.is_empty() {
                    return Ok(i18n::permission_options(
                        locale,
                        i18n::builtin(self.agent_mode.label_zh(), locale),
                        self.agent_mode.as_str(),
                    ));
                }
                let next: arco_protocol::AgentPermissionMode =
                    value.parse().map_err(|err: String| invalid(&err))?;
                self.agent_mode = next;
                self.preferences.agent_permission_mode = next.as_str().into();
                self.preferences.save(&self.preferences_path)?;
                Ok(i18n::ai_permissions_set_to(
                    locale,
                    i18n::builtin(next.label_zh(), locale),
                    next.as_str(),
                ))
            }
            "mcp-start" => {
                let port = if value.is_empty() {
                    None
                } else {
                    Some(parse::<u16>(value)?)
                };
                self.start_mcp_bridge(port)
            }
            "mcp-port" => {
                let port = parse::<u16>(value)?;
                if port < 1024 {
                    return Err(invalid(Text::McpPortMustBe102465535.get(locale)));
                }
                self.preferences.mcp_port = port;
                self.preferences.save(&self.preferences_path)?;
                if self.mcp_bridge.is_some() {
                    self.stop_mcp_bridge();
                    self.start_mcp_bridge(Some(port))
                } else {
                    Ok(i18n::mcp_port_set_to(locale, port))
                }
            }
            "mcp-stop" => Ok(self.stop_mcp_bridge()),
            "mcp-status" => {
                let status = match &self.mcp_bridge {
                    Some(bridge) => i18n::running(locale, bridge.endpoint()),
                    None => Text::StoppedEnterMcpStartToStart.get(locale).into(),
                };
                Ok(i18n::mcp_ai_permissions(
                    locale,
                    i18n::builtin(self.agent_mode.label_zh(), locale),
                    status,
                ))
            }
            "proposal-accept" => self.accept_active_proposal(),
            "proposal-reject" => {
                if self.reject_active_proposal() {
                    Ok(Text::PendingProposalRejectedAndCleared.get(locale).into())
                } else {
                    Ok(Text::NoPendingProposal.get(locale).into())
                }
            }
            command if command.starts_with("obs-") => {
                self.obs.command(command, value, &mut self.chart)
            }
            "resolution"
            | "fullscreen"
            | "fps"
            | "velocity"
            | "undo"
            | "audio-sync"
            | "sync"
            | "auto"
            | "audio-api"
            | "audio-device-buffer"
            | "audio-input-buffer"
            | "force-audio-sync"
            | "auto-audio-latency"
            | "global-offset"
            | "sort"
            | "skin"
            | "side"
            | "note-side"
            | "note"
            | "theme"
            | "background"
            | "skin-background" => self.edit_preference(name, value),
            _ => Err(invalid(Text::ProjectCommandHelp.get(locale))),
        }
    }

    pub(super) fn check_project_faults(&self) -> ProjectResult<(PathBuf, usize)> {
        let locale = self.preferences.ui_locale;
        let project = self
            .chart
            .document
            .as_ref()
            .and_then(|document| document.project.as_ref())
            .ok_or_else(|| invalid(Text::OpenAProjectFolderFirst.get(locale)))?;
        project.write_fault_report(self.chart.editor.chart())
    }

    pub(super) fn edit_project(&mut self, name: &str, value: &str) -> ProjectResult<String> {
        let locale = self.preferences.ui_locale;
        if name == "offset" {
            self.chart.editor.set_audio_offset(parse(value)?)?;
            self.chart.refresh_timeline();
            self.chart.seek(self.chart.time().0);
            return Ok(Text::AffAudiooffsetUpdated.get(locale).into());
        }
        let project = self
            .chart
            .document
            .as_mut()
            .and_then(|document| document.project.as_mut())
            .ok_or_else(|| invalid(Text::OpenAProjectFolderFirst.get(locale)))?;
        let difficulty = project.difficulty.index();
        let scoped = project.media.difficulty_audio;
        let bpm = if name == "bpm" {
            let bpm: f32 = parse(value)?;
            if !bpm.is_finite() {
                return Err(invalid(Text::BpmMustBeFinite.get(locale)));
            }
            if bpm <= 0.0 { 100.0 } else { bpm }
        } else {
            0.0
        };
        project.update_metadata(|data| match name {
            "title" => data.title = Some(value.into()),
            "artist" => data.artist = Some(value.into()),
            "rating" => {
                let entry = data.difficulties[difficulty].get_or_insert_with(Default::default);
                entry.rating = Some(value.into());
                entry.rating_explicit = Some(true);
            }
            "bpm" if scoped => {
                data.difficulties[difficulty]
                    .get_or_insert_with(Default::default)
                    .base_bpm = bpm
            }
            "bpm" => data.base_bpm = bpm,
            _ => unreachable!(),
        })?;
        if name == "bpm" {
            self.chart.rebuild_timeline();
        }
        Ok(Text::ProjectAttributesWrittenToProjectArcade
            .get(locale)
            .into())
    }

    fn edit_preference(&mut self, name: &str, value: &str) -> ProjectResult<String> {
        let locale = self.preferences.ui_locale;
        let mut settings = self.preferences.clone();
        let changed_skin = patch_preference(&mut settings, name, value)?;
        settings.save(&self.preferences_path)?;
        self.preferences = settings;
        self.chart.configure(&self.preferences);
        if matches!(name, "background" | "skin-background") {
            self.request_skin_background()?;
        } else if changed_skin {
            self.reload_skin()?;
            if name == "skin" {
                self.reload_background_catalog();
            }
        }
        if matches!(name, "resolution" | "fullscreen") {
            self.configure_window();
        }
        Ok(i18n::settings_saved(locale, name))
    }
}

fn patch_preference(settings: &mut Preferences, name: &str, value: &str) -> ProjectResult<bool> {
    let locale = settings.ui_locale;
    match name {
        "resolution" if parse_resolution(value).is_some() => {
            settings.screen_resolution = value.into()
        }
        "fullscreen" => settings.fullscreen = toggle(value)?,
        "fps" => {
            let fps: i32 = parse(value)?;
            if fps != -1 && !(1..=1000).contains(&fps) {
                return Err(invalid(Text::FpsMustBe1Or11000.get(locale)));
            }
            settings.target_frame_rate = fps;
        }
        "velocity" => settings.velocity = parse::<u32>(value)?.clamp(30, 195),
        "undo" => settings.undo_buffer_size = parse(value)?,
        "sync" => settings.set_legacy_follow_audio(toggle(value)?),
        "force-audio-sync" => settings.set_legacy_strict_audio(toggle(value)?),
        "audio-sync" => {
            let mode = AudioSyncMode::CHOICES
                .iter()
                .find_map(|&(mode, name)| (value == name).then_some(mode))
                .ok_or_else(|| invalid(Text::UseAudioSyncMode.get(locale)))?;
            settings.set_audio_sync_mode(mode);
        }
        "auto-audio-latency" => settings.auto_audio_latency = toggle(value)?,
        "audio-api" => {
            let (name, driver) = value
                .split_once('/')
                .map_or((value, None), |(api, driver)| (api, Some(driver)));
            settings.audio_output.api = optional(name)
                .map(|name| {
                    available_audio_apis()
                        .into_iter()
                        .find(|api| api.eq_ignore_ascii_case(name))
                        .map(str::to_owned)
                        .ok_or_else(|| invalid(Text::AudioApiUnavailable.get(locale)))
                })
                .transpose()?;
            if let Some(driver) = driver
                && (settings.audio_output.api.as_deref() != Some("ASIO")
                    || !audio_api_choices()
                        .iter()
                        .any(|choice| choice.driver.as_deref() == Some(driver)))
            {
                return Err(invalid(Text::AsioDriverUnavailable.get(locale)));
            }
            settings.audio_output.driver = driver.map(str::to_owned);
        }
        "audio-device-buffer" => settings.audio_output.device_frames = audio_frames(value)?,
        "audio-input-buffer" => settings.audio_output.input_frames = audio_frames(value)?,
        "auto" => settings.auto = toggle(value)?,
        "global-offset" => settings.global_audio_offset = parse(value)?,
        "sort" => {
            settings.chart_sort_mode = match value {
                "timing" => 0,
                "type" => 1,
                _ => return Err(invalid(Text::UseSortTimingOrSortType.get(locale))),
            }
        }
        "skin" => {
            let folder = optional(value).map(dunce::canonicalize).transpose()?;
            if let Some(path) = &folder
                && !path.is_dir()
            {
                return Err(invalid(Text::SkinFolderNotFound.get(locale)));
            }
            settings.set_skin_folder(folder);
        }
        "side" => {
            if !["light", "conflict", "colorless", "lephon"]
                .iter()
                .any(|name| value.eq_ignore_ascii_case(name))
            {
                return Err(invalid(
                    Text::UseSideLightConflictColorlessOrLephon.get(locale),
                ));
            }
            settings.selected_side = value.into();
        }
        "note-side" => {
            let side = value.to_ascii_lowercase();
            settings.selected_note_side = match side.as_str() {
                "" | "default" | "follow" => None,
                "light" | "conflict" => Some(side),
                _ => return Err(invalid(Text::UseNoteSideFollowLightOrConflict.get(locale))),
            };
        }
        "note" => settings.selected_note = optional(value).map(str::to_owned),
        "theme" => settings.selected_theme = optional(value).map(str::to_owned),
        "skin-background" => {
            settings.selected_background = optional(value).map(str::to_owned);
            settings.external_background = None;
        }
        "background" => {
            settings.external_background = optional(value).map(resolve_background).transpose()?;
            if let Some(path) = &settings.external_background {
                crate::project::load_image(path)?;
            }
        }
        _ => return Err(invalid(Text::InvalidSettingValue.get(locale))),
    }
    Ok(matches!(
        name,
        "skin" | "side" | "note-side" | "note" | "theme" | "skin-background" | "background"
    ))
}

fn audio_frames(value: &str) -> ProjectResult<u32> {
    if matches!(value, "" | "auto" | "自动") {
        return Ok(0);
    }
    let frames = parse::<u32>(value)?;
    if frames == 0 || AudioOutputSettings::FRAME_RANGE.contains(&frames) {
        Ok(frames)
    } else {
        Err(invalid("音频缓冲须为 0（自动）或 32–16384 帧"))
    }
}

pub(super) fn split(value: &str) -> (&str, &str) {
    value
        .split_once(char::is_whitespace)
        .map_or((value, ""), |(name, tail)| (name, tail.trim()))
}

pub(super) fn invalid(message: &str) -> Box<dyn std::error::Error> {
    io::Error::new(io::ErrorKind::InvalidInput, message.to_owned()).into()
}

pub(super) fn parse<T: FromStr>(value: &str) -> ProjectResult<T> {
    value.parse().map_err(|_| invalid("参数格式无效"))
}

fn toggle(value: &str) -> ProjectResult<bool> {
    match value {
        "on" | "true" => Ok(true),
        "off" | "false" => Ok(false),
        _ => Err(invalid("请填写 on 或 off")),
    }
}

fn optional(value: &str) -> Option<&str> {
    (!value.is_empty() && value != "default").then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skin_commands_keep_background_and_style_preferences_independent() {
        let mut preferences = Preferences {
            external_background: Some("local.png".into()),
            ..Preferences::default()
        };
        for (command, value) in [
            ("side", "colorless"),
            ("note-side", "CONFLICT"),
            ("theme", "Neon"),
            ("note", "Glass"),
            ("skin-background", "\"DefaultConflict\""),
        ] {
            assert!(patch_preference(&mut preferences, command, value).unwrap());
        }
        assert_eq!(
            preferences.selected_background.as_deref(),
            Some("\"DefaultConflict\"")
        );
        assert!(preferences.external_background.is_none());
        assert_eq!(preferences.selected_side, "colorless");
        assert_eq!(preferences.selected_note_side.as_deref(), Some("conflict"));
        assert_eq!(preferences.selected_theme.as_deref(), Some("Neon"));
        assert_eq!(preferences.selected_note.as_deref(), Some("Glass"));

        for locale in arco_presentation::ui::FontLocale::ALL {
            preferences.ui_locale = locale;
            assert_eq!(
                patch_preference(&mut preferences, "note-side", "lephon")
                    .unwrap_err()
                    .to_string(),
                Text::UseNoteSideFollowLightOrConflict.get(locale)
            );
            assert_eq!(preferences.selected_note_side.as_deref(), Some("conflict"));
        }
        preferences.external_background = Some("local.png".into());
        assert!(patch_preference(&mut preferences, "skin", "default").unwrap());
        assert!(preferences.skin_folder.is_none());
        assert!(preferences.selected_background.is_none());
        assert!(preferences.external_background.is_none());
        assert!(preferences.selected_note.is_none());
        assert!(preferences.selected_theme.is_none());
        assert_eq!(preferences.selected_side, "colorless");
        assert_eq!(preferences.selected_note_side.as_deref(), Some("conflict"));
        for alias in ["", "follow", "default"] {
            patch_preference(&mut preferences, "note-side", "light").unwrap();
            assert!(patch_preference(&mut preferences, "note-side", alias).unwrap());
            assert!(preferences.selected_note_side.is_none());
        }
    }

    #[test]
    fn audio_sync_commands_preserve_legacy_overrides() {
        use AudioSyncMode::{Clock, FollowAudio, StrictAudio};

        let mut preferences = Preferences::default();
        for (command, value, expected) in [
            ("sync", "on", FollowAudio),
            ("force-audio-sync", "on", StrictAudio),
            ("force-audio-sync", "off", FollowAudio),
            ("audio-sync", "strict", StrictAudio),
            ("sync", "off", StrictAudio),
            ("force-audio-sync", "off", Clock),
            ("audio-sync", "follow", FollowAudio),
            ("audio-sync", "clock", Clock),
        ] {
            patch_preference(&mut preferences, command, value).unwrap();
            assert_eq!(preferences.audio_sync_mode, expected);
        }
    }
}
