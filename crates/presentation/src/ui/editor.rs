use super::{
    Action, Align, EditMark, Elevation, Font, Frame, Layout, Paint, Panel, Rect, Sprite, TextField,
    widgets::WHITE,
};

pub struct EditorHud<'a> {
    pub chart_loaded: bool,
    pub chrome_opacity: f32,
    pub project: bool,
    pub playing: bool,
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
        let width = (notice.chars().count() as f32 * 25. + 80.).clamp(230., 1140.);
        let toast = Rect::new((layout.bounds.width - width) * 0.5, 88., width, 64.);
        frame.shadow(toast, Elevation::Card);
        frame.surface(toast);
        frame.text(
            toast.inset(8.),
            notice,
            25.,
            frame.colors.text,
            Align::Center,
        );
    }
}

pub fn welcome_card(frame: &mut Frame, layout: &Layout) {
    let [x, y] = layout.bounds.center();
    let card = Rect::new(x - 264., y - 106., 528., 212.);
    frame.shadow(card, Elevation::Card);
    frame.surface(card);
    frame.block(card);
    frame.text(
        Rect::new(card.x + 32., card.y + 20., 464., 56.),
        "欢迎使用 Arcade-Go",
        36.,
        frame.colors.text,
        Align::Left,
    );
    frame.text(
        Rect::new(card.x + 32., card.y + 80., 464., 34.),
        "选择歌曲工程文件夹，开始编辑谱面。",
        23.,
        frame.colors.secondary,
        Align::Left,
    );
    frame.button(
        Rect::new(card.x + 32., card.bottom() - 72., 232., 48.),
        Action::Open,
        "打开谱面文件夹",
        24.,
        true,
        true,
    );
}

fn song_panel(frame: &mut Frame, state: &EditorHud<'_>) {
    let pause = Rect::new(-65., 20., 254., 100.);
    let button = match (state.playing, state.pressed == Some(Action::Play)) {
        (false, false) => Sprite::Play,
        (false, true) => Sprite::PlayDown,
        (true, false) => Sprite::Pause,
        (true, true) => Sprite::PauseDown,
    };
    frame.image(pause, button);
    frame.region(Rect::new(0., 20., 189., 100.), Action::Play);

    let info = Rect::new(1509.3334, 20., 410.6666, 209.3333);
    frame.block(info);
    frame.image(info, Sprite::SongInfo);
    let playing = state.playing;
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
        state.chart_loaded && !playing,
        playing,
    );

    let cover = Rect::new(info.x + 64.8, 133.3, 88., 88.);
    frame.image(cover, Sprite::Cover);
    frame.control(cover, Action::Open, !playing);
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
        frame.control(rect, Action::Edit(field), state.project && !playing);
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
        if !playing {
            frame.control(rect, Action::Difficulty(index as u8), state.project);
        }
    }
}

fn editor_bars(frame: &mut Frame, layout: &Layout, state: &EditorHud<'_>) {
    let height = layout.bounds.height;
    let width = layout.bounds.width;
    let rail = Layout::RAIL;
    let right = width - rail;
    let bottom = height - 84.;
    for rect in [
        Rect::new(0., 0., layout.left_rail, height),
        Rect::new(right, 0., rail, height),
        Rect::new(0., 0., width, 64.),
        Rect::new(0., height - 64., width, 64.),
    ] {
        frame.fill(rect, frame.colors.layer);
        frame.block(rect);
    }
    for x in [layout.left_rail - 1.5, right] {
        frame.fill(Rect::new(x, 64., 1.5, height - 128.), frame.colors.stroke);
    }
    for y in [62.5, height - 64.] {
        frame.fill(Rect::new(0., y, width, 1.5), frame.colors.stroke);
    }
    let y = 14.;
    let compact = width < 1700.;
    let mut x = width * (189. / 1920.) + 8.;
    let values = [
        frame.label_value(|| format!("{:.1}", state.velocity as f32 / 30.)),
        frame.label_value(|| state.bpm.to_string()),
        frame.label_value(|| state.offset.to_string()),
        frame.label_value(|| state.clock.to_string()),
    ];
    for ((caption, field), value) in [
        ("音符流速", TextField::Velocity),
        ("基准 BPM", TextField::BaseBpm),
        ("偏移", TextField::Offset),
        (
            if state.chart_clock {
                "谱面时间"
            } else {
                "音频时间"
            },
            TextField::Time,
        ),
    ]
    .into_iter()
    .zip(values)
    {
        let label_width = if caption == "偏移" { 52. } else { 102. };
        frame.text(
            Rect::new(x, y, label_width, 36.),
            caption,
            22.,
            frame.colors.secondary,
            Align::Left,
        );
        x += label_width + 6.;
        if field == TextField::Velocity {
            let slider_width = if compact { 64. } else { 122. };
            frame.slider(
                Rect::new(x, y + 4., slider_width, 28.),
                Action::Flow,
                (state.velocity as f32 - 30.) / 165.,
                true,
                false,
            );
            x += slider_width + 8.;
        }
        let entry_width = if compact { 64. } else { 96. };
        edit_field(
            frame,
            state,
            Rect::new(x, y, entry_width, 36.),
            field,
            &value,
            state.chart_loaded || matches!(field, TextField::Velocity | TextField::Time),
        );
        x += entry_width + 16.;
    }
    frame.icon(
        Rect::new(x, y, 36., 36.),
        Action::ToggleTime,
        Sprite::Swap,
        false,
    );
    let y = bottom + 28.;
    for (x, action, sprite, enabled) in [
        (8., Action::Undo, Sprite::Undo, state.can_undo),
        (64., Action::Redo, Sprite::Redo, state.can_redo),
    ] {
        let rect = Rect::new(x, y, 48., 48.);
        frame.tool_button(rect, action, false, enabled);
        frame.tint(
            rect.inset(8.),
            sprite,
            if enabled {
                frame.colors.text
            } else {
                frame.colors.disabled
            },
        );
    }
    frame.text(
        Rect::new(144., y, 120., 48.),
        "节拍细分",
        23.,
        frame.colors.secondary,
        Align::Left,
    );
    let density = frame.label_value(|| state.density.to_string());
    edit_field(
        frame,
        state,
        Rect::new(280., y + 6., 100., 36.),
        TextField::Density,
        &density,
        true,
    );
    frame.text(
        Rect::new(412., y, 150., 48.),
        "当前时间组",
        23.,
        frame.colors.secondary,
        Align::Left,
    );
    frame.button(
        Rect::new(578., y + 6., 100., 36.),
        Action::Show(Panel::Groups),
        &state.group,
        23.,
        state.chart_loaded,
        false,
    );
    frame.text(
        Rect::new(width - 384., y, 180., 48.),
        "乐曲播放速度",
        23.,
        frame.colors.secondary,
        Align::Left,
    );
    let rate = frame.label_value(|| format!("{}%", state.rate));
    frame.button(
        Rect::new(width - 188., y + 6., 100., 36.),
        Action::Rate,
        &rate,
        23.,
        true,
        false,
    );
    frame.icon(
        Rect::new(width - 56., y, 48., 48.),
        Action::Exit,
        Sprite::Power,
        false,
    );
    left_bar(frame, layout, state);
    for (index, (action, sprite)) in [
        (Action::Show(Panel::Timing), Sprite::Timeline),
        (Action::Show(Panel::Faults), Sprite::Check),
    ]
    .into_iter()
    .enumerate()
    {
        frame.icon(
            Rect::new(
                right + 12.,
                width * (230. / 1920.) + 8. + index as f32 * 68.,
                60.,
                60.,
            ),
            action,
            sprite,
            false,
        );
    }
}

fn left_bar(frame: &mut Frame, layout: &Layout, state: &EditorHud<'_>) {
    // Anchor below the skin's playback button, whose size follows the window width.
    let top = (layout.bounds.width * (120. / 1920.) + 8.).max(140.);
    let icon_x = (layout.left_rail - 60.) * 0.5;
    let icon = |y: f32| Rect::new(icon_x, y, 60., 60.);
    let text_button = |y: f32, h: f32| Rect::new(4., y, layout.left_rail - 8., h);
    frame.icon(icon(top), Action::Save, Sprite::Save, false);
    let sort = text_button(top + 76., 36.);
    frame.tool_button(sort, Action::Sort, false, true);
    frame.text(
        sort.inset(5.),
        if state.sort_by_type {
            "按类别"
        } else {
            "按时间"
        },
        19.,
        frame.colors.text,
        Align::Center,
    );
    frame.icon(icon(top + 124.), Action::Watch, Sprite::Watch, state.watch);

    let auto = text_button(top + 200., 60.);
    frame.tool_button(auto, Action::Auto, state.auto, true);
    if frame.paints() {
        frame.paint.push(Paint::Label {
            rect: auto.inset(8.),
            value: "AUTO".into(),
            size: 16.,
            font: Font::Caption,
            color: if state.auto {
                frame.colors.accent
            } else {
                frame.colors.text
            },
            align: Align::Center,
            edit: None,
        });
    }
    frame.icon(icon(top + 276.), Action::Folder, Sprite::Folder, false);

    let bottom_group = (layout.bounds.height - 296.).max(top + 340.);
    let obs = text_button(bottom_group, 60.);
    frame.tool_button(obs, Action::Show(Panel::Obs), false, true);
    frame.text(obs.inset(5.), "OBS", 19., frame.colors.text, Align::Center);
    frame.icon(
        icon(bottom_group + 76.),
        Action::Camera,
        Sprite::Camera,
        false,
    );
    frame.icon(
        icon(bottom_group + 152.),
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
