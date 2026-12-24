use std::collections::HashSet;

use arco_chart::{
    ArcCurve, ArcLineType, ArcNote, ChartTimeMs, EventId, EventKind, GroundLane, LocatedNote,
    TimingGroupId,
};

use super::{EditError, Editor, Transaction, batch::valid_time, draft};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum PropertyField {
    Timing,
    EndTiming,
    Lane,
    StartPosition,
    EndPosition,
    Curve,
    Smoothness,
    Color,
    Void,
    Group,
}

impl PropertyField {
    pub const ALL: [Self; 10] = [
        Self::Timing,
        Self::EndTiming,
        Self::Lane,
        Self::StartPosition,
        Self::EndPosition,
        Self::Curve,
        Self::Smoothness,
        Self::Color,
        Self::Void,
        Self::Group,
    ];

    fn read(self, note: LocatedNote<'_>) -> Option<Property> {
        if let Some(child) = note.child {
            return (self == Self::Timing).then_some(Property::Timing(child.timing));
        }
        match (self, &note.event.kind) {
            (Self::Timing, kind) => Some(Property::Timing(kind.timing())),
            (Self::EndTiming, EventKind::Hold(note)) => Some(Property::EndTiming(note.end_timing)),
            (Self::EndTiming, EventKind::Arc(note)) => {
                Some(Property::EndTiming(note.spec.end_timing))
            }
            (Self::Lane, EventKind::Tap(note)) => Some(Property::Lane(note.lane)),
            (Self::Lane, EventKind::Hold(note)) => Some(Property::Lane(note.lane)),
            (Self::StartPosition, EventKind::Arc(note)) => {
                Some(Property::StartPosition(note.spec.start_position))
            }
            (Self::EndPosition, EventKind::Arc(note)) => {
                Some(Property::EndPosition(note.spec.end_position))
            }
            (Self::Curve, EventKind::Arc(note)) => Some(
                note.spec
                    .plugin_curve
                    .as_ref()
                    .map_or(Property::Curve(note.spec.curve), |c| {
                        Property::PluginCurve(c.key)
                    }),
            ),
            (Self::Smoothness, EventKind::Arc(note)) => {
                Some(Property::Smoothness(note.spec.smoothness))
            }
            (Self::Color, EventKind::Arc(note)) => Some(
                note.spec
                    .plugin_color
                    .as_deref()
                    .copied()
                    .map_or(Property::Color(note.spec.color), Property::PluginColor),
            ),
            (Self::Void, EventKind::Arc(note)) => {
                Some(Property::Void(note.spec.line_type != ArcLineType::Normal))
            }
            (Self::Group, _) => Some(Property::Group(note.location.group)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Property {
    Timing(ChartTimeMs),
    EndTiming(ChartTimeMs),
    Lane(GroundLane),
    StartPosition([f32; 2]),
    EndPosition([f32; 2]),
    Curve(ArcCurve),
    PluginCurve(arco_chart::PluginKey),
    Smoothness(Option<f32>),
    Color(i32),
    PluginColor(arco_chart::PluginKey),
    Void(bool),
    Group(Option<TimingGroupId>),
}

impl Property {
    pub fn field(self) -> PropertyField {
        match self {
            Self::Timing(_) => PropertyField::Timing,
            Self::EndTiming(_) => PropertyField::EndTiming,
            Self::Lane(_) => PropertyField::Lane,
            Self::StartPosition(_) => PropertyField::StartPosition,
            Self::EndPosition(_) => PropertyField::EndPosition,
            Self::Curve(_) | Self::PluginCurve(_) => PropertyField::Curve,
            Self::Smoothness(_) => PropertyField::Smoothness,
            Self::Color(_) | Self::PluginColor(_) => PropertyField::Color,
            Self::Void(_) => PropertyField::Void,
            Self::Group(_) => PropertyField::Group,
        }
    }

    fn validate(self) -> Result<(), EditError> {
        match self {
            Self::Timing(time) | Self::EndTiming(time) => {
                if time.0 < 0 {
                    return Err(EditError::InvalidTime);
                }
                valid_time(i128::from(time.0))?;
            }
            Self::Lane(lane) if !lane.is_valid() => return Err(EditError::InvalidValue),
            Self::Smoothness(Some(value)) if !value.is_finite() || value <= 0.0 => {
                return Err(EditError::InvalidValue);
            }
            Self::StartPosition(point) | Self::EndPosition(point)
                if point.into_iter().any(|coord| !coord.is_finite()) =>
            {
                return Err(EditError::InvalidValue);
            }
            _ => {}
        }
        Ok(())
    }

    fn same_display_value(self, other: Self) -> bool {
        match (self, other) {
            (Self::StartPosition(a), Self::StartPosition(b))
            | (Self::EndPosition(a), Self::EndPosition(b)) => a
                .into_iter()
                .zip(b)
                .all(|(a, b)| format!("{a:.2}") == format!("{b:.2}")),
            _ => self == other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PropertyState {
    Unavailable,
    Mixed,
    Uniform(Property),
}

impl Editor {
    pub fn property(&self, field: PropertyField) -> PropertyState {
        let mut first = None;
        let mut mixed = false;
        for id in &self.selection {
            let Some(value) = self
                .chart()
                .locate_note(*id)
                .and_then(|note| field.read(note))
            else {
                return PropertyState::Unavailable;
            };
            let previous = *first.get_or_insert(value);
            mixed |= !previous.same_display_value(value);
        }
        match (first, mixed) {
            (None, _) => PropertyState::Unavailable,
            (_, true) => PropertyState::Mixed,
            (Some(value), false) => PropertyState::Uniform(value),
        }
    }

    pub fn property_editable(&self, field: PropertyField) -> bool {
        !self.has_operation()
            && self.property(field) != PropertyState::Unavailable
            && (field != PropertyField::Void || !self.selection.iter().any(|id| {
                self.chart().locate_note(*id).is_some_and(|note| {
                    matches!(&note.event.kind, EventKind::Arc(arc) if arc.spec.line_type == ArcLineType::Designant)
                })
            }))
    }

    pub fn set_property(&mut self, property: Property) -> Result<(), EditError> {
        self.require_idle()?;
        if self.selection.is_empty() {
            return Err(EditError::EmptySelection);
        }
        if !self.property_editable(property.field()) {
            return Err(EditError::UnsupportedSelection);
        }
        property.validate()?;
        if let Property::Group(group) = property {
            return self.move_selected_to_group(group);
        }

        let selected: HashSet<_> = self.selection.iter().copied().collect();
        let mut tx = Transaction::new("修改音符属性");
        for (_, before) in self.chart().entries() {
            let parent_selected = selected.contains(&before.id);
            let child_selected = matches!(&before.kind, EventKind::Arc(arc)
                if arc.taps().iter().any(|tap| selected.contains(&tap.id)));
            if !parent_selected && !child_selected {
                continue;
            }
            let mut after = before.clone();
            if parent_selected {
                apply(property, &mut after.kind, &selected)?;
            }
            if child_selected && let Property::Timing(time) = property {
                let EventKind::Arc(arc) = &mut after.kind else {
                    unreachable!()
                };
                if !(arc.spec.timing..=arc.spec.end_timing).contains(&time) {
                    return Err(EditError::ArcTapOutOfRange);
                }
                arc.update_tap_times::<EditError>(|tap| {
                    Ok(if selected.contains(&tap.id) {
                        time
                    } else {
                        tap.timing
                    })
                })?;
            }
            if *before != after {
                tx.replace_event(before.id, after.kind);
            }
        }
        self.commit_user_tx(tx)?;
        Ok(())
    }

    pub fn select_parent_arc(&mut self) -> Result<(), EditError> {
        self.require_idle()?;
        let [id] = self.selection.as_slice() else {
            return Err(EditError::UnsupportedSelection);
        };
        let parent = self
            .chart()
            .locate_note(*id)
            .filter(|note| note.child.is_some())
            .ok_or(EditError::UnsupportedSelection)?
            .event
            .id;
        self.selection[0] = parent;
        self.ghost = None;
        Ok(())
    }

    pub fn can_separate_arc_taps(&self) -> bool {
        let mut found = false;
        for id in &self.selection {
            let Some(note) = self
                .chart()
                .locate_note(*id)
                .filter(|note| note.child.is_none())
            else {
                return false;
            };
            let EventKind::Arc(arc) = &note.event.kind else {
                return false;
            };
            if arc.spec.line_type == ArcLineType::Normal {
                return false;
            }
            found |= separable(arc);
        }
        found && !self.has_operation()
    }

    pub fn separate_arc_taps(&mut self) -> Result<(), EditError> {
        self.require_idle()?;
        if !self.can_separate_arc_taps() {
            return Err(EditError::UnsupportedSelection);
        }

        let mut tx = Transaction::new("拆分 ArcTap");
        let mut carriers = Vec::new();
        for id in &self.selection {
            let note = self.chart().locate_note(*id).unwrap();
            let EventKind::Arc(arc) = &note.event.kind else {
                unreachable!()
            };
            if !separable(arc) {
                continue;
            }
            for tap in arc.taps() {
                let end = valid_time(i128::from(tap.timing.0) + 1)?;
                let position = arc
                    .spec
                    .coordinates_at(arc.spec.fraction_at(tap.timing))
                    .map(|coordinate| (coordinate * 100.0).round_ties_even() / 100.0);
                let mut spec = draft::standalone(tap.timing, position, arc.spec.color);
                spec.end_timing = end;
                spec.line_type = arc.spec.line_type;
                carriers.push((note.location.group, spec));
            }
            let mut after = note.event.clone();
            after.retain_arc_taps(|_| false);
            tx.replace_event(note.event.id, after.kind);
        }
        for (group, spec) in carriers {
            let time = spec.timing;
            tx.create_arc(group, spec, vec![time]);
        }
        self.commit_user_tx(tx)?;
        Ok(())
    }

    fn move_selected_to_group(&mut self, group: Option<TimingGroupId>) -> Result<(), EditError> {
        self.chart()
            .events_in(group)
            .ok_or(EditError::UnknownTimingGroup)?;
        let mut tx = Transaction::new("移动音符到 Timing Group");
        for &id in &self.selection {
            if self
                .chart()
                .locate_note(id)
                .is_some_and(|note| note.location.group != group)
            {
                tx.move_event_group(id, group);
            }
        }
        self.commit_user_tx(tx)?;
        Ok(())
    }
}

fn separable(note: &ArcNote) -> bool {
    note.spec.timing.0.saturating_add(1) < note.spec.end_timing.0 && !note.taps().is_empty()
}

fn apply(
    property: Property,
    kind: &mut EventKind,
    selected: &HashSet<EventId>,
) -> Result<(), EditError> {
    use Property::{
        Color, Curve, EndPosition, EndTiming, Lane, Smoothness, StartPosition, Timing, Void,
    };
    match (property, kind) {
        (Timing(time), EventKind::Tap(note)) => note.timing = time,
        (Timing(time), EventKind::Hold(note)) if time < note.end_timing => note.timing = time,
        (EndTiming(time), EventKind::Hold(note)) if time > note.timing => note.end_timing = time,
        (Timing(time), EventKind::Arc(note)) => {
            if time > note.spec.end_timing
                || (time == note.spec.end_timing && !note.taps().is_empty())
            {
                return Err(EditError::InvalidTime);
            }
            if note
                .taps()
                .iter()
                .any(|tap| tap.timing < time && !selected.contains(&tap.id))
            {
                return Err(EditError::ArcTapOutOfRange);
            }
            note.spec.timing = time;
        }
        (EndTiming(time), EventKind::Arc(note)) => {
            if time < note.spec.timing || (time == note.spec.timing && !note.taps().is_empty()) {
                return Err(EditError::InvalidTime);
            }
            if note.taps().iter().any(|tap| tap.timing > time) {
                return Err(EditError::ArcTapOutOfRange);
            }
            note.spec.end_timing = time;
        }
        (Lane(lane), EventKind::Tap(note)) => note.lane = lane,
        (Lane(lane), EventKind::Hold(note)) => note.lane = lane,
        (StartPosition(position), EventKind::Arc(note)) => note.spec.start_position = position,
        (EndPosition(position), EventKind::Arc(note)) => note.spec.end_position = position,
        (Curve(curve), EventKind::Arc(note)) => {
            note.spec.plugin_curve = None;
            note.spec.curve = curve;
        }
        (Property::PluginCurve(key), EventKind::Arc(note)) => {
            note.spec.plugin_curve = Some(Box::new(arco_chart::PluginCurve::new(key)))
        }
        (Smoothness(value), EventKind::Arc(note)) => note.spec.smoothness = value,
        (Color(color), EventKind::Arc(note)) => {
            note.spec.color = color;
            note.spec.plugin_color = None;
        }
        (Property::PluginColor(key), EventKind::Arc(note)) => {
            note.spec.plugin_color = Some(Box::new(key))
        }
        (Void(value), EventKind::Arc(note)) => {
            if !value && !note.taps().is_empty() {
                return Err(EditError::InvalidValue);
            }
            note.spec.line_type = if value {
                ArcLineType::Void
            } else {
                ArcLineType::Normal
            };
        }
        _ => return Err(EditError::InvalidTime),
    }
    Ok(())
}
