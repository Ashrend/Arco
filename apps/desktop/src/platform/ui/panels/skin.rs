use arco_presentation::ui::i18n::{self, Text};
use arco_presentation::ui::{
    Action, Align, Frame, Layout, Paint, Rect, ScrollKind, TextField, Thumbnail, tokens,
};

use super::super::motion::scroll_rows;
use super::{SIDES, ViewportWindow, below};
use crate::project::{BackgroundChoice, ProjectResult, SkinAssets};

const COLUMNS: usize = 4;
const GRID_PITCH: f32 = 154.;
const GRID_SLOTS: usize = 12;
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
        self.ui.reset_scroll(ScrollKind::Panel);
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
        let open = Rect::new(rect.right() - 346., rect.y, 210., 44.);
        let reload = Rect::new(open.right() + 8., rect.y, 128., 44.);
        let search = Rect::new(rect.x, rect.y, (open.x - rect.x - 10.).max(0.), 44.);
        self.draw_left_field(
            frame,
            search,
            TextField::SkinSearch,
            &self.ui.skin_search,
            true,
        );
        if self.ui.skin_search.is_empty() && self.ui_focus_value(TextField::SkinSearch).is_none() {
            frame.text(
                search.inset(9.),
                Text::SearchBackgrounds.get(locale),
                tokens::FONT_BODY,
                frame.colors.secondary,
                Align::Left,
            );
        }
        for (rect, action, label) in [
            (open, Action::BackgroundFolder, Text::OpenBackgroundFolder),
            (reload, Action::BackgroundReload, Text::Reload),
        ] {
            frame.subtle_button(
                rect,
                action,
                label.get(locale),
                tokens::FONT_BUTTON,
                false,
                true,
            );
        }
        let grid = Rect::new(
            rect.x,
            rect.y + 56.,
            rect.width,
            (rect.height - 456.).clamp(120., 290.),
        );
        self.draw_backgrounds(frame, grid);

        let active = self.current_background();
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
        let values = [SIDE_LABELS[side].get(locale), theme, note];
        let cards_y = grid.bottom() + 12.;
        let mut dropdown = None;
        for (index, (label, enabled)) in [
            (
                Text::Side,
                active.is_none_or(|choice| choice.side.is_none()),
            ),
            (
                Text::Theme,
                active.is_none_or(|choice| choice.theme.is_none()),
            ),
            (Text::NoteStyle, true),
        ]
        .into_iter()
        .enumerate()
        {
            let card = Rect::new(rect.x, cards_y + 90. * index as f32, rect.width, 80.);
            frame.setting_card_in(card, label.get(locale), "", 254.);
            let entry = frame.setting_value_rect(card);
            let action = Action::SkinSelect(index as u8);
            frame.dropdown(entry, action, values[index], enabled);
            if self.ui.dropdown == Some(action) {
                dropdown = Some((index as u8, below(entry)));
            }
        }
        let pack = Rect::new(rect.x, cards_y + 270., rect.width, 80.);
        let pack_label = i18n::skin_pack(
            locale,
            i18n::builtin(&SkinAssets::pack_label(&self.preferences), locale),
        );
        frame.setting_card_in(pack, &pack_label, "", 480.);
        let actions = [
            (Action::SkinFolderPick, Text::ChooseSkin, true),
            (
                Action::SkinFolderReset,
                Text::ResetToDefault,
                self.preferences.skin_folder.is_some(),
            ),
            (Action::SkinReload, Text::ReloadSkin, true),
        ];
        for (i, (action, label, enabled)) in actions.into_iter().enumerate() {
            let button = Rect::new(
                pack.right() - 470. + i as f32 * 150.,
                pack.y + 18.,
                142.,
                44.,
            );
            frame.button(
                button,
                action,
                label.get(locale),
                tokens::FONT_BUTTON,
                enabled,
                false,
            );
        }
        if let Some((kind, anchor)) = dropdown {
            let side_labels = SIDE_LABELS.map(|label| label.get(locale));
            let choices;
            let labels = if kind == 0 {
                &side_labels[..]
            } else {
                choices = self
                    .ui
                    .skin_choices
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>();
                &choices[..]
            };
            let menu = super::fit_dropdown(layout.bounds, anchor, labels.len().min(7));
            frame.flyout_layer(menu, anchor.y, |frame| {
                let rows = Rect::new(menu.x + 3., menu.y + 4., menu.width - 6., menu.height - 8.);
                scroll_rows(
                    frame,
                    rows,
                    ScrollKind::Options,
                    self.ui.scroll(ScrollKind::Options),
                    labels.len(),
                    super::FLYOUT_ROW,
                    |frame, index, y| {
                        let action = if kind == 0 {
                            Action::SkinSide(index as u8)
                        } else {
                            Action::SkinChoice(kind, index as u16)
                        };
                        frame.menu_item(
                            Rect::new(rows.x, y, rows.width, super::FLYOUT_ROW - 1.),
                            action,
                            labels[index],
                            labels[index] == values[kind as usize],
                        );
                    },
                );
            });
        }
    }

    fn draw_backgrounds(&self, frame: &mut Frame, rect: Rect) {
        let pages = self.background_pages();
        let active = self.current_background();
        frame.card_section(rect);
        let list = Rect::new(
            rect.x + 10.,
            rect.y + 8.,
            rect.width - 32.,
            rect.height - 16.,
        );
        let scroll = self.ui.scroll(ScrollKind::Panel);
        scroll_rows(
            frame,
            list,
            ScrollKind::Panel,
            scroll,
            pages.len(),
            GRID_PITCH,
            |frame, row, y| {
                let page = &pages[row];
                frame.section_label(Rect::new(list.x + 4., y, list.width, 25.), page.title);
                let width = list.width / COLUMNS as f32;
                for (column, (index, choice)) in page.choices.iter().enumerate() {
                    let cell = Rect::new(
                        list.x + column as f32 * width + 4.,
                        y + 27.,
                        width - 8.,
                        123.,
                    );
                    let is_selected =
                        active.is_some_and(|selected| std::ptr::eq(selected, *choice));
                    frame.surface_fill(cell, frame.colors.surface);
                    let tile_w = (cell.width - 12.).min(120.);
                    let tile = Rect::new(cell.center()[0] - tile_w * 0.5, cell.y + 5., tile_w, 90.);
                    if frame.paints() && tile.intersect(list).height > 0. {
                        let source = match &choice.image {
                            Some(path) => Thumbnail::File(path.clone()),
                            None if choice.side.as_deref() == Some("conflict") => {
                                Thumbnail::Conflict
                            }
                            None => Thumbnail::Light,
                        };
                        frame.paint.push(Paint::Thumbnail {
                            rect: tile,
                            slot: ((row * COLUMNS + column) % GRID_SLOTS) as u8,
                            source,
                            selected: is_selected,
                            opacity: 255,
                        });
                    }
                    if is_selected {
                        frame.ring(
                            cell,
                            arco_presentation::ui::RADIUS_CARD,
                            2. / frame.desktop_scale,
                            frame.colors.accent,
                        );
                    }
                    frame.fitted_text(
                        Rect::new(cell.x + 4., cell.bottom() - 28., cell.width - 8., 26.),
                        &choice.name,
                        tokens::FONT_CAPTION,
                        if is_selected {
                            frame.colors.accent
                        } else {
                            frame.colors.text
                        },
                        arco_presentation::ui::Font::Regular,
                    );
                    frame.region(cell, Action::SkinBackground(*index));
                }
            },
        );
        let total = pages.len() as f32 * GRID_PITCH;
        let max = (total - list.height).max(0.);
        if max > 0. {
            frame.scrollbar(
                Rect::new(rect.right() - 20., list.y, 18., list.height),
                Action::SkinScroll,
                scroll.offset(max) / max,
                list.height / total,
            );
        }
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
