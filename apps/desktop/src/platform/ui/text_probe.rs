use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use arco_presentation::ui::{
    Align, Font, FontLocale, Frame, Layout, Paint, Panel, Rect, SettingsPage,
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    platform::windows::EventLoopBuilderExtWindows,
    window::WindowId,
};

use super::ViewportWindow;
use crate::{
    graphics::DrawStatus,
    project::{Appearance, Preferences},
};

const SIZES: [[u32; 2]; 9] = [
    [640, 360],
    [800, 450],
    [960, 540],
    [1280, 720],
    [1920, 1080],
    [2560, 1440],
    [1024, 768],
    [450, 800],
    [3840, 2160],
];

#[test]
#[ignore = "requires a Windows window with Vulkan"]
fn checks_text_at_desktop_resolutions_on_vulkan() {
    let output = std::env::var_os("ARCADE_UI_CAPTURE_DIR").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fluent-ui/ui013/capture"),
        PathBuf::from,
    );
    let project = output.join("project");
    let config = output.join("config");
    fs::create_dir_all(project.join("Arcade")).unwrap();
    fs::create_dir_all(&config).unwrap();
    fs::write(project.join("2.aff"), b"AudioOffset:0\n-\ntiming(0,100,4);\n(100,1);\n(200,2);\n(450,3);\nhold(850,1600,2);\narc(1100,2200,0.05,0.95,s,0.50,0.76,0,none,false);\n").unwrap();
    fs::write(project.join("Arcade/Project.arcade"), r#"{"Title":"临时星图 · 星の譜面","Artist":"Arco 123","BaseBpm":100,"Difficulties":[null,null,{"Rating":"9+"}],"LastWorkingDifficulty":2}"#).unwrap();
    fs::write(project.join("base.wav"), silent_wave()).unwrap();
    Preferences {
        appearance: Appearance::Light,
        pin_properties: true,
        ui_motion: false,
        auto_audio_latency: false,
        ..Preferences::default()
    }
    .save(&config.join("Preferences.json"))
    .unwrap();

    let mut probe = Probe {
        output,
        config,
        project,
        app: None,
        cases: SIZES
            .into_iter()
            .flat_map(|size| {
                [
                    Case::Welcome,
                    Case::Agreement,
                    Case::Editor,
                    Case::Properties,
                    Case::Timing,
                    Case::Settings,
                    Case::Video,
                    Case::Dialog,
                    Case::Wheel,
                    Case::Player,
                    Case::Pixels,
                ]
                .map(|case| (size, case))
            })
            .collect(),
        layout: None,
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

fn silent_wave() -> Vec<u8> {
    let sample_rate = 22050_u32;
    let data_len = sample_rate * 4 * 2;
    let mut wave = Vec::new();
    wave.extend_from_slice(b"RIFF");
    wave.extend_from_slice(&(data_len + 36).to_le_bytes());
    wave.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wave.extend_from_slice(&sample_rate.to_le_bytes());
    wave.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    wave.extend_from_slice(b"\x02\0\x10\0data");
    wave.extend_from_slice(&data_len.to_le_bytes());
    wave.resize((44 + data_len) as usize, 0);
    wave
}

struct Probe {
    output: PathBuf,
    config: PathBuf,
    project: PathBuf,
    app: Option<ViewportWindow>,
    cases: VecDeque<([u32; 2], Case)>,
    layout: Option<Layout>,
    completed: bool,
}

#[derive(Clone, Copy)]
enum Case {
    Welcome,
    Agreement,
    Editor,
    Properties,
    Timing,
    Settings,
    Video,
    Dialog,
    Wheel,
    Player,
    Pixels,
}

impl ApplicationHandler for Probe {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.app.is_none() {
            let app = ViewportWindow::open_in(event_loop, None, self.config.clone()).unwrap();
            app.window.request_redraw();
            self.app = Some(app);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(app) = self
            .app
            .as_mut()
            .filter(|app| id == app.window.id() && matches!(event, WindowEvent::RedrawRequested))
        else {
            return;
        };
        let Some((size, case)) = self.cases.pop_front() else {
            self.completed = true;
            event_loop.exit();
            return;
        };

        if matches!(case, Case::Welcome)
            && self
                .layout
                .as_ref()
                .is_some_and(|layout| layout.size != size)
        {
            // Give each client size its own native window, including windows larger than the display.
            let mut next = ViewportWindow::open_in(event_loop, None, self.config.clone()).unwrap();
            self.layout = Some(resize(&mut next, size));
            next.window.request_redraw();
            self.app = Some(next);
            self.cases.push_front((size, case));
            return;
        }

        if matches!(case, Case::Editor) && !app.chart.is_project() {
            // Open the project in the same window, through the normal install path.
            let chart = super::ChartView::open(Some(self.project.clone()), false).unwrap();
            app.install_chart(chart);
            assert!(app.chart.is_project());
            app.messages.clear();
            app.chart.show_grid = true;
            self.layout = app.ui_layout(Instant::now());
        }
        if self
            .layout
            .as_ref()
            .is_none_or(|layout| layout.size != size)
        {
            self.layout = Some(resize(app, size));
        }
        let layout = self.layout.as_ref().unwrap();
        let output = size_dir(&self.output, size);
        match case {
            Case::Welcome => {
                let agreement = std::mem::take(&mut app.messages);
                save(app, layout, &output, "welcome");
                app.messages = agreement;
            }
            Case::Agreement => save(app, layout, &output, "agreement"),
            Case::Editor => {
                app.ui.playback = Default::default();
                app.chart.seek(500);
                let note = app
                    .chart
                    .editor
                    .chart()
                    .events()
                    .iter()
                    .find(|event| matches!(event.kind, arco_chart::EventKind::Tap(_)))
                    .unwrap()
                    .id;
                app.chart.editor.set_selection([note]);
                app.announce_info("已选择谱面 · Timing 01".into());
                save(app, layout, &output, "editor");
                app.toasts.clear();
            }
            Case::Properties => {
                app.show_ui_panel(Panel::Properties);
                save(app, layout, &output, "properties");
            }
            Case::Timing => {
                app.show_ui_panel(Panel::Timing);
                save(app, layout, &output, "timing");
            }
            Case::Settings => {
                app.show_ui_panel(Panel::Settings);
                if size == [1280, 720] {
                    use arco_presentation::ui::{Action, TextField, i18n::Text};
                    for language in FontLocale::ALL {
                        app.execute_ui_action(Action::Language).unwrap();
                        let hit_frame = app.ui_hit_frame(layout);
                        let action = Action::SelectLanguage(language);
                        let cell = hit_frame.control_rect(action).expect("language option");
                        assert_eq!(hit_frame.hit(cell.center()).unwrap().action, Some(action));
                        app.execute_ui_action(action).unwrap();
                        let frame = app.ui_frame(layout);
                        assert_eq!(frame.font_locale, language);
                        assert!(frame.paint.iter().any(|p| matches!(p,Paint::Label{value,..} if value==Text::Language.get(language))));
                        assert_eq!(
                            Preferences::load(&app.preferences_path).unwrap().ui_locale,
                            language
                        );
                        save(
                            app,
                            layout,
                            &output,
                            &format!("settings-{}", language.tag()),
                        );
                        app.execute_ui_action(Action::SettingsPage(SettingsPage::Editing))
                            .unwrap();
                        let frame = app.ui_frame(layout);
                        assert!(frame.paint.iter().any(|p| matches!(p,Paint::Label{value,..} if value==Text::ArcadeCompatibilityMode.get(language))));
                        for enabled in [false, true] {
                            app.execute_ui_action(Action::ToggleArcNodeEditing).unwrap();
                            let frame = app.ui_hit_frame(layout);
                            for field in [
                                TextField::ArcNodeTimeTolerance,
                                TextField::ArcNodePositionTolerance,
                            ] {
                                assert_eq!(
                                    frame.control_rect(Action::Edit(field)).is_some(),
                                    enabled
                                );
                            }
                        }
                        app.execute_ui_action(Action::SettingsPage(SettingsPage::Volume))
                            .unwrap();
                        for (index, hint) in [
                            Text::AudioSyncClockHint,
                            Text::AudioSyncFollowHint,
                            Text::PauseTheClockWhileTheDeviceWaits,
                        ]
                        .into_iter()
                        .enumerate()
                        {
                            app.execute_ui_action(Action::SetAudioSyncMode(index as u8))
                                .unwrap();
                            assert!(app.ui_frame(layout).paint.iter().any(
                                |p| matches!(p,Paint::Label{value,..} if value==hint.get(language))
                            ));
                        }
                        save(app, layout, &output, &format!("audio-{}", language.tag()));
                        app.execute_ui_action(Action::SettingsPage(SettingsPage::RadialMenu))
                            .unwrap();
                        save(app, layout, &output, &format!("radial-{}", language.tag()));
                        app.execute_ui_action(Action::SettingsPage(SettingsPage::Appearance))
                            .unwrap();
                    }
                    app.execute_ui_action(Action::SelectLanguage(FontLocale::ZhCn))
                        .unwrap();
                }
                save(app, layout, &output, "settings");
            }
            Case::Video => {
                app.ui.settings_page = SettingsPage::Video;
                save(app, layout, &output, "settings-video");
            }
            Case::Dialog => {
                app.show_ui_panel(Panel::Exit);
                save(app, layout, &output, "dialog");
                app.close_ui_panel();
            }
            Case::Wheel => {
                app.open_marking_menu(true);
                app.ui.menu.as_mut().unwrap().entered -= Duration::from_secs(1);
                save(app, layout, &output, "wheel");
                app.close_marking_menu();
            }
            Case::Player => {
                app.toggle_ui_playback(true);
                app.ui.playback.started = None;
                assert!(app.chart.is_playing());
                let player = app
                    .ui_layout(Instant::now())
                    .expect("player window has a client area");
                assert_eq!(player.size, size);
                assert_eq!(player.player, 1.);
                assert!(app.chart.score().combo >= 2);
                save(app, &player, &output, "player");
                app.toggle_ui_playback(true);
            }
            Case::Pixels => {
                check_pixels(app, layout, &output);
                eprintln!(
                    "{}×{} Vulkan surface and text pixels passed",
                    size[0], size[1]
                );
            }
        }
        app.window.request_redraw();
    }
}

fn size_dir(root: &Path, [width, height]: [u32; 2]) -> PathBuf {
    let path = root.join(format!("{width}x{height}"));
    fs::create_dir_all(&path).unwrap();
    path
}

fn resize(app: &mut ViewportWindow, [width, height]: [u32; 2]) -> Layout {
    let _ = app
        .window
        .request_inner_size(PhysicalSize::new(width, height));
    let size = app.window.inner_size();
    assert_eq!([size.width, size.height], [width, height]);
    app.graphics.resize(size);
    app.ui_layout(Instant::now()).unwrap()
}

fn save(app: &mut ViewportWindow, layout: &Layout, output: &Path, name: &str) {
    let frame = app.ui_frame(layout);
    let viewport = layout.viewport().unwrap();
    let scene = if app.chart.document.is_some() {
        app.playfield
            .prepare_preview(viewport, None, app.chart.preview())
    } else {
        app.playfield.prepare_frame(viewport, None)
    };
    let status = app
        .graphics
        .draw(&app.window, &scene, layout, &frame, None)
        .unwrap();
    assert!(
        matches!(status, DrawStatus::Presented),
        "{name} {:?}",
        layout.size
    );
    app.graphics
        .capture_chrome(&scene, layout, &frame)
        .save(output.join(format!("{name}.png")))
        .unwrap();
}

fn check_pixels(app: &mut ViewportWindow, layout: &Layout, output: &Path) {
    let paper = [100, 100, 100, 255];
    let ink = [240, 180, 140, 255];
    let mut frame = Frame::default();
    frame.fill(layout.bounds, paper);
    let specimens = [
        (Font::Regular, 18., "HAT", false),
        (Font::Semibold, 22., "gy", false),
        (Font::Regular, 28., "谱面", false),
        (Font::Semibold, 28., "邨嘅", false),
        (Font::Semibold, 28., "設定かな", false),
        (Font::Score, 60., "10000002", false),
        (Font::Skin, 28., "012345", false),
        (Font::Semibold, 28., "HAT\nArcade 谱面gy\n20", true),
        (Font::Regular, 28., "Gy\n\n譜面\n0123", false),
    ];
    for (locale, name) in [
        (FontLocale::ZhCn, "zh-cn"),
        (FontLocale::ZhHk, "zh-hk"),
        (FontLocale::JaJp, "ja-jp"),
        (FontLocale::EnUs, "en-us"),
    ] {
        frame.font_locale = locale;
        frame.paint.truncate(1);
        let mut cells = specimens.map(|_| Rect::default());
        for (index, &(font, size, value, fit)) in specimens.iter().enumerate() {
            let rect = Rect::new(
                36. + (index % 4) as f32 * 450.,
                38. + (index / 4) as f32 * 204.,
                420.,
                170.,
            );
            cells[index] = rect;
            frame.paint.push(Paint::Label {
                rect,
                value: value.into(),
                size,
                color: ink,
                align: Align::Center,
                font,
                edit: None,
                fit,
            });
        }
        let scene = app
            .playfield
            .prepare_frame(layout.viewport().unwrap(), None);
        let pixels = app.graphics.capture_chrome(&scene, layout, &frame);
        for (index, rect) in cells.into_iter().enumerate() {
            let [x, y, r, b] = [rect.x, rect.y, rect.right(), rect.bottom()]
                .map(|v| (v * layout.scale).round() as u32);
            let (mut left, mut top, mut right, mut bottom) = (r, b, x, y);
            for py in y..b {
                for px in x..r {
                    let rgba = pixels.get_pixel(px, py).0;
                    if rgba != paper {
                        left = left.min(px);
                        top = top.min(py);
                        right = right.max(px + 1);
                        bottom = bottom.max(py + 1);
                        let alpha = (f32::from(rgba[0]) - 100.) / 140.;
                        for channel in 1..3 {
                            let expected = 100. + (f32::from(ink[channel]) - 100.) * alpha;
                            assert!(
                                (expected - f32::from(rgba[channel])).abs() <= 1.5,
                                "dark fringe at {px},{py}: {rgba:?}"
                            );
                        }
                    }
                }
            }
            assert!(
                left > x && top > y && right < r && bottom < b && left < right && top < bottom,
                "clipped or missing {name} {} at {:?}",
                specimens[index].2,
                layout.size
            );
            if matches!(index, 0 | 5) {
                // Inter caps are 1490/2048 em; Exo's digit 2 is 742/1000 em.
                let em_fraction = if index == 5 { 0.742 } else { 1490. / 2048. };
                let nominal_height = specimens[index].1 * layout.scale * em_fraction;
                assert!((bottom.saturating_sub(top) as f32 - nominal_height).abs() <= 2.0);
            }
            for (actual, expected) in [
                (left + right, rect.center()[0]),
                (top + bottom, rect.center()[1]),
            ] {
                assert!(
                    (actual as f32 * 0.5 - expected * layout.scale).abs() <= 1.0,
                    "{name} {} at {:?}",
                    specimens[index].2,
                    layout.size
                );
            }
        }
        if name == "zh-cn" || matches!(layout.size, [640, 360] | [1920, 1080]) {
            pixels
                .save(output.join(format!("text-{name}.png")))
                .unwrap();
        }
    }
}
