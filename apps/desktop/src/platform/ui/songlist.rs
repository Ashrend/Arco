use arco_presentation::ui::i18n::{self, Text};
use std::{collections::BTreeMap, str::FromStr};

use arco_presentation::ui::{
    Action, Align, Frame, Layout, Panel, Rect, SegmentedItem, SonglistField, SonglistPage,
    TextField, tokens,
};

use super::{ViewportWindow, panels::songlist_drawer};
use crate::{
    platform::project_commands::invalid,
    project::{Difficulty, Project, ProjectResult, SonglistSettings, write_atomic},
};

const LANGUAGES: [&str; 5] = ["en", "ja", "ko", "zh-Hans", "zh-Hant"];
const PAGES: [(SonglistPage, Text); 4] = [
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
    status: Option<Text>,
}

impl SonglistDraft {
    fn new(settings: SonglistSettings, difficulty: Difficulty) -> Self {
        Self {
            page: SonglistPage::Song,
            difficulty,
            settings,
            edits: BTreeMap::new(),
            status: None,
        }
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
            Pack => settings.pack.clone(),
            Purchase => settings.purchase.clone(),
            Bpm => settings.bpm.clone(),
            Version => settings.version.clone().unwrap_or_default(),
            Side => settings.side.to_string(),
            Background => settings.bg.clone(),
            InverseBackground => settings.bg_inverse.clone(),
            PreviewStart => settings.preview_start_ms.to_string(),
            PreviewEnd => settings.preview_end_ms.to_string(),
            Date => settings
                .date
                .map(|date| date.to_string())
                .unwrap_or_default(),
            Title(index) => settings
                .title_localized
                .get(LANGUAGES[usize::from(index)])
                .cloned()
                .unwrap_or_default(),
            Rating(index) => settings.difficulties[usize::from(index)].rating.clone(),
            ChartDesigner(index) => settings.difficulties[usize::from(index)]
                .chart_designer
                .clone(),
            JacketDesigner(index) => settings.difficulties[usize::from(index)]
                .jacket_designer
                .clone(),
        }
    }

    pub fn edit(&mut self, field: SonglistField, value: &str) {
        self.edits.insert(field, value.into());
        self.status = None;
    }

    pub fn toggle_inscribed(&mut self) {
        let difficulty = &mut self.settings.difficulties[3];
        difficulty.inscribed = !difficulty.inscribed;
        self.status = None;
    }

    fn resolve(
        &self,
        locale: arco_presentation::ui::FontLocale,
    ) -> ProjectResult<SonglistSettings> {
        use SonglistField::*;
        let mut settings = self.settings.clone();
        for (&field, value) in &self.edits {
            match field {
                Id => settings.id.clone_from(value),
                Index => {
                    settings.idx = parse_integer(locale, value, Text::TrackNumber.get(locale))?
                }
                Pack => settings.pack.clone_from(value),
                Purchase => settings.purchase.clone_from(value),
                Bpm => settings.bpm.clone_from(value),
                Version => settings.version = (!value.is_empty()).then(|| value.clone()),
                Side => {
                    settings.side = parse_integer(locale, value, Text::SideSonglist.get(locale))?
                }
                Background => settings.bg.clone_from(value),
                InverseBackground => settings.bg_inverse.clone_from(value),
                PreviewStart => {
                    settings.preview_start_ms =
                        parse_integer(locale, value, Text::PreviewStart.get(locale))?
                }
                PreviewEnd => {
                    settings.preview_end_ms =
                        parse_integer(locale, value, Text::PreviewEnd.get(locale))?
                }
                Date => {
                    settings.date = if value.is_empty() {
                        None
                    } else {
                        Some(parse_integer(locale, value, Text::ReleaseDate.get(locale))?)
                    };
                }
                Title(index) => {
                    let language = LANGUAGES[usize::from(index)];
                    if value.is_empty() {
                        settings.title_localized.remove(language);
                    } else {
                        settings
                            .title_localized
                            .insert(language.into(), value.clone());
                    }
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
            }
        }
        Ok(settings)
    }
}

fn parse_integer<T: FromStr>(
    locale: arco_presentation::ui::FontLocale,
    value: &str,
    name: &str,
) -> ProjectResult<T> {
    value
        .parse()
        .map_err(|_| invalid(&i18n::must_be_a_non_negative_integer(locale, name)))
}

impl ViewportWindow {
    pub(super) fn open_songlist(&mut self) -> ProjectResult<()> {
        let project = self.songlist_project()?;
        let draft = SonglistDraft::new(project.load_songlist_settings()?, project.difficulty);
        self.show_ui_panel(Panel::Songlist);
        self.ui.songlist = Some(draft);
        Ok(())
    }

    pub(super) fn save_songlist_settings(&mut self) -> ProjectResult<()> {
        let Some(draft) = &self.ui.songlist else {
            return Ok(());
        };
        let settings = draft.resolve(self.preferences.ui_locale)?;
        self.songlist_project()?.save_songlist_settings(&settings)?;
        if let Some(draft) = &mut self.ui.songlist {
            draft.status = Some(Text::ProjectSettingsSaved);
        }
        Ok(())
    }

    pub(super) fn export_songlist(&mut self) -> ProjectResult<()> {
        let locale = self.preferences.ui_locale;
        let Some(draft) = &self.ui.songlist else {
            return Ok(());
        };
        let settings = draft.resolve(self.preferences.ui_locale)?;
        let project = self.songlist_project()?;
        let data = project.generate_songlist(&settings, locale)?;
        if let Some(path) = self
            .file_dialog(Text::SaveSonglist.get(locale))
            .set_directory(project.root())
            .set_file_name("songlist")
            .save_file()
        {
            write_atomic(&path, &data)?;
            if let Some(draft) = &mut self.ui.songlist {
                draft.status = Some(Text::SonglistExported);
            }
        }
        Ok(())
    }

    fn songlist_project(&self) -> ProjectResult<&Project> {
        let locale = self.preferences.ui_locale;
        self.chart
            .document
            .as_ref()
            .and_then(|doc| doc.project.as_ref())
            .ok_or_else(|| invalid(Text::OpenAProjectFolderFirst.get(locale)))
    }

    pub(super) fn draw_songlist_dialog(&self, frame: &mut Frame, layout: &Layout) {
        let locale = frame.font_locale;
        let Some(draft) = &self.ui.songlist else {
            return;
        };
        let rect = songlist_drawer(layout);
        let left = rect.x + tokens::DIALOG_PAD;
        let width = rect.width - tokens::DIALOG_PAD * 2.;
        let body = frame.drawer_side(rect, Text::SonglistExport.get(locale), false);
        let page_items: Vec<_> = PAGES
            .into_iter()
            .map(|(page, label)| {
                SegmentedItem::new(
                    Action::SonglistPage(page),
                    label.get(locale),
                    page == draft.page,
                )
            })
            .collect();
        frame.segmented_control(
            Rect::new(left, body.y, width, 50.),
            &page_items,
            tokens::FONT_BUTTON,
        );
        use arco_presentation::ui::{ScrollKind, ScrollRegion};
        let footer_y = rect.bottom() - 62.;
        let list = Rect::new(
            left,
            body.y + 62.,
            width - 20.,
            (footer_y - body.y - 78.).max(0.),
        );
        let max = (360. - list.height).max(0.);
        let scroll = self.ui.scroll(ScrollKind::Panel);
        let offset = scroll.paint_offset(max, frame.desktop_scale);
        frame.scroll_region(
            list,
            ScrollRegion {
                kind: ScrollKind::Panel,
                max,
                step: 60.,
            },
        );
        super::motion::scroll_content(frame, list, offset, |frame| {
            let row = |index: usize| Rect::new(left, list.y + 60. * index as f32, list.width, 46.);
            let field = |frame: &mut Frame, index, label, field| {
                let value = frame.label_value(|| draft.value(field));
                self.labeled_field(
                    frame,
                    row(index),
                    label,
                    TextField::Songlist(field),
                    &value,
                    true,
                );
            };
            use SonglistField::*;
            match draft.page {
                SonglistPage::Song => {
                    for (index, (label, key)) in [
                        (Text::SongId.get(locale), Id),
                        (Text::TrackNumber.get(locale), Index),
                        (Text::PackId.get(locale), Pack),
                        (Text::PurchaseId.get(locale), Purchase),
                        (Text::DisplayBpm.get(locale), Bpm),
                        (Text::VersionLabel.get(locale), Version),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        field(frame, index, label, key);
                    }
                }
                SonglistPage::Resources => {
                    for (index, (label, key)) in [
                        (Text::PreviewStartMs.get(locale), PreviewStart),
                        (Text::PreviewEndMs.get(locale), PreviewEnd),
                        (Text::Side04.get(locale), Side),
                        (Text::BackgroundId.get(locale), Background),
                        (Text::InverseBackgroundId.get(locale), InverseBackground),
                        (Text::ReleaseDateUnixSeconds.get(locale), Date),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        field(frame, index, label, key);
                    }
                }
                SonglistPage::Titles => {
                    for (index, label) in [
                        Text::DefaultTitleEn.get(locale),
                        Text::Japanese.get(locale),
                        Text::Korean.get(locale),
                        Text::SimplifiedChinese.get(locale),
                        Text::TraditionalChinese.get(locale),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        field(frame, index, label, Title(index as u8));
                    }
                    frame.text(
                        row(5),
                        Text::LeaveTheDefaultTitleBlankToUse.get(locale),
                        tokens::FONT_SUBTITLE,
                        frame.colors.secondary,
                        Align::Left,
                    );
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
                        Rect::new(left, row(0).y - 2., list.width, 50.),
                        &diff_items,
                        tokens::FONT_BUTTON,
                    );
                    field(frame, 1, Text::Rating.get(locale), Rating(selected));
                    field(
                        frame,
                        2,
                        Text::ChartDesigner.get(locale),
                        ChartDesigner(selected),
                    );
                    field(
                        frame,
                        3,
                        Text::CoverArtist.get(locale),
                        JacketDesigner(selected),
                    );
                    if selected == 3 {
                        frame.toggle_row(
                            row(4),
                            Text::MarkAsInscribed.get(locale),
                            Action::SonglistInscribed,
                            draft.settings.difficulties[3].inscribed,
                            true,
                        );
                    }
                    frame.text(
                        row(5),
                        Text::LeaveBlankToUseTheProjectRating.get(locale),
                        tokens::FONT_SUBTITLE,
                        frame.colors.secondary,
                        Align::Left,
                    );
                }
            }
        });
        super::motion::scroll_bar(frame, list, Action::PanelScroll, scroll, 360.);
        frame.divider(Rect::new(left, footer_y - 8., width, 1.5));
        let status = Rect::new(left, footer_y, (width - 300.).max(0.), 46.);
        frame.text(
            status,
            draft.status.map_or("", |key| key.get(locale)),
            tokens::FONT_SUBTITLE,
            frame.colors.secondary,
            Align::Left,
        );
        frame.dialog_button(
            Rect::new(rect.right() - 316., footer_y, 158., 46.),
            Action::SaveSonglistSettings,
            Text::SaveSettings.get(locale),
            false,
            true,
        );
        frame.dialog_button(
            Rect::new(rect.right() - 146., footer_y, 124., 46.),
            Action::ExportSonglist,
            Text::Export.get(locale),
            true,
            true,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_edits_per_difficulty_and_reports_invalid_numeric_input() {
        use SonglistField::*;
        let mut draft = SonglistDraft::new(SonglistSettings::default(), Difficulty::FUTURE);
        draft.edit(Rating(2), "9+");
        draft.edit(Rating(3), "10");
        draft.edit(Title(3), "临时星图");
        draft.edit(PreviewStart, "-5");
        assert!(
            draft
                .resolve(Default::default())
                .unwrap_err()
                .to_string()
                .contains("试听开始")
        );
        assert_eq!(draft.value(PreviewStart), "-5");

        draft.edit(PreviewStart, "125");
        draft.toggle_inscribed();
        let settings = draft.resolve(Default::default()).unwrap();
        assert_eq!(settings.preview_start_ms, 125);
        assert_eq!(settings.title_localized["zh-Hans"], "临时星图");
        assert_eq!(settings.difficulties[2].rating, "9+");
        assert_eq!(settings.difficulties[3].rating, "10");
        assert!(settings.difficulties[3].inscribed);
    }
}
