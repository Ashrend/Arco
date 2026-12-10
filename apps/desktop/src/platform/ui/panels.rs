use std::time::Instant;

use arco_chart::TimingGroupId;
use arco_editor::{Property, PropertyField, PropertyState, ReselectField};
use arco_presentation::ui::i18n::{self, Text};
use arco_presentation::ui::{
    Action, Align, CUTOFF_SLOPE, CUTOFF_SPRITES, DIFFICULTY_OUTLINES, Elevation, FluentColumn,
    Font, Frame, Layout, Panel, Rect, ScrollKind, SegmentedItem, SettingsPage, Sprite, TextEffect,
    TextField, TimingPanelTab, drawer_rect, song_difficulty_cutoff, tokens,
};
use arco_protocol::AgentPermissionMode;
use arco_script::ScriptToolKind;

use super::input::timing_text;
use super::scene_control;
use super::{
    ViewportWindow,
    motion::{OverlayMotion, scroll_bar, scroll_rows},
};
use crate::platform::edit_panel::property_value;
use crate::project::{Difficulty, Preferences, ProjectMetadata};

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
    pub(super) fn draw_ui_panels(&self, frame: &mut Frame, layout: &Layout, now: Instant) {
        let player = layout.player;
        let opacity = (1. - player).clamp(0., 1.);
        let interactive = !self.ui.playback.player && player < 0.01;
        let left_shift = (layout.left_rail + Layout::PROPERTIES) * player;
        let props = self.chart.document.is_some()
            && (self.preferences.pin_properties
                || (self.ui.menu.is_none()
                    && (!self.chart.editor.selection().is_empty()
                        || self.ui.panel == Some(Panel::Properties))));
        if self.preferences.ui_motion
            && let Some(closing) = &self.ui.closing_panel
        {
            closing.draw(frame, layout, now);
        }
        if props {
            frame.motion_layer([-left_shift, 0.], [0.; 2], 1., opacity, interactive, |f| {
                let amount = if self.ui.panel == Some(Panel::Properties) {
                    self.overlay_amount(OverlayMotion::Utility, self.ui.panel_opened, now)
                } else {
                    0.
                };
                OverlayMotion::Utility.draw(
                    f,
                    layout,
                    if amount > 0. {
                        self.panel_pivot(layout, Panel::Properties)
                    } else {
                        [0.; 2]
                    },
                    amount,
                    false,
                    |f| self.draw_properties(f, layout),
                );
            });
        }
        if let Some(panel) = self.ui.panel.filter(|&panel| panel != Panel::Properties) {
            let motion = OverlayMotion::panel(panel);
            let opening = self.overlay_amount(motion, self.ui.panel_opened, now);
            let (opacity, interactive) = if panel == Panel::Exit {
                (1., true)
            } else {
                (opacity, interactive)
            };
            frame.motion_layer([0.; 2], [0.; 2], 1., opacity, interactive, |frame| {
                if motion == OverlayMotion::Modal {
                    frame.motion_layer([0.; 2], [0.; 2], 1., 1. - opening, true, |frame| {
                        frame.scrim(layout.bounds)
                    });
                }
                motion.draw(
                    frame,
                    layout,
                    self.panel_pivot(layout, panel),
                    opening,
                    false,
                    |frame| self.draw_one_panel(frame, layout, panel, now),
                );
            });
        }
        if self.preferences.ui_motion
            && let Some(closing) = &self.ui.closing_menu
        {
            closing.draw(frame, layout, now);
        }
        if let Some(menu) = self.ui.menu
            && interactive
        {
            let motion = OverlayMotion::Wheel;
            let amount = self.overlay_amount(motion, Some(menu.entered), now);
            motion.draw(frame, layout, menu.origin, amount, false, |frame| {
                self.draw_marking_menu(frame, layout, menu)
            });
        }
        let difficulty_open = self.ui.dropdown == Some(Action::DifficultyOptions);
        let difficulty_closing = if frame.paints() && self.preferences.ui_motion {
            self.difficulty_menu_close_amount(now)
        } else {
            None
        };
        if interactive
            && (difficulty_open || difficulty_closing.is_some())
            && let Some(project) = self
                .chart
                .document
                .as_ref()
                .and_then(|doc| doc.project.as_ref())
        {
            draw_difficulty_menu(
                frame,
                layout,
                project.difficulty,
                &project.metadata,
                self.ui.difficulty_files,
                difficulty_closing,
            );
        }
    }

    pub(super) fn panel_pivot(&self, layout: &Layout, panel: Panel) -> [f32; 2] {
        match panel {
            Panel::Command => {
                let rect = dialogs::command_rect(layout);
                [rect.center()[0], rect.y]
            }
            Panel::Properties => {
                let (origin, scale, height) =
                    self.properties_geometry(layout, self.properties_row_count());
                [
                    origin[0] + Layout::PROPERTIES * scale * 0.5,
                    origin[1] + height * scale * 0.5,
                ]
            }
            _ => layout.bounds.center(),
        }
    }

    pub(super) fn draw_one_panel(
        &self,
        frame: &mut Frame,
        layout: &Layout,
        panel: Panel,
        now: Instant,
    ) {
        match panel {
            Panel::Properties => self.draw_properties(frame, layout),
            Panel::Timing => self.draw_timing(frame, layout),
            Panel::Groups => self.draw_groups(frame, layout),
            Panel::AgentMcp => self.draw_agent_mcp(frame, layout),
            Panel::ExternalTools => self.draw_external_tools(frame, layout),
            panel => self.draw_dialog(frame, layout, panel, now),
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
            frame.shadow(panel, Elevation::Flyout);
            frame.acrylic(panel);
            frame.block(panel);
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
                    Curve => self.draw_choices(
                        frame,
                        local_bounds,
                        anchor,
                        &CURVES,
                        |i| Action::PropertyChoice(field, i),
                        CURVES.iter().position(|choice| *choice == value),
                    ),
                    Color => {
                        let colors = ARC_COLORS.map(|name| name.get(locale));
                        self.draw_choices(
                            frame,
                            local_bounds,
                            anchor,
                            &colors,
                            |i| Action::PropertyChoice(field, i),
                            colors.iter().position(|choice| *choice == value),
                        );
                    }
                    Void => self.draw_choices(
                        frame,
                        local_bounds,
                        anchor,
                        &[Text::Solid.get(locale), Text::Trace.get(locale)],
                        |i| Action::PropertyChoice(field, i),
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
        let rect = timing_panel(layout);
        let content = frame.drawer_side(rect, Text::TimingEditor.get(locale), false);
        let x = content.x;
        let inner_w = content.width;
        let group = self.chart.editor.group();
        let enabled = self.chart.document.is_some()
            && !self.chart.is_playing()
            && !self.chart.editor.has_operation();
        let refresh = Rect::new(rect.right() - 106., rect.y + 13., 40., 40.);
        frame.icon(refresh, Action::RefreshTiming, Sprite::Refresh, false);
        let tabs = rect.y + tokens::HEADER_HEIGHT + 14.;
        let scene = self.ui.timing_tab == TimingPanelTab::SceneControl;
        frame.segmented_control(
            Rect::new(x, tabs, inner_w, 42.),
            &[
                SegmentedItem::new(
                    Action::TimingTab(TimingPanelTab::Timing),
                    Text::TimingTab.get(locale),
                    !scene,
                ),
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
            self.draw_choices(
                frame,
                layout.bounds,
                below(options),
                &scene_control::TYPES.map(|(name, _)| name),
                Action::SceneControlChoice,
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
        let field_w = list.width - 140.;
        let x = list.x + 10.;
        let inset = list.inset(8.);
        let list = Rect::new(inset.x, inset.y, inset.width - 18., inset.height);
        let scroll = self.ui.scroll(ScrollKind::Panel);
        scroll_rows(
            frame,
            list,
            ScrollKind::Panel,
            scroll,
            len,
            50.,
            |frame, item, y| {
                let (field, text, remove, clone, removable) = row(frame, item);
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
            },
        );
        scroll_bar(frame, list, Action::PanelScroll, scroll, len as f32 * 50.);
    }

    fn draw_groups(&self, frame: &mut Frame, layout: &Layout) {
        let locale = frame.font_locale;
        let rect = timing_panel(layout);
        let content = frame.drawer_side(rect, Text::ActiveGroup.get(locale), false);
        let x = content.x;
        let enabled = self.chart.document.is_some()
            && !self.chart.is_playing()
            && !self.chart.editor.has_operation();
        let groups = self.enabled_groups();
        let list_h = (content.height - 56.).max(0.);
        let list = Rect::new(content.x, content.y, content.width - 20., list_h);
        let scroll = self.ui.scroll(ScrollKind::Panel);
        scroll_rows(
            frame,
            list,
            ScrollKind::Panel,
            scroll,
            groups.len(),
            50.,
            |frame, row, y| {
                let (id, label) = &groups[row];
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
                        Rect::new(x + 106., y, list.width - 158., 42.),
                        TextField::GroupAttributes(id),
                        value,
                        enabled,
                    );
                    frame.button(
                        Rect::new(list.right() - 42., y, 42., 42.),
                        Action::RemoveGroup(id),
                        "−",
                        24.,
                        enabled,
                        false,
                    );
                }
            },
        );
        scroll_bar(
            frame,
            list,
            Action::PanelScroll,
            scroll,
            groups.len() as f32 * 50.,
        );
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
        let anchor = rect;
        let rect = fit_dropdown(bounds, anchor, groups.len().min(7));
        let property_group = property.then(|| self.chart.editor.property(PropertyField::Group));
        frame.flyout_layer(rect, anchor.y, |frame| {
            let rows = Rect::new(
                rect.x,
                rect.y + FLYOUT_PADDING * 0.5,
                rect.width,
                rect.height - FLYOUT_PADDING,
            );
            scroll_rows(
                frame,
                rows,
                ScrollKind::Options,
                self.ui.scroll(ScrollKind::Options),
                groups.len(),
                FLYOUT_ROW,
                |frame, i, y| {
                    let (id, label) = &groups[i];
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
                    frame.menu_item(
                        Rect::new(rect.x + 3., y, rect.width - 6., FLYOUT_ROW - 1.),
                        action,
                        label,
                        selected,
                    );
                },
            );
        });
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

    fn draw_external_tools(&self, frame: &mut Frame, layout: &Layout) {
        let locale = frame.font_locale;
        let rect = timing_panel(layout);
        let content = frame.drawer_side(rect, Text::ExternalTools.get(locale), false);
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
        let list = Rect::new(
            content.x,
            list_y,
            content.width - 20.,
            (content.bottom() - list_y).max(0.),
        );
        let enabled = self.can_run_external_tool();
        let scroll = self.ui.scroll(ScrollKind::Panel);
        scroll_rows(
            frame,
            list,
            ScrollKind::Panel,
            scroll,
            total,
            EXTERNAL_TOOL_ROW,
            |frame, index, y| {
                let row = Rect::new(content.x, y, list.width, EXTERNAL_TOOL_ROW);
                if expanded.contains(&index)
                    && let Some(draft) = draft
                {
                    frame.card_section(row.inset(1.5));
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
                    return;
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
            },
        );
        scroll_bar(
            frame,
            list,
            Action::PanelScroll,
            scroll,
            total as f32 * EXTERNAL_TOOL_ROW,
        );
    }

    fn draw_agent_mcp(&self, frame: &mut Frame, layout: &Layout) {
        let locale = frame.font_locale;
        let rect = timing_panel(layout);
        let content = frame.drawer_side(rect, Text::AiMcp.get(locale), false);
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
        let mut inner = frame.colors.control;
        inner[3] = 224;
        frame.surface_fill(status_card, inner);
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
                |s| i18n::steps(locale, s.label(), s.operation_count()),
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

pub(super) fn timing_top(layout: &Layout) -> f32 {
    layout.bounds.width * (346. / 1920.) + 10.
}

pub(super) fn timing_panel(layout: &Layout) -> Rect {
    drawer_rect(layout, 460., timing_top(layout), false)
}

pub(super) fn songlist_drawer(layout: &Layout) -> Rect {
    let width =
        (layout.bounds.width - layout.left_rail - layout.right_rail - 40.).clamp(460., 660.);
    drawer_rect(layout, width, timing_top(layout), false)
}

fn timing_list(layout: &Layout, tab: TimingPanelTab) -> Rect {
    let panel = timing_panel(layout);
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

fn draw_difficulty_menu(
    frame: &mut Frame,
    layout: &Layout,
    selected: Difficulty,
    metadata: &ProjectMetadata,
    files: [bool; Difficulty::COUNT],
    closing: Option<f32>,
) {
    let cutoff = song_difficulty_cutoff(layout);
    let scale = cutoff.height / (49.0 * 0.67 * 1.5);
    let row_h = (cutoff.height * 0.86).max(32.0 * scale);
    let gap = 2.0 * scale;
    let right = cutoff.right();
    let top = cutoff.bottom();
    let pad = 3.0 * scale;
    let back_h = Difficulty::COUNT as f32 * (row_h + gap) + 2.0 * scale;
    let back_x = cutoff.x - pad - back_h * CUTOFF_SLOPE;
    let back = Rect::new(back_x, top, right - back_x, back_h);
    let left = back.x - 12.0 * scale;
    let clip = Rect::new(left, top, right - left, back_h).intersect(layout.bounds);
    let backing = [20, 16, 30, 255];
    let m = closing.unwrap_or(frame.dropdown_motion);

    frame.clip_layer(clip, |frame| {
        frame.motion_layer(
            [12.0 * scale * m, -14.0 * scale * m],
            [0.; 2],
            1.,
            1. - m,
            closing.is_none(),
            |frame| {
                if frame.paints() {
                    let shadow = Rect::new(
                        back.x - 2.0 * scale,
                        back.y + 3.0 * scale,
                        back.width + 2.0 * scale,
                        back.height,
                    );
                    draw_difficulty_ribbon(frame, shadow, Sprite::CutoffMask, [12, 8, 22, 130]);
                    draw_difficulty_ribbon(frame, back, Sprite::CutoffMask, backing);
                }
                for (index, exists) in files.into_iter().enumerate() {
                    let difficulty = Difficulty::new(index).unwrap();
                    let y_top = top + gap + index as f32 * (row_h + gap);
                    let x_top = cutoff.x - (y_top - top) * CUTOFF_SLOPE;
                    let x_bot = x_top - row_h * CUTOFF_SLOPE;
                    let hit_x = x_bot + row_h * (0.5 * CUTOFF_SLOPE);
                    let hit = Rect::new(hit_x, y_top, right - hit_x, row_h);
                    let action = Action::Difficulty(index as u8);
                    frame.region(hit, action);
                    if !frame.paints() {
                        continue;
                    }

                    let active = difficulty == selected;
                    let hover = frame.hover_amount(hit, action);
                    let pull = 8.0 * scale * hover;
                    let row = Rect::new(x_bot - pull, y_top, right - (x_bot - pull), row_h);
                    let tint = if exists || active {
                        [255; 4]
                    } else {
                        let luma = (176. + 60. * hover).round() as u8;
                        let blue = (188. + 56. * hover).round() as u8;
                        [luma, luma, blue, 255]
                    };
                    draw_difficulty_ribbon(frame, row, Sprite::CutoffMask, backing);
                    draw_difficulty_ribbon(frame, row, CUTOFF_SPRITES[index], tint);

                    if active || hover > 0. {
                        let inset = 5.0 * scale;
                        let margin = 6.0 * scale;
                        let [width, alpha] = if active {
                            [3., 235.]
                        } else {
                            [2.2, 175. * hover]
                        };
                        frame.line(
                            [x_top - pull - inset * CUTOFF_SLOPE + margin, y_top + inset],
                            [row.x + inset * CUTOFF_SLOPE + margin, row.bottom() - inset],
                            width * scale,
                            [255, 255, 255, alpha.round() as u8],
                        );
                    }

                    let text_left = cutoff.x + 26.0 * scale - pull;
                    let text_right = right - 30.0 * scale;
                    if active {
                        let d = 11.0 * scale;
                        let diamond = Rect::new(
                            text_left - 9.0 * scale - d * 0.5,
                            row.center()[1] - d * 0.5,
                            d,
                            d,
                        );
                        let shadow = Rect::new(diamond.x, diamond.y + scale, d, d);
                        frame.tint(shadow, Sprite::Diamond, [18, 12, 28, 150]);
                        frame.tint(diamond, Sprite::Diamond, [255; 4]);
                    }
                    let rating = metadata.difficulty_rating_display(difficulty);
                    let label = if rating.trim().is_empty() {
                        difficulty.label()
                    } else {
                        rating.as_ref()
                    };
                    let outline = TextEffect::Outline {
                        color: DIFFICULTY_OUTLINES[index],
                        radius: 1.4 * scale,
                    };
                    frame.hud_label_fitted(
                        Rect::new(text_left, y_top, text_right - text_left, row_h),
                        label,
                        23.0 * scale,
                        [255; 4],
                        outline,
                        Align::Center,
                        Font::SkinSemibold,
                    );
                    if !exists {
                        frame.hud_label_fitted(
                            Rect::new(text_right, y_top, 21.0 * scale, row_h),
                            "+",
                            17.0 * scale,
                            [255, 255, 255, 220],
                            outline,
                            Align::Center,
                            Font::SkinSemibold,
                        );
                    }
                }
            },
        );
    });
}

fn draw_difficulty_ribbon(frame: &mut Frame, row: Rect, sprite: Sprite, tint: [u8; 4]) {
    const CAP_U: f32 = 60.0 / 226.0;
    let cap_w = row.height * (60.0 / 49.0);
    let seam = row.x + cap_w;
    frame.image_clipped(
        Rect::new(row.x, row.y, cap_w, row.height),
        sprite,
        tint,
        [0., 0., CAP_U, 1.],
    );
    frame.image_clipped(
        Rect::new(seam, row.y, (row.right() - seam).max(0.), row.height),
        sprite,
        tint,
        [CAP_U, 0., 1., 1.],
    );
}

pub(super) fn below(rect: Rect) -> Rect {
    Rect::new(rect.x, rect.bottom(), rect.width, FLYOUT_ROW)
}

pub(super) fn fit_dropdown(bounds: Rect, anchor: Rect, count: usize) -> Rect {
    let height = count as f32 * FLYOUT_ROW + FLYOUT_PADDING;
    let y = if anchor.y + height > bounds.bottom() {
        (anchor.y - height - anchor.height).max(bounds.y)
    } else {
        anchor.y
    };
    Rect::new(anchor.x, y, anchor.width, height)
}

pub(super) fn dropdown_row(rect: Rect, index: usize) -> Rect {
    Rect::new(
        rect.x + 3.,
        rect.y + FLYOUT_PADDING * 0.5 + index as f32 * FLYOUT_ROW,
        rect.width - 6.,
        FLYOUT_ROW - 1.,
    )
}

impl ViewportWindow {
    fn draw_choices(
        &self,
        frame: &mut Frame,
        bounds: Rect,
        anchor: Rect,
        labels: &[&str],
        choice: impl Fn(u8) -> Action,
        selected: Option<usize>,
    ) {
        if labels.is_empty() {
            return;
        }
        let rect = fit_dropdown(bounds, anchor, labels.len().min(8));
        frame.flyout_layer(rect, anchor.y, |frame| {
            let rows = Rect::new(rect.x + 3., rect.y + 4., rect.width - 23., rect.height - 8.);
            let scroll = self.ui.scroll(ScrollKind::Options);
            scroll_rows(
                frame,
                rows,
                ScrollKind::Options,
                scroll,
                labels.len(),
                FLYOUT_ROW,
                |frame, index, y| {
                    frame.menu_item(
                        Rect::new(rows.x, y, rows.width, FLYOUT_ROW - 1.),
                        choice(index as u8),
                        labels[index],
                        selected == Some(index),
                    );
                },
            );
            scroll_bar(
                frame,
                rows,
                Action::SettingsOptionsScroll,
                scroll,
                labels.len() as f32 * FLYOUT_ROW,
            );
        });
    }
}

pub(super) fn resolution(index: u8) -> Option<&'static str> {
    RESOLUTIONS.get(index as usize).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use arco_presentation::ui::Paint;

    #[test]
    fn difficulty_menu_anchors_below_the_ribbon_and_routes_all_five_choices() {
        let layout = Layout::new([1024, 768], 0.).unwrap();
        let cutoff = song_difficulty_cutoff(&layout);
        let scale = cutoff.height / (49.0 * 0.67 * 1.5);
        let row_h = cutoff.height * 0.86;
        let gap = 2.0 * scale;
        let cap_w = row_h * 60.0 / 49.0;
        let cap_u = 60.0 / 226.0;
        let mut frame = Frame::new(None, None);
        frame.hover = Some([(Some(Action::Difficulty(0)), 1.), (None, 0.)]);
        let mut metadata = ProjectMetadata::default();
        let blank = metadata.difficulties[2].get_or_insert_with(Default::default);
        blank.rating = Some("  ".into());
        blank.rating_explicit = Some(true);
        draw_difficulty_menu(
            &mut frame,
            &layout,
            Difficulty::FUTURE,
            &metadata,
            [false, true, false, false, false],
            None,
        );
        let near = |a: f32, b: f32| (a - b).abs() < 0.001;
        let back_h = Difficulty::COUNT as f32 * (row_h + gap) + 2.0 * scale;
        let back_x = cutoff.x - 3.0 * scale - back_h * CUTOFF_SLOPE;
        assert!(matches!(frame.paint.first(), Some(Paint::Clip(Some(rect)))
            if near(rect.y, cutoff.bottom()) && near(rect.x, back_x - 12.0 * scale)));

        let pieces: Vec<_> = frame
            .paint
            .iter()
            .filter_map(|paint| match paint {
                Paint::ImageClipped {
                    rect,
                    sprite,
                    color,
                    uv,
                } => Some((*rect, *sprite, *color, *uv)),
                _ => None,
            })
            .collect();
        assert_eq!(pieces.len(), 4 + 4 * Difficulty::COUNT);
        let backing = [20, 16, 30, 255];
        for (rect, sprite, color, _) in &pieces[..2] {
            assert_eq!((*sprite, *color), (Sprite::CutoffMask, [12, 8, 22, 130]));
            assert!(near(rect.y, cutoff.bottom() + 3.0 * scale));
        }
        let back_cap = pieces[2].0;
        let back_body = pieces[3].0;
        for (rect, sprite, color, _) in &pieces[2..4] {
            assert_eq!((*sprite, *color), (Sprite::CutoffMask, backing));
            assert!(near(rect.y, cutoff.bottom()) && near(rect.height, back_h));
        }
        assert!(near(back_cap.x, back_x) && near(back_cap.right(), back_body.x));
        assert!(near(back_body.right(), cutoff.right()));

        let diamonds: Vec<_> = frame
            .paint
            .iter()
            .filter_map(|paint| match paint {
                Paint::Image {
                    rect,
                    sprite: Sprite::Diamond,
                    color,
                } => Some((*rect, *color)),
                _ => None,
            })
            .collect();
        let [(shadow, shadow_color), (diamond, diamond_color)] = diamonds.as_slice() else {
            panic!("expected a shadow and a solid diamond on the selected row");
        };
        assert_eq!(
            (*shadow_color, *diamond_color),
            ([18, 12, 28, 150], [255; 4])
        );
        assert!(near(diamond.width, 11.0 * scale) && near(diamond.height, 11.0 * scale));
        assert!(near(diamond.center()[0], cutoff.x + 17.0 * scale));
        assert!(near(
            diamond.center()[1],
            cutoff.bottom() + gap + 2.0 * (row_h + gap) + row_h * 0.5
        ));
        assert!(near(shadow.x, diamond.x) && near(shadow.y, diamond.y + scale));

        let lines: Vec<_> = frame
            .paint
            .iter()
            .filter_map(|paint| match paint {
                Paint::Line {
                    from,
                    to,
                    width,
                    color,
                } => Some((*from, *to, *width, *color)),
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 2);
        let inset = 5.0 * scale;
        let margin = 6.0 * scale;
        for ((from, to, width, color), (index, pull, expected_width, expected_alpha)) in
            lines.into_iter().zip([
                (0usize, 8.0 * scale, 2.2 * scale, 175u8),
                (2usize, 0.0, 3.0 * scale, 235u8),
            ])
        {
            let y = cutoff.bottom() + gap + index as f32 * (row_h + gap);
            let x_top = cutoff.x - (y - cutoff.bottom()) * CUTOFF_SLOPE;
            let x_bot = x_top - row_h * CUTOFF_SLOPE;
            assert!(near(from[1], y + inset) && near(to[1], y + row_h - inset));
            assert!(near(from[0], x_top - pull - inset * CUTOFF_SLOPE + margin));
            assert!(near(to[0], x_bot - pull + inset * CUTOFF_SLOPE + margin));
            assert!(near((from[0] - to[0]) / (to[1] - from[1]), CUTOFF_SLOPE));
            assert!(near(width, expected_width) && color == [255, 255, 255, expected_alpha]);
        }

        let mut previous_bottom = cutoff.bottom();
        let mut previous_left = cutoff.x;
        for (index, sprite) in CUTOFF_SPRITES.into_iter().enumerate() {
            let y = cutoff.bottom() + gap + index as f32 * (row_h + gap);
            let x_bot = cutoff.x - (y + row_h - cutoff.bottom()) * CUTOFF_SLOPE;
            let x = x_bot - if index == 0 { 8.0 * scale } else { 0. };
            let tint = match index {
                0 => [236, 236, 244, 255],
                1 | 2 => [255; 4],
                _ => [176, 176, 188, 255],
            };
            let start = 4 + 4 * index;
            let (cap, cap_sprite, cap_color, left_uv) = pieces[start + 2];
            let (body, body_sprite, body_color, right_uv) = pieces[start + 3];
            assert_eq!((cap_sprite, cap_color), (sprite, tint));
            assert_eq!((body_sprite, body_color), (sprite, tint));
            assert_eq!(left_uv, [0., 0., cap_u, 1.]);
            assert_eq!(right_uv, [cap_u, 0., 1., 1.]);
            assert_eq!(pieces[start], (cap, Sprite::CutoffMask, backing, left_uv));
            assert_eq!(
                pieces[start + 1],
                (body, Sprite::CutoffMask, backing, right_uv)
            );
            assert!(near(cap.x, x) && near(cap.width, cap_w));
            assert!(near(cap.right(), body.x) && near(body.right(), cutoff.right()));
            for piece in [cap, body] {
                assert!(near(piece.y, y) && near(piece.height, row_h));
            }
            let label = Difficulty::new(index).unwrap().label();
            assert!(frame.paint.iter().any(|paint| matches!(
                paint, Paint::HudLabel {
                    rect, value, size, color: [255, 255, 255, 255],
                    font: Font::SkinSemibold, effect: TextEffect::Outline { color, radius },
                    compress: true, ..
                } if value == label && near(rect.y, y) && near(*size, 23.0 * scale)
                    && *color == DIFFICULTY_OUTLINES[index] && near(*radius, 1.4 * scale)
            )));
            let action = Action::Difficulty(index as u8);
            let row = frame.control_rect(action).expect("difficulty hit region");
            assert!(
                near(row.x, x_bot + row_h * (0.5 * CUTOFF_SLOPE))
                    && near(row.right(), cutoff.right())
            );
            assert!(near(row.y, y) && near(row.height, row_h));
            assert!(row.y > previous_bottom && row.x < previous_left);
            assert_eq!(
                frame.hit(row.center()).and_then(|hit| hit.action),
                Some(action)
            );
            previous_bottom = row.bottom();
            previous_left = row.x;
        }
    }
}
