use arcade_chart::{
    ArcCurve, ArcLineType, ArcSpec, ChartTimeMs, EventId, EventKind, GroundLane, Timing,
    TimingGroupAttributes, TimingGroupId,
};

/// Partial field update for an existing chart event.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EventPatch {
    pub timing: Option<ChartTimeMs>,
    pub end_timing: Option<ChartTimeMs>,
    pub lane: Option<GroundLane>,
    pub start_position: Option<[f32; 2]>,
    pub end_position: Option<[f32; 2]>,
    pub curve: Option<ArcCurve>,
    pub color: Option<i32>,
    pub effect: Option<String>,
    pub line_type: Option<ArcLineType>,
    pub smoothness: Option<Option<f32>>,
    pub bpm: Option<f32>,
    pub beats_per_line: Option<f32>,
}

/// Declarative, ID-addressed chart mutation primitive.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ChartOp {
    CreateEvent {
        group: Option<TimingGroupId>,
        kind: EventKind,
    },
    CreateArc {
        group: Option<TimingGroupId>,
        spec: ArcSpec,
        tap_times: Vec<ChartTimeMs>,
    },
    ReplaceEvent {
        id: EventId,
        kind: EventKind,
    },
    PatchEvent {
        id: EventId,
        patch: EventPatch,
    },
    DeleteEvent {
        id: EventId,
    },
    MoveEventGroup {
        id: EventId,
        target_group: Option<TimingGroupId>,
    },
    AddArcTap {
        parent: EventId,
        timing: ChartTimeMs,
    },
    RetimeArcTap {
        id: EventId,
        timing: ChartTimeMs,
    },
    DeleteArcTap {
        id: EventId,
    },
    CreateTimingGroup {
        attributes: TimingGroupAttributes,
        timings: Vec<Timing>,
    },
    UpdateTimingGroupAttributes {
        group: TimingGroupId,
        attributes: TimingGroupAttributes,
    },
    DeleteTimingGroup {
        group: TimingGroupId,
    },
    SetAudioOffset {
        offset: ChartTimeMs,
    },
    SetDensityFactor {
        factor: f32,
    },
}
