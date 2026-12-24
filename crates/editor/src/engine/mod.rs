mod ops;
mod query;
mod transaction;

use std::collections::{HashSet, VecDeque};

use arco_chart::{
    ArcLineType, ArcSpec, ArcTap, Chart, ChartFault, ChartTimeMs, EntityLocator, Event, EventId,
    EventKind, EventLocation, Timing, TimingGroup, TimingGroupAttributes, TimingGroupId,
    scan_faults,
};

use crate::{DraftNote, DraftPreview};

pub use ops::{ChartOp, EventPatch};
pub use query::{ChartQuery, ChartSummary, NoteFilter, QueriedEvent};
pub use transaction::{
    ChangeSet, DryRunReport, EditOrigin, EngineError, EngineErrorKind, HistoryEntry,
    ProposalSummary, StagingSource, Transaction,
};

const MAX_PENDING_CHANGES: usize = 128;

/// Reversible atomic mutation step applied inside a transaction.
#[derive(Clone, Debug)]
enum UndoStep {
    EventInserted {
        location: EventLocation,
        event: Event,
    },
    EventRemoved {
        location: EventLocation,
        event: Event,
    },
    EventReplaced {
        location: EventLocation,
        before: Event,
        after: Event,
    },
    EventMoved {
        id: EventId,
        from: EventLocation,
        to: EventLocation,
    },
    ArcTapAdded {
        parent: EventId,
        index: usize,
        tap: ArcTap,
    },
    ArcTapRemoved {
        parent: EventId,
        index: usize,
        tap: ArcTap,
    },
    ArcTapRetimed {
        id: EventId,
        before: ChartTimeMs,
        after: ChartTimeMs,
    },
    GroupAdded {
        index: usize,
        group: TimingGroup,
    },
    GroupRemoved {
        index: usize,
        group: TimingGroup,
    },
    GroupAttributesChanged {
        group: TimingGroupId,
        before: TimingGroupAttributes,
        after: TimingGroupAttributes,
    },
    AudioOffsetChanged {
        before: ChartTimeMs,
        after: ChartTimeMs,
    },
    DensityFactorChanged {
        before: f32,
        after: f32,
    },
}

impl UndoStep {
    fn apply(&self, chart: &mut Chart, forward: bool) {
        match self {
            Self::EventInserted { location, event } => {
                if forward {
                    assert!(
                        chart.restore_event(*location, event.clone()),
                        "history redo insert must match chart state"
                    );
                } else {
                    assert!(
                        chart.apply_event_snapshot(*location, Some(event.id), None),
                        "history undo insert must match chart state"
                    );
                }
            }
            Self::EventRemoved { location, event } => {
                if forward {
                    assert!(
                        chart.apply_event_snapshot(*location, Some(event.id), None),
                        "history redo remove must match chart state"
                    );
                } else {
                    assert!(
                        chart.restore_event(*location, event.clone()),
                        "history undo remove must match chart state"
                    );
                }
            }
            Self::EventReplaced {
                location,
                before,
                after,
            } => {
                let (expected, replacement) = if forward {
                    (before.id, after)
                } else {
                    (after.id, before)
                };
                assert!(
                    chart.apply_event_snapshot(
                        *location,
                        Some(expected),
                        Some(replacement.clone())
                    ),
                    "history replace must match chart state"
                );
            }
            Self::EventMoved { id, from, to } => {
                let target = if forward { *to } else { *from };
                let (_, event) = chart
                    .remove_event_by_id(*id)
                    .expect("history move event must exist");
                assert!(
                    chart.restore_event(target, event),
                    "history move restore must match chart state"
                );
            }
            Self::ArcTapAdded { parent, index, tap } => {
                if forward {
                    assert!(
                        chart.restore_arc_tap(*parent, *index, tap.clone()),
                        "history redo add arctap must match chart state"
                    );
                } else {
                    assert!(
                        chart.remove_arc_tap_by_id(tap.id).is_some(),
                        "history undo add arctap must match chart state"
                    );
                }
            }
            Self::ArcTapRemoved { parent, index, tap } => {
                if forward {
                    assert!(
                        chart.remove_arc_tap_by_id(tap.id).is_some(),
                        "history redo remove arctap must match chart state"
                    );
                } else {
                    assert!(
                        chart.restore_arc_tap(*parent, *index, tap.clone()),
                        "history undo remove arctap must match chart state"
                    );
                }
            }
            Self::ArcTapRetimed { id, before, after } => {
                let time = if forward { *after } else { *before };
                assert!(
                    chart.retime_arc_tap_by_id(*id, time).is_some(),
                    "history retime arctap must match chart state"
                );
            }
            Self::GroupAdded { index, group } => {
                if forward {
                    assert!(
                        chart.restore_timing_group(*index, group.clone()),
                        "history redo add group must match chart state"
                    );
                } else {
                    assert!(
                        chart.remove_timing_group(group.id).is_some(),
                        "history undo add group must match chart state"
                    );
                }
            }
            Self::GroupRemoved { index, group } => {
                if forward {
                    assert!(
                        chart.remove_timing_group(group.id).is_some(),
                        "history redo remove group must match chart state"
                    );
                } else {
                    assert!(
                        chart.restore_timing_group(*index, group.clone()),
                        "history undo remove group must match chart state"
                    );
                }
            }
            Self::GroupAttributesChanged {
                group,
                before,
                after,
            } => {
                let attrs = if forward { after } else { before };
                assert!(
                    chart.set_timing_group_attributes(*group, attrs.clone()),
                    "history group attributes must match chart state"
                );
            }
            Self::AudioOffsetChanged { before, after } => {
                chart.audio_offset = if forward { *after } else { *before };
            }
            Self::DensityFactorChanged { before, after } => {
                chart.timing_point_density_factor = if forward { *after } else { *before };
            }
        }
    }
}

struct HistoryRecord {
    steps: Vec<UndoStep>,
    before: u64,
    after: u64,
    change_set: ChangeSet,
}

/// Staged transaction preview used by scripts and AI agent proposals.
pub struct StagingOverlay {
    version: u64,
    source: StagingSource,
    base_revision: u64,
    transaction: Transaction,
    preview_chart: Chart,
    preview_notes: Vec<DraftNote>,
    hidden_ids: HashSet<EventId>,
    change_set: ChangeSet,
    faults_after: Vec<ChartFault>,
    new_faults: Vec<ChartFault>,
}

impl StagingOverlay {
    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn source(&self) -> &StagingSource {
        &self.source
    }

    pub fn base_revision(&self) -> u64 {
        self.base_revision
    }

    pub fn label(&self) -> &str {
        &self.transaction.label
    }

    pub fn operation_count(&self) -> usize {
        self.transaction.ops.len()
    }

    pub fn preview_chart(&self) -> &Chart {
        &self.preview_chart
    }

    pub fn preview_notes(&self) -> &[DraftNote] {
        &self.preview_notes
    }

    pub fn hidden_ids(&self) -> &HashSet<EventId> {
        &self.hidden_ids
    }

    pub fn change_set(&self) -> &ChangeSet {
        &self.change_set
    }

    pub fn faults_after(&self) -> &[ChartFault] {
        &self.faults_after
    }

    pub fn new_faults(&self) -> &[ChartFault] {
        &self.new_faults
    }

    pub fn as_draft_preview(&self) -> DraftPreview<'_> {
        DraftPreview {
            notes: &self.preview_notes,
            hidden: Some(&self.hidden_ids),
            chart: Some(&self.preview_chart),
        }
    }

    pub fn summary(&self) -> ProposalSummary {
        ProposalSummary {
            source: self.source.clone(),
            base_revision: self.base_revision,
            label: self.transaction.label.clone(),
            created_count: self.change_set.created_events.len(),
            updated_count: self.change_set.updated_events.len(),
            deleted_count: self.change_set.deleted_events.len(),
            faults_after: self.faults_after.clone(),
            new_faults: self.new_faults.clone(),
        }
    }
}

/// Headless transactional chart engine shared by interactive UI, scripts, and AI agents.
pub struct DocumentEngine {
    chart: Chart,
    applied: VecDeque<HistoryRecord>,
    undone: VecDeque<HistoryRecord>,
    revision: u64,
    next_revision: u64,
    next_staging_version: u64,
    capacity: usize,
    staging: Option<StagingOverlay>,
    pending_changes: VecDeque<ChangeSet>,
}

impl DocumentEngine {
    pub fn new(chart: Chart) -> Self {
        Self {
            chart,
            applied: VecDeque::new(),
            undone: VecDeque::new(),
            revision: 0,
            next_revision: 0,
            next_staging_version: 0,
            capacity: 200,
            staging: None,
            pending_changes: VecDeque::new(),
        }
    }

    pub(super) fn bind_stage(&mut self, library: arco_chart::StageLibrary) -> bool {
        if let Some(overlay) = &mut self.staging {
            overlay.preview_chart.bind_stage(library.clone());
        }
        self.chart.bind_stage(library)
    }

    pub(super) fn bind_curves(&mut self, library: arco_chart::CurveLibrary) -> bool {
        if let Some(overlay) = &mut self.staging {
            overlay.preview_chart.bind_curves(library.clone());
        }
        self.chart.bind_curves(library)
    }

    pub fn chart(&self) -> &Chart {
        &self.chart
    }

    pub fn query(&self) -> ChartQuery<'_> {
        ChartQuery::new(&self.chart, self.revision)
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn can_undo(&self) -> bool {
        !self.applied.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    pub fn set_history_capacity(&mut self, capacity: usize) {
        self.capacity = capacity;
        while self.applied.len() + self.undone.len() > capacity {
            if self.undone.pop_front().is_none() {
                self.applied.pop_front();
            }
        }
    }

    pub fn history_entries(&self) -> Vec<HistoryEntry> {
        self.applied
            .iter()
            .map(|record| HistoryEntry {
                revision: record.after,
                label: record.change_set.label.clone(),
                origin: record.change_set.origin.clone(),
            })
            .collect()
    }

    pub fn staging(&self) -> Option<&StagingOverlay> {
        self.staging.as_ref()
    }

    pub fn has_staging(&self) -> bool {
        self.staging.is_some()
    }

    /// Borrows the chart produced by validating the proposal against the current revision.
    pub fn staged_chart(&self) -> Option<&Chart> {
        self.staging().map(StagingOverlay::preview_chart)
    }

    pub fn drain_changes(&mut self) -> Vec<ChangeSet> {
        self.pending_changes.drain(..).collect()
    }

    pub fn peek_last_change(&self) -> Option<&ChangeSet> {
        self.pending_changes.back()
    }

    /// Commits a composite transaction atomically. If any operation fails validation,
    /// all prior steps in the transaction are unwound with zero side effects.
    pub fn commit(&mut self, tx: Transaction) -> Result<ChangeSet, EngineError> {
        if let Some(expected) = tx.expected_revision
            && expected != self.revision
        {
            return Err(EngineError::new(
                EngineErrorKind::RevisionConflict {
                    expected,
                    actual: self.revision,
                },
                format!("谱面修订冲突：期望 {expected}，当前 {}", self.revision),
            ));
        }

        let revision_before = self.revision;
        let mut change_set = ChangeSet {
            revision_before,
            revision_after: revision_before,
            origin: tx.origin,
            label: tx.label,
            ..ChangeSet::default()
        };

        if tx.ops.is_empty() {
            return Ok(change_set);
        }

        let (event_watermark, group_watermark) = self.chart.id_watermarks();
        let mut steps = Vec::with_capacity(tx.ops.len());
        for (op_index, op) in tx.ops.into_iter().enumerate() {
            match self.apply_op(op, &mut steps, &mut change_set) {
                Ok(()) => {}
                Err(error) => {
                    for step in steps.iter().rev() {
                        step.apply(&mut self.chart, false);
                    }
                    self.chart
                        .restore_id_watermarks(event_watermark, group_watermark);
                    return Err(error.with_op_index(op_index));
                }
            }
        }

        if steps.is_empty() {
            return Ok(change_set);
        }

        self.next_revision += 1;
        let revision_after = self.next_revision;
        change_set.revision_after = revision_after;
        self.revision = revision_after;
        self.staging = None;

        self.applied.push_back(HistoryRecord {
            steps,
            before: revision_before,
            after: revision_after,
            change_set: change_set.clone(),
        });
        if self.applied.len() > self.capacity {
            self.applied.pop_front();
        }
        self.undone.clear();
        self.push_pending_change(change_set.clone());
        Ok(change_set)
    }

    /// Validates and simulates a transaction on an isolated sandbox without mutating the document.
    pub fn dry_run(&self, tx: &Transaction) -> Result<DryRunReport, EngineError> {
        let faults_before = scan_faults(&self.chart);
        let before_set: HashSet<_> = faults_before
            .iter()
            .map(|f| (f.kind, f.event_id, f.timing))
            .collect();
        let mut sandbox = Self::new(self.chart.clone());
        sandbox.revision = self.revision;
        sandbox.next_revision = self.next_revision;
        let change_set = sandbox.commit(tx.clone())?;
        let faults_after = scan_faults(sandbox.chart());
        let new_faults = faults_after
            .iter()
            .copied()
            .filter(|f| !before_set.contains(&(f.kind, f.event_id, f.timing)))
            .collect();
        Ok(DryRunReport {
            change_set,
            faults_before: faults_before.len(),
            faults_after,
            new_faults,
        })
    }

    /// Stages a validated transaction as an interactive 3D preview overlay (for scripts or AI agents).
    pub fn propose(
        &mut self,
        source: StagingSource,
        mut tx: Transaction,
    ) -> Result<ProposalSummary, EngineError> {
        if tx.expected_revision.is_none() {
            tx.expected_revision = Some(self.revision);
        }
        let faults_before = scan_faults(&self.chart);
        let before_set: HashSet<_> = faults_before
            .iter()
            .map(|f| (f.kind, f.event_id, f.timing))
            .collect();

        let mut sandbox = Self::new(self.chart.clone());
        sandbox.revision = self.revision;
        sandbox.next_revision = self.next_revision;
        let change_set = sandbox.commit(tx.clone())?;
        let faults_after = scan_faults(sandbox.chart());
        let new_faults: Vec<_> = faults_after
            .iter()
            .copied()
            .filter(|f| !before_set.contains(&(f.kind, f.event_id, f.timing)))
            .collect();

        let mut hidden_ids = HashSet::new();
        let mut preview_notes = Vec::new();
        let mut previewed_ids = HashSet::new();

        for &id in &change_set.deleted_events {
            if self.chart.contains_id(id) {
                hidden_ids.insert(id);
            }
        }
        for &id in &change_set.updated_events {
            if let Some(located) = sandbox.chart().locate_note(id) {
                let top_id = located.event.id;
                if self.chart.contains_id(top_id) {
                    hidden_ids.insert(top_id);
                }
                if previewed_ids.insert(top_id) {
                    preview_notes.push(DraftNote {
                        group: located.location.group,
                        event: located.event.clone(),
                        replaces: self.chart.contains_id(top_id).then_some(top_id),
                        only_taps: false,
                    });
                }
            }
        }
        for &id in &change_set.created_events {
            if let Some(located) = sandbox.chart().locate_note(id) {
                let top_id = located.event.id;
                if previewed_ids.insert(top_id) {
                    if self.chart.contains_id(top_id) {
                        hidden_ids.insert(top_id);
                    }
                    preview_notes.push(DraftNote {
                        group: located.location.group,
                        event: located.event.clone(),
                        replaces: self.chart.contains_id(top_id).then_some(top_id),
                        only_taps: false,
                    });
                }
            }
        }

        self.next_staging_version += 1;
        let overlay = StagingOverlay {
            version: self.next_staging_version,
            source,
            base_revision: self.revision,
            transaction: tx,
            preview_chart: sandbox.chart,
            preview_notes,
            hidden_ids,
            change_set,
            faults_after,
            new_faults,
        };
        let summary = overlay.summary();
        self.staging = Some(overlay);
        Ok(summary)
    }

    /// Commits the currently staged proposal atomically.
    pub fn accept_proposal(&mut self) -> Result<ChangeSet, EngineError> {
        let Some(overlay) = self.staging.take() else {
            return Err(EngineError::new(
                EngineErrorKind::NoActiveProposal,
                "当前没有待确认的暂存提议",
            ));
        };
        let mut tx = overlay.transaction;
        tx.expected_revision = Some(overlay.base_revision);
        match self.commit(tx) {
            Ok(change) => Ok(change),
            Err(error) => Err(error),
        }
    }

    /// Discards the currently staged proposal without modifying chart or history.
    pub fn reject_proposal(&mut self) -> bool {
        self.staging.take().is_some()
    }

    pub fn undo(&mut self) -> Option<ChangeSet> {
        let record = self.applied.pop_back()?;
        for step in record.steps.iter().rev() {
            step.apply(&mut self.chart, false);
        }
        let rev_before = self.revision;
        self.revision = record.before;
        self.staging = None;
        let change = record.change_set.inverted(rev_before, self.revision);
        self.undone.push_back(record);
        self.push_pending_change(change.clone());
        Some(change)
    }

    pub fn redo(&mut self) -> Option<ChangeSet> {
        let record = self.undone.pop_back()?;
        for step in &record.steps {
            step.apply(&mut self.chart, true);
        }
        let rev_before = self.revision;
        self.revision = record.after;
        self.staging = None;
        let mut change = record.change_set.clone();
        change.revision_before = rev_before;
        change.revision_after = self.revision;
        self.applied.push_back(record);
        self.push_pending_change(change.clone());
        Some(change)
    }

    fn push_pending_change(&mut self, change: ChangeSet) {
        self.pending_changes.push_back(change);
        while self.pending_changes.len() > MAX_PENDING_CHANGES {
            self.pending_changes.pop_front();
        }
    }

    fn apply_op(
        &mut self,
        op: ChartOp,
        steps: &mut Vec<UndoStep>,
        change: &mut ChangeSet,
    ) -> Result<(), EngineError> {
        match op {
            ChartOp::CreateEvent { group, kind } => {
                validate_event_kind(&kind)?;
                let id = self.chart.push_event_in(group, kind).ok_or_else(|| {
                    EngineError::new(EngineErrorKind::UnknownTimingGroup, "Timing Group 不存在")
                })?;
                let located = self.chart.locate_note(id).unwrap();
                let location = located.location;
                let event = located.event.clone();
                record_kind_flags(&event.kind, location.group, change);
                change.created_events.push(id);
                if let EventKind::Arc(arc) = &event.kind {
                    for tap in arc.taps() {
                        change.created_events.push(tap.id);
                    }
                }
                steps.push(UndoStep::EventInserted { location, event });
            }
            ChartOp::CreateArc {
                group,
                spec,
                tap_times,
            } => {
                validate_arc_spec(&spec, !tap_times.is_empty())?;
                for &time in &tap_times {
                    validate_time_i32(time)?;
                    if !(spec.timing..=spec.end_timing).contains(&time) {
                        return Err(EngineError::new(
                            EngineErrorKind::ArcTapOutOfRange,
                            "ArcTap 超出了所在 Arc 的时间范围",
                        ));
                    }
                }
                let id = self
                    .chart
                    .push_arc_in(group, spec, tap_times)
                    .ok_or_else(|| {
                        EngineError::new(EngineErrorKind::UnknownTimingGroup, "Timing Group 不存在")
                    })?;
                let located = self.chart.locate_note(id).unwrap();
                let location = located.location;
                let event = located.event.clone();
                change.mark_group(location.group);
                change.created_events.push(id);
                if let EventKind::Arc(arc) = &event.kind {
                    for tap in arc.taps() {
                        change.created_events.push(tap.id);
                    }
                }
                steps.push(UndoStep::EventInserted { location, event });
            }
            ChartOp::ReplaceEvent { id, kind } => {
                let located = self.chart.locate_note(id).ok_or_else(|| {
                    EngineError::new(EngineErrorKind::UnknownEvent, "事件不存在").with_event_id(id)
                })?;
                if located.child.is_some() {
                    return Err(EngineError::new(
                        EngineErrorKind::UnsupportedSelection,
                        "不能直接替换子 ArcTap，请使用 RetimeArcTap 或替换父 Arc",
                    )
                    .with_event_id(id));
                }
                let location = located.location;
                let before = located.event.clone();
                if before.kind == kind {
                    return Ok(());
                }
                let replacement = Event { id, kind };
                if !self
                    .chart
                    .apply_event_snapshot(location, Some(id), Some(replacement.clone()))
                {
                    return Err(EngineError::new(
                        EngineErrorKind::InvalidValue,
                        "替换事件快照失败",
                    )
                    .with_event_id(id));
                }
                record_kind_flags(&before.kind, location.group, change);
                record_kind_flags(&replacement.kind, location.group, change);
                change.updated_events.push(id);
                steps.push(UndoStep::EventReplaced {
                    location,
                    before,
                    after: replacement,
                });
            }
            ChartOp::PatchEvent { id, patch } => {
                let located = self.chart.locate_note(id).ok_or_else(|| {
                    EngineError::new(EngineErrorKind::UnknownEvent, "事件不存在").with_event_id(id)
                })?;
                if located.child.is_some() {
                    let Some(time) = patch.timing else {
                        return Err(EngineError::new(
                            EngineErrorKind::UnsupportedSelection,
                            "ArcTap 仅支持修改 timing",
                        )
                        .with_event_id(id));
                    };
                    return self.apply_op(
                        ChartOp::RetimeArcTap { id, timing: time },
                        steps,
                        change,
                    );
                }
                let location = located.location;
                let before = located.event.clone();
                let mut after = before.clone();
                apply_patch(&mut after.kind, &patch).map_err(|e| e.with_event_id(id))?;
                if before == after {
                    return Ok(());
                }
                assert!(
                    self.chart
                        .apply_event_snapshot(location, Some(id), Some(after.clone()))
                );
                record_kind_flags(&before.kind, location.group, change);
                record_kind_flags(&after.kind, location.group, change);
                change.updated_events.push(id);
                steps.push(UndoStep::EventReplaced {
                    location,
                    before,
                    after,
                });
            }
            ChartOp::DeleteEvent { id } => {
                let Some(locator) = self.chart.locator(id) else {
                    return Err(
                        EngineError::new(EngineErrorKind::UnknownEvent, "事件不存在")
                            .with_event_id(id),
                    );
                };
                if matches!(locator, EntityLocator::ArcTap { .. }) {
                    return self.apply_op(ChartOp::DeleteArcTap { id }, steps, change);
                }
                let located = self.chart.locate_note(id).unwrap();
                if matches!(located.event.kind, EventKind::Timing(_))
                    && count_timings(&self.chart, located.location.group) <= 1
                {
                    return Err(EngineError::new(
                        EngineErrorKind::LastTiming,
                        "每条轨道须保留至少一个 Timing",
                    )
                    .with_event_id(id));
                }
                let (location, removed) = self.chart.remove_event_by_id(id).unwrap();
                record_kind_flags(&removed.kind, location.group, change);
                change.deleted_events.push(id);
                if let EventKind::Arc(arc) = &removed.kind {
                    for tap in arc.taps() {
                        change.deleted_events.push(tap.id);
                    }
                }
                steps.push(UndoStep::EventRemoved {
                    location,
                    event: removed,
                });
            }
            ChartOp::MoveEventGroup { id, target_group } => {
                let located = self.chart.locate_note(id).ok_or_else(|| {
                    EngineError::new(EngineErrorKind::UnknownEvent, "事件不存在").with_event_id(id)
                })?;
                if located.child.is_some() {
                    return Err(EngineError::new(
                        EngineErrorKind::UnsupportedSelection,
                        "不能单独移动子 ArcTap 的 Timing Group",
                    )
                    .with_event_id(id));
                }
                if self.chart.events_in(target_group).is_none() {
                    return Err(EngineError::new(
                        EngineErrorKind::UnknownTimingGroup,
                        "Timing Group 不存在",
                    ));
                }
                if located.location.group == target_group {
                    return Ok(());
                }
                let is_timing = matches!(located.event.kind, EventKind::Timing(_));
                if is_timing && count_timings(&self.chart, located.location.group) <= 1 {
                    return Err(EngineError::new(
                        EngineErrorKind::LastTiming,
                        "每条轨道须保留至少一个 Timing",
                    )
                    .with_event_id(id));
                }
                let kind_is_scene = matches!(
                    located.event.kind,
                    EventKind::Camera(_) | EventKind::SceneControl(_)
                );
                let (from, to) = self.chart.move_event_to_group(id, target_group).unwrap();
                change.mark_group(from.group);
                change.mark_group(to.group);
                change.timing_changed |= is_timing;
                change.scene_changed |= kind_is_scene;
                change.updated_events.push(id);
                steps.push(UndoStep::EventMoved { id, from, to });
            }
            ChartOp::AddArcTap { parent, timing } => {
                validate_time_i32(timing)?;
                let located = self.chart.locate_note(parent).ok_or_else(|| {
                    EngineError::new(EngineErrorKind::UnknownEvent, "父 Arc 不存在")
                        .with_event_id(parent)
                })?;
                if located.child.is_some() {
                    return Err(EngineError::new(
                        EngineErrorKind::UnsupportedSelection,
                        "目标事件不是 Arc",
                    )
                    .with_event_id(parent));
                }
                let EventKind::Arc(arc) = &located.event.kind else {
                    return Err(EngineError::new(
                        EngineErrorKind::UnsupportedSelection,
                        "目标事件不是 Arc",
                    )
                    .with_event_id(parent));
                };
                if !(arc.spec.timing..=arc.spec.end_timing).contains(&timing) {
                    return Err(EngineError::new(
                        EngineErrorKind::ArcTapOutOfRange,
                        "ArcTap 超出了所在 Arc 的时间范围",
                    )
                    .with_event_id(parent));
                }
                let group = located.location.group;
                let tap_index = arc.taps().len();
                let tap_id = self.chart.add_arc_tap(parent, timing).unwrap();
                change.mark_group(group);
                change.created_events.push(tap_id);
                change.updated_events.push(parent);
                steps.push(UndoStep::ArcTapAdded {
                    parent,
                    index: tap_index,
                    tap: ArcTap { id: tap_id, timing },
                });
            }
            ChartOp::RetimeArcTap { id, timing } => {
                validate_time_i32(timing)?;
                let Some(EntityLocator::ArcTap {
                    location, parent, ..
                }) = self.chart.locator(id)
                else {
                    return Err(
                        EngineError::new(EngineErrorKind::UnknownEvent, "ArcTap 不存在")
                            .with_event_id(id),
                    );
                };
                let before = self.chart.retime_arc_tap_by_id(id, timing).ok_or_else(|| {
                    EngineError::new(
                        EngineErrorKind::ArcTapOutOfRange,
                        "ArcTap 超出了所在 Arc 的时间范围",
                    )
                    .with_event_id(id)
                })?;
                if before != timing {
                    change.mark_group(location.group);
                    change.updated_events.push(id);
                    change.updated_events.push(parent);
                    steps.push(UndoStep::ArcTapRetimed {
                        id,
                        before,
                        after: timing,
                    });
                }
            }
            ChartOp::DeleteArcTap { id } => {
                let Some(EntityLocator::ArcTap { location, .. }) = self.chart.locator(id) else {
                    return Err(
                        EngineError::new(EngineErrorKind::UnknownEvent, "ArcTap 不存在")
                            .with_event_id(id),
                    );
                };
                let (parent, index, tap) = self.chart.remove_arc_tap_by_id(id).unwrap();
                change.mark_group(location.group);
                change.deleted_events.push(id);
                change.updated_events.push(parent);
                steps.push(UndoStep::ArcTapRemoved { parent, index, tap });
            }
            ChartOp::CreateTimingGroup {
                attributes,
                timings,
            } => {
                validate_group_attributes(&attributes)?;
                for timing in &timings {
                    validate_timing(timing)?;
                }
                let index = self.chart.timing_groups().len();
                let group_id = self.chart.push_timing_group(attributes);
                for timing in timings {
                    let tid = self
                        .chart
                        .push_group_event(group_id, EventKind::Timing(timing))
                        .unwrap();
                    change.created_events.push(tid);
                }
                let snapshot = self.chart.timing_group(group_id).cloned().unwrap();
                change.created_groups.push(group_id);
                change.mark_group(Some(group_id));
                change.timing_changed = true;
                steps.push(UndoStep::GroupAdded {
                    index,
                    group: snapshot,
                });
            }
            ChartOp::UpdateTimingGroupAttributes { group, attributes } => {
                validate_group_attributes(&attributes)?;
                let before = self
                    .chart
                    .timing_group(group)
                    .ok_or_else(|| {
                        EngineError::new(EngineErrorKind::UnknownTimingGroup, "Timing Group 不存在")
                    })?
                    .attributes
                    .clone();
                if before != attributes {
                    assert!(
                        self.chart
                            .set_timing_group_attributes(group, attributes.clone())
                    );
                    change.updated_groups.push(group);
                    change.mark_group(Some(group));
                    steps.push(UndoStep::GroupAttributesChanged {
                        group,
                        before,
                        after: attributes,
                    });
                }
            }
            ChartOp::DeleteTimingGroup { group } => {
                let number = self.chart.timing_group_number(group).ok_or_else(|| {
                    EngineError::new(EngineErrorKind::UnknownTimingGroup, "Timing Group 不存在")
                })?;
                let removed = self.chart.remove_timing_group(group).unwrap();
                for event in removed.events() {
                    record_kind_flags(&event.kind, Some(group), change);
                    change.deleted_events.push(event.id);
                    if let EventKind::Arc(arc) = &event.kind {
                        for tap in arc.taps() {
                            change.deleted_events.push(tap.id);
                        }
                    }
                }
                change.deleted_groups.push(group);
                change.mark_group(Some(group));
                change.timing_changed = true;
                steps.push(UndoStep::GroupRemoved {
                    index: number - 1,
                    group: removed,
                });
            }
            ChartOp::SetAudioOffset { offset } => {
                validate_time_i32(offset)?;
                let before = self.chart.audio_offset;
                if before != offset {
                    self.chart.audio_offset = offset;
                    change.offset_changed = true;
                    steps.push(UndoStep::AudioOffsetChanged {
                        before,
                        after: offset,
                    });
                }
            }
            ChartOp::SetDensityFactor { factor } => {
                if !factor.is_finite() || factor < 0.0 {
                    return Err(EngineError::new(
                        EngineErrorKind::InvalidValue,
                        "密度系数必须是非负有限数",
                    ));
                }
                let before = self.chart.timing_point_density_factor;
                if before != factor {
                    self.chart.timing_point_density_factor = factor;
                    steps.push(UndoStep::DensityFactorChanged {
                        before,
                        after: factor,
                    });
                }
            }
        }
        Ok(())
    }
}

fn record_kind_flags(kind: &EventKind, group: Option<TimingGroupId>, change: &mut ChangeSet) {
    change.mark_group(group);
    match kind {
        EventKind::Timing(_) => change.timing_changed = true,
        EventKind::Camera(_) | EventKind::SceneControl(_) => change.scene_changed = true,
        _ => {}
    }
}

fn count_timings(chart: &Chart, group: Option<TimingGroupId>) -> usize {
    chart.events_in(group).map_or(0, |events| {
        events
            .iter()
            .filter(|event| matches!(event.kind, EventKind::Timing(_)))
            .count()
    })
}

fn validate_time_i32(time: ChartTimeMs) -> Result<(), EngineError> {
    i32::try_from(time.0)
        .map(|_| ())
        .map_err(|_| EngineError::new(EngineErrorKind::InvalidTime, "时刻或时长超出允许范围"))
}

fn validate_timing(timing: &Timing) -> Result<(), EngineError> {
    validate_time_i32(timing.timing)?;
    if !timing.bpm.is_finite() || !timing.beats_per_line.is_finite() {
        return Err(EngineError::new(
            EngineErrorKind::InvalidValue,
            "BPM 与每小节拍数必须是有限数",
        ));
    }
    Ok(())
}

fn validate_group_attributes(attributes: &TimingGroupAttributes) -> Result<(), EngineError> {
    let mut text = attributes.as_str().bytes();
    if text.next().is_some_and(|first| {
        !first.is_ascii_alphabetic()
            || !text.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    }) {
        return Err(EngineError::new(
            EngineErrorKind::InvalidValue,
            "Timing Group 属性格式无效",
        ));
    }
    Ok(())
}

fn validate_arc_spec(spec: &ArcSpec, has_taps: bool) -> Result<(), EngineError> {
    validate_time_i32(spec.timing)?;
    validate_time_i32(spec.end_timing)?;
    if spec.timing > spec.end_timing {
        return Err(EngineError::new(
            EngineErrorKind::InvalidTime,
            "Arc 起止时刻无效",
        ));
    }
    if spec.start_position.iter().any(|c| !c.is_finite())
        || spec.end_position.iter().any(|c| !c.is_finite())
    {
        return Err(EngineError::new(
            EngineErrorKind::InvalidValue,
            "Arc 坐标必须是有限数",
        ));
    }
    if spec.smoothness.is_some_and(|s| !s.is_finite() || s <= 0.0) {
        return Err(EngineError::new(
            EngineErrorKind::InvalidValue,
            "Arc 平滑度必须是正有限数",
        ));
    }
    if has_taps && spec.line_type == ArcLineType::Normal {
        return Err(EngineError::new(
            EngineErrorKind::InvalidValue,
            "含 ArcTap 的 Arc 不能设为实线",
        ));
    }
    Ok(())
}

fn validate_event_kind(kind: &EventKind) -> Result<(), EngineError> {
    match kind {
        EventKind::Timing(timing) => validate_timing(timing),
        EventKind::Tap(tap) => {
            validate_time_i32(tap.timing)?;
            if !tap.lane.is_valid() {
                return Err(EngineError::new(
                    EngineErrorKind::InvalidValue,
                    "Tap 轨道无效",
                ));
            }
            Ok(())
        }
        EventKind::Hold(hold) => {
            validate_time_i32(hold.timing)?;
            validate_time_i32(hold.end_timing)?;
            if hold.timing >= hold.end_timing {
                return Err(EngineError::new(
                    EngineErrorKind::InvalidTime,
                    "Hold 结束时间必须晚于开始时间",
                ));
            }
            if !hold.lane.is_valid() {
                return Err(EngineError::new(
                    EngineErrorKind::InvalidValue,
                    "Hold 轨道无效",
                ));
            }
            Ok(())
        }
        EventKind::Arc(arc) => {
            validate_arc_spec(&arc.spec, !arc.taps().is_empty())?;
            for tap in arc.taps() {
                validate_time_i32(tap.timing)?;
                if !(arc.spec.timing..=arc.spec.end_timing).contains(&tap.timing) {
                    return Err(EngineError::new(
                        EngineErrorKind::ArcTapOutOfRange,
                        "ArcTap 超出了所在 Arc 的时间范围",
                    ));
                }
            }
            Ok(())
        }
        EventKind::Flick(flick) => {
            validate_time_i32(flick.timing)?;
            if flick.position.iter().any(|c| !c.is_finite())
                || flick.velocity.iter().any(|c| !c.is_finite())
            {
                return Err(EngineError::new(
                    EngineErrorKind::InvalidValue,
                    "Flick 位置或速度必须是有限数",
                ));
            }
            Ok(())
        }
        EventKind::Camera(cam) => {
            validate_time_i32(cam.timing)?;
            if cam.translation.iter().any(|c| !c.is_finite())
                || cam.rotation.iter().any(|c| !c.is_finite())
                || !cam.duration.is_finite()
                || cam.duration < 0.0
            {
                return Err(EngineError::new(
                    EngineErrorKind::InvalidValue,
                    "Camera 参数无效",
                ));
            }
            Ok(())
        }
        EventKind::SceneControl(sc) => validate_time_i32(sc.timing),
    }
}

fn apply_patch(kind: &mut EventKind, patch: &EventPatch) -> Result<(), EngineError> {
    match kind {
        EventKind::Timing(timing) => {
            if let Some(t) = patch.timing {
                timing.timing = t;
            }
            if let Some(bpm) = patch.bpm {
                timing.bpm = bpm;
            }
            if let Some(bpl) = patch.beats_per_line {
                timing.beats_per_line = bpl;
            }
            validate_timing(timing)
        }
        EventKind::Tap(tap) => {
            if let Some(t) = patch.timing {
                tap.timing = t;
            }
            if let Some(lane) = patch.lane {
                tap.lane = lane;
            }
            validate_event_kind(kind)
        }
        EventKind::Hold(hold) => {
            if let Some(t) = patch.timing {
                hold.timing = t;
            }
            if let Some(end) = patch.end_timing {
                hold.end_timing = end;
            }
            if let Some(lane) = patch.lane {
                hold.lane = lane;
            }
            validate_event_kind(kind)
        }
        EventKind::Arc(arc) => {
            if let Some(t) = patch.timing {
                arc.spec.timing = t;
            }
            if let Some(end) = patch.end_timing {
                arc.spec.end_timing = end;
            }
            if let Some(pos) = patch.start_position {
                arc.spec.start_position = pos;
            }
            if let Some(pos) = patch.end_position {
                arc.spec.end_position = pos;
            }
            if let Some(curve) = patch.curve {
                arc.spec.curve = curve;
                arc.spec.plugin_curve = None;
            }
            if let Some(color) = patch.color {
                arc.spec.color = color;
                arc.spec.plugin_color = None;
            }
            if let Some(effect) = &patch.effect {
                arc.spec.effect = effect.clone();
            }
            if let Some(line_type) = patch.line_type {
                arc.spec.line_type = line_type;
            }
            if let Some(smoothness) = patch.smoothness {
                arc.spec.smoothness = smoothness;
            }
            validate_event_kind(kind)
        }
        EventKind::Flick(flick) => {
            if let Some(t) = patch.timing {
                flick.timing = t;
            }
            if let Some(pos) = patch.start_position {
                flick.position = pos;
            }
            validate_event_kind(kind)
        }
        EventKind::Camera(cam) => {
            if let Some(t) = patch.timing {
                cam.timing = t;
            }
            validate_event_kind(kind)
        }
        EventKind::SceneControl(sc) => {
            if let Some(t) = patch.timing {
                sc.timing = t;
            }
            validate_event_kind(kind)
        }
    }
}
