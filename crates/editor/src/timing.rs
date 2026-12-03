use arcade_chart::{EventId, EventKind, Timing, TimingGroupAttributes, TimingGroupId};

use super::{
    EditError, Editor,
    batch::valid_time,
    history::{Edit, GroupEdit},
};

impl Editor {
    pub fn set_active_group(&mut self, group: Option<TimingGroupId>) -> Result<(), EditError> {
        self.require_idle()?;
        self.chart
            .events_in(group)
            .ok_or(EditError::UnknownTimingGroup)?;
        self.group = group;
        self.ghost = None;
        self.range_anchor = None;
        Ok(())
    }

    /// Rows in the same chronological order as the timing editor.
    pub fn timings(
        &self,
        group: Option<TimingGroupId>,
    ) -> Result<Vec<(EventId, &Timing)>, EditError> {
        let events = self
            .chart
            .events_in(group)
            .ok_or(EditError::UnknownTimingGroup)?;
        let mut timings: Vec<_> = events
            .iter()
            .filter_map(|event| match &event.kind {
                EventKind::Timing(timing) => Some((event.id, timing)),
                _ => None,
            })
            .collect();
        timings.sort_by_key(|(_, timing)| timing.timing);
        Ok(timings)
    }

    pub fn add_timing(
        &mut self,
        group: Option<TimingGroupId>,
        timing: Timing,
    ) -> Result<EventId, EditError> {
        self.require_idle()?;
        self.chart
            .events_in(group)
            .ok_or(EditError::UnknownTimingGroup)?;
        validate_timing(&timing)?;
        let id = self.push_event(group, EventKind::Timing(timing));
        self.record_addition(id);
        self.ghost = None;
        Ok(id)
    }

    pub fn clone_timing(&mut self, id: EventId) -> Result<EventId, EditError> {
        let (group, timing) = {
            let note = self.chart.locate_note(id).ok_or(EditError::UnknownEvent)?;
            let EventKind::Timing(timing) = &note.event.kind else {
                return Err(EditError::UnsupportedSelection);
            };
            (note.location.group, timing.clone())
        };
        self.add_timing(group, timing)
    }

    pub fn edit_timing(&mut self, id: EventId, timing: Timing) -> Result<(), EditError> {
        self.require_idle()?;
        validate_timing(&timing)?;
        let note = self.chart.locate_note(id).ok_or(EditError::UnknownEvent)?;
        let EventKind::Timing(before) = &note.event.kind else {
            return Err(EditError::UnsupportedSelection);
        };
        if *before != timing {
            let mut after = note.event.clone();
            after.kind = EventKind::Timing(timing);
            self.apply_edits(vec![Edit::replace(note.location, note.event, after)]);
        }
        Ok(())
    }

    pub fn remove_timing(&mut self, id: EventId) -> Result<(), EditError> {
        self.require_idle()?;
        let note = self.chart.locate_note(id).ok_or(EditError::UnknownEvent)?;
        if !matches!(note.event.kind, EventKind::Timing(_)) {
            return Err(EditError::UnsupportedSelection);
        }
        if self.timings(note.location.group)?.len() <= 1 {
            return Err(EditError::LastTiming);
        }
        self.apply_edits(vec![Edit {
            location: note.location,
            before: Some(note.event.clone()),
            after: None,
        }]);
        Ok(())
    }

    pub fn add_timing_group(&mut self) -> Result<TimingGroupId, EditError> {
        self.require_idle()?;
        let timings: Vec<_> = self
            .timings(self.group)?
            .into_iter()
            .map(|(_, timing)| timing.clone())
            .collect();
        let index = self.chart.timing_groups().len();
        let group = self
            .chart
            .push_timing_group(TimingGroupAttributes::default());
        for timing in timings {
            self.push_event(Some(group), EventKind::Timing(timing));
        }
        self.record_group_presence(index, group, true)?;
        self.set_active_group(Some(group))?;
        Ok(group)
    }

    pub fn remove_timing_group(&mut self, id: TimingGroupId) -> Result<(), EditError> {
        self.require_idle()?;
        let number = self
            .chart
            .timing_group_number(id)
            .ok_or(EditError::UnknownTimingGroup)?;
        self.record_group_presence(number - 1, id, false)?;
        self.prune_selection();
        Ok(())
    }

    pub fn set_group_attributes(
        &mut self,
        group: TimingGroupId,
        attributes: TimingGroupAttributes,
    ) -> Result<(), EditError> {
        self.require_idle()?;
        let before = self
            .chart
            .timing_group(group)
            .ok_or(EditError::UnknownTimingGroup)?
            .attributes
            .clone();
        let mut text = attributes.as_str().bytes();
        if text.next().is_some_and(|first| {
            !first.is_ascii_alphabetic()
                || !text.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        }) {
            return Err(EditError::InvalidValue);
        }
        if before != attributes {
            self.chart
                .set_timing_group_attributes(group, attributes.clone());
            self.history.record_group(GroupEdit::Attributes {
                group,
                before,
                after: attributes,
            });
            self.ghost = None;
        }
        Ok(())
    }

    fn record_group_presence(
        &mut self,
        index: usize,
        id: TimingGroupId,
        added: bool,
    ) -> Result<(), EditError> {
        let group = if added {
            self.chart.timing_group(id).cloned()
        } else {
            self.chart.remove_timing_group(id)
        }
        .ok_or(EditError::UnknownTimingGroup)?;
        self.history.record_group(GroupEdit::Presence {
            index,
            group,
            added,
        });
        Ok(())
    }
}

fn validate_timing(timing: &Timing) -> Result<(), EditError> {
    valid_time(i128::from(timing.timing.0))?;
    if !timing.bpm.is_finite() || !timing.beats_per_line.is_finite() {
        return Err(EditError::InvalidValue);
    }
    Ok(())
}
