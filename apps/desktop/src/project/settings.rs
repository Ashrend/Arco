use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use arco_aff::SortMode;
use arco_presentation::playfield::SpectrumStyle;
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

/// Zero requests the automatic size. Both sizes are in PCM frames, across all channels.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, rename_all = "PascalCase")]
pub struct AudioOutputSettings {
    pub api: Option<String>,
    pub driver: Option<String>,
    pub device_frames: u32,
    pub input_frames: u32,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub enum SpectrumFrequency {
    #[default]
    LeftToRight,
    Centered,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct SpectrumPreferences {
    pub enabled: bool,
    pub hide_in_playback: bool,
    pub frequency: SpectrumFrequency,
    pub floor_db: f32,
    pub gain_db: f32,
    pub opacity: f32,
}

impl Default for SpectrumPreferences {
    fn default() -> Self {
        let style = SpectrumStyle::default();
        Self {
            enabled: false,
            hide_in_playback: true,
            frequency: SpectrumFrequency::LeftToRight,
            floor_db: style.floor_db,
            gain_db: style.gain_db,
            opacity: style.opacity,
        }
    }
}

impl SpectrumPreferences {
    pub const FLOOR: [f32; 2] = [-84., -42.];
    pub const GAIN: [f32; 2] = [-12., 18.];
    pub const OPACITY: [f32; 2] = [0.15, 0.95];

    pub fn style(self) -> SpectrumStyle {
        SpectrumStyle {
            centered: self.frequency == SpectrumFrequency::Centered,
            floor_db: self.floor_db,
            gain_db: self.gain_db,
            opacity: self.opacity,
        }
    }
}

impl AudioOutputSettings {
    pub const FRAME_RANGE: std::ops::RangeInclusive<u32> = 32..=16_384;

    pub fn api_label(&self, locale: arco_presentation::ui::FontLocale) -> String {
        match (&self.api, &self.driver) {
            (Some(api), Some(driver)) => format!("{api} · {driver}"),
            (Some(api), None) => api.clone(),
            (None, _) => arco_presentation::ui::i18n::Text::SystemDefault
                .get(locale)
                .into(),
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Preferences {
    pub arcade_compat_mode: bool,
    pub appearance: Appearance,
    #[serde(with = "locale_tag")]
    pub ui_locale: arco_presentation::ui::FontLocale,
    pub pin_properties: bool,
    pub properties_pos: Option<[f32; 2]>,
    pub properties_scale: f32,
    pub vsync: bool,
    pub antialiasing: bool,
    pub sharpen: bool,
    pub mica: bool,
    pub ui_motion: bool,
    pub performance_monitor: bool,
    pub agreed_user_agreement_version: u32,
    pub screen_resolution: String,
    pub fullscreen: bool,
    pub target_frame_rate: i32,
    pub velocity: u32,
    pub undo_buffer_size: usize,
    pub arc_node_editing: bool,
    pub arc_node_time_tolerance_ms: u32,
    pub arc_node_position_tolerance: f32,
    pub playback_sync: bool,
    pub force_audio_sync: bool,
    pub auto_audio_latency: bool,
    pub audio_output: AudioOutputSettings,
    pub spectrum: SpectrumPreferences,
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
    pub agent_permission_mode: String,
    pub mcp_port: u16,
    pub mcp_auto_start: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            arcade_compat_mode: false,
            appearance: Appearance::System,
            ui_locale: Default::default(),
            pin_properties: false,
            properties_pos: None,
            properties_scale: 1.0,
            vsync: true,
            antialiasing: false,
            sharpen: false,
            mica: false,
            ui_motion: true,
            performance_monitor: false,
            agreed_user_agreement_version: 0,
            screen_resolution: "1280x720".into(),
            fullscreen: false,
            target_frame_rate: -1,
            velocity: 30,
            undo_buffer_size: 200,
            arc_node_editing: true,
            arc_node_time_tolerance_ms: 5,
            arc_node_position_tolerance: 0.02,
            playback_sync: false,
            force_audio_sync: false,
            auto_audio_latency: true,
            audio_output: AudioOutputSettings::default(),
            spectrum: SpectrumPreferences::default(),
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
            agent_permission_mode: arco_protocol::AgentPermissionMode::ProposeOnly
                .as_str()
                .into(),
            mcp_port: 31742,
            mcp_auto_start: false,
        }
    }
}

impl Preferences {
    pub const PROPERTIES_SCALE: [f32; 2] = [0.65, 1.60];

    pub fn load(path: &Path) -> ProjectResult<Self> {
        let mut settings: Self = match fs::read(config_read_path(path)) {
            Ok(bytes) => {
                serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))?
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Self::default(),
            Err(error) => return Err(error.into()),
        };
        settings.velocity = settings.velocity.clamp(30, 195);
        let [min, max] = Self::PROPERTIES_SCALE;
        settings.properties_scale = settings.properties_scale.clamp(min, max);
        settings.arc_node_time_tolerance_ms = settings.arc_node_time_tolerance_ms.min(50);
        settings.arc_node_position_tolerance = settings.arc_node_position_tolerance.clamp(0., 0.5);
        settings.music_volume = settings.music_volume.min(100);
        settings.effect_volume = settings.effect_volume.min(100);
        for (value, [min, max]) in [
            (&mut settings.spectrum.opacity, SpectrumPreferences::OPACITY),
            (&mut settings.spectrum.floor_db, SpectrumPreferences::FLOOR),
            (&mut settings.spectrum.gain_db, SpectrumPreferences::GAIN),
        ] {
            *value = value.clamp(min, max);
        }
        for frames in [
            &mut settings.audio_output.device_frames,
            &mut settings.audio_output.input_frames,
        ] {
            if *frames != 0 {
                *frames = (*frames).clamp(
                    *AudioOutputSettings::FRAME_RANGE.start(),
                    *AudioOutputSettings::FRAME_RANGE.end(),
                );
            }
        }
        if parse_resolution(&settings.screen_resolution).is_none() {
            settings.screen_resolution = Self::default().screen_resolution;
        }
        if settings.mcp_port < 1024 {
            settings.mcp_port = Self::default().mcp_port;
        }
        settings.skin_folder = settings
            .skin_folder
            .map(|path| dunce::simplified(&path).to_path_buf());
        settings.external_background = settings
            .external_background
            .map(|path| dunce::simplified(&path).to_path_buf());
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

    pub fn agent_permission(&self) -> arco_protocol::AgentPermissionMode {
        self.agent_permission_mode
            .parse()
            .unwrap_or(arco_protocol::AgentPermissionMode::ProposeOnly)
    }
}

/// Retain per-file fallback after the first save creates the new directory.
pub(crate) fn config_read_path(path: &Path) -> PathBuf {
    if matches!(path.try_exists(), Ok(false))
        && let Some(dir) = path
            .parent()
            .filter(|dir| dir.file_name().is_some_and(|name| name == "Arco"))
        && let Some(name) = path.file_name()
    {
        let legacy = dir.with_file_name("Arcade-Go").join(name);
        if legacy.exists() {
            return legacy;
        }
    }
    path.to_path_buf()
}

pub fn config_directory() -> PathBuf {
    std::env::var_os("ARCO_CONFIG_DIR")
        .or_else(|| std::env::var_os("ARCADE_GO_CONFIG_DIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            dirs::config_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join("Arco")
        })
}

pub fn parse_resolution(value: &str) -> Option<[u32; 2]> {
    let (width, height) = value.split_once('x')?;
    let size = [width.parse().ok()?, height.parse().ok()?];
    size.iter()
        .all(|side| (1..=16_384).contains(side))
        .then_some(size)
}

mod locale_tag {
    use arco_presentation::ui::FontLocale;
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(locale: &FontLocale, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(locale.tag())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<FontLocale, D::Error> {
        String::deserialize(deserializer).map(|s| FontLocale::from_tag(&s))
    }
}
#[cfg(test)]
mod locale_tests {
    use super::*;
    use arco_presentation::ui::FontLocale;
    #[test]
    fn old_preferences_default_to_chinese_and_all_locales_round_trip() {
        let mut prefs: Preferences = serde_json::from_str("{}").unwrap();
        assert_eq!(prefs.ui_locale, FontLocale::ZhCn);
        for language in FontLocale::ALL {
            prefs.ui_locale = language;
            let json = serde_json::to_value(&prefs).unwrap();
            assert_eq!(json["UiLocale"], language.tag());
            assert_eq!(
                serde_json::from_value::<Preferences>(json)
                    .unwrap()
                    .ui_locale,
                language
            );
        }
    }
}
