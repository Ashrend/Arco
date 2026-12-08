use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    thread::{self, JoinHandle},
    time::SystemTime,
};

use arco_aff::{DecodedChart, SortMode};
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
        self.original_stamp = write_checked(&self.path, &bytes, || {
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

    pub fn reload(&self) -> ProjectResult<(Self, DecodedChart)> {
        if let Some(project) = &self.project {
            self.switch(project.difficulty)
        } else {
            Self::open(&self.path)
        }
    }

    fn disk_update(&self, stamp: Option<DiskStamp>) -> io::Result<Option<Vec<u8>>> {
        if stamp.is_some() && stamp == self.original_stamp {
            return Ok(None);
        }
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
        let mut data = super::ProjectMetadata::load_mode(&self.root, self.arcade_compat_mode)?;
        edit(&mut data);
        let dir = self.data_dir();
        fs::create_dir_all(&dir)?;
        let path = dir.join("Project.arcade");
        write_atomic(&path, &serde_json::to_vec(&data)?)?;
        let native = self.root.join("project.arco/Project.arcade");
        if self.arcade_compat_mode && native.exists() {
            write_atomic(&native, &serde_json::to_vec(&data)?)?;
        }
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
        let chart = arco_aff::decode(&read_chart(&path)?)?;
        Ok((path, chart))
    }

    fn snapshots(&self, kind: SnapshotKind) -> io::Result<Vec<PathBuf>> {
        let prefix = format!("{}_", self.difficulty.index());
        let mut paths = Vec::new();
        for dir in [self.root.join("project.arco"), self.root.join("Arcade")] {
            let entries = match fs::read_dir(dir.join(kind.directory())) {
                Ok(entries) => entries,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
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
        }
        paths.sort_unstable_by(|left, right| right.file_name().cmp(&left.file_name()));
        Ok(paths)
    }

    pub(crate) fn start_autosave(
        &self,
        chart: &arco_chart::Chart,
        sort: SortMode,
        revision: u64,
    ) -> io::Result<AutosaveJob> {
        let dir = self.snapshot_dir(SnapshotKind::Autosave);
        let difficulty = self.difficulty;
        let chart = chart.clone();
        let worker = thread::Builder::new()
            .name("AFF autosave".into())
            .spawn(move || {
                let bytes = arco_aff::encode(&chart, sort).map_err(|error| error.to_string())?;
                publish_autosave(&dir, difficulty, &bytes).map_err(|error| error.to_string())?;
                Ok(())
            })?;
        Ok(AutosaveJob {
            revision: Some(revision),
            worker,
        })
    }

    fn write_snapshot(&self, kind: SnapshotKind, bytes: &[u8]) -> io::Result<PathBuf> {
        write_snapshot(&self.snapshot_dir(kind), self.difficulty, bytes)
    }

    fn snapshot_dir(&self, kind: SnapshotKind) -> PathBuf {
        self.data_dir().join(kind.directory())
    }
}

pub(crate) struct AutosaveJob {
    pub revision: Option<u64>,
    worker: JoinHandle<Result<(), String>>,
}

impl AutosaveJob {
    pub fn is_finished(&self) -> bool {
        self.worker.is_finished()
    }

    pub fn finish(self) -> Result<Option<u64>, String> {
        self.worker
            .join()
            .map_err(|_| "自动保存线程异常退出".to_owned())??;
        Ok(self.revision)
    }
}

fn publish_autosave(dir: &Path, difficulty: super::Difficulty, bytes: &[u8]) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    fs::create_dir_all(dir)?;
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!(
        "{}_{}_{:010}_{serial:020}.aff",
        difficulty.index(),
        Local::now().format("%Y-%m-%d %H-%M-%S%.9f"),
        std::process::id()
    ));
    // Publish the final .aff only after the background write and sync complete.
    write_atomic(&path, bytes)
}
fn write_snapshot(dir: &Path, difficulty: super::Difficulty, bytes: &[u8]) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let stem = format!(
        "{}_{}",
        difficulty.index(),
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct DiskStamp {
    modified: SystemTime,
    len: u64,
}

impl DiskStamp {
    pub(super) fn read(path: &Path) -> io::Result<Self> {
        fs::metadata(path)
            .and_then(Self::from_metadata)
            .map_err(|error| io::Error::new(error.kind(), format!("{} · {error}", path.display())))
    }

    pub(super) fn from_metadata(metadata: fs::Metadata) -> io::Result<Self> {
        Ok(Self {
            modified: metadata.modified()?,
            len: metadata.len(),
        })
    }
}

#[derive(Default)]
pub struct ExternalWatch {
    sampled_stamp: Option<DiskStamp>,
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
        let stamp = DiskStamp::read(&document.path);
        match stamp {
            Ok(stamp) if Some(stamp) == document.original_stamp => {
                *self = Self::default();
                return None;
            }
            Ok(stamp) if Some(stamp) == self.sampled_stamp => {}
            stamp => {
                self.sampled_stamp = None;
                let observation = match stamp.and_then(|stamp| {
                    let update = document.disk_update(Some(stamp))?;
                    self.sampled_stamp = Some(stamp);
                    Ok(update)
                }) {
                    Ok(Some(bytes)) => Some(Observation::File(bytes)),
                    Ok(None) => None,
                    Err(error) => Some(Observation::Error(error.kind(), error.to_string())),
                };
                if self.last != observation {
                    self.last = observation;
                    self.reported = false;
                    return None;
                }
            }
        }
        if self.reported {
            return None;
        }
        let update = match self.last.as_ref()? {
            Observation::File(_) => WatchUpdate::Changed,
            Observation::Error(_, message) => WatchUpdate::Unavailable(message.clone()),
        };
        self.reported = true;
        Some(update)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watch_reads_only_when_metadata_changes_and_debounces_the_result() {
        let path = std::env::temp_dir().join(format!("arco-watch-{}.aff", std::process::id()));
        let original = super::super::NEW_CHART;
        fs::write(&path, original).unwrap();
        let (mut document, _) = Document::open(&path).unwrap();
        let initial_stamp = document.original_stamp.unwrap();
        let mut watch = ExternalWatch::default();
        assert!(watch.probe(&document).is_none());

        let mut changed = original.to_vec();
        changed[12] = b'1';
        fs::write(&path, &changed).unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(initial_stamp.modified))
            .unwrap();
        assert_eq!(
            DiskStamp::read(&path).unwrap().modified,
            initial_stamp.modified
        );
        assert!(document.disk_update(Some(initial_stamp)).unwrap().is_none());
        assert!(watch.probe(&document).is_none());

        changed.extend_from_slice(
            b"
",
        );
        fs::write(&path, &changed).unwrap();
        assert!(watch.probe(&document).is_none());
        assert!(matches!(watch.probe(&document), Some(WatchUpdate::Changed)));
        assert!(watch.probe(&document).is_none());

        fs::write(&path, original).unwrap();
        assert!(watch.probe(&document).is_none());
        document.save_bytes(changed).unwrap();
        assert!(watch.probe(&document).is_none());
        assert!(watch.probe(&document).is_none());
        fs::remove_file(path).unwrap();
    }
}
