mod selection;
use super::arc_node::ArcNode;
use super::{DraftNote, Editor, GroundPoint, Pointer, Transaction};
use arco_chart::{ArcLineType, ChartTimeMs, EventId, EventKind, GroundLane, TimingGroupId};
use selection::GroupDrag;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum DragMode {
    Time,
    #[default]
    Position,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArcEnd {
    Start,
    End,
}

enum Target {
    Group(Box<GroupDrag>),
    Ground { anchor: i64 },
    Arc(ArcEnd, ArcNode),
    Attached(EventId),
    Single(EventId),
}

pub(crate) struct NoteDrag {
    target: Target,
    drafts: Vec<DraftNote>,
}

const MIN_TIME: i64 = i32::MIN as i64;
const MAX_TIME: i64 = i32::MAX as i64;

impl Editor {
    pub fn drag_mode(&self) -> DragMode {
        self.drag_mode
    }

    pub fn is_dragging_note(&self) -> bool {
        self.note_drag.is_some()
    }

    pub fn drag_wall(&self) -> Option<(ChartTimeMs, Option<TimingGroupId>)> {
        let drag = self
            .note_drag
            .as_ref()
            .filter(|_| self.drag_mode == DragMode::Position)?;
        if let Target::Group(group) = &drag.target {
            return group.wall();
        }
        Some((drag.wall_time()?, drag.drafts[0].group))
    }

    pub fn set_drag_mode(&mut self, mode: DragMode, ground: Option<GroundPoint>) {
        if mode == self.drag_mode {
            return;
        }
        if mode == DragMode::Time
            && let Some(drag) = &mut self.note_drag
            && let Target::Ground { anchor } = &mut drag.target
            && let EventKind::Hold(hold) = &drag.drafts[0].event.kind
        {
            *anchor = hold_anchor(ground, hold.timing);
        }
        self.drag_mode = mode;
    }

    /// Alt is sampled on press. A drag keeps its initial scope until release.
    pub fn begin_selection_drag(&mut self, pointer: Pointer) -> bool {
        if self.has_operation() || self.selection.len() < 2 {
            return false;
        }
        let Some(drag) = pointer.note.and_then(|hit| GroupDrag::begin(self, hit)) else {
            return false;
        };
        self.note_drag = Some(drag);
        self.ghost = None;
        true
    }

    pub fn is_dragging_selection(&self) -> bool {
        matches!(
            self.note_drag.as_ref().map(|drag| &drag.target),
            Some(Target::Group(_))
        )
    }

    pub fn begin_note_drag(&mut self, pointer: Pointer, arc_end: Option<ArcEnd>) -> bool {
        if self.has_operation() {
            return false;
        }
        let pointer = pointer.for_chart();
        let Some(located) = pointer.note.and_then(|id| self.chart().locate_note(id)) else {
            return false;
        };
        let target = match (&located.event.kind, located.child) {
            (EventKind::Tap(_), _) => Target::Ground { anchor: 0 },
            (EventKind::Hold(hold), _) => Target::Ground {
                anchor: hold_anchor(pointer.ground, hold.timing),
            },
            (EventKind::Arc(arc), Some(tap))
                if arc.spec.line_type != ArcLineType::Normal
                    && arc.spec.end_timing.0.checked_sub(arc.spec.timing.0) == Some(1)
                    && arc.taps().len() == 1 =>
            {
                Target::Single(tap.id)
            }
            (EventKind::Arc(_), Some(tap)) => Target::Attached(tap.id),
            (EventKind::Arc(_), None) => {
                let Some(end) = arc_end else { return false };
                let (node, drafts) = ArcNode::collect(self, &located, end);
                self.note_drag = Some(NoteDrag {
                    target: Target::Arc(end, node),
                    drafts,
                });
                self.ghost = None;
                return true;
            }
            _ => return false,
        };
        let attached = matches!(target, Target::Attached(_));
        let event = if attached {
            located
                .event
                .arc_tap_snapshot(located.child.unwrap())
                .unwrap()
        } else {
            located.event.clone()
        };
        self.note_drag = Some(NoteDrag {
            target,
            drafts: vec![DraftNote {
                group: located.location.group,
                replaces: if attached {
                    pointer.note
                } else {
                    Some(event.id)
                },
                event,
                only_taps: attached,
            }],
        });
        self.ghost = None;
        true
    }

    pub fn move_note_drag(&mut self, pointer: Pointer, wide: bool) {
        if let Some(drag) = &mut self.note_drag {
            drag.update(self.drag_mode, pointer.for_chart(), wide);
        }
    }

    pub fn finish_note_drag(&mut self) -> Result<(), super::EditError> {
        let Some(drag) = self.note_drag.take() else {
            return Ok(());
        };
        if matches!(drag.target, Target::Group(_)) {
            return self.finish_selection_drag(drag.drafts);
        }
        let mut tx = Transaction::new("拖动音符");
        if let Target::Attached(id) = drag.target {
            let Some(before) = self.chart().locate_note(id).and_then(|note| note.child) else {
                return Ok(());
            };
            let EventKind::Arc(arc) = &drag.drafts[0].event.kind else {
                unreachable!()
            };
            let time = arc.taps()[0].timing;
            if time == before.timing {
                return Ok(());
            }
            tx.retime_arc_tap(id, time);
        } else {
            self.replace_drafts(&mut tx, drag.drafts);
        }
        self.commit_user_tx(tx).map(|_| ())
    }

    pub fn cancel_note_drag(&mut self) -> bool {
        self.note_drag.take().is_some()
    }
}

fn hold_anchor(ground: Option<GroundPoint>, start: ChartTimeMs) -> i64 {
    ground.map_or(0, |point| point.time.0.saturating_sub(start.0))
}

impl NoteDrag {
    pub(super) fn hidden(&self) -> Option<&std::collections::HashSet<EventId>> {
        if let Target::Group(group) = &self.target {
            Some(&group.hidden)
        } else {
            None
        }
    }

    pub(crate) fn drafts(&self) -> &[DraftNote] {
        &self.drafts
    }

    pub(crate) fn wall_time(&self) -> Option<ChartTimeMs> {
        let EventKind::Arc(arc) = &self.drafts[0].event.kind else {
            return None;
        };
        match self.target {
            Target::Arc(ArcEnd::Start, _) => Some(arc.spec.timing),
            Target::Arc(ArcEnd::End, _) => Some(arc.spec.end_timing),
            Target::Single(_) => Some(arc.taps()[0].timing),
            _ => None,
        }
    }

    fn update(&mut self, mode: DragMode, pointer: Pointer, wide: bool) {
        if let Target::Group(group) = &mut self.target {
            group.update(&mut self.drafts, mode, pointer, wide);
            return;
        }
        let time = pointer.ground.map(|point| point.time);
        if let Target::Arc(_, node) = &self.target {
            match mode {
                DragMode::Time => {
                    if let Some(time) = time {
                        node.retime(&mut self.drafts, time);
                    }
                }
                DragMode::Position => {
                    if let Some(position) = pointer.coordinates {
                        node.reposition(&mut self.drafts, position);
                    }
                }
            }
            return;
        }
        let lane = pointer.ground.map(|point| {
            GroundLane::Number(if wide {
                point.lane
            } else {
                point.lane.clamp(1, 4)
            })
        });
        let position = pointer.coordinates;
        let event = &mut self.drafts[0].event;
        match (&mut event.kind, &self.target, mode) {
            (EventKind::Tap(tap), _, DragMode::Time) => {
                if let Some(time) = time {
                    tap.timing = time;
                }
            }
            (EventKind::Tap(tap), _, DragMode::Position) => {
                if let Some(lane) = lane {
                    tap.lane = lane;
                }
            }
            (EventKind::Hold(hold), Target::Ground { anchor }, DragMode::Time) => {
                if let Some(time) = time {
                    let duration = i128::from(hold.end_timing.0) - i128::from(hold.timing.0);
                    let min = i128::from(MIN_TIME).max(i128::from(MIN_TIME) - duration);
                    let max = i128::from(MAX_TIME).min(i128::from(MAX_TIME) - duration);
                    if min <= max {
                        let start = (i128::from(time.0) - i128::from(*anchor)).clamp(min, max);
                        hold.timing = ChartTimeMs(start as i64);
                        hold.end_timing = ChartTimeMs((start + duration) as i64);
                    }
                }
            }
            (EventKind::Hold(hold), _, DragMode::Position) => {
                if let Some(lane) = lane {
                    hold.lane = lane;
                }
            }
            (EventKind::Arc(arc), Target::Attached(id), DragMode::Time) => {
                if let Some(time) = time
                    && arc.spec.timing <= arc.spec.end_timing
                {
                    let time = time.clamp(arc.spec.timing, arc.spec.end_timing);
                    event.retime_arc_tap(*id, time);
                }
            }
            (EventKind::Arc(arc), Target::Single(id), DragMode::Time) => {
                if let Some(time) = time {
                    let time = ChartTimeMs(time.0.min(MAX_TIME - 1));
                    arc.spec.timing = time;
                    arc.spec.end_timing = ChartTimeMs(time.0 + 1);
                    event.retime_arc_tap(*id, time);
                }
            }
            (EventKind::Arc(arc), Target::Single(_), DragMode::Position) => {
                if let Some(position) = position {
                    arc.spec.start_position = position;
                    arc.spec.end_position = position;
                }
            }
            _ => {}
        }
    }
}
