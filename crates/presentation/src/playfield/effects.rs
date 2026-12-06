use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

use arcade_chart::{ArcLineType, ChartTimeMs, EventId, EventKind, GroundLane};
use arcade_playback::SceneFrame;

use super::{
    Preview, Texture, Vertex,
    arcs::{judgment_point, world},
    camera::Camera,
    mesh::{Material, strip},
    track::lane_center,
};

#[derive(Default)]
pub(super) struct JudgmentEffects {
    previous: Option<(ChartTimeMs, ChartTimeMs)>,
    hits: Vec<Hit>,
    lane_hits: Vec<LaneHit>,
    emitters: HashMap<Emitter, EmitterState>,
}

struct LaneHit {
    started: Instant,
    lane: GroundLane,
}

struct Hit {
    started: Instant,
    anchor: [f32; 3],
    sfx: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Emitter {
    Hold(u8),
    PositionedHold(EventId),
    Arc(EventId),
}

struct EmitterState {
    started: Instant,
    last_sample: Instant,
}

impl JudgmentEffects {
    pub fn is_animating(&self) -> bool {
        !self.hits.is_empty() || !self.lane_hits.is_empty() || !self.emitters.is_empty()
    }

    /// TrackBase::flashLane (§6.4): draws luminous vertical lane flashes on ground Tap hits & active Holds.
    pub fn draw_lane_flashes(
        &mut self,
        vertices: &mut Vec<Vertex>,
        preview: &Preview<'_>,
        scene: &SceneFrame,
        frame_time: Option<Instant>,
    ) {
        const FLASH_MS: f32 = 165.0;
        const LANE_HALF_WIDTH: f32 = 2.125;
        const BEAM_DEPTH: f32 = -26.0;
        if !preview.auto_judge {
            return;
        }
        let chart_time = preview.time;
        let hit_start = preview.play_start.map(|start| {
            if let Some((run, last)) = self.previous
                && frame_time.is_some()
                && start == run
                && last <= chart_time
            {
                return last;
            }
            start
        });

        let mut active_lanes: Vec<(GroundLane, f32)> = Vec::new();
        for (location, event) in preview.chart.entries() {
            if location.group.is_some_and(|id| scene.is_group_hidden(id)) {
                continue;
            }
            let no_input = location
                .group
                .and_then(|id| preview.chart.timing_group(id))
                .is_some_and(|group| group.attributes.no_input());
            if no_input {
                continue;
            }
            match &event.kind {
                EventKind::Tap(note) if note.lane.is_valid() => {
                    let age = chart_time.0.saturating_sub(note.timing.0);
                    if hit_start.is_none_or(|start| note.timing < start) || age <= 0 {
                        continue;
                    }
                    if let Some(started) = frame_time {
                        if age <= 150 {
                            self.lane_hits.push(LaneHit {
                                started,
                                lane: note.lane,
                            });
                        }
                    } else if (age as f32) < FLASH_MS {
                        let t = 1.0 - (age as f32 / FLASH_MS);
                        active_lanes.push((note.lane, (t * t) * 0.72));
                    }
                }
                EventKind::Hold(note)
                    if note.lane.is_valid()
                        && note.timing <= chart_time
                        && note.end_timing >= chart_time =>
                {
                    active_lanes.push((note.lane, 0.58));
                }
                _ => {}
            }
        }
        if let Some(now) = frame_time {
            self.lane_hits.retain(|hit| {
                let ms = now.saturating_duration_since(hit.started).as_secs_f32() * 1000.0;
                if ms >= FLASH_MS {
                    return false;
                }
                let t = 1.0 - (ms / FLASH_MS);
                active_lanes.push((hit.lane, (t * t) * 0.72));
                true
            });
        }
        for (lane, alpha) in active_lanes {
            if alpha <= 0.01 {
                continue;
            }
            Material {
                color: [1.0, 1.0, 1.0, alpha],
                ..Material::sprite(Texture::LaneHit)
            }
            .floor(
                vertices,
                strip(lane_center(lane), LANE_HALF_WIDTH),
                [BEAM_DEPTH, 0.0],
                0.022,
            );
        }
    }

    pub fn draw(
        &mut self,
        vertices: &mut Vec<Vertex>,
        camera: &Camera,
        preview: &Preview<'_>,
        scene: &SceneFrame,
        frame_time: Option<Instant>,
        particle: [Option<[f32; 4]>; 2],
    ) {
        let chart_time = preview.time;
        let hit_start = preview.play_start.map(|start| {
            if let Some((run, last)) = self.previous
                && frame_time.is_some()
                && start == run
                && last <= chart_time
            {
                return last;
            }
            start
        });
        if frame_time.is_some() {
            self.previous = preview.play_start.map(|start| (start, chart_time));
        }

        let mut hold_lanes = [false; 6];
        let mut tap = |vertices: &mut Vec<Vertex>, time: ChartTimeMs, anchor, sfx| {
            let age = chart_time.0.saturating_sub(time.0);
            if hit_start.is_none_or(|start| time < start) || age <= 0 {
                return;
            }
            if let Some(started) = frame_time {
                // The source emits once on the judging update, with a 150 ms late window.
                if age <= 150 {
                    self.hits.push(Hit {
                        started,
                        anchor,
                        sfx,
                    });
                }
            } else if age < 500 {
                tap_flash(
                    vertices,
                    camera,
                    anchor,
                    Duration::from_millis(age as u64),
                    sfx,
                );
                pure_popup(vertices, camera, anchor, Duration::from_millis(age as u64));
            }
        };
        for (location, event) in preview.chart.entries() {
            if location.group.is_some_and(|id| scene.is_group_hidden(id)) {
                continue;
            }
            let no_input = location
                .group
                .and_then(|id| preview.chart.timing_group(id))
                .is_some_and(|group| group.attributes.no_input());
            let long = match &event.kind {
                EventKind::Tap(note) if !no_input && note.lane.is_valid() => {
                    tap(
                        vertices,
                        note.timing,
                        [lane_center(note.lane), 0.0, 0.0],
                        false,
                    );
                    None
                }
                EventKind::Flick(note) if !no_input => {
                    tap(
                        vertices,
                        note.timing,
                        super::ground::flick_center(note.position, 0.0),
                        false,
                    );
                    None
                }
                EventKind::Hold(note)
                    if preview.auto_judge
                        && !no_input
                        && note.lane.is_valid()
                        && note.timing <= chart_time
                        && note.end_timing >= chart_time =>
                {
                    let emitter = match note.lane {
                        GroundLane::Number(number) => {
                            if std::mem::replace(&mut hold_lanes[usize::from(number)], true) {
                                continue;
                            }
                            Emitter::Hold(number)
                        }
                        GroundLane::Position(_) => Emitter::PositionedHold(event.id),
                    };
                    Some((emitter, [lane_center(note.lane), 0.0, 0.0]))
                }
                EventKind::Arc(note) => {
                    let spec = &note.spec;
                    let sfx = spec.effect.ends_with("_wav");
                    if !no_input {
                        if spec.is_sized_tap() {
                            let x = (spec.start_position[0] + spec.end_position[0]) * 0.5;
                            tap(
                                vertices,
                                spec.timing,
                                world([x, spec.start_position[1]], 0.0),
                                sfx,
                            );
                        }
                        for child in note.taps() {
                            let coordinates = spec.coordinates_at(spec.fraction_at(child.timing));
                            tap(vertices, child.timing, world(coordinates, 0.0), sfx);
                        }
                    }
                    if preview.auto_judge
                        && spec.line_type == ArcLineType::Normal
                        && preview
                            .timeline
                            .arc_is_judging(event.id, preview.play_start, chart_time)
                    {
                        judgment_point(spec, preview.timeline.scroll(location.group), chart_time)
                            .map(|point| (Emitter::Arc(event.id), point))
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if let Some((emitter, anchor)) = long {
                let seconds = if let Some(now) = frame_time {
                    let state = self.emitters.entry(emitter).or_insert(EmitterState {
                        started: now,
                        last_sample: now,
                    });
                    state.last_sample = now;
                    now.saturating_duration_since(state.started).as_secs_f64()
                } else {
                    0.0
                };
                long_flash(vertices, camera, anchor, seconds, particle);
                if frame_time.is_some() {
                    // Periodic PURE feedback on active Hold / Arc emitters without stacking.
                    let period = 0.24_f64;
                    let phase = seconds % period;
                    pure_popup(vertices, camera, anchor, Duration::from_secs_f64(phase));
                }
            }
        }
        if let Some(now) = frame_time {
            self.emitters.retain(|_, state| state.last_sample == now);
            self.hits.retain(|hit| {
                let age = now.saturating_duration_since(hit.started);
                let alive = tap_flash(vertices, camera, hit.anchor, age, hit.sfx);
                let text_alive = pure_popup(vertices, camera, hit.anchor, age);
                alive || text_alive
            });
        }
    }
}

fn tap_flash(
    vertices: &mut Vec<Vertex>,
    camera: &Camera,
    position: [f32; 3],
    age: Duration,
    sfx: bool,
) -> bool {
    let (texture, columns, rows) = if sfx {
        (Texture::ParticleSfxTap, 6, 5)
    } else {
        (Texture::ParticleNote, 4, 4)
    };
    // TapVFX uses a 60 fps flipbook. The SFX prefab overrides its dimensions
    // and frame count, and both prefabs share the graph's six-unit quad size.
    // Consecutive samples of a 60 Hz clock can round an exact boundary down by one nanosecond.
    let frame = (age.as_nanos() + 1) * 60 / 1_000_000_000;
    if frame >= columns * rows {
        return false;
    }
    let u = (frame % columns) as f32 / columns as f32;
    let v = (frame / columns) as f32 / rows as f32;
    Material {
        uv: [[u, v + 1.0 / rows as f32], [u + 1.0 / columns as f32, v]],
        ..Material::sprite(texture)
    }
    .quad(
        vertices,
        camera.billboard(camera.effect_position(position), 3.0),
    );
    true
}

fn long_flash(
    vertices: &mut Vec<Vertex>,
    camera: &Camera,
    position: [f32; 3],
    elapsed: f64,
    particle: [Option<[f32; 4]>; 2],
) {
    let low = particle[0].unwrap_or([0.4, 0.2, 0.4, 1.0]);
    let high = particle[1].unwrap_or([0.4, 0.2, 0.8, 1.0]);
    let position = camera.effect_position(position);
    // LongVFX has five slots, 0.49 s lifetime and a 10.2/s spawn rate.
    // ArcEffectManager prewarms the emitter by simulating one second on Play.
    let births = (elapsed + 1.0) * 10.2;
    for index in (0..5).rev() {
        let age = (births.fract() + f64::from(index)) as f32 / 10.2;
        if age >= 0.49 {
            continue;
        }
        let seed = (births.floor() as u32).wrapping_sub(index);
        let progress = age / 0.49;
        let angle =
            (19.0 + 38.0 * sample(seed, 4) + age * (-386.0 + 684.0 * sample(seed, 5))).to_radians();
        let radius = 15.0 * 0.028 * progress;
        let point = camera.plane_offset(position, [radius * angle.cos(), radius * angle.sin()]);
        let size = (170.0 + 36.0 * sample(seed, 7)) * (1.0 - progress) + 23.0 * progress;
        let diversity = [0.1, 0.1, 0.1, 0.5];
        let color = std::array::from_fn(|axis| {
            let start = low[axis] + diversity[axis] * (2.0 * sample(seed, axis as u32) - 1.0);
            (start + (high[axis] - start) * progress).clamp(0.0, 1.0)
        });
        Material {
            color,
            ..Material::sprite(Texture::ParticleArc)
        }
        .quad(vertices, camera.billboard(point, size * 0.014));
    }
}

fn pure_popup(
    vertices: &mut Vec<Vertex>,
    camera: &Camera,
    position: [f32; 3],
    age: Duration,
) -> bool {
    const TOTAL_MS: f32 = 265.0;
    let ms = age.as_secs_f32() * 1000.0;
    if ms >= TOTAL_MS {
        return false;
    }
    let t = (ms / TOTAL_MS).clamp(0.0, 1.0);
    // Crisp pop-in (0..55 ms), clean hold, smooth fade-out (165..265 ms).
    let pop = if ms < 55.0 {
        let p = ms / 55.0;
        0.82 + 0.24 * (1.0 - (1.0 - p).powi(2))
    } else if ms < 105.0 {
        1.06 - 0.06 * ((ms - 55.0) / 50.0)
    } else {
        1.0
    };
    let alpha = if ms < 165.0 {
        1.0
    } else {
        (1.0 - (ms - 165.0) / (TOTAL_MS - 165.0)).clamp(0.0, 1.0)
    };
    let rise = 0.95 + 0.72 * (1.0 - (1.0 - t).powi(2));
    let effect = camera.effect_position(position);
    let center = camera.plane_offset(effect, [0.0, rise]);
    let half_w = 1.28 * pop;
    let half_h = half_w * (108.0 / 114.0);
    let quad = [[-1.0, -1.0], [-1.0, 1.0], [1.0, 1.0], [1.0, -1.0]]
        .map(|[x, y]| camera.plane_offset(center, [x * half_w, y * half_h]));
    Material {
        color: [1.0, 1.0, 1.0, alpha],
        ..Material::sprite(Texture::HitPure)
    }
    .quad(vertices, quad);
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
