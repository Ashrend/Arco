mod chart_view;
mod edit_panel;
mod icon;
mod input;
mod mcp_bridge;
mod obs_session;
mod project_commands;
mod radial_menu;
mod system;
mod touch;
mod ui;

pub use mcp_bridge::run_headless_mcp;

use std::{
    error::Error,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use arcade_editor::{
    CommandArgs, CommandId, CommandInvocation, CommandRegistry, EditOrigin, MenuCondition,
    MenuNode, Pointer, RadialMenuModel,
};
use arcade_playback::Step;
use arcade_presentation::{
    playfield::{CameraMode, Playfield, Preview, SpectrumLayer, Viewport},
    ui::Panel,
};
use arcade_protocol::{
    AgentPermissionMode, McpRouter, McpVersion, PreviewRenderer, ProtocolContext,
};
use arcade_script::{ExecutionMode, ScriptHost};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{Ime, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    keyboard::{ModifiersState, PhysicalKey},
    window::{Fullscreen, Window, WindowId},
};

use crate::graphics::{DrawStatus, Graphics, ImageJob, PreparedSkin};
use crate::project::{Preferences, SkinAssets, config_directory};
use chart_view::ChartView;
use mcp_bridge::{LiveMcpBridge, McpUserEvent};
use obs_session::ObsSession;
use ui::UiState;

pub fn run() -> Result<(), Box<dyn Error>> {
    let mut path = None;
    let mut mcp_port = None;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        let s = arg.to_string_lossy();
        if s == "--mcp-port" {
            if let Some(val) = args.next()
                && let Ok(port) = val.to_string_lossy().parse::<u16>()
            {
                mcp_port = Some(port);
            }
        } else if let Some(rest) = s.strip_prefix("--mcp-port=") {
            if let Ok(port) = rest.parse::<u16>() {
                mcp_port = Some(port);
            }
        } else if !s.starts_with("--") && path.is_none() {
            path = Some(PathBuf::from(arg));
        }
    }
    let event_loop = EventLoop::<McpUserEvent>::with_user_event().build()?;
    let event_proxy = event_loop.create_proxy();
    let mut app = App {
        path,
        mcp_port,
        event_proxy,
        viewport: None,
        error: None,
    };
    event_loop.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}

struct App {
    path: Option<PathBuf>,
    mcp_port: Option<u16>,
    event_proxy: EventLoopProxy<McpUserEvent>,
    viewport: Option<ViewportWindow>,
    error: Option<Box<dyn Error>>,
}

#[derive(Clone, Copy)]
enum SkinRequest {
    Current,
    Superseded,
    Cancelled,
}

struct ViewportWindow {
    window: Arc<Window>,
    graphics: Graphics,
    combo_color: [u8; 4],
    messages: std::collections::VecDeque<ui::Message>,
    playfield: Playfield,
    skin_load: Option<(ImageJob<PreparedSkin>, SkinRequest)>,
    pointer: Option<[f64; 2]>,
    contact: Option<touch::Contact>,
    chart: ChartView,
    commands: CommandRegistry,
    radial_menu: RadialMenuModel,
    scripts: ScriptHost,
    global_menu_tools: Vec<arcade_script::ScriptToolInfo>,
    agent_mode: AgentPermissionMode,
    event_proxy: Option<EventLoopProxy<McpUserEvent>>,
    mcp_bridge: Option<LiveMcpBridge>,
    modifiers: ModifiersState,
    show_wall: bool,
    confirm_close: bool,
    ui: UiState,
    notice: Option<String>,
    notice_until: Option<Instant>,
    next_maintenance: Instant,
    next_play_frame: Option<Instant>,
    preferences: Preferences,
    preferences_path: PathBuf,
    obs: ObsSession,
    next_obs: Instant,
    close_after_obs: bool,
}

impl App {
    fn exit_with_error(&mut self, event_loop: &ActiveEventLoop, error: Box<dyn Error>) {
        self.error = Some(error);
        event_loop.exit();
    }
}

impl ApplicationHandler<McpUserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.viewport.is_some() {
            return;
        }
        match ViewportWindow::open(
            event_loop,
            self.path.take(),
            self.event_proxy.clone(),
            self.mcp_port.take(),
        ) {
            Ok(viewport) => self.viewport = Some(viewport),
            Err(error) => self.exit_with_error(event_loop, error),
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: McpUserEvent) {
        let Some(viewport) = self.viewport.as_mut() else {
            let _ = event.reply.send(None);
            return;
        };
        let response = viewport.handle_mcp_request(&event.request_json, event.version);
        let _ = event.reply.send(response);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(viewport) = self.viewport.as_mut().filter(|view| view.window.id() == id) else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => {
                viewport.close(event_loop);
            }
            WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. }
            | WindowEvent::ThemeChanged(_) => viewport.window.request_redraw(),
            WindowEvent::DroppedFile(path) => {
                if viewport.ui_switching_document() || !viewport.messages.is_empty() {
                    return;
                }
                if viewport.chart.has_unsaved_file() {
                    viewport.announce("请保存当前谱面后再打开其他文件".into());
                    return;
                }
                match ChartView::open(Some(path)) {
                    Ok(chart) => viewport.queue_ui_chart(chart),
                    Err(error) => {
                        viewport.show_load_error(error.as_ref());
                        return;
                    }
                }
                viewport.notice = None;
                viewport.update_status();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y),
                    MouseScrollDelta::PixelDelta(point) => point.y / 40.0,
                };
                let notches = steps.round().clamp(-40.0, 40.0) as i32;
                if viewport.ui_wheel(notches) {
                    return;
                }
                for _ in 0..notches.unsigned_abs() {
                    viewport
                        .chart
                        .seek_grid(Step::Subdivision(viewport.chart.grid_density), notches > 0);
                }
                viewport.update_pointer_draft();
                viewport.update_status();
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                viewport.modifiers = modifiers.state();
                viewport.update_held_input(Instant::now());
                if !viewport.selection_modifiers().range {
                    viewport.chart.editor.end_range_selection();
                }
            }
            WindowEvent::Touch(touch) => {
                viewport.touch_input(touch);
                if viewport.take_ui_exit() {
                    viewport.close(event_loop);
                }
            }
            WindowEvent::MouseInput { .. }
            | WindowEvent::CursorMoved { .. }
            | WindowEvent::CursorLeft { .. }
                if viewport.contact.is_some() => {}
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Right,
                ..
            } => {
                viewport.ui_right(state.is_pressed());
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                if !state.is_pressed() {
                    viewport.ui_pointer_released();
                }
                if !viewport.ui_left(state.is_pressed()) && state.is_pressed() {
                    viewport.click();
                }
                viewport.update_status();
                if viewport.take_ui_exit() {
                    viewport.close(event_loop);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                viewport.pointer = Some([position.x, position.y]);
                viewport.ui_motion();
                viewport.update_pointer_draft();
                viewport.window.request_redraw();
            }
            WindowEvent::CursorLeft { .. } => {
                viewport.pointer = None;
                viewport.update_pointer_draft();
                viewport.window.request_redraw();
            }
            WindowEvent::Focused(false) => {
                viewport.cancel_touch();
                viewport.clear_key_state();
                viewport.update_held_input(Instant::now());
                viewport.chart.editor.end_range_selection();
                viewport.update_pointer_draft();
                viewport.window.request_redraw();
            }
            WindowEvent::Occluded(true) if viewport.contact.is_some() => viewport.cancel_touch(),
            WindowEvent::Occluded(false) => viewport.window.request_redraw(),
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(key) = event.physical_key {
                    viewport.key_state(key, event.state.is_pressed());
                    if event.state.is_pressed() {
                        viewport.key(key, event.repeat, event.text.as_deref());
                    } else if !viewport.selection_modifiers().range {
                        viewport.chart.editor.end_range_selection();
                    }
                    viewport.update_held_input(Instant::now());
                }
            }
            WindowEvent::Ime(Ime::Commit(text)) => viewport.ui_ime(&text),
            WindowEvent::Ime(Ime::Preedit(text, cursor)) => viewport.ui_preedit(text, cursor),
            WindowEvent::RedrawRequested => {
                if let Err(error) = viewport.draw() {
                    self.exit_with_error(event_loop, error);
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(viewport) = self.viewport.as_mut() else {
            return;
        };
        let now = Instant::now();
        if viewport.chart.poll_analysis() {
            viewport.window.request_redraw();
        }
        viewport.collect_import_warnings();
        viewport.update_held_input(now);
        viewport.update_touch_hold(now);
        viewport.update_menu_hover(now);
        if viewport.notice_until.is_some_and(|end| end <= now) {
            viewport.notice = None;
            viewport.notice_until = None;
            viewport.window.request_redraw();
        }
        if viewport.obs.needs_poll() && viewport.next_obs <= now {
            viewport.next_obs = now + Duration::from_millis(40);
            let was_playing = viewport.chart.is_playing();
            if let Some(notice) = viewport.obs.tick(now, &mut viewport.chart) {
                viewport.announce(notice);
            }
            if was_playing != viewport.chart.is_playing() {
                viewport.window.request_redraw();
            }
        }
        if viewport.close_after_obs && !viewport.obs.is_recording() {
            viewport.close_after_obs = false;
            viewport.close(event_loop);
        }
        if viewport.next_play_frame.is_some_and(|next| next <= now) {
            viewport.next_play_frame = None;
            viewport.window.request_redraw();
        }
        let maintaining = viewport.chart.has_maintenance();
        if maintaining && now >= viewport.next_maintenance {
            viewport.next_maintenance = now + Duration::from_millis(500);
            if let Some(notice) = viewport.chart.maintain(
                now,
                viewport.ui_blocks_input() || viewport.obs.is_recording(),
            ) {
                if notice == "已重载磁盘谱面" {
                    viewport.playfield.reset_judgment_animation();
                    let _ = viewport.reload_skin();
                }
                viewport.announce(notice);
            }
        }
        let deadline = viewport
            .next_play_frame
            .into_iter()
            .chain(maintaining.then_some(viewport.next_maintenance))
            .chain(
                viewport
                    .chart
                    .analyzing_audio()
                    .then_some(now + Duration::from_millis(25)),
            )
            .chain(viewport.obs.needs_poll().then_some(viewport.next_obs))
            .chain(viewport.notice_until)
            .chain(viewport.menu_deadline())
            .chain(viewport.touch_deadline())
            .chain(viewport.scroll_deadline())
            .min();
        event_loop.set_control_flow(deadline.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

impl ViewportWindow {
    fn open(
        event_loop: &ActiveEventLoop,
        path: Option<PathBuf>,
        event_proxy: EventLoopProxy<McpUserEvent>,
        mcp_port: Option<u16>,
    ) -> Result<Self, Box<dyn Error>> {
        Self::open_with_mcp(
            event_loop,
            path,
            config_directory(),
            Some(event_proxy),
            mcp_port,
        )
    }

    #[allow(dead_code)]
    fn open_in(
        event_loop: &ActiveEventLoop,
        path: Option<PathBuf>,
        configuration: PathBuf,
    ) -> Result<Self, Box<dyn Error>> {
        Self::open_with_mcp(event_loop, path, configuration, None, None)
    }

    fn open_with_mcp(
        event_loop: &ActiveEventLoop,
        path: Option<PathBuf>,
        configuration: PathBuf,
        event_proxy: Option<EventLoopProxy<McpUserEvent>>,
        mcp_port: Option<u16>,
    ) -> Result<Self, Box<dyn Error>> {
        let preferences_path = configuration.join("Preferences.json");
        let preferences = Preferences::load(&preferences_path).unwrap_or_else(|error| {
            eprintln!("偏好读取失败 · {error}");
            Preferences::default()
        });
        let [width, height] = preferences.resolution();
        let mut messages = ui::Message::startup(&preferences);
        let mut chart = match ChartView::open(path) {
            Ok(chart) => chart,
            Err(error) => {
                messages.push_back(ui::Message::load_error(error.as_ref()));
                ChartView::open(None)?
            }
        };
        chart.configure(&preferences);
        let window = Arc::new(
            event_loop.create_window(
                icon::window_attributes()?
                    .with_title(chart.title())
                    .with_inner_size(LogicalSize::new(width, height))
                    .with_fullscreen(
                        preferences
                            .fullscreen
                            .then_some(Fullscreen::Borderless(None)),
                    )
                    .with_visible(false),
            )?,
        );
        let graphics = pollster::block_on(Graphics::new(Arc::clone(&window)))?;

        let mut viewport = Self {
            window,
            messages,
            graphics,
            combo_color: [120, 60, 120, 191],
            playfield: Playfield::default(),
            skin_load: None,
            pointer: None,
            contact: None,
            chart,
            commands: CommandRegistry::with_builtins(),
            radial_menu: RadialMenuModel::arcade_plus_default(),
            scripts: ScriptHost::new()?,
            global_menu_tools: Vec::new(),
            agent_mode: preferences.agent_permission(),
            event_proxy,
            mcp_bridge: None,
            modifiers: ModifiersState::empty(),
            show_wall: false,
            confirm_close: false,
            ui: UiState::default(),
            notice: None,
            notice_until: None,
            next_maintenance: Instant::now(),
            next_play_frame: None,
            preferences,
            preferences_path,
            obs: ObsSession::new(configuration.join("OBS.json")),
            next_obs: Instant::now(),
            close_after_obs: false,
        };
        viewport.reload_skin()?;
        let _ = viewport.reload_scripts();
        viewport.load_radial_menu();
        viewport.sync_agent_menu();
        let startup_mcp_port = mcp_port.or_else(|| {
            viewport
                .preferences
                .mcp_auto_start
                .then_some(viewport.preferences.mcp_port)
        });
        if let (Some(port), Some(proxy)) = (startup_mcp_port, viewport.event_proxy.clone()) {
            match LiveMcpBridge::start(port, proxy) {
                Ok(bridge) => {
                    let msg = format!("实时 MCP 服务已启动 · {}", bridge.endpoint());
                    viewport.write_runtime_log(&msg);
                    viewport.mcp_bridge = Some(bridge);
                }
                Err(err) => viewport.write_runtime_log(&err),
            }
        }
        viewport.playfield.grid_x =
            arcade_presentation::playfield::parse_grid(&viewport.preferences.grid_x);
        viewport.playfield.grid_y =
            arcade_presentation::playfield::parse_grid(&viewport.preferences.grid_y);
        viewport.collect_import_warnings();
        viewport.start_window_motion();
        viewport.window.set_visible(true);
        viewport.draw()?;
        viewport.window.request_redraw();
        viewport.write_runtime_log("Arcade-Go 已启动");
        Ok(viewport)
    }

    fn update_status(&self) {
        self.window.set_title(&self.chart.title());
        self.window.request_redraw();
    }

    fn announce(&mut self, notice: String) {
        self.write_runtime_log(&notice);
        self.notice = Some(notice);
        self.notice_until = Some(Instant::now() + Duration::from_secs(4));
        self.update_status();
    }

    fn runtime_log_path(&self) -> PathBuf {
        self.preferences_path.with_file_name("Arcade-Go.log")
    }

    fn write_runtime_log(&self, message: &str) {
        use std::io::Write;

        let path = self.runtime_log_path();
        let result = (|| -> std::io::Result<()> {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)?;
            writeln!(file, "{message}")
        })();
        if let Err(error) = result {
            eprintln!("无法写入运行日志。{error}");
        }
    }

    fn configure_window(&self) {
        self.window.set_fullscreen(
            self.preferences
                .fullscreen
                .then_some(Fullscreen::Borderless(None)),
        );
        if !self.preferences.fullscreen {
            let [width, height] = self.preferences.resolution();
            let _ = self
                .window
                .request_inner_size(LogicalSize::new(width, height));
        }
    }

    fn install_chart(&mut self, mut chart: ChartView) {
        self.obs.cancel(&mut self.chart, Instant::now());
        chart.inherit_controls(&self.chart);
        self.chart = chart;
        self.collect_import_warnings();
        self.playfield.reset_judgment_animation();
        self.chart.configure(&self.preferences);
        self.reset_ui_session();
        self.confirm_close = false;
        if let Err(error) = self.reload_skin() {
            self.announce(format!("皮肤读取失败 · {error}"));
        }
        let _ = self.reload_scripts();
    }

    fn close(&mut self, event_loop: &ActiveEventLoop) {
        if self.obs.is_recording() {
            self.obs.cancel(&mut self.chart, Instant::now());
            self.close_after_obs = true;
            self.announce("等待 OBS 停止录制".into());
        } else if self.confirm_close {
            event_loop.exit();
        } else if self.chart.is_project() {
            match self.chart.save() {
                Ok(()) => event_loop.exit(),
                Err(error) => {
                    self.confirm_close = true;
                    self.announce(format!("工程保存失败 · {error}"));
                    self.show_ui_panel(Panel::Exit);
                }
            }
        } else if self.chart.has_unsaved_file() {
            self.confirm_close = true;
            self.show_ui_panel(Panel::Exit);
        } else {
            event_loop.exit();
        }
    }

    fn reload_skin(&mut self) -> std::io::Result<()> {
        if let Some((_, request)) = &mut self.skin_load {
            *request = SkinRequest::Cancelled;
        }
        let assets = SkinAssets::load(&self.preferences);
        let cover = self.project_cover().map(Path::to_path_buf);
        let aspect = self
            .graphics
            .set_skin(&assets, cover.as_deref().or(Some(&assets.cover)))?;
        self.apply_skin(assets, aspect);
        Ok(())
    }

    fn project_cover(&self) -> Option<&Path> {
        self.chart
            .document
            .as_ref()
            .and_then(|doc| doc.project.as_ref())
            .and_then(|project| project.media.cover.as_deref())
    }

    fn request_skin_background(&mut self) -> std::io::Result<()> {
        if let Some((_, request)) = &mut self.skin_load {
            *request = SkinRequest::Superseded;
        } else {
            let job = self.graphics.prepare_skin(
                &self.window,
                self.preferences.clone(),
                self.project_cover().map(Path::to_path_buf),
            )?;
            self.skin_load = Some((job, SkinRequest::Current));
        }
        Ok(())
    }

    fn poll_skin_background(&mut self) {
        let Some((job, request)) = &self.skin_load else {
            return;
        };
        let Some(result) = job.poll() else {
            return;
        };
        let request = *request;
        self.skin_load = None;
        let result = match request {
            SkinRequest::Current => result.map(|skin| {
                let (assets, aspect) = self.graphics.install_skin(skin);
                self.apply_skin(assets, aspect);
            }),
            SkinRequest::Superseded => self.request_skin_background(),
            SkinRequest::Cancelled => Ok(()),
        };
        if let Err(error) = result {
            self.announce(format!("皮肤读取失败 · {error}"));
        }
    }

    fn apply_skin(&mut self, assets: SkinAssets, aspect: Option<f32>) {
        self.combo_color = assets.combo_color;
        self.playfield.side = assets.side;
        self.playfield.track.background_aspect = aspect;
        self.playfield.note_skin = assets.notes;
        self.chart.set_sounds(assets.sounds);
    }

    fn reload_scripts(&mut self) -> Result<usize, Box<dyn Error>> {
        let mut host = ScriptHost::new()?;
        let mut global_tools = Vec::new();
        let mut dirs = Vec::new();
        if let Some(config_dir) = self.preferences_path.parent() {
            dirs.push((config_dir.join("ExternalTools"), true));
        }
        if let Some(project_root) = self
            .chart
            .document
            .as_ref()
            .and_then(|doc| doc.project.as_ref())
            .map(|project| project.root().to_path_buf())
        {
            let directory = project_root.join("ExternalTools");
            if !dirs.iter().any(|(path, _)| *path == directory) {
                dirs.push((directory, false));
            }
        }
        for (dir, global) in dirs {
            let report = host.load_directory(&dir);
            if global {
                global_tools = report.loaded;
            }
            for (path, err) in report.errors {
                self.write_runtime_log(&format!("脚本加载失败 {} · {err}", path.display()));
            }
        }
        let count = host.tools().len();
        host.sync_to_menu(&mut self.radial_menu);
        self.global_menu_tools = global_tools;
        self.close_marking_menu();
        self.scripts = host;
        Ok(count)
    }

    fn run_lua_tool(
        &mut self,
        id: &CommandId,
        args: &CommandArgs,
        mode: ExecutionMode,
    ) -> Result<(), Box<dyn Error>> {
        let current_time = self.chart.time();
        let grid_density = self.chart.grid_density;
        let base_bpm = self.chart.base_bpm();
        let velocity = self.preferences.velocity;
        let is_playing = self.chart.is_playing();
        let outcome = self.scripts.run_tool(
            id,
            &mut self.chart.editor,
            args,
            current_time,
            grid_density,
            base_bpm,
            velocity,
            is_playing,
            mode,
        )?;
        self.apply_script_outcome(outcome);
        Ok(())
    }

    fn finish_script_prompt(&mut self, completed: arcade_editor::CompletedPrompt) {
        let current_time = self.chart.time();
        let grid_density = self.chart.grid_density;
        let base_bpm = self.chart.base_bpm();
        let velocity = self.preferences.velocity;
        let is_playing = self.chart.is_playing();
        match self.scripts.complete_prompt(
            &completed,
            &mut self.chart.editor,
            current_time,
            grid_density,
            base_bpm,
            velocity,
            is_playing,
            ExecutionMode::Commit,
        ) {
            Ok(outcome) => {
                self.chart.refresh_timeline();
                self.apply_script_outcome(outcome);
            }
            Err(error) => self.announce(error.to_string()),
        }
    }

    fn apply_script_outcome(&mut self, outcome: arcade_script::ScriptExecutionOutcome) {
        for line in outcome.logs {
            self.write_runtime_log(&format!("[Lua] {line}"));
        }
        if let Some(toast) = outcome.toasts.last() {
            self.announce(toast.text.clone());
        } else if outcome.prompt_started {
            if let Some(step) = self
                .chart
                .editor
                .active_prompt()
                .and_then(|p| p.current_step())
            {
                self.announce(format!("交互采点 · {}", step.label));
            }
        } else if let Some(proposal) = outcome.proposal {
            self.chart.sync_staging_timeline();
            self.sync_agent_menu();
            self.announce(format!(
                "脚本预览已就绪 · {}（右键可接受或拒绝）",
                proposal.label
            ));
        }
    }

    pub(super) fn sync_agent_menu(&mut self) {
        self.close_marking_menu();
        self.radial_menu
            .clear_slot(RadialMenuModel::SLOT_ROOT_AGENT);
        if self.chart.editor.staging().is_some() {
            self.radial_menu.register_slot_item(
                RadialMenuModel::SLOT_ROOT_AGENT,
                MenuNode::command(
                    "接受提案",
                    CommandInvocation::new("agent.proposal.accept")
                        .with_origin(EditOrigin::MarkingMenu),
                    MenuCondition::Always,
                ),
            );
            self.radial_menu.register_slot_item(
                RadialMenuModel::SLOT_ROOT_AGENT,
                MenuNode::command(
                    "拒绝提案",
                    CommandInvocation::new("agent.proposal.reject")
                        .with_origin(EditOrigin::MarkingMenu),
                    MenuCondition::Always,
                ),
            );
        }
    }

    pub(super) fn accept_active_proposal(&mut self) -> Result<String, Box<dyn Error>> {
        let change = self.chart.editor.accept_proposal()?;
        self.chart.refresh_timeline();
        self.sync_agent_menu();
        self.update_status();
        Ok(format!(
            "已应用提案 · 新增 {} / 修改 {} / 删除 {}",
            change.created_events.len(),
            change.updated_events.len(),
            change.deleted_events.len()
        ))
    }

    pub(super) fn reject_active_proposal(&mut self) -> bool {
        let rejected = self.chart.editor.reject_proposal();
        self.chart.sync_staging_timeline();
        self.sync_agent_menu();
        if rejected {
            self.update_status();
        }
        rejected
    }

    pub(super) fn start_mcp_bridge(&mut self, port: Option<u16>) -> Result<String, Box<dyn Error>> {
        if let Some(existing) = &self.mcp_bridge {
            return Ok(format!(
                "MCP 服务运行中 · {} · 权限 {}",
                existing.endpoint(),
                self.agent_mode.label_zh()
            ));
        }
        let port = port.unwrap_or(self.preferences.mcp_port);
        let proxy = self
            .event_proxy
            .clone()
            .ok_or("当前无事件循环代理，无法启动实时 MCP 服务")?;
        let bridge = LiveMcpBridge::start(port, proxy)?;
        let endpoint = bridge.endpoint();
        self.mcp_bridge = Some(bridge);
        Ok(format!(
            "MCP 服务已启动 · {endpoint} · 权限 {}",
            self.agent_mode.label_zh()
        ))
    }

    pub(super) fn stop_mcp_bridge(&mut self) -> String {
        if let Some(mut bridge) = self.mcp_bridge.take() {
            let port = bridge.port();
            bridge.stop();
            format!("已停止 MCP 服务（端口 {port}）")
        } else {
            "MCP 服务未运行".into()
        }
    }

    fn handle_mcp_request(&mut self, raw: &str, mut version: McpVersion) -> Option<String> {
        if self.chart.poll_analysis() {
            self.window.request_redraw();
        }
        let audio = self.chart.audio_provider().map(|mut provider| {
            provider.spectrum_style = self.preferences.spectrum.style();
            provider
        });
        let audio_loading = self.chart.analyzing_audio();
        let mut current_time = self.chart.time();
        let start_time = current_time;
        let mut camera_mode = self.playfield.camera_mode;
        let start_camera = camera_mode;
        let grid_density = self.chart.grid_density;
        let base_bpm = self.chart.base_bpm();
        let speed_setting = self.preferences.velocity;
        let doc_label = self
            .chart
            .document
            .as_ref()
            .and_then(|d| d.path().file_name())
            .and_then(|n| n.to_str())
            .map(ToOwned::to_owned);

        let (response, dirty, notice) = {
            let mut gpu_renderer = DesktopGpuPreviewRenderer {
                graphics: &mut self.graphics,
                playfield: &mut self.playfield,
                grid_density,
            };
            let (editor, timeline) = self.chart.editor_and_timeline_mut();
            let mut ctx = ProtocolContext {
                editor,
                timeline,
                commands: &self.commands,
                scripts: &mut self.scripts,
                permission: &mut self.agent_mode,
                current_time: &mut current_time,
                camera_mode: &mut camera_mode,
                grid_density,
                base_bpm,
                speed_setting,
                renderer: Some(&mut gpu_renderer),
                audio: audio
                    .as_ref()
                    .map(|provider| provider as &dyn arcade_protocol::AudioProvider),
                audio_loading,
                version: &mut version,
                document_label: doc_label.as_deref(),
                dirty: false,
                notice: None,
            };
            let response = McpRouter.handle_json(&mut ctx, raw);
            (response, ctx.dirty, ctx.notice.take())
        };

        if current_time != start_time {
            self.chart.seek(current_time.0);
        }
        if camera_mode != start_camera {
            self.playfield.camera_mode = camera_mode;
        }
        if dirty {
            self.chart.refresh_timeline();
            self.sync_agent_menu();
            self.update_status();
        }
        if let Some(msg) = notice {
            self.announce(msg);
        }
        response
    }

    fn click(&mut self) {
        if self.is_player_mode() || self.chart.document.is_none() {
            return;
        }
        let Some(layout) = self.ui_layout(Instant::now()) else {
            return;
        };
        if self
            .playfield_pointer(&layout, &self.ui_hit_frame(&layout))
            .is_none()
        {
            return;
        }
        let pointer = self.pointer_target();
        let modifiers = self.selection_modifiers();
        self.chart.click(pointer, modifiers);
        if let Some(completed) = self.chart.editor.take_completed_prompt() {
            self.finish_script_prompt(completed);
        }
        self.update_pointer_draft();
    }

    fn update_pointer_draft(&mut self) {
        if !self.is_player_mode() && self.chart.editor.wants_motion() {
            let pointer = self.pointer_target();
            self.chart.editor.move_pointer(pointer);
        }
    }

    fn pointer_target(&mut self) -> Pointer {
        let Some(layout) = self.ui_layout(Instant::now()) else {
            return Pointer::default();
        };
        let Some(viewport) = layout.viewport() else {
            return Pointer::default();
        };
        let pointer = self.playfield_pointer(&layout, &self.ui_hit_frame(&layout));
        self.configure_edit_cursor();
        let preview = self.chart.preview();
        let frame = self.playfield.prepare_preview(viewport, pointer, preview);
        frame.pointer_target()
    }

    fn configure_edit_cursor(&mut self) {
        let editing = self.chart.document.is_some() && !self.is_player_mode();
        let editor = &self.chart.editor;
        self.playfield.hide_track_cursor = !editing || !editor.shows_track_cursor();
        self.playfield.wall_follows_track = editing && editor.wall_follows_track();
        self.playfield.wall_time = if editing {
            editor
                .wall_time()
                .or(self.show_wall.then(|| self.chart.time()))
        } else {
            None
        };
    }

    fn configure_spectrum(&mut self, player: bool) {
        let prefs = self.preferences.spectrum;
        let playing = self.chart.is_playing() || player || self.obs.is_recording();
        self.playfield.spectrum = self
            .chart
            .analyzed_audio
            .as_ref()
            .filter(|_| prefs.enabled && !(prefs.hide_in_playback && playing))
            .map(|audio| SpectrumLayer {
                data: Arc::clone(&audio.spectrum),
                generation: audio.generation,
                source_offset_ms: self.chart.source_offset(),
                style: prefs.style(),
            });
    }

    fn draw(&mut self) -> Result<(), Box<dyn Error>> {
        self.poll_skin_background();
        if self.window.is_minimized() == Some(true) {
            self.graphics.invalidate();
            return Ok(());
        }
        let size = self.window.inner_size();
        self.graphics.resize(size);
        self.graphics.configure_video(
            self.preferences.vsync,
            self.preferences.antialiasing,
            self.preferences.sharpen,
        );
        let was_playing = self.chart.is_playing();
        let now = Instant::now();
        self.chart.advance(now);
        self.update_ui_mode(now);
        let Some(layout) = self.ui_layout(now) else {
            return Ok(());
        };
        let Some(viewport) = layout.viewport() else {
            return Ok(());
        };
        let mut ui = self.ui_frame(&layout);
        let pointer = self.playfield_pointer(&layout, &ui);
        self.playfield.track.phase = self.chart.track_phase();
        // Editor viewport keeps the upstream Arcade-Plus track angle; fullscreen
        // playback switches to the Arcaea native rig. `layout.player` is already the
        // animated 0..1 for that transition, so the track blends instead of popping.
        self.playfield.camera_rig_mix = layout.player;
        let playing = self.chart.is_playing();
        let player_mode = self.is_player_mode();
        self.configure_edit_cursor();
        self.configure_spectrum(layout.player > 0.);
        let preview = self.chart.preview_for(layout.player > 0. || player_mode);
        let frame = if self.chart.document.is_some() {
            self.playfield
                .render_preview(viewport, pointer, preview, now)
        } else {
            self.playfield.prepare_frame(viewport, None)
        };
        if self.chart.document.is_some() && layout.player == 0. && !player_mode && pointer.is_some()
        {
            ui::cursor_information(&mut ui, &frame, &self.chart.editor, &layout);
        }
        match self.graphics.draw(&self.window, &frame, &layout, &ui)? {
            DrawStatus::Presented | DrawStatus::Unchanged => {
                if playing
                    || (self.chart.document.is_some() && self.playfield.has_judgment_animation())
                    || self.playfield.camera_is_settling()
                    || self.ui_needs_frame(now)
                {
                    let fps = if !playing && self.desktop_animates(now) {
                        match self.preferences.target_frame_rate {
                            1..=60 => self.preferences.target_frame_rate,
                            _ => 60,
                        }
                    } else {
                        self.preferences.target_frame_rate
                    };
                    if fps > 0 {
                        self.next_play_frame =
                            Some(Instant::now() + Duration::from_secs_f64(1.0 / f64::from(fps)));
                    } else {
                        self.window.request_redraw();
                    }
                }
                if was_playing {
                    self.window.set_title(&self.chart.title());
                }
            }
            DrawStatus::Occluded => {}
            DrawStatus::Retry => self.window.request_redraw(),
            DrawStatus::Lost => {
                self.graphics = pollster::block_on(Graphics::new(Arc::clone(&self.window)))?;
                self.reload_skin()?;
                self.window.request_redraw();
            }
        }
        Ok(())
    }
}

struct DesktopGpuPreviewRenderer<'a> {
    graphics: &'a mut Graphics,
    playfield: &'a mut Playfield,
    grid_density: f32,
}

impl PreviewRenderer for DesktopGpuPreviewRenderer<'_> {
    fn render_frame_png(
        &mut self,
        chart: &arcade_chart::Chart,
        timeline: &arcade_playback::Timeline,
        time: arcade_chart::ChartTimeMs,
        camera_mode: CameraMode,
        width: u32,
        height: u32,
        draft: Option<arcade_editor::DraftPreview<'_>>,
    ) -> Result<Vec<u8>, String> {
        let w = width.clamp(160, 1920);
        let h = height.clamp(90, 1080);
        let viewport = Viewport::new([0, 0], [w, h]).ok_or("无效离屏预览尺寸")?;
        let saved_mode = self.playfield.camera_mode;
        let saved_hide = self.playfield.hide_track_cursor;
        self.playfield.camera_mode = camera_mode;
        self.playfield.hide_track_cursor = true;
        let preview = Preview {
            chart,
            timeline,
            time,
            group: None,
            grid_density: self.grid_density,
            selected: &[],
            draft,
            auto_judge: false,
            play_start: None,
        };
        let frame = self.playfield.prepare_preview(viewport, None, preview);
        let result = self.graphics.render_playfield_png(&frame, w, h);
        self.playfield.camera_mode = saved_mode;
        self.playfield.hide_track_cursor = saved_hide;
        result
    }
}
