//! Sandboxed Lua 5.4 scripting engine with Arcade-Alpha ExternalTools compatibility.

mod api;
mod math;
mod notes;
mod session;

use std::cell::{Cell, RefCell};
use std::fmt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use arco_chart::ChartTimeMs;
use arco_editor::{
    ChangeSet, CommandArgs, CommandId, CommandInvocation, CompletedPrompt, EditOrigin, Editor,
    EngineError, MenuCondition, MenuNode, ParamSpec, ParamType, ParamValue, PromptStep,
    PromptValue, ProposalSummary, RadialMenuModel, StagingSource, Transaction,
};
use mlua::{
    Function, HookTriggers, IntoLua, Lua, LuaOptions, MultiValue, RegistryKey, StdLib, Value,
    VmState,
};

use api::{RegisteredToolKind, RegistrationCollector, register_editor_api};
use math::{LuaVec2, register_math_and_util_globals};
use notes::{LuaEventRef, LuaList, LuaListItem, register_note_event_helpers};
use session::ScriptSession;

pub use session::{ScriptMessage, ScriptMessageKind};

const LUA_MEMORY_LIMIT: usize = 64 * 1024 * 1024;
const DEFAULT_MAX_INSTRUCTIONS: u64 = 2_000_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExecutionMode {
    /// Atomically commits all script edits as one Undo step.
    Commit,
    /// Stages all script edits into `StagingOverlay` for 3D viewport Ghost preview.
    Preview,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ScriptToolKind {
    Quick,
    Parameterized(Vec<ParamSpec>),
    AsyncEditing(Vec<PromptStep>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ScriptToolInfo {
    pub id: CommandId,
    pub name: String,
    pub source_name: String,
    pub kind: ScriptToolKind,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScriptExecutionOutcome {
    pub change: Option<ChangeSet>,
    pub proposal: Option<ProposalSummary>,
    pub prompt_started: bool,
    pub toasts: Vec<ScriptMessage>,
    pub logs: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct LoadReport {
    pub loaded: Vec<ScriptToolInfo>,
    pub errors: Vec<(PathBuf, String)>,
}

#[derive(Clone, Debug)]
pub enum ScriptError {
    NotFound(CommandId),
    Lua(String),
    Engine(EngineError),
    MissingParameter(String),
    InvalidParameter { name: String, detail: String },
    InstructionLimitExceeded,
}

impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(id) => write!(f, "未找到脚本工具: {}", id.as_str()),
            Self::Lua(msg) => write!(f, "Lua 脚本错误: {msg}"),
            Self::Engine(err) => write!(f, "引擎提交失败: {err}"),
            Self::MissingParameter(name) => write!(f, "缺少脚本参数: {name}"),
            Self::InvalidParameter { name, detail } => {
                write!(f, "脚本参数 {name} 无效: {detail}")
            }
            Self::InstructionLimitExceeded => f.write_str("脚本执行超时（超出指令配额限制）"),
        }
    }
}

impl std::error::Error for ScriptError {}

impl From<EngineError> for ScriptError {
    fn from(value: EngineError) -> Self {
        Self::Engine(value)
    }
}

struct RegisteredTool {
    info: ScriptToolInfo,
    callback: RegistryKey,
}

/// Sandboxed Lua 5.4 runtime hosting Arcade-Alpha ExternalTools & native Arco scripts.
pub struct ScriptHost {
    lua: Lua,
    collector: RegistrationCollector,
    tools: Vec<RegisteredTool>,
    max_instructions: u64,
}

impl ScriptHost {
    pub fn new() -> Result<Self, ScriptError> {
        let stdlib =
            StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8 | StdLib::COROUTINE;
        let lua = Lua::new_with(stdlib, LuaOptions::default())
            .map_err(|err| ScriptError::Lua(err.to_string()))?;
        let _ = lua.set_memory_limit(LUA_MEMORY_LIMIT);

        let collector: RegistrationCollector = Rc::new(RefCell::new(Vec::new()));
        register_math_and_util_globals(&lua).map_err(|err| ScriptError::Lua(err.to_string()))?;
        register_note_event_helpers(&lua).map_err(|err| ScriptError::Lua(err.to_string()))?;
        register_editor_api(&lua, collector.clone())
            .map_err(|err| ScriptError::Lua(err.to_string()))?;

        Ok(Self {
            lua,
            collector,
            tools: Vec::new(),
            max_instructions: DEFAULT_MAX_INSTRUCTIONS,
        })
    }

    pub fn set_max_instructions(&mut self, max: u64) {
        self.max_instructions = max.max(1_000);
    }

    pub fn tools(&self) -> Vec<ScriptToolInfo> {
        self.tool_infos().cloned().collect()
    }

    pub fn tool_infos(&self) -> impl ExactSizeIterator<Item = &ScriptToolInfo> {
        self.tools.iter().map(|t| &t.info)
    }

    pub fn tool_info(&self, id: &CommandId) -> Option<&ScriptToolInfo> {
        self.tools
            .iter()
            .find(|t| &t.info.id == id)
            .map(|t| &t.info)
    }

    /// Evaluates a Lua script chunk and registers all `Tool.Register(...)` definitions inside it.
    pub fn load_source(
        &mut self,
        source_name: &str,
        code: &str,
    ) -> Result<Vec<ScriptToolInfo>, ScriptError> {
        self.collector.borrow_mut().clear();
        let budget = self.install_budget_hook();
        let exec_res = self.lua.load(code).set_name(source_name).exec();
        self.lua.remove_hook();
        if let Err(err) = exec_res {
            if budget.get() == 0 {
                return Err(ScriptError::InstructionLimitExceeded);
            }
            return Err(ScriptError::Lua(err.to_string()));
        }

        let defs: Vec<_> = self.collector.borrow_mut().drain(..).collect();
        let mut loaded = Vec::with_capacity(defs.len());
        let stem = Path::new(source_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(source_name);

        for (index, def) in defs.into_iter().enumerate() {
            let name = def.name.unwrap_or_else(|| {
                if index == 0 {
                    stem.to_owned()
                } else {
                    format!("{stem}_{}", index + 1)
                }
            });
            let id = self.allocate_tool_id(stem, &name);
            let kind = match def.kind {
                RegisteredToolKind::Quick => ScriptToolKind::Quick,
                RegisteredToolKind::Parameterized(params) => ScriptToolKind::Parameterized(params),
                RegisteredToolKind::AsyncEditing(steps) => ScriptToolKind::AsyncEditing(steps),
            };
            let info = ScriptToolInfo {
                id,
                name,
                source_name: source_name.to_owned(),
                kind,
            };
            loaded.push(info.clone());
            self.tools.push(RegisteredTool {
                info,
                callback: def.callback,
            });
        }
        Ok(loaded)
    }

    /// Scans a directory for `*.lua` scripts (skipping `DEFINE.lua` reference stubs).
    pub fn load_directory(&mut self, dir: &Path) -> LoadReport {
        let mut report = LoadReport::default();
        let Ok(entries) = std::fs::read_dir(dir) else {
            return report;
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("lua"))
                    && path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_none_or(|name| !name.eq_ignore_ascii_case("DEFINE.lua"))
            })
            .collect();
        paths.sort();

        for path in paths {
            match std::fs::read_to_string(&path) {
                Ok(code) => {
                    let source_name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("script.lua");
                    match self.load_source(source_name, &code) {
                        Ok(tools) => report.loaded.extend(tools),
                        Err(err) => report.errors.push((path, err.to_string())),
                    }
                }
                Err(err) => report.errors.push((path, err.to_string())),
            }
        }
        report
    }

    /// Populates the radial marking menu's `SLOT_ROOT_SCRIPTS` extension slot with all loaded tools.
    pub fn sync_to_menu(&self, menu: &mut RadialMenuModel) {
        menu.clear_slot(RadialMenuModel::SLOT_ROOT_SCRIPTS);
        for tool in &self.tools {
            menu.register_slot_item(
                RadialMenuModel::SLOT_ROOT_SCRIPTS,
                MenuNode::command(
                    tool.info.name.clone(),
                    CommandInvocation::new(tool.info.id.clone())
                        .with_origin(EditOrigin::Script(tool.info.source_name.clone())),
                    MenuCondition::Always,
                ),
            );
        }
    }

    /// Runs a registered Lua tool against `editor`.
    /// For `AsyncEditing` tools, this starts an `InteractivePrompt` on `editor` and returns `prompt_started = true`.
    #[allow(clippy::too_many_arguments)]
    pub fn run_tool(
        &self,
        id: &CommandId,
        editor: &mut Editor,
        args: &CommandArgs,
        current_time: ChartTimeMs,
        grid_density: f32,
        base_bpm: f32,
        speed_setting: u32,
        is_playing: bool,
        mode: ExecutionMode,
    ) -> Result<ScriptExecutionOutcome, ScriptError> {
        let tool = self
            .tools
            .iter()
            .find(|t| &t.info.id == id)
            .ok_or_else(|| ScriptError::NotFound(id.clone()))?;

        if let ScriptToolKind::AsyncEditing(steps) = &tool.info.kind {
            editor.begin_prompt(id.clone(), steps.clone(), Some(current_time))?;
            return Ok(ScriptExecutionOutcome {
                prompt_started: true,
                ..ScriptExecutionOutcome::default()
            });
        }

        let session = Rc::new(RefCell::new(ScriptSession::new(
            editor.chart().clone(),
            editor.group(),
            editor.selection().to_vec(),
            current_time,
            grid_density,
            base_bpm,
            speed_setting,
            is_playing,
        )));

        let call_args = match &tool.info.kind {
            ScriptToolKind::Quick => {
                let list = {
                    let s = session.borrow();
                    let items = s
                        .selected_ids
                        .iter()
                        .filter_map(|eid| LuaEventRef::from_id(&s, *eid))
                        .collect();
                    LuaList::from_events(items)
                };
                MultiValue::from_vec(vec![
                    list.into_lua(&self.lua)
                        .map_err(|e| ScriptError::Lua(e.to_string()))?,
                ])
            }
            ScriptToolKind::Parameterized(specs) => self.build_param_args(specs, args)?,
            ScriptToolKind::AsyncEditing(_) => unreachable!(),
        };

        self.invoke_and_finalize(tool, session, call_args, editor, mode)
    }

    /// Finishes an `AsyncEditing` tool once `editor.take_completed_prompt()` yields all picked values.
    #[allow(clippy::too_many_arguments)]
    pub fn complete_prompt(
        &self,
        completed: &CompletedPrompt,
        editor: &mut Editor,
        current_time: ChartTimeMs,
        grid_density: f32,
        base_bpm: f32,
        speed_setting: u32,
        is_playing: bool,
        mode: ExecutionMode,
    ) -> Result<ScriptExecutionOutcome, ScriptError> {
        let tool = self
            .tools
            .iter()
            .find(|t| t.info.id == completed.command_id)
            .ok_or_else(|| ScriptError::NotFound(completed.command_id.clone()))?;

        let session = Rc::new(RefCell::new(ScriptSession::new(
            editor.chart().clone(),
            editor.group(),
            completed.initial_selection.clone(),
            current_time,
            grid_density,
            base_bpm,
            speed_setting,
            is_playing,
        )));

        // Build `args` matching DEFINE.lua: `args[0]` = selectedNotes, `args[1..]` = captured prompt values.
        let mut items = Vec::with_capacity(1 + completed.values.len());
        {
            let s = session.borrow();
            let notes = s
                .selected_ids
                .iter()
                .filter_map(|eid| LuaEventRef::from_id(&s, *eid))
                .collect();
            items.push(LuaListItem::List(LuaList::from_events(notes)));
        }
        for (_, val) in &completed.values {
            match val {
                PromptValue::Timing(t) => items.push(LuaListItem::Int(t.0)),
                PromptValue::Position([x, y]) => {
                    items.push(LuaListItem::Vec2(LuaVec2 { x: *x, y: *y }))
                }
                PromptValue::Note(id) => {
                    let s = session.borrow();
                    if let Some(ev) = LuaEventRef::from_id(&s, *id) {
                        items.push(LuaListItem::Event(ev));
                    }
                }
            }
        }
        let arg_list = LuaList { items };
        let call_args = MultiValue::from_vec(vec![
            arg_list
                .into_lua(&self.lua)
                .map_err(|e| ScriptError::Lua(e.to_string()))?,
        ]);

        self.invoke_and_finalize(tool, session, call_args, editor, mode)
    }

    fn invoke_and_finalize(
        &self,
        tool: &RegisteredTool,
        session: Rc<RefCell<ScriptSession>>,
        call_args: MultiValue,
        editor: &mut Editor,
        mode: ExecutionMode,
    ) -> Result<ScriptExecutionOutcome, ScriptError> {
        self.lua.set_app_data(session.clone());
        let budget = self.install_budget_hook();

        let call_result = (|| -> mlua::Result<()> {
            let func: Function = self.lua.registry_value(&tool.callback)?;
            func.call::<()>(call_args)
        })();

        self.lua.remove_hook();
        let _ = self.lua.remove_app_data::<session::SharedSession>();

        if let Err(err) = call_result {
            if budget.get() == 0 {
                return Err(ScriptError::InstructionLimitExceeded);
            }
            return Err(ScriptError::Lua(err.to_string()));
        }

        let finished = session.borrow();
        let toasts = finished.toasts.clone();
        let logs = finished.logs.clone();
        let ops = finished.recorded_ops.clone();
        drop(finished);

        if ops.is_empty() {
            return Ok(ScriptExecutionOutcome {
                change: None,
                proposal: None,
                prompt_started: false,
                toasts,
                logs,
            });
        }

        let mut tx = Transaction::new(format!("Lua: {}", tool.info.name))
            .with_origin(EditOrigin::Script(tool.info.source_name.clone()))
            .with_expected_revision(editor.revision());
        for op in ops {
            tx.push(op);
        }

        match mode {
            ExecutionMode::Commit => {
                let change = editor.commit_transaction(tx)?;
                Ok(ScriptExecutionOutcome {
                    change: Some(change),
                    proposal: None,
                    prompt_started: false,
                    toasts,
                    logs,
                })
            }
            ExecutionMode::Preview => {
                let proposal = editor.propose_transaction(
                    StagingSource::ScriptPreview {
                        script_id: tool.info.id.as_str().to_owned(),
                    },
                    tx,
                )?;
                Ok(ScriptExecutionOutcome {
                    change: None,
                    proposal: Some(proposal),
                    prompt_started: false,
                    toasts,
                    logs,
                })
            }
        }
    }

    fn build_param_args(
        &self,
        specs: &[ParamSpec],
        args: &CommandArgs,
    ) -> Result<MultiValue, ScriptError> {
        let mut values = Vec::with_capacity(specs.len());
        for spec in specs {
            let provided = args.get(&spec.name).or(spec.default.as_ref());
            let Some(val) = provided else {
                if spec.required {
                    return Err(ScriptError::MissingParameter(spec.name.clone()));
                }
                values.push(Value::Nil);
                continue;
            };
            let lua_val = param_to_lua(&self.lua, spec, val)?;
            values.push(lua_val);
        }
        Ok(MultiValue::from_vec(values))
    }

    fn install_budget_hook(&self) -> Rc<Cell<u64>> {
        let remaining = Rc::new(Cell::new(self.max_instructions));
        let counter = remaining.clone();
        let step = 10_000u32;
        self.lua.set_hook(
            HookTriggers::new().every_nth_instruction(step),
            move |_, _| {
                let left = counter.get().saturating_sub(u64::from(step));
                counter.set(left);
                if left == 0 {
                    Err(mlua::Error::RuntimeError(
                        "instruction limit exceeded".into(),
                    ))
                } else {
                    Ok(VmState::Continue)
                }
            },
        );
        remaining
    }

    fn allocate_tool_id(&self, stem: &str, name: &str) -> CommandId {
        let slug: String = format!("{stem}.{name}")
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || matches!(c, '.' | '_' | '-') {
                    c.to_ascii_lowercase()
                } else {
                    '_'
                }
            })
            .collect();
        let base = format!("lua.{slug}");
        if !self.tools.iter().any(|t| t.info.id.as_str() == base) {
            return CommandId::new(base);
        }
        let mut suffix = 2usize;
        loop {
            let candidate = format!("{base}_{suffix}");
            if !self.tools.iter().any(|t| t.info.id.as_str() == candidate) {
                return CommandId::new(candidate);
            }
            suffix += 1;
        }
    }
}

fn param_to_lua(lua: &Lua, spec: &ParamSpec, value: &ParamValue) -> Result<Value, ScriptError> {
    let err = |detail: &str| ScriptError::InvalidParameter {
        name: spec.name.clone(),
        detail: detail.into(),
    };
    match spec.param_type {
        ParamType::String => match value {
            ParamValue::String(s) => s
                .clone()
                .into_lua(lua)
                .map_err(|e| ScriptError::Lua(e.to_string())),
            _ => Err(err("期望字符串")),
        },
        ParamType::Int | ParamType::Timing => match value {
            ParamValue::Int(n) => Ok(Value::Integer(*n)),
            ParamValue::Timing(t) => Ok(Value::Integer(t.0)),
            ParamValue::Float(f) => Ok(Value::Integer(f.round() as i64)),
            ParamValue::String(s) => s
                .trim()
                .parse::<i64>()
                .map(Value::Integer)
                .map_err(|_| err("期望整数")),
            _ => Err(err("期望整数")),
        },
        ParamType::Float => match value {
            ParamValue::Float(f) => Ok(Value::Number(*f)),
            ParamValue::Int(n) => Ok(Value::Number(*n as f64)),
            ParamValue::String(s) => s
                .trim()
                .parse::<f64>()
                .map(Value::Number)
                .map_err(|_| err("期望浮点数")),
            _ => Err(err("期望浮点数")),
        },
        ParamType::Bool => match value {
            ParamValue::Bool(b) => Ok(Value::Boolean(*b)),
            ParamValue::String(s) => match s.trim().to_ascii_lowercase().as_str() {
                "true" | "1" | "on" => Ok(Value::Boolean(true)),
                "false" | "0" | "off" => Ok(Value::Boolean(false)),
                _ => Err(err("期望布尔值")),
            },
            _ => Err(err("期望布尔值")),
        },
        ParamType::Position => match value {
            ParamValue::Position([x, y]) => LuaVec2 { x: *x, y: *y }
                .into_lua(lua)
                .map_err(|e| ScriptError::Lua(e.to_string())),
            _ => Err(err("期望坐标")),
        },
        ParamType::List => match value {
            ParamValue::List(items) => {
                let tbl = lua
                    .create_table()
                    .map_err(|e| ScriptError::Lua(e.to_string()))?;
                for (idx, item) in items.iter().enumerate() {
                    let lv = match item {
                        ParamValue::Int(n) => Value::Integer(*n),
                        ParamValue::Float(f) => Value::Number(*f),
                        ParamValue::Bool(b) => Value::Boolean(*b),
                        ParamValue::String(s) => s
                            .clone()
                            .into_lua(lua)
                            .map_err(|e| ScriptError::Lua(e.to_string()))?,
                        _ => Value::Nil,
                    };
                    tbl.set(idx + 1, lv)
                        .map_err(|e| ScriptError::Lua(e.to_string()))?;
                }
                Ok(Value::Table(tbl))
            }
            ParamValue::String(s) => {
                let tbl = lua
                    .create_table()
                    .map_err(|e| ScriptError::Lua(e.to_string()))?;
                for (idx, part) in s.split(',').enumerate() {
                    tbl.set(idx + 1, part.trim())
                        .map_err(|e| ScriptError::Lua(e.to_string()))?;
                }
                Ok(Value::Table(tbl))
            }
            _ => Err(err("期望列表")),
        },
    }
}
