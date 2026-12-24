//! Editable chart data, independent of its file representation.

mod curve;
mod plugin;
pub use plugin::{CurveLibrary, CurveSamples, PluginCurve, PluginKey};
mod diagnostics;
mod editing;
mod scene;
mod stage;
pub use stage::{StageChannel, StageLibrary, StageTrack};
mod timing_group;

use std::collections::HashMap;

pub use diagnostics::{ChartFault, FaultKind, scan_faults};
pub use editing::{EntityLocator, EventLocation, LocatedNote};
pub use scene::{Camera, CameraEase, SceneAction, SceneControl, SceneParameter, TrackDirection};
pub use timing_group::{TimingGroup, TimingGroupAttributes, TimingGroupId};

#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChartTimeMs(pub i64);

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EventId(u64);

impl EventId {
    pub const fn raw(self) -> u64 {
        self.0
    }

    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Timing {
    pub timing: ChartTimeMs,
    pub bpm: f32,
    pub beats_per_line: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum GroundLane {
    Number(u8),
    /// The normalized horizontal coordinate written as a decimal in AFF.
    Position(f32),
}

impl GroundLane {
    pub fn is_valid(self) -> bool {
        match self {
            Self::Number(lane) => lane <= 5,
            Self::Position(x) => x.is_finite(),
        }
    }

    /// Horizontal position in Arc coordinates.
    pub fn arc_x(self) -> f32 {
        match self {
            Self::Number(lane) => (f32::from(lane) - 1.5) / 2.0,
            Self::Position(x) => 2.0 * x - 0.5,
        }
    }

    pub fn mirrored(self) -> Self {
        match self {
            Self::Number(lane) => Self::Number(5 - lane.min(5)),
            Self::Position(x) => Self::Position(1.0 - x),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Tap {
    pub timing: ChartTimeMs,
    pub lane: GroundLane,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Hold {
    pub timing: ChartTimeMs,
    pub end_timing: ChartTimeMs,
    pub lane: GroundLane,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Flick {
    pub timing: ChartTimeMs,
    pub position: [f32; 2],
    pub velocity: [f32; 2],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ArcCurve {
    B,
    S,
    Si,
    So,
    SiSi,
    SiSo,
    SoSi,
    SoSo,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ArcLineType {
    Normal,
    Void,
    Designant,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ArcSpec {
    pub timing: ChartTimeMs,
    pub end_timing: ChartTimeMs,
    pub start_position: [f32; 2],
    pub end_position: [f32; 2],
    pub curve: ArcCurve,
    pub color: i32,
    /// Optional visual override. Gameplay continues to use the AFF color.
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub plugin_color: Option<Box<PluginKey>>,
    #[cfg_attr(
        feature = "serde",
        serde(default, skip_serializing_if = "Option::is_none")
    )]
    pub plugin_curve: Option<Box<PluginCurve>>,
    pub effect: String,
    pub line_type: ArcLineType,
    pub smoothness: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ArcTap {
    pub id: EventId,
    pub timing: ChartTimeMs,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ArcNote {
    pub spec: ArcSpec,
    taps: Vec<ArcTap>,
}

impl ArcNote {
    pub fn taps(&self) -> &[ArcTap] {
        &self.taps
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum EventKind {
    Timing(Timing),
    Tap(Tap),
    Hold(Hold),
    Arc(ArcNote),
    Flick(Flick),
    Camera(Camera),
    SceneControl(SceneControl),
}

impl EventKind {
    pub fn timing(&self) -> ChartTimeMs {
        match self {
            Self::Timing(event) => event.timing,
            Self::Tap(event) => event.timing,
            Self::Hold(event) => event.timing,
            Self::Arc(event) => event.spec.timing,
            Self::Flick(event) => event.timing,
            Self::Camera(event) => event.timing,
            Self::SceneControl(event) => event.timing,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Event {
    pub id: EventId,
    pub kind: EventKind,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct Chart {
    pub audio_offset: ChartTimeMs,
    pub timing_point_density_factor: f32,
    /// Additional AFF headers in insertion order.
    pub additional_metadata: Vec<(String, String)>,
    events: Vec<Event>,
    timing_groups: Vec<TimingGroup>,
    last_event_id: u64,
    last_group_id: usize,
    #[cfg_attr(feature = "serde", serde(skip))]
    index: HashMap<EventId, EntityLocator>,
    #[cfg_attr(feature = "serde", serde(skip))]
    bindings: plugin::Bindings,
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for Chart {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        struct ChartData {
            audio_offset: ChartTimeMs,
            timing_point_density_factor: f32,
            additional_metadata: Vec<(String, String)>,
            events: Vec<Event>,
            timing_groups: Vec<TimingGroup>,
            last_event_id: u64,
            last_group_id: usize,
        }

        let data = ChartData::deserialize(deserializer)?;
        let mut chart = Self {
            audio_offset: data.audio_offset,
            timing_point_density_factor: data.timing_point_density_factor,
            additional_metadata: data.additional_metadata,
            events: data.events,
            timing_groups: data.timing_groups,
            last_event_id: data.last_event_id,
            last_group_id: data.last_group_id,
            index: HashMap::new(),
            bindings: Default::default(),
        };
        chart.rebuild_index();
        Ok(chart)
    }
}

impl Default for Chart {
    fn default() -> Self {
        Self {
            audio_offset: ChartTimeMs::default(),
            timing_point_density_factor: 1.0,
            additional_metadata: Vec::new(),
            events: Vec::new(),
            timing_groups: Vec::new(),
            last_event_id: 0,
            last_group_id: 0,
            index: HashMap::new(),
            bindings: Default::default(),
        }
    }
}

impl Chart {
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    pub fn timing_groups(&self) -> &[TimingGroup] {
        &self.timing_groups
    }

    pub fn timing_group(&self, id: TimingGroupId) -> Option<&TimingGroup> {
        self.group_index(id)
            .ok()
            .map(|index| &self.timing_groups[index])
    }

    pub fn timing_group_number(&self, id: TimingGroupId) -> Option<usize> {
        self.group_index(id).ok().map(|index| index + 1)
    }

    pub fn event_count(&self) -> usize {
        self.events.len()
            + self
                .timing_groups
                .iter()
                .map(|group| group.events.len())
                .sum::<usize>()
    }

    pub fn total_entity_count(&self) -> usize {
        self.index.len()
    }

    pub fn id_watermarks(&self) -> (u64, usize) {
        (self.last_event_id, self.last_group_id)
    }

    /// Restores monotonic ID watermarks after rolling back an aborted transaction.
    pub fn restore_id_watermarks(&mut self, last_event_id: u64, last_group_id: usize) {
        debug_assert!(self.index.keys().all(|id| id.0 <= last_event_id));
        debug_assert!(
            self.timing_groups
                .iter()
                .all(|group| group.id.0 <= last_group_id)
        );
        self.last_event_id = last_event_id;
        self.last_group_id = last_group_id;
    }

    fn group_index(&self, id: TimingGroupId) -> Result<usize, usize> {
        self.timing_groups
            .binary_search_by_key(&id, |group| group.id)
    }

    pub fn push_timing_group(&mut self, attributes: TimingGroupAttributes) -> TimingGroupId {
        self.last_group_id += 1;
        let id = TimingGroupId(self.last_group_id);
        self.timing_groups.push(TimingGroup {
            id,
            attributes,
            events: Vec::new(),
        });
        id
    }

    pub fn push_event(&mut self, kind: EventKind) -> EventId {
        let event = self.new_event(kind);
        let id = event.id;
        let slot = self.events.len();
        editing::index_event_into(
            &mut self.index,
            EventLocation {
                group: None,
                index: slot,
            },
            &event,
        );
        self.events.push(event);
        id
    }

    pub fn push_arc(
        &mut self,
        spec: ArcSpec,
        tap_times: impl IntoIterator<Item = ChartTimeMs>,
    ) -> EventId {
        let event = self.new_arc(spec, tap_times);
        let id = event.id;
        let slot = self.events.len();
        editing::index_event_into(
            &mut self.index,
            EventLocation {
                group: None,
                index: slot,
            },
            &event,
        );
        self.events.push(event);
        id
    }

    pub fn push_group_event(&mut self, group: TimingGroupId, kind: EventKind) -> Option<EventId> {
        let index = self.group_index(group).ok()?;
        let event = self.new_event(kind);
        let id = event.id;
        let slot = self.timing_groups[index].events.len();
        editing::index_event_into(
            &mut self.index,
            EventLocation {
                group: Some(group),
                index: slot,
            },
            &event,
        );
        self.timing_groups[index].events.push(event);
        Some(id)
    }

    pub fn push_group_arc(
        &mut self,
        group: TimingGroupId,
        spec: ArcSpec,
        tap_times: impl IntoIterator<Item = ChartTimeMs>,
    ) -> Option<EventId> {
        let index = self.group_index(group).ok()?;
        let event = self.new_arc(spec, tap_times);
        let id = event.id;
        let slot = self.timing_groups[index].events.len();
        editing::index_event_into(
            &mut self.index,
            EventLocation {
                group: Some(group),
                index: slot,
            },
            &event,
        );
        self.timing_groups[index].events.push(event);
        Some(id)
    }

    pub fn push_event_in(
        &mut self,
        group: Option<TimingGroupId>,
        kind: EventKind,
    ) -> Option<EventId> {
        match group {
            None => Some(self.push_event(kind)),
            Some(group) => self.push_group_event(group, kind),
        }
    }

    pub fn push_arc_in(
        &mut self,
        group: Option<TimingGroupId>,
        spec: ArcSpec,
        tap_times: impl IntoIterator<Item = ChartTimeMs>,
    ) -> Option<EventId> {
        match group {
            None => Some(self.push_arc(spec, tap_times)),
            Some(group) => self.push_group_arc(group, spec, tap_times),
        }
    }

    fn new_event(&mut self, mut kind: EventKind) -> Event {
        let id = self.allocate_event_id();
        if let EventKind::Arc(arc) = &mut kind {
            for tap in &mut arc.taps {
                tap.id = self.allocate_event_id();
            }
        }
        self.bindings.0.bind(&mut kind);
        Event { id, kind }
    }

    fn new_arc(
        &mut self,
        spec: ArcSpec,
        tap_times: impl IntoIterator<Item = ChartTimeMs>,
    ) -> Event {
        let id = self.allocate_event_id();
        let taps = tap_times
            .into_iter()
            .map(|timing| ArcTap {
                id: self.allocate_event_id(),
                timing,
            })
            .collect();
        let mut kind = EventKind::Arc(ArcNote { spec, taps });
        self.bindings.0.bind(&mut kind);
        Event { id, kind }
    }

    fn allocate_event_id(&mut self) -> EventId {
        self.last_event_id += 1;
        EventId(self.last_event_id)
    }

    #[cfg(feature = "serde")]
    fn rebuild_index(&mut self) {
        self.index.clear();
        for (slot, event) in self.events.iter().enumerate() {
            self.last_event_id = self.last_event_id.max(event.id.0);
            if let EventKind::Arc(arc) = &event.kind {
                for tap in arc.taps() {
                    self.last_event_id = self.last_event_id.max(tap.id.0);
                }
            }
            editing::index_event_into(
                &mut self.index,
                EventLocation {
                    group: None,
                    index: slot,
                },
                event,
            );
        }
        for group in &self.timing_groups {
            self.last_group_id = self.last_group_id.max(group.id.0);
            for (slot, event) in group.events.iter().enumerate() {
                self.last_event_id = self.last_event_id.max(event.id.0);
                if let EventKind::Arc(arc) = &event.kind {
                    for tap in arc.taps() {
                        self.last_event_id = self.last_event_id.max(tap.id.0);
                    }
                }
                editing::index_event_into(
                    &mut self.index,
                    EventLocation {
                        group: Some(group.id),
                        index: slot,
                    },
                    event,
                );
            }
        }
    }
}
