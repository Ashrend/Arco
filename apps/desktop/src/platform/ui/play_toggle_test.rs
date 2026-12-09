use std::{
    fs,
    time::{Duration, Instant},
};

use arco_chart::{ChartTimeMs, EventKind, GroundLane};
use arco_editor::{DragMode, Tool};
use arco_presentation::{
    playfield::CameraMode,
    ui::{Action, Layout, Paint, Panel, Rect, Sprite},
};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    keyboard::{KeyCode, ModifiersState},
    platform::windows::EventLoopBuilderExtWindows,
    window::WindowId,
};

use super::ViewportWindow;

#[test]
#[ignore = "requires a Windows graphics session and Vulkan"]
fn toggles_editor_playback_from_keyboard_and_button() {
    EventLoop::builder()
        .with_any_thread(true)
        .build()
        .unwrap()
        .run_app(&mut PlaybackWindow)
        .unwrap();
}

struct PlaybackWindow;

impl ApplicationHandler for PlaybackWindow {
    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let directory =
            std::env::temp_dir().join(format!("arcade-play-toggle-{}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let chart = directory.join("toggle.aff");
        fs::write(
            &chart,
            b"AudioOffset:0\n-\ntiming(0,100.00,4.00);\n(1000,2);\n(4000,1);\n",
        )
        .unwrap();
        let mut app =
            ViewportWindow::open_in(event_loop, Some(chart), directory.join("prefs")).unwrap();
        while !app.messages.is_empty() {
            app.confirm_message().unwrap();
        }
        app.draw().unwrap();
        verify_blank_clicks(&mut app);
        verify_middle_drag(&mut app);
        app.preferences.auto = true;
        app.chart.configure(&app.preferences);
        app.show_ui_panel(Panel::Timing);
        press(&mut app, KeyCode::Backquote);
        press(&mut app, KeyCode::Digit3);
        app.modifiers = ModifiersState::SHIFT;
        press(&mut app, KeyCode::F6);
        app.modifiers = ModifiersState::empty();
        let initial_arc = app.chart.editor.creation_arc_options();
        app.chart.seek(750);

        app.preferences
            .hotkeys
            .insert("player-play".into(), "0:Enter".into());
        for key in [KeyCode::Enter, KeyCode::NumpadEnter] {
            press(&mut app, key);
            assert!(!app.chart.is_playing());
            assert!(!app.ui.playback.player);
        }
        press(&mut app, KeyCode::KeyQ);
        assert!(app.chart.is_playing());
        assert_eq!(app.chart.time(), ChartTimeMs(750));
        assert_eq!(app.ui.panel, Some(Panel::Timing));
        assert_eq!(app.chart.editor.active_tool(), Tool::Arc);
        assert_eq!(app.playfield.camera_mode, CameraMode::Overhead);
        assert_eq!(app.chart.editor.creation_arc_options(), initial_arc);
        app.key(KeyCode::KeyQ, true, None);
        assert!(app.chart.is_playing());
        let editor = app
            .ui_layout(Instant::now() + Duration::from_millis(350))
            .unwrap();
        assert_eq!(editor.player, 0.);
        assert!(!app.ui.playback.player);
        assert!(app.ui_frame(&editor).control_rect(Action::Save).is_some());
        check_sprite(&app, Sprite::Pause);
        app.chart
            .advance(Instant::now() + Duration::from_millis(100));
        let uninterrupted = app.chart.preview().play_start;
        assert_eq!(uninterrupted, Some(ChartTimeMs(750)));
        let playing_at = app.chart.time();
        click_play(&mut app);
        assert!(app.chart.is_playing());
        assert!(app.ui.playback.player);
        assert_eq!(app.chart.preview().play_start, uninterrupted);
        assert_eq!(app.chart.time(), playing_at);
        assert_eq!(app.ui.panel, None);
        app.ui.playback.started = Some(Instant::now() - Duration::from_millis(180));
        assert!((0.1..0.9).contains(&app.ui_layout(Instant::now()).unwrap().player));
        click_play(&mut app);
        assert!(!app.chart.is_playing());
        assert!(app.ui.playback.from > 0.1);
        assert_eq!(app.playfield.camera_mode, CameraMode::Overhead);
        check_sprite(&app, Sprite::Play);
        let stopped = app.chart.time();
        assert!(stopped >= ChartTimeMs(850));
        app.chart
            .advance(Instant::now() + Duration::from_millis(200));
        assert_eq!(app.chart.time(), stopped);

        click_play(&mut app);
        assert_eq!(app.chart.time(), stopped);
        assert!(app.chart.is_playing());
        assert!(app.ui.playback.player);
        press(&mut app, KeyCode::KeyQ);
        assert!(!app.chart.is_playing());
        assert!(!app.ui.playback.player);
        press(&mut app, KeyCode::KeyQ);
        assert!(app.chart.is_playing());
        press(&mut app, KeyCode::KeyQ);
        assert!(!app.chart.is_playing());
        click_play(&mut app);
        press(&mut app, KeyCode::Escape);
        assert!(!app.chart.is_playing());
        assert!(!app.ui.playback.player);

        press(&mut app, KeyCode::Digit3);
        app.modifiers = ModifiersState::SHIFT;
        press(&mut app, KeyCode::KeyQ);
        assert!(!app.chart.is_playing());
        assert_ne!(app.chart.editor.creation_arc_options(), initial_arc);
        let before_preview = app.chart.time();
        app.key_state(KeyCode::Space, true);
        let now = Instant::now();
        app.update_held_input(now);
        app.chart.advance(now + Duration::from_millis(100));
        assert!(app.chart.time() > before_preview);
        app.key_state(KeyCode::Space, false);
        app.update_held_input(Instant::now());
        assert_eq!(app.chart.time(), before_preview);

        app.modifiers = ModifiersState::empty();
        app.key_state(KeyCode::Space, true);
        app.update_held_input(Instant::now());
        assert!(app.chart.is_playing());
        press(&mut app, KeyCode::KeyQ);
        app.update_held_input(Instant::now());
        assert!(!app.chart.is_playing());
        app.key_state(KeyCode::Space, false);
        app.update_held_input(Instant::now());

        app.preferences
            .hotkeys
            .insert("play".into(), "0:F13".into());
        press(&mut app, KeyCode::KeyQ);
        assert!(!app.chart.is_playing());
        press(&mut app, KeyCode::F13);
        assert!(app.chart.is_playing());
        press(&mut app, KeyCode::F13);
        assert!(!app.chart.is_playing());

        app.preferences.pin_properties = true;
        click_play(&mut app);
        let player = app
            .ui_layout(Instant::now() + Duration::from_millis(350))
            .unwrap();
        assert!(app.chart.is_playing());
        assert_eq!(player.player, 1.);
        let frame = app.ui_frame(&player);
        assert!(frame.control_rect(Action::Save).is_none());
        assert!(frame.control_rect(Action::PinProperties).is_none());
        click_play(&mut app);
        assert!(!app.chart.is_playing());
        assert_eq!(
            app.ui_layout(Instant::now() + Duration::from_millis(350))
                .unwrap()
                .player,
            0.
        );
        drop(app);
        fs::remove_dir_all(directory).unwrap();
        event_loop.exit();
    }
}

fn verify_blank_clicks(app: &mut ViewportWindow) {
    app.preferences.ui_motion = false;
    let note = app.chart.editor.chart().events()[1].id;
    let revision = app.chart.editor.revision();
    app.chart.editor.activate(Tool::Tap);
    let layout = app.ui_layout(Instant::now()).unwrap();
    let [left, top] = layout.viewport().unwrap().origin();
    let [width, height] = layout.viewport().unwrap().size();
    for on_track in [true, false] {
        app.chart.editor.set_selection([note]);
        app.show_ui_panel(Panel::Properties);
        let point = (1..10)
            .flat_map(|y| (1..10).map(move |x| [left + width * x / 10, top + height * y / 10]))
            .map(|point| point.map(f64::from))
            .find(|point| {
                app.pointer = Some(*point);
                if app.ui_hit().is_some() {
                    return false;
                }
                let target = app.pointer_target();
                target.note.is_none() && target.ground.is_some() == on_track
            })
            .unwrap();
        app.pointer = Some(point);
        app.modifiers = ModifiersState::CONTROL;
        app.key_state(KeyCode::ControlLeft, true);
        click_pointer(app);
        assert_eq!(app.chart.editor.selection(), &[note]);
        app.clear_key_state();
        click_pointer(app);
        assert!(app.chart.editor.selection().is_empty());
        assert_eq!(app.ui.panel, None);
    }

    let width = layout.bounds.width;
    let height = layout.bounds.height;
    let bar = layout.bar_height;
    let rails = [
        Rect::new(0., 0., width, bar),
        Rect::new(0., height - bar, width, bar),
        Rect::new(0., bar, layout.left_rail, height - 2. * bar),
        Rect::new(
            width - layout.right_rail,
            bar,
            layout.right_rail,
            height - 2. * bar,
        ),
    ];
    for rail in rails {
        app.chart.editor.set_selection([note]);
        app.show_ui_panel(Panel::Properties);
        let frame = app.ui_hit_frame(&layout);
        let point = (1..20)
            .flat_map(|y| {
                (1..20).map(move |x| {
                    [
                        rail.x + rail.width * x as f32 / 20.,
                        rail.y + rail.height * y as f32 / 20.,
                    ]
                })
            })
            .find(|point| frame.hit(*point).is_some_and(|hit| hit.editor_chrome))
            .unwrap();
        set_pointer(app, &layout, point);
        click_pointer(app);
        assert!(app.chart.editor.selection().is_empty());
        assert_eq!(app.ui.panel, None);
    }

    for (panel, control) in [
        (Panel::Properties, Action::PinProperties),
        (Panel::Timing, Action::RefreshTiming),
        (Panel::Groups, Action::Close),
    ] {
        app.chart.editor.set_selection([note]);
        app.show_ui_panel(panel);
        let frame = app.ui_hit_frame(&layout);
        let control = frame.control_rect(control).unwrap();
        let point = [control.x - 4., control.center()[1]];
        set_pointer(app, &layout, point);
        let hit = app.ui_hit().unwrap();
        assert_eq!(hit.action, None);
        assert!(!hit.editor_chrome);
        click_pointer(app);
        assert_eq!(app.chart.editor.selection(), &[note]);
    }
    app.show_ui_panel(Panel::Properties);
    let before_pin = app
        .ui_hit_frame(&layout)
        .control_rect(Action::PinProperties)
        .unwrap();
    set_pointer(app, &layout, before_pin.center());
    click_pointer(app);
    assert!(app.preferences.pin_properties);
    let pinned = app.ui_layout(Instant::now()).unwrap();
    assert_eq!(layout.viewport(), pinned.viewport());
    let frame = app.ui_hit_frame(&pinned);
    assert_eq!(frame.control_rect(Action::PinProperties), Some(before_pin));
    let rail = rails[2];
    let point = (1..20)
        .map(|step| [rail.center()[0], rail.y + rail.height * step as f32 / 20.])
        .find(|point| frame.hit(*point).is_some_and(|hit| hit.editor_chrome))
        .unwrap();
    set_pointer(app, &layout, point);
    click_pointer(app);
    assert!(app.chart.editor.selection().is_empty());
    assert_eq!(app.ui.panel, Some(Panel::Properties));
    assert!(
        app.ui_hit_frame(&layout)
            .control_rect(Action::PinProperties)
            .is_some()
    );
    for action in [Action::DragProperties, Action::ResizeProperties] {
        let start = app
            .ui_hit_frame(&layout)
            .control_rect(action)
            .unwrap()
            .center();
        set_pointer(app, &layout, start);
        assert!(app.ui_left(true));
        set_pointer(app, &layout, [start[0] + 66., start[1] + 42.]);
        app.ui_motion();
        app.ui_pointer_released();
        app.ui_left(false);
        let stored = crate::project::Preferences::load(&app.preferences_path).unwrap();
        assert!(stored.pin_properties);
        assert_eq!(stored.properties_pos, app.preferences.properties_pos);
        assert_eq!(stored.properties_scale, app.preferences.properties_scale);
    }
    assert_ne!(
        app.ui_hit_frame(&layout)
            .control_rect(Action::PinProperties),
        Some(before_pin)
    );
    assert!(app.preferences.properties_scale > 1.);
    let pin = app
        .ui_hit_frame(&layout)
        .control_rect(Action::PinProperties)
        .unwrap();
    set_pointer(app, &layout, pin.center());
    click_pointer(app);
    assert!(!app.preferences.pin_properties);
    assert_eq!(app.ui.panel, None);
    app.chart.editor.set_selection([note]);
    app.show_ui_panel(Panel::Properties);
    press(app, KeyCode::Escape);
    assert!(app.chart.editor.selection().is_empty());
    assert_eq!(app.ui.panel, None);
    assert_eq!(app.chart.editor.revision(), revision);
    assert!(!app.chart.editor.has_operation());
    app.chart.editor.set_selection([]);
    app.chart.editor.activate(Tool::Select);
    app.close_ui_panel();
    app.preferences.ui_motion = true;
}

fn set_pointer(app: &mut ViewportWindow, layout: &Layout, point: [f32; 2]) {
    app.pointer = Some(point.map(|value| f64::from(value * layout.scale)));
}

fn click_pointer(app: &mut ViewportWindow) {
    if !app.ui_left(true) {
        app.click();
    }
    app.ui_pointer_released();
    app.ui_left(false);
}

fn verify_middle_drag(app: &mut ViewportWindow) {
    app.chart.seek(0);
    let grid = app.chart.show_grid;
    app.chart.show_grid = false;
    let tap = app
        .chart
        .editor
        .chart()
        .events()
        .iter()
        .find(|event| matches!(event.kind, EventKind::Tap(_)))
        .unwrap()
        .id;
    let point = |app: &mut ViewportWindow, time, lane, y_offset: f32, z_offset: f32| {
        let viewport = app.ui_layout(Instant::now()).unwrap().viewport().unwrap();
        let preview = app.chart.preview();
        let z = -preview
            .timeline
            .scroll(None)
            .distance(preview.time, ChartTimeMs(time)) as f32
            + z_offset;
        let [x, y, _] = arco_playback::ground_anchor(GroundLane::Number(lane));
        let y = y + y_offset;
        let frame = app.playfield.prepare_preview(viewport, None, preview);
        let [a, b, c, d] = frame.view_projection;
        let clip: [f32; 4] = std::array::from_fn(|i| a[i] * x + b[i] * y + c[i] * z + d[i]);
        let [ox, oy] = viewport.origin().map(f64::from);
        let [w, h] = viewport.size().map(f64::from);
        [
            ox + (1.0 + f64::from(clip[0] / clip[3])) * w * 0.5,
            oy + (1.0 - f64::from(clip[1] / clip[3])) * h * 0.5,
        ]
    };
    let grab = point(app, 1000, 2, 0.04, -1.0);
    app.pointer = Some(grab);
    assert_eq!(app.pointer_target().note, Some(tap));
    app.middle_button(true);
    assert!(app.chart.editor.is_dragging_note());
    assert!(app.chart.editor.preview().unwrap().hides(tap));
    app.chart.show_grid = true;
    app.pointer = Some(point(app, 1518, 2, 0.0, 0.0));
    app.update_pointer_draft();
    let EventKind::Tap(ghost) = &app.chart.editor.preview().unwrap().notes[0].event.kind else {
        panic!()
    };
    assert_eq!(ghost.timing, ChartTimeMs(1500));
    app.chart.show_grid = false;
    press(app, KeyCode::F6);
    assert_eq!(app.chart.editor.drag_mode(), DragMode::Position);
    app.pointer = Some(point(app, 1500, 4, 0.0, 0.0));
    app.update_pointer_draft();
    press(app, KeyCode::F5);
    assert_eq!(app.chart.editor.drag_mode(), DragMode::Time);
    app.pointer = Some(point(app, 2000, 4, 0.0, 0.0));
    app.update_pointer_draft();
    let target = app.pointer_target().ground.unwrap().time;
    app.middle_button(false);
    let EventKind::Tap(moved) = &app
        .chart
        .editor
        .chart()
        .locate_note(tap)
        .unwrap()
        .event
        .kind
    else {
        panic!()
    };
    assert_eq!(moved.timing, target);
    assert_eq!(moved.lane, GroundLane::Number(4));
    assert_eq!(app.chart.editor.engine().history_entries().len(), 1);
    app.chart.editor.undo();
    app.chart.refresh_timeline();
    app.pointer = Some(grab);
    app.middle_button(true);
    assert!(app.chart.editor.is_dragging_note());
    press(app, KeyCode::Escape);
    app.middle_button(false);
    assert!(!app.chart.editor.is_dragging_note());
    assert!(!app.chart.editor.can_undo());
    app.chart.show_grid = grid;
}

fn press(app: &mut ViewportWindow, key: KeyCode) {
    app.key_state(key, true);
    app.key(key, false, None);
    app.update_held_input(Instant::now());
    app.key_state(key, false);
    app.update_held_input(Instant::now());
}

fn check_sprite(app: &ViewportWindow, expected: Sprite) {
    let layout = app.ui_layout(Instant::now()).unwrap();
    assert!(
        app.ui_frame(&layout)
            .paint
            .iter()
            .any(|paint| { matches!(paint, Paint::Image { sprite, .. } if *sprite == expected) })
    );
}

fn click_play(app: &mut ViewportWindow) {
    let layout = app.ui_layout(Instant::now()).unwrap();
    let control = app
        .ui_hit_frame(&layout)
        .control_rect(Action::PlayInPlayer)
        .unwrap();
    app.pointer = Some(
        control
            .center()
            .map(|coordinate| f64::from(coordinate * layout.scale)),
    );
    assert_eq!(
        app.ui_hit().and_then(|hit| hit.action),
        Some(Action::PlayInPlayer)
    );
    assert!(app.ui_left(true));
    app.ui_pointer_released();
    assert!(app.ui_left(false));
    app.update_held_input(Instant::now());
}
