use std::io::{BufRead, Write};

use arco_chart::{ChartTimeMs, EventId, TimingGroupId, scan_faults};
use arco_editor::{
    ChangeSet, ChartOp, CommandArgs, CommandExecContext, CommandId, CommandInvocation,
    CommandRegistry, EditOrigin, Editor, NoteFilter, ParamValue, StagingSource, TargetSelector,
    Transaction,
};
use arco_playback::Timeline;
use arco_presentation::playfield::CameraMode;
use arco_script::{ExecutionMode, ScriptEffect, ScriptHost};
use base64::Engine as _;
use serde_json::{Value, json};

use crate::audio::{self, AnalysisRequest, AudioProvider, ClipRequest};
use crate::policy::AgentPermissionMode;
use crate::render::{
    PreviewRenderer, compose_strip_png, render_cross_section_png, render_orthographic_png,
    render_software_3d_png,
};
use crate::spatial::{
    ARCAEA_SPATIAL_GUIDE, DEFAULT_OCCLUSION_SPEEDS, analyze_occlusion_multi_speed, arc_x_to_lane,
    beat_to_ms, camera_mode_name, eval_ease, lane_to_arc_x, ms_to_beat, parse_camera_mode,
    parse_occlusion_aspects, sample_arc, setting_to_speed, snap_time, spatial_slice,
    spatial_trajectory,
};

pub const MCP_PROTOCOL_VERSION: &str = "2025-03-26";
const LEGACY_PROTOCOL_VERSION: &str = "2024-11-05";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum McpVersion {
    November2024,
    #[default]
    March2025,
}

impl McpVersion {
    pub fn parse(version: &str) -> Option<Self> {
        match version {
            LEGACY_PROTOCOL_VERSION => Some(Self::November2024),
            MCP_PROTOCOL_VERSION => Some(Self::March2025),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::November2024 => LEGACY_PROTOCOL_VERSION,
            Self::March2025 => MCP_PROTOCOL_VERSION,
        }
    }
}

/// Borrowed host state passed into `McpRouter::handle_request`.
/// Shared identically by headless `--mcp` stdio mode and the live desktop window MCP bridge.
pub struct ProtocolContext<'a> {
    pub editor: &'a mut Editor,
    pub timeline: &'a mut Timeline,
    pub commands: &'a CommandRegistry,
    pub scripts: &'a mut ScriptHost,
    pub permission: &'a mut AgentPermissionMode,
    pub current_time: &'a mut ChartTimeMs,
    pub camera_mode: &'a mut CameraMode,
    pub grid_density: f32,
    pub base_bpm: f32,
    pub speed_setting: u32,
    pub renderer: Option<&'a mut dyn PreviewRenderer>,
    pub audio: Option<&'a dyn AudioProvider>,
    pub audio_loading: bool,
    pub version: &'a mut McpVersion,
    pub document_label: Option<&'a str>,
    /// Set to `true` whenever a tool mutates the chart, staging overlay, playhead, or camera.
    pub dirty: bool,
    /// Optional human-readable notice generated for the desktop toast banner.
    pub notice: Option<String>,
}

impl ProtocolContext<'_> {
    fn apply_change_to_timeline(&mut self, change: &ChangeSet) {
        self.timeline.refresh(
            self.editor.chart(),
            change.timing_changed,
            change.scene_changed,
            &change.affected_groups,
        );
        self.dirty = true;
    }

    fn capture_3d_png(
        &mut self,
        time: ChartTimeMs,
        camera_mode: CameraMode,
        width: u32,
        height: u32,
        include_staging: bool,
    ) -> Result<(Vec<u8>, &'static str), String> {
        let draft = include_staging.then(|| self.editor.preview()).flatten();
        let staged_timeline = include_staging
            .then(|| self.editor.staging())
            .flatten()
            .map(|overlay| {
                Timeline::new(overlay.preview_chart(), self.base_bpm, self.speed_setting)
                    .with_render_chart(self.editor.chart())
            });
        let timeline = staged_timeline.as_ref().unwrap_or(self.timeline);
        if let Some(renderer) = self.renderer.as_mut()
            && let Ok(bytes) = renderer.render_frame_png(
                self.editor.chart(),
                timeline,
                time,
                camera_mode,
                width,
                height,
                draft,
            )
        {
            return Ok((bytes, "gpu"));
        }
        let bytes = render_software_3d_png(
            self.editor.chart(),
            timeline,
            draft,
            time,
            camera_mode,
            width,
            height,
        )?;
        Ok((bytes, "software"))
    }
}

/// Stateless JSON-RPC 2.0 MCP router operating on a `ProtocolContext`.
#[derive(Default)]
pub struct McpRouter;

impl McpRouter {
    /// Handles a raw JSON-RPC string. Returns `None` for notifications that expect no reply.
    pub fn handle_json(&self, ctx: &mut ProtocolContext<'_>, raw: &str) -> Option<String> {
        let req: Value = match serde_json::from_str(raw) {
            Ok(v) => v,
            Err(err) => {
                return Some(
                    json_rpc_error(Value::Null, -32700, format!("JSON 解析失败: {err}"))
                        .to_string(),
                );
            }
        };
        let resp = self.handle_value(ctx, &req)?;
        Some(resp.to_string())
    }

    /// Handles a parsed JSON-RPC object.
    pub fn handle_value(&self, ctx: &mut ProtocolContext<'_>, req: &Value) -> Option<Value> {
        let id = req.get("id").cloned();
        let method = match req.get("method").and_then(Value::as_str) {
            Some(m) => m,
            None => {
                return id.map(|id| json_rpc_error(id, -32600, "缺少 method 字段".into()));
            }
        };
        let params = req.get("params").cloned().unwrap_or(Value::Null);

        // JSON-RPC notifications (no `id`) receive no response.
        if method.starts_with("notifications/") || id.is_none() {
            return None;
        }
        let id = id.unwrap_or(Value::Null);

        let result = match method {
            "initialize" => {
                *ctx.version = params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .and_then(McpVersion::parse)
                    .unwrap_or_default();
                Ok(json!({
                "protocolVersion": ctx.version.as_str(),
                "capabilities": {
                    "tools": { "listChanged": false },
                    "resources": { "subscribe": false, "listChanged": false }
                },
                "serverInfo": {
                    "name": "arco-mcp",
                    "version": env!("CARGO_PKG_VERSION")
                }
                }))
            }
            "ping" => Ok(json!({})),
            "resources/list" => Ok(json!({
                "resources": [
                    {
                        "uri": "arcade://guide/spatial",
                        "name": "Arcaea Spatial & AFF Geometry Guide",
                        "description": "Exact Arcaea coordinate system (arc_x, arc_y, 4 lanes, sky line), easing curves, occlusion auditing, and ProposeOnly workflow.",
                        "mimeType": "text/markdown"
                    },
                    {
                        "uri": "arcade://guide/audio",
                        "name": "Audio-guided charting",
                        "description": "Listen to the source and staged hitsounds, inspect the spectrogram, and locate transients.",
                        "mimeType": "text/markdown"
                    },
                    {
                        "uri": "arcade://chart/summary",
                        "name": "Active Chart Summary",
                        "description": "Live JSON summary of the active chart, revision, permission mode, and pending proposal status.",
                        "mimeType": "application/json"
                    }
                ]
            })),
            "resources/read" => self.read_resource(ctx, &params),
            "tools/list" => Ok(json!({ "tools": tool_definitions() })),
            "tools/call" => self.call_tool(ctx, &params),
            other => Err((-32601, format!("未知 MCP 方法: {other}"))),
        };

        Some(match result {
            Ok(value) => json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": value
            }),
            Err((code, message)) => json_rpc_error(id, code, message),
        })
    }

    fn read_resource(
        &self,
        ctx: &ProtocolContext<'_>,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let uri = params
            .get("uri")
            .and_then(Value::as_str)
            .ok_or((-32602, "缺少 resource uri".into()))?;
        match uri {
            "arcade://guide/spatial" => Ok(json!({
                "contents": [{
                    "uri": uri,
                    "mimeType": "text/markdown",
                    "text": ARCAEA_SPATIAL_GUIDE
                }]
            })),
            "arcade://guide/audio" => Ok(json!({
                "contents": [{"uri": uri, "mimeType": "text/markdown", "text": audio::GUIDE}]
            })),
            "arcade://chart/summary" => {
                let summary = build_summary_json(ctx);
                Ok(json!({
                    "contents": [{
                        "uri": uri,
                        "mimeType": "application/json",
                        "text": serde_json::to_string_pretty(&summary).unwrap_or_default()
                    }]
                }))
            }
            other => Err((-32602, format!("未知资源 URI: {other}"))),
        }
    }

    fn call_tool(
        &self,
        ctx: &mut ProtocolContext<'_>,
        params: &Value,
    ) -> Result<Value, (i32, String)> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or((-32602, "缺少工具名 name".into()))?;
        let args = params
            .get("arguments")
            .cloned()
            .unwrap_or_else(|| json!({}));

        match self.dispatch_tool(ctx, name, &args) {
            Ok(tool_result) => Ok(tool_result),
            Err(message) => Ok(json!({
                "isError": true,
                "content": [{ "type": "text", "text": message }]
            })),
        }
    }

    fn dispatch_tool(
        &self,
        ctx: &mut ProtocolContext<'_>,
        name: &str,
        args: &Value,
    ) -> Result<Value, String> {
        match name {
            "audio_info" => tool_audio_info(ctx),
            "audio_clip" => tool_audio_clip(ctx, args),
            "audio_analyze_window" => tool_audio_analyze(ctx, args),
            "chart_summary" => Ok(text_json(&build_summary_json(ctx))),
            "chart_query" => tool_chart_query(ctx, args),
            "chart_diagnose" => tool_chart_diagnose(ctx),
            "spatial_slice" => tool_spatial_slice(ctx, args),
            "spatial_trajectory" => tool_spatial_trajectory(ctx, args),
            "spatial_occlusion" => tool_spatial_occlusion(ctx, args),
            "timeline_math" => tool_timeline_math(ctx, args),
            "viewport_capture_frame" => tool_capture_frame(ctx, args),
            "viewport_capture_strip" => tool_capture_strip(ctx, args),
            "viewport_capture_cross_section" => tool_capture_cross_section(ctx, args),
            "viewport_capture_orthographic" => tool_capture_orthographic(ctx, args),
            "viewport_seek" => tool_viewport_seek(ctx, args),
            "commands_list" => tool_commands_list(ctx),
            "lua_tools_list" => tool_lua_tools_list(ctx),
            "transaction_dry_run" => tool_transaction_dry_run(ctx, args),
            "transaction_propose" => tool_transaction_propose(ctx, args),
            "transaction_commit" => tool_transaction_commit(ctx, args),
            "proposal_status" => tool_proposal_status(ctx),
            "proposal_accept" => tool_proposal_accept(ctx),
            "proposal_reject" => tool_proposal_reject(ctx),
            "command_execute" => tool_command_execute(ctx, args),
            "lua_tool_run" => tool_lua_tool_run(ctx, args),
            "history_undo" => tool_history_undo(ctx),
            "history_redo" => tool_history_redo(ctx),
            other => Err(format!("未知工具: {other}")),
        }
    }
}

fn require_audio<'a>(ctx: &'a ProtocolContext<'_>) -> Result<&'a dyn AudioProvider, String> {
    ctx.audio.ok_or_else(|| {
        if ctx.audio_loading {
            "Audio is loading. Call audio_info once analysis has completed.".into()
        } else {
            "No audio loaded. Open a project with audio or use --audio <path>.".into()
        }
    })
}

fn tool_audio_info(ctx: &ProtocolContext<'_>) -> Result<Value, String> {
    match require_audio(ctx) {
        Ok(provider) => {
            let mut data = serde_json::to_value(provider.info(ctx.editor.chart()))
                .map_err(|e| e.to_string())?;
            data["loaded"] = json!(true);
            data["loading"] = json!(false);
            Ok(text_json(&data))
        }
        Err(error) => {
            let mut result = text_json(&json!({
                "loaded": false,
                "loading": ctx.audio_loading,
                "audio_offset_ms": ctx.editor.chart().audio_offset.0,
                "has_hitsounds": false,
                "has_spectrum": false,
                "error": error,
            }));
            result["isError"] = json!(true);
            Ok(result)
        }
    }
}

fn tool_audio_clip(ctx: &ProtocolContext<'_>, args: &Value) -> Result<Value, String> {
    let request = ClipRequest::parse(args)?;
    let provider = require_audio(ctx)?;
    let staged =
        if request.include_staging && (request.mix_hitsounds || request.include_spectrogram_png) {
            ctx.editor.engine().staged_chart()
        } else {
            None
        };
    let timeline = staged.map(|chart| Timeline::new(chart, ctx.base_bpm, ctx.speed_setting));
    let chart = staged.unwrap_or_else(|| ctx.editor.chart());
    let timeline = timeline.as_ref().unwrap_or(ctx.timeline);
    let pcm = provider.clip(chart, timeline, request)?;
    let wav = audio::encode_wav(&pcm)?;
    let native = *ctx.version == McpVersion::March2025;
    let (peak, rms) = audio::levels(&pcm.samples);
    let mut result = text_json(&json!({
        "start_ms": request.start_ms,
        "end_ms": request.end_ms,
        "sample_rate": pcm.sample_rate,
        "channels": pcm.channels,
        "frames": pcm.samples.len() / usize::from(pcm.channels),
        "bytes": wav.len(),
        "note_count": pcm.mixed_hitsounds,
        "rate": request.rate,
        "peak_db": peak,
        "rms_db": rms,
        "native_audio": native,
        "included_staging": staged.is_some(),
    }));
    let content = result["content"].as_array_mut().unwrap();
    let data = base64::engine::general_purpose::STANDARD;
    if native {
        content.push(json!({"type": "audio", "data": data.encode(wav), "mimeType": "audio/wav"}));
    }
    if request.include_spectrogram_png {
        let spectrum = provider.spectrum().ok_or("Audio spectrum is unavailable")?;
        let png = audio::spectrogram_png(
            spectrum,
            provider.spectrum_style(),
            provider.info(chart).source_offset_ms(),
            request,
            chart,
            timeline,
        )?;
        content.push(json!({"type": "image", "data": data.encode(png), "mimeType": "image/png"}));
    }
    Ok(result)
}

fn tool_audio_analyze(ctx: &ProtocolContext<'_>, args: &Value) -> Result<Value, String> {
    let request = AnalysisRequest::parse(args)?;
    let provider = require_audio(ctx)?;
    let spectrum = provider.spectrum().ok_or("Audio spectrum is unavailable")?;
    let chart = ctx.editor.chart();
    Ok(text_json(&request.analyze(
        spectrum,
        provider.info(chart).source_offset_ms(),
        chart,
        ctx.timeline,
        ctx.grid_density,
    )))
}

/// Runs a blocking line-delimited JSON-RPC 2.0 MCP loop on `reader` / `writer` (stdio).
pub fn run_stdio_loop<R: BufRead, W: Write>(
    ctx: &mut ProtocolContext<'_>,
    reader: R,
    mut writer: W,
) -> std::io::Result<()> {
    let router = McpRouter;
    for line in reader.lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(reply) = router.handle_json(ctx, trimmed) {
            writeln!(writer, "{reply}")?;
            writer.flush()?;
        }
    }
    Ok(())
}

fn json_rpc_error(id: Value, code: i32, message: String) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

fn text_json(value: &Value) -> Value {
    json!({
        "content": [{
            "type": "text",
            "text": serde_json::to_string_pretty(value).unwrap_or_default()
        }],
        "structuredContent": value
    })
}

fn image_and_text(png_bytes: &[u8], metadata: &Value) -> Value {
    let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes);
    json!({
        "content": [
            {
                "type": "image",
                "data": b64,
                "mimeType": "image/png"
            },
            {
                "type": "text",
                "text": serde_json::to_string_pretty(metadata).unwrap_or_default()
            }
        ]
    })
}

fn build_summary_json(ctx: &ProtocolContext<'_>) -> Value {
    let summary = ctx.editor.query().summary();
    let staging = ctx.editor.staging().map(|s| {
        json!({
            "label": s.label(),
            "source": s.source(),
            "op_count": s.operation_count(),
            "preview_notes": s.preview_notes().len(),
            "hidden_ids": s.hidden_ids().len(),
            "summary": s.summary(),
        })
    });
    json!({
        "document": ctx.document_label,
        "revision": ctx.editor.revision(),
        "permission_mode": ctx.permission.as_str(),
        "permission_label": ctx.permission.label_zh(),
        "current_time_ms": ctx.current_time.0,
        "camera_mode": camera_mode_name(*ctx.camera_mode),
        "grid_density": ctx.grid_density,
        "can_undo": ctx.editor.can_undo(),
        "can_redo": ctx.editor.can_redo(),
        "pending_proposal": staging,
        "chart": summary,
    })
}

fn tool_chart_query(ctx: &ProtocolContext<'_>, args: &Value) -> Result<Value, String> {
    let filter: NoteFilter = match args.get("filter") {
        Some(v) => serde_json::from_value(v.clone()).map_err(|e| format!("无效 filter: {e}"))?,
        None => {
            let mut f = NoteFilter::default();
            if let Some(s) = args.get("start_ms").and_then(Value::as_i64) {
                f.start_time = Some(ChartTimeMs(s));
            }
            if let Some(e) = args.get("end_ms").and_then(Value::as_i64) {
                f.end_time = Some(ChartTimeMs(e));
            }
            if let Some(g) = args.get("group_id") {
                if g.is_null() {
                    f.group = Some(None);
                } else if let Some(raw) = g.as_u64() {
                    f.group = Some(Some(TimingGroupId::from_raw(raw as usize)));
                }
            }
            if let Some(c) = args.get("color").and_then(Value::as_i64) {
                f.arc_color = Some(c as i32);
            }
            f
        }
    };
    let offset = args.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).min(500))
        .or(Some(200));
    let events = ctx.editor.query().query_events(&filter, offset, limit);
    Ok(text_json(&json!({
        "revision": ctx.editor.revision(),
        "count": events.len(),
        "events": events,
    })))
}

fn tool_chart_diagnose(ctx: &ProtocolContext<'_>) -> Result<Value, String> {
    let faults = scan_faults(ctx.editor.chart());
    Ok(text_json(&json!({
        "revision": ctx.editor.revision(),
        "fault_count": faults.len(),
        "faults": faults,
    })))
}

fn tool_spatial_slice(ctx: &ProtocolContext<'_>, args: &Value) -> Result<Value, String> {
    let time_ms = args
        .get("time_ms")
        .and_then(Value::as_i64)
        .unwrap_or(ctx.current_time.0);
    let window_ms = args.get("window_ms").and_then(Value::as_i64).unwrap_or(0);
    let slice = spatial_slice(
        ctx.editor.chart(),
        ctx.timeline,
        ChartTimeMs(time_ms),
        window_ms,
    );
    Ok(text_json(
        &serde_json::to_value(slice).map_err(|e| e.to_string())?,
    ))
}

fn tool_spatial_trajectory(ctx: &ProtocolContext<'_>, args: &Value) -> Result<Value, String> {
    let start_ms = args
        .get("start_ms")
        .and_then(Value::as_i64)
        .unwrap_or(ctx.current_time.0);
    let end_ms = args
        .get("end_ms")
        .and_then(Value::as_i64)
        .unwrap_or(start_ms + 2_000);
    let step_ms = args.get("step_ms").and_then(Value::as_i64).unwrap_or(100);
    let ids: Option<Vec<u64>> = args
        .get("ids")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(Value::as_u64).collect());
    let report = spatial_trajectory(
        ctx.editor.chart(),
        ctx.timeline,
        start_ms,
        end_ms,
        step_ms,
        ids.as_deref(),
    );
    Ok(text_json(
        &serde_json::to_value(report).map_err(|e| e.to_string())?,
    ))
}

fn parse_occlusion_speeds(
    value: Option<&Value>,
    current_speed_setting: u32,
) -> Result<Vec<f32>, String> {
    let Some(val) = value else {
        return Ok(DEFAULT_OCCLUSION_SPEEDS.to_vec());
    };
    match val {
        Value::Null => Ok(DEFAULT_OCCLUSION_SPEEDS.to_vec()),
        Value::String(s) if s.eq_ignore_ascii_case("current") => {
            Ok(vec![setting_to_speed(current_speed_setting)])
        }
        Value::String(s) if s.eq_ignore_ascii_case("default") => {
            Ok(DEFAULT_OCCLUSION_SPEEDS.to_vec())
        }
        Value::Number(n) => {
            let s = n.as_f64().ok_or("无效流速值")? as f32;
            Ok(vec![s.clamp(1.0, 6.5)])
        }
        Value::Array(arr) => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                let s = item
                    .as_f64()
                    .ok_or("speeds 数组中的每一项都必须是 1.0..=6.5 的数字")?
                    as f32;
                out.push(s.clamp(1.0, 6.5));
            }
            if out.is_empty() {
                Ok(DEFAULT_OCCLUSION_SPEEDS.to_vec())
            } else {
                Ok(out)
            }
        }
        _ => Err("speeds 参数格式无效（可传入如 [3.5, 4.5, 5.5]、单个数字或 \"current\"）".into()),
    }
}

fn tool_spatial_occlusion(ctx: &ProtocolContext<'_>, args: &Value) -> Result<Value, String> {
    let start_ms = args
        .get("start_ms")
        .and_then(Value::as_i64)
        .unwrap_or(ctx.current_time.0);
    let end_ms = args
        .get("end_ms")
        .and_then(Value::as_i64)
        .unwrap_or(start_ms + 3_000);
    let step_ms = args.get("step_ms").and_then(Value::as_i64).unwrap_or(50);
    let camera_mode = match args.get("camera_mode").and_then(Value::as_str) {
        Some(mode) => parse_camera_mode(mode)?,
        None => CameraMode::Gameplay,
    };
    let min_ratio = args
        .get("min_covered_ratio")
        .and_then(Value::as_f64)
        .unwrap_or(0.15) as f32;
    let min_duration_ms = args
        .get("min_duration_ms")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let include_void = args
        .get("include_void_occluders")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let include_staging = args
        .get("include_staging")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let speeds = parse_occlusion_speeds(args.get("speeds"), ctx.speed_setting)?;
    let aspects = parse_occlusion_aspects(args.get("aspect").and_then(Value::as_str))?;
    let draft = include_staging.then(|| ctx.editor.preview()).flatten();
    let staged_timeline = include_staging
        .then(|| ctx.editor.staging())
        .flatten()
        .map(|overlay| {
            Timeline::new(overlay.preview_chart(), ctx.base_bpm, ctx.speed_setting)
                .with_render_chart(ctx.editor.chart())
        });
    let timeline = staged_timeline.as_ref().unwrap_or(ctx.timeline);
    let report = analyze_occlusion_multi_speed(
        ctx.editor.chart(),
        timeline,
        ctx.base_bpm,
        ctx.speed_setting,
        draft,
        start_ms,
        end_ms,
        step_ms,
        camera_mode,
        min_ratio,
        min_duration_ms,
        include_void,
        &speeds,
        &aspects,
    );
    Ok(text_json(
        &serde_json::to_value(report).map_err(|e| e.to_string())?,
    ))
}

fn tool_timeline_math(ctx: &ProtocolContext<'_>, args: &Value) -> Result<Value, String> {
    let op = args
        .get("op")
        .and_then(Value::as_str)
        .ok_or("缺少 op 参数（beat_to_ms / ms_to_beat / snap_time / arc_sample / lane_to_arc_x / arc_x_to_lane / ease_eval）")?;
    let group = args
        .get("group_id")
        .and_then(Value::as_u64)
        .map(|raw| TimingGroupId::from_raw(raw as usize));

    let out = match op {
        "beat_to_ms" => {
            let beat = args
                .get("beat")
                .and_then(Value::as_f64)
                .ok_or("缺少 beat 参数")?;
            let ms = beat_to_ms(ctx.editor.chart(), group, beat);
            json!({ "op": op, "beat": beat, "time_ms": ms })
        }
        "ms_to_beat" => {
            let ms = args
                .get("time_ms")
                .and_then(Value::as_i64)
                .ok_or("缺少 time_ms 参数")?;
            let beat = ms_to_beat(ctx.editor.chart(), group, ms);
            json!({ "op": op, "time_ms": ms, "beat": beat })
        }
        "snap_time" => {
            let ms = args
                .get("time_ms")
                .and_then(Value::as_i64)
                .ok_or("缺少 time_ms 参数")?;
            let density = args
                .get("density")
                .and_then(Value::as_f64)
                .unwrap_or(f64::from(ctx.grid_density)) as f32;
            let snapped = snap_time(ctx.timeline, group, ms, density);
            json!({ "op": op, "input_ms": ms, "density": density, "snapped_ms": snapped })
        }
        "arc_sample" => {
            let id = args
                .get("id")
                .and_then(Value::as_u64)
                .ok_or("缺少 Arc 事件 id")?;
            let ms = args
                .get("time_ms")
                .and_then(Value::as_i64)
                .unwrap_or(ctx.current_time.0);
            sample_arc(ctx.editor.chart(), EventId::from_raw(id), ms)?
        }
        "lane_to_arc_x" => {
            let lane = args
                .get("lane")
                .and_then(Value::as_f64)
                .ok_or("缺少 lane 参数")? as f32;
            json!({ "op": op, "lane": lane, "arc_x": lane_to_arc_x(lane) })
        }
        "arc_x_to_lane" => {
            let arc_x = args
                .get("arc_x")
                .and_then(Value::as_f64)
                .ok_or("缺少 arc_x 参数")? as f32;
            json!({ "op": op, "arc_x": arc_x, "lane": arc_x_to_lane(arc_x) })
        }
        "ease_eval" => {
            let ease = args
                .get("ease")
                .and_then(Value::as_str)
                .ok_or("缺少 ease 名称")?;
            let t = args.get("t").and_then(Value::as_f64).ok_or("缺少 t 参数")?;
            let v = eval_ease(ease, t)?;
            json!({ "op": op, "ease": ease, "t": t, "value": v })
        }
        other => return Err(format!("未知 timeline_math op: {other}")),
    };
    Ok(text_json(&out))
}

fn tool_capture_frame(ctx: &mut ProtocolContext<'_>, args: &Value) -> Result<Value, String> {
    let time_ms = args
        .get("time_ms")
        .and_then(Value::as_i64)
        .unwrap_or(ctx.current_time.0);
    let camera_mode = match args.get("camera_mode").and_then(Value::as_str) {
        Some(m) => parse_camera_mode(m)?,
        None => *ctx.camera_mode,
    };
    let width = args.get("width").and_then(Value::as_u64).unwrap_or(640) as u32;
    let height = args.get("height").and_then(Value::as_u64).unwrap_or(360) as u32;
    let include_staging = args
        .get("include_staging")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let (png, backend) = ctx.capture_3d_png(
        ChartTimeMs(time_ms),
        camera_mode,
        width,
        height,
        include_staging,
    )?;
    let meta = json!({
        "view": "3d",
        "backend": backend,
        "camera_mode": camera_mode_name(camera_mode),
        "time_ms": time_ms,
        "width": width,
        "height": height,
        "include_staging": include_staging,
        "has_staging": ctx.editor.staging().is_some(),
    });
    Ok(image_and_text(&png, &meta))
}

fn tool_capture_cross_section(ctx: &ProtocolContext<'_>, args: &Value) -> Result<Value, String> {
    let time_ms = args
        .get("time_ms")
        .and_then(Value::as_i64)
        .unwrap_or(ctx.current_time.0);
    let window_ms = args.get("window_ms").and_then(Value::as_i64).unwrap_or(250);
    let width = args.get("width").and_then(Value::as_u64).unwrap_or(640) as u32;
    let height = args.get("height").and_then(Value::as_u64).unwrap_or(420) as u32;
    let include_staging = args
        .get("include_staging")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let draft = include_staging.then(|| ctx.editor.preview()).flatten();
    let png = render_cross_section_png(
        ctx.editor.chart(),
        draft,
        ChartTimeMs(time_ms),
        window_ms,
        width,
        height,
    )?;
    let meta = json!({
        "view": "cross_section",
        "time_ms": time_ms,
        "window_ms": window_ms,
        "width": width,
        "height": height,
        "include_staging": include_staging,
    });
    Ok(image_and_text(&png, &meta))
}

fn tool_capture_orthographic(ctx: &ProtocolContext<'_>, args: &Value) -> Result<Value, String> {
    let start_ms = args
        .get("start_ms")
        .and_then(Value::as_i64)
        .unwrap_or(ctx.current_time.0);
    let end_ms = args
        .get("end_ms")
        .and_then(Value::as_i64)
        .unwrap_or(start_ms + 2_000);
    let width = args.get("width").and_then(Value::as_u64).unwrap_or(520) as u32;
    let height = args.get("height").and_then(Value::as_u64).unwrap_or(720) as u32;
    let include_staging = args
        .get("include_staging")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let draft = include_staging.then(|| ctx.editor.preview()).flatten();
    let png = render_orthographic_png(
        ctx.editor.chart(),
        ctx.timeline,
        draft,
        start_ms,
        end_ms,
        width,
        height,
    )?;
    let meta = json!({
        "view": "orthographic_top",
        "start_ms": start_ms,
        "end_ms": end_ms,
        "width": width,
        "height": height,
        "include_staging": include_staging,
    });
    Ok(image_and_text(&png, &meta))
}

fn tool_capture_strip(ctx: &mut ProtocolContext<'_>, args: &Value) -> Result<Value, String> {
    let view = args.get("view").and_then(Value::as_str).unwrap_or("3d");
    let camera_mode = match args.get("camera_mode").and_then(Value::as_str) {
        Some(m) => parse_camera_mode(m)?,
        None => *ctx.camera_mode,
    };
    let include_staging = args
        .get("include_staging")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let tile_w = args
        .get("tile_width")
        .and_then(Value::as_u64)
        .unwrap_or(400) as u32;
    let tile_h = args
        .get("tile_height")
        .and_then(Value::as_u64)
        .unwrap_or(240) as u32;

    let times: Vec<i64> = if let Some(arr) = args.get("times").and_then(Value::as_array) {
        arr.iter().filter_map(Value::as_i64).take(8).collect()
    } else {
        let start = args
            .get("start_ms")
            .and_then(Value::as_i64)
            .unwrap_or(ctx.current_time.0);
        let end = args
            .get("end_ms")
            .and_then(Value::as_i64)
            .unwrap_or(start + 1_500);
        let count = args
            .get("frames")
            .and_then(Value::as_u64)
            .unwrap_or(4)
            .clamp(2, 8) as usize;
        (0..count)
            .map(|i| start + ((end - start) * i as i64) / (count as i64 - 1))
            .collect()
    };
    if times.is_empty() {
        return Err("未提供有效采样时刻".into());
    }
    let columns = args
        .get("columns")
        .and_then(Value::as_u64)
        .unwrap_or(2)
        .clamp(1, 4) as usize;

    let mut tiles = Vec::with_capacity(times.len());
    for &t in &times {
        let bytes = if view == "cross_section" {
            let draft = include_staging.then(|| ctx.editor.preview()).flatten();
            render_cross_section_png(
                ctx.editor.chart(),
                draft,
                ChartTimeMs(t),
                180,
                tile_w,
                tile_h,
            )?
        } else {
            ctx.capture_3d_png(ChartTimeMs(t), camera_mode, tile_w, tile_h, include_staging)?
                .0
        };
        tiles.push((format!("T={}MS", t), bytes));
    }
    let strip = compose_strip_png(&tiles, columns)?;
    let meta = json!({
        "view": format!("strip:{view}"),
        "camera_mode": camera_mode_name(camera_mode),
        "times_ms": times,
        "columns": columns,
    });
    Ok(image_and_text(&strip, &meta))
}

fn tool_viewport_seek(ctx: &mut ProtocolContext<'_>, args: &Value) -> Result<Value, String> {
    if let Some(t) = args.get("time_ms").and_then(Value::as_i64) {
        *ctx.current_time = ChartTimeMs(t);
        ctx.dirty = true;
    }
    if let Some(mode_str) = args.get("camera_mode").and_then(Value::as_str) {
        *ctx.camera_mode = parse_camera_mode(mode_str)?;
        ctx.dirty = true;
    }
    Ok(text_json(&json!({
        "current_time_ms": ctx.current_time.0,
        "camera_mode": camera_mode_name(*ctx.camera_mode),
    })))
}

fn tool_commands_list(ctx: &ProtocolContext<'_>) -> Result<Value, String> {
    let list: Vec<_> = ctx.commands.descriptors().into_iter().cloned().collect();
    Ok(text_json(&json!({
        "count": list.len(),
        "commands": list,
    })))
}

fn tool_lua_tools_list(ctx: &ProtocolContext<'_>) -> Result<Value, String> {
    let list: Vec<_> = ctx
        .scripts
        .tools()
        .into_iter()
        .map(|t| {
            let (kind, params) = match &t.kind {
                arco_script::ScriptToolKind::Quick => ("quick", json!([])),
                arco_script::ScriptToolKind::Parameterized(specs) => (
                    "parameterized",
                    serde_json::to_value(specs).unwrap_or(json!([])),
                ),
                arco_script::ScriptToolKind::AsyncEditing(steps) => {
                    ("async_editing", json!({ "step_count": steps.len() }))
                }
            };
            json!({
                "id": t.id.as_str(),
                "name": t.name,
                "source": t.source_name,
                "kind": kind,
                "params": params,
            })
        })
        .collect();
    Ok(text_json(&json!({
        "count": list.len(),
        "tools": list,
    })))
}

fn parse_transaction(args: &Value, default_label: &str) -> Result<Transaction, String> {
    let label = args
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or(default_label)
        .to_owned();
    let ops_val = args
        .get("ops")
        .ok_or("缺少 ops 数组（ChartOp 列表）")?
        .clone();
    let ops: Vec<ChartOp> =
        serde_json::from_value(ops_val).map_err(|e| format!("ops 反序列化失败: {e}"))?;
    let mut tx = Transaction::new(label).with_origin(EditOrigin::Agent("mcp".into()));
    tx.ops = ops;
    if let Some(rev) = args.get("expected_revision").and_then(Value::as_u64) {
        tx = tx.with_expected_revision(rev);
    }
    Ok(tx)
}

fn tool_transaction_dry_run(ctx: &ProtocolContext<'_>, args: &Value) -> Result<Value, String> {
    let tx = parse_transaction(args, "AI Dry Run")?;
    let report = ctx
        .editor
        .dry_run_transaction(&tx)
        .map_err(|e| e.to_string())?;
    Ok(text_json(
        &serde_json::to_value(report).map_err(|e| e.to_string())?,
    ))
}

fn tool_transaction_propose(ctx: &mut ProtocolContext<'_>, args: &Value) -> Result<Value, String> {
    if !ctx.permission.can_propose() {
        return Err(format!(
            "当前 Agent 权限为 {}（只读），禁止提交或提案修改。请提示用户在桌面端切换到 propose 或 full 模式。",
            ctx.permission.as_str()
        ));
    }
    let tx = parse_transaction(args, "AI 提案")?;
    let label = tx.label.clone();
    let summary = ctx
        .editor
        .propose_transaction(
            StagingSource::AgentProposal {
                proposal_id: format!("mcp-rev-{}", ctx.editor.revision()),
                summary: label.clone(),
            },
            tx,
        )
        .map_err(|e| e.to_string())?;
    ctx.dirty = true;
    ctx.notice = Some(format!(
        "AI 已提交预览提案 · {label}（右键菜单或命令可接受/拒绝）"
    ));
    Ok(text_json(&json!({
        "status": "staged_for_review",
        "permission_mode": ctx.permission.as_str(),
        "proposal": summary,
    })))
}

fn tool_transaction_commit(ctx: &mut ProtocolContext<'_>, args: &Value) -> Result<Value, String> {
    if !ctx.permission.can_commit() {
        return Err(format!(
            "当前 Agent 权限为 {}，不允许直接写入谱面。请改用 transaction_propose 生成幽灵预览提案供用户审核，或让用户通过 `agent-mode full` 切换到直接编辑模式。",
            ctx.permission.as_str()
        ));
    }
    let tx = parse_transaction(args, "AI 编辑")?;
    let label = tx.label.clone();
    let change = ctx
        .editor
        .commit_transaction(tx)
        .map_err(|e| e.to_string())?;
    ctx.apply_change_to_timeline(&change);
    ctx.notice = Some(format!("AI 已写入谱面 · {label}（Ctrl+Z 可一步撤销）"));
    Ok(text_json(&json!({
        "status": "committed",
        "change": change,
    })))
}

fn tool_proposal_status(ctx: &ProtocolContext<'_>) -> Result<Value, String> {
    let status = ctx.editor.staging().map(|s| {
        json!({
            "active": true,
            "label": s.label(),
            "source": s.source(),
            "op_count": s.operation_count(),
            "summary": s.summary(),
        })
    });
    Ok(text_json(
        &status.unwrap_or_else(|| json!({ "active": false })),
    ))
}

fn tool_proposal_accept(ctx: &mut ProtocolContext<'_>) -> Result<Value, String> {
    if !ctx.permission.can_commit() {
        return Err(format!(
            "当前 Agent 权限为 {}，AI 不能自行批准提案；请等待用户在界面中确认接受，或切换为 full_edit 模式。",
            ctx.permission.as_str()
        ));
    }
    let change = ctx.editor.accept_proposal().map_err(|e| e.to_string())?;
    ctx.apply_change_to_timeline(&change);
    ctx.notice = Some("已应用待审提案".into());
    Ok(text_json(&json!({
        "status": "accepted",
        "change": change,
    })))
}

fn tool_proposal_reject(ctx: &mut ProtocolContext<'_>) -> Result<Value, String> {
    if !ctx.permission.can_propose() {
        return Err("当前 Agent 权限为只读，无法操作提案".into());
    }
    let removed = ctx.editor.reject_proposal();
    if removed {
        ctx.dirty = true;
        ctx.notice = Some("已清除待审提案".into());
    }
    Ok(text_json(&json!({ "rejected": removed })))
}

fn tool_command_execute(ctx: &mut ProtocolContext<'_>, args: &Value) -> Result<Value, String> {
    let id_str = args
        .get("id")
        .and_then(Value::as_str)
        .ok_or("缺少命令 id")?;
    let id = CommandId::new(id_str);
    let desc = ctx
        .commands
        .descriptor(&id)
        .ok_or_else(|| format!("未注册命令: {id_str}"))?;
    if desc.mutates_chart && !ctx.permission.can_commit() {
        return Err(format!(
            "命令 `{id_str}` 会直接修改谱面，当前权限为 {}。请改用 transaction_propose 或切换到 full_edit 模式。",
            ctx.permission.as_str()
        ));
    }
    let target: TargetSelector = match args.get("target") {
        Some(v) => serde_json::from_value(v.clone()).map_err(|e| format!("无效 target: {e}"))?,
        None => TargetSelector::Selection,
    };
    let cmd_args = parse_command_args(args.get("args"));
    let invocation = CommandInvocation::new(id)
        .with_target(target)
        .with_origin(EditOrigin::Agent("mcp".into()));
    let invocation = CommandInvocation {
        args: cmd_args,
        ..invocation
    };
    let outcome = {
        let mut exec_ctx = CommandExecContext {
            editor: ctx.editor,
            timeline: Some(ctx.timeline),
            grid_enabled: ctx.grid_density > 0.0,
            grid_density: ctx.grid_density,
            current_time: *ctx.current_time,
        };
        ctx.commands
            .execute(&invocation, &mut exec_ctx)
            .map_err(|e| e.to_string())?
    };
    if let Some(change) = &outcome.change {
        ctx.apply_change_to_timeline(change);
    }
    Ok(text_json(
        &serde_json::to_value(outcome).map_err(|e| e.to_string())?,
    ))
}

fn tool_lua_tool_run(ctx: &mut ProtocolContext<'_>, args: &Value) -> Result<Value, String> {
    if !ctx.permission.can_propose() {
        return Err("当前 Agent 权限为只读，无法运行修改类 Lua 脚本".into());
    }
    let target = args
        .get("id")
        .and_then(Value::as_str)
        .ok_or("缺少 Lua 工具 id 或名称")?;
    let tool = ctx
        .scripts
        .tools()
        .into_iter()
        .find(|t| t.id.as_str() == target || t.name == target)
        .ok_or_else(|| format!("未找到 Lua 工具: {target}"))?;

    let requested_mode = args
        .get("mode")
        .and_then(Value::as_str)
        .unwrap_or("preview");
    let exec_mode = match requested_mode {
        "preview" | "propose" => ExecutionMode::Preview,
        "commit" => {
            if !ctx.permission.can_commit() {
                return Err(format!(
                    "当前权限为 {}，Lua 脚本仅允许以 mode=\"preview\" 生成提案预览；如需直接写入请切换到 full_edit。",
                    ctx.permission.as_str()
                ));
            }
            ExecutionMode::Commit
        }
        other => {
            return Err(format!(
                "无效 Lua 执行模式: {other}（可选 preview / commit）"
            ));
        }
    };

    let cmd_args = parse_command_args(args.get("args"));
    let outcome = ctx
        .scripts
        .run_tool(
            &tool.id,
            ctx.editor,
            &cmd_args,
            *ctx.current_time,
            ctx.grid_density,
            ctx.base_bpm,
            ctx.speed_setting,
            false,
            exec_mode,
        )
        .map_err(|e| e.to_string())?;

    let (change, proposal, prompt_started) = match &outcome.effect {
        ScriptEffect::Committed(change) => {
            ctx.apply_change_to_timeline(change);
            (Some(change), None, false)
        }
        ScriptEffect::Proposed(proposal) => {
            ctx.dirty = true;
            ctx.notice = Some(format!("AI 已通过 Lua 预览提案 · {}", tool.name));
            (None, Some(proposal), false)
        }
        ScriptEffect::AwaitingPrompt => (None, None, true),
        ScriptEffect::None => (None, None, false),
    };
    Ok(text_json(&json!({
        "tool_id": tool.id.as_str(),
        "tool_name": tool.name,
        "mode": requested_mode,
        "change": change,
        "proposal": proposal,
        "prompt_started": prompt_started,
        "logs": outcome.logs,
    })))
}

fn tool_history_undo(ctx: &mut ProtocolContext<'_>) -> Result<Value, String> {
    if !ctx.permission.can_commit() {
        return Err("仅 full_edit 模式下允许 AI 执行撤销".into());
    }
    if !ctx.editor.can_undo() {
        return Err("没有可撤销的历史记录".into());
    }
    let _ = ctx.editor.take_changes();
    ctx.editor.undo();
    let changes = ctx.editor.take_changes();
    for change in &changes {
        ctx.apply_change_to_timeline(change);
    }
    Ok(text_json(&json!({ "undone": true, "changes": changes })))
}

fn tool_history_redo(ctx: &mut ProtocolContext<'_>) -> Result<Value, String> {
    if !ctx.permission.can_commit() {
        return Err("仅 full_edit 模式下允许 AI 执行重做".into());
    }
    if !ctx.editor.can_redo() {
        return Err("没有可重做的历史记录".into());
    }
    let _ = ctx.editor.take_changes();
    ctx.editor.redo();
    let changes = ctx.editor.take_changes();
    for change in &changes {
        ctx.apply_change_to_timeline(change);
    }
    Ok(text_json(&json!({ "redone": true, "changes": changes })))
}

fn parse_command_args(value: Option<&Value>) -> CommandArgs {
    let mut map = CommandArgs::new();
    let Some(obj) = value.and_then(Value::as_object) else {
        return map;
    };
    for (k, v) in obj {
        map.insert(k.clone(), json_to_param(v));
    }
    map
}

fn json_to_param(v: &Value) -> ParamValue {
    match v {
        Value::Null => ParamValue::Null,
        Value::Bool(b) => ParamValue::Bool(*b),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                ParamValue::Int(i)
            } else {
                ParamValue::Float(n.as_f64().unwrap_or(0.0))
            }
        }
        Value::String(s) => ParamValue::String(s.clone()),
        Value::Array(arr) => {
            if arr.len() == 2
                && let (Some(x), Some(y)) = (arr[0].as_f64(), arr[1].as_f64())
            {
                return ParamValue::Position([x as f32, y as f32]);
            }
            ParamValue::List(arr.iter().map(json_to_param).collect())
        }
        Value::Object(_) => ParamValue::String(v.to_string()),
    }
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "audio_info",
            "annotations": { "readOnlyHint": true },
            "description": "Get the source, sample rate, channels, duration, chart/global offsets, and availability of hitsounds and analysis.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "audio_clip",
            "annotations": { "readOnlyHint": true },
            "description": "Listen to a chart-time window of up to 30 seconds. Optionally mix the current or staged chart's hitsounds and attach a beat- and note-marked spectrogram.",
            "inputSchema": { "type": "object", "required": ["start_ms", "end_ms"], "properties": {
                "start_ms": { "type": "integer" }, "end_ms": { "type": "integer" },
                "mix_hitsounds": { "type": "boolean", "default": false },
                "include_staging": { "type": "boolean", "default": true },
                "music_gain": { "type": "number", "minimum": 0, "maximum": 3, "default": 0.85 },
                "hitsound_gain": { "type": "number", "minimum": 0, "maximum": 3, "default": 0.8 },
                "rate": { "type": "number", "enum": [0.5, 0.75, 1.0], "default": 1.0 },
                "sample_rate": { "type": "integer", "minimum": 8000, "maximum": 48000, "default": 16000 },
                "mono": { "type": "boolean", "default": true },
                "include_spectrogram_png": { "type": "boolean", "default": false }
            } }
        },
        {
            "name": "audio_analyze_window",
            "annotations": { "readOnlyHint": true },
            "description": "Locate transient onsets in a chart-time window of up to 30 seconds, with frequency band ratios, beat snap candidates, and signed nearest-note offsets.",
            "inputSchema": { "type": "object", "required": ["start_ms", "end_ms"], "properties": {
                "start_ms": { "type": "integer" }, "end_ms": { "type": "integer" },
                "sensitivity": { "type": "number", "minimum": 0.1, "maximum": 4, "default": 1 },
                "snap_subdivision": { "type": "integer", "minimum": 1, "maximum": 64 }
            } }
        },
        {
            "name": "chart_summary",
            "description": "Get chart overview: note counts, timing groups, revision, current Agent permission mode (read_only / propose_only / full_edit), playhead time, and pending proposal status.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "chart_query",
            "description": "Query chart events by time range, timing group, color, or full NoteFilter.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "start_ms": { "type": "integer" },
                    "end_ms": { "type": "integer" },
                    "group_id": { "type": ["integer", "null"] },
                    "color": { "type": "integer" },
                    "offset": { "type": "integer" },
                    "limit": { "type": "integer" }
                }
            }
        },
        {
            "name": "chart_diagnose",
            "description": "Run Arcade-Plus 7-class AFF chart fault diagnostics (overlapping notes, invalid arcs, zero-length holds, out-of-range lanes/arctaps, etc.).",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "spatial_slice",
            "description": "Compute unified Arcaea spatial positions (arc_x, arc_y, 3D world_pos, lane_hint) for all notes active at time_ms (±window_ms), plus simultaneous pairwise distances.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "time_ms": { "type": "integer" },
                    "window_ms": { "type": "integer", "default": 0 }
                }
            }
        },
        {
            "name": "spatial_trajectory",
            "description": "Sample spatial (arc_x, arc_y, world_pos) trajectories of arcs across [start_ms, end_ms] at step_ms intervals. Ideal for verifying geometry, void-arc art, and animations.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "start_ms": { "type": "integer" },
                    "end_ms": { "type": "integer" },
                    "step_ms": { "type": "integer", "default": 100 },
                    "ids": { "type": "array", "items": { "type": "integer" } }
                }
            }
        },
        {
            "name": "spatial_occlusion",
            "description": "Detect dynamic 3D camera-projected visual occlusion (物件遮挡) across multiple player note speeds (defaults to [3.5, 4.5, 5.5]) and optional 16:9 / 4:3 aspects. Tracks continuous occlusion duration, final_clear_lead_ms (remaining reaction time after emerging), visible approach ratio, and cross-speed sensitivity (all_speeds / low_speed_only / high_speed_only / speed_specific).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "start_ms": { "type": "integer" },
                    "end_ms": { "type": "integer" },
                    "step_ms": { "type": "integer", "default": 50 },
                    "speeds": {
                        "description": "Player note speeds (1.0..=6.5) to sweep, e.g. [3.5, 4.5, 5.5], a single number, or \"current\". Defaults to [3.5, 4.5, 5.5].",
                        "oneOf": [
                            { "type": "array", "items": { "type": "number" } },
                            { "type": "number" },
                            { "type": "string", "enum": ["current", "default"] }
                        ]
                    },
                    "aspect": { "type": "string", "enum": ["16:9", "4:3", "both"], "default": "16:9" },
                    "camera_mode": { "type": "string", "enum": ["gameplay", "overhead", "side"], "default": "gameplay" },
                    "min_covered_ratio": { "type": "number", "default": 0.15 },
                    "min_duration_ms": { "type": "integer", "default": 0 },
                    "include_void_occluders": { "type": "boolean", "default": true },
                    "include_staging": { "type": "boolean", "default": true }
                }
            }
        },
        {
            "name": "timeline_math",
            "description": "Exact Arcaea timing and geometry calculator: beat_to_ms, ms_to_beat, snap_time, arc_sample, lane_to_arc_x, arc_x_to_lane, ease_eval.",
            "inputSchema": {
                "type": "object",
                "required": ["op"],
                "properties": {
                    "op": { "type": "string", "enum": ["beat_to_ms", "ms_to_beat", "snap_time", "arc_sample", "lane_to_arc_x", "arc_x_to_lane", "ease_eval"] },
                    "beat": { "type": "number" },
                    "time_ms": { "type": "integer" },
                    "density": { "type": "number" },
                    "group_id": { "type": "integer" },
                    "id": { "type": "integer" },
                    "lane": { "type": "number" },
                    "arc_x": { "type": "number" },
                    "ease": { "type": "string" },
                    "t": { "type": "number" }
                }
            }
        },
        {
            "name": "viewport_capture_frame",
            "description": "Capture a 3D preview PNG at time_ms in gameplay (perspective), overhead (ortho top), or side (ortho side) view. Uses live Vulkan GPU in desktop mode and software Playfield projection in headless mode.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "time_ms": { "type": "integer" },
                    "camera_mode": { "type": "string", "enum": ["gameplay", "overhead", "side"] },
                    "width": { "type": "integer", "default": 640 },
                    "height": { "type": "integer", "default": 360 },
                    "include_staging": { "type": "boolean", "default": true }
                }
            }
        },
        {
            "name": "viewport_capture_strip",
            "description": "Capture a multi-frame tiled PNG strip across [start_ms, end_ms] (or explicit times array) to inspect animations, arc shapes, or occlusion progression in one image.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "start_ms": { "type": "integer" },
                    "end_ms": { "type": "integer" },
                    "frames": { "type": "integer", "default": 4 },
                    "times": { "type": "array", "items": { "type": "integer" } },
                    "columns": { "type": "integer", "default": 2 },
                    "view": { "type": "string", "enum": ["3d", "cross_section"], "default": "3d" },
                    "camera_mode": { "type": "string", "enum": ["gameplay", "overhead", "side"] },
                    "tile_width": { "type": "integer", "default": 400 },
                    "tile_height": { "type": "integer", "default": 240 },
                    "include_staging": { "type": "boolean", "default": true }
                }
            }
        },
        {
            "name": "viewport_capture_cross_section",
            "description": "Render a crisp 2D frontal (X, Y) cross-section PNG at time_ms showing the 4 ground lanes, sky input line (Y=1.0), active notes, ±window_ms arc trails, and staging Ghost highlights.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "time_ms": { "type": "integer" },
                    "window_ms": { "type": "integer", "default": 250 },
                    "width": { "type": "integer", "default": 640 },
                    "height": { "type": "integer", "default": 420 },
                    "include_staging": { "type": "boolean", "default": true }
                }
            }
        },
        {
            "name": "viewport_capture_orthographic",
            "description": "Render a distortion-free 2D top-down (X, time) orthographic chart strip PNG across [start_ms, end_ms] with beatlines, 4 lane columns, arcs, arctaps, and staging Ghost highlights.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "start_ms": { "type": "integer" },
                    "end_ms": { "type": "integer" },
                    "width": { "type": "integer", "default": 520 },
                    "height": { "type": "integer", "default": 720 },
                    "include_staging": { "type": "boolean", "default": true }
                }
            }
        },
        {
            "name": "viewport_seek",
            "description": "Move editor playhead to time_ms and optionally switch camera_mode.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "time_ms": { "type": "integer" },
                    "camera_mode": { "type": "string", "enum": ["gameplay", "overhead", "side"] }
                }
            }
        },
        {
            "name": "commands_list",
            "description": "List all registered CommandRegistry commands and their parameter schemas.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "lua_tools_list",
            "description": "List all loaded ExternalTools/*.lua script tools and their parameter definitions.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "transaction_dry_run",
            "description": "Validate a batch of ChartOp mutations without modifying the chart, returning diff summary and any new AFF faults.",
            "inputSchema": {
                "type": "object",
                "required": ["ops"],
                "properties": {
                    "label": { "type": "string" },
                    "expected_revision": { "type": "integer" },
                    "ops": { "type": "array", "items": { "type": "object" } }
                }
            }
        },
        {
            "name": "transaction_propose",
            "description": "Stage a batch of ChartOp mutations into StagingOverlay (Ghost preview in 3D, cross-section, and orthographic views) for user review. Works in ProposeOnly (default) and FullEdit modes.",
            "inputSchema": {
                "type": "object",
                "required": ["ops"],
                "properties": {
                    "label": { "type": "string" },
                    "expected_revision": { "type": "integer" },
                    "ops": { "type": "array", "items": { "type": "object" } }
                }
            }
        },
        {
            "name": "transaction_commit",
            "description": "Directly commit a batch of ChartOp mutations as one Undo step. Requires FullEdit permission mode.",
            "inputSchema": {
                "type": "object",
                "required": ["ops"],
                "properties": {
                    "label": { "type": "string" },
                    "expected_revision": { "type": "integer" },
                    "ops": { "type": "array", "items": { "type": "object" } }
                }
            }
        },
        {
            "name": "proposal_status",
            "description": "Check whether a StagingOverlay Ghost proposal is currently active.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "proposal_accept",
            "description": "Commit the active StagingOverlay proposal. Requires FullEdit mode (in ProposeOnly mode only the user may accept).",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "proposal_reject",
            "description": "Discard the active StagingOverlay proposal.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "command_execute",
            "description": "Execute a registered CommandRegistry command with explicit TargetSelector and args.",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "target": { "type": "object" },
                    "args": { "type": "object" }
                }
            }
        },
        {
            "name": "lua_tool_run",
            "description": "Run a loaded ExternalTools Lua script tool. Defaults to mode='preview' (Ghost StagingOverlay); mode='commit' requires FullEdit.",
            "inputSchema": {
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "mode": { "type": "string", "enum": ["preview", "commit"], "default": "preview" },
                    "args": { "type": "object" }
                }
            }
        },
        {
            "name": "history_undo",
            "description": "Undo the last chart transaction (FullEdit mode only).",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "history_redo",
            "description": "Redo the last undone chart transaction (FullEdit mode only).",
            "inputSchema": { "type": "object", "properties": {} }
        }
    ])
}
