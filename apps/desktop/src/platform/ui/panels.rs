use arcade_chart::TimingGroupId;
use arcade_editor::{Property, PropertyField, PropertyState, ReselectField};
use arcade_presentation::ui::{
    Action, Align, Frame, Layout, Panel, Rect, SettingsPage, Sprite, TextField,
};
use arcade_protocol::AgentPermissionMode;

use super::ViewportWindow;
use super::input::timing_text;
use crate::platform::edit_panel::property_value;

pub(super) mod dialogs;
mod marking;
mod settings;
mod skin;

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
            && (layout.properties_docked
                || !self.chart.editor.selection().is_empty()
                || self.ui.panel == Some(Panel::Properties));
        let opening = self.entrance(self.ui.panel_opened);
        if props {
            frame.entrance_layer(
                layout.bounds,
                if self.ui.panel == Some(Panel::Properties) {
                    opening
                } else {
                    0.
                },
                |f| self.draw_properties(f, layout),
            );
        }
        if layout.timing_docked && !matches!(self.ui.panel, Some(Panel::Timing | Panel::Groups)) {
            self.draw_timing(frame, layout);
        }
        if let Some(panel) = self.ui.panel {
            frame.entrance_layer(layout.bounds, opening, |frame| match panel {
                Panel::Properties => {}
                Panel::Timing => self.draw_timing(frame, layout),
                Panel::Groups => self.draw_groups(frame, layout),
                Panel::AgentMcp => self.draw_agent_mcp(frame, layout),
                panel => self.draw_dialog(frame, layout, panel),
            });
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
        let top = (120. * layout.bounds.width / 1920. + 6.).max(layout.bar_height);
        let available = layout.bounds.height - layout.bar_height - top;
        let height = if layout.properties_docked {
            available
        } else {
            (80. + 44. * rows.max(1) as f32).min(available)
        };
        let panel = Rect::new(layout.left_rail, top, Layout::PROPERTIES, height);
        float_panel(frame, panel, !layout.properties_docked);
        frame.text(
            Rect::new(panel.x + 16., panel.y + 12., 180., 40.),
            "音符属性",
            26.,
            frame.colors.text,
            Align::Left,
        );
        frame.button(
            Rect::new(panel.right() - 108., panel.y + 12., 92., 36.),
            Action::PinProperties,
            if self.preferences.pin_properties {
                "取消固定"
            } else {
                "固定"
            },
            18.,
            true,
            self.preferences.pin_properties,
        );
        let rect = Rect::new(panel.x, panel.y + 52., panel.width, panel.height - 52.);
        if rows == 0 {
            frame.text(
                rect.inset(16.),
                "选择音符以查看属性",
                22.,
                frame.colors.secondary,
                Align::Left,
            );
        }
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
                frame.colors.text,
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
            let value = visible[row].3.as_str();
            match field {
                Group => self.group_dropdown(frame, layout, anchor, true),
                Curve => draw_choices(
                    frame,
                    layout,
                    anchor,
                    &CURVES,
                    |i| Action::PropertyChoice(field, i),
                    0,
                    CURVES.iter().position(|choice| *choice == value),
                ),
                Color => draw_choices(
                    frame,
                    layout,
                    anchor,
                    &COLORS,
                    |i| Action::PropertyChoice(field, i),
                    0,
                    COLORS.iter().position(|choice| *choice == value),
                ),
                Void => draw_choices(
                    frame,
                    layout,
                    anchor,
                    &["实", "虚"],
                    |i| Action::PropertyChoice(field, i),
                    0,
                    ["实", "虚"].iter().position(|choice| *choice == value),
                ),
                _ => {}
            }
        }
    }

    fn draw_timing(&self, frame: &mut Frame, layout: &Layout) {
        let rect = timing_panel(
            layout,
            if layout.timing_docked {
                layout.bounds.height
            } else {
                402.
            },
        );
        float_panel(frame, rect, !layout.timing_docked);
        let x = rect.x + 16.;
        let group = self.chart.editor.group();
        let enabled = self.chart.document.is_some()
            && !self.chart.is_playing()
            && !self.chart.editor.has_operation();
        frame.text(
            Rect::new(x, rect.y + 16., 280., 40.),
            "Timing 编辑",
            30.,
            frame.colors.text,
            Align::Left,
        );
        frame.button(
            Rect::new(x + 210., rect.y + 18., 98., 36.),
            Action::PinTiming,
            if self.preferences.pin_timing {
                "取消固定"
            } else {
                "固定"
            },
            18.,
            true,
            self.preferences.pin_timing,
        );
        let refresh = Rect::new(x + 324., rect.y + 18., 36., 36.);
        frame.button(refresh, Action::RefreshTiming, "", 22., true, false);
        frame.tint(refresh.inset(3.), Sprite::Refresh, frame.colors.text);
        let y = rect.y + 64.;
        frame.text(
            Rect::new(x, y, 72., 34.),
            "时间组",
            25.,
            frame.colors.text,
            Align::Left,
        );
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
        frame.tint(list, Sprite::Control, frame.colors.surface);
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
        float_panel(frame, rect, true);
        let x = rect.x + 16.;
        let enabled = self.chart.document.is_some()
            && !self.chart.is_playing()
            && !self.chart.editor.has_operation();
        frame.text(
            Rect::new(x, rect.y + 14., 280., 40.),
            "当前时间组",
            30.,
            frame.colors.text,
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
        frame.flyout(rect);
        let property_group = property.then(|| self.chart.editor.property(PropertyField::Group));
        for (i, (id, label)) in choices.iter().enumerate() {
            let action = if property {
                Action::PropertyGroup(*id)
            } else {
                Action::Group(*id)
            };
            let selected = match property_group {
                Some(PropertyState::Uniform(Property::Group(group))) => group == *id,
                Some(_) => false,
                None => self.chart.editor.group() == *id,
            };
            frame.menu_item(dropdown_row(rect, i), action, label, selected);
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

    pub(super) fn labeled_field(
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

    fn draw_agent_mcp(&self, frame: &mut Frame, layout: &Layout) {
        let rect = timing_panel(layout, 486.);
        float_panel(frame, rect, true);
        let x = rect.x + 16.;
        let w = rect.width - 32.;
        frame.text(
            Rect::new(x, rect.y + 14., 210., 38.),
            "AI · MCP 快捷菜单",
            26.,
            frame.colors.text,
            Align::Left,
        );
        frame.button(
            Rect::new(rect.right() - 134., rect.y + 16., 76., 34.),
            Action::SettingsPage(SettingsPage::Agent),
            "设置",
            18.,
            true,
            false,
        );
        frame.button(
            Rect::new(rect.right() - 50., rect.y + 16., 34., 34.),
            Action::Close,
            "×",
            22.,
            true,
            false,
        );

        let mut y = rect.y + 62.;
        let running = self.mcp_bridge.is_some();
        let active_port = self
            .mcp_bridge
            .as_ref()
            .map_or(self.preferences.mcp_port, |b| b.port());
        let status_card = Rect::new(x, y, w, 92.);
        frame.tint(status_card, Sprite::Control, frame.colors.surface);
        frame.text(
            Rect::new(x + 12., y + 8., w - 24., 26.),
            if running {
                "本地 MCP 服务 · 运行中"
            } else {
                "本地 MCP 服务 · 未启动"
            },
            20.,
            if running {
                frame.colors.accent
            } else {
                frame.colors.text
            },
            Align::Left,
        );
        frame.text(
            Rect::new(x + 12., y + 32., w - 24., 22.),
            format!("http://127.0.0.1:{active_port}/mcp"),
            16.,
            frame.colors.secondary,
            Align::Left,
        );
        let half = (w - 32.) * 0.5;
        frame.button(
            Rect::new(x + 12., y + 56., half, 30.),
            Action::McpToggle,
            if running { "停止 MCP" } else { "启动 MCP" },
            18.,
            true,
            running,
        );
        frame.button(
            Rect::new(x + 20. + half, y + 56., half, 30.),
            Action::McpCopyEndpoint,
            "复制地址",
            18.,
            true,
            false,
        );

        y += 106.;
        frame.text(
            Rect::new(x, y, w, 26.),
            "AI 权限模式",
            20.,
            frame.colors.text,
            Align::Left,
        );
        y += 30.;
        let seg_w = (w - 16.) / 3.;
        for (idx, (mode, label)) in [
            (AgentPermissionMode::ReadOnly, "只读"),
            (AgentPermissionMode::ProposeOnly, "仅提案"),
            (AgentPermissionMode::FullEdit, "直接编辑"),
        ]
        .into_iter()
        .enumerate()
        {
            frame.button(
                Rect::new(x + idx as f32 * (seg_w + 8.), y, seg_w, 36.),
                Action::AgentMode(idx as u8),
                label,
                18.,
                true,
                self.agent_mode == mode,
            );
        }
        y += 40.;
        let mode_hint = match self.agent_mode {
            AgentPermissionMode::ReadOnly => "仅允许查谱、看图与遮挡检测，禁止修改",
            AgentPermissionMode::ProposeOnly => "默认：修改先以幽灵预览呈现，由你确认",
            AgentPermissionMode::FullEdit => "允许直接写入谱面（Ctrl+Z 可一步撤销）",
        };
        frame.text(
            Rect::new(x, y, w, 24.),
            mode_hint,
            15.,
            frame.colors.secondary,
            Align::Left,
        );

        y += 34.;
        let proposal_card = Rect::new(x, y, w, 102.);
        frame.tint(proposal_card, Sprite::Control, frame.colors.surface);
        let staging = self.chart.editor.staging();
        frame.text(
            Rect::new(x + 12., y + 8., w - 24., 26.),
            if staging.is_some() {
                "待审幽灵提案"
            } else {
                "待审提案 · 无"
            },
            20.,
            if staging.is_some() {
                frame.colors.accent
            } else {
                frame.colors.text
            },
            Align::Left,
        );
        let detail = staging.map_or_else(
            || "AI 或脚本预览提交后将显示于此".to_owned(),
            |s| {
                format!(
                    "{}（{} 步操作）",
                    s.transaction.label,
                    s.transaction.ops.len()
                )
            },
        );
        frame.text(
            Rect::new(x + 12., y + 34., w - 24., 22.),
            &detail,
            16.,
            frame.colors.secondary,
            Align::Left,
        );
        frame.button(
            Rect::new(x + 12., y + 62., half, 32.),
            Action::AgentAcceptProposal,
            "接受提案",
            18.,
            staging.is_some(),
            staging.is_some(),
        );
        frame.button(
            Rect::new(x + 20. + half, y + 62., half, 32.),
            Action::AgentRejectProposal,
            "拒绝提案",
            18.,
            staging.is_some(),
            false,
        );

        y += 114.;
        if y + 38. <= rect.bottom() - 10. {
            let script_count = self.scripts.tools().len();
            frame.text(
                Rect::new(x, y + 4., w - 116., 30.),
                format!("Lua 脚本工具 · {script_count} 个"),
                18.,
                frame.colors.secondary,
                Align::Left,
            );
            frame.button(
                Rect::new(rect.right() - 124., y, 108., 36.),
                Action::AgentReloadScripts,
                "重载脚本",
                18.,
                true,
                false,
            );
        }
    }
}

/// Pop-up panels are elevated; docked panes sit in the layout and keep only their stroke.
fn float_panel(frame: &mut Frame, rect: Rect, elevated: bool) {
    if elevated {
        frame.flyout(rect);
    } else {
        frame.surface(rect);
        frame.block(rect);
    }
}

fn draw_reselect_icon(frame: &mut Frame, [x, y]: [f32; 2]) {
    for [dx, dy] in [[1., 0.], [-1., 0.], [0., 1.], [0., -1.]] {
        let tip = [x + 8. * dx, y + 8. * dy];
        frame.line([x + 2. * dx, y + 2. * dy], tip, 2., frame.colors.text);
        for side in [-3., 3.] {
            frame.line(
                tip,
                [x + 4. * dx - side * dy, y + 4. * dy + side * dx],
                2.,
                frame.colors.text,
            );
        }
    }
}

/// Flyout rows keep the 35-unit pitch; the list adds 4 px of padding above and below.
pub(super) const FLYOUT_ROW: f32 = 35.;
pub(super) const FLYOUT_PADDING: f32 = 6.;

pub(super) fn timing_top(layout: &Layout) -> f32 {
    layout.bounds.width * (230. / 1920.) + 6.
}

fn timing_panel(layout: &Layout, height: f32) -> Rect {
    Rect::new(
        layout.bounds.width - layout.right_rail - Layout::TIMING,
        timing_top(layout),
        Layout::TIMING,
        height.min(layout.bounds.height - timing_top(layout) - layout.bar_height),
    )
}

fn labeled_rect(frame: &mut Frame, row: Rect, label: &str) -> Rect {
    let width = row.width * 0.37;
    frame.text(
        Rect::new(row.x, row.y, width, row.height),
        label,
        25.,
        frame.colors.text,
        Align::Left,
    );
    Rect::new(row.x + width, row.y, row.width - width, row.height)
}

fn below(rect: Rect) -> Rect {
    Rect::new(rect.x, rect.bottom(), rect.width, 35.)
}

fn fit_dropdown(layout: &Layout, anchor: Rect, count: usize) -> Rect {
    let height = count as f32 * FLYOUT_ROW + FLYOUT_PADDING;
    let y = if anchor.y + height > layout.bounds.height {
        (anchor.y - height - anchor.height).max(0.)
    } else {
        anchor.y
    };
    Rect::new(anchor.x, y, anchor.width, height)
}

fn dropdown_row(rect: Rect, index: usize) -> Rect {
    Rect::new(
        rect.x + 3.,
        rect.y + FLYOUT_PADDING * 0.5 + index as f32 * FLYOUT_ROW,
        rect.width - 6.,
        FLYOUT_ROW - 1.,
    )
}

fn draw_choices(
    frame: &mut Frame,
    layout: &Layout,
    anchor: Rect,
    labels: &[&str],
    choice: impl Fn(u8) -> Action,
    first: u8,
    selected: Option<usize>,
) {
    if labels.is_empty() {
        return;
    }
    let rect = fit_dropdown(layout, anchor, labels.len());
    frame.flyout(rect);
    for (index, label) in labels.iter().enumerate() {
        frame.menu_item(
            dropdown_row(rect, index),
            choice(first + index as u8),
            label,
            selected == Some(index),
        );
    }
}

pub(super) fn resolution(index: u8) -> Option<&'static str> {
    RESOLUTIONS.get(index as usize).copied()
}
