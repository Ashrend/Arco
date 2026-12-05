use std::fmt;

use arcade_chart::{
    ArcSpec, ChartFault, ChartTimeMs, EventId, EventKind, Timing, TimingGroupAttributes,
    TimingGroupId,
};

use super::ops::{ChartOp, EventPatch};
use crate::EditError;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum EditOrigin {
    #[default]
    User,
    MarkingMenu,
    Script(String),
    Agent(String),
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Transaction {
    pub label: String,
    pub origin: EditOrigin,
    pub expected_revision: Option<u64>,
    pub ops: Vec<ChartOp>,
}

impl Transaction {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            origin: EditOrigin::User,
            expected_revision: None,
            ops: Vec::new(),
        }
    }

    pub fn with_origin(mut self, origin: EditOrigin) -> Self {
        self.origin = origin;
        self
    }

    pub fn with_expected_revision(mut self, revision: u64) -> Self {
        self.expected_revision = Some(revision);
        self
    }

    pub fn push(&mut self, op: ChartOp) -> &mut Self {
        self.ops.push(op);
        self
    }

    pub fn create_event(&mut self, group: Option<TimingGroupId>, kind: EventKind) -> &mut Self {
        self.push(ChartOp::CreateEvent { group, kind })
    }

    pub fn create_arc(
        &mut self,
        group: Option<TimingGroupId>,
        spec: ArcSpec,
        tap_times: Vec<ChartTimeMs>,
    ) -> &mut Self {
        self.push(ChartOp::CreateArc {
            group,
            spec,
            tap_times,
        })
    }

    pub fn replace_event(&mut self, id: EventId, kind: EventKind) -> &mut Self {
        self.push(ChartOp::ReplaceEvent { id, kind })
    }

    pub fn patch_event(&mut self, id: EventId, patch: EventPatch) -> &mut Self {
        self.push(ChartOp::PatchEvent { id, patch })
    }

    pub fn delete_event(&mut self, id: EventId) -> &mut Self {
        self.push(ChartOp::DeleteEvent { id })
    }

    pub fn move_event_group(
        &mut self,
        id: EventId,
        target_group: Option<TimingGroupId>,
    ) -> &mut Self {
        self.push(ChartOp::MoveEventGroup { id, target_group })
    }

    pub fn add_arc_tap(&mut self, parent: EventId, timing: ChartTimeMs) -> &mut Self {
        self.push(ChartOp::AddArcTap { parent, timing })
    }

    pub fn retime_arc_tap(&mut self, id: EventId, timing: ChartTimeMs) -> &mut Self {
        self.push(ChartOp::RetimeArcTap { id, timing })
    }

    pub fn delete_arc_tap(&mut self, id: EventId) -> &mut Self {
        self.push(ChartOp::DeleteArcTap { id })
    }

    pub fn create_timing_group(
        &mut self,
        attributes: TimingGroupAttributes,
        timings: Vec<Timing>,
    ) -> &mut Self {
        self.push(ChartOp::CreateTimingGroup {
            attributes,
            timings,
        })
    }

    pub fn update_timing_group_attributes(
        &mut self,
        group: TimingGroupId,
        attributes: TimingGroupAttributes,
    ) -> &mut Self {
        self.push(ChartOp::UpdateTimingGroupAttributes { group, attributes })
    }

    pub fn delete_timing_group(&mut self, group: TimingGroupId) -> &mut Self {
        self.push(ChartOp::DeleteTimingGroup { group })
    }

    pub fn set_audio_offset(&mut self, offset: ChartTimeMs) -> &mut Self {
        self.push(ChartOp::SetAudioOffset { offset })
    }

    pub fn set_density_factor(&mut self, factor: f32) -> &mut Self {
        self.push(ChartOp::SetDensityFactor { factor })
    }

    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChangeSet {
    pub revision_before: u64,
    pub revision_after: u64,
    pub origin: EditOrigin,
    pub label: String,
    pub created_events: Vec<EventId>,
    pub updated_events: Vec<EventId>,
    pub deleted_events: Vec<EventId>,
    pub created_groups: Vec<TimingGroupId>,
    pub updated_groups: Vec<TimingGroupId>,
    pub deleted_groups: Vec<TimingGroupId>,
    pub affected_groups: Vec<Option<TimingGroupId>>,
    pub timing_changed: bool,
    pub offset_changed: bool,
    pub scene_changed: bool,
}

impl ChangeSet {
    pub fn is_noop(&self) -> bool {
        self.revision_before == self.revision_after
    }

    pub(super) fn mark_group(&mut self, group: Option<TimingGroupId>) {
        if !self.affected_groups.contains(&group) {
            self.affected_groups.push(group);
        }
    }

    pub(super) fn inverted(&self, revision_before: u64, revision_after: u64) -> Self {
        Self {
            revision_before,
            revision_after,
            origin: self.origin.clone(),
            label: self.label.clone(),
            created_events: self.deleted_events.clone(),
            updated_events: self.updated_events.clone(),
            deleted_events: self.created_events.clone(),
            created_groups: self.deleted_groups.clone(),
            updated_groups: self.updated_groups.clone(),
            deleted_groups: self.created_groups.clone(),
            affected_groups: self.affected_groups.clone(),
            timing_changed: self.timing_changed,
            offset_changed: self.offset_changed,
            scene_changed: self.scene_changed,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct HistoryEntry {
    pub revision: u64,
    pub label: String,
    pub origin: EditOrigin,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum StagingSource {
    ScriptPreview {
        script_id: String,
    },
    AgentProposal {
        proposal_id: String,
        summary: String,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DryRunReport {
    pub change_set: ChangeSet,
    pub faults_before: usize,
    pub faults_after: Vec<ChartFault>,
    pub new_faults: Vec<ChartFault>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ProposalSummary {
    pub source: StagingSource,
    pub base_revision: u64,
    pub label: String,
    pub created_count: usize,
    pub updated_count: usize,
    pub deleted_count: usize,
    pub faults_after: Vec<ChartFault>,
    pub new_faults: Vec<ChartFault>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum EngineErrorKind {
    RevisionConflict { expected: u64, actual: u64 },
    NoActiveProposal,
    OperationInProgress,
    EmptySelection,
    UnsupportedSelection,
    InvalidValue,
    InvalidTime,
    ArcTapOutOfRange,
    UnknownTimingGroup,
    UnknownEvent,
    LastTiming,
}

#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EngineError {
    pub kind: EngineErrorKind,
    pub op_index: Option<usize>,
    pub event_id: Option<EventId>,
    pub message: String,
}

impl EngineError {
    pub fn new(kind: EngineErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            op_index: None,
            event_id: None,
            message: message.into(),
        }
    }

    pub fn with_op_index(mut self, index: usize) -> Self {
        self.op_index = Some(index);
        self
    }

    pub fn with_event_id(mut self, id: EventId) -> Self {
        self.event_id = Some(id);
        self
    }

    pub fn to_edit_error(&self) -> EditError {
        match self.kind {
            EngineErrorKind::OperationInProgress => EditError::OperationInProgress,
            EngineErrorKind::EmptySelection => EditError::EmptySelection,
            EngineErrorKind::UnsupportedSelection => EditError::UnsupportedSelection,
            EngineErrorKind::InvalidValue
            | EngineErrorKind::RevisionConflict { .. }
            | EngineErrorKind::NoActiveProposal => EditError::InvalidValue,
            EngineErrorKind::InvalidTime => EditError::InvalidTime,
            EngineErrorKind::ArcTapOutOfRange => EditError::ArcTapOutOfRange,
            EngineErrorKind::UnknownTimingGroup => EditError::UnknownTimingGroup,
            EngineErrorKind::UnknownEvent => EditError::UnknownEvent,
            EngineErrorKind::LastTiming => EditError::LastTiming,
        }
    }
}

impl From<EditError> for EngineError {
    fn from(error: EditError) -> Self {
        let kind = match error {
            EditError::OperationInProgress => EngineErrorKind::OperationInProgress,
            EditError::EmptySelection => EngineErrorKind::EmptySelection,
            EditError::UnsupportedSelection => EngineErrorKind::UnsupportedSelection,
            EditError::InvalidValue => EngineErrorKind::InvalidValue,
            EditError::InvalidTime => EngineErrorKind::InvalidTime,
            EditError::ArcTapOutOfRange => EngineErrorKind::ArcTapOutOfRange,
            EditError::UnknownTimingGroup => EngineErrorKind::UnknownTimingGroup,
            EditError::UnknownEvent => EngineErrorKind::UnknownEvent,
            EditError::LastTiming => EngineErrorKind::LastTiming,
        };
        Self::new(kind, error.to_string())
    }
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for EngineError {}
