mod actions;
mod batch;
mod draft;
mod history;
mod properties;
mod timing;

use std::collections::HashSet;

pub use actions::NoteAction;
use arcade_chart::{
    ArcCurve, ArcLineType, ArcSpec, Chart, ChartTimeMs, Event, EventId, EventKind, GroundLane, Tap,
    TimingGroupId,
};
use batch::Transfer;
pub use batch::{EditError, TransferMode};
use draft::{ArcStep, Draft, Reselect, standalone};
use history::{Edit, History};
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
}

impl DraftPreview<'_> {
    pub fn hides(&self, id: EventId) -> bool {
        self.hidden.is_some_and(|ids| ids.contains(&id))
            || (self.hidden.is_none() && self.notes.iter().any(|note| note.replaces == Some(id)))
    }
}

pub struct DraftNote {
    pub group: Option<TimingGroupId>,
    pub event: Event,
    replaces: Option<EventId>,
    pub only_taps: bool,
}

pub struct Editor {
    chart: Chart,
    history: History,
    selection: Vec<EventId>,
    range_anchor: Option<ChartTimeMs>,
    draft: Option<Draft>,
    ghost: Option<DraftNote>,
    transfer: Option<Transfer>,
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
            chart,
            history: History::default(),
            selection: Vec::new(),
            range_anchor: None,
            draft: None,
            ghost: None,
            transfer: None,
            group: None,
            tool: Tool::Select,
            enabled: false,
            single_arc_tap: false,
            arc_void: false,
            arc_color: 0,
            arc_curve: ArcCurve::S,
        }
    }

    pub fn chart(&self) -> &Chart {
        &self.chart
    }
    pub fn selection(&self) -> &[EventId] {
        &self.selection
    }
    pub fn revision(&self) -> u64 {
        self.history.revision()
    }
    pub fn set_history_capacity(&mut self, size: usize) {
        self.history.set_capacity(size);
    }

    pub fn set_audio_offset(&mut self, offset: i32) -> Result<(), EditError> {
        self.require_idle()?;
        let before = self.chart.audio_offset;
        let after = ChartTimeMs(i64::from(offset));
        if before != after {
            self.chart.audio_offset = after;
            self.history.record_offset(before, after);
        }
        Ok(())
    }
    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }
    pub fn can_redo(&self) -> bool {
        !self.has_operation() && self.history.can_redo()
    }
    pub fn has_operation(&self) -> bool {
        self.draft.is_some() || self.transfer.is_some()
    }
    pub fn group(&self) -> Option<TimingGroupId> {
        self.group
    }
    /// The cursor uses the active grid even when it is editing a note from another group.
    pub fn interaction_group(&self) -> Option<TimingGroupId> {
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
        self.draft.as_ref()?.wall_time()
    }
    pub fn shows_track_cursor(&self) -> bool {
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
        self.draft.as_ref().map_or_else(
            || match self.active_tool() {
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
            },
            Draft::status,
        )
    }

    pub fn preview(&self) -> Option<DraftPreview<'_>> {
        if let Some(transfer) = &self.transfer {
            return Some(transfer.preview());
        }
        let ghost = self.ghost.as_ref()?;
        Some(DraftPreview {
            notes: std::slice::from_ref(ghost),
            hidden: None,
        })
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
            .and_then(|id| self.chart.timing_group_number(id))
            .unwrap_or_default();
        self.group = self.chart.timing_groups().get(next).map(|group| group.id);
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
        if !self.has_operation() && self.active_tool() == Tool::Arc {
            self.arc_void = !self.arc_void;
        }
    }

    pub fn toggle_arc_color(&mut self) {
        if !self.has_operation() && self.active_tool() == Tool::Arc {
            self.arc_color ^= 1;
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

    pub fn cancel(&mut self) -> bool {
        self.ghost = None;
        self.range_anchor = None;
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

    pub fn end_range_selection(&mut self) {
        self.range_anchor = None;
    }

    pub fn begin_reselect(&mut self, field: ReselectField) {
        if self.has_operation() {
            return;
        }
        if let [id] = self.selection.as_slice()
            && let Some(note) = self.chart.locate_note(*id)
            && let Some(reselect) = Reselect::new(note, *id, field)
        {
            let draft = Draft::Reselect(reselect);
            self.ghost = Some(draft.ghost(self.group));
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
            self.ghost = Some(draft.ghost(self.group));
        } else {
            self.ghost = self
                .attached_target(pointer)
                .map(|(group, _, spec, time)| draft::ghost_arc(group, spec, Some(time), true));
        }
    }

    pub fn click(&mut self, pointer: Pointer, modifiers: SelectionModifiers) {
        let pointer = pointer.for_chart();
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
                self.ghost = Some(draft.ghost(self.group));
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
        if !self.cancel() && self.history.undo(&mut self.chart) {
            self.prune_selection();
        }
    }

    pub fn redo(&mut self) {
        if self.can_redo() && self.history.redo(&mut self.chart) {
            self.prune_selection();
        }
    }

    fn prune_selection(&mut self) {
        self.selection
            .retain(|id| self.chart.locate_note(*id).is_some());
        self.group = self
            .group
            .filter(|id| self.chart.timing_group(*id).is_some());
        self.ghost = None;
    }

    pub fn delete_selection(&mut self) {
        if self.has_operation() {
            return;
        }
        let edits = self.removal_edits(&self.selection.iter().copied().collect());
        self.apply_edits(edits);
        self.selection.clear();
    }

    fn removal_edits(&self, ids: &HashSet<EventId>) -> Vec<Edit> {
        if ids.is_empty() {
            return Vec::new();
        }
        let mut edits = Vec::new();
        for (location, event) in self.chart.entries() {
            let after = if ids.contains(&event.id) {
                None
            } else if matches!(&event.kind, EventKind::Arc(arc)
                if arc.taps().iter().any(|tap| ids.contains(&tap.id)))
            {
                let mut remaining = event.clone();
                remaining.retain_arc_taps(|id| !ids.contains(&id));
                Some(remaining)
            } else {
                continue;
            };
            edits.push(Edit {
                location,
                before: Some(event.clone()),
                after,
            });
        }
        edits.reverse();
        edits
    }

    fn apply_edits(&mut self, edits: Vec<Edit>) {
        for edit in &edits {
            edit.apply(&mut self.chart, true);
        }
        self.history.record(edits);
        self.ghost = None;
    }

    fn begin_creation(&mut self, point: GroundPoint, pointer: Pointer) {
        match self.active_tool() {
            Tool::Tap => {
                let tap = Tap {
                    timing: point.time,
                    lane: GroundLane::Number(point.lane),
                };
                let id = self.push_event(self.group, EventKind::Tap(tap));
                self.record_addition(id);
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
                    let note = self.chart.locate_note(parent).unwrap();
                    let (location, before) = (note.location, note.event.clone());
                    self.chart.add_arc_tap(parent, time).unwrap();
                    let after = self.chart.locate_note(parent).unwrap().event.clone();
                    self.history.record(vec![Edit {
                        location,
                        before: Some(before),
                        after: Some(after),
                    }]);
                    self.ghost = None;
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
        let target = self.chart.locate_note(*parent)?;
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
        let id = match change {
            draft::Commit::Hold(note) => self.push_event(self.group, EventKind::Hold(note)),
            draft::Commit::Arc(spec, tap) => self.push_arc(self.group, spec, tap),
            draft::Commit::Reselect { edit, id } => {
                self.selection.push(id);
                if edit.before == edit.after {
                    return;
                }
                self.apply_edits(vec![edit]);
                return;
            }
        };
        self.record_addition(id);
        let selected = match &self.chart.locate_note(id).unwrap().event.kind {
            EventKind::Arc(arc) if arc.taps().len() == 1 => arc.taps()[0].id,
            _ => id,
        };
        if !self.selection.contains(&selected) {
            self.selection.push(selected);
        }
    }

    fn push_arc(
        &mut self,
        group: Option<TimingGroupId>,
        spec: ArcSpec,
        tap: Option<ChartTimeMs>,
    ) -> EventId {
        match group {
            Some(group) => self.chart.push_group_arc(group, spec, tap).unwrap(),
            None => self.chart.push_arc(spec, tap),
        }
    }

    fn record_addition(&mut self, id: EventId) {
        self.history.record(vec![self.addition(id)]);
    }

    fn addition(&self, id: EventId) -> Edit {
        let found = self.chart.locate_note(id).unwrap();
        Edit {
            location: found.location,
            before: None,
            after: Some(found.event.clone()),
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
            && self.chart.locate_note(id).is_some_and(|note| {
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
        if !modifiers.multiple && self.attached_target(pointer).is_none() {
            self.selection.clear();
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
        for (_, event) in self.chart.entries() {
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
