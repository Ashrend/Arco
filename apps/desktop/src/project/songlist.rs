use arco_presentation::ui::{FontLocale, i18n::Text};
use std::{collections::BTreeMap, fs, io, path::Path};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Difficulty, Project, ProjectMetadata, ProjectResult, media, write_atomic};

type ExtraFields = BTreeMap<String, Value>;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct BgDaynightSettings {
    pub day: String,
    pub night: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct AdditionalFileEntry {
    pub file_name: String,
    pub requirement: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SonglistSettings {
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idx: Option<u32>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub artist: String,
    #[serde(rename = "set")]
    pub pack: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub purchase: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub bpm: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub title_localized: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub search_title: BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub search_artist: BTreeMap<String, Vec<String>>,
    pub preview_start_ms: u32,
    pub preview_end_ms: u32,
    pub side: u8,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub bg: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub bg_inverse: String,
    #[serde(skip_serializing_if = "BgDaynightSettings::is_empty")]
    pub bg_daynight: BgDaynightSettings,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub world_unlock: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub remote_dl: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub category: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub source_localized: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source_copyright: String,
    #[serde(skip_serializing_if = "is_false")]
    pub no_stream: bool,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub jacket_localized: BTreeMap<String, bool>,
    #[serde(skip_serializing_if = "is_false")]
    pub deleted: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub byd_local_unlock: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub additional_files: Vec<AdditionalFileEntry>,
    #[serde(skip_serializing_if = "is_false")]
    pub songlist_hidden: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limited_sale_end_time: Option<u64>,
    pub difficulties: [DifficultySettings; Difficulty::COUNT],
    /// Optional songlist fields not directly modeled in the UI.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_fields: ExtraFields,
}

impl BgDaynightSettings {
    fn is_empty(&self) -> bool {
        self.day.is_empty() && self.night.is_empty()
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DifficultySettings {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub rating: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub chart_designer: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub jacket_designer: String,
    #[serde(skip_serializing_if = "is_false")]
    pub inscribed: bool,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub title_localized: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub artist: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub bpm: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bpm_base: Option<f32>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub bg: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub bg_inverse: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub jacket_night: String,
    #[serde(skip_serializing_if = "is_false")]
    pub legacy11: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub plus_fingers: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hidden_until: String,
    #[serde(skip_serializing_if = "is_false")]
    pub hidden_until_unlocked: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub world_unlock: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_fields: ExtraFields,
}

impl Default for SonglistSettings {
    fn default() -> Self {
        Self {
            id: String::new(),
            idx: None,
            artist: String::new(),
            pack: "base".into(),
            purchase: String::new(),
            bpm: String::new(),
            title_localized: BTreeMap::new(),
            search_title: BTreeMap::new(),
            search_artist: BTreeMap::new(),
            preview_start_ms: 0,
            preview_end_ms: 30_000,
            side: 0,
            bg: String::new(),
            bg_inverse: String::new(),
            bg_daynight: BgDaynightSettings::default(),
            date: None,
            version: None,
            world_unlock: false,
            remote_dl: false,
            category: String::new(),
            source_localized: BTreeMap::new(),
            source_copyright: String::new(),
            no_stream: false,
            jacket_localized: BTreeMap::new(),
            deleted: false,
            byd_local_unlock: false,
            additional_files: Vec::new(),
            songlist_hidden: false,
            limited_sale_end_time: None,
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
struct BgDaynight<'a> {
    day: &'a str,
    night: &'a str,
}

#[derive(Serialize)]
struct Song<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    idx: Option<u32>,
    id: &'a str,
    title_localized: BTreeMap<String, String>,
    artist: &'a str,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    search_title: BTreeMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    search_artist: BTreeMap<String, Vec<String>>,
    bpm: String,
    bpm_base: f32,
    set: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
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
    bg_daynight: Option<BgDaynight<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    date: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<&'a str>,
    #[serde(skip_serializing_if = "is_false")]
    world_unlock: bool,
    #[serde(skip_serializing_if = "is_false")]
    remote_dl: bool,
    #[serde(skip_serializing_if = "str::is_empty")]
    category: &'a str,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    source_localized: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "str::is_empty")]
    source_copyright: &'a str,
    #[serde(skip_serializing_if = "is_false")]
    no_stream: bool,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    jacket_localized: BTreeMap<String, bool>,
    #[serde(skip_serializing_if = "is_false")]
    deleted: bool,
    #[serde(skip_serializing_if = "is_false")]
    byd_local_unlock: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    additional_files: Vec<AdditionalFileEntry>,
    #[serde(skip_serializing_if = "is_false")]
    songlist_hidden: bool,
    #[serde(rename = "limitedSaleEndTime", skip_serializing_if = "Option::is_none")]
    limited_sale_end_time: Option<u64>,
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
    chart_designer: &'a str,
    jacket_designer: &'a str,
    rating: i32,
    #[serde(skip_serializing_if = "is_false")]
    rating_plus: bool,
    #[serde(skip_serializing_if = "is_false")]
    legacy11: bool,
    #[serde(skip_serializing_if = "is_false")]
    plus_fingers: bool,
    #[serde(skip_serializing_if = "is_false")]
    jacket_override: bool,
    #[serde(skip_serializing_if = "is_false")]
    audio_override: bool,
    #[serde(rename = "title_localized", skip_serializing_if = "BTreeMap::is_empty")]
    title_localized: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "str::is_empty")]
    artist: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    bpm: &'a str,
    #[serde(rename = "bpm_base", skip_serializing_if = "Option::is_none")]
    bpm_base: Option<f32>,
    #[serde(skip_serializing_if = "str::is_empty")]
    bg: &'a str,
    #[serde(rename = "bg_inverse", skip_serializing_if = "str::is_empty")]
    bg_inverse: &'a str,
    #[serde(rename = "jacket_night", skip_serializing_if = "str::is_empty")]
    jacket_night: &'a str,
    #[serde(rename = "hidden_until", skip_serializing_if = "str::is_empty")]
    hidden_until: &'a str,
    #[serde(rename = "hidden_until_unlocked", skip_serializing_if = "is_false")]
    hidden_until_unlocked: bool,
    #[serde(rename = "world_unlock", skip_serializing_if = "Option::is_none")]
    world_unlock: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    date: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<&'a str>,
    #[serde(flatten)]
    extra_fields: &'a ExtraFields,
}

const VALID_HIDDEN_UNTIL: [&str; 5] = ["none", "song", "difficulty", "always", "unlockconditions"];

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
    let empty_preview = settings.preview_start_ms == 0 && settings.preview_end_ms == 0;
    if !empty_preview && settings.preview_start_ms >= settings.preview_end_ms {
        return Err(invalid(Text::PreviewOrder.get(locale)).into());
    }
    if settings.side > 4 {
        return Err(invalid(Text::InvalidSide.get(locale)).into());
    }
    let day = settings.bg_daynight.day.trim();
    let night = settings.bg_daynight.night.trim();
    let bg_daynight = match (day.is_empty(), night.is_empty()) {
        (true, true) => None,
        (false, false) => Some(BgDaynight { day, night }),
        _ => return Err(invalid(Text::InvalidBgDaynight.get(locale)).into()),
    };
    let additional_files = sanitize_additional_files(&settings.additional_files, locale)?;
    let search_title = clean_search_map(&settings.search_title);
    let search_artist = clean_search_map(&settings.search_artist);
    let source_localized = clean_string_map(&settings.source_localized);
    let jacket_localized = clean_bool_map(&settings.jacket_localized);
    let bg_inverse = settings.bg_inverse.trim();
    let category = settings.category.trim();
    let source_copyright = settings.source_copyright.trim();

    let purchase = settings.purchase.trim();

    let mut owned = vec![
        "id",
        "title_localized",
        "artist",
        "bpm",
        "bpm_base",
        "set",
        "audioPreview",
        "audioPreviewEnd",
        "side",
        "bg",
        "difficulties",
    ];
    if settings.idx.is_some() {
        owned.push("idx");
    }
    if !purchase.is_empty() {
        owned.push("purchase");
    }
    if !search_title.is_empty() {
        owned.push("search_title");
    }
    if !search_artist.is_empty() {
        owned.push("search_artist");
    }
    if !bg_inverse.is_empty() {
        owned.push("bg_inverse");
    }
    if bg_daynight.is_some() {
        owned.push("bg_daynight");
    }
    if settings.date.is_some() {
        owned.push("date");
    }
    if settings.version.is_some() {
        owned.push("version");
    }
    if settings.world_unlock {
        owned.push("world_unlock");
    }
    if settings.remote_dl {
        owned.push("remote_dl");
    }
    if !category.is_empty() {
        owned.push("category");
    }
    if !source_localized.is_empty() {
        owned.push("source_localized");
    }
    if !source_copyright.is_empty() {
        owned.push("source_copyright");
    }
    if settings.no_stream {
        owned.push("no_stream");
    }
    if !jacket_localized.is_empty() {
        owned.push("jacket_localized");
    }
    if settings.deleted {
        owned.push("deleted");
    }
    if settings.byd_local_unlock {
        owned.push("byd_local_unlock");
    }
    if !additional_files.is_empty() {
        owned.push("additional_files");
    }
    if settings.songlist_hidden {
        owned.push("songlist_hidden");
    }
    if settings.limited_sale_end_time.is_some() {
        owned.push("limitedSaleEndTime");
    }
    validate_extra(locale, &settings.extra_fields, &owned)?;

    let bpm_base = positive_bpm(metadata.base_bpm).unwrap_or(100.0);
    let mut difficulties = Vec::new();
    for index in 0..Difficulty::COUNT {
        let difficulty = Difficulty::new(index).unwrap();
        let has_chart = root.join(format!("{index}.aff")).is_file();
        if index < 3 || has_chart {
            difficulties.push(chart_entry(
                root, metadata, settings, difficulty, bpm_base, has_chart, locale,
            )?);
        }
    }
    let mut title_localized = clean_string_map(&settings.title_localized);
    title_localized
        .entry("en".into())
        .or_insert_with(|| nonempty(metadata.title.as_deref().unwrap_or_default(), id).to_owned());
    let artist = nonempty(
        &settings.artist,
        metadata.artist.as_deref().unwrap_or_default(),
    );
    pretty_json(&Songlist {
        songs: [Song {
            idx: settings.idx,
            id,
            title_localized,
            artist,
            search_title,
            search_artist,
            bpm: nonempty(&settings.bpm, &bpm_base.to_string()).to_owned(),
            bpm_base,
            set: settings.pack.trim(),
            purchase,
            audio_preview: settings.preview_start_ms,
            audio_preview_end: settings.preview_end_ms,
            side: settings.side,
            bg: nonempty(&settings.bg, default_bg_for_side(settings.side)),
            bg_inverse,
            bg_daynight,
            date: settings.date,
            version: settings.version.as_deref(),
            world_unlock: settings.world_unlock,
            remote_dl: settings.remote_dl,
            category,
            source_localized,
            source_copyright,
            no_stream: settings.no_stream,
            jacket_localized,
            deleted: settings.deleted,
            byd_local_unlock: settings.byd_local_unlock,
            additional_files,
            songlist_hidden: settings.songlist_hidden,
            limited_sale_end_time: settings.limited_sale_end_time,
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
    song_bpm_base: f32,
    has_chart: bool,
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
        let number = number
            .parse::<i32>()
            .ok()
            .filter(|&value| value >= 0)
            .ok_or_else(|| {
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
    let hidden_until = settings.hidden_until.trim();
    if !hidden_until.is_empty() && !VALID_HIDDEN_UNTIL.contains(&hidden_until) {
        return Err(invalid(format!(
            "{}: {}",
            difficulty.label(),
            Text::InvalidHiddenUntil.get(locale)
        ))
        .into());
    }
    let bpm_base = match settings.bpm_base {
        Some(value) => Some(positive_bpm(value).ok_or_else(|| {
            invalid(format!(
                "{}: {}",
                difficulty.label(),
                Text::InvalidDifficultyBpmBase.get(locale)
            ))
        })?),
        None => data
            .and_then(|entry| positive_bpm(entry.base_bpm))
            .filter(|&bpm| (bpm - song_bpm_base).abs() > f32::EPSILON),
    };
    let title_localized = clean_string_map(&settings.title_localized);
    let artist = settings.artist.trim();
    let bpm = settings.bpm.trim();
    let bg = settings.bg.trim();
    let bg_inverse = settings.bg_inverse.trim();
    let jacket_night = settings.jacket_night.trim();
    let (audio_override, jacket_override) = if has_chart {
        media::difficulty_overrides(root, difficulty)
    } else {
        (false, false)
    };

    let mut owned = vec!["ratingClass", "rating", "chartDesigner", "jacketDesigner"];
    if settings.inscribed {
        owned.push("ratingClassAlias");
    }
    if rating_plus {
        owned.push("ratingPlus");
    }
    if settings.legacy11 {
        owned.push("legacy11");
    }
    if settings.plus_fingers {
        owned.push("plusFingers");
    }
    if jacket_override {
        owned.push("jacketOverride");
    }
    if audio_override {
        owned.push("audioOverride");
    }
    if !title_localized.is_empty() {
        owned.push("title_localized");
    }
    if !artist.is_empty() {
        owned.push("artist");
    }
    if !bpm.is_empty() {
        owned.push("bpm");
    }
    if bpm_base.is_some() {
        owned.push("bpm_base");
    }
    if !bg.is_empty() {
        owned.push("bg");
    }
    if !bg_inverse.is_empty() {
        owned.push("bg_inverse");
    }
    if !jacket_night.is_empty() {
        owned.push("jacket_night");
    }
    if !hidden_until.is_empty() {
        owned.push("hidden_until");
    }
    if settings.hidden_until_unlocked {
        owned.push("hidden_until_unlocked");
    }
    if settings.world_unlock.is_some() {
        owned.push("world_unlock");
    }
    if settings.date.is_some() {
        owned.push("date");
    }
    if settings.version.is_some() {
        owned.push("version");
    }
    validate_extra(locale, &settings.extra_fields, &owned)?;

    Ok(ChartEntry {
        rating_class: index,
        rating_class_alias: settings.inscribed.then_some(1),
        chart_designer: settings.chart_designer.trim(),
        jacket_designer: settings.jacket_designer.trim(),
        rating,
        rating_plus,
        legacy11: settings.legacy11,
        plus_fingers: settings.plus_fingers,
        jacket_override,
        audio_override,
        title_localized,
        artist,
        bpm,
        bpm_base,
        bg,
        bg_inverse,
        jacket_night,
        hidden_until,
        hidden_until_unlocked: settings.hidden_until_unlocked,
        world_unlock: settings.world_unlock,
        date: settings.date,
        version: settings.version.as_deref(),
        extra_fields: &settings.extra_fields,
    })
}

fn default_bg_for_side(side: u8) -> &'static str {
    match side {
        1 => "base_conflict",
        2 => "epilogue",
        3 => "lephon",
        4 => "konzetsu-a",
        _ => "base_light",
    }
}

fn clean_string_map(source: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    source
        .iter()
        .filter_map(|(k, v)| {
            let trimmed = v.trim();
            (!trimmed.is_empty()).then(|| (k.clone(), trimmed.to_owned()))
        })
        .collect()
}

fn clean_search_map(source: &BTreeMap<String, Vec<String>>) -> BTreeMap<String, Vec<String>> {
    source
        .iter()
        .filter_map(|(k, values)| {
            let cleaned: Vec<String> = values
                .iter()
                .map(|v| v.trim())
                .filter(|v| !v.is_empty())
                .map(ToOwned::to_owned)
                .collect();
            (!cleaned.is_empty()).then(|| (k.clone(), cleaned))
        })
        .collect()
}

fn clean_bool_map(source: &BTreeMap<String, bool>) -> BTreeMap<String, bool> {
    source
        .iter()
        .filter(|&(_, &v)| v)
        .map(|(k, _)| (k.clone(), true))
        .collect()
}

fn sanitize_additional_files(
    entries: &[AdditionalFileEntry],
    locale: FontLocale,
) -> io::Result<Vec<AdditionalFileEntry>> {
    let mut cleaned = Vec::with_capacity(entries.len());
    for entry in entries {
        let file_name = entry.file_name.trim();
        let requirement = entry.requirement.trim();
        if file_name.is_empty() || requirement.is_empty() {
            return Err(invalid(Text::InvalidAdditionalFiles.get(locale)));
        }
        cleaned.push(AdditionalFileEntry {
            file_name: file_name.to_owned(),
            requirement: requirement.to_owned(),
        });
    }
    Ok(cleaned)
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
