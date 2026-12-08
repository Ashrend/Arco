use arco_editor::{Availability, MenuCondition, MenuLayout, MenuNode};
use arco_presentation::ui::i18n::{self, Text};
use arco_presentation::ui::{
    Action, Align, Font, Frame, RadialAction as R, RadialField, Rect, SegmentedItem, TextField,
};

use super::{
    CONDITIONS, DIRECTIONS, ITEM_ROWS, PARAM_ROWS, PICKER_ROWS, Picker, RadialDraft,
    ViewportWindow, child, entry_label, parameter_choices,
};
use crate::platform::ui::panels::wheel::Wheel;

const ENTRY_LABELS: [Text; 3] = [Text::Normal, Text::CreationTools, Text::Busy];

impl ViewportWindow {
    pub(in crate::platform::ui) fn radial_settings(&self, frame: &mut Frame, body: Rect) {
        let locale = frame.font_locale;
        let Some(draft) = &self.ui.radial else { return };
        if let Some(picker) = draft.picker {
            self.draw_radial_picker(frame, body, draft, picker);
            return;
        }

        // Top bar: entry-mode segmented control + all-pages button.
        let top_h = 44.;
        let entry_w = (body.width * 0.42).clamp(320., 440.);
        frame.segmented_control(
            Rect::new(body.x, body.y, entry_w, top_h),
            &[0, 1, 2].map(|index| {
                SegmentedItem::new(
                    Action::Radial(R::Entry(index as u8)),
                    ENTRY_LABELS[index].get(locale),
                    draft.profile.entries[index] == draft.page,
                )
            }),
            20.,
        );
        let pages_w = 138.;
        if !draft.parents.is_empty() {
            let trail_x = body.x + entry_w + 16.;
            let trail_w = (body.right() - pages_w - 16. - trail_x).max(0.);
            if trail_w > 40. {
                frame.fitted_text(
                    Rect::new(trail_x, body.y, trail_w, top_h),
                    i18n::submenu(
                        locale,
                        super::page_title(&draft.page, &draft.page().title, locale),
                    ),
                    19.,
                    frame.colors.secondary,
                    Font::Regular,
                );
            }
        }
        fitted_btn(
            frame,
            Rect::new(body.right() - pages_w, body.y, pages_w, top_h),
            R::OpenPages,
            Text::AllPages.get(locale),
            true,
            false,
        );

        // Two-column Fluent 2 workbench cards.
        let footer_h = 44.;
        let work_top = body.y + top_h + 14.;
        let work_h = (body.bottom() - footer_h - 14. - work_top).max(320.);
        let col_gap = 16.;
        let left_w = ((body.width - col_gap) * 0.53).floor();
        let right_w = (body.width - col_gap - left_w).max(200.);
        let left_card = Rect::new(body.x, work_top, left_w, work_h);
        let right_card = Rect::new(left_card.right() + col_gap, work_top, right_w, work_h);

        frame.surface(left_card);
        frame.surface(right_card);
        self.draw_radial_preview(frame, left_card.inset(14.), draft);
        self.draw_radial_editor(frame, right_card.inset(16.), draft);

        // Footer bar: secondary profile actions on the left, primary Apply on the right.
        let footer_y = body.bottom() - footer_h;
        let secondary_w = 132.;
        let secondary_gap = 10.;
        for (index, (action, title)) in [
            (R::Import, Text::ImportJson.get(locale)),
            (R::Export, Text::ExportJson.get(locale)),
            (R::Reset, Text::ResetToDefault.get(locale)),
        ]
        .into_iter()
        .enumerate()
        {
            fitted_btn(
                frame,
                Rect::new(
                    body.x + index as f32 * (secondary_w + secondary_gap),
                    footer_y,
                    secondary_w,
                    footer_h,
                ),
                action,
                title,
                true,
                false,
            );
        }
        let dirty = draft.profile != *self.radial_menu.profile();
        let apply_w = 168.;
        fitted_btn(
            frame,
            Rect::new(body.right() - apply_w, footer_y, apply_w, footer_h),
            R::Apply,
            Text::ApplyChanges.get(locale),
            dirty,
            dirty,
        );
    }

    fn draw_radial_preview(&self, frame: &mut Frame, area: Rect, draft: &RadialDraft) {
        let locale = frame.font_locale;
        // Two spacious rows for preview mode & editor context so labels never truncate even at 800x450.
        frame.segmented_control(
            Rect::new(area.x, area.y, area.width, 34.),
            &[
                SegmentedItem::new(
                    Action::Radial(R::PreviewActual(false)),
                    Text::EditLayout.get(locale),
                    !draft.preview_actual,
                ),
                SegmentedItem::new(
                    Action::Radial(R::PreviewActual(true)),
                    Text::LivePreview.get(locale),
                    draft.preview_actual,
                ),
            ],
            19.,
        );
        frame.segmented_control(
            Rect::new(area.x, area.y + 39., area.width, 32.),
            &[
                SegmentedItem::new(
                    Action::Radial(R::PreviewState(0)),
                    Text::NoSelection.get(locale),
                    draft.preview_state == 0,
                ),
                SegmentedItem::new(
                    Action::Radial(R::PreviewState(1)),
                    Text::WithSelection.get(locale),
                    draft.preview_state == 1,
                ),
                SegmentedItem::new(
                    Action::Radial(R::PreviewState(2)),
                    Text::Busy.get(locale),
                    draft.preview_state == 2,
                ),
            ],
            18.,
        );

        let bottom_reserve = if draft.preview_actual { 52. } else { 88. };
        let caption_h = 24.;
        let canvas_top = area.y + 75.;
        let canvas_h = (area.bottom() - bottom_reserve - caption_h - 4. - canvas_top).max(160.);
        let canvas = Rect::new(area.x, canvas_top, area.width, canvas_h);

        let items = self.radial_preview(draft);
        let wheel = Wheel::for_preview(&items, canvas);
        let hovered = self
            .pointer
            .zip(self.ui_layout(std::time::Instant::now()))
            .and_then(|(pointer, layout)| wheel.item_at(layout.logical_point(pointer)));
        let selected = (!draft.preview_actual).then(|| draft.item()).flatten();
        let selection =
            selected.and_then(|entry| items.iter().position(|item| entry.id == item.item.id));
        wheel.draw(frame, &items, selection, hovered, 255, |index| {
            Action::Radial(R::Preview(index as u8))
        });
        let active = hovered.or(selection).map(|index| &items[index]);
        let title = active.map_or(
            if items.is_empty() {
                Text::NoVisibleItems.get(locale)
            } else {
                Text::RadialPreview.get(locale)
            },
            |item| item.item.label.as_str(),
        );
        wheel.hub_text(
            frame,
            title,
            if draft.preview_actual {
                Text::LivePreview.get(locale)
            } else {
                Text::ClickASectorToSelectIt.get(locale)
            },
            255,
        );

        let caption = active
            .map(|item| match &item.availability {
                Availability::Disabled(reason) => i18n::builtin(reason, locale),
                _ => item.item.label.as_str(),
            })
            .or((!draft.preview_actual).then_some(Text::UnavailableSectorsHint.get(locale)));
        if let Some(caption) = caption {
            frame.fitted_text(
                Rect::new(area.x, canvas.bottom() + 2., area.width, caption_h),
                caption,
                18.,
                frame.colors.secondary,
                Font::Regular,
            );
        }

        let controls_top = area.bottom() - bottom_reserve;
        frame.fill(
            Rect::new(area.x, controls_top, area.width, 1.),
            frame.colors.stroke,
        );
        if draft.preview_actual {
            if !draft.preview_path.is_empty() {
                wheel.hub_action(frame, Action::Radial(R::PreviewBack));
            }
            fitted_btn(
                frame,
                Rect::new(area.x, controls_top + 14., area.width, 40.),
                R::PreviewBack,
                Text::BackOneLevel.get(locale),
                !draft.preview_path.is_empty(),
                false,
            );
        } else {
            self.draw_directions(
                frame,
                Rect::new(area.x, controls_top + 10., area.width, bottom_reserve - 10.),
                draft,
            );
        }
    }

    fn draw_directions(&self, frame: &mut Frame, area: Rect, draft: &RadialDraft) {
        let locale = frame.font_locale;
        let fits = draft.page().entries.len() <= 8;
        let fixed = draft.page().layout == MenuLayout::Fixed;
        let enabled = fits && draft.item().is_some();
        let current = draft
            .item()
            .and_then(|item| item.direction)
            .filter(|_| fixed);

        // Row 1: layout mode toggle + concise contextual hint.
        let toggle_w = 184.;
        fitted_btn(
            frame,
            Rect::new(area.x, area.y, toggle_w, 34.),
            R::Layout,
            if fixed {
                Text::FixedDirections.get(locale)
            } else {
                Text::AutoLayout.get(locale)
            },
            fixed || fits,
            fixed,
        );
        let hint = if !fits {
            Text::UseAutoLayoutForMoreThan8.get(locale)
        } else if enabled {
            Text::ClickADirectionToAssignOrSwap.get(locale)
        } else {
            Text::AddAnItemToAssignADirection.get(locale)
        };
        let hint_x = area.x + toggle_w + 10.;
        frame.fitted_text(
            Rect::new(hint_x, area.y, (area.right() - hint_x).max(0.), 34.),
            hint,
            17.,
            frame.colors.secondary,
            Font::Regular,
        );

        // Row 2: single compact row of 8 directional buttons leaving maximum space for the wheel.
        let row_y = area.y + 40.;
        let gap_x = 5.;
        let cell_w = (area.width - gap_x * 7.) / 8.;
        let cell_h = (area.height - 40.).clamp(30., 36.);
        let order: [u8; 8] = [7, 0, 1, 2, 3, 4, 5, 6];
        for (index, slot) in order.into_iter().enumerate() {
            let rect = Rect::new(
                area.x + index as f32 * (cell_w + gap_x),
                row_y,
                cell_w,
                cell_h,
            );
            let label = i18n::builtin(DIRECTIONS[usize::from(slot)], locale);
            let occupied = fixed
                && draft
                    .page()
                    .entries
                    .iter()
                    .any(|entry| entry.direction == Some(slot));
            let text = if occupied && current != Some(slot) {
                format!("{label}•")
            } else {
                label.to_owned()
            };
            fitted_btn(
                frame,
                rect,
                R::Direction(slot),
                &text,
                enabled,
                current == Some(slot),
            );
        }
    }

    fn draw_radial_editor(&self, frame: &mut Frame, area: Rect, draft: &RadialDraft) {
        let locale = frame.font_locale;
        // Section 1: Current page header & 2-column item grid.
        let label_w = 64.;
        let nav_btn_w = 96.;
        let gap = 8.;
        let title_w = (area.width - label_w - nav_btn_w * 2. - gap * 3.).max(100.);
        frame.fitted_text(
            Rect::new(area.x, area.y, label_w, 38.),
            Text::ThisPage.get(locale),
            19.,
            frame.colors.secondary,
            Font::Regular,
        );
        self.radial_input(
            frame,
            Rect::new(area.x + label_w + gap, area.y, title_w, 38.),
            RadialField::Title,
        );
        let back_x = area.x + label_w + gap + title_w + gap;
        fitted_btn(
            frame,
            Rect::new(back_x, area.y, nav_btn_w, 38.),
            R::Back,
            Text::Parent.get(locale),
            !draft.parents.is_empty(),
            false,
        );
        fitted_btn(
            frame,
            Rect::new(back_x + nav_btn_w + gap, area.y, nav_btn_w, 38.),
            R::RemovePage,
            Text::DeletePage.get(locale),
            draft.can_remove_page(),
            false,
        );

        let page = draft.page();
        let start = draft.item_page * ITEM_ROWS;
        let list_y = area.y + 48.;
        let item_gap_x = 8.;
        let item_gap_y = 6.;
        let item_w = (area.width - item_gap_x) * 0.5;
        let item_h = 36.;
        let rows_shown = ITEM_ROWS.div_ceil(2);
        for (offset, entry) in page
            .entries
            .iter()
            .enumerate()
            .skip(start)
            .take(ITEM_ROWS)
            .enumerate()
        {
            let (slot, (index, entry)) = (offset, entry);
            let col = (slot % 2) as f32;
            let row = (slot / 2) as f32;
            let rect = Rect::new(
                area.x + col * (item_w + item_gap_x),
                list_y + row * (item_h + item_gap_y),
                item_w,
                item_h,
            );
            let display = super::menu_label(&entry.id, entry_label(entry), locale);
            let label = if child(entry).is_some() {
                format!("{display} ›")
            } else {
                display.to_owned()
            };
            frame.fitted_button(
                rect,
                Action::Radial(R::Item(index as u8)),
                &label,
                19.,
                true,
                draft.selected == index,
            );
        }
        if page.entries.is_empty() {
            frame.text(
                Rect::new(area.x, list_y + 20., area.width, 40.),
                Text::NoItemsYetAddOneBelow.get(locale),
                19.,
                frame.colors.secondary,
                Align::Center,
            );
        }

        let mut cursor_y = list_y + rows_shown as f32 * (item_h + item_gap_y) + 2.;
        if page.entries.len() > ITEM_ROWS {
            let page_btn_w = 104.;
            fitted_btn(
                frame,
                Rect::new(area.x, cursor_y, page_btn_w, 32.),
                R::ItemPage(-1),
                Text::Previous.get(locale),
                draft.item_page > 0,
                false,
            );
            let total_pages = page.entries.len().div_ceil(ITEM_ROWS);
            frame.text(
                Rect::new(
                    area.x + page_btn_w,
                    cursor_y,
                    area.width - page_btn_w * 2.,
                    32.,
                ),
                i18n::page_of(locale, draft.item_page + 1, total_pages),
                17.,
                frame.colors.secondary,
                Align::Center,
            );
            fitted_btn(
                frame,
                Rect::new(area.right() - page_btn_w, cursor_y, page_btn_w, 32.),
                R::ItemPage(1),
                Text::Next.get(locale),
                start + ITEM_ROWS < page.entries.len(),
                false,
            );
            cursor_y += 40.;
        }

        let ready = draft.can_add();
        let add_gap = 8.;
        let add_w = (area.width - add_gap * 3.) / 4.;
        for (index, (action, title)) in [
            (R::AddCommand, Text::AddCommand.get(locale)),
            (R::NewPage, Text::NewSubmenu.get(locale)),
            (R::Link, Text::LinkSubmenu.get(locale)),
            (R::AddSlot, Text::AddSlot.get(locale)),
        ]
        .into_iter()
        .enumerate()
        {
            fitted_btn(
                frame,
                Rect::new(
                    area.x + index as f32 * (add_w + add_gap),
                    cursor_y,
                    add_w,
                    36.,
                ),
                action,
                title,
                ready,
                false,
            );
        }

        // Divider between item list and selected item inspector.
        let divider_y = cursor_y + 46.;
        frame.fill(
            Rect::new(area.x, divider_y, area.width, 1.),
            frame.colors.stroke,
        );
        let detail = Rect::new(
            area.x,
            divider_y + 12.,
            area.width,
            (area.bottom() - divider_y - 12.).max(0.),
        );
        self.draw_radial_item(frame, detail, draft);
    }

    fn draw_radial_item(&self, frame: &mut Frame, area: Rect, draft: &RadialDraft) {
        let locale = frame.font_locale;
        let Some(item) = draft.item() else {
            frame.text(
                Rect::new(area.x, area.y + 36., area.width, 40.),
                Text::SelectASectorOrListItemTo.get(locale),
                19.,
                frame.colors.secondary,
                Align::Center,
            );
            return;
        };

        // Row 1: Item label + Move Up / Move Down.
        let label_w = 64.;
        let move_w = 78.;
        let gap = 8.;
        let input_w = (area.width - label_w - move_w * 2. - gap * 3.).max(100.);
        frame.fitted_text(
            Rect::new(area.x, area.y, label_w, 38.),
            Text::Name.get(locale),
            19.,
            frame.colors.secondary,
            Font::Regular,
        );
        self.radial_input(
            frame,
            Rect::new(area.x + label_w + gap, area.y, input_w, 38.),
            RadialField::Label,
        );
        let move_x = area.x + label_w + gap + input_w + gap;
        fitted_btn(
            frame,
            Rect::new(move_x, area.y, move_w, 38.),
            R::Move(-1),
            Text::MoveUp.get(locale),
            draft.selected > 0,
            false,
        );
        fitted_btn(
            frame,
            Rect::new(move_x + move_w + gap, area.y, move_w, 38.),
            R::Move(1),
            Text::MoveDown.get(locale),
            draft.selected + 1 < draft.page().entries.len(),
            false,
        );

        let row2_y = area.y + 46.;
        let half_w = (area.width - gap) * 0.5;
        let MenuNode::Item {
            command,
            submenu,
            when,
            ..
        } = &item.node
        else {
            fitted_btn(
                frame,
                Rect::new(area.x, row2_y, half_w, 38.),
                R::MoveToPage,
                Text::MoveToPage.get(locale),
                draft.can_remove_item(),
                false,
            );
            fitted_btn(
                frame,
                Rect::new(area.x + half_w + gap, row2_y, half_w, 38.),
                R::Remove,
                Text::RemoveItem.get(locale),
                draft.can_remove_item(),
                false,
            );
            return;
        };

        // Row 2: Visibility condition + Move to page + Delete.
        let condition = CONDITIONS.iter().find(|(_, option)| option == when).map_or(
            if matches!(when, MenuCondition::CommandAvailable(_)) {
                Text::Available.get(locale)
            } else {
                Text::CustomRule.get(locale)
            },
            |(label, _)| i18n::builtin(label, locale),
        );
        let condition_text = i18n::show(locale, condition);
        let move_page_w = 118.;
        let delete_w = 96.;
        let cond_w = (area.width - move_page_w - delete_w - gap * 2.).max(140.);
        fitted_btn(
            frame,
            Rect::new(area.x, row2_y, cond_w, 38.),
            R::Condition,
            &condition_text,
            draft.can_remove_item(),
            false,
        );
        fitted_btn(
            frame,
            Rect::new(area.x + cond_w + gap, row2_y, move_page_w, 38.),
            R::MoveToPage,
            Text::MoveToPage.get(locale),
            draft.can_remove_item(),
            false,
        );
        fitted_btn(
            frame,
            Rect::new(area.right() - delete_w, row2_y, delete_w, 38.),
            R::Remove,
            Text::Delete.get(locale),
            draft.can_remove_item(),
            false,
        );

        // Row 3: Submenu controls or bound command summary + Change Command.
        let row3_y = row2_y + 46.;
        let descriptor = self.radial_descriptor(item);
        if submenu.is_some() {
            fitted_btn(
                frame,
                Rect::new(area.x, row3_y, half_w, 38.),
                R::OpenChild,
                Text::EditSubmenu.get(locale),
                true,
                false,
            );
            let (action, title) = if command.is_some() {
                (R::ClearEnter, Text::ClearEntryAction.get(locale))
            } else {
                (R::EnterCommand, Text::SetEntryAction.get(locale))
            };
            fitted_btn(
                frame,
                Rect::new(area.x + half_w + gap, row3_y, half_w, 38.),
                action,
                title,
                true,
                false,
            );
        } else {
            let change_w = 136.;
            let summary_w = (area.width - change_w - gap).max(120.);
            let summary = descriptor
                .as_ref()
                .map(|cmd| i18n::action(locale, cmd.display_label(&cmd.label, locale)))
                .unwrap_or_else(|| {
                    if item.script.is_some() {
                        Text::ScriptUnavailable.get(locale).into()
                    } else {
                        Text::NoCommandAssigned.get(locale).into()
                    }
                });
            frame.fitted_text(
                Rect::new(area.x, row3_y, summary_w, 38.),
                summary,
                18.,
                frame.colors.secondary,
                Font::Regular,
            );
            fitted_btn(
                frame,
                Rect::new(area.right() - change_w, row3_y, change_w, 38.),
                R::ChangeCommand,
                Text::ChangeCommand.get(locale),
                draft.can_remove_item(),
                false,
            );
        }

        // Row 4+: Command parameters (if any).
        let Some(descriptor) = descriptor else {
            return;
        };
        if descriptor.params.is_empty() {
            return;
        }
        let command = &descriptor.detail;
        let offset = draft.param_page * PARAM_ROWS;
        let params_y = row3_y + 48.;
        for (index, spec) in descriptor
            .params
            .iter()
            .enumerate()
            .skip(offset)
            .take(PARAM_ROWS)
        {
            let row = params_y + (index - offset) as f32 * 60.;
            let choices = parameter_choices(command, &spec.name);
            let label = if choices.is_empty() {
                descriptor.display_label(&spec.label, locale).to_owned()
            } else {
                format!(
                    "{} · {}",
                    descriptor.display_label(&spec.label, locale),
                    choices.join("/")
                )
            };
            frame.fitted_text(
                Rect::new(area.x, row, area.width, 22.),
                label,
                16.,
                frame.colors.secondary,
                Font::Regular,
            );
            self.radial_input(
                frame,
                Rect::new(area.x, row + 24., area.width, 32.),
                RadialField::Param(index as u8),
            );
        }
        if descriptor.params.len() > PARAM_ROWS {
            let nav_y = (area.bottom() - 34.).max(params_y + PARAM_ROWS as f32 * 60.);
            fitted_btn(
                frame,
                Rect::new(area.x, nav_y, half_w, 34.),
                R::ParamPage(-1),
                Text::PreviousParameters.get(locale),
                draft.param_page > 0,
                false,
            );
            fitted_btn(
                frame,
                Rect::new(area.x + half_w + gap, nav_y, half_w, 34.),
                R::ParamPage(1),
                Text::NextParameters.get(locale),
                offset + PARAM_ROWS < descriptor.params.len(),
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
        let back_w = 136.;
        let gap = 12.;
        self.radial_input(
            frame,
            Rect::new(body.x, body.y, (body.width - back_w - gap).max(160.), 44.),
            RadialField::Search,
        );
        fitted_btn(
            frame,
            Rect::new(body.right() - back_w, body.y, back_w, 44.),
            R::ClosePicker,
            Text::Back.get(locale),
            true,
            false,
        );

        let list_card = Rect::new(
            body.x,
            body.y + 56.,
            body.width,
            (body.height - 114.).max(200.),
        );
        frame.surface(list_card);
        let inner = list_card.inset(14.);
        let options = self.radial_choices(draft, picker);
        let offset = draft.picker_page * PICKER_ROWS;
        let row_pitch = (inner.height / PICKER_ROWS as f32).clamp(44., 58.);
        let row_h = (row_pitch - 6.).max(38.);
        for (index, option) in options.iter().enumerate().skip(offset).take(PICKER_ROWS) {
            let (title, detail) = option.text(draft, locale);
            let text = if detail.is_empty() {
                title.to_owned()
            } else {
                format!("{title}  ·  {detail}")
            };
            let index_on_page = index - offset;
            frame.fitted_button(
                Rect::new(
                    inner.x,
                    inner.y + index_on_page as f32 * row_pitch,
                    inner.width,
                    row_h,
                ),
                Action::Radial(R::Pick(index as u16)),
                &text,
                21.,
                true,
                false,
            );
        }
        if options.is_empty() {
            frame.text(
                Rect::new(inner.x, inner.y + 40., inner.width, 44.),
                Text::NoMatches.get(locale),
                21.,
                frame.colors.secondary,
                Align::Center,
            );
        }

        let footer_y = body.bottom() - 44.;
        let page_btn_w = 160.;
        fitted_btn(
            frame,
            Rect::new(body.x, footer_y, page_btn_w, 44.),
            R::PickerPage(-1),
            Text::Previous.get(locale),
            draft.picker_page > 0,
            false,
        );
        let total_pages = options.len().div_ceil(PICKER_ROWS).max(1);
        frame.text(
            Rect::new(
                body.x + page_btn_w,
                footer_y,
                body.width - page_btn_w * 2.,
                44.,
            ),
            i18n::page_of(locale, draft.picker_page + 1, total_pages),
            19.,
            frame.colors.secondary,
            Align::Center,
        );
        fitted_btn(
            frame,
            Rect::new(body.right() - page_btn_w, footer_y, page_btn_w, 44.),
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
