use std::collections::HashMap;

use crate::{
    ArcTap, Chart, ChartTimeMs, Event, EventId, EventKind, TimingGroup, TimingGroupAttributes,
    TimingGroupId,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct EventLocation {
    pub group: Option<TimingGroupId>,
    pub index: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum EntityLocator {
    Event(EventLocation),
    ArcTap {
        location: EventLocation,
        parent: EventId,
        tap_index: usize,
    },
}

impl EntityLocator {
    pub const fn location(self) -> EventLocation {
        match self {
            Self::Event(location) | Self::ArcTap { location, .. } => location,
        }
    }

    pub const fn group(self) -> Option<TimingGroupId> {
        self.location().group
    }

    pub const fn parent_arc(self) -> Option<EventId> {
        match self {
            Self::Event(_) => None,
            Self::ArcTap { parent, .. } => Some(parent),
        }
    }
}

pub struct LocatedNote<'a> {
    pub location: EventLocation,
    pub event: &'a Event,
    pub child: Option<&'a ArcTap>,
}

pub(crate) fn index_event_into(
    index: &mut HashMap<EventId, EntityLocator>,
    location: EventLocation,
    event: &Event,
) {
    index.insert(event.id, EntityLocator::Event(location));
    if let EventKind::Arc(arc) = &event.kind {
        for (tap_index, tap) in arc.taps().iter().enumerate() {
            index.insert(
                tap.id,
                EntityLocator::ArcTap {
                    location,
                    parent: event.id,
                    tap_index,
                },
            );
        }
    }
}

fn unindex_event_from(index: &mut HashMap<EventId, EntityLocator>, event: &Event) {
    index.remove(&event.id);
    if let EventKind::Arc(arc) = &event.kind {
        for tap in arc.taps() {
            index.remove(&tap.id);
        }
    }
}

fn reindex_slice(
    index: &mut HashMap<EventId, EntityLocator>,
    group: Option<TimingGroupId>,
    events: &[Event],
    start: usize,
) {
    for (offset, event) in events[start..].iter().enumerate() {
        let location = EventLocation {
            group,
            index: start + offset,
        };
        index_event_into(index, location, event);
    }
}

impl Chart {
    pub fn locator(&self, id: EventId) -> Option<EntityLocator> {
        self.index.get(&id).copied()
    }

    pub fn contains_id(&self, id: EventId) -> bool {
        self.index.contains_key(&id)
    }

    pub fn restore_timing_group(&mut self, index: usize, mut group: TimingGroup) -> bool {
        for event in &mut group.events {
            self.bindings.0.bind(&mut event.kind);
        }
        if group.id.0 > self.last_group_id || self.group_index(group.id) != Err(index) {
            return false;
        }
        if group.events.iter().any(|event| {
            event.id.0 > self.last_event_id
                || self.contains_id(event.id)
                || match &event.kind {
                    EventKind::Arc(arc) => arc
                        .taps()
                        .iter()
                        .any(|tap| tap.id.0 > self.last_event_id || self.contains_id(tap.id)),
                    _ => false,
                }
        }) {
            return false;
        }
        let group_id = group.id;
        self.timing_groups.insert(index, group);
        reindex_slice(
            &mut self.index,
            Some(group_id),
            &self.timing_groups[index].events,
            0,
        );
        true
    }

    pub fn remove_timing_group(&mut self, id: TimingGroupId) -> Option<TimingGroup> {
        let index = self.group_index(id).ok()?;
        let removed = self.timing_groups.remove(index);
        for event in &removed.events {
            unindex_event_from(&mut self.index, event);
        }
        Some(removed)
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
        match *self.index.get(&id)? {
            EntityLocator::Event(location) => {
                let event = self.events_in(location.group)?.get(location.index)?;
                Some(LocatedNote {
                    location,
                    event,
                    child: None,
                })
            }
            EntityLocator::ArcTap {
                location,
                tap_index,
                ..
            } => {
                let event = self.events_in(location.group)?.get(location.index)?;
                let EventKind::Arc(arc) = &event.kind else {
                    return None;
                };
                let tap = arc.taps().get(tap_index)?;
                Some(LocatedNote {
                    location,
                    event,
                    child: Some(tap),
                })
            }
        }
    }

    /// Changes a slot using event snapshots from this chart's edit history.
    /// A missing expected ID inserts at the slot without replacing its current occupant.
    pub fn apply_event_snapshot(
        &mut self,
        location: EventLocation,
        expected: Option<EventId>,
        mut replacement: Option<Event>,
    ) -> bool {
        if let Some(event) = &mut replacement {
            self.bindings.0.bind(&mut event.kind);
            if expected.is_some_and(|id| id != event.id) {
                return false;
            }
            let owns_id = |id: EventId| id.0 <= self.last_event_id;
            if !owns_id(event.id) || (expected.is_none() && self.contains_id(event.id)) {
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
        let group_pos = match location.group {
            Some(group) => match self.group_index(group) {
                Ok(index) => Some(index),
                Err(_) => return false,
            },
            None => None,
        };
        let events = match group_pos {
            Some(index) => &mut self.timing_groups[index].events,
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
                let previous = std::mem::replace(&mut events[location.index], event);
                unindex_event_from(&mut self.index, &previous);
                index_event_into(&mut self.index, location, &events[location.index]);
            } else {
                let removed = events.remove(location.index);
                unindex_event_from(&mut self.index, &removed);
                reindex_slice(&mut self.index, location.group, events, location.index);
            }
        } else if let Some(event) = replacement {
            if location.index > events.len() {
                return false;
            }
            events.insert(location.index, event);
            reindex_slice(&mut self.index, location.group, events, location.index);
        }
        true
    }

    pub fn remove_event_by_id(&mut self, id: EventId) -> Option<(EventLocation, Event)> {
        let EntityLocator::Event(location) = self.locator(id)? else {
            return None;
        };
        let group_pos = match location.group {
            Some(group) => Some(self.group_index(group).ok()?),
            None => None,
        };
        let events = match group_pos {
            Some(index) => &mut self.timing_groups[index].events,
            None => &mut self.events,
        };
        let removed = events.remove(location.index);
        unindex_event_from(&mut self.index, &removed);
        reindex_slice(&mut self.index, location.group, events, location.index);
        Some((location, removed))
    }

    pub fn replace_event(&mut self, replacement: Event) -> Option<Event> {
        let EntityLocator::Event(location) = self.locator(replacement.id)? else {
            return None;
        };
        let previous = self.events_in(location.group)?.get(location.index)?.clone();
        if self.apply_event_snapshot(location, Some(replacement.id), Some(replacement)) {
            Some(previous)
        } else {
            None
        }
    }

    pub fn restore_event(&mut self, location: EventLocation, event: Event) -> bool {
        self.apply_event_snapshot(location, None, Some(event))
    }

    pub fn move_event_to_group(
        &mut self,
        id: EventId,
        target_group: Option<TimingGroupId>,
    ) -> Option<(EventLocation, EventLocation)> {
        let EntityLocator::Event(from) = self.locator(id)? else {
            return None;
        };
        if let Some(group) = target_group {
            self.group_index(group).ok()?;
        }
        if from.group == target_group {
            return Some((from, from));
        }
        let (_, event) = self.remove_event_by_id(id)?;
        let target_index = self.events_in(target_group)?.len();
        let to = EventLocation {
            group: target_group,
            index: target_index,
        };
        let restored = self.apply_event_snapshot(to, None, Some(event));
        debug_assert!(restored);
        Some((from, to))
    }

    pub fn add_arc_tap(&mut self, parent: EventId, time: ChartTimeMs) -> Option<EventId> {
        let EntityLocator::Event(location) = self.locator(parent)? else {
            return None;
        };
        let group_pos = match location.group {
            Some(group) => Some(self.group_index(group).ok()?),
            None => None,
        };
        {
            let events = match group_pos {
                Some(index) => &self.timing_groups[index].events,
                None => &self.events,
            };
            let EventKind::Arc(arc) = &events.get(location.index)?.kind else {
                return None;
            };
            if time < arc.spec.timing || time > arc.spec.end_timing {
                return None;
            }
        }
        let id = self.allocate_event_id();
        let events = match group_pos {
            Some(index) => &mut self.timing_groups[index].events,
            None => &mut self.events,
        };
        let EventKind::Arc(arc) = &mut events[location.index].kind else {
            unreachable!()
        };
        let tap_index = arc.taps.len();
        arc.taps.push(ArcTap { id, timing: time });
        self.index.insert(
            id,
            EntityLocator::ArcTap {
                location,
                parent,
                tap_index,
            },
        );
        Some(id)
    }

    pub fn remove_arc_tap_by_id(&mut self, tap_id: EventId) -> Option<(EventId, usize, ArcTap)> {
        let EntityLocator::ArcTap {
            location,
            parent,
            tap_index,
        } = self.locator(tap_id)?
        else {
            return None;
        };
        let group_pos = match location.group {
            Some(group) => Some(self.group_index(group).ok()?),
            None => None,
        };
        let events = match group_pos {
            Some(index) => &mut self.timing_groups[index].events,
            None => &mut self.events,
        };
        let EventKind::Arc(arc) = &mut events[location.index].kind else {
            return None;
        };
        let removed = arc.taps.remove(tap_index);
        self.index.remove(&removed.id);
        for (idx, tap) in arc.taps.iter().enumerate().skip(tap_index) {
            self.index.insert(
                tap.id,
                EntityLocator::ArcTap {
                    location,
                    parent,
                    tap_index: idx,
                },
            );
        }
        Some((parent, tap_index, removed))
    }

    pub fn retime_arc_tap_by_id(
        &mut self,
        tap_id: EventId,
        time: ChartTimeMs,
    ) -> Option<ChartTimeMs> {
        let EntityLocator::ArcTap {
            location,
            tap_index,
            ..
        } = self.locator(tap_id)?
        else {
            return None;
        };
        let group_pos = match location.group {
            Some(group) => Some(self.group_index(group).ok()?),
            None => None,
        };
        let events = match group_pos {
            Some(index) => &mut self.timing_groups[index].events,
            None => &mut self.events,
        };
        let EventKind::Arc(arc) = &mut events[location.index].kind else {
            return None;
        };
        if !(arc.spec.timing..=arc.spec.end_timing).contains(&time) {
            return None;
        }
        let tap = arc.taps.get_mut(tap_index)?;
        let previous = tap.timing;
        tap.timing = time;
        Some(previous)
    }

    pub fn restore_arc_tap(&mut self, parent: EventId, index: usize, tap: ArcTap) -> bool {
        if tap.id.0 > self.last_event_id || self.contains_id(tap.id) {
            return false;
        }
        let Some(EntityLocator::Event(location)) = self.locator(parent) else {
            return false;
        };
        let group_pos = match location.group {
            Some(group) => match self.group_index(group) {
                Ok(idx) => Some(idx),
                Err(_) => return false,
            },
            None => None,
        };
        let events = match group_pos {
            Some(idx) => &mut self.timing_groups[idx].events,
            None => &mut self.events,
        };
        let EventKind::Arc(arc) = &mut events[location.index].kind else {
            return false;
        };
        if index > arc.taps.len() || !(arc.spec.timing..=arc.spec.end_timing).contains(&tap.timing)
        {
            return false;
        }
        arc.taps.insert(index, tap);
        for (idx, item) in arc.taps.iter().enumerate().skip(index) {
            self.index.insert(
                item.id,
                EntityLocator::ArcTap {
                    location,
                    parent,
                    tap_index: idx,
                },
            );
        }
        true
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
