use crate::ChartTimeMs;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum CameraEase {
    Linear,
    QuadraticIn,
    QuadraticOut,
    Reset,
    Smooth,
    Plugin(crate::PluginKey),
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
    TrackTransition {
        duration: f32,
        value: u8,
        direction: TrackDirection,
        mask: bool,
    },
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum TrackDirection {
    #[default]
    Fade,
    Up,
    Down,
    Left,
    Right,
    In,
    Out,
}

impl TrackDirection {
    pub fn name(self) -> &'static str {
        match self {
            Self::Fade => "fade",
            Self::Up => "up",
            Self::Down => "down",
            Self::Left => "left",
            Self::Right => "right",
            Self::In => "in",
            Self::Out => "out",
        }
    }
    pub fn parse(name: &str) -> Option<Self> {
        [
            Self::Fade,
            Self::Up,
            Self::Down,
            Self::Left,
            Self::Right,
            Self::In,
            Self::Out,
        ]
        .into_iter()
        .find(|d| d.name() == name)
    }
}
