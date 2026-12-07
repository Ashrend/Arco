use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use arcade_presentation::ui::{Action, Frame, Layout, Paint, SettingsPage};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    platform::windows::EventLoopBuilderExtWindows,
    window::WindowId,
};

use super::ViewportWindow;
use crate::{graphics::DrawStatus, project::Preferences};

#[test]
#[ignore = "requires a Windows window with Vulkan"]
fn checks_performance_monitor_on_vulkan() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/performance-monitor")
        .join(std::process::id().to_string());
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("Preferences.json"), r#"{"UiMotion":false}"#).unwrap();
    let mut probe = Probe {
        root,
        completed: false,
    };
    EventLoop::builder()
        .with_any_thread(true)
        .build()
        .unwrap()
        .run_app(&mut probe)
        .unwrap();
    assert!(probe.completed);
}

struct Probe {
    root: PathBuf,
    completed: bool,
}

impl ApplicationHandler for Probe {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let mut app = ViewportWindow::open_in(event_loop, None, self.root.clone()).unwrap();
        app.messages.clear();
        assert!(app.performance.is_none());
        app.execute_ui_action(Action::SettingsPage(SettingsPage::About))
            .unwrap();
        let layout = app.ui_layout(Instant::now()).unwrap();
        let hit = app.ui_hit_frame(&layout);
        let toggle = Action::TogglePerformanceMonitor;
        let point = hit.control_rect(toggle).unwrap().center();
        assert_eq!(hit.hit(point).unwrap().action, Some(toggle));
        app.pointer = Some(point.map(|value| f64::from(value * layout.scale)));
        assert!(app.ui_left(true));
        assert!(app.ui_left(false));
        assert!(
            Preferences::load(&app.preferences_path)
                .unwrap()
                .performance_monitor
        );
        app.draw().unwrap();

        let scene = app
            .playfield
            .prepare_frame(layout.viewport().unwrap(), None);
        let mut ui = Frame::default();
        assert!(matches!(
            app.graphics
                .draw(&app.window, &scene, &layout, &ui, None)
                .unwrap(),
            DrawStatus::Presented
        ));
        assert!(matches!(
            app.graphics
                .draw(&app.window, &scene, &layout, &ui, None)
                .unwrap(),
            DrawStatus::Unchanged
        ));

        let monitor = app.performance.as_mut().unwrap();
        monitor.clear_frames();
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            ui.paint.clear();
            monitor.paint(
                &mut ui,
                &layout,
                app.graphics.rendering_api(),
                Instant::now(),
            );
            if labels(&ui).nth(1).is_some_and(|label| label.ends_with('%')) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "CPU usage unavailable: {:?}",
                labels(&ui).collect::<Vec<_>>()
            );
            std::thread::sleep(Duration::from_millis(100));
        }
        let snapshot_at = monitor.deadline();
        let mut at = snapshot_at - Duration::from_millis(8250);
        for index in 0..=1024 {
            at += Duration::from_millis(if index == 990 { 58 } else { 8 });
            monitor.record_present(at, true);
        }
        ui.paint.clear();
        let start = monitor.paint(&mut ui, &layout, app.graphics.rendering_api(), snapshot_at);
        let labels = labels(&ui).collect::<Vec<_>>();
        eprintln!("性能浮窗读数 {labels:?}");
        assert!(labels.contains(&"Vulkan"));
        assert!(labels.contains(&"0.1% Low"));
        assert!(labels.contains(&"30.3 FPS"));
        assert!(labels.iter().any(|label| label.ends_with("MiB")));
        assert_eq!(
            ui.hit([layout.bounds.right() - 25., layout.bounds.bottom() - 25.]),
            None
        );
        assert!(matches!(
            app.graphics
                .draw(&app.window, &scene, &layout, &ui, Some(start))
                .unwrap(),
            DrawStatus::OverlayPresented
        ));
        assert!(matches!(
            app.graphics
                .draw(&app.window, &scene, &layout, &ui, Some(start))
                .unwrap(),
            DrawStatus::Unchanged
        ));
        app.graphics
            .capture_chrome(&scene, &layout, &ui)
            .save(self.root.join("overlay.png"))
            .unwrap();

        for size in [[800, 450], [450, 800]] {
            let compact = Layout::desktop(size, 0., 1., false, false).unwrap();
            let mut ui = Frame::default();
            monitor.paint(&mut ui, &compact, app.graphics.rendering_api(), snapshot_at);
            let rect = ui
                .paint
                .iter()
                .find_map(|paint| match paint {
                    Paint::Surface { rect, .. } => Some(*rect),
                    _ => None,
                })
                .unwrap();
            assert!(compact.bounds.contains([rect.x, rect.y]));
            assert!(compact.bounds.contains([rect.right(), rect.bottom()]));
            let right = compact.bounds.right() - rect.right();
            let bottom = compact.bounds.bottom() - rect.bottom();
            assert!(right > 0. && (right - bottom).abs() < 0.01);
        }

        assert!(app.ui_left(true));
        assert!(app.ui_left(false));
        assert!(app.performance.is_none());
        assert!(
            !Preferences::load(&app.preferences_path)
                .unwrap()
                .performance_monitor
        );
        app.draw().unwrap();
        self.completed = true;
        event_loop.exit();
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

fn labels(frame: &Frame) -> impl Iterator<Item = &str> {
    frame.paint.iter().filter_map(|paint| match paint {
        Paint::Label { value, .. } => Some(value.as_str()),
        _ => None,
    })
}
