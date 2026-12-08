use arco_chart::TimingGroupId;
use arco_editor::{Property, PropertyField, PropertyState, ReselectField};
use arco_presentation::ui::i18n::{self, Text};
use arco_presentation::ui::{
    Action, Align, FluentColumn, Frame, Layout, Panel, Rect, SegmentedItem, SettingsPage, Sprite,
    TextField, tokens,
};
use arco_protocol::AgentPermissionMode;

use super::ViewportWindow;
use super::input::timing_text;
use crate::platform::edit_panel::property_value;

pub(super) mod dialogs;
pub(super) mod marking;
mod settings;
mod skin;
pub(super) mod wheel;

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
        let player = layout.player;
        let opacity = (1. - player).clamp(0., 1.);
        let interactive = !self.ui.playback.player && player < 0.01;
        let left_shift = (layout.left_rail + Layout::PROPERTIES) * player;
        let right_shift = (layout.right_rail + Layout::TIMING) * player;
        let props = self.chart.document.is_some()
            && self.ui.menu.is_none()
            && (layout.properties_docked
                || !self.chart.editor.selection().is_empty()
                || self.ui.panel == Some(Panel::Properties));
        let opening = self.entrance(self.ui.panel_opened);
        if props {
            frame.slide_layer([-left_shift, 0.], opacity, interactive, |f| {
                f.entrance_layer(
                    layout.bounds,
                    if self.ui.panel == Some(Panel::Properties) {
                        opening
                    } else {
                        0.
                    },
                    |f| self.draw_properties(f, layout),
                );
            });
        }
        if layout.timing_docked && !matches!(self.ui.panel, Some(Panel::Timing | Panel::Groups)) {
            frame.slide_layer([right_shift, 0.], opacity, interactive, |f| {
                self.draw_timing(f, layout)
            });
        }
        if let Some(panel) = self.ui.panel {
            frame.slide_layer([0., 0.], opacity, interactive, |frame| {
                frame.entrance_layer(layout.bounds, opening, |frame| match panel {
                    Panel::Properties => {}
                    Panel::Timing => self.draw_timing(frame, layout),
                    Panel::Groups => self.draw_groups(frame, layout),
                    Panel::AgentMcp => self.draw_agent_mcp(frame, layout),
                    panel => self.draw_dialog(frame, layout, panel),
                });
            });
        }
        if let Some(menu) = self.ui.menu
            && interactive
        {
            self.draw_marking_menu(frame, layout, menu);
        }
    }

    fn draw_properties(&self, frame: &mut Frame, layout: &Layout) {
        let locale = frame.font_locale;
        use PropertyField::*;
        let editor = &self.chart.editor;
        let active = !editor.has_operation();
        let single = editor.selection().len() == 1;
        let fields = [
            (Timing, Text::Time.get(locale), Some(ReselectField::Timing)),
            (
                EndTiming,
                Text::EndTime.get(locale),
                Some(ReselectField::EndTiming),
            ),
            (Lane, Text::Lane.get(locale), Some(ReselectField::Lane)),
            (
                StartPosition,
                Text::StartPosition.get(locale),
                Some(ReselectField::StartPosition),
            ),
            (
                EndPosition,
                Text::EndPosition.get(locale),
                Some(ReselectField::EndPosition),
            ),
            (Curve, Text::Curve.get(locale), None),
            (Color, Text::Color.get(locale), None),
            (Void, Text::ArcType.get(locale), None),
            (Group, Text::TimingGroup.get(locale), None),
        ];
        let visible: Vec<_> = fields
            .into_iter()
            .filter_map(|(field, label, reselect)| {
                let value = match editor.property(field) {
                    PropertyState::Unavailable => return None,
                    PropertyState::Mixed => "—".into(),
                    PropertyState::Uniform(arco_editor::Property::Group(group)) => {
                        self.group_label(group)
                    }
                    PropertyState::Uniform(arco_editor::Property::Void(value)) => if value {
                        Text::Trace.get(locale)
                    } else {
                        Text::Solid.get(locale)
                    }
                    .into(),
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
            actions.push((Action::SelectParent, Text::SelectParentArc.get(locale)));
        }
        if editor.can_separate_arc_taps() {
            actions.push((Action::SeparateArcTaps, Text::DetachArctaps.get(locale)));
        }
        let rows = visible.len() + actions.len();
        let top = (120. * layout.bounds.width / 1920. + 10.).max(layout.bar_height);
        let available = layout.bounds.height - layout.bar_height - top - 8.;
        let height = if layout.properties_docked {
            layout.bounds.height - layout.bar_height - top
        } else {
            (tokens::HEADER_HEIGHT + 28. + 52. * rows.max(1) as f32).min(available)
        };
        let panel = Rect::new(layout.left_rail, top, Layout::PROPERTIES, height);
        float_panel(frame, panel, !layout.properties_docked);
        frame.strong_text(
            Rect::new(panel.x + 22., panel.y + 13., 200., 40.),
            Text::NoteProperties.get(locale),
            tokens::FONT_PANEL_TITLE,
            frame.colors.text,
            Align::Left,
        );
        frame.button(
            Rect::new(panel.right() - 130., panel.y + 13., 108., 40.),
            Action::PinProperties,
            if self.preferences.pin_properties {
                Text::Unpin.get(locale)
            } else {
                Text::Pin.get(locale)
            },
            21.,
            true,
            self.preferences.pin_properties,
        );
        frame.fill(
            Rect::new(
                panel.x + 1.,
                panel.y + tokens::HEADER_HEIGHT - 1.5,
                panel.width - 2.,
                1.5,
            ),
            frame.colors.stroke,
        );
        let rect = Rect::new(
            panel.x,
            panel.y + tokens::HEADER_HEIGHT,
            panel.width,
            (panel.height - tokens::HEADER_HEIGHT).max(0.),
        );
        if rows == 0 {
            frame.text(
                rect.inset(22.),
                Text::SelectNoteHint.get(locale),
                tokens::FONT_BODY,
                frame.colors.secondary,
                Align::Left,
            );
        }
        for (index, (field, label, reselect, value)) in visible.iter().enumerate() {
            let y = rect.y + 16. + index as f32 * 52.;
            if y + 42. > rect.bottom() {
                break;
            }
            let edit_allowed = active && editor.property_editable(*field);
            frame.text(
                Rect::new(rect.x + 16., y, 112., 42.),
                *label,
                tokens::FONT_BODY,
                frame.colors.secondary,
                Align::Right,
            );
            let entry = Rect::new(
                rect.x + 140.,
                y,
                if reselect.is_some() { 188. } else { 238. },
                42.,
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
                let button = Rect::new(entry.right() + 8., y, 42., 42.);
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
            let y = rect.y + 16. + (visible.len() + index) as f32 * 52.;
            if y + 42. > rect.bottom() {
                break;
            }
            frame.button(
                Rect::new(rect.x + 22., y, rect.width - 44., 42.),
                action,
                name,
                tokens::FONT_BUTTON,
                active,
                false,
            );
        }
        if let Some(Action::PropertyOptions(field)) = self.ui.dropdown
            && let Some(row) = visible
                .iter()
                .position(|(candidate, ..)| candidate == &field)
        {
            let anchor = Rect::new(rect.x + 140., rect.y + 58. + row as f32 * 52., 238., 42.);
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
                    &[Text::Solid.get(locale), Text::Trace.get(locale)],
                    |i| Action::PropertyChoice(field, i),
                    0,
                    [Text::Solid.get(locale), Text::Trace.get(locale)]
                        .iter()
                        .position(|choice| *choice == value),
                ),
                _ => {}
            }
        }
    }

    fn draw_timing(&self, frame: &mut Frame, layout: &Layout) {
        let locale = frame.font_locale;
        let rect = timing_panel(
            layout,
            if layout.timing_docked {
                layout.bounds.height
            } else {
                620.
            },
        );
        float_panel(frame, rect, !layout.timing_docked);
        let x = rect.x + 22.;
        let inner_w = rect.width - 44.;
        let group = self.chart.editor.group();
        let enabled = self.chart.document.is_some()
            && !self.chart.is_playing()
            && !self.chart.editor.has_operation();
        frame.strong_text(
            Rect::new(x, rect.y + 13., 210., 40.),
            Text::TimingEditor.get(locale),
            tokens::FONT_PANEL_TITLE,
            frame.colors.text,
            Align::Left,
        );
        frame.button(
            Rect::new(rect.right() - 180., rect.y + 13., 108., 40.),
            Action::PinTiming,
            if self.preferences.pin_timing {
                Text::Unpin.get(locale)
            } else {
                Text::Pin.get(locale)
            },
            21.,
            true,
            self.preferences.pin_timing,
        );
        let refresh = Rect::new(rect.right() - 62., rect.y + 13., 40., 40.);
        frame.icon(refresh, Action::RefreshTiming, Sprite::Refresh, false);
        frame.fill(
            Rect::new(
                rect.x + 1.,
                rect.y + tokens::HEADER_HEIGHT - 1.5,
                rect.width - 2.,
                1.5,
            ),
            frame.colors.stroke,
        );
        let y = rect.y + tokens::HEADER_HEIGHT + 14.;
        frame.text(
            Rect::new(x, y, 82., 42.),
            Text::TimingGroup.get(locale),
            tokens::FONT_BODY,
            frame.colors.secondary,
            Align::Left,
        );
        let dropdown = Rect::new(x + 88., y, inner_w - 184., 42.);
        frame.dropdown(
            dropdown,
            Action::TimingGroupOptions,
            &self.group_label(group),
            enabled,
        );
        frame.button(
            Rect::new(dropdown.right() + 10., y, 42., 42.),
            Action::AddGroup,
            "+",
            26.,
            enabled,
            false,
        );
        frame.button(
            Rect::new(dropdown.right() + 58., y, 42., 42.),
            group.map_or(Action::Close, Action::RemoveGroup),
            "−",
            26.,
            enabled && group.is_some(),
            false,
        );
        let list_top = y + 54.;
        let list_height = (rect.bottom() - list_top - 22.).max(0.);
        let list = Rect::new(x, list_top, inner_w, list_height);
        frame.tint(list, Sprite::Control, frame.colors.surface);
        let row_top = list_top + 10.;
        let row_h = 42.;
        let row_pitch = 50.;
        let limit = ((list_height - 20. + 8.) / row_pitch).max(0.) as usize;
        if let Ok(rows) = self.chart.editor.timings(group) {
            if rows.is_empty() && limit > 0 && enabled {
                frame.button(
                    Rect::new(x + 10., row_top, inner_w - 20., row_h),
                    Action::AddTiming,
                    "+",
                    24.,
                    true,
                    false,
                );
            }
            let start = self.ui.scroll.min(rows.len().saturating_sub(limit.max(1)));
            let field_w = (inner_w - 20. - 42. * 2. - 16.).max(120.);
            for (index, &(id, timing)) in rows.iter().skip(start).take(limit).enumerate() {
                let ry = row_top + index as f32 * row_pitch;
                self.draw_left_field(
                    frame,
                    Rect::new(x + 10., ry, field_w, row_h),
                    TextField::Timing(id),
                    &timing_text(timing),
                    enabled,
                );
                frame.button(
                    Rect::new(x + 10. + field_w + 8., ry, 42., row_h),
                    Action::RemoveTiming(id),
                    "×",
                    24.,
                    enabled && rows.len() > 1,
                    false,
                );
                frame.button(
                    Rect::new(x + 10. + field_w + 58., ry, 42., row_h),
                    Action::CloneTiming(id),
                    "+",
                    24.,
                    enabled,
                    false,
                );
            }
        }
        if self.ui.dropdown == Some(Action::TimingGroupOptions) {
            self.group_dropdown(
                frame,
                layout,
                Rect::new(dropdown.x, dropdown.bottom(), dropdown.width, FLYOUT_ROW),
                false,
            );
        }
    }

    fn draw_groups(&self, frame: &mut Frame, layout: &Layout) {
        let locale = frame.font_locale;
        let rect = timing_panel(layout, 480.);
        float_panel(frame, rect, true);
        let content = frame.panel_header(rect, Text::ActiveGroup.get(locale), true);
        let x = content.x;
        let enabled = self.chart.document.is_some()
            && !self.chart.is_playing()
            && !self.chart.editor.has_operation();
        let groups = self.enabled_groups();
        let list_h = (content.height - 56.).max(0.);
        let capacity = (list_h / 50.).max(0.) as usize;
        let start = self
            .ui
            .scroll
            .min(groups.len().saturating_sub(capacity.max(1)));
        for (row, (id, label)) in groups.iter().skip(start).take(capacity).enumerate() {
            let y = content.y + row as f32 * 50.;
            frame.button(
                Rect::new(x, y, 96., 42.),
                Action::Group(*id),
                label,
                tokens::FONT_BODY,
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
                    Rect::new(x + 106., y, content.width - 158., 42.),
                    TextField::GroupAttributes(id),
                    value,
                    enabled,
                );
                frame.button(
                    Rect::new(content.right() - 42., y, 42., 42.),
                    Action::RemoveGroup(id),
                    "−",
                    24.,
                    enabled,
                    false,
                );
            }
        }
        frame.button(
            Rect::new(x, content.bottom() - 44., content.width, 44.),
            Action::AddGroup,
            Text::NewGroup.get(locale),
            tokens::FONT_BUTTON,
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

    pub(in crate::platform::ui) fn draw_left_field(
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
        let locale = frame.font_locale;
        let rect = timing_panel(layout, 668.);
        frame.side_panel(rect, false);
        let content = frame.panel_header(rect, Text::AiMcp.get(locale), true);
        frame.subtle_button(
            Rect::new(rect.right() - 142., rect.y + 13., 78., 40.),
            Action::SettingsPage(SettingsPage::Agent),
            Text::Settings.get(locale),
            tokens::FONT_BUTTON,
            false,
            true,
        );

        let mut col = FluentColumn::new(content, tokens::ROW_GAP);
        let running = self.mcp_bridge.is_some();
        let active_port = self
            .mcp_bridge
            .as_ref()
            .map_or(self.preferences.mcp_port, |b| b.port());

        // 1. Local MCP service card
        let status_card = col.next(146.);
        frame.card_section(status_card);
        let mut status_col = FluentColumn::new(status_card.inset(16.), 8.);
        let title_row = status_col.next(28.);
        let dot = Rect::new(title_row.x, title_row.center()[1] - 5., 10., 10.);
        frame.tint(
            dot,
            Sprite::Thumb,
            if running {
                frame.colors.accent
            } else {
                frame.colors.secondary
            },
        );
        frame.strong_text(
            Rect::new(
                title_row.x + 18.,
                title_row.y,
                title_row.width - 18.,
                title_row.height,
            ),
            if running {
                Text::LocalMcpServerRunning.get(locale)
            } else {
                Text::LocalMcpServerStopped.get(locale)
            },
            tokens::FONT_BODY,
            if running {
                frame.colors.accent
            } else {
                frame.colors.text
            },
            Align::Left,
        );
        frame.text(
            status_col.next(26.),
            format!("http://127.0.0.1:{active_port}/mcp"),
            tokens::FONT_CAPTION,
            frame.colors.secondary,
            Align::Left,
        );
        status_col.skip(2.);
        let btns = status_col.split_row(44., 2, tokens::CONTROL_GAP);
        frame.button(
            btns[0],
            Action::McpToggle,
            if running {
                Text::StopServer.get(locale)
            } else {
                Text::StartServer.get(locale)
            },
            tokens::FONT_BUTTON,
            true,
            running,
        );
        frame.button(
            btns[1],
            Action::McpCopyEndpoint,
            Text::CopyAddress.get(locale),
            tokens::FONT_BUTTON,
            true,
            false,
        );

        // 2. AI permission mode switcher
        if col.fits(118.) {
            frame.section_label(col.next(26.), Text::AiPermissions.get(locale));
            let seg_rect = col.next(48.);
            frame.segmented_control(
                seg_rect,
                &[
                    SegmentedItem::new(
                        Action::AgentMode(0),
                        Text::ReadOnly.get(locale),
                        self.agent_mode == AgentPermissionMode::ReadOnly,
                    ),
                    SegmentedItem::new(
                        Action::AgentMode(1),
                        Text::Propose.get(locale),
                        self.agent_mode == AgentPermissionMode::ProposeOnly,
                    ),
                    SegmentedItem::new(
                        Action::AgentMode(2),
                        Text::Edit.get(locale),
                        self.agent_mode == AgentPermissionMode::FullEdit,
                    ),
                ],
                tokens::FONT_BUTTON,
            );
            let mode_hint = match self.agent_mode {
                AgentPermissionMode::ReadOnly => {
                    Text::InspectChartsImagesAndOcclusionWithoutEditing.get(locale)
                }
                AgentPermissionMode::ProposeOnly => {
                    Text::PreviewProposedEditsBeforeAcceptingThem.get(locale)
                }
                AgentPermissionMode::FullEdit => Text::WriteToTheChartDirectlyUndoWith.get(locale),
            };
            frame.text(
                col.next(26.),
                mode_hint,
                tokens::FONT_CAPTION,
                frame.colors.secondary,
                Align::Left,
            );
        }

        // 3. Pending Ghost proposal card
        if col.fits(146.) {
            let proposal_card = col.next(146.);
            frame.card_section(proposal_card);
            let mut prop_col = FluentColumn::new(proposal_card.inset(16.), 8.);
            let staging = self.chart.editor.staging();
            frame.strong_text(
                prop_col.next(28.),
                if staging.is_some() {
                    Text::PendingPreview.get(locale)
                } else {
                    Text::NoPendingProposals.get(locale)
                },
                tokens::FONT_BODY,
                if staging.is_some() {
                    frame.colors.accent
                } else {
                    frame.colors.text
                },
                Align::Left,
            );
            let detail = staging.map_or_else(
                || Text::AiAndScriptPreviewsAppearHere.get(locale).to_owned(),
                |s| i18n::steps(locale, &s.transaction.label, s.transaction.ops.len()),
            );
            frame.text(
                prop_col.next(26.),
                detail,
                tokens::FONT_CAPTION,
                frame.colors.secondary,
                Align::Left,
            );
            prop_col.skip(2.);
            let p_btns = prop_col.split_row(44., 2, tokens::CONTROL_GAP);
            frame.button(
                p_btns[0],
                Action::AgentAcceptProposal,
                Text::AcceptProposal.get(locale),
                tokens::FONT_BUTTON,
                staging.is_some(),
                staging.is_some(),
            );
            frame.button(
                p_btns[1],
                Action::AgentRejectProposal,
                Text::RejectProposal.get(locale),
                tokens::FONT_BUTTON,
                staging.is_some(),
                false,
            );
        }

        // 4. Lua script tools quick bar
        if col.fits(68.) {
            let script_card = col.next(68.);
            frame.card_section(script_card);
            let inner = script_card.inset(12.);
            let script_count = self.scripts.tools().len();
            frame.text(
                Rect::new(inner.x + 6., inner.y, inner.width - 144., inner.height),
                i18n::lua_tool_count(locale, script_count),
                tokens::FONT_SUBTITLE,
                frame.colors.secondary,
                Align::Left,
            );
            frame.button(
                Rect::new(inner.right() - 126., inner.y, 126., 44.),
                Action::AgentReloadScripts,
                Text::ReloadScripts.get(locale),
                tokens::FONT_BUTTON,
                true,
                false,
            );
        }
    }
}

/// Pop-up panels are elevated; docked panes sit in the layout and keep only their stroke.
fn float_panel(frame: &mut Frame, rect: Rect, elevated: bool) {
    frame.side_panel(rect, !elevated);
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

/// Flyout rows keep a generous 42-unit pitch; the list adds padding above and below.
pub(super) const FLYOUT_ROW: f32 = 42.;
pub(super) const FLYOUT_PADDING: f32 = 8.;

pub(super) fn timing_top(layout: &Layout) -> f32 {
    layout.bounds.width * (230. / 1920.) + 10.
}

fn timing_panel(layout: &Layout, height: f32) -> Rect {
    let top = timing_top(layout);
    let max_h = (layout.bounds.height - top - layout.bar_height - 10.).max(260.);
    Rect::new(
        layout.bounds.width - layout.right_rail - Layout::TIMING,
        top,
        Layout::TIMING,
        height.min(max_h),
    )
}

fn labeled_rect(frame: &mut Frame, row: Rect, label: &str) -> Rect {
    let width = (row.width * 0.34).clamp(150., 310.);
    frame.text(
        Rect::new(row.x, row.y, (width - 14.).max(0.), row.height),
        label,
        tokens::FONT_BODY,
        frame.colors.secondary,
        Align::Left,
    );
    Rect::new(
        row.x + width,
        row.y,
        (row.width - width).max(0.),
        row.height,
    )
}

fn below(rect: Rect) -> Rect {
    Rect::new(rect.x, rect.bottom(), rect.width, FLYOUT_ROW)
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
