//! Editable chart data, independent of its file representation.

mod curve;
mod editing;
mod scene;
mod timing_group;

pub use editing::{EventLocation, LocatedNote};
pub use scene::{Camera, CameraEase, SceneAction, SceneControl, SceneParameter};
pub use timing_group::{TimingGroup, TimingGroupAttributes, TimingGroupId};

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub struct ChartTimeMs(pub i64);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct EventId(u64);

#[derive(Clone, Debug, PartialEq)]
pub struct Timing {
    pub timing: ChartTimeMs,
    pub bpm: f32,
    pub beats_per_line: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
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
pub struct Tap {
    pub timing: ChartTimeMs,
    pub lane: GroundLane,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hold {
    pub timing: ChartTimeMs,
    pub end_timing: ChartTimeMs,
    pub lane: GroundLane,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Flick {
    pub timing: ChartTimeMs,
    pub position: [f32; 2],
    pub velocity: [f32; 2],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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
pub enum ArcLineType {
    Normal,
    Void,
    Designant,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArcSpec {
    pub timing: ChartTimeMs,
    pub end_timing: ChartTimeMs,
    pub start_position: [f32; 2],
    pub end_position: [f32; 2],
    pub curve: ArcCurve,
    pub color: i32,
    pub effect: String,
    pub line_type: ArcLineType,
    pub smoothness: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArcTap {
    pub id: EventId,
    pub timing: ChartTimeMs,
}

#[derive(Clone, Debug, PartialEq)]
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
pub struct Event {
    pub id: EventId,
    pub kind: EventKind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chart {
    pub audio_offset: ChartTimeMs,
    pub timing_point_density_factor: f32,
    /// Additional AFF headers in insertion order.
    pub additional_metadata: Vec<(String, String)>,
    events: Vec<Event>,
    timing_groups: Vec<TimingGroup>,
    last_event_id: u64,
    last_group_id: usize,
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
        self.events.push(event);
        id
    }

    pub fn push_group_event(&mut self, group: TimingGroupId, kind: EventKind) -> Option<EventId> {
        let index = self.group_index(group).ok()?;
        let event = self.new_event(kind);
        let id = event.id;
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
        self.timing_groups[index].events.push(event);
        Some(id)
    }

    fn new_event(&mut self, mut kind: EventKind) -> Event {
        let id = self.allocate_event_id();
        if let EventKind::Arc(arc) = &mut kind {
            for tap in &mut arc.taps {
                tap.id = self.allocate_event_id();
            }
        }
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
        Event {
            id,
            kind: EventKind::Arc(ArcNote { spec, taps }),
        }
    }

    fn allocate_event_id(&mut self) -> EventId {
        self.last_event_id += 1;
        EventId(self.last_event_id)
    }
}
