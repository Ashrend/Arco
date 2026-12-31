use std::{
    borrow::Cow,
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{ProjectResult, is_write_denied, join_rel, path_error, write_if_missing};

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
        let data = match fs::metadata(&path) {
            Ok(meta) if meta.is_file() => {
                fs::read(&path).map_err(|error| path_error(&path, error))?
            }
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{} · 不是普通文件", path.display()),
                )
                .into());
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(path_error(&path, error).into()),
        };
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

    pub(super) fn initialize_if_missing(&self, root: &Path) -> ProjectResult<()> {
        let dir = root.join("Arcade");
        let path = dir.join("Project.arcade");
        let exists = match path.try_exists() {
            Ok(exists) => exists,
            Err(error) if is_write_denied(&error) => return Ok(()),
            Err(error) => return Err(path_error(&path, error).into()),
        };
        if !exists {
            let bytes = serde_json::to_vec(self)?;
            let result = fs::create_dir_all(&dir).and_then(|()| write_if_missing(&path, &bytes));
            match result {
                Ok(()) => {}
                Err(error) if is_write_denied(&error) => return Ok(()),
                Err(error) => return Err(path_error(&path, error).into()),
            }
        }
        Ok(())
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
