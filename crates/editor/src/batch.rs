use std::collections::HashSet;

use arco_chart::{
    ArcLineType, ArcNote, Chart, ChartTimeMs, Event, EventId, EventKind, TimingGroupId,
};
use arco_playback::Timeline;

use super::{DraftNote, DraftPreview, Editor, Transaction, select_id};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransferMode {
    Copy,
    Cut,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EditError {
    OperationInProgress,
    EmptySelection,
    UnsupportedSelection,
    InvalidValue,
    InvalidTime,
    ArcTapOutOfRange,
    UnknownTimingGroup,
    UnknownEvent,
    LastTiming,
}

impl std::fmt::Display for EditError {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output.write_str(match self {
            Self::OperationInProgress => "有正在进行的操作",
            Self::EmptySelection => "请先选择音符",
            Self::UnsupportedSelection => "选中的事件不支持此操作",
            Self::InvalidValue => "参数数值无效",
            Self::InvalidTime => "时刻或时长超出允许范围",
            Self::ArcTapOutOfRange => "ArcTap 超出了所在 Arc 的时间范围",
            Self::UnknownTimingGroup => "Timing Group 不存在",
            Self::UnknownEvent => "事件不存在",
            Self::LastTiming => "每条轨道须保留至少一个 Timing",
        })
    }
}

impl std::error::Error for EditError {}

struct TransferItem {
    group: Option<TimingGroupId>,
    original: Event,
    child: Option<EventId>,
}

pub(super) struct Transfer {
    items: Vec<TransferItem>,
    mode: TransferMode,
    hidden: HashSet<EventId>,
    ghosts: Vec<DraftNote>,
    anchor: ChartTimeMs,
    last_time: Option<ChartTimeMs>,
    mirrored: bool,
    error: Option<EditError>,
}

impl Transfer {
    fn new(chart: &Chart, selection: &[EventId], mode: TransferMode) -> Option<Self> {
        let selected: HashSet<_> = selection.iter().copied().collect();
        let mut whole = HashSet::new();
        let items: Vec<_> = selection
            .iter()
            .filter_map(|&id| {
                let note = chart.locate_note(id)?;
                let event = note.event;
                if whole.contains(&event.id)
                    || (note.child.is_some() && selected.contains(&event.id))
                {
                    return None;
                }
                let child = note.child.filter(|_| {
                    !matches!(&event.kind, EventKind::Arc(arc)
                        if is_standalone_carrier(arc)
                            && arc.taps().iter().all(|tap| selected.contains(&tap.id)))
                });
                let original = if let Some(tap) = child {
                    event.arc_tap_snapshot(tap)?
                } else {
                    whole.insert(event.id);
                    event.clone()
                };
                Some(TransferItem {
                    group: note.location.group,
                    original,
                    child: child.map(|tap| tap.id),
                })
            })
            .collect();
        let anchor = items.iter().map(TransferItem::first_timing).min()?;
        let hidden = if mode == TransferMode::Cut {
            let mut hidden = selected;
            hidden.extend(whole);
            hidden
        } else {
            HashSet::new()
        };
        let mut transfer = Self {
            items,
            mode,
            hidden,
            ghosts: Vec::new(),
            anchor,
            last_time: None,
            mirrored: false,
            error: None,
        };
        transfer.update(anchor);
        Some(transfer)
    }

    pub fn preview(&self) -> DraftPreview<'_> {
        DraftPreview {
            notes: &self.ghosts,
            hidden: Some(&self.hidden),
            chart: None,
        }
    }

    pub fn status(&self) -> &'static str {
        match (self.mode, self.error, self.mirrored) {
            (_, Some(EditError::ArcTapOutOfRange), _) => "ArcTap 超出父 Arc，重新定位",
            (_, Some(_), _) => "时间超出 AFF 范围，重新定位",
            (TransferMode::Copy, None, false) => "定位复制",
            (TransferMode::Cut, None, false) => "定位剪切",
            (TransferMode::Copy, None, true) => "定位复制（镜像）",
            (TransferMode::Cut, None, true) => "定位剪切（镜像）",
        }
    }

    pub fn toggle_mirror(&mut self) {
        self.mirrored = !self.mirrored;
        if let Some(time) = self.last_time.take() {
            self.update(time);
            if self.error == Some(EditError::InvalidTime) {
                for ghost in self.ghosts.iter_mut().filter(|ghost| !ghost.only_taps) {
                    mirror_event_kind(&mut ghost.event.kind);
                }
            }
        }
    }

    pub fn update(&mut self, time: ChartTimeMs) {
        if self.last_time == Some(time) {
            return;
        }
        self.last_time = Some(time);
        let offset = i128::from(time.0) - i128::from(self.anchor.0);
        let mut error = None;
        let ghosts =
            self.items
                .iter()
                .map(|item| {
                    let mut event = item.original.clone();
                    if item.child.is_some() {
                        let EventKind::Arc(note) = &mut event.kind else {
                            unreachable!()
                        };
                        note.update_tap_times(|tap| shifted(tap.timing, offset))?;
                    } else {
                        shift_note(&mut event, offset)?;
                        if self.mirrored {
                            mirror_event_kind(&mut event.kind);
                        }
                    }
                    if let EventKind::Arc(note) = &event.kind
                        && note.taps().iter().any(|tap| {
                            !(note.spec.timing..=note.spec.end_timing).contains(&tap.timing)
                        })
                    {
                        error = Some(EditError::ArcTapOutOfRange);
                    }
                    Ok(DraftNote {
                        group: item.group,
                        event,
                        replaces: None,
                        only_taps: item.child.is_some(),
                    })
                })
                .collect::<Result<Vec<_>, _>>();
        match ghosts {
            Ok(ghosts) => {
                self.ghosts = ghosts;
                self.error = error;
            }
            Err(reason) => self.error = Some(reason),
        }
    }
}

impl TransferItem {
    fn first_timing(&self) -> ChartTimeMs {
        let timing = self.original.kind.timing();
        if let EventKind::Arc(arc) = &self.original.kind {
            if self.child.is_some() {
                return arc.taps()[0].timing;
            }
            return arc
                .taps()
                .iter()
                .map(|tap| tap.timing)
                .fold(timing, ChartTimeMs::min);
        }
        timing
    }
}

impl Editor {
    pub fn is_transferring(&self) -> bool {
        self.transfer.is_some()
    }

    pub fn toggle_transfer_mirror(&mut self) -> Result<bool, EditError> {
        let Some(transfer) = &mut self.transfer else {
            return Ok(false);
        };
        transfer.toggle_mirror();
        Ok(true)
    }

    pub fn begin_transfer(&mut self, mode: TransferMode) -> Result<(), EditError> {
        self.require_idle()?;
        self.transfer = Some(
            Transfer::new(self.chart(), &self.selection, mode).ok_or(EditError::EmptySelection)?,
        );
        self.selection.clear();
        self.range_anchor = None;
        self.ghost = None;
        Ok(())
    }

    pub fn confirm_transfer(&mut self, time: ChartTimeMs, select_pasted: bool) -> bool {
        let Some(transfer) = &mut self.transfer else {
            return false;
        };
        transfer.update(time);
        if transfer.error.is_some() {
            return false;
        }
        let transfer = self.transfer.take().unwrap();
        let label = match transfer.mode {
            TransferMode::Copy => "复制粘贴音符",
            TransferMode::Cut => "剪切粘贴音符",
        };
        let mut tx = Transaction::new(label);
        self.push_removal_ops(&transfer.hidden, &mut tx);
        for (item, ghost) in transfer.items.into_iter().zip(transfer.ghosts) {
            let Event { id, kind } = ghost.event;
            match item.child {
                Some(_) => {
                    let EventKind::Arc(note) = kind else {
                        unreachable!()
                    };
                    tx.add_arc_tap(id, note.taps()[0].timing);
                }
                None => {
                    tx.create_event(ghost.group, kind);
                }
            }
        }
        let Ok(change) = self.commit_user_tx(tx) else {
            return false;
        };
        if select_pasted {
            for id in change.created_events {
                select_id(&mut self.selection, id);
            }
        }
        true
    }

    pub fn mirror_selection(&mut self) -> Result<(), EditError> {
        self.require_idle()?;
        self.edit_selected_notes("镜像所选音符", mirror_event_kind);
        Ok(())
    }

    pub fn snap_selection(&mut self, timeline: &Timeline, density: f32) -> Result<(), EditError> {
        self.require_idle()?;
        let scroll = timeline.scroll(self.group);
        let end = timeline.end();
        let snap = |time: ChartTimeMs| scroll.edit_grid_times(time, end, density).0.unwrap_or(time);
        let next = |time: ChartTimeMs| {
            let (nearest, next) = scroll.edit_grid_times(time, end, density);
            let next = next.unwrap_or_else(|| {
                nearest.map_or(ChartTimeMs(time.0.saturating_add(50)), |_| time)
            });
            valid_time(i128::from(next.0))
        };
        let selected: HashSet<_> = self.selection.iter().copied().collect();
        let mut tx = Transaction::new("时间对齐所选音符");
        for (_, before) in self.chart().entries() {
            let parent_selected = selected.contains(&before.id);
            let child_selected = matches!(&before.kind, EventKind::Arc(arc)
                if arc.taps().iter().any(|tap| selected.contains(&tap.id)));
            if !parent_selected && !child_selected {
                continue;
            }
            let mut after = before.clone();
            match &mut after.kind {
                EventKind::Tap(note) => note.timing = snap(note.timing),
                EventKind::Hold(note) => {
                    note.timing = snap(note.timing);
                    note.end_timing = snap(note.end_timing).max(note.timing);
                    if note.end_timing == note.timing {
                        note.end_timing = next(note.timing)?;
                    }
                }
                EventKind::Arc(note) => {
                    let has_taps = !note.taps().is_empty();
                    let spec = &mut note.spec;
                    if parent_selected {
                        let carrier =
                            spec.end_timing.0.checked_sub(spec.timing.0) == Some(1) && has_taps;
                        spec.timing = snap(spec.timing);
                        spec.end_timing = if carrier {
                            shifted(spec.timing, 1)?
                        } else {
                            snap(spec.end_timing).max(spec.timing)
                        };
                        let stationary = spec
                            .start_position
                            .into_iter()
                            .zip(spec.end_position)
                            .all(|(a, b)| approximately(a, b));
                        if spec.end_timing == spec.timing && (has_taps || stationary) {
                            spec.end_timing = next(spec.timing)?;
                        }
                    }
                    let range = spec.timing..=spec.end_timing;
                    if range.is_empty() && has_taps {
                        return Err(EditError::ArcTapOutOfRange);
                    }
                    note.update_tap_times::<EditError>(|tap| {
                        if parent_selected || selected.contains(&tap.id) {
                            Ok(snap(tap.timing).clamp(*range.start(), *range.end()))
                        } else {
                            Ok(tap.timing)
                        }
                    })?;
                }
                _ => continue,
            }
            if *before != after {
                tx.replace_event(before.id, after.kind);
            }
        }
        self.commit_user_tx(tx)?;
        Ok(())
    }

    pub(super) fn require_idle(&self) -> Result<(), EditError> {
        if self.has_operation() {
            Err(EditError::OperationInProgress)
        } else {
            Ok(())
        }
    }

    pub(super) fn edit_selected_notes(
        &mut self,
        label: &str,
        mut transform: impl FnMut(&mut EventKind),
    ) {
        let selected: HashSet<_> = self.selection.iter().copied().collect();
        let mut tx = Transaction::new(label);
        for (_, before) in self.chart().entries() {
            if !selected.contains(&before.id) {
                continue;
            }
            let mut after = before.clone();
            transform(&mut after.kind);
            if *before != after {
                tx.replace_event(before.id, after.kind);
            }
        }
        let _ = self.commit_user_tx(tx);
    }
}

pub(crate) fn is_standalone_carrier(arc: &ArcNote) -> bool {
    arc.spec.line_type != ArcLineType::Normal
        && arc
            .spec
            .end_timing
            .0
            .checked_sub(arc.spec.timing.0)
            .is_some_and(|duration| (0..=1).contains(&duration))
        && !arc.taps().is_empty()
}

pub(crate) fn mirror_event_kind(kind: &mut EventKind) {
    match kind {
        EventKind::Tap(note) => note.lane = note.lane.mirrored(),
        EventKind::Hold(note) => note.lane = note.lane.mirrored(),
        EventKind::Arc(note) => {
            note.spec.start_position[0] = 1.0 - note.spec.start_position[0];
            note.spec.end_position[0] = 1.0 - note.spec.end_position[0];
            if note.spec.color < 2 {
                note.spec.color = 1_i32.wrapping_sub(note.spec.color);
            }
        }
        _ => {}
    }
}

fn shift_note(event: &mut Event, offset: i128) -> Result<(), EditError> {
    match &mut event.kind {
        EventKind::Tap(note) => note.timing = shifted(note.timing, offset)?,
        EventKind::Hold(note) => {
            note.timing = shifted(note.timing, offset)?;
            note.end_timing = shifted(note.end_timing, offset)?;
        }
        EventKind::Arc(note) => {
            note.spec.timing = shifted(note.spec.timing, offset)?;
            note.spec.end_timing = shifted(note.spec.end_timing, offset)?;
            note.update_tap_times(|tap| shifted(tap.timing, offset))?;
        }
        _ => return Err(EditError::UnsupportedSelection),
    }
    Ok(())
}

pub(super) fn valid_time(time: i128) -> Result<ChartTimeMs, EditError> {
    i32::try_from(time)
        .map(|value| ChartTimeMs(i64::from(value)))
        .map_err(|_| EditError::InvalidTime)
}

fn shifted(time: ChartTimeMs, offset: i128) -> Result<ChartTimeMs, EditError> {
    valid_time(i128::from(time.0) + offset)
}

fn approximately(a: f32, b: f32) -> bool {
    (a - b).abs() < (1e-6 * a.abs().max(b.abs())).max(8.0 * f32::from_bits(1))
}

#[cfg(test)]
mod tests {
    use arco_chart::{GroundLane, Tap};

    use super::*;

    #[test]
    fn selecting_every_carrier_tap_deletes_or_cuts_the_whole_trace() {
        let mut chart = Chart::default();
        let parents = [0, 1].map(|duration| {
            let mut spec = super::super::draft::standalone(ChartTimeMs(100), [0.25, 0.5], 0);
            spec.end_timing = ChartTimeMs(100 + duration);
            chart.push_arc(spec, [ChartTimeMs(100); 2])
        });
        let children: Vec<_> = chart
            .events()
            .iter()
            .flat_map(|event| match &event.kind {
                EventKind::Arc(arc) => arc.taps().iter().map(|tap| tap.id),
                _ => unreachable!(),
            })
            .collect();
        let mut editor = Editor::new(chart);
        editor.set_selection(children.iter().copied());
        editor.delete_selection();
        assert!(editor.chart().events().is_empty());
        editor.undo();
        editor.set_selection(children);
        editor.begin_transfer(TransferMode::Cut).unwrap();
        let preview = editor.preview().unwrap();
        assert!(parents.into_iter().all(|id| preview.hides(id)));
        assert!(editor.confirm_transfer(ChartTimeMs(300), false));
        assert_eq!(
            editor
                .chart()
                .events()
                .iter()
                .map(|event| event.kind.timing())
                .collect::<Vec<_>>(),
            [ChartTimeMs(300); 2]
        );
        editor.undo();
        assert!(parents.into_iter().all(|id| editor.chart().contains_id(id)));
    }

    #[test]
    fn copy_mirror_updates_the_current_preview_and_commits_its_lane() {
        let mut chart = Chart::default();
        let lane = GroundLane::Number(1);
        let source = chart.push_event(EventKind::Tap(Tap {
            timing: ChartTimeMs(100),
            lane,
        }));
        let mut editor = Editor::new(chart);
        editor.set_selection([source]);
        editor.begin_transfer(TransferMode::Copy).unwrap();
        editor.toggle_transfer_mirror().unwrap();
        assert_eq!(editor.status(), "定位复制（镜像）");
        let ghost = &editor.preview().unwrap().notes[0].event.kind;
        assert!(matches!(ghost, EventKind::Tap(tap) if tap.lane == lane.mirrored()));
        assert!(editor.confirm_transfer(ChartTimeMs(300), false));
        assert!(matches!(&editor.chart().events()[1].kind,
            EventKind::Tap(tap) if tap.timing == ChartTimeMs(300) && tap.lane == lane.mirrored()));
    }
}
