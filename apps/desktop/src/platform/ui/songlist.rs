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

const FIELD_STRIDE: f32 = 76.;
const TOGGLE_STRIDE: f32 = 62.;
const SEGMENT_STRIDE: f32 = 76.;
const DIVIDER_STRIDE: f32 = 16.;
const DIFF_BAR_STRIDE: f32 = 60.;
const NOTE_STRIDE: f32 = 34.;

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
            Index => settings.idx.to_string(),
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
                Index => settings.idx = parse_integer(locale, trimmed, "idx")?,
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

pub(super) fn songlist_content_height(draft: &SonglistDraft) -> f32 {
    match draft.page {
        SonglistPage::Song => 11. * FIELD_STRIDE + DIVIDER_STRIDE + 6. * TOGGLE_STRIDE,
        SonglistPage::Resources => {
            7. * FIELD_STRIDE + DIVIDER_STRIDE + 5. * TOGGLE_STRIDE + DIVIDER_STRIDE + FIELD_STRIDE
        }
        SonglistPage::Titles => {
            5. * FIELD_STRIDE
                + DIVIDER_STRIDE
                + 6. * FIELD_STRIDE
                + DIVIDER_STRIDE
                + 2. * FIELD_STRIDE
        }
        SonglistPage::Difficulties => {
            let inscribed = if draft.difficulty.index() == 3 {
                TOGGLE_STRIDE
            } else {
                0.
            };
            DIFF_BAR_STRIDE
                + 3. * FIELD_STRIDE
                + inscribed
                + 2. * TOGGLE_STRIDE
                + FIELD_STRIDE
                + SEGMENT_STRIDE
                + DIVIDER_STRIDE
                + 9. * FIELD_STRIDE
                + TOGGLE_STRIDE
                + NOTE_STRIDE
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_annotated_field(
    frame: &mut Frame,
    left: f32,
    y: &mut f32,
    width: f32,
    key: &str,
    hint: &str,
    field: SonglistField,
    draft: &SonglistDraft,
    focus: Option<(TextField, &str, EditMark)>,
) {
    let label_w = (width * 0.44).clamp(180., 265.);
    frame.strong_text(
        Rect::new(left, *y, (label_w - 12.).max(0.), 40.),
        key,
        tokens::FONT_BODY,
        frame.colors.text,
        Align::Left,
    );
    let entry = Rect::new(left + label_w, *y, (width - label_w).max(0.), 40.);
    let tf = TextField::Songlist(field);
    if let Some((_, text, mark)) = focus.filter(|(active, ..)| *active == tf) {
        frame.focused_field(entry, tf, text, mark);
    } else {
        let value = frame.label_value(|| draft.value(field));
        frame.field(entry, tf, &value, true);
    }
    frame.text(
        Rect::new(left, *y + 42., width, 24.),
        hint,
        tokens::FONT_CAPTION,
        frame.colors.secondary,
        Align::Left,
    );
    *y += FIELD_STRIDE;
}

#[allow(clippy::too_many_arguments)]
fn draw_annotated_toggle(
    frame: &mut Frame,
    left: f32,
    y: &mut f32,
    width: f32,
    key: &str,
    hint: &str,
    action: Action,
    on: bool,
) {
    frame.strong_text(
        Rect::new(left, *y, (width - tokens::TOGGLE_WIDTH - 16.).max(0.), 32.),
        key,
        tokens::FONT_BODY,
        frame.colors.text,
        Align::Left,
    );
    let switch = Rect::new(
        left + width - tokens::TOGGLE_WIDTH,
        *y + (32. - tokens::TOGGLE_HEIGHT) * 0.5,
        tokens::TOGGLE_WIDTH,
        tokens::TOGGLE_HEIGHT,
    );
    frame.toggle(switch, action, on);
    frame.text(
        Rect::new(left, *y + 32., width, 24.),
        hint,
        tokens::FONT_CAPTION,
        frame.colors.secondary,
        Align::Left,
    );
    *y += TOGGLE_STRIDE;
}

fn draw_divider(frame: &mut Frame, left: f32, y: &mut f32, width: f32) {
    frame.divider(Rect::new(left, *y + 4., width, 1.5));
    *y += DIVIDER_STRIDE;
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
    use SonglistField::*;
    use SonglistFlag::*;

    match draft.page {
        SonglistPage::Song => {
            for (key, hint, field) in [
                ("id", Text::SonglistHintId, Id),
                ("idx", Text::SonglistHintIdx, Index),
                ("artist", Text::SonglistHintArtist, Artist),
                ("bpm", Text::SonglistHintBpm, Bpm),
                ("set", Text::SonglistHintSet, Pack),
                ("purchase", Text::SonglistHintPurchase, Purchase),
                ("date", Text::SonglistHintDate, Date),
                ("version", Text::SonglistHintVersion, Version),
                ("category", Text::SonglistHintCategory, Category),
                (
                    "source_copyright",
                    Text::SonglistHintSourceCopyright,
                    SourceCopyright,
                ),
                (
                    "limitedSaleEndTime",
                    Text::SonglistHintLimitedSaleEndTime,
                    LimitedSaleEndTime,
                ),
            ] {
                draw_annotated_field(
                    frame,
                    left,
                    &mut y,
                    width,
                    key,
                    hint.get(locale),
                    field,
                    draft,
                    focus,
                );
            }
            draw_divider(frame, left, &mut y, width);
            for (key, hint, flag) in [
                ("world_unlock", Text::SonglistHintWorldUnlock, WorldUnlock),
                ("remote_dl", Text::SonglistHintRemoteDl, RemoteDl),
                ("no_stream", Text::SonglistHintNoStream, NoStream),
                (
                    "byd_local_unlock",
                    Text::SonglistHintBydLocalUnlock,
                    BydLocalUnlock,
                ),
                (
                    "songlist_hidden",
                    Text::SonglistHintSonglistHidden,
                    SonglistHidden,
                ),
                ("deleted", Text::SonglistHintDeleted, Deleted),
            ] {
                draw_annotated_toggle(
                    frame,
                    left,
                    &mut y,
                    width,
                    key,
                    hint.get(locale),
                    Action::SonglistFlag(flag),
                    draft.flag(flag),
                );
            }
        }
        SonglistPage::Resources => {
            for (key, hint, field) in [
                ("audioPreview", Text::SonglistHintAudioPreview, PreviewStart),
                (
                    "audioPreviewEnd",
                    Text::SonglistHintAudioPreviewEnd,
                    PreviewEnd,
                ),
                ("side", Text::SonglistHintSide, Side),
                ("bg", Text::SonglistHintBg, Background),
                ("bg_inverse", Text::SonglistHintBgInverse, InverseBackground),
                (
                    "bg_daynight.day",
                    Text::SonglistHintBgDaynightDay,
                    BgDaynightDay,
                ),
                (
                    "bg_daynight.night",
                    Text::SonglistHintBgDaynightNight,
                    BgDaynightNight,
                ),
            ] {
                draw_annotated_field(
                    frame,
                    left,
                    &mut y,
                    width,
                    key,
                    hint.get(locale),
                    field,
                    draft,
                    focus,
                );
            }
            draw_divider(frame, left, &mut y, width);
            for (index, key) in [
                "jacket_localized.en",
                "jacket_localized.ja",
                "jacket_localized.ko",
                "jacket_localized.zh-Hans",
                "jacket_localized.zh-Hant",
            ]
            .into_iter()
            .enumerate()
            {
                let flag = JacketLocalized(index as u8);
                draw_annotated_toggle(
                    frame,
                    left,
                    &mut y,
                    width,
                    key,
                    Text::SonglistHintJacketLocalized.get(locale),
                    Action::SonglistFlag(flag),
                    draft.flag(flag),
                );
            }
            draw_divider(frame, left, &mut y, width);
            draw_annotated_field(
                frame,
                left,
                &mut y,
                width,
                "additional_files",
                Text::SonglistHintAdditionalFiles.get(locale),
                AdditionalFiles,
                draft,
                focus,
            );
        }
        SonglistPage::Titles => {
            for (index, (key, hint)) in [
                ("title_localized.en", Text::SonglistHintTitleEn),
                ("title_localized.ja", Text::SonglistHintTitleJa),
                ("title_localized.ko", Text::SonglistHintTitleKo),
                ("title_localized.zh-Hans", Text::SonglistHintTitleZhHans),
                ("title_localized.zh-Hant", Text::SonglistHintTitleZhHant),
            ]
            .into_iter()
            .enumerate()
            {
                draw_annotated_field(
                    frame,
                    left,
                    &mut y,
                    width,
                    key,
                    hint.get(locale),
                    Title(index as u8),
                    draft,
                    focus,
                );
            }
            draw_divider(frame, left, &mut y, width);
            for (index, key) in ["search_title.en", "search_title.ja", "search_title.ko"]
                .into_iter()
                .enumerate()
            {
                draw_annotated_field(
                    frame,
                    left,
                    &mut y,
                    width,
                    key,
                    Text::SonglistHintSearchTitle.get(locale),
                    SearchTitle(index as u8),
                    draft,
                    focus,
                );
            }
            for (index, key) in ["search_artist.en", "search_artist.ja", "search_artist.ko"]
                .into_iter()
                .enumerate()
            {
                draw_annotated_field(
                    frame,
                    left,
                    &mut y,
                    width,
                    key,
                    Text::SonglistHintSearchArtist.get(locale),
                    SearchArtist(index as u8),
                    draft,
                    focus,
                );
            }
            draw_divider(frame, left, &mut y, width);
            for (index, (key, hint)) in [
                ("source_localized.en", Text::SonglistHintSourceEn),
                ("source_localized.ja", Text::SonglistHintSourceJa),
            ]
            .into_iter()
            .enumerate()
            {
                draw_annotated_field(
                    frame,
                    left,
                    &mut y,
                    width,
                    key,
                    hint.get(locale),
                    SourceLocalized(index as u8),
                    draft,
                    focus,
                );
            }
        }
        SonglistPage::Difficulties => {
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
                Rect::new(left, y, width, 48.),
                &diff_items,
                tokens::FONT_BUTTON,
            );
            y += DIFF_BAR_STRIDE;

            for (key, hint, field) in [
                ("rating", Text::SonglistHintDiffRating, Rating(selected)),
                (
                    "chartDesigner",
                    Text::SonglistHintDiffChartDesigner,
                    ChartDesigner(selected),
                ),
                (
                    "jacketDesigner",
                    Text::SonglistHintDiffJacketDesigner,
                    JacketDesigner(selected),
                ),
            ] {
                draw_annotated_field(
                    frame,
                    left,
                    &mut y,
                    width,
                    key,
                    hint.get(locale),
                    field,
                    draft,
                    focus,
                );
            }
            if selected == 3 {
                draw_annotated_toggle(
                    frame,
                    left,
                    &mut y,
                    width,
                    "ratingClassAlias",
                    Text::SonglistHintDiffInscribed.get(locale),
                    Action::SonglistInscribed,
                    draft.inscribed(),
                );
            }
            draw_annotated_toggle(
                frame,
                left,
                &mut y,
                width,
                "legacy11",
                Text::SonglistHintDiffLegacy11.get(locale),
                Action::SonglistFlag(DifficultyLegacy11(selected)),
                draft.flag(DifficultyLegacy11(selected)),
            );
            draw_annotated_toggle(
                frame,
                left,
                &mut y,
                width,
                "hidden_until_unlocked",
                Text::SonglistHintDiffHiddenUntilUnlocked.get(locale),
                Action::SonglistFlag(DifficultyHiddenUntilUnlocked(selected)),
                draft.flag(DifficultyHiddenUntilUnlocked(selected)),
            );
            draw_annotated_field(
                frame,
                left,
                &mut y,
                width,
                "hidden_until",
                Text::SonglistHintDiffHiddenUntil.get(locale),
                DifficultyHiddenUntil(selected),
                draft,
                focus,
            );

            let label_w = (width * 0.44).clamp(180., 265.);
            let current_wu = draft.difficulty_world_unlock(selected);
            frame.strong_text(
                Rect::new(left, y, (label_w - 12.).max(0.), 40.),
                "world_unlock",
                tokens::FONT_BODY,
                frame.colors.text,
                Align::Left,
            );
            let wu_items = [
                SegmentedItem::new(
                    Action::SonglistDifficultyWorldUnlock(selected, None),
                    Text::SonglistInherit.get(locale),
                    current_wu.is_none(),
                ),
                SegmentedItem::new(
                    Action::SonglistDifficultyWorldUnlock(selected, Some(false)),
                    "false",
                    current_wu == Some(false),
                ),
                SegmentedItem::new(
                    Action::SonglistDifficultyWorldUnlock(selected, Some(true)),
                    "true",
                    current_wu == Some(true),
                ),
            ];
            frame.segmented_control(
                Rect::new(left + label_w, y, (width - label_w).max(0.), 40.),
                &wu_items,
                tokens::FONT_CAPTION,
            );
            frame.text(
                Rect::new(left, y + 42., width, 24.),
                Text::SonglistHintDiffWorldUnlock.get(locale),
                tokens::FONT_CAPTION,
                frame.colors.secondary,
                Align::Left,
            );
            y += SEGMENT_STRIDE;

            draw_divider(frame, left, &mut y, width);
            for (key, hint, field) in [
                (
                    "title_localized.en",
                    Text::SonglistHintDiffTitleEn,
                    DifficultyTitle(selected),
                ),
                (
                    "artist",
                    Text::SonglistHintDiffArtist,
                    DifficultyArtist(selected),
                ),
                ("bpm", Text::SonglistHintDiffBpm, DifficultyBpm(selected)),
                (
                    "bpm_base",
                    Text::SonglistHintDiffBpmBase,
                    DifficultyBpmBase(selected),
                ),
                ("bg", Text::SonglistHintDiffBg, DifficultyBg(selected)),
                (
                    "bg_inverse",
                    Text::SonglistHintDiffBgInverse,
                    DifficultyBgInverse(selected),
                ),
                (
                    "jacket_night",
                    Text::SonglistHintDiffJacketNight,
                    DifficultyJacketNight(selected),
                ),
                ("date", Text::SonglistHintDiffDate, DifficultyDate(selected)),
                (
                    "version",
                    Text::SonglistHintDiffVersion,
                    DifficultyVersion(selected),
                ),
            ] {
                draw_annotated_field(
                    frame,
                    left,
                    &mut y,
                    width,
                    key,
                    hint.get(locale),
                    field,
                    draft,
                    focus,
                );
            }
            draw_annotated_toggle(
                frame,
                left,
                &mut y,
                width,
                "plusFingers",
                Text::SonglistHintDiffPlusFingers.get(locale),
                Action::SonglistFlag(DifficultyPlusFingers(selected)),
                draft.flag(DifficultyPlusFingers(selected)),
            );
            frame.text(
                Rect::new(left, y, width, 28.),
                Text::SonglistHintDiffAutoOverrides.get(locale),
                tokens::FONT_CAPTION,
                frame.colors.secondary,
                Align::Left,
            );
        }
    }
}
