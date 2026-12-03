use std::collections::HashSet;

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

pub struct SceneFrame {
    pub lane_opacity: f32,
    pub lane_widen: f32,
    pub camera_widen: f32,
    pub background_darken: f32,
    pub camera: CameraFrame,
    hidden_groups: HashSet<TimingGroupId>,
}

impl Default for SceneFrame {
    fn default() -> Self {
        Self {
            lane_opacity: 1.0,
            lane_widen: 0.0,
            camera_widen: 0.0,
            background_darken: 0.0,
            camera: CameraFrame::default(),
            hidden_groups: HashSet::new(),
        }
    }
}

impl SceneFrame {
    pub fn is_group_hidden(&self, id: TimingGroupId) -> bool {
        self.hidden_groups.contains(&id)
    }
}

pub(crate) struct SceneTimeline {
    cameras: Vec<Camera>,
    controls: Vec<(Option<TimingGroupId>, SceneControl)>,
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
        Self { cameras, controls }
    }

    pub fn sample(&self, time: ChartTimeMs, frame: &mut SceneFrame) {
        frame.hidden_groups.clear();
        frame.lane_opacity = 1.0;
        frame.lane_widen = 0.0;
        frame.camera_widen = 0.0;
        frame.background_darken = 0.0;
        frame.camera = self.sample_camera(time);
        let mut opacity_base = 1.0;
        let mut darken_base = false;
        for (group, control) in self
            .controls
            .iter()
            .take_while(|(_, cue)| cue.timing <= time)
        {
            let elapsed = elapsed(time, control.timing);
            match control.action {
                SceneAction::HideGroup { enabled } => {
                    if let Some(id) = group {
                        if enabled {
                            frame.hidden_groups.insert(*id);
                        } else {
                            frame.hidden_groups.remove(id);
                        }
                    }
                }
                SceneAction::EnwidenLanes { duration, enabled } => {
                    frame.lane_widen = widen(elapsed, f64::from(duration), enabled)
                }
                SceneAction::EnwidenCamera { duration, enabled } => {
                    frame.camera_widen = widen(elapsed, f64::from(duration), enabled)
                }
                SceneAction::Unknown { .. } => {}
                SceneAction::TrackHide
                | SceneAction::TrackShow
                | SceneAction::TrackDisplay { .. } => {
                    let (target, duration, darken) = match control.action {
                        SceneAction::TrackHide => (0.0, 1000.0, true),
                        SceneAction::TrackShow => (1.0, 1000.0, false),
                        SceneAction::TrackDisplay { duration, value } => (
                            (value % 256) as f32 / 255.0,
                            f64::from(duration) * 1000.0,
                            value < 255,
                        ),
                        _ => unreachable!(),
                    };
                    frame.lane_opacity = (opacity_base
                        + (target - opacity_base) * progress(elapsed, duration))
                    .clamp(0.0, 1.0);
                    if elapsed > duration {
                        opacity_base = target;
                    }
                    let ramp = (1.0 - progress(elapsed, 200.0)).powi(3);
                    frame.background_darken = match (darken_base, darken) {
                        (false, false) => 0.0,
                        (true, true) => 1.0,
                        (false, true) => 1.0 - ramp,
                        (true, false) => ramp,
                    };
                    if elapsed > 200.0 {
                        darken_base = darken;
                    }
                }
            }
        }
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
                f64::from(progress(elapsed, cue.duration.0 as f64))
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
