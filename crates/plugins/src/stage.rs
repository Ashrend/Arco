use arco_chart::{
    Camera, CameraEase, ChartTimeMs, PluginKey, SceneAction, SceneParameter, StageChannel,
    StageTrack,
};
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct ControlDef {
    pub name: String,
    #[serde(rename = "displayName")]
    pub display: Option<String>,
    pub channel: String,
    pub points: Vec<f32>,
    pub duration: u32,
    pub strength: f32,
}

#[derive(Deserialize)]
pub(super) struct CameraDef {
    pub name: String,
    #[serde(rename = "displayName")]
    pub display: Option<String>,
    pub points: Vec<[f32; 6]>,
    pub duration: u32,
    pub transform: [f32; 6],
}

pub struct StageType {
    pub key: PluginKey,
    pub label: String,
    pub track: StageTrack,
    duration: u32,
    transform: [f32; 6],
}

impl StageType {
    pub(super) fn control(key: PluginKey, label: String, def: ControlDef) -> Result<Self, String> {
        let channel = match def.channel.as_str() {
            "track_opacity" => StageChannel::TrackOpacity,
            "lane_widen" => StageChannel::LaneWiden,
            "camera_widen" => StageChannel::CameraWiden,
            "background_darken" => StageChannel::BackgroundDarken,
            "video_opacity" => StageChannel::VideoOpacity,
            "video_darken" => StageChannel::VideoDarken,
            "distort" => StageChannel::Distort,
            "debris" => StageChannel::Debris,
            _ => return Err(format!("Unknown scene channel: {}", def.channel)),
        };
        Self::build(
            key,
            label,
            channel,
            def.duration,
            [def.strength; 6],
            def.points.into_iter().map(|v| [v; 6]).collect(),
        )
    }

    pub(super) fn camera(key: PluginKey, label: String, def: CameraDef) -> Result<Self, String> {
        Self::build(
            key,
            label,
            StageChannel::Camera,
            def.duration,
            def.transform,
            def.points,
        )
    }

    fn build(
        key: PluginKey,
        label: String,
        channel: StageChannel,
        duration: u32,
        transform: [f32; 6],
        points: Vec<[f32; 6]>,
    ) -> Result<Self, String> {
        if duration == 0
            || duration > i32::MAX as u32
            || transform.iter().any(|v| !v.is_finite() || v.abs() > 10000.)
        {
            return Err(format!("Invalid duration or scale for {label}"));
        }
        let track = StageTrack::new(channel, points)
            .ok_or_else(|| format!("Invalid stage samples for {label}"))?;
        Ok(Self {
            key,
            label,
            track,
            duration,
            transform,
        })
    }

    pub fn scene_action(&self) -> SceneAction {
        SceneAction::Unknown {
            name: self.key.as_str().to_owned(),
            parameters: vec![
                SceneParameter::Integer(self.duration as i32),
                SceneParameter::Decimal(self.transform[0]),
            ],
        }
    }
    pub fn camera_event(&self, timing: ChartTimeMs) -> Camera {
        let [x, y, z, rx, ry, rz] = self.transform;
        Camera {
            timing,
            translation: [x, y, z],
            rotation: [rx, ry, rz],
            easing: CameraEase::Plugin(self.key),
            duration: f64::from(self.duration),
        }
    }
}

pub(super) fn read_script(item: &mlua::Table, camera: bool) -> mlua::Result<super::Definition> {
    let sample: mlua::Function = item.raw_get("sample")?;
    let name = item.raw_get("name")?;
    let display = item.raw_get("displayName")?;
    let duration = item.raw_get("duration")?;
    let phases = (0..=256).map(|i| f64::from(i) / 256.);
    if camera {
        let points = phases
            .map(|t| {
                let values: mlua::MultiValue = sample.call(t)?;
                if values.len() != 1 && values.len() != 6 {
                    return Err(mlua::Error::runtime(
                        "camera sample must return one or six numbers",
                    ));
                }
                let mut point = [0.; 6];
                for (i, v) in values.iter().enumerate() {
                    point[i] = v
                        .as_number()
                        .or_else(|| v.as_integer().map(|n| n as f64))
                        .ok_or_else(|| mlua::Error::runtime("Expected numeric camera sample"))?
                        as f32;
                }
                Ok(if values.len() == 1 {
                    [point[0]; 6]
                } else {
                    point
                })
            })
            .collect::<mlua::Result<_>>()?;
        Ok(super::Definition::Camera(CameraDef {
            name,
            display,
            duration,
            transform: item.raw_get("transform")?,
            points,
        }))
    } else {
        let points = phases
            .map(|t| sample.call::<f32>(t))
            .collect::<mlua::Result<_>>()?;
        Ok(super::Definition::SceneControl(ControlDef {
            name,
            display,
            duration,
            channel: item.raw_get("channel")?,
            strength: item.raw_get("strength")?,
            points,
        }))
    }
}
