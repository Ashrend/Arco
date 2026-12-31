use arco_presentation::ui::i18n::{self, Text};
mod chart_view;
mod edit_panel;
mod file_dialog;
mod icon;
mod input;
mod mcp_bridge;
mod obs_session;
mod performance;
mod project_commands;
mod radial_menu;
mod system;
mod toast;
mod touch;
mod ui;

pub use mcp_bridge::run_headless_mcp;

use std::{
    error::Error,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use arco_editor::{
    CommandArgs, CommandId, CommandInvocation, CommandRegistry, EditOrigin, MenuCondition,
    MenuNode, Pointer, RadialMenuModel,
};
use arco_playback::Step;
use arco_presentation::{
    playfield::{CameraMode, Playfield, Preview, SpectrumLayer, Viewport},
    ui::ToastKind,
};
use arco_protocol::{AgentPermissionMode, McpRouter, McpVersion, PreviewRenderer, ProtocolContext};
use arco_script::{ExecutionMode, ScriptEffect, ScriptHost};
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
use performance::PerformanceMonitor;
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
    viewport: Option<Box<ViewportWindow>>,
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
    file_dialog: Option<file_dialog::ActiveFileDialog>,
    chart: ChartView,
    commands: CommandRegistry,
    radial_menu: RadialMenuModel,
    scripts: ScriptHost,
    global_menu_tools: Vec<arco_script::ScriptToolInfo>,
    agent_mode: AgentPermissionMode,
    event_proxy: Option<EventLoopProxy<McpUserEvent>>,
    mcp_bridge: Option<LiveMcpBridge>,
    modifiers: ModifiersState,
    show_wall: bool,
    confirm_close: bool,
    ui: UiState,
    plugins: arco_plugins::Registry,
    plugin_error: Option<String>,
    toasts: toast::Toasts,
    next_maintenance: Instant,
    next_play_frame: Option<Instant>,
    performance: Option<PerformanceMonitor>,
    occluded: bool,
    last_title: String,
    last_title_at: Option<Instant>,
    monitor_refresh: Option<(Instant, Option<u32>)>,
    preferences: Preferences,
    preferences_path: PathBuf,
    obs: ObsSession,
    next_obs: Instant,
    close_after_obs: bool,
    video_player: crate::project::video::VideoPlayer,
    video_seek_commits: usize,
    video_unscaled_anchor: Option<(Instant, i64, i64)>,
    last_video_error: Option<(Option<PathBuf>, String)>,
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
            WindowEvent::CloseRequested if viewport.file_dialog.is_none() => {
                viewport.close(event_loop);
            }
            WindowEvent::Resized(_)
            | WindowEvent::ScaleFactorChanged { .. }
            | WindowEvent::ThemeChanged(_) => viewport.window.request_redraw(),
            WindowEvent::DroppedFile(path) => {
                if viewport.ui_switching_document()
                    || viewport.file_dialog.is_some()
                    || !viewport.messages.is_empty()
                {
                    return;
                }
                if let Err(error) = viewport.open_dropped_path(path) {
                    viewport.announce_error(
                        crate::project::Issue::from_error(error.as_ref())
                            .localized(viewport.preferences.ui_locale),
                    );
                }
                viewport.update_status();
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let steps = match delta {
                    MouseScrollDelta::LineDelta(_, y) => f64::from(y),
                    MouseScrollDelta::PixelDelta(point) => point.y / 40.0,
                };
                let notches = steps.round().clamp(-40.0, 40.0) as i32;
                if viewport.ui_wheel(delta) {
                    return;
                }
                viewport
                    .chart
                    .seek_grid_steps(Step::Subdivision(viewport.chart.grid_density), notches);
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
                button: MouseButton::Middle,
                ..
            } => viewport.middle_button(state.is_pressed()),
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Right,
                ..
            } => {
                viewport.ui_right(state.is_pressed());
                viewport.update_status();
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
                viewport.refresh_toast_hover(Instant::now());
                viewport.ui_motion();
                if !viewport.ui_has_slider() {
                    viewport.update_pointer_draft();
                }
                viewport.window.request_redraw();
            }
            WindowEvent::CursorLeft { .. } => {
                viewport.pointer = None;
                viewport.update_control_hover(Instant::now(), None);
                viewport.refresh_toast_hover(Instant::now());
                viewport.update_pointer_draft();
                viewport.window.request_redraw();
            }
            WindowEvent::Focused(false) => {
                viewport.cancel_touch();
                viewport.chart.editor.cancel_note_drag();
                viewport.clear_key_state();
                viewport.update_held_input(Instant::now());
                viewport.chart.editor.end_range_selection();
                viewport.update_pointer_draft();
                viewport.update_status();
            }
            WindowEvent::Occluded(occluded) => {
                viewport.occluded = occluded;
                if occluded {
                    if viewport.has_playback_flow() {
                        viewport.next_play_frame = None;
                    }
                    if let Some(monitor) = &mut viewport.performance {
                        monitor.clear_frames();
                    }
                    if viewport.contact.is_some() {
                        viewport.cancel_touch();
                    }
                } else {
                    viewport.window.request_redraw();
                }
            }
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
        viewport.poll_file_dialog();
        if viewport.chart.poll_analysis() {
            viewport.window.request_redraw();
        }
        viewport.collect_import_warnings();
        viewport.update_held_input(now);
        viewport.update_touch_hold(now);
        viewport.update_menu_hover(now);
        if viewport.toasts.tick(now, viewport.preferences.ui_motion) {
            viewport.refresh_toast_hover(now);
            viewport.window.request_redraw();
        }
        if viewport.obs.needs_poll() && viewport.next_obs <= now {
            viewport.next_obs = now + Duration::from_millis(40);
            let was_recording = viewport.obs.is_recording();
            if let Some((kind, notice)) = viewport.obs.tick(viewport.preferences.ui_locale) {
                viewport.show_toast(kind, notice);
            }
            if viewport.obs.take_playback_start() {
                viewport.start_player_preview(now, true);
            }
            if was_recording != viewport.obs.is_recording() {
                viewport.window.request_redraw();
            }
        }
        if viewport.close_after_obs && !viewport.obs.is_recording() {
            viewport.close_after_obs = false;
            viewport.close(event_loop);
        }
        let performance_deadline = viewport.performance.as_ref().and_then(|monitor| {
            if viewport.occluded
                || viewport.obs.is_recording()
                || viewport.window.is_minimized() == Some(true)
            {
                None
            } else if monitor.deadline() <= now {
                viewport.window.request_redraw();
                None
            } else {
                Some(monitor.deadline())
            }
        });
        let maintaining = viewport.chart.has_maintenance();
        if maintaining && now >= viewport.next_maintenance {
            viewport.next_maintenance = now + Duration::from_millis(500);
            if !viewport.has_playback_flow() {
                viewport.chart.advance(now);
            }
            for (kind, notice) in viewport.chart.maintain(
                now,
                viewport.ui_blocks_input() || viewport.obs.is_recording(),
            ) {
                if notice == Text::ReloadedChartFromDisk.get(viewport.preferences.ui_locale) {
                    viewport.playfield.reset_judgment_animation();
                    let _ = viewport.reload_skin();
                }
                viewport.show_toast(kind, notice);
            }
        }
        let mut deadline = maintaining
            .then_some(viewport.next_maintenance)
            .into_iter()
            .chain(
                viewport
                    .chart
                    .analyzing_audio()
                    .then_some(now + Duration::from_millis(25)),
            )
            .chain(
                viewport
                    .file_dialog
                    .is_some()
                    .then_some(now + Duration::from_millis(50)),
            )
            .chain(viewport.obs.needs_poll().then_some(viewport.next_obs))
            .chain(viewport.toasts.deadline())
            .chain(viewport.menu_deadline())
            .chain(viewport.touch_deadline())
            .chain(viewport.scroll_deadline())
            .chain(performance_deadline)
            .min();
        if viewport.has_playback_flow() {
            if viewport.occluded || viewport.window.is_minimized() == Some(true) {
                if viewport.next_play_frame.is_none_or(|next| next <= now) {
                    viewport.update_playback_flow(now);
                    viewport.next_play_frame = viewport
                        .has_playback_flow()
                        .then_some(now + Duration::from_millis(16));
                }
                if let Some(next) = viewport.next_play_frame {
                    deadline = Some(deadline.map_or(next, |at| at.min(next)));
                }
                event_loop
                    .set_control_flow(deadline.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
                return;
            }
            if viewport.next_play_frame.is_none() {
                viewport.window.request_redraw();
            }
        }
        if let Some(next) = viewport.next_play_frame {
            // Keep the phase deadline until draw() consumes it.
            let remaining = next.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                viewport.window.request_redraw();
            } else if deadline.is_none_or(|pending| next < pending) {
                #[cfg(windows)]
                if remaining <= Duration::from_millis(2) {
                    system::wait_for_frame(next);
                    viewport.window.request_redraw();
                } else {
                    deadline = Some(next - Duration::from_micros(1500));
                }
                #[cfg(not(windows))]
                {
                    deadline = Some(next);
                }
            }
        }
        event_loop.set_control_flow(deadline.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

impl ViewportWindow {
    fn open(
        event_loop: &ActiveEventLoop,
        path: Option<PathBuf>,
        event_proxy: EventLoopProxy<McpUserEvent>,
        mcp_port: Option<u16>,
    ) -> Result<Box<Self>, Box<dyn Error>> {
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
    ) -> Result<Box<Self>, Box<dyn Error>> {
        Self::open_with_mcp(event_loop, path, configuration, None, None)
    }

    fn open_with_mcp(
        event_loop: &ActiveEventLoop,
        path: Option<PathBuf>,
        configuration: PathBuf,
        event_proxy: Option<EventLoopProxy<McpUserEvent>>,
        mcp_port: Option<u16>,
    ) -> Result<Box<Self>, Box<dyn Error>> {
        let data_root = crate::project::assets::data_root()?;
        let preferences_path = configuration.join("Preferences.json");
        let preferences = Preferences::load(&preferences_path).unwrap_or_else(|error| {
            eprintln!("偏好读取失败 · {error}");
            Preferences::default()
        });
        let [width, height] = preferences.resolution();
        let mut messages = ui::Message::startup(&preferences)?;
        let mut chart = match ChartView::open(path) {
            Ok(chart) => chart,
            Err(error) => {
                messages.push_back(ui::Message::load_error(
                    preferences.ui_locale,
                    error.as_ref(),
                ));
                ChartView::open(None)?
            }
        };
        chart.configure(&preferences);
        let last_title = chart.title();
        let window = Arc::new(
            event_loop.create_window(
                icon::window_attributes()?
                    .with_title(last_title.clone())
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

        let mut viewport = Box::new(Self {
            window,
            messages,
            graphics,
            combo_color: [120, 60, 120, 191],
            playfield: Playfield::default(),
            skin_load: None,
            pointer: None,
            contact: None,
            file_dialog: None,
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
            plugins: Default::default(),
            plugin_error: None,
            toasts: Default::default(),
            next_maintenance: Instant::now(),
            next_play_frame: None,
            performance: preferences
                .performance_monitor
                .then(PerformanceMonitor::new),
            occluded: false,
            last_title,
            last_title_at: None,
            monitor_refresh: None,
            preferences,
            preferences_path,
            obs: ObsSession::new(configuration.join("OBS.json")),
            next_obs: Instant::now(),
            close_after_obs: false,
            video_player: crate::project::video::VideoPlayer::new(),
            video_seek_commits: 0,
            video_unscaled_anchor: None,
            last_video_error: None,
        });
        viewport.scan_plugins();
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
            match LiveMcpBridge::start(port, proxy, viewport.preferences.ui_locale) {
                Ok(bridge) => {
                    let msg = i18n::live_mcp_server_started(
                        viewport.preferences.ui_locale,
                        bridge.endpoint(),
                    );
                    viewport.write_runtime_log(&msg);
                    viewport.mcp_bridge = Some(bridge);
                }
                Err(err) => viewport.write_runtime_log(&err),
            }
        }
        viewport.playfield.editor_view = true;
        viewport.playfield.grid_x =
            arco_presentation::playfield::parse_grid(&viewport.preferences.grid_x);
        viewport.playfield.grid_y =
            arco_presentation::playfield::parse_grid(&viewport.preferences.grid_y);
        viewport.collect_import_warnings();
        viewport.start_window_motion();
        viewport.window.set_visible(true);
        viewport.draw()?;
        viewport.window.request_redraw();
        viewport.write_runtime_log(Text::ArcoStarted.get(viewport.preferences.ui_locale));
        viewport.write_runtime_log(&format!("Arco {}", crate::version::badge_line()));
        viewport.write_runtime_log(&format!("Arco_Data = {}", data_root.display()));
        Ok(viewport)
    }

    fn update_status(&mut self) {
        let now = Instant::now();
        self.sync_properties_visibility(now);
        self.update_title(now, self.chart.is_playing());
        self.window.request_redraw();
    }

    fn update_title(&mut self, now: Instant, playback_frame: bool) {
        if playback_frame
            && (self.is_player_mode()
                || self.preferences.fullscreen
                || (self.chart.is_playing()
                    && self.last_title_at.is_some_and(|last| {
                        now.saturating_duration_since(last) < Duration::from_millis(200)
                    }))
                || self.window.fullscreen().is_some())
        {
            return;
        }
        let title = self.chart.title();
        if self.last_title != title {
            self.window.set_title(&title);
            self.last_title = title;
            self.last_title_at = Some(now);
        }
    }

    fn announce_info(&mut self, notice: String) {
        self.show_toast(ToastKind::Info, notice);
    }

    fn announce_success(&mut self, notice: String) {
        self.show_toast(ToastKind::Success, notice);
    }

    fn announce_warning(&mut self, notice: String) {
        self.show_toast(ToastKind::Warning, notice);
    }

    fn announce_error(&mut self, notice: String) {
        self.show_toast(ToastKind::Error, notice);
    }

    fn show_toast(&mut self, kind: ToastKind, notice: String) {
        self.write_runtime_log(&notice);
        let label = i18n::builtin(&notice, self.preferences.ui_locale);
        let message = if label == notice {
            notice
        } else {
            label.to_owned()
        };
        self.toasts
            .push(kind, message, Instant::now(), self.preferences.ui_motion);
        self.update_status();
    }

    fn runtime_log_path(&self) -> PathBuf {
        self.preferences_path.with_file_name("Arco.log")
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
        let locale = self.preferences.ui_locale;
        self.abort_playback_flow(Instant::now());
        chart.inherit_controls(&mut self.chart);
        self.chart = chart;
        self.check_chart_plugins();
        self.collect_import_warnings();
        self.playfield.reset_judgment_animation();
        self.chart.configure(&self.preferences);
        self.reset_ui_session();
        // A reloaded project may have replaced the video at the same path.
        if self.video_player.sync(None, 0, 0, false, false, None) {
            self.graphics.set_video_frame(None);
        }
        self.video_unscaled_anchor = None;
        self.last_video_error = None;
        if let Err(error) = self.reload_skin() {
            self.announce_error(i18n::could_not_load_skin(locale, error));
        }
        let _ = self.reload_scripts();
    }

    fn close(&mut self, event_loop: &ActiveEventLoop) {
        let locale = self.preferences.ui_locale;
        if self.obs.is_recording() {
            self.abort_playback_flow(Instant::now());
            self.close_after_obs = true;
            self.announce_warning(Text::WaitingForObsToStopRecording.get(locale).into());
        } else if self.confirm_close {
            event_loop.exit();
        } else if self.chart.is_project() {
            match self.chart.save() {
                Ok(()) => event_loop.exit(),
                Err(error) => {
                    self.announce_error(i18n::could_not_save_project(locale, error));
                    self.show_unsaved_confirmation(ui::PendingUnsavedAction::Quit);
                }
            }
        } else if self.chart.has_unsaved_file() {
            self.show_unsaved_confirmation(ui::PendingUnsavedAction::Quit);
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
        self.window.request_redraw();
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
        let locale = self.preferences.ui_locale;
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
            self.announce_error(i18n::could_not_load_skin(locale, error));
        }
    }

    fn apply_skin(&mut self, assets: SkinAssets, aspect: Option<f32>) {
        let cover = self.project_cover().map(Path::to_path_buf);
        self.graphics
            .reload_overlays(&assets.ui_root, cover.as_deref());
        self.refresh_shutter_style();
        self.combo_color = assets.combo_color;
        self.playfield.side = assets.side;
        self.playfield.track.background_aspect = aspect;
        self.playfield.note_skin = assets.notes;
        self.sync_plugin_colors();
        self.chart.set_sounds(assets.sounds);
    }

    fn sync_video_background(&mut self, now: Instant) {
        use crate::project::video::VideoStatus;
        use arco_presentation::playfield::VideoBackgroundStyle;

        let chart_source_ms = self.chart.source_time().0;
        let playing = self.chart.is_playing();
        let active = self
            .chart
            .document
            .as_ref()
            .and_then(|doc| doc.project.as_ref())
            .and_then(|project| {
                let cfg = self.ui.video_preview().or_else(|| {
                    project
                        .metadata
                        .effective_video_background(project.difficulty)
                })?;
                let path = cfg
                    .enabled
                    .then(|| cfg.resolve_path(project.root()))
                    .flatten();
                Some((cfg, path))
            });

        let (source_path, offset_ms, opacity, darken, loop_playback, follow_rate) = match active {
            Some((cfg, path)) => (
                path,
                cfg.offset_ms,
                cfg.opacity,
                cfg.darken,
                cfg.r#loop,
                cfg.follow_rate,
            ),
            None => (None, 0, 1.0, 0.0, false, true),
        };

        if self.video_seek_commits != self.chart.seek_commits {
            self.video_seek_commits = self.chart.seek_commits;
            self.video_player.invalidate_seek();
            self.video_unscaled_anchor = None;
        }
        let video_source_ms = if source_path.is_some() && playing && !follow_rate {
            match self.video_unscaled_anchor {
                Some((anchor_at, anchor_video_ms, last_chart_ms))
                    if (chart_source_ms - last_chart_ms).abs() <= 500 =>
                {
                    let elapsed = now.saturating_duration_since(anchor_at).as_millis() as i64;
                    self.video_unscaled_anchor =
                        Some((anchor_at, anchor_video_ms, chart_source_ms));
                    anchor_video_ms.saturating_add(elapsed)
                }
                _ => {
                    self.video_unscaled_anchor = Some((now, chart_source_ms, chart_source_ms));
                    chart_source_ms
                }
            }
        } else {
            self.video_unscaled_anchor = None;
            chart_source_ms
        };

        self.video_player.set_scrubbing(self.dragging_seek_bar());
        if self.video_player.sync(
            source_path.clone(),
            video_source_ms,
            offset_ms,
            loop_playback,
            playing,
            Some(&self.window),
        ) {
            self.graphics
                .set_video_frame(self.video_player.current_frame());
        }

        match self.video_player.status() {
            VideoStatus::Error(err) => {
                let key = (source_path, err.clone());
                if self.last_video_error.as_ref() != Some(&key) {
                    let msg = format!(
                        "{}: {err}",
                        Text::VideoLoadFailed.get(self.preferences.ui_locale)
                    );
                    self.last_video_error = Some(key);
                    self.announce_error(msg);
                }
            }
            VideoStatus::Ready(_) | VideoStatus::Idle => {
                self.last_video_error = None;
            }
            VideoStatus::Loading => {}
        }

        self.playfield.track.video_background =
            self.video_player
                .current_frame()
                .map(|frame| VideoBackgroundStyle {
                    aspect: frame.aspect,
                    opacity,
                    darken,
                });
    }

    fn reload_scripts(&mut self) -> Result<usize, Box<dyn Error>> {
        let locale = self.preferences.ui_locale;
        let mut host = ScriptHost::new()?;
        let mut global_tools = Vec::new();
        let mut dirs = Vec::new();
        if let Some(config_dir) = self.preferences_path.parent() {
            dirs.push((
                crate::project::config_read_path(&config_dir.join("ExternalTools")),
                true,
            ));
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
                self.write_runtime_log(&i18n::could_not_load_script(locale, path.display(), err));
            }
        }
        let count = host.tools().len();
        host.sync_to_menu(&mut self.radial_menu);
        self.global_menu_tools = global_tools;
        self.close_marking_menu();
        self.scripts = host;
        self.reset_external_tool_draft();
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

    fn finish_script_prompt(&mut self, completed: arco_editor::CompletedPrompt) {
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
            Err(error) => self.announce_error(error.to_string()),
        }
    }

    fn apply_script_outcome(&mut self, outcome: arco_script::ScriptExecutionOutcome) {
        let locale = self.preferences.ui_locale;
        for line in outcome.logs {
            self.write_runtime_log(&format!("[Lua] {line}"));
        }
        for toast in outcome.toasts {
            let kind = match toast.kind {
                arco_script::ScriptMessageKind::Info | arco_script::ScriptMessageKind::Top => {
                    ToastKind::Info
                }
                arco_script::ScriptMessageKind::Error => ToastKind::Error,
            };
            self.show_toast(kind, toast.text);
        }
        match outcome.effect {
            ScriptEffect::AwaitingPrompt => {
                if let Some(step) = self
                    .chart
                    .editor
                    .active_prompt()
                    .and_then(|p| p.current_step())
                {
                    self.announce_info(i18n::pick_a_point(locale, &step.label));
                }
            }
            ScriptEffect::Proposed(proposal) => {
                self.chart.sync_staging_timeline();
                self.sync_agent_menu();
                self.announce_info(i18n::script_preview_ready_right_click_to_accept(
                    locale,
                    proposal.label,
                ));
            }
            ScriptEffect::None | ScriptEffect::Committed(_) => {}
        }
    }

    pub(super) fn sync_agent_menu(&mut self) {
        let locale = self.preferences.ui_locale;
        self.close_marking_menu();
        self.radial_menu
            .clear_slot(RadialMenuModel::SLOT_ROOT_AGENT);
        if self.chart.editor.staging().is_some() {
            self.radial_menu.register_slot_item(
                RadialMenuModel::SLOT_ROOT_AGENT,
                MenuNode::command(
                    Text::AcceptProposal.get(locale),
                    CommandInvocation::new("agent.proposal.accept")
                        .with_origin(EditOrigin::MarkingMenu),
                    MenuCondition::Always,
                ),
            );
            self.radial_menu.register_slot_item(
                RadialMenuModel::SLOT_ROOT_AGENT,
                MenuNode::command(
                    Text::RejectProposal.get(locale),
                    CommandInvocation::new("agent.proposal.reject")
                        .with_origin(EditOrigin::MarkingMenu),
                    MenuCondition::Always,
                ),
            );
        }
    }

    pub(super) fn accept_active_proposal(&mut self) -> Result<String, Box<dyn Error>> {
        let locale = self.preferences.ui_locale;
        let change = self.chart.editor.accept_proposal()?;
        self.chart.refresh_timeline();
        self.sync_agent_menu();
        self.update_status();
        Ok(i18n::proposal_applied_added_changed_removed(
            locale,
            change.created_events.len(),
            change.updated_events.len(),
            change.deleted_events.len(),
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
        let locale = self.preferences.ui_locale;
        if let Some(existing) = &self.mcp_bridge {
            return Ok(i18n::mcp_server_running_access(
                locale,
                existing.endpoint(),
                i18n::builtin(self.agent_mode.label_zh(), locale),
            ));
        }
        let port = port.unwrap_or(self.preferences.mcp_port);
        let proxy = self
            .event_proxy
            .clone()
            .ok_or(Text::CannotStartLiveMcpWithoutAnEvent.get(locale))?;
        let bridge = LiveMcpBridge::start(port, proxy, locale)?;
        let endpoint = bridge.endpoint();
        self.mcp_bridge = Some(bridge);
        Ok(i18n::mcp_server_started_access(
            locale,
            i18n::builtin(self.agent_mode.label_zh(), locale),
            endpoint,
        ))
    }

    pub(super) fn stop_mcp_bridge(&mut self) -> String {
        let locale = self.preferences.ui_locale;
        if let Some(mut bridge) = self.mcp_bridge.take() {
            let port = bridge.port();
            bridge.stop();
            i18n::mcp_server_stopped_port(locale, port)
        } else {
            Text::McpServerIsNotRunning.get(locale).into()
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
                    .map(|provider| provider as &dyn arco_protocol::AudioProvider),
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
            self.announce_info(msg);
        }
        response
    }

    fn click(&mut self) {
        let Some(layout) = self.ui_layout(Instant::now()) else {
            return;
        };
        let Some(pointer) = self.editor_background_pointer(&layout, &self.ui_hit_frame(&layout))
        else {
            return;
        };
        let pointer = if layout.permits_playfield(layout.logical_point(pointer)) {
            self.pointer_target()
        } else if self.chart.editor.has_operation() || self.chart.editor.selection().is_empty() {
            return;
        } else {
            Pointer::default()
        };
        let modifiers = self.selection_modifiers();
        let had_selection = !self.chart.editor.selection().is_empty();
        self.chart.click(pointer, modifiers);
        if had_selection && pointer.note.is_none() {
            self.dismiss_empty_properties();
        }
        if let Some(completed) = self.chart.editor.take_completed_prompt() {
            self.finish_script_prompt(completed);
        }
        self.update_pointer_draft();
    }

    fn update_pointer_draft(&mut self) {
        if !self.is_player_mode() && self.chart.editor.wants_motion() {
            if self.chart.editor.is_dragging_note() {
                let (pointer, _, wide) = self.edit_pointer_target(true);
                self.chart.editor.move_note_drag(pointer, wide);
            } else {
                let pointer = self.pointer_target();
                self.chart.editor.move_pointer(pointer);
            }
        }
    }

    fn middle_button(&mut self, pressed: bool) {
        if pressed {
            if !self.permits_note_drag() || self.chart.editor.has_operation() {
                return;
            }
            let (pointer, end, _) = self.edit_pointer_target(true);
            if self.modifiers.alt_key() && self.chart.editor.selection().len() > 1 {
                self.chart.editor.begin_selection_drag(pointer);
            } else {
                self.chart.editor.begin_note_drag(pointer, end);
            }
        } else if self.chart.editor.is_dragging_note() {
            if self.permits_note_drag() {
                if let Err(error) = self.chart.editor.finish_note_drag() {
                    self.announce_error(
                        i18n::builtin(&error.to_string(), self.preferences.ui_locale).into(),
                    );
                }
                self.chart.refresh_timeline();
            } else {
                self.chart.editor.cancel_note_drag();
            }
        }
        self.update_status();
    }

    fn change_drag_mode(&mut self, mode: arco_editor::DragMode) {
        if self.permits_note_drag() && self.chart.editor.drag_mode() != mode {
            let ground =
                if self.chart.editor.is_dragging_note() && mode == arco_editor::DragMode::Time {
                    self.pointer_target().ground
                } else {
                    None
                };
            self.chart.editor.set_drag_mode(mode, ground);
            self.preferences.middle_drag_mode = mode;
            if let Err(error) = self.preferences.save(&self.preferences_path) {
                self.announce_error(
                    crate::project::Issue::from_error(error.as_ref())
                        .localized(self.preferences.ui_locale),
                );
                return;
            }
            let message = match mode {
                arco_editor::DragMode::Time => Text::DragTime,
                arco_editor::DragMode::Position => Text::DragPosition,
            };
            self.announce_info(message.get(self.preferences.ui_locale).into());
        }
    }

    fn pointer_target(&mut self) -> Pointer {
        self.edit_pointer_target(self.chart.editor.is_dragging_note())
            .0
    }

    fn edit_pointer_target(
        &mut self,
        for_drag: bool,
    ) -> (Pointer, Option<arco_editor::ArcEnd>, bool) {
        let Some(layout) = self.ui_layout(Instant::now()) else {
            return (Pointer::default(), None, false);
        };
        let Some(viewport) = layout.viewport() else {
            return (Pointer::default(), None, false);
        };
        let pointer = self.playfield_pointer(&layout, &self.ui_hit_frame(&layout));
        self.playfield.camera_rig_mix = layout.player;
        self.configure_edit_cursor();
        self.playfield.snap_drag_cursor = for_drag;
        let preview = self.chart.preview();
        let frame = self.playfield.prepare_preview(viewport, pointer, preview);
        (frame.pointer_target(), frame.arc_end, frame.wide_lanes)
    }

    fn configure_edit_cursor(&mut self) {
        let editing = self.chart.document.is_some() && !self.is_player_mode();
        let editor = &self.chart.editor;
        self.playfield.drag_wall = editing.then(|| editor.drag_wall()).flatten();
        self.playfield.snap_drag_cursor = editing && editor.is_dragging_note();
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
        let previous = self.next_play_frame.take();
        self.poll_skin_background();
        if self.window.is_minimized() == Some(true) {
            self.graphics.invalidate();
            if let Some(monitor) = &mut self.performance {
                monitor.clear_frames();
            }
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
        self.update_playback_flow(now);
        self.update_ui_mode(now);
        let Some(layout) = self.ui_layout(now) else {
            return Ok(());
        };
        let Some(viewport) = layout.viewport() else {
            return Ok(());
        };
        self.refresh_toast_hover(now);
        let (mut ui, properties_paint) = self.render_ui_frame(&layout, now);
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
        self.sync_video_background(now);
        let preview = self.chart.preview_for(layout.player > 0. || player_mode);
        self.playfield.set_static_trace_capacity(
            if (playing || player_mode) && self.chart.editor.preview().is_none() {
                self.graphics.static_trace_capacity()
            } else {
                0
            },
        );
        self.playfield
            .set_arc_tap_instancing(playing || player_mode);
        self.playfield
            .set_note_quad_instancing(playing || player_mode);
        let frame = if self.chart.document.is_some() {
            self.playfield
                .render_preview(viewport, pointer, preview, now)
        } else {
            self.playfield.prepare_frame(viewport, None)
        };
        if self.chart.document.is_some() && layout.player == 0. && !player_mode && pointer.is_some()
        {
            self.ui
                .draw_cursor_information(&mut ui, &frame, &self.chart.editor, &layout);
        }
        let overlay_start = self.performance.as_mut().and_then(|monitor| {
            (!self.obs.is_recording() && !self.occluded)
                .then(|| monitor.paint(&mut ui, &layout, self.graphics.rendering_api(), now))
        });
        let status = self
            .graphics
            .draw(&self.window, &frame, &layout, &ui, overlay_start)?;
        self.remember_properties_paint(&mut ui, properties_paint);
        if let Some(monitor) = &mut self.performance {
            match status {
                DrawStatus::Presented if overlay_start.is_some() => {
                    monitor.record_present(Instant::now(), previous.is_some() || was_playing);
                }
                DrawStatus::Occluded | DrawStatus::Lost => monitor.clear_frames(),
                _ if overlay_start.is_none() => monitor.clear_frames(),
                _ => {}
            }
        }
        match status {
            DrawStatus::Presented | DrawStatus::OverlayPresented | DrawStatus::Unchanged => {
                if playing
                    || (self.chart.document.is_some() && self.playfield.has_judgment_animation())
                    || self.playfield.camera_is_settling()
                    || self.ui_needs_frame(now)
                {
                    let mut fps = self.preferences.target_frame_rate;
                    let ui_animating = !playing && self.ui_needs_frame(now);
                    if ui_animating && fps <= 0 {
                        fps = self
                            .monitor_refresh(now)
                            .map_or(120, |hz| (hz.div_ceil(1000)) as i32);
                    }
                    if (ui_animating || playing && cfg!(windows)) && self.preferences.vsync {
                        fps = self.vsync_frame_cap(fps, now);
                    }
                    if fps > 0 {
                        let interval = Duration::from_secs_f64(1.0 / f64::from(fps));
                        self.next_play_frame = Some(match previous {
                            // An input redraw before the scheduled frame leaves that beat pending.
                            Some(at) if at > now && at - now <= interval => at,
                            _ => {
                                next_frame_deadline(previous.filter(|at| *at <= now), now, interval)
                            }
                        });
                    } else {
                        self.window.request_redraw();
                    }
                }
                if was_playing {
                    self.update_title(now, true);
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

    fn monitor_refresh(&mut self, now: Instant) -> Option<u32> {
        if self.monitor_refresh.is_none_or(|(sampled, _)| {
            now.saturating_duration_since(sampled) >= Duration::from_secs(1)
        }) {
            let refresh = self
                .window
                .current_monitor()
                .and_then(|monitor| monitor.refresh_rate_millihertz());
            self.monitor_refresh = Some((now, refresh));
        }
        self.monitor_refresh.and_then(|(_, refresh)| refresh)
    }

    fn vsync_frame_cap(&mut self, fps: i32, now: Instant) -> i32 {
        if fps > 0
            && self
                .monitor_refresh(now)
                .is_some_and(|hz| (fps as u64) * 1000 >= u64::from(hz))
        {
            0
        } else {
            fps
        }
    }
}

fn next_frame_deadline(previous: Option<Instant>, now: Instant, interval: Duration) -> Instant {
    previous
        .map(|at| at + interval)
        .filter(|next| *next > now)
        .unwrap_or(now + interval)
}

struct DesktopGpuPreviewRenderer<'a> {
    graphics: &'a mut Graphics,
    playfield: &'a mut Playfield,
    grid_density: f32,
}

impl PreviewRenderer for DesktopGpuPreviewRenderer<'_> {
    fn render_frame_png(
        &mut self,
        chart: &arco_chart::Chart,
        timeline: &arco_playback::Timeline,
        time: arco_chart::ChartTimeMs,
        camera_mode: CameraMode,
        width: u32,
        height: u32,
        draft: Option<arco_editor::DraftPreview<'_>>,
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
