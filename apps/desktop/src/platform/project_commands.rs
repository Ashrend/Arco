use std::{io, path::PathBuf, str::FromStr};

use crate::project::{
    AudioOutputSettings, Preferences, ProjectResult, SnapshotKind, audio_api_choices,
    available_audio_apis, parse_resolution, resolve_background,
};

use super::{ViewportWindow, system::open_path};

impl ViewportWindow {
    pub(super) fn execute_project_command(&mut self, input: &str) -> ProjectResult<String> {
        let (name, value) = split(input.trim());
        let value = value.trim_matches('"');
        match name {
            "open" => {
                if self.chart.has_unsaved_file() {
                    return Err(invalid("请先保存当前谱面"));
                }
                if value.is_empty() {
                    return Err(invalid("请输入工程目录或 AFF 路径"));
                }
                let chart = super::ChartView::open(
                    Some(PathBuf::from(value)),
                    self.preferences.arcade_compat_mode,
                )?;
                self.install_chart(chart);
                Ok("已打开".into())
            }
            "folder" => {
                let document = self
                    .chart
                    .document
                    .as_ref()
                    .ok_or_else(|| invalid("请先打开谱面"))?;
                let root = document
                    .project
                    .as_ref()
                    .map(|project| project.root())
                    .or_else(|| document.path().parent())
                    .ok_or_else(|| invalid("目录不存在"))?;
                open_path(root)?;
                Ok("已打开目录".into())
            }
            "info" => self
                .chart
                .resource_status()
                .ok_or_else(|| invalid("请先打开工程目录")),
            "faults" => {
                let (path, count) = self.check_project_faults()?;
                if value == "open" {
                    open_path(&path)?;
                }
                Ok(format!("检查完成 · {count} 个问题 · {}", path.display()))
            }
            "title" | "artist" | "rating" | "bpm" | "offset" => self.edit_project(name, value),
            "recover" => {
                let (kind, index) = split(value);
                let kind = match kind {
                    "autosave" => SnapshotKind::Autosave,
                    "backup" => SnapshotKind::Backup,
                    _ => return Err(invalid("recover autosave 或 recover backup")),
                };
                let (index, force) = index
                    .strip_suffix('!')
                    .map_or((index, false), |index| (index.trim(), true));
                if self.chart.has_unsaved_file() && !force {
                    return Err(invalid("请先保存当前编辑，或在命令末尾加 !"));
                }
                self.obs.cancel(&mut self.chart, std::time::Instant::now());
                self.chart
                    .restore(kind, if index.is_empty() { 0 } else { parse(index)? })
            }
            "skin-reload" => {
                self.reload_skin()?;
                Ok("皮肤已重载".into())
            }
            "scripts-reload" => {
                let count = self.reload_scripts()?;
                Ok(format!("已重载 {count} 个 Lua 脚本工具"))
            }
            "lua" | "lua-preview" => {
                let mode = if name == "lua-preview" {
                    arco_script::ExecutionMode::Preview
                } else {
                    arco_script::ExecutionMode::Commit
                };
                let (target, tail) = split(value);
                if target.is_empty() {
                    return Err(invalid("用法: lua <工具ID或名称> [参数=值 ...]"));
                }
                let tool = self
                    .scripts
                    .tools()
                    .into_iter()
                    .find(|t| t.id.as_str() == target || t.name == target)
                    .ok_or_else(|| invalid("未找到指定的 Lua 脚本工具"))?;
                let mut args = arco_editor::CommandArgs::new();
                for token in tail.split_whitespace() {
                    if let Some((k, v)) = token.split_once('=') {
                        args.insert(k.to_owned(), arco_editor::ParamValue::String(v.to_owned()));
                    }
                }
                self.run_lua_tool(&tool.id, &args, mode)?;
                self.chart.refresh_timeline();
                Ok(format!("已执行脚本 · {}", tool.name))
            }
            "agent-mode" => {
                if value.is_empty() {
                    return Ok(format!(
                        "当前 AI 权限 · {} ({})（可选: readonly / propose / full）",
                        self.agent_mode.label_zh(),
                        self.agent_mode.as_str()
                    ));
                }
                let next: arco_protocol::AgentPermissionMode =
                    value.parse().map_err(|err: String| invalid(&err))?;
                self.agent_mode = next;
                self.preferences.agent_permission_mode = next.as_str().into();
                self.preferences.save(&self.preferences_path)?;
                Ok(format!(
                    "AI 权限已切换为 · {} ({})",
                    next.label_zh(),
                    next.as_str()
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
                    return Err(invalid("MCP 端口范围应为 1024–65535"));
                }
                self.preferences.mcp_port = port;
                self.preferences.save(&self.preferences_path)?;
                if self.mcp_bridge.is_some() {
                    self.stop_mcp_bridge();
                    self.start_mcp_bridge(Some(port))
                } else {
                    Ok(format!("MCP 端口已设为 {port}"))
                }
            }
            "mcp-stop" => Ok(self.stop_mcp_bridge()),
            "mcp-status" => {
                let status = match &self.mcp_bridge {
                    Some(bridge) => format!("运行中 · {}", bridge.endpoint()),
                    None => "未运行（输入 mcp-start 启动）".into(),
                };
                Ok(format!(
                    "MCP {status} · AI 权限 {}",
                    self.agent_mode.label_zh()
                ))
            }
            "proposal-accept" => self.accept_active_proposal(),
            "proposal-reject" => {
                if self.reject_active_proposal() {
                    Ok("已拒绝并清除待审提案".into())
                } else {
                    Ok("当前没有待审提案".into())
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
            | "arcade-compat"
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
            | "note"
            | "theme"
            | "background"
            | "skin-background" => self.edit_preference(name, value),
            _ => Err(invalid("工程命令见 README 的 PROJECT 操作表")),
        }
    }

    pub(super) fn check_project_faults(&self) -> ProjectResult<(PathBuf, usize)> {
        let project = self
            .chart
            .document
            .as_ref()
            .and_then(|document| document.project.as_ref())
            .ok_or_else(|| invalid("请先打开工程目录"))?;
        project.write_fault_report(self.chart.editor.chart())
    }

    fn edit_project(&mut self, name: &str, value: &str) -> ProjectResult<String> {
        if name == "offset" {
            self.chart.editor.set_audio_offset(parse(value)?)?;
            self.chart.refresh_timeline();
            self.chart.seek(self.chart.time().0);
            return Ok("AFF AudioOffset 已更新".into());
        }
        let project = self
            .chart
            .document
            .as_mut()
            .and_then(|document| document.project.as_mut())
            .ok_or_else(|| invalid("请先打开工程目录"))?;
        let difficulty = project.difficulty.index();
        let scoped = project.media.difficulty_audio;
        let bpm = if name == "bpm" {
            let bpm: f32 = parse(value)?;
            if !bpm.is_finite() {
                return Err(invalid("BPM 必须是有限数"));
            }
            if bpm <= 0.0 { 100.0 } else { bpm }
        } else {
            0.0
        };
        project.update_metadata(|data| match name {
            "title" => data.title = Some(value.into()),
            "artist" => data.artist = Some(value.into()),
            "rating" => {
                data.difficulties[difficulty]
                    .get_or_insert_with(Default::default)
                    .rating = Some(value.into())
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
        Ok("工程属性已写入 Project.arcade".into())
    }

    fn edit_preference(&mut self, name: &str, value: &str) -> ProjectResult<String> {
        let mut settings = self.preferences.clone();
        let changed_skin = patch_preference(&mut settings, name, value)?;
        settings.save(&self.preferences_path)?;
        self.preferences = settings;
        self.chart.configure(&self.preferences);
        if matches!(name, "background" | "skin-background") {
            self.request_skin_background()?;
        } else if changed_skin {
            self.reload_skin()?;
        }
        if matches!(name, "resolution" | "fullscreen") {
            self.configure_window();
        }
        Ok(format!("设置已保存 · {name}"))
    }
}

fn patch_preference(settings: &mut Preferences, name: &str, value: &str) -> ProjectResult<bool> {
    match name {
        "resolution" if parse_resolution(value).is_some() => {
            settings.screen_resolution = value.into()
        }
        "fullscreen" => settings.fullscreen = toggle(value)?,
        "fps" => {
            let fps: i32 = parse(value)?;
            if fps != -1 && !(1..=1000).contains(&fps) {
                return Err(invalid("FPS 须为 -1 或 1–1000"));
            }
            settings.target_frame_rate = fps;
        }
        "velocity" => settings.velocity = parse::<u32>(value)?.clamp(30, 195),
        "undo" => settings.undo_buffer_size = parse(value)?,
        "arcade-compat" => settings.arcade_compat_mode = toggle(value)?,
        "sync" => settings.playback_sync = toggle(value)?,
        "force-audio-sync" => settings.force_audio_sync = toggle(value)?,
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
                        .ok_or_else(|| invalid("该音频 API 当前不可用"))
                })
                .transpose()?;
            if let Some(driver) = driver
                && (settings.audio_output.api.as_deref() != Some("ASIO")
                    || !audio_api_choices()
                        .iter()
                        .any(|choice| choice.driver.as_deref() == Some(driver)))
            {
                return Err(invalid("该 ASIO 驱动当前不可用"));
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
                _ => return Err(invalid("sort timing 或 sort type")),
            }
        }
        "skin" => {
            settings.skin_folder = optional(value).map(dunce::canonicalize).transpose()?;
            if let Some(path) = &settings.skin_folder
                && !path.is_dir()
            {
                return Err(invalid("皮肤文件夹不存在"));
            }
        }
        "side" => {
            if !["light", "conflict", "colorless", "lephon"]
                .iter()
                .any(|name| value.eq_ignore_ascii_case(name))
            {
                return Err(invalid("side light、conflict、colorless 或 lephon"));
            }
            settings.selected_side = value.into();
        }
        "note" => settings.selected_note = optional(value).map(str::to_owned),
        "theme" => settings.selected_theme = optional(value).map(str::to_owned),
        "skin-background" => {
            settings.selected_background = optional(value).map(str::to_owned);
            settings.external_background = None;
            settings.selected_side.clear();
            settings.selected_theme = None;
        }
        "background" => {
            settings.external_background = optional(value).map(resolve_background).transpose()?;
            if let Some(path) = &settings.external_background {
                crate::project::load_image(path)?;
            }
        }
        _ => return Err(invalid("设置的值无效")),
    }
    Ok(matches!(
        name,
        "skin" | "side" | "note" | "theme" | "skin-background" | "background"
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
