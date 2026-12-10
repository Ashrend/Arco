use crate::project::AudioSyncMode;
use arco_presentation::ui::i18n::{self, Text};
use std::{
    cell::Cell,
    error::Error,
    io,
    path::PathBuf,
    time::{Duration, Instant},
};

use crate::project::{
    AnalysisJob, AnalyzedAudio, AudioStatus, AutosaveJob, CachedAudioProvider, Difficulty,
    Document, ExternalWatch, PlaybackRequest, Preferences, PreviewAudio, SkinSounds, SnapshotKind,
    WatchUpdate,
};
use arco_aff::{DecodedChart, SortMode};
use arco_chart::{Chart, ChartTimeMs};
use arco_editor::{EditError, Editor, NoteAction, Pointer, SelectionModifiers};
use arco_playback::{Step, Timeline, Transport};
use arco_presentation::playfield::Preview;

const SCRUB_AUDIO_INTERVAL: Duration = Duration::from_millis(40);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct SourceTimeMs(pub i64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScrubAudio {
    Idle,
    Submitted { at: Instant },
    Pending { last_submit: Instant },
}

pub(super) struct ChartView {
    pub editor: Editor,
    pub(super) import_warnings: Vec<arco_aff::Diagnostic>,
    timeline: Timeline,
    staging_timeline: Option<(u64, u32, Timeline)>,
    score_cache: Cell<Option<(ChartTimeMs, arco_playback::Score)>>,
    transport: Transport,
    pub(super) document: Option<Document>,
    pub show_grid: bool,
    pub grid_density: f32,
    timeline_revision: u64,
    saved_revision: u64,
    phase: f32,
    track_phase_sample: Option<Instant>,
    audio: PreviewAudio,
    analysis_job: Option<AnalysisJob>,
    pub(super) analyzed_audio: Option<std::sync::Arc<AnalyzedAudio>>,
    pending_latency_alignment: bool,
    scrub_audio: ScrubAudio,
    #[cfg(test)]
    seek_commits: usize,
    pub sort_mode: SortMode,
    watch: Option<ExternalWatch>,
    last_autosave: Instant,
    last_autosaved_revision: u64,
    autosave_job: Option<AutosaveJob>,
    preferences: Preferences,
    sounds: SkinSounds,
}

impl ChartView {
    pub(super) fn set_locale(&mut self, language: arco_presentation::ui::FontLocale) {
        self.preferences.ui_locale = language;
    }
    pub(super) fn locale(&self) -> arco_presentation::ui::FontLocale {
        self.preferences.ui_locale
    }
    pub fn open(path: Option<PathBuf>, compat: bool) -> Result<Self, Box<dyn Error>> {
        match path {
            Some(path) => {
                let (document, decoded) = Document::open_mode(&path, compat)?;
                Ok(Self::from_open(Some(document), decoded))
            }
            None => {
                let decoded = arco_aff::decode(b"AudioOffset:0\n-\ntiming(0,100.00,4.00);\n")?;
                Ok(Self::from_open(None, decoded))
            }
        }
    }

    fn from_open(document: Option<Document>, decoded: DecodedChart) -> Self {
        for warning in &decoded.warnings {
            eprintln!(
                "AFF {}:{} {}",
                warning.position.line, warning.position.column, warning.message
            );
        }
        let preferences = Preferences::default();
        let analysis_job = document
            .as_ref()
            .and_then(|source| source.project.as_ref())
            .map(|project| AnalysisJob::start(&project.media.audio.path));
        let timeline = timeline_for(document.as_ref(), &decoded.chart, preferences.velocity);
        let time = document
            .as_ref()
            .and_then(|source| source.project.as_ref())
            .map_or(0, |project| {
                i64::from(project.metadata.last_working_timing)
                    .clamp(0, project.media.audio.duration.as_millis() as i64)
                    - decoded.chart.audio_offset.0
            });
        let editor = Editor::new(decoded.chart);
        Self {
            last_autosaved_revision: editor.revision(),
            editor,
            import_warnings: decoded.warnings,
            timeline,
            staging_timeline: None,
            score_cache: Cell::new(None),
            transport: Transport::paused(ChartTimeMs(time)),
            document,
            show_grid: false,
            grid_density: 4.,
            timeline_revision: 0,
            saved_revision: 0,
            phase: 0.0,
            track_phase_sample: None,
            audio: PreviewAudio::default(),
            analysis_job,
            analyzed_audio: None,
            pending_latency_alignment: false,
            scrub_audio: ScrubAudio::Idle,
            #[cfg(test)]
            seek_commits: 0,
            sort_mode: SortMode::Timing,
            watch: None,
            last_autosave: Instant::now(),
            autosave_job: None,
            preferences,
            sounds: SkinSounds::default(),
        }
    }

    pub fn switch(&self, difficulty: Difficulty) -> Result<Self, Box<dyn Error>> {
        let locale = self.preferences.ui_locale;
        let document = self
            .document
            .as_ref()
            .ok_or_else(|| io::Error::other(Text::OpenAProjectFolderFirst.get(locale)))?;
        let (document, decoded) = document.switch(difficulty)?;
        let mut view = Self::from_open(Some(document), decoded);
        view.configure(&self.preferences);
        view.set_sounds(self.sounds.clone());
        view.sort_mode = self.sort_mode;
        view.watch = self.watch.as_ref().map(|_| ExternalWatch::default());
        Ok(view)
    }

    pub fn preview(&self) -> Preview<'_> {
        self.preview_for(false)
    }

    pub fn preview_for(&self, hide_edit_overlays: bool) -> Preview<'_> {
        let timeline = if hide_edit_overlays {
            &self.timeline
        } else {
            self.staging_timeline
                .as_ref()
                .map_or(&self.timeline, |(_, _, tl)| tl)
        };
        Preview {
            chart: self.editor.chart(),
            timeline,
            time: self.time(),
            group: self.editor.interaction_group(),
            grid_density: if self.show_grid && !hide_edit_overlays {
                self.grid_density
            } else {
                0.
            },
            selected: self.editor.selection(),
            draft: if hide_edit_overlays {
                None
            } else {
                self.editor.preview()
            },
            auto_judge: self.preferences.auto,
            play_start: self.transport.start().filter(|_| self.preferences.auto),
        }
    }

    pub fn poll_analysis(&mut self) -> bool {
        let Some(result) = self.analysis_job.as_ref().and_then(AnalysisJob::poll) else {
            return false;
        };
        self.analysis_job = None;
        self.analyzed_audio = result;
        true
    }

    pub fn analyzing_audio(&self) -> bool {
        self.analysis_job.is_some()
    }

    pub fn audio_provider(&self) -> Option<CachedAudioProvider> {
        let audio = self.analyzed_audio.as_ref()?.clone();
        let root = self
            .document
            .as_ref()?
            .path()
            .parent()
            .map(std::path::Path::to_owned);
        Some(self.audio.analysis_provider(CachedAudioProvider::new(
            audio,
            self.preferences.global_audio_offset,
            self.sounds.clone(),
            root,
        )))
    }

    pub fn click(&mut self, pointer: Pointer, modifiers: SelectionModifiers) {
        self.editor.click(pointer, modifiers);
        self.refresh_timeline();
    }

    pub fn refresh_timeline(&mut self) {
        let changes = self.editor.take_changes();
        let revision = self.editor.revision();
        if revision != self.timeline_revision {
            let offset_changed = changes.iter().any(|change| change.offset_changed);
            if changes.is_empty() || offset_changed {
                self.rebuild_timeline();
            } else {
                let timing_changed = changes.iter().any(|change| change.timing_changed);
                let scene_changed = changes.iter().any(|change| change.scene_changed);
                let mut affected_groups = Vec::new();
                for change in &changes {
                    for &group in &change.affected_groups {
                        if !affected_groups.contains(&group) {
                            affected_groups.push(group);
                        }
                    }
                }
                self.timeline.refresh(
                    self.editor.chart(),
                    timing_changed,
                    scene_changed,
                    &affected_groups,
                );
                self.timeline_revision = revision;
                self.score_cache.set(None);
            }
            if self.is_playing() {
                self.start_audio(false);
            }
        }
        self.sync_staging_timeline();
    }

    pub fn sync_staging_timeline(&mut self) {
        let Some(overlay) = self.editor.staging() else {
            self.staging_timeline = None;
            return;
        };
        let version = overlay.version();
        let velocity = self.preferences.velocity;
        if self
            .staging_timeline
            .as_ref()
            .is_some_and(|(v, vel, _)| *v == version && *vel == velocity)
        {
            return;
        }
        let timeline = timeline_for(self.document.as_ref(), overlay.preview_chart(), velocity)
            .with_render_chart(self.editor.chart());
        self.staging_timeline = Some((version, velocity, timeline));
    }

    pub(super) fn rebuild_timeline(&mut self) {
        let _ = self.editor.take_changes();
        self.timeline = timeline_for(
            self.document.as_ref(),
            self.editor.chart(),
            self.preferences.velocity,
        );
        self.timeline_revision = self.editor.revision();
        self.score_cache.set(None);
        self.sync_staging_timeline();
    }

    pub fn configure(&mut self, preferences: &Preferences) {
        let adjust_audio = self.preferences.global_audio_offset != preferences.global_audio_offset
            || self.preferences.audio_output != preferences.audio_output
            || self.preferences.auto_audio_latency != preferences.auto_audio_latency;
        let adjust_timeline = self.preferences.velocity != preferences.velocity;
        let chart_changed = self.editor.revision() != self.timeline_revision;
        let adjust_clock =
            adjust_audio || self.preferences.audio_sync_mode != preferences.audio_sync_mode;
        if self.is_playing() && adjust_clock {
            self.advance(Instant::now());
        }
        self.preferences = preferences.clone();
        if let Some(project) = self.document.as_mut().and_then(|doc| doc.project.as_mut()) {
            project.arcade_compat_mode = preferences.arcade_compat_mode;
        }
        self.audio
            .configure(&preferences.audio_output, preferences.auto_audio_latency);
        self.audio.set_volumes(
            preferences.music_volume,
            if preferences.auto {
                preferences.effect_volume
            } else {
                0
            },
        );
        self.sort_mode = preferences.sort();
        self.editor
            .set_history_capacity(preferences.undo_buffer_size);
        self.editor
            .set_arc_node_editing(arco_editor::ArcNodeEditingConfig {
                enabled: preferences.arc_node_editing,
                time_tolerance_ms: preferences.arc_node_time_tolerance_ms.into(),
                position_tolerance: preferences.arc_node_position_tolerance,
            });
        if chart_changed {
            self.rebuild_timeline();
        } else if adjust_timeline {
            let base_bpm = self.base_bpm();
            self.timeline.set_velocity(base_bpm, preferences.velocity);
            if let Some((_, velocity, timeline)) = &mut self.staging_timeline {
                timeline.set_velocity(base_bpm, preferences.velocity);
                *velocity = preferences.velocity;
            }
            self.score_cache.set(None);
        }
        if (adjust_clock || chart_changed) && self.is_playing() {
            self.start_audio(false);
        }
    }

    pub fn set_sounds(&mut self, sounds: SkinSounds) {
        self.sounds = sounds;
        self.audio.invalidate_clips();
        if self.is_playing() {
            self.start_audio(false);
        }
    }

    pub fn audio_status(&self) -> Option<AudioStatus> {
        self.audio.status()
    }

    pub fn audio_output_error(&self) -> Option<String> {
        self.audio.output_error(self.locale())
    }

    pub fn shutter_sound(&mut self, opens: bool) {
        use crate::project::assets;
        let (sound, fallback) = if opens {
            (
                self.sounds.shutter_open.as_ref(),
                assets::DEFAULT_SHUTTER_OPEN,
            )
        } else {
            (
                self.sounds.shutter_close.as_ref(),
                assets::DEFAULT_SHUTTER_CLOSE,
            )
        };
        if let Err(error) = self.audio.interface_sound(sound, fallback) {
            eprintln!("无法播放切换音效。{error}");
        }
    }

    pub fn editor_and_timeline(&mut self) -> (&mut Editor, &Timeline) {
        (&mut self.editor, &self.timeline)
    }

    pub fn editor_and_timeline_mut(&mut self) -> (&mut Editor, &mut Timeline) {
        (&mut self.editor, &mut self.timeline)
    }

    pub fn apply_note_action(&mut self, action: NoteAction) -> Result<(), EditError> {
        self.editor
            .apply_note_action(action, &self.timeline, self.grid_density)?;
        self.refresh_timeline();
        Ok(())
    }

    pub fn time(&self) -> ChartTimeMs {
        self.transport.time()
    }

    /// Returns milliseconds relative to source audio zero, with negative values before it.
    pub fn source_time(&self) -> SourceTimeMs {
        SourceTimeMs(self.time().0 + self.editor.chart().audio_offset.0)
    }

    /// Seeks in milliseconds relative to source audio zero. Negative values target the lead-in before clamping to the chart's seek range.
    pub fn seek_source(&mut self, time: SourceTimeMs) {
        self.seek(time.0.saturating_sub(self.editor.chart().audio_offset.0));
    }

    pub fn end_time(&self) -> i64 {
        self.timeline.end().0
    }

    pub fn seek_bar_range(&self) -> (i64, i64) {
        let start = self.start_time().0;
        let end = self
            .document
            .as_ref()
            .and_then(|doc| doc.project.as_ref())
            .map_or_else(
                || self.end_time(),
                |project| start.saturating_add(project.media.audio.duration.as_millis() as i64),
            );
        (start, end)
    }

    pub fn score(&self) -> arco_playback::Score {
        if let Some((time, score)) = self.score_cache.get()
            && time == self.time()
        {
            return score;
        }
        let score = self.timeline.score_at(self.time());
        self.score_cache.set(Some((self.time(), score)));
        score
    }

    pub fn rate(&self) -> u16 {
        self.transport.rate().percent()
    }

    pub fn cycle_rate(&mut self) {
        let now = Instant::now();
        self.advance(now);
        self.transport.set_rate(self.transport.rate().next(), now);
        if self.is_playing() {
            self.start_audio(false);
        }
    }

    pub fn base_bpm(&self) -> f32 {
        self.document
            .as_ref()
            .and_then(|doc| doc.project.as_ref())
            .map_or(100., |project| project.base_bpm())
    }

    pub fn is_watching(&self) -> bool {
        self.watch.is_some()
    }

    pub fn inherit_controls(&mut self, current: &Self) {
        self.show_grid = current.show_grid;
        self.grid_density = current.grid_density;
        self.transport
            .set_rate(current.transport.rate(), Instant::now());
        self.editor.inherit_creation_settings(&current.editor);
    }

    pub fn is_dirty(&self) -> bool {
        self.saved_revision != self.editor.revision()
    }

    pub fn has_unsaved_file(&self) -> bool {
        self.document.is_some() && self.is_dirty()
    }

    pub fn is_playing(&self) -> bool {
        self.transport.start().is_some()
    }

    pub fn pause(&mut self, now: Instant) {
        if self.is_playing() {
            self.advance_playback(now, false);
            self.transport.pause();
            self.stop_playback_audio();
        }
    }

    pub fn project_duration(&self) -> Option<Duration> {
        Some(
            self.document
                .as_ref()?
                .project
                .as_ref()?
                .media
                .audio
                .duration,
        )
    }

    pub fn start_recording_preview(&mut self, now: Instant) {
        self.editor.cancel_interaction();
        self.transport
            .seek(ChartTimeMs(-3000 - self.source_offset()), now);
        self.transport.play(now);
        self.track_phase_sample = Some(now);
        self.start_audio(true);
    }

    pub fn track_phase(&self) -> f32 {
        self.phase
    }

    pub fn toggle_playback(&mut self, at: Instant) {
        if self.is_playing() {
            self.pause(at);
        } else {
            self.editor.cancel_interaction();
            self.play(at);
        }
    }

    pub fn play(&mut self, at: Instant) {
        if self.is_playing() {
            return;
        }
        if self.time() >= self.timeline.end() {
            self.transport.seek(self.start_time(), at);
        }
        self.transport.play(at);
        self.track_phase_sample = Some(at);
        self.start_audio(true);
    }

    pub fn advance(&mut self, now: Instant) {
        self.advance_playback(now, true);
    }

    fn advance_playback(&mut self, now: Instant, retry_audio: bool) {
        if !self.is_playing() {
            return;
        }
        if let ScrubAudio::Pending { last_submit } = self.scrub_audio {
            // Keep the new visual position while the device still has the previous seek.
            if retry_audio && now.saturating_duration_since(last_submit) >= SCRUB_AUDIO_INTERVAL {
                self.submit_scrub_audio(now);
            }
            return;
        }
        let retry = retry_audio && self.audio.should_resume(now);
        let mode = self.preferences.audio_sync_mode;
        let strict = mode == AudioSyncMode::StrictAudio;
        let follow = mode == AudioSyncMode::FollowAudio;
        let align = mode == AudioSyncMode::Clock && self.pending_latency_alignment;
        let device = if strict || follow || align {
            self.audio.position(!follow).map(ChartTimeMs)
        } else {
            None
        };
        if device.is_some() {
            self.pending_latency_alignment = false;
        }
        let has_audio = self.is_project();
        let wait = has_audio && (strict || align && self.audio.has_stream());
        let device = device.or_else(|| wait.then(|| self.time()));
        let before = self.time();
        self.transport.advance(now, device, self.timeline.end());
        if let Some(previous) = self.track_phase_sample.replace(now)
            && (!strict || !has_audio || self.time() > before)
        {
            let elapsed = now
                .saturating_duration_since(previous)
                .as_secs_f64()
                .min(0.1);
            self.phase =
                self.timeline
                    .scroll(None)
                    .advance_track_phase(self.phase, self.time(), elapsed);
        }
        if !self.is_playing() {
            self.stop_playback_audio();
            self.transport.seek(self.start_time(), now);
        } else if retry {
            // A recovered device starts at the current chart time. Keep the running clock anchored.
            let align = self.pending_latency_alignment;
            self.start_audio(false);
            self.pending_latency_alignment &= align;
        }
    }

    fn stop_playback_audio(&mut self) {
        self.audio.stop();
        self.pending_latency_alignment = false;
        self.scrub_audio = ScrubAudio::Idle;
        self.track_phase_sample = None;
    }

    pub fn save(&mut self) -> Result<(), Box<dyn Error>> {
        let locale = self.preferences.ui_locale;
        if self.document.is_none() {
            return Err(io::Error::other(Text::OpenTheAffFileToEditFirst.get(locale)).into());
        }
        if !self.is_dirty() && !self.is_project() {
            return Ok(());
        }
        let bytes = arco_aff::encode(self.editor.chart(), self.sort_mode)?;
        let audio_time = (self.time().0 + self.editor.chart().audio_offset.0)
            .clamp(0, i64::from(i32::MAX)) as i32;
        self.document.as_mut().unwrap().save_bytes(bytes)?;
        self.saved_revision = self.editor.revision();
        if let Some(project) = self
            .document
            .as_mut()
            .and_then(|document| document.project.as_mut())
        {
            project.save_position(audio_time)?;
        }
        Ok(())
    }

    pub fn is_project(&self) -> bool {
        self.document
            .as_ref()
            .is_some_and(|document| document.project.is_some())
    }

    pub fn toggle_watch(&mut self) -> bool {
        self.watch = if self.watch.is_none() && self.document.is_some() {
            Some(ExternalWatch::default())
        } else {
            None
        };
        self.watch.is_some()
    }

    pub fn reload(&mut self, keep_position: bool) -> Result<(), Box<dyn Error>> {
        let locale = self.preferences.ui_locale;
        let document = self
            .document
            .as_ref()
            .ok_or_else(|| io::Error::other(Text::OpenAChartFirst.get(locale)))?;
        let (document, decoded) = document.reload()?;
        let mut replacement = Self::from_open(Some(document), decoded);
        replacement.configure(&self.preferences);
        replacement.set_sounds(self.sounds.clone());
        replacement.sort_mode = self.sort_mode;
        replacement.inherit_controls(self);
        replacement.watch = self.watch.as_ref().map(|_| ExternalWatch::default());
        if keep_position {
            replacement.seek(self.time().0);
        }
        *self = replacement;
        Ok(())
    }

    pub fn restore(&mut self, kind: SnapshotKind, index: usize) -> Result<String, Box<dyn Error>> {
        let locale = self.preferences.ui_locale;
        let project = self
            .document
            .as_ref()
            .and_then(|document| document.project.as_ref())
            .ok_or_else(|| io::Error::other(Text::OpenAProjectFolderFirst.get(locale)))?;
        let (path, decoded) = project.snapshot(kind, index)?;
        self.audio.stop();
        self.transport.pause();
        self.import_warnings = decoded.warnings;
        let mut editor = Editor::new(decoded.chart);
        editor.inherit_creation_settings(&self.editor);
        self.editor = editor;
        self.editor
            .set_history_capacity(self.preferences.undo_buffer_size);
        self.saved_revision = u64::MAX;
        self.last_autosaved_revision = u64::MAX;
        if let Some(job) = &mut self.autosave_job {
            job.revision = None;
        }
        self.rebuild_timeline();
        self.seek(self.time().0);
        Ok(i18n::snapshot_restored_ctrl_s_to_save_to(
            locale,
            path.file_name().unwrap_or_default().to_string_lossy(),
        ))
    }

    pub fn has_maintenance(&self) -> bool {
        self.is_project() || self.watch.is_some()
    }

    pub fn maintain(
        &mut self,
        now: Instant,
        input_open: bool,
    ) -> impl Iterator<Item = (arco_presentation::ui::ToastKind, String)> + use<> {
        use arco_presentation::ui::ToastKind;
        let locale = self.preferences.ui_locale;
        self.advance(now);
        let notice = self
            .maintain_autosave(now)
            .map(|message| (ToastKind::Warning, message));
        let update = if self.is_playing() || self.editor.has_operation() || input_open {
            None
        } else {
            self.watch
                .as_mut()
                .zip(self.document.as_ref())
                .and_then(|(watch, document)| watch.probe(document))
        };
        let watch_notice = match update {
            Some(WatchUpdate::Changed) if self.is_dirty() => Some((
                ToastKind::Warning,
                Text::FileChangedOnDiskCtrlShiftR.get(locale).into(),
            )),
            Some(WatchUpdate::Changed) => Some(match self.reload(true) {
                Ok(()) => (
                    ToastKind::Success,
                    Text::ReloadedChartFromDisk.get(locale).into(),
                ),
                Err(error) => (
                    ToastKind::Error,
                    i18n::could_not_reload_chart(locale, error),
                ),
            }),
            Some(WatchUpdate::Unavailable(error)) => Some((
                ToastKind::Warning,
                i18n::could_not_access_chart(locale, error),
            )),
            None => None,
        };
        notice.into_iter().chain(watch_notice)
    }

    fn maintain_autosave(&mut self, now: Instant) -> Option<String> {
        let locale = self.preferences.ui_locale;
        if self
            .autosave_job
            .as_ref()
            .is_some_and(AutosaveJob::is_finished)
        {
            return match self.autosave_job.take().unwrap().finish() {
                Ok(revision) => {
                    if let Some(revision) = revision {
                        self.last_autosaved_revision = revision;
                    }
                    None
                }
                Err(error) => Some(i18n::autosave_failed(locale, error)),
            };
        }
        if self.is_playing()
            || self.autosave_job.is_some()
            || now.saturating_duration_since(self.last_autosave) < Duration::from_secs(30)
        {
            return None;
        }
        self.last_autosave = now;
        let revision = self.editor.revision();
        if revision == self.last_autosaved_revision || !self.is_dirty() {
            return None;
        }
        let project = self.document.as_ref()?.project.as_ref()?;
        match project.start_autosave(self.editor.chart(), self.sort_mode, revision) {
            Ok(job) => {
                self.autosave_job = Some(job);
                None
            }
            Err(error) => Some(i18n::autosave_failed(locale, error)),
        }
    }

    pub fn seek_grid(&mut self, step: Step, forward: bool) {
        self.seek_grid_steps(step, if forward { 1 } else { -1 });
    }

    pub fn seek_grid_steps(&mut self, step: Step, notches: i32) {
        if notches == 0 {
            return;
        }
        let scroll = self.timeline.scroll(self.editor.interaction_group());
        let start = self.start_time();
        let end = self.timeline.end();
        let forward = notches > 0;
        let delta = if forward { 50 } else { -50 };
        let mut target = self.time();
        for _ in 0..notches.unsigned_abs() {
            let next = scroll
                .adjacent_grid_time(target, end, step, forward)
                .unwrap_or_else(|| ChartTimeMs(target.0.saturating_add(delta)))
                .clamp(start, end);
            if next == target {
                break;
            }
            target = next;
        }
        self.seek(target.0);
    }

    pub fn seek(&mut self, time: i64) {
        self.scrub_audio = ScrubAudio::Idle;
        self.seek_transport(time, Instant::now());
        if self.is_playing() {
            self.start_audio(true);
        }
    }

    pub fn seek_scrub(&mut self, time: i64) {
        let now = Instant::now();
        self.seek_transport(time, now);
        if !self.is_playing() {
            return;
        }
        match self.scrub_audio {
            ScrubAudio::Submitted { at: last_submit } | ScrubAudio::Pending { last_submit }
                if now.saturating_duration_since(last_submit) < SCRUB_AUDIO_INTERVAL =>
            {
                self.scrub_audio = ScrubAudio::Pending { last_submit };
            }
            ScrubAudio::Idle | ScrubAudio::Submitted { .. } | ScrubAudio::Pending { .. } => {
                self.submit_scrub_audio(now);
            }
        }
    }

    pub fn finish_scrub(&mut self) {
        if matches!(self.scrub_audio, ScrubAudio::Pending { .. }) && self.is_playing() {
            self.submit_scrub_audio(Instant::now());
        }
        self.scrub_audio = ScrubAudio::Idle;
    }

    fn submit_scrub_audio(&mut self, now: Instant) {
        self.scrub_audio = ScrubAudio::Submitted { at: now };
        self.transport.seek(self.time(), now);
        self.start_audio(true);
    }

    fn seek_transport(&mut self, time: i64, now: Instant) {
        #[cfg(test)]
        {
            self.seek_commits += 1;
        }
        self.transport.seek(
            ChartTimeMs(time.clamp(self.start_time().0, self.timeline.end().0)),
            now,
        );
    }

    fn start_audio(&mut self, include_start: bool) {
        if let ScrubAudio::Pending { last_submit } = self.scrub_audio {
            self.scrub_audio = ScrubAudio::Submitted { at: last_submit };
        }
        self.pending_latency_alignment = false;
        self.transport
            .set_source_zero(ChartTimeMs(-self.source_offset()));
        if let Some(project) = self.document.as_ref().and_then(|doc| doc.project.as_ref()) {
            let request = PlaybackRequest {
                music: project.media.audio.clone(),
                analyzed: self.analyzed_audio.clone(),
                source_ms: self.time().0 + self.source_offset(),
                chart_ms: self.time().0,
                end_ms: self.end_time(),
                rate: self.transport.rate(),
                cues: self.timeline.sounds(),
                sounds: self.sounds.clone(),
                effects: project.media.effects.clone(),
                include_start,
            };
            match self.audio.start(request) {
                Ok(()) => self.pending_latency_alignment = self.preferences.auto_audio_latency,
                Err(error) => eprintln!("无法播放工程音频。{error}"),
            }
        }
    }

    pub(super) fn source_offset(&self) -> i64 {
        arco_playback::spectrum::source_offset(
            self.editor.chart().audio_offset,
            self.preferences.global_audio_offset,
        )
    }

    pub fn resource_status(&self) -> Option<String> {
        let locale = self.preferences.ui_locale;
        let project = self.document.as_ref()?.project.as_ref()?;
        let audio = project.media.audio.path.file_name()?.to_string_lossy();
        let cover = project
            .media
            .cover
            .as_ref()
            .and_then(|path| path.file_name())
            .map_or_else(
                || Text::Default.get(locale).into(),
                |name| name.to_string_lossy(),
            );
        Some(i18n::audio_cover_bpm_chart_sounds(
            locale,
            project.base_bpm(),
            project.media.effects.len(),
            audio,
            cover,
        ))
    }

    pub fn start_time(&self) -> ChartTimeMs {
        if self
            .document
            .as_ref()
            .is_some_and(|document| document.project.is_some())
        {
            ChartTimeMs(-self.editor.chart().audio_offset.0)
        } else {
            ChartTimeMs(0)
        }
    }

    pub fn title(&self) -> String {
        let locale = self.preferences.ui_locale;
        let name = self.document.as_ref().map_or_else(
            || Text::ChartPreview.get(locale).to_string(),
            |document| {
                if let Some(project) = &document.project {
                    let title = project
                        .metadata
                        .title
                        .as_deref()
                        .filter(|title| !title.is_empty())
                        .unwrap_or_else(|| {
                            project
                                .root()
                                .file_name()
                                .and_then(|name| name.to_str())
                                .unwrap_or(Text::Project.get(locale))
                        });
                    format!("{title} [{}]", project.difficulty.label())
                } else {
                    document
                        .path()
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                }
            },
        );
        let dirty = if self.is_dirty() { " *" } else { "" };
        let group = self
            .editor
            .group()
            .and_then(|id| self.editor.chart().timing_group_number(id))
            .unwrap_or_default();
        let status = if self.is_playing() {
            Text::Playing.get(locale)
        } else {
            i18n::builtin(self.editor.status(), locale)
        };
        i18n::window_title(locale, self.time().0, name, dirty, group, status)
    }
}

fn timeline_for(document: Option<&Document>, chart: &Chart, velocity: u32) -> Timeline {
    if let Some(project) = document.and_then(|document| document.project.as_ref()) {
        let end = project.media.audio.duration.as_millis() as i64 - chart.audio_offset.0;
        Timeline::new(chart, project.base_bpm(), velocity).with_end(ChartTimeMs(end))
    } else {
        Timeline::new(chart, 100.0, velocity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autosave_writes_only_changed_revisions_in_the_background() {
        use std::fs;

        let root = std::env::temp_dir().join(format!("arco-autosave-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        // PCM16 mono WAV with a single silent sample.
        fs::write(root.join("base.wav"), b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\x02\0\0\0\0\0").unwrap();
        let mut view = ChartView::open(Some(root.clone()), false).unwrap();
        let first_check = view.last_autosave + Duration::from_secs(30);
        assert_eq!(view.maintain_autosave(first_check), None);
        assert!(view.autosave_job.is_none());
        let dir = root.join("project.arco/Autosave");
        assert!(!dir.exists());

        view.editor.set_audio_offset(12).unwrap();
        let second_check = first_check + Duration::from_secs(30);
        assert_eq!(view.maintain_autosave(second_check), None);
        assert!(view.autosave_job.is_some());
        let revision = view.editor.revision();
        // A second edit while the worker owns the snapshot stays dirty.
        view.editor.set_audio_offset(34).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !view.autosave_job.as_ref().unwrap().is_finished() {
            assert!(Instant::now() < deadline, "autosave did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(view.maintain_autosave(second_check), None);
        assert_eq!(view.last_autosaved_revision, revision);
        assert!(view.is_dirty());
        let project = view.document.as_ref().unwrap().project.as_ref().unwrap();
        let (_, snapshot) = project.snapshot(SnapshotKind::Autosave, 0).unwrap();
        assert_eq!(snapshot.chart.audio_offset, ChartTimeMs(12));

        // Returning to the saved revision should skip it on subsequent checks.
        view.editor.undo();
        assert_eq!(view.editor.revision(), revision);
        assert_eq!(
            view.maintain_autosave(second_check + Duration::from_secs(30)),
            None
        );
        assert!(view.autosave_job.is_none());
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
        drop(view);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn grid_notches_reach_the_same_target_with_one_seek() {
        let chart = b"-\ntiming(0,120,4);timing(1000,-240,4);timing(2000,0,4);(3000,2);";
        for notches in [0_i32, 1, 15, -19, 40, -40] {
            let open = || ChartView::from_open(None, arco_aff::decode(chart).unwrap());
            let mut batch = open();
            let mut repeated = open();
            for view in [&mut batch, &mut repeated] {
                view.seek(1200);
                view.play(Instant::now());
            }
            let step = Step::Subdivision(4.);
            for _ in 0..notches.unsigned_abs() {
                repeated.seek_grid(step, notches > 0);
            }
            batch.seek_grid_steps(step, notches);
            assert_eq!(batch.time(), repeated.time());
            assert_eq!(batch.transport.start(), repeated.transport.start());
            assert_eq!(batch.seek_commits, 1 + usize::from(notches != 0));
        }
    }

    #[test]
    fn scrub_updates_the_transport_then_coalesces_audio_until_due_or_released() {
        let decoded = arco_aff::decode(b"-\ntiming(0,120,4);(3000,2);").unwrap();
        let mut view = ChartView::from_open(None, decoded);
        view.play(Instant::now());
        view.seek_scrub(1000);
        let ScrubAudio::Submitted { at: submitted } = view.scrub_audio else {
            panic!("first scrub must submit audio immediately");
        };
        // Use a future marker so OS scheduling cannot expire the coalescing window.
        let marker = submitted + Duration::from_secs(10);
        view.scrub_audio = ScrubAudio::Submitted { at: marker };
        view.seek_scrub(400);
        view.seek_scrub(800);
        view.advance(marker + Duration::from_millis(39));
        assert_eq!(view.time(), ChartTimeMs(800));
        assert_eq!(
            view.scrub_audio,
            ScrubAudio::Pending {
                last_submit: marker
            }
        );
        view.advance(marker + Duration::from_millis(40));
        assert_eq!(
            view.scrub_audio,
            ScrubAudio::Submitted {
                at: marker + Duration::from_millis(40)
            },
        );
        assert_eq!(view.transport.start(), Some(ChartTimeMs(800)));
        view.seek_scrub(900);
        assert!(matches!(view.scrub_audio, ScrubAudio::Pending { .. }));
        view.finish_scrub();
        assert_eq!(view.time(), ChartTimeMs(900));
        assert_eq!(view.scrub_audio, ScrubAudio::Idle);
    }

    #[test]
    fn rapid_pause_and_resume_start_a_fresh_judgment_run_at_the_paused_time() {
        let decoded = arco_aff::decode(b"-\ntiming(0,120,4);(1000,2);").unwrap();
        let mut view = ChartView::from_open(None, decoded);
        view.preferences.auto = true;
        let start = Instant::now();
        view.toggle_playback(start);
        view.pending_latency_alignment = true;

        let paused = start + Duration::from_millis(25);
        view.pause(paused);
        assert_eq!(view.time(), ChartTimeMs(25));
        assert_eq!(view.preview().play_start, None);
        assert_eq!(view.track_phase_sample, None);
        assert!(!view.pending_latency_alignment);

        let resumed = paused + Duration::from_millis(1);
        view.advance(resumed);
        assert_eq!(view.time(), ChartTimeMs(25));
        view.toggle_playback(resumed);
        assert_eq!(view.preview().play_start, Some(ChartTimeMs(25)));
        view.advance(resumed + Duration::from_millis(25));
        assert_eq!(view.time(), ChartTimeMs(50));
    }
}
