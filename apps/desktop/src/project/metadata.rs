use std::{
    borrow::Cow,
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{ProjectResult, join_rel, write_if_missing};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Difficulty(usize);

impl Difficulty {
    pub const COUNT: usize = 5;
    pub const FUTURE: Self = Self(2);

    pub const fn new(index: usize) -> Option<Self> {
        if index < Self::COUNT {
            Some(Self(index))
        } else {
            None
        }
    }

    pub const fn index(self) -> usize {
        self.0
    }

    pub fn label(self) -> &'static str {
        ["Past", "Present", "Future", "Beyond", "Eternal"][self.0]
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct VideoBackgroundMetadata {
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub offset_ms: i32,
    pub opacity: f32,
    pub darken: f32,
    pub r#loop: bool,
    pub follow_rate: bool,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

impl Default for VideoBackgroundMetadata {
    fn default() -> Self {
        Self {
            enabled: false,
            path: None,
            offset_ms: 0,
            opacity: 1.0,
            darken: 0.0,
            r#loop: false,
            follow_rate: true,
            extra: BTreeMap::new(),
        }
    }
}

impl VideoBackgroundMetadata {
    pub fn sanitized(mut self) -> Self {
        self.opacity = if self.opacity.is_finite() {
            self.opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
        self.darken = if self.darken.is_finite() {
            self.darken.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.path = self
            .path
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty());
        self
    }

    pub fn resolve_path(&self, root: &Path) -> Option<PathBuf> {
        let raw = self.path.as_deref()?.trim();
        if raw.is_empty() {
            return None;
        }
        let candidate = Path::new(raw);
        if candidate.is_absolute() {
            Some(candidate.to_path_buf())
        } else {
            Some(join_rel(root, raw))
        }
    }
}

pub fn encode_project_media_path(root: &Path, path: &Path) -> String {
    let root = dunce::canonicalize(root).unwrap_or_else(|_| dunce::simplified(root).to_path_buf());
    let target =
        dunce::canonicalize(path).unwrap_or_else(|_| dunce::simplified(path).to_path_buf());
    if let Ok(rel) = target.strip_prefix(&root) {
        rel.components()
            .filter_map(|component| match component {
                std::path::Component::Normal(part) => Some(part.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("/")
    } else {
        dunce::simplified(&target).to_string_lossy().into_owned()
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct DifficultyMetadata {
    pub rating: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating_explicit: Option<bool>,
    pub base_bpm: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_background: Option<VideoBackgroundMetadata>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct ProjectMetadata {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub base_bpm: f32,
    pub difficulties: Vec<Option<DifficultyMetadata>>,
    pub last_working_difficulty: usize,
    pub last_working_timing: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_background: Option<VideoBackgroundMetadata>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

impl Default for ProjectMetadata {
    fn default() -> Self {
        Self {
            title: None,
            artist: None,
            base_bpm: 0.0,
            difficulties: vec![None; Difficulty::COUNT],
            last_working_difficulty: Difficulty::FUTURE.index(),
            last_working_timing: 0,
            video_background: None,
            extra: BTreeMap::new(),
        }
    }
}

impl ProjectMetadata {
    pub fn load(root: &Path) -> ProjectResult<Self> {
        let path = root.join("Arcade/Project.arcade");
        if !path.exists() {
            fs::create_dir_all(path.parent().unwrap())?;
            write_if_missing(&path, &serde_json::to_vec(&Self::default())?)?;
        }
        let data = fs::read(&path)?;
        let mut value: Self = serde_json::from_slice(
            data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data),
        )
        .map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} · {error}", path.display()),
            )
        })?;
        value
            .difficulties
            .resize_with(value.difficulties.len().max(Difficulty::COUNT), || None);
        Ok(value)
    }

    pub fn last_difficulty(&self) -> Difficulty {
        Difficulty::new(self.last_working_difficulty).unwrap_or(Difficulty::FUTURE)
    }

    pub fn effective_video_background(
        &self,
        difficulty: Difficulty,
    ) -> Option<VideoBackgroundMetadata> {
        let specific = self
            .difficulties
            .get(difficulty.index())
            .and_then(Option::as_ref)
            .and_then(|entry| entry.video_background.as_ref());
        specific
            .or(self.video_background.as_ref())
            .cloned()
            .map(VideoBackgroundMetadata::sanitized)
    }

    pub fn difficulty_rating_display(&self, difficulty: Difficulty) -> Cow<'_, str> {
        let Some(entry) = self
            .difficulties
            .get(difficulty.index())
            .and_then(Option::as_ref)
        else {
            return difficulty.label().into();
        };
        let Some(text) = entry.rating.as_deref() else {
            return difficulty.label().into();
        };
        let trimmed = text.trim();
        let digits = trimmed.strip_suffix('+').unwrap_or(trimmed);
        if entry.rating_explicit != Some(true)
            && !digits.is_empty()
            && digits.bytes().all(|byte| byte.is_ascii_digit())
        {
            format!("{} {trimmed}", difficulty.label()).into()
        } else {
            text.into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn difficulty_rating_display_defaults_and_preserves_explicit_values() {
        let beyond = Difficulty::new(3).unwrap();
        for (entry, expected) in [
            (Value::Null, "Beyond"),
            (json!({}), "Beyond"),
            (json!({"Rating": " 11+ "}), "Beyond 11+"),
            (
                json!({"Rating": "11", "RatingExplicit": false}),
                "Beyond 11",
            ),
            (json!({"Rating": "", "RatingExplicit": true}), ""),
            (json!({"Rating": "11", "RatingExplicit": true}), "11"),
            (
                json!({"Rating": " Inscribed 11 ", "RatingExplicit": true}),
                " Inscribed 11 ",
            ),
        ] {
            let metadata: ProjectMetadata =
                serde_json::from_value(json!({"Difficulties": [null, null, null, entry]})).unwrap();
            let saved = serde_json::to_value(&metadata).unwrap();
            assert_eq!(
                saved["Difficulties"][3].get("RatingExplicit"),
                entry.get("RatingExplicit")
            );
            let reopened: ProjectMetadata = serde_json::from_value(saved).unwrap();
            assert_eq!(reopened.difficulty_rating_display(beyond), expected);
        }
    }

    #[test]
    fn video_background_metadata_is_optional_and_resolves_difficulty_overrides() {
        let legacy: ProjectMetadata = serde_json::from_value(json!({
            "Title": "Legacy",
            "FutureField": {"ok": true}
        }))
        .unwrap();
        assert!(legacy.video_background.is_none());
        assert!(
            legacy
                .effective_video_background(Difficulty::FUTURE)
                .is_none()
        );
        let serialized = serde_json::to_value(&legacy).unwrap();
        assert!(serialized.get("VideoBackground").is_none());
        assert_eq!(serialized["FutureField"], json!({"ok": true}));

        let with_video: ProjectMetadata = serde_json::from_value(json!({
            "VideoBackground": {
                "Enabled": true,
                "Path": "media/bg.mp4",
                "OffsetMs": -250,
                "Opacity": 1.5,
                "Darken": -0.2,
                "Loop": true,
                "FollowRate": false
            },
            "Difficulties": [
                null,
                null,
                null,
                {
                    "VideoBackground": {
                        "Enabled": true,
                        "Path": "byd_bg.mp4",
                        "OffsetMs": 120,
                        "Opacity": 0.75,
                        "Darken": 0.35,
                        "Loop": false,
                        "FollowRate": true
                    }
                }
            ]
        }))
        .unwrap();
        let ftr = with_video
            .effective_video_background(Difficulty::FUTURE)
            .unwrap();
        assert_eq!(ftr.path.as_deref(), Some("media/bg.mp4"));
        assert_eq!(ftr.offset_ms, -250);
        assert_eq!(ftr.opacity, 1.0);
        assert_eq!(ftr.darken, 0.0);
        assert!(ftr.r#loop);
        assert!(!ftr.follow_rate);

        let byd = with_video
            .effective_video_background(Difficulty::new(3).unwrap())
            .unwrap();
        assert_eq!(byd.path.as_deref(), Some("byd_bg.mp4"));
        assert_eq!(byd.offset_ms, 120);
        assert_eq!(byd.opacity, 0.75);
        assert_eq!(byd.darken, 0.35);
        assert!(!byd.r#loop);
        assert!(byd.follow_rate);

        let root = std::env::temp_dir().join("arco-meta-path-test");
        let _ = fs::create_dir_all(root.join("videos"));
        let sample = root.join("videos/pv.mp4");
        let _ = fs::write(&sample, b"");
        let encoded = encode_project_media_path(&root, &sample);
        assert_eq!(encoded, "videos/pv.mp4");
        let resolved = VideoBackgroundMetadata {
            enabled: true,
            path: Some(encoded),
            ..Default::default()
        }
        .resolve_path(&root)
        .unwrap();
        assert_eq!(
            dunce::canonicalize(resolved).unwrap(),
            dunce::canonicalize(&sample).unwrap()
        );
        let _ = fs::remove_dir_all(&root);
    }
}
