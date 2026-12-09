use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use arco_chart::ChartTimeMs;
use arco_playback::{Timeline, spectrum::Spectrum};
use arco_presentation::{
    playfield::{PlayfieldFrame, SkinSide, Texture},
    ui::{Action, Frame, Paint, SettingsPage},
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event_loop::{ActiveEventLoop, EventLoop},
    platform::windows::EventLoopBuilderExtWindows,
};

use super::ViewportWindow;
use crate::{
    graphics::DrawStatus,
    project::{Preferences, SpectrumFrequency},
};

#[test]
#[ignore = "requires a Windows window with Vulkan"]
fn checks_spectrum_layers_settings_and_cache_on_vulkan() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/view013-vulkan")
        .join(std::process::id().to_string());
    let project = root.join("project");
    fs::create_dir_all(project.join("Arcade")).unwrap();
    fs::write(
        project.join("Arcade/Project.arcade"),
        r#"{"BaseBpm":100,"LastWorkingDifficulty":2}"#,
    )
    .unwrap();
    fs::write(project.join("2.aff"), b"AudioOffset:120\n-\ntiming(0,100,4);\n(600,1);\n(1200,3);\nhold(640,1950,2);\narc(700,2200,0.05,0.95,s,0.50,0.76,0,none,false);\narc(900,2200,0.17,0.85,s,0.91,0.82,0,none,true)[arctap(1625)];\n").unwrap();
    fs::write(project.join("base.wav"), test_wave()).unwrap();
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
    fn window_event(
        &mut self,
        _: &ActiveEventLoop,
        _: winit::window::WindowId,
        _: winit::event::WindowEvent,
    ) {
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let project = self.root.join("project");
        let config = self.root.join("config");
        fs::create_dir_all(&config).unwrap();
        // An existing configuration from VIEW-011 retains explicitly saved opacity and toggles.
        fs::write(config.join("Preferences.json"), r#"{"UiMotion":false,"Spectrum":{"Enabled":true,"Mode":"Waveform","Palette":"Gray","Gain":2.0}}"#).unwrap();
        let mut app =
            ViewportWindow::open_in(event_loop, Some(project.clone()), config.clone()).unwrap();
        app.messages.clear();
        let deadline = Instant::now() + Duration::from_secs(30);
        while app.chart.analyzing_audio() && Instant::now() < deadline {
            app.chart.poll_analysis();
            std::thread::sleep(Duration::from_millis(8));
        }
        assert!(app.chart.analyzed_audio.is_some());
        let initial = app.preferences.spectrum;
        assert!(initial.enabled && initial.hide_in_playback);
        assert_eq!(initial.frequency, SpectrumFrequency::LeftToRight);
        assert_eq!(
            [initial.floor_db, initial.gain_db, initial.opacity],
            [-72., 0., 0.65]
        );
        app.chart.show_grid = true;
        app.chart.seek(0);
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
        for size in [[1280, 720], [800, 450]] {
            let actual = app
                .window
                .request_inner_size(PhysicalSize::new(size[0], size[1]))
                .unwrap_or_else(|| app.window.inner_size());
            assert_eq!([actual.width, actual.height], size);
            app.graphics.resize(actual);
            let now = Instant::now();
            let layout = app.ui_layout(now).unwrap();
            let viewport = layout.viewport().unwrap();
            assert_eq!(layout.size, size);
            app.configure_spectrum(false);
            for (side, name) in [(SkinSide::Light, "light"), (SkinSide::Conflict, "conflict")] {
                app.playfield.side = side;
                let preview = app.chart.preview();
                let frame = app.playfield.render_preview(viewport, None, preview, now);
                let layer = frame.spectrum.as_ref().unwrap();
                assert!(!layer.spans.is_empty());
                assert!(
                    frame.vertices[..layer.after_surface]
                        .iter()
                        .all(|v| v.note.is_none() && v.guide.minimum == 0.)
                );
                let guides = &frame.vertices[layer.after_surface..];
                let first_note = guides.iter().position(|v| v.note.is_some()).unwrap();
                assert!(
                    guides[..first_note]
                        .iter()
                        .any(|v| v.texture == Texture::Divider)
                );
                assert!(
                    guides[..first_note]
                        .iter()
                        .any(|v| v.texture == Texture::CriticalLine)
                );
                assert!(
                    guides[..first_note]
                        .iter()
                        .any(|v| v.texture == Texture::Solid && v.guide.minimum > 0.)
                );
                assert!(guides[first_note..].iter().any(|v| v.selected));
                let pixels = app
                    .graphics
                    .capture_chrome(&frame, &layout, &Frame::default());
                pixels
                    .save(
                        self.root
                            .join(format!("spectrogram-{name}-{}.png", size[0])),
                    )
                    .unwrap();
                assert!(matches!(
                    app.graphics
                        .draw(&app.window, &frame, &layout, &Frame::default(), None)
                        .unwrap(),
                    DrawStatus::Presented
                ));
                assert!(matches!(
                    app.graphics
                        .draw(&app.window, &frame, &layout, &Frame::default(), None)
                        .unwrap(),
                    DrawStatus::Unchanged
                ));
                let frame_without_spectrum = PlayfieldFrame {
                    spectrum: None,
                    ..frame
                };
                let hidden_pixels = app.graphics.capture_chrome(
                    &frame_without_spectrum,
                    &layout,
                    &Frame::default(),
                );
                // Test a section near the judgment plane where the synthetic PCM is exactly silent.
                let [x, y] = project_pixel(&frame_without_spectrum, [3., 0., -2.65]);
                assert_eq!(pixels.get_pixel(x, y), hidden_pixels.get_pixel(x, y));
                assert_ne!(pixels, hidden_pixels);
            }
            app.configure_spectrum(true);
            let frame = app
                .playfield
                .render_preview(viewport, None, app.chart.preview(), now);
            assert!(frame.spectrum.is_none());
            app.graphics
                .capture_chrome(&frame, &layout, &Frame::default())
                .save(self.root.join(format!("preview-hidden-{}.png", size[0])))
                .unwrap();

            app.execute_ui_action(Action::SpectrumFrequency(true))
                .unwrap();
            app.configure_spectrum(false);
            let frame = app
                .playfield
                .render_preview(viewport, None, app.chart.preview(), now);
            assert!(frame.spectrum.as_ref().unwrap().style.centered);
            assert!(matches!(
                app.graphics
                    .draw(&app.window, &frame, &layout, &Frame::default(), None)
                    .unwrap(),
                DrawStatus::Presented
            ));
            app.graphics
                .capture_chrome(&frame, &layout, &Frame::default())
                .save(self.root.join(format!("centered-{}.png", size[0])))
                .unwrap();
            let toggle = app
                .ui_frame(&layout)
                .control_rect(Action::ToggleSpectrum)
                .unwrap();
            app.pointer = Some(toggle.center().map(|value| f64::from(value * layout.scale)));
            for enabled in [false, true] {
                assert!(app.ui_left(true));
                app.ui_pointer_released();
                assert!(app.ui_left(false));
                assert_eq!(app.preferences.spectrum.enabled, enabled);
                assert_eq!(
                    Preferences::load(&app.preferences_path)
                        .unwrap()
                        .spectrum
                        .enabled,
                    enabled
                );
            }
            app.execute_ui_action(Action::SettingsPage(SettingsPage::Spectrum))
                .unwrap();
            app.preferences.ui_motion = false;
            let toggle = app
                .ui_frame(&layout)
                .control_rect(Action::ToggleSpectrum)
                .unwrap();
            app.pointer = Some(toggle.center().map(|value| f64::from(value * layout.scale)));
            for enabled in [false, true] {
                assert!(app.ui_left(true));
                app.ui_pointer_released();
                assert!(app.ui_left(false));
                assert_eq!(app.preferences.spectrum.enabled, enabled);
                let settings = app.ui_frame(&layout);
                for action in [
                    Action::ToggleSpectrumPlayback,
                    Action::SpectrumFrequency(true),
                    Action::SpectrumFloor,
                    Action::SpectrumGain,
                    Action::SpectrumOpacity,
                ] {
                    assert_eq!(settings.control_rect(action).is_some(), enabled);
                }
            }
            let ui = app.ui_frame(&layout);
            for text in [
                "频谱样式",
                "启用轨道频谱",
                "播放与录制时隐藏",
                "频率分布",
                "左低右高",
                "中心对称",
                "噪底阈值",
                "增益",
                "透明度",
                "-72 dB",
                "0 dB",
                "65%",
                "关于",
            ] {
                let (rect, size) = ui
                    .paint
                    .iter()
                    .find_map(|paint| match paint {
                        Paint::Label {
                            rect, value, size, ..
                        } if value == text => Some((rect, size)),
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing settings label {text}"));
                let clipped = rect.intersect(layout.bounds);
                assert!(
                    (rect.width - clipped.width).abs() < 0.01
                        && (rect.height - clipped.height).abs() < 0.01,
                    "{text}: {rect:?}"
                );
                let em = if text.is_ascii() { 0.65 } else { 1. };
                assert!(
                    rect.width >= text.chars().count() as f32 * size * em,
                    "{text}: {rect:?}"
                );
            }
            let frame = app
                .playfield
                .render_preview(viewport, None, app.chart.preview(), now);
            app.graphics
                .capture_chrome(&frame, &layout, &ui)
                .save(self.root.join(format!("settings-{}.png", size[0])))
                .unwrap();
            app.close_ui_panel();
            app.execute_ui_action(Action::SpectrumFrequency(false))
                .unwrap();
        }
        let now = Instant::now();
        app.chart.toggle_playback(now);
        assert!(app.chart.is_playing());
        app.configure_spectrum(false);
        assert!(app.playfield.spectrum.is_none());
        app.chart.pause(now);
        check_texture_seam(&mut app, &self.root);
        check_alignment(&mut app, &self.root);
        app.execute_ui_action(Action::SettingsPage(SettingsPage::Spectrum))
            .unwrap();
        app.execute_ui_action(Action::SpectrumFrequency(true))
            .unwrap();
        let layout = app.ui_layout(Instant::now()).unwrap();
        for action in [
            Action::SpectrumFloor,
            Action::SpectrumGain,
            Action::SpectrumOpacity,
        ] {
            let rect = app.ui_frame(&layout).control_rect(action).unwrap();
            app.pointer = Some(
                [rect.x + rect.width * 0.75, rect.center()[1]].map(|v| f64::from(v * layout.scale)),
            );
            assert!(app.ui_left(true));
            app.ui_pointer_released();
            assert!(app.ui_left(false));
        }
        let saved = Preferences::load(&app.preferences_path).unwrap().spectrum;
        assert_eq!(saved, app.preferences.spectrum);
        assert!(
            saved.floor_db > initial.floor_db
                && saved.gain_db > initial.gain_db
                && saved.opacity > initial.opacity
        );
        assert_eq!(saved.frequency, SpectrumFrequency::Centered);
        drop(app);
        let restarted = ViewportWindow::open_in(event_loop, Some(project), config).unwrap();
        assert_eq!(restarted.preferences.spectrum, saved);
        self.completed = true;
        event_loop.exit();
    }
}

fn project_pixel(frame: &PlayfieldFrame<'_>, [x, y, z]: [f32; 3]) -> [u32; 2] {
    let [a, b, c, d] = frame.view_projection;
    let clip: [f32; 4] = std::array::from_fn(|i| a[i] * x + b[i] * y + c[i] * z + d[i]);
    let [ox, oy] = frame.viewport.origin();
    let [w, h] = frame.viewport.size();
    [
        (ox as f32 + (clip[0] / clip[3] + 1.) * 0.5 * w as f32) as u32,
        (oy as f32 + (1. - clip[1] / clip[3]) * 0.5 * h as f32) as u32,
    ]
}

fn check_alignment(app: &mut ViewportWindow, root: &Path) {
    let actual = app
        .window
        .request_inner_size(PhysicalSize::new(1280, 720))
        .unwrap_or_else(|| app.window.inner_size());
    app.graphics.resize(actual);
    app.chart.seek(0);
    app.playfield.side = SkinSide::Conflict;
    app.configure_spectrum(false);
    let mut pcm = vec![0.; 96_000];
    // 720 ms is texel center 135 at 48 kHz. AudioOffset places it exactly on beat 600 ms.
    pcm[34_560] = 1.;
    let layer = app.playfield.spectrum.as_mut().unwrap();
    layer.data = std::sync::Arc::new(Spectrum::analyze(&pcm, 1, 48_000, || false).unwrap());
    layer.generation += 100;
    layer.style.floor_db = -72.;
    let now = Instant::now();
    let layout = app.ui_layout(now).unwrap();
    let frame =
        app.playfield
            .render_preview(layout.viewport().unwrap(), None, app.chart.preview(), now);
    let foreground = frame.spectrum.as_ref().unwrap().after_surface;
    let with_guides = PlayfieldFrame {
        spectrum: None,
        ..frame
    };
    let guides = app
        .graphics
        .capture_chrome(&with_guides, &layout, &Frame::default());
    let track = &frame.vertices[..foreground];
    let without_guides = PlayfieldFrame {
        vertices: track,
        ..frame
    };
    let pulse = app
        .graphics
        .capture_chrome(&without_guides, &layout, &Frame::default());
    let baseline = PlayfieldFrame {
        spectrum: None,
        ..without_guides
    };
    let flat = app
        .graphics
        .capture_chrome(&baseline, &layout, &Frame::default());
    let chart = app.chart.editor.chart();
    let timeline = Timeline::for_aff(chart);
    let z = -timeline
        .scroll(None)
        .distance(ChartTimeMs(0), ChartTimeMs(600)) as f32;
    let [x, y] = project_pixel(&baseline, [4.8, 0., z]);
    let contrast = |row| {
        pulse
            .get_pixel(x, row)
            .0
            .iter()
            .zip(flat.get_pixel(x, row).0)
            .map(|(&a, b)| u32::from(a.abs_diff(b)))
            .sum::<u32>()
    };
    let max = (y - 12..=y + 12).map(contrast).max().unwrap();
    assert!(
        max > 15 && contrast(y) == max,
        "pulse peak at projected beat pixel ({x}, {y}): {} / {max}",
        contrast(y)
    );
    assert_ne!(
        guides.get_pixel(x, y),
        flat.get_pixel(x, y),
        "grid covers the peak pixel"
    );
    pulse.save(root.join("pulse-alignment.png")).unwrap();
}

fn check_texture_seam(app: &mut ViewportWindow, root: &Path) {
    let actual = app
        .window
        .request_inner_size(PhysicalSize::new(1280, 720))
        .unwrap_or_else(|| app.window.inner_size());
    app.graphics.resize(actual);
    app.chart.seek(10_000);
    app.configure_spectrum(false);
    let now = Instant::now();
    let layout = app.ui_layout(now).unwrap();
    let preview = app.chart.preview();
    let scroll = preview.timeline.scroll(None);
    let frame = app
        .playfield
        .render_preview(layout.viewport().unwrap(), None, preview, now);
    let layer = frame.spectrum.as_ref().unwrap();
    assert!(layer.spans.iter().any(|span| span.block == 0));
    assert!(layer.spans.iter().any(|span| span.block == 1));
    let chart_time = 2048. * layer.data.hop_ms() - 120.;
    let a = scroll.distance(preview.time, ChartTimeMs(chart_time.floor() as i64));
    let b = scroll.distance(preview.time, ChartTimeMs(chart_time.ceil() as i64));
    let z = -(a + (b - a) * chart_time.fract()) as f32;
    let frequency = (1295_f32 / 25.).ln() / (16_000_f32 / 25.).ln();
    let x = layer.half_width * (frequency * 2. - 1.);
    let track = &frame.vertices[..layer.after_surface];
    let surface = PlayfieldFrame {
        vertices: track,
        ..frame
    };
    let full = app
        .graphics
        .capture_chrome(&surface, &layout, &Frame::default());
    let baseline = PlayfieldFrame {
        spectrum: None,
        ..surface
    };
    let flat = app
        .graphics
        .capture_chrome(&baseline, &layout, &Frame::default());
    // A sustained partial crossing the block boundary must be visible on both sides.
    for sample in [z - 0.6, z, z + 0.6] {
        let [px, py] = project_pixel(&baseline, [x, 0., sample]);
        assert_ne!(
            full.get_pixel(px, py),
            flat.get_pixel(px, py),
            "missing partial at ({px}, {py})"
        );
    }
    full.save(root.join("texture-seam.png")).unwrap();
}

fn test_wave() -> Vec<u8> {
    let rate = 48_000_u32;
    let frames = 12 * rate;
    let bytes = frames * 2;
    let mut wav = Vec::with_capacity((44 + bytes) as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(b"\x02\0\x10\0data");
    wav.extend_from_slice(&bytes.to_le_bytes());
    let mut random = 17_u32;
    for i in 0..frames {
        let t = i as f32 / rate as f32;
        let section = (t - 0.72).rem_euclid(0.6);
        let kick = (std::f32::consts::TAU * (58. * section + 3. * (1. - (-section * 40.).exp())))
            .sin()
            * (-section * 18.).exp();
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = (random >> 16) as f32 / 32768. - 1.;
        let cymbal = noise * (-section * 160.).exp();
        let chord_time = (t - 0.4).max(0.);
        let chord = [110., 164.81, 261.63, 392., 702., 1295., 2740., 4800.]
            .into_iter()
            .enumerate()
            .map(|(n, hz)| {
                (std::f32::consts::TAU * hz * chord_time
                    + (chord_time * 5.).sin() * (n as f32 / 6.))
                    .sin()
                    * 0.07
                    / (1. + n as f32 * 0.24)
            })
            .sum::<f32>();
        let value = if t < 0.4 {
            0.
        } else {
            0.55 * kick + 0.32 * cymbal + chord * ((t - 0.4) * 16.).min(1.)
        };
        wav.extend_from_slice(&((value * 32_000.) as i16).to_le_bytes());
    }
    wav
}
