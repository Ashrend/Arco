use std::time::Instant;

use arco_chart::TimingGroupId;
use arco_editor::{Property, PropertyField, PropertyState, ReselectField};
use arco_presentation::ui::i18n::{self, Text};
use arco_presentation::ui::{
    Action, Align, Color, EditMark, Elevation, FluentColumn, Font, Frame, Layout, Paint, Panel,
    Rect, ScrollKind, SegmentedItem, SettingsPage, Sprite, TextField, TimingPanelTab, drawer_rect,
    song_cover_rect, song_difficulty_cutoff, tokens,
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
    pub(super) fn properties_visible(&self) -> bool {
        self.chart.document.is_some()
            && (self.preferences.pin_properties
                || (self.ui.menu.is_none()
                    && (!self.chart.editor.selection().is_empty()
                        || self.ui.panel == Some(Panel::Properties))))
    }

    pub(super) fn draw_ui_panels(
        &self,
        frame: &mut Frame,
        layout: &Layout,
        now: Instant,
        properties_paint: Option<&mut Option<super::PropertiesPaintRange>>,
    ) {
        let player = layout.player;
        let opacity = (1. - player).clamp(0., 1.);
        let interactive = !self.ui.playback.player && player < 0.01;
        let left_shift = (layout.left_rail + Layout::PROPERTIES) * player;
        if self.properties_visible() {
            let start = frame.paint.len();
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
            if self.preferences.ui_motion
                && interactive
                && let Some(snapshot) = properties_paint
            {
                *snapshot = Some(super::PropertiesPaintRange {
                    center: self.panel_pivot(layout, Panel::Properties),
                    range: start..frame.paint.len(),
                });
            }
        } else if self.preferences.ui_motion
            && let Some(closing) = &self.ui.closing_properties
        {
            closing.draw(frame, layout);
        }
        if self.preferences.ui_motion
            && let Some((_, closing)) = &self.ui.closing_panel
        {
            closing.draw(frame, layout);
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
                        frame.scrim(layout.bounds);
                        frame.region(layout.bounds, Action::DismissPanel);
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
            closing.draw(frame, layout);
        }
        if let Some(menu) = self.ui.menu
            && interactive
        {
            let motion = OverlayMotion::Wheel;
            let amount = self.overlay_amount(motion, Some(menu.entered), now);
            motion.draw(frame, layout, menu.origin, amount, false, |frame| {
                self.draw_marking_menu(frame, layout, menu);
            });
        }
        if interactive && self.ui.dropdown == Some(Action::DifficultyOptions) {
            self.draw_active_difficulty_menu(frame, layout);
        }
        if self.preferences.ui_motion
            && let Some((_, closing)) = &self.ui.closing_dropdown
        {
            closing.draw(frame, layout);
        }
    }

    pub(super) fn draw_active_difficulty_menu(&self, frame: &mut Frame, layout: &Layout) {
        if let Some(project) = self
            .chart
            .document
            .as_ref()
            .and_then(|doc| doc.project.as_ref())
        {
            let rating_focus = self.ui_focus_value(TextField::Rating);
            draw_difficulty_menu(
                frame,
                layout,
                project.difficulty,
                &project.metadata,
                self.ui.difficulty_files,
                rating_focus
                    .as_ref()
                    .map(|(text, mark)| (text.as_str(), *mark)),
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

pub(super) fn project_settings_drawer(layout: &Layout) -> Rect {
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

pub(super) fn labeled_rect(frame: &mut Frame, row: Rect, label: &str) -> Rect {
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

const DIFFICULTY_CODES: [&str; Difficulty::COUNT] = ["PST", "PRS", "FTR", "BYD", "ETR"];
// Solid fill, light-theme accent, dark-theme accent.
const DIFFICULTY_COLORS: [[Color; 3]; Difficulty::COUNT] = [
    [
        [45, 143, 176, 255],
        [27, 114, 144, 255],
        [98, 200, 232, 255],
    ],
    [[79, 140, 50, 255], [59, 115, 32, 255], [140, 212, 104, 255]],
    [
        [142, 59, 130, 255],
        [122, 43, 111, 255],
        [216, 132, 206, 255],
    ],
    [[166, 38, 58, 255], [148, 30, 48, 255], [242, 116, 136, 255]],
    [[94, 77, 138, 255], [79, 63, 122, 255], [179, 162, 230, 255]],
];

fn difficulty_menu_geometry(layout: &Layout) -> (Rect, f32) {
    let cutoff = song_difficulty_cutoff(layout);
    let cover = song_cover_rect(layout);
    let bounds = layout.bounds;
    let scale = (bounds.width / 1920.0).min(bounds.height / 1080.0);
    let height = 126.0 * scale;
    let margin = 12.0 * scale;
    let right = bounds.right() - margin;
    let width = (396.0 * scale)
        .min((bounds.width - layout.left_rail - 2.0 * margin).max(260.0 * scale))
        .min(right - bounds.x);
    let x = right - width;
    let gap_below_ribbon = DIFFICULTY_MENU_GAP * scale;
    let mut top = cutoff.bottom() + gap_below_ribbon;
    // The five-card panel can extend left across the jacket, which starts below the seam.
    if x < cover.right() && right > cover.x && top < cover.bottom() {
        top = cover.bottom() + gap_below_ribbon;
    }
    (
        Rect::new(x, top.min(bounds.bottom() - height), width, height),
        scale,
    )
}

const DIFFICULTY_MENU_GAP: f32 = 8.0;

pub(super) fn difficulty_menu_background(layout: &Layout, motion: f32) -> Rect {
    let (mut panel, scale) = difficulty_menu_geometry(layout);
    panel.y -= DIFFICULTY_MENU_GAP * scale * motion;
    panel
}

fn draw_difficulty_menu(
    frame: &mut Frame,
    layout: &Layout,
    selected: Difficulty,
    metadata: &ProjectMetadata,
    files: [bool; Difficulty::COUNT],
    focused: Option<(&str, EditMark)>,
) {
    let (panel, scale) = difficulty_menu_geometry(layout);
    let pad = 10.0 * scale;
    let gap = 6.0 * scale;
    let card_width = (panel.width - 2.0 * pad - 4.0 * gap) / Difficulty::COUNT as f32;
    let card_height = 74.0 * scale;
    let m = frame.dropdown_motion;

    frame.flyout_content(false, |frame| {
        frame.motion_layer(
            [0.0, -DIFFICULTY_MENU_GAP * scale * m],
            [0.0; 2],
            1.0,
            1.0 - m,
            true,
            |frame| {
                frame.flyout(panel);
                let mut preview = selected;
                let dark = frame.colors.surface[0] < 128;
                for (index, exists) in files.into_iter().enumerate() {
                    let action = Action::Difficulty(index as u8);
                    let card = Rect::new(
                        panel.x + pad + index as f32 * (card_width + gap),
                        panel.y + pad,
                        card_width,
                        card_height,
                    );
                    frame.region(card, action);
                    let difficulty = Difficulty::new(index).unwrap();
                    if focused.is_none()
                        && frame.pointer().is_some_and(|point| card.contains(point))
                    {
                        preview = difficulty;
                    }
                    if !frame.paints() {
                        continue;
                    }
                    let hover = frame.hover_amount(card, action);
                    let [solid, light, dark_accent] = DIFFICULTY_COLORS[index];
                    let accent = if dark { dark_accent } else { light };
                    let active = difficulty == selected;
                    let (fill, stroke, code_ink, detail_ink) = if active {
                        (solid, [255, 255, 255, 112], [255; 4], [255; 4])
                    } else {
                        let mut fill = frame.colors.control;
                        let mut stroke = frame.colors.stroke;
                        if !exists {
                            fill[3] = 110;
                            stroke[3] = 100;
                        }
                        if hover > 0.0 {
                            for (channel, tint) in fill[..3].iter_mut().zip(accent) {
                                *channel = (f32::from(*channel) * (1.0 - 0.16 * hover)
                                    + f32::from(tint) * 0.16 * hover)
                                    .round() as u8;
                            }
                            stroke = accent;
                        }
                        let code_ink = if exists || hover > 0.0 {
                            accent
                        } else {
                            frame.colors.secondary
                        };
                        let detail_ink = if exists { frame.colors.text } else { code_ink };
                        (fill, stroke, code_ink, detail_ink)
                    };
                    frame.paint.push(Paint::Surface {
                        rect: card,
                        sprite: Sprite::Control,
                        fill,
                        stroke,
                    });

                    if active {
                        let size = 7.5 * scale;
                        let diamond = Rect::new(
                            card.center()[0] - size * 0.5,
                            card.y + 7.0 * scale,
                            size,
                            size,
                        );
                        frame.tint(diamond, Sprite::Diamond, [255; 4]);
                    } else {
                        let mut band = accent;
                        if !exists {
                            band[3] = (102.0 + 153.0 * hover).round() as u8;
                        }
                        let inset = 4.0 * scale;
                        let strip = Rect::new(
                            card.x + inset,
                            card.y + inset,
                            card.width - 2.0 * inset,
                            3.5 * scale,
                        );
                        frame.tint(strip, Sprite::Thumb, band);
                    }

                    let text_x = card.x + 4.0 * scale;
                    let text_width = card.width - 8.0 * scale;
                    let code = Rect::new(text_x, card.y + 18.0 * scale, text_width, 20.0 * scale);
                    frame.fitted_text(
                        code,
                        DIFFICULTY_CODES[index],
                        13.5 * scale,
                        code_ink,
                        Font::Difficulty,
                    );
                    let detail = Rect::new(text_x, card.y + 39.0 * scale, text_width, 30.0 * scale);
                    let rating = exists.then(|| metadata.difficulty_rating_display(difficulty));
                    let value = rating
                        .as_deref()
                        .and_then(|rating| difficulty_menu_rating(rating, difficulty))
                        .unwrap_or("-");
                    frame.fitted_text(detail, value, 21.0 * scale, detail_ink, Font::Difficulty);
                }

                let status_y = panel.y + pad + card_height + gap;
                let status_x = panel.x + pad;
                let status_width = panel.width - 2.0 * pad;
                frame.fill(
                    Rect::new(status_x, status_y, status_width, scale),
                    frame.colors.stroke,
                );
                let status = Rect::new(status_x, status_y + scale, status_width, 30.0 * scale);
                draw_difficulty_footer(frame, status, scale, selected, preview, metadata, focused);
            },
        )
    });
}

fn draw_difficulty_footer(
    frame: &mut Frame,
    row: Rect,
    scale: f32,
    selected: Difficulty,
    preview: Difficulty,
    metadata: &ProjectMetadata,
    focused: Option<(&str, EditMark)>,
) {
    let index = preview.index();
    let shortcut_width = 58.0 * scale;
    let edit_rect = Rect::new(
        row.x,
        row.y + 2.0 * scale,
        row.width - shortcut_width - 6.0 * scale,
        row.height - 4.0 * scale,
    );
    let action = Action::Edit(TextField::Rating);
    let editing_current = preview == selected;
    if editing_current {
        frame.control(edit_rect, action, true);
    }
    if !frame.paints() {
        return;
    }

    if editing_current {
        let hover = frame.hover_amount(edit_rect, action);
        let mut fill = frame.colors.control;
        fill[3] = (200.0 + 28.0 * hover).round() as u8;
        let stroke = if focused.is_some() {
            frame.colors.accent
        } else {
            std::array::from_fn(|i| {
                let idle = f32::from(frame.colors.stroke[i]);
                let strong = f32::from(frame.colors.strong[i]);
                (idle + (strong - idle) * 0.35 * hover).round() as u8
            })
        };
        frame.paint.push(Paint::Surface {
            rect: edit_rect,
            sprite: Sprite::Control,
            fill,
            stroke,
        });
    }

    let [_, light, dark] = DIFFICULTY_COLORS[index];
    let marker = if frame.colors.surface[0] < 128 {
        dark
    } else {
        light
    };
    let size = 7.0 * scale;
    let diamond = Rect::new(
        edit_rect.x + 8.0 * scale,
        row.center()[1] - size * 0.5,
        size,
        size,
    );
    frame.tint(diamond, Sprite::Diamond, marker);

    let rating = metadata.difficulty_rating_display(preview);
    let text_x = diamond.right() + 7.0 * scale;
    let text_rect = Rect::new(
        text_x,
        edit_rect.y,
        edit_rect.right() - 8.0 * scale - text_x,
        edit_rect.height,
    );
    let (text, color, edit) = if let Some((text, mark)) = focused {
        (text, frame.colors.text, Some(mark))
    } else if rating.trim().is_empty() {
        (preview.label(), frame.colors.secondary, None)
    } else {
        (rating.trim(), frame.colors.text, None)
    };
    frame.paint.push(Paint::Label {
        rect: text_rect,
        value: text.into(),
        size: 16.0 * scale,
        color,
        align: Align::Left,
        font: Font::Difficulty,
        edit,
        fit: edit.is_none(),
    });
    frame.tabular_text(
        Rect::new(
            row.right() - shortcut_width,
            row.y,
            shortcut_width,
            row.height,
        ),
        format!("Ctrl+{index}"),
        12.5 * scale,
        frame.colors.secondary,
        Align::Right,
    );
}

fn difficulty_menu_rating(rating: &str, difficulty: Difficulty) -> Option<&str> {
    let rating = rating.trim();
    if rating.is_empty() {
        return None;
    }
    for prefix in [difficulty.label(), DIFFICULTY_CODES[difficulty.index()]] {
        if let Some((head, rest)) = rating.split_at_checked(prefix.len())
            && head.eq_ignore_ascii_case(prefix)
        {
            if rest.is_empty() {
                return None;
            }
            if rest.starts_with(char::is_whitespace) {
                return Some(rest.trim_start());
            }
        }
    }
    Some(rating)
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
mod difficulty_menu_tests {
    use super::*;
    use arco_presentation::ui::{Palette, SurfaceKind};

    fn near(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 0.001, "{actual} != {expected}");
    }

    #[test]
    fn difficulty_menu_anchors_below_the_ribbon_and_routes_all_five_choices() {
        let mut metadata = ProjectMetadata::default();
        for (index, text) in [(2, "Inscribed 11"), (3, "11+")] {
            metadata.difficulties[index].get_or_insert_default().rating = Some(text.into());
        }
        let files = [false, true, true, true, false];
        let selected = Difficulty::new(3).unwrap();
        for size in [
            [1920, 1080],
            [800, 450],
            [1024, 768],
            [2560, 1080],
            [450, 800],
        ] {
            let layout = Layout::new(size, 0.0).unwrap();
            let cutoff = song_difficulty_cutoff(&layout);
            let cover = song_cover_rect(&layout);
            let scale = (layout.bounds.width / 1920.0).min(layout.bounds.height / 1080.0);
            for (palette, acrylic) in [
                (Palette::LIGHT, [248, 248, 252, 255]),
                (Palette::DARK, [32, 32, 36, 255]),
            ] {
                let mut idle = Frame::new(None, None);
                idle.colors = palette;
                idle.materials = true;
                idle.allow_acrylic = true;
                draw_difficulty_menu(&mut idle, &layout, selected, &metadata, files, None);

                let panel = idle
                    .paint
                    .iter()
                    .find_map(|paint| match paint {
                        Paint::Material {
                            rect,
                            color,
                            kind: SurfaceKind::Acrylic,
                            ..
                        } if *color == acrylic => Some(*rect),
                        _ => None,
                    })
                    .expect("themed acrylic flyout");
                near(panel.y, cutoff.bottom().max(cover.bottom()) + 8.0 * scale);
                near(panel.right(), layout.bounds.right() - 12.0 * scale);
                near(panel.width, 396.0 * scale);
                near(panel.height, 126.0 * scale);
                assert!(panel.x >= layout.left_rail && panel.bottom() <= layout.bounds.bottom());
                assert_eq!(panel.intersect(cover).height, 0.0);
                assert!(idle.paint.iter().any(|paint| matches!(paint,
                    Paint::Shadow { rect, color, blur: 24.0, .. }
                        if *rect == Rect::new(panel.x, panel.y + 6.0, panel.width, panel.height)
                            && *color == palette.shadow_flyout
                )));

                let cards = std::array::from_fn::<_, { Difficulty::COUNT }, _>(|index| {
                    let action = Action::Difficulty(index as u8);
                    let card = idle.control_rect(action).expect("difficulty card");
                    assert_eq!(idle.hit(card.center()).unwrap().action, Some(action));
                    card
                });
                near(cards[0].x, panel.x + 10.0 * scale);
                near(cards[0].y, panel.y + 10.0 * scale);
                near(cards[4].right(), panel.right() - 10.0 * scale);
                for pair in cards.windows(2) {
                    let [left, right] = [pair[0], pair[1]];
                    near(left.y, right.y);
                    near(left.width, right.width);
                    near(left.height, right.height);
                    near(right.x - left.right(), 6.0 * scale);
                    assert_eq!(
                        idle.hit([left.right() + 3.0 * scale, left.center()[1]])
                            .unwrap()
                            .action,
                        None
                    );
                }
                for (index, (card, value)) in cards
                    .into_iter()
                    .zip(["-", "-", "Inscribed 11", "11+", "-"])
                    .enumerate()
                {
                    let [solid, light, dark] = DIFFICULTY_COLORS[index];
                    let accent = if palette.surface[0] < 128 {
                        dark
                    } else {
                        light
                    };
                    let active = index == selected.index();
                    let code_ink = if active {
                        [255; 4]
                    } else if files[index] {
                        accent
                    } else {
                        palette.secondary
                    };
                    let detail_ink = if active {
                        [255; 4]
                    } else if files[index] {
                        palette.text
                    } else {
                        palette.secondary
                    };
                    near(card.height, 74.0 * scale);
                    assert!(idle.paint.iter().any(|paint| matches!(paint,
                        Paint::Label { rect, value, color, size, font: Font::Difficulty, align: Align::Center, .. }
                            if card.contains(rect.center()) && value == DIFFICULTY_CODES[index]
                                && *color == code_ink && *size == 13.5 * scale
                    )));
                    assert!(idle.paint.iter().any(|paint| matches!(paint,
                        Paint::Label { rect, value: text, color, size, font: Font::Difficulty, fit: true, align: Align::Center, .. }
                            if card.contains(rect.center()) && text == value
                                && *color == detail_ink && *size == 21.0 * scale
                    )));
                    if active {
                        assert!(idle.paint.iter().any(|paint| matches!(paint,
                            Paint::Surface { rect, sprite: Sprite::Control, fill, .. }
                                if *rect == card && *fill == solid
                        )));
                    } else {
                        let mut band = accent;
                        band[3] = if files[index] { 255 } else { 102 };
                        assert!(idle.paint.iter().any(|paint| matches!(paint,
                            Paint::Image { rect, sprite: Sprite::Thumb, color }
                                if card.contains(rect.center()) && *color == band
                                    && (rect.height - 3.5 * scale).abs() < 0.001
                        )));
                    }
                }
                let diamonds = idle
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
                    .collect::<Vec<_>>();
                let [(diamond, color), (marker, marker_color)] = diamonds.as_slice() else {
                    panic!("expected a selection diamond and a rating marker");
                };
                assert_eq!(*color, [255; 4]);
                near(diamond.width, 7.5 * scale);
                near(diamond.center()[0], cards[selected.index()].center()[0]);
                assert!(cards[selected.index()].contains(diamond.center()));
                let action = Action::Edit(TextField::Rating);
                let edit_rect = idle.control_rect(action).unwrap();
                assert_eq!(idle.hit(edit_rect.center()).unwrap().action, Some(action));
                near(marker.width, 7.0 * scale);
                assert!(edit_rect.contains(marker.center()));
                assert_eq!(
                    *marker_color,
                    DIFFICULTY_COLORS[selected.index()]
                        [if palette.surface[0] < 128 { 2 } else { 1 }]
                );
                assert!(idle.paint.iter().any(|paint| matches!(paint,
                    Paint::Surface { rect, fill, stroke, .. }
                        if *rect == edit_rect && fill[3] < 255 && *stroke == palette.stroke
                )));
                assert_status(&idle, palette, "Beyond 11+", "Ctrl+3");

                let mut hovered = Frame::new(Some(cards[0].center()), None);
                hovered.colors = palette;
                draw_difficulty_menu(&mut hovered, &layout, selected, &metadata, files, None);
                let [_, light, dark] = DIFFICULTY_COLORS[0];
                let accent = if palette.surface[0] < 128 {
                    dark
                } else {
                    light
                };
                assert!(hovered.paint.iter().any(|paint| matches!(paint,
                    Paint::Surface { rect, sprite: Sprite::Control, fill, stroke }
                        if *rect == cards[0] && *stroke == accent && fill[..3] != palette.control[..3]
                )));
                assert!(hovered.paint.iter().any(|paint| matches!(paint,
                    Paint::Label { rect, value, color, .. }
                        if cards[0].contains(rect.center()) && value == "-" && *color == accent
                )));
                assert!(hovered.control_rect(action).is_none());
                assert_status(&hovered, palette, "Past", "Ctrl+0");
            }
        }
    }

    fn assert_status(frame: &Frame, palette: Palette, status: &str, shortcut: &str) {
        assert!(frame.paint.iter().any(|paint| matches!(paint,
            Paint::Label { value, color, align: Align::Left, font: Font::Difficulty, edit: None, .. }
                if value == status && *color == palette.text
        )));
        assert!(frame.paint.iter().any(|paint| matches!(paint,
            Paint::Label { value, color, align: Align::Right, font: Font::Tabular, .. }
                if value == shortcut && *color == palette.secondary
        )));
    }

    #[test]
    fn difficulty_footer_keeps_the_current_rating_during_ime_preedit_and_card_hover() {
        let layout = Layout::new([800, 450], 0.0).unwrap();
        let mut metadata = ProjectMetadata::default();
        let current = Difficulty::new(3).unwrap();
        metadata.difficulties[current.index()]
            .get_or_insert_default()
            .rating = Some(String::new());
        metadata.difficulties[2].get_or_insert_default().rating = Some("10".into());
        let files = [false, false, true, true, false];
        let mut idle = Frame::new(None, None);
        draw_difficulty_menu(&mut idle, &layout, current, &metadata, files, None);
        let action = Action::Edit(TextField::Rating);
        let edit_rect = idle.control_rect(action).unwrap();
        assert!(idle.paint.iter().any(|paint| matches!(paint,
            Paint::Label { rect, value, color, font: Font::Difficulty, edit: None, .. }
                if edit_rect.contains(rect.center()) && value == "Beyond" && *color == idle.colors.secondary
        )));
        let future = idle.control_rect(Action::Difficulty(2)).unwrap();
        let mut hovered = Frame::new(Some(future.center()), None);
        draw_difficulty_menu(&mut hovered, &layout, current, &metadata, files, None);
        assert_status(&hovered, hovered.colors, "Future 10", "Ctrl+2");

        let mark = EditMark {
            field: TextField::Rating,
            cursor: 2,
            selection: [0, 2],
            preedit: true,
        };
        let mut focused = Frame::new(Some(future.center()), None);
        draw_difficulty_menu(
            &mut focused,
            &layout,
            current,
            &metadata,
            files,
            Some(("難度", mark)),
        );
        assert_eq!(focused.control_rect(action), Some(edit_rect));
        assert!(focused.paint.iter().any(|paint| matches!(paint,
            Paint::Surface { rect, stroke, .. } if *rect == edit_rect && *stroke == focused.colors.accent
        )));
        assert!(focused.paint.iter().any(|paint| matches!(paint,
            Paint::Label { rect, value, align: Align::Left, font: Font::Difficulty, edit: Some(edit), fit: false, .. }
                if edit_rect.contains(rect.center()) && value == "難度"
                    && edit.cursor == mark.cursor && edit.selection == mark.selection && edit.preedit
        )));
        assert!(focused.paint.iter().any(|paint| matches!(paint,
            Paint::Label { value, font: Font::Tabular, .. } if value == "Ctrl+3"
        )));
    }

    #[test]
    fn difficulty_flyout_slides_up_and_stops_accepting_input_when_closing() {
        let layout = Layout::new([800, 450], 0.0).unwrap();
        let metadata = ProjectMetadata::default();
        let files = [true; Difficulty::COUNT];
        let current = Difficulty::FUTURE;
        let mut open = Frame::new(None, None);
        draw_difficulty_menu(&mut open, &layout, current, &metadata, files, None);

        let action = Action::Difficulty(0);
        let card = open.control_rect(action).unwrap();
        let mut entering = Frame::hits_only(None, None);
        entering.dropdown_motion = 0.5;
        draw_difficulty_menu(&mut entering, &layout, current, &metadata, files, None);
        let moved = entering.control_rect(action).unwrap();
        near(moved.x, card.x);
        near(moved.y, card.y - 4.0);
        assert_eq!(entering.hit(moved.center()).unwrap().action, Some(action));
        let surface = difficulty_menu_background(&layout, entering.dropdown_motion);
        assert_eq!(
            entering
                .hit([surface.x + 1.0, surface.y + 1.0])
                .unwrap()
                .rect,
            surface
        );
        assert!(entering.paint.is_empty());

        let mut capture = Frame::flyout_snapshot();
        capture.materials = true;
        capture.allow_acrylic = true;
        draw_difficulty_menu(&mut capture, &layout, current, &metadata, files, None);
        let (above, paint) = capture.into_flyout_snapshot().unwrap();
        assert!(!above);
        let now = Instant::now();
        let mut snapshot = super::super::motion::ClosingOverlay::new(
            now,
            OverlayMotion::DropdownBelow,
            [0.; 2],
            paint,
        );
        assert!(snapshot.tick(now + std::time::Duration::from_millis(40), true));
        let mut closing = Frame::new(Some(moved.center()), None);
        snapshot.draw(&mut closing, &layout);
        assert!(closing.hit(moved.center()).is_none());
        assert!(closing.paint.iter().any(|paint| matches!(paint,
            Paint::Transform(Some(layer)) if (-6. ..0.).contains(&layer.offset[1])
        )));
        assert!(closing.paint.iter().any(|paint| matches!(
            paint,
            Paint::Material {
                kind: SurfaceKind::Acrylic,
                color: [_, _, _, 1..=254],
                ..
            }
        )));
    }

    #[test]
    fn difficulty_flyout_rating_strips_only_the_matching_difficulty_prefix() {
        let beyond = Difficulty::new(3).unwrap();
        for (input, expected) in [
            ("Beyond", None),
            ("byd", None),
            ("  ", None),
            ("  bEyOnD 11  ", Some("11")),
            ("BYD\t11+", Some("11+")),
            ("BYD11", Some("BYD11")),
            ("11", Some("11")),
            (" Inscribed 11 ", Some("Inscribed 11")),
            ("Future 10+", Some("Future 10+")),
            ("難易度 11", Some("難易度 11")),
        ] {
            assert_eq!(difficulty_menu_rating(input, beyond), expected);
        }
        for (input, expected) in [("Future 10+", "10+"), ("FTR 9", "9")] {
            assert_eq!(
                difficulty_menu_rating(input, Difficulty::FUTURE),
                Some(expected)
            );
        }
    }
}
