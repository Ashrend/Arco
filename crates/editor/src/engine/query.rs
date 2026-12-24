use arco_chart::{
    ArcLineType, Camera, Chart, ChartFault, ChartTimeMs, Event, EventId, EventKind, SceneControl,
    Timing, TimingGroupId, scan_faults,
};

/// Declarative query filter for inspecting chart events without touching selection.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct NoteFilter {
    /// `None` = all groups; `Some(None)` = root group; `Some(Some(id))` = specific group.
    pub group: Option<Option<TimingGroupId>>,
    pub start_time: Option<ChartTimeMs>,
    pub end_time: Option<ChartTimeMs>,
    pub include_timings: bool,
    pub include_taps: bool,
    pub include_holds: bool,
    pub include_arcs: bool,
    pub include_flicks: bool,
    pub include_cameras: bool,
    pub include_scene_controls: bool,
    pub arc_color: Option<i32>,
    pub arc_line_type: Option<ArcLineType>,
}

impl Default for NoteFilter {
    fn default() -> Self {
        Self::all()
    }
}

impl NoteFilter {
    pub fn all() -> Self {
        Self {
            group: None,
            start_time: None,
            end_time: None,
            include_timings: true,
            include_taps: true,
            include_holds: true,
            include_arcs: true,
            include_flicks: true,
            include_cameras: true,
            include_scene_controls: true,
            arc_color: None,
            arc_line_type: None,
        }
    }

    pub fn playable_notes() -> Self {
        Self {
            include_timings: false,
            include_cameras: false,
            include_scene_controls: false,
            ..Self::all()
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct QueriedEvent {
    pub group: Option<TimingGroupId>,
    pub event: Event,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ChartSummary {
    pub revision: u64,
    pub audio_offset: ChartTimeMs,
    pub density_factor: f32,
    pub timing_group_count: usize,
    pub total_events: usize,
    pub tap_count: usize,
    pub hold_count: usize,
    pub arc_count: usize,
    pub arctap_count: usize,
    pub flick_count: usize,
    pub timing_count: usize,
    pub camera_count: usize,
    pub scene_control_count: usize,
    pub time_range: Option<(ChartTimeMs, ChartTimeMs)>,
    pub fault_count: usize,
}

/// Read-only query facade shared by desktop UI, scripts, and AI agents.
#[derive(Clone, Copy)]
pub struct ChartQuery<'a> {
    chart: &'a Chart,
    revision: u64,
}

impl<'a> ChartQuery<'a> {
    pub fn new(chart: &'a Chart, revision: u64) -> Self {
        Self { chart, revision }
    }

    pub fn chart(&self) -> &'a Chart {
        self.chart
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn diagnose(&self) -> Vec<ChartFault> {
        scan_faults(self.chart)
    }

    pub fn summary(&self) -> ChartSummary {
        let mut summary = ChartSummary {
            revision: self.revision,
            audio_offset: self.chart.audio_offset,
            density_factor: self.chart.timing_point_density_factor,
            timing_group_count: self.chart.timing_groups().len(),
            total_events: self.chart.event_count(),
            tap_count: 0,
            hold_count: 0,
            arc_count: 0,
            arctap_count: 0,
            flick_count: 0,
            timing_count: 0,
            camera_count: 0,
            scene_control_count: 0,
            time_range: None,
            fault_count: scan_faults(self.chart).len(),
        };

        let mut min_t: Option<ChartTimeMs> = None;
        let mut max_t: Option<ChartTimeMs> = None;
        let mut observe = |start: ChartTimeMs, end: ChartTimeMs| {
            min_t = Some(min_t.map_or(start, |current| current.min(start)));
            max_t = Some(max_t.map_or(end, |current| current.max(end)));
        };

        for (_, event) in self.chart.entries() {
            match &event.kind {
                EventKind::Timing(t) => {
                    summary.timing_count += 1;
                    observe(t.timing, t.timing);
                }
                EventKind::Tap(t) => {
                    summary.tap_count += 1;
                    observe(t.timing, t.timing);
                }
                EventKind::Hold(h) => {
                    summary.hold_count += 1;
                    observe(h.timing, h.end_timing);
                }
                EventKind::Arc(a) => {
                    summary.arc_count += 1;
                    summary.arctap_count += a.taps().len();
                    observe(a.spec.timing, a.spec.end_timing);
                }
                EventKind::Flick(f) => {
                    summary.flick_count += 1;
                    observe(f.timing, f.timing);
                }
                EventKind::Camera(c) => {
                    summary.camera_count += 1;
                    observe(c.timing, c.timing);
                }
                EventKind::SceneControl(s) => {
                    summary.scene_control_count += 1;
                    observe(s.timing, s.timing);
                }
            }
        }
        summary.time_range = min_t.zip(max_t);
        summary
    }

    pub fn query_events(
        &self,
        filter: &NoteFilter,
        offset: usize,
        limit: Option<usize>,
    ) -> Vec<QueriedEvent> {
        let mut matches: Vec<QueriedEvent> = self
            .chart
            .entries()
            .filter_map(|(location, event)| {
                if let Some(target_group) = filter.group
                    && location.group != target_group
                {
                    return None;
                }
                if !matches_kind(&event.kind, filter) {
                    return None;
                }
                let (ev_start, ev_end) = event_span(&event.kind);
                if let Some(start) = filter.start_time
                    && ev_end < start
                {
                    return None;
                }
                if let Some(end) = filter.end_time
                    && ev_start > end
                {
                    return None;
                }
                Some(QueriedEvent {
                    group: location.group,
                    event: event.clone(),
                })
            })
            .collect();

        matches.sort_by_key(|item| (item.event.kind.timing(), item.event.id));
        let iter = matches.into_iter().skip(offset);
        match limit {
            Some(max) => iter.take(max).collect(),
            None => iter.collect(),
        }
    }

    pub fn events_in_range(
        &self,
        start: ChartTimeMs,
        end: ChartTimeMs,
        group: Option<Option<TimingGroupId>>,
    ) -> Vec<QueriedEvent> {
        let filter = NoteFilter {
            group,
            start_time: Some(start.min(end)),
            end_time: Some(start.max(end)),
            ..NoteFilter::all()
        };
        self.query_events(&filter, 0, None)
    }

    pub fn timings_in_group(
        &self,
        group: Option<TimingGroupId>,
    ) -> Option<Vec<(EventId, &'a Timing)>> {
        let events = self.chart.events_in(group)?;
        let mut rows: Vec<_> = events
            .iter()
            .filter_map(|event| match &event.kind {
                EventKind::Timing(timing) => Some((event.id, timing)),
                _ => None,
            })
            .collect();
        rows.sort_by_key(|(_, timing)| timing.timing);
        Some(rows)
    }

    pub fn arc_position_at(&self, id: EventId, time: ChartTimeMs) -> Option<[f32; 2]> {
        let located = self.chart.locate_note(id)?;
        let EventKind::Arc(arc) = &located.event.kind else {
            return None;
        };
        Some(arc.spec.coordinates_at(arc.spec.fraction_at(time)))
    }

    pub fn scene_controls_in_group(
        &self,
        group: Option<TimingGroupId>,
    ) -> Option<Vec<(EventId, &'a SceneControl)>> {
        let mut rows: Vec<_> = self
            .chart
            .events_in(group)?
            .iter()
            .filter_map(|event| match &event.kind {
                EventKind::SceneControl(control) => Some((event.id, control)),
                _ => None,
            })
            .collect();
        rows.sort_by_key(|(_, control)| control.timing);
        Some(rows)
    }

    pub fn cameras_in_group(
        &self,
        group: Option<TimingGroupId>,
    ) -> Option<Vec<(EventId, &'a Camera)>> {
        let mut rows: Vec<_> = self
            .chart
            .events_in(group)?
            .iter()
            .filter_map(|event| match &event.kind {
                EventKind::Camera(camera) => Some((event.id, camera)),
                _ => None,
            })
            .collect();
        rows.sort_by_key(|(_, camera)| camera.timing);
        Some(rows)
    }
}

fn event_span(kind: &EventKind) -> (ChartTimeMs, ChartTimeMs) {
    match kind {
        EventKind::Hold(note) => (note.timing, note.end_timing.max(note.timing)),
        EventKind::Arc(note) => (note.spec.timing, note.spec.end_timing.max(note.spec.timing)),
        other => {
            let t = other.timing();
            (t, t)
        }
    }
}

fn matches_kind(kind: &EventKind, filter: &NoteFilter) -> bool {
    match kind {
        EventKind::Timing(_) => filter.include_timings,
        EventKind::Tap(_) => filter.include_taps,
        EventKind::Hold(_) => filter.include_holds,
        EventKind::Arc(arc) => {
            filter.include_arcs
                && filter.arc_color.is_none_or(|color| arc.spec.color == color)
                && filter
                    .arc_line_type
                    .is_none_or(|line| arc.spec.line_type == line)
        }
        EventKind::Flick(_) => filter.include_flicks,
        EventKind::Camera(_) => filter.include_cameras,
        EventKind::SceneControl(_) => filter.include_scene_controls,
    }
}
