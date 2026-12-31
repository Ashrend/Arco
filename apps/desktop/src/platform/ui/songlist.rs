use arco_presentation::ui::i18n::{self, Text};
use std::{collections::BTreeMap, str::FromStr};

use arco_presentation::ui::{
    Action, Align, EditMark, FontLocale, Frame, Rect, SegmentedItem, SonglistField, SonglistFlag,
    SonglistPage, TextField, tokens,
};

use super::ViewportWindow;
use crate::{
    platform::project_commands::invalid,
    project::{AdditionalFileEntry, Difficulty, ProjectResult, SonglistSettings, write_atomic},
};

const LANGUAGES: [&str; 5] = ["en", "ja", "ko", "zh-Hans", "zh-Hant"];
const SEARCH_LANGUAGES: [&str; 3] = ["en", "ja", "ko"];
const SOURCE_LANGUAGES: [&str; 2] = ["en", "ja"];

const SECTION_HEADER_H: f32 = 24.;
const SECTION_HEADER_GAP: f32 = 8.;
const SECTION_GAP: f32 = 18.;
const CARD_PAD_X: f32 = 18.;
const CARD_PAD_Y: f32 = 14.;
const ITEM_GAP: f32 = 14.;
const FIELD_ITEM_H: f32 = 88.;
const TOGGLE_ITEM_H: f32 = 52.;
const SEGMENT_ITEM_H: f32 = 88.;
const DIFF_BAR_H: f32 = 46.;
const DIFF_BAR_GAP: f32 = 16.;
const NOTE_H: f32 = 44.;
const BOTTOM_PAD: f32 = 12.;

pub(super) const PAGES: [(SonglistPage, Text); 4] = [
    (SonglistPage::Song, Text::Track),
    (SonglistPage::Resources, Text::PreviewAssets),
    (SonglistPage::Titles, Text::SongTitles),
    (SonglistPage::Difficulties, Text::Difficulty),
];

pub(super) struct SonglistDraft {
    pub page: SonglistPage,
    pub difficulty: Difficulty,
    settings: SonglistSettings,
    edits: BTreeMap<SonglistField, String>,
    inscribed_edit: Option<bool>,
    flag_edits: BTreeMap<SonglistFlag, bool>,
    world_unlock_edits: BTreeMap<u8, Option<bool>>,
    status: Option<Text>,
}

impl SonglistDraft {
    pub(super) fn new(settings: SonglistSettings, difficulty: Difficulty) -> Self {
        Self {
            page: SonglistPage::Song,
            difficulty,
            settings,
            edits: BTreeMap::new(),
            inscribed_edit: None,
            flag_edits: BTreeMap::new(),
            world_unlock_edits: BTreeMap::new(),
            status: None,
        }
    }

    pub(super) fn status(&self) -> Option<Text> {
        self.status
    }

    pub fn value(&self, field: SonglistField) -> String {
        if let Some(value) = self.edits.get(&field) {
            return value.clone();
        }
        let settings = &self.settings;
        use SonglistField::*;
        match field {
            Id => settings.id.clone(),
            Index => settings.idx.map(|idx| idx.to_string()).unwrap_or_default(),
            Artist => settings.artist.clone(),
            Pack => settings.pack.clone(),
            Purchase => settings.purchase.clone(),
            Bpm => settings.bpm.clone(),
            Version => settings.version.clone().unwrap_or_default(),
            Category => settings.category.clone(),
            SourceCopyright => settings.source_copyright.clone(),
            LimitedSaleEndTime => settings
                .limited_sale_end_time
                .map(|time| time.to_string())
                .unwrap_or_default(),
            Side => settings.side.to_string(),
            Background => settings.bg.clone(),
            InverseBackground => settings.bg_inverse.clone(),
            BgDaynightDay => settings.bg_daynight.day.clone(),
            BgDaynightNight => settings.bg_daynight.night.clone(),
            PreviewStart => settings.preview_start_ms.to_string(),
            PreviewEnd => settings.preview_end_ms.to_string(),
            Date => settings
                .date
                .map(|date| date.to_string())
                .unwrap_or_default(),
            AdditionalFiles => format_additional_files(&settings.additional_files),
            Title(index) => settings
                .title_localized
                .get(LANGUAGES[usize::from(index)])
                .cloned()
                .unwrap_or_default(),
            SearchTitle(index) => settings
                .search_title
                .get(SEARCH_LANGUAGES[usize::from(index)])
                .map(|values| values.join(", "))
                .unwrap_or_default(),
            SearchArtist(index) => settings
                .search_artist
                .get(SEARCH_LANGUAGES[usize::from(index)])
                .map(|values| values.join(", "))
                .unwrap_or_default(),
            SourceLocalized(index) => settings
                .source_localized
                .get(SOURCE_LANGUAGES[usize::from(index)])
                .cloned()
                .unwrap_or_default(),
            Rating(index) => settings.difficulties[usize::from(index)].rating.clone(),
            ChartDesigner(index) => settings.difficulties[usize::from(index)]
                .chart_designer
                .clone(),
            JacketDesigner(index) => settings.difficulties[usize::from(index)]
                .jacket_designer
                .clone(),
            DifficultyTitle(index) => settings.difficulties[usize::from(index)]
                .title_localized
                .get("en")
                .cloned()
                .unwrap_or_default(),
            DifficultyArtist(index) => settings.difficulties[usize::from(index)].artist.clone(),
            DifficultyBpm(index) => settings.difficulties[usize::from(index)].bpm.clone(),
            DifficultyBpmBase(index) => settings.difficulties[usize::from(index)]
                .bpm_base
                .map(|bpm| bpm.to_string())
                .unwrap_or_default(),
            DifficultyBg(index) => settings.difficulties[usize::from(index)].bg.clone(),
            DifficultyBgInverse(index) => {
                settings.difficulties[usize::from(index)].bg_inverse.clone()
            }
            DifficultyJacketNight(index) => settings.difficulties[usize::from(index)]
                .jacket_night
                .clone(),
            DifficultyHiddenUntil(index) => settings.difficulties[usize::from(index)]
                .hidden_until
                .clone(),
            DifficultyDate(index) => settings.difficulties[usize::from(index)]
                .date
                .map(|date| date.to_string())
                .unwrap_or_default(),
            DifficultyVersion(index) => settings.difficulties[usize::from(index)]
                .version
                .clone()
                .unwrap_or_default(),
        }
    }

    pub fn edit(&mut self, field: SonglistField, value: &str) {
        self.edits.insert(field, value.into());
        self.status = None;
    }

    pub fn toggle_inscribed(&mut self) {
        let previous = self.settings.difficulties[3].inscribed;
        let next = !self.inscribed();
        self.inscribed_edit = (next != previous).then_some(next);
        self.status = None;
    }

    fn inscribed(&self) -> bool {
        self.inscribed_edit
            .unwrap_or(self.settings.difficulties[3].inscribed)
    }

    pub fn toggle_flag(&mut self, flag: SonglistFlag) {
        let base = self.base_flag(flag);
        let next = !self.flag(flag);
        if next == base {
            self.flag_edits.remove(&flag);
        } else {
            self.flag_edits.insert(flag, next);
        }
        self.status = None;
    }

    fn base_flag(&self, flag: SonglistFlag) -> bool {
        use SonglistFlag::*;
        match flag {
            WorldUnlock => self.settings.world_unlock,
            RemoteDl => self.settings.remote_dl,
            NoStream => self.settings.no_stream,
            BydLocalUnlock => self.settings.byd_local_unlock,
            SonglistHidden => self.settings.songlist_hidden,
            Deleted => self.settings.deleted,
            JacketLocalized(index) => self
                .settings
                .jacket_localized
                .get(LANGUAGES[usize::from(index)])
                .copied()
                .unwrap_or(false),
            DifficultyLegacy11(index) => self.settings.difficulties[usize::from(index)].legacy11,
            DifficultyHiddenUntilUnlocked(index) => {
                self.settings.difficulties[usize::from(index)].hidden_until_unlocked
            }
            DifficultyPlusFingers(index) => {
                self.settings.difficulties[usize::from(index)].plus_fingers
            }
        }
    }

    fn flag(&self, flag: SonglistFlag) -> bool {
        self.flag_edits
            .get(&flag)
            .copied()
            .unwrap_or_else(|| self.base_flag(flag))
    }

    pub fn set_difficulty_world_unlock(&mut self, index: u8, value: Option<bool>) {
        let base = self.settings.difficulties[usize::from(index)].world_unlock;
        if value == base {
            self.world_unlock_edits.remove(&index);
        } else {
            self.world_unlock_edits.insert(index, value);
        }
        self.status = None;
    }

    fn difficulty_world_unlock(&self, index: u8) -> Option<bool> {
        self.world_unlock_edits
            .get(&index)
            .copied()
            .unwrap_or(self.settings.difficulties[usize::from(index)].world_unlock)
    }

    pub(super) fn pending_settings(
        &self,
        locale: FontLocale,
    ) -> ProjectResult<Option<SonglistSettings>> {
        (!self.edits.is_empty()
            || self.inscribed_edit.is_some()
            || !self.flag_edits.is_empty()
            || !self.world_unlock_edits.is_empty())
        .then(|| self.resolve(locale))
        .transpose()
    }

    pub(super) fn mark_saved(&mut self, settings: SonglistSettings) {
        self.settings = settings;
        self.edits.clear();
        self.inscribed_edit = None;
        self.flag_edits.clear();
        self.world_unlock_edits.clear();
        self.status = Some(Text::ProjectSettingsSaved);
    }

    fn resolve(&self, locale: FontLocale) -> ProjectResult<SonglistSettings> {
        use SonglistField::*;
        let mut settings = self.settings.clone();
        settings.difficulties[3].inscribed = self.inscribed();
        for (&flag, &value) in &self.flag_edits {
            use SonglistFlag::*;
            match flag {
                WorldUnlock => settings.world_unlock = value,
                RemoteDl => settings.remote_dl = value,
                NoStream => settings.no_stream = value,
                BydLocalUnlock => settings.byd_local_unlock = value,
                SonglistHidden => settings.songlist_hidden = value,
                Deleted => settings.deleted = value,
                JacketLocalized(index) => {
                    let language = LANGUAGES[usize::from(index)];
                    if value {
                        settings.jacket_localized.insert(language.into(), true);
                    } else {
                        settings.jacket_localized.remove(language);
                    }
                }
                DifficultyLegacy11(index) => {
                    settings.difficulties[usize::from(index)].legacy11 = value;
                }
                DifficultyHiddenUntilUnlocked(index) => {
                    settings.difficulties[usize::from(index)].hidden_until_unlocked = value;
                }
                DifficultyPlusFingers(index) => {
                    settings.difficulties[usize::from(index)].plus_fingers = value;
                }
            }
        }
        for (&index, &value) in &self.world_unlock_edits {
            settings.difficulties[usize::from(index)].world_unlock = value;
        }
        for (&field, value) in &self.edits {
            let trimmed = value.trim();
            match field {
                Id => settings.id.clone_from(value),
                Index => {
                    settings.idx = if trimmed.is_empty() {
                        None
                    } else {
                        Some(parse_integer(locale, trimmed, "idx")?)
                    };
                }
                Artist => settings.artist.clone_from(value),
                Pack => settings.pack.clone_from(value),
                Purchase => settings.purchase.clone_from(value),
                Bpm => settings.bpm.clone_from(value),
                Version => settings.version = (!trimmed.is_empty()).then(|| trimmed.to_owned()),
                Category => settings.category.clone_from(value),
                SourceCopyright => settings.source_copyright.clone_from(value),
                LimitedSaleEndTime => {
                    settings.limited_sale_end_time = if trimmed.is_empty() {
                        None
                    } else {
                        Some(parse_integer(locale, trimmed, "limitedSaleEndTime")?)
                    };
                }
                Side => settings.side = parse_integer(locale, trimmed, "side")?,
                Background => settings.bg.clone_from(value),
                InverseBackground => settings.bg_inverse.clone_from(value),
                BgDaynightDay => settings.bg_daynight.day.clone_from(value),
                BgDaynightNight => settings.bg_daynight.night.clone_from(value),
                PreviewStart => {
                    settings.preview_start_ms = parse_integer(locale, trimmed, "audioPreview")?
                }
                PreviewEnd => {
                    settings.preview_end_ms = parse_integer(locale, trimmed, "audioPreviewEnd")?
                }
                Date => {
                    settings.date = if trimmed.is_empty() {
                        None
                    } else {
                        Some(parse_integer(locale, trimmed, "date")?)
                    };
                }
                AdditionalFiles => {
                    settings.additional_files = parse_additional_files(locale, trimmed)?;
                }
                Title(index) => {
                    set_map_entry(
                        &mut settings.title_localized,
                        LANGUAGES[usize::from(index)],
                        trimmed,
                    );
                }
                SearchTitle(index) => {
                    set_keywords(
                        &mut settings.search_title,
                        SEARCH_LANGUAGES[usize::from(index)],
                        trimmed,
                    );
                }
                SearchArtist(index) => {
                    set_keywords(
                        &mut settings.search_artist,
                        SEARCH_LANGUAGES[usize::from(index)],
                        trimmed,
                    );
                }
                SourceLocalized(index) => {
                    set_map_entry(
                        &mut settings.source_localized,
                        SOURCE_LANGUAGES[usize::from(index)],
                        trimmed,
                    );
                }
                Rating(index) => settings.difficulties[usize::from(index)]
                    .rating
                    .clone_from(value),
                ChartDesigner(index) => settings.difficulties[usize::from(index)]
                    .chart_designer
                    .clone_from(value),
                JacketDesigner(index) => settings.difficulties[usize::from(index)]
                    .jacket_designer
                    .clone_from(value),
                DifficultyTitle(index) => {
                    set_map_entry(
                        &mut settings.difficulties[usize::from(index)].title_localized,
                        "en",
                        trimmed,
                    );
                }
                DifficultyArtist(index) => settings.difficulties[usize::from(index)]
                    .artist
                    .clone_from(value),
                DifficultyBpm(index) => settings.difficulties[usize::from(index)]
                    .bpm
                    .clone_from(value),
                DifficultyBpmBase(index) => {
                    settings.difficulties[usize::from(index)].bpm_base = if trimmed.is_empty() {
                        None
                    } else {
                        let bpm: f32 = trimmed
                            .parse()
                            .ok()
                            .filter(|v: &f32| v.is_finite() && *v > 0.0)
                            .ok_or_else(|| invalid(Text::InvalidDifficultyBpmBase.get(locale)))?;
                        Some(bpm)
                    };
                }
                DifficultyBg(index) => settings.difficulties[usize::from(index)]
                    .bg
                    .clone_from(value),
                DifficultyBgInverse(index) => settings.difficulties[usize::from(index)]
                    .bg_inverse
                    .clone_from(value),
                DifficultyJacketNight(index) => settings.difficulties[usize::from(index)]
                    .jacket_night
                    .clone_from(value),
                DifficultyHiddenUntil(index) => settings.difficulties[usize::from(index)]
                    .hidden_until
                    .clone_from(value),
                DifficultyDate(index) => {
                    settings.difficulties[usize::from(index)].date = if trimmed.is_empty() {
                        None
                    } else {
                        Some(parse_integer(locale, trimmed, "date")?)
                    };
                }
                DifficultyVersion(index) => {
                    settings.difficulties[usize::from(index)].version =
                        (!trimmed.is_empty()).then(|| trimmed.to_owned());
                }
            }
        }
        Ok(settings)
    }
}

fn set_map_entry(map: &mut BTreeMap<String, String>, key: &str, value: &str) {
    if value.is_empty() {
        map.remove(key);
    } else {
        map.insert(key.into(), value.to_owned());
    }
}

fn set_keywords(map: &mut BTreeMap<String, Vec<String>>, key: &str, value: &str) {
    let items: Vec<String> = value
        .split([',', '，', '、'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    if items.is_empty() {
        map.remove(key);
    } else {
        map.insert(key.into(), items);
    }
}

fn format_additional_files(entries: &[AdditionalFileEntry]) -> String {
    entries
        .iter()
        .map(|entry| format!("{}:{}", entry.file_name, entry.requirement))
        .collect::<Vec<_>>()
        .join(", ")
}

fn parse_additional_files(
    locale: FontLocale,
    input: &str,
) -> ProjectResult<Vec<AdditionalFileEntry>> {
    if input.is_empty() {
        return Ok(Vec::new());
    }
    let mut entries = Vec::new();
    for part in input.split([',', '，', ';', '；', '\n']) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let Some((file_name, requirement)) = part.split_once(':').or_else(|| part.split_once('：'))
        else {
            return Err(invalid(Text::InvalidAdditionalFiles.get(locale)));
        };
        let file_name = file_name.trim();
        let requirement = requirement.trim();
        if file_name.is_empty() || requirement.is_empty() {
            return Err(invalid(Text::InvalidAdditionalFiles.get(locale)));
        }
        entries.push(AdditionalFileEntry {
            file_name: file_name.to_owned(),
            requirement: requirement.to_owned(),
        });
    }
    Ok(entries)
}

fn parse_integer<T: FromStr>(locale: FontLocale, value: &str, name: &str) -> ProjectResult<T> {
    value
        .parse()
        .map_err(|_| invalid(&i18n::must_be_a_non_negative_integer(locale, name)))
}

impl ViewportWindow {
    pub(super) fn save_songlist_settings(&mut self) -> ProjectResult<()> {
        let Some(project_draft) = &self.ui.project_settings else {
            return Ok(());
        };
        let settings = project_draft.songlist.resolve(self.preferences.ui_locale)?;
        let project = self
            .chart
            .document
            .as_ref()
            .and_then(|doc| doc.project.as_ref())
            .ok_or_else(|| {
                invalid(Text::OpenAProjectFolderFirst.get(self.preferences.ui_locale))
            })?;
        project.save_songlist_settings(&settings)?;
        if let Some(project_draft) = &mut self.ui.project_settings {
            project_draft.songlist.mark_saved(settings);
        }
        Ok(())
    }

    pub(super) fn export_songlist(&mut self) -> ProjectResult<()> {
        let locale = self.preferences.ui_locale;
        let Some(project_draft) = &self.ui.project_settings else {
            return Ok(());
        };
        let settings = project_draft.songlist.resolve(locale)?;
        let project = self
            .chart
            .document
            .as_ref()
            .and_then(|doc| doc.project.as_ref())
            .ok_or_else(|| invalid(Text::OpenAProjectFolderFirst.get(locale)))?;
        let data = project.generate_songlist(&settings, locale)?;
        let root = project.root().to_path_buf();
        self.start_file_dialog(
            crate::platform::file_dialog::DialogRequest::SaveFile {
                title: Text::SaveSonglist.get(locale).into(),
                directory: Some(root),
                file_name: Some("songlist".into()),
                filters: Vec::new(),
            },
            crate::platform::file_dialog::DialogPurpose::ExportSonglist { data },
        );
        Ok(())
    }

    pub(super) fn finish_export_songlist(
        &mut self,
        path: &std::path::Path,
        data: &[u8],
    ) -> ProjectResult<()> {
        write_atomic(path, data)?;
        if let Some(project_draft) = &mut self.ui.project_settings {
            project_draft.songlist.status = Some(Text::SonglistExported);
        }
        Ok(())
    }
}

enum SectionHeading {
    Localized(Text),
    Raw(&'static str),
}

impl SectionHeading {
    fn resolve(&self, locale: FontLocale) -> &'static str {
        match self {
            Self::Localized(text) => text.get(locale),
            Self::Raw(raw) => raw,
        }
    }
}

enum CardItem {
    Field {
        key: &'static str,
        hint: Text,
        field: SonglistField,
    },
    Toggle {
        key: &'static str,
        hint: Text,
        action: Action,
        on: bool,
    },
    WorldUnlock {
        index: u8,
        current: Option<bool>,
    },
}

impl CardItem {
    fn height(&self) -> f32 {
        match self {
            Self::Field { .. } => FIELD_ITEM_H,
            Self::Toggle { .. } => TOGGLE_ITEM_H,
            Self::WorldUnlock { .. } => SEGMENT_ITEM_H,
        }
    }
}

struct Section {
    heading: SectionHeading,
    items: Vec<CardItem>,
}

impl Section {
    fn card_height(&self) -> f32 {
        let items_h: f32 = self.items.iter().map(CardItem::height).sum();
        let gaps_h = self.items.len().saturating_sub(1) as f32 * ITEM_GAP;
        CARD_PAD_Y * 2. + items_h + gaps_h
    }

    fn total_height(&self) -> f32 {
        SECTION_HEADER_H + SECTION_HEADER_GAP + self.card_height()
    }
}

fn field_item(key: &'static str, hint: Text, field: SonglistField) -> CardItem {
    CardItem::Field { key, hint, field }
}

fn flag_item(draft: &SonglistDraft, key: &'static str, hint: Text, flag: SonglistFlag) -> CardItem {
    CardItem::Toggle {
        key,
        hint,
        action: Action::SonglistFlag(flag),
        on: draft.flag(flag),
    }
}

fn page_sections(draft: &SonglistDraft) -> Vec<Section> {
    use SonglistField::*;
    use SonglistFlag::*;
    match draft.page {
        SonglistPage::Song => vec![
            Section {
                heading: SectionHeading::Localized(Text::SonglistSectionCore),
                items: vec![
                    field_item("id", Text::SonglistHintId, Id),
                    field_item("idx", Text::SonglistHintIdx, Index),
                    field_item("artist", Text::SonglistHintArtist, Artist),
                    field_item("bpm", Text::SonglistHintBpm, Bpm),
                ],
            },
            Section {
                heading: SectionHeading::Localized(Text::SonglistSectionPackRelease),
                items: vec![
                    field_item("set", Text::SonglistHintSet, Pack),
                    field_item("purchase", Text::SonglistHintPurchase, Purchase),
                    field_item("date", Text::SonglistHintDate, Date),
                    field_item("version", Text::SonglistHintVersion, Version),
                    field_item("category", Text::SonglistHintCategory, Category),
                    field_item(
                        "source_copyright",
                        Text::SonglistHintSourceCopyright,
                        SourceCopyright,
                    ),
                    field_item(
                        "limitedSaleEndTime",
                        Text::SonglistHintLimitedSaleEndTime,
                        LimitedSaleEndTime,
                    ),
                ],
            },
            Section {
                heading: SectionHeading::Localized(Text::SonglistSectionFlags),
                items: vec![
                    flag_item(
                        draft,
                        "world_unlock",
                        Text::SonglistHintWorldUnlock,
                        WorldUnlock,
                    ),
                    flag_item(draft, "remote_dl", Text::SonglistHintRemoteDl, RemoteDl),
                    flag_item(draft, "no_stream", Text::SonglistHintNoStream, NoStream),
                    flag_item(
                        draft,
                        "byd_local_unlock",
                        Text::SonglistHintBydLocalUnlock,
                        BydLocalUnlock,
                    ),
                    flag_item(
                        draft,
                        "songlist_hidden",
                        Text::SonglistHintSonglistHidden,
                        SonglistHidden,
                    ),
                    flag_item(draft, "deleted", Text::SonglistHintDeleted, Deleted),
                ],
            },
        ],
        SonglistPage::Resources => vec![
            Section {
                heading: SectionHeading::Localized(Text::SonglistSectionPreview),
                items: vec![
                    field_item("audioPreview", Text::SonglistHintAudioPreview, PreviewStart),
                    field_item(
                        "audioPreviewEnd",
                        Text::SonglistHintAudioPreviewEnd,
                        PreviewEnd,
                    ),
                ],
            },
            Section {
                heading: SectionHeading::Localized(Text::SonglistSectionBackgrounds),
                items: vec![
                    field_item("side", Text::SonglistHintSide, Side),
                    field_item("bg", Text::SonglistHintBg, Background),
                    field_item("bg_inverse", Text::SonglistHintBgInverse, InverseBackground),
                    field_item(
                        "bg_daynight.day",
                        Text::SonglistHintBgDaynightDay,
                        BgDaynightDay,
                    ),
                    field_item(
                        "bg_daynight.night",
                        Text::SonglistHintBgDaynightNight,
                        BgDaynightNight,
                    ),
                ],
            },
            Section {
                heading: SectionHeading::Raw("jacket_localized"),
                items: [
                    "jacket_localized.en",
                    "jacket_localized.ja",
                    "jacket_localized.ko",
                    "jacket_localized.zh-Hans",
                    "jacket_localized.zh-Hant",
                ]
                .into_iter()
                .enumerate()
                .map(|(index, key)| {
                    flag_item(
                        draft,
                        key,
                        Text::SonglistHintJacketLocalized,
                        JacketLocalized(index as u8),
                    )
                })
                .collect(),
            },
            Section {
                heading: SectionHeading::Raw("additional_files"),
                items: vec![field_item(
                    "additional_files",
                    Text::SonglistHintAdditionalFiles,
                    AdditionalFiles,
                )],
            },
        ],
        SonglistPage::Titles => vec![
            Section {
                heading: SectionHeading::Raw("title_localized"),
                items: [
                    ("title_localized.en", Text::SonglistHintTitleEn),
                    ("title_localized.ja", Text::SonglistHintTitleJa),
                    ("title_localized.ko", Text::SonglistHintTitleKo),
                    ("title_localized.zh-Hans", Text::SonglistHintTitleZhHans),
                    ("title_localized.zh-Hant", Text::SonglistHintTitleZhHant),
                ]
                .into_iter()
                .enumerate()
                .map(|(index, (key, hint))| field_item(key, hint, Title(index as u8)))
                .collect(),
            },
            Section {
                heading: SectionHeading::Raw("search_title"),
                items: ["search_title.en", "search_title.ja", "search_title.ko"]
                    .into_iter()
                    .enumerate()
                    .map(|(index, key)| {
                        field_item(key, Text::SonglistHintSearchTitle, SearchTitle(index as u8))
                    })
                    .collect(),
            },
            Section {
                heading: SectionHeading::Raw("search_artist"),
                items: ["search_artist.en", "search_artist.ja", "search_artist.ko"]
                    .into_iter()
                    .enumerate()
                    .map(|(index, key)| {
                        field_item(
                            key,
                            Text::SonglistHintSearchArtist,
                            SearchArtist(index as u8),
                        )
                    })
                    .collect(),
            },
            Section {
                heading: SectionHeading::Raw("source_localized"),
                items: [
                    ("source_localized.en", Text::SonglistHintSourceEn),
                    ("source_localized.ja", Text::SonglistHintSourceJa),
                ]
                .into_iter()
                .enumerate()
                .map(|(index, (key, hint))| field_item(key, hint, SourceLocalized(index as u8)))
                .collect(),
            },
        ],
        SonglistPage::Difficulties => {
            let selected = draft.difficulty.index() as u8;
            let mut rules = Vec::new();
            if selected == 3 {
                rules.push(CardItem::Toggle {
                    key: "ratingClassAlias",
                    hint: Text::SonglistHintDiffInscribed,
                    action: Action::SonglistInscribed,
                    on: draft.inscribed(),
                });
            }
            rules.push(flag_item(
                draft,
                "legacy11",
                Text::SonglistHintDiffLegacy11,
                DifficultyLegacy11(selected),
            ));
            rules.push(flag_item(
                draft,
                "hidden_until_unlocked",
                Text::SonglistHintDiffHiddenUntilUnlocked,
                DifficultyHiddenUntilUnlocked(selected),
            ));
            rules.push(field_item(
                "hidden_until",
                Text::SonglistHintDiffHiddenUntil,
                DifficultyHiddenUntil(selected),
            ));
            rules.push(CardItem::WorldUnlock {
                index: selected,
                current: draft.difficulty_world_unlock(selected),
            });
            rules.push(flag_item(
                draft,
                "plusFingers",
                Text::SonglistHintDiffPlusFingers,
                DifficultyPlusFingers(selected),
            ));

            vec![
                Section {
                    heading: SectionHeading::Localized(Text::SonglistSectionDiffCore),
                    items: vec![
                        field_item("rating", Text::SonglistHintDiffRating, Rating(selected)),
                        field_item(
                            "chartDesigner",
                            Text::SonglistHintDiffChartDesigner,
                            ChartDesigner(selected),
                        ),
                        field_item(
                            "jacketDesigner",
                            Text::SonglistHintDiffJacketDesigner,
                            JacketDesigner(selected),
                        ),
                    ],
                },
                Section {
                    heading: SectionHeading::Localized(Text::SonglistSectionDiffRules),
                    items: rules,
                },
                Section {
                    heading: SectionHeading::Localized(Text::SonglistSectionDiffOverrides),
                    items: vec![
                        field_item(
                            "title_localized.en",
                            Text::SonglistHintDiffTitleEn,
                            DifficultyTitle(selected),
                        ),
                        field_item(
                            "artist",
                            Text::SonglistHintDiffArtist,
                            DifficultyArtist(selected),
                        ),
                        field_item("bpm", Text::SonglistHintDiffBpm, DifficultyBpm(selected)),
                        field_item(
                            "bpm_base",
                            Text::SonglistHintDiffBpmBase,
                            DifficultyBpmBase(selected),
                        ),
                        field_item("bg", Text::SonglistHintDiffBg, DifficultyBg(selected)),
                        field_item(
                            "bg_inverse",
                            Text::SonglistHintDiffBgInverse,
                            DifficultyBgInverse(selected),
                        ),
                        field_item(
                            "jacket_night",
                            Text::SonglistHintDiffJacketNight,
                            DifficultyJacketNight(selected),
                        ),
                        field_item("date", Text::SonglistHintDiffDate, DifficultyDate(selected)),
                        field_item(
                            "version",
                            Text::SonglistHintDiffVersion,
                            DifficultyVersion(selected),
                        ),
                    ],
                },
            ]
        }
    }
}

pub(super) fn songlist_content_height(draft: &SonglistDraft) -> f32 {
    let sections = page_sections(draft);
    let mut height = 0.;
    if draft.page == SonglistPage::Difficulties {
        height += DIFF_BAR_H + DIFF_BAR_GAP;
    }
    height += sections.iter().map(Section::total_height).sum::<f32>();
    height += sections.len().saturating_sub(1) as f32 * SECTION_GAP;
    if draft.page == SonglistPage::Difficulties {
        height += SECTION_GAP + NOTE_H;
    }
    height + BOTTOM_PAD
}

pub(super) fn draw_songlist_fields_with_focus(
    frame: &mut Frame,
    draft: &SonglistDraft,
    left: f32,
    list: Rect,
    focus: Option<(TextField, &str, EditMark)>,
) {
    let locale = frame.font_locale;
    let width = list.width;
    let mut y = list.y;

    if draft.page == SonglistPage::Difficulties {
        let selected = draft.difficulty.index() as u8;
        let diff_items: Vec<_> = ["PST", "PRS", "FTR", "BYD / INS", "ETR"]
            .into_iter()
            .enumerate()
            .map(|(index, label)| {
                SegmentedItem::new(
                    Action::SonglistDifficulty(index as u8),
                    label,
                    index as u8 == selected,
                )
            })
            .collect();
        frame.segmented_control(
            Rect::new(left, y, width, DIFF_BAR_H),
            &diff_items,
            tokens::FONT_BUTTON,
        );
        y += DIFF_BAR_H + DIFF_BAR_GAP;
    }

    let sections = page_sections(draft);
    for (section_idx, section) in sections.iter().enumerate() {
        if section_idx > 0 {
            y += SECTION_GAP;
        }
        frame.strong_text(
            Rect::new(left + 4., y, (width - 8.).max(0.), SECTION_HEADER_H),
            section.heading.resolve(locale),
            tokens::FONT_SUBTITLE,
            frame.colors.secondary,
            Align::Left,
        );
        y += SECTION_HEADER_H + SECTION_HEADER_GAP;

        let card_h = section.card_height();
        let card = Rect::new(left, y, width, card_h);
        frame.card_section(card);

        let inner_x = card.x + CARD_PAD_X;
        let inner_w = (card.width - CARD_PAD_X * 2.).max(0.);
        let mut item_y = card.y + CARD_PAD_Y;

        for (item_idx, item) in section.items.iter().enumerate() {
            if item_idx > 0 {
                frame.divider(Rect::new(
                    inner_x,
                    item_y - ITEM_GAP * 0.5 - 0.5,
                    inner_w,
                    1.,
                ));
            }
            match *item {
                CardItem::Field { key, hint, field } => {
                    frame.strong_text(
                        Rect::new(inner_x, item_y, inner_w, 22.),
                        key,
                        tokens::FONT_BODY,
                        frame.colors.text,
                        Align::Left,
                    );
                    frame.text(
                        Rect::new(inner_x, item_y + 22., inner_w, 20.),
                        hint.get(locale),
                        tokens::FONT_CAPTION,
                        frame.colors.secondary,
                        Align::Left,
                    );
                    let entry = Rect::new(inner_x, item_y + 46., inner_w, 40.);
                    let tf = TextField::Songlist(field);
                    if let Some((_, text, mark)) = focus.filter(|(active, ..)| *active == tf) {
                        frame.focused_field(entry, tf, text, mark);
                    } else {
                        let value = frame.label_value(|| draft.value(field));
                        frame.field(entry, tf, &value, true);
                    }
                }
                CardItem::Toggle {
                    key,
                    hint,
                    action,
                    on,
                } => {
                    let text_w = (inner_w - tokens::TOGGLE_WIDTH - 16.).max(0.);
                    frame.strong_text(
                        Rect::new(inner_x, item_y + 2., text_w, 24.),
                        key,
                        tokens::FONT_BODY,
                        frame.colors.text,
                        Align::Left,
                    );
                    frame.text(
                        Rect::new(inner_x, item_y + 26., text_w, 22.),
                        hint.get(locale),
                        tokens::FONT_CAPTION,
                        frame.colors.secondary,
                        Align::Left,
                    );
                    let switch = Rect::new(
                        inner_x + inner_w - tokens::TOGGLE_WIDTH,
                        item_y + (TOGGLE_ITEM_H - tokens::TOGGLE_HEIGHT) * 0.5,
                        tokens::TOGGLE_WIDTH,
                        tokens::TOGGLE_HEIGHT,
                    );
                    frame.toggle(switch, action, on);
                }
                CardItem::WorldUnlock { index, current } => {
                    frame.strong_text(
                        Rect::new(inner_x, item_y, inner_w, 22.),
                        "world_unlock",
                        tokens::FONT_BODY,
                        frame.colors.text,
                        Align::Left,
                    );
                    frame.text(
                        Rect::new(inner_x, item_y + 22., inner_w, 20.),
                        Text::SonglistHintDiffWorldUnlock.get(locale),
                        tokens::FONT_CAPTION,
                        frame.colors.secondary,
                        Align::Left,
                    );
                    let wu_items = [
                        SegmentedItem::new(
                            Action::SonglistDifficultyWorldUnlock(index, None),
                            Text::SonglistInherit.get(locale),
                            current.is_none(),
                        ),
                        SegmentedItem::new(
                            Action::SonglistDifficultyWorldUnlock(index, Some(false)),
                            "false",
                            current == Some(false),
                        ),
                        SegmentedItem::new(
                            Action::SonglistDifficultyWorldUnlock(index, Some(true)),
                            "true",
                            current == Some(true),
                        ),
                    ];
                    frame.segmented_control(
                        Rect::new(inner_x, item_y + 46., inner_w, 40.),
                        &wu_items,
                        tokens::FONT_CAPTION,
                    );
                }
            }
            item_y += item.height() + ITEM_GAP;
        }
        y += card_h;
    }

    if draft.page == SonglistPage::Difficulties {
        y += SECTION_GAP;
        let note_card = Rect::new(left, y, width, NOTE_H);
        frame.card_section(note_card);
        frame.text(
            Rect::new(
                note_card.x + CARD_PAD_X,
                note_card.y + 8.,
                (note_card.width - CARD_PAD_X * 2.).max(0.),
                NOTE_H - 16.,
            ),
            Text::SonglistHintDiffAutoOverrides.get(locale),
            tokens::FONT_CAPTION,
            frame.colors.secondary,
            Align::Left,
        );
    }
}
