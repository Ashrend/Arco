use crate::ChartTimeMs;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum CameraEase {
    Linear,
    QuadraticIn,
    QuadraticOut,
    Reset,
    Smooth,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Camera {
    pub timing: ChartTimeMs,
    pub translation: [f32; 3],
    pub rotation: [f32; 3],
    pub easing: CameraEase,
    /// Transition duration in milliseconds, including fractional milliseconds.
    pub duration: f64,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum SceneParameter {
    Integer(i32),
    Decimal(f32),
    Word(String),
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum SceneAction {
    TrackHide,
    TrackShow,
    TrackDisplay {
        duration: f32,
        value: i32,
    },
    HideGroup {
        enabled: bool,
    },
    EnwidenCamera {
        duration: f32,
        enabled: bool,
    },
    EnwidenLanes {
        duration: f32,
        enabled: bool,
    },
    Redline {
        /// Visible duration in seconds.
        duration: f32,
        value: i32,
    },
    ArcahvDistort {
        /// Fade duration in seconds.
        duration: f32,
        value: i32,
    },
    ArcahvDebris {
        /// Fade duration in seconds.
        duration: f32,
        value: i32,
    },
    Unknown {
        name: String,
        parameters: Vec<SceneParameter>,
    },
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SceneControl {
    pub timing: ChartTimeMs,
    pub action: SceneAction,
}
