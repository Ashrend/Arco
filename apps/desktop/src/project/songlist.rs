use arco_presentation::ui::{FontLocale, i18n::Text};
use std::{collections::BTreeMap, fs, io, path::Path};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Difficulty, Project, ProjectMetadata, ProjectResult, media, write_atomic};

type ExtraFields = BTreeMap<String, Value>;
#[cfg(test)]
const SETTINGS_PATH: &str = "Arcade/Songlist.json";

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
        let path = self.read_data_path("Songlist.json");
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
        fs::create_dir_all(self.data_dir())?;
        write_atomic(
            &self.data_dir().join("Songlist.json"),
            &pretty_json(settings)?,
        )?;
        let native = self.root().join("project.arco/Songlist.json");
        if self.arcade_compat_mode && native.exists() {
            write_atomic(&native, &pretty_json(settings)?)?;
        }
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

#[cfg(test)]
mod tests {
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
        time::Duration,
    };

    use serde_json::json;

    use super::*;
    use crate::project::{AudioFile, ProjectMedia};

    struct Sample(PathBuf);

    impl Sample {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let name = format!(
                "arco-songlist-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let root = std::env::temp_dir().join(name);
            fs::create_dir(&root).unwrap();
            fs::create_dir(root.join("Arcade")).unwrap();
            Self(root)
        }

        fn project(&self) -> Project {
            let metadata = ProjectMetadata::load(&self.0).unwrap();
            Project {
                root: self.0.clone(),
                arcade_compat_mode: true,
                metadata,
                difficulty: Difficulty::FUTURE,
                media: ProjectMedia {
                    audio: AudioFile {
                        path: self.0.join("base.ogg"),
                        duration: Duration::from_millis(8_000),
                    },
                    difficulty_audio: false,
                    cover: None,
                    effects: BTreeMap::new(),
                },
            }
        }
    }

    impl Drop for Sample {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn old_preferences_fall_back_per_file_and_saves_use_arco() {
        use crate::project::{ObsSettings, Preferences};

        let sample = Sample::new();
        let old_dir = sample.0.join("Arcade-Go");
        fs::create_dir(&old_dir).unwrap();
        let legacy = old_dir.join("Preferences.json");
        fs::write(&legacy, br#"{"MusicVolume":42}"#).unwrap();
        fs::write(old_dir.join("OBS.json"), br#"{"port":4456}"#).unwrap();
        let path = sample.0.join("Arco/Preferences.json");
        let mut prefs = Preferences::load(&path).unwrap();
        assert!(!prefs.arcade_compat_mode);
        assert_eq!(prefs.music_volume, 42);

        prefs.arcade_compat_mode = true;
        prefs.save(&path).unwrap();
        assert!(Preferences::load(&path).unwrap().arcade_compat_mode);
        assert!(!Preferences::load(&legacy).unwrap().arcade_compat_mode);
        let obs = ObsSettings::load(&path.with_file_name("OBS.json")).unwrap();
        assert_eq!(obs.port, 4456);
    }

    #[test]
    fn project_formats_create_save_and_open_independently_of_mode() {
        for compat in [false, true] {
            let sample = Sample::new();
            let dir = if compat { "Arcade" } else { "project.arco" };
            let path = sample.0.join(dir).join("Project.arcade");
            // A tiny, valid mono PCM WAV keeps the test independent of external media.
            let mut wave = b"RIFF".to_vec();
            wave.extend(52_u32.to_le_bytes());
            wave.extend(b"WAVEfmt ");
            wave.extend(16_u32.to_le_bytes());
            wave.extend([1, 0, 1, 0]);
            wave.extend(8000_u32.to_le_bytes());
            wave.extend(16000_u32.to_le_bytes());
            wave.extend([2, 0, 16, 0]);
            wave.extend(b"data");
            wave.extend(16_u32.to_le_bytes());
            wave.extend([0; 16]);
            fs::write(sample.0.join("base.wav"), wave).unwrap();
            let (mut doc, _) = super::super::Document::open_mode(&sample.0, compat).unwrap();
            assert!(path.is_file());
            assert!(
                !sample
                    .0
                    .join(if compat { "project.arco" } else { "Arcade" })
                    .join("Project.arcade")
                    .exists()
            );
            fs::write(&path, br#"{"Title":"Test","Custom":{"x":1},"Difficulties":[null,null,{"Rating":"9+","Extra":42}]}"#).unwrap();
            for mode in [false, true] {
                let (opened, _) = super::super::Document::open_mode(&sample.0, mode).unwrap();
                let json = serde_json::to_value(opened.project.unwrap().metadata).unwrap();
                assert_eq!(json["Custom"]["x"], 1);
                assert_eq!(json["Difficulties"][2]["Extra"], 42);
            }
            doc.save_bytes(b"AudioOffset:0\n-\ntiming(0,120.00,4.00);".to_vec())
                .unwrap();
            doc.project.as_mut().unwrap().save_position(123).unwrap();
            let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            assert_eq!(saved["LastWorkingTiming"], 123);
            assert_eq!(saved["Custom"]["x"], 1);
            assert_eq!(saved["Difficulties"][2]["Extra"], 42);
            assert!(sample.0.join(dir).join("Backup").is_dir());
            doc.project.as_mut().unwrap().arcade_compat_mode = !compat;
            doc.project.as_mut().unwrap().save_position(456).unwrap();
            let (opened, _) = super::super::Document::open_mode(&sample.0, compat).unwrap();
            assert_eq!(opened.project.unwrap().metadata.last_working_timing, 456);
        }
    }

    #[test]
    fn combines_project_metadata_overrides_and_existing_chart_files() {
        let sample = Sample::new();
        fs::write(
            sample.0.join("Arcade/Project.arcade"),
            br#"{
            "Title":"Project title","Artist":"Composer","BaseBpm":140.5,
            "Difficulties":[{"Rating":"3"},null,{"Rating":"9+","BaseBpm":180.0}]
        }"#,
        )
        .unwrap();
        for file in ["2.aff", "3.aff", "4.aff", "2.ogg", "1080_3.jpg", "0.ogg"] {
            fs::write(sample.0.join(file), []).unwrap();
        }
        let project = sample.project();
        let settings: SonglistSettings = serde_json::from_value(json!({
            "id": "project_song", "idx": 7, "set": "custom", "purchase": "",
            "bpm": "140–180", "titleLocalized": {"ja": "曲名"},
            "previewStartMs": 250, "previewEndMs": 6500, "side": 1,
            "date": 1800000000, "version": "",
            "difficulties": [{},{},{"chartDesigner":"Designer"},{ "inscribed":true,
                "rating":"10+", "jacketDesigner":"Illustrator", "extraFields":{"world_unlock":true}},{}],
            "extraFields":{"search_title":{"ja":["きょくめい"]}}
        })).unwrap();
        let encoded = project
            .generate_songlist(&settings, Default::default())
            .unwrap();
        let result: Value = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(
            result,
            json!({"songs":[{
                "idx":7, "id":"project_song", "title_localized":{"en":"Project title","ja":"曲名"},
                "artist":"Composer","bpm":"140–180","bpm_base":140.5,"set":"custom","purchase":"",
                "audioPreview":250, "audioPreviewEnd":6500,"side":1,"bg":"base_conflict",
                "date":1800000000,"version":"","search_title":{"ja":["きょくめい"]},
                "difficulties":[
                    {"ratingClass":2,"rating":9,"ratingPlus":true,"chartDesigner":"Designer",
                        "jacketDesigner":"","bpm_base":180.0,"audioOverride":true},
                    {"ratingClass":3,"ratingClassAlias":1,"rating":10,"ratingPlus":true,
                        "chartDesigner":"","jacketDesigner":"Illustrator","jacketOverride":true,"world_unlock":true},
                    {"ratingClass":4,"rating":0,"chartDesigner":"","jacketDesigner":""}
                ]
            }]})
        );
        assert_eq!(encoded.last(), Some(&b'\n'));
    }

    #[test]
    fn exports_project_rating_text_as_a_songlist_constant() {
        let beyond = Difficulty::new(3).unwrap();
        let mut settings = SonglistSettings::default();
        for (rating, override_rating, expected) in [
            ("Beyond 11+", "", (11, true)),
            ("11+", "", (11, true)),
            ("Beyond", "", (0, false)),
            ("", "", (0, false)),
            ("Beyond 11+", "10", (10, false)),
        ] {
            let metadata = serde_json::from_value(json!({
                "Difficulties": [null, null, null, {"Rating": rating}]
            }))
            .unwrap();
            settings.difficulties[beyond.index()].rating = override_rating.into();
            let chart = chart_entry(
                Path::new(""),
                &metadata,
                &settings,
                beyond,
                Default::default(),
            )
            .unwrap();
            assert_eq!((chart.rating, chart.rating_plus), expected);
        }
    }

    #[test]
    fn settings_are_project_local_and_generation_errors_do_not_write_files() {
        let one = Sample::new();
        let two = Sample::new();
        fs::write(one.0.join("2.aff"), []).unwrap();
        let project = one.project();
        let mut settings = project.load_songlist_settings().unwrap();
        assert_eq!(settings.preview_end_ms, 8_000);
        settings.id = "first".into();
        project.save_songlist_settings(&settings).unwrap();
        assert_eq!(project.load_songlist_settings().unwrap().id, "first");
        assert_ne!(two.project().load_songlist_settings().unwrap().id, "first");
        assert!(!two.0.join(SETTINGS_PATH).exists());

        settings.preview_start_ms = 8_000;
        assert!(
            project
                .generate_songlist(&settings, Default::default())
                .unwrap_err()
                .to_string()
                .contains("试听")
        );
        settings.preview_start_ms = 0;
        settings
            .extra_fields
            .insert("id".into(), json!("duplicate"));
        assert!(
            project
                .generate_songlist(&settings, Default::default())
                .unwrap_err()
                .to_string()
                .contains("重复")
        );
        assert!(!one.0.join("songlist").exists());
        assert_eq!(
            project.load_songlist_settings().unwrap().preview_start_ms,
            0
        );
    }
}
