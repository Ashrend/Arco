use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use arco_chart::{ArcCurve, ChartTimeMs, EventKind, GroundLane};
use arco_editor::{GroundPoint, Pointer, SelectionModifiers};
use arco_presentation::ui::{Action, Frame, Layout, Paint, Panel, Rect, SettingsPage, TextField};
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{Touch, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::KeyCode,
    platform::windows::EventLoopBuilderExtWindows,
    window::WindowId,
};

use super::{RadialAction as R, RadialField as F, ViewportWindow};
use crate::platform::ui::panels::wheel::Wheel;

#[test]
#[ignore = "requires a Windows window with Vulkan"]
fn configures_and_runs_radial_menu_in_windows() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .join(format!("ui009-probe-{}", std::process::id()));
    fs::create_dir_all(root.join("ExternalTools")).unwrap();
    fs::write(
        root.join("chart.aff"),
        "AudioOffset:0\n-\ntiming(0,100.00,4.00);\n(1000,1);\n",
    )
    .unwrap();
    fs::write(
        root.join("ExternalTools/place.lua"),
        r#"
local edit = NoteEditor.CreateEditing(function(args)
    NoteEditor.AddSingleArcTapNote(args[1], args[2].X, args[2].Y)
end)
edit.AddSelectTimingCommand("时刻")
edit.AddSelectPositionCommand("坐标")
Tool.Register("自定义采点", edit)
"#,
    )
    .unwrap();
    let mut probe = Probe {
        root,
        finished: false,
    };
    EventLoop::builder()
        .with_any_thread(true)
        .build()
        .unwrap()
        .run_app(&mut probe)
        .unwrap();
    assert!(probe.finished);
}

struct Probe {
    root: PathBuf,
    finished: bool,
}

impl ApplicationHandler for Probe {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let mut app = ViewportWindow::open_in(
            event_loop,
            Some(self.root.join("chart.aff")),
            self.root.clone(),
        )
        .unwrap();
        app.messages.clear();
        app.preferences.ui_motion = false;
        app.preferences.save(&app.preferences_path).unwrap();
        capture_wheel_themes(&mut app, &self.root);
        check_default_menu(&mut app);
        check_edit_preview(&mut app, &self.root);
        check_fitted_wheel(&mut app, &self.root);
        let custom = configure_menu(&mut app, &self.root);
        run_custom_menu(&mut app);
        drop(app);

        let mut app = ViewportWindow::open_in(
            event_loop,
            Some(self.root.join("chart.aff")),
            self.root.clone(),
        )
        .unwrap();
        app.messages.clear();
        assert_eq!(*app.radial_menu.profile(), custom);
        show_settings(&mut app);
        press(&mut app, R::More);
        press(&mut app, R::Reset);
        press(&mut app, R::Apply);
        assert_eq!(
            *app.radial_menu.profile(),
            arco_editor::RadialMenuModel::arcade_plus_default()
                .profile()
                .clone()
        );
        self.finished = true;
        event_loop.exit();
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

fn check_default_menu(app: &mut ViewportWindow) {
    let tap = app
        .chart
        .editor
        .chart()
        .events()
        .iter()
        .find(|event| matches!(event.kind, EventKind::Tap(_)))
        .unwrap()
        .id;
    app.chart.editor.set_selection([tap]);
    app.chart.show_grid = true;
    open_menu(app);
    assert_eq!(
        &labels(app)[..7],
        [
            "复制",
            "剪切",
            "网格线",
            "删除",
            "时间对齐",
            "镜像",
            "点立得"
        ]
    );
    let copy = menu_action(app, "复制");
    app.chart.editor.set_selection([]);
    aim(app, copy);
    app.ui_right(false);
    assert!(!app.chart.editor.has_operation());

    app.chart.editor.toggle_creation();
    open_menu(app);
    dwell(app, "Arc ·");
    assert_eq!(app.chart.editor.active_tool(), arco_editor::Tool::Arc);
    dwell(app, "更多类型 ·");
    select_menu(app, "SiSo");
    assert_eq!(app.chart.editor.creation_arc_options().2, ArcCurve::SiSo);
    open_menu(app);
    select_menu(app, "单 ArcTap");
    assert!(app.chart.editor.arc_tap_standalone());
    app.chart.editor.toggle_creation();

    aim_point(app, [670., 385.]);
    let physical = app.pointer.unwrap();
    app.touch_input(Touch {
        device_id: winit::event::DeviceId::dummy(),
        phase: TouchPhase::Started,
        location: PhysicalPosition::new(physical[0], physical[1]),
        force: None,
        id: 1,
    });
    app.update_touch_hold(Instant::now() + Duration::from_millis(510));
    assert!(app.ui.menu.is_some());
    app.cancel_touch();
    assert!(app.ui.menu.is_none());
}

fn capture_wheel_themes(app: &mut ViewportWindow, root: &Path) {
    use crate::project::Appearance;
    let previous = app.preferences.appearance;
    let previous_grid = app.chart.show_grid;
    let previous_selection = app.chart.editor.selection().to_vec();
    let tap = app
        .chart
        .editor
        .chart()
        .events()
        .iter()
        .find(|event| matches!(event.kind, EventKind::Tap(_)))
        .unwrap()
        .id;
    app.chart.editor.set_selection([tap]);
    app.chart.show_grid = true;
    for (theme, name) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
        app.preferences.appearance = theme;
        open_menu(app);
        let grid = menu_action(app, "网格线");
        aim(app, grid);
        let menu = app.ui.menu.as_mut().unwrap();
        menu.entered = Instant::now() - Duration::from_secs(1);
        let origin = menu.origin;
        let layout = app.ui_layout(Instant::now()).unwrap();
        let wheel = Wheel::for_menu(&app.ui.menu_items, origin, layout.bounds);
        let Action::DynamicMenuItem(index) = grid else {
            unreachable!()
        };
        let sector = wheel
            .slices
            .iter()
            .find(|slice| slice.item == Some(usize::from(index)))
            .unwrap()
            .sector;
        let radius = sector.outer - 8.;
        let [x, y] = [
            sector.center[0] + sector.angle.cos() * radius,
            sector.center[1] + sector.angle.sin() * radius,
        ]
        .map(|value| (value * layout.scale) as u32);
        let frame = app.ui_frame(&layout);
        let scene =
            app.playfield
                .prepare_preview(layout.viewport().unwrap(), None, app.chart.preview());
        let capture = app.graphics.capture_chrome(&scene, &layout, &frame);
        assert_eq!(capture.get_pixel(x, y).0, frame.colors.selected);
        capture
            .save(root.join(format!("wheel-{name}.png")))
            .unwrap();
        app.close_marking_menu();
    }
    app.preferences.appearance = previous;
    app.chart.show_grid = previous_grid;
    app.chart.editor.set_selection(previous_selection);
}

fn check_edit_preview(app: &mut ViewportWindow, root: &Path) {
    let initial = app.radial_menu.profile().clone();
    show_settings(app);
    press(app, R::Entry(2));
    press(app, R::Item(2));
    press(app, R::Remove);
    add_command(app, "edit.mirror");
    app.draw().unwrap();
    press(app, R::RulesTab(true));
    press(app, R::ConditionOptions);
    press(app, R::Condition(2));
    assert!(matches!(
        app.ui
            .radial
            .as_ref()
            .unwrap()
            .item()
            .map(|item| &item.node),
        Some(arco_editor::MenuNode::Item {
            when: arco_editor::MenuCondition::HasSelection,
            ..
        })
    ));
    press(app, R::ConditionOptions);
    press(app, R::Condition(1));
    press(app, R::RulesTab(false));
    let draft = app.ui.radial.as_ref().unwrap();
    let preview = app.radial_preview(draft);
    assert_eq!(draft.preview_state, 2);
    assert_eq!(draft.page().layout, arco_editor::MenuLayout::Automatic);
    assert_eq!(draft.item().map(super::entry_label), Some("镜像"));
    assert_eq!(*app.radial_menu.profile(), initial);
    assert_eq!(preview[2].item.label, "镜像");
    assert_eq!(preview[2].availability, arco_editor::Availability::Enabled);
    let invocation = preview[2].item.command.as_ref().unwrap();
    let editor = &mut app.ui.radial.as_mut().unwrap().preview[2];
    app.commands
        .execute(
            invocation,
            &mut arco_editor::CommandExecContext {
                editor,
                timeline: None,
                grid_enabled: app.chart.show_grid,
                grid_density: app.chart.grid_density,
                current_time: ChartTimeMs(0),
            },
        )
        .unwrap();
    assert!(matches!(
        &editor.preview().unwrap().notes[0].event.kind,
        EventKind::Tap(tap) if tap.lane == GroundLane::Number(4)
    ));
    drag_sector(app, R::Item(2), R::Item(0));
    let draft = app.ui.radial.as_ref().unwrap();
    assert_eq!(draft.selected, 0);
    assert_eq!(draft.page().entries[0].id, preview[2].item.id);
    drag_sector(app, R::Item(0), R::Item(2));
    press(app, R::Layout(true));
    let before = aim(app, Action::Radial(R::Item(2))).center();
    drag_sector(app, R::Item(2), R::AddAtDirection(4));
    let draft = app.ui.radial.as_ref().unwrap();
    assert_eq!(draft.page().layout, arco_editor::MenuLayout::Fixed);
    assert_eq!(draft.item().and_then(|item| item.direction), Some(4));
    let after = aim(app, Action::Radial(R::Item(2))).center();
    assert_ne!(before, after);
    let layout = app.ui_layout(Instant::now()).unwrap();
    let frame = app.ui_frame(&layout);
    let scene =
        app.playfield
            .prepare_preview(layout.viewport().unwrap(), None, app.chart.preview());
    app.graphics
        .capture_chrome(&scene, &layout, &frame)
        .save(root.join("wheel-settings.png"))
        .unwrap();

    press(app, R::Item(0));
    assert_eq!(
        app.ui
            .radial
            .as_ref()
            .unwrap()
            .item()
            .map(super::entry_label),
        Some("取消")
    );
    drag_sector(app, R::Item(0), R::Item(2));
    let entries = &app.ui.radial.as_ref().unwrap().page().entries;
    assert_eq!(entries[0].direction, Some(4));
    assert_eq!(entries[2].direction, Some(0));
    field(app, F::Label, "取消操作");
    let draft = app.ui.radial.as_ref().unwrap();
    let preview = app.radial_preview(draft);
    assert_eq!(preview[0].item.label, "取消操作");
    assert_eq!(preview[0].item.direction, Some(4));

    press(app, R::PreviewActual(true));
    let draft = app.ui.radial.as_ref().unwrap();
    assert_eq!(
        app.radial_preview(draft)
            .iter()
            .map(|item| item.item.label.as_str())
            .collect::<Vec<_>>(),
        ["取消操作", "网格线", "镜像"]
    );
    press(app, R::PreviewActual(false));
    let draft = app.ui.radial.as_ref().unwrap();
    assert_eq!(app.radial_preview(draft).len(), 3);
    press(app, R::Apply);
    assert_eq!(
        app.radial_menu.profile().pages["operation"].entries[2].direction,
        Some(0)
    );
    let applied = app.radial_menu.profile().clone();
    field(app, F::Label, "待放弃的修改");
    press(app, R::Discard);
    assert_eq!(app.ui.radial.as_ref().unwrap().profile, applied);
    press(app, R::More);
    press(app, R::Reset);
    press(app, R::Apply);
    assert_eq!(*app.radial_menu.profile(), initial);
    click(app, Action::Close);
}

fn check_fitted_wheel(app: &mut ViewportWindow, root: &Path) {
    let initial = app.radial_menu.profile().clone();
    let original_size = app.window.inner_size();
    let chinese = "切换编辑网格线显示";
    let mixed = "ArcTap 镜像到对侧轨道";
    show_settings(app);
    press(app, R::Entry(0));
    press(app, R::Item(2));
    field(app, F::Label, chinese);
    press(app, R::Item(5));
    field(app, F::Label, mixed);
    let _ = app.window.request_inner_size(PhysicalSize::new(800, 450));
    app.draw().unwrap();
    let layout = app.ui_layout(Instant::now()).unwrap();
    let frame = app.ui_frame(&layout);
    assert_eq!(app.window.inner_size(), PhysicalSize::new(800, 450));
    assert_fitted_wheel(
        &frame,
        chinese,
        mixed,
        crate::platform::ui::panels::wheel::PREVIEW_RADIUS,
    );
    assert_eq!(fitted_label_copies(&frame, mixed), 1);
    let scene =
        app.playfield
            .prepare_preview(layout.viewport().unwrap(), None, app.chart.preview());
    app.graphics
        .capture_chrome(&scene, &layout, &frame)
        .save(root.join("compact-settings.png"))
        .unwrap();

    press(app, R::Apply);
    click(app, Action::Close);
    let tap = app.chart.editor.chart().events()[0].id;
    let previous_grid = app.chart.show_grid;
    let previous_selection = app.chart.editor.selection().to_vec();
    app.chart.editor.set_selection([tap]);
    let viewport = layout.viewport().unwrap();
    let [vx, vy] = viewport.origin();
    let [vw, vh] = viewport.size();
    let origin = layout.logical_point([f64::from(vx + vw - 3), f64::from(vy + vh - 3)]);
    aim_point(app, origin);
    app.ui_right(true);
    let command = menu_action(app, chinese);
    aim(app, command);
    app.ui.menu.as_mut().unwrap().entered = Instant::now() - Duration::from_secs(1);
    let frame = app.ui_frame(&layout);
    assert_fitted_wheel(&frame, chinese, mixed, 182.);
    assert_eq!(fitted_label_copies(&frame, chinese), 2);
    let scene = app
        .playfield
        .prepare_preview(viewport, None, app.chart.preview());
    app.graphics
        .capture_chrome(&scene, &layout, &frame)
        .save(root.join("compact-runtime.png"))
        .unwrap();
    app.ui_right(false);
    assert!(app.ui.menu.is_none());
    assert_ne!(app.chart.show_grid, previous_grid);
    app.chart.show_grid = previous_grid;
    app.chart.editor.set_selection(previous_selection);

    let _ = app.window.request_inner_size(original_size);
    app.draw().unwrap();
    show_settings(app);
    press(app, R::More);
    press(app, R::Reset);
    press(app, R::Apply);
    assert_eq!(*app.radial_menu.profile(), initial);
    click(app, Action::Close);
}

fn assert_fitted_wheel(frame: &Frame, chinese: &str, mixed: &str, radius: f32) {
    use std::f32::consts::PI;
    assert!(fitted_label_copies(frame, chinese) > 0 && fitted_label_copies(frame, mixed) > 0);
    assert!(frame.paint.iter().any(|paint| {
        matches!(paint, Paint::Sector { sector, width, .. }
            if sector.half_angle == PI && sector.inner > 0. && sector.outer == radius && *width == 0.)
    }));
}

fn fitted_label_copies(frame: &Frame, label: &str) -> usize {
    frame
        .paint
        .iter()
        .filter(|paint| matches!(paint, Paint::Label {value, fit: true, ..} if value == label))
        .count()
}

fn configure_menu(app: &mut ViewportWindow, root: &Path) -> arco_editor::RadialMenuProfile {
    show_settings(app);
    press(app, R::OpenPages);
    press(app, R::NewPage);
    press(app, R::OpenPages);
    field(app, F::Title, "常用工具");
    press(app, R::NewPage);
    press(app, R::OpenPages);
    field(app, F::Title, "工具动作");
    press(app, R::ClosePicker);
    press(app, R::Breadcrumb(1));
    press(app, R::Item(0));
    assert_eq!(app.ui.radial.as_ref().unwrap().page().title, "常用工具");
    press(app, R::Item(0));
    assert_eq!(app.ui.radial.as_ref().unwrap().page().title, "工具动作");
    press(app, R::Layout(true));
    add_command(app, "tool.arc.set_curve");
    press(app, R::ParamOptions(0));
    press(app, R::ParamChoice(0, 2));
    field(app, F::Label, "曲线 Si");
    add_command(app, "tool.arc.set_curve");
    press(app, R::ParamOptions(0));
    press(app, R::ParamChoice(0, 3));
    field(app, F::Label, "曲线 So");
    drag_sector(app, R::Item(1), R::AddAtDirection(3));
    add_command(app, "edit.mirror");
    add_command(app, "place.lua");
    let initial = app.chart.editor.chart().events().len();
    press(app, R::Item(3));
    assert_eq!(app.chart.editor.chart().events().len(), initial);
    assert!(app.chart.editor.active_prompt().is_none());
    press(app, R::Entry(1));
    press(app, R::AddCommand);
    press(app, R::PickerCategory(4));
    press(app, R::Pick(1));
    field(app, F::Search, "常用工具");
    press(app, R::Pick(0));
    let exported = root.join("exported.json");
    app.export_radial_to(&exported).unwrap();
    let bytes = fs::read(exported).unwrap();
    let active = app.radial_menu.profile().clone();
    assert!(app.import_radial_bytes(br#"{"version":99}"#).is_err());
    assert_eq!(*app.radial_menu.profile(), active);
    app.import_radial_bytes(&bytes).unwrap();
    press(app, R::Apply);
    let custom = app.radial_menu.profile().clone();
    assert_ne!(custom, active);
    assert_eq!(app.decode_radial_menu(&bytes).unwrap(), custom);
    click(app, Action::Close);
    custom
}

fn run_custom_menu(app: &mut ViewportWindow) {
    open_custom(app);
    assert!(
        app.ui
            .menu_items
            .iter()
            .any(|item| item.item.label == "曲线 Si" && item.availability.is_enabled())
    );
    app.close_marking_menu();
    app.chart.editor.activate(arco_editor::Tool::Arc);
    open_custom(app);
    select_menu(app, "曲线 Si");
    assert_eq!(app.chart.editor.creation_arc_options().2, ArcCurve::Si);
    open_custom(app);
    select_menu(app, "曲线 So");
    assert_eq!(app.chart.editor.creation_arc_options().2, ArcCurve::So);
    app.chart.editor.toggle_creation();

    let tap = app
        .chart
        .editor
        .chart()
        .events()
        .iter()
        .find(|event| matches!(event.kind, EventKind::Tap(_)))
        .unwrap()
        .id;
    app.chart.editor.set_selection([tap]);
    open_custom(app);
    select_menu(app, "镜像");
    assert_eq!(tap_lane(app), 4);
    app.chart.editor.undo();
    assert_eq!(tap_lane(app), 1);
    app.chart.editor.redo();
    assert_eq!(tap_lane(app), 4);

    open_custom(app);
    select_menu(app, "自定义采点");
    assert!(app.chart.editor.active_prompt().is_some());
    open_menu(app);
    assert_eq!(labels(app), ["取消", "网格线"]);
    select_menu(app, "取消");
    assert!(app.chart.editor.active_prompt().is_none());

    open_custom(app);
    select_menu(app, "自定义采点");
    app.chart.editor.click(
        Pointer {
            ground: Some(GroundPoint {
                time: ChartTimeMs(500),
                lane: 2,
            }),
            ..Pointer::default()
        },
        SelectionModifiers::default(),
    );
    app.chart.editor.click(
        Pointer {
            coordinates: Some([0.5, 0.5]),
            ..Pointer::default()
        },
        SelectionModifiers::default(),
    );
    let completed = app.chart.editor.take_completed_prompt().unwrap();
    app.finish_script_prompt(completed);
    assert_eq!(app.chart.editor.query().summary().arctap_count, 1);

    open_custom(app);
    app.reload_scripts().unwrap();
    assert!(app.ui.menu.is_none());
    let bound = app.global_menu_tools[0].clone();
    app.global_menu_tools.push(bound);
    open_custom(app);
    assert!(
        app.ui
            .menu_items
            .iter()
            .any(|item| item.item.label == "自定义采点"
                && matches!(item.availability, arco_editor::Availability::Disabled(_)))
    );
    app.close_marking_menu();
    app.global_menu_tools.pop();
    let script = app
        .preferences_path
        .with_file_name("ExternalTools")
        .join("place.lua");
    let relocated = script.with_extension("saved");
    fs::rename(&script, &relocated).unwrap();
    app.reload_scripts().unwrap();
    open_custom(app);
    assert!(
        app.ui
            .menu_items
            .iter()
            .any(|item| item.item.label == "自定义采点"
                && matches!(item.availability, arco_editor::Availability::Disabled(_)))
    );
    fs::rename(relocated, script).unwrap();
    app.reload_scripts().unwrap();

    let _ = app.window.request_inner_size(PhysicalSize::new(800, 450));
    app.draw().unwrap();
    open_custom(app);
    let curve = menu_action(app, "曲线 Si");
    aim(app, curve);
    for (size, dpi) in [([800, 450], 1.), ([1200, 675], 1.5), ([1600, 900], 2.)] {
        let layout = Layout::desktop(size, 0., dpi).unwrap();
        let origin = [layout.bounds.right() - 2., layout.bounds.bottom() - 2.];
        let wheel = Wheel::for_menu(&app.ui.menu_items, origin, layout.bounds);
        assert_eq!(wheel.item_at(wheel.hub.center), None);
        for slice in &wheel.slices {
            let point = layout.logical_point(
                slice
                    .sector
                    .midpoint()
                    .map(|value| f64::from(value * layout.scale)),
            );
            assert!(slice.sector.contains(point));
            assert!(
                layout.bounds.contains(point)
                    && slice.sector.center[0] + slice.sector.outer <= layout.bounds.right()
                    && slice.sector.center[1] + slice.sector.outer <= layout.bounds.bottom()
            );
            assert_eq!(wheel.item_at(point), slice.item);
            let angle = slice.sector.angle + std::f32::consts::PI / 8.;
            let radius = (slice.sector.inner + slice.sector.outer) / 2.;
            let seam = [
                wheel.hub.center[0] + angle.cos() * radius,
                wheel.hub.center[1] + angle.sin() * radius,
            ];
            assert_eq!(wheel.item_at(seam), None);
        }
    }
}

fn show_settings(app: &mut ViewportWindow) {
    app.show_ui_panel(Panel::Settings);
    click(app, Action::SettingsPage(SettingsPage::RadialMenu));
    app.draw().unwrap();
}

fn add_command(app: &mut ViewportWindow, search: &str) {
    let draft = app.ui.radial.as_ref().unwrap();
    let add = if draft.page().layout == arco_editor::MenuLayout::Fixed {
        R::AddAtDirection(draft.free_direction().unwrap())
    } else {
        R::AddCommand
    };
    press(app, add);
    field(app, F::Search, search);
    press(app, R::Pick(0));
}

fn field(app: &mut ViewportWindow, field: F, value: &str) {
    click(app, Action::Edit(TextField::Radial(field)));
    app.ui_ime(value);
    assert!(app.ui_focused_key(KeyCode::Enter, None));
}

fn press(app: &mut ViewportWindow, action: R) {
    click(app, Action::Radial(action));
}

fn drag_sector(app: &mut ViewportWindow, source: R, target: R) {
    aim(app, Action::Radial(source));
    assert!(app.ui_left(true));
    aim(app, Action::Radial(target));
    app.ui_motion();
    app.ui_pointer_released();
    assert!(app.ui_left(false));
}

fn click(app: &mut ViewportWindow, action: Action) {
    aim(app, action);
    assert!(app.ui_left(true));
    assert!(app.ui_left(false));
}

fn aim(app: &mut ViewportWindow, action: Action) -> Rect {
    let layout = app.ui_layout(Instant::now()).unwrap();
    let rect = app
        .ui_frame(&layout)
        .control_rect(action)
        .unwrap_or_else(|| panic!("missing UI control {action:?}"));
    aim_point(app, rect.center());
    assert_eq!(app.ui_hit().and_then(|hit| hit.action), Some(action));
    rect
}

fn aim_point(app: &mut ViewportWindow, point: [f32; 2]) {
    let scale = app.ui_layout(Instant::now()).unwrap().scale;
    app.pointer = Some(point.map(|value| f64::from(value * scale)));
}

fn open_menu(app: &mut ViewportWindow) {
    aim_point(app, [670., 385.]);
    app.ui_right(true);
    assert!(app.ui.menu.is_some());
}

fn open_custom(app: &mut ViewportWindow) {
    open_menu(app);
    dwell(app, "常用工具");
    dwell(app, "工具动作");
}

fn labels(app: &ViewportWindow) -> Vec<&str> {
    app.ui
        .menu_items
        .iter()
        .map(|item| item.item.label.as_str())
        .collect()
}

fn menu_action(app: &ViewportWindow, label: &str) -> Action {
    let index = labels(app)
        .iter()
        .position(|item| *item == label)
        .unwrap_or_else(|| panic!("missing menu item {label:?} in {:?}", labels(app)));
    Action::DynamicMenuItem(index as u16)
}

fn dwell(app: &mut ViewportWindow, label: &str) {
    let action = menu_action(app, label);
    aim(app, action);
    app.ui_motion();
    let deadline = app.menu_deadline().unwrap();
    app.update_menu_hover(deadline - Duration::from_millis(1));
    assert!(app.menu_deadline().is_some());
    app.update_menu_hover(deadline);
    assert!(app.menu_deadline().is_none());
}

fn select_menu(app: &mut ViewportWindow, label: &str) {
    let action = menu_action(app, label);
    aim(app, action);
    app.ui_right(false);
    assert!(app.ui.menu.is_none());
}

fn tap_lane(app: &ViewportWindow) -> u8 {
    app.chart
        .editor
        .chart()
        .events()
        .iter()
        .find_map(|event| match &event.kind {
            EventKind::Tap(tap) => match tap.lane {
                GroundLane::Number(lane) => Some(lane),
                _ => None,
            },
            _ => None,
        })
        .unwrap()
}
