use arcade_chart::{EventId, TimingGroupId};
use arcade_editor::{NoteAction, PropertyField, ReselectField, Tool};

use super::Rect;

pub type Color = [u8; 4];
pub const WHITE: Color = [242, 241, 245, 255];
pub const DARK: Color = [50, 50, 50, 255];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sprite {
    Top,
    Bottom,
    Left,
    Right,
    Tool,
    Play,
    PlayDown,
    Pause,
    PauseDown,
    SongInfo,
    Cover,
    ProgressGlow,
    Past,
    Present,
    Future,
    Beyond,
    Eternal,
    Dialog,
    DialogTop,
    DialogButton,
    DialogButtonDown,
    DialogButtonDisabled,
    DialogLeft,
    DialogLeftDown,
    DialogLeftDisabled,
    DialogRight,
    DialogRightDown,
    DialogRightDisabled,
    ShutterLeft,
    ShutterRight,
    Save,
    Undo,
    Redo,
    Watch,
    Folder,
    Camera,
    Settings,
    Timeline,
    Skin,
    Grid,
    Volume,
    Hotkeys,
    Check,
    Power,
    Refresh,
    Swap,
    Tutorial,
    Control,
    Knob,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Font {
    Regular,
    Score,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug)]
pub struct EditMark {
    pub cursor: usize,
    pub selection: [usize; 2],
    pub preedit: bool,
}

#[derive(Clone, Debug)]
pub enum Paint {
    Fill {
        rect: Rect,
        color: Color,
    },
    Image {
        rect: Rect,
        sprite: Sprite,
        color: Color,
    },
    Thumbnail {
        rect: Rect,
        slot: u8,
        source: Thumbnail,
        selected: bool,
    },
    Label {
        rect: Rect,
        value: String,
        size: f32,
        color: Color,
        align: Align,
        font: Font,
        edit: Option<EditMark>,
    },
    Line {
        from: [f32; 2],
        to: [f32; 2],
        width: f32,
        color: Color,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Thumbnail {
    Light,
    Conflict,
    File(std::path::PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Properties,
    Timing,
    Groups,
    Settings,
    Skin,
    Grid,
    Volume,
    Hotkeys,
    Faults,
    Obs,
    Command,
    Exit,
    DeleteGroup,
    Recovery,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextField {
    Velocity,
    BaseBpm,
    Offset,
    Time,
    Title,
    Artist,
    Rating,
    Density,
    Property(PropertyField),
    Timing(EventId),
    GroupAttributes(TimingGroupId),
    UndoLimit,
    GlobalOffset,
    ObsHost,
    ObsPort,
    ObsPassword,
    Command,
    GridX,
    GridY,
    SkinSearch,
    MusicVolume,
    EffectVolume,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Play,
    Open,
    Folder,
    Undo,
    Redo,
    Save,
    Sort,
    Watch,
    Auto,
    Camera,
    Exit,
    ToggleTime,
    Seek,
    Flow,
    Rate,
    Difficulty(u8),
    Show(Panel),
    Close,
    Edit(TextField),
    Create(Tool),
    ToggleArcLine,
    ToggleArcColor,
    CycleArcCurve,
    ToggleArcTap,
    Reselect(ReselectField),
    Note(NoteAction),
    SelectParent,
    SeparateArcTaps,
    Group(Option<TimingGroupId>),
    AddGroup,
    RemoveGroup(TimingGroupId),
    PropertyGroup(Option<TimingGroupId>),
    TimingGroupOptions,
    PropertyOptions(PropertyField),
    PropertyChoice(PropertyField, u8),
    AddTiming,
    RefreshTiming,
    CloneTiming(EventId),
    RemoveTiming(EventId),
    OpenLog,
    MessageConfirm,
    MessageReject,
    MessageScroll,
    ToggleFullscreen,
    ToggleSync,
    Resolution,
    Fps,
    SelectResolution(u8),
    SelectFps(u8),
    SettingsOptionsScroll,
    ToggleGrid,
    ToggleWall,
    VolumeSlider(u8),
    UndoClose,
    DiscardClose,
    ConfirmRemoveGroup,
    SkinReload,
    SkinSide(u8),
    SkinSelect(u8),
    SkinChoice(u8, u16),
    SkinBackground(usize),
    SkinScroll,
    BackgroundFolder,
    BackgroundReload,
    ObsAuth,
    ObsConnect,
    ObsRecord,
    ObsDisconnect,
    ObsStop,
    FaultCheck,
    Hotkey(u8),
    HotkeyScroll,
    ResetHotkeys,
    Recovery(u8),
    Reload,
    CreateMenu,
    MoreArcCurves,
    SetArcCurve(arcade_chart::ArcCurve),
    SetArcTapStandalone(bool),
    IdleCreation,
    ToggleCreation,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub rect: Rect,
    pub action: Option<Action>,
}

#[derive(Default)]
pub struct Frame {
    pub paint: Vec<Paint>,
    hits: Vec<Hit>,
    pointer: Option<[f32; 2]>,
    down: Option<Action>,
}

impl Frame {
    pub fn new(pointer: Option<[f32; 2]>, down: Option<Action>) -> Self {
        Self {
            pointer,
            down,
            ..Self::default()
        }
    }

    pub fn hit(&self, point: [f32; 2]) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .copied()
            .find(|hit| hit.rect.contains(point))
    }

    pub fn control_rect(&self, action: Action) -> Option<Rect> {
        self.hits
            .iter()
            .rev()
            .find(|hit| hit.action == Some(action))
            .map(|hit| hit.rect)
    }

    pub fn block(&mut self, rect: Rect) {
        self.hits.push(Hit { rect, action: None });
    }
    pub fn region(&mut self, rect: Rect, action: Action) {
        self.hits.push(Hit {
            rect,
            action: Some(action),
        });
    }
    pub fn fill(&mut self, rect: Rect, color: Color) {
        self.paint.push(Paint::Fill { rect, color });
    }
    pub fn image(&mut self, rect: Rect, sprite: Sprite) {
        self.tint(rect, sprite, [255; 4]);
    }
    pub fn tint(&mut self, rect: Rect, sprite: Sprite, color: Color) {
        self.paint.push(Paint::Image {
            rect,
            sprite,
            color,
        });
    }
    pub fn text(
        &mut self,
        rect: Rect,
        value: impl Into<String>,
        size: f32,
        color: Color,
        align: Align,
    ) {
        self.paint.push(Paint::Label {
            rect,
            value: value.into(),
            size,
            color,
            align,
            font: Font::Regular,
            edit: None,
        });
    }
    pub fn line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, color: Color) {
        self.paint.push(Paint::Line {
            from,
            to,
            width,
            color,
        });
    }

    pub fn button(
        &mut self,
        rect: Rect,
        action: Action,
        text: &str,
        size: f32,
        enabled: bool,
        active: bool,
    ) {
        self.tint(
            rect,
            Sprite::Control,
            self.control_tint(rect, action, enabled, active),
        );
        self.text(rect.inset(3.), text, size, DARK, Align::Center);
        self.control(rect, action, enabled);
    }

    pub fn field(&mut self, rect: Rect, field: TextField, text: &str, enabled: bool) {
        self.input(rect, field, text, None, enabled, false);
    }

    pub fn focused_field(&mut self, rect: Rect, field: TextField, text: &str, mark: EditMark) {
        self.input(rect, field, text, Some(mark), true, false);
    }

    pub fn input(
        &mut self,
        rect: Rect,
        field: TextField,
        text: &str,
        edit: Option<EditMark>,
        enabled: bool,
        left_aligned: bool,
    ) {
        let action = Action::Edit(field);
        self.tint(
            rect,
            Sprite::Control,
            self.control_tint(rect, action, enabled, false),
        );
        self.paint.push(Paint::Label {
            rect: rect.inset(6.),
            value: text.into(),
            size: 23.,
            color: DARK,
            align: if left_aligned {
                Align::Left
            } else {
                Align::Center
            },
            font: Font::Regular,
            edit,
        });
        self.control(rect, action, enabled);
    }

    pub fn dropdown(&mut self, rect: Rect, action: Action, value: &str, enabled: bool) {
        self.tint(
            rect,
            Sprite::Control,
            self.control_tint(rect, action, enabled, false),
        );
        let text = Rect::new(rect.x + 8., rect.y, rect.width - 33., rect.height);
        self.text(text, value, 22., DARK, Align::Left);
        let x = rect.right() - 14.;
        let y = rect.center()[1];
        self.line([x - 4., y - 2.], [x, y + 2.], 1., [100, 100, 100, 255]);
        self.line([x, y + 2.], [x + 4., y - 2.], 1., [100, 100, 100, 255]);
        self.control(rect, action, enabled);
    }

    pub fn checkbox(&mut self, rect: Rect, action: Action, checked: bool) {
        self.tint(
            rect,
            Sprite::Control,
            self.control_tint(rect, action, true, false),
        );
        if checked {
            let [x, y] = rect.center();
            self.line([x - 8., y], [x - 2., y + 6.], 2.5, DARK);
            self.line([x - 2., y + 6.], [x + 9., y - 7.], 2.5, DARK);
        }
        self.region(rect, action);
    }

    pub fn scrollbar(&mut self, rect: Rect, action: Action, position: f32, visible: f32) {
        self.tint(rect, Sprite::Control, [207, 207, 207, 255]);
        let height = (rect.height * visible).clamp(18., rect.height);
        let handle = Rect::new(
            rect.x + 1.,
            rect.y + (rect.height - height) * position,
            rect.width - 2.,
            height,
        );
        self.tint(handle, Sprite::Control, [249, 249, 249, 255]);
        self.region(rect, action);
    }

    pub fn dropdown_option(&mut self, rect: Rect, action: Action, value: &str, selected: bool) {
        if self.pointer.is_some_and(|pointer| rect.contains(pointer)) {
            self.fill(rect, [230, 230, 230, 255]);
        }
        if selected {
            let [x, y] = [rect.x + 10., rect.center()[1]];
            self.line([x - 4., y], [x - 1., y + 3.], 1.5, DARK);
            self.line([x - 1., y + 3.], [x + 5., y - 4.], 1.5, DARK);
        }
        self.text(
            Rect::new(rect.x + 18., rect.y, rect.width - 20., rect.height),
            value,
            21.,
            DARK,
            Align::Left,
        );
        self.region(rect, action);
    }

    fn control_tint(&self, rect: Rect, action: Action, enabled: bool, active: bool) -> Color {
        if !enabled {
            [221, 221, 221, 255]
        } else if self.down == Some(action) {
            [200, 200, 200, 255]
        } else if self.pointer.is_some_and(|point| rect.contains(point)) {
            [245, 245, 245, 255]
        } else if active {
            [151, 140, 166, 255]
        } else {
            [255; 4]
        }
    }

    pub fn dialog_button(
        &mut self,
        rect: Rect,
        action: Action,
        label: &str,
        states: [Sprite; 3],
        enabled: bool,
    ) {
        let state = if !enabled {
            2
        } else {
            usize::from(self.down == Some(action))
        };
        self.image(rect, states[state]);
        self.text(rect.inset(3.), label, 24., WHITE, Align::Center);
        self.control(rect, action, enabled);
    }

    pub fn icon(&mut self, rect: Rect, action: Action, sprite: Sprite, active: bool) {
        self.tool_button(rect, action, active, true);
        self.tint(
            rect.inset(if rect.width == 48. { 8. } else { 6. }),
            sprite,
            [127, 127, 127, 255],
        );
    }

    pub fn tool_button(&mut self, rect: Rect, action: Action, active: bool, enabled: bool) {
        let base = if active && action == Action::Watch {
            [146, 255, 170, 255]
        } else if active {
            [151, 140, 166, 255]
        } else {
            [230, 230, 230, 255]
        };
        let tint = if !enabled || self.down == Some(action) {
            base.map(|channel| (f32::from(channel) * 0.784).round() as u8)
        } else if self.pointer.is_some_and(|point| rect.contains(point)) {
            base.map(|channel| (f32::from(channel) * 0.961).round() as u8)
        } else {
            base
        };
        self.tint(
            Rect::new(
                rect.x - 8.,
                rect.y - 8.,
                rect.width + 16.,
                rect.height + 16.,
            ),
            Sprite::Tool,
            [tint[0], tint[1], tint[2], 255],
        );
        self.control(rect, action, enabled);
    }

    pub fn slider(
        &mut self,
        rect: Rect,
        action: Action,
        position: f32,
        enabled: bool,
        glowing: bool,
    ) {
        let position = position.clamp(0., 1.);
        let y = rect.center()[1];
        if action == Action::Seek {
            let x = rect.x + rect.width * position;
            self.fill(Rect::new(rect.x, y - 2., x - rect.x, 4.), [255; 4]);
            if glowing {
                self.image(Rect::new(x - 14., y - 14., 28., 28.), Sprite::ProgressGlow);
            } else {
                self.tint(
                    Rect::new(x - 9., y - 9., 18., 18.),
                    Sprite::Knob,
                    if enabled {
                        [255; 4]
                    } else {
                        [200, 200, 200, 128]
                    },
                );
            }
            self.control(Rect::new(rect.x, y - 9., rect.width, 18.), action, enabled);
            return;
        }
        let track = Rect::new(rect.x + 10., y - 4., rect.width - 20., 8.);
        self.tint(track, Sprite::Control, [218, 218, 218, 255]);
        let x = track.x + track.width * position;
        self.image(Rect::new(x - 9., y - 9., 18., 18.), Sprite::Knob);
        self.control(
            Rect::new(track.x, rect.y, track.width, rect.height),
            action,
            enabled,
        );
    }

    pub fn control(&mut self, rect: Rect, action: Action, enabled: bool) {
        if enabled {
            self.region(rect, action);
        } else {
            self.block(rect);
        }
    }
}
