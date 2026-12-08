use crate::project::Issue;
use arco_presentation::ui::i18n::Text;
use std::{
    collections::BTreeMap,
    fs::File,
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use arco_chart::{Chart, EventKind};
use rodio::{Decoder, Source};

use super::{Difficulty, ProjectResult};

#[derive(Clone)]
pub struct AudioFile {
    pub path: PathBuf,
    pub duration: Duration,
}

impl AudioFile {
    pub fn open(path: PathBuf) -> Option<Self> {
        let mut source = Decoder::try_from(File::open(&path).ok()?).ok()?;
        source.next()?;
        let duration = source.total_duration().or_else(|| {
            let rate = u64::from(source.sample_rate().get()) * u64::from(source.channels().get());
            let samples = 1_u64 + source.count() as u64;
            (rate > 0).then(|| Duration::from_secs_f64(samples as f64 / rate as f64))
        })?;
        Some(Self { path, duration })
    }
}

pub struct ProjectMedia {
    pub audio: AudioFile,
    pub difficulty_audio: bool,
    pub cover: Option<PathBuf>,
    pub effects: BTreeMap<String, AudioFile>,
}

impl ProjectMedia {
    pub fn load(root: &Path, difficulty: Difficulty) -> ProjectResult<Self> {
        let key = difficulty.index().to_string();
        let (difficulty_audio, audio) = [(true, key.as_str()), (false, "base")]
            .into_iter()
            .find_map(|(specific, key)| {
                audio_paths(root, key)
                    .find_map(AudioFile::open)
                    .map(|audio| (specific, audio))
            })
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    Issue::Context(Text::MissingProjectAudio, root.display().to_string()),
                )
            })?;
        let cover = [key.as_str(), "base"]
            .into_iter()
            .flat_map(|stem| cover_paths(root, stem))
            .find(|path| load_image(path).is_ok());
        Ok(Self {
            audio,
            difficulty_audio,
            cover,
            effects: BTreeMap::new(),
        })
    }

    pub fn find_effects(&mut self, root: &Path, chart: &Chart) {
        self.effects = find_effects(root, chart);
    }
}

pub(super) fn find_effects(root: &Path, chart: &Chart) -> BTreeMap<String, AudioFile> {
    let mut found = BTreeMap::new();
    let mut effects = std::collections::BTreeSet::new();
    for (_, event) in chart.entries() {
        if let EventKind::Arc(note) = &event.kind
            && note.spec.effect.ends_with("_wav")
        {
            effects.insert(&note.spec.effect);
        }
    }
    for effect in effects {
        let basename = effect.strip_suffix("_wav").unwrap();
        if basename
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
            && let Some(audio) = AudioFile::open(root.join(format!("{basename}.wav")))
        {
            found.insert(effect.clone(), audio);
        }
    }
    found
}

pub(super) fn difficulty_overrides(root: &Path, difficulty: Difficulty) -> (bool, bool) {
    let stem = difficulty.index().to_string();
    (
        audio_paths(root, &stem).any(|path| path.is_file()),
        cover_paths(root, &stem)
            .into_iter()
            .any(|path| path.is_file()),
    )
}

fn audio_paths<'a>(root: &'a Path, stem: &'a str) -> impl Iterator<Item = PathBuf> + 'a {
    ["ogg", "mp3", "wav"]
        .into_iter()
        .map(move |extension| root.join(format!("{stem}.{extension}")))
}

fn cover_paths(root: &Path, stem: &str) -> [PathBuf; 4] {
    [
        format!("1080_{stem}.jpg"),
        format!("{stem}.jpg"),
        format!("1080_{stem}_256.jpg"),
        format!("{stem}_256.jpg"),
    ]
    .map(|file| root.join(file))
}

pub fn load_image(path: &Path) -> image::ImageResult<image::RgbaImage> {
    let mut reader = image::ImageReader::open(path)?.with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    reader.limits(limits);
    Ok(reader.decode()?.into_rgba8())
}
