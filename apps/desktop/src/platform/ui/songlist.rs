use std::{collections::BTreeMap, str::FromStr};

use arcade_presentation::ui::{
    Action, Align, Frame, Layout, Panel, Rect, SonglistField, SonglistPage, TextField,
};

use super::{
    ViewportWindow,
    panels::dialogs::{dialog_header, footer_button},
};
use crate::{
    platform::project_commands::invalid,
    project::{Difficulty, Project, ProjectResult, SonglistSettings, write_atomic},
};

const LANGUAGES: [&str; 5] = ["en", "ja", "ko", "zh-Hans", "zh-Hant"];
const PAGES: [(SonglistPage, &str); 4] = [
    (SonglistPage::Song, "曲目"),
    (SonglistPage::Resources, "试听与资源"),
    (SonglistPage::Titles, "多语言曲名"),
    (SonglistPage::Difficulties, "难度"),
];

pub(super) struct SonglistDraft {
    pub page: SonglistPage,
    pub difficulty: Difficulty,
    settings: SonglistSettings,
    edits: BTreeMap<SonglistField, String>,
    status: &'static str,
}

impl SonglistDraft {
    fn new(settings: SonglistSettings, difficulty: Difficulty) -> Self {
        Self {
            page: SonglistPage::Song,
            difficulty,
            settings,
            edits: BTreeMap::new(),
            status: "",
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
        self.status = "";
    }

    pub fn toggle_inscribed(&mut self) {
        let difficulty = &mut self.settings.difficulties[3];
        difficulty.inscribed = !difficulty.inscribed;
        self.status = "";
    }

    fn resolve(&self) -> ProjectResult<SonglistSettings> {
        use SonglistField::*;
        let mut settings = self.settings.clone();
        for (&field, value) in &self.edits {
            match field {
                Id => settings.id.clone_from(value),
                Index => settings.idx = parse_integer(value, "曲目编号")?,
                Pack => settings.pack.clone_from(value),
                Purchase => settings.purchase.clone_from(value),
                Bpm => settings.bpm.clone_from(value),
                Version => settings.version = (!value.is_empty()).then(|| value.clone()),
                Side => settings.side = parse_integer(value, "所属侧")?,
                Background => settings.bg.clone_from(value),
                InverseBackground => settings.bg_inverse.clone_from(value),
                PreviewStart => settings.preview_start_ms = parse_integer(value, "试听开始时间")?,
                PreviewEnd => settings.preview_end_ms = parse_integer(value, "试听结束时间")?,
                Date => {
                    settings.date = if value.is_empty() {
                        None
                    } else {
                        Some(parse_integer(value, "发布日期")?)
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

fn parse_integer<T: FromStr>(value: &str, name: &str) -> ProjectResult<T> {
    value
        .parse()
        .map_err(|_| invalid(&format!("{name}须为有效的非负整数")))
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
        let settings = draft.resolve()?;
        self.songlist_project()?.save_songlist_settings(&settings)?;
        if let Some(draft) = &mut self.ui.songlist {
            draft.status = "已保存工程设置";
        }
        Ok(())
    }

    pub(super) fn export_songlist(&mut self) -> ProjectResult<()> {
        let Some(draft) = &self.ui.songlist else {
            return Ok(());
        };
        let settings = draft.resolve()?;
        let project = self.songlist_project()?;
        let data = project.generate_songlist(&settings)?;
        if let Some(path) = self
            .file_dialog("保存 songlist")
            .set_directory(project.root())
            .set_file_name("songlist")
            .save_file()
        {
            write_atomic(&path, &data)?;
            if let Some(draft) = &mut self.ui.songlist {
                draft.status = "已生成 songlist";
            }
        }
        Ok(())
    }

    fn songlist_project(&self) -> ProjectResult<&Project> {
        self.chart
            .document
            .as_ref()
            .and_then(|doc| doc.project.as_ref())
            .ok_or_else(|| invalid("请先打开工程目录"))
    }

    pub(super) fn draw_songlist_dialog(&self, frame: &mut Frame, layout: &Layout) {
        let Some(draft) = &self.ui.songlist else {
            return;
        };
        let [x, y] = layout.bounds.center();
        let rect = Rect::new(x - 400., y - 264., 800., 528.);
        let left = rect.x + 32.;
        let width = rect.width - 64.;
        dialog_header(frame, layout, rect, "曲目表生成设置");
        for (index, (page, label)) in PAGES.into_iter().enumerate() {
            let tab = tab_rect(left, rect.y + 72., width, index, PAGES.len());
            frame.button(
                tab,
                Action::SonglistPage(page),
                label,
                23.,
                true,
                page == draft.page,
            );
        }
        let row = |index: usize| Rect::new(left, rect.y + 132. + 48. * index as f32, width, 38.);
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
                    ("曲目 ID", Id),
                    ("曲目编号", Index),
                    ("曲包 ID", Pack),
                    ("购买项 ID", Purchase),
                    ("显示 BPM", Bpm),
                    ("版本", Version),
                ]
                .into_iter()
                .enumerate()
                {
                    field(frame, index, label, key);
                }
            }
            SonglistPage::Resources => {
                for (index, (label, key)) in [
                    ("试听开始（ms）", PreviewStart),
                    ("试听结束（ms）", PreviewEnd),
                    ("所属侧（0–4）", Side),
                    ("背景 ID", Background),
                    ("反转背景 ID", InverseBackground),
                    ("发布日期（Unix 秒）", Date),
                ]
                .into_iter()
                .enumerate()
                {
                    field(frame, index, label, key);
                }
            }
            SonglistPage::Titles => {
                for (index, label) in ["默认曲名（en）", "日文", "韩文", "简体中文", "繁体中文"]
                    .into_iter()
                    .enumerate()
                {
                    field(frame, index, label, Title(index as u8));
                }
                frame.text(
                    row(5),
                    "默认曲名留空时使用工程曲名。",
                    22.,
                    frame.colors.secondary,
                    Align::Left,
                );
            }
            SonglistPage::Difficulties => {
                let selected = draft.difficulty.index() as u8;
                for (index, label) in ["PST", "PRS", "FTR", "BYD / INS", "ETR"]
                    .into_iter()
                    .enumerate()
                {
                    let tab = tab_rect(left, row(0).y, width, index, Difficulty::COUNT);
                    frame.button(
                        tab,
                        Action::SonglistDifficulty(index as u8),
                        label,
                        22.,
                        true,
                        index as u8 == selected,
                    );
                }
                field(frame, 1, "定级", Rating(selected));
                field(frame, 2, "谱师", ChartDesigner(selected));
                field(frame, 3, "曲绘设计", JacketDesigner(selected));
                if selected == 3 {
                    frame.button(
                        row(4),
                        Action::SonglistInscribed,
                        "设为 Inscribed",
                        23.,
                        true,
                        draft.settings.difficulties[3].inscribed,
                    );
                }
                frame.text(
                    row(5),
                    "定级留空时使用工程定级，无定级时导出 0。",
                    22.,
                    frame.colors.secondary,
                    Align::Left,
                );
            }
        }
        let status = footer_button(rect, 3);
        frame.text(
            Rect::new(left, status.y, 180., status.height),
            draft.status,
            21.,
            frame.colors.secondary,
            Align::Left,
        );
        frame.dialog_button(footer_button(rect, 2), Action::Close, "关闭", false, true);
        frame.dialog_button(
            footer_button(rect, 1),
            Action::SaveSonglistSettings,
            "保存设置",
            false,
            true,
        );
        frame.dialog_button(
            footer_button(rect, 0),
            Action::ExportSonglist,
            "生成…",
            true,
            true,
        );
    }
}

fn tab_rect(left: f32, y: f32, width: f32, index: usize, count: usize) -> Rect {
    let gap = 8.;
    let width = (width - gap * (count - 1) as f32) / count as f32;
    Rect::new(left + index as f32 * (width + gap), y, width, 38.)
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
                .resolve()
                .unwrap_err()
                .to_string()
                .contains("试听开始")
        );
        assert_eq!(draft.value(PreviewStart), "-5");

        draft.edit(PreviewStart, "125");
        draft.toggle_inscribed();
        let settings = draft.resolve().unwrap();
        assert_eq!(settings.preview_start_ms, 125);
        assert_eq!(settings.title_localized["zh-Hans"], "临时星图");
        assert_eq!(settings.difficulties[2].rating, "9+");
        assert_eq!(settings.difficulties[3].rating, "10");
        assert!(settings.difficulties[3].inscribed);
    }
}
