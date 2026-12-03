use super::{
    Action, Align, EditMark, Font, Frame, Layout, Paint, Panel, Rect, Sprite, TextField,
    widgets::{DARK, WHITE},
};

pub struct EditorHud<'a> {
    pub chart_loaded: bool,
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
    if !state.chart_loaded {
        let banner = Rect::new(0., -37.3, 1920., 521.1);
        frame.image(banner, Sprite::Tutorial);
        frame.text(
            Rect::new(banner.x, banner.y - 7.5, banner.width, banner.height),
            "欢迎使用 Arcade-Go\n请点击右上角歌曲封面打开谱面文件夹",
            45.,
            [255; 4],
            Align::Center,
        );
    }
    if layout.player < 1. {
        editor_bars(frame, layout, state);
    }
    song_panel(frame, state);
    if state.combo >= 2 {
        frame.paint.push(Paint::Label {
            rect: Rect::new(587., layout.bounds.height * 0.5 - 164., 746., 448.),
            value: state.combo.to_string(),
            size: 171.,
            color: state.combo_color,
            align: Align::Center,
            font: Font::Score,
            edit: None,
        });
    }
    if let Some(notice) = state.notice {
        let width = (notice.chars().count() as f32 * 25. + 80.).clamp(230., 1140.);
        let toast = Rect::new((1920. - width) * 0.5, 88., width, 64.);
        frame.image(toast, Sprite::Tool);
        frame.text(toast.inset(8.), notice, 25., DARK, Align::Center);
    }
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
    let score = format!("{:08}", state.score);
    frame.paint.push(Paint::Label {
        rect: Rect::new(info.x + 82., 38., 315., 80.),
        value: score,
        size: 60.,
        color: [255; 4],
        align: Align::Left,
        font: Font::Score,
        edit: None,
    });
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
    let shift = layout.player;
    let top = -84. * shift;
    let bottom = height - 84. + 84. * shift;
    let left = -120. * shift;
    let right = 1800. + 120. * shift;
    for (rect, sprite, interactive) in [
        (
            Rect::new(left, 0., 120., height),
            Sprite::Left,
            Rect::new(left, 120., 100., (height - 184.).max(0.)),
        ),
        (
            Rect::new(right, 0., 120., height),
            Sprite::Right,
            Rect::new(right + 20., 230., 100., (height - 294.).max(0.)),
        ),
        (
            Rect::new(0., top, 1920., 84.),
            Sprite::Top,
            Rect::new(189., top, 1320., 64.),
        ),
        (
            Rect::new(0., bottom, 1920., 84.),
            Sprite::Bottom,
            Rect::new(0., bottom + 20., 1920., 64.),
        ),
    ] {
        frame.image(rect, sprite);
        frame.block(interactive);
    }
    let y = top + 14.;
    frame.text(
        Rect::new(200., y, 120., 36.),
        "音符流速",
        30.,
        DARK,
        Align::Left,
    );
    frame.slider(
        Rect::new(336., y + 8., 160., 20.),
        Action::Flow,
        (state.velocity as f32 - 30.) / 165.,
        true,
        false,
    );
    edit_field(
        frame,
        state,
        Rect::new(512., y, 100., 36.),
        TextField::Velocity,
        &format!("{:.1}", state.velocity as f32 / 30.),
        true,
    );
    for (x, caption, size, field, value) in [
        (
            644.,
            "流速基准",
            120.,
            TextField::BaseBpm,
            if state.chart_loaded {
                state.bpm.to_string()
            } else {
                "0".into()
            },
        ),
        (
            912.,
            "延迟",
            60.,
            TextField::Offset,
            state.offset.to_string(),
        ),
        (
            1120.,
            if state.chart_clock {
                "谱面时间"
            } else {
                "音频时间"
            },
            120.,
            TextField::Time,
            state.clock.to_string(),
        ),
    ] {
        frame.text(Rect::new(x, y, size, 36.), caption, 30., DARK, Align::Left);
        edit_field(
            frame,
            state,
            Rect::new(x + size + 16., y, 100., 36.),
            field,
            &value,
            field == TextField::Time || state.chart_loaded,
        );
    }
    let swap = Rect::new(1372., y, 36., 36.);
    frame.button(swap, Action::ToggleTime, "", 23., true, false);
    frame.tint(swap.inset(6.), Sprite::Swap, DARK);
    let y = bottom + 28.;
    for (x, action, sprite, enabled) in [
        (8., Action::Undo, Sprite::Undo, state.can_undo),
        (64., Action::Redo, Sprite::Redo, state.can_redo),
    ] {
        let rect = Rect::new(x, y, 48., 48.);
        frame.tool_button(rect, action, false, enabled);
        frame.tint(rect.inset(8.), sprite, [127, 127, 127, 255]);
    }
    frame.text(
        Rect::new(144., y, 120., 48.),
        "节拍细分",
        30.,
        DARK,
        Align::Left,
    );
    edit_field(
        frame,
        state,
        Rect::new(280., y + 6., 100., 36.),
        TextField::Density,
        &state.density.to_string(),
        true,
    );
    frame.text(
        Rect::new(412., y, 150., 48.),
        "当前时间组",
        30.,
        DARK,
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
        Rect::new(1536., y, 180., 48.),
        "乐曲播放速度",
        30.,
        DARK,
        Align::Left,
    );
    frame.button(
        Rect::new(1732., y + 6., 100., 36.),
        Action::Rate,
        &format!("{}%", state.rate),
        23.,
        true,
        false,
    );
    frame.icon(
        Rect::new(1864., y, 48., 48.),
        Action::Exit,
        Sprite::Power,
        false,
    );
    left_bar(frame, left, height, state);
    for (index, (action, sprite)) in [
        (Action::Show(Panel::Timing), Sprite::Timeline),
        (Action::Show(Panel::Skin), Sprite::Skin),
        (Action::Show(Panel::Grid), Sprite::Grid),
        (Action::Show(Panel::Volume), Sprite::Volume),
        (Action::Show(Panel::Hotkeys), Sprite::Hotkeys),
        (Action::Show(Panel::Faults), Sprite::Check),
    ]
    .into_iter()
    .enumerate()
    {
        frame.icon(
            Rect::new(right + 40., 248. + index as f32 * 76., 60., 60.),
            action,
            sprite,
            false,
        );
    }
}

fn left_bar(frame: &mut Frame, x: f32, height: f32, state: &EditorHud<'_>) {
    frame.icon(
        Rect::new(x + 20., 140., 60., 60.),
        Action::Save,
        Sprite::Save,
        false,
    );
    let sort = Rect::new(x + 20., 216., 60., 32.);
    frame.tool_button(sort, Action::Sort, false, true);
    frame.text(
        sort,
        if state.sort_by_type {
            "按类别"
        } else {
            "按时间"
        },
        20.,
        DARK,
        Align::Center,
    );
    frame.icon(
        Rect::new(x + 20., 264., 60., 60.),
        Action::Watch,
        Sprite::Watch,
        state.watch,
    );
    let auto = Rect::new(x + 20., 340., 60., 60.);
    frame.tool_button(auto, Action::Auto, state.auto, true);
    frame.text(auto, "AUTO", 20., DARK, Align::Center);
    frame.icon(
        Rect::new(x + 20., 416., 60., 60.),
        Action::Folder,
        Sprite::Folder,
        false,
    );

    let y = (height - 296.).max(484.);
    let obs = Rect::new(x + 20., y, 60., 60.);
    frame.tool_button(obs, Action::Show(Panel::Obs), false, true);
    frame.text(obs, "OBS", 20., DARK, Align::Center);
    frame.icon(
        Rect::new(x + 20., y + 76., 60., 60.),
        Action::Camera,
        Sprite::Camera,
        false,
    );
    frame.icon(
        Rect::new(x + 20., y + 152., 60., 60.),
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
