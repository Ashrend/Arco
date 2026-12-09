use super::{
    Action, Align, EditMark, Elevation, Font, Frame, Layout, Paint, Panel, Rect, Sprite,
    TextEffect, TextField, ToastKind, ToastView,
};
use crate::ui::i18n::Text;

pub struct EditorHud<'a> {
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
    pub can_undo: bool,
    pub can_redo: bool,
    pub watch: bool,
    pub auto: bool,
    pub spectrum: bool,
    pub sort_by_type: bool,
    pub mcp_active: bool,
    pub external_tools_open: bool,
    pub has_proposal: bool,
    pub focused: Option<(TextField, &'a str, EditMark)>,
}

pub fn editor_hud(frame: &mut Frame, layout: &Layout, state: &EditorHud<'_>) {
    let player = layout.player;
    let editor_scale = layout.bounds.width / 1920.;
    let preview_scale = (layout.bounds.width / 1920.).min(layout.bounds.height / 1080.);
    let skin_scale = lerp(editor_scale, preview_scale, player);
    let hud_width = layout.bounds.width / skin_scale;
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
    frame.skin_layer(skin_scale, |frame| {
        song_panel(frame, state, player, hud_width);
    });
    let combo_width = layout.bounds.width / preview_scale;
    let combo_height = layout.bounds.height / preview_scale;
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
    let left = MARGIN
        + chrome
            * (layout.left_rail
                + if layout.properties_docked {
                    Layout::PROPERTIES
                } else {
                    0.
                });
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
        frame.slide_layer([0., toast.offset_y], toast.alpha, true, |frame| {
            frame.region(card, Action::DismissToast(toast.id));
            if !frame.paints() {
                return;
            }
            frame.shadow(card, Elevation::Flyout);
            frame.surface_fill(card, frame.colors.layer);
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
        });
    }
}

/// Arcade-One `ComboCanvas/Combo` in 1080p design units with Y increasing downwards.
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
const SONG_START: f32 = 1509.3334;
const DIFFICULTY_NAMES: [&str; 5] = ["Past", "Present", "Future", "Beyond", "Eternal"];
const CUTOFF_SPRITES: [Sprite; 5] = [
    Sprite::CutoffPast,
    Sprite::CutoffPresent,
    Sprite::CutoffFuture,
    Sprite::CutoffBeyond,
    Sprite::CutoffEternal,
];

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

fn song_panel(frame: &mut Frame, state: &EditorHud<'_>, player: f32, hud_width: f32) {
    // At full HUD blend:
    // size=(237, 99), pos=(-117, -20) scaled by 1.5 in 1920x1080 space.
    const CSB: f32 = 1.5;
    const TOP_MARGIN: f32 = 20.0 * CSB;
    const DIFFICULTY_OUTLINES: [[u8; 4]; 5] = [
        [22, 83, 101, 255],
        [25, 74, 8, 255],
        [82, 24, 77, 255],
        [90, 8, 19, 255],
        [93, 78, 118, 255],
    ];
    let pause_x = -117.0 * CSB;
    let pause_w = 237.0 * CSB;
    let pause_h = 99.0 * CSB;
    let pause_right = pause_x + pause_w;
    let pause = lerp_rect(
        Rect::new(-65., 20., 254., 100.),
        Rect::new(pause_x, TOP_MARGIN, pause_w, pause_h),
        player,
    );
    let pause_hit = lerp_rect(
        Rect::new(0., 20., PLAY_END, 100.),
        Rect::new(0., TOP_MARGIN, pause_right, pause_h),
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

    // IngameUIRight root is offset +25 (1280-space) past the right edge so cutoff_dia (-25) sits flush right.
    let rx = hud_width + 25.0 * CSB;
    let ry = TOP_MARGIN;
    let info_preview_w = 616.0 * 0.67 * CSB;
    let info_preview_h = 314.0 * 0.67 * CSB;
    let info = lerp_rect(
        Rect::new(SONG_START, 20., 410.6666, 209.3333),
        Rect::new(rx - info_preview_w, ry, info_preview_w, info_preview_h),
        player,
    );
    frame.block(info);
    frame.image(info, Sprite::SongInfo);

    let edit_interactive = !state.full_window && player < 0.01;
    let s_info = info.width / 616.0;
    let diff_idx = state.difficulty.unwrap_or(2).min(4);
    if frame.paints() {
        // Arcade-One `Info/Score` uses the 616x314 panel's local coordinates in both modes.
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

    let seam_y = ry + 134.0 * 0.67 * CSB;
    let progress_start = rx - 409.0 * CSB;
    let progress = lerp_rect(
        Rect::new(SONG_START + 4., 106., 396.6666, 8.),
        Rect::new(progress_start, seam_y - 4., hud_width - progress_start, 8.),
        player,
    );

    // uiright.png / SongInfo.png (616x314) jacket placeholder sits at x=[97..228), y=[171..302)
    // (131x131 texture px); expand slightly past the antialiased edge so bilinear filtering never
    // leaves a white border around the song cover while preserving the drop shadow below y=302.
    let info_preview_x = rx - info_preview_w;
    let cover = lerp_rect(
        Rect::new(SONG_START + 64.8, 133.3, 88., 88.),
        Rect::new(
            info_preview_x + 96.7 * 0.67 * CSB,
            ry + 170.7 * 0.67 * CSB,
            131.6 * 0.67 * CSB,
            131.6 * 0.67 * CSB,
        ),
        player,
    );
    frame.image(cover, Sprite::Cover);
    frame.control(cover, Action::Open, edit_interactive);
    if !state.project && player < 1. {
        let open_start = frame.paint.len();
        frame.hud_label(
            Rect::new(cover.x, cover.bottom() - 36., cover.width, 36.),
            "打开",
            24.,
            [255; 4],
            TextEffect::Shadow {
                color: [0, 0, 0, 96],
                offset: [2.0 * s_info; 2],
            },
            Align::Center,
            Font::SkinSemibold,
            false,
        );
        if player > 0. {
            frame.fade_from(open_start, 1. - player);
        }
    }

    let text_x = info.x + 248.0 * s_info;
    let text_w = (307.5 * s_info).min((hud_width - text_x - 14.0).max(80.0));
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
    let rating_outline = TextEffect::Outline {
        color: DIFFICULTY_OUTLINES[diff_idx],
        radius: 1.2 * s_info,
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
        (
            Rect::new(1850., 111.3, 60., 30.),
            TextField::Rating,
            state.rating,
            "难度",
            20.0,
            Font::SkinSemibold,
            rating_outline,
        ),
    ];
    for (rect, field, value, placeholder, size, font, effect) in fields {
        let is_rating = field == TextField::Rating;
        if is_rating && player >= 1. {
            continue;
        }
        if edit_interactive {
            frame.control(rect, Action::Edit(field), state.project && edit_interactive);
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
        if player > 0. && (is_rating || value.is_empty()) {
            frame.fade_from(start, 1. - player);
        }
    }

    if player < 1. {
        let sprites = [
            Sprite::Past,
            Sprite::Present,
            Sprite::Future,
            Sprite::Beyond,
            Sprite::Eternal,
        ];
        let diff_start = frame.paint.len();
        for (index, sprite) in sprites.into_iter().enumerate() {
            let rect = Rect::new(1680. + index as f32 * 32., 113.8, 32., 24.);
            frame.tint(
                rect,
                sprite,
                [
                    255,
                    255,
                    255,
                    if state.difficulty == Some(index) {
                        255
                    } else {
                        153
                    },
                ],
            );
            if edit_interactive {
                frame.control(rect, Action::Difficulty(index as u8), state.project);
            }
        }
        if player > 0. {
            frame.fade_from(diff_start, 1. - player);
        }
    }

    if player > 0.01 && frame.paints() {
        // IngameUIRight.csb: cutoff_dia pos=(-25,-90) size=(226,49) scale=0.67 anchor=(1,1);
        // difficultyLabel pos=(-84,-107) size=(108,29) anchor=(0.5,0.5) L2-Semibold 18 outlined.
        let badge_start = frame.paint.len();
        let dia_w = 226.0 * 0.67 * CSB;
        let dia_h = 49.0 * 0.67 * CSB;
        let cutoff = Rect::new(hud_width - dia_w, seam_y, dia_w, dia_h);
        frame.image(cutoff, CUTOFF_SPRITES[diff_idx]);
        let badge_text = if state.rating.trim().is_empty() {
            DIFFICULTY_NAMES[diff_idx].to_owned()
        } else {
            format!("{} {}", DIFFICULTY_NAMES[diff_idx], state.rating.trim())
        };
        let dl_cx = rx - 84.0 * CSB;
        let dl_cy = cutoff.center()[1];
        let dl_w = 162.0;
        let dl_h = 29.0 * CSB;
        frame.hud_label_fitted(
            Rect::new(dl_cx - dl_w * 0.5, dl_cy - dl_h * 0.5, dl_w, dl_h),
            badge_text,
            18.0 * CSB,
            [255, 255, 255, 255],
            TextEffect::Outline {
                color: DIFFICULTY_OUTLINES[diff_idx],
                radius: 1.5,
            },
            Align::Center,
            Font::SkinSemibold,
        );
        if player < 1. {
            frame.fade_from(badge_start, player);
        }
    }

    // Draw the song progress bar above both the edit-mode difficulty icons and the
    // playback-mode difficulty badge so its knob/glow is never clipped by them.
    frame.slider(
        progress,
        Action::Seek,
        state.progress,
        state.chart_loaded && edit_interactive,
        state.full_window || player > 0.5,
    );
}

fn editor_bars(frame: &mut Frame, layout: &Layout, state: &EditorHud<'_>) {
    let locale = frame.font_locale;
    let player = layout.player;
    let opacity = ((1. - player) * state.chrome_opacity).clamp(0., 1.);
    let interactive = !state.full_window && player < 0.01;
    let height = layout.bounds.height;
    let width = layout.bounds.width;
    let rail = layout.right_rail;
    let right = width - rail;
    let bar = layout.bar_height;
    let bottom = height - bar;
    let left_shift = (layout.left_rail
        + if layout.properties_docked {
            Layout::PROPERTIES
        } else {
            0.
        })
        * player;
    let right_shift = rail * player;
    let rail_top = bar * (1. - player);
    let rail_height = (height - 2. * rail_top).max(0.);

    // Left rail slides left (together with docked Properties if pinned) flush with the viewport edge.
    frame.slide_layer([-left_shift, 0.], opacity, interactive, |frame| {
        let rect = Rect::new(0., rail_top, layout.left_rail, rail_height);
        frame.fill(rect, frame.colors.layer);
        frame.block_editor_chrome(rect);
        frame.fill(
            Rect::new(layout.left_rail - 1.5, rail_top, 1.5, rail_height),
            frame.colors.stroke,
        );
        left_bar(frame, layout, state);
    });

    // Right rail slides right flush with the viewport edge.
    frame.slide_layer([right_shift, 0.], opacity, interactive, |frame| {
        let rect = Rect::new(right, rail_top, rail, rail_height);
        frame.fill(rect, frame.colors.layer);
        frame.block_editor_chrome(rect);
        frame.fill(
            Rect::new(right, rail_top, 1.5, rail_height),
            frame.colors.stroke,
        );
        let top = width * (230. / 1920.) + 14.;
        let scale = (rail / 100.).min((bottom - top) / 508.).max(0.01);
        let icon_size = 68. * scale;
        let icon_x = right + (rail - icon_size) * 0.5;
        let pitch = 82. * scale;
        for (index, (action, sprite, active, enabled)) in [
            (Action::Show(Panel::Timing), Sprite::Timeline, false, true),
            (Action::Show(Panel::Faults), Sprite::Check, false, true),
            (
                Action::Show(Panel::Songlist),
                Sprite::Songlist,
                false,
                state.project && !state.full_window,
            ),
            (
                Action::Show(Panel::AgentMcp),
                Sprite::Agent,
                state.mcp_active || state.has_proposal,
                !state.full_window,
            ),
            (
                Action::Show(Panel::ExternalTools),
                Sprite::ExternalTools,
                state.external_tools_open,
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
    });

    // Top bar slides upward off-screen.
    frame.slide_layer([0., -bar * player], opacity, interactive, |frame| {
        let rect = Rect::new(0., 0., width, bar);
        frame.fill(rect, frame.colors.layer);
        frame.block_editor_chrome(rect);
        frame.fill(Rect::new(0., bar - 1.5, width, 1.5), frame.colors.stroke);
        top_bar(frame, layout, state);
    });

    // Bottom bar slides downward off-screen.
    frame.slide_layer([0., bar * player], opacity, interactive, |frame| {
        let rect = Rect::new(0., bottom, width, bar);
        frame.fill(rect, frame.colors.layer);
        frame.block_editor_chrome(rect);
        frame.fill(Rect::new(0., bottom, width, 1.5), frame.colors.stroke);
        let scale = (bar / 64.).clamp(1.0, 1.35);
        let btn_h = 48. * scale;
        let ctrl_h = 42. * scale;
        let y = bottom + (bar - btn_h) * 0.5;
        let ctrl_y = bottom + (bar - ctrl_h) * 0.5;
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

        let exit_rect = Rect::new(width - 12. * scale - btn_h, y, btn_h, btn_h);
        frame.icon(exit_rect, Action::Exit, Sprite::Power, false);
        let rate_btn_w = 114. * scale;
        let rate_btn_x = exit_rect.x - 22. * scale - rate_btn_w;
        let rate = frame.label_value(|| format!("{}%", state.rate));
        frame.button(
            Rect::new(rate_btn_x, ctrl_y, rate_btn_w, ctrl_h),
            Action::Rate,
            &rate,
            24.,
            true,
            false,
        );
        let rate_label_w = 158. * scale;
        let rate_label_x = (rate_btn_x - 10. * scale - rate_label_w).max(lx + 130. * scale);
        frame.text(
            Rect::new(
                rate_label_x,
                y,
                (rate_btn_x - 10. * scale - rate_label_x).max(0.),
                btn_h,
            ),
            Text::PlaybackRate.get(locale),
            24.,
            frame.colors.secondary,
            Align::Right,
        );
    });
}

fn top_bar(frame: &mut Frame, layout: &Layout, state: &EditorHud<'_>) {
    let locale = frame.font_locale;
    let scale = (layout.bar_height / 64.).clamp(1.0, 1.35);
    let height = 42. * scale;
    let y = (layout.bar_height - height) * 0.5;
    let width = layout.bounds.width;
    let start_x = width * (PLAY_END / 1920.) + 20.;
    let available = (width * (SONG_START / 1920.) - 20. - start_x).max(200.);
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
        false,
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
        false,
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
    fn all_six_right_rail_buttons_fit_at_800_by_450() {
        let layout = Layout::new([800, 450], 0.0).unwrap();
        let hud = EditorHud {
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
            can_undo: false,
            can_redo: false,
            watch: false,
            auto: false,
            spectrum: true,
            sort_by_type: false,
            mcp_active: false,
            external_tools_open: true,
            has_proposal: false,
            focused: None,
        };
        let mut frame = Frame::default();
        editor_bars(&mut frame, &layout, &hud);
        let buttons = [
            Action::Show(Panel::Timing),
            Action::Show(Panel::Faults),
            Action::Show(Panel::Songlist),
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
