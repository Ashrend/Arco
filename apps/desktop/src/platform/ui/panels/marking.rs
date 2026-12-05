use arcade_editor::CommandReadContext;
use arcade_presentation::ui::{Action, Frame, Layout, Rect, Sprite};

use super::wheel::Wheel;
use crate::platform::{
    ViewportWindow,
    radial_menu::MenuItem,
    ui::{MENU_FADE, MarkingMenu},
};

impl ViewportWindow {
    pub(super) fn draw_marking_menu(&self, frame: &mut Frame, layout: &Layout, menu: MarkingMenu) {
        let pointer = self.marking_pointer(menu, layout);
        let joints = self.ui.menu_joints.iter().copied().chain([menu.origin]);
        let trace = frame.colors.accent;
        for (from, to) in joints.clone().zip(joints.clone().skip(1).chain(pointer)) {
            frame.line(from, to, 3., trace);
        }
        for [x, y] in joints {
            frame.tint(Rect::new(x - 7.5, y - 7.5, 15., 15.), Sprite::Knob, trace);
        }
        if let Some([x, y]) = pointer {
            frame.tint(Rect::new(x - 5., y - 5., 10., 10.), Sprite::Knob, trace);
        }

        frame.block(layout.bounds);
        let elapsed = menu.entered.elapsed().as_secs_f32() / MENU_FADE.as_secs_f32();
        let alpha = (255. * (1. - (1. - elapsed.clamp(0., 1.)).powi(2))).round() as u8;
        let items = &self.ui.menu_items;
        let wheel = Wheel::for_menu(items, menu.origin, layout.bounds);
        let hovered = pointer.and_then(|point| wheel.item_at(point));
        wheel.draw(frame, items, None, hovered, alpha, |index| {
            Action::DynamicMenuItem(index as u16)
        });
        let (title, detail) = if let Some(index) = hovered {
            let item = &items[index];
            let hint = if !item.availability.is_enabled() {
                "当前不可用"
            } else if menu.pinned && item.item.submenu.is_some() {
                "点击展开"
            } else if menu.pinned {
                "点击确认"
            } else if item.item.submenu.is_some() {
                "停留展开"
            } else {
                "松开确认"
            };
            (item.item.label.as_str(), hint)
        } else if items.is_empty() {
            (
                "无可用命令",
                if menu.pinned {
                    "点击收起"
                } else {
                    "松开收起"
                },
            )
        } else {
            (
                "右键轮盘",
                if menu.pinned {
                    "点击中央收起"
                } else {
                    "松开取消"
                },
            )
        };
        wheel.hub_text(frame, title, detail, alpha);
        wheel.hub_action(frame, Action::CloseMarkingMenu);
    }

    pub(in crate::platform::ui) fn marking_pointer(
        &self,
        menu: MarkingMenu,
        layout: &Layout,
    ) -> Option<[f32; 2]> {
        self.pointer
            .map(|point| layout.logical_point(point))
            .filter(|point| {
                menu.pinned || (point[0] - menu.origin[0]).hypot(point[1] - menu.origin[1]) >= 6.
            })
    }

    pub(in crate::platform::ui) fn resolve_marking_items(
        &self,
        menu: MarkingMenu,
    ) -> Vec<MenuItem> {
        let context = CommandReadContext {
            editor: &self.chart.editor,
            grid_enabled: self.chart.show_grid,
            grid_density: self.chart.grid_density,
        };
        let page = menu.page.page_id(&self.ui.dynamic_menu_pages);
        self.resolve_menu(&self.radial_menu, page, &context)
    }

    pub(in crate::platform::ui) fn resolved_menu_item_for_action(
        &self,
        menu: MarkingMenu,
        action: Action,
    ) -> Option<MenuItem> {
        let Action::DynamicMenuItem(index) = action else {
            return None;
        };
        let id = &self.ui.menu_items.get(usize::from(index))?.item.id;
        self.resolve_marking_items(menu)
            .into_iter()
            .find(|item| item.item.id == *id)
    }

    pub(in crate::platform::ui) fn menu_has_submenu(&self, action: Action) -> bool {
        let Action::DynamicMenuItem(index) = action else {
            return false;
        };
        self.ui
            .menu_items
            .get(usize::from(index))
            .is_some_and(|item| item.availability.is_enabled() && item.item.submenu.is_some())
    }
}
