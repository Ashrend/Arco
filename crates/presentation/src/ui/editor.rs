use super::{
    Action, Align, EditMark, Elevation, Font, Frame, Layout, Paint, Panel, Rect, Sprite,
    TextEffect, TextField, ToastKind, ToastView,
};
use crate::ui::i18n::Text;

pub struct EditorHud<'a> {
    pub brand_badge: Option<BottomBarBadge<'a>>,
    pub chart_loaded: bool,
    pub chrome_opacity: f32,
    pub project: bool,
    pub playing: bool,
    pub full_window: bool,
    pub pressed: Option<Action>,
    pub density: f32,
    pub clock: i64,
    pub chart_clock: bool,
    pub progress: f32,
    pub score: u64,
    pub combo: u64,
    /// The displayed value while `combo` is 0. The combo updater does not rewrite the
    /// string on a break, so the last number stays on screen in the broken state.
    pub combo_break_from: u64,
    pub combo_pulse: f32,
    pub combo_color: [u8; 4],
    pub rate: u16,
    pub velocity: u32,
    pub offset: i64,
    pub bpm: f32,
    pub group: String,
    pub title: &'a str,
    pub artist: &'a str,
    pub rating: &'a str,
    pub difficulty: Option<usize>,
    pub difficulty_menu_open: bool,
    pub can_undo: bool,
    pub can_redo: bool,
    pub watch: bool,
    pub auto: bool,
    pub spectrum: bool,
    pub sort_by_type: bool,
    pub mcp_active: bool,
    pub active_panel: Option<Panel>,
    pub has_proposal: bool,
    pub focused: Option<(TextField, &'a str, EditMark)>,
}

#[derive(Clone, Copy)]
pub struct BottomBarBadge<'a> {
    pub detail: &'a str,
    pub width: f32,
}

impl BottomBarBadge<'_> {
    pub const BRAND: &'static str = "Arco";
    pub const BRAND_SIZE: f32 = 13.5;
    pub const DETAIL_SIZE: f32 = 10.5;
    const LINE_GAP: f32 = 2.;

    fn draw(self, frame: &mut Frame, rect: Rect) {
        frame.strong_text(
            Rect::new(rect.x, rect.y, rect.width, Self::BRAND_SIZE),
            Self::BRAND,
            Self::BRAND_SIZE,
            frame.colors.text,
            Align::Right,
        );
        frame.tabular_text(
            Rect::new(
                rect.x,
                rect.bottom() - Self::DETAIL_SIZE,
                rect.width,
                Self::DETAIL_SIZE,
            ),
            self.detail,
            Self::DETAIL_SIZE,
            frame.colors.secondary,
            Align::Right,
        );
    }
}

pub struct BottomBarLayout {
    pub bar: Rect,
    pub exit: Rect,
    pub badge: Rect,
    rate: Rect,
    scale: f32,
}

pub fn bottom_bar_layout(layout: &Layout, badge_width: f32) -> BottomBarLayout {
    let height = layout.bar_height;
    let bar = Rect::new(
        0.,
        layout.bounds.height - height,
        layout.bounds.width,
        height,
    );
    let scale = (height / 64.).clamp(1., 1.35);
    let button = 48. * scale;
    let exit = Rect::new(
        bar.right() - 12. * scale - button,
        bar.center()[1] - button * 0.5,
        button,
        button,
    );
    let badge_height =
        BottomBarBadge::BRAND_SIZE + BottomBarBadge::LINE_GAP + BottomBarBadge::DETAIL_SIZE;
    let badge = Rect::new(
        exit.x - 14. - badge_width,
        bar.center()[1] - badge_height * 0.5,
        badge_width,
        badge_height,
    );
    let rate_right = if badge_width > 0. {
        badge.x - 16.
    } else {
        exit.x - 22. * scale
    };
    let rate_height = 42. * scale;
    let rate_width = 114. * scale;
    let rate = Rect::new(
        rate_right - rate_width,
        bar.center()[1] - rate_height * 0.5,
        rate_width,
        rate_height,
    );
    BottomBarLayout {
        bar,
        exit,
        badge,
        rate,
        scale,
    }
}

impl EditorHud<'_> {
    fn panel_active(&self, panel: Panel) -> bool {
        self.active_panel == Some(panel)
            || (panel == Panel::AgentMcp && (self.mcp_active || self.has_proposal))
            || (panel == Panel::Settings
                && matches!(
                    self.active_panel,
                    Some(Panel::Volume | Panel::Skin | Panel::Hotkeys | Panel::Grid)
                ))
    }
}

pub fn editor_hud(frame: &mut Frame, layout: &Layout, state: &EditorHud<'_>) {
    let player = layout.player;
    let editor_scale = layout.bounds.width / 1920.;
    let preview_scale = preview_hud_scale(layout);
    let skin_scale = lerp(editor_scale, preview_scale, player);
    if !state.chart_loaded && player < 1. {
        frame.slide_layer([0., -24. * player], 1. - player, false, |frame| {
            frame.skin_layer(editor_scale, |frame| {
                let banner = Rect::new(0., -37.3, 1920., 521.1);
                frame.image(banner, Sprite::Tutorial);
            });
        });
    }
    if player < 1. {
        editor_bars(frame, layout, state);
    }
    let combo_width = layout.bounds.width / preview_scale;
    let combo_height = layout.bounds.height / preview_scale;
    let song = SongPanelGeometry::new(combo_width, player);
    let button_y = if player == 1. {
        TOP_MARGIN
    } else {
        song.info.y * (preview_scale / skin_scale)
    };
    frame.skin_layer(skin_scale, |frame| {
        playback_button(frame, state, player, button_y);
    });
    frame.skin_layer(preview_scale, |frame| {
        song_panel(frame, state, player, combo_width, song);
    });
    frame.skin_layer(preview_scale, |frame| {
        combo_label(frame, state, combo_width, combo_height);
    });
}

pub fn editor_toasts<'a>(
    frame: &mut Frame,
    layout: &Layout,
    toasts: impl DoubleEndedIterator<Item = ToastView<'a>>,
) {
    const MARGIN: f32 = 18.;
    const GAP: f32 = 12.;
    const BODY: f32 = 22.;
    const TEXT_INSET: f32 = 70.;
    let chrome = 1. - layout.player;
    let right = layout.bounds.right() - MARGIN - chrome * layout.right_rail;
    let left = MARGIN + chrome * layout.left_rail;
    let available = right - left;
    if available <= TEXT_INSET {
        return;
    }
    let mut bottom = layout.bounds.bottom() - MARGIN - layout.bar_height * chrome;
    let max_height = ((bottom - MARGIN - layout.bar_height * chrome - 2. * GAP) / 3.).max(64.);
    for toast in toasts.rev() {
        let measure = |character: char| BODY * if character.is_ascii() { 0.58 } else { 1. };
        let width = (toast
            .message
            .lines()
            .map(|line| line.chars().map(measure).sum::<f32>())
            .fold(0., f32::max)
            + TEXT_INSET)
            .clamp(340., 520.)
            .min(available);
        let line_width = (width - TEXT_INSET).max(1.);
        let lines = toast
            .message
            .lines()
            .map(|line| {
                let mut lines = 1.;
                let mut used = 0.;
                for word in line.split_inclusive(char::is_whitespace) {
                    let length = word.chars().map(measure).sum::<f32>();
                    if used > 0. && used + length > line_width {
                        lines += 1.;
                        used = 0.;
                    }
                    if length > line_width {
                        let extra = (length / line_width).ceil() - 1.;
                        lines += extra;
                        used = length - extra * line_width;
                    } else {
                        used += length;
                    }
                }
                lines
            })
            .sum::<f32>();
        let height = (38. + lines * 27.).clamp(65., max_height.max(65.));
        let card = Rect::new(right - width, bottom - height, width, height);
        bottom = card.y - GAP;
        let (sprite, color) = match toast.kind {
            ToastKind::Success => (Sprite::ToastSuccess, frame.colors.success),
            ToastKind::Error => (Sprite::ToastError, frame.colors.error),
            ToastKind::Warning => (Sprite::ToastWarning, frame.colors.warning),
            ToastKind::Info => (Sprite::ToastInfo, frame.colors.info),
        };
        frame.motion_layer(
            [0., toast.offset_y],
            [0.; 2],
            1.,
            toast.alpha,
            true,
            |frame| {
                frame.region(card, Action::DismissToast(toast.id));
                if !frame.paints() {
                    return;
                }
                frame.shadow(card, Elevation::Flyout);
                frame.acrylic(card);
                frame.tint(
                    Rect::new(card.x + 15., card.y + 14., 28., 28.),
                    sprite,
                    color,
                );
                frame.emit(Paint::Label {
                    rect: Rect::new(card.x + 54., card.y + 11., line_width, height - 33.),
                    value: toast.message.into(),
                    size: BODY,
                    color: frame.colors.text,
                    align: Align::Left,
                    font: Font::Regular,
                    edit: None,
                    fit: true,
                });
                let start = [card.x + 16., card.bottom() - 11.];
                let span = card.width - 32.;
                frame.line(start, [start[0] + span, start[1]], 3., frame.colors.stroke);
                if toast.progress > 0. {
                    frame.line(
                        start,
                        [start[0] + span * toast.progress, start[1]],
                        3.,
                        color,
                    );
                }
            },
        );
    }
}

/// Places the combo below the viewport center in 1920×1080 design units from the top left.
fn combo_label(frame: &mut Frame, state: &EditorHud<'_>, combo_width: f32, combo_height: f32) {
    if !frame.paints() || state.combo < 2 {
        return;
    }
    const SIZE: f32 = 115.0 * 1.5;
    const SPACING: f32 = -1.5;
    const OFFSET_Y: f32 = 60.0 * 1.5;
    let center_x = combo_width * 0.5;
    let center_y = combo_height * 0.5 + OFFSET_Y;
    frame.hud_label_spaced(
        Rect::new(center_x - 375.0, center_y - 225.0, 750.0, 450.0),
        state.combo.to_string(),
        SIZE,
        SPACING,
        state.combo_color,
        TextEffect::None,
        Align::Center,
        Font::SkinCombo,
        false,
    );
}

pub fn welcome_card(frame: &mut Frame, layout: &Layout) {
    let locale = frame.font_locale;
    let [x, y] = layout.bounds.center();
    let card_w = 680.0f32.min((layout.bounds.width - 80.).max(360.));
    let card_h = 276.;
    let card = Rect::new(x - card_w * 0.5, y - card_h * 0.5, card_w, card_h);
    frame.shadow(card, Elevation::Card);
    frame.surface(card);
    frame.block(card);
    frame.strong_text(
        Rect::new(card.x + 36., card.y + 32., card.width - 72., 54.),
        Text::WelcomeToArco.get(locale),
        38.,
        frame.colors.text,
        Align::Left,
    );
    frame.text(
        Rect::new(card.x + 36., card.y + 98., card.width - 72., 40.),
        Text::WelcomeDescription.get(locale),
        25.,
        frame.colors.secondary,
        Align::Left,
    );
    frame.dialog_button(
        Rect::new(card.x + 36., card.bottom() - 86., 304., 54.),
        Action::Open,
        Text::OpenChartFolder.get(locale),
        true,
        true,
    );
}

const PLAY_END: f32 = 189.;
const CSB: f32 = 1.5;
const EDIT_INFO_SCALE: f32 = 0.76;
const EDIT_TOP_MARGIN: f32 = 20.0;
const TOP_MARGIN: f32 = 20.0 * CSB;
const INFO_RIGHT_OFFSET: f32 = 25.0 * CSB;
const INFO_WIDTH: f32 = 616.0 * 0.67 * CSB;
const INFO_HEIGHT: f32 = 314.0 * 0.67 * CSB;
pub const CUTOFF_SLOPE: f32 = 1.0;
const CUTOFF_SPRITES: [Sprite; 5] = [
    Sprite::CutoffPast,
    Sprite::CutoffPresent,
    Sprite::CutoffFuture,
    Sprite::CutoffBeyond,
    Sprite::CutoffEternal,
];
const DIFFICULTY_OUTLINES: [[u8; 4]; 5] = [
    [22, 83, 101, 255],
    [25, 74, 8, 255],
    [82, 24, 77, 255],
    [90, 8, 19, 255],
    [93, 78, 118, 255],
];

fn preview_hud_scale(layout: &Layout) -> f32 {
    (layout.bounds.width / 1920.).min(layout.bounds.height / 1080.)
}

struct SongPanelGeometry {
    scale: f32,
    right: f32,
    info: Rect,
    cutoff: Rect,
}

impl SongPanelGeometry {
    fn new(hud_width: f32, player: f32) -> Self {
        let scale = lerp(EDIT_INFO_SCALE, 1.0, player);
        let top = lerp(EDIT_TOP_MARGIN, TOP_MARGIN, player);
        // The CSB root is +25 past the window edge so cutoff_dia sits flush right.
        let right = hud_width + INFO_RIGHT_OFFSET * scale;
        let width = INFO_WIDTH * scale;
        let info = Rect::new(right - width, top, width, INFO_HEIGHT * scale);
        // cutoff_dia in IngameUIRight.csb has size (226,49) at scale 0.67.
        let seam = top + 134.0 * 0.67 * CSB * scale;
        let cutoff_width = 226.0 * 0.67 * CSB * scale;
        let cutoff = Rect::new(
            hud_width - cutoff_width,
            seam,
            cutoff_width,
            49.0 * 0.67 * CSB * scale,
        );
        Self {
            scale,
            right,
            info,
            cutoff,
        }
    }

    fn cover(&self) -> Rect {
        // Expand slightly past the jacket placeholder in the 616x314 SongInfo texture.
        let s_info = self.info.width / 616.0;
        let size = 131.6 * s_info;
        Rect::new(
            self.info.x + 96.7 * s_info,
            self.info.y + 170.7 * s_info,
            size,
            size,
        )
    }
}

/// Left edge of the song info panel in layout units.
pub fn song_info_left(layout: &Layout) -> f32 {
    let scale = preview_hud_scale(layout);
    SongPanelGeometry::new(layout.bounds.width / scale, layout.player)
        .info
        .x
        * scale
}

/// Bounds of the song cover in layout units.
pub fn song_cover_rect(layout: &Layout) -> Rect {
    song_panel_rect(layout, |song| song.cover())
}

/// Bounds of the game's difficulty ribbon in layout units.
pub fn song_difficulty_cutoff(layout: &Layout) -> Rect {
    song_panel_rect(layout, |song| song.cutoff)
}

fn song_panel_rect(layout: &Layout, rect: impl FnOnce(SongPanelGeometry) -> Rect) -> Rect {
    let scale = preview_hud_scale(layout);
    let rect = rect(SongPanelGeometry::new(
        layout.bounds.width / scale,
        layout.player,
    ));
    Rect::new(
        rect.x * scale,
        rect.y * scale,
        rect.width * scale,
        rect.height * scale,
    )
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_rect(a: Rect, b: Rect, t: f32) -> Rect {
    Rect::new(
        lerp(a.x, b.x, t),
        lerp(a.y, b.y, t),
        lerp(a.width, b.width, t),
        lerp(a.height, b.height, t),
    )
}

fn playback_button(frame: &mut Frame, state: &EditorHud<'_>, player: f32, y: f32) {
    // At full HUD blend:
    // size=(237, 99), pos=(-117, -20) scaled by 1.5 in 1920x1080 space.
    let pause_x = -117.0 * CSB;
    let pause_w = 237.0 * CSB;
    let pause_h = 99.0 * CSB;
    let pause_right = pause_x + pause_w;
    let pause = lerp_rect(
        Rect::new(-65., y, 254., 100.),
        Rect::new(pause_x, y, pause_w, pause_h),
        player,
    );
    let pause_hit = lerp_rect(
        Rect::new(0., y, PLAY_END, 100.),
        Rect::new(0., y, pause_right, pause_h),
        player,
    );
    let button = match (state.playing, state.pressed == Some(Action::PlayInPlayer)) {
        (false, false) => Sprite::Play,
        (false, true) => Sprite::PlayDown,
        (true, false) => Sprite::Pause,
        (true, true) => Sprite::PauseDown,
    };
    frame.image(pause, button);
    frame.region(pause_hit, Action::PlayInPlayer);
}

fn song_panel(
    frame: &mut Frame,
    state: &EditorHud<'_>,
    player: f32,
    hud_width: f32,
    song: SongPanelGeometry,
) {
    let SongPanelGeometry {
        scale,
        right: rx,
        info,
        cutoff,
    } = song;
    frame.block(info);
    frame.image(info, Sprite::SongInfo);

    let edit_interactive = !state.full_window && player < 0.01;
    let s_info = info.width / 616.0;
    let diff_idx = state.difficulty.unwrap_or(2).min(4);
    if frame.paints() {
        // Anchor the score to the top left of the 616×314 reference panel in both modes.
        let score_size = 83.0 * s_info;
        let score_left = info.x + 123.9 * s_info;
        let score_cy = info.y + 81.2 * s_info;
        let score_h = 100.0 * s_info;
        let score_w = (info.right() - score_left).max(460.0 * s_info);
        let score_rect = Rect::new(score_left, score_cy - score_h * 0.5, score_w, score_h);
        let score_effect = TextEffect::OutlineShadow {
            outline: [80, 60, 90, 255],
            outline_radius: 1.5 * s_info,
            shadow: [0, 0, 0, 64],
            shadow_offset: [3.0 * s_info; 2],
        };
        frame.hud_label(
            score_rect,
            format!("{:08}", state.score),
            score_size,
            [255; 4],
            score_effect,
            Align::Left,
            Font::Score,
            false,
        );
    }

    let progress_start = rx - 409.0 * CSB * scale;
    let progress = Rect::new(
        progress_start,
        cutoff.y - 4. * scale,
        hud_width - progress_start,
        8. * scale,
    );

    let cover = song.cover();
    frame.image(cover, Sprite::Cover);
    frame.control(cover, Action::Open, edit_interactive);

    let text_x = info.x + 248.0 * s_info;
    let text_w = (307.5 * s_info).min((hud_width - text_x - 14.0 * scale).max(80.0 * scale));
    let title_rect = Rect::new(
        text_x,
        info.y + (217.5 - 22.5) * s_info,
        text_w,
        45.0 * s_info,
    );
    let artist_rect = Rect::new(
        text_x,
        info.y + (259.5 - 18.0) * s_info,
        text_w,
        36.0 * s_info,
    );
    let song_shadow = TextEffect::Shadow {
        color: [0, 0, 0, 64],
        offset: [3.0 * s_info; 2],
    };
    let fields = [
        (
            title_rect,
            TextField::Title,
            state.title,
            "名称",
            30.0 * s_info,
            Font::Skin,
            song_shadow,
        ),
        (
            artist_rect,
            TextField::Artist,
            state.artist,
            "曲师",
            24.0 * s_info,
            Font::SkinSemibold,
            song_shadow,
        ),
    ];
    for (rect, field, value, placeholder, size, font, effect) in fields {
        if edit_interactive {
            frame.control(rect, Action::Edit(field), state.project);
        }
        if !frame.paints() {
            continue;
        }
        let start = frame.paint.len();
        if let Some((_, text, edit)) = state.focused.filter(|(active, ..)| *active == field) {
            frame.paint.push(Paint::Label {
                rect,
                value: text.into(),
                size,
                color: [255; 4],
                align: Align::Left,
                font,
                edit: Some(edit),
                fit: false,
            });
            continue;
        }
        if !value.is_empty() {
            frame.hud_label_fitted(rect, value, size, [255; 4], effect, Align::Left, font);
        } else if player < 1. {
            frame.paint.push(Paint::Label {
                rect,
                value: placeholder.into(),
                size,
                color: [255, 255, 255, 128],
                align: Align::Left,
                font,
                edit: None,
                fit: false,
            });
        }
        if player > 0. && value.is_empty() {
            frame.fade_from(start, 1. - player);
        }
    }

    let ribbon_action = Action::DifficultyOptions;
    let mut brightness = 255;
    if edit_interactive {
        // The seek strip covers the top of the ribbon. Start the hit inside the slanted edge.
        let y = progress.center()[1] - 9.0 * scale + 18.0 * scale;
        let x = cutoff.x + (cutoff.bottom() - y) * CUTOFF_SLOPE;
        let ribbon_hit = Rect::new(x, y, cutoff.right() - x, cutoff.bottom() - y);
        frame.control(ribbon_hit, ribbon_action, state.project);
        if state.project {
            let highlight = if state.difficulty_menu_open || state.pressed == Some(ribbon_action) {
                1.0
            } else {
                frame.hover_amount(ribbon_hit, ribbon_action)
            };
            brightness = (246.0 + 9.0 * highlight).round() as u8;
        }
    }
    frame.tint(
        cutoff,
        CUTOFF_SPRITES[diff_idx],
        [brightness, brightness, brightness, 255],
    );

    if frame.paints() {
        let dl_cx = rx - 84.0 * CSB * scale;
        let dl_cy = cutoff.center()[1];
        let dl_w = 162.0 * scale;
        let dl_h = 29.0 * CSB * scale;
        let badge_rect = Rect::new(dl_cx - dl_w * 0.5, dl_cy - dl_h * 0.5, dl_w, dl_h);
        let rating = state.rating.trim();
        let size = 18.0 * CSB * scale;
        if !rating.is_empty() {
            frame.hud_label_fitted(
                badge_rect,
                rating,
                size,
                [255; 4],
                TextEffect::Outline {
                    color: DIFFICULTY_OUTLINES[diff_idx],
                    radius: 1.5 * scale,
                },
                Align::Center,
                Font::Difficulty,
            );
        } else if player < 1. {
            let start = frame.paint.len();
            frame.emit(Paint::Label {
                rect: badge_rect,
                value: "难度".into(),
                size,
                color: [255, 255, 255, 128],
                align: Align::Center,
                font: Font::Difficulty,
                edit: None,
                fit: false,
            });
            if player > 0. {
                frame.fade_from(start, 1. - player);
            }
        }
    }

    // Paint progress last so it covers the difficulty ribbon where they overlap.
    frame.seek_slider(
        progress,
        state.progress,
        state.chart_loaded && edit_interactive,
        state.full_window || player > 0.5,
        scale,
    );
}

fn editor_bars(frame: &mut Frame, layout: &Layout, state: &EditorHud<'_>) {
    let player = layout.player;
    let opacity = ((1. - player) * state.chrome_opacity).clamp(0., 1.);
    let interactive = !state.full_window && player < 0.01;
    let height = layout.bounds.height;
    let width = layout.bounds.width;
    let rail = layout.right_rail;
    let right = width - rail;
    let bar = layout.bar_height;
    let bottom = height - bar;
    let left_shift = layout.left_rail * player;
    let right_shift = rail * player;
    let rail_top = bar * (1. - player);
    let rail_height = (height - 2. * rail_top).max(0.);

    // Left rail slides left flush with the viewport edge.
    frame.motion_layer(
        [-left_shift, 0.],
        [0.; 2],
        1.,
        opacity,
        interactive,
        |frame| {
            let rect = Rect::new(0., rail_top, layout.left_rail, rail_height);
            frame.mica_bar(rect);
            frame.block_editor_chrome(rect);
            frame.fill(
                Rect::new(layout.left_rail - 1.5, rail_top, 1.5, rail_height),
                frame.colors.stroke,
            );
            left_bar(frame, layout, state);
        },
    );

    // Right rail slides right flush with the viewport edge.
    frame.motion_layer(
        [right_shift, 0.],
        [0.; 2],
        1.,
        opacity,
        interactive,
        |frame| {
            let rect = Rect::new(right, rail_top, rail, rail_height);
            frame.mica_bar(rect);
            frame.block_editor_chrome(rect);
            frame.fill(
                Rect::new(right, rail_top, 1.5, rail_height),
                frame.colors.stroke,
            );
            let top = song_panel_rect(layout, |song| song.info)
                .bottom()
                .max(rail_top)
                + 12.;
            let scale = (rail / 100.).min((bottom - top) / 508.).max(0.01);
            let icon_size = 68. * scale;
            let icon_x = right + (rail - icon_size) * 0.5;
            let pitch = 82. * scale;
            for (index, (action, sprite, active, enabled)) in [
                (
                    Action::Show(Panel::Timing),
                    Sprite::Timeline,
                    state.panel_active(Panel::Timing),
                    true,
                ),
                (
                    Action::Show(Panel::Faults),
                    Sprite::Check,
                    state.panel_active(Panel::Faults),
                    true,
                ),
                (
                    Action::Show(Panel::ProjectSettings),
                    Sprite::Songlist,
                    state.panel_active(Panel::ProjectSettings),
                    state.project && !state.full_window,
                ),
                (
                    Action::Show(Panel::AgentMcp),
                    Sprite::Agent,
                    state.panel_active(Panel::AgentMcp),
                    !state.full_window,
                ),
                (
                    Action::Show(Panel::ExternalTools),
                    Sprite::ExternalTools,
                    state.panel_active(Panel::ExternalTools),
                    !state.full_window,
                ),
                (
                    Action::ToggleSpectrum,
                    Sprite::Spectrum,
                    state.spectrum,
                    !state.full_window,
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let rect = Rect::new(icon_x, top + index as f32 * pitch, icon_size, icon_size);
                frame.icon_button(rect, action, sprite, active, enabled);
                if action == Action::Show(Panel::AgentMcp) && state.has_proposal && frame.paints() {
                    let dot = 10. * scale;
                    let badge = Rect::new(
                        rect.right() - dot - 7. * scale,
                        rect.y + 7. * scale,
                        dot,
                        dot,
                    );
                    frame.tint(badge.outset(2.5 * scale), Sprite::Thumb, frame.colors.layer);
                    frame.tint(badge, Sprite::Thumb, frame.colors.accent);
                }
            }
        },
    );

    // Top bar slides upward off-screen.
    frame.motion_layer(
        [0., -bar * player],
        [0.; 2],
        1.,
        opacity,
        interactive,
        |frame| {
            let rect = Rect::new(0., 0., width, bar);
            frame.mica_bar(rect);
            frame.block_editor_chrome(rect);
            frame.fill(Rect::new(0., bar - 1.5, width, 1.5), frame.colors.stroke);
            top_bar(frame, layout, state);
        },
    );

    // Bottom bar slides downward off-screen.
    frame.motion_layer(
        [0., bar * player],
        [0.; 2],
        1.,
        opacity,
        interactive,
        |frame| {
            let BottomBarLayout {
                bar: rect,
                exit,
                badge,
                rate,
                scale,
            } = bottom_bar_layout(layout, state.brand_badge.map_or(0., |badge| badge.width));
            frame.mica_bar(rect);
            frame.block_editor_chrome(rect);
            frame.fill(Rect::new(0., bottom, width, 1.5), frame.colors.stroke);
            let left_content = Rect::new(0., rect.y, (rate.x - 10. * scale).max(0.), rect.height);
            let draw_left =
                |frame: &mut Frame| draw_bottom_controls(frame, state, scale, exit, rate);
            if left_content.right() < 672. * scale {
                frame.clip_layer(left_content, draw_left);
            } else {
                draw_left(frame);
            }
            frame.tabular_button(
                rate,
                Action::Rate,
                &frame.label_value(|| format!("{}%", state.rate)),
                24.,
                true,
                false,
            );
            if let Some(brand) = state.brand_badge {
                brand.draw(frame, badge);
            }
            frame.icon(exit, Action::Exit, Sprite::Power, false);
        },
    );
}

fn draw_bottom_controls(
    frame: &mut Frame,
    state: &EditorHud<'_>,
    scale: f32,
    exit: Rect,
    rate: Rect,
) {
    let locale = frame.font_locale;
    let y = exit.y;
    let btn_h = exit.height;
    let ctrl_y = rate.y;
    let ctrl_h = rate.height;
    let mut lx = 12. * scale;
    for (action, sprite, enabled) in [
        (Action::Undo, Sprite::Undo, state.can_undo),
        (Action::Redo, Sprite::Redo, state.can_redo),
    ] {
        let rect = Rect::new(lx, y, btn_h, btn_h);
        frame.tool_button(rect, action, false, enabled);
        frame.tint(
            rect.inset(9. * scale),
            sprite,
            if enabled {
                frame.colors.text
            } else {
                frame.colors.disabled
            },
        );
        lx += btn_h + 8. * scale;
    }
    lx += 28. * scale;
    let density_label_w = 108. * scale;
    frame.text(
        Rect::new(lx, y, density_label_w, btn_h),
        Text::Subdivision.get(locale),
        24.,
        frame.colors.secondary,
        Align::Left,
    );
    lx += density_label_w + 8. * scale;
    let density = frame.label_value(|| state.density.to_string());
    let field_w = 112. * scale;
    edit_field(
        frame,
        state,
        Rect::new(lx, ctrl_y, field_w, ctrl_h),
        TextField::Density,
        &density,
        true,
    );
    lx += field_w + 34. * scale;
    let group_label_w = 132. * scale;
    frame.text(
        Rect::new(lx, y, group_label_w, btn_h),
        Text::ActiveGroup.get(locale),
        24.,
        frame.colors.secondary,
        Align::Left,
    );
    lx += group_label_w + 8. * scale;
    frame.button(
        Rect::new(lx, ctrl_y, 118. * scale, ctrl_h),
        Action::Show(Panel::Groups),
        &state.group,
        24.,
        state.chart_loaded,
        false,
    );

    let rate_label_w = 158. * scale;
    let rate_label_x = (rate.x - 10. * scale - rate_label_w).max(lx + 130. * scale);
    frame.text(
        Rect::new(
            rate_label_x,
            y,
            (rate.x - 10. * scale - rate_label_x).max(0.),
            btn_h,
        ),
        Text::PlaybackRate.get(locale),
        24.,
        frame.colors.secondary,
        Align::Right,
    );
}

fn top_bar(frame: &mut Frame, layout: &Layout, state: &EditorHud<'_>) {
    let locale = frame.font_locale;
    let scale = (layout.bar_height / 64.).clamp(1.0, 1.35);
    let height = 42. * scale;
    let y = (layout.bar_height - height) * 0.5;
    let width = layout.bounds.width;
    let start_x = width * (PLAY_END / 1920.) + 20.;
    let available = (song_info_left(layout) - 20. - start_x).max(200.);
    let labels = [
        (
            Text::ScrollSpeed.get(locale),
            TextField::Velocity,
            108.0f32 * scale,
        ),
        (
            Text::BaseBpm.get(locale),
            TextField::BaseBpm,
            114.0f32 * scale,
        ),
        (Text::Offset.get(locale), TextField::Offset, 56.0f32 * scale),
        (
            if state.chart_clock {
                Text::ChartTime.get(locale)
            } else {
                Text::AudioTime.get(locale)
            },
            TextField::Time,
            108.0f32 * scale,
        ),
    ];
    let fixed_labels: f32 = labels.iter().map(|(_, _, w)| *w).sum();
    let label_gap = 8. * scale;
    let swap_gap = 10. * scale;
    let min_group_gap = 20. * scale;
    let base_overhead = fixed_labels + 4. * label_gap + swap_gap + height;
    let ideal_entry = 112. * scale;
    let min_slider = 80. * scale;
    let max_entry_budget =
        ((available - base_overhead - 3. * min_group_gap - min_slider - 10. * scale) / 4.)
            .max(72. * scale);
    let entry_width = ideal_entry.min(max_entry_budget);
    let remaining = (available - base_overhead - 4. * entry_width).max(0.);
    let slider_budget = (remaining - 3. * min_group_gap - 10. * scale).max(0.);
    let slider_width = (200. * scale).min(slider_budget);
    let show_slider = slider_width >= 48. * scale;
    let used_slider = if show_slider {
        slider_width + 10. * scale
    } else {
        0.
    };
    let group_gap = ((remaining - used_slider) / 3.).clamp(10. * scale, 56. * scale);
    let content_width = base_overhead + 4. * entry_width + used_slider + 3. * group_gap;
    let mut x = start_x + ((available - content_width) * 0.5).max(0.);
    let values = [
        frame.label_value(|| format!("{:.1}", state.velocity as f32 / 30.)),
        frame.label_value(|| state.bpm.to_string()),
        frame.label_value(|| state.offset.to_string()),
        frame.label_value(|| state.clock.to_string()),
    ];
    for ((caption, field, label_width), value) in labels.into_iter().zip(values) {
        frame.text(
            Rect::new(x, y, label_width, height),
            caption,
            24.,
            frame.colors.secondary,
            Align::Left,
        );
        x += label_width + label_gap;
        if field == TextField::Velocity && show_slider {
            frame.slider(
                Rect::new(x, y, slider_width, height),
                Action::Flow,
                (state.velocity as f32 - 30.) / 165.,
                true,
                false,
            );
            x += slider_width + 10. * scale;
        }
        edit_field(
            frame,
            state,
            Rect::new(x, y, entry_width, height),
            field,
            &value,
            state.chart_loaded || matches!(field, TextField::Velocity | TextField::Time),
        );
        x += entry_width
            + if field == TextField::Time {
                swap_gap
            } else {
                group_gap
            };
    }
    frame.icon(
        Rect::new(x, y, height, height),
        Action::ToggleTime,
        Sprite::Swap,
        false,
    );
}

fn left_bar(frame: &mut Frame, layout: &Layout, state: &EditorHud<'_>) {
    let locale = frame.font_locale;
    // Anchor below the skin's playback button, whose size follows the window width.
    let top = (layout.bounds.width * (120. / 1920.) + 14.).max(134.);
    let bottom = layout.bounds.height - layout.bar_height;
    let scale = (layout.left_rail / 100.)
        .min((bottom - top) / 680.)
        .max(0.01);
    let icon = |y| {
        Rect::new(
            (layout.left_rail - 68. * scale) * 0.5,
            y,
            68. * scale,
            68. * scale,
        )
    };
    let button_width = 86. * scale;
    let text_button = |y, h| {
        Rect::new(
            (layout.left_rail - button_width) * 0.5,
            y,
            button_width,
            h * scale,
        )
    };
    frame.icon(icon(top), Action::Save, Sprite::Save, false);
    let sort = text_button(top + 82. * scale, 46.);
    frame.rail_button(
        sort,
        Action::Sort,
        if state.sort_by_type {
            Text::ByType.get(locale)
        } else {
            Text::ByTime.get(locale)
        },
        22. * scale,
        Font::Regular,
        4. * scale,
        false,
        true,
    );
    frame.icon(
        icon(top + 142. * scale),
        Action::Watch,
        Sprite::Watch,
        state.watch,
    );

    let auto = text_button(top + 224. * scale, 64.);
    frame.rail_button(
        auto,
        Action::Auto,
        "AUTO",
        21. * scale,
        Font::Semibold,
        6. * scale,
        state.auto,
        true,
    );
    frame.icon(
        icon(top + 302. * scale),
        Action::Folder,
        Sprite::Folder,
        false,
    );

    let bottom_group = bottom - 252. * scale;
    let obs = text_button(bottom_group, 64.);
    frame.rail_button(
        obs,
        Action::Show(Panel::Obs),
        "OBS",
        22. * scale,
        Font::Semibold,
        6. * scale,
        state.panel_active(Panel::Obs),
        true,
    );
    frame.icon(
        icon(bottom_group + 80. * scale),
        Action::Camera,
        Sprite::Camera,
        false,
    );
    frame.icon(
        icon(bottom_group + 160. * scale),
        Action::Show(Panel::Settings),
        Sprite::Settings,
        state.panel_active(Panel::Settings),
    );
}

fn edit_field(
    frame: &mut Frame,
    state: &EditorHud<'_>,
    rect: Rect,
    field: TextField,
    value: &str,
    enabled: bool,
) {
    if let Some((_, text, mark)) = state.focused.filter(|(active, ..)| *active == field) {
        frame.focused_field(rect, field, text, mark);
    } else {
        frame.field(rect, field, value, enabled);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_badge_fits_inside_bottom_bar_with_room_for_controls() {
        let brand = BottomBarBadge {
            detail: "1.0.0 Prerelease 1 · 2026-12-10",
            width: 152.,
        };
        let hud = EditorHud {
            brand_badge: Some(brand),
            can_undo: true,
            can_redo: true,
            ..editor_state()
        };
        for size in [[1280, 720], [1920, 1080], [480, 1080]] {
            let layout = Layout::new(size, 0.).unwrap();
            let geo = bottom_bar_layout(&layout, brand.width);
            assert!((geo.exit.x - geo.badge.right() - 14.).abs() < 1e-4);
            assert!((geo.badge.center()[1] - geo.bar.center()[1]).abs() < 1e-4);
            assert_eq!(geo.badge.intersect(geo.bar), geo.badge);
            let mut frame = Frame::new(None, None);
            editor_bars(&mut frame, &layout, &hud);
            assert_eq!(frame.control_rect(Action::Exit), Some(geo.exit));
            for action in [
                Action::Undo,
                Action::Redo,
                Action::Edit(TextField::Density),
                Action::Show(Panel::Groups),
                Action::Rate,
            ] {
                assert!(frame.control_rect(action).unwrap().right() <= geo.badge.x - 16.);
            }
            let lines: Vec<_> = frame
                .paint
                .iter()
                .filter_map(|paint| match paint {
                    Paint::Label {
                        rect,
                        value,
                        size,
                        color,
                        font,
                        align: Align::Right,
                        ..
                    } if value == BottomBarBadge::BRAND || value == brand.detail => {
                        Some((*rect, *size, *color, *font))
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(lines.len(), 2);
            assert_eq!(
                (lines[0].1, lines[0].2, lines[0].3),
                (13.5, frame.colors.text, Font::Semibold)
            );
            assert_eq!(
                (lines[1].1, lines[1].2, lines[1].3),
                (10.5, frame.colors.secondary, Font::Tabular)
            );
            assert_eq!(lines[1].0.y - lines[0].0.bottom(), 2.);
        }
    }

    fn editor_state() -> EditorHud<'static> {
        EditorHud {
            brand_badge: None,
            chart_loaded: true,
            chrome_opacity: 1.0,
            project: true,
            playing: false,
            full_window: false,
            pressed: None,
            density: 4.0,
            clock: 0,
            chart_clock: false,
            progress: 0.0,
            score: 0,
            combo: 0,
            combo_break_from: 0,
            combo_pulse: 0.0,
            combo_color: [255; 4],
            rate: 100,
            velocity: 135,
            offset: 0,
            bpm: 100.0,
            group: String::new(),
            title: "",
            artist: "",
            rating: "",
            difficulty: None,
            difficulty_menu_open: false,
            can_undo: false,
            can_redo: false,
            watch: false,
            auto: false,
            spectrum: true,
            sort_by_type: false,
            mcp_active: false,
            active_panel: Some(Panel::ExternalTools),
            has_proposal: false,
            focused: None,
        }
    }

    #[test]
    fn open_panels_light_their_rail_button_and_agent_retains_status() {
        let layout = Layout::new([1280, 720], 0.).unwrap();
        for (active_panel, has_proposal, rail) in [
            (Some(Panel::Timing), false, Panel::Timing),
            (Some(Panel::Faults), false, Panel::Faults),
            (Some(Panel::ProjectSettings), false, Panel::ProjectSettings),
            (Some(Panel::AgentMcp), false, Panel::AgentMcp),
            (Some(Panel::ExternalTools), false, Panel::ExternalTools),
            (Some(Panel::Obs), false, Panel::Obs),
            (Some(Panel::Hotkeys), false, Panel::Settings),
            (None, true, Panel::AgentMcp),
        ] {
            let hud = EditorHud {
                active_panel,
                has_proposal,
                ..editor_state()
            };
            let mut frame = Frame::default();
            editor_bars(&mut frame, &layout, &hud);
            let rect = frame.control_rect(Action::Show(rail)).unwrap();
            assert!(
                frame.paint.iter().any(|paint| matches!(paint,
                    Paint::Image { rect: marker, sprite: Sprite::Thumb, color }
                    if marker.x == rect.x && marker.center()[1] == rect.center()[1]
                        && *color == frame.colors.accent
                )),
                "{active_panel:?} -> {rail:?}"
            );
        }
    }

    #[test]
    fn all_six_right_rail_buttons_fit_at_800_by_450() {
        let layout = Layout::new([800, 450], 0.0).unwrap();
        let hud = editor_state();
        let mut frame = Frame::default();
        editor_bars(&mut frame, &layout, &hud);
        let buttons = [
            Action::Show(Panel::Timing),
            Action::Show(Panel::Faults),
            Action::Show(Panel::ProjectSettings),
            Action::Show(Panel::AgentMcp),
            Action::Show(Panel::ExternalTools),
            Action::ToggleSpectrum,
        ];
        let rects = buttons.map(|action| {
            let rect = frame.control_rect(action).unwrap();
            assert_eq!(
                frame.hit(rect.center()).and_then(|hit| hit.action),
                Some(action)
            );
            assert!(rect.x >= layout.bounds.width - layout.right_rail);
            assert!(rect.right() <= layout.bounds.width);
            assert!(rect.bottom() <= layout.bounds.height - layout.bar_height);
            rect
        });
        assert!(rects.windows(2).all(|pair| pair[0].bottom() < pair[1].y));
        assert!(frame.paint.iter().any(|paint| matches!(
            paint,
            Paint::Image {
                sprite: Sprite::Spectrum,
                ..
            }
        )));

        let mut frame = Frame::default();
        editor_bars(
            &mut frame,
            &layout,
            &EditorHud {
                full_window: true,
                ..hud
            },
        );
        assert!(frame.control_rect(Action::ToggleSpectrum).is_none());
        assert!(
            frame
                .control_rect(Action::Show(Panel::ExternalTools))
                .is_none()
        );
    }
}
