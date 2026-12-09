use arco_chart::TimingGroupId;
use arco_editor::{Property, PropertyField, PropertyState, ReselectField};
use arco_presentation::ui::i18n::{self, Text};
use arco_presentation::ui::{
    Action, Align, FluentColumn, Font, Frame, Layout, Panel, Rect, SegmentedItem, SettingsPage,
    Sprite, TextField, TimingPanelTab, tokens,
};
use arco_protocol::AgentPermissionMode;
use arco_script::ScriptToolKind;

use super::ViewportWindow;
use super::input::timing_text;
use super::scene_control;
use crate::platform::edit_panel::property_value;
use crate::project::Preferences;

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
const ARC_COLORS: [Text; 4] = [Text::Blue, Text::Red, Text::Green, Text::Gray];
const EXTERNAL_TOOL_SUMMARY: f32 = 40.;
const EXTERNAL_TOOL_ROW: f32 = 60.;
pub(super) const SIDES: [&str; 4] = ["light", "conflict", "colorless", "lephon"];

impl ViewportWindow {
    pub(super) fn draw_ui_panels(&self, frame: &mut Frame, layout: &Layout) {
        let player = layout.player;
        let opacity = (1. - player).clamp(0., 1.);
        let interactive = !self.ui.playback.player && player < 0.01;
        let left_shift = (layout.left_rail + Layout::PROPERTIES) * player;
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
        if let Some(panel) = self.ui.panel {
            frame.slide_layer([0., 0.], opacity, interactive, |frame| {
                frame.entrance_layer(layout.bounds, opening, |frame| match panel {
                    Panel::Properties => {}
                    Panel::Timing => self.draw_timing(frame, layout),
                    Panel::Groups => self.draw_groups(frame, layout),
                    Panel::AgentMcp => self.draw_agent_mcp(frame, layout),
                    Panel::ExternalTools => self.draw_external_tools(frame, layout),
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
            (Smoothness, Text::Smoothness.get(locale), None),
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
                    PropertyState::Uniform(Property::Smoothness(None)) => {
                        Text::Default.get(locale).into()
                    }
                    PropertyState::Uniform(Property::Color(color)) => ARC_COLORS
                        .get(color as usize)
                        .map_or_else(|| color.to_string(), |name| name.get(locale).into()),
                    PropertyState::Uniform(value) => property_value(value, &self.chart),
                };
                Some((field, label, reselect.filter(|_| single), value))
            })
            .collect();
        let actions = self.property_actions();
        let rows = visible.len() + actions.iter().flatten().count();
        let (origin, scale, height) = self.properties_geometry(layout, rows);
        let local_bounds = Rect::new(
            -origin[0] / scale,
            -origin[1] / scale,
            layout.bounds.width / scale,
            layout.bounds.height / scale,
        );
        frame.transform_layer(origin, scale, |frame| {
            let panel = Rect::new(0., 0., Layout::PROPERTIES, height);
            float_panel(frame, panel, !layout.properties_docked);
            frame.control(
                Rect::new(panel.x, panel.y, panel.width - 138., tokens::HEADER_HEIGHT),
                Action::DragProperties,
                true,
            );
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
            for (index, (action, name)) in actions.into_iter().flatten().enumerate() {
                let y = rect.y + 16. + (visible.len() + index) as f32 * 52.;
                if y + 42. > rect.bottom() {
                    break;
                }
                frame.button(
                    Rect::new(rect.x + 22., y, rect.width - 44., 42.),
                    action,
                    name.get(locale),
                    tokens::FONT_BUTTON,
                    active,
                    false,
                );
            }
            let grip = Rect::new(panel.right() - 24., panel.bottom() - 24., 24., 24.);
            for length in [5., 10., 15.] {
                let x = grip.right() - 4.;
                let y = grip.bottom() - 4.;
                frame.line(
                    [x - length, y],
                    [x, y - length],
                    1.5,
                    frame.colors.secondary,
                );
            }
            frame.control(grip, Action::ResizeProperties, true);
            if let Some(Action::PropertyOptions(field)) = self.ui.dropdown
                && let Some(row) = visible
                    .iter()
                    .position(|(candidate, ..)| candidate == &field)
            {
                let anchor = Rect::new(
                    rect.x + 140.,
                    rect.y + 58. + row as f32 * 52.,
                    238.,
                    FLYOUT_ROW,
                );
                let value = visible[row].3.as_str();
                match field {
                    Group => self.group_dropdown(frame, local_bounds, anchor, true),
                    Curve => draw_choices(
                        frame,
                        local_bounds,
                        anchor,
                        &CURVES,
                        |i| Action::PropertyChoice(field, i),
                        0,
                        CURVES.iter().position(|choice| *choice == value),
                    ),
                    Color => {
                        let colors = ARC_COLORS.map(|name| name.get(locale));
                        draw_choices(
                            frame,
                            local_bounds,
                            anchor,
                            &colors,
                            |i| Action::PropertyChoice(field, i),
                            0,
                            colors.iter().position(|choice| *choice == value),
                        );
                    }
                    Void => draw_choices(
                        frame,
                        local_bounds,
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
        });
    }

    fn property_actions(&self) -> [Option<(Action, Text)>; 2] {
        let editor = &self.chart.editor;
        let select_parent = matches!(editor.selection(), [id]
            if editor.chart().locate_note(*id).is_some_and(|note| note.child.is_some()));
        [
            select_parent.then_some((Action::SelectParent, Text::SelectParentArc)),
            editor
                .can_separate_arc_taps()
                .then_some((Action::SeparateArcTaps, Text::DetachArctaps)),
        ]
    }

    pub(super) fn properties_row_count(&self) -> usize {
        PropertyField::ALL
            .into_iter()
            .filter(|field| self.chart.editor.property(*field) != PropertyState::Unavailable)
            .count()
            + self.property_actions().into_iter().flatten().count()
    }

    pub(super) fn properties_geometry(&self, layout: &Layout, rows: usize) -> ([f32; 2], f32, f32) {
        let [x, y] = properties_origin(layout);
        if layout.properties_docked {
            return ([x, y], 1.0, layout.bounds.bottom() - layout.bar_height - y);
        }
        let area = properties_area(layout);
        let size = properties_size(layout, rows);
        let scale = self.preferences.properties_scale.min(properties_max_scale(
            area,
            [area.x, area.y],
            size,
        ));
        let origin = clamp_properties_origin(
            area,
            self.preferences.properties_pos.unwrap_or([x, y]),
            size,
            scale,
        );
        (origin, scale, size[1])
    }

    fn draw_timing(&self, frame: &mut Frame, layout: &Layout) {
        let locale = frame.font_locale;
        let rect = timing_panel(layout, 620.);
        float_panel(frame, rect, true);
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
        let tabs = rect.y + tokens::HEADER_HEIGHT + 14.;
        let scene = self.ui.timing_tab == TimingPanelTab::SceneControl;
        frame.segmented_control(
            Rect::new(x, tabs, inner_w, 42.),
            &[
                SegmentedItem::new(Action::TimingTab(TimingPanelTab::Timing), "Timing", !scene),
                SegmentedItem::new(
                    Action::TimingTab(TimingPanelTab::SceneControl),
                    Text::SceneControl.get(locale),
                    scene,
                ),
            ],
            tokens::FONT_BUTTON,
        );
        let y = tabs + 54.;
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
        let list = timing_list(layout, self.ui.timing_tab);
        let scene_options = if scene {
            let options = Rect::new(x, y + 54., inner_w - 52., 42.);
            frame.dropdown(
                options,
                Action::SceneControlOptions,
                scene_control::TYPES[usize::from(self.ui.scene_control_kind)].0,
                enabled,
            );
            frame.button(
                Rect::new(options.right() + 10., options.y, 42., 42.),
                Action::AddSceneControl,
                "+",
                24.,
                enabled,
                false,
            );
            if let Ok(rows) = self.chart.editor.scene_controls(group) {
                self.draw_timing_rows(frame, list, rows.len(), enabled, |frame, index| {
                    let (id, control) = rows[index];
                    (
                        TextField::SceneControl(id),
                        frame.label_value(|| scene_control::row_text(control)),
                        Action::RemoveSceneControl(id),
                        Action::CloneSceneControl(id),
                        true,
                    )
                });
            }
            Some(options)
        } else {
            if let Ok(rows) = self.chart.editor.timings(group) {
                if rows.is_empty() && timing_capacity(list) > 0 && enabled {
                    frame.button(
                        Rect::new(list.x + 10., list.y + 10., list.width - 20., 42.),
                        Action::AddTiming,
                        "+",
                        24.,
                        true,
                        false,
                    );
                } else {
                    self.draw_timing_rows(frame, list, rows.len(), enabled, |frame, index| {
                        let (id, timing) = rows[index];
                        (
                            TextField::Timing(id),
                            frame.label_value(|| timing_text(timing)),
                            Action::RemoveTiming(id),
                            Action::CloneTiming(id),
                            rows.len() > 1,
                        )
                    });
                }
            }
            None
        };
        if self.ui.dropdown == Some(Action::TimingGroupOptions) {
            self.group_dropdown(frame, layout.bounds, below(dropdown), false);
        } else if self.ui.dropdown == Some(Action::SceneControlOptions)
            && let Some(options) = scene_options
        {
            draw_choices(
                frame,
                layout.bounds,
                below(options),
                &scene_control::TYPES.map(|(name, _)| name),
                Action::SceneControlChoice,
                0,
                Some(usize::from(self.ui.scene_control_kind)),
            );
        }
    }

    fn draw_timing_rows(
        &self,
        frame: &mut Frame,
        list: Rect,
        len: usize,
        enabled: bool,
        row: impl Fn(&Frame, usize) -> (TextField, String, Action, Action, bool),
    ) {
        frame.tint(list, Sprite::Control, frame.colors.surface);
        let limit = timing_capacity(list);
        let start = self.ui.scroll.min(len.saturating_sub(limit.max(1)));
        let field_w = list.width - 120.;
        let x = list.x + 10.;
        for (index, item) in (start..len).take(limit).enumerate() {
            let (field, text, remove, clone, removable) = row(frame, item);
            let y = list.y + 10. + index as f32 * 50.;
            self.draw_left_field(frame, Rect::new(x, y, field_w, 42.), field, &text, enabled);
            frame.button(
                Rect::new(x + field_w + 8., y, 42., 42.),
                remove,
                "×",
                24.,
                enabled && removable,
                false,
            );
            frame.button(
                Rect::new(x + field_w + 58., y, 42., 42.),
                clone,
                "+",
                24.,
                enabled,
                false,
            );
        }
    }

    pub(super) fn timing_last_row(&self, layout: &Layout) -> usize {
        let editor = &self.chart.editor;
        let tab = self.ui.timing_tab;
        let count = editor
            .chart()
            .events_in(editor.group())
            .unwrap_or_default()
            .iter()
            .filter(|event| match tab {
                TimingPanelTab::Timing => matches!(event.kind, arco_chart::EventKind::Timing(_)),
                TimingPanelTab::SceneControl => {
                    matches!(event.kind, arco_chart::EventKind::SceneControl(_))
                }
            })
            .count();
        count.saturating_sub(timing_capacity(timing_list(layout, tab)).max(1))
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

    fn group_dropdown(&self, frame: &mut Frame, bounds: Rect, rect: Rect, property: bool) {
        let groups = self.enabled_groups();
        let start = self.ui.scroll.min(groups.len().saturating_sub(7));
        let choices: Vec<_> = groups.iter().skip(start).take(7).collect();
        let rect = fit_dropdown(bounds, rect, choices.len());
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

    pub(super) fn can_run_external_tool(&self) -> bool {
        self.chart.document.is_some()
            && !self.chart.is_playing()
            && !self.chart.editor.has_operation()
    }

    pub(super) fn external_tool_last_row(&self, layout: &Layout) -> usize {
        let expanded = self
            .ui
            .external_tool
            .as_ref()
            .map_or(0, |draft| draft.values.len() + 1);
        (self.scripts.tool_infos().len() + expanded)
            .saturating_sub(external_tool_capacity(timing_panel(layout, 668.)))
    }

    fn draw_external_tools(&self, frame: &mut Frame, layout: &Layout) {
        let locale = frame.font_locale;
        let rect = timing_panel(layout, 668.);
        frame.side_panel(rect, false);
        let content = frame.panel_header(rect, Text::ExternalTools.get(locale), true);
        frame.icon(
            Rect::new(rect.right() - 104., rect.y + 13., 40., 40.),
            Action::AgentReloadScripts,
            Sprite::Refresh,
            false,
        );
        let tools = self.scripts.tool_infos().len();
        let summary_width = content.width * 0.5;
        frame.strong_text(
            Rect::new(content.x, content.y, summary_width, EXTERNAL_TOOL_SUMMARY),
            i18n::lua_tool_count(locale, tools),
            tokens::FONT_SUBTITLE,
            frame.colors.text,
            Align::Left,
        );
        frame.text(
            Rect::new(
                content.x + summary_width,
                content.y,
                summary_width,
                EXTERNAL_TOOL_SUMMARY,
            ),
            i18n::external_tool_selection(locale, self.chart.editor.selection().len()),
            tokens::FONT_CAPTION,
            frame.colors.secondary,
            Align::Right,
        );
        let list_y = content.y + EXTERNAL_TOOL_SUMMARY;
        if tools == 0 {
            frame.fitted_text(
                Rect::new(content.x + 8., list_y, content.width - 16., 60.),
                Text::ExternalToolsEmpty.get(locale),
                tokens::FONT_CAPTION,
                frame.colors.secondary,
                Font::Regular,
            );
            frame.button(
                Rect::new(content.center()[0] - 140., list_y + 66., 280., 40.),
                Action::SettingsPage(SettingsPage::Editing),
                Text::OpenEditingSettings.get(locale),
                tokens::FONT_BUTTON,
                true,
                false,
            );
            return;
        }

        let capacity = external_tool_capacity(rect);
        let start = self.ui.scroll.min(self.external_tool_last_row(layout));
        let row = |index: usize| {
            Rect::new(
                content.x,
                list_y + (index - start) as f32 * EXTERNAL_TOOL_ROW,
                content.width,
                EXTERNAL_TOOL_ROW,
            )
        };
        let draft = self.ui.external_tool.as_ref();
        let specs =
            draft.and_then(
                |draft| match &self.scripts.tool_infos().nth(draft.index)?.kind {
                    ScriptToolKind::Parameterized(specs) => Some(specs),
                    _ => None,
                },
            );
        let expanded = draft.map_or(tools..tools, |draft| {
            draft.index + 1..draft.index + 2 + draft.values.len()
        });
        let total = tools + expanded.len();
        let end = (start + capacity).min(total);
        let card_start = expanded.start.max(start);
        let card_end = expanded.end.min(end);
        if card_start < card_end {
            let card = row(card_start);
            frame.card_section(Rect::new(
                card.x,
                card.y,
                card.width,
                (card_end - card_start) as f32 * EXTERNAL_TOOL_ROW,
            ));
        }
        let enabled = self.can_run_external_tool();
        for index in start..end {
            let row = row(index);
            if expanded.contains(&index)
                && let Some(draft) = draft
            {
                let param = index - expanded.start;
                if param == draft.values.len() {
                    frame.button(
                        Rect::new(row.right() - 152., row.y + 10., 140., 40.),
                        Action::RunExternalTool(draft.index),
                        Text::RunExternalTool.get(locale),
                        tokens::FONT_BUTTON,
                        enabled,
                        false,
                    );
                } else if let Some(spec) = specs.and_then(|specs| specs.get(param))
                    && let Ok(field) = u16::try_from(param)
                {
                    let entry = labeled_rect(frame, row.inset(10.), &spec.label);
                    self.draw_left_field(
                        frame,
                        entry,
                        TextField::ExternalToolParam(field),
                        &draft.values[param],
                        true,
                    );
                }
                continue;
            }

            let tool_index = if index >= expanded.end {
                index - expanded.len()
            } else {
                index
            };
            let tool = self.scripts.tool_infos().nth(tool_index).unwrap();
            let parameterized = matches!(tool.kind, ScriptToolKind::Parameterized(_));
            let selected = draft.is_some_and(|draft| draft.index == tool_index);
            if parameterized {
                frame.tool_button(
                    row.inset(2.),
                    Action::SelectExternalTool(tool_index),
                    selected,
                    true,
                );
            } else {
                frame.button(
                    Rect::new(row.right() - 152., row.y + 10., 140., 40.),
                    Action::RunExternalTool(tool_index),
                    Text::RunExternalTool.get(locale),
                    tokens::FONT_BUTTON,
                    enabled,
                    false,
                );
            }
            let text_width = row.width - if parameterized { 46. } else { 174. };
            frame.strong_text(
                Rect::new(row.x + 12., row.y + 5., text_width, 27.),
                &tool.name,
                tokens::FONT_BODY,
                frame.colors.text,
                Align::Left,
            );
            frame.text(
                Rect::new(row.x + 12., row.y + 31., text_width, 24.),
                &tool.source_name,
                tokens::FONT_CAPTION,
                frame.colors.secondary,
                Align::Left,
            );
            if parameterized {
                frame.text(
                    Rect::new(row.right() - 36., row.y, 24., row.height),
                    if selected { "−" } else { "+" },
                    tokens::FONT_BUTTON,
                    frame.colors.secondary,
                    Align::Center,
                );
            }
        }
    }

    fn draw_agent_mcp(&self, frame: &mut Frame, layout: &Layout) {
        let locale = frame.font_locale;
        let rect = timing_panel(layout, 586.);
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
    }
}

/// Pop-up panels are elevated; docked panes sit in the layout and keep only their stroke.
fn float_panel(frame: &mut Frame, rect: Rect, elevated: bool) {
    frame.side_panel(rect, !elevated);
}

pub(super) fn properties_area(layout: &Layout) -> Rect {
    Rect::new(
        layout.left_rail,
        layout.bar_height,
        layout.bounds.width - layout.left_rail - layout.right_rail,
        layout.bounds.height - 2.0 * layout.bar_height - 8.,
    )
}

pub(super) fn properties_origin(layout: &Layout) -> [f32; 2] {
    [
        layout.left_rail,
        (120. * layout.bounds.width / 1920. + 10.).max(layout.bar_height),
    ]
}

pub(super) fn properties_size(layout: &Layout, rows: usize) -> [f32; 2] {
    [
        Layout::PROPERTIES,
        (tokens::HEADER_HEIGHT + 32. + 52. * rows.max(1) as f32).min(
            (properties_area(layout).height / Preferences::PROPERTIES_SCALE[0])
                .max(tokens::HEADER_HEIGHT),
        ),
    ]
}

pub(super) fn properties_max_scale(area: Rect, origin: [f32; 2], size: [f32; 2]) -> f32 {
    let [min, max] = Preferences::PROPERTIES_SCALE;
    ((area.right() - origin[0]) / size[0])
        .min((area.bottom() - origin[1]) / size[1])
        .clamp(min, max)
}

pub(super) fn clamp_properties_origin(
    area: Rect,
    [x, y]: [f32; 2],
    [width, height]: [f32; 2],
    scale: f32,
) -> [f32; 2] {
    [
        x.clamp(area.x, (area.right() - width * scale).max(area.x)),
        y.clamp(area.y, (area.bottom() - height * scale).max(area.y)),
    ]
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

fn timing_top(layout: &Layout) -> f32 {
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

fn external_tool_capacity(panel: Rect) -> usize {
    let reserved = tokens::HEADER_HEIGHT + 14. + tokens::PANEL_PAD + EXTERNAL_TOOL_SUMMARY;
    ((panel.height - reserved) / EXTERNAL_TOOL_ROW) as usize
}

fn timing_list(layout: &Layout, tab: TimingPanelTab) -> Rect {
    let panel = timing_panel(layout, 620.);
    let mut top = panel.y + tokens::HEADER_HEIGHT + 14. + 2. * 54.;
    if tab == TimingPanelTab::SceneControl {
        top += 54.;
    }
    Rect::new(
        panel.x + 22.,
        top,
        panel.width - 44.,
        (panel.bottom() - top - 22.).max(0.),
    )
}

fn timing_capacity(list: Rect) -> usize {
    ((list.height - 12.) / 50.).max(0.) as usize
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

fn fit_dropdown(bounds: Rect, anchor: Rect, count: usize) -> Rect {
    let height = count as f32 * FLYOUT_ROW + FLYOUT_PADDING;
    let y = if anchor.y + height > bounds.bottom() {
        (anchor.y - height - anchor.height).max(bounds.y)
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
    bounds: Rect,
    anchor: Rect,
    labels: &[&str],
    choice: impl Fn(u8) -> Action,
    first: u8,
    selected: Option<usize>,
) {
    if labels.is_empty() {
        return;
    }
    let rect = fit_dropdown(bounds, anchor, labels.len());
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
