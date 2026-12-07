use std::collections::BTreeMap;

use arcade_chart::{
    Camera, CameraEase, Chart, ChartTimeMs, EventKind, SceneAction, SceneControl, TimingGroupId,
};

#[derive(Clone, Copy, Debug)]
pub struct CameraFrame {
    /// Offsets in the reference Unity world, before the view's X-axis reflection.
    pub translation: [f64; 3],
    pub rotation: [f64; 3],
    pub is_reset: bool,
}

impl Default for CameraFrame {
    fn default() -> Self {
        Self {
            translation: [0.0; 3],
            rotation: [0.0; 3],
            is_reset: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RedlineCue {
    /// Deterministic normalized vertical position in `[0.28, 0.72]` (matching Affdata `300..760 / 1080`).
    pub y: f32,
    /// Elapsed seconds since the redline cue started (`0.0..=duration`).
    pub elapsed: f32,
    /// Total duration of this redline cue in seconds.
    pub duration: f32,
    /// Deterministic per-cue seed for shake phase.
    pub seed: u32,
}

pub struct SceneFrame {
    pub lane_opacity: f32,
    pub lane_widen: f32,
    pub camera_widen: f32,
    pub background_darken: f32,
    /// Normalized vertical expansion of the darken layer.
    pub background_darken_scale: f32,
    /// Normalized opacity of the Arcahv distortion effect.
    pub arcahv_distort: f32,
    /// Normalized opacity of the Arcahv debris effect.
    pub arcahv_debris: f32,
    /// Seconds since the latest debris cue, or zero before the first cue.
    pub arcahv_debris_time: f32,
    /// Redline cues active at the sampled time, in chart order.
    pub redlines: Vec<RedlineCue>,
    pub camera: CameraFrame,
    hidden_groups: Vec<u64>,
    sparse_words: Vec<usize>,
}

impl Default for SceneFrame {
    fn default() -> Self {
        Self {
            lane_opacity: 1.0,
            lane_widen: 0.0,
            camera_widen: 0.0,
            background_darken: 0.0,
            background_darken_scale: 0.0,
            arcahv_distort: 0.0,
            arcahv_debris: 0.0,
            arcahv_debris_time: 0.0,
            redlines: Vec::new(),
            camera: CameraFrame::default(),
            hidden_groups: Vec::new(),
            sparse_words: Vec::new(),
        }
    }
}

impl SceneFrame {
    pub fn is_group_hidden(&self, id: TimingGroupId) -> bool {
        let raw_word = id.raw() / 64;
        let word = if self.sparse_words.is_empty() {
            raw_word
        } else if let Ok(index) = self.sparse_words.binary_search(&raw_word) {
            index
        } else {
            return false;
        };
        self.hidden_groups
            .get(word)
            .is_some_and(|word| word & (1 << (id.raw() % 64)) != 0)
    }
}

#[derive(Default)]
enum FadeEase {
    #[default]
    Linear,
    OutQuad,
    OutCubic,
}

#[derive(Default)]
struct Fade {
    start: f32,
    target: f32,
    timing: ChartTimeMs,
    duration_ms: f64,
    ease: FadeEase,
}

impl Fade {
    fn value_at(&self, time: ChartTimeMs) -> f32 {
        let ratio = progress(elapsed(time, self.timing), self.duration_ms);
        let ratio = match self.ease {
            FadeEase::Linear => ratio,
            FadeEase::OutQuad => 1.0 - (1.0 - ratio).powi(2),
            FadeEase::OutCubic => 1.0 - (1.0 - ratio).powi(3),
        };
        self.start + (self.target - self.start) * ratio
    }

    fn retarget(&mut self, timing: ChartTimeMs, target: f32, duration_ms: f64, ease: FadeEase) {
        *self = Self {
            start: self.value_at(timing),
            target,
            timing,
            duration_ms,
            ease,
        };
    }

    fn retarget_arcahv(&mut self, timing: ChartTimeMs, duration: f32, value: i32) {
        let target = (value as f32 / 255.0).clamp(0.0, 1.0);
        let duration = if duration == 0.0 { 1.0 } else { duration };
        self.retarget(
            timing,
            target,
            f64::from(duration) * 1000.0,
            FadeEase::OutQuad,
        );
    }
}

struct HideTrack {
    word: usize,
    bit: u64,
    cues: Vec<(ChartTimeMs, bool)>,
}

pub(crate) struct SceneTimeline {
    cameras: Vec<Camera>,
    global_controls: Vec<(usize, SceneControl)>,
    hide_groups: Vec<HideTrack>,
    hidden_words: usize,
    sparse_words: Vec<usize>,
}

impl SceneTimeline {
    pub fn new(chart: &Chart) -> Self {
        let mut cameras = Vec::new();
        let mut controls = Vec::new();
        let events = chart.events().iter().map(|event| (None, event)).chain(
            chart
                .timing_groups()
                .iter()
                .flat_map(|group| group.events().iter().map(|event| (Some(group.id), event))),
        );
        for (group, event) in events {
            match &event.kind {
                EventKind::Camera(camera) => cameras.push(camera.clone()),
                EventKind::SceneControl(control) => controls.push((group, control.clone())),
                _ => {}
            }
        }
        cameras.sort_by_key(|camera| camera.timing);
        controls.sort_by_key(|(_, control)| control.timing);
        let mut hide_groups = BTreeMap::<_, Vec<_>>::new();
        let mut global_controls = Vec::new();
        for (index, (group, control)) in controls.into_iter().enumerate() {
            if let SceneAction::HideGroup { enabled } = control.action {
                if let Some(id) = group {
                    hide_groups
                        .entry(id)
                        .or_default()
                        .push((control.timing, enabled));
                }
            } else {
                global_controls.push((index, control));
            }
        }
        let mut hidden_words = hide_groups
            .last_key_value()
            .map_or(0, |(id, _)| id.raw() / 64 + 1);
        let mut sparse_words = Vec::new();
        // Imported IDs and long editing sessions can leave widely spaced groups.
        if hidden_words > hide_groups.len() {
            sparse_words.extend(hide_groups.keys().map(|id| id.raw() / 64));
            sparse_words.dedup();
            hidden_words = sparse_words.len();
        }
        let hide_groups = hide_groups
            .into_iter()
            .map(|(id, cues)| {
                let raw_word = id.raw() / 64;
                HideTrack {
                    word: if sparse_words.is_empty() {
                        raw_word
                    } else {
                        sparse_words.binary_search(&raw_word).unwrap()
                    },
                    bit: 1 << (id.raw() % 64),
                    cues,
                }
            })
            .collect();
        Self {
            cameras,
            global_controls,
            hide_groups,
            hidden_words,
            sparse_words,
        }
    }

    pub fn sample(&self, time: ChartTimeMs, frame: &mut SceneFrame) {
        frame.hidden_groups.resize(self.hidden_words, 0);
        frame.hidden_groups.fill(0);
        frame.sparse_words.clear();
        frame.sparse_words.extend_from_slice(&self.sparse_words);
        for track in &self.hide_groups {
            let after = track.cues.partition_point(|(timing, _)| *timing <= time);
            if after > 0 && track.cues[after - 1].1 {
                frame.hidden_groups[track.word] |= track.bit;
            }
        }
        frame.redlines.clear();
        frame.lane_widen = 0.0;
        frame.camera_widen = 0.0;
        frame.arcahv_debris_time = 0.0;
        frame.camera = self.sample_camera(time);
        let mut opacity = Fade {
            target: 1.0,
            ..Fade::default()
        };
        let mut darken = Fade::default();
        let mut darken_scale = Fade::default();
        let mut distort = Fade::default();
        let mut debris = Fade::default();
        for &(index, ref control) in self
            .global_controls
            .iter()
            .take_while(|(_, cue)| cue.timing <= time)
        {
            let timing = control.timing;
            match control.action {
                SceneAction::HideGroup { .. } => unreachable!(),
                SceneAction::EnwidenLanes { duration, enabled } => {
                    frame.lane_widen = widen(elapsed(time, timing), f64::from(duration), enabled)
                }
                SceneAction::EnwidenCamera { duration, enabled } => {
                    frame.camera_widen = widen(elapsed(time, timing), f64::from(duration), enabled)
                }
                SceneAction::Redline { duration, .. } => {
                    let elapsed = (elapsed(time, timing) / 1000.0) as f32;
                    if elapsed <= duration {
                        let seed = redline_seed(timing, index);
                        let y = 0.28 + (760.0 / 1080.0 - 0.28) * (seed as f32 / u32::MAX as f32);
                        frame.redlines.push(RedlineCue {
                            y,
                            elapsed,
                            duration,
                            seed,
                        });
                    }
                }
                SceneAction::ArcahvDistort { duration, value } => {
                    distort.retarget_arcahv(timing, duration, value);
                }
                SceneAction::ArcahvDebris { duration, value } => {
                    debris.retarget_arcahv(timing, duration, value);
                    frame.arcahv_debris_time = (elapsed(time, timing) / 1000.0) as f32;
                }
                SceneAction::Unknown { .. } => {}
                SceneAction::TrackHide
                | SceneAction::TrackShow
                | SceneAction::TrackDisplay { .. } => {
                    let (value, seconds) = match control.action {
                        SceneAction::TrackHide => (0, 1.0),
                        SceneAction::TrackShow => (255, 1.0),
                        SceneAction::TrackDisplay { duration, value } => (value, duration),
                        _ => unreachable!(),
                    };
                    let seconds = if seconds <= 0.0 { 1.0 } else { seconds };
                    opacity.retarget(
                        timing,
                        (value % 256) as f32 / 255.0,
                        f64::from(seconds) * 1000.0,
                        FadeEase::Linear,
                    );
                    let (target, duration_ms, ease) = if value < 255 {
                        (1.0, 250.0, FadeEase::OutCubic)
                    } else {
                        (0.0, 200.0, FadeEase::Linear)
                    };
                    darken.retarget(timing, target, duration_ms, ease);
                    darken_scale.retarget(timing, target, 250.0, FadeEase::OutCubic);
                }
            }
        }
        frame.lane_opacity = opacity.value_at(time).clamp(0.0, 1.0);
        frame.background_darken = darken.value_at(time);
        frame.background_darken_scale = darken_scale.value_at(time);
        frame.arcahv_distort = distort.value_at(time);
        frame.arcahv_debris = debris.value_at(time);
    }

    fn sample_camera(&self, time: ChartTimeMs) -> CameraFrame {
        let mut frame = CameraFrame::default();
        let end = self.cameras.partition_point(|camera| camera.timing <= time);
        let active = &self.cameras[..end];
        let from = active
            .iter()
            .rposition(|camera| camera.easing == CameraEase::Reset)
            .unwrap_or(0);
        for cue in &active[from..] {
            let elapsed = elapsed(time, cue.timing);
            let fraction = if elapsed <= 0.0 {
                0.0
            } else {
                f64::from(progress(elapsed, cue.duration))
            };
            let ratio = match cue.easing {
                CameraEase::QuadraticIn => fraction.powi(3),
                CameraEase::QuadraticOut => (fraction - 1.0).powi(3) + 1.0,
                CameraEase::Linear | CameraEase::Smooth | CameraEase::Reset => fraction,
            };
            let [x, y, z] = cue.translation.map(f64::from);
            let [rx, ry, rz] = cue.rotation.map(f64::from);
            let move_xyz = [-x, y, z];
            let angles = [-ry, -rx, rz];
            for axis in 0..3 {
                frame.translation[axis] += move_xyz[axis] * ratio / 100.0;
                frame.rotation[axis] += angles[axis] * ratio;
            }
            frame.is_reset = cue.easing == CameraEase::Reset;
        }
        frame
    }
}

fn redline_seed(timing: ChartTimeMs, index: usize) -> u32 {
    // FNV-1a on fixed-width little-endian inputs gives the same phase across seeks and platforms.
    timing
        .0
        .to_le_bytes()
        .into_iter()
        .chain((index as u64).to_le_bytes())
        .fold(0x811c_9dc5u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        })
}

fn elapsed(now: ChartTimeMs, before: ChartTimeMs) -> f64 {
    (i128::from(now.0) - i128::from(before.0)) as f64
}

fn progress(elapsed: f64, duration: f64) -> f32 {
    if duration > 0.0 {
        (elapsed / duration).clamp(0.0, 1.0) as f32
    } else {
        1.0
    }
}

fn widen(elapsed: f64, duration: f64, enabled: bool) -> f32 {
    let ratio = if elapsed <= 0.0 {
        0.0
    } else {
        progress(elapsed, duration)
    };
    if enabled { ratio } else { 1.0 - ratio }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparse_group_ids_share_the_bitmap_and_hide_order_survives_seeks() {
        use crate::Timeline;
        use arcade_chart::TimingGroupAttributes;
        let mut chart = Chart::default();
        let first = chart.push_timing_group(TimingGroupAttributes::default());
        chart.restore_id_watermarks(0, usize::MAX - 1);
        let last = chart.push_timing_group(TimingGroupAttributes::default());
        for (group, time, enabled) in [
            (first, 1, true),
            (last, 2, false),
            (last, 2, true),
            (last, 3, false),
        ] {
            chart
                .push_group_event(
                    group,
                    EventKind::SceneControl(SceneControl {
                        timing: ChartTimeMs(time),
                        action: SceneAction::HideGroup { enabled },
                    }),
                )
                .unwrap();
        }
        let timeline = Timeline::for_aff(&chart);
        let mut frame = SceneFrame::default();
        for (time, expected) in [
            (2, [true, true]),
            (3, [true, false]),
            (0, [false, false]),
            (2, [true, true]),
        ] {
            timeline.sample_scene(ChartTimeMs(time), &mut frame);
            assert_eq!([first, last].map(|id| frame.is_group_hidden(id)), expected);
        }
    }
}
