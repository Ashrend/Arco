use std::{
    f32::consts::FRAC_PI_2,
    time::{Duration, Instant},
};

use arco_chart::ChartTimeMs;
use arco_presentation::ui::{
    Align, Color, Font, Frame, HudLabelPlacement, Layout, OverlaySprite::*, Rect, TextEffect,
};

use super::{ChartView, Tool, ViewportWindow};
use crate::project::{Preferences, ShutterStyle};

const CLOSE: Duration = Duration::from_millis(750);
const OPEN: Duration = Duration::from_millis(300);
const ENTER_HOLD: Duration = Duration::from_millis(3500);
const FINALE_HOLD: Duration = Duration::from_millis(4500);
const EMPTY_HOLD: Duration = Duration::from_millis(400);
const SETTLE: Duration = Duration::from_millis(333);
const ENTRY_LEAD: Duration =
    Duration::from_millis(OPEN.as_millis() as u64 + SETTLE.as_millis() as u64);
const END_DELAY: Duration = Duration::from_millis(500);
const PURE_EXIT: Duration = csb_frame(188);
const PURE_END: Duration = csb_frame(200);

const fn csb_frame(frame: u64) -> Duration {
    Duration::from_nanos(frame * 1_000_000_000 / 60)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    EnterClosing,
    EnterHolding,
    EnterOpening,
    Playing,
    EndDelay,
    PureMemory,
    ExitClosing,
    ExitHolding,
    WaitingForObs,
    ExitOpening,
    SwitchClosing,
    SwitchHolding,
    SwitchOpening,
    Finished,
}

struct PhaseClock {
    phase: Phase,
    started: Instant,
    style: ShutterStyle,
}

impl PhaseClock {
    fn elapsed(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.started)
    }

    fn door_amount(&self, now: Instant) -> f32 {
        let time = self.elapsed(now);
        match self.phase {
            Phase::EnterClosing | Phase::ExitClosing | Phase::SwitchClosing => {
                cubic_out(ramp(time, Duration::ZERO, CLOSE))
            }
            Phase::EnterOpening | Phase::ExitOpening | Phase::SwitchOpening => {
                1. - open_ease(ramp(time, Duration::ZERO, OPEN))
            }
            Phase::EnterHolding
            | Phase::ExitHolding
            | Phase::WaitingForObs
            | Phase::SwitchHolding => 1.,
            _ => 0.,
        }
    }

    fn pure_memory_time(&self, now: Instant) -> Option<Duration> {
        let elapsed = self.elapsed(now);
        match self.phase {
            Phase::PureMemory => Some(elapsed),
            Phase::ExitClosing if PURE_EXIT + elapsed < PURE_END => Some(PURE_EXIT + elapsed),
            _ => None,
        }
    }

    fn advance(&mut self, now: Instant, ended: bool, recording: bool) -> Option<Phase> {
        use Phase::*;
        let (next, duration) = match self.phase {
            EnterClosing => (EnterHolding, CLOSE),
            EnterHolding => (
                EnterOpening,
                if self.style == ShutterStyle::Finale {
                    FINALE_HOLD
                } else {
                    ENTER_HOLD
                },
            ),
            EnterOpening => (Playing, OPEN),
            Playing if ended => (EndDelay, self.elapsed(now)),
            EndDelay => (PureMemory, END_DELAY),
            PureMemory => (ExitClosing, PURE_EXIT),
            ExitClosing => (ExitHolding, CLOSE),
            ExitHolding if recording => (WaitingForObs, EMPTY_HOLD),
            ExitHolding => (ExitOpening, EMPTY_HOLD),
            WaitingForObs if !recording => (ExitOpening, self.elapsed(now)),
            ExitOpening | SwitchOpening => (Finished, OPEN),
            SwitchClosing => (SwitchHolding, CLOSE),
            SwitchHolding => (SwitchOpening, EMPTY_HOLD),
            Playing | WaitingForObs | Finished => return None,
        };
        if self.elapsed(now) < duration {
            return None;
        }
        self.started += duration;
        self.phase = next;
        Some(next)
    }
}

pub(super) struct PlaybackFlow {
    clock: PhaseClock,
    content: Content,
}

enum Content {
    Preview {
        song: SongInfo,
        target: ChartTimeMs,
        restore: ChartTimeMs,
        recording: bool,
    },
    Switch(Option<Box<ChartView>>),
}

#[derive(Default)]
pub(super) struct SongInfo {
    id: String,
    title: String,
    artist: String,
    pub(super) illustration: String,
    pub(super) note_design: String,
    side: u8,
}

impl SongInfo {
    pub(super) fn snapshot(chart: &ChartView) -> Self {
        let Some(doc) = &chart.document else {
            return Self::default();
        };
        let Some(project) = &doc.project else {
            return Self {
                title: doc
                    .path()
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                ..Self::default()
            };
        };
        let folder = project
            .root()
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        let settings = project.load_songlist_settings().unwrap_or_default();
        let credits = &settings.difficulties[project.difficulty.index()];
        Self {
            id: if settings.id.trim().is_empty() {
                folder.to_string()
            } else {
                settings.id
            },
            title: project
                .metadata
                .title
                .as_deref()
                .filter(|title| !title.trim().is_empty())
                .unwrap_or(&folder)
                .to_owned(),
            artist: project
                .metadata
                .artist
                .as_deref()
                .unwrap_or_default()
                .trim()
                .to_owned(),
            illustration: credits.jacket_designer.trim().to_owned(),
            note_design: credits.chart_designer.trim().to_owned(),
            side: settings.side,
        }
    }

    fn shutter_style(&self, preferences: &Preferences) -> ShutterStyle {
        ShutterStyle::from_preference(preferences.selected_shutter.as_deref())
            .resolve(self.id.trim())
    }
}

impl PlaybackFlow {
    pub(super) fn is_preview(&self) -> bool {
        matches!(self.content, Content::Preview { .. })
    }

    fn jacket_side(&self) -> u8 {
        match &self.content {
            Content::Preview { song, .. } => song.side,
            Content::Switch(_) => 0,
        }
    }

    pub(super) fn preparing_preview(&self) -> bool {
        matches!(self.clock.phase, Phase::EnterHolding)
    }

    fn recording(&self) -> bool {
        matches!(
            self.content,
            Content::Preview {
                recording: true,
                ..
            }
        )
    }

    pub(super) fn draw(
        &self,
        frame: &mut Frame,
        layout: &Layout,
        now: Instant,
        window: &ViewportWindow,
    ) {
        let phase = self.clock.phase;
        let elapsed = self.clock.elapsed(now);
        let bounds = layout.bounds;
        if phase != Phase::Playing {
            frame.block(bounds);
        }
        if !frame.paints() || matches!(phase, Phase::Playing | Phase::EndDelay) {
            return;
        }
        if let Some(time) = self.clock.pure_memory_time(now) {
            draw_pure_memory(frame, layout.bounds, time);
        }
        let size = |sprite| window.graphics.overlay_size(sprite);
        let amount = self.clock.door_amount(now);
        let doors = shutter_rects(
            bounds,
            amount,
            self.clock.style,
            size(ShutterLeft),
            size(ShutterRight),
        );
        if let Some([left, right]) = doors.filter(|_| amount > 0.) {
            frame.overlay_image(right, ShutterRight, [255; 4], false);
            frame.overlay_image(left, ShutterLeft, [255; 4], false);
        }
        if let Content::Preview { song, .. } = &self.content {
            let u = shutter_unit(bounds);
            let info = match phase {
                Phase::EnterClosing => song_load_in(elapsed, u),
                Phase::EnterHolding => song_load_in(CLOSE, u),
                Phase::EnterOpening => Some(song_load_out(
                    elapsed,
                    doors.map_or(0., |[left, _]| left.width),
                )),
                _ => None,
            };
            if let Some(info) = info {
                draw_song_info(
                    frame,
                    layout,
                    song,
                    info,
                    self.clock.style,
                    size(ShutterShadow),
                );
            }
        }
    }
}

impl ViewportWindow {
    pub(in crate::platform) fn refresh_shutter_style(&mut self) {
        let (style, side) = match &self.ui.flow {
            Some(flow) => (flow.clock.style, flow.jacket_side()),
            None => {
                let song = SongInfo::snapshot(&self.chart);
                (song.shutter_style(&self.preferences), song.side)
            }
        };
        self.graphics.select_shutter(style, side);
        self.window.request_redraw();
    }

    pub(in crate::platform) fn start_player_preview(&mut self, now: Instant, recording: bool) {
        self.close_ui_panel();
        self.close_marking_menu();
        self.clear_focus();
        self.ui.held = None;
        self.ui.ignore_held_playback = true;
        self.ui.pressed = None;
        self.ui.slider = None;
        let restore = self.chart.time();
        let target = ChartTimeMs(
            self.chart
                .player_start_time()
                .0
                .saturating_sub(ENTRY_LEAD.as_millis() as i64),
        );
        self.chart.pause(now);
        self.chart.editor.cancel();
        self.chart.editor.select_creation_tool(Tool::Select);
        self.ui.playback.set(false, now, false);
        let song = SongInfo::snapshot(&self.chart);
        let style = song.shutter_style(&self.preferences);
        self.start_flow(
            now,
            Phase::EnterClosing,
            style,
            Content::Preview {
                song,
                target,
                restore,
                recording,
            },
        );
    }

    pub(in crate::platform) fn queue_ui_chart(&mut self, chart: ChartView) {
        let now = Instant::now();
        self.abort_playback_flow(now);
        self.close_ui_panel();
        self.chart.pause(now);
        self.chart.editor.cancel();
        let style = SongInfo::snapshot(&chart).shutter_style(&self.preferences);
        self.start_flow(
            now,
            Phase::SwitchClosing,
            style,
            Content::Switch(Some(Box::new(chart))),
        );
    }

    fn start_flow(&mut self, now: Instant, phase: Phase, style: ShutterStyle, content: Content) {
        let mut flow = PlaybackFlow {
            clock: PhaseClock {
                phase,
                started: now,
                style,
            },
            content,
        };
        self.graphics.select_shutter(style, flow.jacket_side());
        if phase == Phase::EnterClosing {
            self.chart.song_confirm_sound_for(style);
        }
        self.chart.shutter_sound_for(style, false);
        flow.clock.started = Instant::now().max(now);
        self.ui.flow = Some(flow);
        self.window.request_redraw();
    }

    pub(in crate::platform) fn abort_playback_flow(&mut self, now: Instant) {
        self.obs.cancel();
        let Some(flow) = self.ui.flow.take() else {
            return;
        };
        self.chart.stop_interface_sounds();
        if let Content::Preview { restore, .. } = flow.content {
            self.restore_editor_preview(restore, now);
        }
        self.refresh_shutter_style();
    }

    fn restore_editor_preview(&mut self, restore: ChartTimeMs, now: Instant) {
        self.chart.prepare_player_preview(restore, now);
        self.ui.playback.set(false, now, false);
        self.ui.held = None;
        self.ui.ignore_held_playback = true;
        self.playfield.reset_judgment_animation();
        self.update_status();
    }

    pub(in crate::platform) fn has_playback_flow(&self) -> bool {
        self.ui.flow.is_some()
    }

    pub(in crate::platform) fn playback_transition_active(&self) -> bool {
        self.ui
            .flow
            .as_ref()
            .is_some_and(|flow| flow.clock.phase != Phase::Playing)
    }

    pub(in crate::platform) fn update_playback_flow(&mut self, now: Instant) {
        let Some(mut flow) = self.ui.flow.take() else {
            self.chart.advance(now);
            return;
        };
        if flow.recording()
            && !self.obs.is_recording()
            && !matches!(flow.clock.phase, Phase::WaitingForObs | Phase::ExitOpening)
        {
            self.ui.flow = Some(flow);
            self.abort_playback_flow(now);
            return;
        }
        let ended = if matches!(flow.clock.phase, Phase::EnterOpening | Phase::Playing) {
            let reached_end = self.chart.advance_with_wrap(now, false);
            flow.clock.phase == Phase::Playing && reached_end
        } else {
            if matches!(
                flow.clock.phase,
                Phase::EndDelay | Phase::PureMemory | Phase::ExitClosing
            ) {
                self.chart.advance_track_phase(now);
            }
            false
        };
        let mut started_in_tick = false;
        while let Some(phase) =
            flow.clock
                .advance(now, ended, flow.recording() && self.obs.is_recording())
        {
            match phase {
                Phase::EnterHolding => {
                    let Content::Preview { target, .. } = flow.content else {
                        unreachable!()
                    };
                    self.ui.playback.set(true, now, false);
                    self.ui.combo_pulsed = None;
                    self.ui.last_combo = 0;
                    self.ui.last_nonzero_combo = 0;
                    self.ui.score_roll.snap(0);
                    self.playfield.reset_judgment_animation();
                    self.chart.prepare_player_preview(target, now);
                }
                Phase::EnterOpening => {
                    self.chart.shutter_sound_for(flow.clock.style, true);
                    self.chart.begin_player_preview(flow.clock.started);
                    started_in_tick = true;
                }
                Phase::ExitOpening | Phase::SwitchOpening => {
                    self.chart.shutter_sound_for(flow.clock.style, true);
                }
                Phase::EndDelay => self.chart.continue_track_scroll(flow.clock.started),
                Phase::PureMemory => self.chart.track_pure_sound(),
                Phase::ExitClosing => self.chart.shutter_sound_for(flow.clock.style, false),
                Phase::ExitHolding => {
                    let Content::Preview { restore, .. } = flow.content else {
                        unreachable!()
                    };
                    self.restore_editor_preview(restore, now);
                }
                Phase::WaitingForObs => self.obs.cancel(),
                Phase::SwitchHolding => {
                    let Content::Switch(ref mut chart) = flow.content else {
                        unreachable!()
                    };
                    self.install_chart(*chart.take().expect("queued chart"));
                    // Start the visible hold after the synchronous chart and skin swap.
                    flow.clock.started = Instant::now().max(now);
                }
                Phase::Finished => return,
                _ => {}
            }
        }
        if started_in_tick && matches!(flow.clock.phase, Phase::EnterOpening | Phase::Playing) {
            self.chart.advance_with_wrap(now, false);
        }
        self.ui.flow = Some(flow);
    }
}

fn shutter_rects(
    bounds: Rect,
    amount: f32,
    style: ShutterStyle,
    left: Option<[u32; 2]>,
    right: Option<[u32; 2]>,
) -> Option<[Rect; 2]> {
    let [lw, lh] = left.or(right)?;
    let [rw, rh] = right.unwrap_or([lw, lh]);
    let scale = (bounds.width / 1280.).max(bounds.height / 960.);
    let scaled = |w, h| {
        let factor = if h > 1050 { 1.5 } else { 1. };
        [w, h].map(|pixels| pixels as f32 * scale / factor)
    };
    let [lw, lh] = scaled(lw, lh);
    let [rw, rh] = scaled(rw, rh);
    let u = shutter_unit(bounds);
    let close_left = if style == ShutterStyle::UndyingMacula {
        -7. * u
    } else {
        0.
    };
    let y = shutter_top(bounds, u);
    Some([
        Rect::new(bounds.x + lerp(-lw, close_left, amount), y, lw, lh),
        Rect::new(bounds.right() - rw * amount, y, rw, rh),
    ])
}

fn shutter_unit(bounds: Rect) -> f32 {
    (bounds.width / 1280.).min(bounds.height / 960.)
}

fn shutter_top(bounds: Rect, u: f32) -> f32 {
    bounds.y - ((bounds.width / u - 1280.) / 2.5) * u
}

#[derive(Debug)]
struct SongLoad {
    shadow_alpha: f32,
    shadow_x: f32,
    jacket_alpha: f32,
    jacket_scale: f32,
    text_alpha: f32,
    text_x: f32,
}

fn song_load_in(elapsed: Duration, u: f32) -> Option<SongLoad> {
    let t = elapsed.checked_sub(Duration::from_millis(100))?;
    let progress = |ms| ramp(t, Duration::ZERO, Duration::from_millis(ms));
    Some(SongLoad {
        shadow_alpha: progress(400),
        shadow_x: lerp(-12. * u, 0., sine_out(progress(200))),
        jacket_alpha: progress(280),
        jacket_scale: lerp(0.95 * 1.4, 0.95, sine_out(progress(360))),
        text_alpha: progress(400),
        text_x: lerp(-50. * u, 0., sine_out(progress(400))),
    })
}

fn song_load_out(t: Duration, left_width: f32) -> SongLoad {
    let p = ramp(t, Duration::ZERO, OPEN);
    SongLoad {
        shadow_alpha: 1. - ramp(t, Duration::ZERO, OPEN / 2),
        shadow_x: -left_width * open_ease(p),
        jacket_alpha: 1. - p,
        jacket_scale: lerp(0.95, 1.5, p.powi(3)),
        text_alpha: 1. - p,
        text_x: 0.,
    }
}

fn draw_song_info(
    frame: &mut Frame,
    layout: &Layout,
    song: &SongInfo,
    info: SongLoad,
    style: ShutterStyle,
    shadow: Option<[u32; 2]>,
) {
    let bounds = layout.bounds;
    let [w, h] = [bounds.width, bounds.height];
    let u = shutter_unit(bounds);
    let cx = bounds.center()[0] - 3.5 * u;
    let cy = bounds.y + 350. * u;
    if let Some([sw, sh]) = shadow {
        let scale = (w / 1280.).max(h / 960.);
        let top = if style == ShutterStyle::Finale {
            82.
        } else {
            78.
        };
        frame.overlay_image(
            Rect::new(
                bounds.x + info.shadow_x,
                shutter_top(bounds, u) + top * u,
                sw as f32 * scale,
                sh as f32 * scale,
            ),
            ShutterShadow,
            white(info.shadow_alpha),
            false,
        );
    }
    let jacket = u * info.jacket_scale;
    frame.overlay_image(
        centered(
            [cx + 4. * jacket, cy + 4. * jacket],
            [522. * jacket, 523. * jacket],
        ),
        JacketBack,
        white(info.jacket_alpha * 200. / 255.),
        false,
    );
    frame.overlay_image(
        centered([cx, cy], [450. * jacket; 2]),
        Cover,
        white(info.jacket_alpha),
        false,
    );

    if info.text_alpha == 0. {
        return;
    }
    let color = white(info.text_alpha);
    let shadow = |alpha| [0, 0, 0, opacity(info.text_alpha * alpha / 255.)];
    let offset = [2. * u; 2];
    let title_w = w * 0.95;
    frame.hud_label_placed(
        centered([cx + info.text_x, bounds.y + 630. * u], [title_w, 140. * u]),
        song.title.as_str(),
        70. * u,
        color,
        TextEffect::OutlineShadow {
            outline: [130, 130, 130, color[3]],
            outline_radius: u,
            shadow: shadow(140.),
            shadow_offset: offset,
        },
        Align::Center,
        Font::Skin,
        HudLabelPlacement::CenterWithBackdrop {
            rect: centered([cx, bounds.y + 627. * u], [title_w, 58. * u]),
            sprite: TitleBack,
            color: white(info.text_alpha * 60. / 255.),
        },
    );

    let right = bounds.x
        + ((w * 0.5 - 290. * u) * layout.scale).floor() / layout.scale
        + 50. * u
        + info.text_x;
    let width = 360. * u;
    for (label, name, top, sizes, value_shadow) in [
        ("Music", song.artist.as_str(), [225., 245.], [20., 28.], 80.),
        (
            "Illustration",
            song.illustration.as_str(),
            [298., 318.],
            [20., 28.],
            80.,
        ),
        (
            "Note Design",
            song.note_design.as_str(),
            [470., 487.],
            [15., 21.],
            65.,
        ),
    ] {
        if name.is_empty() {
            continue;
        }
        for (value, y, size, font, effect) in [
            (
                label,
                top[0],
                sizes[0],
                Font::SkinLight,
                TextEffect::Shadow {
                    color: shadow(80.),
                    offset,
                },
            ),
            (
                name,
                top[1],
                sizes[1],
                Font::Skin,
                TextEffect::OutlineShadow {
                    outline: [130, 130, 130, color[3]],
                    outline_radius: u,
                    shadow: shadow(value_shadow),
                    shadow_offset: offset,
                },
            ),
        ] {
            let size = size * u;
            frame.hud_label_placed(
                Rect::new(right - width, bounds.y + y * u, width, size * 2.),
                value,
                size,
                color,
                effect,
                Align::Right,
                font,
                HudLabelPlacement::Top,
            );
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Pose {
    offset: [f32; 2],
    scale: [f32; 2],
    alpha: f32,
}

impl Pose {
    const fn new(offset: [f32; 2], scale: [f32; 2], alpha: f32) -> Self {
        Self {
            offset,
            scale,
            alpha,
        }
    }

    fn mix(self, end: Self, p: f32) -> Self {
        let xy = |from: [f32; 2], to: [f32; 2]| std::array::from_fn(|i| lerp(from[i], to[i], p));
        Self::new(
            xy(self.offset, end.offset),
            xy(self.scale, end.scale),
            lerp(self.alpha, end.alpha, p),
        )
    }
}

fn pure_memory_poses(time: Duration) -> [Pose; 6] {
    let p = |start, end| ramp(time, csb_frame(start), csb_frame(end));
    let track = |a: Pose, b, c, incoming, outgoing| a.mix(b, incoming).mix(c, outgoing);
    let exit = sine_out(p(180, 200));
    [
        Pose::new([0.; 2], [1.; 2], 51. / 255. * sine_out(p(0, 50))),
        track(
            Pose::new([0.; 2], [2.5, 375.], 0.),
            Pose::new([0.; 2], [1.3, 150.], 153. / 255.),
            Pose::new([0.; 2], [2., 300.], 0.),
            cubic_out(p(0, 40)),
            exit,
        ),
        track(
            Pose::new([-340., -140.], [1.; 2], 0.),
            Pose::new([0., -90.], [1.; 2], 1.),
            Pose::new([140., -140.], [1.; 2], 0.),
            quad_out(p(0, 40)),
            exit,
        ),
        track(
            Pose::new([340., 170.], [1.; 2], 0.),
            Pose::new([0., 90.], [1.; 2], 1.),
            Pose::new([-140., 140.], [1.; 2], 0.),
            cubic_out(p(0, 40)),
            exit,
        ),
        track(
            Pose::new([0.; 2], [1.5; 2], 0.),
            Pose::new([0.; 2], [0.67; 2], 1.),
            Pose::new([0.; 2], [1.; 2], 0.),
            sine_out(p(10, 40)),
            p(175, 195).powi(3),
        ),
        track(
            Pose::new([0.; 2], [2.; 2], 0.),
            Pose::new([0.; 2], [1.; 2], 1.),
            Pose::new([0.; 2], [2.; 2], 0.),
            sine_out(p(20, 40)),
            p(170, 195).powi(2),
        ),
    ]
}

fn draw_pure_memory(frame: &mut Frame, bounds: Rect, time: Duration) {
    let [black, poses @ ..] = pure_memory_poses(time);
    let [cx, cy] = bounds.center();
    let k = (bounds.width / 1280.).min(bounds.height / 720.);
    frame.fill(bounds, [0, 0, 0, opacity(black.alpha)]);
    for ((sprite, [w, h]), pose) in [
        (EndBackPure, [1286., 1.]),
        (EndStripeTopPure, [1673., 31.]),
        (EndStripeBottomPure, [1675., 31.]),
        (EndMidPure, [1049., 1049.]),
        (ClearPure, [837., 103.]),
    ]
    .into_iter()
    .zip(poses)
    {
        let mut width = w * pose.scale[0] * k;
        let mut height = h * pose.scale[1] * k;
        if sprite == EndBackPure {
            width = width.max(bounds.width);
        } else if sprite == ClearPure && width > bounds.width * 0.94 {
            let limited = bounds.width * 0.94;
            height *= limited / width;
            width = limited;
        }
        let center = [cx + pose.offset[0] * k, cy + pose.offset[1] * k];
        frame.overlay_image(
            centered(center, [width, height]),
            sprite,
            white(pose.alpha),
            false,
        );
    }
}

fn centered([x, y]: [f32; 2], [w, h]: [f32; 2]) -> Rect {
    Rect::new(x - w * 0.5, y - h * 0.5, w, h)
}

fn opacity(alpha: f32) -> u8 {
    (alpha * 255.).round() as u8
}

fn white(alpha: f32) -> Color {
    [255, 255, 255, opacity(alpha)]
}

fn ramp(time: Duration, start: Duration, end: Duration) -> f32 {
    (time.saturating_sub(start).as_secs_f32() / (end - start).as_secs_f32()).min(1.)
}

fn lerp(from: f32, to: f32, p: f32) -> f32 {
    (to - from) * p + from
}

fn cubic_out(p: f32) -> f32 {
    1. - (1. - p).powi(3)
}

fn quad_out(p: f32) -> f32 {
    1. - (1. - p).powi(2)
}

fn open_ease(p: f32) -> f32 {
    p.powf(1.5)
}

fn sine_out(p: f32) -> f32 {
    (p * FRAC_PI_2).sin()
}
