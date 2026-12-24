pub(crate) mod assets;
mod audio;
pub(crate) use audio::{AnalysisJob, AnalyzedAudio, CachedAudioProvider};
mod faults;
mod issue;
mod media;
pub(crate) use issue::Issue;
mod metadata;
mod obs;
mod overrides;
mod recovery;
mod settings;
mod skin;
mod songlist;
pub(crate) mod video;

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
pub use metadata::{
    Difficulty, ProjectMetadata, VideoBackgroundMetadata, encode_project_media_path,
};
pub use obs::{ObsCommand, ObsEvent, ObsSettings, ObsWorker};
pub(crate) use recovery::AutosaveJob;
pub use recovery::{ExternalWatch, SnapshotKind, WatchUpdate};
pub(crate) use settings::config_read_path;
pub use settings::{
    Appearance, AudioOutputSettings, AudioSyncMode, Preferences, SpectrumFrequency,
    SpectrumPreferences, config_directory, parse_resolution,
};
pub(crate) use skin::join_rel;
pub use skin::{
    BackgroundChoice, ShutterStyle, SkinAssets, SkinSounds, background_folder, resolve_background,
};
pub use songlist::SonglistSettings;

pub type ProjectResult<T> = Result<T, Box<dyn Error>>;

pub const NEW_CHART: &[u8] = b"AudioOffset:0\n-\ntiming(0,100.00,4.00);";

pub struct Document {
    path: PathBuf,
    original: Vec<u8>,
    layer: overrides::Layer,
    original_stamp: Option<recovery::DiskStamp>,
    pub project: Option<Project>,
}

pub struct Project {
    root: PathBuf,
    pub metadata: ProjectMetadata,
    pub difficulty: Difficulty,
    pub media: ProjectMedia,
}

impl Document {
    pub fn open(path: &Path) -> ProjectResult<(Self, DecodedChart)> {
        if path.is_dir() {
            let root = dunce::canonicalize(path)?;
            let metadata = ProjectMetadata::load(&root)?;
            let difficulty = metadata.last_difficulty();
            Project::open_chart(root, metadata, difficulty)
        } else {
            let path = dunce::canonicalize(path)?;
            let path = if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("arco"))
            {
                path.with_extension("aff")
            } else {
                path
            };
            Self::open_files(path, None)
        }
    }

    fn open_files(path: PathBuf, project: Option<Project>) -> ProjectResult<(Self, DecodedChart)> {
        let side = path.with_extension("arco");
        let overlay = match fs::read(&side) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        let legacy = overlay
            .as_deref()
            .is_some_and(|b| !b.starts_with(b"{") && b.windows(12).any(|v| v == b"ArcoFormat:1"));
        let missing_base = !path.try_exists()?;
        if missing_base && !legacy {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("Missing AFF: {}", path.display()),
            )
            .into());
        }
        let original = if missing_base {
            Vec::new()
        } else {
            read_chart(&path)?
        };
        let mut decoded = if legacy {
            decode_chart(&side, overlay.as_deref().unwrap())?
        } else {
            decode_chart(&path, &original)?
        };
        let mut layer = overrides::Layer::default();
        layer.original = overlay;
        layer.stamp = recovery::DiskStamp::read(&side).ok();
        layer.missing_base = missing_base;
        layer.legacy = legacy;
        if legacy {
            if !missing_base {
                layer.bind_legacy(&arco_aff::decode(&original)?.chart, &decoded.chart);
            }
        } else {
            layer.load(&mut decoded)?;
        }
        let original_stamp = recovery::DiskStamp::read(&path).ok();
        Ok((
            Self {
                path,
                original,
                original_stamp,
                layer,
                project,
            },
            decoded,
        ))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn switch(&self, difficulty: Difficulty) -> ProjectResult<(Self, DecodedChart)> {
        let project = self
            .project
            .as_ref()
            .ok_or_else(|| io::Error::other("请先打开工程目录"))?;
        Project::open_chart(project.root.clone(), project.metadata.clone(), difficulty)
    }
}

impl Project {
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn data_dir(&self) -> PathBuf {
        self.root.join("Arcade")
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
    ) -> ProjectResult<(Document, DecodedChart)> {
        let media = ProjectMedia::load(&root, difficulty)?;
        metadata.initialize_if_missing(&root)?;
        let index = difficulty.index();
        let aff = root.join(format!("{index}.aff"));
        let arco = root.join(format!("{index}.arco"));
        if !arco.try_exists()? {
            write_if_missing(&aff, NEW_CHART)?;
        }
        let project = Self {
            root,
            metadata,
            difficulty,
            media,
        };
        let (mut doc, decoded) = Document::open_files(aff, Some(project))?;
        let project = doc.project.as_mut().unwrap();
        project.media.find_effects(&project.root, &decoded.chart);
        Ok((doc, decoded))
    }
}

fn decode_chart(path: &Path, bytes: &[u8]) -> ProjectResult<DecodedChart> {
    let decoded = arco_aff::decode(bytes)?;
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("arco"))
        && !decoded
            .chart
            .additional_metadata
            .iter()
            .any(|(k, v)| k == "ArcoFormat" && v == "1")
    {
        return Err(
            io::Error::new(io::ErrorKind::InvalidData, "Expected ArcoFormat:1 header").into(),
        );
    }
    Ok(decoded)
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
