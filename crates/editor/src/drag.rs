use super::{DraftNote, Editor, GroundPoint, Pointer, Transaction};
use arco_chart::{ArcLineType, ChartTimeMs, EventId, EventKind, GroundLane, TimingGroupId};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DragMode {
    #[default]
    Time,
    Position,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArcEnd {
    Start,
    End,
}

enum Target {
    Ground { anchor: i64 },
    Arc(ArcEnd),
    Attached(EventId),
    Single(EventId),
}

pub(crate) struct NoteDrag {
    target: Target,
    draft: DraftNote,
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
        Some((drag.wall_time()?, drag.draft.group))
    }

    pub fn set_drag_mode(&mut self, mode: DragMode, ground: Option<GroundPoint>) {
        if mode == self.drag_mode {
            return;
        }
        if mode == DragMode::Time
            && let Some(drag) = &mut self.note_drag
            && let Target::Ground { anchor } = &mut drag.target
            && let EventKind::Hold(hold) = &drag.draft.event.kind
        {
            *anchor = hold_anchor(ground, hold.timing);
        }
        self.drag_mode = mode;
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
                Target::Arc(end)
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
            draft: DraftNote {
                group: located.location.group,
                replaces: if attached {
                    pointer.note
                } else {
                    Some(event.id)
                },
                event,
                only_taps: attached,
            },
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
        let event = drag.draft.event;
        let mut tx = Transaction::new("拖动音符");
        if let Target::Attached(id) = drag.target {
            let Some(before) = self.chart().locate_note(id).and_then(|note| note.child) else {
                return Ok(());
            };
            let EventKind::Arc(arc) = event.kind else {
                unreachable!()
            };
            let time = arc.taps()[0].timing;
            if time == before.timing {
                return Ok(());
            }
            tx.retime_arc_tap(id, time);
        } else {
            if self
                .chart()
                .locate_note(event.id)
                .is_none_or(|note| *note.event == event)
            {
                return Ok(());
            }
            tx.replace_event(event.id, event.kind);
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
    pub(crate) fn draft(&self) -> &DraftNote {
        &self.draft
    }

    pub(crate) fn wall_time(&self) -> Option<ChartTimeMs> {
        let EventKind::Arc(arc) = &self.draft.event.kind else {
            return None;
        };
        match self.target {
            Target::Arc(ArcEnd::Start) => Some(arc.spec.timing),
            Target::Arc(ArcEnd::End) => Some(arc.spec.end_timing),
            Target::Single(_) => Some(arc.taps()[0].timing),
            _ => None,
        }
    }

    fn update(&mut self, mode: DragMode, pointer: Pointer, wide: bool) {
        let time = pointer.ground.map(|point| point.time);
        let lane = pointer.ground.map(|point| {
            GroundLane::Number(if wide {
                point.lane
            } else {
                point.lane.clamp(1, 4)
            })
        });
        let position = pointer.coordinates;
        let event = &mut self.draft.event;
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
            (EventKind::Arc(arc), Target::Arc(end), DragMode::Time) => {
                if let Some(time) = time {
                    match end {
                        ArcEnd::Start => {
                            let limit = arc
                                .taps()
                                .iter()
                                .map(|tap| tap.timing)
                                .fold(arc.spec.end_timing, ChartTimeMs::min);
                            if limit.0 >= MIN_TIME {
                                arc.spec.timing = time.min(limit);
                            }
                        }
                        ArcEnd::End => {
                            let limit = arc
                                .taps()
                                .iter()
                                .map(|tap| tap.timing)
                                .fold(arc.spec.timing, ChartTimeMs::max);
                            if limit.0 <= MAX_TIME {
                                arc.spec.end_timing = time.max(limit);
                            }
                        }
                    }
                }
            }
            (EventKind::Arc(arc), Target::Arc(end), DragMode::Position) => {
                if let Some(position) = position {
                    match end {
                        ArcEnd::Start => arc.spec.start_position = position,
                        ArcEnd::End => arc.spec.end_position = position,
                    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use arco_chart::{ArcCurve, ArcNote, ArcSpec, Chart, Hold, Tap};

    fn cursor(time: i64, lane: u8) -> Pointer {
        Pointer {
            ground: Some(GroundPoint {
                time: ChartTimeMs(time),
                lane,
            }),
            ..Pointer::default()
        }
    }

    fn grab(editor: &mut Editor, id: EventId, at: Pointer, end: Option<ArcEnd>) {
        assert!(editor.begin_note_drag(
            Pointer {
                note: Some(id),
                ..at
            },
            end
        ));
        assert!(editor.has_operation());
        let parent = editor.chart().locate_note(id).unwrap().event.id;
        let preview = editor.preview().unwrap();
        assert!(preview.hides(id) || preview.hides(parent));
    }

    fn arc(editor: &Editor, id: EventId) -> &ArcNote {
        let EventKind::Arc(arc) = &editor.chart().locate_note(id).unwrap().event.kind else {
            panic!("expected Arc");
        };
        arc
    }

    fn spec(start: i64, end: i64, line_type: ArcLineType) -> ArcSpec {
        ArcSpec {
            timing: ChartTimeMs(start),
            end_timing: ChartTimeMs(end),
            start_position: [0.1, 0.2],
            end_position: [0.8, 0.7],
            curve: ArcCurve::S,
            color: 0,
            effect: String::new(),
            line_type,
            smoothness: None,
        }
    }

    #[test]
    fn tap_switches_modes_and_commits_once_with_lane_limits() {
        let mut chart = Chart::default();
        let id = chart.push_event(EventKind::Tap(Tap {
            timing: ChartTimeMs(100),
            lane: GroundLane::Number(2),
        }));
        let mut editor = Editor::new(chart);
        assert_eq!(editor.drag_mode(), DragMode::Time);
        grab(&mut editor, id, cursor(100, 2), None);
        editor.move_note_drag(cursor(250, 2), false);
        editor.set_drag_mode(DragMode::Position, None);
        for (lane, wide, expected) in [(0, false, 1), (5, false, 4), (0, true, 0), (5, true, 5)] {
            editor.move_note_drag(cursor(300, lane), wide);
            let EventKind::Tap(tap) = &editor.preview().unwrap().notes[0].event.kind else {
                panic!()
            };
            assert_eq!(
                (tap.timing.0, tap.lane),
                (250, GroundLane::Number(expected))
            );
        }
        editor.set_drag_mode(DragMode::Time, None);
        editor.move_note_drag(cursor(450, 1), false);
        editor.finish_note_drag().unwrap();
        let EventKind::Tap(tap) = &editor.chart().locate_note(id).unwrap().event.kind else {
            panic!()
        };
        assert_eq!((tap.timing.0, tap.lane), (450, GroundLane::Number(5)));
        assert_eq!(editor.engine().history_entries().len(), 1);
        editor.undo();
        let EventKind::Tap(tap) = &editor.chart().locate_note(id).unwrap().event.kind else {
            panic!()
        };
        assert_eq!((tap.timing.0, tap.lane), (100, GroundLane::Number(2)));
    }

    #[test]
    fn hold_preserves_grab_offset_and_duration_and_clamps_lanes() {
        let mut chart = Chart::default();
        let id = chart.push_event(EventKind::Hold(Hold {
            timing: ChartTimeMs(100),
            end_timing: ChartTimeMs(500),
            lane: GroundLane::Number(2),
        }));
        let mut editor = Editor::new(chart);
        grab(&mut editor, id, cursor(300, 2), None);
        editor.move_note_drag(cursor(350, 2), false);
        let EventKind::Hold(hold) = &editor.preview().unwrap().notes[0].event.kind else {
            panic!()
        };
        assert_eq!((hold.timing.0, hold.end_timing.0), (150, 550));
        editor.set_drag_mode(DragMode::Position, None);
        for (lane, wide, expected) in [(0, false, 1), (5, false, 4), (5, true, 5), (0, true, 0)] {
            editor.move_note_drag(cursor(600, lane), wide);
            let EventKind::Hold(hold) = &editor.preview().unwrap().notes[0].event.kind else {
                panic!()
            };
            assert_eq!(
                (hold.timing.0, hold.end_timing.0, hold.lane),
                (150, 550, GroundLane::Number(expected))
            );
        }
        editor.set_drag_mode(DragMode::Time, cursor(600, 0).ground);
        editor.move_note_drag(cursor(600, 0), true);
        let EventKind::Hold(hold) = &editor.preview().unwrap().notes[0].event.kind else {
            panic!()
        };
        assert_eq!((hold.timing.0, hold.end_timing.0), (150, 550));
        editor.move_note_drag(cursor(MAX_TIME, 0), true);
        editor.finish_note_drag().unwrap();
        let EventKind::Hold(hold) = &editor.chart().locate_note(id).unwrap().event.kind else {
            panic!()
        };
        assert_eq!(
            (hold.timing.0, hold.end_timing.0),
            (MAX_TIME - 450, MAX_TIME - 50)
        );
        assert_eq!(hold.lane, GroundLane::Number(0));

        grab(&mut editor, id, Pointer::default(), None);
        editor.move_note_drag(cursor(MAX_TIME, 0), true);
        editor.finish_note_drag().unwrap();
        let EventKind::Hold(hold) = &editor.chart().locate_note(id).unwrap().event.kind else {
            panic!()
        };
        assert_eq!(
            (hold.timing.0, hold.end_timing.0),
            (MAX_TIME - 400, MAX_TIME)
        );
    }

    #[test]
    fn all_arc_line_types_drag_either_end_and_lock_wall_to_the_changed_time() {
        for line in [
            ArcLineType::Normal,
            ArcLineType::Void,
            ArcLineType::Designant,
        ] {
            let mut chart = Chart::default();
            let id = chart.push_arc(spec(100, 800, line), [ChartTimeMs(300), ChartTimeMs(600)]);
            let mut editor = Editor::new(chart);
            for (end, time, limit, position) in [
                (ArcEnd::Start, 900, 300, [0.4, 0.5]),
                (ArcEnd::End, 0, 600, [0.6, 0.3]),
            ] {
                editor.set_drag_mode(DragMode::Time, None);
                grab(&mut editor, id, Pointer::default(), Some(end));
                editor.move_note_drag(cursor(time, 2), false);
                assert_eq!(editor.wall_time(), None);
                editor.set_drag_mode(DragMode::Position, None);
                assert_eq!(editor.wall_time(), Some(ChartTimeMs(limit)));
                editor.move_note_drag(
                    Pointer {
                        coordinates: Some(position),
                        ..Pointer::default()
                    },
                    false,
                );
                editor.finish_note_drag().unwrap();
                let spec = &arc(&editor, id).spec;
                match end {
                    ArcEnd::Start => {
                        assert_eq!((spec.timing.0, spec.start_position), (limit, position))
                    }
                    ArcEnd::End => {
                        assert_eq!((spec.end_timing.0, spec.end_position), (limit, position))
                    }
                }
            }
            assert_eq!(
                arc(&editor, id)
                    .taps()
                    .iter()
                    .map(|tap| tap.timing.0)
                    .collect::<Vec<_>>(),
                [300, 600]
            );
        }
    }

    #[test]
    fn attached_tap_clamps_both_ways_and_position_mode_is_a_noop() {
        let mut chart = Chart::default();
        let id = chart.push_arc(
            spec(100, 800, ArcLineType::Void),
            [ChartTimeMs(300), ChartTimeMs(600)],
        );
        let mut editor = Editor::new(chart);
        let tap = arc(&editor, id).taps()[0].id;
        for (time, expected) in [(0, 100), (900, 800)] {
            editor.set_drag_mode(DragMode::Time, None);
            grab(&mut editor, tap, Pointer::default(), None);
            assert!(!editor.preview().unwrap().hides(id));
            assert!(editor.preview().unwrap().notes[0].only_taps);
            editor.move_note_drag(cursor(time, 2), false);
            editor.set_drag_mode(DragMode::Position, None);
            assert_eq!(editor.wall_time(), None);
            editor.move_note_drag(
                Pointer {
                    coordinates: Some([1.0, 1.0]),
                    ..Pointer::default()
                },
                false,
            );
            editor.finish_note_drag().unwrap();
            assert_eq!(
                editor
                    .chart()
                    .locate_note(tap)
                    .unwrap()
                    .child
                    .unwrap()
                    .timing
                    .0,
                expected
            );
            assert_eq!(arc(&editor, id).spec, spec(100, 800, ArcLineType::Void));
        }
    }

    #[test]
    fn single_void_and_designant_taps_move_their_carrier_but_trace_hits_move_only_an_end() {
        for line in [ArcLineType::Void, ArcLineType::Designant] {
            let mut chart = Chart::default();
            let id = chart.push_arc(spec(100, 101, line), [ChartTimeMs(100)]);
            let mut editor = Editor::new(chart);
            let tap = arc(&editor, id).taps()[0].id;
            grab(&mut editor, id, Pointer::default(), Some(ArcEnd::End));
            editor.move_note_drag(cursor(120, 1), false);
            let EventKind::Arc(ghost) = &editor.preview().unwrap().notes[0].event.kind else {
                panic!()
            };
            assert_eq!(
                (
                    ghost.spec.timing.0,
                    ghost.spec.end_timing.0,
                    ghost.taps()[0].timing.0
                ),
                (100, 120, 100)
            );
            assert!(editor.cancel_interaction());
            assert_eq!(arc(&editor, id).spec.end_timing.0, 101);
            assert!(editor.engine().history_entries().is_empty());

            grab(&mut editor, tap, Pointer::default(), None);
            assert!(editor.preview().unwrap().hides(id));
            editor.move_note_drag(cursor(MAX_TIME, 2), false);
            editor.set_drag_mode(DragMode::Position, None);
            assert_eq!(editor.wall_time(), Some(ChartTimeMs(MAX_TIME - 1)));
            let position = [0.3, 0.4];
            editor.move_note_drag(
                Pointer {
                    coordinates: Some(position),
                    ..Pointer::default()
                },
                false,
            );
            editor.finish_note_drag().unwrap();

            let moved = arc(&editor, id);
            assert_eq!(moved.spec.timing.0, MAX_TIME - 1);
            assert_eq!(moved.spec.end_timing.0, MAX_TIME);
            assert_eq!(moved.spec.start_position, position);
            assert_eq!(moved.spec.end_position, position);
            assert_eq!(
                (moved.taps()[0].id, moved.taps()[0].timing.0),
                (tap, MAX_TIME - 1)
            );
            assert_eq!(editor.engine().history_entries().len(), 1);
            editor.undo();
            assert_eq!(arc(&editor, id).spec, spec(100, 101, line));
            grab(&mut editor, tap, Pointer::default(), None);
            editor.finish_note_drag().unwrap();
            assert!(!editor.can_undo());
        }
    }
}
