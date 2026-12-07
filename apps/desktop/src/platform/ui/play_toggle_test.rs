use std::{
    fs,
    time::{Duration, Instant},
};

use arcade_chart::ChartTimeMs;
use arcade_editor::Tool;
use arcade_presentation::{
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
        app.preferences.auto = true;
        app.chart.configure(&app.preferences);
        app.show_ui_panel(Panel::Timing);
        press(&mut app, KeyCode::Backquote);
        press(&mut app, KeyCode::Digit3);
        press(&mut app, KeyCode::F6);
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

        click_play(&mut app);
        let player = app
            .ui_layout(Instant::now() + Duration::from_millis(350))
            .unwrap();
        assert!(app.chart.is_playing());
        assert_eq!(player.player, 1.);
        assert!(app.ui_frame(&player).control_rect(Action::Save).is_none());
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
        (Panel::Timing, Action::PinTiming),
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
    app.preferences.pin_properties = true;
    app.show_ui_panel(Panel::Properties);
    let layout = app.ui_layout(Instant::now()).unwrap();
    let frame = app.ui_hit_frame(&layout);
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
    app.preferences.pin_properties = false;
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
