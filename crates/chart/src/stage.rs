use crate::{CameraEase, Chart, EventKind, PluginKey, SceneAction, SceneParameter};
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageChannel {
    TrackOpacity,
    LaneWiden,
    CameraWiden,
    BackgroundDarken,
    VideoOpacity,
    VideoDarken,
    Distort,
    Debris,
    Camera,
}

#[derive(Clone, Debug)]
pub struct StageTrack {
    pub channel: StageChannel,
    points: Arc<[[f32; 6]]>,
}

impl StageTrack {
    pub fn new(channel: StageChannel, points: Vec<[f32; 6]>) -> Option<Self> {
        if !(2..=513).contains(&points.len())
            || points
                .iter()
                .flatten()
                .any(|v| !v.is_finite() || v.abs() > 16.)
        {
            return None;
        }
        Some(Self {
            channel,
            points: points.into(),
        })
    }
    pub fn sample(&self, t: f64) -> [f32; 6] {
        let last = self.points.len() - 1;
        let x = t.clamp(0., 1.) * last as f64;
        let i = (x as usize).min(last - 1);
        let f = (x - i as f64) as f32;
        std::array::from_fn(|axis| self.points[i][axis] * (1. - f) + self.points[i + 1][axis] * f)
    }
}

#[derive(Clone, Default, Debug)]
pub struct StageLibrary(Arc<HashMap<PluginKey, StageTrack>>);

impl FromIterator<(PluginKey, StageTrack)> for StageLibrary {
    fn from_iter<T: IntoIterator<Item = (PluginKey, StageTrack)>>(iter: T) -> Self {
        Self(Arc::new(iter.into_iter().collect()))
    }
}

impl StageLibrary {
    pub fn get(&self, key: &PluginKey) -> Option<&StageTrack> {
        self.0.get(key)
    }
}

impl SceneAction {
    pub fn plugin_key(&self) -> Option<PluginKey> {
        if let Self::Unknown { name, .. } = self {
            PluginKey::parse(name)
        } else {
            None
        }
    }
    pub fn plugin_parameters(&self) -> Option<(f64, f32)> {
        let Self::Unknown { parameters, .. } = self else {
            return None;
        };
        let [duration, strength] = parameters.as_slice() else {
            return None;
        };
        let num = |p: &SceneParameter| match p {
            SceneParameter::Integer(v) => Some(*v as f64),
            SceneParameter::Decimal(v) => Some(*v as f64),
            _ => None,
        };
        let duration = num(duration)?;
        let strength = num(strength)?;
        (duration > 0. && duration <= i32::MAX as f64 && strength.abs() <= 10000.)
            .then_some((duration, strength as f32))
    }
}

impl EventKind {
    /// Stage events stored as separate statements in the project companion file.
    pub fn is_stage_extension(&self) -> bool {
        self.stage_key().is_some()
            || matches!(self, Self::SceneControl(c) if matches!(c.action, SceneAction::TrackTransition { .. }))
    }

    pub fn stage_key(&self) -> Option<PluginKey> {
        match self {
            Self::Camera(c) => {
                if let CameraEase::Plugin(key) = c.easing {
                    Some(key)
                } else {
                    None
                }
            }
            Self::SceneControl(c) => c.action.plugin_key(),
            _ => None,
        }
    }
}

impl Chart {
    pub fn stage_library(&self) -> &StageLibrary {
        &self.bindings.1
    }
    pub fn bind_stage(&mut self, library: StageLibrary) -> bool {
        let previous = &self.bindings.1.0;
        if Arc::ptr_eq(previous, &library.0) || (previous.is_empty() && library.0.is_empty()) {
            return false;
        }
        self.bindings.1 = library;
        self.entries()
            .any(|(_, event)| event.kind.stage_key().is_some())
    }
}
