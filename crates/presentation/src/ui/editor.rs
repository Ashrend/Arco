use super::{
    Action, Align, EditMark, Elevation, Font, Frame, Layout, Paint, Panel, Rect, Sprite, TextField,
    widgets::WHITE,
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
    let skin_scale = layout.bounds.width / 1920.;
    let skin_height = layout.bounds.height / skin_scale;
    if !state.chart_loaded {
        frame.skin_layer(skin_scale, |frame| {
            let banner = Rect::new(0., -37.3, 1920., 521.1);
            frame.image(banner, Sprite::Tutorial);
        });
    }
    if layout.player < 1. {
        let start = frame.paint.len();
        editor_bars(frame, layout, state);
        if state.chrome_opacity < 1. {
            frame.fade_from(start, state.chrome_opacity);
        }
    }
    frame.skin_layer(skin_scale, |frame| {
        song_panel(frame, state);
        if state.combo >= 2 && frame.paints() {
            frame.paint.push(Paint::Label {
                rect: Rect::new(587., skin_height * 0.5 - 164., 746., 448.),
                value: state.combo.to_string(),
                size: 171.,
                color: state.combo_color,
                align: Align::Center,
                font: Font::Score,
                edit: None,
            });
        }
    });
    if let Some(notice) = state.notice
        && layout.player == 0.
    {
        let width = (notice.chars().count() as f32 * 21. + 64.)
            .clamp(220., (layout.bounds.width - 96.).max(220.));
        let toast = Rect::new((layout.bounds.width - width) * 0.5, 84., width, 52.);
        frame.shadow(toast, Elevation::Card);
        frame.surface(toast);
        frame.text(
            toast.inset(10.),
            notice,
            20.,
            frame.colors.text,
            Align::Center,
        );
    }
}

pub fn welcome_card(frame: &mut Frame, layout: &Layout) {
    let [x, y] = layout.bounds.center();
    let card_w = 500.0f32.min((layout.bounds.width - 64.).max(320.));
    let card = Rect::new(x - card_w * 0.5, y - 102., card_w, 204.);
    frame.shadow(card, Elevation::Card);
    frame.surface(card);
    frame.block(card);
    frame.strong_text(
        Rect::new(card.x + 28., card.y + 24., card.width - 56., 44.),
        "欢迎使用 Arcade-Go",
        30.,
        frame.colors.text,
        Align::Left,
    );
    frame.text(
        Rect::new(card.x + 28., card.y + 76., card.width - 56., 32.),
        "选择歌曲工程文件夹，开始编辑谱面。",
        20.,
        frame.colors.secondary,
        Align::Left,
    );
    frame.dialog_button(
        Rect::new(card.x + 28., card.bottom() - 72., 224., 44.),
        Action::Open,
        "打开谱面文件夹",
        true,
        true,
    );
}

const PLAY_END: f32 = 189.;
const SONG_START: f32 = 1509.3334;

fn song_panel(frame: &mut Frame, state: &EditorHud<'_>) {
    let pause = Rect::new(-65., 20., 254., 100.);
    let button = match (state.playing, state.pressed == Some(Action::Play)) {
        (false, false) => Sprite::Play,
        (false, true) => Sprite::PlayDown,
        (true, false) => Sprite::Pause,
        (true, true) => Sprite::PauseDown,
    };
    frame.image(pause, button);
    frame.region(Rect::new(0., 20., PLAY_END, 100.), Action::Play);

    let info = Rect::new(SONG_START, 20., 410.6666, 209.3333);
    frame.block(info);
    frame.image(info, Sprite::SongInfo);
    if frame.paints() {
        frame.paint.push(Paint::Label {
            rect: Rect::new(info.x + 82., 38., 315., 80.),
            value: format!("{:08}", state.score),
            size: 60.,
            color: [255; 4],
            align: Align::Left,
            font: Font::Score,
            edit: None,
        });
    }
    let progress = Rect::new(info.x + 4., 106., 396.6666, 8.);
    frame.slider(
        progress,
        Action::Seek,
        state.progress,
        state.chart_loaded && !state.full_window,
        state.full_window,
    );

    let cover = Rect::new(info.x + 64.8, 133.3, 88., 88.);
    frame.image(cover, Sprite::Cover);
    frame.control(cover, Action::Open, !state.full_window);
    if !state.project {
        frame.text(
            Rect::new(cover.x, cover.bottom() - 36., 88., 36.),
            "打开",
            24.,
            WHITE,
            Align::Center,
        );
    }
    let fields = [
        (
            Rect::new(info.x + 168., 147.3, 220., 36.),
            TextField::Title,
            state.title,
            "名称",
            25.,
        ),
        (
            Rect::new(info.x + 168., 183.3, 220., 28.),
            TextField::Artist,
            state.artist,
            "曲师",
            20.,
        ),
        (
            Rect::new(1850., 111.3, 60., 30.),
            TextField::Rating,
            state.rating,
            "难度",
            20.,
        ),
    ];
    for (rect, field, value, placeholder, size) in fields {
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
                font: Font::Regular,
                edit: focused.map(|(_, _, edit)| edit),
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
    let scale = (bar / 64.).clamp(0.85, 1.35);
    let btn_h = 44. * scale;
    let ctrl_h = 36. * scale;
    let y = bottom + (bar - btn_h) * 0.5;
    let ctrl_y = bottom + (bar - ctrl_h) * 0.5;
    let compact = width < 1180.;
    let mut lx = 10. * scale;
    for (action, sprite, enabled) in [
        (Action::Undo, Sprite::Undo, state.can_undo),
        (Action::Redo, Sprite::Redo, state.can_redo),
    ] {
        let rect = Rect::new(lx, y, btn_h, btn_h);
        frame.tool_button(rect, action, false, enabled);
        frame.tint(
            rect.inset(8. * scale),
            sprite,
            if enabled {
                frame.colors.text
            } else {
                frame.colors.disabled
            },
        );
        lx += btn_h + 6. * scale;
    }
    lx += if compact { 14. } else { 24. } * scale;
    let density_label_w = if compact { 82. } else { 92. } * scale;
    frame.text(
        Rect::new(lx, y, density_label_w, btn_h),
        "节拍细分",
        20.,
        frame.colors.secondary,
        Align::Left,
    );
    lx += density_label_w + 6. * scale;
    let density = frame.label_value(|| state.density.to_string());
    let field_w = if compact { 82. } else { 96. } * scale;
    edit_field(
        frame,
        state,
        Rect::new(lx, ctrl_y, field_w, ctrl_h),
        TextField::Density,
        &density,
        true,
    );
    lx += field_w + if compact { 18. } else { 28. } * scale;
    let group_label_w = if compact { 102. } else { 112. } * scale;
    frame.text(
        Rect::new(lx, y, group_label_w, btn_h),
        "当前时间组",
        20.,
        frame.colors.secondary,
        Align::Left,
    );
    lx += group_label_w + 6. * scale;
    frame.button(
        Rect::new(lx, ctrl_y, field_w, ctrl_h),
        Action::Show(Panel::Groups),
        &state.group,
        20.,
        state.chart_loaded,
        false,
    );

    let exit_rect = Rect::new(width - 10. * scale - btn_h, y, btn_h, btn_h);
    frame.icon(exit_rect, Action::Exit, Sprite::Power, false);
    let rate_btn_w = if compact { 84. } else { 96. } * scale;
    let rate_btn_x = exit_rect.x - (if compact { 14. } else { 20. }) * scale - rate_btn_w;
    let rate = frame.label_value(|| format!("{}%", state.rate));
    frame.button(
        Rect::new(rate_btn_x, ctrl_y, rate_btn_w, ctrl_h),
        Action::Rate,
        &rate,
        20.,
        true,
        false,
    );
    let rate_label_w = if compact { 122. } else { 132. } * scale;
    let rate_label_x = (rate_btn_x - 8. * scale - rate_label_w).max(lx + field_w + 12.);
    frame.text(
        Rect::new(
            rate_label_x,
            y,
            (rate_btn_x - 8. * scale - rate_label_x).max(0.),
            btn_h,
        ),
        "乐曲播放速度",
        20.,
        frame.colors.secondary,
        Align::Right,
    );

    left_bar(frame, layout, state);

    let top = width * (230. / 1920.) + 10.;
    let scale = (rail / 84.).min((bottom - top) / 276.).max(0.01);
    let icon_size = 60. * scale;
    let icon_x = right + (rail - icon_size) * 0.5;
    let pitch = 68. * scale;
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
            let dot = 8. * scale;
            let badge = Rect::new(
                rect.right() - dot - 6. * scale,
                rect.y + 6. * scale,
                dot,
                dot,
            );
            frame.tint(badge.outset(2. * scale), Sprite::Thumb, frame.colors.layer);
            frame.tint(badge, Sprite::Thumb, frame.colors.accent);
        }
    }
}

fn top_bar(frame: &mut Frame, layout: &Layout, state: &EditorHud<'_>) {
    let height = 36. * (layout.bar_height / 64.).clamp(0.95, 1.35);
    let y = (layout.bar_height - height) * 0.5;
    let width = layout.bounds.width;
    let mut x = width * (PLAY_END / 1920.) + 14.;
    let available = (width * (SONG_START / 1920.) - 14. - x).max(160.);
    // Keep desktop fields crisp at 96 × 36 (wide) or 64 × 36 (compact), scaling cleanly at 4:3.
    let ideal_entry = height * (if width < 1680. { 64. } else { 96. } / 36.);
    let labels = [
        ("音符流速", TextField::Velocity, 88.0f32),
        ("基准 BPM", TextField::BaseBpm, 94.0f32),
        ("偏移", TextField::Offset, 46.0f32),
        (
            if state.chart_clock {
                "谱面时间"
            } else {
                "音频时间"
            },
            TextField::Time,
            88.0f32,
        ),
    ];
    let fixed_labels: f32 = labels.iter().map(|(_, _, w)| *w).sum();
    let label_gap = 6.;
    let swap_gap = 8.;
    let min_group_gap = 12.;
    let base_overhead = fixed_labels + 4. * label_gap + swap_gap + height;
    let min_slider = 54.;
    let max_entry_budget =
        ((available - base_overhead - 3. * min_group_gap - min_slider - 8.) / 4.).max(52.);
    let entry_width = ideal_entry.min(max_entry_budget);
    let remaining = (available - base_overhead - 4. * entry_width).max(0.);
    let slider_budget = (remaining - 3. * min_group_gap - 8.).max(0.);
    let slider_width = ((available - base_overhead) * 0.21)
        .min(slider_budget)
        .min(180.);
    let show_slider = slider_width >= 36.;
    let used_slider = if show_slider { slider_width + 8. } else { 0. };
    let group_gap = ((remaining - used_slider) / 3.).max(6.);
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
            20.,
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
            x += slider_width + 8.;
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
    let top = (layout.bounds.width * (120. / 1920.) + 8.).max(140.);
    let bottom = layout.bounds.height - layout.bar_height;
    // The two groups need 340 + 232 design units including their separation.
    let scale = (layout.left_rail / 84.)
        .min((bottom - top) / 572.)
        .max(0.01);
    let icon = |y| {
        Rect::new(
            (layout.left_rail - 60. * scale) * 0.5,
            y,
            60. * scale,
            60. * scale,
        )
    };
    let button_width = 76. * scale;
    let text_button = |y, h| {
        Rect::new(
            (layout.left_rail - button_width) * 0.5,
            y,
            button_width,
            h * scale,
        )
    };
    frame.icon(icon(top), Action::Save, Sprite::Save, false);
    let sort = text_button(top + 76. * scale, 36.);
    frame.rail_button(
        sort,
        Action::Sort,
        if state.sort_by_type {
            "按类别"
        } else {
            "按时间"
        },
        19. * scale,
        Font::Regular,
        5. * scale,
        false,
        true,
    );
    frame.icon(
        icon(top + 124. * scale),
        Action::Watch,
        Sprite::Watch,
        state.watch,
    );

    let auto = text_button(top + 200. * scale, 60.);
    frame.rail_button(
        auto,
        Action::Auto,
        "AUTO",
        16. * scale,
        Font::Caption,
        8. * scale,
        state.auto,
        true,
    );
    frame.icon(
        icon(top + 276. * scale),
        Action::Folder,
        Sprite::Folder,
        false,
    );

    let bottom_group = bottom - 232. * scale;
    let obs = text_button(bottom_group, 60.);
    frame.rail_button(
        obs,
        Action::Show(Panel::Obs),
        "OBS",
        19. * scale,
        Font::Regular,
        5. * scale,
        false,
        true,
    );
    frame.icon(
        icon(bottom_group + 76. * scale),
        Action::Camera,
        Sprite::Camera,
        false,
    );
    frame.icon(
        icon(bottom_group + 152. * scale),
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
