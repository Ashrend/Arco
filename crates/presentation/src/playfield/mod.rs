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

pub use arcs::SfxMesh;
pub use camera::{CameraMode, CameraRig, Viewport};
pub use spectrum::{
    SPECTRUM_BLOCK_ROWS, SpectrumLayer, SpectrumSpan, SpectrumStyle, TrackSpectrum, spectrum_block,
};
pub use track::{TrackHit, TrackStyle};
pub use wall::WallHit;
pub use wall::parse_grid;

use arcade_chart::{Chart, ChartTimeMs, EventId, TimingGroupId};
use arcade_editor::{DraftPreview, GroundPoint, Pointer};
use arcade_playback::{BeatLine, SceneFrame, Timeline};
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
}

impl GuideAxis {
    /// The world axis the quad is measured across.
    pub(super) fn across(self) -> Option<usize> {
        match self {
            Self::None => None,
            Self::Lane | Self::WallLane => Some(0),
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
}

pub struct PlayfieldFrame<'a> {
    pub viewport: Viewport,
    /// Column-major world-to-clip transform with WebGPU depth in [0, 1].
    pub view_projection: [[f32; 4]; 4],
    /// Ordered triangle list with linear RGB and straight alpha.
    pub vertices: &'a [Vertex],
    pub spectrum: Option<TrackSpectrum<'a>>,
    pub track_hit: Option<TrackHit>,
    pub track_time: Option<ChartTimeMs>,
    pub note_hit: Option<NoteHit>,
    pub wall_hit: Option<WallHit>,
}

#[derive(Default)]
pub struct NoteSkin {
    /// `startColor` per arc color index. `FUN_01175160` interpolates from here toward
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
        // ArcTimingManager.ShouldTryRender applies LostDelay even to noinput notes.
        end >= self.time
            || ((!self.auto_judge || no_input) && self.time.0.saturating_sub(end.0) <= 120)
    }
}

#[derive(Default)]
pub struct Playfield {
    vertices: Vec<Vertex>,
    ground_foreground: Vec<Vertex>,
    arcs: arcs::ArcGeometry,
    beat_lines: Vec<BeatLine>,
    track_beats: Vec<f32>,
    camera_tilt: CameraTilt,
    long_flashes: flash::LongFlashes,
    judgment_effects: effects::JudgmentEffects,
    scene: SceneFrame,
    pub side: SkinSide,
    pub track: TrackStyle,
    pub camera_mode: CameraMode,
    /// 0.0 uses the upstream Arcade-Plus rig, 1.0 the Arcaea native rig. The editor
    /// viewport sits at 0.0 and fullscreen playback at 1.0; the desktop app animates
    /// it across the transition so the track does not pop.
    pub camera_rig_mix: f32,
    pub wall_time: Option<ChartTimeMs>,
    pub wall_follows_track: bool,
    pub hide_track_cursor: bool,
    pub show_cover: bool,
    pub note_skin: NoteSkin,
    pub grid_x: Option<Vec<f32>>,
    pub grid_y: Option<Vec<f32>>,
    pub spectrum: Option<SpectrumLayer>,
    spectrum_spans: Vec<SpectrumSpan>,
}

impl Playfield {
    /// Builds the standard four-lane view. The pointer uses physical window pixels.
    pub fn prepare_frame(
        &mut self,
        viewport: Viewport,
        pointer: Option<[f64; 2]>,
    ) -> PlayfieldFrame<'_> {
        self.build_frame(viewport, pointer, None, None)
    }

    pub fn prepare_preview(
        &mut self,
        viewport: Viewport,
        pointer: Option<[f64; 2]>,
        preview: Preview<'_>,
    ) -> PlayfieldFrame<'_> {
        self.build_frame(viewport, pointer, Some(preview), None)
    }

    /// Advances camera easing once per rendered frame. Pointer queries reuse that camera.
    pub fn render_preview(
        &mut self,
        viewport: Viewport,
        pointer: Option<[f64; 2]>,
        preview: Preview<'_>,
        now: Instant,
    ) -> PlayfieldFrame<'_> {
        self.build_frame(viewport, pointer, Some(preview), Some(now))
    }

    pub fn camera_is_settling(&self) -> bool {
        self.camera_mode == CameraMode::Gameplay && self.camera_tilt.amount != 0.0
    }

    pub fn has_judgment_animation(&self) -> bool {
        self.long_flashes.active || self.judgment_effects.is_animating()
    }

    pub fn reset_judgment_animation(&mut self) {
        self.long_flashes = Default::default();
        self.judgment_effects = Default::default();
    }

    fn build_frame(
        &mut self,
        viewport: Viewport,
        pointer: Option<[f64; 2]>,
        preview: Option<Preview<'_>>,
        frame_time: Option<Instant>,
    ) -> PlayfieldFrame<'_> {
        let mut track = self.track;
        let mut pose = Default::default();
        self.track_beats.clear();
        if let Some(preview) = &preview {
            preview.timeline.sample_scene(preview.time, &mut self.scene);
            track.opacity *= self.scene.lane_opacity;
            track.lane_widen = self.scene.lane_widen;
            track.camera_widen = self.scene.camera_widen;
            track.background_darken = self.scene.background_darken;
            pose = self.scene.camera;
            let audio_offset = preview.chart.audio_offset.0;
            preview.timeline.scroll(None).track_beat_lines(
                preview.time,
                ChartTimeMs(audio_offset.saturating_neg()),
                ChartTimeMs(preview.timeline.end().0.saturating_add(audio_offset)),
                &mut self.track_beats,
            );
            if let Some(now) = frame_time {
                let judgment_x = if self.camera_mode == CameraMode::Gameplay
                    && pose.is_reset
                    && preview.auto_judge
                    && preview.play_start.is_some()
                {
                    arcs::judgment_x(preview, &self.scene)
                } else {
                    0.0
                };
                let rig = CameraRig::of_mix(self.camera_rig_mix);
                self.camera_tilt
                    .update(now, self.camera_mode, rig, pose.is_reset, judgment_x);
            }
        }
        let tilt = if preview.is_some() {
            self.camera_tilt.amount
        } else {
            0.0
        };
        let camera = Camera::new(
            viewport,
            self.camera_mode,
            f64::from(self.camera_rig_mix.clamp(0.0, 1.0)),
            pose,
            track.camera_widen,
            tilt,
        );
        let ray = pointer.and_then(|point| camera.ray_at(point));
        let track_hit = ray.and_then(|ray| track::hit(ray, track));

        let mut cursor = track_hit;
        let mut track_time = None;
        let mut wall_hit = None;
        self.vertices.clear();
        let spectrum = preview.as_ref().and(frame_time).and(self.spectrum.as_ref());
        let after_surface = if spectrum.is_some() {
            track::draw_surface(&mut self.vertices, viewport, self.side, track);
            track::draw_expanded_surface(&mut self.vertices, self.side, track);
            let after_surface = self.vertices.len();
            track::draw_guides(&mut self.vertices, track, &self.track_beats);
            track::draw_expanded_dividers(&mut self.vertices, track);
            after_surface
        } else {
            track::draw(
                &mut self.vertices,
                viewport,
                self.side,
                track,
                &self.track_beats,
            );
            0
        };
        if let Some(preview) = preview {
            self.long_flashes.begin_sample(frame_time.is_some());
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
                track::draw_judgment_line(&mut self.vertices, true, track);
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
                    .filter(|line| (line.distance - target_distance).abs() < 5.0);
                let time = snapped.map_or_else(
                    || {
                        scroll.time_at_distance(
                            preview.time,
                            preview.timeline.end(),
                            f64::from(target_distance),
                        )
                    },
                    |line| line.time,
                );
                track_time = Some(time);
                hit.position[2] = -scroll.distance(preview.time, time) as f32;
            }
            if spectrum.is_some() && !self.hide_track_cursor {
                track::draw_cursor(&mut self.vertices, track, cursor);
            }
            if spectrum.is_some() {
                track::draw_sky_input(&mut self.vertices, viewport, track);
            }
            self.judgment_effects.draw_lane_flashes(
                &mut self.vertices,
                &preview,
                &self.scene,
                frame_time,
            );
            ground::draw_notes(
                &mut self.vertices,
                &mut self.ground_foreground,
                &preview,
                ground::GroundStyle {
                    side: self.side,
                    camera: self.camera_mode,
                    hold_opacity: self.note_skin.hold_opacity.unwrap_or(1.0),
                },
                &self.scene,
                &mut self.long_flashes,
            );
            self.arcs.clear();
            arcs::draw_notes(
                &mut self.arcs,
                &preview,
                (self.side, &self.note_skin),
                &self.scene,
                &camera,
                &mut self.long_flashes,
            );
            self.arcs.compose(&camera, &mut self.vertices, |vertices| {
                if spectrum.is_none() && !self.hide_track_cursor {
                    track::draw_cursor(vertices, track, cursor);
                }
            });
            if spectrum.is_none() {
                track::draw_sky_input(&mut self.vertices, viewport, track);
            }
            self.judgment_effects.draw(
                &mut self.vertices,
                &camera,
                &preview,
                &self.scene,
                frame_time,
                self.note_skin.particle,
            );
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
            if let Some(time) = wall_time {
                let z = -scroll.distance(preview.time, time) as f32;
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
            track::draw_sky_input(&mut self.vertices, viewport, track);
        }
        if self.show_cover {
            track::draw_cover(&mut self.vertices, viewport);
        }
        PlayfieldFrame {
            viewport,
            view_projection: camera.view_projection(),
            vertices: &self.vertices,
            spectrum: spectrum.map(|layer| TrackSpectrum {
                data: &layer.data,
                generation: layer.generation,
                style: SpectrumStyle {
                    opacity: layer.style.opacity * track.opacity,
                    ..layer.style
                },
                spans: &self.spectrum_spans,
                half_width: track.edge(),
                after_surface,
            }),
            track_hit,
            track_time,
            note_hit: ray.and_then(|ray| picking::nearest(ray, &self.vertices)),
            wall_hit,
        }
    }
}
