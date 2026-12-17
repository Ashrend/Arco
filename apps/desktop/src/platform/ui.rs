use arco_presentation::ui::i18n::{self, Text};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

use arco_chart::{ArcLineType, EventKind};
use arco_editor::{CommandArgs, Editor, ParamSpec, ParamType, Tool};
use arco_presentation::{
    playfield::PlayfieldFrame,
    ui::{
        Action, Align, BottomBarBadge, EditMark, EditorHud, Elevation, Font, Frame, Layout, Paint,
        Panel, Rect, ScrollKind, Sprite, TextEffect, TextField, TimingPanelTab, editor_hud,
    },
};
use winit::keyboard::KeyCode;

use super::{ChartView, ViewportWindow};

mod hotkeys;
mod input;
mod message;
mod motion;
mod panels;
mod project_settings;
pub(super) mod radial;
mod scene_control;
mod songlist;
pub(super) use message::Message;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PendingUnsavedAction {
    Quit,
    SwitchDifficulty(crate::project::Difficulty),
    PickProject,
    OpenPath(std::path::PathBuf),
}

struct PropertiesPaint {
    center: [f32; 2],
    paint: Vec<Paint>,
}
pub(super) struct PropertiesPaintRange {
    center: [f32; 2],
    range: std::ops::Range<usize>,
}

#[derive(Default)]
pub(super) struct UiState {
    panel: Option<Panel>,
    pub(super) pending_unsaved: Option<PendingUnsavedAction>,
    keyboard_focus: Option<Action>,
    settings_transition: Option<Instant>,
    settings_pill_from: f32,
    closing_panel: Option<(Panel, motion::ClosingOverlay)>,
    closing_dropdown: Option<(Action, motion::ClosingOverlay)>,
    closing_message: Option<motion::ClosingOverlay>,
    closing_menu: Option<motion::ClosingOverlay>,
    closing_properties: Option<motion::ClosingOverlay>,
    properties_paint: Option<PropertiesPaint>,
    badge_width: Option<([u16; 2], f32)>,
    dropdown_opened: Option<Instant>,
    scrolls: [motion::SmoothScroll; 4],
    panel_opened: Option<Instant>,
    startup: Option<Instant>,
    button_motion: Option<motion::ButtonMotion>,
    hover_motion: motion::HoverMotion,
    segment_motion: Option<(Action, usize, Instant)>,
    settings_page: arco_presentation::ui::SettingsPage,
    audio_apis: Vec<crate::project::AudioApiChoice>,
    focus: Option<input::TextInput>,
    text_pointer: input::TextPointer,
    clipboard: Option<arboard::Clipboard>,
    pressed: Option<Action>,
    slider: Option<Rect>,
    properties_gesture: Option<input::PropertiesGesture>,
    chart_clock: bool,
    playback: Transition,
    held: Option<HeldPlayback>,
    ignore_held_playback: bool,
    scroll_repeat: Option<hotkeys::ScrollRepeat>,
    dropdown: Option<Action>,
    difficulty_files: [bool; 5],
    external_tool: Option<ExternalToolDraft>,
    timing_tab: TimingPanelTab,
    scene_control_kind: u8,
    skin_choices: Vec<String>,
    skin_backgrounds: Vec<crate::project::BackgroundChoice>,
    skin_search: String,
    menu: Option<MarkingMenu>,
    menu_items: Vec<super::radial_menu::MenuItem>,
    menu_joints: Vec<[f32; 2]>,
    radial: Option<radial::RadialDraft>,
    menu_hover: Option<(Action, Instant)>,
    dynamic_menu_pages: Vec<String>,
    shutter: Option<Shutter>,
    confirm_group: Option<arco_chart::TimingGroupId>,
    exit: bool,
    fault_count: Option<usize>,
    project_settings: Option<Box<project_settings::ProjectSettingsDraft>>,
    rebind: Option<u8>,
    rebind_started: Option<Instant>,
    held_keys: HashSet<KeyCode>,
    last_combo: u64,
    /// The last combo above 0, kept for EditorHud compatibility.
    last_nonzero_combo: u64,
    combo_pulsed: Option<Instant>,
    score_roll: ScoreRoll,
}

struct ExternalToolDraft {
    index: usize,
    values: Vec<String>,
}

impl ExternalToolDraft {
    fn new(index: usize, specs: &[ParamSpec]) -> Self {
        Self {
            index,
            values: specs
                .iter()
                .map(|spec| {
                    spec.default
                        .as_ref()
                        .map_or_else(String::new, radial::show_value)
                })
                .collect(),
        }
    }

    fn args(
        &self,
        locale: arco_presentation::ui::FontLocale,
        specs: &[ParamSpec],
    ) -> crate::project::ProjectResult<CommandArgs> {
        let mut args = CommandArgs::new();
        for (spec, value) in specs.iter().zip(&self.values) {
            if let Some(default) = &spec.default
                && radial::show_value(default) == *value
            {
                args.insert(spec.name.clone(), default.clone());
                continue;
            }
            let value = if spec.param_type == ParamType::String {
                value.as_str()
            } else {
                value.trim()
            };
            if value.is_empty()
                && (spec.param_type != ParamType::String
                    || (!spec.required && spec.default.is_none()))
            {
                if spec.required && spec.default.is_none() {
                    return Err(super::project_commands::invalid(&i18n::missing_parameter(
                        locale,
                        &spec.label,
                    )));
                }
                continue;
            }
            args.insert(spec.name.clone(), radial::read_value(locale, spec, value)?);
        }
        Ok(args)
    }
}

/// Smoothly interpolate upward score changes over 0.5 s
/// during playback, snapping immediately when paused or seeking backward.
#[derive(Default)]
struct ScoreRoll {
    start: f64,
    target: f64,
    value: f64,
    elapsed: f32,
    last_frame: Option<Instant>,
}

impl ScoreRoll {
    const DURATION: f32 = 0.5;

    fn snap(&mut self, value: u64) {
        let v = value as f64;
        self.start = v;
        self.target = v;
        self.value = v;
        self.elapsed = Self::DURATION;
    }

    fn update(&mut self, now: Instant, playing: bool, target: u64) {
        let dt = self.last_frame.replace(now).map_or(0.0, |prev| {
            now.saturating_duration_since(prev).as_secs_f32().min(0.1)
        });
        let target_f = target as f64;
        if target_f != self.target {
            if !playing || target_f < self.value {
                self.snap(target);
                return;
            }
            self.start = self.value;
            self.target = target_f;
            self.elapsed = 0.0;
        }
        self.elapsed = (self.elapsed + dt).min(Self::DURATION);
        self.value =
            self.start + (self.target - self.start) * f64::from(self.elapsed / Self::DURATION);
    }

    fn displayed(&self, fallback: u64) -> u64 {
        if self.last_frame.is_none() {
            fallback
        } else {
            self.value.round().max(0.0) as u64
        }
    }

    fn is_rolling(&self) -> bool {
        self.elapsed < Self::DURATION && (self.target - self.value).abs() > 0.5
    }
}

#[derive(Clone, Copy)]
struct HeldPlayback {
    start: i64,
    rollback: bool,
}

#[derive(Clone, Copy)]
struct MarkingMenu {
    origin: [f32; 2],
    pinned: bool,
    page: MarkingPage,
    entered: Instant,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum MarkingPage {
    Root,
    Creation,
    Arc,
    MoreCurves,
    ArcTap,
    Dynamic(u16),
}

impl MarkingPage {
    pub(super) fn page_id(self, dynamic: &[String]) -> &str {
        use arco_editor::RadialMenuModel;
        match self {
            Self::Root => RadialMenuModel::PAGE_ROOT,
            Self::Creation => RadialMenuModel::PAGE_CREATION,
            Self::Arc => RadialMenuModel::PAGE_ARC,
            Self::MoreCurves => RadialMenuModel::PAGE_MORE_CURVES,
            Self::ArcTap => RadialMenuModel::PAGE_ARCTAP,
            Self::Dynamic(index) => dynamic
                .get(usize::from(index))
                .map_or(RadialMenuModel::PAGE_ROOT, String::as_str),
        }
    }

    fn from_page_id(id: &str, dynamic: &mut Vec<String>) -> Self {
        use arco_editor::RadialMenuModel;
        match id {
            RadialMenuModel::PAGE_ROOT => Self::Root,
            RadialMenuModel::PAGE_CREATION => Self::Creation,
            RadialMenuModel::PAGE_ARC => Self::Arc,
            RadialMenuModel::PAGE_MORE_CURVES => Self::MoreCurves,
            RadialMenuModel::PAGE_ARCTAP => Self::ArcTap,
            other => {
                if let Some(pos) = dynamic.iter().position(|entry| entry == other) {
                    Self::Dynamic(pos as u16)
                } else {
                    let pos = dynamic.len() as u16;
                    dynamic.push(other.to_owned());
                    Self::Dynamic(pos)
                }
            }
        }
    }
}

const MENU_FADE: Duration = Duration::from_millis(150);
const SHUTTER_TIME: Duration = Duration::from_millis(650);
const COMBO_PULSE_TIME: Duration = Duration::from_millis(120);

enum Shutter {
    Closing {
        started: Instant,
        chart: Box<ChartView>,
    },
    Opening {
        started: Instant,
    },
}

impl Shutter {
    fn amount(&self, now: Instant) -> f32 {
        let started = match self {
            Self::Closing { started, .. } | Self::Opening { started } => *started,
        };
        let time = (now.saturating_duration_since(started).as_secs_f32()
            / SHUTTER_TIME.as_secs_f32())
        .clamp(0., 1.);
        match self {
            Self::Closing { .. } => 1. - (1. - time).powi(3),
            Self::Opening { .. } => 1. - time.powi(3),
        }
    }
}

struct Transition {
    started: Option<Instant>,
    duration: Duration,
    player: bool,
    from: f32,
}

impl Default for Transition {
    fn default() -> Self {
        Self {
            started: None,
            duration: Duration::from_millis(300),
            player: false,
            from: 0.,
        }
    }
}

impl Transition {
    const FULL_DURATION_SECS: f32 = 0.3;
    const MIN_DURATION_SECS: f32 = 0.05;

    fn value(&self, now: Instant) -> f32 {
        let target = if self.player { 1. } else { 0. };
        let Some(started) = self.started else {
            return target;
        };
        let duration = self.duration.as_secs_f32();
        if duration <= 0. {
            return target;
        }
        let t = (now.saturating_duration_since(started).as_secs_f32() / duration).clamp(0., 1.);
        let eased = if self.player {
            t.powi(3)
        } else {
            1. - (1. - t).powi(3)
        };
        self.from + (target - self.from) * eased
    }

    fn set(&mut self, player: bool, now: Instant, animate: bool) {
        if self.player == player && (animate || self.started.is_none()) {
            return;
        }
        let current = self.value(now);
        let target = if player { 1. } else { 0. };
        self.player = player;
        if !animate || (target - current).abs() < 1e-4 {
            self.from = target;
            self.started = None;
            self.duration = Duration::ZERO;
            return;
        }
        self.from = current;
        let secs = (Self::FULL_DURATION_SECS * (target - current).abs())
            .clamp(Self::MIN_DURATION_SECS, Self::FULL_DURATION_SECS);
        self.duration = Duration::from_secs_f32(secs);
        self.started = Some(now);
    }

    fn animates(&self, now: Instant) -> bool {
        self.started
            .is_some_and(|started| now.saturating_duration_since(started) < self.duration)
    }
}

impl ViewportWindow {
    pub(super) fn ui_layout(&self, now: Instant) -> Option<Layout> {
        let size = self.window.inner_size();
        Layout::desktop(
            [size.width, size.height],
            if self.obs.is_recording() {
                1.
            } else {
                self.ui.playback.value(now)
            },
            self.window.scale_factor() as f32,
        )
    }

    pub(super) fn ui_frame_at(&self, layout: &Layout, now: Instant) -> Frame {
        self.build_ui_frame(layout, now, false, None)
    }

    pub(super) fn render_ui_frame(
        &mut self,
        layout: &Layout,
        now: Instant,
    ) -> (Frame, Option<PropertiesPaintRange>) {
        let sizes = [BottomBarBadge::BRAND_SIZE, BottomBarBadge::DETAIL_SIZE]
            .map(|size| Font::physical_size(size, layout.scale));
        if layout.player < 1.
            && self
                .ui
                .badge_width
                .is_none_or(|(previous, _)| previous != sizes)
        {
            let locale = self.preferences.ui_locale;
            let brand = self.graphics.measure_label_width(
                locale,
                BottomBarBadge::BRAND,
                sizes[0],
                Font::Semibold,
            );
            let detail = self.graphics.measure_label_width(
                locale,
                crate::version::badge_line(),
                sizes[1],
                Font::Tabular,
            );
            self.ui.badge_width = Some((sizes, brand.max(detail)));
        }
        let mut properties_paint = None;
        let frame = self.build_ui_frame(layout, now, false, Some(&mut properties_paint));
        (frame, properties_paint)
    }

    pub(super) fn remember_properties_paint(
        &mut self,
        frame: &mut Frame,
        snapshot: Option<PropertiesPaintRange>,
    ) {
        if let Some(PropertiesPaintRange { center, range }) = snapshot {
            let saved = self
                .ui
                .properties_paint
                .get_or_insert_with(|| PropertiesPaint {
                    center,
                    paint: Vec::new(),
                });
            saved.center = center;
            saved.paint.clear();
            saved.paint.extend(frame.paint.drain(range));
        } else {
            self.ui.properties_paint = None;
        }
    }

    /// Pointer paths only need the hit regions, so they skip the paint list and every text it formats.
    pub(super) fn ui_hit_frame(&self, layout: &Layout) -> Frame {
        self.build_ui_frame(layout, Instant::now(), true, None)
    }

    fn build_ui_frame(
        &self,
        layout: &Layout,
        now: Instant,
        hits_only: bool,
        properties_paint: Option<&mut Option<PropertiesPaintRange>>,
    ) -> Frame {
        let pointer = self.pointer.map(|point| layout.logical_point(point));
        let mut frame = if hits_only {
            Frame::hits_only(pointer, self.ui.pressed)
        } else {
            Frame::new(pointer, self.ui.pressed)
        };
        self.configure_ui_frame(&mut frame, layout);
        if self.preferences.ui_motion {
            frame.dropdown_motion = self.dropdown_amount(now);
            if !hits_only {
                frame.feedback = self.ui.button_motion.map(|motion| motion.sample(now));
                frame.toggle_motion = self
                    .ui
                    .button_motion
                    .and_then(|motion| motion.toggle_sample(now));
                frame.hover = Some(self.ui.hover_motion.sample(now));
                frame.segment_motion = self.ui.segment_motion.map(|(action, from, start)| {
                    (
                        action,
                        from,
                        motion::remaining(Some(start), now, Duration::from_millis(170)).powi(3),
                    )
                });
            }
        }
        let project = self
            .chart
            .document
            .as_ref()
            .and_then(|doc| doc.project.as_ref());
        let meta = project.map(|project| &project.metadata);
        let rating = project.map_or_else(Default::default, |project| {
            project
                .metadata
                .difficulty_rating_display(project.difficulty)
        });
        let offset = self.chart.editor.chart().audio_offset.0;
        let (start, end) = self.chart.seek_bar_range();
        let progress = if end > start {
            (self.chart.time().0 - start) as f32 / (end - start) as f32
        } else {
            0.
        };
        let focused = if hits_only {
            None
        } else {
            self.ui
                .focus
                .as_ref()
                .map(|input| (input.field, input.visible()))
        };
        let active = self.chart.editor.group();
        let group = if hits_only {
            String::new()
        } else {
            self.group_label(active)
        };
        let score = self.chart.score();
        let combo_pulse = self.ui.combo_pulsed.map_or(0.0, |started| {
            let t = (now.saturating_duration_since(started).as_secs_f32()
                / COMBO_PULSE_TIME.as_secs_f32())
            .clamp(0.0, 1.0);
            (1.0 - t).powi(2)
        });
        let startup = self.entrance(self.ui.startup, now);
        let state = EditorHud {
            brand_badge: self.ui.badge_width.map(|(_, width)| BottomBarBadge {
                detail: crate::version::badge_line(),
                width: width / layout.scale,
            }),
            spectrum: self.preferences.spectrum.enabled,
            chrome_opacity: 1. - 0.38 * startup * startup,
            chart_loaded: self.chart.document.is_some(),
            project: project.is_some(),
            playing: self.chart.is_playing(),
            full_window: self.ui.playback.player,
            pressed: self.ui.pressed,
            density: self.chart.grid_density,
            clock: if self.ui.chart_clock {
                self.chart.time().0
            } else {
                self.chart.source_time().0
            },
            chart_clock: self.ui.chart_clock,
            progress,
            score: self.ui.score_roll.displayed(score.points),
            combo: score.combo,
            combo_break_from: self.ui.last_nonzero_combo,
            combo_pulse,
            combo_color: self.combo_color,
            rate: self.chart.rate(),
            velocity: self.preferences.velocity,
            offset,
            bpm: self.chart.base_bpm(),
            group,
            title: meta.and_then(|meta| meta.title.as_deref()).unwrap_or(""),
            artist: meta.and_then(|meta| meta.artist.as_deref()).unwrap_or(""),
            rating: &rating,
            difficulty: project.map(|project| project.difficulty.index()),
            difficulty_menu_open: self.ui.dropdown == Some(Action::DifficultyOptions),
            can_undo: self.chart.editor.can_undo(),
            can_redo: self.chart.editor.can_redo(),
            watch: self.chart.is_watching(),
            auto: self.preferences.auto,
            sort_by_type: self.preferences.chart_sort_mode != 0,
            mcp_active: self.mcp_bridge.is_some(),
            active_panel: self.ui.panel,
            has_proposal: self.chart.editor.staging().is_some(),
            focused: focused
                .as_ref()
                .map(|(field, (text, mark))| (*field, text.as_str(), *mark)),
        };
        editor_hud(&mut frame, layout, &state);
        if !state.chart_loaded && layout.player < 1. {
            let ease = startup * startup;
            frame.motion_layer(
                [0., 24. * layout.player + 12. * ease],
                [0.; 2],
                1.,
                (1. - layout.player) * (1. - 0.36 * ease),
                !self.ui.playback.player && layout.player < 0.01,
                |frame| arco_presentation::ui::welcome_card(frame, layout),
            );
        }
        if layout.player < 1.
            || self.ui.panel == Some(Panel::Exit)
            || matches!(self.ui.closing_panel, Some((Panel::Exit, _)))
        {
            self.draw_ui_panels(&mut frame, layout, now, properties_paint);
        }
        arco_presentation::ui::editor_toasts(
            &mut frame,
            layout,
            self.toasts.views(now, self.preferences.ui_motion),
        );
        if let Some(shutter) = &self.ui.shutter {
            let amount = shutter.amount(now);
            // Size the shutter against the 1280 px design width.
            let scale = layout.bounds.width / 1280.0;
            let [left, right] = [1216. * scale, 425. * scale];
            let height = (965_f32 * scale).max(layout.bounds.height);
            frame.image(
                Rect::new(layout.bounds.width - right * amount, 0., right, height),
                Sprite::ShutterRight,
            );
            frame.image(
                Rect::new(-left * (1. - amount), 0., left, height),
                Sprite::ShutterLeft,
            );
            frame.block(layout.bounds);
        }
        if self.preferences.ui_motion
            && self.messages.is_empty()
            && let Some(closing) = &self.ui.closing_message
        {
            closing.draw(&mut frame, layout);
        }
        if let Some(message) = self.messages.front() {
            let motion = motion::OverlayMotion::Modal;
            let opening = self.overlay_amount(motion, Some(message.appeared), now);
            frame.motion_layer([0.; 2], [0.; 2], 1., 1. - opening, true, |frame| {
                frame.scrim(layout.bounds)
            });
            motion.draw(
                &mut frame,
                layout,
                message.rect(layout).center(),
                opening,
                false,
                |frame| self.draw_message(frame, layout),
            );
        }
        if layout.player == 0.
            && let Some(action) = self.ui.keyboard_focus
        {
            frame.focus_ring(action);
        }
        frame
    }

    fn configure_ui_frame(&self, frame: &mut Frame, layout: &Layout) {
        frame.font_locale = self.preferences.ui_locale;
        frame.materials = self.preferences.mica;
        frame.allow_acrylic = layout.player < 1.;
        frame.desktop_scale = layout.scale;
        frame.colors = if self
            .preferences
            .appearance
            .dark(self.window.theme() == Some(winit::window::Theme::Dark))
        {
            arco_presentation::ui::Palette::DARK
        } else {
            arco_presentation::ui::Palette::LIGHT
        };
    }

    fn overlay_amount(
        &self,
        motion: motion::OverlayMotion,
        opened: Option<Instant>,
        now: Instant,
    ) -> f32 {
        if self.preferences.ui_motion {
            motion::remaining(opened, now, motion.entrance_duration()).powi(4)
        } else {
            0.
        }
    }

    fn dropdown_amount(&self, now: Instant) -> f32 {
        motion::remaining(self.ui.dropdown_opened, now, motion::DROPDOWN_ENTRANCE).powi(3)
    }

    pub(super) fn update_control_hover(&mut self, now: Instant, action: Option<Action>) {
        if self.preferences.ui_motion && !self.ui.scrolls.iter().any(|scroll| scroll.is_animating())
        {
            self.ui.hover_motion.set(action, now);
        }
    }

    pub(super) fn refresh_toast_hover(&mut self, now: Instant) {
        if self.toasts.is_empty() {
            return;
        }
        let hit = self.pointer.and_then(|pointer| {
            let layout = self.ui_layout(now)?;
            let point = layout.logical_point(pointer);
            let mut frame = Frame::hits_only(Some(point), None);
            arco_presentation::ui::editor_toasts(
                &mut frame,
                &layout,
                self.toasts.views(now, self.preferences.ui_motion),
            );
            match frame.hit(point)?.action? {
                Action::DismissToast(id) => Some(id),
                _ => None,
            }
        });
        self.toasts.hover(hit, now, self.preferences.ui_motion);
    }

    pub(super) fn ui_blocks_input(&self) -> bool {
        !self.messages.is_empty()
            || self.ui.focus.is_some()
            || self.ui.panel.is_some_and(|panel| {
                motion::OverlayMotion::panel(panel) == motion::OverlayMotion::Modal
            })
            || self.ui.menu.is_some()
            || self.ui.shutter.is_some()
    }

    pub(super) fn ui_needs_frame(&self, now: Instant) -> bool {
        self.desktop_animates(now)
            || self.ui.playback.animates(now)
            || self.ui.shutter.is_some()
            || self.ui.score_roll.is_rolling()
            || self
                .ui
                .combo_pulsed
                .is_some_and(|started| now.saturating_duration_since(started) < COMBO_PULSE_TIME)
    }

    fn entrance(&self, start: Option<Instant>, now: Instant) -> f32 {
        if self.preferences.ui_motion {
            motion::remaining(start, now, motion::ENTRANCE)
        } else {
            0.
        }
    }
    pub(super) fn start_window_motion(&mut self) {
        self.ui.startup = Some(Instant::now());
    }
    pub(super) fn desktop_animates(&self, now: Instant) -> bool {
        self.preferences.ui_motion
            && (self.toasts.animates(now)
                || self.ui.button_motion.is_some_and(|m| m.active(now))
                || self.ui.hover_motion.active(now)
                || self
                    .ui
                    .menu
                    .is_some_and(|menu| now.saturating_duration_since(menu.entered) < MENU_FADE)
                || self.ui.segment_motion.is_some_and(|(_, _, start)| {
                    now.saturating_duration_since(start) < Duration::from_millis(170)
                })
                || self.ui.scrolls.iter().any(|scroll| scroll.is_animating())
                || self.ui.closing_panel.is_some()
                || self.ui.closing_dropdown.is_some()
                || self.ui.closing_menu.is_some()
                || self.ui.closing_message.is_some()
                || self.ui.closing_properties.is_some()
                || self.dropdown_amount(now) > 0.
                || self.ui.panel.is_some_and(|panel| {
                    self.overlay_amount(
                        motion::OverlayMotion::panel(panel),
                        self.ui.panel_opened,
                        now,
                    ) > 0.
                })
                || self.entrance(self.ui.startup, now) > 0.
                || self.messages.front().is_some_and(|message| {
                    self.overlay_amount(motion::OverlayMotion::Modal, Some(message.appeared), now)
                        > 0.
                })
                || self.ui.rebind.is_some()
                    && self.ui.rebind_started.is_some_and(|start| {
                        now.saturating_duration_since(start) < Duration::from_millis(900)
                    })
                || self.settings_animates(now))
    }
    pub(super) fn settings_animates(&self, now: Instant) -> bool {
        self.preferences.ui_motion
            && self.ui.settings_transition.is_some_and(|start| {
                now.saturating_duration_since(start) < Duration::from_millis(180)
            })
    }
    pub(super) fn update_ui_mode(&mut self, now: Instant) {
        self.update_shutter(now);
        self.sync_properties_visibility(now);
        let animate = self.preferences.ui_motion;
        self.ui.hover_motion.expire(now);
        if !animate
            || self.ui.segment_motion.is_some_and(|(_, _, start)| {
                now.saturating_duration_since(start) >= Duration::from_millis(170)
            })
        {
            self.ui.segment_motion = None;
        }
        let scrolling = self.ui.scrolls.iter().any(|scroll| scroll.is_animating());
        for scroll in &mut self.ui.scrolls {
            scroll.tick(now, animate);
        }
        if animate && scrolling && !self.ui.scrolls.iter().any(|scroll| scroll.is_animating()) {
            let action = self.pointer.and_then(|pointer| {
                let layout = self.ui_layout(now)?;
                let frame = self.build_ui_frame(&layout, now, true, None);
                frame.hit(layout.logical_point(pointer))?.action
            });
            self.update_control_hover(now, action);
        }
        self.ui.tick_exits(now, animate);
        let score = self.chart.score();
        self.ui
            .score_roll
            .update(now, self.chart.is_playing(), score.points);
        let combo = score.combo;
        if combo > 0 {
            self.ui.last_nonzero_combo = combo;
        }
        if combo > self.ui.last_combo && self.chart.is_playing() && combo >= 2 {
            self.ui.combo_pulsed = Some(now);
        } else if combo < self.ui.last_combo || combo < 2 {
            self.ui.combo_pulsed = None;
        }
        self.ui.last_combo = combo;
        if self.ui.playback.player && !self.chart.is_playing() {
            self.ui.playback.set(false, now, self.preferences.ui_motion);
        } else if self.obs.is_recording() && self.ui.held.is_none() && self.chart.is_playing() {
            self.ui.playback.set(true, now, self.preferences.ui_motion);
        }
        if self.is_player_mode() {
            self.chart.editor.cancel_note_drag();
        }
    }

    fn update_shutter(&mut self, now: Instant) {
        match self.ui.shutter.as_ref() {
            Some(Shutter::Closing { started, .. })
                if now.saturating_duration_since(*started) >= SHUTTER_TIME =>
            {
                let Some(Shutter::Closing { chart, .. }) = self.ui.shutter.take() else {
                    return;
                };
                self.install_chart(*chart);
                self.ui.shutter = Some(Shutter::Opening { started: now });
                self.chart.shutter_sound(true);
            }
            Some(Shutter::Opening { started })
                if now.saturating_duration_since(*started) >= SHUTTER_TIME =>
            {
                self.ui.shutter = None;
            }
            _ => {}
        }
    }

    pub(super) fn queue_ui_chart(&mut self, chart: ChartView) {
        self.close_ui_panel();
        self.chart.pause(Instant::now());
        self.chart.editor.cancel();
        self.chart.shutter_sound(false);
        self.ui.shutter = Some(Shutter::Closing {
            started: Instant::now(),
            chart: Box::new(chart),
        });
        self.window.request_redraw();
    }

    fn set_ui_dropdown(&mut self, next: Option<Action>) {
        if self.ui.dropdown == next {
            return;
        }
        let now = Instant::now();
        if let Some(action) = self.ui.dropdown {
            if self.preferences.ui_motion
                && let Some(layout) = self.ui_layout(now)
            {
                let mut frame = Frame::flyout_snapshot();
                self.configure_ui_frame(&mut frame, &layout);
                frame.dropdown_motion = self.dropdown_amount(now);
                if action == Action::DifficultyOptions {
                    self.draw_active_difficulty_menu(&mut frame, &layout);
                } else if let Some(panel) = if matches!(action, Action::PropertyOptions(_)) {
                    Some(Panel::Properties)
                } else {
                    self.ui.panel
                } {
                    let opened = self
                        .ui
                        .panel_opened
                        .filter(|_| self.ui.panel == Some(panel));
                    let motion = motion::OverlayMotion::panel(panel);
                    motion.draw(
                        &mut frame,
                        &layout,
                        self.panel_pivot(&layout, panel),
                        self.overlay_amount(motion, opened, now),
                        false,
                        |frame| self.draw_one_panel(frame, &layout, panel, now),
                    );
                }
                if let Some((above, paint)) = frame.into_flyout_snapshot() {
                    let motion = if above {
                        motion::OverlayMotion::DropdownAbove
                    } else {
                        motion::OverlayMotion::DropdownBelow
                    };
                    self.ui.closing_dropdown = Some((
                        action,
                        motion::ClosingOverlay::new(now, motion, [0.; 2], paint),
                    ));
                }
            }
            if action == Action::DifficultyOptions
                && self
                    .ui
                    .focus
                    .as_ref()
                    .is_some_and(|input| input.field == TextField::Rating)
            {
                self.clear_focus();
            }
            self.ui.keyboard_focus = None;
        }
        self.ui
            .closing_dropdown
            .take_if(|(action, _)| Some(*action) == next);
        self.ui.dropdown = next;
        self.ui.dropdown_opened = next.map(|_| now);
    }

    fn clear_focus(&mut self) {
        self.ui.focus = None;
        self.ui.keyboard_focus = None;
        self.ui.text_pointer = input::TextPointer::default();
        self.window.set_ime_allowed(false);
    }

    pub(in crate::platform) fn is_player_mode(&self) -> bool {
        self.ui.playback.player || self.obs.is_recording()
    }

    pub(super) fn ui_switching_document(&self) -> bool {
        self.ui.shutter.is_some()
    }

    pub(super) fn menu_deadline(&self) -> Option<Instant> {
        self.ui.menu_hover.map(|(_, at)| at)
    }

    pub(super) fn close_marking_menu(&mut self) {
        let now = Instant::now();
        if self.preferences.ui_motion
            && let (Some(menu), Some(layout)) = (self.ui.menu, self.ui_layout(now))
        {
            let mut frame = Frame::new(None, None);
            self.configure_ui_frame(&mut frame, &layout);
            let center = self.draw_marking_menu(&mut frame, &layout, menu);
            self.ui.closing_menu = Some(motion::ClosingOverlay::new(
                now,
                motion::OverlayMotion::Wheel,
                center,
                frame.paint,
            ));
        }
        self.ui.menu = None;
        self.ui.menu_hover = None;
        self.ui.menu_items.clear();
        self.ui.menu_joints.clear();
        self.sync_properties_visibility(now);
    }

    pub(super) fn update_menu_hover(&mut self, now: Instant) {
        let Some((action, at)) = self.ui.menu_hover else {
            return;
        };
        if at > now {
            return;
        }
        self.ui.menu_hover = None;
        if self.ui.menu.is_some_and(|menu| !menu.pinned)
            && self.ui_hit().and_then(|hit| hit.action) == Some(action)
        {
            self.enter_marking_submenu(action, now);
        }
    }

    fn enter_marking_submenu(&mut self, action: Action, now: Instant) -> bool {
        let (Some(mut menu), Some(pointer), Some(layout)) =
            (self.ui.menu, self.pointer, self.ui_layout(now))
        else {
            return false;
        };
        let Some(item) = self.resolved_menu_item_for_action(menu, action) else {
            return false;
        };
        let Some(submenu_id) = item.item.submenu else {
            return false;
        };
        if !item.availability.is_enabled() {
            return false;
        }
        if let Some(invocation) = item.item.command
            && let Err(error) = self.execute_engine_command(&invocation)
        {
            self.announce_error(
                crate::project::Issue::from_error(error.as_ref())
                    .localized(self.preferences.ui_locale),
            );
            return true;
        }
        let page = MarkingPage::from_page_id(&submenu_id, &mut self.ui.dynamic_menu_pages);
        self.ui.menu_joints.push(menu.origin);
        menu.page = page;
        menu.origin = layout.logical_point(pointer);
        menu.entered = now;
        self.ui.menu_items = self.resolve_marking_items(menu);
        self.ui.menu = Some(menu);
        self.window.request_redraw();
        true
    }
    pub(super) fn reset_ui_session(&mut self) {
        self.ui = UiState {
            chart_clock: self.ui.chart_clock,
            ..UiState::default()
        };
        self.confirm_close = false;
        self.window.set_ime_allowed(false);
    }

    pub(super) fn exit_fullscreen_preview(&mut self) {
        if !self.ui.playback.player || self.obs.is_recording() {
            return;
        }
        self.stop_ui_playback(Instant::now());
    }

    fn stop_ui_playback(&mut self, now: Instant) {
        self.chart.pause(now);
        self.ui.playback.set(false, now, self.preferences.ui_motion);
        self.ui.held = None;
        self.ui.ignore_held_playback = true;
        self.window.request_redraw();
    }

    fn toggle_ui_playback(&mut self, full_window: bool) {
        let locale = self.preferences.ui_locale;
        if self.chart.document.is_none() {
            self.announce_warning(Text::LoadAChartFirst.get(locale).into());
            return;
        }
        let now = Instant::now();
        if self.ui.playback.player || (!full_window && self.chart.is_playing()) {
            self.stop_ui_playback(now);
            return;
        }
        if full_window {
            self.close_ui_panel();
            self.close_marking_menu();
            self.ui.held = None;
            self.ui.pressed = None;
            self.ui.slider = None;
            self.chart.editor.cancel();
            self.chart.editor.select_creation_tool(Tool::Select);
            self.ui.playback.set(true, now, self.preferences.ui_motion);
        }
        self.chart.play(now);
        self.window.request_redraw();
    }

    fn sync_held_playback(&mut self, rollback: Option<bool>, now: Instant) {
        if self.ui.ignore_held_playback {
            // An explicit stop takes priority until the held preview keys are released.
            self.ui.ignore_held_playback = rollback.is_some();
            return;
        }
        match (self.ui.held.as_mut(), rollback) {
            (Some(held), Some(rollback)) => held.rollback = rollback,
            (None, Some(rollback))
                if self.chart.document.is_some()
                    && !self.chart.is_playing()
                    && !self.ui.playback.player =>
            {
                self.ui.held = Some(HeldPlayback {
                    start: self.chart.time().0,
                    rollback,
                });
                self.chart.toggle_playback(now);
                self.window.request_redraw();
            }
            (Some(_), None) => {
                let held = self.ui.held.take().unwrap();
                self.chart.pause(now);
                if held.rollback {
                    self.chart.seek(held.start);
                }
                self.update_status();
            }
            _ => {}
        }
    }

    fn group_label(&self, group: Option<arco_chart::TimingGroupId>) -> String {
        let locale = self.preferences.ui_locale;
        group
            .and_then(|id| self.chart.editor.chart().timing_group_number(id))
            .map_or_else(
                || Text::Default.get(locale).into(),
                |number| number.to_string(),
            )
    }

    pub(super) fn show_unsaved_confirmation(&mut self, pending: PendingUnsavedAction) {
        self.close_marking_menu();
        self.open_ui_panel(Panel::Exit, Some(pending));
    }

    pub(super) fn cancel_unsaved_confirmation(&mut self) -> bool {
        if self.ui.panel != Some(Panel::Exit) {
            return false;
        }
        self.close_ui_panel();
        self.update_status();
        true
    }

    pub(super) fn show_ui_panel(&mut self, panel: Panel) {
        self.open_ui_panel(panel, None);
    }

    fn open_ui_panel(&mut self, panel: Panel, pending: Option<PendingUnsavedAction>) {
        self.close_ui_panel();
        self.ui.closing_panel.take_if(|(closing, _)| {
            *closing == panel || is_settings_panel(*closing) && is_settings_panel(panel)
        });
        self.ui.open_panel(panel, pending);
        self.sync_properties_visibility(Instant::now());
        if is_settings_panel(panel) && self.preferences.ui_motion {
            self.ui.settings_transition = Some(Instant::now());
        }
        use arco_presentation::ui::SettingsPage;
        self.ui.settings_page = match panel {
            Panel::Skin => SettingsPage::Skin,
            Panel::Hotkeys => SettingsPage::Hotkeys,
            Panel::Volume => SettingsPage::Volume,
            Panel::Grid => SettingsPage::Editing,
            _ => SettingsPage::Appearance,
        };
        self.ui.settings_pill_from = Self::settings_page_index(self.ui.settings_page);
        if panel == Panel::Skin {
            self.reload_background_catalog();
        }
        self.window.request_redraw();
    }

    pub(super) fn key_state(&mut self, key: KeyCode, down: bool) {
        if down {
            self.ui.held_keys.insert(key);
        } else {
            self.ui.held_keys.remove(&key);
        }
    }

    pub(super) fn clear_key_state(&mut self) {
        self.ui.held_keys.clear();
        self.modifiers = winit::keyboard::ModifiersState::empty();
    }

    pub(super) fn dismiss_empty_properties(&mut self) {
        if self.ui.panel == Some(Panel::Properties)
            && !self.preferences.pin_properties
            && self.chart.editor.selection().is_empty()
        {
            self.close_ui_panel();
        }
    }

    pub(super) fn sync_properties_visibility(&mut self, now: Instant) {
        if self.properties_visible() {
            self.ui.closing_properties = None;
            return;
        }
        if matches!(self.ui.dropdown, Some(Action::PropertyOptions(_))) {
            // The cached properties frame includes its open choices.
            self.ui.dropdown = None;
            self.ui.dropdown_opened = None;
        }
        if self
            .ui
            .focus
            .as_ref()
            .is_some_and(|input| matches!(input.field, TextField::Property(_)))
        {
            self.clear_focus();
        }
        if let Some(PropertiesPaint { center, paint }) = self.ui.properties_paint.take()
            && self.preferences.ui_motion
        {
            self.ui
                .closing_dropdown
                .take_if(|(action, _)| matches!(action, Action::PropertyOptions(_)));
            self.ui.closing_properties = Some(motion::ClosingOverlay::new(
                now,
                motion::OverlayMotion::Utility,
                center,
                paint,
            ));
        }
    }

    fn close_ui_panel(&mut self) {
        let now = Instant::now();
        self.set_ui_dropdown(None);
        if self.preferences.ui_motion
            && let (Some(panel), Some(layout)) = (self.ui.panel, self.ui_layout(now))
            && panel != Panel::Properties
        {
            let mut frame = Frame::new(None, None);
            self.configure_ui_frame(&mut frame, &layout);
            self.draw_one_panel(&mut frame, &layout, panel, now);
            self.ui.closing_panel = Some((
                panel,
                motion::ClosingOverlay::new(
                    now,
                    motion::OverlayMotion::panel(panel),
                    self.panel_pivot(&layout, panel),
                    frame.paint,
                ),
            ));
        }
        self.clear_focus();
        self.ui.settings_transition = None;
        if self.ui.close_panel() == Some(Panel::Exit) {
            self.confirm_close = false;
        }
        self.ui.panel_opened = None;
        self.ui.reset_scroll(ScrollKind::Panel);
        self.ui.reset_scroll(ScrollKind::Options);
        self.ui.reset_scroll(ScrollKind::Picker);
        self.ui.external_tool = None;
        self.ui.rebind = None;
        self.ui.fault_count = None;
        self.ui.project_settings = None;
        self.ui.radial = None;
        self.ui.skin_search.clear();
        self.sync_properties_visibility(now);
    }

    pub(super) fn reset_external_tool_draft(&mut self) {
        if self.ui.panel == Some(Panel::ExternalTools) {
            self.ui.external_tool = None;
            self.ui.reset_scroll(ScrollKind::Panel);
            self.ui.focus = None;
            self.ui.keyboard_focus = None;
            self.window.set_ime_allowed(false);
        }
    }

    fn file_dialog(&self, title: &str) -> rfd::FileDialog {
        rfd::FileDialog::new()
            .set_parent(self.window.as_ref())
            .set_title(title)
    }

    pub(super) fn take_ui_exit(&mut self) -> bool {
        std::mem::take(&mut self.ui.exit)
    }

    fn ui_focus_value(&self, field: TextField) -> Option<(String, EditMark)> {
        self.ui
            .focus
            .as_ref()
            .filter(|input| input.field == field)
            .map(input::TextInput::visible)
    }
}

fn is_settings_panel(panel: Panel) -> bool {
    matches!(
        panel,
        Panel::Settings | Panel::Grid | Panel::Hotkeys | Panel::Volume | Panel::Skin
    )
}

impl UiState {
    fn tick_exits(&mut self, now: Instant, animate: bool) {
        self.closing_panel
            .take_if(|(_, closing)| !closing.tick(now, animate));
        self.closing_dropdown
            .take_if(|(_, closing)| !closing.tick(now, animate));
        for closing in [
            &mut self.closing_menu,
            &mut self.closing_message,
            &mut self.closing_properties,
        ] {
            closing.take_if(|overlay| !overlay.tick(now, animate));
        }
    }

    fn open_panel(&mut self, panel: Panel, pending: Option<PendingUnsavedAction>) {
        self.panel = Some(panel);
        self.panel_opened = Some(Instant::now());
        self.pending_unsaved = pending;
    }

    fn close_panel(&mut self) -> Option<Panel> {
        self.pending_unsaved = None;
        self.panel.take()
    }

    fn prepare_unsaved_resolution(
        &self,
        chart: &mut ChartView,
        save_first: bool,
    ) -> crate::project::ProjectResult<PendingUnsavedAction> {
        if save_first {
            chart.save()?;
        }
        // Keep the action available while capturing the closing animation.
        Ok(self
            .pending_unsaved
            .clone()
            .unwrap_or(PendingUnsavedAction::Quit))
    }

    fn reset_scroll(&mut self, kind: ScrollKind) {
        *self.scroll_mut(kind) = motion::SmoothScroll::default();
    }

    fn scroll(&self, kind: ScrollKind) -> motion::SmoothScroll {
        self.scrolls[kind as usize]
    }

    fn scroll_mut(&mut self, kind: ScrollKind) -> &mut motion::SmoothScroll {
        &mut self.scrolls[kind as usize]
    }

    pub(super) fn video_preview(&self) -> Option<crate::project::VideoBackgroundMetadata> {
        (self.panel == Some(Panel::ProjectSettings))
            .then(|| {
                self.project_settings
                    .as_ref()
                    .and_then(|draft| draft.effective_video_preview())
            })
            .flatten()
    }

    pub(super) fn draw_cursor_information(
        &self,
        ui: &mut Frame,
        viewport: &PlayfieldFrame<'_>,
        editor: &Editor,
        layout: &Layout,
    ) {
        let right_panel_width = match self.panel {
            Some(
                Panel::Timing
                | Panel::Groups
                | Panel::AgentMcp
                | Panel::ExternalTools
                | Panel::Faults,
            ) => 470.,
            Some(Panel::ProjectSettings) => panels::project_settings_drawer(layout).width + 10.,
            _ => 0.,
        };
        cursor_information(ui, viewport, editor, layout, right_panel_width);
    }
}

fn cursor_information(
    ui: &mut Frame,
    viewport: &PlayfieldFrame<'_>,
    editor: &Editor,
    layout: &Layout,
    right_panel_width: f32,
) {
    let locale = ui.font_locale;
    let time = if viewport.wall_hit.is_some() {
        editor.wall_time().or(viewport.track_time)
    } else if editor.shows_track_cursor() {
        viewport.track_time
    } else {
        None
    };
    if time.is_none() && viewport.wall_hit.is_none() {
        return;
    }
    let tool = editor.active_tool();
    let title = if editor.is_dragging_note() {
        Some(i18n::drag_status(editor).get(locale).into())
    } else if editor.has_operation() {
        Some(i18n::builtin(editor.status(), locale).to_owned())
    } else {
        (tool != Tool::Select).then(|| format!("{} · {tool:?}", Text::CreationTools.get(locale)))
    };
    let details = title.as_ref().and_then(|_| match tool {
        Tool::Arc => {
            let (color, line, curve) = editor.creation_arc_options();
            let (color, swatch) = cursor_arc_color(color);
            let line = if line == ArcLineType::Normal {
                Text::Solid
            } else {
                Text::Trace
            };
            Some((
                format!("{} · {} · {curve:?}", color.get(locale), line.get(locale)),
                Some(swatch),
            ))
        }
        Tool::ArcTap => {
            let label = if editor.arc_tap_standalone() {
                Text::Standalone
            } else {
                Text::Attached
            };
            Some((label.get(locale).into(), None))
        }
        _ => None,
    });
    let position = viewport.wall_hit.map(|hit| {
        let [x, y] = hit.coordinates;
        format!("({x:.2}, {y:.2})")
    });
    let sample = if let Some(time) = time
        && let [id] = editor.selection()
        && let Some(note) = editor.chart().locate_note(*id)
        && note.child.is_none()
        && let EventKind::Arc(arc) = &note.event.kind
        && arc.spec.timing < arc.spec.end_timing
        && (arc.spec.timing..=arc.spec.end_timing).contains(&time)
    {
        let fraction = arc.spec.fraction_at(time);
        let [x, y] = arc.spec.coordinates_at(fraction);
        Some(format!("{:.1}% · ({x:.2}, {y:.2})", fraction * 100.))
    } else {
        None
    };
    let anchor = editor.range_anchor().map(|time| format!("{} ms", time.0));
    let auxiliary = [
        (Text::Position, position, 21.),
        (Text::ArcSample, sample, 17.),
        (Text::RangeStart, anchor, 21.),
    ];
    let auxiliary_rows = auxiliary
        .iter()
        .filter(|(_, value, _)| value.is_some())
        .count();
    let separator = time.is_some() && auxiliary_rows > 0;
    let height = 28.
        + if title.is_some() { 36. } else { 0. }
        + if time.is_some() { 56. } else { 0. }
        + auxiliary_rows as f32 * 28.
        + if separator { 11. } else { 0. };
    let Some(rect) = cursor_information_rect(layout, height, right_panel_width) else {
        return;
    };
    let (fill, stroke) = if ui.colors.surface[0] < 128 {
        ([32, 32, 38, 224], [255, 255, 255, 28])
    } else {
        ([250, 250, 252, 232], [212, 212, 222, 220])
    };
    ui.shadow(rect, Elevation::Flyout);
    ui.card(rect, fill, stroke);
    let content = rect.inset(14.);
    let mut y = content.y;
    if let Some(title) = title {
        let badge_width = if details.is_some() {
            content.width * 0.55
        } else {
            content.width
        };
        let badge = Rect::new(content.x, y, badge_width, 29.);
        let accent = if editor.has_operation() || editor.is_dragging_note() {
            ui.colors.accent
        } else {
            ui.colors.selected
        };
        let mut badge_fill = ui.colors.selected;
        badge_fill[3] = 160;
        ui.card(badge, badge_fill, [0; 4]);
        ui.tint(
            Rect::new(badge.x + 3., badge.y + 5., 3., 19.),
            Sprite::Card,
            accent,
        );
        ui.fitted_text(
            badge.inset(5.),
            title,
            19.,
            ui.colors.accent,
            Font::Semibold,
        );
        if let Some((detail, swatch)) = details {
            let mut chip = Rect::new(
                badge.right() + 6.,
                y,
                content.right() - badge.right() - 6.,
                29.,
            );
            if let Some(color) = swatch {
                let dot = Rect::new(chip.x, y + 10., 9., 9.);
                ui.tint(dot, Sprite::Card, color);
                chip.x += 12.;
                chip.width -= 12.;
            }
            ui.fitted_text(chip, detail, 17., ui.colors.secondary, Font::Semibold);
        }
        y += 36.;
    }
    if let Some(time) = time {
        for (label, ms) in [
            (Text::MusicTime, time.0 + editor.chart().audio_offset.0),
            (Text::ChartTime, time.0),
        ] {
            cursor_value(
                ui,
                Rect::new(content.x, y, content.width, 28.),
                label,
                format!("{ms} ms"),
                21.,
            );
            y += 28.;
        }
    }
    if separator {
        ui.fill(Rect::new(content.x, y + 5., content.width, 1.), stroke);
        y += 11.;
    }
    for (label, value, size) in auxiliary {
        if let Some(value) = value {
            cursor_value(
                ui,
                Rect::new(content.x, y, content.width, 28.),
                label,
                value,
                size,
            );
            y += 28.;
        }
    }
}

fn cursor_information_rect(layout: &Layout, height: f32, right_panel_width: f32) -> Option<Rect> {
    let left = layout.left_rail + 14.;
    let song_left = arco_presentation::ui::song_info_left(layout);
    let right = song_left.min(layout.bounds.width - layout.right_rail - right_panel_width) - 18.;
    let width = (right - left).min(292.);
    let y = layout.bar_height + 14.;
    (width >= 240. && y + height <= layout.bounds.bottom() - layout.bar_height)
        .then(|| Rect::new(right - width, y, width, height))
}

fn cursor_arc_color(color: i32) -> (Text, [u8; 4]) {
    match color {
        0 => (Text::Blue, [72, 168, 255, 255]),
        1 => (Text::Red, [240, 96, 132, 255]),
        2 => (Text::Green, [76, 196, 128, 255]),
        _ => (Text::Gray, [168, 174, 186, 255]),
    }
}

fn cursor_value(ui: &mut Frame, row: Rect, label: Text, value: String, size: f32) {
    let label_width = if label == Text::ArcSample {
        34.
    } else {
        row.width * 0.43
    };
    ui.text(
        Rect::new(row.x, row.y, label_width, row.height),
        label.get(ui.font_locale),
        19.,
        ui.colors.secondary,
        Align::Left,
    );
    let value_x = row.x + label_width + 5.;
    let value_width = row.right() - value_x;
    let size = size.min(value_width / (value.len() as f32 * 0.64));
    ui.hud_label(
        Rect::new(value_x, row.y, value_width, row.height),
        value,
        size,
        ui.colors.text,
        TextEffect::None,
        Align::Right,
        Font::Semibold,
        true,
    );
}

#[cfg(test)]
mod tests {
    use super::{ExternalToolDraft, ParamSpec, ParamType, Transition};
    use arco_chart::ChartTimeMs;
    use arco_editor::ParamValue;
    use arco_presentation::ui::FontLocale;
    use std::time::{Duration, Instant};

    #[test]
    fn expired_overlay_snapshots_are_removed_from_desktop_state() {
        use super::{
            Action, Panel, UiState,
            motion::{ClosingOverlay, OverlayMotion},
        };
        let now = Instant::now();
        let closing = |motion| ClosingOverlay::new(now, motion, [0.; 2], Vec::new());
        for panel in [Panel::Settings, Panel::Exit] {
            let mut state = UiState {
                closing_panel: Some((panel, closing(OverlayMotion::panel(panel)))),
                closing_dropdown: Some((
                    Action::SkinSelect(0),
                    closing(OverlayMotion::DropdownAbove),
                )),
                closing_properties: Some(closing(OverlayMotion::Utility)),
                ..Default::default()
            };
            state.tick_exits(now + Duration::from_millis(70), true);
            assert!(state.closing_panel.is_some());
            assert!(state.closing_dropdown.is_some());
            assert!(state.closing_properties.is_some());
            state.tick_exits(now + Duration::from_millis(151), true);
            assert!(state.closing_panel.is_none());
            assert!(state.closing_dropdown.is_none());
            assert!(state.closing_properties.is_none());
        }
    }

    #[test]
    fn cursor_card_draws_tabular_values_and_four_arc_colors_inside_the_rails() {
        use super::{
            Align, Editor, Font, Frame, Layout, Sprite, TextEffect, Tool, cursor_information,
        };
        use arco_presentation::{
            playfield::{Playfield, WallHit},
            ui::{Paint, Palette},
        };

        let mut editor = Editor::new(arco_chart::Chart::default());
        editor.activate(Tool::Arc);
        for (size, dark, right_panel, color, name, swatch) in [
            ([800, 450], false, 0., 0, "Blue", [72, 168, 255, 255]),
            (
                [960, 720],
                true,
                Layout::TIMING,
                1,
                "Red",
                [240, 96, 132, 255],
            ),
            ([1920, 1080], false, 0., 2, "Green", [76, 196, 128, 255]),
            ([2560, 1080], true, 0., 3, "Gray", [168, 174, 186, 255]),
        ] {
            let layout = Layout::desktop(size, 0., 1.).unwrap();
            let mut playfield = Playfield::default();
            let mut viewport = playfield.prepare_frame(layout.viewport().unwrap(), None);
            viewport.track_time = Some(ChartTimeMs(-125));
            viewport.wall_hit = Some(WallHit {
                position: [0.; 3],
                coordinates: [0.51, 0.79],
            });
            editor.set_creation_arc_color(color);
            let mut ui = Frame::new(None, None);
            ui.font_locale = FontLocale::EnUs;
            ui.colors = if dark { Palette::DARK } else { Palette::LIGHT };
            cursor_information(&mut ui, &viewport, &editor, &layout, right_panel);

            let [
                Paint::Shadow { color: shadow, .. },
                Paint::Surface {
                    rect,
                    sprite: Sprite::Card,
                    fill,
                    ..
                },
                ..,
            ] = ui.paint.as_slice()
            else {
                panic!("expected a shadow followed by the acrylic card");
            };
            assert_eq!(*shadow, ui.colors.shadow_flyout);
            assert_eq!(
                *fill,
                if dark {
                    [32, 32, 38, 224]
                } else {
                    [250, 250, 252, 232]
                }
            );
            assert_eq!(rect.y, layout.bar_height + 14.);
            assert!(rect.x >= layout.left_rail + 14.);
            assert!(
                rect.right()
                    <= arco_presentation::ui::song_info_left(&layout)
                        .min(layout.bounds.width - layout.right_rail - right_panel)
                        - 18.
            );
            assert!(ui.hit(rect.center()).is_none());
            assert!(
                ui.paint
                    .iter()
                    .any(|paint| matches!(paint, Paint::Image { color, .. } if *color == swatch))
            );
            assert!(ui.paint.iter().any(
                |paint| matches!(paint, Paint::Label { value, .. } if value.starts_with(name))
            ));
            let values: Vec<_> = ui
                .paint
                .iter()
                .filter_map(|paint| match paint {
                    Paint::HudLabel {
                        value,
                        align: Align::Right,
                        effect: TextEffect::None,
                        font: Font::Semibold,
                        tabular: true,
                        ..
                    } => Some(value.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(values, ["-125 ms", "-125 ms", "(0.51, 0.79)"]);
        }
    }

    #[test]
    fn external_tool_parameter_draft_parses_defaults_and_edited_values() {
        let cases = [
            (ParamType::Int, ParamValue::Int(7)),
            (ParamType::Float, ParamValue::Float(1.25)),
            (ParamType::String, ParamValue::String(" note ".into())),
            (ParamType::Bool, ParamValue::Bool(true)),
            (ParamType::Timing, ParamValue::Timing(ChartTimeMs(-20))),
            (ParamType::Position, ParamValue::Position([0.5, 1.])),
            (
                ParamType::List,
                ParamValue::List(vec![ParamValue::String("a,b".into())]),
            ),
        ];
        let specs: Vec<_> = cases
            .into_iter()
            .enumerate()
            .map(|(index, (param_type, default))| ParamSpec {
                name: index.to_string(),
                label: index.to_string(),
                param_type,
                required: true,
                default: Some(default),
            })
            .collect();
        let mut draft = ExternalToolDraft::new(0, &specs);
        let locale = FontLocale::EnUs;
        assert_eq!(
            draft.values,
            [
                "7",
                "1.25",
                " note ",
                "true",
                "-20",
                "[0.5, 1]",
                "[\"a,b\"]"
            ]
        );
        draft.values = [
            " 42 ",
            "2.5",
            " text ",
            "false",
            "100",
            "[1, 0.5]",
            "[7, true]",
        ]
        .map(String::from)
        .into();
        let args = draft.args(locale, &specs).unwrap();
        assert_eq!(
            args.into_values().collect::<Vec<_>>(),
            [
                ParamValue::Int(42),
                ParamValue::Float(2.5),
                ParamValue::String(" text ".into()),
                ParamValue::Bool(false),
                ParamValue::Timing(ChartTimeMs(100)),
                ParamValue::Position([1., 0.5]),
                ParamValue::List(vec![ParamValue::Int(7), ParamValue::Bool(true)]),
            ]
        );
        draft.values[0] = "invalid".into();
        assert!(draft.args(locale, &specs).is_err());
    }

    #[test]
    fn transition_blends_smoothly_and_reverses_mid_flight_without_jumping() {
        let t0 = Instant::now();
        let mut tr = Transition::default();
        assert_eq!(tr.value(t0), 0.);
        assert!(!tr.animates(t0));

        // Enter fullscreen preview.
        tr.set(true, t0, true);
        assert!(tr.animates(t0));
        assert!((tr.value(t0) - 0.).abs() < 1e-5);
        let t_mid = t0 + Duration::from_millis(180);
        let mid = tr.value(t_mid);
        assert!(mid > 0.1 && mid < 0.9, "mid={mid}");

        // Reverse mid-animation: must start from `mid` with zero discontinuity and scale duration.
        tr.set(false, t_mid, true);
        assert!((tr.value(t_mid) - mid).abs() < 1e-5);
        assert!(tr.animates(t_mid));
        let t_ret = t_mid + Duration::from_millis(30);
        assert!(tr.value(t_ret) < mid);
        let t_done = t_mid + Duration::from_millis(350);
        assert!((tr.value(t_done) - 0.).abs() < 1e-5);
        assert!(!tr.animates(t_done));

        // Reduced motion (`animate = false`) snaps immediately.
        tr.set(true, t_done, false);
        assert!((tr.value(t_done) - 1.).abs() < 1e-5);
        assert!(!tr.animates(t_done));
    }
}
