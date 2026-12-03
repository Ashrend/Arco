use crate::{
    ArcTap, Chart, ChartTimeMs, Event, EventId, EventKind, TimingGroup, TimingGroupAttributes,
    TimingGroupId,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EventLocation {
    pub group: Option<TimingGroupId>,
    pub index: usize,
}

pub struct LocatedNote<'a> {
    pub location: EventLocation,
    pub event: &'a Event,
    pub child: Option<&'a ArcTap>,
}

impl Chart {
    pub fn restore_timing_group(&mut self, index: usize, group: TimingGroup) -> bool {
        if group.id.0 > self.last_group_id || self.group_index(group.id) != Err(index) {
            return false;
        }
        self.timing_groups.insert(index, group);
        true
    }

    pub fn remove_timing_group(&mut self, id: TimingGroupId) -> Option<TimingGroup> {
        let index = self.group_index(id).ok()?;
        Some(self.timing_groups.remove(index))
    }

    pub fn set_timing_group_attributes(
        &mut self,
        id: TimingGroupId,
        attributes: TimingGroupAttributes,
    ) -> bool {
        let Ok(index) = self.group_index(id) else {
            return false;
        };
        self.timing_groups[index].attributes = attributes;
        true
    }

    pub fn events_in(&self, group: Option<TimingGroupId>) -> Option<&[Event]> {
        match group {
            None => Some(self.events()),
            Some(id) => self.timing_group(id).map(|group| group.events()),
        }
    }

    pub fn entries(&self) -> impl Iterator<Item = (EventLocation, &Event)> {
        let locate = |group, index, event| (EventLocation { group, index }, event);
        self.events()
            .iter()
            .enumerate()
            .map(move |(index, event)| locate(None, index, event))
            .chain(self.timing_groups().iter().flat_map(move |group| {
                group
                    .events()
                    .iter()
                    .enumerate()
                    .map(move |(index, event)| locate(Some(group.id), index, event))
            }))
    }

    pub fn locate_note(&self, id: EventId) -> Option<LocatedNote<'_>> {
        self.entries().find_map(|(location, event)| {
            if event.id == id {
                return Some(LocatedNote {
                    location,
                    event,
                    child: None,
                });
            }
            match &event.kind {
                EventKind::Arc(arc) => {
                    arc.taps()
                        .iter()
                        .find(|tap| tap.id == id)
                        .map(|tap| LocatedNote {
                            location,
                            event,
                            child: Some(tap),
                        })
                }
                _ => None,
            }
        })
    }

    /// Changes a slot using event snapshots from this chart's edit history.
    /// A missing expected ID inserts at the slot without replacing its current occupant.
    pub fn apply_event_snapshot(
        &mut self,
        location: EventLocation,
        expected: Option<EventId>,
        replacement: Option<Event>,
    ) -> bool {
        if let Some(event) = &replacement {
            if expected.is_some_and(|id| id != event.id) {
                return false;
            }
            let owns_id = |id: EventId| id.0 <= self.last_event_id;
            if !owns_id(event.id) || (expected.is_none() && self.locate_note(event.id).is_some()) {
                return false;
            }
            if let EventKind::Arc(arc) = &event.kind {
                for tap in arc.taps() {
                    if !owns_id(tap.id)
                        || self
                            .locate_note(tap.id)
                            .is_some_and(|found| Some(found.event.id) != expected)
                    {
                        return false;
                    }
                }
            }
        }
        let events = match location.group {
            Some(group) => match self.group_index(group) {
                Ok(index) => &mut self.timing_groups[index].events,
                Err(_) => return false,
            },
            None => &mut self.events,
        };
        if let Some(id) = expected {
            if events
                .get(location.index)
                .is_none_or(|event| event.id != id)
            {
                return false;
            }
            if let Some(event) = replacement {
                events[location.index] = event;
            } else {
                events.remove(location.index);
            }
        } else if let Some(event) = replacement {
            if location.index > events.len() {
                return false;
            }
            events.insert(location.index, event);
        }
        true
    }

    pub fn add_arc_tap(&mut self, parent: EventId, time: ChartTimeMs) -> Option<EventId> {
        let found = self.locate_note(parent)?;
        let location = found.location;
        let EventKind::Arc(arc) = &found.event.kind else {
            return None;
        };
        if found.child.is_some() || time < arc.spec.timing || time > arc.spec.end_timing {
            return None;
        }
        let id = self.allocate_event_id();
        let events = match location.group {
            Some(group) => {
                let index = self.group_index(group).unwrap();
                &mut self.timing_groups[index].events
            }
            None => &mut self.events,
        };
        let EventKind::Arc(arc) = &mut events[location.index].kind else {
            unreachable!()
        };
        arc.taps.push(ArcTap { id, timing: time });
        Some(id)
    }
}

impl Event {
    pub fn arc_tap_snapshot(&self, tap: &ArcTap) -> Option<Self> {
        let EventKind::Arc(note) = &self.kind else {
            return None;
        };
        Some(Self {
            id: self.id,
            kind: EventKind::Arc(super::ArcNote {
                spec: note.spec.clone(),
                taps: vec![tap.clone()],
            }),
        })
    }

    pub fn retain_arc_taps(&mut self, mut retain: impl FnMut(EventId) -> bool) {
        if let EventKind::Arc(note) = &mut self.kind {
            note.taps.retain(|tap| retain(tap.id));
        }
    }

    pub fn remove_arc_tap(&mut self, id: EventId) {
        self.retain_arc_taps(|tap| tap != id);
    }

    pub fn retime_arc_tap(&mut self, id: EventId, time: ChartTimeMs) -> bool {
        let EventKind::Arc(note) = &mut self.kind else {
            return false;
        };
        if !(note.spec.timing..=note.spec.end_timing).contains(&time) {
            return false;
        }
        let Some(tap) = note.taps.iter_mut().find(|tap| tap.id == id) else {
            return false;
        };
        tap.timing = time;
        true
    }
}

impl super::ArcNote {
    pub fn update_tap_times<Error>(
        &mut self,
        mut timing: impl FnMut(&ArcTap) -> Result<ChartTimeMs, Error>,
    ) -> Result<(), Error> {
        let times = self
            .taps
            .iter()
            .map(&mut timing)
            .collect::<Result<Vec<_>, _>>()?;
        for (tap, time) in self.taps.iter_mut().zip(times) {
            tap.timing = time;
        }
        Ok(())
    }
}
