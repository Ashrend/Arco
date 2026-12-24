use arco_chart::{
    ArcCurve, ArcLineType, ArcSpec, Chart, ChartTimeMs, Event, EventId, EventKind, EventLocation,
    GroundLane, Hold, LocatedNote, TimingGroupId,
};

use super::arc_node::{ArcNode, replacement};
use super::{ArcEnd, DraftNote, Editor, GroundPoint, Pointer, ReselectField};

pub(super) enum Draft {
    Hold(Hold),
    Arc { spec: ArcSpec, step: ArcStep },
    Standalone(ArcSpec),
    Reselect(Reselect),
}

#[derive(Clone, Copy)]
pub(super) enum ArcStep {
    StartPosition,
    EndTiming,
    EndPosition,
}

pub(super) enum Commit {
    Hold(Hold),
    Arc(ArcSpec, Option<ChartTimeMs>),
    Reselect {
        selected_id: EventId,
        notes: Vec<DraftNote>,
    },
}

impl Draft {
    pub fn hold(point: GroundPoint) -> Self {
        Self::Hold(Hold {
            timing: point.time,
            end_timing: point.time,
            lane: GroundLane::Number(point.lane),
        })
    }

    pub fn status(&self) -> &'static str {
        match self {
            Self::Hold(_) => "选取 Hold 结束时刻",
            Self::Arc {
                step: ArcStep::StartPosition,
                ..
            } => "选取 Arc 起点",
            Self::Arc {
                step: ArcStep::EndTiming,
                ..
            } => "选取 Arc 结束时刻",
            Self::Arc {
                step: ArcStep::EndPosition,
                ..
            } => "选取 Arc 终点",
            Self::Standalone(_) => "选取 ArcTap 位置",
            Self::Reselect(edit) => match edit.field {
                ReselectField::Timing => "重选起始时刻",
                ReselectField::EndTiming => "重选结束时刻",
                ReselectField::StartPosition => "重选空间起点",
                ReselectField::EndPosition => "重选空间终点",
                ReselectField::Lane => "重选轨道",
            },
        }
    }

    pub fn wall_time(&self) -> Option<ChartTimeMs> {
        match self {
            Self::Arc {
                spec,
                step: ArcStep::StartPosition,
            }
            | Self::Standalone(spec) => Some(spec.timing),
            Self::Arc {
                spec,
                step: ArcStep::EndPosition,
            } => Some(spec.end_timing),
            Self::Reselect(reselect) => reselect.wall_time(),
            _ => None,
        }
    }

    pub fn update(&mut self, pointer: Pointer) {
        match self {
            Self::Hold(note) => {
                if let Some(point) = pointer.ground.filter(|point| point.time > note.timing) {
                    note.end_timing = point.time;
                }
            }
            Self::Arc { spec, step } => match step {
                ArcStep::StartPosition => {
                    if let Some(point) = pointer.coordinates {
                        spec.start_position = point;
                        spec.end_position = point;
                    }
                }
                ArcStep::EndTiming => {
                    if let Some(point) = pointer.ground.filter(|point| point.time >= spec.timing) {
                        spec.end_timing = point.time;
                    }
                }
                ArcStep::EndPosition => {
                    if let Some(point) = pointer.coordinates {
                        spec.end_position = point;
                    }
                }
            },
            Self::Standalone(spec) => {
                if let Some(point) = pointer.coordinates {
                    spec.start_position = point;
                    spec.end_position = point;
                }
            }
            Self::Reselect(edit) => {
                edit.update(pointer);
            }
        }
    }

    pub fn confirm(&mut self, pointer: Pointer) -> Option<Commit> {
        match self {
            Self::Hold(hold) => {
                let _ = pointer.ground.filter(|point| point.time > hold.timing)?;
                Some(Commit::Hold(hold.clone()))
            }
            Self::Arc { spec, step } => {
                *step = match step {
                    ArcStep::StartPosition if pointer.coordinates.is_some() => ArcStep::EndTiming,
                    ArcStep::EndTiming
                        if pointer
                            .ground
                            .is_some_and(|point| point.time >= spec.timing) =>
                    {
                        ArcStep::EndPosition
                    }
                    ArcStep::EndPosition if pointer.coordinates.is_some() => {
                        return Some(Commit::Arc(spec.clone(), None));
                    }
                    _ => return None,
                };
                None
            }
            Self::Standalone(spec)
                if pointer.coordinates.is_some() && i32::try_from(spec.end_timing.0).is_ok() =>
            {
                Some(Commit::Arc(spec.clone(), Some(spec.timing)))
            }
            Self::Reselect(edit) => {
                edit.update(pointer)?;
                Some(Commit::Reselect {
                    selected_id: edit.id,
                    notes: std::mem::take(&mut edit.preview),
                })
            }
            _ => None,
        }
    }

    pub fn reselect_notes(&self) -> Option<&[DraftNote]> {
        match self {
            Self::Reselect(edit) => Some(&edit.preview),
            _ => None,
        }
    }

    pub fn ghost(&self, group: Option<TimingGroupId>) -> Option<DraftNote> {
        Some(match self {
            Self::Hold(note) => {
                let mut chart = Chart::default();
                chart.push_event(EventKind::Hold(note.clone()));
                DraftNote {
                    group,
                    event: chart.events()[0].clone(),
                    replaces: None,
                    only_taps: false,
                }
            }
            Self::Arc { spec, .. } => ghost_arc(group, spec.clone(), None, false),
            Self::Standalone(spec) => ghost_arc(group, spec.clone(), Some(spec.timing), false),
            Self::Reselect(_) => return None,
        })
    }
}

pub(super) fn ghost_arc(
    group: Option<TimingGroupId>,
    spec: ArcSpec,
    time: Option<ChartTimeMs>,
    only_taps: bool,
) -> DraftNote {
    let mut chart = Chart::default();
    chart.push_arc(spec, time);
    DraftNote {
        group,
        event: chart.events()[0].clone(),
        replaces: None,
        only_taps,
    }
}

pub(super) fn arc(
    time: ChartTimeMs,
    position: [f32; 2],
    color: i32,
    line_type: ArcLineType,
    curve: ArcCurve,
) -> ArcSpec {
    ArcSpec {
        timing: time,
        end_timing: time,
        start_position: position,
        end_position: position,
        curve,
        color,
        effect: "none".to_string(),
        line_type,
        plugin_color: None,
        plugin_curve: None,
        smoothness: None,
    }
}

pub(super) fn standalone(time: ChartTimeMs, position: [f32; 2], color: i32) -> ArcSpec {
    let mut spec = arc(time, position, color, ArcLineType::Void, ArcCurve::S);
    spec.end_timing = ChartTimeMs(time.0.saturating_add(1));
    spec
}

pub(super) struct Reselect {
    pub(super) id: EventId,
    field: ReselectField,
    location: EventLocation,
    original: Event,
    preview: Vec<DraftNote>,
    node: Option<ArcNode>,
}

impl Reselect {
    pub fn new(
        editor: &Editor,
        note: LocatedNote<'_>,
        id: EventId,
        field: ReselectField,
    ) -> Option<Self> {
        use ReselectField::{EndPosition, EndTiming, Lane, StartPosition, Timing};
        let supported = match &note.event.kind {
            EventKind::Tap(_) => matches!(field, Timing | Lane),
            EventKind::Hold(_) => matches!(field, Timing | EndTiming | Lane),
            EventKind::Arc(_) if note.child.is_some() => field == Timing,
            EventKind::Arc(_) => matches!(field, Timing | EndTiming | StartPosition | EndPosition),
            _ => false,
        };
        if !supported {
            return None;
        }
        let (node, preview) = if editor.arc_node_editing().enabled
            && note.child.is_none()
            && matches!(note.event.kind, EventKind::Arc(_))
        {
            let end = if matches!(field, Timing | StartPosition) {
                ArcEnd::Start
            } else {
                ArcEnd::End
            };
            let (node, preview) = ArcNode::collect(editor, &note, end);
            (Some(node), preview)
        } else {
            (
                None,
                vec![replacement(note.location.group, note.event.clone())],
            )
        };
        Some(Self {
            id,
            field,
            location: note.location,
            original: note.event.clone(),
            preview,
            node,
        })
    }

    fn update(&mut self, pointer: Pointer) -> Option<()> {
        if let Some(node) = &self.node {
            match self.field {
                ReselectField::Timing | ReselectField::EndTiming => {
                    let time = pointer.ground?.time;
                    if !node.contains(time) {
                        return None;
                    }
                    node.retime(&mut self.preview, time);
                }
                _ => node.reposition(&mut self.preview, pointer.coordinates?),
            }
        } else {
            self.preview[0] = replacement(self.location.group, self.candidate(pointer)?);
        }
        Some(())
    }

    fn wall_time(&self) -> Option<ChartTimeMs> {
        let EventKind::Arc(note) = &self.original.kind else {
            return None;
        };
        match self.field {
            ReselectField::StartPosition => Some(note.spec.timing),
            ReselectField::EndPosition => Some(note.spec.end_timing),
            _ => None,
        }
    }

    fn candidate(&self, pointer: Pointer) -> Option<Event> {
        use ReselectField::{EndPosition, EndTiming, Lane, StartPosition, Timing};
        let mut event = self.original.clone();
        if event.id != self.id {
            return event
                .retime_arc_tap(self.id, pointer.ground?.time)
                .then_some(event);
        }
        match (&mut event.kind, self.field) {
            (EventKind::Tap(note), Timing) => note.timing = pointer.ground?.time,
            (EventKind::Tap(note), Lane) => note.lane = GroundLane::Number(pointer.ground?.lane),
            (EventKind::Hold(note), Lane) => note.lane = GroundLane::Number(pointer.ground?.lane),
            (EventKind::Hold(note), Timing) => {
                note.timing = pointer
                    .ground
                    .filter(|point| point.time < note.end_timing)?
                    .time;
            }
            (EventKind::Hold(note), EndTiming) => {
                note.end_timing = pointer
                    .ground
                    .filter(|point| point.time > note.timing)?
                    .time;
            }
            (EventKind::Arc(note), Timing) => {
                let first = note
                    .taps()
                    .iter()
                    .map(|tap| tap.timing)
                    .min()
                    .map_or(note.spec.end_timing, |time| time.min(note.spec.end_timing));
                note.spec.timing = pointer.ground.filter(|point| point.time <= first)?.time;
            }
            (EventKind::Arc(note), EndTiming) => {
                let last = note
                    .taps()
                    .iter()
                    .map(|tap| tap.timing)
                    .max()
                    .map_or(note.spec.timing, |time| time.max(note.spec.timing));
                note.spec.end_timing = pointer.ground.filter(|point| point.time >= last)?.time;
            }
            (EventKind::Arc(note), StartPosition) => {
                note.spec.start_position = pointer.coordinates?
            }
            (EventKind::Arc(note), EndPosition) => note.spec.end_position = pointer.coordinates?,
            _ => return None,
        }
        Some(event)
    }
}
