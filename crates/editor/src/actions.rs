use super::{EditError, Editor, TransferMode};
use arco_playback::Timeline;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NoteAction {
    Copy,
    Cut,
    Delete,
    Mirror,
    SnapTiming,
    SelectParent,
    SeparateArcTaps,
    Cancel,
}

impl Editor {
    pub fn note_actions(&self, grid_enabled: bool) -> Vec<NoteAction> {
        use NoteAction::*;
        if self.has_operation() {
            return vec![Cancel];
        }
        if self.selection.is_empty() {
            return Vec::new();
        }
        let mut actions = vec![Copy, Cut, Delete, Mirror];
        if grid_enabled {
            actions.push(SnapTiming);
        }
        if let [id] = self.selection.as_slice()
            && self
                .chart()
                .locate_note(*id)
                .is_some_and(|note| note.child.is_some())
        {
            actions.push(SelectParent);
        }
        if self.can_separate_arc_taps() {
            actions.push(SeparateArcTaps);
        }
        actions
    }

    pub fn apply_note_action(
        &mut self,
        action: NoteAction,
        timeline: &Timeline,
        grid_density: f32,
    ) -> Result<(), EditError> {
        use NoteAction::*;
        if action == Mirror && self.toggle_transfer_mirror()? {
            return Ok(());
        }
        if action != Cancel {
            self.require_idle()?;
        }
        match action {
            Copy => self.begin_transfer(TransferMode::Copy),
            Cut => self.begin_transfer(TransferMode::Cut),
            Delete => {
                self.delete_selection();
                Ok(())
            }
            Mirror => self.mirror_selection(),
            SnapTiming => self.snap_selection(timeline, grid_density),
            SelectParent => self.select_parent_arc(),
            SeparateArcTaps => self.separate_arc_taps(),
            Cancel => {
                self.cancel();
                Ok(())
            }
        }
    }
}
