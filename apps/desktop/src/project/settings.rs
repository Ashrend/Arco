use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use arcade_aff::SortMode;
use serde::{Deserialize, Serialize};

use super::{ProjectResult, write_atomic};

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub fn dark(self, system_dark: bool) -> bool {
        self == Self::Dark || self == Self::System && system_dark
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Preferences {
    pub appearance: Appearance,
    pub ui_locale: String,
    pub pin_properties: bool,
    pub pin_timing: bool,
    pub vsync: bool,
    pub antialiasing: bool,
    pub sharpen: bool,
    pub mica: bool,
    pub ui_motion: bool,
    pub agreed_user_agreement_version: u32,
    pub screen_resolution: String,
    pub fullscreen: bool,
    pub target_frame_rate: i32,
    pub velocity: u32,
    pub undo_buffer_size: usize,
    pub playback_sync: bool,
    pub auto: bool,
    pub global_audio_offset: i32,
    pub chart_sort_mode: u8,
    pub skin_folder: Option<PathBuf>,
    pub selected_side: String,
    pub selected_note: Option<String>,
    pub selected_theme: Option<String>,
    pub selected_background: Option<String>,
    pub external_background: Option<PathBuf>,
    pub music_volume: u8,
    pub effect_volume: u8,
    pub grid_x: String,
    pub grid_y: String,
    pub hotkeys: BTreeMap<String, String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            appearance: Appearance::System,
            ui_locale: "zh_cn".into(),
            pin_properties: false,
            pin_timing: false,
            vsync: true,
            antialiasing: false,
            sharpen: false,
            mica: false,
            ui_motion: true,
            agreed_user_agreement_version: 0,
            screen_resolution: "1280x720".into(),
            fullscreen: false,
            target_frame_rate: -1,
            velocity: 30,
            undo_buffer_size: 200,
            playback_sync: false,
            auto: false,
            global_audio_offset: 0,
            chart_sort_mode: 0,
            skin_folder: None,
            selected_side: String::new(),
            selected_note: None,
            selected_theme: None,
            selected_background: None,
            external_background: None,
            music_volume: 70,
            effect_volume: 0,
            grid_x: "-0.5>1.5/0.25".into(),
            grid_y: "0>1/0.2;0.5".into(),
            hotkeys: BTreeMap::new(),
        }
    }
}

impl Preferences {
    pub fn load(path: &Path) -> ProjectResult<Self> {
        let mut settings: Self = match fs::read(path) {
            Ok(bytes) => {
                serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))?
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(error) => return Err(error.into()),
        };
        settings.velocity = settings.velocity.clamp(30, 195);
        settings.music_volume = settings.music_volume.min(100);
        settings.effect_volume = settings.effect_volume.min(100);
        if parse_resolution(&settings.screen_resolution).is_none() {
            settings.screen_resolution = Self::default().screen_resolution;
        }
        Ok(settings)
    }

    pub fn save(&self, path: &Path) -> ProjectResult<()> {
        fs::create_dir_all(
            path.parent()
                .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?,
        )?;
        write_atomic(path, &serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }

    pub fn resolution(&self) -> [u32; 2] {
        parse_resolution(&self.screen_resolution).unwrap_or([1280, 720])
    }

    pub fn sort(&self) -> SortMode {
        if self.chart_sort_mode == 1 {
            SortMode::Type
        } else {
            SortMode::Timing
        }
    }
}

pub fn config_directory() -> PathBuf {
    std::env::var_os("ARCADE_GO_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            dirs::config_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join("Arcade-Go")
        })
}

pub fn parse_resolution(value: &str) -> Option<[u32; 2]> {
    let (width, height) = value.split_once('x')?;
    let size = [width.parse().ok()?, height.parse().ok()?];
    size.iter()
        .all(|side| (1..=16_384).contains(side))
        .then_some(size)
}
