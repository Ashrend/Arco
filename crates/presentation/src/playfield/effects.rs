use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use arcade_chart::{ChartTimeMs, EventId, EventKind};
use arcade_playback::{IndexedInputHold, IndexedInstantHit, IndexedNormalArc, SceneFrame};
use rustc_hash::{FxHashMap, FxHashSet};

use super::{
    CameraRig, Preview, Texture, Vertex, arcs::judgment_point_for_rig, camera::Camera,
    mesh::Material,
};

#[derive(Default)]
pub(super) struct JudgmentEffects {
    previous: Option<(ChartTimeMs, ChartTimeMs)>,
    hits: Vec<Hit>,
    pure_hits: Vec<PureHit>,
    emitters: HashMap<Emitter, EmitterState>,
    played_emitters: FxHashSet<Emitter>,
    cell_counts: FxHashMap<(i32, i32), u8>,
    long_effects: HashMap<Emitter, LongEffect>,
    candidates: Vec<EffectCandidate>,
}

struct LongEffect {
    timing: (ChartTimeMs, ChartTimeMs),
    anchor: [f32; 3],
}

enum EffectCandidate {
    Instant(IndexedInstantHit),
    Hold(IndexedInputHold),
    Arc(IndexedNormalArc),
}

impl EffectCandidate {
    fn order(&self) -> (usize, usize, usize) {
        match self {
            Self::Instant(hit) => hit.order,
            Self::Hold(hold) => hold.order,
            Self::Arc(arc) => (arc.order.0, arc.order.1, usize::MAX),
        }
    }

    fn group(&self) -> Option<arcade_chart::TimingGroupId> {
        match self {
            Self::Instant(hit) => hit.group,
            Self::Hold(hold) => hold.group,
            Self::Arc(arc) => arc.group,
        }
    }
}

struct Hit {
    started: Instant,
    anchor: [f32; 3],
    sfx: bool,
}

struct PureHit {
    started: Instant,
    anchor: [f32; 3],
    long_note: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Emitter {
    Hold(EventId),
    Arc(i32),
}

struct EmitterState {
    started: Instant,
    last_sample: Instant,
    anchor: [f32; 3],
    stop_at: Option<Instant>,
    prewarm: bool,
}

pub(super) struct EffectContext<'a> {
    pub camera: &'a Camera,
    pub rig: CameraRig,
    pub particle: [Option<[f32; 4]>; 2],
}

impl JudgmentEffects {
    pub fn is_animating(&self) -> bool {
        !self.hits.is_empty() || !self.pure_hits.is_empty() || !self.emitters.is_empty()
    }

    pub fn draw(
        &mut self,
        vertices: &mut Vec<Vertex>,
        ctx: EffectContext<'_>,
        preview: &Preview<'_>,
        scene: &SceneFrame,
        frame_time: Option<Instant>,
        offsets: &[f64],
    ) {
        let EffectContext {
            camera,
            rig,
            particle,
        } = ctx;
        let chart_time = preview.time;
        let playing = preview.play_start.is_some();
        let continuous = preview.play_start.is_some_and(|start| {
            self.previous.is_some_and(|(run, last)| {
                frame_time.is_some() && start == run && last <= chart_time
            })
        });
        let previous_time = self.previous.map(|(_, last)| last);
        let hit_start = preview.play_start.map(|start| {
            if continuous {
                previous_time.unwrap_or(start)
            } else {
                start
            }
        });
        if frame_time.is_some() {
            if !playing || !continuous {
                self.pure_hits.clear();
            }
            if !continuous {
                self.emitters.clear();
                self.played_emitters.clear();
            }
            self.previous = preview.play_start.map(|start| (start, chart_time));
        }

        self.cell_counts.clear();
        let cell_counts = &mut self.cell_counts;
        let hits = &mut self.hits;
        let pure_hits = &mut self.pure_hits;
        let long_effects = &mut self.long_effects;
        let mut tap = |vertices: &mut Vec<Vertex>,
                       pure_hits: &mut Vec<PureHit>,
                       cell_counts: &mut FxHashMap<(i32, i32), u8>,
                       time: ChartTimeMs,
                       anchor,
                       sfx| {
            let age = chart_time.0.saturating_sub(time.0);
            if hit_start.is_none_or(|start| time < start) || age <= 0 {
                return;
            }
            if let Some(started) = frame_time {
                // The source emits once on the judging update, with a 150 ms late window.
                if age <= 150 {
                    hits.push(Hit {
                        started,
                        anchor,
                        sfx,
                    });
                    if playing {
                        spawn_pure(pure_hits, cell_counts, started, anchor, false);
                    }
                }
            } else if age < 500 {
                tap_flash(
                    vertices,
                    camera,
                    rig,
                    anchor,
                    Duration::from_millis(age as u64),
                    sfx,
                );
                pure_popup(
                    vertices,
                    camera,
                    anchor,
                    Duration::from_millis(age as u64),
                    false,
                );
            }
        };
        let density = preview.chart.timing_point_density_factor;
        let timeline = preview.timeline;
        let render = timeline.render_index();
        self.candidates.clear();
        if let Some(start) = hit_start {
            let max_age = if frame_time.is_some() { 150 } else { 499 };
            let since = start.max(ChartTimeMs(chart_time.0.saturating_sub(max_age)));
            self.candidates.extend(
                render
                    .judge
                    .instant_hits(since, chart_time)
                    .iter()
                    .copied()
                    .map(EffectCandidate::Instant),
            );
        }
        if preview.auto_judge {
            self.candidates.extend(
                render
                    .judge
                    .active_holds(chart_time)
                    .copied()
                    .map(EffectCandidate::Hold),
            );
            self.candidates.extend(
                render
                    .judge
                    .normal_arcs
                    .active(chart_time)
                    .copied()
                    .map(EffectCandidate::Arc),
            );
        }
        // Hit popups share cell quotas and equal-time long-note emitters follow chart order.
        self.candidates.sort_unstable_by_key(EffectCandidate::order);
        for candidate in &self.candidates {
            if candidate
                .group()
                .is_some_and(|id| scene.is_group_hidden(id))
            {
                continue;
            }
            let group = &render.groups[candidate.order().0];
            let scroll = timeline.scroll_by_slot(group.scroll_slot);
            let (emitter, timing, anchor, no_input) = match candidate {
                EffectCandidate::Instant(hit) => {
                    tap(
                        vertices,
                        pure_hits,
                        cell_counts,
                        hit.timing,
                        hit.anchor,
                        hit.sfx,
                    );
                    continue;
                }
                EffectCandidate::Hold(hold) => (
                    Emitter::Hold(hold.id),
                    (hold.timing, hold.end_timing),
                    hold.anchor,
                    false,
                ),
                EffectCandidate::Arc(arc) => {
                    if !timeline.arc_is_judging(arc.id, preview.play_start, chart_time) {
                        continue;
                    }
                    let events = preview.chart.events_in(group.id).unwrap();
                    let EventKind::Arc(note) = &events[arc.order.1].kind else {
                        unreachable!()
                    };
                    let spec = &note.spec;
                    let Some(anchor) = judgment_point_for_rig(
                        spec,
                        scroll,
                        chart_time,
                        rig,
                        offsets[group.scroll_slot],
                        arc.scroll,
                    ) else {
                        continue;
                    };
                    (
                        Emitter::Arc(spec.color),
                        (spec.timing, spec.end_timing),
                        anchor,
                        arc.no_input,
                    )
                }
            };
            if let (Some(now), Some(previous)) = (frame_time, previous_time)
                && playing
                && continuous
                && !no_input
                && scroll
                    .long_note_judged_between(timing.0, timing.1, previous, chart_time, density)
            {
                spawn_pure(pure_hits, cell_counts, now, anchor, true);
            }
            // One emitter per arc color follows the latest start, then the latest end.
            let state = long_effects
                .entry(emitter)
                .or_insert(LongEffect { timing, anchor });
            if timing >= state.timing {
                *state = LongEffect { timing, anchor };
            }
        }
        for (emitter, LongEffect { anchor, .. }) in long_effects.drain() {
            if let Some(now) = frame_time {
                // ArcLongNoteEffect keeps `played` after its particle system is
                // returned, so a later arc of the same color restarts prewarmed.
                let prewarm = !self.played_emitters.insert(emitter) || !playing;
                let state = self.emitters.entry(emitter).or_insert(EmitterState {
                    started: now,
                    last_sample: now,
                    anchor,
                    stop_at: None,
                    prewarm,
                });
                state.last_sample = now;
                state.anchor = anchor;
                state.stop_at = None;
            } else {
                long_flash(vertices, camera, rig, anchor, (0.0, true), particle);
            }
        }
        if let Some(now) = frame_time {
            self.emitters.retain(|_, state| {
                if state.last_sample != now {
                    // ArcLongNoteEffect keeps emitting for 0.2 s, then pool.Release
                    // stops AND clears its particles (there is no lifetime tail).
                    let stop_at = state
                        .stop_at
                        .get_or_insert(now + Duration::from_millis(200));
                    if rig != CameraRig::Native || now >= *stop_at {
                        return false;
                    }
                }
                let elapsed = now.saturating_duration_since(state.started).as_secs_f64();
                long_flash(
                    vertices,
                    camera,
                    rig,
                    state.anchor,
                    (elapsed, state.prewarm),
                    particle,
                );
                true
            });
            hits.retain(|hit| {
                let age = now.saturating_duration_since(hit.started);
                tap_flash(vertices, camera, rig, hit.anchor, age, hit.sfx)
            });
            pure_hits.retain(|hit| {
                let age = now.saturating_duration_since(hit.started);
                pure_popup(vertices, camera, hit.anchor, age, hit.long_note)
            });
        }
    }
}

fn spawn_pure(
    pure_hits: &mut Vec<PureHit>,
    cell_counts: &mut FxHashMap<(i32, i32), u8>,
    started: Instant,
    anchor: [f32; 3],
    long_note: bool,
) {
    let cell = (
        (anchor[0] * 2.0 + 0.5).floor() as i32,
        (anchor[1] * 2.0 + 0.5).floor() as i32,
    );
    let count = cell_counts.entry(cell).or_insert(0);
    if *count < 10 {
        *count += 1;
        pure_hits.push(PureHit {
            started,
            anchor,
            long_note,
        });
    }
}

fn tap_flash(
    vertices: &mut Vec<Vertex>,
    camera: &Camera,
    rig: CameraRig,
    position: [f32; 3],
    age: Duration,
    sfx: bool,
) -> bool {
    let (texture, columns, rows) = if sfx {
        (Texture::ParticleSfxTap, 6, 5)
    } else {
        (Texture::ParticleNote, 4, 4)
    };
    let frame = match rig {
        // The UV module animates over particle lifetime, not main.duration:
        // Tap lifetime is 0.26 s (duration 0.256), SFX lifetime is 0.48 s.
        CameraRig::Native => {
            let lifetime = if sfx { 480_000_000 } else { 260_000_000 };
            age.as_nanos() * columns * rows / lifetime
        }
        // Arcade-Plus TapVFX uses a 60 fps flipbook.
        CameraRig::ArcadePlus => (age.as_nanos() + 1) * 60 / 1_000_000_000,
    };
    if frame >= columns * rows {
        return false;
    }
    let u = (frame % columns) as f32 / columns as f32;
    let v = (frame / columns) as f32 / rows as f32;
    let half_size = match rig {
        // Affdata `ArcTapNoteEffectComponent.PlayAt`: `size = 25.65 * frustum_h / 40 * aspect_scale`.
        CameraRig::Native => 0.5 * 25.65 * camera.effect_scale(),
        CameraRig::ArcadePlus => 3.0,
    };
    Material {
        uv: [[u, v + 1.0 / rows as f32], [u + 1.0 / columns as f32, v]],
        ..Material::sprite(texture)
    }
    .quad(
        vertices,
        camera.billboard(camera.effect_position(position), half_size),
    );
    true
}

fn long_flash(
    vertices: &mut Vec<Vertex>,
    camera: &Camera,
    rig: CameraRig,
    position: [f32; 3],
    (elapsed, prewarm): (f64, bool),
    particle: [Option<[f32; 4]>; 2],
) {
    let low = particle[0].unwrap_or([0.4, 0.2, 0.4, 1.0]);
    let high = particle[1].unwrap_or([0.4, 0.2, 0.8, 1.0]);
    let position = camera.effect_position(position);
    // Use Affdata `LongNote` ParticleSystem parameters consistently in both editor and
    // preview modes so additive particles do not pile up into a blown-out core in editor view.
    let rate = 10.5_f64;
    let scale_factor = 1.1 * camera.effect_scale();
    let births = (elapsed
        + if prewarm || rig != CameraRig::Native {
            1.0
        } else {
            0.0
        })
        * rate;
    let capacity = 5;
    for index in (0..capacity).rev() {
        if rig == CameraRig::Native && f64::from(index) > births.floor() {
            continue;
        }
        let age = (births.fract() + f64::from(index)) as f32 / rate as f32;
        if age >= 0.49 {
            continue;
        }
        let seed = (births.floor() as u32).wrapping_sub(index);
        let progress = age / 0.49;
        // AlphaLongNote/LongNote VelocityModule.speedModifier = 2.75.
        let vx = (-1.333 + 2.666 * sample(seed, 4)) * scale_factor * 2.75;
        let vy = (-1.3333 + 2.6663 * sample(seed, 5)) * scale_factor * 2.75;
        let point = camera.plane_offset(position, [vx * age, vy * age]);
        let start_size = (18.8 + 1.8 * sample(seed, 7)) * scale_factor;
        let size_curve = 1.0 - (1.0 - 0.1212) * (progress / 0.95).min(1.0);
        let half_size = 0.5 * start_size * size_curve;
        let color = long_particle_color(seed, low, high);
        Material {
            color,
            ..Material::sprite(Texture::ParticleArc)
        }
        .quad(vertices, camera.billboard(point, half_size));
    }
}

fn long_particle_color(seed: u32, low: [f32; 4], high: [f32; 4]) -> [f32; 4] {
    // Affdata ArcLongNoteEffect.RefreshSkin assigns a TwoGradients startColor:
    // one constant end color and one start-color gradient with +/-0.1 RGB.
    // Both gradients have alpha 1. This is sampled at birth, not over lifetime.
    let variation = 0.2 * sample(seed, 0) - 0.1;
    let blend = sample(seed, 1);
    std::array::from_fn(|axis| {
        if axis == 3 {
            1.0
        } else {
            (high[axis] + (low[axis] + variation - high[axis]) * blend).clamp(0.0, 1.0)
        }
    })
}

/// Affdata `ArcHitTypeEffects`: projects the 3D note anchor to 2D screen space, offsets
/// upward by +80 (+110 for long notes) design px, rises +30 design px with cubic ease-out
/// over 0.4 s, and fades linearly over 0.5 s (0.3 s for long notes).
fn pure_popup(
    vertices: &mut Vec<Vertex>,
    camera: &Camera,
    position: [f32; 3],
    age: Duration,
    long_note: bool,
) -> bool {
    let fade_seconds: f32 = if long_note { 0.3 } else { 0.5 };
    let max_seconds = fade_seconds.max(0.4);
    let seconds = age.as_secs_f32();
    if seconds >= max_seconds {
        return false;
    }
    let alpha = (1.0 - seconds / fade_seconds).clamp(0.0, 1.0);
    if alpha <= 0.004 {
        return true;
    }
    let Some([ndc_x, ndc_y]) = camera.world_to_ndc(position) else {
        return true;
    };
    if !(-1.1..=1.1).contains(&ndc_x) || !(-1.1..=1.1).contains(&ndc_y) {
        return true;
    }
    let [design_w, design_h] = camera.viewport().design_resolution();
    let design_w = design_w as f32;
    let design_h = design_h as f32;
    let rise_t = (seconds / 0.4).clamp(0.0, 1.0);
    let rise = 30.0 * (1.0 - (1.0 - rise_t).powi(3));
    let base_offset = if long_note { 110.0 } else { 80.0 };
    let center_x = ndc_x;
    let center_y = ndc_y + (base_offset + rise) * (2.0 / design_h);
    let half_w = 114.0 / design_w;
    let half_h = 108.0 / design_h;
    Material {
        color: [1.0, 1.0, 1.0, alpha],
        screen_space: true,
        ..Material::sprite(Texture::HitPure)
    }
    .quad(
        vertices,
        [
            [center_x - half_w, center_y - half_h, 0.0],
            [center_x - half_w, center_y + half_h, 0.0],
            [center_x + half_w, center_y + half_h, 0.0],
            [center_x + half_w, center_y - half_h, 0.0],
        ],
    );
    true
}

fn sample(index: u32, stream: u32) -> f32 {
    // Keep a particle's variation stable for its entire lifetime, including readbacks.
    let hash = index
        .wrapping_add(stream.wrapping_mul(0x9e37_79b9))
        .wrapping_mul(0x85eb_ca6b);
    let hash = (hash ^ (hash >> 16)).wrapping_mul(0xc2b2_ae35);
    (hash >> 8) as f32 / 16_777_216.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcade_playback::Timeline;

    #[test]
    fn native_long_effects_share_arc_color_keep_overlapping_holds_and_clear_after_grace() {
        let chart = arcade_aff::decode(b"-\ntiming(0,120,4);hold(0,1000,1);hold(100,1000,1);arc(0,1000,0,0,s,1,1,0,none,false);arc(100,900,1,1,s,1,1,0,none,false);")
            .unwrap().chart;
        let timeline = Timeline::for_aff(&chart);
        let scene = SceneFrame::default();
        let camera = Camera::new(
            super::super::Viewport::new([0, 0], [1280, 720]).unwrap(),
            super::super::CameraMode::Gameplay,
            1.0,
            scene.camera,
            0.0,
            0.0,
        );
        let mut effects = JudgmentEffects::default();
        let mut vertices = Vec::new();
        let now = Instant::now();
        for (time, elapsed, expected) in
            [(500, 0, 3), (1100, 20, 3), (1101, 219, 3), (1102, 220, 0)]
        {
            vertices.clear();
            effects.draw(
                &mut vertices,
                EffectContext {
                    camera: &camera,
                    rig: CameraRig::Native,
                    particle: [None; 2],
                },
                &Preview {
                    chart: &chart,
                    timeline: &timeline,
                    time: ChartTimeMs(time),
                    group: None,
                    grid_density: 0.0,
                    selected: &[],
                    draft: None,
                    auto_judge: true,
                    play_start: Some(ChartTimeMs(0)),
                },
                &scene,
                Some(now + Duration::from_millis(elapsed)),
                &[timeline.scroll(None).offset_at(ChartTimeMs(time))],
            );
            assert_eq!(effects.emitters.len(), expected);
            if elapsed == 0 {
                // Each of the three systems starts with Emit(1), without prewarming.
                let particles: Vec<_> = vertices
                    .iter()
                    .filter(|v| v.texture == Texture::ParticleArc)
                    .collect();
                assert_eq!(particles.len(), 18);
                assert!(particles.iter().all(|v| v.color[3] == 1.0));
                assert_eq!(
                    effects.emitters[&Emitter::Arc(0)].anchor[0],
                    arcade_playback::arc_world([1.0, 1.0], 0.0)[0]
                );
            }
        }
    }

    #[test]
    fn arctap_connections_use_the_ground_window_and_auto_snap_uses_the_time_window() {
        use crate::playfield::{Playfield, Viewport};
        let chart = arcade_aff::decode(
            b"-\ntiming(0,100,4);(400,2);\
    timinggroup(){timing(0,100000,4);\
    arc(100,600,0.5,0.5,s,0.7,0.7,0,none,true)[arctap(400)];};",
        )
        .unwrap()
        .chart;
        let timeline = Timeline::for_aff(&chart);
        let mut playfield = Playfield::default();
        let viewport = Viewport::new([0, 0], [1280, 720]).unwrap();
        for (time, connection, tap) in [(200, true, false), (409, false, true), (410, false, false)]
        {
            let frame = playfield.prepare_preview(
                viewport,
                None,
                Preview {
                    chart: &chart,
                    timeline: &timeline,
                    time: ChartTimeMs(time),
                    group: None,
                    grid_density: 0.0,
                    selected: &[],
                    draft: None,
                    auto_judge: true,
                    play_start: None,
                },
            );
            assert_eq!(
                frame
                    .vertices
                    .iter()
                    .any(|v| v.texture == Texture::ArcConnection),
                connection
            );
            assert_eq!(
                frame
                    .vertices
                    .iter()
                    .any(|v| matches!(v.texture, Texture::ArcTap(_))),
                tap
            );
        }
    }
}
