use arco_presentation::ui::i18n::{self, Text};
use arco_presentation::ui::{Action, Align, Frame, Layout, Paint, Rect, TextField, Thumbnail};

use super::{SIDES, ViewportWindow, below, draw_choices};
use crate::project::{BackgroundChoice, ProjectResult, SkinAssets};

const COLUMNS: usize = 4;
const SIDE_LABELS: [Text; 4] = [
    Text::LightSkin,
    Text::Conflict,
    Text::Colorless,
    Text::Lephon,
];

struct Page<'a> {
    title: &'static str,
    choices: Vec<(usize, &'a BackgroundChoice)>,
}

impl ViewportWindow {
    pub(in crate::platform::ui) fn reload_background_catalog(&mut self) {
        self.ui.skin_backgrounds = SkinAssets::backgrounds(&self.preferences);
        self.ui.skin_search.clear();
        self.ui.skin_page = 0;
    }

    pub(in crate::platform::ui) fn choose_background(&mut self, index: usize) -> ProjectResult<()> {
        let Some(choice) = self.ui.skin_backgrounds.get(index) else {
            return Ok(());
        };
        let mut preferences = self.preferences.clone();
        if choice.external {
            preferences.external_background = choice.image.clone();
        } else {
            preferences.external_background = None;
            preferences.selected_background = Some(choice.name.clone());
            if let Some(side) = &choice.side {
                preferences.selected_side.clone_from(side);
            }
            if let Some(theme) = &choice.theme {
                preferences.selected_theme = Some(theme.clone());
            }
        }
        preferences.save(&self.preferences_path)?;
        self.preferences = preferences;
        self.request_skin_background()?;
        Ok(())
    }

    fn current_background(&self) -> Option<&BackgroundChoice> {
        let preferences = &self.preferences;
        if let Some(path) = &preferences.external_background {
            return self
                .ui
                .skin_backgrounds
                .iter()
                .find(|choice| choice.external && choice.image.as_ref() == Some(path));
        }
        let internal = self
            .ui
            .skin_backgrounds
            .iter()
            .filter(|choice| !choice.external);
        if let Some(name) = &preferences.selected_background
            && let Some(choice) = internal.clone().find(|choice| &choice.name == name)
        {
            return Some(choice);
        }
        internal
            .clone()
            .find(|choice| {
                choice.image.is_none() && choice.side.as_deref() == Some(&preferences.selected_side)
            })
            .or_else(|| internal.into_iter().next())
    }

    pub(super) fn skin_content(&self, frame: &mut Frame, layout: &Layout, rect: Rect) {
        let locale = frame.font_locale;
        let search = Rect::new(rect.x + 43., rect.y + 107., 719., 38.);
        self.draw_left_field(
            frame,
            search,
            TextField::SkinSearch,
            &self.ui.skin_search,
            true,
        );
        if self.ui.skin_search.is_empty() && self.ui_focus_value(TextField::SkinSearch).is_none() {
            frame.text(
                search.inset(6.),
                Text::SearchBackgrounds.get(locale),
                24.,
                frame.colors.secondary,
                Align::Left,
            );
        }
        self.draw_backgrounds(
            frame,
            Rect::new(search.x, rect.y + 147., search.width, 214.),
        );

        let active = self.current_background();
        let background_row = rect.y + 396.;
        let labels_x = rect.x + 217.;
        let box_x = rect.x + 385.;
        frame.text(
            Rect::new(labels_x, background_row, 162., 38.),
            Text::BackgroundFolder.get(locale),
            30.,
            frame.colors.text,
            Align::Left,
        );
        for (x, action, title) in [
            (box_x, Action::BackgroundFolder, Text::Open.get(locale)),
            (
                box_x + 108.,
                Action::BackgroundReload,
                Text::Reload.get(locale),
            ),
        ] {
            frame.button(
                Rect::new(x, background_row, 92., 38.),
                action,
                title,
                22.,
                true,
                false,
            );
        }
        let side = SIDES
            .iter()
            .position(|side| side.eq_ignore_ascii_case(&self.preferences.selected_side))
            .unwrap_or(0);
        let note = self
            .preferences
            .selected_note
            .as_deref()
            .unwrap_or(Text::Default.get(locale));
        let theme = self
            .preferences
            .selected_theme
            .as_deref()
            .unwrap_or(Text::Default.get(locale));
        for (kind, (label, value, enabled)) in [
            (
                Text::Side.get(locale),
                SIDE_LABELS[side].get(locale),
                active.is_none_or(|choice| choice.side.is_none()),
            ),
            (
                Text::Theme.get(locale),
                theme,
                active.is_none_or(|choice| choice.theme.is_none()),
            ),
            (Text::NoteStyle.get(locale), note, true),
        ]
        .into_iter()
        .enumerate()
        {
            let y = background_row + 56.5 * (kind + 1) as f32;
            frame.text(
                Rect::new(labels_x, y, 162., 38.),
                label,
                30.,
                frame.colors.text,
                Align::Left,
            );
            let location = Rect::new(box_x, y, 200., 38.);
            let action = Action::SkinSelect(kind as u8);
            frame.dropdown(location, action, value, enabled);
        }
        let pack_y = background_row + 226.;
        let pack_label = i18n::skin_pack(
            locale,
            i18n::builtin(&SkinAssets::pack_label(&self.preferences), locale),
        );
        frame.text(
            Rect::new(rect.x + 43., pack_y, 330., 38.),
            pack_label,
            24.,
            frame.colors.text,
            Align::Left,
        );
        frame.button(
            Rect::new(box_x, pack_y, 130., 38.),
            Action::SkinFolderPick,
            Text::ChooseSkin.get(locale),
            22.,
            true,
            false,
        );
        frame.button(
            Rect::new(box_x + 140., pack_y, 110., 38.),
            Action::SkinFolderReset,
            Text::ResetToDefault.get(locale),
            22.,
            self.preferences.skin_folder.is_some(),
            false,
        );
        frame.button(
            Rect::new(box_x + 260., pack_y, 117., 38.),
            Action::SkinReload,
            Text::ReloadSkin.get(locale),
            22.,
            true,
            false,
        );
        if let Some(Action::SkinSelect(kind @ 0..=2)) = self.ui.dropdown {
            let anchor = below(Rect::new(
                box_x,
                background_row + 56.5 * f32::from(kind + 1),
                200.,
                38.,
            ));
            if kind == 0 {
                draw_choices(
                    frame,
                    layout.bounds,
                    anchor,
                    &SIDE_LABELS.map(|s| s.get(locale)),
                    Action::SkinSide,
                    0,
                    Some(side),
                );
            } else {
                let choices = &self.ui.skin_choices;
                let start = self.ui.scroll.min(choices.len().saturating_sub(7));
                let labels: Vec<_> = choices
                    .iter()
                    .skip(start)
                    .take(7)
                    .map(String::as_str)
                    .collect();
                let selected = labels.iter().position(|label| {
                    *label == [SIDE_LABELS[side].get(locale), theme, note][kind as usize]
                });
                draw_choices(
                    frame,
                    layout.bounds,
                    anchor,
                    &labels,
                    |index| Action::SkinChoice(kind, (start + usize::from(index)) as u16),
                    0,
                    selected,
                );
            }
        }
    }

    fn draw_backgrounds(&self, frame: &mut Frame, rect: Rect) {
        let pages = self.background_pages();
        let index = self.ui.skin_page.min(pages.len() - 1);
        let page = &pages[index];
        let active = self.current_background();
        frame.fill(rect, frame.colors.surface);
        frame.text(
            Rect::new(rect.x + 14., rect.y + 8., rect.width - 38., 32.),
            page.title,
            20.,
            frame.colors.text,
            Align::Left,
        );
        for (slot, (index, choice)) in page.choices.iter().enumerate() {
            let tile = Rect::new(rect.x + 14. + slot as f32 * 160., rect.y + 53., 144., 108.);
            let is_selected = active.is_some_and(|selected| std::ptr::eq(selected, *choice));
            frame.surface(Rect::new(
                tile.x - 8.,
                tile.y - 8.,
                tile.width + 16.,
                tile.height + 16.,
            ));
            if frame.paints() {
                let source = match &choice.image {
                    Some(path) => Thumbnail::File(path.clone()),
                    None if choice.side.as_deref() == Some("conflict") => Thumbnail::Conflict,
                    None => Thumbnail::Light,
                };
                frame.paint.push(Paint::Thumbnail {
                    rect: tile,
                    slot: slot as u8,
                    source,
                    selected: is_selected,
                    opacity: 255,
                });
            }
            let label = Rect::new(tile.x - 5., tile.bottom(), 154., 36.);
            frame.text(label, &choice.name, 18., frame.colors.text, Align::Center);
            frame.region(
                Rect::new(tile.x, tile.y, tile.width, tile.height + 36.),
                Action::SkinBackground(*index),
            );
        }
        frame.scrollbar(
            Rect::new(rect.right() - 19., rect.y, 19., rect.height),
            Action::SkinScroll,
            index as f32 / (pages.len() - 1).max(1) as f32,
            (1.65 / pages.len() as f32).min(1.),
        );
    }

    pub(in crate::platform::ui) fn last_background_page(&self) -> usize {
        self.background_pages().len() - 1
    }

    fn background_pages(&self) -> Vec<Page<'_>> {
        let locale = self.preferences.ui_locale;
        let mut pages = Vec::new();
        for (external, normal, missing) in [
            (
                false,
                Text::SkinBackgrounds.get(locale),
                Text::NoMatchingSkinBackgrounds.get(locale),
            ),
            (
                true,
                Text::CustomBackgrounds.get(locale),
                Text::NoMatchingCustomBackgrounds.get(locale),
            ),
        ] {
            let mut candidates = self
                .ui
                .skin_backgrounds
                .iter()
                .enumerate()
                .filter(|(_, choice)| choice.external == external)
                .peekable();
            let exists = candidates.peek().is_some();
            let choices: Vec<_> = candidates
                .filter(|(_, choice)| matches_background(&choice.name, &self.ui.skin_search))
                .collect();
            if choices.is_empty() {
                pages.push(Page {
                    title: if external && !exists {
                        Text::NoCustomBackgroundsAvailable.get(locale)
                    } else {
                        missing
                    },
                    choices,
                });
            } else {
                pages.extend(choices.chunks(COLUMNS).map(|chunk| Page {
                    title: normal,
                    choices: chunk.to_vec(),
                }));
            }
        }
        pages
    }
}

fn matches_background(name: &str, pattern: &str) -> bool {
    let is_glob = pattern.contains(['*', '?']) || (pattern.contains('[') && pattern.contains(']'));
    if pattern.trim().is_empty() || !is_glob {
        return pattern.trim().is_empty() || name.contains(pattern);
    }
    let name: Vec<_> = name.to_lowercase().chars().collect();
    let pattern = pattern.to_lowercase();
    let mut pattern = pattern.chars().peekable();
    // The upstream glob matches anywhere in the name.
    let mut reached = vec![true; name.len() + 1];
    while let Some(token) = pattern.next() {
        if token == '*' {
            for i in 1..reached.len() {
                reached[i] |= reached[i - 1];
            }
            continue;
        }
        let class = if token == '[' && pattern.clone().any(|ch| ch == ']') {
            Some(
                pattern
                    .by_ref()
                    .take_while(|ch| *ch != ']')
                    .collect::<Vec<_>>(),
            )
        } else {
            None
        };
        for i in (1..reached.len()).rev() {
            let ch = name[i - 1];
            reached[i] = reached[i - 1]
                && (token == '?'
                    || class.as_ref().map_or(token == ch, |class| {
                        class.contains(&ch)
                            || class
                                .windows(3)
                                .any(|range| range[1] == '-' && (range[0]..=range[2]).contains(&ch))
                    }));
        }
        reached[0] = false;
    }
    reached.into_iter().any(|matched| matched)
}
