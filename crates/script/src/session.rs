use std::cell::RefCell;
use std::rc::Rc;

use arcade_chart::{Chart, ChartTimeMs, EventId, TimingGroupId};
use arcade_editor::{ChangeSet, ChartOp, DocumentEngine, EditOrigin, Transaction};
use arcade_playback::Timeline;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScriptMessageKind {
    Info,
    Error,
    Top,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScriptMessage {
    pub kind: ScriptMessageKind,
    pub text: String,
}

/// Isolated execution sandbox held in `mlua`'s app data during one Lua invocation.
/// Every mutation runs immediately on the sandbox `DocumentEngine` AND records its `ChartOp`
/// so the complete edit batch can be replayed atomically onto the real `Editor` (commit or preview).
pub struct ScriptSession {
    pub engine: DocumentEngine,
    pub recorded_ops: Vec<ChartOp>,
    pub active_group: Option<TimingGroupId>,
    pub selected_ids: Vec<EventId>,
    pub current_time: ChartTimeMs,
    pub grid_density: f32,
    pub base_bpm: f32,
    pub speed_setting: u32,
    pub is_playing: bool,
    pub toasts: Vec<ScriptMessage>,
    pub logs: Vec<String>,
}

pub type SharedSession = Rc<RefCell<ScriptSession>>;

impl ScriptSession {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        chart: Chart,
        active_group: Option<TimingGroupId>,
        selected_ids: Vec<EventId>,
        current_time: ChartTimeMs,
        grid_density: f32,
        base_bpm: f32,
        speed_setting: u32,
        is_playing: bool,
    ) -> Self {
        Self {
            engine: DocumentEngine::new(chart),
            recorded_ops: Vec::new(),
            active_group,
            selected_ids,
            current_time,
            grid_density,
            base_bpm,
            speed_setting,
            is_playing,
            toasts: Vec::new(),
            logs: Vec::new(),
        }
    }

    pub fn apply_op(&mut self, op: ChartOp) -> mlua::Result<ChangeSet> {
        let mut tx = Transaction::new("lua-step").with_origin(EditOrigin::Script("sandbox".into()));
        tx.push(op.clone());
        let change = self
            .engine
            .commit(tx)
            .map_err(|err| mlua::Error::RuntimeError(err.message))?;
        self.recorded_ops.push(op);
        Ok(change)
    }

    pub fn group_id_from_number(&self, number: usize) -> mlua::Result<Option<TimingGroupId>> {
        if number == 0 {
            return Ok(None);
        }
        self.engine
            .chart()
            .timing_groups()
            .get(number - 1)
            .map(|group| Some(group.id))
            .ok_or_else(|| mlua::Error::RuntimeError(format!("TimingGroup {number} 不存在")))
    }

    pub fn group_number(&self, group: Option<TimingGroupId>) -> usize {
        group
            .and_then(|id| self.engine.chart().timing_group_number(id))
            .unwrap_or(0)
    }

    pub fn timeline(&self) -> Timeline {
        Timeline::new(self.engine.chart(), self.base_bpm, self.speed_setting)
    }
}
