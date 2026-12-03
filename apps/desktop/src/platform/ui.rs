use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

use arcade_chart::{ArcLineType, EventKind};
use arcade_editor::{Editor, Tool};
use arcade_presentation::{
    playfield::PlayfieldFrame,
    ui::{
        Action, Align, EditMark, EditorHud, Frame, Layout, Panel, Rect, Sprite, TextField,
        editor_hud,
    },
};
use winit::keyboard::KeyCode;

use super::{ChartView, ViewportWindow};

mod hotkeys;
mod input;
mod message;
mod panels;
pub(super) use message::Message;

#[derive(Default)]
pub(super) struct UiState {
    panel: Option<Panel>,
    focus: Option<input::TextInput>,
    clipboard: Option<arboard::Clipboard>,
    pressed: Option<Action>,
    slider: Option<Rect>,
    chart_clock: bool,
    playback: Transition,
    held: Option<HeldPlayback>,
    scroll_repeat: Option<hotkeys::ScrollRepeat>,
    dropdown: Option<Action>,
    scroll: usize,
    skin_choices: Vec<String>,
    skin_backgrounds: Vec<crate::project::BackgroundChoice>,
    skin_search: String,
    skin_page: usize,
    menu: Option<MarkingMenu>,
    menu_hover: Option<(Action, Instant)>,
    shutter: Option<Shutter>,
    confirm_group: Option<arcade_chart::TimingGroupId>,
    exit: bool,
    fault_count: Option<usize>,
    rebind: Option<u8>,
    held_keys: HashSet<KeyCode>,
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
    joints: [Option<[f32; 2]>; 3],
}

#[derive(Clone, Copy)]
enum MarkingPage {
    Root,
    Creation,
    Arc,
    MoreCurves,
    ArcTap,
}

impl MarkingPage {
    fn for_action(action: Action) -> Option<Self> {
        match action {
            Action::Create(arcade_editor::Tool::Arc) => Some(Self::Arc),
            Action::MoreArcCurves => Some(Self::MoreCurves),
            Action::Create(arcade_editor::Tool::ArcTap) => Some(Self::ArcTap),
            _ => None,
        }
    }
}

const MENU_FADE: Duration = Duration::from_millis(150);
const SHUTTER_TIME: Duration = Duration::from_millis(650);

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

#[derive(Default)]
struct Transition {
    started: Option<Instant>,
    player: bool,
    from: f32,
}

impl Transition {
    fn value(&self, now: Instant) -> f32 {
        let target = if self.player { 1. } else { 0. };
        let Some(started) = self.started else {
            return target;
        };
        let t = (now.saturating_duration_since(started).as_secs_f32() / 0.3).clamp(0., 1.);
        let eased = if self.player {
            t.powi(3)
        } else {
            1. - (1. - t).powi(3)
        };
        self.from + (target - self.from) * eased
    }

    fn set(&mut self, player: bool, now: Instant) {
        if self.player == player {
            return;
        }
        self.from = self.value(now);
        self.player = player;
        self.started = Some(now);
    }

    fn animates(&self, now: Instant) -> bool {
        self.started.is_some_and(|started| {
            now.saturating_duration_since(started) < Duration::from_millis(300)
        })
    }
}

impl ViewportWindow {
    pub(super) fn ui_layout(&self, now: Instant) -> Option<Layout> {
        let size = self.window.inner_size();
        Layout::new([size.width, size.height], self.ui.playback.value(now))
    }

    pub(super) fn ui_frame(&self, layout: &Layout) -> Frame {
        let pointer = self.pointer.map(|point| layout.logical_point(point));
        let mut frame = Frame::new(pointer, self.ui.pressed);
        let project = self
            .chart
            .document
            .as_ref()
            .and_then(|doc| doc.project.as_ref());
        let meta = project.map(|project| &project.metadata);
        let offset = self.chart.editor.chart().audio_offset.0;
        let (start, end) = self.chart.seek_bar_range();
        let progress = if end > start {
            (self.chart.time().0 - start) as f32 / (end - start) as f32
        } else {
            0.
        };
        let focused = self
            .ui
            .focus
            .as_ref()
            .map(|input| (input.field, input.visible()));
        let active = self.chart.editor.group();
        let score = self.chart.score();
        let state = EditorHud {
            chart_loaded: self.chart.document.is_some(),
            project: project.is_some(),
            playing: self.ui.playback.player,
            pressed: self.ui.pressed,
            density: self.chart.grid_density,
            clock: if self.ui.chart_clock {
                self.chart.time().0
            } else {
                self.chart.source_time()
            },
            chart_clock: self.ui.chart_clock,
            progress,
            score: score.points,
            combo: score.combo,
            combo_color: self.combo_color,
            rate: self.chart.rate(),
            velocity: self.preferences.velocity,
            offset,
            bpm: self.chart.base_bpm(),
            group: self.group_label(active),
            title: meta.and_then(|meta| meta.title.as_deref()).unwrap_or(""),
            artist: meta.and_then(|meta| meta.artist.as_deref()).unwrap_or(""),
            rating: project
                .and_then(|project| {
                    project
                        .metadata
                        .difficulties
                        .get(project.difficulty.index())?
                        .as_ref()?
                        .rating
                        .as_deref()
                })
                .unwrap_or(""),
            difficulty: project.map(|project| project.difficulty.index()),
            can_undo: self.chart.editor.can_undo(),
            can_redo: self.chart.editor.can_redo(),
            watch: self.chart.is_watching(),
            auto: self.preferences.auto,
            sort_by_type: self.preferences.chart_sort_mode != 0,
            focused: focused
                .as_ref()
                .map(|(field, (text, mark))| (*field, text.as_str(), *mark)),
            notice: self.notice.as_deref(),
        };
        editor_hud(&mut frame, layout, &state);
        self.draw_ui_panels(&mut frame, layout);
        if let Some(shutter) = &self.ui.shutter {
            let amount = shutter.amount(Instant::now());
            let scale = 1920. / 1286.6666;
            let [left, right] = [1216. * scale, 425. * scale];
            let height = (965_f32 * scale).max(layout.bounds.height);
            frame.image(
                Rect::new(-left * (1. - amount), 0., left, height),
                Sprite::ShutterLeft,
            );
            frame.image(
                Rect::new(1920. - right * amount, 0., right, height),
                Sprite::ShutterRight,
            );
            frame.block(layout.bounds);
        }
        self.draw_message(&mut frame, layout);
        frame
    }

    pub(super) fn ui_blocks_input(&self) -> bool {
        !self.messages.is_empty()
            || self.ui.focus.is_some()
            || self.ui.panel.is_some()
            || self.ui.menu.is_some()
            || self.ui.shutter.is_some()
    }

    pub(super) fn ui_needs_frame(&self, now: Instant) -> bool {
        self.ui.playback.animates(now)
            || self.ui.shutter.is_some()
            || self
                .ui
                .menu
                .is_some_and(|menu| now.saturating_duration_since(menu.entered) < MENU_FADE)
    }

    pub(super) fn update_ui_mode(&mut self, now: Instant) {
        self.update_shutter(now);
        if self.ui.playback.player && !self.chart.is_playing() {
            self.ui.playback.set(false, now);
        } else if self.obs.is_recording() && self.ui.held.is_none() && self.chart.is_playing() {
            self.ui.playback.set(true, now);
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

    pub(super) fn ui_switching_document(&self) -> bool {
        self.ui.shutter.is_some()
    }

    pub(super) fn menu_deadline(&self) -> Option<Instant> {
        self.ui.menu_hover.map(|(_, at)| at)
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
        let (Some(mut menu), Some(page), Some(pointer), Some(layout)) = (
            self.ui.menu,
            MarkingPage::for_action(action),
            self.pointer,
            self.ui_layout(now),
        ) else {
            return false;
        };
        if let Err(error) = self.execute_ui_action(action) {
            self.announce(error.to_string());
            return false;
        }
        if let Some(joint) = menu.joints.iter_mut().find(|joint| joint.is_none()) {
            *joint = Some(menu.origin);
        }
        menu.page = page;
        menu.origin = layout.logical_point(pointer);
        menu.entered = now;
        self.ui.menu = Some(menu);
        self.window.request_redraw();
        true
    }
    pub(super) fn reset_ui_session(&mut self) {
        self.ui = UiState {
            chart_clock: self.ui.chart_clock,
            ..UiState::default()
        };
        self.window.set_ime_allowed(false);
    }

    pub(super) fn toggle_ui_playback(&mut self) {
        if self.chart.document.is_none() {
            self.announce("请先加载谱面".into());
            return;
        }
        let now = Instant::now();
        if self.ui.playback.player || self.chart.is_playing() {
            self.chart.pause(now);
            self.ui.playback.set(false, now);
            self.ui.held = None;
        } else {
            self.close_ui_panel();
            self.chart.toggle_playback(now);
            self.chart.editor.select_creation_tool(Tool::Select);
            self.ui.playback.set(true, now);
        }
        self.window.request_redraw();
    }

    fn sync_held_playback(&mut self, rollback: Option<bool>, now: Instant) {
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

    fn group_label(&self, group: Option<arcade_chart::TimingGroupId>) -> String {
        group
            .and_then(|id| self.chart.editor.chart().timing_group_number(id))
            .map_or_else(|| "默认".into(), |number| number.to_string())
    }

    pub(super) fn show_ui_panel(&mut self, panel: Panel) {
        self.close_ui_panel();
        self.ui.panel = Some(panel);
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

    fn close_ui_panel(&mut self) {
        self.ui.panel = None;
        self.ui.focus = None;
        self.ui.dropdown = None;
        self.ui.scroll = 0;
        self.ui.rebind = None;
        self.ui.fault_count = None;
        self.ui.skin_search.clear();
        self.ui.skin_page = 0;
        self.window.set_ime_allowed(false);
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

pub(super) fn cursor_information(ui: &mut Frame, viewport: &PlayfieldFrame<'_>, editor: &Editor) {
    let time = if viewport.wall_hit.is_some() {
        editor.wall_time().or(viewport.track_time)
    } else if editor.shows_track_cursor() {
        viewport.track_time
    } else {
        None
    };
    let Some(time) = time else {
        return;
    };
    let offset = editor.chart().audio_offset.0;
    let mut lines = format!("音乐时间: {}\n谱面时间: {}", time.0 + offset, time.0);
    if let Some(hit) = viewport.wall_hit {
        let [x, y] = hit.coordinates;
        lines.push_str(&format!("\n坐标: ({x:.2},{y:.2})"));
    }
    let tool = editor.active_tool();
    if tool != Tool::Select {
        use std::fmt::Write;

        let _ = write!(lines, "\n点立得: {tool:?}");
        match tool {
            Tool::Arc => {
                let (color, line, curve) = editor.creation_arc_options();
                let color = if color == 0 { "蓝" } else { "红" };
                let line = if line == ArcLineType::Normal {
                    "实"
                } else {
                    "虚"
                };
                let _ = write!(lines, "\n{color}/{line}/{curve:?}");
            }
            Tool::ArcTap => lines.push_str(if editor.arc_tap_standalone() {
                "\n单独创建"
            } else {
                "\n加在 Arc 上"
            }),
            _ => {}
        }
    }
    if editor.has_operation() {
        lines.push('\n');
        lines.push_str(editor.status());
    }
    if let Some(anchor) = editor.range_anchor() {
        lines.push_str(&format!("\n段落选择起点: {}", anchor.0));
    }
    if let [id] = editor.selection()
        && let Some(note) = editor.chart().locate_note(*id)
        && note.child.is_none()
        && let EventKind::Arc(arc) = &note.event.kind
        && arc.spec.timing < arc.spec.end_timing
        && (arc.spec.timing..=arc.spec.end_timing).contains(&time)
    {
        let fraction = arc.spec.fraction_at(time);
        let [x, y] = arc.spec.coordinates_at(fraction);
        lines.push_str(&format!("\nArc: {:.2}%, {x:.2}, {y:.2}", fraction * 100.));
    }
    let height = lines.lines().count() as f32 * 27. + 18.;
    let rect = Rect::new(1220., 80., 268., height);
    ui.image(rect, Sprite::Tool);
    ui.text(rect.inset(8.), lines, 23., [50, 50, 50, 255], Align::Left);
}
