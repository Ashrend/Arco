//! A group drag has one temporal offset and one spatial offset. Snap only the
//! anchor; preserve all other note intervals, lane gaps, and Arc shapes.
use super::{DragMode, MAX_TIME, MIN_TIME, NoteDrag, Target};
use crate::{
    DraftNote, EditError, Editor, Pointer, Transaction,
    batch::{is_standalone_carrier, shift_note},
};
use arco_chart::{ChartTimeMs, EventId, EventKind, GroundLane, TimingGroupId};
use std::collections::HashSet;

enum Origin {
    Ground(GroundLane),
    Sky([f32; 2], [f32; 2]),
    Attached,
}

struct SkyAnchor {
    position: [f32; 2],
    timing: ChartTimeMs,
    group: Option<TimingGroupId>,
}

pub(super) struct GroupDrag {
    pub(super) hidden: HashSet<EventId>,
    origins: Vec<Origin>,
    anchor: ChartTimeMs,
    delta: i64,
    min_delta: i64,
    max_delta: i64,
    sky: Option<SkyAnchor>,
    lane: Option<f32>,
    has_sky: bool,
}

impl GroupDrag {
    pub(super) fn begin(editor: &Editor, hit: EventId) -> Option<NoteDrag> {
        let chart = editor.chart();
        let ids = editor.selection();
        let selected: HashSet<_> = ids.iter().copied().collect();
        if !selected.contains(&hit) && !selected.contains(&chart.locate_note(hit)?.event.id) {
            return None;
        }
        let first = chart.locate_note(ids[0])?;
        let anchor = first
            .child
            .map_or_else(|| first.event.kind.timing(), |tap| tap.timing);
        let mut group = Self {
            hidden: HashSet::new(),
            origins: Vec::with_capacity(ids.len()),
            anchor,
            delta: 0,
            min_delta: i64::MIN,
            max_delta: i64::MAX,
            sky: None,
            lane: None,
            has_sky: false,
        };
        let mut drafts = Vec::with_capacity(ids.len());
        for &id in ids {
            let located = chart.locate_note(id)?;
            let parent = located.event;
            let child = located.child;
            let timing_group = located.location.group;
            if group.hidden.contains(&parent.id) {
                continue;
            }
            let mut attached = None;
            let origin = match &parent.kind {
                EventKind::Tap(tap) => {
                    group.limit(tap.timing)?;
                    Origin::Ground(tap.lane)
                }
                EventKind::Hold(hold) => {
                    group.limit(hold.timing)?;
                    group.limit(hold.end_timing)?;
                    Origin::Ground(hold.lane)
                }
                EventKind::Arc(arc) => {
                    group.has_sky = true;
                    let spec = &arc.spec;
                    if let Some(tap) = child
                        && !selected.contains(&parent.id)
                        && !(is_standalone_carrier(arc)
                            && arc.taps().iter().all(|t| selected.contains(&t.id)))
                    {
                        // An attached tap has no independent XY. Its time can
                        // move within the parent without moving unselected taps.
                        group.limit(tap.timing)?;
                        group.min_delta = group
                            .min_delta
                            .max(spec.timing.0.checked_sub(tap.timing.0)?);
                        group.max_delta = group
                            .max_delta
                            .min(spec.end_timing.0.checked_sub(tap.timing.0)?);
                        attached = Some(tap);
                        Origin::Attached
                    } else {
                        group.limit(spec.timing)?;
                        group.limit(spec.end_timing)?;
                        for tap in arc.taps() {
                            group.limit(tap.timing)?;
                            group.hidden.insert(tap.id);
                        }
                        group.sky.get_or_insert_with(|| {
                            let timing = child.map_or(spec.timing, |tap| tap.timing);
                            let position = if spec.is_sized_tap() {
                                std::array::from_fn(|axis| {
                                    (spec.start_position[axis] + spec.end_position[axis]) * 0.5
                                })
                            } else if child.is_some() {
                                spec.coordinates_at(spec.fraction_at(timing))
                            } else {
                                spec.start_position
                            };
                            SkyAnchor {
                                position,
                                timing,
                                group: timing_group,
                            }
                        });
                        Origin::Sky(spec.start_position, spec.end_position)
                    }
                }
                _ => return None,
            };
            if let Origin::Ground(lane) = origin {
                group.lane.get_or_insert(lane_index(lane));
            }
            let draft = if let Some(tap) = attached {
                group.hidden.insert(tap.id);
                DraftNote {
                    group: timing_group,
                    event: parent.arc_tap_snapshot(tap)?,
                    replaces: Some(tap.id),
                    only_taps: true,
                }
            } else {
                group.hidden.insert(parent.id);
                crate::arc_node::replacement(timing_group, parent.clone())
            };
            group.origins.push(origin);
            drafts.push(draft);
        }
        if drafts.is_empty() || group.min_delta > 0 || group.max_delta < 0 {
            return None;
        }
        Some(NoteDrag {
            target: Target::Group(Box::new(group)),
            drafts,
        })
    }

    fn limit(&mut self, t: ChartTimeMs) -> Option<()> {
        i32::try_from(t.0).ok()?;
        self.min_delta = self.min_delta.max(MIN_TIME - t.0);
        self.max_delta = self.max_delta.min(MAX_TIME - t.0);
        Some(())
    }

    pub(super) fn wall(&self) -> Option<(ChartTimeMs, Option<TimingGroupId>)> {
        let sky = self.sky.as_ref()?;
        Some((ChartTimeMs(sky.timing.0 + self.delta), sky.group))
    }

    pub(super) fn update(
        &mut self,
        drafts: &mut [DraftNote],
        mode: DragMode,
        pointer: Pointer,
        wide: bool,
    ) {
        match mode {
            DragMode::Time => {
                let Some(p) = pointer.ground else {
                    return;
                };
                let delta = (p.time.0 - self.anchor.0).clamp(self.min_delta, self.max_delta);
                if delta == self.delta {
                    return;
                }
                let step = delta - self.delta;
                for draft in drafts {
                    if draft.only_taps {
                        let EventKind::Arc(arc) = &draft.event.kind else {
                            unreachable!()
                        };
                        let tap = &arc.taps()[0];
                        let time = ChartTimeMs(tap.timing.0 + step);
                        draft.event.retime_arc_tap(tap.id, time);
                    } else {
                        shift_note(&mut draft.event, i128::from(step))
                            .expect("group limits include every endpoint and tap");
                    }
                }
                self.delta = delta;
            }
            DragMode::Position if self.has_sky => {
                let (Some(sky), Some(pos)) = (&self.sky, pointer.coordinates) else {
                    return;
                };
                let translate =
                    |p: [f32; 2]| std::array::from_fn(|i| p[i] + (pos[i] - sky.position[i]));
                for (draft, origin) in drafts.iter_mut().zip(&self.origins) {
                    if let (EventKind::Arc(arc), Origin::Sky(start, end)) =
                        (&mut draft.event.kind, origin)
                    {
                        arc.spec.start_position = translate(*start);
                        arc.spec.end_position = translate(*end);
                    }
                }
            }
            DragMode::Position => {
                let (Some(start), Some(cursor)) = (self.lane, pointer.ground) else {
                    return;
                };
                let (lo, hi) = if wide { (0., 5.) } else { (1., 4.) };
                let mut delta = f32::from(cursor.lane) - start;
                // Stop the entire group at the edge, never collapse lanes.
                for origin in &self.origins {
                    if let Origin::Ground(lane) = origin {
                        let index = lane_index(*lane);
                        delta = delta.clamp((lo - index).min(0.), (hi - index).max(0.));
                    }
                }
                for (draft, origin) in drafts.iter_mut().zip(&self.origins) {
                    let Origin::Ground(lane) = origin else {
                        continue;
                    };
                    let index = lane_index(*lane) + delta;
                    let moved = match lane {
                        _ if delta == 0. => *lane,
                        GroundLane::Number(_) if index.fract() == 0. => {
                            GroundLane::Number(index as u8)
                        }
                        _ => GroundLane::Position((index - 0.5) / 4.),
                    };
                    match &mut draft.event.kind {
                        EventKind::Tap(note) => note.lane = moved,
                        EventKind::Hold(note) => note.lane = moved,
                        _ => unreachable!(),
                    }
                }
            }
        }
    }
}

fn lane_index(lane: GroundLane) -> f32 {
    lane.arc_x() * 2. + 1.5
}

impl Editor {
    pub(super) fn finish_selection_drag(
        &mut self,
        drafts: Vec<DraftNote>,
    ) -> Result<(), EditError> {
        let mut tx = Transaction::new("整体拖动音符");
        for draft in drafts {
            if draft.only_taps {
                let EventKind::Arc(arc) = &draft.event.kind else {
                    unreachable!()
                };
                let tap = &arc.taps()[0];
                if self
                    .chart()
                    .locate_note(tap.id)
                    .and_then(|n| n.child)
                    .is_some_and(|previous| previous.timing != tap.timing)
                {
                    tx.retime_arc_tap(tap.id, tap.timing);
                }
            } else if self
                .chart()
                .locate_note(draft.event.id)
                .is_some_and(|n| *n.event != draft.event)
            {
                tx.replace_event(draft.event.id, draft.event.kind);
            }
        }
        self.commit_user_tx(tx).map(|_| ())
    }
}
