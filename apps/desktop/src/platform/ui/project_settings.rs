use std::{collections::BTreeMap, str::FromStr};

use arco_presentation::ui::i18n::{self, Text};
use arco_presentation::ui::{
    Action, Align, EditMark, FontLocale, Frame, Layout, Panel, ProjectField, ProjectSettingsTab,
    Rect, ScrollKind, ScrollRegion, SegmentedItem, TextField, tokens,
};

use super::{
    ViewportWindow,
    motion::SmoothScroll,
    panels::{labeled_rect, project_settings_drawer},
    songlist::{SonglistDraft, draw_songlist_fields_with_focus},
};
use crate::{
    platform::project_commands::invalid,
    project::{
        Difficulty, Project, ProjectMetadata, ProjectResult, VideoBackgroundMetadata,
        encode_project_media_path, video::VideoStatus,
    },
};

const TABS: [(ProjectSettingsTab, Text); 3] = [
    (ProjectSettingsTab::Project, Text::ProjectMetadataTab),
    (
        ProjectSettingsTab::VideoBackground,
        Text::VideoBackgroundTab,
    ),
    (ProjectSettingsTab::Songlist, Text::Songlist),
];

pub(super) struct ProjectSettingsDraft {
    pub tab: ProjectSettingsTab,
    pub difficulty: Difficulty,
    pub current_difficulty: Difficulty,
    pub video_difficulty_scope: bool,
    metadata: ProjectMetadata,
    edits: BTreeMap<ProjectField, String>,
    pub songlist: SonglistDraft,
    status: Option<Text>,
}

impl ProjectSettingsDraft {
    pub fn new(project: &Project) -> ProjectResult<Self> {
        let metadata = project.metadata.clone();
        let has_diff_video = metadata
            .difficulties
            .get(project.difficulty.index())
            .and_then(Option::as_ref)
            .and_then(|d| d.video_background.as_ref())
            .is_some();
        Ok(Self {
            tab: ProjectSettingsTab::Project,
            difficulty: project.difficulty,
            current_difficulty: project.difficulty,
            video_difficulty_scope: has_diff_video,
            metadata,
            edits: BTreeMap::new(),
            songlist: SonglistDraft::new(project.load_songlist_settings()?, project.difficulty),
            status: None,
        })
    }

    pub fn value(&self, field: ProjectField) -> String {
        if let Some(value) = self.edits.get(&field) {
            return value.clone();
        }
        use ProjectField::*;
        match field {
            BaseBpm => format_bpm(self.metadata.base_bpm),
            DifficultyRating(index) => self
                .metadata
                .difficulties
                .get(usize::from(index))
                .and_then(Option::as_ref)
                .and_then(|d| d.rating.clone())
                .unwrap_or_default(),
            DifficultyBaseBpm(index) => format_bpm(
                self.metadata
                    .difficulties
                    .get(usize::from(index))
                    .and_then(Option::as_ref)
                    .map_or(0.0, |d| d.base_bpm),
            ),
            VideoOffset => self.active_video().offset_ms.to_string(),
        }
    }

    pub fn edit(&mut self, field: ProjectField, value: &str) {
        self.edits.insert(field, value.into());
        self.status = None;
    }

    pub fn toggle_rating_explicit(&mut self, index: u8) {
        let Some(slot) = self.metadata.difficulties.get_mut(usize::from(index)) else {
            return;
        };
        let entry = slot.get_or_insert_with(Default::default);
        let next = entry.rating_explicit != Some(true);
        entry.rating_explicit = Some(next);
        self.status = None;
    }

    pub fn rating_explicit(&self, index: u8) -> bool {
        self.metadata
            .difficulties
            .get(usize::from(index))
            .and_then(Option::as_ref)
            .is_some_and(|entry| entry.rating_explicit == Some(true))
    }

    pub fn has_difficulty_video_override(&self) -> bool {
        self.metadata
            .difficulties
            .get(self.current_difficulty.index())
            .and_then(Option::as_ref)
            .and_then(|d| d.video_background.as_ref())
            .is_some()
    }

    pub fn active_video(&self) -> VideoBackgroundMetadata {
        if self.video_difficulty_scope {
            self.metadata
                .difficulties
                .get(self.current_difficulty.index())
                .and_then(Option::as_ref)
                .and_then(|d| d.video_background.as_ref())
                .cloned()
                .or_else(|| self.metadata.video_background.clone())
                .unwrap_or_default()
                .sanitized()
        } else {
            self.metadata
                .video_background
                .clone()
                .unwrap_or_default()
                .sanitized()
        }
    }

    pub fn active_video_mut(&mut self) -> &mut VideoBackgroundMetadata {
        if self.video_difficulty_scope {
            let fallback = self.metadata.video_background.clone().unwrap_or_default();
            let diff = self.current_difficulty.index();
            if self.metadata.difficulties.len() <= diff {
                self.metadata.difficulties.resize_with(diff + 1, || None);
            }
            let entry = self.metadata.difficulties[diff].get_or_insert_with(Default::default);
            entry.video_background.get_or_insert(fallback)
        } else {
            self.metadata.video_background.get_or_insert_default()
        }
    }

    pub fn clear_difficulty_video_override(&mut self) {
        if let Some(Some(entry)) = self
            .metadata
            .difficulties
            .get_mut(self.current_difficulty.index())
        {
            entry.video_background = None;
        }
        self.edits.remove(&ProjectField::VideoOffset);
        self.status = None;
    }

    pub fn switch_video_scope(&mut self, difficulty_scope: bool) {
        if self.video_difficulty_scope == difficulty_scope {
            return;
        }
        if let Some(raw) = self.edits.remove(&ProjectField::VideoOffset)
            && let Ok(parsed) = raw.trim().parse::<i32>()
        {
            self.active_video_mut().offset_ms = parsed;
        }
        self.video_difficulty_scope = difficulty_scope;
    }

    pub fn effective_video_preview(&self) -> Option<VideoBackgroundMetadata> {
        let mut cfg = if let Some(override_cfg) = self
            .metadata
            .difficulties
            .get(self.current_difficulty.index())
            .and_then(Option::as_ref)
            .and_then(|d| d.video_background.as_ref())
        {
            override_cfg.clone()
        } else if let Some(project_cfg) = &self.metadata.video_background {
            project_cfg.clone()
        } else {
            return None;
        };
        let editing_effective = if self.video_difficulty_scope {
            true
        } else {
            !self.has_difficulty_video_override()
        };
        if editing_effective
            && let Some(raw) = self.edits.get(&ProjectField::VideoOffset)
            && let Ok(parsed) = raw.trim().parse::<i32>()
        {
            cfg.offset_ms = parsed;
        }
        Some(cfg.sanitized())
    }

    pub fn resolve(&self, locale: FontLocale) -> ProjectResult<ProjectMetadata> {
        let mut resolved = self.metadata.clone();
        if resolved.difficulties.len() < Difficulty::COUNT {
            resolved
                .difficulties
                .resize_with(Difficulty::COUNT, || None);
        }
        for (&field, raw) in &self.edits {
            match field {
                ProjectField::BaseBpm => {
                    resolved.base_bpm = parse_bpm(locale, raw, Text::BaseBpm.get(locale))?;
                }
                ProjectField::DifficultyBaseBpm(index) => {
                    let bpm = parse_bpm(locale, raw, Text::DifficultyBaseBpm.get(locale))?;
                    resolved.difficulties[usize::from(index)]
                        .get_or_insert_with(Default::default)
                        .base_bpm = bpm;
                }
                ProjectField::DifficultyRating(index) => {
                    if usize::from(index) != self.current_difficulty.index() {
                        let trimmed = raw.trim();
                        let entry = resolved.difficulties[usize::from(index)]
                            .get_or_insert_with(Default::default);
                        entry.rating = (!trimmed.is_empty()).then(|| trimmed.to_owned());
                    }
                }
                ProjectField::VideoOffset => {
                    let offset: i32 = parse_signed_integer(
                        locale,
                        raw.trim(),
                        Text::VideoOffsetLabel.get(locale),
                    )?;
                    if self.video_difficulty_scope {
                        let fallback = resolved.video_background.clone().unwrap_or_default();
                        let entry = resolved.difficulties[self.current_difficulty.index()]
                            .get_or_insert_with(Default::default);
                        entry.video_background.get_or_insert(fallback).offset_ms = offset;
                    } else {
                        resolved.video_background.get_or_insert_default().offset_ms = offset;
                    }
                }
            }
        }
        resolved.video_background = resolved
            .video_background
            .take()
            .map(VideoBackgroundMetadata::sanitized)
            .filter(|cfg| !is_empty_video_config(cfg));
        for entry in resolved.difficulties.iter_mut().flatten() {
            entry.video_background = entry
                .video_background
                .take()
                .map(VideoBackgroundMetadata::sanitized);
        }
        Ok(resolved)
    }

    pub fn set_status(&mut self, status: Option<Text>) {
        self.status = status;
    }
}

fn is_empty_video_config(cfg: &VideoBackgroundMetadata) -> bool {
    !cfg.enabled
        && cfg.path.is_none()
        && cfg.offset_ms == 0
        && (cfg.opacity - 1.0).abs() < f32::EPSILON
        && cfg.darken.abs() < f32::EPSILON
        && !cfg.r#loop
        && cfg.follow_rate
}

fn format_bpm(bpm: f32) -> String {
    if bpm == 0.0 || !bpm.is_finite() {
        "0".into()
    } else {
        bpm.to_string()
    }
}

fn parse_bpm(locale: FontLocale, value: &str, name: &str) -> ProjectResult<f32> {
    let parsed: f32 = value
        .trim()
        .parse()
        .map_err(|_| invalid(&i18n::must_be_a_finite_number(locale, name)))?;
    if !parsed.is_finite() || parsed < 0.0 {
        return Err(invalid(&i18n::must_be_a_finite_number(locale, name)));
    }
    Ok(parsed)
}

fn parse_signed_integer<T: FromStr>(
    locale: FontLocale,
    value: &str,
    name: &str,
) -> ProjectResult<T> {
    value
        .parse()
        .map_err(|_| invalid(&i18n::must_be_an_integer(locale, name)))
}

impl ViewportWindow {
    pub(super) fn open_project_settings(&mut self) -> ProjectResult<()> {
        let project = self.project_ref()?;
        let draft = ProjectSettingsDraft::new(project)?;
        self.show_ui_panel(Panel::ProjectSettings);
        self.ui.project_settings = Some(Box::new(draft));
        Ok(())
    }

    pub(super) fn save_project_settings(&mut self) -> ProjectResult<()> {
        let locale = self.preferences.ui_locale;
        let Some(draft) = &self.ui.project_settings else {
            return Ok(());
        };
        let resolved = draft.resolve(locale)?;
        let current = draft.current_difficulty.index();
        let project = self
            .chart
            .document
            .as_mut()
            .and_then(|doc| doc.project.as_mut())
            .ok_or_else(|| invalid(Text::OpenAProjectFolderFirst.get(locale)))?;
        project.update_metadata(|data| {
            data.base_bpm = resolved.base_bpm;
            data.video_background = resolved.video_background.clone();
            if data.difficulties.len() < Difficulty::COUNT {
                data.difficulties.resize_with(Difficulty::COUNT, || None);
            }
            for index in 0..Difficulty::COUNT {
                let Some(src) = resolved.difficulties.get(index).and_then(Option::as_ref) else {
                    continue;
                };
                let dst = data.difficulties[index].get_or_insert_with(Default::default);
                dst.base_bpm = src.base_bpm;
                dst.rating_explicit = src.rating_explicit;
                dst.video_background = src.video_background.clone();
                if index != current {
                    dst.rating = src.rating.clone();
                }
            }
        })?;
        let saved_metadata = project.metadata.clone();
        self.chart.rebuild_timeline();
        if let Some(draft) = &mut self.ui.project_settings {
            draft.metadata = saved_metadata;
            draft.edits.clear();
            draft.status = Some(Text::ProjectAttributesWrittenToProjectArcade);
        }
        Ok(())
    }

    pub(super) fn pick_video_background_file(&mut self) -> ProjectResult<()> {
        let locale = self.preferences.ui_locale;
        let root = self.project_ref()?.root().to_path_buf();
        let Some(path) = self
            .file_dialog(Text::VideoFile.get(locale))
            .set_directory(&root)
            .add_filter("Video", &["mp4", "mov", "mkv", "webm", "avi", "m4v"])
            .pick_file()
        else {
            return Ok(());
        };
        let encoded = encode_project_media_path(&root, &path);
        if let Some(draft) = &mut self.ui.project_settings {
            let video = draft.active_video_mut();
            video.path = Some(encoded);
            video.enabled = true;
            draft.status = None;
        }
        Ok(())
    }

    fn project_ref(&self) -> ProjectResult<&Project> {
        let locale = self.preferences.ui_locale;
        self.chart
            .document
            .as_ref()
            .and_then(|doc| doc.project.as_ref())
            .ok_or_else(|| invalid(Text::OpenAProjectFolderFirst.get(locale)))
    }

    pub(super) fn draw_project_settings_drawer(&self, frame: &mut Frame, layout: &Layout) {
        let Some(draft) = &self.ui.project_settings else {
            return;
        };
        let focus = self
            .ui
            .focus
            .as_ref()
            .map(|input| (input.field, input.visible()));
        let scroll = self.ui.scroll(ScrollKind::Panel);
        draw_project_settings_drawer_with_state(
            frame,
            layout,
            draft,
            focus
                .as_ref()
                .map(|(field, (text, mark))| (*field, text.as_str(), *mark)),
            self.video_player.status(),
            scroll,
        );
    }
}

fn draw_labeled_project_field(
    frame: &mut Frame,
    row: Rect,
    label: &str,
    field: TextField,
    value: &str,
    focus: Option<(TextField, &str, EditMark)>,
) {
    let entry = labeled_rect(frame, row, label);
    if let Some((_, text, mark)) = focus.filter(|(active, ..)| *active == field) {
        frame.focused_field(entry, field, text, mark);
    } else {
        frame.field(entry, field, value, true);
    }
}

fn draw_project_settings_drawer_with_state(
    frame: &mut Frame,
    layout: &Layout,
    draft: &ProjectSettingsDraft,
    focus: Option<(TextField, &str, EditMark)>,
    video_status: &VideoStatus,
    scroll: SmoothScroll,
) {
    let locale = frame.font_locale;
    let rect = project_settings_drawer(layout);
    let left = rect.x + tokens::DIALOG_PAD;
    let width = rect.width - tokens::DIALOG_PAD * 2.;
    let body = frame.drawer_side(rect, Text::ProjectSettings.get(locale), false);
    let tab_items: Vec<_> = TABS
        .into_iter()
        .map(|(tab, label)| {
            SegmentedItem::new(
                Action::ProjectSettingsTab(tab),
                label.get(locale),
                tab == draft.tab,
            )
        })
        .collect();
    frame.segmented_control(
        Rect::new(left, body.y, width, 50.),
        &tab_items,
        tokens::FONT_BUTTON,
    );

    let footer_y = rect.bottom() - 62.;
    let sub_top = body.y + 62.;
    match draft.tab {
        ProjectSettingsTab::Project => {
            draw_project_metadata_tab(frame, draft, focus, scroll, left, width, sub_top, footer_y);
            draw_project_footer(frame, rect, left, width, footer_y, draft.status);
        }
        ProjectSettingsTab::VideoBackground => {
            draw_video_background_tab(
                frame,
                draft,
                focus,
                video_status,
                scroll,
                left,
                width,
                sub_top,
                footer_y,
            );
            draw_project_footer(frame, rect, left, width, footer_y, draft.status);
        }
        ProjectSettingsTab::Songlist => {
            draw_songlist_subtab(
                frame, draft, focus, scroll, rect, left, width, sub_top, footer_y,
            );
        }
    }
}

fn draw_project_footer(
    frame: &mut Frame,
    rect: Rect,
    left: f32,
    width: f32,
    footer_y: f32,
    status_text: Option<Text>,
) {
    let locale = frame.font_locale;
    frame.divider(Rect::new(left, footer_y - 8., width, 1.5));
    let btn_w = 196_f32.min((width - 20.).max(120.));
    frame.text(
        Rect::new(left, footer_y, (width - btn_w - 16.).max(0.), 46.),
        status_text.map_or("", |key| key.get(locale)),
        tokens::FONT_SUBTITLE,
        frame.colors.secondary,
        Align::Left,
    );
    frame.dialog_button(
        Rect::new(
            rect.right() - tokens::DIALOG_PAD - btn_w,
            footer_y,
            btn_w,
            46.,
        ),
        Action::SaveProjectSettings,
        Text::SaveProjectArcade.get(locale),
        true,
        true,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_project_metadata_tab(
    frame: &mut Frame,
    draft: &ProjectSettingsDraft,
    focus: Option<(TextField, &str, EditMark)>,
    scroll: SmoothScroll,
    left: f32,
    width: f32,
    top: f32,
    footer_y: f32,
) {
    let locale = frame.font_locale;
    let list = Rect::new(left, top, width - 20., (footer_y - top - 16.).max(0.));
    let content_h = 370.;
    let max = (content_h - list.height).max(0.);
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
        let base_bpm = frame.label_value(|| draft.value(ProjectField::BaseBpm));
        draw_labeled_project_field(
            frame,
            row(0),
            Text::BaseBpm.get(locale),
            TextField::Project(ProjectField::BaseBpm),
            &base_bpm,
            focus,
        );
        frame.divider(Rect::new(left, row(1).y + 10., list.width, 1.5));

        let selected = draft.difficulty.index() as u8;
        let diff_items: Vec<_> = ["PST", "PRS", "FTR", "BYD", "ETR"]
            .into_iter()
            .enumerate()
            .map(|(index, label)| {
                SegmentedItem::new(
                    Action::ProjectDifficulty(index as u8),
                    label,
                    index as u8 == selected,
                )
            })
            .collect();
        frame.segmented_control(
            Rect::new(left, row(1).y + 26., list.width, 50.),
            &diff_items,
            tokens::FONT_BUTTON,
        );

        let is_current = draft.difficulty == draft.current_difficulty;
        if is_current {
            frame.text(
                Rect::new(left, row(2).y + 28., list.width, 46.),
                Text::CurrentDifficultyRatingHint.get(locale),
                tokens::FONT_SUBTITLE,
                frame.colors.secondary,
                Align::Left,
            );
        } else {
            let rating =
                frame.label_value(|| draft.value(ProjectField::DifficultyRating(selected)));
            draw_labeled_project_field(
                frame,
                Rect::new(left, row(2).y + 28., list.width, 46.),
                Text::Rating.get(locale),
                TextField::Project(ProjectField::DifficultyRating(selected)),
                &rating,
                focus,
            );
        }

        frame.toggle_row(
            Rect::new(left, row(3).y + 28., list.width, 46.),
            Text::ExplicitRatingText.get(locale),
            Action::ProjectRatingExplicit(selected),
            draft.rating_explicit(selected),
            true,
        );

        let diff_bpm = frame.label_value(|| draft.value(ProjectField::DifficultyBaseBpm(selected)));
        draw_labeled_project_field(
            frame,
            Rect::new(left, row(4).y + 28., list.width, 46.),
            Text::DifficultyBaseBpm.get(locale),
            TextField::Project(ProjectField::DifficultyBaseBpm(selected)),
            &diff_bpm,
            focus,
        );
    });
    super::motion::scroll_bar(frame, list, Action::PanelScroll, scroll, content_h);
}

#[allow(clippy::too_many_arguments)]
fn draw_video_background_tab(
    frame: &mut Frame,
    draft: &ProjectSettingsDraft,
    focus: Option<(TextField, &str, EditMark)>,
    video_status: &VideoStatus,
    scroll: SmoothScroll,
    left: f32,
    width: f32,
    top: f32,
    footer_y: f32,
) {
    let locale = frame.font_locale;
    let scope_items = [
        SegmentedItem::new(
            Action::VideoScope(false),
            Text::ProjectDefaultScope.get(locale),
            !draft.video_difficulty_scope,
        ),
        SegmentedItem::new(
            Action::VideoScope(true),
            Text::CurrentDifficultyScope.get(locale),
            draft.video_difficulty_scope,
        ),
    ];
    frame.segmented_control(
        Rect::new(left, top, width, 46.),
        &scope_items,
        tokens::FONT_BUTTON,
    );

    let list_top = top + 58.;
    let list = Rect::new(
        left,
        list_top,
        width - 20.,
        (footer_y - list_top - 16.).max(0.),
    );
    let has_override = draft.has_difficulty_video_override();
    let show_inherit_note = draft.video_difficulty_scope && !has_override;
    let show_clear_override = draft.video_difficulty_scope && has_override;
    let content_h = 468.
        + if show_inherit_note || show_clear_override {
            56.
        } else {
            0.
        };
    let max = (content_h - list.height).max(0.);
    let offset = scroll.paint_offset(max, frame.desktop_scale);
    frame.scroll_region(
        list,
        ScrollRegion {
            kind: ScrollKind::Panel,
            max,
            step: 56.,
        },
    );
    super::motion::scroll_content(frame, list, offset, |frame| {
        let mut y = list.y;
        let row_rect = |y: f32, h: f32| Rect::new(left, y, list.width, h);

        let video = draft.active_video();
        if show_inherit_note {
            frame.text(
                row_rect(y, 40.),
                Text::InheritingProjectVideo.get(locale),
                tokens::FONT_SUBTITLE,
                frame.colors.secondary,
                Align::Left,
            );
            y += 48.;
        }

        frame.toggle_row(
            row_rect(y, 46.),
            Text::EnableVideoBackground.get(locale),
            Action::VideoEnabled,
            video.enabled,
            true,
        );
        y += 56.;

        // Video file selector card
        let card = row_rect(y, 108.);
        frame.card_section(card);
        let inner = card.inset(14.);
        let path_display = video
            .path
            .as_deref()
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(|| Text::NoVideoSelected.get(locale));
        frame.strong_text(
            Rect::new(inner.x, inner.y, inner.width - 238., 28.),
            path_display,
            tokens::FONT_BODY,
            if video.path.is_some() {
                frame.colors.text
            } else {
                frame.colors.secondary
            },
            Align::Left,
        );
        let status_line = match video_status {
            VideoStatus::Idle => String::new(),
            VideoStatus::Loading => Text::VideoLoading.get(locale).to_owned(),
            VideoStatus::Ready(info) => {
                let dur = info.duration_ms.map_or_else(String::new, |ms| {
                    let secs = ms / 1000;
                    format!(" · {:02}:{:02}", secs / 60, secs % 60)
                });
                format!("{}×{}{dur} · {}", info.width, info.height, info.backend)
            }
            VideoStatus::Error(err) => err.clone(),
        };
        frame.text(
            Rect::new(inner.x, inner.y + 34., inner.width - 238., 24.),
            &status_line,
            tokens::FONT_CAPTION,
            if matches!(video_status, VideoStatus::Error(_)) {
                frame.colors.error
            } else {
                frame.colors.secondary
            },
            Align::Left,
        );
        let pick_w = 136.;
        let clear_w = 84.;
        frame.button(
            Rect::new(
                inner.right() - pick_w - clear_w - 8.,
                inner.y + 18.,
                pick_w,
                42.,
            ),
            Action::VideoPickFile,
            Text::ChooseVideoFile.get(locale),
            tokens::FONT_BUTTON,
            true,
            false,
        );
        frame.button(
            Rect::new(inner.right() - clear_w, inner.y + 18., clear_w, 42.),
            Action::VideoClearFile,
            Text::Clear.get(locale),
            tokens::FONT_BUTTON,
            video.path.is_some(),
            false,
        );
        y += 120.;

        let offset_val = frame.label_value(|| draft.value(ProjectField::VideoOffset));
        draw_labeled_project_field(
            frame,
            row_rect(y, 46.),
            Text::VideoOffsetMs.get(locale),
            TextField::Project(ProjectField::VideoOffset),
            &offset_val,
            focus,
        );
        y += 58.;

        for (label, action, value) in [
            (
                Text::VideoOpacity.get(locale),
                Action::VideoOpacity,
                video.opacity,
            ),
            (
                Text::VideoDarken.get(locale),
                Action::VideoDarken,
                video.darken,
            ),
        ] {
            let r = row_rect(y, 46.);
            let label_w = (r.width * 0.34).clamp(140., 220.);
            frame.text(
                Rect::new(r.x, r.y, label_w - 10., r.height),
                label,
                tokens::FONT_BODY,
                frame.colors.secondary,
                Align::Left,
            );
            let pct_w = 64.;
            let slider_x = r.x + label_w;
            let slider_w = (r.right() - pct_w - 8. - slider_x).max(80.);
            frame.slider(
                Rect::new(slider_x, r.y + 2., slider_w, 42.),
                action,
                value.clamp(0.0, 1.0),
                true,
                false,
            );
            let pct = frame.label_value(|| format!("{:.0}%", value.clamp(0.0, 1.0) * 100.0));
            frame.tabular_text(
                Rect::new(r.right() - pct_w, r.y, pct_w, r.height),
                pct,
                tokens::FONT_BODY,
                frame.colors.text,
                Align::Right,
            );
            y += 54.;
        }

        frame.toggle_row(
            row_rect(y, 46.),
            Text::LoopVideoPlayback.get(locale),
            Action::VideoLoop,
            video.r#loop,
            true,
        );
        y += 54.;

        frame.toggle_row(
            row_rect(y, 46.),
            Text::FollowPlaybackRate.get(locale),
            Action::VideoFollowRate,
            video.follow_rate,
            true,
        );
        y += 54.;

        if show_clear_override {
            frame.button(
                row_rect(y, 44.),
                Action::VideoClearDifficultyOverride,
                Text::ClearDifficultyOverride.get(locale),
                tokens::FONT_BUTTON,
                true,
                false,
            );
        }
    });
    super::motion::scroll_bar(frame, list, Action::PanelScroll, scroll, content_h);
}

#[allow(clippy::too_many_arguments)]
fn draw_songlist_subtab(
    frame: &mut Frame,
    draft: &ProjectSettingsDraft,
    focus: Option<(TextField, &str, EditMark)>,
    scroll: SmoothScroll,
    rect: Rect,
    left: f32,
    width: f32,
    top: f32,
    footer_y: f32,
) {
    let locale = frame.font_locale;
    let sub_items: Vec<_> = super::songlist::PAGES
        .into_iter()
        .map(|(page, label)| {
            SegmentedItem::new(
                Action::SonglistPage(page),
                label.get(locale),
                page == draft.songlist.page,
            )
        })
        .collect();
    frame.segmented_control(
        Rect::new(left, top, width, 44.),
        &sub_items,
        tokens::FONT_CAPTION,
    );
    let list_top = top + 56.;
    let list = Rect::new(
        left,
        list_top,
        width - 20.,
        (footer_y - list_top - 16.).max(0.),
    );
    let max = (360. - list.height).max(0.);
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
        draw_songlist_fields_with_focus(frame, &draft.songlist, left, list, focus);
    });
    super::motion::scroll_bar(frame, list, Action::PanelScroll, scroll, 360.);
    frame.divider(Rect::new(left, footer_y - 8., width, 1.5));
    let status = Rect::new(left, footer_y, (width - 300.).max(0.), 46.);
    frame.text(
        status,
        draft.songlist.status().map_or("", |key| key.get(locale)),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::Document;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn sample_project() -> (std::path::PathBuf, Project) {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "arco-proj-settings-ui-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Arcade")).unwrap();
        // Minimal 1-sample PCM16 mono WAV so Document::open succeeds.
        std::fs::write(
            root.join("base.wav"),
            b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x40\x1f\0\0\x80\x3e\0\0\x02\0\x10\0data\x02\0\0\0\0\0",
        )
        .unwrap();
        let mut metadata = ProjectMetadata::default();
        metadata.title = Some("Song".into());
        metadata.artist = Some("Artist".into());
        metadata.base_bpm = 160.0;
        metadata.difficulties[2].get_or_insert_default().rating = Some("9+".into());
        metadata.difficulties[3].get_or_insert_default().rating = Some("11".into());
        std::fs::write(
            root.join("Arcade/Project.arcade"),
            serde_json::to_vec(&metadata).unwrap(),
        )
        .unwrap();
        let (doc, _) = Document::open(&root).unwrap();
        (root, doc.project.unwrap())
    }

    #[test]
    fn project_settings_excludes_current_rating_and_preserves_video_edits() {
        let (root, project) = sample_project();
        let mut draft = ProjectSettingsDraft::new(&project).unwrap();
        // Attempting to edit current difficulty rating through ProjectField is ignored on resolve.
        draft.edit(ProjectField::DifficultyRating(2), "99");
        draft.edit(ProjectField::DifficultyRating(3), "11+");
        draft.edit(ProjectField::BaseBpm, "175");
        draft.edit(ProjectField::VideoOffset, "-250");
        draft.active_video_mut().enabled = true;
        draft.active_video_mut().path = Some("pv.mp4".into());

        let resolved = draft.resolve(FontLocale::EnUs).unwrap();
        assert_eq!(resolved.base_bpm, 175.0);
        assert_eq!(
            resolved.difficulties[2]
                .as_ref()
                .and_then(|d| d.rating.as_deref()),
            Some("9+")
        );
        assert_eq!(
            resolved.difficulties[3]
                .as_ref()
                .and_then(|d| d.rating.as_deref()),
            Some("11+")
        );
        let video = resolved.video_background.unwrap();
        assert!(video.enabled);
        assert_eq!(video.path.as_deref(), Some("pv.mp4"));
        assert_eq!(video.offset_ms, -250);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn drawer_renders_all_three_tabs_without_duplicating_song_panel_fields() {
        let (root, project) = sample_project();
        let mut draft = ProjectSettingsDraft::new(&project).unwrap();
        let layout = Layout::desktop([1280, 720], 0.0, 1.0).unwrap();

        // 1. Project tab on current difficulty (Future = 2): no Title, no Artist, no current Rating.
        let mut frame = Frame::new(None, None);
        frame.desktop_scale = layout.scale;
        draw_project_settings_drawer_with_state(
            &mut frame,
            &layout,
            &draft,
            None,
            &VideoStatus::Idle,
            SmoothScroll::default(),
        );
        assert!(frame.control_rect(Action::Edit(TextField::Title)).is_none());
        assert!(
            frame
                .control_rect(Action::Edit(TextField::Artist))
                .is_none()
        );
        assert!(
            frame
                .control_rect(Action::Edit(TextField::Project(ProjectField::BaseBpm)))
                .is_some()
        );
        assert!(
            frame
                .control_rect(Action::Edit(TextField::Project(
                    ProjectField::DifficultyRating(2)
                )))
                .is_none()
        );
        assert!(frame.control_rect(Action::SaveProjectSettings).is_some());

        // Switching to Beyond (3) shows its Rating field.
        draft.difficulty = Difficulty::new(3).unwrap();
        let mut frame = Frame::new(None, None);
        frame.desktop_scale = layout.scale;
        draw_project_settings_drawer_with_state(
            &mut frame,
            &layout,
            &draft,
            None,
            &VideoStatus::Idle,
            SmoothScroll::default(),
        );
        assert!(
            frame
                .control_rect(Action::Edit(TextField::Project(
                    ProjectField::DifficultyRating(3)
                )))
                .is_some()
        );

        // 2. Video Background tab exposes video controls and sliders across scroll positions.
        draft.tab = ProjectSettingsTab::VideoBackground;
        let mut frame = Frame::new(None, None);
        frame.desktop_scale = layout.scale;
        draw_project_settings_drawer_with_state(
            &mut frame,
            &layout,
            &draft,
            None,
            &VideoStatus::Idle,
            SmoothScroll::default(),
        );
        for action in [
            Action::VideoEnabled,
            Action::VideoPickFile,
            Action::VideoOpacity,
            Action::VideoDarken,
            Action::SaveProjectSettings,
        ] {
            let rect = frame.control_rect(action).expect("video control");
            assert_eq!(
                frame.hit(rect.center()).and_then(|h| h.action),
                Some(action)
            );
        }

        let mut scrolled = SmoothScroll::default();
        scrolled.snap(200., 200.);
        let mut frame = Frame::new(None, None);
        frame.desktop_scale = layout.scale;
        draw_project_settings_drawer_with_state(
            &mut frame,
            &layout,
            &draft,
            None,
            &VideoStatus::Idle,
            scrolled,
        );
        for action in [Action::VideoLoop, Action::VideoFollowRate] {
            let rect = frame.control_rect(action).expect("scrolled video control");
            assert_eq!(
                frame.hit(rect.center()).and_then(|h| h.action),
                Some(action)
            );
        }

        // 3. Songlist sub-tab preserves sub-pages, save, and export actions.
        draft.tab = ProjectSettingsTab::Songlist;
        let mut frame = Frame::new(None, None);
        frame.desktop_scale = layout.scale;
        draw_project_settings_drawer_with_state(
            &mut frame,
            &layout,
            &draft,
            None,
            &VideoStatus::Idle,
            SmoothScroll::default(),
        );
        for action in [
            Action::SonglistPage(arco_presentation::ui::SonglistPage::Song),
            Action::SonglistPage(arco_presentation::ui::SonglistPage::Difficulties),
            Action::SaveSonglistSettings,
            Action::ExportSonglist,
        ] {
            assert!(frame.control_rect(action).is_some());
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
