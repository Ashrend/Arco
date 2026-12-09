use arco_editor::{Availability, MenuCondition, MenuLayout, MenuNode};
use arco_presentation::ui::i18n::{self, Text};
use arco_presentation::ui::{
    Action, Align, FluentColumn, Font, Frame, RadialAction as R, RadialField, Rect, SegmentedItem,
    TextField,
};

use super::{
    CONDITIONS, DIRECTIONS, PARAM_ROWS, PICKER_ROWS, Picker, PickerCategory, RadialDraft,
    ViewportWindow, child, enum_parameters, page_title,
};
use crate::platform::ui::panels::wheel::Wheel;

const SCENES: [Text; 3] = [
    Text::NormalMenuScene,
    Text::CreationMenuScene,
    Text::OperationMenuScene,
];

impl ViewportWindow {
    pub(in crate::platform::ui) fn radial_settings(&self, frame: &mut Frame, body: Rect) {
        let locale = frame.font_locale;
        let Some(draft) = &self.ui.radial else { return };
        if let Some(picker) = draft.picker {
            self.draw_radial_picker(frame, body, draft, picker);
            return;
        }

        let scene_width = body.width - 318.;
        let scene_page = draft.parents.first().unwrap_or(&draft.page);
        frame.segmented_control(
            Rect::new(body.x, body.y, scene_width, 42.),
            &std::array::from_fn::<_, 3, _>(|index| {
                SegmentedItem::new(
                    Action::Radial(R::Entry(index as u8)),
                    SCENES[index].get(locale),
                    &draft.profile.entries[index] == scene_page,
                )
            }),
            20.,
        );
        fitted_btn(
            frame,
            Rect::new(body.right() - 308., body.y, 144., 42.),
            R::OpenPages,
            Text::AllPages.get(locale),
            true,
            false,
        );
        fitted_btn(
            frame,
            Rect::new(body.right() - 154., body.y, 154., 42.),
            R::NewPage,
            Text::NewSubmenu.get(locale),
            draft.can_add(),
            false,
        );
        self.draw_page_path(
            frame,
            Rect::new(body.x, body.y + 52., body.width, 38.),
            draft,
        );

        let work_top = body.y + 102.;
        let footer_y = body.bottom() - 44.;
        let work_h = footer_y - 12. - work_top;
        let left_w = (body.width - 14.) * 0.49;
        let left_card = Rect::new(body.x, work_top, left_w, work_h);
        let right_card = Rect::new(
            left_card.right() + 14.,
            work_top,
            body.width - left_w - 14.,
            work_h,
        );
        frame.surface(left_card);
        frame.surface(right_card);
        self.draw_radial_preview(frame, left_card.inset(14.), draft);
        self.draw_radial_inspector(frame, right_card.inset(14.), draft);

        for (index, (action, title)) in [
            (R::Import, Text::ImportJson),
            (R::Export, Text::ExportJson),
            (R::Reset, Text::ResetToDefault),
        ]
        .into_iter()
        .enumerate()
        {
            fitted_btn(
                frame,
                Rect::new(body.x + index as f32 * 126., footer_y, 118., 44.),
                action,
                title.get(locale),
                true,
                false,
            );
        }
        let editing = self.ui.focus.as_ref().is_some_and(|input| {
            matches!(input.field, TextField::Radial(field) if field != RadialField::Search)
                && input.is_dirty()
        });
        let dirty = editing
            || draft.profile != *self.radial_menu.profile()
            || !draft.invalid_params.is_empty();
        if dirty {
            frame.fitted_text(
                Rect::new(body.right() - 376., footer_y, 186., 44.),
                Text::UnsavedChanges.get(locale),
                18.,
                frame.colors.secondary,
                Font::Regular,
            );
        }
        primary_button(
            frame,
            Rect::new(body.right() - 182., footer_y, 182., 44.),
            R::Apply,
            Text::SaveAndApply.get(locale),
            dirty,
        );
    }

    fn draw_page_path(&self, frame: &mut Frame, row: Rect, draft: &RadialDraft) {
        let locale = frame.font_locale;
        let is_scene = draft.profile.entries.contains(&draft.page);
        let delete_width = if is_scene { 0. } else { 130. };
        let trail_width = if draft.parents.is_empty() {
            90.
        } else {
            row.width * 0.55
        };
        if draft.parents.is_empty() {
            frame.text(
                Rect::new(row.x, row.y, trail_width, row.height),
                Text::ThisPage.get(locale),
                19.,
                frame.colors.secondary,
                Align::Left,
            );
        } else {
            let pitch = (trail_width / draft.parents.len() as f32).min(160.);
            for (level, id) in draft.parents.iter().enumerate() {
                let title = draft
                    .profile
                    .entries
                    .iter()
                    .position(|entry| entry == id)
                    .map_or_else(
                        || page_title(id, &draft.profile.pages[id].title, locale),
                        |scene| SCENES[scene].get(locale),
                    );
                let rect = Rect::new(row.x + pitch * level as f32, row.y, pitch - 4., row.height);
                if let Ok(level) = u8::try_from(level) {
                    fitted_btn(
                        frame,
                        rect,
                        R::Breadcrumb(level),
                        &format!("{title} ›"),
                        true,
                        false,
                    );
                }
            }
        }
        let title_x = row.x
            + if draft.parents.is_empty() {
                trail_width
            } else {
                trail_width.min(draft.parents.len() as f32 * 160.)
            };
        self.radial_input(
            frame,
            Rect::new(
                title_x,
                row.y,
                row.right() - title_x - delete_width,
                row.height,
            ),
            RadialField::Title,
        );
        if !is_scene {
            fitted_btn(
                frame,
                Rect::new(
                    row.right() - delete_width + 8.,
                    row.y,
                    delete_width - 8.,
                    row.height,
                ),
                R::RemovePage,
                Text::DeletePage.get(locale),
                draft.can_remove_page(),
                false,
            );
        }
    }

    fn draw_radial_preview(&self, frame: &mut Frame, area: Rect, draft: &RadialDraft) {
        let locale = frame.font_locale;
        let fixed = draft.page().layout == MenuLayout::Fixed;
        let fits_fixed = draft.page().entries.len() <= 8;
        frame.segmented_control(
            Rect::new(area.x, area.y, area.width - 126., 36.),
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
            19.,
        );
        fitted_btn(
            frame,
            Rect::new(area.right() - 118., area.y, 118., 36.),
            R::PreviewActual(!draft.preview_actual),
            Text::TryMenu.get(locale),
            true,
            draft.preview_actual,
        );

        let mut canvas_top = area.y + 42.;
        if draft.preview_actual {
            frame.segmented_control(
                Rect::new(area.x, canvas_top, area.width, 33.),
                &std::array::from_fn::<_, 3, _>(|index| {
                    let text = [Text::NoSelection, Text::WithSelection, Text::Busy][index];
                    SegmentedItem::new(
                        Action::Radial(R::PreviewState(index as u8)),
                        text.get(locale),
                        draft.preview_state == index,
                    )
                }),
                18.,
            );
            canvas_top += 39.;
        } else if !fits_fixed {
            frame.fitted_text(
                Rect::new(area.x, canvas_top, area.width, 24.),
                Text::UseAutoLayoutForMoreThan8.get(locale),
                17.,
                frame.colors.secondary,
                Font::Regular,
            );
            canvas_top += 25.;
        }

        let controls_y = area.bottom() - 36.;
        let canvas = Rect::new(
            area.x,
            canvas_top,
            area.width,
            controls_y - 30. - canvas_top,
        );
        let items = self.radial_preview(draft);
        let wheel = if draft.preview_actual {
            Wheel::for_preview(&items, canvas)
        } else {
            Wheel::for_editor(&items, canvas, fixed)
        };
        let hovered = frame.pointer().and_then(|point| wheel.item_at(point));
        let empty_slot = frame
            .pointer()
            .and_then(|point| wheel.add_direction_at(point));
        let selected = (!draft.preview_actual && draft.item().is_some()).then_some(draft.selected);
        wheel.draw(frame, &items, selected, hovered, 255, |index| {
            Action::Radial(if draft.preview_actual {
                R::Preview(index as u8)
            } else {
                R::Item(index as u8)
            })
        });
        wheel.draw_add_targets(frame, empty_slot);

        let item = hovered.and_then(|index| items.get(index));
        let entry = (!draft.preview_actual)
            .then(|| hovered.and_then(|index| draft.page().entries.get(index)))
            .flatten();
        let descriptor = entry.and_then(|entry| self.radial_descriptor(entry));
        let description = descriptor.as_ref().map_or("", |command| {
            command.display_label(&command.description, locale)
        });
        let can_append = !draft.preview_actual && !fixed && draft.can_add();
        if can_append {
            wheel.hub_action(frame, Action::Radial(R::AddCommand));
        } else if draft.preview_actual && !draft.preview_path.is_empty() {
            wheel.hub_action(frame, Action::Radial(R::PreviewBack));
        }
        let (title, detail, caption) = if empty_slot.is_some() {
            ("+", Text::AddToDirection.get(locale), "")
        } else if let Some(item) = item {
            let detail = if entry.and_then(child).is_some() {
                Text::SelectOrOpenChild.get(locale)
            } else {
                description
            };
            let caption = if draft.preview_actual {
                match &item.availability {
                    Availability::Disabled(reason) => i18n::builtin(reason, locale),
                    _ => "",
                }
            } else {
                ""
            };
            (item.item.label.as_str(), detail, caption)
        } else if can_append {
            (
                "+",
                Text::AddWheelAction.get(locale).trim_start_matches("+ "),
                "",
            )
        } else if draft.preview_actual && items.is_empty() {
            (Text::NoVisibleItems.get(locale), "", "")
        } else {
            ("", "", "")
        };
        wheel.hub_text(frame, title, detail, 255);
        if !caption.is_empty() {
            frame.fitted_text(
                Rect::new(area.x, canvas.bottom(), area.width, 27.),
                caption,
                18.,
                frame.colors.secondary,
                Font::Regular,
            );
        }
        let controls = Rect::new(area.x, controls_y, area.width, 36.);
        if draft.preview_actual {
            fitted_btn(
                frame,
                controls,
                R::PreviewBack,
                Text::BackOneLevel.get(locale),
                !draft.preview_path.is_empty(),
                false,
            );
        } else if can_append {
            fitted_btn(
                frame,
                controls,
                R::AddCommand,
                Text::AddWheelAction.get(locale),
                true,
                false,
            );
        }
    }

    fn draw_radial_inspector(&self, frame: &mut Frame, area: Rect, draft: &RadialDraft) {
        let locale = frame.font_locale;
        let Some(item) = draft.item() else {
            frame.fitted_text(
                Rect::new(area.x, area.y + 24., area.width, 36.),
                Text::NoItemsYetAddOneBelow.get(locale),
                19.,
                frame.colors.secondary,
                Font::Regular,
            );
            return;
        };
        let mut column = FluentColumn::new(area, 6.);
        let page = draft.page();
        let fixed = page.layout == MenuLayout::Fixed;
        let position = item.direction.filter(|_| fixed).map_or_else(
            || i18n::radial_item_index(locale, draft.selected + 1),
            |slot| i18n::builtin(DIRECTIONS[usize::from(slot)], locale).into(),
        );
        let row = column.next(34.);
        let mut right = row.right();
        for (action, label, width, enabled, visible) in [
            (R::Remove, Text::Delete, 70., draft.can_remove_item(), true),
            (
                R::Move(1),
                Text::MoveDown,
                78.,
                draft.selected + 1 < page.entries.len(),
                !fixed,
            ),
            (R::Move(-1), Text::MoveUp, 78., draft.selected > 0, !fixed),
            (
                R::AddCommand,
                Text::AddWheelAction,
                110.,
                true,
                !fixed && draft.can_add(),
            ),
        ] {
            if visible {
                fitted_btn(
                    frame,
                    Rect::new(right - width, row.y, width, row.height),
                    action,
                    label.get(locale),
                    enabled,
                    false,
                );
                right -= width + 5.;
            }
        }
        frame.fitted_text(
            Rect::new(row.x, row.y, right - row.x, row.height),
            &position,
            20.,
            frame.colors.text,
            Font::Semibold,
        );
        if page.entries.len() > 8 {
            let nav = column.next(30.);
            fitted_btn(
                frame,
                cell(nav, 0, 2),
                R::SelectAdjacent(-1),
                Text::PreviousSector.get(locale),
                draft.selected > 0,
                false,
            );
            fitted_btn(
                frame,
                cell(nav, 1, 2),
                R::SelectAdjacent(1),
                Text::NextSector.get(locale),
                draft.selected + 1 < page.entries.len(),
                false,
            );
        }

        let row = column.next(36.);
        frame.fitted_text(
            Rect::new(row.x, row.y, 104., row.height),
            Text::DisplayName.get(locale),
            18.,
            frame.colors.secondary,
            Font::Regular,
        );
        self.radial_input(
            frame,
            Rect::new(row.x + 112., row.y, row.width - 112., row.height),
            RadialField::Label,
        );

        let descriptor = self.radial_descriptor(item);
        let binding = column.next(54.);
        frame.card(binding, frame.colors.surface, frame.colors.stroke);
        let binding = binding.inset(5.);
        if child(item).is_some() {
            primary_button(
                frame,
                binding,
                R::OpenChild,
                Text::OpenChildMenu.get(locale),
                true,
            );
        } else if matches!(item.node, MenuNode::ExtensionSlot { .. }) {
            frame.fitted_text(
                binding,
                Text::ExtensionSlotDetail.get(locale),
                18.,
                frame.colors.secondary,
                Font::Regular,
            );
        } else {
            let title = descriptor.as_ref().map_or(
                if item.script.is_some() {
                    Text::ScriptUnavailable.get(locale)
                } else {
                    Text::NoCommandAssigned.get(locale)
                },
                |command| command.display_label(&command.label, locale),
            );
            let detail = descriptor.as_ref().map_or("", |command| {
                command.display_label(&command.description, locale)
            });
            let text_width = binding.width - 148.;
            frame.fitted_text(
                Rect::new(binding.x, binding.y, text_width, 22.),
                title,
                19.,
                frame.colors.text,
                Font::Semibold,
            );
            frame.fitted_text(
                Rect::new(binding.x, binding.y + 22., text_width, 22.),
                detail,
                16.,
                frame.colors.secondary,
                Font::Regular,
            );
            primary_button(
                frame,
                Rect::new(binding.right() - 138., binding.y, 138., binding.height),
                R::ChangeCommand,
                Text::ChangeWheelAction.get(locale),
                draft.can_remove_item(),
            );
        }

        if let Some(command) = &descriptor {
            let offset = draft.param_page * PARAM_ROWS;
            for (index, spec) in command
                .params
                .iter()
                .enumerate()
                .skip(offset)
                .take(PARAM_ROWS)
            {
                let row = column.next(34.);
                frame.fitted_text(
                    Rect::new(row.x, row.y, 96., row.height),
                    command.display_label(&spec.label, locale),
                    17.,
                    frame.colors.secondary,
                    Font::Regular,
                );
                let options = Rect::new(row.x + 101., row.y, row.width - 101., row.height);
                let field = RadialField::Param(index as u8);
                let choices = enum_parameters(command, spec);
                if choices.is_empty() {
                    self.radial_input(frame, options, field);
                } else {
                    let selected = self.radial_field(field);
                    let segments: Vec<_> = choices
                        .iter()
                        .enumerate()
                        .map(|(choice, &value)| {
                            SegmentedItem::new(
                                Action::Radial(R::ParamChoice(index as u8, choice as u8)),
                                parameter_label(command.key(), value, locale),
                                selected == value,
                            )
                        })
                        .collect();
                    frame.segmented_control(options, &segments, 17.);
                }
            }
            if command.params.len() > PARAM_ROWS {
                let nav = column.next(29.);
                fitted_btn(
                    frame,
                    cell(nav, 0, 2),
                    R::ParamPage(-1),
                    Text::PreviousParameters.get(locale),
                    draft.param_page > 0,
                    false,
                );
                fitted_btn(
                    frame,
                    cell(nav, 1, 2),
                    R::ParamPage(1),
                    Text::NextParameters.get(locale),
                    offset + PARAM_ROWS < command.params.len(),
                    false,
                );
            }
        }

        if page.entries.len() <= 8 {
            draw_compass(frame, column.next(94.), draft);
        }
        let arrow = if draft.advanced_open { "▾" } else { "▸" };
        fitted_btn(
            frame,
            column.next(31.),
            R::ToggleAdvanced,
            &format!("{arrow} {}", Text::AdvancedOptions.get(locale)),
            true,
            draft.advanced_open,
        );
        if draft.advanced_open {
            self.draw_advanced_options(frame, &mut column, draft);
        }
    }

    fn draw_advanced_options(
        &self,
        frame: &mut Frame,
        column: &mut FluentColumn,
        draft: &RadialDraft,
    ) {
        let locale = frame.font_locale;
        if let Some(MenuNode::Item {
            command,
            submenu,
            when,
            ..
        }) = draft.item().map(|item| &item.node)
        {
            let mut visibility = Text::Visibility.get(locale).to_owned();
            if !matches!(when, MenuCondition::CommandAvailable(_))
                && !CONDITIONS.iter().any(|(_, condition)| condition == when)
            {
                visibility.push_str(" · ");
                visibility.push_str(Text::CustomRule.get(locale));
            }
            frame.text(
                column.next(18.),
                visibility,
                17.,
                frame.colors.secondary,
                Align::Left,
            );
            let mut conditions = vec![
                SegmentedItem::new(
                    Action::Radial(R::Condition(0)),
                    Text::WhenAvailable.get(locale),
                    matches!(when, MenuCondition::CommandAvailable(_)),
                )
                .enabled(command.is_some() && draft.can_remove_item()),
            ];
            conditions.extend(
                CONDITIONS
                    .iter()
                    .enumerate()
                    .map(|(index, (label, condition))| {
                        SegmentedItem::new(
                            Action::Radial(R::Condition(index as u8 + 1)),
                            label.get(locale),
                            condition == when,
                        )
                        .enabled(draft.can_remove_item())
                    }),
            );
            for choices in conditions.chunks(3) {
                frame.segmented_control(column.next(28.), choices, 16.);
            }
            if submenu.is_some() {
                let row = column.next(30.);
                fitted_btn(
                    frame,
                    cell(row, 0, 2),
                    R::EnterCommand,
                    Text::SetEntryAction.get(locale),
                    true,
                    false,
                );
                fitted_btn(
                    frame,
                    cell(row, 1, 2),
                    R::ClearEnter,
                    Text::ClearEntryAction.get(locale),
                    command.is_some(),
                    false,
                );
            }
        }
        let row = column.next(32.);
        for (index, (action, title, enabled)) in [
            (R::MoveToPage, Text::MoveToPage, draft.can_remove_item()),
            (R::NewPage, Text::NewSubmenu, draft.can_add()),
            (R::Link, Text::LinkSubmenu, draft.can_add()),
            (R::AddSlot, Text::AddSlot, draft.can_add()),
        ]
        .into_iter()
        .enumerate()
        {
            fitted_btn(
                frame,
                cell(row, index, 4),
                action,
                title.get(locale),
                enabled,
                false,
            );
        }
    }

    fn draw_radial_picker(
        &self,
        frame: &mut Frame,
        body: Rect,
        draft: &RadialDraft,
        picker: Picker,
    ) {
        let locale = frame.font_locale;
        self.radial_input(
            frame,
            Rect::new(body.x, body.y, body.width - 148., 42.),
            RadialField::Search,
        );
        fitted_btn(
            frame,
            Rect::new(body.right() - 136., body.y, 136., 42.),
            R::ClosePicker,
            Text::Back.get(locale),
            true,
            false,
        );

        let mut top = body.y + 53.;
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
            frame.segmented_control(Rect::new(body.x, top, body.width, 36.), &segments, 19.);
            top += 47.;
        }

        let footer_y = body.bottom() - 44.;
        let list = Rect::new(body.x, top, body.width, footer_y - top - 12.);
        frame.surface(list);
        let inner = list.inset(12.);
        let row_pitch = inner.height / PICKER_ROWS as f32;
        let options = self.radial_choices(draft, picker);
        let offset = draft.picker_page * PICKER_ROWS;
        for (index, option) in options.iter().enumerate().skip(offset).take(PICKER_ROWS) {
            let (title, detail) = option.text(draft, locale);
            let row = Rect::new(
                inner.x,
                inner.y + (index - offset) as f32 * row_pitch,
                inner.width,
                row_pitch - 5.,
            );
            frame.tool_button(row, Action::Radial(R::Pick(index as u16)), false, true);
            let label = row.inset(10.);
            let title_width = if detail.is_empty() {
                label.width
            } else {
                label.width * 0.36
            };
            frame.fitted_text(
                Rect::new(label.x, label.y, title_width, label.height),
                title,
                21.,
                frame.colors.text,
                Font::Semibold,
            );
            if !detail.is_empty() {
                frame.fitted_text(
                    Rect::new(
                        label.x + title_width + 10.,
                        label.y,
                        label.width - title_width - 10.,
                        label.height,
                    ),
                    detail,
                    18.,
                    frame.colors.secondary,
                    Font::Regular,
                );
            }
        }
        if options.is_empty() {
            frame.fitted_text(
                inner,
                Text::NoMatches.get(locale),
                21.,
                frame.colors.secondary,
                Font::Regular,
            );
        }

        let total = options.len().div_ceil(PICKER_ROWS).max(1);
        frame.text(
            Rect::new(body.x + 160., footer_y, body.width - 320., 44.),
            i18n::page_of(locale, draft.picker_page + 1, total),
            19.,
            frame.colors.secondary,
            Align::Center,
        );
        fitted_btn(
            frame,
            Rect::new(body.x, footer_y, 160., 44.),
            R::PickerPage(-1),
            Text::Previous.get(locale),
            draft.picker_page > 0,
            false,
        );
        fitted_btn(
            frame,
            Rect::new(body.right() - 160., footer_y, 160., 44.),
            R::PickerPage(1),
            Text::Next.get(locale),
            offset + PICKER_ROWS < options.len(),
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
            frame.text(
                rect.inset(8.),
                Text::SearchCommandsPagesOrSlots.get(locale),
                20.,
                frame.colors.secondary,
                Align::Left,
            );
        }
    }
}

fn fitted_btn(frame: &mut Frame, rect: Rect, action: R, title: &str, enabled: bool, active: bool) {
    frame.fitted_button(rect, Action::Radial(action), title, 19., enabled, active);
}

fn primary_button(frame: &mut Frame, rect: Rect, action: R, title: &str, enabled: bool) {
    frame.fitted_button(rect, Action::Radial(action), title, 20., enabled, true);
}

fn cell(row: Rect, index: usize, columns: usize) -> Rect {
    let pitch = (row.width + 5.) / columns as f32;
    Rect::new(row.x + pitch * index as f32, row.y, pitch - 5., row.height)
}

fn draw_compass(frame: &mut Frame, area: Rect, draft: &RadialDraft) {
    let locale = frame.font_locale;
    let fixed = draft.page().layout == MenuLayout::Fixed;
    let current = draft
        .item()
        .and_then(|item| item.direction)
        .filter(|_| fixed);
    let mut swap_hovered = false;
    for (index, direction) in [
        Some(7),
        Some(0),
        Some(1),
        Some(6),
        None,
        Some(2),
        Some(5),
        Some(4),
        Some(3),
    ]
    .into_iter()
    .enumerate()
    {
        let row = Rect::new(area.x, area.y + (index / 3) as f32 * 32., area.width, 30.);
        let rect = cell(row, index % 3, 3);
        if let Some(slot) = direction {
            let label = i18n::builtin(DIRECTIONS[usize::from(slot)], locale);
            let occupied = fixed && current != Some(slot) && !draft.direction_is_free(slot);
            let title = if occupied {
                format!("{label}  •")
            } else {
                label.into()
            };
            swap_hovered |= occupied && frame.pointer().is_some_and(|point| rect.contains(point));
            fitted_btn(
                frame,
                rect,
                R::Direction(slot),
                &title,
                !draft.preview_actual,
                current == Some(slot),
            );
        }
    }
    let label = if swap_hovered {
        Text::SwapWithDirection
    } else {
        Text::ChangeDirection
    };
    frame.fitted_text(
        cell(Rect::new(area.x, area.y + 32., area.width, 30.), 1, 3),
        label.get(locale),
        16.,
        frame.colors.secondary,
        Font::Regular,
    );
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
#[test]
fn compass_places_and_swaps_items_in_the_shown_directions() {
    use super::change_direction;
    use arco_editor::RadialMenuModel;

    let mut draft = RadialDraft::new(RadialMenuModel::arcade_plus_default().profile().clone());
    draft.open_page(RadialMenuModel::PAGE_OPERATION.into());
    let mut frame = Frame::new(None, None);
    draw_compass(&mut frame, Rect::new(0., 0., 305., 94.), &draft);
    for (point, slot) in [
        ([50., 15.], 7),
        ([150., 15.], 0),
        ([250., 15.], 1),
        ([50., 47.], 6),
        ([250., 47.], 2),
        ([50., 79.], 5),
        ([150., 79.], 4),
        ([250., 79.], 3),
    ] {
        assert_eq!(
            frame.hit(point).and_then(|hit| hit.action),
            Some(Action::Radial(R::Direction(slot)))
        );
    }
    change_direction(&mut draft, 4).unwrap();
    assert_eq!(draft.page().layout, MenuLayout::Fixed);
    assert_eq!(draft.item().unwrap().direction, Some(4));
    change_direction(&mut draft, 1).unwrap();
    assert_eq!(draft.item().unwrap().direction, Some(1));
    assert_eq!(draft.page().entries[1].direction, Some(4));
}
