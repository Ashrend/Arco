use arco_presentation::ui::{FontLocale, i18n::Text};
use std::{collections::BTreeMap, fs, io, path::Path};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Difficulty, Project, ProjectMetadata, ProjectResult, media, write_atomic};

type ExtraFields = BTreeMap<String, Value>;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SonglistSettings {
    pub id: String,
    pub idx: u32,
    #[serde(rename = "set")]
    pub pack: String,
    pub purchase: String,
    pub bpm: String,
    pub title_localized: BTreeMap<String, String>,
    pub preview_start_ms: u32,
    pub preview_end_ms: u32,
    pub side: u8,
    pub bg: String,
    pub bg_inverse: String,
    pub date: Option<u64>,
    pub version: Option<String>,
    pub difficulties: [DifficultySettings; Difficulty::COUNT],
    /// Optional songlist fields such as search_title, source_localized and additional_files.
    pub extra_fields: ExtraFields,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DifficultySettings {
    pub rating: String,
    pub chart_designer: String,
    pub jacket_designer: String,
    pub inscribed: bool,
    pub extra_fields: ExtraFields,
}

impl Default for SonglistSettings {
    fn default() -> Self {
        Self {
            id: String::new(),
            idx: 0,
            pack: "base".into(),
            purchase: String::new(),
            bpm: String::new(),
            title_localized: BTreeMap::new(),
            preview_start_ms: 0,
            preview_end_ms: 30_000,
            side: 0,
            bg: String::new(),
            bg_inverse: String::new(),
            date: None,
            version: None,
            difficulties: std::array::from_fn(|_| DifficultySettings::default()),
            extra_fields: BTreeMap::new(),
        }
    }
}

impl Project {
    pub fn load_songlist_settings(&self) -> ProjectResult<SonglistSettings> {
        let path = self.data_dir().join("Songlist.json");
        match fs::read(&path) {
            Ok(bytes) => {
                let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
                Ok(serde_json::from_slice(bytes).map_err(|error| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("{} · {error}", path.display()),
                    )
                })?)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(SonglistSettings {
                id: self
                    .root()
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                preview_end_ms: self.media.audio.duration.as_millis().clamp(1, 30_000) as u32,
                ..SonglistSettings::default()
            }),
            Err(error) => {
                Err(io::Error::new(error.kind(), format!("{} · {error}", path.display())).into())
            }
        }
    }

    pub fn save_songlist_settings(&self, settings: &SonglistSettings) -> ProjectResult<()> {
        let dir = self.data_dir();
        fs::create_dir_all(&dir)?;
        write_atomic(&dir.join("Songlist.json"), &pretty_json(settings)?)?;
        Ok(())
    }

    /// Generate the UTF-8 songlist for this project without touching the export destination.
    pub fn generate_songlist(
        &self,
        settings: &SonglistSettings,
        locale: FontLocale,
    ) -> ProjectResult<Vec<u8>> {
        generate(self.root(), &self.metadata, settings, locale)
    }
}

#[derive(Serialize)]
struct Songlist<'a> {
    songs: [Song<'a>; 1],
}

#[derive(Serialize)]
struct Song<'a> {
    idx: u32,
    id: &'a str,
    title_localized: BTreeMap<String, String>,
    artist: &'a str,
    bpm: String,
    bpm_base: f32,
    set: &'a str,
    purchase: &'a str,
    #[serde(rename = "audioPreview")]
    audio_preview: u32,
    #[serde(rename = "audioPreviewEnd")]
    audio_preview_end: u32,
    side: u8,
    bg: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    bg_inverse: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    date: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<&'a str>,
    difficulties: Vec<ChartEntry<'a>>,
    #[serde(flatten)]
    extra_fields: &'a ExtraFields,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChartEntry<'a> {
    rating_class: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    rating_class_alias: Option<u8>,
    rating: i32,
    #[serde(skip_serializing_if = "is_false")]
    rating_plus: bool,
    chart_designer: &'a str,
    jacket_designer: &'a str,
    #[serde(rename = "bpm_base", skip_serializing_if = "Option::is_none")]
    bpm_base: Option<f32>,
    #[serde(skip_serializing_if = "is_false")]
    audio_override: bool,
    #[serde(skip_serializing_if = "is_false")]
    jacket_override: bool,
    #[serde(flatten)]
    extra_fields: &'a ExtraFields,
}

fn generate(
    root: &Path,
    metadata: &ProjectMetadata,
    settings: &SonglistSettings,
    locale: FontLocale,
) -> ProjectResult<Vec<u8>> {
    let id = settings.id.trim();
    if id.is_empty() || id == "." || id == ".." || id.contains(['/', '\\']) {
        return Err(invalid(Text::InvalidSongId.get(locale)).into());
    }
    if settings.pack.trim().is_empty() {
        return Err(invalid(Text::MissingPackId.get(locale)).into());
    }
    if settings.preview_start_ms >= settings.preview_end_ms {
        return Err(invalid(Text::PreviewOrder.get(locale)).into());
    }
    if settings.side > 4 {
        return Err(invalid(Text::InvalidSide.get(locale)).into());
    }
    validate_extra(
        locale,
        &settings.extra_fields,
        &[
            "idx",
            "id",
            "title_localized",
            "artist",
            "bpm",
            "bpm_base",
            "set",
            "purchase",
            "audioPreview",
            "audioPreviewEnd",
            "side",
            "bg",
            "bg_inverse",
            "date",
            "version",
            "difficulties",
        ],
    )?;

    let mut difficulties = Vec::new();
    for index in 0..Difficulty::COUNT {
        let difficulty = Difficulty::new(index).unwrap();
        if root.join(format!("{index}.aff")).is_file() {
            difficulties.push(chart_entry(root, metadata, settings, difficulty, locale)?);
        }
    }
    if difficulties.is_empty() {
        return Err(invalid(Text::NoExportChart.get(locale)).into());
    }
    let bpm_base = positive_bpm(metadata.base_bpm).unwrap_or(100.0);
    let mut title_localized = settings.title_localized.clone();
    title_localized.retain(|_, title| !title.trim().is_empty());
    title_localized
        .entry("en".into())
        .or_insert_with(|| nonempty(metadata.title.as_deref().unwrap_or_default(), id).to_owned());
    pretty_json(&Songlist {
        songs: [Song {
            idx: settings.idx,
            id,
            title_localized,
            artist: metadata.artist.as_deref().unwrap_or_default(),
            bpm: nonempty(&settings.bpm, &bpm_base.to_string()).to_owned(),
            bpm_base,
            set: settings.pack.trim(),
            purchase: settings.purchase.trim(),
            audio_preview: settings.preview_start_ms,
            audio_preview_end: settings.preview_end_ms,
            side: settings.side,
            bg: nonempty(
                &settings.bg,
                if settings.side == 1 {
                    "base_conflict"
                } else {
                    "base_light"
                },
            ),
            bg_inverse: settings.bg_inverse.trim(),
            date: settings.date,
            version: settings.version.as_deref(),
            difficulties,
            extra_fields: &settings.extra_fields,
        }],
    })
}

fn chart_entry<'a>(
    root: &Path,
    metadata: &ProjectMetadata,
    settings: &'a SonglistSettings,
    difficulty: Difficulty,
    locale: FontLocale,
) -> ProjectResult<ChartEntry<'a>> {
    let index = difficulty.index();
    let data = metadata.difficulties.get(index).and_then(Option::as_ref);
    let settings = &settings.difficulties[index];
    let mut rating = settings.rating.trim();
    if rating.is_empty() {
        rating = data
            .and_then(|entry| entry.rating.as_deref())
            .filter(|text| text.trim() != difficulty.label())
            .and_then(|text| text.split_whitespace().next_back())
            .unwrap_or_default();
    }
    let (rating, rating_plus) = if rating.is_empty() {
        (0, false)
    } else {
        let (number, plus) = rating
            .strip_suffix('+')
            .map_or((rating, false), |base| (base, true));
        let number = number.parse::<i32>().map_err(|_| {
            invalid(format!(
                "{}: {}",
                difficulty.label(),
                Text::RatingFormat.get(locale)
            ))
        })?;
        (number, plus)
    };
    if settings.inscribed && index != 3 {
        return Err(invalid(Text::InvalidAlias.get(locale)).into());
    }
    validate_extra(
        locale,
        &settings.extra_fields,
        &[
            "ratingClass",
            "ratingClassAlias",
            "rating",
            "ratingPlus",
            "chartDesigner",
            "jacketDesigner",
            "bpm_base",
            "audioOverride",
            "jacketOverride",
        ],
    )?;
    let (audio_override, jacket_override) = media::difficulty_overrides(root, difficulty);
    Ok(ChartEntry {
        rating_class: index,
        rating_class_alias: settings.inscribed.then_some(1),
        rating,
        rating_plus,
        chart_designer: settings.chart_designer.trim(),
        jacket_designer: settings.jacket_designer.trim(),
        bpm_base: data.and_then(|entry| positive_bpm(entry.base_bpm)),
        audio_override,
        jacket_override,
        extra_fields: &settings.extra_fields,
    })
}

fn validate_extra(locale: FontLocale, extra: &ExtraFields, owned: &[&str]) -> io::Result<()> {
    if let Some(key) = owned.iter().find(|&&key| extra.contains_key(key)) {
        return Err(invalid(format!(
            "extraFields.{key}: {}",
            Text::DuplicateExtraField.get(locale)
        )));
    }
    Ok(())
}

fn pretty_json(value: &impl Serialize) -> ProjectResult<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn positive_bpm(value: f32) -> Option<f32> {
    (value.is_finite() && value > 0.0).then_some(value)
}

fn is_false(value: &bool) -> bool {
    !value
}

fn nonempty<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    let value = value.trim();
    if value.is_empty() { fallback } else { value }
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}
