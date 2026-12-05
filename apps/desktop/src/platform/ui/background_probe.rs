use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use arcade_presentation::{
    playfield::{PlayfieldFrame, Texture, Viewport},
    ui::{Action, Panel, Thumbnail},
};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    platform::windows::EventLoopBuilderExtWindows,
    window::WindowId,
};

use super::ViewportWindow;
use crate::project::{BackgroundChoice, Preferences};

#[test]
#[ignore = "requires a Windows window with Vulkan"]
fn switches_backgrounds_and_refreshes_thumbnails_while_idle() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .join(format!("background-probe-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    write_image(&root.join("wide.png"), 3840, 2160);
    write_image(&root.join("tall.png"), 96, 160);
    Preferences {
        ui_motion: false,
        ..Preferences::default()
    }
    .save(&root.join("Preferences.json"))
    .unwrap();
    let mut probe = Probe {
        root,
        window: None,
        deadline: Instant::now() + Duration::from_secs(20),
        reloaded: false,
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
    window: Option<ViewportWindow>,
    deadline: Instant,
    reloaded: bool,
    finished: bool,
}

impl ApplicationHandler for Probe {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.deadline));
        let mut app = ViewportWindow::open_in(event_loop, None, self.root.clone()).unwrap();
        app.messages.clear();
        app.show_ui_panel(Panel::Skin);
        app.ui
            .skin_backgrounds
            .extend(["wide", "tall"].map(|name| BackgroundChoice {
                name: name.into(),
                image: Some(self.root.join(format!("{name}.png"))),
                side: None,
                theme: None,
                external: true,
            }));
        let wide = app.ui.skin_backgrounds.len() - 2;
        app.ui.skin_page = app.last_background_page();
        app.ui.skin_search = "wide".into();
        let started = Instant::now();
        app.draw().unwrap();
        let thumbnail_frame = started.elapsed();

        let started = Instant::now();
        app.choose_background(wide).unwrap();
        let selection = started.elapsed();
        assert_eq!(app.playfield.track.background_aspect, None);
        app.ui.skin_search = "tall".into();
        app.choose_background(wide + 1).unwrap();
        app.draw().unwrap();
        let wall_time = started.elapsed();
        eprintln!(
            "4K thumbnail frame {thumbnail_frame:?}, selection {selection:?}, input sequence and redraw {wall_time:?}"
        );
        self.window = Some(app);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(app) = self.window.as_mut().filter(|app| app.window.id() == id) else {
            return;
        };
        if !matches!(event, WindowEvent::RedrawRequested) {
            return;
        }
        app.draw().unwrap();
        let tall = self.root.join("tall.png");
        if self.reloaded {
            if app.skin_load.is_none() {
                assert_eq!(app.playfield.track.background_aspect, Some(0.5));
                app.preferences.external_background = Some(self.root.join("wide.png"));
                let started = Instant::now();
                app.reload_skin().unwrap();
                eprintln!("4K synchronous skin reload {:?}", started.elapsed());
                assert_eq!(app.playfield.track.background_aspect, Some(3840. / 2160.));
                self.finished = true;
                event_loop.exit();
            }
        } else if app.skin_load.is_none()
            && app
                .graphics
                .thumbnail_ready(0, &Thumbnail::File(tall.clone()))
        {
            assert_eq!(app.playfield.track.background_aspect, Some(96. / 160.));
            verify_crop(app);
            assert_eq!(
                Preferences::load(&app.preferences_path)
                    .unwrap()
                    .external_background,
                Some(tall.clone())
            );
            write_image(&tall, 80, 160);
            let layout = app.ui_layout(Instant::now()).unwrap();
            let control = app
                .ui_frame(&layout)
                .control_rect(Action::BackgroundReload)
                .unwrap();
            app.pointer = Some(
                control
                    .center()
                    .map(|value| f64::from(value * layout.scale)),
            );
            assert!(app.ui_left(true));
            app.ui_pointer_released();
            assert!(app.ui_left(false));
            assert_eq!(app.playfield.track.background_aspect, Some(96. / 160.));
            self.reloaded = true;
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if Instant::now() >= self.deadline {
            event_loop.exit();
        }
    }
}

fn write_image(path: &Path, width: u32, height: u32) {
    image::RgbaImage::from_fn(width, height, |_, y| {
        image::Rgba([32, (220 * y / (height - 1)) as u8, 89, 255])
    })
    .save(path)
    .unwrap();
}

fn verify_crop(app: &mut ViewportWindow) {
    let viewport = Viewport::new([0, 0], [160, 90]).unwrap();
    let frame = app.playfield.prepare_frame(viewport, None);
    let background = PlayfieldFrame {
        vertices: &frame.vertices[..6],
        ..frame
    };
    assert!(
        background
            .vertices
            .iter()
            .all(|v| matches!(v.texture, Texture::Background(_)))
    );
    let png = app
        .graphics
        .render_playfield_png(&background, 160, 90)
        .unwrap();
    let pixels = image::load_from_memory(&png).unwrap().into_rgba8();
    assert!(pixels.pixels().all(|pixel| pixel[2] == 89));
    let green = pixels.get_pixel(40, 20)[1];
    assert!(
        u8::abs_diff(green, 90) <= 2,
        "unexpected portrait crop: {green}"
    );
}
