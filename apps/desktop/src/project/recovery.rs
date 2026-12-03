use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use arcade_aff::{DecodedChart, SortMode};
use chrono::Local;

use super::{Document, Project, ProjectResult, read_chart, write_atomic, write_checked};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnapshotKind {
    Autosave,
    Backup,
}

impl SnapshotKind {
    fn directory(self) -> &'static str {
        match self {
            Self::Autosave => "Autosave",
            Self::Backup => "Backup",
        }
    }
}

impl Document {
    pub fn save_bytes(&mut self, bytes: Vec<u8>) -> ProjectResult<()> {
        write_checked(&self.path, &bytes, || {
            if read_chart(&self.path)? != self.original {
                return Err(io::Error::other("磁盘上的谱面已修改"));
            }
            if let Some(project) = &self.project
                && bytes != self.original
            {
                project.write_snapshot(SnapshotKind::Backup, &self.original)?;
            }
            Ok(())
        })?;
        self.original = bytes;
        Ok(())
    }

    pub fn autosave(&self, chart: &arcade_chart::Chart, sort: SortMode) -> ProjectResult<()> {
        if let Some(project) = &self.project {
            project.write_snapshot(SnapshotKind::Autosave, &arcade_aff::encode(chart, sort)?)?;
        }
        Ok(())
    }

    pub fn reload(&self) -> ProjectResult<(Self, DecodedChart)> {
        if let Some(project) = &self.project {
            self.switch(project.difficulty)
        } else {
            Self::open(&self.path)
        }
    }

    pub fn disk_update(&self) -> io::Result<Option<Vec<u8>>> {
        match read_chart(&self.path) {
            Ok(bytes) if bytes == self.original => Ok(None),
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) => Err(error),
        }
    }
}

impl Project {
    pub fn save_position(&mut self, audio_time: i32) -> ProjectResult<()> {
        let difficulty = self.difficulty.index();
        self.update_metadata(|data| {
            data.last_working_difficulty = difficulty;
            data.last_working_timing = audio_time;
        })
    }

    pub fn update_metadata(
        &mut self,
        edit: impl FnOnce(&mut super::ProjectMetadata),
    ) -> ProjectResult<()> {
        let mut data = super::ProjectMetadata::load(&self.root)?;
        edit(&mut data);
        let path = self.root.join("Arcade/Project.arcade");
        write_atomic(&path, &serde_json::to_vec(&data)?)?;
        self.metadata = data;
        Ok(())
    }

    pub fn snapshot(
        &self,
        kind: SnapshotKind,
        index: usize,
    ) -> ProjectResult<(PathBuf, DecodedChart)> {
        let path = self
            .snapshots(kind)?
            .into_iter()
            .nth(index)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "没有对应的恢复快照"))?;
        let chart = arcade_aff::decode(&read_chart(&path)?)?;
        Ok((path, chart))
    }

    fn snapshots(&self, kind: SnapshotKind) -> io::Result<Vec<PathBuf>> {
        let prefix = format!("{}_", self.difficulty.index());
        let mut paths = Vec::new();
        let entries = match fs::read_dir(self.snapshot_dir(kind)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(paths),
            Err(error) => return Err(error),
        };
        for entry in entries {
            let entry = entry?;
            if entry.file_type()?.is_file()
                && entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.starts_with(&prefix) && name.ends_with(".aff"))
            {
                paths.push(entry.path());
            }
        }
        paths.sort_unstable_by(|left, right| right.cmp(left));
        Ok(paths)
    }

    fn write_snapshot(&self, kind: SnapshotKind, bytes: &[u8]) -> io::Result<PathBuf> {
        let dir = self.snapshot_dir(kind);
        fs::create_dir_all(&dir)?;
        let stem = format!(
            "{}_{}",
            self.difficulty.index(),
            Local::now().format("%Y-%m-%d %H-%M-%S")
        );
        for retry in 0.. {
            let basename = if retry == 0 {
                format!("{stem}.aff")
            } else {
                format!("{stem}_{retry:06}.aff")
            };
            let target = dir.join(basename);
            match write_snapshot_new(&target, bytes) {
                Ok(()) => return Ok(target),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        unreachable!()
    }

    fn snapshot_dir(&self, kind: SnapshotKind) -> PathBuf {
        self.root.join("Arcade").join(kind.directory())
    }
}

fn write_snapshot_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    let result = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

#[derive(Default)]
pub struct ExternalWatch {
    last: Option<Observation>,
    reported: bool,
}

#[derive(PartialEq, Eq)]
enum Observation {
    File(Vec<u8>),
    Error(io::ErrorKind, String),
}

pub enum WatchUpdate {
    Changed,
    Unavailable(String),
}

impl ExternalWatch {
    /// A changed file must be observed twice before a reload or notification.
    pub fn probe(&mut self, document: &Document) -> Option<WatchUpdate> {
        let observation = match document.disk_update() {
            Ok(Some(bytes)) => Observation::File(bytes),
            Ok(None) => {
                *self = Self::default();
                return None;
            }
            Err(error) => Observation::Error(error.kind(), error.to_string()),
        };
        if self.last.as_ref() != Some(&observation) {
            self.last = Some(observation);
            self.reported = false;
            return None;
        }
        if self.reported {
            return None;
        }
        self.reported = true;
        Some(match observation {
            Observation::File(_) => WatchUpdate::Changed,
            Observation::Error(_, message) => WatchUpdate::Unavailable(message),
        })
    }
}
