use arcade_editor::{
    CommandInvocation, CommandReadContext, NoteAction, ParamValue, RadialMenuModel,
    ResolvedMenuItem, Tool, parse_curve,
};
use arcade_presentation::ui::{Action, Align, Frame, Layout, Rect, Sprite};

use crate::platform::{
    ViewportWindow,
    ui::{MENU_FADE, MarkingMenu},
};

impl ViewportWindow {
    pub(super) fn draw_marking_menu(&self, frame: &mut Frame, layout: &Layout, menu: MarkingMenu) {
        let pointer = self.pointer.map(|point| layout.logical_point(point));
        let joints: Vec<_> = menu
            .joints
            .into_iter()
            .flatten()
            .chain([menu.origin])
            .collect();
        let trace = frame.colors.accent;
        for (from, to) in joints
            .iter()
            .copied()
            .zip(joints.iter().copied().skip(1).chain(pointer))
        {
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
        for (rect, action, label) in self.menu_choices(menu) {
            let mut color = if pointer.is_some_and(|p| rect.contains(p)) {
                frame.colors.selected
            } else {
                frame.colors.layer
            };
            color[3] = alpha;
            frame.tint(rect, Sprite::Control, color);
            let mut ink = frame.colors.text;
            ink[3] = alpha;
            frame.text(rect, &label, 26., ink, Align::Center);
            frame.region(rect, action);
        }
    }

    pub(in crate::platform::ui) fn resolve_marking_items(
        &self,
        menu: MarkingMenu,
    ) -> Vec<ResolvedMenuItem> {
        let ctx = CommandReadContext {
            editor: &self.chart.editor,
            grid_enabled: self.chart.show_grid,
            grid_density: self.chart.grid_density,
        };
        let page_id = menu.page.page_id(&self.ui.dynamic_menu_pages);
        self.radial_menu.resolve(page_id, &ctx, &self.commands)
    }

    pub(in crate::platform::ui) fn resolved_menu_item_for_action(
        &self,
        menu: MarkingMenu,
        action: Action,
    ) -> Option<ResolvedMenuItem> {
        let items = self.resolve_marking_items(menu);
        items
            .into_iter()
            .enumerate()
            .find(|(index, item)| menu_item_action(*index, item) == action)
            .map(|(_, item)| item)
    }

    pub(in crate::platform::ui) fn menu_has_submenu(
        &self,
        menu: MarkingMenu,
        action: Action,
    ) -> bool {
        self.resolved_menu_item_for_action(menu, action)
            .is_some_and(|item| item.submenu.is_some())
    }

    pub(in crate::platform::ui) fn menu_choices(
        &self,
        menu: MarkingMenu,
    ) -> Vec<(Rect, Action, String)> {
        let items = self.resolve_marking_items(menu);
        let count = items.len();
        let positions = if count > 4 { count + count % 2 } else { count };
        items
            .into_iter()
            .enumerate()
            .map(|(i, item)| {
                let action = menu_item_action(i, &item);
                let degrees =
                    (if count > 4 { 180. } else { 0. }) + 360. * i as f32 / positions as f32;
                let angle = menu_degrees(degrees).to_radians();
                let (sin, cos) = angle.sin_cos();
                let span = 60. + 10. * positions.max(6) as f32;
                let rise = 50. + 12. * positions.max(3) as f32;
                let radius = span * rise / (rise * cos).hypot(span * sin);
                let center = [menu.origin[0] + cos * radius, menu.origin[1] - sin * radius];
                let width = item
                    .label
                    .chars()
                    .map(|ch| if ch.is_ascii() { 17. } else { 30. })
                    .sum::<f32>()
                    + 32.;
                let size = [width.max(52.), 57.];
                (
                    Rect::new(
                        center[0] - size[0] / 2.,
                        center[1] - size[1] / 2.,
                        size[0],
                        size[1],
                    ),
                    action,
                    item.label,
                )
            })
            .collect()
    }
}

fn menu_item_action(index: usize, item: &ResolvedMenuItem) -> Action {
    if item.command.is_none() && item.submenu.as_deref() == Some(RadialMenuModel::PAGE_MORE_CURVES)
    {
        return Action::MoreArcCurves;
    }
    if let Some(invocation) = &item.command
        && let Some(action) = builtin_command_action(invocation)
    {
        return action;
    }
    Action::DynamicMenuItem(index as u16)
}

fn builtin_command_action(invocation: &CommandInvocation) -> Option<Action> {
    match invocation.id.as_str() {
        "edit.cancel" => Some(Action::Note(NoteAction::Cancel)),
        "edit.copy" => Some(Action::Note(NoteAction::Copy)),
        "edit.cut" => Some(Action::Note(NoteAction::Cut)),
        "edit.delete" => Some(Action::Note(NoteAction::Delete)),
        "edit.snap_timing" => Some(Action::Note(NoteAction::SnapTiming)),
        "edit.mirror" => Some(Action::Note(NoteAction::Mirror)),
        "view.toggle_grid" => Some(Action::ToggleGrid),
        "tool.enable_creation" => Some(Action::CreateMenu),
        "tool.toggle_creation" => Some(Action::ToggleCreation),
        "tool.select_mode" => match invocation.args.get("tool").and_then(ParamValue::as_str) {
            Some("select") => Some(Action::IdleCreation),
            Some("tap") => Some(Action::Create(Tool::Tap)),
            Some("hold") => Some(Action::Create(Tool::Hold)),
            Some("arc") => Some(Action::Create(Tool::Arc)),
            Some("arctap") => Some(Action::Create(Tool::ArcTap)),
            _ => None,
        },
        "tool.arc.toggle_line" => Some(Action::ToggleArcLine),
        "tool.arc.toggle_color" => Some(Action::ToggleArcColor),
        "tool.arc.set_curve" => invocation
            .args
            .get("curve")
            .and_then(ParamValue::as_str)
            .and_then(parse_curve)
            .map(Action::SetArcCurve),
        "tool.arctap.set_standalone" => invocation
            .args
            .get("standalone")
            .and_then(ParamValue::as_bool)
            .map(Action::SetArcTapStandalone),
        _ => None,
    }
}

fn menu_degrees(angle: f32) -> f32 {
    let base = (angle / 180.).floor() * 180.;
    let d = (angle - base) / 90. - 1.;
    base + (1.
        + (std::f32::consts::FRAC_PI_2 * d.abs().powf(1.2))
            .sin()
            .copysign(d))
        * 90.
}
