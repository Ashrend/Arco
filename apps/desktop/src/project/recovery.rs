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
    pub fn save_chart(&mut self, chart: &arco_chart::Chart, sort: SortMode) -> ProjectResult<()> {
        let extended = arco_aff::has_extensions(chart)
            || self.layer.original.is_some()
            || chart
                .additional_metadata
                .iter()
                .any(|(key, _)| key == "ArcoFormat");
        let (mut base, overlay) = if extended {
            self.layer.split(chart, sort)?
        } else {
            (arco_aff::encode(chart, sort)?, None)
        };
        // Compare equivalent native charts before writing. Extension-only edits
        // must not change whitespace, line endings or ordering in the source AFF.
        if extended
            && !self.layer.missing_base
            && base != self.original
            && arco_aff::encode(&arco_aff::decode(&self.original)?.chart, sort)? == base
        {
            base = self.original.clone();
        }
        self.publish(base, overlay)?;
        self.layer.remember_native(chart);
        Ok(())
    }

    fn check_files(&self) -> io::Result<()> {
        let side = self.path.with_extension("arco");
        let check = |path: &Path, expected: Option<&[u8]>| match fs::read(path) {
            Ok(bytes) if Some(bytes.as_slice()) == expected => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::NotFound && expected.is_none() => Ok(()),
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Err(io::Error::other(format!(
                "磁盘上的谱面已修改 · {}",
                path.display()
            ))),
        };
        check(
            &self.path,
            (!self.layer.missing_base).then_some(self.original.as_slice()),
        )?;
        check(&side, self.layer.original.as_deref())
    }

    fn publish(&mut self, base: Vec<u8>, overlay: Option<Vec<u8>>) -> ProjectResult<()> {
        self.check_files()?;
        let changed = self.layer.missing_base || base != self.original;
        let side_changed = overlay != self.layer.original;
        if !changed && !side_changed {
            return Ok(());
        }
        let side = self.path.with_extension("arco");
        if let Some(project) = &self.project {
            if let Some(raw) = self.layer.original.as_deref() {
                if self.layer.legacy {
                    project.write_snapshot(SnapshotKind::Backup, raw)?;
                } else {
                    let mut decoded = arco_aff::decode(&self.original)?;
                    let mut previous = super::overrides::Layer::default();
                    previous.original = Some(raw.to_owned());
                    previous.load(&mut decoded)?;
                    project.write_snapshot(
                        SnapshotKind::Backup,
                        &arco_aff::encode(&decoded.chart, SortMode::Timing)?,
                    )?;
                }
            } else if !self.layer.missing_base {
                project.write_snapshot(SnapshotKind::Backup, &self.original)?;
            }
        } else if self.layer.legacy {
            write_snapshot_new(
                &side.with_extension("arco.bak"),
                self.layer.original.as_ref().unwrap(),
            )?;
        }
        // Stage the companion before publishing either file. If the second
        // rename fails, restore the prior AFF while its replacement is ours.
        let mut base_written = false;
        let mut save_base = || {
            self.check_files()?;
            if changed {
                if self.layer.missing_base {
                    write_snapshot_new(&self.path, &base)?;
                } else {
                    write_checked(&self.path, &base, || self.check_files())?;
                }
                base_written = true;
            }
            Ok(())
        };
        let result = if side_changed {
            let bytes = overlay
                .as_deref()
                .ok_or_else(|| io::Error::other("Missing override data"))?;
            write_checked(&side, bytes, save_base).map(|_| ())
        } else {
            save_base()
        };
        if let Err(e) = result {
            if base_written && fs::read(&self.path)? == base {
                if self.layer.missing_base {
                    fs::remove_file(&self.path)?;
                } else {
                    write_atomic(&self.path, &self.original)?;
                }
            }
            return Err(e.into());
        }
        self.original = base;
        self.original_stamp = DiskStamp::read(&self.path).ok();
        self.layer.original = overlay;
        self.layer.stamp = DiskStamp::read(&side).ok();
        self.layer.legacy = false;
        self.layer.missing_base = false;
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
        let mut data = super::ProjectMetadata::load(&self.root)?;
        edit(&mut data);
        let dir = self.data_dir();
        fs::create_dir_all(&dir).map_err(|error| super::path_error(&dir, error))?;
        let path = dir.join("Project.arcade");
        write_atomic(&path, &serde_json::to_vec(&data)?)
            .map_err(|error| super::path_error(&path, error))?;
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
        let chart = super::decode_chart(&path, &read_chart(&path)?)?;
        Ok((path, chart))
    }

    fn snapshots(&self, kind: SnapshotKind) -> io::Result<Vec<PathBuf>> {
        let prefix = format!("{}_", self.difficulty.index());
        let entries = match fs::read_dir(self.snapshot_dir(kind)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut paths = Vec::new();
        for entry in entries {
            let entry = entry?;
            if entry.file_type()?.is_file()
                && entry.file_name().to_str().is_some_and(|name| {
                    name.starts_with(&prefix) && (name.ends_with(".aff") || name.ends_with(".arco"))
                })
            {
                paths.push(entry.path());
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

fn chart_extension(bytes: &[u8]) -> &'static str {
    let extended = bytes
        .split(|b| *b == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
        .take_while(|line| *line != b"-")
        .any(|line| line == b"ArcoFormat:1");
    if extended { "arco" } else { "aff" }
}

fn publish_autosave(dir: &Path, difficulty: super::Difficulty, bytes: &[u8]) -> io::Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    fs::create_dir_all(dir)?;
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    let ext = chart_extension(bytes);
    let path = dir.join(format!(
        "{}_{}_{:010}_{serial:020}.{ext}",
        difficulty.index(),
        Local::now().format("%Y-%m-%d %H-%M-%S%.9f"),
        std::process::id()
    ));
    // Publish the final snapshot only after the background write and sync complete.
    write_atomic(&path, bytes)
}
fn write_snapshot(dir: &Path, difficulty: super::Difficulty, bytes: &[u8]) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let stem = format!(
        "{}_{}",
        difficulty.index(),
        Local::now().format("%Y-%m-%d %H-%M-%S")
    );
    let ext = chart_extension(bytes);
    for retry in 0.. {
        let basename = if retry == 0 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}_{retry:06}.{ext}")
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
    sampled_stamp: Option<(Option<DiskStamp>, Option<DiskStamp>)>,
    last: Option<Observation>,
    reported: bool,
}

#[derive(PartialEq, Eq)]
enum Observation {
    File(Vec<u8>),
    Override(Option<Vec<u8>>),
    Error(io::ErrorKind, String),
}

pub enum WatchUpdate {
    Changed,
    Unavailable(String),
}

impl ExternalWatch {
    /// A changed file must be observed twice before a reload or notification.
    pub fn probe(&mut self, document: &Document) -> Option<WatchUpdate> {
        let side = document.path.with_extension("arco");
        let stamp = (
            DiskStamp::read(&document.path).ok(),
            DiskStamp::read(&side).ok(),
        );
        if stamp == (document.original_stamp, document.layer.stamp) {
            *self = Self::default();
            return None;
        }
        if self.sampled_stamp != Some(stamp) {
            self.sampled_stamp = Some(stamp);
            let read = || -> io::Result<Option<Observation>> {
                let layer = match fs::metadata(&side) {
                    Ok(meta) if meta.is_file() => {
                        Some(fs::read(&side).map_err(|e| super::path_error(&side, e))?)
                    }
                    Ok(_) => None,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => None,
                    Err(e) => return Err(super::path_error(&side, e)),
                };
                if layer != document.layer.original {
                    return Ok(Some(Observation::Override(layer)));
                }
                if document.layer.missing_base && stamp.0.is_none() {
                    return Ok(None);
                }
                Ok(document.disk_update(stamp.0)?.map(Observation::File))
            };
            let observation = match read() {
                Ok(value) => value,
                Err(e) => Some(Observation::Error(e.kind(), e.to_string())),
            };
            if self.last != observation {
                self.last = observation;
                self.reported = false;
                return None;
            }
        }
        if self.reported {
            return None;
        }
        let update = match self.last.as_ref()? {
            Observation::File(_) | Observation::Override(_) => WatchUpdate::Changed,
            Observation::Error(_, message) => WatchUpdate::Unavailable(message.clone()),
        };
        self.reported = true;
        Some(update)
    }
}
