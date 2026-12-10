pub(crate) mod assets;
mod audio;
pub(crate) use audio::{AnalysisJob, AnalyzedAudio, CachedAudioProvider};
mod faults;
mod issue;
mod media;
pub(crate) use issue::Issue;
mod metadata;
mod obs;
mod recovery;
mod settings;
mod skin;
mod songlist;

use std::{
    error::Error,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use arco_aff::DecodedChart;
pub(crate) use audio::PlaybackRequest;
pub use audio::{
    AudioApiChoice, AudioStatus, PreviewAudio, audio_api_choices, available_audio_apis,
};
pub use media::load_image;
pub use media::{AudioFile, ProjectMedia};
pub use metadata::{Difficulty, ProjectMetadata};
pub use obs::{ObsCommand, ObsEvent, ObsSettings, ObsWorker};
pub(crate) use recovery::AutosaveJob;
pub use recovery::{ExternalWatch, SnapshotKind, WatchUpdate};
pub(crate) use settings::config_read_path;
pub use settings::{
    Appearance, AudioOutputSettings, AudioSyncMode, Preferences, SpectrumFrequency,
    SpectrumPreferences, config_directory, parse_resolution,
};
pub(crate) use skin::join_rel;
pub use skin::{BackgroundChoice, SkinAssets, SkinSounds, background_folder, resolve_background};
pub use songlist::SonglistSettings;

pub type ProjectResult<T> = Result<T, Box<dyn Error>>;

pub const NEW_CHART: &[u8] = b"AudioOffset:0\n-\ntiming(0,100.00,4.00);";

pub struct Document {
    path: PathBuf,
    original: Vec<u8>,
    original_stamp: Option<recovery::DiskStamp>,
    pub project: Option<Project>,
}

pub struct Project {
    root: PathBuf,
    pub arcade_compat_mode: bool,
    pub metadata: ProjectMetadata,
    pub difficulty: Difficulty,
    pub media: ProjectMedia,
}

impl Document {
    pub fn open(path: &Path) -> ProjectResult<(Self, DecodedChart)> {
        Self::open_mode(path, false)
    }

    pub fn open_mode(path: &Path, compat: bool) -> ProjectResult<(Self, DecodedChart)> {
        if path.is_dir() {
            let root = dunce::canonicalize(path)?;
            let metadata = ProjectMetadata::load_mode(&root, compat)?;
            Project::open_chart(root, metadata.clone(), metadata.last_difficulty(), compat)
        } else {
            let path = dunce::canonicalize(path)?;
            let original_stamp = recovery::DiskStamp::read(&path).ok();
            let original = read_chart(&path)?;
            let decoded = arco_aff::decode(&original)?;
            Ok((
                Self {
                    path,
                    original,
                    original_stamp,
                    project: None,
                },
                decoded,
            ))
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn switch(&self, difficulty: Difficulty) -> ProjectResult<(Self, DecodedChart)> {
        let project = self
            .project
            .as_ref()
            .ok_or_else(|| io::Error::other("请先打开工程目录"))?;
        Project::open_chart(
            project.root.clone(),
            project.metadata.clone(),
            difficulty,
            project.arcade_compat_mode,
        )
    }
}

impl Project {
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn data_dir(&self) -> PathBuf {
        self.root.join(if self.arcade_compat_mode {
            "Arcade"
        } else {
            "project.arco"
        })
    }

    pub fn read_data_path(&self, name: &str) -> PathBuf {
        let native = self.root.join("project.arco").join(name);
        if native.exists() {
            native
        } else {
            self.root.join("Arcade").join(name)
        }
    }

    pub fn base_bpm(&self) -> f32 {
        let bpm = if self.media.difficulty_audio {
            self.metadata.difficulties[self.difficulty.index()]
                .as_ref()
                .map_or(0.0, |data| data.base_bpm)
        } else {
            self.metadata.base_bpm
        };
        if bpm.is_finite() && bpm != 0.0 {
            bpm
        } else {
            100.0
        }
    }

    fn open_chart(
        root: PathBuf,
        metadata: ProjectMetadata,
        difficulty: Difficulty,
        arcade_compat_mode: bool,
    ) -> ProjectResult<(Document, DecodedChart)> {
        let mut media = ProjectMedia::load(&root, difficulty)?;
        let path = root.join(format!("{}.aff", difficulty.index()));
        write_if_missing(&path, NEW_CHART)?;
        let original_stamp = recovery::DiskStamp::read(&path).ok();
        let original = read_chart(&path)?;
        let decoded = arco_aff::decode(&original)?;
        media.find_effects(&root, &decoded.chart);
        let project = Self {
            root,
            arcade_compat_mode,
            metadata,
            difficulty,
            media,
        };
        Ok((
            Document {
                path,
                original,
                original_stamp,
                project: Some(project),
            },
            decoded,
        ))
    }
}

fn read_chart(path: &Path) -> io::Result<Vec<u8>> {
    fs::read(path)
        .map_err(|error| io::Error::new(error.kind(), format!("{} · {error}", path.display())))
}

fn write_if_missing(path: &Path, bytes: &[u8]) -> io::Result<()> {
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => file.write_all(bytes),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_checked(path, bytes, || Ok(())).map(|_| ())
}

fn write_checked(
    path: &Path,
    bytes: &[u8],
    check: impl FnOnce() -> io::Result<()>,
) -> io::Result<Option<recovery::DiskStamp>> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    let mut name = path
        .file_name()
        .ok_or(io::ErrorKind::InvalidInput)?
        .to_os_string();
    name.push(format!(".arco.{}.{serial}.tmp", std::process::id()));
    let staging = path.with_file_name(name);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staging)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    let stamp = file
        .metadata()
        .and_then(recovery::DiskStamp::from_metadata)
        .ok();
    drop(file);
    let result = written
        .and_then(|()| check())
        .and_then(|()| fs::rename(&staging, path));
    if result.is_err() {
        let _ = fs::remove_file(staging);
    }
    result.map(|()| stamp)
}
