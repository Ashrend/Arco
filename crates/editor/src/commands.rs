use std::collections::{BTreeMap, HashSet};

use arco_chart::{
    ArcCurve, ArcLineType, ChartTimeMs, EntityLocator, EventId, EventKind, GroundLane, Timing,
    TimingGroupAttributes, TimingGroupId,
};
use arco_playback::Timeline;

use crate::{
    ChangeSet, EditOrigin, Editor, EngineError, EngineErrorKind, EventPatch, NoteFilter,
    ReselectField, Tool, Transaction, TransferMode,
    batch::{mirror_event_kind, valid_time},
    draft,
};

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CommandId(pub String);

impl CommandId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_creation_choice(&self) -> bool {
        matches!(
            self.as_str(),
            "tool.select_mode"
                | "tool.arc.toggle_line"
                | "tool.arc.set_line"
                | "tool.arc.toggle_color"
                | "tool.arc.set_color"
                | "tool.arc.cycle_curve"
                | "tool.arc.set_curve"
                | "tool.arctap.toggle_mode"
                | "tool.arctap.set_standalone"
        )
    }
}

impl From<&str> for CommandId {
    fn from(value: &str) -> Self {
        Self(value.to_owned())
    }
}

impl From<String> for CommandId {
    fn from(value: String) -> Self {
        Self(value)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum CommandCategory {
    Edit,
    Create,
    Tool,
    Timing,
    Selection,
    View,
    Script,
    Agent,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ParamType {
    String,
    Float,
    Int,
    Bool,
    Timing,
    Position,
    List,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ParamValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
    Timing(ChartTimeMs),
    Position([f32; 2]),
    List(Vec<ParamValue>),
}

impl ParamValue {
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(v) => Some(*v),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            Self::Timing(t) => Some(t.0),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Float(v) => Some(*v),
            Self::Int(v) => Some(*v as f64),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(v) => Some(v.as_str()),
            _ => None,
        }
    }

    pub fn as_position(&self) -> Option<[f32; 2]> {
        match self {
            Self::Position(p) => Some(*p),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ParamSpec {
    pub name: String,
    pub label: String,
    pub param_type: ParamType,
    pub required: bool,
    pub default: Option<ParamValue>,
}

pub type CommandArgs = BTreeMap<String, ParamValue>;

/// Target set for chart-editing commands. Decouples programmatic callers (Lua/MCP)
/// from mutating the user's interactive selection.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum TargetSelector {
    #[default]
    Selection,
    Explicit(Vec<EventId>),
    TimeRange {
        start: ChartTimeMs,
        end: ChartTimeMs,
        group: Option<Option<TimingGroupId>>,
    },
    Filter(NoteFilter),
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CommandInvocation {
    pub id: CommandId,
    pub target: TargetSelector,
    pub args: CommandArgs,
    pub origin: EditOrigin,
}

impl CommandInvocation {
    pub fn new(id: impl Into<CommandId>) -> Self {
        Self {
            id: id.into(),
            target: TargetSelector::Selection,
            args: CommandArgs::new(),
            origin: EditOrigin::User,
        }
    }

    pub fn with_arg(mut self, name: impl Into<String>, value: ParamValue) -> Self {
        self.args.insert(name.into(), value);
        self
    }

    pub fn with_target(mut self, target: TargetSelector) -> Self {
        self.target = target;
        self
    }

    pub fn with_origin(mut self, origin: EditOrigin) -> Self {
        self.origin = origin;
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Availability {
    Enabled,
    Disabled(String),
    Hidden,
}

impl Availability {
    pub fn is_enabled(&self) -> bool {
        matches!(self, Self::Enabled)
    }

    pub fn is_visible(&self) -> bool {
        !matches!(self, Self::Hidden)
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CommandDescriptor {
    pub id: CommandId,
    pub title: String,
    pub category: CommandCategory,
    pub description: String,
    pub params: Vec<ParamSpec>,
    pub accepts_target: bool,
    pub mutates_chart: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CommandOutcome {
    pub change: Option<ChangeSet>,
    pub message: Option<String>,
    pub affected_ids: Vec<EventId>,
}

/// Read-only context for evaluating command and menu availability.
pub struct CommandReadContext<'a> {
    pub editor: &'a Editor,
    pub grid_enabled: bool,
    pub grid_density: f32,
}

/// Execution context passed to registered command handlers.
pub struct CommandExecContext<'a> {
    pub editor: &'a mut Editor,
    pub timeline: Option<&'a Timeline>,
    pub grid_enabled: bool,
    pub grid_density: f32,
    pub current_time: ChartTimeMs,
}

impl CommandExecContext<'_> {
    pub fn resolve_targets(&self, target: &TargetSelector) -> Vec<EventId> {
        match target {
            TargetSelector::Selection => self.editor.selection().to_vec(),
            TargetSelector::Explicit(ids) => ids
                .iter()
                .copied()
                .filter(|id| self.editor.chart().contains_id(*id))
                .collect(),
            TargetSelector::TimeRange { start, end, group } => self
                .editor
                .query()
                .events_in_range(*start, *end, *group)
                .into_iter()
                .map(|item| item.event.id)
                .collect(),
            TargetSelector::Filter(filter) => self
                .editor
                .query()
                .query_events(filter, 0, None)
                .into_iter()
                .map(|item| item.event.id)
                .collect(),
        }
    }
}

pub trait CommandHandler: Send + Sync {
    fn descriptor(&self) -> &CommandDescriptor;

    fn availability(&self, _ctx: &CommandReadContext<'_>) -> Availability {
        Availability::Enabled
    }

    fn execute(
        &self,
        ctx: &mut CommandExecContext<'_>,
        invocation: &CommandInvocation,
    ) -> Result<CommandOutcome, EngineError>;
}

/// Central registry of all executable editor, tool, script, and agent commands.
#[derive(Default)]
pub struct CommandRegistry {
    handlers: BTreeMap<CommandId, Box<dyn CommandHandler>>,
}

impl CommandRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_builtins() -> Self {
        let mut registry = Self::new();
        register_builtins(&mut registry);
        registry
    }

    pub fn register(&mut self, handler: Box<dyn CommandHandler>) {
        let id = handler.descriptor().id.clone();
        self.handlers.insert(id, handler);
    }

    pub fn unregister(&mut self, id: &CommandId) -> bool {
        self.handlers.remove(id).is_some()
    }

    pub fn descriptor(&self, id: &CommandId) -> Option<&CommandDescriptor> {
        self.handlers.get(id).map(|handler| handler.descriptor())
    }

    pub fn descriptors(&self) -> Vec<&CommandDescriptor> {
        self.handlers
            .values()
            .map(|handler| handler.descriptor())
            .collect()
    }

    pub fn availability(&self, id: &CommandId, ctx: &CommandReadContext<'_>) -> Availability {
        self.handlers
            .get(id)
            .map_or(Availability::Hidden, |handler| handler.availability(ctx))
    }

    pub fn execute(
        &self,
        invocation: &CommandInvocation,
        ctx: &mut CommandExecContext<'_>,
    ) -> Result<CommandOutcome, EngineError> {
        let handler = self.handlers.get(&invocation.id).ok_or_else(|| {
            EngineError::new(
                EngineErrorKind::InvalidValue,
                format!("未知命令: {}", invocation.id.as_str()),
            )
        })?;
        handler.execute(ctx, invocation)
    }
}

type AvailFn = fn(&CommandReadContext<'_>) -> Availability;
type ExecFn =
    fn(&mut CommandExecContext<'_>, &CommandInvocation) -> Result<CommandOutcome, EngineError>;

struct BuiltinCommand {
    descriptor: CommandDescriptor,
    avail: AvailFn,
    exec: ExecFn,
}

impl CommandHandler for BuiltinCommand {
    fn descriptor(&self) -> &CommandDescriptor {
        &self.descriptor
    }

    fn availability(&self, ctx: &CommandReadContext<'_>) -> Availability {
        (self.avail)(ctx)
    }

    fn execute(
        &self,
        ctx: &mut CommandExecContext<'_>,
        invocation: &CommandInvocation,
    ) -> Result<CommandOutcome, EngineError> {
        (self.exec)(ctx, invocation)
    }
}

fn always_enabled(_: &CommandReadContext<'_>) -> Availability {
    Availability::Enabled
}

fn idle_with_selection(ctx: &CommandReadContext<'_>) -> Availability {
    if ctx.editor.has_operation() || ctx.editor.selection().is_empty() {
        Availability::Hidden
    } else {
        Availability::Enabled
    }
}

fn creation_command(ctx: &CommandReadContext<'_>) -> Availability {
    if ctx.editor.has_operation() {
        Availability::Disabled("有正在进行的操作".into())
    } else {
        Availability::Enabled
    }
}

fn register_builtins(reg: &mut CommandRegistry) {
    let mut add = |id: &str,
                   title: &str,
                   category: CommandCategory,
                   description: &str,
                   params: Vec<ParamSpec>,
                   accepts_target: bool,
                   mutates_chart: bool,
                   avail: AvailFn,
                   exec: ExecFn| {
        reg.register(Box::new(BuiltinCommand {
            descriptor: CommandDescriptor {
                id: CommandId::new(id),
                title: title.into(),
                category,
                description: description.into(),
                params,
                accepts_target,
                mutates_chart,
            },
            avail,
            exec,
        }));
    };

    // --- Edit commands ---
    add(
        "edit.undo",
        "撤销",
        CommandCategory::Edit,
        "撤销上一步编辑或取消当前交互草稿",
        vec![],
        false,
        true,
        |ctx| {
            if ctx.editor.can_undo() || ctx.editor.has_operation() {
                Availability::Enabled
            } else {
                Availability::Disabled("没有可撤销的历史".into())
            }
        },
        |ctx, _| {
            ctx.editor.undo();
            Ok(CommandOutcome::default())
        },
    );

    add(
        "edit.redo",
        "重做",
        CommandCategory::Edit,
        "重做上一步撤销的编辑",
        vec![],
        false,
        true,
        |ctx| {
            if ctx.editor.can_redo() {
                Availability::Enabled
            } else {
                Availability::Disabled("没有可重做的历史".into())
            }
        },
        |ctx, _| {
            ctx.editor.redo();
            Ok(CommandOutcome::default())
        },
    );

    add(
        "edit.cancel",
        "取消",
        CommandCategory::Edit,
        "取消当前交互草稿、采点或暂存提议",
        vec![],
        false,
        false,
        |ctx| {
            if ctx.editor.has_operation() || ctx.editor.staging().is_some() {
                Availability::Enabled
            } else {
                Availability::Hidden
            }
        },
        |ctx, _| {
            ctx.editor.cancel();
            Ok(CommandOutcome::default())
        },
    );

    add(
        "edit.copy",
        "复制",
        CommandCategory::Edit,
        "开始定位复制当前所选音符",
        vec![],
        false,
        false,
        idle_with_selection,
        |ctx, _| {
            ctx.editor.begin_transfer(TransferMode::Copy)?;
            Ok(CommandOutcome::default())
        },
    );

    add(
        "edit.cut",
        "剪切",
        CommandCategory::Edit,
        "开始定位剪切当前所选音符",
        vec![],
        false,
        false,
        idle_with_selection,
        |ctx, _| {
            ctx.editor.begin_transfer(TransferMode::Cut)?;
            Ok(CommandOutcome::default())
        },
    );

    add(
        "edit.delete",
        "删除",
        CommandCategory::Edit,
        "删除指定目标集合或当前所选音符",
        vec![],
        true,
        true,
        idle_with_selection,
        |ctx, inv| {
            if ctx.editor.has_operation() {
                return Err(EngineError::new(
                    EngineErrorKind::OperationInProgress,
                    "有正在进行的操作",
                ));
            }
            let ids: HashSet<_> = ctx.resolve_targets(&inv.target).into_iter().collect();
            if ids.is_empty() {
                return Ok(CommandOutcome::default());
            }
            let mut tx = Transaction::new("删除音符").with_origin(inv.origin.clone());
            ctx.editor.push_removal_ops(&ids, &mut tx);
            let change = ctx.editor.commit_transaction(tx)?;
            let affected = change.deleted_events.clone();
            Ok(CommandOutcome {
                change: Some(change),
                message: None,
                affected_ids: affected,
            })
        },
    );

    add(
        "edit.transfer_mirror",
        "镜像",
        CommandCategory::Edit,
        "水平镜像定位复制或剪切的预览",
        vec![],
        false,
        false,
        |ctx| {
            if ctx.editor.is_transferring() {
                Availability::Enabled
            } else {
                Availability::Hidden
            }
        },
        |ctx, _| {
            ctx.editor.toggle_transfer_mirror()?;
            Ok(CommandOutcome::default())
        },
    );

    add(
        "edit.mirror",
        "镜像",
        CommandCategory::Edit,
        "水平镜像目标音符的轨道、坐标与红蓝颜色",
        vec![],
        true,
        true,
        |ctx| {
            if ctx.editor.is_transferring() {
                Availability::Enabled
            } else {
                idle_with_selection(ctx)
            }
        },
        |ctx, inv| {
            if ctx.editor.is_transferring() {
                ctx.editor.toggle_transfer_mirror()?;
                return Ok(CommandOutcome::default());
            }
            if ctx.editor.has_operation() {
                return Err(EngineError::new(
                    EngineErrorKind::OperationInProgress,
                    "有正在进行的操作",
                ));
            }
            let ids: HashSet<_> = ctx.resolve_targets(&inv.target).into_iter().collect();
            let mut tx = Transaction::new("镜像音符").with_origin(inv.origin.clone());
            for (_, before) in ctx.editor.chart().entries() {
                if !ids.contains(&before.id)
                    || !matches!(
                        before.kind,
                        EventKind::Tap(_) | EventKind::Hold(_) | EventKind::Arc(_)
                    )
                {
                    continue;
                }
                let mut after = before.clone();
                mirror_event_kind(&mut after.kind);
                if *before != after {
                    tx.replace_event(before.id, after.kind);
                }
            }
            let change = ctx.editor.commit_transaction(tx)?;
            let affected = change.updated_events.clone();
            Ok(CommandOutcome {
                change: Some(change),
                message: None,
                affected_ids: affected,
            })
        },
    );

    add(
        "edit.snap_timing",
        "时间对齐",
        CommandCategory::Edit,
        "将目标音符的时刻对齐到当前节拍细分网格",
        vec![ParamSpec {
            name: "density".into(),
            label: "细分密度".into(),
            param_type: ParamType::Float,
            required: false,
            default: None,
        }],
        true,
        true,
        |ctx| {
            if ctx.grid_enabled {
                idle_with_selection(ctx)
            } else {
                Availability::Hidden
            }
        },
        |ctx, inv| {
            let density = inv
                .args
                .get("density")
                .and_then(ParamValue::as_f64)
                .map_or(ctx.grid_density, |v| v as f32);
            let fallback_timeline;
            let timeline = match ctx.timeline {
                Some(t) => t,
                None => {
                    fallback_timeline = Timeline::for_aff(ctx.editor.chart());
                    &fallback_timeline
                }
            };
            if matches!(inv.target, TargetSelector::Selection) {
                ctx.editor.snap_selection(timeline, density)?;
                let change = ctx.editor.engine().peek_last_change().cloned();
                return Ok(CommandOutcome {
                    affected_ids: change
                        .as_ref()
                        .map_or_else(Vec::new, |c| c.updated_events.clone()),
                    change,
                    message: None,
                });
            }
            let ids: HashSet<_> = ctx.resolve_targets(&inv.target).into_iter().collect();
            let scroll = timeline.scroll(ctx.editor.group());
            let end = timeline.end();
            let snap = |t: ChartTimeMs| scroll.edit_grid_times(t, end, density).0.unwrap_or(t);
            let mut tx = Transaction::new("时间对齐").with_origin(inv.origin.clone());
            for (_, before) in ctx.editor.chart().entries() {
                let parent_selected = ids.contains(&before.id);
                let child_selected = matches!(&before.kind, EventKind::Arc(arc)
                    if arc.taps().iter().any(|tap| ids.contains(&tap.id)));
                if !parent_selected && !child_selected {
                    continue;
                }
                let mut after = before.clone();
                match &mut after.kind {
                    EventKind::Tap(n) => n.timing = snap(n.timing),
                    EventKind::Hold(n) => {
                        n.timing = snap(n.timing);
                        n.end_timing = snap(n.end_timing).max(ChartTimeMs(n.timing.0 + 1));
                    }
                    EventKind::Arc(n) => {
                        if parent_selected {
                            n.spec.timing = snap(n.spec.timing);
                            n.spec.end_timing = snap(n.spec.end_timing).max(n.spec.timing);
                        }
                        let range = n.spec.timing..=n.spec.end_timing;
                        n.update_tap_times::<EngineError>(|tap| {
                            if parent_selected || ids.contains(&tap.id) {
                                Ok(snap(tap.timing).clamp(*range.start(), *range.end()))
                            } else {
                                Ok(tap.timing)
                            }
                        })?;
                    }
                    _ => continue,
                }
                if *before != after {
                    tx.replace_event(before.id, after.kind);
                }
            }
            let change = ctx.editor.commit_transaction(tx)?;
            let affected = change.updated_events.clone();
            Ok(CommandOutcome {
                change: Some(change),
                message: None,
                affected_ids: affected,
            })
        },
    );

    add(
        "edit.separate_arctaps",
        "拆分 ArcTap",
        CommandCategory::Edit,
        "将目标虚线 Arc 上的 ArcTap 拆分为独立 1ms 载体",
        vec![],
        true,
        true,
        |ctx| {
            if ctx.editor.can_separate_arc_taps() {
                Availability::Enabled
            } else {
                Availability::Hidden
            }
        },
        |ctx, inv| {
            if matches!(inv.target, TargetSelector::Selection) {
                ctx.editor.separate_arc_taps()?;
                let change = ctx.editor.engine().peek_last_change().cloned();
                return Ok(CommandOutcome {
                    affected_ids: change
                        .as_ref()
                        .map_or_else(Vec::new, |c| c.created_events.clone()),
                    change,
                    message: None,
                });
            }
            let ids = ctx.resolve_targets(&inv.target);
            let mut tx = Transaction::new("拆分 ArcTap").with_origin(inv.origin.clone());
            let mut carriers = Vec::new();
            for id in ids {
                let Some(note) = ctx
                    .editor
                    .chart()
                    .locate_note(id)
                    .filter(|n| n.child.is_none())
                else {
                    continue;
                };
                let EventKind::Arc(arc) = &note.event.kind else {
                    continue;
                };
                if arc.spec.line_type == ArcLineType::Normal
                    || arc.spec.timing.0.saturating_add(1) >= arc.spec.end_timing.0
                    || arc.taps().is_empty()
                {
                    continue;
                }
                for tap in arc.taps() {
                    let end = valid_time(i128::from(tap.timing.0) + 1)?;
                    let position = arc
                        .spec
                        .coordinates_at(arc.spec.fraction_at(tap.timing))
                        .map(|c| (c * 100.0).round_ties_even() / 100.0);
                    let mut spec = draft::standalone(tap.timing, position, arc.spec.color);
                    spec.end_timing = end;
                    spec.line_type = arc.spec.line_type;
                    carriers.push((note.location.group, spec));
                }
                let mut after = note.event.clone();
                after.retain_arc_taps(|_| false);
                tx.replace_event(note.event.id, after.kind);
            }
            for (group, spec) in carriers {
                let t = spec.timing;
                tx.create_arc(group, spec, vec![t]);
            }
            let change = ctx.editor.commit_transaction(tx)?;
            let affected = change.created_events.clone();
            Ok(CommandOutcome {
                change: Some(change),
                message: None,
                affected_ids: affected,
            })
        },
    );

    add(
        "edit.patch_notes",
        "批量修补属性",
        CommandCategory::Edit,
        "按字段修补目标事件属性（不依赖选区）",
        vec![
            ParamSpec {
                name: "timing".into(),
                label: "时间".into(),
                param_type: ParamType::Timing,
                required: false,
                default: None,
            },
            ParamSpec {
                name: "end_timing".into(),
                label: "结束时间".into(),
                param_type: ParamType::Timing,
                required: false,
                default: None,
            },
            ParamSpec {
                name: "lane".into(),
                label: "轨道".into(),
                param_type: ParamType::Int,
                required: false,
                default: None,
            },
            ParamSpec {
                name: "color".into(),
                label: "颜色".into(),
                param_type: ParamType::Int,
                required: false,
                default: None,
            },
        ],
        true,
        true,
        always_enabled,
        |ctx, inv| {
            let patch = EventPatch {
                timing: inv
                    .args
                    .get("timing")
                    .and_then(ParamValue::as_i64)
                    .map(ChartTimeMs),
                end_timing: inv
                    .args
                    .get("end_timing")
                    .and_then(ParamValue::as_i64)
                    .map(ChartTimeMs),
                lane: inv.args.get("lane").and_then(|v| match v {
                    ParamValue::Int(n) => u8::try_from(*n).ok().map(GroundLane::Number),
                    ParamValue::Float(x) => Some(GroundLane::Position(*x as f32)),
                    _ => None,
                }),
                start_position: inv
                    .args
                    .get("start_position")
                    .and_then(ParamValue::as_position),
                end_position: inv
                    .args
                    .get("end_position")
                    .and_then(ParamValue::as_position),
                curve: inv
                    .args
                    .get("curve")
                    .and_then(ParamValue::as_str)
                    .and_then(parse_curve),
                color: inv
                    .args
                    .get("color")
                    .and_then(ParamValue::as_i64)
                    .map(|v| v as i32),
                effect: inv
                    .args
                    .get("effect")
                    .and_then(ParamValue::as_str)
                    .map(str::to_owned),
                line_type: inv
                    .args
                    .get("void")
                    .and_then(ParamValue::as_bool)
                    .map(|is_void| {
                        if is_void {
                            ArcLineType::Void
                        } else {
                            ArcLineType::Normal
                        }
                    }),
                smoothness: None,
                bpm: inv
                    .args
                    .get("bpm")
                    .and_then(ParamValue::as_f64)
                    .map(|v| v as f32),
                beats_per_line: inv
                    .args
                    .get("beats_per_line")
                    .and_then(ParamValue::as_f64)
                    .map(|v| v as f32),
            };
            let ids = ctx.resolve_targets(&inv.target);
            let mut tx = Transaction::new("批量修改属性").with_origin(inv.origin.clone());
            for id in ids {
                tx.patch_event(id, patch.clone());
            }
            let change = ctx.editor.commit_transaction(tx)?;
            let affected = change.updated_events.clone();
            Ok(CommandOutcome {
                change: Some(change),
                message: None,
                affected_ids: affected,
            })
        },
    );

    // --- Selection commands ---
    add(
        "selection.select_parent",
        "选择父 Arc",
        CommandCategory::Selection,
        "将当前选中的子 ArcTap 切换为选中其父 Arc",
        vec![],
        false,
        false,
        |ctx| {
            if !ctx.editor.has_operation()
                && let [id] = ctx.editor.selection()
                && ctx
                    .editor
                    .chart()
                    .locator(*id)
                    .is_some_and(|loc| matches!(loc, EntityLocator::ArcTap { .. }))
            {
                Availability::Enabled
            } else {
                Availability::Hidden
            }
        },
        |ctx, _| {
            ctx.editor.select_parent_arc()?;
            Ok(CommandOutcome {
                affected_ids: ctx.editor.selection().to_vec(),
                ..CommandOutcome::default()
            })
        },
    );

    add(
        "selection.clear",
        "清空选区",
        CommandCategory::Selection,
        "清空当前选中音符",
        vec![],
        false,
        false,
        always_enabled,
        |ctx, _| {
            ctx.editor.set_selection([]);
            Ok(CommandOutcome::default())
        },
    );

    // --- Timing & Timing Group commands ---
    add(
        "timing.add",
        "添加 Timing",
        CommandCategory::Timing,
        "在当前时刻向活动 Timing Group 添加一条 Timing",
        vec![
            ParamSpec {
                name: "timing".into(),
                label: "时刻".into(),
                param_type: ParamType::Timing,
                required: false,
                default: None,
            },
            ParamSpec {
                name: "bpm".into(),
                label: "BPM".into(),
                param_type: ParamType::Float,
                required: false,
                default: None,
            },
            ParamSpec {
                name: "beats_per_line".into(),
                label: "每小节拍数".into(),
                param_type: ParamType::Float,
                required: false,
                default: None,
            },
        ],
        false,
        true,
        |ctx| {
            if ctx.editor.has_operation() {
                Availability::Disabled("有正在进行的操作".into())
            } else {
                Availability::Enabled
            }
        },
        |ctx, inv| {
            let group = ctx.editor.group();
            let time = inv
                .args
                .get("timing")
                .and_then(ParamValue::as_i64)
                .map_or(ctx.current_time, ChartTimeMs);
            let baseline = ctx
                .editor
                .timings(group)?
                .into_iter()
                .rfind(|(_, row)| row.timing <= time)
                .map(|(_, row)| (row.bpm, row.beats_per_line))
                .unwrap_or((100.0, 4.0));
            let bpm = inv
                .args
                .get("bpm")
                .and_then(ParamValue::as_f64)
                .map_or(baseline.0, |v| v as f32);
            let beats_per_line = inv
                .args
                .get("beats_per_line")
                .and_then(ParamValue::as_f64)
                .map_or(baseline.1, |v| v as f32);
            let id = ctx.editor.add_timing(
                group,
                Timing {
                    timing: time,
                    bpm,
                    beats_per_line,
                },
            )?;
            Ok(CommandOutcome {
                change: ctx.editor.engine().peek_last_change().cloned(),
                message: None,
                affected_ids: vec![id],
            })
        },
    );

    add(
        "timing_group.add",
        "新建时间组",
        CommandCategory::Timing,
        "复制当前组 Timing 并创建新的 Timing Group",
        vec![ParamSpec {
            name: "attributes".into(),
            label: "属性".into(),
            param_type: ParamType::String,
            required: false,
            default: None,
        }],
        false,
        true,
        always_enabled,
        |ctx, inv| {
            let group = ctx.editor.add_timing_group()?;
            if let Some(attrs) = inv.args.get("attributes").and_then(ParamValue::as_str)
                && !attrs.is_empty()
            {
                ctx.editor
                    .set_group_attributes(group, TimingGroupAttributes::from_text(attrs))?;
            }
            Ok(CommandOutcome {
                change: ctx.editor.engine().peek_last_change().cloned(),
                message: None,
                affected_ids: Vec::new(),
            })
        },
    );

    add(
        "timing_group.next",
        "切换下一个时间组",
        CommandCategory::Timing,
        "循环切换到下一个活动 Timing Group",
        vec![],
        false,
        false,
        always_enabled,
        |ctx, _| {
            ctx.editor.next_group();
            Ok(CommandOutcome::default())
        },
    );

    // --- Click-to-Create (点立得) tool commands ---
    add(
        "tool.enable_creation",
        "点立得",
        CommandCategory::Tool,
        "进入点立得创建模式",
        vec![],
        false,
        false,
        always_enabled,
        |ctx, _| {
            if !ctx.editor.creation_enabled() {
                ctx.editor.toggle_creation();
            }
            Ok(CommandOutcome::default())
        },
    );

    add(
        "tool.toggle_creation",
        "切换点立得",
        CommandCategory::Tool,
        "开启或退出点立得创建模式",
        vec![],
        false,
        false,
        always_enabled,
        |ctx, _| {
            ctx.editor.toggle_creation();
            Ok(CommandOutcome::default())
        },
    );

    add(
        "tool.select_mode",
        "选择创建工具",
        CommandCategory::Create,
        "选择工具，创建工具会自动开启点立得（select/tap/hold/arc/arctap）",
        vec![ParamSpec {
            name: "tool".into(),
            label: "工具".into(),
            param_type: ParamType::String,
            required: true,
            default: None,
        }],
        false,
        false,
        creation_command,
        |ctx, inv| {
            let tool = match inv.args.get("tool").and_then(ParamValue::as_str) {
                Some("select") => Tool::Select,
                Some("tap") => Tool::Tap,
                Some("hold") => Tool::Hold,
                Some("arc") => Tool::Arc,
                Some("arctap") => Tool::ArcTap,
                _ => {
                    return Err(EngineError::new(
                        EngineErrorKind::InvalidValue,
                        "无效的工具类型",
                    ));
                }
            };
            if tool == Tool::Select {
                ctx.editor.select_creation_tool(tool);
            } else {
                ctx.editor.activate(tool);
            }
            Ok(CommandOutcome::default())
        },
    );

    add(
        "tool.arc.toggle_line",
        "切换虚实",
        CommandCategory::Create,
        "切换新建 Arc 的虚实线型",
        vec![],
        false,
        false,
        creation_command,
        |ctx, _| {
            ctx.editor.activate(Tool::Arc);
            ctx.editor.toggle_arc_line();
            Ok(CommandOutcome::default())
        },
    );

    add(
        "tool.arc.toggle_color",
        "切换颜色",
        CommandCategory::Create,
        "切换新建 Arc 的蓝红颜色",
        vec![],
        false,
        false,
        creation_command,
        |ctx, _| {
            ctx.editor.activate(Tool::Arc);
            ctx.editor.toggle_arc_color();
            Ok(CommandOutcome::default())
        },
    );

    add(
        "tool.arc.set_line",
        "设置 Arc 线型",
        CommandCategory::Create,
        "设置新建 Arc 的虚实线型",
        vec![ParamSpec {
            name: "void".into(),
            label: "虚线 Trace".into(),
            param_type: ParamType::Bool,
            required: true,
            default: None,
        }],
        false,
        false,
        creation_command,
        |ctx, inv| {
            let void = inv
                .args
                .get("void")
                .and_then(ParamValue::as_bool)
                .ok_or_else(|| EngineError::new(EngineErrorKind::InvalidValue, "缺少 void 参数"))?;
            ctx.editor.activate(Tool::Arc);
            ctx.editor.set_creation_arc_line(void);
            Ok(CommandOutcome::default())
        },
    );

    add(
        "tool.arc.set_color",
        "设置 Arc 颜色",
        CommandCategory::Create,
        "设置新建 Arc 的颜色（0–3）",
        vec![ParamSpec {
            name: "color".into(),
            label: "颜色".into(),
            param_type: ParamType::Int,
            required: true,
            default: None,
        }],
        false,
        false,
        creation_command,
        |ctx, inv| {
            let color = inv
                .args
                .get("color")
                .and_then(|value| match value {
                    ParamValue::Int(color @ 0..=3) => Some(*color),
                    _ => None,
                })
                .ok_or_else(|| {
                    EngineError::new(EngineErrorKind::InvalidValue, "Arc 颜色须为 0–3")
                })?;
            ctx.editor.activate(Tool::Arc);
            ctx.editor.set_creation_arc_color(color as i32);
            Ok(CommandOutcome::default())
        },
    );

    add(
        "tool.arc.cycle_curve",
        "切换曲线类型",
        CommandCategory::Create,
        "循环切换新建 Arc 的曲线缓动类型",
        vec![],
        false,
        false,
        creation_command,
        |ctx, _| {
            ctx.editor.activate(Tool::Arc);
            ctx.editor.cycle_arc_curve();
            Ok(CommandOutcome::default())
        },
    );

    add(
        "tool.arc.set_curve",
        "设置 Arc 曲线",
        CommandCategory::Create,
        "设置新建 Arc 的曲线类型",
        vec![ParamSpec {
            name: "curve".into(),
            label: "曲线".into(),
            param_type: ParamType::String,
            required: true,
            default: None,
        }],
        false,
        false,
        creation_command,
        |ctx, inv| {
            let curve = inv
                .args
                .get("curve")
                .and_then(ParamValue::as_str)
                .and_then(parse_curve)
                .ok_or_else(|| {
                    EngineError::new(EngineErrorKind::InvalidValue, "无效的 Arc 曲线类型")
                })?;
            ctx.editor.activate(Tool::Arc);
            ctx.editor.set_creation_arc_curve(curve);
            Ok(CommandOutcome::default())
        },
    );

    add(
        "tool.arctap.toggle_mode",
        "切换 ArcTap 模式",
        CommandCategory::Create,
        "在附着创建与单独创建 ArcTap 之间切换",
        vec![],
        false,
        false,
        creation_command,
        |ctx, _| {
            ctx.editor.activate(Tool::ArcTap);
            ctx.editor.toggle_arc_tap_mode();
            Ok(CommandOutcome::default())
        },
    );

    add(
        "tool.arctap.set_standalone",
        "设置 ArcTap 创建模式",
        CommandCategory::Create,
        "设置是否以单独载体模式创建 ArcTap",
        vec![ParamSpec {
            name: "standalone".into(),
            label: "单独创建".into(),
            param_type: ParamType::Bool,
            required: true,
            default: None,
        }],
        false,
        false,
        creation_command,
        |ctx, inv| {
            let standalone = inv
                .args
                .get("standalone")
                .and_then(ParamValue::as_bool)
                .ok_or_else(|| {
                    EngineError::new(EngineErrorKind::InvalidValue, "缺少 standalone 参数")
                })?;
            ctx.editor.activate(Tool::ArcTap);
            ctx.editor.set_arc_tap_standalone(standalone);
            Ok(CommandOutcome::default())
        },
    );

    add(
        "tool.reselect",
        "重选属性",
        CommandCategory::Tool,
        "进入视口重选音符的指定属性",
        vec![ParamSpec {
            name: "field".into(),
            label: "字段".into(),
            param_type: ParamType::String,
            required: true,
            default: None,
        }],
        false,
        false,
        always_enabled,
        |ctx, inv| {
            let field = match inv.args.get("field").and_then(ParamValue::as_str) {
                Some("timing") => ReselectField::Timing,
                Some("end_timing") => ReselectField::EndTiming,
                Some("start_position") => ReselectField::StartPosition,
                Some("end_position") => ReselectField::EndPosition,
                Some("lane") => ReselectField::Lane,
                _ => {
                    return Err(EngineError::new(
                        EngineErrorKind::InvalidValue,
                        "无效的重选字段",
                    ));
                }
            };
            ctx.editor.begin_reselect(field);
            Ok(CommandOutcome::default())
        },
    );

    // --- Proposal (StagingOverlay) commands ---
    add(
        "proposal.accept",
        "接受提议",
        CommandCategory::Agent,
        "将当前暂存的脚本/AI 提议正式提交到谱面历史",
        vec![],
        false,
        true,
        |ctx| {
            if ctx.editor.staging().is_some() && !ctx.editor.has_operation() {
                Availability::Enabled
            } else {
                Availability::Hidden
            }
        },
        |ctx, _| {
            let change = ctx.editor.accept_proposal()?;
            Ok(CommandOutcome {
                change: Some(change),
                message: Some("已应用暂存提议".into()),
                affected_ids: Vec::new(),
            })
        },
    );

    add(
        "proposal.reject",
        "拒绝提议",
        CommandCategory::Agent,
        "丢弃当前暂存的脚本/AI 提议",
        vec![],
        false,
        false,
        |ctx| {
            if ctx.editor.staging().is_some() {
                Availability::Enabled
            } else {
                Availability::Hidden
            }
        },
        |ctx, _| {
            ctx.editor.reject_proposal();
            Ok(CommandOutcome {
                message: Some("已丢弃暂存提议".into()),
                ..CommandOutcome::default()
            })
        },
    );
}

pub fn parse_curve(name: &str) -> Option<ArcCurve> {
    match name.to_ascii_lowercase().as_str() {
        "b" => Some(ArcCurve::B),
        "s" => Some(ArcCurve::S),
        "si" => Some(ArcCurve::Si),
        "so" => Some(ArcCurve::So),
        "sisi" => Some(ArcCurve::SiSi),
        "siso" => Some(ArcCurve::SiSo),
        "sosi" => Some(ArcCurve::SoSi),
        "soso" => Some(ArcCurve::SoSo),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GroundPoint, Pointer, SelectionModifiers};
    use arco_chart::{ArcLineType, Chart, Tap};

    #[test]
    fn mirror_and_legacy_binding_flip_copy_and_cut_drafts() {
        let time = ChartTimeMs(100);
        for mode in [TransferMode::Copy, TransferMode::Cut] {
            let mut chart = Chart::default();
            let source = chart.push_event(EventKind::Tap(Tap {
                timing: time,
                lane: GroundLane::Number(1),
            }));
            let mut editor = Editor::new(chart);
            editor.set_selection([source]);
            editor.begin_transfer(mode).unwrap();
            let read = CommandReadContext {
                editor: &editor,
                grid_enabled: false,
                grid_density: 4.,
            };
            let mirror = CommandId::new("edit.mirror");
            assert_eq!(
                CommandRegistry::with_builtins().availability(&mirror, &read),
                Availability::Enabled
            );
            for (id, lane) in [(mirror.as_str(), 4), ("edit.transfer_mirror", 1)] {
                let outcome = run(&mut editor, CommandInvocation::new(id)).unwrap();
                assert!(outcome.change.is_none());
                assert!(matches!(
                    &editor.preview().unwrap().notes[0].event.kind,
                    EventKind::Tap(note) if note.lane == GroundLane::Number(lane)
                ));
            }
        }
    }

    fn run(
        editor: &mut Editor,
        invocation: CommandInvocation,
    ) -> Result<CommandOutcome, EngineError> {
        CommandRegistry::with_builtins().execute(
            &invocation,
            &mut CommandExecContext {
                editor,
                timeline: None,
                grid_enabled: true,
                grid_density: 4.0,
                current_time: ChartTimeMs(0),
            },
        )
    }

    #[test]
    fn creation_choices_activate_their_tool_from_an_idle_editor() {
        for tool in ["tap", "hold", "arc", "arctap"] {
            let mut editor = Editor::new(Chart::default());
            run(
                &mut editor,
                CommandInvocation::new("tool.select_mode")
                    .with_arg("tool", ParamValue::String(tool.into())),
            )
            .unwrap();
            assert!(editor.creation_enabled());
            assert_ne!(editor.active_tool(), Tool::Select);
            run(
                &mut editor,
                CommandInvocation::new("tool.select_mode")
                    .with_arg("tool", ParamValue::String("select".into())),
            )
            .unwrap();
            assert_eq!(editor.active_tool(), Tool::Select);
        }
        let mut editor = Editor::new(Chart::default());
        run(
            &mut editor,
            CommandInvocation::new("tool.arctap.set_standalone")
                .with_arg("standalone", ParamValue::Bool(true)),
        )
        .unwrap();
        assert!(editor.arc_tap_standalone());
        assert_eq!(editor.active_tool(), Tool::ArcTap);
        run(
            &mut editor,
            CommandInvocation::new("tool.arctap.toggle_mode"),
        )
        .unwrap();
        assert!(!editor.arc_tap_standalone());
        editor.activate(Tool::Select);
        run(
            &mut editor,
            CommandInvocation::new("tool.arctap.toggle_mode"),
        )
        .unwrap();
        assert!(editor.arc_tap_standalone());

        for (invocation, expected) in [
            (
                CommandInvocation::new("tool.arc.toggle_color"),
                (1, ArcLineType::Normal, ArcCurve::S),
            ),
            (
                CommandInvocation::new("tool.arc.toggle_line"),
                (1, ArcLineType::Void, ArcCurve::S),
            ),
            (
                CommandInvocation::new("tool.arc.cycle_curve"),
                (1, ArcLineType::Void, ArcCurve::B),
            ),
            (
                CommandInvocation::new("tool.arc.set_curve")
                    .with_arg("curve", ParamValue::String("siso".into())),
                (1, ArcLineType::Void, ArcCurve::SiSo),
            ),
            (
                CommandInvocation::new("tool.arc.set_line")
                    .with_arg("void", ParamValue::Bool(false)),
                (1, ArcLineType::Normal, ArcCurve::SiSo),
            ),
            (
                CommandInvocation::new("tool.arc.set_color").with_arg("color", ParamValue::Int(3)),
                (3, ArcLineType::Normal, ArcCurve::SiSo),
            ),
        ] {
            editor.activate(Tool::Hold);
            run(&mut editor, invocation).unwrap();
            assert_eq!(editor.active_tool(), Tool::Arc);
            assert_eq!(editor.creation_arc_options(), expected);
        }
        editor.activate(Tool::Select);
        assert!(
            run(
                &mut editor,
                CommandInvocation::new("tool.arc.set_color").with_arg("color", ParamValue::Int(4))
            )
            .is_err()
        );
        assert_eq!(editor.active_tool(), Tool::Select);
        editor.activate(Tool::Hold);
        editor.click(
            Pointer {
                ground: Some(GroundPoint {
                    time: ChartTimeMs(0),
                    lane: 2,
                }),
                ..Default::default()
            },
            SelectionModifiers::default(),
        );
        assert!(editor.has_operation());
        let id = CommandId::new("tool.arc.toggle_line");
        let context = CommandReadContext {
            editor: &editor,
            grid_enabled: true,
            grid_density: 4.0,
        };
        assert!(
            !CommandRegistry::with_builtins()
                .availability(&id, &context)
                .is_enabled()
        );
        run(&mut editor, CommandInvocation::new(id)).unwrap();
        assert_eq!(editor.active_tool(), Tool::Hold);
    }
}
