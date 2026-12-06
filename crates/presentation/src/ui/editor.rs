use super::{
    Action, Align, EditMark, Elevation, Font, Frame, Layout, Paint, Panel, Rect, Sprite,
    TextEffect, TextField, widgets::WHITE,
};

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
    /// The combo value shown while `combo` is 0. `FUN_017547d0` never rewrites the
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
    pub sort_by_type: bool,
    pub mcp_active: bool,
    pub has_proposal: bool,
    pub focused: Option<(TextField, &'a str, EditMark)>,
    pub notice: Option<&'a str>,
}

pub fn editor_hud(frame: &mut Frame, layout: &Layout, state: &EditorHud<'_>) {
    let player = layout.player;
    let editor_scale = layout.bounds.width / 1920.;
    let preview_scale = (layout.bounds.width / 1920.).min(layout.bounds.height / 1080.);
    let skin_scale = lerp(editor_scale, preview_scale, player);
    let hud_width = layout.bounds.width / skin_scale;
    let skin_height = layout.bounds.height / skin_scale;
    if !state.chart_loaded {
        frame.skin_layer(editor_scale, |frame| {
            let banner = Rect::new(0., -37.3, 1920., 521.1);
            frame.image(banner, Sprite::Tutorial);
        });
    }
    if player < 1. {
        let start = frame.paint.len();
        editor_bars(frame, layout, state);
        if state.chrome_opacity < 1. {
            frame.fade_from(start, state.chrome_opacity);
        }
    }
    frame.skin_layer(skin_scale, |frame| {
        song_panel(frame, state, player, hud_width);
        combo_label(frame, state, hud_width, skin_height);
    });
    if let Some(notice) = state.notice
        && layout.player == 0.
    {
        let width = (notice.chars().count() as f32 * 25. + 80.)
            .clamp(280., (layout.bounds.width - 120.).max(280.));
        let toast = Rect::new((layout.bounds.width - width) * 0.5, 84., width, 60.);
        frame.shadow(toast, Elevation::Card);
        frame.surface(toast);
        frame.text(
            toast.inset(12.),
            notice,
            24.,
            frame.colors.text,
            Align::Center,
        );
    }
}

/// Arcaea 7.0.260c's combo label, from `FUN_00954930` (creation) and `FUN_017547d0`
/// (per-hit update).
///
/// The label is a plain digit string, not a sprite and not a caption plus a number:
/// `FUN_00e31b10` builds it with the charset `"1234567890"`, and the only thing
/// `FUN_017547d0` ever writes into it is `std::to_string(combo)`. `FUN_0171eae0`
/// selects `Fonts/GeosansLight.ttf` at `fontSize` 115 with 12.0 of letter spacing,
/// and `FUN_00e31b10` then attaches a `Color4B(0, 0, 0, 160)` shadow. The node sits
/// at (743.5, 260) on the 1487x720 UILayer with scale 0.5 and a centered anchor, so
/// the effective em is 57.5 design units.
///
/// `FUN_017547d0` leaves the string alone while the combo is 0: the last number stays
/// on screen, turns (200, 100, 100) and drops 35 units. A non-zero combo restores the
/// saved opacity and position and repaints the label white.
fn combo_label(frame: &mut Frame, state: &EditorHud<'_>, hud_width: f32, skin_height: f32) {
    if !frame.paints() {
        return;
    }
    // Show the live combo while it is running and the last one while it is broken.
    // Nothing has been hit yet when both are 0, so there is no number to show.
    let broken = state.combo == 0;
    let value = if broken {
        state.combo_break_from
    } else {
        state.combo
    };
    if value == 0 {
        return;
    }
    // The label's own units are the 1487x720 design space. `COMBO_SCALE` folds in the
    // node's 0.5 scale, and `HUD_SCALE` maps the 720-tall design onto the 1080-tall
    // skin canvas the desktop app lays the HUD out on.
    const HUD_SCALE: f32 = 1080.0 / 720.0;
    const COMBO_SCALE: f32 = 0.5 * HUD_SCALE;
    let size = 115.0 * COMBO_SCALE;
    let spacing = 12.0 * COMBO_SCALE;
    let center_x = hud_width * 0.5;
    let center_y = skin_height * 260.0 / 720.0;
    // FUN_01368ed8(0.05, (0, -35)) drops the label by 35 design units on a break.
    let drop = if broken { 35.0 * HUD_SCALE } else { 0.0 };
    let color = if broken {
        [200, 100, 100, 255]
    } else {
        state.combo_color
    };
    let height = size * 1.6;
    frame.hud_label_spaced(
        Rect::new(
            center_x - 373.,
            center_y + drop - height * 0.5,
            746.,
            height,
        ),
        value.to_string(),
        size,
        spacing,
        color,
        TextEffect::Shadow([0, 0, 0, 160]),
        Align::Center,
        Font::SkinCombo,
        false,
    );
}

pub fn welcome_card(frame: &mut Frame, layout: &Layout) {
    let [x, y] = layout.bounds.center();
    let card_w = 680.0f32.min((layout.bounds.width - 80.).max(360.));
    let card_h = 276.;
    let card = Rect::new(x - card_w * 0.5, y - card_h * 0.5, card_w, card_h);
    frame.shadow(card, Elevation::Card);
    frame.surface(card);
    frame.block(card);
    frame.strong_text(
        Rect::new(card.x + 36., card.y + 32., card.width - 72., 54.),
        "欢迎使用 Arcade-Go",
        38.,
        frame.colors.text,
        Align::Left,
    );
    frame.text(
        Rect::new(card.x + 36., card.y + 98., card.width - 72., 40.),
        "选择歌曲工程文件夹，开始编辑谱面。",
        25.,
        frame.colors.secondary,
        Align::Left,
    );
    frame.dialog_button(
        Rect::new(card.x + 36., card.bottom() - 88., 284., 54.),
        Action::Open,
        "打开谱面文件夹",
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
    // Official CSB coordinates are authored on a 1280-wide canvas and converted to 1920-space (* 1.5).
    const CSB: f32 = 1.5;
    const TOP_MARGIN: f32 = 20.0 * CSB;
    let pause_w = 356.0 * 0.67 * CSB;
    let pause_h = 140.0 * 0.67 * CSB;
    let pause_right = 170.0 * CSB;
    let pause = lerp_rect(
        Rect::new(-65., 20., 254., 100.),
        Rect::new(pause_right - pause_w, TOP_MARGIN, pause_w, pause_h),
        player,
    );
    let pause_hit = lerp_rect(
        Rect::new(0., 20., PLAY_END, 100.),
        Rect::new(0., TOP_MARGIN, pause_right, pause_h),
        player,
    );
    let button = match (state.playing, state.pressed == Some(Action::Play)) {
        (false, false) => Sprite::Play,
        (false, true) => Sprite::PlayDown,
        (true, false) => Sprite::Pause,
        (true, true) => Sprite::PauseDown,
    };
    frame.image(pause, button);
    frame.region(pause_hit, Action::Play);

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

    let soft_shadow = TextEffect::Shadow([24, 16, 40, (110. * player).round() as u8]);
    let score_shadow = TextEffect::Shadow([40, 32, 58, (140. * player).round() as u8]);
    if frame.paints() {
        let score_right = hud_width - 25.0 * CSB;
        let score_left = rx - 340.0 * CSB;
        let score_rect = lerp_rect(
            Rect::new(info.x + 82., 38., 315., 80.),
            Rect::new(score_left, ry + 45., score_right - score_left, 64.),
            player,
        );
        frame.hud_label(
            score_rect,
            format!("{:08}", state.score),
            lerp(60., 84., player),
            [255; 4],
            if player > 0.05 {
                score_shadow
            } else {
                TextEffect::None
            },
            if player > 0.5 {
                Align::Right
            } else {
                Align::Left
            },
            Font::Score,
            true,
        );
    }

    let seam_y = ry + 90.1 * CSB;
    let progress_start = rx - 405.1 * CSB;
    let progress = lerp_rect(
        Rect::new(info.x + 4., 106., 396.6666, 8.),
        Rect::new(progress_start, seam_y - 4., hud_width - progress_start, 8.),
        player,
    );
    frame.slider(
        progress,
        Action::Seek,
        state.progress,
        state.chart_loaded && !state.full_window,
        state.full_window || player > 0.5,
    );

    let cover = lerp_rect(
        Rect::new(info.x + 64.8, 133.3, 88., 88.),
        Rect::new(rx - 347.0 * CSB, ry + 113.0 * CSB, 90.0 * CSB, 90.0 * CSB),
        player,
    );
    frame.image(cover, Sprite::Cover);
    frame.control(cover, Action::Open, !state.full_window);
    if !state.project && player < 0.5 {
        frame.text(
            Rect::new(cover.x, cover.bottom() - 36., cover.width, 36.),
            "打开",
            24.,
            WHITE,
            Align::Center,
        );
    }

    let text_x = rx - 245.0 * CSB;
    let text_w = (hud_width - text_x - 16.0).max(80.0);
    let title_rect = Rect::new(text_x, ry + 145.0 * CSB - 22.5, text_w, 45.0);
    let artist_rect = Rect::new(text_x, ry + 173.0 * CSB - 18.0, text_w, 36.0);
    if player < 0.99 {
        let fields = [
            (
                lerp_rect(
                    Rect::new(info.x + 168., 147.3, 220., 36.),
                    title_rect,
                    player,
                ),
                TextField::Title,
                state.title,
                "名称",
                lerp(25., 20.0 * CSB, player),
                Font::Skin,
            ),
            (
                lerp_rect(
                    Rect::new(info.x + 168., 183.3, 220., 28.),
                    artist_rect,
                    player,
                ),
                TextField::Artist,
                state.artist,
                "曲师",
                lerp(20., 16.0 * CSB, player),
                Font::SkinSemibold,
            ),
            (
                Rect::new(1850., 111.3, 60., 30.),
                TextField::Rating,
                state.rating,
                "难度",
                20.,
                Font::Regular,
            ),
        ];
        for (rect, field, value, placeholder, size, font) in fields {
            if field == TextField::Rating && player > 0.5 {
                continue;
            }
            let focused = state.focused.filter(|(active, ..)| *active == field);
            let show_placeholder = value.is_empty() && focused.is_none();
            let value = if let Some((_, text, _)) = focused {
                text
            } else if show_placeholder {
                placeholder
            } else {
                value
            };
            if frame.paints() {
                frame.paint.push(Paint::Label {
                    rect: Rect::new(rect.x + 2., rect.y, rect.width - 4., rect.height),
                    value: value.into(),
                    size,
                    color: if show_placeholder {
                        [213, 205, 220, 128]
                    } else {
                        WHITE
                    },
                    align: Align::Left,
                    font: if player == 0. { Font::Regular } else { font },
                    edit: focused.map(|(_, _, edit)| edit),
                    fit: false,
                });
            }
            frame.control(
                rect,
                Action::Edit(field),
                state.project && !state.full_window,
            );
        }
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
            if !state.full_window {
                frame.control(rect, Action::Difficulty(index as u8), state.project);
            }
        }
        if player > 0. {
            frame.fade_from(diff_start, 1. - player);
        }
    } else if frame.paints() {
        if !state.title.is_empty() {
            frame.hud_label(
                title_rect,
                state.title,
                20.0 * CSB,
                WHITE,
                soft_shadow,
                Align::Left,
                Font::Skin,
                false,
            );
        }
        if !state.artist.is_empty() {
            frame.hud_label(
                artist_rect,
                state.artist,
                16.0 * CSB,
                [238, 234, 246, 245],
                soft_shadow,
                Align::Left,
                Font::SkinSemibold,
                false,
            );
        }
    }

    if player > 0.01 && frame.paints() {
        // IngameUIRight.csb: cutoff_dia pos=(-25,-90) size=(226,49) scale=0.67 anchor=(1,1);
        // difficultyLabel pos=(-84,-107) size=(108,29) anchor=(0.5,0.5) L2-Semibold 18 outlined.
        let diff_idx = state.difficulty.unwrap_or(2).min(4);
        let badge_start = frame.paint.len();
        let dia_w = 226.0 * 0.67 * CSB;
        let dia_h = 49.0 * 0.67 * CSB;
        let cutoff = Rect::new(hud_width - dia_w, ry + 90.0 * CSB, dia_w, dia_h);
        frame.image(cutoff, CUTOFF_SPRITES[diff_idx]);
        let badge_text = if state.rating.trim().is_empty() {
            DIFFICULTY_NAMES[diff_idx].to_owned()
        } else {
            format!("{} {}", DIFFICULTY_NAMES[diff_idx], state.rating.trim())
        };
        let dl_cx = rx - 84.0 * CSB;
        let dl_cy = ry + 105.5 * CSB;
        let dl_w = 114.0 * CSB;
        let dl_h = 29.0 * CSB;
        frame.hud_label(
            Rect::new(dl_cx - dl_w * 0.5, dl_cy - dl_h * 0.5, dl_w, dl_h),
            badge_text,
            18.0 * CSB,
            [255, 255, 255, 255],
            TextEffect::Outline([28, 16, 44, 210]),
            Align::Center,
            Font::SkinSemibold,
            false,
        );
        if player < 1. {
            frame.fade_from(badge_start, player);
        }

    }
}

fn editor_bars(frame: &mut Frame, layout: &Layout, state: &EditorHud<'_>) {
    let height = layout.bounds.height;
    let width = layout.bounds.width;
    let rail = layout.right_rail;
    let right = width - rail;
    let bar = layout.bar_height;
    let bottom = height - bar;
    for rect in [
        Rect::new(0., 0., layout.left_rail, height),
        Rect::new(right, 0., rail, height),
        Rect::new(0., 0., width, bar),
        Rect::new(0., bottom, width, bar),
    ] {
        frame.fill(rect, frame.colors.layer);
        frame.block(rect);
    }
    for x in [layout.left_rail - 1.5, right] {
        frame.fill(
            Rect::new(x, bar, 1.5, height - 2. * bar),
            frame.colors.stroke,
        );
    }
    for y in [bar - 1.5, bottom] {
        frame.fill(Rect::new(0., y, width, 1.5), frame.colors.stroke);
    }
    top_bar(frame, layout, state);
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
        "节拍细分",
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
        "当前时间组",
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
        "乐曲播放速度",
        24.,
        frame.colors.secondary,
        Align::Right,
    );

    left_bar(frame, layout, state);

    let top = width * (230. / 1920.) + 14.;
    let scale = (rail / 100.).min((bottom - top) / 344.).max(0.01);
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
}

fn top_bar(frame: &mut Frame, layout: &Layout, state: &EditorHud<'_>) {
    let scale = (layout.bar_height / 64.).clamp(1.0, 1.35);
    let height = 42. * scale;
    let y = (layout.bar_height - height) * 0.5;
    let width = layout.bounds.width;
    let start_x = width * (PLAY_END / 1920.) + 20.;
    let available = (width * (SONG_START / 1920.) - 20. - start_x).max(200.);
    let labels = [
        ("音符流速", TextField::Velocity, 108.0f32 * scale),
        ("基准 BPM", TextField::BaseBpm, 114.0f32 * scale),
        ("偏移", TextField::Offset, 56.0f32 * scale),
        (
            if state.chart_clock {
                "谱面时间"
            } else {
                "音频时间"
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
            "按类别"
        } else {
            "按时间"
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
