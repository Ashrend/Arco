use arcade_chart::TimingGroupId;
use arcade_editor::{PropertyField, PropertyState, ReselectField};
use arcade_presentation::ui::{Action, Align, Frame, Layout, Panel, Rect, Sprite, TextField};

use super::ViewportWindow;
use super::input::timing_text;
use crate::platform::edit_panel::property_value;

pub(super) mod dialogs;
mod marking;
mod skin;

const INK: [u8; 4] = [50, 50, 50, 255];
const PANEL_COLOR: [u8; 4] = [226, 216, 233, 250];
const RESOLUTIONS: [&str; 10] = [
    "800x450",
    "800x600",
    "1024x576",
    "1024x768",
    "1280x720",
    "1280x960",
    "1440x810",
    "1440x1080",
    "1600x900",
    "1920x1080",
];
pub(super) const FPS_VALUES: [&str; 6] = ["-1", "30", "60", "90", "120", "144"];
pub(super) const CURVES: [&str; 8] = ["b", "s", "si", "so", "sisi", "siso", "sosi", "soso"];
pub(super) const COLORS: [&str; 4] = ["0", "1", "2", "3"];
pub(super) const SIDES: [&str; 4] = ["light", "conflict", "colorless", "lephon"];

impl ViewportWindow {
    pub(super) fn draw_ui_panels(&self, frame: &mut Frame, layout: &Layout) {
        let props = self.chart.document.is_some()
            && self.ui.menu.is_none()
            && (!self.chart.editor.selection().is_empty()
                || self.ui.panel == Some(Panel::Properties));
        if props {
            self.draw_properties(frame, layout);
        }
        if let Some(panel) = self.ui.panel {
            match panel {
                Panel::Properties => {}
                Panel::Timing => self.draw_timing(frame, layout),
                Panel::Groups => self.draw_groups(frame, layout),
                panel => self.draw_dialog(frame, layout, panel),
            }
        }
        if let Some(menu) = self.ui.menu {
            self.draw_marking_menu(frame, layout, menu);
        }
    }

    fn draw_properties(&self, frame: &mut Frame, layout: &Layout) {
        use PropertyField::*;
        let editor = &self.chart.editor;
        let active = !editor.has_operation();
        let single = editor.selection().len() == 1;
        let fields = [
            (Timing, "时间", Some(ReselectField::Timing)),
            (EndTiming, "结束时间", Some(ReselectField::EndTiming)),
            (Lane, "轨道", Some(ReselectField::Lane)),
            (
                StartPosition,
                "开始位置",
                Some(ReselectField::StartPosition),
            ),
            (EndPosition, "结束位置", Some(ReselectField::EndPosition)),
            (Curve, "曲线类型", None),
            (Color, "颜色", None),
            (Void, "虚实", None),
            (Group, "时间组", None),
        ];
        let visible: Vec<_> = fields
            .into_iter()
            .filter_map(|(field, label, reselect)| {
                let value = match editor.property(field) {
                    PropertyState::Unavailable => return None,
                    PropertyState::Mixed => "—".into(),
                    PropertyState::Uniform(arcade_editor::Property::Group(group)) => {
                        self.group_label(group)
                    }
                    PropertyState::Uniform(arcade_editor::Property::Void(value)) => {
                        if value { "虚" } else { "实" }.into()
                    }
                    PropertyState::Uniform(value) => property_value(value, &self.chart),
                };
                Some((field, label, reselect.filter(|_| single), value))
            })
            .collect();
        let mut actions = Vec::new();
        if single
            && editor
                .chart()
                .locate_note(editor.selection()[0])
                .is_some_and(|note| note.child.is_some())
        {
            actions.push((Action::SelectParent, "选中所在的 Arc"));
        }
        if editor.can_separate_arc_taps() {
            actions.push((Action::SeparateArcTaps, "分离其上的 Arctap"));
        }
        let rows = visible.len() + actions.len();
        if rows == 0 {
            return;
        }

        let height = (24. + 44. * rows as f32).min((layout.bounds.height - 80.).max(16.));
        let rect = Rect::new(160., 80., 340., height);
        float_panel(frame, rect);
        for (index, (field, label, reselect, value)) in visible.iter().enumerate() {
            let y = rect.y + 16. + index as f32 * 44.;
            if y + 36. > rect.bottom() {
                break;
            }
            let edit_allowed = active && editor.property_editable(*field);
            frame.text(
                Rect::new(rect.x + 16., y, 96., 36.),
                *label,
                25.,
                INK,
                Align::Right,
            );
            let entry = Rect::new(
                rect.x + 120.,
                y,
                if reselect.is_some() { 160. } else { 204. },
                36.,
            );
            match field {
                Curve | Color | Void | Group => {
                    let choice = Action::PropertyOptions(*field);
                    frame.dropdown(entry, choice, value, edit_allowed);
                }
                _ => self.draw_left_field(
                    frame,
                    entry,
                    TextField::Property(*field),
                    value,
                    edit_allowed,
                ),
            }
            if let Some(reselect) = reselect {
                let button = Rect::new(entry.right() + 8., y, 36., 36.);
                frame.button(
                    button,
                    Action::Reselect(*reselect),
                    "",
                    24.,
                    edit_allowed,
                    false,
                );
                draw_reselect_icon(frame, button.center());
            }
        }
        for (index, (action, name)) in actions.into_iter().enumerate() {
            let y = rect.y + 16. + (visible.len() + index) as f32 * 44.;
            if y + 36. > rect.bottom() {
                break;
            }
            frame.button(
                Rect::new(rect.x + 16., y, 308., 36.),
                action,
                name,
                22.,
                active,
                false,
            );
        }
        if let Some(Action::PropertyOptions(field)) = self.ui.dropdown
            && let Some(row) = visible
                .iter()
                .position(|(candidate, ..)| candidate == &field)
        {
            let anchor = Rect::new(rect.x + 120., rect.y + 52. + row as f32 * 44., 204., 35.);
            match field {
                Group => self.group_dropdown(frame, layout, anchor, true),
                Curve => draw_choices(
                    frame,
                    layout,
                    anchor,
                    &CURVES,
                    |i| Action::PropertyChoice(field, i),
                    0,
                ),
                Color => draw_choices(
                    frame,
                    layout,
                    anchor,
                    &COLORS,
                    |i| Action::PropertyChoice(field, i),
                    0,
                ),
                Void => draw_choices(
                    frame,
                    layout,
                    anchor,
                    &["实", "虚"],
                    |i| Action::PropertyChoice(field, i),
                    0,
                ),
                _ => {}
            }
        }
    }

    fn draw_timing(&self, frame: &mut Frame, layout: &Layout) {
        let rect = timing_panel(layout, 402.);
        float_panel(frame, rect);
        let x = rect.x + 16.;
        let group = self.chart.editor.group();
        let enabled = self.chart.document.is_some()
            && !self.chart.is_playing()
            && !self.chart.editor.has_operation();
        frame.text(
            Rect::new(x, rect.y + 16., 280., 40.),
            "Timing 编辑",
            30.,
            INK,
            Align::Left,
        );
        let refresh = Rect::new(x + 324., rect.y + 18., 36., 36.);
        frame.button(refresh, Action::RefreshTiming, "", 22., true, false);
        frame.tint(refresh.inset(3.), Sprite::Refresh, [0, 0, 0, 255]);
        let y = rect.y + 64.;
        frame.text(Rect::new(x, y, 72., 34.), "时间组", 25., INK, Align::Left);
        let dropdown = Rect::new(x + 80., y + 1., 200., 32.);
        frame.dropdown(
            dropdown,
            Action::TimingGroupOptions,
            &self.group_label(group),
            enabled,
        );
        frame.button(
            Rect::new(x + 288., y + 1., 32., 32.),
            Action::AddGroup,
            "+",
            24.,
            enabled,
            false,
        );
        frame.button(
            Rect::new(x + 328., y + 1., 32., 32.),
            group.map_or(Action::Close, Action::RemoveGroup),
            "-",
            22.,
            enabled && group.is_some(),
            false,
        );
        let list_top = rect.y + 106.;
        let list_height = (rect.bottom() - list_top - 16.).max(0.);
        let list = Rect::new(x, list_top, 360., list_height);
        frame.tint(list, Sprite::Control, [238, 238, 238, 255]);
        let row_top = list_top + 8.;
        let limit = ((list_height - 16. + 8.) / 43.).max(0.) as usize;
        if let Ok(rows) = self.chart.editor.timings(group) {
            if rows.is_empty() && limit > 0 && enabled {
                frame.button(
                    Rect::new(x + 8., row_top, 344., 35.),
                    Action::AddTiming,
                    "+",
                    22.,
                    true,
                    false,
                );
            }
            let start = self.ui.scroll.min(rows.len().saturating_sub(limit.max(1)));
            for (index, &(id, timing)) in rows.iter().skip(start).take(limit).enumerate() {
                let y = row_top + index as f32 * 43.;
                self.draw_left_field(
                    frame,
                    Rect::new(x + 8., y, 255., 35.),
                    TextField::Timing(id),
                    &timing_text(timing),
                    enabled,
                );
                frame.button(
                    Rect::new(x + 271., y, 35., 35.),
                    Action::RemoveTiming(id),
                    "X",
                    20.,
                    enabled && rows.len() > 1,
                    false,
                );
                frame.button(
                    Rect::new(x + 314., y, 35., 35.),
                    Action::CloneTiming(id),
                    "+",
                    20.,
                    enabled,
                    false,
                );
            }
        }
        if self.ui.dropdown == Some(Action::TimingGroupOptions) {
            self.group_dropdown(
                frame,
                layout,
                Rect::new(dropdown.x, dropdown.bottom(), dropdown.width, 35.),
                false,
            );
        }
    }

    fn draw_groups(&self, frame: &mut Frame, layout: &Layout) {
        let rect = timing_panel(layout, 340.);
        float_panel(frame, rect);
        let x = rect.x + 16.;
        let enabled = self.chart.document.is_some()
            && !self.chart.is_playing()
            && !self.chart.editor.has_operation();
        frame.text(
            Rect::new(x, rect.y + 14., 280., 40.),
            "当前时间组",
            30.,
            INK,
            Align::Left,
        );
        frame.button(
            Rect::new(x + 326., rect.y + 15., 34., 34.),
            Action::Close,
            "×",
            24.,
            true,
            false,
        );
        let groups = self.enabled_groups();
        let capacity = ((rect.height - 110.) / 42.).max(0.) as usize;
        let start = self
            .ui
            .scroll
            .min(groups.len().saturating_sub(capacity.max(1)));
        for (row, (id, label)) in groups.iter().skip(start).take(capacity).enumerate() {
            let y = rect.y + 60. + row as f32 * 42.;
            frame.button(
                Rect::new(x, y, 78., 36.),
                Action::Group(*id),
                label,
                22.,
                enabled,
                *id == self.chart.editor.group(),
            );
            if let Some(id) = *id {
                let value = self
                    .chart
                    .editor
                    .chart()
                    .timing_groups()
                    .iter()
                    .find(|group| group.id == id)
                    .map(|group| group.attributes.as_str())
                    .unwrap_or_default();
                self.draw_field(
                    frame,
                    Rect::new(x + 86., y, 228., 36.),
                    TextField::GroupAttributes(id),
                    value,
                    enabled,
                );
                frame.button(
                    Rect::new(x + 322., y, 38., 36.),
                    Action::RemoveGroup(id),
                    "−",
                    24.,
                    enabled,
                    false,
                );
            }
        }
        frame.button(
            Rect::new(x, rect.bottom() - 44., 360., 32.),
            Action::AddGroup,
            "+ 新建时间组",
            22.,
            enabled,
            false,
        );
    }

    fn enabled_groups(&self) -> Vec<(Option<TimingGroupId>, String)> {
        std::iter::once(None)
            .chain(
                self.chart
                    .editor
                    .chart()
                    .timing_groups()
                    .iter()
                    .map(|group| Some(group.id)),
            )
            .map(|id| (id, self.group_label(id)))
            .collect()
    }

    fn group_dropdown(&self, frame: &mut Frame, layout: &Layout, rect: Rect, property: bool) {
        let groups = self.enabled_groups();
        let start = self.ui.scroll.min(groups.len().saturating_sub(7));
        let choices: Vec<_> = groups.iter().skip(start).take(7).collect();
        let rect = fit_dropdown(layout, rect, choices.len());
        frame.fill(rect, PANEL_COLOR);
        for (i, (id, label)) in choices.iter().enumerate() {
            let action = if property {
                Action::PropertyGroup(*id)
            } else {
                Action::Group(*id)
            };
            frame.button(dropdown_row(rect, i), action, label, 22., true, false);
        }
    }

    fn draw_field(
        &self,
        frame: &mut Frame,
        rect: Rect,
        field: TextField,
        value: &str,
        enabled: bool,
    ) {
        if let Some((text, mark)) = self.ui_focus_value(field) {
            frame.focused_field(rect, field, &text, mark);
        } else {
            frame.field(rect, field, value, enabled);
        }
    }

    fn draw_left_field(
        &self,
        frame: &mut Frame,
        rect: Rect,
        field: TextField,
        value: &str,
        enabled: bool,
    ) {
        let focus = self.ui_focus_value(field);
        let (text, mark) = focus
            .as_ref()
            .map_or((value, None), |(text, mark)| (text.as_str(), Some(*mark)));
        frame.input(rect, field, text, mark, enabled, true);
    }

    fn labeled_field(
        &self,
        frame: &mut Frame,
        row: Rect,
        label: &str,
        field: TextField,
        value: &str,
        enabled: bool,
    ) {
        let entry = labeled_rect(frame, row, label);
        self.draw_field(frame, entry, field, value, enabled);
    }
}

fn float_panel(frame: &mut Frame, rect: Rect) {
    frame.image(
        Rect::new(
            rect.x - 8.,
            rect.y - 8.,
            rect.width + 16.,
            rect.height + 16.,
        ),
        Sprite::Tool,
    );
    frame.block(rect);
}

fn draw_reselect_icon(frame: &mut Frame, [x, y]: [f32; 2]) {
    for [dx, dy] in [[1., 0.], [-1., 0.], [0., 1.], [0., -1.]] {
        let tip = [x + 8. * dx, y + 8. * dy];
        frame.line([x + 2. * dx, y + 2. * dy], tip, 2., INK);
        for side in [-3., 3.] {
            frame.line(
                tip,
                [x + 4. * dx - side * dy, y + 4. * dy + side * dx],
                2.,
                INK,
            );
        }
    }
}

fn timing_panel(layout: &Layout, height: f32) -> Rect {
    Rect::new(
        1408.,
        240.,
        392.,
        height.min((layout.bounds.height - 250.).max(16.)),
    )
}

fn labeled_rect(frame: &mut Frame, row: Rect, label: &str) -> Rect {
    let width = row.width * 0.37;
    frame.text(
        Rect::new(row.x, row.y, width, row.height),
        label,
        25.,
        INK,
        Align::Left,
    );
    Rect::new(row.x + width, row.y, row.width - width, row.height)
}

fn below(rect: Rect) -> Rect {
    Rect::new(rect.x, rect.bottom(), rect.width, 35.)
}

fn fit_dropdown(layout: &Layout, anchor: Rect, count: usize) -> Rect {
    let height = count as f32 * 35.;
    let y = if anchor.y + height > layout.bounds.height {
        (anchor.y - height - anchor.height).max(0.)
    } else {
        anchor.y
    };
    Rect::new(anchor.x, y, anchor.width, height)
}

fn dropdown_row(rect: Rect, index: usize) -> Rect {
    Rect::new(rect.x, rect.y + index as f32 * 35., rect.width, 34.)
}

fn draw_choices(
    frame: &mut Frame,
    layout: &Layout,
    anchor: Rect,
    labels: &[&str],
    choice: impl Fn(u8) -> Action,
    first: u8,
) {
    let rect = fit_dropdown(layout, anchor, labels.len());
    frame.fill(rect, PANEL_COLOR);
    frame.block(rect);
    for (index, label) in labels.iter().enumerate() {
        frame.button(
            dropdown_row(rect, index),
            choice(first + index as u8),
            label,
            22.,
            true,
            false,
        );
    }
}

pub(super) fn resolution(index: u8) -> Option<&'static str> {
    RESOLUTIONS.get(index as usize).copied()
}
