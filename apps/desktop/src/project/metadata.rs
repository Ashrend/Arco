use std::{collections::BTreeMap, fs, io, path::Path};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{ProjectResult, write_if_missing};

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

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct DifficultyMetadata {
    pub rating: Option<String>,
    pub base_bpm: f32,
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
            extra: BTreeMap::new(),
        }
    }
}

impl ProjectMetadata {
    #[cfg(test)]
    pub fn load(root: &Path) -> ProjectResult<Self> {
        Self::load_mode(root, false)
    }

    pub fn load_mode(root: &Path, compat: bool) -> ProjectResult<Self> {
        let native = root.join("project.arco/Project.arcade");
        let legacy = root.join("Arcade/Project.arcade");
        let path = if native.exists() {
            native
        } else if legacy.exists() {
            legacy
        } else {
            root.join(if compat { "Arcade" } else { "project.arco" })
                .join("Project.arcade")
        };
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
}
