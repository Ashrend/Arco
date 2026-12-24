mod arcs;
mod camera;
mod effects;
mod flash;
mod ground;
mod mesh;
mod picking;
mod spectrum;
mod track;
mod wall;

use std::time::Instant;

pub use arcs::{ArcTapInstance, ArcTapModelVertex, SfxMesh, arc_tap_box_model};
pub use camera::{CameraMode, CameraRig, Viewport};
pub use spectrum::{
    SPECTRUM_BLOCK_ROWS, SpectrumLayer, SpectrumSpan, SpectrumStyle, TrackSpectrum, spectrum_block,
};
pub use track::{TrackHit, TrackStyle, VideoBackgroundStyle};
pub use wall::WallHit;
pub use wall::parse_grid;

use arco_chart::{ArcLineType, Chart, ChartTimeMs, EventId, EventKind, TimingGroupId};
use arco_editor::{ArcEnd, DraftPreview, GroundPoint, Pointer};
use arco_playback::{BeatLine, RedlineCue, SceneFrame, Timeline};
use camera::{Camera, CameraTilt};

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum SkinSide {
    #[default]
    Light,
    Conflict,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Texture {
    Solid,
    Background(SkinSide),
    VideoBackground,
    Cover,
    BackgroundDarken,
    Track(SkinSide),
    ExtraLane(SkinSide),
    CriticalLine,
    ExtraCriticalLine,
    Divider,
    LaneHit,
    SkyInputLine,
    SkyInputLabel,
    Tap(SkinSide),
    Hold(SkinSide, bool),
    Flick,
    Bar,
    ArcBody(bool),
    TraceBodyGold,
    ArcTap(SkinSide),
    SfxArcTap(SkinSide, bool),
    ArcCap,
    ArcBackCap,
    ApproachArrow,
    ArcConnection,
    ArcShadow,
    ArcTapShadow,
    SfxArcTapShadow,
    HeightIndicator,
    ParticleNote,
    ParticleSfxTap,
    ParticleArc,
    HitPure,
    HitFar,
    HitLost,
    Redline,
    ArcahvDistort,
    ArcahvDebris,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NoteHit {
    pub id: EventId,
    pub parent_arc: Option<EventId>,
}

/// Which world axes a thin quad runs along and is measured across.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum GuideAxis {
    #[default]
    None,
    /// A ground line running along Z, measured across X.
    Lane,
    /// A ground line running along X, measured across Z.
    Beat,
    /// A wall line running along Y, measured across X.
    WallLane,
    /// A wall line running along X, measured across Y.
    WallBeat,
    /// The left play-area boundary, measured across X.
    WallBoundaryLeft,
    /// The right play-area boundary, measured across X.
    WallBoundaryRight,
}

impl GuideAxis {
    /// The world axis the quad is measured across.
    pub(super) fn across(self) -> Option<usize> {
        match self {
            Self::None => None,
            Self::Lane | Self::WallLane | Self::WallBoundaryLeft | Self::WallBoundaryRight => {
                Some(0)
            }
            Self::WallBeat => Some(1),
            Self::Beat => Some(2),
        }
    }
}

/// The minimum physical pixel coverage of a thin quad, empty for ordinary geometry.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Guide {
    pub axis: GuideAxis,
    /// Signed world-space distance from the guide center.
    pub offset: f32,
    /// Smallest half-width in physical pixels.
    pub minimum: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
    pub uv: [f32; 2],
    pub texture: Texture,
    pub screen_space: bool,
    /// Set on quads that must keep a minimum width on screen.
    pub guide: Guide,
    pub note: Option<NoteHit>,
    pub selected: bool,
    /// First vertex of the triangle pair emitted by Material::quad.
    pub quad_start: bool,
}

#[derive(Clone, Copy, Default)]
pub struct StaticTraceLayers {
    pub shadow: usize,
    pub shadow_start: usize,
    pub body_start: usize,
    pub body_end: usize,
    pub head: usize,
    pub head_start: usize,
}

pub struct TraceRun {
    pub first: u32,
    pub count: u32,
    pub static_mesh: bool,
}

#[derive(Clone, Copy)]
pub struct ArcBodySplit {
    pub vertex: usize,
    pub static_before: u32,
}

#[repr(C)]
pub struct StaticTraceGroupState {
    pub now_offset: [f32; 2],
    pub hidden: u32,
    pub _pad: u32,
}

#[derive(Clone, Copy)]
pub struct StaticTraceFrame<'a> {
    pub data: &'a arco_playback::StaticTraceData,
    pub groups: &'a [StaticTraceGroupState],
    pub now_ms: i32,
    pub side: SkinSide,
    pub void_color: [f32; 4],
    pub normal_palette: [[[f32; 4]; 4]; 2],
    pub layers: StaticTraceLayers,
    pub arc_body_splits: &'a [ArcBodySplit],
    /// Trace index and two IEEE-754 depth words, in transparent draw order.
    pub ordered: &'a [[u32; 3]],
    pub shadow_runs: &'a [TraceRun],
    pub head_runs: &'a [TraceRun],
    pub excluded: &'a [u32],
    pub judgment: &'a [u32],
    pub visible_slopes: &'a [u32],
}

#[derive(Clone, Copy)]
pub struct ArcTapBatch<'a> {
    pub side: SkinSide,
    /// Draw both model runs before this vertex, after the connection layer.
    pub before_vertex: usize,
    /// SFX models precede ordinary ArcTaps in the same order as the CPU mesh.
    pub sfx_count: usize,
    pub instances: &'a [ArcTapInstance],
    pub sfx_model: &'a SfxMesh,
}

#[derive(Clone, Copy)]
pub struct NoteQuad {
    pub corners: [[f32; 3]; 4],
    pub color: [f32; 4],
    pub texture: Texture,
}

#[derive(Clone, Copy)]
pub struct NoteQuadBatch<'a> {
    pub before_vertex: usize,
    pub primary: &'a [NoteQuad],
    pub secondary: &'a [NoteQuad],
}

pub struct PlayfieldFrame<'a> {
    pub viewport: Viewport,
    pub side: SkinSide,
    /// Column-major world-to-clip transform with WebGPU depth in [0, 1].
    pub view_projection: [[f32; 4]; 4],
    /// Ordered triangle list with linear RGB and straight alpha.
    pub vertices: &'a [Vertex],
    pub spectrum: Option<TrackSpectrum<'a>>,
    pub static_traces: Option<StaticTraceFrame<'a>>,
    pub arc_taps: Option<ArcTapBatch<'a>>,
    pub ground_notes: Option<NoteQuadBatch<'a>>,
    pub tap_shadows: Option<NoteQuadBatch<'a>>,
    pub connections: Option<NoteQuadBatch<'a>>,
    pub back_caps: Option<NoteQuadBatch<'a>>,
    pub heights: Option<NoteQuadBatch<'a>>,
    pub front_caps: Option<NoteQuadBatch<'a>>,
    /// Animated judgment emits all tap flashes before the popup run; readbacks may alternate them.
    pub grouped_judgments: bool,
    pub track_hit: Option<TrackHit>,
    pub track_time: Option<ChartTimeMs>,
    pub note_hit: Option<NoteHit>,
    pub hit_point: Option<[f64; 3]>,
    pub arc_end: Option<ArcEnd>,
    pub wide_lanes: bool,
    pub wall_hit: Option<WallHit>,
}

#[derive(Default)]
pub struct NoteSkin {
    pub plugin_colors: std::collections::HashMap<arco_chart::PluginKey, [[f32; 4]; 2]>,
    pub side: Option<SkinSide>,
    /// Starting color per arc color index. Interpolate from here toward
    /// `arc_end` by the segment's brightness, and a segment at the arc center renders
    /// as `arc_start` unchanged.
    pub arc_start: [Option<[f32; 4]>; 4],
    /// `endColor` per arc color index.
    pub arc_end: [Option<[f32; 4]>; 4],
    pub void: Option<[f32; 4]>,
    pub designant: Option<[f32; 4]>,
    pub tap_designant: Option<[f32; 4]>,
    pub connection: Option<[f32; 4]>,
    pub particle: [Option<[f32; 4]>; 2],
    pub hold_opacity: Option<f32>,
    pub sfx_model: Option<SfxMesh>,
}

impl PlayfieldFrame<'_> {
    pub fn pointer_target(&self) -> Pointer {
        Pointer {
            ground: self
                .track_hit
                .zip(self.track_time)
                .map(|(hit, time)| GroundPoint {
                    time,
                    lane: hit.lane,
                }),
            coordinates: self.wall_hit.map(|hit| hit.coordinates),
            note: self.note_hit.map(|hit| hit.id),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Preview<'a> {
    /// Committed events in the same order as the timeline's render index.
    pub chart: &'a Chart,
    pub timeline: &'a Timeline,
    pub time: ChartTimeMs,
    pub group: Option<TimingGroupId>,
    pub grid_density: f32,
    pub selected: &'a [EventId],
    pub draft: Option<DraftPreview<'a>>,
    /// Whether input notes are automatically judged, including while scrubbing.
    pub auto_judge: bool,
    /// Start of the current uninterrupted visual playback, if playing.
    pub play_start: Option<ChartTimeMs>,
}

impl Preview<'_> {
    fn note_visible(&self, end: ChartTimeMs, no_input: bool) -> bool {
        // Apply the lost delay even to `noinput` notes.
        end >= self.time
            || ((!self.auto_judge || no_input) && self.time.0.saturating_sub(end.0) <= 120)
    }
}

#[derive(Default)]
struct SkyInputPulse {
    value: Option<f32>,
    origin: Option<Instant>,
    last_frame: Option<Instant>,
}

impl SkyInputPulse {
    const LOW_ALPHA: f32 = 200.0 / 255.0;
    const RETURN_SECONDS: f32 = 0.5;

    /// Pulse sky input alpha between `200/255` and `1.0` at period
    /// `120 / max(50, |bpm|)` (0.3 rise / 0.7 fall) while playing, returning smoothly to 1.0.
    fn update(&mut self, now: Instant, playing: bool, bpm: f64) -> f32 {
        let current = self.value.unwrap_or(1.0);
        let dt = self.last_frame.replace(now).map_or(0.0, |prev| {
            now.saturating_duration_since(prev).as_secs_f32().min(0.1)
        });
        let next = if playing {
            let start = *self.origin.get_or_insert(now);
            let elapsed = now.saturating_duration_since(start).as_secs_f32();
            let clamped_bpm = (bpm.abs() as f32).max(50.0);
            let period = 120.0 / clamped_bpm;
            let phase = (elapsed % period) / period;
            if phase < 0.3 {
                Self::LOW_ALPHA + (1.0 - Self::LOW_ALPHA) * (phase / 0.3)
            } else {
                1.0 + (Self::LOW_ALPHA - 1.0) * ((phase - 0.3) / 0.7)
            }
        } else {
            self.origin = None;
            (current + dt / Self::RETURN_SECONDS).min(1.0)
        };
        self.value = Some(next);
        next
    }

    fn current(&self) -> f32 {
        self.value.unwrap_or(1.0)
    }
}

#[derive(Default)]
struct NoteScratch {
    offsets: Vec<f64>,
    ground: Vec<arco_playback::IndexedGround>,
    arcs: Vec<arco_playback::ArcCandidate>,
    connections: Vec<arco_playback::ConnectionCandidate>,
    connection_ranges: Vec<std::ops::Range<usize>>,
}

impl NoteScratch {
    fn sample(&mut self, preview: &Preview<'_>) {
        let timeline = preview.timeline;
        self.offsets.clear();
        self.offsets.extend(
            (0..timeline.scroll_count())
                .map(|slot| timeline.scroll_by_slot(slot).offset_at(preview.time)),
        );
        timeline.render_index().connection_candidates(
            &self.offsets,
            &mut self.connection_ranges,
            &mut self.connections,
        );
    }
}

#[derive(Default)]
pub struct Playfield {
    /// Collect CPU stage boundaries for an explicitly sampled probe frame.
    pub profile_prepare: bool,
    vertices: Vec<Vertex>,
    ground_foreground: Vec<Vertex>,
    ground_flicks: Vec<Vertex>,
    ground_quads: [Vec<NoteQuad>; 2],
    ground_flick_quads: Vec<NoteQuad>,
    note_scratch: NoteScratch,
    arcs: arcs::ArcGeometry,
    beat_lines: Vec<BeatLine>,
    track_beats: Vec<f32>,
    camera_tilt: CameraTilt,
    sky_pulse: SkyInputPulse,
    long_flashes: flash::LongFlashes,
    judgment_effects: effects::JudgmentEffects,
    scene: SceneFrame,
    pub side: SkinSide,
    pub track: TrackStyle,
    pub camera_mode: CameraMode,
    /// Use the fixed 65° editor camera at the Arcade-Plus end of the blend.
    pub editor_view: bool,
    /// 0.0 uses the Arcade-Plus end of the blend, 1.0 the Arcaea native camera.
    pub camera_rig_mix: f32,
    pub wall_time: Option<ChartTimeMs>,
    pub wall_follows_track: bool,
    pub drag_wall: Option<(ChartTimeMs, Option<TimingGroupId>)>,
    pub snap_drag_cursor: bool,
    pub hide_track_cursor: bool,
    pub show_cover: bool,
    pub note_skin: NoteSkin,
    pub grid_x: Option<Vec<f32>>,
    pub grid_y: Option<Vec<f32>>,
    pub spectrum: Option<SpectrumLayer>,
    spectrum_spans: Vec<SpectrumSpan>,
    trace_capacity: usize,
    instance_arc_taps: bool,
    instance_note_quads: bool,
    trace_groups: Vec<StaticTraceGroupState>,
    trace_splits: Vec<ArcBodySplit>,
}

impl Playfield {
    /// Enables GPU traces for renders consumed by a compatible PlayfieldPass.
    pub fn set_static_trace_capacity(&mut self, capacity: usize) {
        self.trace_capacity = capacity;
    }

    /// Enables ArcTap model instances for a desktop renderer.
    pub fn set_arc_tap_instancing(&mut self, enabled: bool) {
        self.instance_arc_taps = enabled;
    }

    /// Enables instanced ground notes, ArcTap shadows, and connection quads.
    pub fn set_note_quad_instancing(&mut self, enabled: bool) {
        self.instance_note_quads = enabled;
    }

    /// Builds the standard four-lane view. The pointer uses physical window pixels.
    pub fn prepare_frame(
        &mut self,
        viewport: Viewport,
        pointer: Option<[f64; 2]>,
    ) -> PlayfieldFrame<'_> {
        self.build_frame(viewport, pointer, None, None)
    }

    pub fn prepare_preview<'a>(
        &'a mut self,
        viewport: Viewport,
        pointer: Option<[f64; 2]>,
        preview: Preview<'a>,
    ) -> PlayfieldFrame<'a> {
        self.build_frame(viewport, pointer, Some(preview), None)
    }

    /// Advances camera easing once per rendered frame. Pointer queries reuse that camera.
    pub fn render_preview<'a>(
        &'a mut self,
        viewport: Viewport,
        pointer: Option<[f64; 2]>,
        preview: Preview<'a>,
        now: Instant,
    ) -> PlayfieldFrame<'a> {
        self.build_frame(viewport, pointer, Some(preview), Some(now))
    }

    pub fn camera_is_settling(&self) -> bool {
        self.camera_mode == CameraMode::Gameplay && self.camera_tilt.amount != 0.0
    }

    pub fn has_judgment_animation(&self) -> bool {
        self.long_flashes.active || self.judgment_effects.is_animating()
    }

    /// Number of retained Arc visual states, reported by the desktop performance probe.
    pub fn arc_visual_state_count(&self) -> usize {
        self.long_flashes.arc_count()
    }

    pub fn reset_judgment_animation(&mut self) {
        self.long_flashes = Default::default();
        self.judgment_effects = Default::default();
    }

    fn build_frame<'a>(
        &'a mut self,
        viewport: Viewport,
        pointer: Option<[f64; 2]>,
        preview: Option<Preview<'a>>,
        frame_time: Option<Instant>,
    ) -> PlayfieldFrame<'a> {
        let start = self.profile_prepare.then(Instant::now);
        let mut last = start;
        let mut stage_ms = || {
            last.as_mut().map_or(0.0, |last| {
                let now = Instant::now();
                let ms = (now - *last).as_secs_f64() * 1000.0;
                *last = now;
                ms
            })
        };
        let mut scene_ms = 0.0;
        let mut track = self.track;
        let mut pose = Default::default();
        let rig_mix = self.camera_rig_mix.clamp(0.0, 1.0);
        let rig = CameraRig::of_mix(rig_mix);
        let camera_mode = if self.editor_view && rig_mix > 0.0 {
            CameraMode::Gameplay
        } else {
            self.camera_mode
        };
        self.track_beats.clear();
        let mut sky_pulse = self.sky_pulse.current();
        if let Some(preview) = &preview {
            preview.timeline.sample_scene(preview.time, &mut self.scene);
            self.note_scratch.sample(preview);
            scene_ms = stage_ms();
            track.wipe = self.scene.track_wipe;
            if track.wipe.is_none() {
                track.opacity *= self.scene.lane_opacity;
            }
            if let Some(video) = &mut track.video_background {
                video.opacity += self.scene.video_opacity_offset;
                video.darken += self.scene.video_darken_offset;
            }
            track.lane_widen = self.scene.lane_widen;
            track.camera_widen = self.scene.camera_widen;
            track.background_darken = self.scene.background_darken;
            track.background_darken_scale = self.scene.background_darken_scale;
            track.arcahv_distort = self.scene.arcahv_distort;
            track.arcahv_debris = self.scene.arcahv_debris;
            track.arcahv_debris_time = self.scene.arcahv_debris_time;
            pose = self.scene.camera;
            let audio_offset = preview.chart.audio_offset.0;
            let root_scroll = preview.timeline.scroll(None);
            root_scroll.track_beat_lines(
                preview.time,
                ChartTimeMs(audio_offset.saturating_neg()),
                ChartTimeMs(preview.timeline.end().0.saturating_add(audio_offset)),
                &mut self.track_beats,
            );
            if let Some(now) = frame_time {
                let playing = preview.play_start.is_some();
                sky_pulse = self
                    .sky_pulse
                    .update(now, playing, root_scroll.bpm_at(preview.time));
                let extents = if camera_mode == CameraMode::Gameplay
                    && pose.is_reset
                    && preview.auto_judge
                    && playing
                {
                    let sample = |rig| {
                        arcs::judgment_extents(
                            preview,
                            &self.scene,
                            rig,
                            &self.note_scratch.offsets,
                        )
                    };
                    if rig_mix > 0.0 && rig_mix < 1.0 {
                        let upstream = sample(CameraRig::ArcadePlus);
                        let native = sample(CameraRig::Native);
                        std::array::from_fn(|axis| {
                            upstream[axis] + (native[axis] - upstream[axis]) * rig_mix
                        })
                    } else {
                        sample(rig)
                    }
                } else {
                    [0.0, 0.0]
                };
                self.camera_tilt.update(
                    now,
                    camera_mode,
                    f64::from(rig_mix),
                    pose.is_reset,
                    track.camera_widen,
                    extents,
                );
            }
        }
        let tilt = if preview.is_some() {
            self.camera_tilt.amount
        } else {
            0.0
        };
        let camera = if self.editor_view {
            Camera::editor(
                viewport,
                self.camera_mode,
                f64::from(rig_mix),
                pose,
                track.camera_widen,
                tilt,
            )
        } else {
            Camera::new(
                viewport,
                self.camera_mode,
                f64::from(rig_mix),
                pose,
                track.camera_widen,
                tilt,
            )
        };
        let pick_note = frame_time.is_none();
        let ray = pointer.and_then(|point| camera.ray_at(point));
        let track_hit = ray.and_then(|ray| track::hit(ray, track));

        let mut cursor = track_hit;
        let mut track_time = None;
        let mut wall_hit = None;
        self.vertices.clear();
        let redlines: &[RedlineCue] = if preview.is_some() {
            &self.scene.redlines
        } else {
            &[]
        };
        let spectrum = preview.as_ref().and(frame_time).and(self.spectrum.as_ref());
        let after_surface = if spectrum.is_some() {
            track::draw_surface(
                &mut self.vertices,
                viewport,
                self.side,
                rig,
                track,
                redlines,
            );
            track::draw_expanded_surface(&mut self.vertices, self.side, track);
            let after_surface = self.vertices.len();
            track::draw_dividers(&mut self.vertices, track);
            track::draw_expanded_dividers(&mut self.vertices, track);
            track::draw_judgment_line(&mut self.vertices, true, track);
            track::draw_guides(&mut self.vertices, rig, track, &self.track_beats);
            after_surface
        } else {
            track::draw(
                &mut self.vertices,
                viewport,
                self.side,
                rig,
                track,
                redlines,
                &self.track_beats,
            );
            0
        };
        let mut static_traces = None;
        let mut ground_vertex = 0;
        self.ground_quads.iter_mut().for_each(Vec::clear);
        if let Some(preview) = preview {
            self.long_flashes.begin_sample(preview.time, frame_time);
            self.beat_lines.clear();
            let scroll = preview.timeline.scroll(preview.group);
            scroll.beat_lines(
                preview.time,
                preview.timeline.end(),
                preview.grid_density,
                &mut self.beat_lines,
            );
            ground::draw_grid(&mut self.vertices, track.edge(), &self.beat_lines);
            if let Some(spectrum) = spectrum {
                spectrum.visible_spans(scroll, preview.time, &mut self.spectrum_spans);
            }
            if let Some(hit) = &mut cursor {
                let target_distance = -hit.position[2];
                let snapped = self
                    .beat_lines
                    .iter()
                    .min_by(|a, b| {
                        (a.distance - target_distance)
                            .abs()
                            .total_cmp(&(b.distance - target_distance).abs())
                    })
                    .filter(|line| {
                        self.snap_drag_cursor || (line.distance - target_distance).abs() < 5.0
                    });
                let time = snapped.map_or_else(
                    || {
                        let time = scroll.time_at_distance(
                            preview.time,
                            preview.timeline.end(),
                            f64::from(target_distance),
                        );
                        if self.snap_drag_cursor && preview.grid_density > 0.0 {
                            scroll
                                .edit_grid_times(time, preview.timeline.end(), preview.grid_density)
                                .0
                                .unwrap_or(time)
                        } else {
                            time
                        }
                    },
                    |line| line.time,
                );
                track_time = Some(time);
                hit.position[2] = -scroll.distance(preview.time, time) as f32;
            }
            if spectrum.is_some() && !self.hide_track_cursor {
                track::draw_cursor(&mut self.vertices, track, cursor);
            }
            let default_hold_opacity = 220.0 / 255.0;
            ground_vertex = self.vertices.len();
            let instance_quads = self.instance_note_quads
                && preview.draft.is_none()
                && preview.selected.is_empty()
                && (!pick_note || pointer.is_none());
            let track_ms = stage_ms();
            let note_side = self.note_skin.side.unwrap_or(self.side);
            ground::draw_notes(
                ground::Layers {
                    holds: &mut self.vertices,
                    foreground: &mut self.ground_foreground,
                    flicks: &mut self.ground_flicks,
                    quads: instance_quads.then_some(&mut self.ground_quads),
                    flick_quads: &mut self.ground_flick_quads,
                },
                &preview,
                ground::GroundStyle {
                    side: note_side,
                    camera: camera_mode,
                    rig,
                    hold_opacity: self.note_skin.hold_opacity.unwrap_or(default_hold_opacity),
                },
                &self.scene,
                &mut self.long_flashes,
                &mut self.note_scratch,
            );
            let ground_ms = stage_ms();
            let render = preview.timeline.render_index();
            let data = &render.static_traces;
            let mut gpu_time = i32::try_from(preview.time.0).ok().filter(|_| {
                rig == CameraRig::Native
                    && preview.draft.is_none()
                    && preview.selected.is_empty()
                    && (!pick_note || pointer.is_none())
                    && !data.traces.is_empty()
                    && data.traces.len().max(render.groups.len()) <= self.trace_capacity
                    && self
                        .note_scratch
                        .offsets
                        .iter()
                        .all(|offset| offset.abs() <= f64::from(f32::MAX))
            });
            self.arcs.clear();
            self.arcs.instance_quads = instance_quads;
            self.arcs.instance_taps = self.instance_arc_taps
                && preview.draft.is_none()
                && preview.selected.is_empty()
                && (!pick_note || pointer.is_none());
            if gpu_time.is_some() {
                self.arcs.prepare_traces(data);
            }
            let setup_ms = stage_ms();
            arcs::draw_notes(
                &mut self.arcs,
                &preview,
                (
                    note_side,
                    &self.note_skin,
                    rig,
                    if gpu_time.is_some() {
                        arcs::TracePath::Gpu
                    } else {
                        arcs::TracePath::Cpu
                    },
                ),
                &self.scene,
                &camera,
                &mut self.long_flashes,
                &mut self.note_scratch,
            );
            let arcs_ms = stage_ms();
            if gpu_time.is_some() && !self.arcs.trace_splits(data, &mut self.trace_splits) {
                gpu_time = None;
                arcs::draw_notes(
                    &mut self.arcs,
                    &preview,
                    (
                        note_side,
                        &self.note_skin,
                        rig,
                        arcs::TracePath::RestoreFuture,
                    ),
                    &self.scene,
                    &camera,
                    &mut self.long_flashes,
                    &mut self.note_scratch,
                );
            }
            let splits_ms = stage_ms();
            let layers = self.arcs.compose(
                &camera,
                &mut self.vertices,
                gpu_time.is_some(),
                self.note_skin.sfx_model.as_ref(),
                |vertices| {
                    if spectrum.is_none() && !self.hide_track_cursor {
                        track::draw_cursor(vertices, track, cursor);
                    }
                },
            );
            let compose_ms = stage_ms();
            if let Some(now_ms) = gpu_time {
                self.trace_groups.clear();
                self.trace_groups
                    .extend(render.groups.iter().map(|group| StaticTraceGroupState {
                        now_offset: arco_playback::split_offset(
                            self.note_scratch.offsets[group.scroll_slot] / data.velocity_scale,
                        ),
                        hidden: u32::from(
                            group.id.is_some_and(|id| self.scene.is_group_hidden(id)),
                        ),
                        _pad: 0,
                    }));
                for split in &mut self.trace_splits {
                    split.vertex += layers.body_start;
                }
                static_traces = Some(StaticTraceFrame {
                    data,
                    groups: &self.trace_groups,
                    now_ms,
                    side: note_side,
                    void_color: self.note_skin.void.unwrap_or(arcs::DEFAULT_VOID_COLOR),
                    normal_palette: arcs::normal_palette(&self.note_skin),
                    layers,
                    arc_body_splits: &self.trace_splits,
                    ordered: &self.arcs.ordered,
                    shadow_runs: &self.arcs.shadow_runs,
                    head_runs: &self.arcs.head_runs,
                    excluded: &self.arcs.excluded,
                    judgment: &self.arcs.judgment,
                    visible_slopes: &self.arcs.visible_slopes,
                });
            }
            track::draw_sky_input(&mut self.vertices, viewport, track, sky_pulse);
            let groups_ms = stage_ms();
            self.judgment_effects.draw(
                &mut self.vertices,
                effects::EffectContext {
                    camera: &camera,
                    // Keep particle lifetimes, anchors and sampling stable as the
                    // editor viewport changes camera, including mid-effect reversals.
                    rig: if self.editor_view {
                        CameraRig::Native
                    } else {
                        rig
                    },
                    particle: self.note_skin.particle,
                },
                &preview,
                &self.scene,
                frame_time,
                &self.note_scratch.offsets,
            );
            if self.profile_prepare {
                let effects_ms = stage_ms();
                eprintln!(
                    "prepare time={} scene={scene_ms:.3} track_camera={track_ms:.3} ground={ground_ms:.3} arc_setup={setup_ms:.3} draw_notes={arcs_ms:.3} trace_splits={splits_ms:.3} compose={compose_ms:.3} groups_sky={groups_ms:.3} effects={effects_ms:.3} ms",
                    preview.time.0
                );
            }
            if !preview.selected.is_empty() {
                for vertex in &mut self.vertices {
                    vertex.selected = vertex.note.is_some_and(|note| {
                        preview.selected.contains(&note.id)
                            || note
                                .parent_arc
                                .is_some_and(|parent| preview.selected.contains(&parent))
                    });
                }
            }
            let wall_time = if self.wall_follows_track {
                track_time
            } else {
                self.wall_time
            };
            let wall = self
                .drag_wall
                .map(|(time, group)| (time, preview.timeline.scroll(group)))
                .or_else(|| wall_time.map(|time| (time, scroll)));
            if let Some((time, wall_scroll)) = wall {
                let z = -wall_scroll.distance(preview.time, time) as f32;
                let wall = wall::Wall {
                    depth: z,
                    track,
                    grid: preview.grid_density > 0.,
                    positions: [
                        self.grid_x.as_deref().unwrap_or(&wall::X_GRID),
                        self.grid_y.as_deref().unwrap_or(&wall::Y_GRID),
                    ],
                };
                if !self.wall_follows_track {
                    wall_hit = ray.and_then(|ray| wall.hit(ray));
                }
                wall.draw(&mut self.vertices, wall_hit);
            }
        } else {
            if !self.hide_track_cursor {
                track::draw_cursor(&mut self.vertices, track, cursor);
            }
            track::draw_sky_input(&mut self.vertices, viewport, track, sky_pulse);
        }
        if self.show_cover {
            track::draw_cover(&mut self.vertices, viewport);
        }
        let [tap_shadows, back_caps, heights, front_caps, connections] =
            preview.map_or([None; 5], |_| self.arcs.quad_batches());
        let intersection = ray
            .filter(|_| pick_note)
            .and_then(|ray| picking::nearest(ray, &self.vertices));
        let arc_end = intersection
            .filter(|hit| hit.note.parent_arc.is_none())
            .zip(pointer)
            .zip(preview)
            .and_then(|((hit, pointer), preview)| {
                let note = preview.chart.locate_note(hit.note.id)?;
                let EventKind::Arc(arc) = &note.event.kind else {
                    return None;
                };
                let trimmed = arc.spec.line_type != ArcLineType::Normal
                    || note
                        .location
                        .group
                        .and_then(|id| preview.chart.timing_group(id))
                        .is_some_and(|group| group.attributes.no_input())
                    || (preview.auto_judge
                        && preview.timeline.arc_is_judging(
                            note.event.id,
                            preview.play_start,
                            preview.time,
                        ));
                let first = if trimmed && arc.spec.timing < arc.spec.end_timing {
                    arc.spec.timing.max(preview.time)
                } else {
                    arc.spec.timing
                };
                Some(picking::arc_end(
                    &camera,
                    pointer,
                    hit.point,
                    &arc.spec,
                    preview.timeline.scroll(note.location.group),
                    preview.time,
                    first,
                ))
            });
        PlayfieldFrame {
            viewport,
            side: self.side,
            view_projection: camera.view_projection(),
            vertices: &self.vertices,
            static_traces,
            arc_taps: (preview.is_some() && !self.arcs.tap_instances.is_empty()).then(|| {
                ArcTapBatch {
                    side: self.note_skin.side.unwrap_or(self.side),
                    before_vertex: self.arcs.tap_vertex,
                    sfx_count: self.arcs.sfx_count,
                    instances: &self.arcs.tap_instances,
                    sfx_model: self
                        .note_skin
                        .sfx_model
                        .as_ref()
                        .unwrap_or_else(|| SfxMesh::bundled()),
                }
            }),
            ground_notes: self
                .ground_quads
                .iter()
                .any(|quads| !quads.is_empty())
                .then_some(NoteQuadBatch {
                    before_vertex: ground_vertex,
                    primary: &self.ground_quads[0],
                    secondary: &self.ground_quads[1],
                }),
            tap_shadows,
            back_caps,
            heights,
            front_caps,
            grouped_judgments: frame_time.is_some(),
            connections,
            spectrum: spectrum.map(|layer| TrackSpectrum {
                data: &layer.data,
                generation: layer.generation,
                style: SpectrumStyle {
                    opacity: layer.style.opacity
                        * track.opacity
                        * if track.wipe.is_some() {
                            self.scene.lane_opacity
                        } else {
                            1.
                        },
                    ..layer.style
                },
                spans: &self.spectrum_spans,
                half_width: track.edge(),
                after_surface,
            }),
            track_hit,
            track_time,
            note_hit: intersection.map(|hit| hit.note),
            hit_point: intersection.map(|hit| hit.point),
            arc_end,
            wide_lanes: track.lane_widen > 0.0,
            wall_hit,
        }
    }
}
