mod actions;
mod arc_node;
mod batch;
mod commands;
mod draft;
mod drag;
mod engine;
mod menu;
mod prompt;
mod properties;
mod timing;

use std::collections::HashSet;

pub use actions::NoteAction;
pub use arc_node::ArcNodeEditingConfig;
use arco_chart::{
    ArcCurve, ArcLineType, ArcSpec, Chart, ChartTimeMs, EntityLocator, Event, EventId, EventKind,
    GroundLane, Tap, TimingGroupId,
};
use batch::Transfer;
pub use batch::{EditError, TransferMode};
pub use commands::{
    Availability, CommandArgs, CommandCategory, CommandDescriptor, CommandExecContext,
    CommandHandler, CommandId, CommandInvocation, CommandOutcome, CommandReadContext,
    CommandRegistry, ParamSpec, ParamType, ParamValue, TargetSelector, parse_curve,
};
use draft::{ArcStep, Draft, Reselect, standalone};
use drag::NoteDrag;
pub use drag::{ArcEnd, DragMode};
pub use engine::{
    ChangeSet, ChartOp, ChartQuery, ChartSummary, DocumentEngine, DryRunReport, EditOrigin,
    EngineError, EngineErrorKind, EventPatch, HistoryEntry, NoteFilter, ProposalSummary,
    QueriedEvent, StagingOverlay, StagingSource, Transaction,
};
pub use menu::{
    MenuCondition, MenuEntry, MenuLayout, MenuNode, MenuPage, MenuScript, RadialMenuModel,
    RadialMenuProfile, ResolvedMenuItem,
};
pub use prompt::{CompletedPrompt, InteractivePrompt, PromptKind, PromptStep, PromptValue};
pub use properties::{Property, PropertyField, PropertyState};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Tool {
    #[default]
    Select,
    Tap,
    Hold,
    Arc,
    ArcTap,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReselectField {
    Timing,
    EndTiming,
    StartPosition,
    EndPosition,
    Lane,
}

#[derive(Clone, Copy, Debug)]
pub struct GroundPoint {
    pub time: ChartTimeMs,
    pub lane: u8,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Pointer {
    pub ground: Option<GroundPoint>,
    pub coordinates: Option<[f32; 2]>,
    pub note: Option<EventId>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SelectionModifiers {
    pub multiple: bool,
    pub range: bool,
}

#[derive(Clone, Copy)]
pub struct DraftPreview<'a> {
    pub notes: &'a [DraftNote],
    hidden: Option<&'a HashSet<EventId>>,
    pub chart: Option<&'a Chart>,
}

impl<'a> DraftPreview<'a> {
    pub fn hides(&self, id: EventId) -> bool {
        self.hidden.is_some_and(|ids| ids.contains(&id))
            || (self.hidden.is_none() && self.notes.iter().any(|note| note.replaces == Some(id)))
    }

    pub fn group_attributes(
        &self,
        fallback: &'a Chart,
        group: TimingGroupId,
    ) -> Option<&'a arco_chart::TimingGroupAttributes> {
        self.chart
            .and_then(|chart| chart.timing_group(group))
            .or_else(|| fallback.timing_group(group))
            .map(|g| &g.attributes)
    }
}

pub struct DraftNote {
    pub group: Option<TimingGroupId>,
    pub event: Event,
    pub(crate) replaces: Option<EventId>,
    pub only_taps: bool,
}

pub struct Editor {
    engine: DocumentEngine,
    selection: Vec<EventId>,
    range_anchor: Option<ChartTimeMs>,
    draft: Option<Draft>,
    ghost: Option<DraftNote>,
    note_drag: Option<NoteDrag>,
    drag_mode: DragMode,
    arc_node_editing: ArcNodeEditingConfig,
    transfer: Option<Transfer>,
    prompt: Option<InteractivePrompt>,
    completed_prompt: Option<CompletedPrompt>,
    group: Option<TimingGroupId>,
    tool: Tool,
    enabled: bool,
    single_arc_tap: bool,
    arc_void: bool,
    arc_color: i32,
    arc_curve: ArcCurve,
}

impl Editor {
    pub fn new(chart: Chart) -> Self {
        Self {
            engine: DocumentEngine::new(chart),
            selection: Vec::new(),
            range_anchor: None,
            draft: None,
            ghost: None,
            note_drag: None,
            drag_mode: DragMode::default(),
            arc_node_editing: ArcNodeEditingConfig::default(),
            transfer: None,
            prompt: None,
            completed_prompt: None,
            group: None,
            tool: Tool::Select,
            enabled: false,
            single_arc_tap: false,
            arc_void: false,
            arc_color: 0,
            arc_curve: ArcCurve::S,
        }
    }

    pub fn bind_stage(&mut self, library: arco_chart::StageLibrary) -> bool {
        self.engine.bind_stage(library)
    }

    pub fn bind_curves(&mut self, library: arco_chart::CurveLibrary) -> bool {
        self.engine.bind_curves(library)
    }

    pub fn engine(&self) -> &DocumentEngine {
        &self.engine
    }

    pub fn query(&self) -> ChartQuery<'_> {
        self.engine.query()
    }

    pub fn chart(&self) -> &Chart {
        self.engine.chart()
    }

    pub fn selection(&self) -> &[EventId] {
        &self.selection
    }

    pub fn set_selection(&mut self, ids: impl IntoIterator<Item = EventId>) {
        self.selection.clear();
        let chart = self.engine.chart();
        for id in ids {
            if chart.contains_id(id) {
                select_id(&mut self.selection, id);
            }
        }
        self.range_anchor = None;
        self.ghost = None;
    }

    pub fn revision(&self) -> u64 {
        self.engine.revision()
    }

    pub fn set_history_capacity(&mut self, size: usize) {
        self.engine.set_history_capacity(size);
    }

    pub fn history_entries(&self) -> Vec<HistoryEntry> {
        self.engine.history_entries()
    }

    pub fn take_changes(&mut self) -> Vec<ChangeSet> {
        self.engine.drain_changes()
    }

    pub fn staging(&self) -> Option<&StagingOverlay> {
        self.engine.staging()
    }

    pub fn commit_transaction(&mut self, tx: Transaction) -> Result<ChangeSet, EngineError> {
        if self.has_operation() {
            return Err(EditError::OperationInProgress.into());
        }
        let change = self.engine.commit(tx)?;
        self.prune_selection();
        Ok(change)
    }

    pub fn dry_run_transaction(&self, tx: &Transaction) -> Result<DryRunReport, EngineError> {
        self.engine.dry_run(tx)
    }

    pub fn propose_transaction(
        &mut self,
        source: StagingSource,
        tx: Transaction,
    ) -> Result<ProposalSummary, EngineError> {
        if self.has_operation() {
            return Err(EditError::OperationInProgress.into());
        }
        self.engine.propose(source, tx)
    }

    pub fn accept_proposal(&mut self) -> Result<ChangeSet, EngineError> {
        if self.has_operation() {
            return Err(EditError::OperationInProgress.into());
        }
        let change = self.engine.accept_proposal()?;
        self.prune_selection();
        Ok(change)
    }

    pub fn reject_proposal(&mut self) -> bool {
        self.engine.reject_proposal()
    }

    pub fn set_audio_offset(&mut self, offset: i32) -> Result<(), EditError> {
        self.require_idle()?;
        let mut tx = Transaction::new("修改音频偏移");
        tx.set_audio_offset(ChartTimeMs(i64::from(offset)));
        self.commit_user_tx(tx).map(|_| ())
    }

    pub fn can_undo(&self) -> bool {
        self.engine.can_undo()
    }

    pub fn can_redo(&self) -> bool {
        !self.has_operation() && self.engine.can_redo()
    }

    pub fn begin_prompt(
        &mut self,
        command_id: CommandId,
        steps: Vec<PromptStep>,
        fallback_time: Option<ChartTimeMs>,
    ) -> Result<(), EngineError> {
        if self.has_operation() {
            return Err(EditError::OperationInProgress.into());
        }
        let prompt =
            InteractivePrompt::new(command_id, self.selection.clone(), steps, fallback_time)
                .ok_or_else(|| {
                    EngineError::new(EngineErrorKind::InvalidValue, "交互采点步骤不能为空")
                })?;
        self.prompt = Some(prompt);
        self.completed_prompt = None;
        self.range_anchor = None;
        self.ghost = None;
        Ok(())
    }

    pub fn active_prompt(&self) -> Option<&InteractivePrompt> {
        self.prompt.as_ref()
    }

    pub fn take_completed_prompt(&mut self) -> Option<CompletedPrompt> {
        self.completed_prompt.take()
    }

    pub fn has_operation(&self) -> bool {
        self.draft.is_some()
            || self.transfer.is_some()
            || self.prompt.is_some()
            || self.is_dragging_note()
    }

    pub fn group(&self) -> Option<TimingGroupId> {
        self.group
    }

    /// Group time drags snap to the grid of the first selected note.
    pub fn interaction_group(&self) -> Option<TimingGroupId> {
        if self.is_dragging_selection()
            && self.drag_mode == DragMode::Time
            && let Some(note) = self
                .selection
                .first()
                .and_then(|id| self.chart().locate_note(*id))
        {
            return note.location.group;
        }
        self.group
    }

    pub fn active_tool(&self) -> Tool {
        if self.enabled {
            self.tool
        } else {
            Tool::Select
        }
    }

    pub fn creation_enabled(&self) -> bool {
        self.enabled
    }

    pub fn creation_arc_options(&self) -> (i32, ArcLineType, ArcCurve) {
        let line = if self.arc_void {
            ArcLineType::Void
        } else {
            ArcLineType::Normal
        };
        (self.arc_color, line, self.arc_curve)
    }

    pub fn arc_tap_standalone(&self) -> bool {
        self.single_arc_tap
    }

    pub fn range_anchor(&self) -> Option<ChartTimeMs> {
        self.range_anchor
    }

    pub fn wall_time(&self) -> Option<ChartTimeMs> {
        if self.is_dragging_note() {
            return self.drag_wall().map(|(time, _)| time);
        }
        if let Some(prompt) = &self.prompt {
            return prompt.wall_time();
        }
        self.draft.as_ref()?.wall_time()
    }

    pub fn shows_track_cursor(&self) -> bool {
        if let Some(prompt) = &self.prompt {
            return prompt.shows_track_cursor();
        }
        self.wall_time().is_none() && (self.enabled || self.has_operation())
    }

    pub fn wall_follows_track(&self) -> bool {
        matches!(
            self.draft,
            Some(Draft::Arc {
                step: ArcStep::EndTiming,
                ..
            })
        ) || self.ghost.as_ref().is_some_and(|note| note.only_taps)
    }

    pub fn wants_motion(&self) -> bool {
        self.has_operation() || self.active_tool() == Tool::ArcTap
    }

    pub fn status(&self) -> &'static str {
        if let Some(transfer) = &self.transfer {
            return transfer.status();
        }
        if let Some(draft) = &self.draft {
            return draft.status();
        }
        if let Some(prompt) = &self.prompt {
            return match prompt.current_step().map(|step| &step.kind) {
                Some(PromptKind::Timing) => "选取交互时刻",
                Some(PromptKind::Position { .. }) => "选取交互空间坐标",
                Some(PromptKind::Note) => "选取交互音符",
                None => "交互采点",
            };
        }
        if let Some(staging) = self.engine.staging() {
            return match staging.source() {
                StagingSource::ScriptPreview { .. } => "脚本预览",
                StagingSource::AgentProposal { .. } => "AI 提议预览",
            };
        }
        match self.active_tool() {
            Tool::Select => "选择",
            Tool::Tap => "Tap",
            Tool::Hold => "Hold",
            Tool::Arc => "Arc",
            Tool::ArcTap => {
                if self.single_arc_tap {
                    "单独 ArcTap"
                } else {
                    "附着 ArcTap"
                }
            }
        }
    }

    pub fn staging_preview(&self) -> Option<DraftPreview<'_>> {
        self.engine.staging().map(StagingOverlay::as_draft_preview)
    }

    pub fn preview(&self) -> Option<DraftPreview<'_>> {
        if let Some(transfer) = &self.transfer {
            return Some(transfer.preview());
        }
        if let Some(notes) = self
            .note_drag
            .as_ref()
            .map(NoteDrag::drafts)
            .or_else(|| self.draft.as_ref().and_then(Draft::reselect_notes))
            .or_else(|| self.ghost.as_ref().map(std::slice::from_ref))
        {
            return Some(DraftPreview {
                notes,
                hidden: self.note_drag.as_ref().and_then(NoteDrag::hidden),
                chart: None,
            });
        }
        self.staging_preview()
    }

    pub fn activate(&mut self, tool: Tool) {
        if self.has_operation() {
            return;
        }
        self.enabled = tool != Tool::Select;
        self.change_creation_tool(tool);
    }

    pub fn select_creation_tool(&mut self, tool: Tool) {
        if self.enabled && !self.has_operation() {
            self.change_creation_tool(tool);
        }
    }

    pub fn toggle_creation(&mut self) {
        self.enabled = !self.enabled;
        self.change_creation_tool(Tool::Select);
    }

    pub fn inherit_creation_settings(&mut self, previous: &Self) {
        self.enabled = previous.enabled;
        self.drag_mode = previous.drag_mode;
        self.arc_node_editing = previous.arc_node_editing;
        self.tool = previous.tool;
        self.single_arc_tap = previous.single_arc_tap;
        self.arc_void = previous.arc_void;
        self.arc_color = previous.arc_color;
        self.arc_curve = previous.arc_curve;
    }

    fn change_creation_tool(&mut self, tool: Tool) {
        if self.tool != tool {
            self.tool = tool;
            self.single_arc_tap = false;
        }
        if !self.has_operation() {
            self.ghost = None;
        }
    }

    pub fn next_group(&mut self) {
        if self.has_operation() {
            return;
        }
        let next = self
            .group
            .and_then(|id| self.chart().timing_group_number(id))
            .unwrap_or_default();
        self.group = self.chart().timing_groups().get(next).map(|group| group.id);
        self.ghost = None;
    }

    pub fn toggle_arc_tap_mode(&mut self) {
        self.set_arc_tap_standalone(!self.single_arc_tap);
    }

    pub fn set_arc_tap_standalone(&mut self, standalone: bool) {
        if !self.has_operation() && self.active_tool() == Tool::ArcTap {
            self.single_arc_tap = standalone;
            self.ghost = None;
        }
    }

    pub fn set_creation_arc_curve(&mut self, curve: ArcCurve) {
        if !self.has_operation() && self.active_tool() == Tool::Arc {
            self.arc_curve = curve;
            self.ghost = None;
        }
    }

    pub fn toggle_arc_line(&mut self) {
        self.set_creation_arc_line(!self.arc_void);
    }

    pub fn set_creation_arc_line(&mut self, void: bool) {
        if !self.has_operation() && self.active_tool() == Tool::Arc {
            self.arc_void = void;
        }
    }

    pub fn toggle_arc_color(&mut self) {
        self.set_creation_arc_color(i32::from(self.arc_color == 0));
    }

    pub fn set_creation_arc_color(&mut self, color: i32) {
        if !self.has_operation() && self.active_tool() == Tool::Arc && (0..=3).contains(&color) {
            self.arc_color = color;
        }
    }

    pub fn cycle_arc_curve(&mut self) {
        if self.has_operation() || self.active_tool() != Tool::Arc {
            return;
        }
        use ArcCurve::{B, S, Si, SiSi, SiSo, So, SoSi, SoSo};
        self.arc_curve = match self.arc_curve {
            S => B,
            B => Si,
            Si => So,
            So => SiSi,
            SiSi => SoSo,
            SoSo => SiSo,
            SiSo => SoSi,
            SoSi => S,
        };
    }

    /// Cancels only active pointer/keyboard editing interactions, preserving any staged MCP proposal.
    pub fn cancel_interaction(&mut self) -> bool {
        self.ghost = None;
        self.range_anchor = None;
        if self.cancel_note_drag() {
            return true;
        }
        if self.prompt.take().is_some() {
            self.completed_prompt = None;
            return true;
        }
        if self.transfer.take().is_some() {
            return true;
        }
        match self.draft.take() {
            Some(Draft::Reselect(edit)) => {
                self.selection.push(edit.id);
                true
            }
            Some(_) => true,
            None => false,
        }
    }

    pub fn cancel(&mut self) -> bool {
        if self.cancel_pending() {
            return true;
        }
        if self.selection.is_empty() {
            return false;
        }
        self.set_selection([]);
        true
    }

    fn cancel_pending(&mut self) -> bool {
        self.cancel_interaction() || self.engine.reject_proposal()
    }

    pub fn end_range_selection(&mut self) {
        self.range_anchor = None;
    }

    pub fn begin_reselect(&mut self, field: ReselectField) {
        if self.has_operation() {
            return;
        }
        if let [id] = self.selection.as_slice()
            && let Some(note) = self.chart().locate_note(*id)
            && let Some(reselect) = Reselect::new(self, note, *id, field)
        {
            let draft = Draft::Reselect(reselect);
            self.ghost = None;
            self.draft = Some(draft);
            self.selection.clear();
            self.range_anchor = None;
        }
    }

    pub fn move_pointer(&mut self, pointer: Pointer) {
        let pointer = pointer.for_chart();
        if let Some(transfer) = &mut self.transfer {
            if let Some(point) = pointer.ground {
                transfer.update(point.time);
            }
        } else if let Some(draft) = &mut self.draft {
            draft.update(pointer);
            self.ghost = draft.ghost(self.group);
        } else {
            self.ghost = self
                .attached_target(pointer)
                .map(|(group, _, spec, time)| draft::ghost_arc(group, spec, Some(time), true));
        }
    }

    pub fn click(&mut self, pointer: Pointer, modifiers: SelectionModifiers) {
        if self.is_dragging_note() {
            return;
        }
        let pointer = pointer.for_chart();
        if let Some(mut prompt) = self.prompt.take() {
            if let Some(completed) = prompt.accept_click(pointer) {
                self.completed_prompt = Some(completed);
            } else {
                self.prompt = Some(prompt);
            }
            return;
        }
        if self.transfer.is_some() {
            if let Some(point) = pointer.ground {
                self.confirm_transfer(point.time, modifiers.multiple);
            }
            return;
        }
        if let Some(mut draft) = self.draft.take() {
            draft.update(pointer);
            if let Some(commit) = draft.confirm(pointer) {
                self.ghost = None;
                self.commit(commit);
            } else {
                self.ghost = draft.ghost(self.group);
                self.draft = Some(draft);
            }
            return;
        }
        if !modifiers.range {
            self.end_range_selection();
        }
        if self.select(pointer, modifiers) || self.active_tool() == Tool::Select {
            return;
        }
        if let Some(point) = pointer.ground {
            self.begin_creation(point, pointer);
        }
    }

    pub fn undo(&mut self) {
        if !self.cancel_pending() && self.engine.undo().is_some() {
            self.prune_selection();
        }
    }

    pub fn redo(&mut self) {
        if self.can_redo() && self.engine.redo().is_some() {
            self.prune_selection();
        }
    }

    pub(crate) fn prune_selection(&mut self) {
        let chart = self.engine.chart();
        self.selection.retain(|id| chart.contains_id(*id));
        self.group = self.group.filter(|id| chart.timing_group(*id).is_some());
        self.ghost = None;
    }

    pub fn delete_selection(&mut self) {
        if self.has_operation() || self.selection.is_empty() {
            return;
        }
        let ids: HashSet<_> = self.selection.iter().copied().collect();
        let mut tx = Transaction::new("删除所选音符");
        self.push_removal_ops(&ids, &mut tx);
        let _ = self.commit_user_tx(tx);
        self.selection.clear();
    }

    pub(crate) fn push_removal_ops(&self, ids: &HashSet<EventId>, tx: &mut Transaction) {
        let mut taps = Vec::new();
        let mut events = Vec::new();
        for &id in ids {
            match self.chart().locator(id) {
                Some(EntityLocator::Event(_)) => events.push(id),
                Some(EntityLocator::ArcTap { parent, .. }) if !ids.contains(&parent) => {
                    let carrier = self.chart().locate_note(parent).is_some_and(|note| {
                        matches!(&note.event.kind, EventKind::Arc(arc)
                            if batch::is_standalone_carrier(arc)
                                && arc.taps().iter().all(|tap| ids.contains(&tap.id)))
                    });
                    if carrier {
                        events.push(parent);
                    } else {
                        taps.push(id);
                    }
                }
                _ => {}
            }
        }
        taps.sort();
        events.sort();
        events.dedup();
        for id in taps {
            tx.delete_arc_tap(id);
        }
        for id in events {
            tx.delete_event(id);
        }
    }

    pub(crate) fn commit_user_tx(&mut self, tx: Transaction) -> Result<ChangeSet, EditError> {
        let change = self
            .engine
            .commit(tx)
            .map_err(|error| error.to_edit_error())?;
        self.ghost = None;
        Ok(change)
    }

    fn begin_creation(&mut self, point: GroundPoint, pointer: Pointer) {
        match self.active_tool() {
            Tool::Tap => {
                let mut tx = Transaction::new("创建 Tap");
                tx.create_event(
                    self.group,
                    EventKind::Tap(Tap {
                        timing: point.time,
                        lane: GroundLane::Number(point.lane),
                    }),
                );
                let _ = self.commit_user_tx(tx);
            }
            Tool::Hold => {
                self.draft = Some(Draft::hold(point));
                self.selection.clear();
                self.range_anchor = None;
                self.move_pointer(pointer);
            }
            Tool::Arc => {
                self.selection.clear();
                self.range_anchor = None;
                let (color, line_type, curve) = self.creation_arc_options();
                self.draft = Some(Draft::Arc {
                    spec: draft::arc(point.time, [0.0; 2], color, line_type, curve),
                    step: ArcStep::StartPosition,
                });
                self.move_pointer(pointer);
            }
            Tool::ArcTap if self.single_arc_tap => {
                self.selection.clear();
                self.range_anchor = None;
                self.draft = Some(Draft::Standalone(standalone(
                    point.time,
                    [0.0; 2],
                    self.arc_color,
                )));
                self.move_pointer(pointer);
            }
            Tool::ArcTap => {
                if let Some((_, parent, _, time)) = self.attached_target(pointer) {
                    let mut tx = Transaction::new("添加附着 ArcTap");
                    tx.add_arc_tap(parent, time);
                    let _ = self.commit_user_tx(tx);
                }
            }
            Tool::Select => unreachable!(),
        }
    }

    fn attached_target(
        &self,
        pointer: Pointer,
    ) -> Option<(Option<TimingGroupId>, EventId, ArcSpec, ChartTimeMs)> {
        if self.active_tool() != Tool::ArcTap || self.single_arc_tap {
            return None;
        }
        let [parent] = self.selection.as_slice() else {
            return None;
        };
        let time = pointer.ground?.time;
        let target = self.chart().locate_note(*parent)?;
        let EventKind::Arc(note) = &target.event.kind else {
            return None;
        };
        let spec = &note.spec;
        if target.child.is_some()
            || spec.line_type == ArcLineType::Normal
            || spec.timing >= spec.end_timing
            || !(spec.timing..=spec.end_timing).contains(&time)
        {
            return None;
        }
        Some((target.location.group, *parent, spec.clone(), time))
    }

    fn commit(&mut self, change: draft::Commit) {
        let mut tx = Transaction::new("视口创建");
        match change {
            draft::Commit::Hold(note) => {
                tx.label = "创建 Hold".into();
                tx.create_event(self.group, EventKind::Hold(note));
            }
            draft::Commit::Arc(spec, tap) => {
                tx.label = if tap.is_some() {
                    "创建单独 ArcTap".into()
                } else {
                    "创建 Arc".into()
                };
                tx.create_arc(self.group, spec, tap.into_iter().collect());
            }
            draft::Commit::Reselect { selected_id, notes } => {
                self.selection.push(selected_id);
                tx.label = "重选音符属性".into();
                self.replace_drafts(&mut tx, notes);
                let _ = self.commit_user_tx(tx);
                return;
            }
        }
        let Ok(committed) = self.commit_user_tx(tx) else {
            return;
        };
        let Some(&id) = committed.created_events.first() else {
            return;
        };
        let selected = match &self.chart().locate_note(id).unwrap().event.kind {
            EventKind::Arc(arc) if arc.taps().len() == 1 => arc.taps()[0].id,
            _ => id,
        };
        if !self.selection.contains(&selected) {
            self.selection.push(selected);
        }
    }

    fn replace_drafts(&self, tx: &mut Transaction, notes: Vec<DraftNote>) {
        for DraftNote { event, .. } in notes {
            if self
                .chart()
                .locate_note(event.id)
                .is_some_and(|note| *note.event != event)
            {
                tx.replace_event(event.id, event.kind);
            }
        }
    }

    fn select(&mut self, pointer: Pointer, modifiers: SelectionModifiers) -> bool {
        if modifiers.range
            && let Some(point) = pointer.ground
        {
            if let Some(anchor) = self.range_anchor.take() {
                self.select_range(anchor, point.time, modifiers.multiple);
                return true;
            }
            self.range_anchor = Some(point.time);
        }
        if let Some(id) = pointer.note
            && self.chart().locate_note(id).is_some_and(|note| {
                matches!(
                    note.event.kind,
                    EventKind::Tap(_) | EventKind::Hold(_) | EventKind::Arc(_)
                )
            })
        {
            if !modifiers.multiple {
                self.selection.clear();
            }
            if let Some(index) = self.selection.iter().position(|current| *current == id) {
                self.selection.remove(index);
            } else {
                self.selection.push(id);
            }
            return true;
        }
        if !self.selection.is_empty() && self.attached_target(pointer).is_none() {
            if !modifiers.multiple {
                self.set_selection([]);
            }
            return true;
        }
        false
    }

    fn select_range(&mut self, a: ChartTimeMs, b: ChartTimeMs, multiple: bool) {
        if !multiple {
            self.selection.clear();
        }
        let range = a.min(b)..=a.max(b);
        let mut holds = Vec::new();
        let mut arcs = Vec::new();
        for (_, event) in self.engine.chart().entries() {
            match &event.kind {
                EventKind::Tap(note) if range.contains(&note.timing) => {
                    select_id(&mut self.selection, event.id)
                }
                EventKind::Hold(note)
                    if range.contains(&note.timing) && range.contains(&note.end_timing) =>
                {
                    holds.push(event.id)
                }
                EventKind::Arc(note) => {
                    if range.contains(&note.spec.timing) && range.contains(&note.spec.end_timing) {
                        arcs.push(event.id);
                    }
                    if note.spec.timing <= *range.end() && note.spec.end_timing >= *range.start() {
                        for tap in note.taps() {
                            if range.contains(&tap.timing) {
                                arcs.push(tap.id);
                            }
                            if note.spec.end_timing.0.checked_sub(note.spec.timing.0) == Some(1) {
                                arcs.push(event.id);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        for id in holds.into_iter().chain(arcs) {
            select_id(&mut self.selection, id);
        }
    }
}

impl Pointer {
    fn for_chart(self) -> Self {
        Self {
            ground: self
                .ground
                .filter(|point| point.lane <= 5 && i32::try_from(point.time.0).is_ok()),
            coordinates: self
                .coordinates
                .filter(|point| point.iter().all(|coord| coord.is_finite())),
            note: self.note,
        }
    }
}

fn select_id(selection: &mut Vec<EventId>, id: EventId) {
    if !selection.contains(&id) {
        selection.push(id);
    }
}
