use std::collections::VecDeque;

use arcade_chart::{
    Chart, ChartTimeMs, Event, EventLocation, TimingGroup, TimingGroupAttributes, TimingGroupId,
};

pub(super) struct Edit {
    pub location: EventLocation,
    pub before: Option<Event>,
    pub after: Option<Event>,
}

impl Edit {
    pub fn replace(location: EventLocation, before: &Event, after: Event) -> Self {
        Self {
            location,
            before: Some(before.clone()),
            after: Some(after),
        }
    }

    pub fn apply(&self, chart: &mut Chart, forward: bool) {
        let (before, after) = if forward {
            (&self.before, &self.after)
        } else {
            (&self.after, &self.before)
        };
        assert!(
            chart.apply_event_snapshot(
                self.location,
                before.as_ref().map(|event| event.id),
                after.clone()
            ),
            "editor history must match the current chart"
        );
    }
}

pub(super) struct History {
    applied: VecDeque<Action>,
    undone: VecDeque<Action>,
    revision: u64,
    next_revision: u64,
    capacity: usize,
}

impl Default for History {
    fn default() -> Self {
        Self {
            applied: VecDeque::new(),
            undone: VecDeque::new(),
            revision: 0,
            next_revision: 0,
            capacity: 200,
        }
    }
}

struct Action {
    change: Change,
    before: u64,
    after: u64,
}

enum Change {
    Events(Vec<Edit>),
    Group(GroupEdit),
    Offset {
        before: ChartTimeMs,
        after: ChartTimeMs,
    },
}

pub(super) enum GroupEdit {
    Presence {
        index: usize,
        group: TimingGroup,
        added: bool,
    },
    Attributes {
        group: TimingGroupId,
        before: TimingGroupAttributes,
        after: TimingGroupAttributes,
    },
}

impl Change {
    fn apply(&self, chart: &mut Chart, forward: bool) {
        match self {
            Self::Offset { before, after } => {
                chart.audio_offset = if forward { *after } else { *before }
            }
            Self::Events(edits) if forward => {
                for edit in edits {
                    edit.apply(chart, true);
                }
            }
            Self::Events(edits) => {
                for edit in edits.iter().rev() {
                    edit.apply(chart, false);
                }
            }
            Self::Group(GroupEdit::Presence {
                index,
                group,
                added,
            }) => {
                if forward == *added {
                    assert!(chart.restore_timing_group(*index, group.clone()));
                } else {
                    assert!(chart.remove_timing_group(group.id).is_some());
                }
            }
            Self::Group(GroupEdit::Attributes {
                group,
                before,
                after,
            }) => {
                let attributes = if forward { after } else { before };
                assert!(chart.set_timing_group_attributes(*group, attributes.clone()));
            }
        }
    }
}

impl History {
    pub fn set_capacity(&mut self, capacity: usize) {
        self.capacity = capacity;
        while self.applied.len() + self.undone.len() > capacity {
            if self.undone.pop_front().is_none() {
                self.applied.pop_front();
            }
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.applied.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn record(&mut self, edits: Vec<Edit>) {
        if !edits.is_empty() {
            self.push(Change::Events(edits));
        }
    }

    pub fn record_group(&mut self, edit: GroupEdit) {
        self.push(Change::Group(edit));
    }

    pub fn record_offset(&mut self, before: ChartTimeMs, after: ChartTimeMs) {
        self.push(Change::Offset { before, after });
    }

    fn push(&mut self, change: Change) {
        self.next_revision += 1;
        self.applied.push_back(Action {
            change,
            before: self.revision,
            after: self.next_revision,
        });
        if self.applied.len() > self.capacity {
            self.applied.pop_front();
        }
        self.undone.clear();
        self.revision = self.next_revision;
    }

    pub fn undo(&mut self, chart: &mut Chart) -> bool {
        let Some(action) = self.applied.pop_back() else {
            return false;
        };
        action.change.apply(chart, false);
        self.revision = action.before;
        self.undone.push_back(action);
        true
    }

    pub fn redo(&mut self, chart: &mut Chart) -> bool {
        let Some(action) = self.undone.pop_back() else {
            return false;
        };
        action.change.apply(chart, true);
        self.revision = action.after;
        self.applied.push_back(action);
        true
    }
}
