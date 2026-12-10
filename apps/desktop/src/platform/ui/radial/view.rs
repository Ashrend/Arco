use arco_editor::{Availability, MenuCondition, MenuLayout, MenuNode};
use arco_presentation::ui::i18n::{self, Text};
use arco_presentation::ui::{
    Action, Align, FluentColumn, Font, Frame, RadialAction as R, RadialField, Rect, SegmentedItem,
    TextField, tokens,
};

use super::{
    CONDITIONS, DIRECTIONS, PARAM_ROWS, PICKER_ROWS, Picker, PickerCategory, RadialDraft,
    ViewportWindow, child, entry_label, enum_parameters, menu_label, page_title,
};
use crate::platform::radial_menu::MenuCommand;
use crate::platform::ui::panels::{
    below, dropdown_row, fit_dropdown,
    wheel::{PREVIEW_RADIUS, Wheel},
};

const SCENES: [Text; 3] = [Text::NormalMenuScene, Text::CreationMenuScene, Text::Busy];
const PREVIEW_HEADER: f32 = 102.;
const PREVIEW_FOOTER: f32 = 30.;

fn radial_settings_preview_card(body: Rect) -> Rect {
    let width = (body.width - 14.) * 0.54;
    let y = body.y + 56.;
    Rect::new(body.right() - width, y, width, body.bottom() - 58. - y)
}

fn radial_settings_preview_geometry(panel_rect: Rect) -> ([f32; 2], f32) {
    let area = panel_rect.inset(16.);
    let canvas = Rect::new(
        area.x,
        area.y + PREVIEW_HEADER,
        area.width,
        (area.height - PREVIEW_HEADER - PREVIEW_FOOTER).max(0.),
    );
    let radius = (canvas.width.min(canvas.height) * 0.5 - 12.).clamp(0., PREVIEW_RADIUS);
    (canvas.center(), radius)
}

fn settings_wheel(draft: &RadialDraft, card: Rect, items: &[super::MenuItem]) -> Wheel {
    Wheel::for_preview(
        items,
        radial_settings_preview_geometry(card),
        draft.page().layout == MenuLayout::Fixed,
        draft.preview_actual,
    )
}

impl ViewportWindow {
    pub(in crate::platform::ui) fn radial_settings(&self, frame: &mut Frame, body: Rect) {
        let locale = frame.font_locale;
        let Some(draft) = &self.ui.radial else { return };
        if let Some(picker) = draft.picker {
            self.draw_radial_picker(frame, body, draft, picker);
            return;
        }

        let top = Rect::new(body.x, body.y, body.width, 44.);
        let scene = draft.parents.first().unwrap_or(&draft.page);
        frame.segmented_control(
            Rect::new(top.x, top.y, 522., top.height),
            &std::array::from_fn::<_, 3, _>(|index| {
                SegmentedItem::new(
                    Action::Radial(R::Entry(index as u8)),
                    SCENES[index].get(locale),
                    &draft.profile.entries[index] == scene,
                )
            }),
            tokens::FONT_BUTTON,
        );
        subtle(
            frame,
            right(top, 124.),
            R::More,
            Text::MoreOptions.get(locale),
            true,
            self.ui.dropdown == Some(Action::Radial(R::More)),
        );
        subtle(
            frame,
            right(Rect::new(top.x, top.y, top.width - 134., top.height), 216.),
            R::OpenPages,
            Text::RadialPageManagement.get(locale),
            true,
            false,
        );

        let stage = radial_settings_preview_card(body);
        let mut work_top = stage.y;
        let inspector_w = stage.x - body.x - 14.;
        if !draft.profile.entries.contains(&draft.page) {
            self.draw_page_path(frame, Rect::new(body.x, work_top, inspector_w, 38.), draft);
            work_top += 46.;
        }
        let footer = Rect::new(body.x, body.bottom() - 46., body.width, 46.);
        let inspector = Rect::new(body.x, work_top, inspector_w, stage.bottom() - work_top);
        frame.card_section(stage);
        frame.surface(inspector);
        self.draw_radial_preview(frame, stage, draft);
        self.draw_radial_inspector(frame, inspector.inset(16.), draft);
        self.draw_radial_footer(frame, footer, draft);

        if self.ui.dropdown == Some(Action::Radial(R::More)) {
            let anchor = below(right(top, 260.));
            let menu = fit_dropdown(body, anchor, 3);
            frame.flyout_layer(menu, anchor.y, |frame| {
                for (index, (action, title)) in [
                    (R::Import, Text::ImportJson),
                    (R::Export, Text::ExportJson),
                    (R::Reset, Text::ResetToDefault),
                ]
                .into_iter()
                .enumerate()
                {
                    frame.menu_item(
                        dropdown_row(menu, index),
                        Action::Radial(action),
                        title.get(locale),
                        false,
                    );
                }
            });
        }
    }

    fn draw_page_path(&self, frame: &mut Frame, row: Rect, draft: &RadialDraft) {
        let locale = frame.font_locale;
        let title = page_title(&draft.page, &draft.page().title, locale);
        let mut title_x = row.x;
        if let Some(parent) = draft.parents.last() {
            let trail = Rect::new(row.x, row.y, 240., row.height);
            let index = (draft.parents.len() - 1) as u8;
            let action = Action::Radial(R::Breadcrumb(index));
            frame.tool_button(trail, action, false, true);
            let [x, y] = [trail.x + 17., trail.center()[1]];
            frame.line([x + 4., y - 5.], [x - 2., y], 1.8, frame.colors.secondary);
            frame.line([x - 2., y], [x + 4., y + 5.], 1.8, frame.colors.secondary);
            frame.fitted_text(
                Rect::new(trail.x + 34., trail.y, trail.width - 44., trail.height),
                page_title(parent, &draft.profile.pages[parent].title, locale),
                tokens::FONT_BUTTON,
                frame.colors.secondary,
                Font::Semibold,
            );
            title_x = trail.right() + 16.;
        }
        frame.strong_text(
            Rect::new(title_x, row.y, row.right() - title_x, row.height),
            title,
            tokens::FONT_BODY,
            frame.colors.text,
            Align::Left,
        );
    }

    fn draw_radial_preview(&self, frame: &mut Frame, card: Rect, draft: &RadialDraft) {
        let locale = frame.font_locale;
        let area = card.inset(16.);
        let fixed = draft.page().layout == MenuLayout::Fixed;
        let fits_fixed = draft.page().entries.len() <= 8;
        let row = Rect::new(area.x, area.y, area.width, 44.);
        let trial_row = Rect::new(area.x, row.bottom() + 8., area.width, 42.);
        frame.segmented_control(
            Rect::new(row.x, row.y, row.width - 153., row.height),
            &[
                SegmentedItem::new(
                    Action::Radial(R::Layout(true)),
                    Text::FixedEightDirections.get(locale),
                    fixed,
                )
                .enabled(fits_fixed),
                SegmentedItem::new(
                    Action::Radial(R::Layout(false)),
                    Text::EvenSpacing.get(locale),
                    !fixed,
                ),
            ],
            tokens::FONT_BUTTON,
        );
        subtle(
            frame,
            right(row, 143.),
            R::PreviewActual(!draft.preview_actual),
            Text::TryMenu.get(locale),
            true,
            draft.preview_actual,
        );
        if draft.preview_actual {
            frame.segmented_control(
                trial_row,
                &std::array::from_fn::<_, 3, _>(|index| {
                    let label = [Text::NoSelection, Text::WithSelection, Text::Busy][index];
                    SegmentedItem::new(
                        Action::Radial(R::PreviewState(index as u8)),
                        label.get(locale),
                        draft.preview_state == index,
                    )
                }),
                tokens::FONT_BUTTON,
            );
        } else if !fits_fixed {
            caption(
                frame,
                trial_row,
                Text::UseAutoLayoutForMoreThan8.get(locale),
            );
        }

        let items = self.radial_preview(draft);
        let wheel = settings_wheel(draft, card, &items);
        let pointer = frame.pointer();
        let hovered = pointer.and_then(|point| wheel.item_at(point));
        let empty = pointer.and_then(|point| wheel.add_direction_at(point));
        let drag = draft.sector_press.as_ref().filter(|press| press.dragging);
        let selected = (!draft.preview_actual && draft.item().is_some())
            .then_some(drag.map_or(draft.selected, |press| press.index));
        wheel.draw(frame, &items, selected, hovered, 255, |index| {
            Action::Radial(if draft.preview_actual {
                R::Preview(index as u8)
            } else {
                R::Item(index as u8)
            })
        });
        wheel.draw_add_targets(frame, empty);

        let status = Rect::new(
            area.x,
            area.bottom() - PREVIEW_FOOTER,
            area.width,
            PREVIEW_FOOTER,
        );
        if let Some(drag) = drag {
            let target = empty.map(usize::from).or_else(|| {
                hovered
                    .filter(|&index| index != drag.index)
                    .and_then(|index| {
                        wheel
                            .slices
                            .iter()
                            .position(|slice| slice.item == Some(index))
                    })
            });
            if let Some(target) = target {
                frame.sector(wheel.slices[target].sector, 3., frame.colors.accent);
                caption(frame, status, Text::DropSectorHere.get(locale));
            }
            return;
        }

        let can_append = !draft.preview_actual && !fixed && draft.can_add();
        if can_append {
            wheel.hub_action(frame, Action::Radial(R::AddCommand));
            wheel.hub_text(frame, "+", "", 255);
        } else if draft.preview_actual && !draft.preview_path.is_empty() {
            wheel.hub_action(frame, Action::Radial(R::PreviewBack));
            wheel.hub_text(frame, Text::Back.get(locale), "", 255);
        } else if draft.preview_actual && items.is_empty() {
            wheel.hub_text(frame, Text::NoVisibleItems.get(locale), "", 255);
        }
        let hint = if empty.is_some() {
            Text::AddToDirection.get(locale)
        } else if let Some(index) = hovered {
            if draft.preview_actual {
                match &items[index].availability {
                    Availability::Disabled(reason) => i18n::builtin(reason, locale),
                    _ => "",
                }
            } else if draft.page().entries.get(index).and_then(child).is_some() {
                Text::SelectOrOpenChild.get(locale)
            } else {
                ""
            }
        } else if can_append {
            Text::AddFromWheelCenter.get(locale)
        } else {
            ""
        };
        if !hint.is_empty() {
            fitted_caption(frame, status, hint);
        }
    }

    fn draw_radial_inspector(&self, frame: &mut Frame, area: Rect, draft: &RadialDraft) {
        let locale = frame.font_locale;
        let mut column = FluentColumn::new(area, 14.);
        let header = column.next(44.);
        let position = draft.item().map_or_else(
            || Text::NoRadialItem.get(locale).into(),
            |item| {
                item.direction
                    .filter(|_| draft.page().layout == MenuLayout::Fixed)
                    .map_or_else(
                        || i18n::radial_item_index(locale, draft.selected + 1),
                        |slot| i18n::builtin(DIRECTIONS[usize::from(slot)], locale).into(),
                    )
            },
        );
        frame.strong_text(
            Rect::new(header.x, header.y, header.width - 114., header.height),
            &position,
            tokens::FONT_CARD_TITLE,
            frame.colors.text,
            Align::Left,
        );
        subtle(
            frame,
            right(header, 104.),
            R::Remove,
            Text::RadialRemove.get(locale),
            draft.can_remove_item(),
            false,
        );
        frame.segmented_control(
            column.next(44.),
            &[
                SegmentedItem::new(
                    Action::Radial(R::RulesTab(false)),
                    Text::RadialBasic.get(locale),
                    !draft.rules_tab,
                ),
                SegmentedItem::new(
                    Action::Radial(R::RulesTab(true)),
                    Text::RadialRules.get(locale),
                    draft.rules_tab,
                ),
            ],
            tokens::FONT_BUTTON,
        );
        if draft.rules_tab {
            self.draw_radial_rules(frame, &mut column, area, draft);
        } else if draft.item().is_some() {
            self.draw_radial_basic(frame, &mut column, area, draft);
        } else {
            caption(
                frame,
                column.next(40.),
                Text::RadialSelectSector.get(locale),
            );
        }
    }

    fn draw_radial_basic(
        &self,
        frame: &mut Frame,
        column: &mut FluentColumn,
        area: Rect,
        draft: &RadialDraft,
    ) {
        let locale = frame.font_locale;
        let item = draft.item().expect("selected radial item");
        let descriptor = self.radial_descriptor(item);
        let card = column.next(104.);
        frame.card_section(card);
        let content = card.inset(14.);
        let extension = matches!(item.node, MenuNode::ExtensionSlot { .. });
        let title = match (child(item), extension, &descriptor) {
            (Some(page), _, _) => page_title(page, &draft.profile.pages[page].title, locale),
            (_, true, _) => menu_label(&item.id, entry_label(item), locale),
            (_, _, Some(command)) => command.display_label(&command.label, locale),
            _ if item.script.is_some() => Text::ScriptUnavailable.get(locale),
            _ => Text::NoCommandAssigned.get(locale),
        };
        let detail = match (child(item), extension, &descriptor) {
            (Some(_), _, _) => Text::SubmenuActionDetail.get(locale),
            (_, true, _) => Text::ExtensionSlotDetail.get(locale),
            (_, _, Some(command)) => command.display_label(&command.description, locale),
            _ => "",
        };
        let text_width = if extension {
            content.width
        } else {
            content.width - 190.
        };
        frame.fitted_text(
            Rect::new(content.x, content.y, text_width, 35.),
            title.trim_end_matches([' ', '·']),
            tokens::FONT_CARD_TITLE,
            frame.colors.text,
            Font::Semibold,
        );
        frame.fitted_text(
            Rect::new(content.x, content.y + 37., text_width, 34.),
            detail,
            tokens::FONT_CAPTION,
            frame.colors.secondary,
            Font::Regular,
        );
        if !extension {
            let (action, label, enabled) = if child(item).is_some() {
                (R::OpenChild, Text::OpenChildMenu, true)
            } else {
                (
                    R::ChangeCommand,
                    Text::ChangeWheelAction,
                    draft.can_remove_item(),
                )
            };
            primary(
                frame,
                Rect::new(content.right() - 180., card.center()[1] - 22., 180., 44.),
                action,
                label.get(locale),
                enabled,
            );
        }

        let popup = descriptor
            .as_ref()
            .and_then(|command| self.draw_radial_parameters(frame, column, draft, command));
        caption(frame, column.next(30.), Text::DisplayName.get(locale));
        self.radial_input(frame, column.next(42.), RadialField::Label);

        if let Some((index, anchor, choices)) = popup {
            let menu = fit_dropdown(area, below(anchor), choices.len().min(7));
            let selected = self.radial_field(RadialField::Param(index));
            let command = descriptor.as_ref().expect("parameter descriptor");
            frame.flyout_layer(menu, anchor.y, |frame| {
                let kind = arco_presentation::ui::ScrollKind::Options;
                let scroll = self.ui.scroll(kind);
                let area = Rect::new(menu.x + 3., menu.y + 4., menu.width - 24., menu.height - 8.);
                super::super::motion::scroll_rows(
                    frame,
                    area,
                    kind,
                    scroll,
                    choices.len(),
                    super::super::panels::FLYOUT_ROW,
                    |frame, choice, y| {
                        let value = choices[choice];
                        let row =
                            Rect::new(area.x, y, area.width, super::super::panels::FLYOUT_ROW - 1.);
                        frame.menu_item(
                            row,
                            Action::Radial(R::ParamChoice(index, choice as u8)),
                            parameter_label(command.key(), value, locale),
                            value == selected,
                        );
                    },
                );
                super::super::motion::scroll_bar(
                    frame,
                    area,
                    Action::SettingsOptionsScroll,
                    scroll,
                    choices.len() as f32 * super::super::panels::FLYOUT_ROW,
                );
            });
        }
    }

    fn draw_radial_parameters(
        &self,
        frame: &mut Frame,
        column: &mut FluentColumn,
        draft: &RadialDraft,
        command: &MenuCommand,
    ) -> Option<(u8, Rect, &'static [&'static str])> {
        let locale = frame.font_locale;
        let offset = draft.param_page * PARAM_ROWS;
        let mut popup = None;
        for (index, spec) in command
            .params
            .iter()
            .enumerate()
            .skip(offset)
            .take(PARAM_ROWS)
        {
            caption(
                frame,
                column.next(28.),
                command.display_label(&spec.label, locale),
            );
            let options = column.next(42.);
            let index = index as u8;
            let field = RadialField::Param(index);
            let choices = enum_parameters(command, spec);
            if choices.is_empty() {
                self.radial_input(frame, options, field);
            } else if choices.len() <= 3 {
                let selected = self.radial_field(field);
                let segments: Vec<_> = choices
                    .iter()
                    .enumerate()
                    .map(|(choice, &value)| {
                        SegmentedItem::new(
                            Action::Radial(R::ParamChoice(index, choice as u8)),
                            parameter_label(command.key(), value, locale),
                            selected == value,
                        )
                    })
                    .collect();
                frame.segmented_control(options, &segments, tokens::FONT_BUTTON);
            } else {
                let selected = self.radial_field(field);
                let label = choices
                    .iter()
                    .find(|&&value| value == selected)
                    .map_or_else(
                        || Text::Default.get(locale),
                        |&value| parameter_label(command.key(), value, locale),
                    );
                let action = Action::Radial(R::ParamOptions(index));
                frame.dropdown(options, action, label, true);
                if self.ui.dropdown == Some(action) {
                    popup = Some((index, options, choices));
                }
            }
        }
        if command.params.len() > PARAM_ROWS {
            let row = column.next(42.);
            subtle(
                frame,
                cell(row, 0),
                R::ParamPage(-1),
                Text::PreviousParameters.get(locale),
                offset > 0,
                false,
            );
            subtle(
                frame,
                cell(row, 1),
                R::ParamPage(1),
                Text::NextParameters.get(locale),
                offset + PARAM_ROWS < command.params.len(),
                false,
            );
        }
        popup
    }

    fn draw_radial_rules(
        &self,
        frame: &mut Frame,
        column: &mut FluentColumn,
        area: Rect,
        draft: &RadialDraft,
    ) {
        let locale = frame.font_locale;
        let mut popup = None;
        if let Some(MenuNode::Item {
            command,
            submenu,
            when,
            ..
        }) = draft.item().map(|item| &item.node)
        {
            caption(frame, column.next(30.), Text::Visibility.get(locale));
            let selected = if matches!(when, MenuCondition::CommandAvailable(_)) {
                Some(0)
            } else {
                CONDITIONS
                    .iter()
                    .position(|(_, condition)| condition == when)
                    .map(|index| index + 1)
            };
            let labels = [
                Text::WhenAvailable,
                CONDITIONS[0].0,
                CONDITIONS[1].0,
                CONDITIONS[2].0,
                CONDITIONS[3].0,
                CONDITIONS[4].0,
            ];
            let anchor = column.next(44.);
            let action = Action::Radial(R::ConditionOptions);
            frame.dropdown(
                anchor,
                action,
                selected
                    .map_or(Text::CustomRule, |index| labels[index])
                    .get(locale),
                draft.can_remove_item(),
            );
            if self.ui.dropdown == Some(action) {
                popup = Some((anchor, labels, selected, command.is_some()));
            }
            if submenu.is_some() {
                caption(frame, column.next(30.), Text::RadialEntryAction.get(locale));
                let row = column.next(44.);
                button(
                    frame,
                    cell(row, 0),
                    R::EnterCommand,
                    Text::SetEntryAction.get(locale),
                    true,
                );
                subtle(
                    frame,
                    cell(row, 1),
                    R::ClearEnter,
                    Text::ClearEntryAction.get(locale),
                    command.is_some(),
                    false,
                );
            }
        }
        caption(frame, column.next(30.), Text::RadialStructure.get(locale));
        for (action, label, enabled) in [
            (R::MoveToPage, Text::MoveToPage, draft.can_remove_item()),
            (R::Link, Text::LinkSubmenu, draft.can_add()),
            (R::AddSlot, Text::AddSlot, draft.can_add()),
        ] {
            button(frame, column.next(44.), action, label.get(locale), enabled);
        }

        if let Some((anchor, labels, selected, can_use_command)) = popup {
            let menu = fit_dropdown(area, below(anchor), labels.len());
            frame.flyout_layer(menu, anchor.y, |frame| {
                for (index, label) in labels.into_iter().enumerate() {
                    let row = dropdown_row(menu, index);
                    if index == 0 && !can_use_command {
                        frame.text(
                            Rect::new(row.x + 32., row.y, row.width - 40., row.height),
                            label.get(locale),
                            tokens::FONT_BODY,
                            frame.colors.disabled,
                            Align::Left,
                        );
                    } else {
                        frame.menu_item(
                            row,
                            Action::Radial(R::Condition(index as u8)),
                            label.get(locale),
                            selected == Some(index),
                        );
                    }
                }
            });
        }
    }

    fn draw_radial_footer(&self, frame: &mut Frame, footer: Rect, draft: &RadialDraft) {
        let locale = frame.font_locale;
        let editing = self.ui.focus.as_ref().is_some_and(|input| {
            matches!(input.field, TextField::Radial(field) if field != RadialField::Search)
                && input.is_dirty()
        });
        let dirty = editing
            || draft.profile != *self.radial_menu.profile()
            || !draft.invalid_params.is_empty();
        let status_w = if dirty { 178. } else { 0. };
        let hint = if draft.page().layout == MenuLayout::Fixed {
            Text::DragFixedWheelHint
        } else {
            Text::DragAutoWheelHint
        };
        caption(
            frame,
            Rect::new(
                footer.x,
                footer.y,
                footer.width - 380. - status_w,
                footer.height,
            ),
            hint.get(locale),
        );
        if dirty {
            frame.text(
                Rect::new(
                    footer.right() - 380. - status_w,
                    footer.y,
                    status_w,
                    footer.height,
                ),
                Text::UnsavedChanges.get(locale),
                tokens::FONT_CAPTION,
                frame.colors.accent,
                Align::Right,
            );
        }
        subtle(
            frame,
            Rect::new(footer.right() - 374., footer.y, 172., footer.height),
            R::Discard,
            Text::DiscardRadialChanges.get(locale),
            dirty,
            false,
        );
        primary(
            frame,
            right(footer, 190.),
            R::Apply,
            Text::SaveAndApply.get(locale),
            dirty,
        );
    }

    fn draw_radial_picker(
        &self,
        frame: &mut Frame,
        body: Rect,
        draft: &RadialDraft,
        picker: Picker,
    ) {
        let locale = frame.font_locale;
        let mut column = FluentColumn::new(body, 10.);
        if matches!(picker, Picker::Pages { link: false }) {
            let row = column.next(44.);
            caption(
                frame,
                Rect::new(row.x, row.y, 152., row.height),
                Text::RadialPageName.get(locale),
            );
            self.radial_input(
                frame,
                Rect::new(row.x + 158., row.y, row.width - 572., row.height),
                RadialField::Title,
            );
            subtle(
                frame,
                Rect::new(row.right() - 400., row.y, 170., row.height),
                R::RemovePage,
                Text::DeletePage.get(locale),
                draft.can_remove_page(),
                false,
            );
            button(
                frame,
                right(row, 220.),
                R::NewPage,
                Text::NewSubmenu.get(locale),
                draft.can_add(),
            );
        }
        let row = column.next(44.);
        self.radial_input(
            frame,
            Rect::new(row.x, row.y, row.width - 148., row.height),
            RadialField::Search,
        );
        subtle(
            frame,
            right(row, 136.),
            R::ClosePicker,
            Text::Back.get(locale),
            true,
            false,
        );
        if let Picker::Commands { replace, .. } = picker {
            let segments: Vec<_> = PickerCategory::ALL
                .iter()
                .enumerate()
                .filter_map(|(index, &(category, title))| {
                    (!replace || category != PickerCategory::Submenus).then_some(
                        SegmentedItem::new(
                            Action::Radial(R::PickerCategory(index as u8)),
                            title.get(locale),
                            draft.picker_category == category,
                        ),
                    )
                })
                .collect();
            frame.segmented_control(column.next(44.), &segments, tokens::FONT_BUTTON);
        }

        let footer = Rect::new(body.x, body.bottom() - 46., body.width, 46.);
        let list = Rect::new(
            body.x,
            column.remaining().y,
            body.width,
            footer.y - 12. - column.remaining().y,
        );
        frame.card_section(list);
        let content = list.inset(12.);
        let inner = Rect::new(content.x, content.y, content.width - 20., content.height);
        let row_pitch = (inner.height / PICKER_ROWS as f32).max(1.);
        let options = self.radial_choices(draft, picker);
        let kind = arco_presentation::ui::ScrollKind::Picker;
        let scroll = self.ui.scroll(kind);
        super::super::motion::scroll_rows(
            frame,
            inner,
            kind,
            scroll,
            options.len(),
            row_pitch,
            |frame, index, y| {
                let option = &options[index];
                let (title, detail) = option.text(draft, locale);
                let row = Rect::new(inner.x, y, inner.width, row_pitch - 5.);
                frame.tool_button(row, Action::Radial(R::Pick(index as u16)), false, true);
                let label = row.inset(10.);
                let title_width = if detail.is_empty() {
                    label.width
                } else {
                    label.width * 0.39
                };
                frame.strong_text(
                    Rect::new(label.x, label.y, title_width, label.height),
                    title.trim_end_matches([' ', '·']),
                    tokens::FONT_BODY,
                    frame.colors.text,
                    Align::Left,
                );
                if !detail.is_empty() {
                    fitted_caption(
                        frame,
                        Rect::new(
                            label.x + title_width + 14.,
                            label.y,
                            label.width - title_width - 14.,
                            label.height,
                        ),
                        detail,
                    );
                }
            },
        );
        if options.is_empty() {
            caption(frame, inner, Text::NoMatches.get(locale));
        }
        super::super::motion::scroll_bar(
            frame,
            inner,
            Action::PickerScroll,
            scroll,
            options.len() as f32 * row_pitch,
        );
        let max = (options.len() as f32 * row_pitch - inner.height).max(0.);
        let offset = scroll.offset(max);
        frame.text(
            footer,
            i18n::page_of(
                locale,
                ((offset / inner.height.max(1.)).floor() as usize + 1)
                    .min(options.len().div_ceil(PICKER_ROWS).max(1)),
                options.len().div_ceil(PICKER_ROWS).max(1),
            ),
            tokens::FONT_CAPTION,
            frame.colors.secondary,
            Align::Center,
        );
        subtle(
            frame,
            Rect::new(footer.x, footer.y, 160., footer.height),
            R::PickerPage(-1),
            Text::Previous.get(locale),
            offset > 0.,
            false,
        );
        subtle(
            frame,
            right(footer, 160.),
            R::PickerPage(1),
            Text::Next.get(locale),
            offset < max,
            false,
        );
    }

    fn radial_input(&self, frame: &mut Frame, rect: Rect, field: RadialField) {
        let locale = frame.font_locale;
        let value = self.radial_field(field);
        let field = TextField::Radial(field);
        self.draw_left_field(frame, rect, field, &value, true);
        if field == TextField::Radial(RadialField::Search)
            && value.is_empty()
            && self.ui_focus_value(field).is_none()
        {
            caption(
                frame,
                rect.inset(8.),
                Text::SearchCommandsPagesOrSlots.get(locale),
            );
        }
    }
}

fn caption(frame: &mut Frame, rect: Rect, title: &str) {
    frame.text(
        rect,
        title,
        tokens::FONT_CAPTION,
        frame.colors.secondary,
        Align::Left,
    );
}

fn fitted_caption(frame: &mut Frame, rect: Rect, title: &str) {
    frame.fitted_text(
        rect,
        title,
        tokens::FONT_CAPTION,
        frame.colors.secondary,
        Font::Regular,
    );
}

fn button(frame: &mut Frame, rect: Rect, action: R, title: &str, enabled: bool) {
    frame.button(
        rect,
        Action::Radial(action),
        title,
        tokens::FONT_BUTTON,
        enabled,
        false,
    );
}

fn subtle(frame: &mut Frame, rect: Rect, action: R, title: &str, enabled: bool, selected: bool) {
    frame.subtle_button(
        rect,
        Action::Radial(action),
        title,
        tokens::FONT_BUTTON,
        selected,
        enabled,
    );
}

fn primary(frame: &mut Frame, rect: Rect, action: R, title: &str, enabled: bool) {
    frame.button(
        rect,
        Action::Radial(action),
        title,
        tokens::FONT_BUTTON,
        enabled,
        true,
    );
}

fn right(row: Rect, width: f32) -> Rect {
    Rect::new(row.right() - width, row.y, width, row.height)
}

fn cell(row: Rect, index: usize) -> Rect {
    let width = (row.width - 10.) * 0.5;
    Rect::new(
        row.x + (width + 10.) * index as f32,
        row.y,
        width,
        row.height,
    )
}

fn parameter_label(
    command: &str,
    value: &'static str,
    locale: arco_presentation::ui::FontLocale,
) -> &'static str {
    let label = match (command, value) {
        ("tool.arc.set_color", "0") => Text::Blue,
        ("tool.arc.set_color", "1") => Text::Red,
        ("tool.arc.set_color", "2") => Text::Green,
        ("tool.arc.set_color", "3") => Text::Gray,
        ("tool.arc.set_line", "false") => Text::Solid,
        ("tool.arc.set_line", "true") => Text::Trace,
        ("tool.arctap.set_standalone", "false") => Text::Attached,
        ("tool.arctap.set_standalone", "true") => Text::Standalone,
        ("tool.select_mode", "select") => Text::Selection,
        ("tool.select_mode", "tap") => return "Tap",
        ("tool.select_mode", "hold") => return "Hold",
        ("tool.select_mode", "arc") => return "Arc",
        ("tool.select_mode", "arctap") => return "ArcTap",
        ("tool.reselect", "timing") => Text::Time,
        ("tool.reselect", "end_timing") => Text::ReselectEndTime,
        ("tool.reselect", "start_position") => Text::StartPosition,
        ("tool.reselect", "end_position") => Text::EndPosition,
        ("tool.reselect", "lane") => Text::Lane,
        (_, "false") => Text::No,
        (_, "true") => Text::Yes,
        _ => return value,
    };
    label.get(locale)
}

#[cfg(test)]
mod preview_tests {
    use super::*;
    use arco_editor::RadialMenuModel;

    #[test]
    fn normal_create_and_trial_share_the_exact_wheel_center_and_radius() {
        let model = RadialMenuModel::arcade_plus_default();
        let mut draft = RadialDraft::new(model.profile().clone());
        let body = Rect::new(300., 160., 1060., 744.);
        let card = radial_settings_preview_card(body);
        let geometry = |draft: &RadialDraft| {
            let wheel = settings_wheel(draft, card, &[]);
            assert!(wheel.ring.outer > 0.);
            assert!(
                wheel
                    .slices
                    .iter()
                    .all(|slice| slice.sector.center == wheel.ring.center)
            );
            (wheel.ring.center, wheel.ring.outer)
        };
        let normal = geometry(&draft);
        draft.open_page(draft.profile.entries[1].clone());
        let create = geometry(&draft);
        draft.preview_actual = true;
        assert_eq!(normal, create);
        assert_eq!(normal, geometry(&draft));
    }
}
