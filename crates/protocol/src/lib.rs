//! Open MCP protocol server, Arcaea spatial & occlusion analyzer, and multi-view preview renderer.

pub mod audio;
pub mod mcp;
pub mod policy;
pub mod render;
pub mod spatial;

use std::path::{Path, PathBuf};

use arcade_chart::{Chart, ChartTimeMs};
use arcade_editor::{CommandRegistry, Editor};
use arcade_playback::Timeline;
use arcade_presentation::playfield::CameraMode;
use arcade_script::ScriptHost;

pub use audio::{AudioInfo, AudioProvider, ClipRequest, PcmClip, encode_wav};
pub use mcp::{MCP_PROTOCOL_VERSION, McpRouter, McpVersion, ProtocolContext, run_stdio_loop};
pub use policy::AgentPermissionMode;
pub use render::{
    Canvas, PreviewRenderer, compose_strip_png, decode_rgba_png, encode_rgba_png,
    render_cross_section_png, render_orthographic_png, render_software_3d_png,
};
pub use spatial::{
    ARCAEA_SPATIAL_GUIDE, CrossSpeedOcclusionSummary, DEFAULT_OCCLUSION_SPEEDS,
    MultiSpeedOcclusionReport, ObjectTrajectory, OcclusionAspect, OcclusionEvent, OcclusionReport,
    PairwiseSpacing, SpatialObject, SpatialSlice, SpatialTrajectoryReport, TrajectoryPoint,
    analyze_occlusion, analyze_occlusion_multi_speed, analyze_occlusion_profile,
    arc_to_world_ground, arc_to_world_sky, arc_x_to_lane, beat_to_ms, bpm_at, camera_mode_name,
    eval_ease, ground_lane_arc_x, lane_hint, lane_to_arc_x, ms_to_beat, parse_camera_mode,
    parse_occlusion_aspects, sample_arc, setting_to_speed, snap_time, spatial_slice,
    spatial_trajectory, speed_to_setting,
};

/// Standalone headless session backing `arcade-go --mcp` stdio mode and automated tests.
pub struct HeadlessSession {
    pub editor: Editor,
    pub timeline: Timeline,
    pub commands: CommandRegistry,
    pub scripts: ScriptHost,
    pub permission: AgentPermissionMode,
    pub current_time: ChartTimeMs,
    pub camera_mode: CameraMode,
    pub grid_density: f32,
    pub base_bpm: f32,
    pub speed_setting: u32,
    pub document_path: Option<PathBuf>,
    pub audio: Option<Box<dyn AudioProvider>>,
    version: McpVersion,
}

impl HeadlessSession {
    pub fn new(chart: Chart, permission: AgentPermissionMode) -> Result<Self, String> {
        let timeline = Timeline::for_aff(&chart);
        let scripts = ScriptHost::new().map_err(|e| e.to_string())?;
        Ok(Self {
            editor: Editor::new(chart),
            timeline,
            commands: CommandRegistry::with_builtins(),
            scripts,
            permission,
            current_time: ChartTimeMs(0),
            camera_mode: CameraMode::Gameplay,
            grid_density: 4.0,
            base_bpm: 100.0,
            speed_setting: 30,
            document_path: None,
            audio: None,
            version: McpVersion::default(),
        })
    }

    pub fn open_aff(path: &Path, permission: AgentPermissionMode) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("读取谱面失败: {e}"))?;
        let decoded = arcade_aff::decode(&bytes).map_err(|e| format!("解析 AFF 失败: {e}"))?;
        let mut session = Self::new(decoded.chart, permission)?;
        session.document_path = Some(path.to_path_buf());
        Ok(session)
    }

    pub fn load_scripts_dir(&mut self, dir: &Path) -> usize {
        self.scripts.load_directory(dir).loaded.len()
    }

    pub fn handle_json(&mut self, raw: &str) -> Option<String> {
        let label = self
            .document_path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(ToOwned::to_owned);
        let mut ctx = ProtocolContext {
            editor: &mut self.editor,
            timeline: &mut self.timeline,
            commands: &self.commands,
            scripts: &mut self.scripts,
            permission: &mut self.permission,
            current_time: &mut self.current_time,
            camera_mode: &mut self.camera_mode,
            grid_density: self.grid_density,
            base_bpm: self.base_bpm,
            speed_setting: self.speed_setting,
            renderer: None,
            audio: self.audio.as_deref(),
            audio_loading: false,
            version: &mut self.version,
            document_label: label.as_deref(),
            dirty: false,
            notice: None,
        };
        McpRouter.handle_json(&mut ctx, raw)
    }

    pub fn run_stdio(&mut self) -> std::io::Result<()> {
        let stdin = std::io::stdin();
        let stdout = std::io::stdout();
        let label = self
            .document_path
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .map(ToOwned::to_owned);
        let mut ctx = ProtocolContext {
            editor: &mut self.editor,
            timeline: &mut self.timeline,
            commands: &self.commands,
            scripts: &mut self.scripts,
            permission: &mut self.permission,
            current_time: &mut self.current_time,
            camera_mode: &mut self.camera_mode,
            grid_density: self.grid_density,
            base_bpm: self.base_bpm,
            speed_setting: self.speed_setting,
            renderer: None,
            audio: self.audio.as_deref(),
            audio_loading: false,
            version: &mut self.version,
            document_label: label.as_deref(),
            dirty: false,
            notice: None,
        };
        run_stdio_loop(&mut ctx, stdin.lock(), stdout.lock())
    }
}
