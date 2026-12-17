use arco_chart::{EventId, TimingGroupId};
use arco_editor::{NoteAction, PropertyField, ReselectField, Tool};

use super::{Palette, Rect, Sector};

pub type Color = [u8; 4];

/// Fluent 2 corner radii in design units: 4 px for controls and 8 px for cards at 100% scaling.
pub const RADIUS_CONTROL: f32 = 6.;
pub const RADIUS_CARD: f32 = 12.;
/// Focus indicator: a 1 px inner gap and a 2 px outer ring around the control.
const FOCUS_GAP: f32 = 1.5;
const FOCUS_RING: f32 = 3.;

/// Fluent 2 elevation levels, expressed in design units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elevation {
    Card,
    Drawer,
    Flyout,
    Dialog,
}

impl Elevation {
    /// Distance over which the shadow fades out.
    fn blur(self) -> f32 {
        match self {
            Self::Card => 12.,
            Self::Drawer => 32.,
            Self::Flyout => 24.,
            Self::Dialog => 48.,
        }
    }
    fn offset(self) -> f32 {
        match self {
            Self::Card => 3.,
            Self::Drawer => 8.,
            Self::Flyout => 6.,
            Self::Dialog => 12.,
        }
    }
}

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
    Tutorial,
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
    Songlist,
    Agent,
    Spectrum,
    ToastSuccess,
    ToastError,
    ToastWarning,
    ToastInfo,
    ExternalTools,
    RadialMenu,
    Control,
    Knob,
    Card,
    CutoffPast,
    CutoffPresent,
    CutoffFuture,
    CutoffBeyond,
    CutoffEternal,
    Diamond,
    Thumb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Error,
    Warning,
    Info,
}

pub struct ToastView<'a> {
    pub id: u8,
    pub kind: ToastKind,
    pub message: &'a str,
    pub progress: f32,
    pub alpha: f32,
    pub offset_y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Font {
    Regular,
    Semibold,
    Caption,
    Skin,
    SkinSemibold,
    Score,
    /// Gameplay combo label typeface, with an OFL fallback in the default skin shipped with Arco.
    SkinCombo,
    Tabular,
    Difficulty,
}

impl Font {
    pub fn is_desktop(self) -> bool {
        matches!(
            self,
            Self::Regular | Self::Semibold | Self::Caption | Self::Tabular
        )
    }
    /// Rasterize the requested design em at the nearest whole device pixel.
    pub fn physical_size(size: f32, scale: f32) -> u16 {
        (size * scale).round().max(1.) as u16
    }
}

#[cfg(test)]
mod font_tests {
    use super::Font;
    use crate::ui::Layout;

    #[test]
    fn raster_size_follows_the_layout_to_the_nearest_pixel() {
        for (window, expected) in [
            ([640, 360], [4, 6, 9, 57]),
            ([800, 450], [5, 8, 12, 71]),
            ([960, 540], [6, 9, 14, 86]),
            ([1280, 720], [8, 12, 19, 114]),
            ([1920, 1080], [12, 18, 28, 171]),
            ([2560, 1440], [16, 24, 37, 228]),
            ([3840, 2160], [24, 36, 56, 342]),
            ([1024, 768], [6, 10, 15, 91]),
            ([450, 800], [3, 4, 7, 40]),
        ] {
            let layout = Layout::new(window, 0.).unwrap();
            let design_sizes = [12., 18., 28., 171.];
            let actual = design_sizes.map(|size| Font::physical_size(size, layout.scale));
            assert_eq!(actual, expected, "{window:?}");
            for (size, pixel_size) in design_sizes.into_iter().zip(actual) {
                assert!(
                    (f32::from(pixel_size) / layout.scale - size).abs()
                        <= 0.5 / layout.scale + 0.001
                );
            }
        }
        assert_eq!(Font::physical_size(12., 0.01), 1);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug)]
pub struct EditMark {
    pub field: TextField,
    pub cursor: usize,
    pub selection: [usize; 2],
    pub preedit: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextEffect {
    None,
    Shadow {
        color: Color,
        offset: [f32; 2],
    },
    Outline {
        color: Color,
        radius: f32,
    },
    OutlineShadow {
        outline: Color,
        outline_radius: f32,
        shadow: Color,
        shadow_offset: [f32; 2],
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceKind {
    Matte,
    Acrylic,
    MicaBar,
    Scrim,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Corners {
    #[default]
    All,
    Left,
    Right,
    Bottom,
    None,
}

/// A uniform scale and translation in desktop design units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerTransform {
    pub offset: [f32; 2],
    pub pivot: [f32; 2],
    pub scale: f32,
}

impl LayerTransform {
    pub fn point(self, point: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|i| {
            self.pivot[i] + (point[i] - self.pivot[i]) * self.scale + self.offset[i]
        })
    }

    pub fn inverse(self) -> Self {
        Self {
            scale: self.scale.recip(),
            offset: self.offset.map(|value| -value / self.scale),
            ..self
        }
    }

    pub fn rect(self, rect: Rect) -> Rect {
        let [x, y] = self.point([rect.x, rect.y]);
        Rect::new(x, y, rect.width * self.scale, rect.height * self.scale)
    }

    fn compose(self, inner: Self) -> Self {
        let origin = self.point(inner.point(inner.pivot));
        Self {
            pivot: inner.pivot,
            offset: std::array::from_fn(|i| origin[i] - inner.pivot[i]),
            scale: self.scale * inner.scale,
        }
    }

    // Rebase a motion instruction when a legacy skin layer rewrites its local geometry.
    fn rebase(&mut self, origin: [f32; 2], scale: f32) {
        self.pivot = std::array::from_fn(|i| origin[i] + self.pivot[i] * scale);
        self.offset = self.offset.map(|value| value * scale);
    }
}

#[derive(Clone, Debug)]
pub enum Paint {
    /// Some pushes a local clip; None restores the preceding clip.
    Clip(Option<Rect>),
    Transform(Option<LayerTransform>),
    Material {
        rect: Rect,
        kind: SurfaceKind,
        corners: Corners,
        color: Color,
    },
    SkinFill {
        rect: Rect,
        color: Color,
    },
    Surface {
        rect: Rect,
        sprite: Sprite,
        fill: Color,
        stroke: Color,
    },
    /// Soft elevation shadow under a rounded surface. `blur` is the falloff distance.
    Shadow {
        rect: Rect,
        corners: Corners,
        radius: f32,
        blur: f32,
        color: Color,
    },
    /// Rounded outline drawn inside `rect`, used by the focus indicator and knob borders.
    Ring {
        rect: Rect,
        radius: f32,
        width: f32,
        color: Color,
    },
    /// Zero width fills the sector, positive draws an inside outline, and negative adds a shadow.
    Sector {
        sector: Sector,
        width: f32,
        color: Color,
        acrylic: bool,
    },
    Fill {
        rect: Rect,
        color: Color,
    },
    Image {
        rect: Rect,
        sprite: Sprite,
        color: Color,
    },
    /// Sprite drawn with normalized sub-UV `[u0, v0, u1, v1]` inside its atlas tile (e.g. vertical HP bar fill).
    ImageClipped {
        rect: Rect,
        sprite: Sprite,
        color: Color,
        uv: [f32; 4],
    },
    Thumbnail {
        rect: Rect,
        slot: u8,
        source: Thumbnail,
        selected: bool,
        opacity: u8,
    },
    Label {
        rect: Rect,
        value: String,
        size: f32,
        color: Color,
        align: Align,
        font: Font,
        edit: Option<EditMark>,
        fit: bool,
    },
    /// Gameplay HUD text supporting subtle drop shadow, outline stroke, and fixed-width tabular digits.
    HudLabel {
        rect: Rect,
        value: String,
        size: f32,
        /// Extra advance between glyphs, in the same units as `size`.
        spacing: f32,
        color: Color,
        effect: TextEffect,
        align: Align,
        font: Font,
        tabular: bool,
        compress: bool,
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
    ProjectSettings,
    Obs,
    Command,
    Exit,
    DeleteGroup,
    Recovery,
    AgentMcp,
    ExternalTools,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimingPanelTab {
    #[default]
    Timing,
    SceneControl,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsPage {
    #[default]
    Appearance,
    Video,
    Editing,
    Skin,
    Volume,
    Hotkeys,
    Spectrum,
    RadialMenu,
    Agent,
    About,
}

impl SettingsPage {
    pub fn panel(self) -> Panel {
        match self {
            Self::Skin => Panel::Skin,
            Self::Volume => Panel::Volume,
            Self::Hotkeys => Panel::Hotkeys,
            _ => Panel::Settings,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    SceneControl(EventId),
    GroupAttributes(TimingGroupId),
    UndoLimit,
    ArcNodeTimeTolerance,
    ArcNodePositionTolerance,
    GlobalOffset,
    ObsHost,
    ObsPort,
    ObsPassword,
    McpPort,
    Command,
    GridX,
    GridY,
    SkinSearch,
    MusicVolume,
    EffectVolume,
    AudioDeviceBuffer,
    AudioInputBuffer,
    Radial(RadialField),
    Project(ProjectField),
    Songlist(SonglistField),
    ExternalToolParam(u16),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProjectSettingsTab {
    #[default]
    Project,
    VideoBackground,
    Songlist,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProjectField {
    BaseBpm,
    DifficultyRating(u8),
    DifficultyBaseBpm(u8),
    VideoOffset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RadialField {
    Title,
    Label,
    Search,
    Param(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadialAction {
    Entry(u8),
    Item(u8),
    Preview(u8),
    PreviewState(u8),
    PreviewActual(bool),
    PreviewBack,
    Breadcrumb(u8),
    OpenChild,
    OpenPages,
    NewPage,
    Link,
    RemovePage,
    AddCommand,
    AddAtDirection(u8),
    ChangeCommand,
    AddSlot,
    EnterCommand,
    ClearEnter,
    Remove,
    MoveToPage,
    Layout(bool),
    RulesTab(bool),
    More,
    ConditionOptions,
    Condition(u8),
    Pick(u16),
    PickerPage(i8),
    PickerCategory(u8),
    ClosePicker,
    ParamPage(i8),
    ParamOptions(u8),
    ParamChoice(u8, u8),
    Discard,
    Apply,
    Reset,
    Import,
    Export,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SonglistPage {
    #[default]
    Song,
    Resources,
    Titles,
    Difficulties,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SonglistField {
    Id,
    Index,
    Pack,
    Purchase,
    Bpm,
    Version,
    Side,
    Background,
    InverseBackground,
    PreviewStart,
    PreviewEnd,
    Date,
    Title(u8),
    Rating(u8),
    ChartDesigner(u8),
    JacketDesigner(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Play,
    PlayInPlayer,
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
    SettingsPage(SettingsPage),
    Language,
    SelectLanguage(super::FontLocale),
    SystemAppearance,
    LightAppearance,
    DarkAppearance,
    ToggleVsync,
    ToggleAntialiasing,
    ToggleSharpen,
    ToggleMica,
    ToggleMotion,
    TogglePerformanceMonitor,
    PinProperties,
    DragProperties,
    ResizeProperties,
    ToggleTime,
    Seek,
    Flow,
    Rate,
    DifficultyOptions,
    Difficulty(u8),
    Show(Panel),
    Close,
    DismissPanel,
    Edit(TextField),
    Create(Tool),
    ToggleArcLine,
    ToggleArcColor,
    CycleArcCurve,
    ToggleArcTap,
    Reselect(ReselectField),
    Note(NoteAction),
    MirrorTransfer,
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
    TimingTab(TimingPanelTab),
    SceneControlOptions,
    SceneControlChoice(u8),
    AddSceneControl,
    CloneSceneControl(EventId),
    RemoveSceneControl(EventId),
    OpenLog,
    FontLicense,
    MessageConfirm,
    MessageReject,
    MessageScroll,
    ToggleFullscreen,
    SetAudioSyncMode(u8),
    ToggleSpectrum,
    ToggleArcNodeEditing,
    DismissToast(u8),
    ToggleSpectrumPlayback,
    SpectrumFrequency(bool),
    SpectrumFloor,
    SpectrumGain,
    SpectrumOpacity,
    ToggleAutoAudioLatency,
    AudioApi,
    SelectAudioApi(u8),
    Resolution,
    Fps,
    SelectResolution(u8),
    SelectFps(u8),
    SettingsOptionsScroll,
    ToggleGrid,
    DragMode(arco_editor::DragMode),
    ToggleWall,
    VolumeSlider(u8),
    UndoClose,
    DiscardClose,
    ConfirmRemoveGroup,
    SkinReload,
    SkinFolderPick,
    SkinFolderReset,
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
    ProjectSettingsTab(ProjectSettingsTab),
    ProjectDifficulty(u8),
    ProjectRatingExplicit(u8),
    SaveProjectSettings,
    VideoScope(bool),
    VideoEnabled,
    VideoPickFile,
    VideoClearFile,
    VideoClearDifficultyOverride,
    VideoLoop,
    VideoFollowRate,
    VideoOpacity,
    VideoDarken,
    SonglistPage(SonglistPage),
    SonglistDifficulty(u8),
    SonglistInscribed,
    SaveSonglistSettings,
    ExportSonglist,
    Hotkey(u8),
    HotkeyScroll,
    PanelScroll,
    PickerScroll,
    ResetHotkeys,
    Recovery(u8),
    Reload,
    CreateMenu,
    MoreArcCurves,
    SetArcCurve(arco_chart::ArcCurve),
    SetArcTapStandalone(bool),
    IdleCreation,
    ToggleCreation,
    DynamicMenuItem(u16),
    CloseMarkingMenu,
    Radial(RadialAction),
    McpToggle,
    McpAutoStart,
    McpCopyEndpoint,
    AgentMode(u8),
    AgentAcceptProposal,
    AgentRejectProposal,
    AgentReloadScripts,
    SelectExternalTool(usize),
    RunExternalTool(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollKind {
    Panel,
    Options,
    Message,
    Picker,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollRegion {
    pub kind: ScrollKind,
    pub max: f32,
    pub step: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub rect: Rect,
    pub action: Option<Action>,
    pub editor_chrome: bool,
    pub segment_origin: Option<usize>,
    sector: Option<Sector>,
    clip: Option<Rect>,
    scroll: Option<ScrollRegion>,
    scale: f32,
}

#[derive(Default)]
pub struct Frame {
    pub colors: Palette,
    pub font_locale: super::FontLocale,
    pub materials: bool,
    pub allow_acrylic: bool,
    pub desktop_scale: f32,
    transform: Option<LayerTransform>,
    pub paint: Vec<Paint>,
    hits: Vec<Hit>,
    pub(super) pointer: Option<[f32; 2]>,
    pub(super) down: Option<Action>,
    pub feedback: Option<(Action, f32, bool)>,
    pub hover: Option<[(Option<Action>, f32); 2]>,
    pub segment_motion: Option<(Action, usize, f32)>,
    pub toggle_motion: Option<(Action, f32)>,
    pub dropdown_motion: f32,
    hits_only: bool,
    capture_flyout: bool,
    flyout_above: Option<bool>,
}

/// Room for a typical editor or settings frame so neither list grows while drawing.
const PAINT_CAPACITY: usize = 160;
const HIT_CAPACITY: usize = 96;

#[cfg(test)]
#[test]
fn transformed_layers_scale_text_and_hit_regions_together() {
    let mut frame = Frame::new(Some([115., 60.]), None);
    let field = TextField::Property(PropertyField::Smoothness);
    frame.transform_layer([100., 50.], 1.5, |frame| {
        assert_eq!(frame.pointer, Some([10., 10. / 1.5]));
        frame.field(Rect::new(0., 0., 80., 24.), field, "1.5", true);
    });
    let hit = frame.hit([115., 60.]).unwrap();
    assert_eq!(hit.action, Some(Action::Edit(field)));
    assert_eq!(hit.rect, Rect::new(100., 50., 120., 36.));
    frame.focus_ring(Action::Edit(field));
    assert!(
        frame
            .paint
            .iter()
            .any(|paint| matches!(paint, Paint::Ring { width, .. } if *width == FOCUS_RING * 1.5))
    );
    assert!(
        frame
            .paint
            .iter()
            .any(|paint| matches!(paint, Paint::Label { size: 36., .. }))
    );
}

#[cfg(test)]
#[test]
fn nested_clip_intersects_paint_and_hits_then_restores_outer_scope() {
    let outer = Rect::new(10., 10., 40., 40.);
    let mut frame = Frame::new(None, None);
    frame.clip_layer(outer, |frame| {
        frame.transform_layer([20., 20.], 2., |frame| {
            frame.clip_layer(Rect::new(0., 0., 20., 20.), |frame| {
                frame.region(Rect::new(-5., -5., 40., 40.), Action::Save);
                frame.region(Rect::new(28., 0., 4., 4.), Action::Undo);
            });
        });
        frame.region(Rect::new(10., 10., 8., 8.), Action::Open);
    });
    assert_eq!(
        frame.control_rect(Action::Save),
        Some(Rect::new(20., 20., 30., 30.))
    );
    assert!(frame.control_rect(Action::Undo).is_none());
    assert_eq!(
        frame.hit([12., 12.]).and_then(|hit| hit.action),
        Some(Action::Open)
    );
    assert!(frame.hit([51., 30.]).is_none());
    let clips: Vec<_> = frame
        .paint
        .iter()
        .filter_map(|paint| match paint {
            Paint::Clip(clip) => Some(*clip),
            _ => None,
        })
        .collect();
    assert_eq!(
        clips,
        [Some(outer), Some(Rect::new(20., 20., 40., 40.)), None, None]
    );
}

#[cfg(test)]
#[test]
fn motion_layers_compose_without_changing_text_or_moving_the_outer_clip() {
    let mut frame = Frame::new(Some([49., 16.]), None);
    let viewport = Rect::new(38., 0., 20., 30.);
    let label = Rect::new(4., 6., 16., 12.);
    frame.clip_layer(viewport, |frame| {
        frame.motion_layer([32., 0.], [0.; 2], 2., 1., true, |frame| {
            frame.motion_layer([3., 2.], [0.; 2], 0.5, 0.5, true, |frame| {
                assert_eq!(frame.pointer(), Some([11., 12.]));
                frame.clip_layer(label, |frame| {
                    frame.text(label, "Stable", 22., [255; 4], Align::Left);
                    frame.region(label, Action::Save);
                });
            });
        });
    });
    let [
        Paint::Clip(Some(outer)),
        Paint::Transform(Some(first)),
        Paint::Transform(Some(inner)),
        Paint::Clip(Some(local)),
        Paint::Label {
            rect, size, color, ..
        },
        Paint::Clip(None),
        Paint::Transform(Some(restored)),
        Paint::Transform(None),
        Paint::Clip(None),
    ] = frame.paint.as_slice()
    else {
        panic!("motion and clip layers must restore their enclosing states");
    };
    assert_eq!(*outer, viewport);
    assert_eq!(*first, *restored);
    assert_eq!(*local, label);
    assert_eq!((*rect, *size, color[3]), (label, 22., 128));
    assert_eq!(
        inner.rect(label).intersect(viewport),
        Rect::new(42., 10., 16., 12.)
    );
    assert_eq!(
        frame.control_rect(Action::Save),
        Some(Rect::new(42., 10., 16., 12.))
    );
    assert!(frame.hit([58.5, 15.]).is_none());
}

impl Frame {
    pub fn pointer(&self) -> Option<[f32; 2]> {
        self.pointer
    }

    pub fn new(pointer: Option<[f32; 2]>, down: Option<Action>) -> Self {
        Self::with_capacity(pointer, down, false)
    }

    /// A frame for pointer paths: it records the same hit regions as `new` and skips every paint.
    pub fn hits_only(pointer: Option<[f32; 2]>, down: Option<Action>) -> Self {
        Self::with_capacity(pointer, down, true)
    }

    /// Evaluate the active panel layout while recording only its flyout.
    pub fn flyout_snapshot() -> Self {
        Self {
            capture_flyout: true,
            ..Self::hits_only(None, None)
        }
    }

    pub fn into_flyout_snapshot(self) -> Option<(bool, Vec<Paint>)> {
        Some((self.flyout_above?, self.paint))
    }

    fn with_capacity(pointer: Option<[f32; 2]>, down: Option<Action>, hits_only: bool) -> Self {
        Self {
            pointer,
            down,
            hits_only,
            paint: if hits_only {
                Vec::new()
            } else {
                Vec::with_capacity(PAINT_CAPACITY)
            },
            hits: Vec::with_capacity(HIT_CAPACITY),
            ..Self::default()
        }
    }

    /// False while the frame only collects pointer regions, so callers can skip text they format.
    pub fn paints(&self) -> bool {
        !self.hits_only
    }

    /// Format a label only when the frame records paint; pointer regions never need the text.
    pub fn label_value(&self, value: impl FnOnce() -> String) -> String {
        if self.hits_only {
            String::new()
        } else {
            value()
        }
    }

    pub fn clip_layer(&mut self, rect: Rect, draw: impl FnOnce(&mut Self)) {
        let start = self.hits.len();
        let pointer = self.pointer;
        self.pointer = pointer.filter(|&point| rect.contains(point));
        self.emit(Paint::Clip(Some(rect)));
        draw(self);
        self.pointer = pointer;
        self.emit(Paint::Clip(None));
        let mut index = start;
        for i in start..self.hits.len() {
            let mut hit = self.hits[i];
            if hit.sector.is_some() {
                hit.clip = Some(hit.clip.map_or(rect, |clip| clip.intersect(rect)));
            }
            hit.rect = hit.rect.intersect(rect);
            if hit.rect.width > 0. && hit.rect.height > 0. {
                self.hits[index] = hit;
                index += 1;
            }
        }
        self.hits.truncate(index);
    }

    pub fn acrylic_enabled(&self) -> bool {
        self.materials && self.allow_acrylic
    }

    pub fn acrylic(&mut self, rect: Rect) {
        self.acrylic_with_corners(rect, Corners::All);
    }

    pub(super) fn acrylic_with_corners(&mut self, rect: Rect, corners: Corners) {
        if self.acrylic_enabled() {
            let color = if self.colors.layer == Palette::DARK.layer {
                [32, 32, 36, 255]
            } else {
                [248, 248, 252, 255]
            };
            self.emit(Paint::Material {
                rect,
                kind: SurfaceKind::Acrylic,
                corners,
                color,
            });
        } else if corners == Corners::All {
            self.surface_fill(rect, self.colors.layer);
        } else {
            self.matte(rect, corners, self.colors.layer);
        }
    }

    pub(super) fn matte(&mut self, rect: Rect, corners: Corners, color: Color) {
        self.emit(Paint::Material {
            rect,
            kind: SurfaceKind::Matte,
            corners,
            color,
        });
    }

    pub fn mica_bar(&mut self, rect: Rect) {
        if self.materials {
            self.emit(Paint::Material {
                rect,
                kind: SurfaceKind::MicaBar,
                corners: Corners::None,
                color: self.colors.layer,
            });
        } else {
            self.fill(rect, self.colors.layer);
        }
    }

    pub fn scrim(&mut self, rect: Rect) {
        let color = if self.colors.layer == Palette::DARK.layer {
            [8, 10, 14, 112]
        } else {
            [18, 20, 28, 61]
        };
        if self.acrylic_enabled() {
            self.emit(Paint::Material {
                rect,
                kind: SurfaceKind::Scrim,
                corners: Corners::None,
                color,
            });
        } else {
            self.fill(rect, color);
        }
        self.block(rect);
    }

    pub(super) fn emit(&mut self, paint: Paint) {
        if !self.hits_only {
            self.paint.push(paint);
        }
    }

    /// Append a skin-authored layer using the same transform for paint and pointer regions.
    pub(super) fn skin_layer(&mut self, scale: f32, draw: impl FnOnce(&mut Self)) {
        let first = self.paint.len();
        self.transform_layer([0.; 2], scale, draw);
        for paint in &mut self.paint[first..] {
            match paint {
                Paint::Label { font, .. } | Paint::HudLabel { font, .. }
                    if *font == Font::Regular =>
                {
                    *font = Font::Skin;
                }
                Paint::Fill { rect, color } => {
                    *paint = Paint::SkinFill {
                        rect: *rect,
                        color: *color,
                    };
                }
                _ => {}
            }
        }
    }

    /// Draw in local coordinates, then map the new paint and hit regions into the frame.
    pub fn transform_layer(&mut self, origin: [f32; 2], scale: f32, draw: impl FnOnce(&mut Self)) {
        let first_paint = self.paint.len();
        let first_hit = self.hits.len();
        let pointer = self.pointer;
        let [ox, oy] = origin;
        self.pointer = pointer.map(|[x, y]| [(x - ox) / scale, (y - oy) / scale]);
        let outer = self.transform.take();
        draw(self);
        self.transform = outer;
        self.pointer = pointer;
        let point = |[x, y]: [f32; 2]| [ox + x * scale, oy + y * scale];
        let transform = |rect: &mut Rect| {
            let [x, y] = point([rect.x, rect.y]);
            *rect = Rect::new(x, y, rect.width * scale, rect.height * scale);
        };
        let transform_sector = |sector: &mut Sector| {
            sector.scale(scale);
            sector.center[0] += ox;
            sector.center[1] += oy;
        };
        for paint in &mut self.paint[first_paint..] {
            match paint {
                Paint::Label { rect, size, .. } => {
                    transform(rect);
                    *size *= scale;
                }
                Paint::HudLabel {
                    rect,
                    size,
                    spacing,
                    effect,
                    ..
                } => {
                    transform(rect);
                    *size *= scale;
                    *spacing *= scale;
                    match effect {
                        TextEffect::None => {}
                        TextEffect::Shadow { offset, .. } => {
                            *offset = offset.map(|value| value * scale);
                        }
                        TextEffect::Outline { radius, .. } => *radius *= scale,
                        TextEffect::OutlineShadow {
                            outline_radius,
                            shadow_offset,
                            ..
                        } => {
                            *outline_radius *= scale;
                            *shadow_offset = shadow_offset.map(|value| value * scale);
                        }
                    }
                }
                Paint::Shadow {
                    rect, radius, blur, ..
                } => {
                    transform(rect);
                    *radius *= scale;
                    *blur *= scale;
                }
                Paint::Ring {
                    rect,
                    radius,
                    width,
                    ..
                } => {
                    transform(rect);
                    *radius *= scale;
                    *width *= scale;
                }
                Paint::Clip(clip) => clip.iter_mut().for_each(transform),
                Paint::Transform(transform) => {
                    if let Some(inner) = transform {
                        inner.rebase(origin, scale);
                        if let Some(outer) = outer {
                            *inner = outer.compose(*inner);
                        }
                    } else {
                        *transform = outer;
                    }
                }
                Paint::Material { rect, .. }
                | Paint::Surface { rect, .. }
                | Paint::Fill { rect, .. }
                | Paint::SkinFill { rect, .. }
                | Paint::Image { rect, .. }
                | Paint::ImageClipped { rect, .. }
                | Paint::Thumbnail { rect, .. } => transform(rect),
                Paint::Sector { sector, width, .. } => {
                    transform_sector(sector);
                    *width *= scale;
                }
                Paint::Line {
                    from, to, width, ..
                } => {
                    *from = point(*from);
                    *to = point(*to);
                    *width *= scale;
                }
            }
        }
        for hit in &mut self.hits[first_hit..] {
            transform(&mut hit.rect);
            if let Some(clip) = &mut hit.clip {
                transform(clip);
            }
            hit.scale *= scale;
            if let Some(sector) = &mut hit.sector {
                transform_sector(sector);
            }
        }
    }

    /// Animate already laid-out paint, with input expressed in the same local coordinates.
    pub fn motion_layer(
        &mut self,
        offset: [f32; 2],
        pivot: [f32; 2],
        scale: f32,
        opacity: f32,
        interactive: bool,
        draw: impl FnOnce(&mut Self),
    ) {
        let opacity = opacity.clamp(0., 1.);
        if opacity == 0. && !interactive {
            return;
        }
        let first_paint = self.paint.len();
        let first_hit = self.hits.len();
        let pointer = self.pointer;
        let outer = self.transform;
        let local = (offset != [0.; 2] || scale != 1.).then_some(LayerTransform {
            offset,
            pivot,
            scale,
        });
        if !interactive {
            self.pointer = None;
        }
        if let Some(local) = local {
            self.pointer = self.pointer.map(|point| local.inverse().point(point));
            self.transform = Some(outer.map_or(local, |outer| outer.compose(local)));
            self.emit(Paint::Transform(self.transform));
        }
        draw(self);
        if local.is_some() {
            self.transform = outer;
            self.emit(Paint::Transform(outer));
        }
        self.pointer = pointer;
        if opacity < 1. {
            self.fade_from(first_paint, opacity);
        }
        if !interactive {
            self.hits.truncate(first_hit);
        } else if let Some(local) = local {
            for hit in &mut self.hits[first_hit..] {
                hit.rect = local.rect(hit.rect);
                hit.clip = hit.clip.map(|clip| local.rect(clip));
                hit.scale *= scale;
                if let Some(sector) = &mut hit.sector {
                    let center = local.point(sector.center);
                    sector.scale(scale);
                    sector.center = center;
                }
            }
        }
    }

    /// Replay a standalone paint list under the current animation, including its nested motion.
    pub fn replay_paint(&mut self, paints: &[Paint]) {
        if !self.paints() {
            return;
        }
        let outer = self.transform;
        self.paint
            .extend(paints.iter().cloned().map(|paint| match paint {
                Paint::Transform(transform) => Paint::Transform(match (outer, transform) {
                    (Some(outer), Some(inner)) => Some(outer.compose(inner)),
                    (Some(outer), None) => Some(outer),
                    (None, transform) => transform,
                }),
                paint => paint,
            }));
    }

    pub fn ring(&mut self, rect: Rect, radius: f32, width: f32, color: Color) {
        self.emit(Paint::Ring {
            rect,
            radius,
            width,
            color,
        });
    }

    pub fn danger_button(&mut self, rect: Rect, action: Action, text: &str) {
        self.button(rect, action, text, super::tokens::FONT_BUTTON, true, false);
        self.emit(Paint::Ring {
            rect: self.pressed_rect(rect, action),
            radius: RADIUS_CONTROL,
            width: 1.5,
            color: self.colors.error,
        });
    }

    /// Finds the topmost region at a logical UI point, with later regions covering earlier ones.
    pub fn hit(&self, point: [f32; 2]) -> Option<Hit> {
        self.hits.iter().rev().copied().find(|hit| {
            if let Some(sector) = hit.sector {
                sector.contains(point) && hit.clip.is_none_or(|clip| clip.contains(point))
            } else {
                hit.rect.contains(point)
            }
        })
    }

    pub fn segment_origin(&self, action: Action) -> Option<usize> {
        self.control_hit(action).and_then(|hit| hit.segment_origin)
    }

    pub fn control_rect(&self, action: Action) -> Option<Rect> {
        self.control_hit(action).map(|hit| hit.rect)
    }

    fn control_hit(&self, action: Action) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .find(|hit| hit.action == Some(action))
            .copied()
    }

    /// Cycles through eligible controls in this frame whose centers are unobstructed.
    pub fn next_focus(&self, current: Option<Action>, backwards: bool) -> Option<Action> {
        let mut items = Vec::new();
        for hit in &self.hits {
            if let Some(action) = hit.action
                && action != Action::PlayInPlayer
                && !matches!(
                    action,
                    Action::DismissToast(_) | Action::DragProperties | Action::ResizeProperties
                )
                && self.hit(hit.rect.center()) == Some(*hit)
                && !items.contains(&action)
            {
                items.push(action);
            }
        }
        if backwards {
            items.reverse();
        }
        let index = items
            .iter()
            .position(|a| Some(*a) == current)
            .map_or(0, |i| i + 1);
        items.get(index).or(items.first()).copied()
    }

    pub fn focus_ring(&mut self, action: Action) {
        if !self.paints() {
            return;
        }
        if let Some(Hit { rect, scale, .. }) = self.control_hit(action)
            && self.hit(rect.center()).and_then(|hit| hit.action) == Some(action)
        {
            self.emit(Paint::Ring {
                rect: rect.outset((FOCUS_GAP + FOCUS_RING) * scale),
                radius: (RADIUS_CONTROL + FOCUS_GAP + FOCUS_RING) * scale,
                width: FOCUS_RING * scale,
                color: self.colors.accent,
            });
            self.emit(Paint::Ring {
                rect: rect.outset(FOCUS_GAP * scale),
                radius: (RADIUS_CONTROL + FOCUS_GAP) * scale,
                width: FOCUS_GAP * scale,
                color: self.colors.focus_inner,
            });
        }
    }

    /// Elevation shadow for a rounded surface. Draw it before the surface itself.
    pub fn shadow(&mut self, rect: Rect, elevation: Elevation) {
        self.shadow_with_corners(rect, elevation, Corners::All);
    }

    pub(super) fn shadow_with_corners(
        &mut self,
        rect: Rect,
        elevation: Elevation,
        corners: Corners,
    ) {
        if !self.paints() {
            return;
        }
        self.emit(Paint::Shadow {
            rect: Rect::new(rect.x, rect.y + elevation.offset(), rect.width, rect.height),
            corners,
            radius: RADIUS_CARD,
            blur: elevation.blur(),
            color: match elevation {
                Elevation::Card => self.colors.shadow_card,
                Elevation::Drawer | Elevation::Flyout => self.colors.shadow_flyout,
                Elevation::Dialog => self.colors.shadow_dialog,
            },
        });
    }

    /// Elevated surface for menus, dropdown lists and pop-up panels.
    pub fn flyout(&mut self, rect: Rect) {
        self.shadow(rect, Elevation::Flyout);
        self.acrylic(rect);
        self.block(rect);
    }

    pub(super) fn mark_segment(&mut self, from: Option<usize>) {
        if let Some(hit) = self.hits.last_mut() {
            hit.segment_origin = from;
        }
    }

    /// Sample the action's hover transition or the current pointer overlap.
    pub fn hover_amount(&self, rect: Rect, action: Action) -> f32 {
        self.hover.map_or_else(
            || {
                f32::from(u8::from(
                    self.pointer.is_some_and(|point| rect.contains(point)),
                ))
            },
            |samples| {
                samples
                    .into_iter()
                    .filter(|(id, _)| *id == Some(action))
                    .map(|(_, amount)| amount)
                    .fold(0., f32::max)
            },
        )
    }

    pub fn flyout_content(&mut self, above: bool, draw: impl FnOnce(&mut Self)) {
        if self.capture_flyout {
            self.flyout_above = Some(above);
            self.hits_only = false;
            if self.transform.is_some() {
                self.emit(Paint::Transform(self.transform));
            }
            draw(self);
            if self.transform.is_some() {
                self.emit(Paint::Transform(None));
            }
            self.hits_only = true;
        } else {
            draw(self);
        }
    }

    pub fn flyout_layer(&mut self, rect: Rect, anchor_y: f32, draw: impl FnOnce(&mut Self)) {
        self.flyout_content(rect.y < anchor_y, |frame| {
            frame.draw_flyout_layer(rect, anchor_y, draw);
        });
    }

    fn draw_flyout_layer(&mut self, rect: Rect, anchor_y: f32, draw: impl FnOnce(&mut Self)) {
        let left = self.dropdown_motion;
        if left <= 0. {
            self.flyout(rect);
            draw(self);
            return;
        }
        let above = rect.y < anchor_y;
        let height = (rect.height + 46.) * (1. - left);
        let y = if above {
            rect.bottom() + 22. - height
        } else {
            rect.y - 24.
        };
        let shift = if above { 6. } else { -6. };
        self.motion_layer([0., shift * left], [0.; 2], 1., 1. - left, true, |frame| {
            frame.clip_layer(
                Rect::new(rect.x - 30., y, rect.width + 60., height),
                |frame| {
                    frame.flyout(rect);
                    draw(frame);
                },
            );
        });
    }

    pub fn scroll_region(&mut self, rect: Rect, region: ScrollRegion) {
        self.block(rect);
        self.hits.last_mut().expect("scroll region hit").scroll = Some(region);
    }

    pub fn scroll_at(&self, point: [f32; 2]) -> Option<(ScrollRegion, f32)> {
        self.hits.iter().rev().find_map(|hit| {
            hit.scroll
                .filter(|_| hit.rect.contains(point))
                .map(|region| (region, hit.scale))
        })
    }

    pub fn scroll_limits(&self, kind: ScrollKind) -> Option<ScrollRegion> {
        self.hits
            .iter()
            .rev()
            .filter_map(|hit| hit.scroll)
            .find(|region| region.kind == kind)
    }

    pub fn block(&mut self, rect: Rect) {
        self.hits.push(Hit {
            rect,
            action: None,
            editor_chrome: false,
            segment_origin: None,
            sector: None,
            clip: None,
            scroll: None,
            scale: 1.,
        });
    }
    pub(super) fn block_editor_chrome(&mut self, rect: Rect) {
        self.hits.push(Hit {
            rect,
            action: None,
            editor_chrome: true,
            segment_origin: None,
            sector: None,
            clip: None,
            scroll: None,
            scale: 1.,
        });
    }
    pub fn region(&mut self, rect: Rect, action: Action) {
        self.hits.push(Hit {
            rect,
            action: Some(action),
            editor_chrome: false,
            segment_origin: None,
            sector: None,
            clip: None,
            scroll: None,
            scale: 1.,
        });
    }
    pub fn sector_region(&mut self, sector: Sector, anchor: Rect, action: Action) {
        self.hits.push(Hit {
            rect: anchor,
            action: Some(action),
            editor_chrome: false,
            segment_origin: None,
            sector: Some(sector),
            clip: None,
            scroll: None,
            scale: 1.,
        });
    }
    pub fn sector(&mut self, sector: Sector, width: f32, color: Color) {
        self.emit(Paint::Sector {
            sector,
            width,
            color,
            acrylic: false,
        });
    }

    pub fn acrylic_sector(&mut self, sector: Sector, color: Color) {
        self.emit(Paint::Sector {
            sector,
            width: 0.,
            color,
            acrylic: self.acrylic_enabled(),
        });
    }
    pub fn fill(&mut self, rect: Rect, color: Color) {
        if !self.paints() {
            return;
        }
        self.emit(Paint::Fill { rect, color });
    }
    pub fn image(&mut self, rect: Rect, sprite: Sprite) {
        self.tint(rect, sprite, [255; 4]);
    }
    pub fn tint(&mut self, rect: Rect, sprite: Sprite, color: Color) {
        if !self.paints() {
            return;
        }
        self.emit(Paint::Image {
            rect,
            sprite,
            color,
        });
    }
    pub fn image_clipped(&mut self, rect: Rect, sprite: Sprite, color: Color, uv: [f32; 4]) {
        if !self.paints() {
            return;
        }
        self.emit(Paint::ImageClipped {
            rect,
            sprite,
            color,
            uv,
        });
    }
    #[allow(clippy::too_many_arguments)]
    pub fn hud_label(
        &mut self,
        rect: Rect,
        value: impl Into<String>,
        size: f32,
        color: Color,
        effect: TextEffect,
        align: Align,
        font: Font,
        tabular: bool,
    ) {
        self.hud_label_spaced(rect, value, size, 0.0, color, effect, align, font, tabular);
    }

    /// `hud_label` with explicit letter spacing for labels such as the combo counter.
    #[allow(clippy::too_many_arguments)]
    pub fn hud_label_spaced(
        &mut self,
        rect: Rect,
        value: impl Into<String>,
        size: f32,
        spacing: f32,
        color: Color,
        effect: TextEffect,
        align: Align,
        font: Font,
        tabular: bool,
    ) {
        if !self.paints() {
            return;
        }
        self.emit(Paint::HudLabel {
            rect,
            value: value.into(),
            size,
            spacing,
            color,
            effect,
            align,
            font,
            tabular,
            compress: false,
        });
    }
    /// Draw a skin-font HUD label compressed horizontally if it exceeds `rect`.
    #[allow(clippy::too_many_arguments)]
    pub fn hud_label_fitted(
        &mut self,
        rect: Rect,
        value: impl Into<String>,
        size: f32,
        color: Color,
        effect: TextEffect,
        align: Align,
        font: Font,
    ) {
        if self.paints() {
            self.emit(Paint::HudLabel {
                rect,
                value: value.into(),
                size,
                spacing: 0.0,
                color,
                effect,
                align,
                font,
                tabular: false,
                compress: true,
            });
        }
    }
    pub fn text(
        &mut self,
        rect: Rect,
        value: impl Into<String>,
        size: f32,
        color: Color,
        align: Align,
    ) {
        if !self.paints() {
            return;
        }
        self.emit(Paint::Label {
            rect,
            value: value.into(),
            size,
            color,
            align,
            font: Font::Regular,
            edit: None,
            fit: false,
        });
    }
    pub fn tabular_text(
        &mut self,
        rect: Rect,
        value: impl Into<String>,
        size: f32,
        color: Color,
        align: Align,
    ) {
        if self.paints() {
            self.emit(Paint::Label {
                rect,
                value: value.into(),
                size,
                color,
                align,
                font: Font::Tabular,
                edit: None,
                fit: false,
            });
        }
    }

    /// Fluent 2 Semibold desktop text for titles, headings, card titles, and primary emphasis.
    pub fn strong_text(
        &mut self,
        rect: Rect,
        value: impl Into<String>,
        size: f32,
        color: Color,
        align: Align,
    ) {
        if !self.paints() {
            return;
        }
        self.emit(Paint::Label {
            rect,
            value: value.into(),
            size,
            color,
            align,
            font: Font::Semibold,
            edit: None,
            fit: false,
        });
    }
    /// Center a label, wrapping and scaling it to keep the complete text in its bounds.
    pub fn fitted_text(
        &mut self,
        rect: Rect,
        value: impl Into<String>,
        size: f32,
        color: Color,
        font: Font,
    ) {
        if !self.paints() {
            return;
        }
        self.emit(Paint::Label {
            rect,
            value: value.into(),
            size,
            color,
            align: Align::Center,
            font,
            edit: None,
            fit: true,
        });
    }
    pub fn line(&mut self, from: [f32; 2], to: [f32; 2], width: f32, color: Color) {
        if !self.paints() {
            return;
        }
        self.emit(Paint::Line {
            from,
            to,
            width,
            color,
        });
    }

    pub fn pressure(&self, action: Action) -> f32 {
        self.feedback
            .filter(|(id, _, _)| *id == action)
            .map_or(0., |(_, amount, _)| amount)
    }
    pub(super) fn pressed_rect(&self, rect: Rect, action: Action) -> Rect {
        rect.inset(self.pressure(action) * 2.5)
    }

    /// Translate and fade a UI chrome layer for mode-switch enter/exit transitions.
    /// When `interactive` is false, hit regions emitted inside `draw` are discarded
    /// so exiting chrome never intercepts pointer clicks or keyboard focus.
    pub fn slide_layer(
        &mut self,
        offset: [f32; 2],
        opacity: f32,
        interactive: bool,
        draw: impl FnOnce(&mut Self),
    ) {
        let opacity = opacity.clamp(0., 1.);
        if opacity <= 0. && !interactive {
            return;
        }
        let first = self.paint.len();
        let hit_start = self.hits.len();
        let pointer = self.pointer;
        self.pointer = if interactive {
            pointer.map(|[x, y]| [x - offset[0], y - offset[1]])
        } else {
            None
        };
        draw(self);
        self.pointer = pointer;
        if opacity < 1. {
            self.fade_from(first, opacity);
        }
        let [dx, dy] = offset;
        if dx != 0. || dy != 0. {
            for paint in &mut self.paint[first..] {
                match paint {
                    Paint::Clip(clip) => {
                        if let Some(rect) = clip {
                            rect.x += dx;
                            rect.y += dy;
                        }
                    }
                    Paint::Transform(transform) => {
                        if let Some(transform) = transform {
                            transform.rebase(offset, 1.);
                        }
                    }
                    Paint::Material { rect, .. }
                    | Paint::Surface { rect, .. }
                    | Paint::Fill { rect, .. }
                    | Paint::Image { rect, .. }
                    | Paint::ImageClipped { rect, .. }
                    | Paint::Label { rect, .. }
                    | Paint::HudLabel { rect, .. }
                    | Paint::Thumbnail { rect, .. }
                    | Paint::SkinFill { rect, .. }
                    | Paint::Shadow { rect, .. }
                    | Paint::Ring { rect, .. } => {
                        rect.x += dx;
                        rect.y += dy;
                    }
                    Paint::Sector { sector, .. } => {
                        sector.center[0] += dx;
                        sector.center[1] += dy;
                    }
                    Paint::Line { from, to, .. } => {
                        from[0] += dx;
                        from[1] += dy;
                        to[0] += dx;
                        to[1] += dy;
                    }
                }
            }
        }
        if !interactive {
            self.hits.truncate(hit_start);
        } else if dx != 0. || dy != 0. {
            for hit in &mut self.hits[hit_start..] {
                if let Some(clip) = &mut hit.clip {
                    clip.x += dx;
                    clip.y += dy;
                }
                hit.rect.x += dx;
                hit.rect.y += dy;
                if let Some(sector) = &mut hit.sector {
                    sector.center[0] += dx;
                    sector.center[1] += dy;
                }
            }
        }
    }

    pub fn tabular_button(
        &mut self,
        rect: Rect,
        action: Action,
        text: &str,
        size: f32,
        enabled: bool,
        active: bool,
    ) {
        self.button(rect, action, "", size, enabled, active);
        self.tabular_text(
            self.pressed_rect(rect, action).inset(5.),
            text,
            size,
            self.control_text(enabled, active),
            Align::Center,
        );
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
        if self.paints() {
            let rect = self.pressed_rect(rect, action);
            self.emit(Paint::Surface {
                rect,
                sprite: Sprite::Control,
                fill: self.control_tint(rect, action, enabled, active),
                stroke: if active && enabled {
                    self.colors.accent
                } else {
                    self.colors.stroke
                },
            });
            let color = self.control_text(enabled, active);
            if active {
                self.strong_text(rect.inset(5.), text, size, color, Align::Center);
            } else {
                self.text(rect.inset(5.), text, size, color, Align::Center);
            }
        }
        self.control(rect, action, enabled);
    }

    /// Standard Fluent 2 button whose label shrinks/wraps to fit completely without ellipsis.
    pub fn fitted_button(
        &mut self,
        rect: Rect,
        action: Action,
        text: &str,
        size: f32,
        enabled: bool,
        active: bool,
    ) {
        if self.paints() {
            self.emit(Paint::Surface {
                rect,
                sprite: Sprite::Control,
                fill: self.control_tint(rect, action, enabled, active),
                stroke: if active && enabled {
                    self.colors.accent
                } else {
                    self.colors.stroke
                },
            });
            self.fitted_text(
                rect.inset(5.),
                text,
                size,
                self.control_text(enabled, active),
                if active {
                    Font::Semibold
                } else {
                    Font::Regular
                },
            );
        }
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
        if self.paints() {
            self.emit(Paint::Surface {
                rect,
                sprite: Sprite::Control,
                fill: self.control_tint(rect, action, enabled, false),
                stroke: self.colors.stroke,
            });
            if edit.is_some() {
                self.fill(
                    Rect::new(rect.x + 3., rect.bottom() - 3., rect.width - 6., 3.),
                    self.colors.accent,
                );
            }
            self.emit(Paint::Label {
                rect: rect.inset(8.),
                value: text.into(),
                size: 24.,
                color: self.control_text(enabled, false),
                align: if left_aligned {
                    Align::Left
                } else {
                    Align::Center
                },
                font: if matches!(
                    field,
                    TextField::Velocity
                        | TextField::BaseBpm
                        | TextField::Offset
                        | TextField::Time
                        | TextField::Density
                        | TextField::Property(_)
                        | TextField::MusicVolume
                        | TextField::EffectVolume
                ) {
                    Font::Tabular
                } else {
                    Font::Regular
                },
                edit,
                fit: false,
            });
        }
        self.control(rect, action, enabled);
    }

    pub fn dropdown(&mut self, rect: Rect, action: Action, value: &str, enabled: bool) {
        if self.paints() {
            let rect = self.pressed_rect(rect, action);
            self.emit(Paint::Surface {
                rect,
                sprite: Sprite::Control,
                fill: self.control_tint(rect, action, enabled, false),
                stroke: self.colors.stroke,
            });
            let text = Rect::new(rect.x + 10., rect.y, rect.width - 36., rect.height);
            self.text(
                text,
                value,
                24.,
                self.control_text(enabled, false),
                Align::Left,
            );
            let x = rect.right() - 14.;
            let y = rect.center()[1];
            self.line([x - 4., y - 2.], [x, y + 2.], 1., self.colors.secondary);
            self.line([x, y + 2.], [x + 4., y - 2.], 1., self.colors.secondary);
        }
        self.control(rect, action, enabled);
    }

    pub fn checkbox(&mut self, rect: Rect, action: Action, checked: bool) {
        if self.paints() {
            let fill = if checked {
                self.colors.accent
            } else {
                self.control_tint(rect, action, true, false)
            };
            self.emit(Paint::Surface {
                rect,
                sprite: Sprite::Control,
                fill,
                stroke: if checked {
                    self.colors.accent
                } else {
                    self.colors.stroke
                },
            });
            if checked {
                let [x, y] = rect.center();
                let ink = self.colors.on_accent;
                self.line([x - 8., y], [x - 2., y + 6.], 2.5, ink);
                self.line([x - 2., y + 6.], [x + 9., y - 7.], 2.5, ink);
            }
        }
        self.region(rect, action);
    }

    /// Fluent 2 scrollbar: a thin thumb that widens with a track while the pointer is over it.
    pub fn scrollbar(&mut self, rect: Rect, action: Action, position: f32, visible: f32) {
        if self.paints() {
            let engagement = if self.down == Some(action) {
                1.
            } else {
                self.hover_amount(rect, action)
            };
            let center = rect.center()[0];
            if engagement > 0. {
                let mut track = self.colors.surface;
                track[3] = (f32::from(track[3]) * engagement).round() as u8;
                self.tint(
                    Rect::new(center - 4.5, rect.y, 9., rect.height),
                    Sprite::Control,
                    track,
                );
            }
            let width = 3. + 3. * engagement;
            let height = (rect.height * visible).clamp(24_f32.min(rect.height), rect.height);
            let handle = Rect::new(
                center - width * 0.5,
                rect.y + (rect.height - height) * position,
                width,
                height,
            );
            self.tint(handle, Sprite::Thumb, self.colors.strong);
        }
        self.region(rect, action);
    }

    /// A row inside a flyout: no border, a rounded highlight under the pointer and a check when selected.
    pub fn menu_item(&mut self, rect: Rect, action: Action, value: &str, selected: bool) {
        if self.paints() {
            let hovered = self.hover_amount(rect, action);
            let held = self.down == Some(action);
            if hovered > 0. || held || self.pressure(action) > 0. {
                let mut rest = self.colors.hover;
                rest[3] = 0;
                self.tint(
                    rect,
                    Sprite::Control,
                    self.state_tint(
                        rect,
                        action,
                        true,
                        rest,
                        self.colors.hover,
                        self.colors.pressed,
                    ),
                );
            }
            if selected {
                let [x, y] = [rect.x + 16., rect.center()[1]];
                self.line([x - 5., y], [x - 1.5, y + 3.5], 2., self.colors.text);
                self.line([x - 1.5, y + 3.5], [x + 5.5, y - 4.5], 2., self.colors.text);
            }
            self.text(
                Rect::new(rect.x + 32., rect.y, rect.width - 40., rect.height),
                value,
                24.,
                self.colors.text,
                Align::Left,
            );
        }
        self.region(rect, action);
    }

    /// Rest, hover and pressed fills for filled controls. An active control uses the accent ramp.
    pub(super) fn control_tint(
        &self,
        rect: Rect,
        action: Action,
        enabled: bool,
        active: bool,
    ) -> Color {
        let (rest, hover, pressed) = if active {
            (
                self.colors.accent,
                self.colors.accent_hover,
                self.colors.accent_pressed,
            )
        } else {
            (self.colors.control, self.colors.hover, self.colors.pressed)
        };
        self.state_tint(rect, action, enabled, rest, hover, pressed)
    }

    /// Subtle controls fill only for hover, press and selection; the caller skips disabled ones.
    pub fn subtle_tint(&self, rect: Rect, action: Action, enabled: bool, active: bool) -> Color {
        let (fill, pressed) = if active {
            // A selected row keeps its own tint while pressed instead of flashing the neutral grey.
            (
                self.colors.selected,
                mix(self.colors.selected, self.colors.pressed, 0.5),
            )
        } else {
            (self.colors.hover, self.colors.pressed)
        };
        let mut rest = fill;
        if !active {
            rest[3] = 0;
        }
        self.state_tint(rect, action, enabled, rest, fill, pressed)
    }

    fn state_tint(
        &self,
        rect: Rect,
        action: Action,
        enabled: bool,
        rest: Color,
        hover: Color,
        pressed: Color,
    ) -> Color {
        if !enabled {
            return self.colors.surface;
        }
        let base = if self.down == Some(action) && self.feedback.is_none() {
            pressed
        } else {
            mix(rest, hover, self.hover_amount(rect, action))
        };
        mix(base, pressed, self.pressure(action))
    }

    fn control_text(&self, enabled: bool, active: bool) -> Color {
        if !enabled {
            self.colors.disabled
        } else if active {
            self.colors.on_accent
        } else {
            self.colors.text
        }
    }

    pub fn surface(&mut self, rect: Rect) {
        self.surface_fill(rect, self.colors.layer);
    }
    pub fn surface_fill(&mut self, rect: Rect, fill: Color) {
        self.card(rect, fill, self.colors.stroke);
    }

    pub fn card(&mut self, rect: Rect, fill: Color, stroke: Color) {
        if !self.paints() {
            return;
        }
        self.emit(Paint::Surface {
            rect,
            sprite: Sprite::Card,
            fill,
            stroke,
        });
    }
    pub fn fade_from(&mut self, first: usize, opacity: f32) {
        let fade = |color: &mut Color| color[3] = (color[3] as f32 * opacity).round() as u8;
        for paint in &mut self.paint[first..] {
            match paint {
                Paint::Clip(_) | Paint::Transform(_) => {}
                Paint::Material { color, .. }
                | Paint::SkinFill { color, .. }
                | Paint::Fill { color, .. }
                | Paint::Line { color, .. }
                | Paint::Label { color, .. }
                | Paint::Image { color, .. }
                | Paint::ImageClipped { color, .. }
                | Paint::Shadow { color, .. }
                | Paint::Ring { color, .. }
                | Paint::Sector { color, .. } => fade(color),
                Paint::HudLabel { color, effect, .. } => {
                    fade(color);
                    match effect {
                        TextEffect::None => {}
                        TextEffect::Shadow { color, .. } | TextEffect::Outline { color, .. } => {
                            fade(color);
                        }
                        TextEffect::OutlineShadow {
                            outline, shadow, ..
                        } => {
                            fade(outline);
                            fade(shadow);
                        }
                    }
                }
                Paint::Surface { stroke, fill, .. } => {
                    fade(stroke);
                    fade(fill);
                }
                Paint::Thumbnail { opacity: alpha, .. } => {
                    *alpha = (*alpha as f32 * opacity).round() as u8
                }
            }
        }
    }

    /// Dialog footer button. The primary action uses the accent ramp, like a Fluent 2 accent button.
    pub fn dialog_button(
        &mut self,
        rect: Rect,
        action: Action,
        label: &str,
        primary: bool,
        enabled: bool,
    ) {
        if self.paints() {
            let rect = self.pressed_rect(rect, action);
            self.emit(Paint::Surface {
                rect,
                sprite: Sprite::Control,
                fill: self.control_tint(rect, action, enabled, primary),
                stroke: if primary && enabled {
                    self.colors.accent
                } else {
                    self.colors.stroke
                },
            });
            if primary {
                self.strong_text(
                    rect.inset(4.),
                    label,
                    24.,
                    self.control_text(enabled, primary),
                    Align::Center,
                );
            } else {
                self.text(
                    rect.inset(4.),
                    label,
                    24.,
                    self.control_text(enabled, primary),
                    Align::Center,
                );
            }
        }
        self.control(rect, action, enabled);
    }

    pub fn icon(&mut self, rect: Rect, action: Action, sprite: Sprite, active: bool) {
        self.icon_button(rect, action, sprite, active, true);
    }

    pub fn icon_button(
        &mut self,
        rect: Rect,
        action: Action,
        sprite: Sprite,
        active: bool,
        enabled: bool,
    ) {
        self.tool_button(rect, action, active, enabled);
        if self.paints() {
            let color = if !enabled {
                self.colors.disabled
            } else if active {
                self.colors.accent
            } else {
                self.colors.text
            };
            self.tint(
                self.pressed_rect(rect, action).inset(rect.width * 0.19),
                sprite,
                color,
            );
        }
    }

    pub fn tool_button(&mut self, rect: Rect, action: Action, active: bool, enabled: bool) {
        self.nav_item(rect, action, active, enabled);
        if self.paints() && active {
            self.tint(
                Rect::new(rect.x, rect.center()[1] - 12., 4.5, 24.),
                Sprite::Thumb,
                self.colors.accent,
            );
        }
    }

    pub fn nav_item(&mut self, rect: Rect, action: Action, active: bool, enabled: bool) {
        if self.paints() {
            let hovered = self.hover_amount(rect, action);
            if enabled
                && (active
                    || hovered > 0.
                    || self.pressure(action) > 0.
                    || self.down == Some(action))
            {
                self.tint(
                    self.pressed_rect(rect, action),
                    Sprite::Control,
                    self.subtle_tint(rect, action, enabled, active),
                );
            }
        }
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
        if action == Action::Seek {
            self.seek_slider(rect, position, enabled, glowing, 1.);
            return;
        }
        let y = rect.center()[1];
        let track = Rect::new(rect.x + 12., y - 3., rect.width - 24., 6.);
        if self.paints() {
            let x = track.x + track.width * position;
            self.tint(track, Sprite::Control, self.colors.strong);
            self.tint(
                Rect::new(track.x, track.y, x - track.x, track.height),
                Sprite::Control,
                if enabled {
                    self.colors.accent
                } else {
                    self.colors.strong
                },
            );
            let hovered = self.pointer.is_some_and(|point| rect.contains(point));
            let dot = 6. + if hovered { 1. } else { 0. } + self.pressure(action) * 2.;
            let knob = Rect::new(x - 12., y - 12., 24., 24.);
            self.tint(knob, Sprite::Thumb, self.colors.control);
            self.emit(Paint::Ring {
                rect: knob,
                radius: 12.,
                width: 1.5,
                color: self.colors.stroke,
            });
            self.tint(
                Rect::new(x - dot, y - dot, dot * 2., dot * 2.),
                Sprite::Thumb,
                if enabled {
                    self.colors.accent
                } else {
                    self.colors.disabled
                },
            );
        }
        self.control(
            Rect::new(track.x, rect.y, track.width, rect.height),
            action,
            enabled,
        );
    }

    pub(super) fn seek_slider(
        &mut self,
        rect: Rect,
        position: f32,
        enabled: bool,
        glowing: bool,
        scale: f32,
    ) {
        let y = rect.center()[1];
        if self.paints() {
            let x = rect.x + rect.width * position.clamp(0., 1.);
            let bar_h = if glowing { 5. } else { 4. } * scale;
            self.fill(
                Rect::new(rect.x, y - bar_h * 0.5, x - rect.x, bar_h),
                [255; 4],
            );
            let radius = if glowing { 17. } else { 9. } * scale;
            let knob = Rect::new(x - radius, y - radius, 2. * radius, 2. * radius);
            if glowing {
                self.image(knob, Sprite::ProgressGlow);
            } else {
                self.tint(
                    knob,
                    Sprite::Knob,
                    if enabled {
                        [255; 4]
                    } else {
                        [200, 200, 200, 128]
                    },
                );
            }
        }
        self.control(
            Rect::new(rect.x, y - 9. * scale, rect.width, 18. * scale),
            Action::Seek,
            enabled,
        );
    }

    /// Fluent 2 ToggleSwitch: a pill track whose knob stretches while pressed.
    pub fn toggle(&mut self, rect: Rect, action: Action, on: bool) {
        if self.paints() {
            let tail = self
                .toggle_motion
                .filter(|(id, _)| *id == action)
                .map_or(0., |(_, left)| left);
            let position = if on { 1. - tail } else { tail };
            self.emit(Paint::Surface {
                rect,
                sprite: Sprite::Thumb,
                fill: if on {
                    self.colors.accent
                } else {
                    self.colors.control
                },
                stroke: if on {
                    self.colors.accent
                } else {
                    self.colors.stroke
                },
            });
            let knob_height = 18.;
            let knob_width = knob_height + self.pressure(action) * 6.;
            let x = rect.x + 6. + position * (rect.width - 12. - knob_width);
            self.tint(
                Rect::new(
                    x,
                    rect.center()[1] - knob_height * 0.5,
                    knob_width,
                    knob_height,
                ),
                Sprite::Thumb,
                if on {
                    self.colors.on_accent
                } else {
                    self.colors.secondary
                },
            );
        }
        self.region(rect, action);
    }

    pub fn control(&mut self, rect: Rect, action: Action, enabled: bool) {
        if enabled {
            self.region(rect, action);
        } else {
            self.block(rect);
        }
    }
}

fn mix(from: Color, to: Color, amount: f32) -> Color {
    std::array::from_fn(|i| {
        (f32::from(from[i]) + (f32::from(to[i]) - f32::from(from[i])) * amount)
            .round()
            .clamp(0., 255.) as u8
    })
}
