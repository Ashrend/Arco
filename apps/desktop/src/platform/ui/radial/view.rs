use arcade_editor::{Availability, MenuCondition, MenuLayout, MenuNode};
use arcade_presentation::ui::{
    Action, Align, Font, Frame, RadialAction as R, RadialField, Rect, SegmentedItem, TextField,
};

use super::{
    CONDITIONS, DIRECTIONS, ITEM_ROWS, PARAM_ROWS, PICKER_ROWS, Picker, RadialDraft,
    ViewportWindow, child, entry_label, parameter_choices,
};
use crate::platform::ui::panels::wheel::Wheel;

impl ViewportWindow {
    pub(in crate::platform::ui) fn radial_settings(&self, frame: &mut Frame, body: Rect) {
        let Some(draft) = &self.ui.radial else { return };
        let work = Rect::new(body.x, body.y + 94., body.width, body.height - 150.);
        if let Some(picker) = draft.picker {
            self.draw_radial_picker(frame, work, draft, picker);
            return;
        }
        frame.segmented_control(
            Rect::new(work.x, work.y, work.width * 0.66, 42.),
            &["普通", "点立得", "操作中"].map(|label| {
                let index = ["普通", "点立得", "操作中"]
                    .iter()
                    .position(|item| *item == label)
                    .unwrap_or_default();
                SegmentedItem::new(
                    Action::Radial(R::Entry(index as u8)),
                    label,
                    draft.profile.entries[index] == draft.page,
                )
            }),
            21.,
        );
        button(
            frame,
            Rect::new(work.x + work.width * 0.68, work.y, work.width * 0.32, 42.),
            R::OpenPages,
            "所有页面",
            true,
        );
        let left = Rect::new(work.x, work.y + 54., work.width * 0.32, work.height - 54.);
        let center = Rect::new(
            left.right() + 12.,
            left.y,
            work.width * 0.34 - 18.,
            left.height,
        );
        let right = Rect::new(
            center.right() + 12.,
            left.y,
            work.right() - center.right() - 12.,
            left.height,
        );
        self.draw_radial_pages(frame, left, draft);
        self.draw_radial_preview(frame, center, draft);
        self.draw_radial_item(frame, right, draft);
        let footer = Rect::new(body.x, body.bottom() - 46., body.width, 44.);
        let actions = [
            (R::Import, "导入 JSON"),
            (R::Export, "导出 JSON"),
            (R::Reset, "恢复默认"),
            (R::Apply, "应用"),
        ];
        for (index, (action, title)) in actions.into_iter().enumerate() {
            let width = footer.width / 4.;
            button(
                frame,
                Rect::new(
                    footer.x + index as f32 * width,
                    footer.y,
                    width - 7.,
                    footer.height,
                ),
                action,
                title,
                action != R::Apply || draft.profile != *self.radial_menu.profile(),
            );
        }
    }

    fn draw_radial_pages(&self, frame: &mut Frame, area: Rect, draft: &RadialDraft) {
        pair(
            frame,
            area,
            0.,
            (R::Back, "上一层", !draft.parents.is_empty()),
            (R::RemovePage, "删除本层", draft.can_remove_page()),
        );
        self.radial_input(
            frame,
            Rect::new(area.x, area.y + 45., area.width, 39.),
            RadialField::Title,
        );
        let page = draft.page();
        let start = draft.item_page * ITEM_ROWS;
        for (index, entry) in page.entries.iter().enumerate().skip(start).take(ITEM_ROWS) {
            let rect = Rect::new(
                area.x,
                area.y + 94. + (index - start) as f32 * 42.,
                area.width,
                38.,
            );
            let label = if child(entry).is_some() {
                format!("{} ›", entry_label(entry))
            } else {
                entry_label(entry).to_owned()
            };
            frame.button(
                rect,
                Action::Radial(R::Item(index as u8)),
                &label,
                20.,
                true,
                draft.selected == index,
            );
        }
        pair(
            frame,
            area,
            349.,
            (R::ItemPage(-1), "上页", draft.item_page > 0),
            (
                R::ItemPage(1),
                "下页",
                start + ITEM_ROWS < page.entries.len(),
            ),
        );
        let ready = draft.can_add();
        pair(
            frame,
            area,
            396.,
            (R::AddCommand, "添加命令", ready),
            (R::NewPage, "新建子菜单", ready),
        );
        pair(
            frame,
            area,
            440.,
            (R::Link, "引用子菜单", ready),
            (R::AddSlot, "添加扩展槽", ready),
        );
    }

    fn draw_radial_preview(&self, frame: &mut Frame, area: Rect, draft: &RadialDraft) {
        frame.segmented_control(
            Rect::new(area.x, area.y, area.width, 38.),
            &[
                SegmentedItem::new(
                    Action::Radial(R::PreviewActual(false)),
                    "编辑布局",
                    !draft.preview_actual,
                ),
                SegmentedItem::new(
                    Action::Radial(R::PreviewActual(true)),
                    "实际效果",
                    draft.preview_actual,
                ),
            ],
            20.,
        );
        let choices = [
            SegmentedItem::new(
                Action::Radial(R::PreviewState(0)),
                "无选区",
                draft.preview_state == 0,
            ),
            SegmentedItem::new(
                Action::Radial(R::PreviewState(1)),
                "有选区",
                draft.preview_state == 1,
            ),
            SegmentedItem::new(
                Action::Radial(R::PreviewState(2)),
                "操作中",
                draft.preview_state == 2,
            ),
        ];
        frame.segmented_control(
            Rect::new(area.x, area.y + 45., area.width, 36.),
            &choices,
            18.,
        );
        let canvas = Rect::new(
            area.x,
            area.y + 89.,
            area.width,
            (area.height - if draft.preview_actual { 164. } else { 243. }).max(148.),
        );
        frame.surface(canvas);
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
                "无可见项目"
            } else {
                "菜单预览"
            },
            |item| item.item.label.as_str(),
        );
        wheel.hub_text(
            frame,
            title,
            if draft.preview_actual {
                "实际效果"
            } else {
                "编辑布局"
            },
            255,
        );
        let caption = active
            .map(|item| match &item.availability {
                Availability::Disabled(reason) => reason.as_str(),
                _ => &item.item.label,
            })
            .or((!draft.preview_actual).then_some("灰色项目在当前情境下不可用"));
        if let Some(caption) = caption {
            frame.fitted_text(
                Rect::new(area.x, canvas.bottom() + 2., area.width, 28.),
                caption,
                18.,
                frame.colors.secondary,
                Font::Regular,
            );
        }
        if draft.preview_actual {
            if !draft.preview_path.is_empty() {
                wheel.hub_action(frame, Action::Radial(R::PreviewBack));
            }
            button(
                frame,
                Rect::new(area.x, canvas.bottom() + 31., area.width, 37.),
                R::PreviewBack,
                "预览返回",
                !draft.preview_path.is_empty(),
            );
        } else {
            self.draw_directions(
                frame,
                Rect::new(area.x, canvas.bottom() + 33., area.width, 120.),
                draft,
            );
        }
    }

    fn draw_directions(&self, frame: &mut Frame, area: Rect, draft: &RadialDraft) {
        let fits = draft.page().entries.len() <= 8;
        let enabled = fits && draft.item().is_some();
        let fixed = draft.page().layout == MenuLayout::Fixed;
        let current = draft
            .item()
            .and_then(|item| item.direction)
            .filter(|_| fixed);
        let label = if !fits {
            "每层最多八个固定位置"
        } else if enabled {
            "点选方向，占用的位置会交换"
        } else {
            "添加菜单项后可指定方向"
        };
        frame.text(
            Rect::new(area.x, area.y, area.width, 23.),
            label,
            17.,
            frame.colors.secondary,
            Align::Center,
        );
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
            let width = area.width / 3.;
            let rect = Rect::new(
                area.x + (index % 3) as f32 * width,
                area.y + 24. + (index / 3) as f32 * 32.,
                width - 4.,
                29.,
            );
            if let Some(slot) = direction {
                let label = DIRECTIONS[usize::from(slot)];
                let occupied = fixed
                    && draft
                        .page()
                        .entries
                        .iter()
                        .any(|entry| entry.direction == Some(slot));
                let text = if occupied && current != Some(slot) {
                    format!("{label} •")
                } else {
                    label.to_owned()
                };
                frame.button(
                    rect,
                    Action::Radial(R::Direction(slot)),
                    &text,
                    18.,
                    enabled,
                    current == Some(slot),
                );
            } else {
                frame.text(rect, "位置", 17., frame.colors.secondary, Align::Center);
            }
        }
    }

    fn draw_radial_item(&self, frame: &mut Frame, area: Rect, draft: &RadialDraft) {
        let fixed = draft.page().layout == MenuLayout::Fixed;
        button(
            frame,
            Rect::new(area.x, area.y, area.width, 40.),
            R::Layout,
            if fixed {
                "布局 · 固定方向"
            } else {
                "布局 · 自动"
            },
            fixed || draft.page().entries.len() <= 8,
        );
        let Some(item) = draft.item() else {
            frame.text(
                Rect::new(area.x, area.y + 56., area.width, 40.),
                "请先添加菜单项",
                20.,
                frame.colors.secondary,
                Align::Center,
            );
            return;
        };
        self.radial_input(
            frame,
            Rect::new(area.x, area.y + 46., area.width, 39.),
            RadialField::Label,
        );
        pair(
            frame,
            area,
            91.,
            (R::Move(-1), "上移", draft.selected > 0),
            (
                R::Move(1),
                "下移",
                draft.selected + 1 < draft.page().entries.len(),
            ),
        );
        let direction = item
            .direction
            .filter(|_| fixed)
            .and_then(|slot| DIRECTIONS.get(usize::from(slot)))
            .copied()
            .unwrap_or("随列表排列");
        let half = area.width * 0.5;
        frame.text(
            Rect::new(area.x, area.y + 135., half - 4., 39.),
            format!("位置 · {direction}"),
            19.,
            frame.colors.secondary,
            Align::Center,
        );
        button(
            frame,
            Rect::new(area.x + half, area.y + 135., half - 4., 39.),
            R::Remove,
            "删除",
            draft.can_remove_item(),
        );
        let MenuNode::Item {
            command,
            submenu,
            when,
            ..
        } = &item.node
        else {
            button(
                frame,
                Rect::new(area.x, area.y + 179., area.width, 39.),
                R::MoveToPage,
                "移至页面",
                draft.can_remove_item(),
            );
            return;
        };
        let condition = CONDITIONS.iter().find(|(_, option)| option == when).map_or(
            if matches!(when, MenuCondition::CommandAvailable(_)) {
                "命令可用"
            } else {
                "已有规则"
            },
            |(label, _)| *label,
        );
        let condition = format!("显示 · {condition}");
        pair(
            frame,
            area,
            179.,
            (R::Condition, &condition, draft.can_remove_item()),
            (R::MoveToPage, "移至页面", draft.can_remove_item()),
        );
        if submenu.is_some() {
            pair(
                frame,
                area,
                224.,
                (R::OpenChild, "编辑子层", true),
                if command.is_some() {
                    (R::ClearEnter, "清除进入动作", true)
                } else {
                    (R::EnterCommand, "设置进入动作", true)
                },
            );
        } else {
            button(
                frame,
                Rect::new(area.x, area.y + 224., area.width, 39.),
                R::ChangeCommand,
                "更换命令",
                draft.can_remove_item(),
            );
        }
        let Some(descriptor) = self.radial_descriptor(item) else {
            if item.script.is_some() {
                frame.text(
                    Rect::new(area.x, area.y + 266., area.width, 40.),
                    "当前脚本不可用",
                    19.,
                    frame.colors.secondary,
                    Align::Left,
                );
            }
            return;
        };
        let command = &descriptor.detail;
        let offset = draft.param_page * PARAM_ROWS;
        for (index, spec) in descriptor
            .params
            .iter()
            .enumerate()
            .skip(offset)
            .take(PARAM_ROWS)
        {
            let row = area.y + 272. + (index - offset) as f32 * 58.;
            let choices = parameter_choices(command, &spec.name);
            let label = if choices.is_empty() {
                spec.label.clone()
            } else {
                format!("{} · {}", spec.label, choices.join("/"))
            };
            frame.text(
                Rect::new(area.x, row, area.width, 22.),
                &label,
                16.,
                frame.colors.secondary,
                Align::Left,
            );
            self.radial_input(
                frame,
                Rect::new(area.x, row + 23., area.width, 33.),
                RadialField::Param(index as u8),
            );
        }
        if descriptor.params.len() > PARAM_ROWS {
            pair(
                frame,
                area,
                448.,
                (R::ParamPage(-1), "上一组", draft.param_page > 0),
                (
                    R::ParamPage(1),
                    "下一组",
                    offset + PARAM_ROWS < descriptor.params.len(),
                ),
            );
        }
    }

    fn draw_radial_picker(
        &self,
        frame: &mut Frame,
        area: Rect,
        draft: &RadialDraft,
        picker: Picker,
    ) {
        self.radial_input(
            frame,
            Rect::new(area.x, area.y, area.width * 0.77, 42.),
            RadialField::Search,
        );
        button(
            frame,
            Rect::new(area.x + area.width * 0.79, area.y, area.width * 0.21, 42.),
            R::ClosePicker,
            "返回",
            true,
        );
        let options = self.radial_choices(draft, picker);
        let offset = draft.picker_page * PICKER_ROWS;
        for (index, option) in options.iter().enumerate().skip(offset).take(PICKER_ROWS) {
            let (title, detail) = option.text(draft);
            let text = if detail.is_empty() {
                title.into()
            } else {
                format!("{title}  ·  {detail}")
            };
            let index_on_page = index - offset;
            frame.button(
                Rect::new(
                    area.x,
                    area.y + 52. + index_on_page as f32 * 51.,
                    area.width,
                    46.,
                ),
                Action::Radial(R::Pick(index as u16)),
                &text,
                22.,
                true,
                false,
            );
        }
        if options.is_empty() {
            frame.text(
                Rect::new(area.x, area.y + 54., area.width, 40.),
                "没有匹配的项目",
                22.,
                frame.colors.secondary,
                Align::Center,
            );
        }
        pair(
            frame,
            area,
            468.,
            (R::PickerPage(-1), "上一页", draft.picker_page > 0),
            (
                R::PickerPage(1),
                "下一页",
                offset + PICKER_ROWS < options.len(),
            ),
        );
    }

    fn radial_input(&self, frame: &mut Frame, rect: Rect, field: RadialField) {
        let value = self.radial_field(field);
        let field = TextField::Radial(field);
        self.draw_left_field(frame, rect, field, &value, true);
        if field == TextField::Radial(RadialField::Search)
            && value.is_empty()
            && self.ui_focus_value(field).is_none()
        {
            frame.text(
                rect.inset(6.),
                "搜索……",
                20.,
                frame.colors.secondary,
                Align::Left,
            );
        }
    }
}

fn button(frame: &mut Frame, rect: Rect, action: R, title: &str, enabled: bool) {
    frame.button(rect, Action::Radial(action), title, 19., enabled, false);
}

fn pair(
    frame: &mut Frame,
    rect: Rect,
    offset: f32,
    first: (R, &str, bool),
    second: (R, &str, bool),
) {
    let half = rect.width * 0.5;
    for (index, (action, label, enabled)) in [first, second].into_iter().enumerate() {
        button(
            frame,
            Rect::new(
                rect.x + index as f32 * half,
                rect.y + offset,
                half - 4.,
                39.,
            ),
            action,
            label,
            enabled,
        );
    }
}
