use arco_presentation::ui::i18n::{self, Text};
use arco_presentation::ui::{
    Action, Align, Font, FontLocale, Frame, Paint, RADIUS_CARD, Rect, ScrollKind, ScrollRegion,
    TextField, Thumbnail, tokens,
};

use super::super::motion::{scroll_content, scroll_rows};
use super::{SIDES, ViewportWindow, below};
use crate::project::{BackgroundChoice, Preferences, ProjectResult, ShutterStyle, SkinAssets};

const COLUMNS: usize = 4;
const CARD_HEIGHT: f32 = 146.;
const CARD_PITCH: f32 = 154.;
const HEADER_HEIGHT: f32 = 34.;
const SIDE_LABELS: [Text; 4] = [
    Text::LightSkin,
    Text::Conflict,
    Text::Colorless,
    Text::Lephon,
];
const NOTE_SIDE_LABELS: [Text; 3] = [Text::FollowTrackSide, Text::LightSkin, Text::Conflict];

enum GalleryRow<'a> {
    Header { title: &'static str, count: usize },
    Empty(&'static str),
    Cards(Vec<(usize, &'a BackgroundChoice)>),
}

impl GalleryRow<'_> {
    fn height(&self) -> f32 {
        match self {
            Self::Header { .. } | Self::Empty(_) => HEADER_HEIGHT,
            Self::Cards(_) => CARD_PITCH,
        }
    }
}

impl ViewportWindow {
    pub(in crate::platform) fn reload_background_catalog(&mut self) {
        self.ui.skin_backgrounds = SkinAssets::backgrounds(&self.preferences);
        self.ui.skin_search.clear();
        self.ui.reset_scroll(ScrollKind::Panel);
    }

    pub(in crate::platform::ui) fn choose_background(&mut self, index: usize) -> ProjectResult<()> {
        let Some(choice) = self.ui.skin_backgrounds.get(index) else {
            return Ok(());
        };
        let mut preferences = self.preferences.clone();
        select_background(&mut preferences, choice);
        preferences.save(&self.preferences_path)?;
        self.preferences = preferences;
        self.request_skin_background()?;
        Ok(())
    }

    fn current_background(&self) -> Option<usize> {
        let preferences = &self.preferences;
        let choices = &self.ui.skin_backgrounds;
        if let Some(path) = &preferences.external_background {
            return choices
                .iter()
                .position(|choice| choice.external && choice.image.as_ref() == Some(path));
        }
        preferences
            .selected_background
            .as_deref()
            .and_then(|name| {
                choices.iter().position(|choice| {
                    !choice.external && clean_name(&choice.name) == clean_name(name)
                })
            })
            .or_else(|| choices.iter().position(|choice| !choice.external))
    }

    pub(super) fn skin_content(&self, frame: &mut Frame, dialog: Rect, rect: Rect) {
        let locale = frame.font_locale;
        let pack = Rect::new(rect.x, rect.y, rect.width, 74.);
        let styles = Rect::new(rect.x, rect.bottom() - 102., rect.width, 102.);
        let gallery = Rect::new(
            rect.x,
            pack.bottom() + 12.,
            rect.width,
            (rect.height - 74. - 12. - 12. - 102.).max(220.),
        );
        let name = frame.label_value(|| SkinAssets::pack_label(&self.preferences));
        draw_pack(
            frame,
            pack,
            i18n::builtin(&name, locale),
            self.preferences.skin_folder.is_some(),
        );
        self.draw_backgrounds(frame, gallery);

        let side = SIDES
            .iter()
            .position(|side| side.eq_ignore_ascii_case(&self.preferences.selected_side))
            .unwrap_or(0);
        let note_side = match self.preferences.selected_note_side.as_deref() {
            Some("light") => 1,
            Some("conflict") => 2,
            _ => 0,
        };
        let default = Text::Default.get(locale);
        let shutter_style =
            ShutterStyle::from_preference(self.preferences.selected_shutter.as_deref());
        let values = [
            SIDE_LABELS[side].get(locale),
            NOTE_SIDE_LABELS[note_side].get(locale),
            self.preferences
                .selected_theme
                .as_deref()
                .map_or(default, clean_name),
            self.preferences
                .selected_note
                .as_deref()
                .map_or(default, clean_name),
            shutter_style.label().get(locale),
        ];
        if let Some((kind, mut anchor)) = draw_styles(frame, styles, values, self.ui.dropdown) {
            let side_labels = SIDE_LABELS.map(|label| label.get(locale));
            let note_side_labels = NOTE_SIDE_LABELS.map(|label| label.get(locale));
            let shutter_labels = ShutterStyle::ALL.map(|style| style.label().get(locale));
            let choices;
            let (labels, selected) = match kind {
                0 => (&side_labels[..], side),
                1 => (&note_side_labels[..], note_side),
                4 => (&shutter_labels[..], shutter_style as usize),
                _ => {
                    let preference = if kind == 2 {
                        &self.preferences.selected_theme
                    } else {
                        &self.preferences.selected_note
                    };
                    let selected = preference
                        .as_ref()
                        .and_then(|name| {
                            self.ui
                                .skin_choices
                                .iter()
                                .position(|choice| clean_name(choice) == clean_name(name))
                        })
                        .unwrap_or(0);
                    choices = self
                        .ui
                        .skin_choices
                        .iter()
                        .map(|name| clean_name(name))
                        .collect::<Vec<_>>();
                    (&choices[..], selected)
                }
            };
            if kind == 4 {
                anchor.x = anchor.right() - anchor.width.max(204.);
                anchor.width = anchor.width.max(204.);
            }
            let menu = super::fit_dropdown(dialog.inset(8.), anchor, labels.len().min(7));
            frame.flyout_layer(menu, anchor.y, |frame| {
                let scrolling = labels.len() > 7;
                let rows = Rect::new(
                    menu.x + 3.,
                    menu.y + 4.,
                    menu.width - if scrolling { 25. } else { 6. },
                    menu.height - 8.,
                );
                let scroll = self.ui.scroll(ScrollKind::Options);
                scroll_rows(
                    frame,
                    rows,
                    ScrollKind::Options,
                    scroll,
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
                            index == selected,
                        );
                    },
                );
                if scrolling {
                    let total = labels.len() as f32 * super::FLYOUT_ROW;
                    let max = total - rows.height;
                    frame.scrollbar(
                        Rect::new(menu.right() - 19., rows.y, 19., rows.height),
                        Action::SettingsOptionsScroll,
                        scroll.offset(max) / max,
                        rows.height / total,
                    );
                }
            });
        }
    }

    fn draw_backgrounds(&self, frame: &mut Frame, rect: Rect) {
        let locale = frame.font_locale;
        frame.card_section(rect);
        let toolbar = Rect::new(rect.x + 14., rect.y + 14., rect.width - 28., 40.);
        let reload = Rect::new(toolbar.right() - 104., toolbar.y, 104., 40.);
        let open = Rect::new(reload.x - 218., toolbar.y, 210., 40.);
        let search = Rect::new(toolbar.x, toolbar.y, open.x - toolbar.x - 10., 40.);
        self.draw_left_field(
            frame,
            search,
            TextField::SkinSearch,
            &self.ui.skin_search,
            true,
        );
        if self.ui.skin_search.is_empty()
            && self
                .ui
                .focus
                .as_ref()
                .is_none_or(|input| input.field != TextField::SkinSearch)
        {
            frame.text(
                search.inset(9.),
                Text::SearchBackgrounds.get(locale),
                tokens::FONT_BODY,
                frame.colors.secondary,
                Align::Left,
            );
        }
        for (button, action, label) in [
            (open, Action::BackgroundFolder, Text::OpenBackgroundFolder),
            (reload, Action::BackgroundReload, Text::Reload),
        ] {
            frame.subtle_button(button, action, label.get(locale), 20., false, true);
        }
        let divider = toolbar.bottom() + 10.;
        frame.fill(
            Rect::new(toolbar.x, divider, toolbar.width, 1.),
            frame.colors.stroke,
        );
        let list = Rect::new(
            rect.x + 14.,
            divider + 10.,
            rect.width - 38.,
            rect.bottom() - divider - 22.,
        );
        let rows = background_rows(&self.ui.skin_backgrounds, &self.ui.skin_search, locale);
        let active = self.current_background();
        let scroll = self.ui.scroll(ScrollKind::Panel);
        let total: f32 = rows.iter().map(GalleryRow::height).sum();
        let max = (total - list.height).max(0.);
        let offset = scroll.paint_offset(max, frame.desktop_scale);
        frame.scroll_region(
            list,
            ScrollRegion {
                kind: ScrollKind::Panel,
                max,
                step: CARD_PITCH,
            },
        );
        scroll_content(frame, list, offset, |frame| {
            let viewport = Rect::new(list.x, list.y + offset, list.width, list.height);
            let mut y = list.y;
            let mut card_row = 0;
            for row in &rows {
                if y >= viewport.bottom() {
                    break;
                }
                if y + row.height() > viewport.y {
                    match row {
                        GalleryRow::Header { title, count } => {
                            let label = Rect::new(list.x + 4., y + 4., list.width - 8., 26.);
                            if fully_visible(viewport, label) {
                                frame.section_label(label, &format!("{title} ({count})"));
                            }
                        }
                        GalleryRow::Empty(message) => {
                            let label = Rect::new(list.x + 4., y + 4., list.width - 8., 26.);
                            if fully_visible(viewport, label) {
                                frame.text(
                                    label,
                                    *message,
                                    tokens::FONT_CAPTION,
                                    frame.colors.secondary,
                                    Align::Left,
                                );
                            }
                        }
                        GalleryRow::Cards(choices) => {
                            let width = (list.width - 24.) / COLUMNS as f32;
                            for (column, &(index, choice)) in choices.iter().enumerate() {
                                let cell = Rect::new(
                                    list.x + column as f32 * (width + 8.),
                                    y,
                                    width,
                                    CARD_HEIGHT,
                                );
                                let slot = ((card_row % 4) * COLUMNS + column) as u8;
                                draw_background_card(
                                    frame,
                                    cell,
                                    viewport,
                                    index,
                                    choice,
                                    active == Some(index),
                                    slot,
                                );
                            }
                        }
                    }
                }
                card_row += usize::from(matches!(row, GalleryRow::Cards(_)));
                y += row.height();
            }
        });
        if max > 0. {
            frame.scrollbar(
                Rect::new(rect.right() - 20., list.y, 18., list.height),
                Action::SkinScroll,
                scroll.offset(max) / max,
                list.height / total,
            );
        }
    }
}

fn select_background(preferences: &mut Preferences, choice: &BackgroundChoice) {
    if choice.external {
        preferences.external_background = choice.image.clone();
    } else {
        preferences.external_background = None;
        preferences.selected_background = Some(choice.name.clone());
    }
}

fn draw_pack(frame: &mut Frame, pack: Rect, name: &str, can_reset: bool) {
    let locale = frame.font_locale;
    frame.card_section(pack);
    let first_button = pack.right() - 14. - 3. * 132. - 2. * 8.;
    let name_width = first_button - pack.x - 28.;
    frame.text(
        Rect::new(pack.x + 14., pack.y + 13., name_width, 18.),
        Text::SkinPack.get(locale),
        14.,
        frame.colors.secondary,
        Align::Left,
    );
    frame.strong_text(
        Rect::new(pack.x + 14., pack.y + 32., name_width, 28.),
        name,
        20.,
        frame.colors.text,
        Align::Left,
    );
    for (i, (action, label, enabled)) in [
        (Action::SkinFolderPick, Text::ChooseSkin, true),
        (Action::SkinReload, Text::ReloadSkin, true),
        (Action::SkinFolderReset, Text::ResetToDefault, can_reset),
    ]
    .into_iter()
    .enumerate()
    {
        frame.button(
            Rect::new(first_button + i as f32 * 140., pack.y + 17., 132., 40.),
            action,
            label.get(locale),
            20.,
            enabled,
            false,
        );
    }
}

fn draw_styles(
    frame: &mut Frame,
    styles: Rect,
    values: [&str; 5],
    active: Option<Action>,
) -> Option<(u8, Rect)> {
    frame.card_section(styles);
    let width = (styles.width - 6. * 14.) / 5.;
    let locale = frame.font_locale;
    let mut dropdown = None;
    for (index, label) in [
        Text::Side,
        Text::NoteSide,
        Text::Theme,
        Text::NoteStyle,
        Text::ShutterStyle,
    ]
    .into_iter()
    .enumerate()
    {
        let x = styles.x + 14. + index as f32 * (width + 14.);
        frame.text(
            Rect::new(x, styles.y + 14., width, 24.),
            label.get(locale),
            14.,
            frame.colors.secondary,
            Align::Left,
        );
        let entry = Rect::new(x, styles.y + 41., width, 42.);
        let action = Action::SkinSelect(index as u8);
        frame.dropdown(entry, action, values[index], true);
        if active == Some(action) {
            let mut anchor = below(entry);
            anchor.height = entry.height;
            dropdown = Some((index as u8, anchor));
        }
    }
    dropdown
}

fn draw_background_card(
    frame: &mut Frame,
    cell: Rect,
    viewport: Rect,
    index: usize,
    choice: &BackgroundChoice,
    selected: bool,
    slot: u8,
) {
    let action = Action::SkinBackground(index);
    let hovered = frame.hover_amount(cell, action) > 0.;
    frame.card(
        cell,
        if selected {
            frame.colors.selected
        } else {
            frame.colors.surface
        },
        if hovered && !selected {
            frame.colors.secondary
        } else {
            frame.colors.stroke
        },
    );
    let image_area = Rect::new(
        cell.x + 6.,
        cell.y + 6.,
        cell.width - 12.,
        CARD_HEIGHT - 40.,
    );
    let height = image_area.width * 9. / 16.;
    let tile = Rect::new(
        image_area.x,
        image_area.center()[1] - height * 0.5,
        image_area.width,
        height,
    );
    if frame.paints() && tile.intersect(image_area).intersect(viewport).height > 0. {
        let source = match &choice.image {
            Some(path) => Thumbnail::File(path.clone()),
            None if clean_name(&choice.name) == "DefaultConflict" => Thumbnail::Conflict,
            None => Thumbnail::Light,
        };
        frame.clip_layer(image_area, |frame| {
            frame.paint.push(Paint::Thumbnail {
                rect: tile,
                slot,
                source,
                selected,
                opacity: 255,
            });
        });
    }
    if selected {
        frame.ring(
            cell,
            RADIUS_CARD,
            2. / frame.desktop_scale,
            frame.colors.accent,
        );
    }
    let label = Rect::new(cell.x + 6., cell.bottom() - 31., cell.width - 12., 28.);
    if fully_visible(viewport, label) {
        let (color, font) = if selected {
            (frame.colors.accent, Font::Semibold)
        } else {
            (frame.colors.text, Font::Regular)
        };
        frame.fitted_text(
            label,
            clean_name(&choice.name),
            tokens::FONT_CAPTION,
            color,
            font,
        );
    }
    frame.region(cell, action);
}

fn fully_visible(viewport: Rect, label: Rect) -> bool {
    label.y >= viewport.y && label.bottom() <= viewport.bottom()
}

fn clean_name(name: &str) -> &str {
    name.trim_matches('"')
}

fn background_rows<'a>(
    backgrounds: &'a [BackgroundChoice],
    search: &str,
    locale: FontLocale,
) -> Vec<GalleryRow<'a>> {
    let mut rows = Vec::new();
    for (external, title, missing) in [
        (
            false,
            Text::SkinBackgrounds,
            Text::NoMatchingSkinBackgrounds,
        ),
        (
            true,
            Text::CustomBackgrounds,
            Text::NoMatchingCustomBackgrounds,
        ),
    ] {
        let mut candidates = backgrounds
            .iter()
            .enumerate()
            .filter(|(_, choice)| choice.external == external)
            .peekable();
        let available = candidates.peek().is_some();
        let choices: Vec<_> = candidates
            .filter(|(_, choice)| matches_background(clean_name(&choice.name), search))
            .collect();
        let count = choices.len();
        rows.push(GalleryRow::Header {
            title: title.get(locale),
            count,
        });
        if count == 0 {
            let missing = if external && !available {
                Text::NoCustomBackgroundsAvailable
            } else {
                missing
            };
            rows.push(GalleryRow::Empty(missing.get(locale)));
        } else {
            rows.extend(
                choices
                    .chunks(COLUMNS)
                    .map(|chunk| GalleryRow::Cards(chunk.to_vec())),
            );
        }
    }
    rows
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
