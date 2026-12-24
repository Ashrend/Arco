use arco_chart::{
    Camera, EventId, EventKind, SceneAction, SceneControl, SceneParameter, Timing,
    TimingGroupAttributes, TimingGroupId,
};

use super::{EditError, Editor, Transaction, batch::valid_time};

impl Editor {
    pub fn set_active_group(&mut self, group: Option<TimingGroupId>) -> Result<(), EditError> {
        self.require_idle()?;
        self.chart()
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
        self.query()
            .timings_in_group(group)
            .ok_or(EditError::UnknownTimingGroup)
    }

    pub fn add_timing(
        &mut self,
        group: Option<TimingGroupId>,
        timing: Timing,
    ) -> Result<EventId, EditError> {
        self.require_idle()?;
        validate_timing(&timing)?;
        let mut tx = Transaction::new("添加 Timing");
        tx.create_event(group, EventKind::Timing(timing));
        let change = self.commit_user_tx(tx)?;
        Ok(change.created_events[0])
    }

    pub fn clone_timing(&mut self, id: EventId) -> Result<EventId, EditError> {
        let (group, timing) = {
            let note = self
                .chart()
                .locate_note(id)
                .ok_or(EditError::UnknownEvent)?;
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
        let note = self
            .chart()
            .locate_note(id)
            .ok_or(EditError::UnknownEvent)?;
        let EventKind::Timing(_) = &note.event.kind else {
            return Err(EditError::UnsupportedSelection);
        };
        let mut tx = Transaction::new("修改 Timing");
        tx.replace_event(id, EventKind::Timing(timing));
        self.commit_user_tx(tx)?;
        Ok(())
    }

    pub fn remove_timing(&mut self, id: EventId) -> Result<(), EditError> {
        self.require_idle()?;
        let note = self
            .chart()
            .locate_note(id)
            .ok_or(EditError::UnknownEvent)?;
        if !matches!(note.event.kind, EventKind::Timing(_)) {
            return Err(EditError::UnsupportedSelection);
        }
        let mut tx = Transaction::new("删除 Timing");
        tx.delete_event(id);
        self.commit_user_tx(tx)?;
        Ok(())
    }

    pub fn add_timing_group(&mut self) -> Result<TimingGroupId, EditError> {
        self.require_idle()?;
        let timings: Vec<_> = self
            .timings(self.group)?
            .into_iter()
            .map(|(_, timing)| timing.clone())
            .collect();
        let mut tx = Transaction::new("新建 Timing Group");
        tx.create_timing_group(TimingGroupAttributes::default(), timings);
        let change = self.commit_user_tx(tx)?;
        let group = change.created_groups[0];
        self.set_active_group(Some(group))?;
        Ok(group)
    }

    pub fn scene_controls(
        &self,
        group: Option<TimingGroupId>,
    ) -> Result<Vec<(EventId, &SceneControl)>, EditError> {
        self.query()
            .scene_controls_in_group(group)
            .ok_or(EditError::UnknownTimingGroup)
    }

    pub fn add_scene_control(
        &mut self,
        group: Option<TimingGroupId>,
        control: SceneControl,
    ) -> Result<EventId, EditError> {
        self.require_idle()?;
        validate_scene_control(&control)?;
        let mut tx = Transaction::new("添加 Scenecontrol");
        tx.create_event(group, EventKind::SceneControl(control));
        let change = self.commit_user_tx(tx)?;
        Ok(change.created_events[0])
    }

    pub fn clone_scene_control(&mut self, id: EventId) -> Result<EventId, EditError> {
        let (group, control) = self.locate_scene_control(id)?;
        self.add_scene_control(group, control.clone())
    }

    pub fn edit_scene_control(
        &mut self,
        id: EventId,
        control: SceneControl,
    ) -> Result<(), EditError> {
        self.require_idle()?;
        self.locate_scene_control(id)?;
        validate_scene_control(&control)?;
        let mut tx = Transaction::new("修改 Scenecontrol");
        tx.replace_event(id, EventKind::SceneControl(control));
        self.commit_user_tx(tx)?;
        Ok(())
    }

    pub fn remove_scene_control(&mut self, id: EventId) -> Result<(), EditError> {
        self.require_idle()?;
        self.locate_scene_control(id)?;
        let mut tx = Transaction::new("删除 Scenecontrol");
        tx.delete_event(id);
        self.commit_user_tx(tx)?;
        Ok(())
    }

    fn locate_scene_control(
        &self,
        id: EventId,
    ) -> Result<(Option<TimingGroupId>, &SceneControl), EditError> {
        let note = self
            .chart()
            .locate_note(id)
            .ok_or(EditError::UnknownEvent)?;
        match &note.event.kind {
            EventKind::SceneControl(control) => Ok((note.location.group, control)),
            _ => Err(EditError::UnsupportedSelection),
        }
    }

    pub fn cameras(
        &self,
        group: Option<TimingGroupId>,
    ) -> Result<Vec<(EventId, &Camera)>, EditError> {
        self.query()
            .cameras_in_group(group)
            .ok_or(EditError::UnknownTimingGroup)
    }

    pub fn add_camera(
        &mut self,
        group: Option<TimingGroupId>,
        camera: Camera,
    ) -> Result<EventId, EditError> {
        self.require_idle()?;
        validate_camera(&camera)?;
        let mut tx = Transaction::new("添加 Camera");
        tx.create_event(group, EventKind::Camera(camera));
        let change = self.commit_user_tx(tx)?;
        Ok(change.created_events[0])
    }

    pub fn clone_camera(&mut self, id: EventId) -> Result<EventId, EditError> {
        let (group, camera) = self.locate_camera(id)?;
        self.add_camera(group, camera.clone())
    }

    pub fn edit_camera(&mut self, id: EventId, camera: Camera) -> Result<(), EditError> {
        self.require_idle()?;
        self.locate_camera(id)?;
        validate_camera(&camera)?;
        let mut tx = Transaction::new("修改 Camera");
        tx.replace_event(id, EventKind::Camera(camera));
        self.commit_user_tx(tx)?;
        Ok(())
    }

    pub fn remove_camera(&mut self, id: EventId) -> Result<(), EditError> {
        self.require_idle()?;
        self.locate_camera(id)?;
        let mut tx = Transaction::new("删除 Camera");
        tx.delete_event(id);
        self.commit_user_tx(tx)?;
        Ok(())
    }

    fn locate_camera(&self, id: EventId) -> Result<(Option<TimingGroupId>, &Camera), EditError> {
        let note = self
            .chart()
            .locate_note(id)
            .ok_or(EditError::UnknownEvent)?;
        match &note.event.kind {
            EventKind::Camera(camera) => Ok((note.location.group, camera)),
            _ => Err(EditError::UnsupportedSelection),
        }
    }

    pub fn remove_timing_group(&mut self, id: TimingGroupId) -> Result<(), EditError> {
        self.require_idle()?;
        let mut tx = Transaction::new("删除 Timing Group");
        tx.delete_timing_group(id);
        self.commit_user_tx(tx)?;
        self.prune_selection();
        Ok(())
    }

    pub fn set_group_attributes(
        &mut self,
        group: TimingGroupId,
        attributes: TimingGroupAttributes,
    ) -> Result<(), EditError> {
        self.require_idle()?;
        let mut tx = Transaction::new("修改 Timing Group 属性");
        tx.update_timing_group_attributes(group, attributes);
        self.commit_user_tx(tx)?;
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

fn validate_scene_control(control: &SceneControl) -> Result<(), EditError> {
    valid_time(i128::from(control.timing.0))?;
    let valid = match &control.action {
        SceneAction::TrackDisplay { duration, .. }
        | SceneAction::EnwidenCamera { duration, .. }
        | SceneAction::EnwidenLanes { duration, .. } => duration.is_finite(),
        SceneAction::TrackTransition { duration, .. }
        | SceneAction::Redline { duration, .. }
        | SceneAction::ArcahvDistort { duration, .. }
        | SceneAction::ArcahvDebris { duration, .. } => duration.is_finite() && *duration >= 0.0,
        SceneAction::Unknown { parameters, .. } => parameters.iter().all(
            |parameter| !matches!(parameter, SceneParameter::Decimal(value) if !value.is_finite()),
        ),
        SceneAction::TrackHide | SceneAction::TrackShow | SceneAction::HideGroup { .. } => true,
    };
    valid.then_some(()).ok_or(EditError::InvalidValue)
}

fn validate_camera(camera: &Camera) -> Result<(), EditError> {
    if matches!(camera.easing, arco_chart::CameraEase::Plugin(_))
        && (camera.duration <= 0.
            || camera
                .translation
                .iter()
                .chain(&camera.rotation)
                .any(|v| v.abs() > 10000.))
    {
        return Err(EditError::UnsupportedSelection);
    }
    valid_time(i128::from(camera.timing.0))?;
    if camera.translation.iter().any(|value| !value.is_finite())
        || camera.rotation.iter().any(|value| !value.is_finite())
        || !camera.duration.is_finite()
        || camera.duration < 0.0
        || camera.duration > f64::from(f32::MAX)
    {
        return Err(EditError::InvalidValue);
    }
    Ok(())
}
