use super::{DEPTH_FORMAT, PlayfieldPass, gpu};
use crate::project::{Preferences, SkinAssets};
use arcade_chart::ChartTimeMs;
use arcade_playback::Timeline;
use arcade_presentation::playfield::{Playfield, Preview, Texture, Viewport};

#[test]
#[ignore = "requires Vulkan and ARCADE_GAMEPLAY_SKIN_TEST pointing at a populated Skin"]
fn renders_external_gameplay_skin() {
    let root = std::path::PathBuf::from(std::env::var_os("ARCADE_GAMEPLAY_SKIN_TEST").unwrap());
    let instance = gpu::Instance::new(gpu::InstanceDescriptor {
        backends: gpu::Backends::VULKAN,
        ..gpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(super::request_playfield_device(&adapter)).unwrap();
    let size = gpu::Extent3d {
        width: 1024,
        height: 576,
        depth_or_array_layers: 1,
    };
    let texture = |format, usage| {
        device.create_texture(&gpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let format = gpu::TextureFormat::Rgba8Unorm;
    let color = texture(
        format,
        gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::COPY_SRC,
    );
    let depth = texture(DEPTH_FORMAT, gpu::TextureUsages::RENDER_ATTACHMENT)
        .create_view(&Default::default());
    let mut pass = PlayfieldPass::new(&device, &queue, format).unwrap();
    let chart = arcade_aff::decode(b"-\ntiming(0,100,4);(650,1);hold(800,1500,3);flick(580,0.9,0.55,1,0);arc(800,1750,0.05,0.8,siso,0.3,0.8,0,none,false);arc(630,1200,0.15,0.4,s,0.3,0.7,0,none,true)[arctap(760)];arc(900,900,0.7,0.7,s,0.8,0.8,0,probe_wav,true)[arctap(900)];").unwrap().chart;
    let timeline = Timeline::for_aff(&chart);
    let mut previous = None;
    for (name, side, folder) in [
        ("fallback", "light", root.join("empty")),
        ("light", "light", root.clone()),
        ("conflict", "conflict", root.clone()),
    ] {
        let assets = SkinAssets::load(&Preferences {
            skin_folder: Some(folder),
            selected_side: side.into(),
            ..Default::default()
        });
        pass.set_skin(&device, &queue, &assets, None).unwrap();
        let mut field = Playfield::default();
        field.side = assets.side;
        field.camera_rig_mix = 1.0;
        field.note_skin = assets.notes;
        assert_eq!(field.note_skin.sfx_model.is_some(), name != "fallback");
        let frame = field.prepare_preview(
            Viewport::new([0, 0], [size.width, size.height]).unwrap(),
            None,
            Preview {
                chart: &chart,
                timeline: &timeline,
                time: ChartTimeMs(500),
                group: None,
                grid_density: 0.,
                selected: &[],
                draft: None,
                auto_judge: true,
                play_start: None,
            },
        );
        assert!(frame.vertices.iter().any(|v| v.texture == Texture::Flick));
        assert!(
            frame
                .vertices
                .iter()
                .any(|v| matches!(v.texture, Texture::SfxArcTap(..))),
            "{name}: SFX ArcTap must render with both an external model and fallback geometry"
        );
        pass.stage(&device, &queue, &frame);
        let draw = pass.encode(
            &device,
            &color.create_view(&Default::default()),
            &depth,
            &frame,
        );
        let pixels = read_pixels(&device, &queue, &color, [draw]);
        if let Some(old) = &previous {
            assert!(&pixels != old, "{name} rendered identically");
        }
        if let Some(dir) = std::env::var_os("ARCADE_UI_CAPTURE_DIR") {
            image::save_buffer(
                std::path::Path::new(&dir).join(format!("gameplay-{name}.png")),
                &pixels,
                size.width,
                size.height,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        previous = Some(pixels);
    }
}
fn read_pixels(
    device: &gpu::Device,
    queue: &gpu::Queue,
    color: &gpu::Texture,
    draws: impl IntoIterator<Item = gpu::CommandBuffer>,
) -> Vec<u8> {
    let extent = color.size();
    let row_bytes = extent.width * 4;
    let padded = row_bytes.next_multiple_of(gpu::COPY_BYTES_PER_ROW_ALIGNMENT);
    let readback = device.create_buffer(&gpu::BufferDescriptor {
        label: Some("Playfield test readback"),
        size: u64::from(padded * extent.height),
        usage: gpu::BufferUsages::COPY_DST | gpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut copy = device.create_command_encoder(&Default::default());
    copy.copy_texture_to_buffer(
        color.as_image_copy(),
        gpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(extent.height),
            },
        },
        extent,
    );
    let submission = queue.submit(draws.into_iter().chain([copy.finish()]));
    readback.map_async(gpu::MapMode::Read, .., |result| result.unwrap());
    device
        .poll(gpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(std::time::Duration::from_secs(5)),
        })
        .unwrap();
    readback
        .get_mapped_range(..)
        .chunks_exact(padded as usize)
        .flat_map(|line| line[..row_bytes as usize].iter().copied())
        .collect()
}

#[cfg(windows)]
impl super::Graphics {
    pub(crate) fn capture_chrome(
        &mut self,
        scene: &arcade_presentation::playfield::PlayfieldFrame<'_>,
        layout: &arcade_presentation::ui::Layout,
        frame: &arcade_presentation::ui::Frame,
    ) -> image::RgbaImage {
        let [width, height] = layout.size;
        let extent = gpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = |format, usage| {
            self.device.create_texture(&gpu::TextureDescriptor {
                label: Some("Wheel test readback"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let format = self.config.format;
        let color = texture(
            format,
            gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::COPY_SRC,
        );
        let depth = texture(DEPTH_FORMAT, gpu::TextureUsages::RENDER_ATTACHMENT)
            .create_view(&Default::default());
        let view = color.create_view(&Default::default());
        self.playfield.stage(&self.device, &self.queue, scene);
        let scene = self.playfield.encode(&self.device, &view, &depth, scene);
        let chrome = self
            .ui
            .render(&self.device, &self.queue, &view, layout, frame);
        let mut pixels = read_pixels(&self.device, &self.queue, &color, [scene, chrome]);
        if format == gpu::TextureFormat::Bgra8Unorm {
            for pixel in pixels.chunks_exact_mut(4) {
                pixel.swap(0, 2);
            }
        }
        self.invalidate();
        image::RgbaImage::from_raw(width, height, pixels).unwrap()
    }
}

#[test]
#[ignore = "requires a Vulkan adapter"]
fn editor_chrome_meets_playfield_pixels() {
    use arcade_presentation::ui::{EditorHud, Frame, Layout, editor_hud, welcome_card};
    let instance = gpu::Instance::new(gpu::InstanceDescriptor {
        backends: gpu::Backends::VULKAN,
        ..gpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(super::request_playfield_device(&adapter)).unwrap();
    let size = gpu::Extent3d {
        width: 1600,
        height: 900,
        depth_or_array_layers: 1,
    };
    let texture = |format, usage| {
        device.create_texture(&gpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let format = gpu::TextureFormat::Rgba8Unorm;
    let color = texture(
        format,
        gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::COPY_SRC,
    );
    let depth = texture(DEPTH_FORMAT, gpu::TextureUsages::RENDER_ATTACHMENT)
        .create_view(&Default::default());
    let mut pass = PlayfieldPass::new(&device, &queue, format).unwrap();
    let layout = Layout::new([size.width, size.height], 0.).unwrap();
    let view = layout.viewport().unwrap();
    let [left, top] = view.origin();
    let [width, height] = view.size();
    let mut field = Playfield::default();
    let scene = field.prepare_frame(view, None);
    let target = color.create_view(&Default::default());
    pass.stage(&device, &queue, &scene);
    let bare = read_pixels(
        &device,
        &queue,
        &color,
        [pass.encode(&device, &target, &depth, &scene)],
    );
    let mut hud = Frame::new(None, None);
    let state = EditorHud {
        chart_loaded: false,
        chrome_opacity: 1.,
        project: false,
        playing: false,
        full_window: false,
        pressed: None,
        density: 4.,
        clock: 0,
        chart_clock: false,
        progress: 0.,
        score: 0,
        combo: 0,
        combo_break_from: 0,
        combo_pulse: 0.,
        combo_color: [255; 4],
        rate: 100,
        velocity: 153,
        offset: 0,
        bpm: 100.,
        group: "默认".into(),
        title: "名称",
        artist: "曲师",
        rating: "",
        difficulty: None,
        can_undo: false,
        can_redo: false,
        watch: false,
        auto: true,
        sort_by_type: false,
        mcp_active: false,
        has_proposal: false,
        focused: None,
        notice: None,
    };
    for size in [[800, 450], [1280, 720], [1600, 900]] {
        use arcade_presentation::ui::{Action, Panel, TextField};
        let layout = Layout::new(size, 0.).unwrap();
        let mut controls = Frame::new(None, None);
        editor_hud(&mut controls, &layout, &state);
        let rect = |action| controls.control_rect(action).unwrap();
        let save = rect(Action::Save);
        assert_eq!(save.width, save.height);
        assert_eq!(
            controls.hit(save.center()).unwrap().action,
            Some(Action::Save)
        );
        assert!(rect(Action::Folder).bottom() <= rect(Action::Show(Panel::Obs)).y);
        assert!(
            rect(Action::Show(Panel::Settings)).bottom()
                <= layout.bounds.height - layout.bar_height
        );
        let expected_ratio = if layout.bounds.width < 1700. {
            64. / 36.
        } else {
            96. / 36.
        };
        for field in [TextField::Velocity, TextField::Time] {
            let input = rect(Action::Edit(field));
            assert!((input.width / input.height - expected_ratio).abs() < 0.001);
        }
        let switch = rect(Action::ToggleTime);
        assert!(rect(Action::Edit(TextField::Time)).right() < switch.x);
        assert!(switch.right() < layout.bounds.width * (1509.3334 / 1920.));
        assert_eq!(
            controls.hit(switch.center()).unwrap().action,
            Some(Action::ToggleTime)
        );
    }
    editor_hud(&mut hud, &layout, &state);
    welcome_card(&mut hud, &layout);
    let mut ui = super::ui::UiPass::new(&device, &queue, format).unwrap();
    let pixels = read_pixels(
        &device,
        &queue,
        &color,
        [ui.render(&device, &queue, &target, &layout, &hud)],
    );
    let changed = |x: u32, y: u32| {
        let i = ((y * size.width + x) * 4) as usize;
        pixels[i..i + 4] != bare[i..i + 4]
    };
    for (outer, inner) in [
        ([left - 1, 500], [left, 500]),
        ([left + width, 500], [left + width - 1, 500]),
        ([600, top + height], [600, top + height - 1]),
    ] {
        assert!(changed(outer[0], outer[1]), "toolbar must cover {outer:?}");
        assert!(!changed(inner[0], inner[1]), "playfield pixel at {inner:?}");
    }
    if let Some(dir) = std::env::var_os("ARCADE_UI_CAPTURE_DIR") {
        image::save_buffer(
            std::path::Path::new(&dir).join("editor-1600x900.png"),
            &pixels,
            size.width,
            size.height,
            image::ColorType::Rgba8,
        )
        .unwrap();
    }
}

#[test]
#[ignore = "requires Vulkan; optionally set ARCADE_GAMEPLAY_SKIN_TEST and ARCADE_UI_CAPTURE_DIR"]
fn preview_hud_official_alignment_default_and_external_skin() {
    use arcade_presentation::ui::{EditorHud, Frame, Layout, editor_hud};
    let instance = gpu::Instance::new(gpu::InstanceDescriptor {
        backends: gpu::Backends::VULKAN,
        ..gpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) = pollster::block_on(super::request_playfield_device(&adapter)).unwrap();
    let size = gpu::Extent3d {
        width: 1280,
        height: 720,
        depth_or_array_layers: 1,
    };
    let texture = |format, usage| {
        device.create_texture(&gpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let format = gpu::TextureFormat::Rgba8Unorm;
    let color = texture(
        format,
        gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::COPY_SRC,
    );
    let depth = texture(DEPTH_FORMAT, gpu::TextureUsages::RENDER_ATTACHMENT)
        .create_view(&Default::default());
    let target = color.create_view(&Default::default());
    let mut playfield_pass = PlayfieldPass::new(&device, &queue, format).unwrap();
    let mut ui_pass = super::ui::UiPass::new(&device, &queue, format).unwrap();
    let chart = arcade_aff::decode(
        b"-\ntiming(0,175,4);(450,2);(650,1);hold(800,1500,3);arc(800,1750,0.05,0.8,siso,0.3,0.8,0,none,false);arc(630,1200,0.15,0.4,s,0.3,0.7,0,none,true)[arctap(760)];",
    )
    .unwrap()
    .chart;
    let timeline = Timeline::for_aff(&chart);
    let layout = Layout::new([size.width, size.height], 1.0).unwrap();

    let mut cases: Vec<(&str, Option<std::path::PathBuf>)> = vec![("default", None)];
    if let Some(ext) = std::env::var_os("ARCADE_GAMEPLAY_SKIN_TEST") {
        cases.push(("external", Some(std::path::PathBuf::from(ext))));
    }
    let mut default_pixels = None;
    for (name, folder) in cases {
        let prefs = Preferences {
            skin_folder: folder.clone(),
            selected_side: "conflict".into(),
            ..Default::default()
        };
        let assets = SkinAssets::load(&prefs);
        playfield_pass
            .set_skin(&device, &queue, &assets, None)
            .unwrap();
        ui_pass.set_skin(&queue, &assets.ui_root);
        ui_pass.set_cover(&queue, Some(&assets.cover));

        let mut field = Playfield::default();
        field.side = assets.side;
        field.camera_rig_mix = 1.0;
        field.track.background_aspect = None;
        field.note_skin = assets.notes;
        let scene = field.prepare_preview(
            layout.viewport().unwrap(),
            None,
            Preview {
                chart: &chart,
                timeline: &timeline,
                time: ChartTimeMs(520),
                group: None,
                grid_density: 0.,
                selected: &[],
                draft: None,
                auto_judge: true,
                play_start: Some(ChartTimeMs(0)),
            },
        );
        assert!(
            scene.vertices.iter().any(|v| v.texture == Texture::HitPure),
            "{name}: expected 2D screen-space PURE judgment popup"
        );
        assert!(
            !scene.vertices.iter().any(|v| v.texture == Texture::LaneHit),
            "{name}: Affdata AUTO playback does not emit LaneHit lane beams"
        );
        let mut hud = Frame::new(None, None);
        let state = EditorHud {
            chart_loaded: true,
            chrome_opacity: 1.,
            project: true,
            playing: true,
            full_window: true,
            pressed: None,
            density: 4.,
            clock: 520,
            chart_clock: true,
            progress: 0.42,
            score: 7_845_123,
            combo: 248,
            combo_break_from: 248,
            combo_pulse: 0.35,
            combo_color: assets.combo_color,
            rate: 100,
            velocity: 150,
            offset: 0,
            bpm: 175.,
            group: "默认".into(),
            title: "Cryptarithm",
            artist: "削除",
            rating: "11",
            difficulty: Some(3),
            can_undo: false,
            can_redo: false,
            watch: false,
            auto: true,
            sort_by_type: false,
            mcp_active: false,
            has_proposal: false,
            focused: None,
            notice: None,
        };
        editor_hud(&mut hud, &layout, &state);
        playfield_pass.stage(&device, &queue, &scene);
        let draw_scene = playfield_pass.encode(&device, &target, &depth, &scene);
        let draw_ui = ui_pass.render(&device, &queue, &target, &layout, &hud);
        let pixels = read_pixels(&device, &queue, &color, [draw_scene, draw_ui]);
        if let Some(prev) = &default_pixels {
            assert!(
                &pixels != prev,
                "external skin rendered identically to default"
            );
        } else {
            default_pixels = Some(pixels.clone());
        }
        if let Some(dir) = std::env::var_os("ARCADE_UI_CAPTURE_DIR") {
            let dir = std::path::Path::new(&dir);
            std::fs::create_dir_all(dir).unwrap();
            image::save_buffer(
                dir.join(format!("preview-official-{name}.png")),
                &pixels,
                size.width,
                size.height,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        // Also capture 1024x768 (4:3) to verify aspect-ratio scaling against tablet reference.
        let size43 = gpu::Extent3d {
            width: 1024,
            height: 768,
            depth_or_array_layers: 1,
        };
        let color43 = device.create_texture(&gpu::TextureDescriptor {
            label: None,
            size: size43,
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format,
            usage: gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let depth43 = device
            .create_texture(&gpu::TextureDescriptor {
                label: None,
                size: size43,
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: gpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let target43 = color43.create_view(&Default::default());
        let layout43 = Layout::new([size43.width, size43.height], 1.0).unwrap();
        let scene43 = field.prepare_preview(
            layout43.viewport().unwrap(),
            None,
            Preview {
                chart: &chart,
                timeline: &timeline,
                time: ChartTimeMs(520),
                group: None,
                grid_density: 0.,
                selected: &[],
                draft: None,
                auto_judge: true,
                play_start: Some(ChartTimeMs(0)),
            },
        );
        let mut hud43 = Frame::new(None, None);
        editor_hud(&mut hud43, &layout43, &state);
        playfield_pass.stage(&device, &queue, &scene43);
        let draw_s43 = playfield_pass.encode(&device, &target43, &depth43, &scene43);
        let draw_u43 = ui_pass.render(&device, &queue, &target43, &layout43, &hud43);
        let pixels43 = read_pixels(&device, &queue, &color43, [draw_s43, draw_u43]);
        if let Some(dir) = std::env::var_os("ARCADE_UI_CAPTURE_DIR") {
            let dir = std::path::Path::new(&dir);
            image::save_buffer(
                dir.join(format!("preview-official-4x3-{name}.png")),
                &pixels43,
                size43.width,
                size43.height,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
    }

    // Verify 1487x720 (official spec §1.1 aspect 2.0653) in Light mode + synthetic external native skin pack.
    let synth_dir =
        std::env::temp_dir().join(format!("arcade-go-synth-skin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&synth_dir);
    std::fs::create_dir_all(synth_dir.join("img/1080")).unwrap();
    let write_solid = |rel: &str, w: u32, h: u32, rgba: [u8; 4]| {
        let mut buf = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..(w * h) {
            buf.extend_from_slice(&rgba);
        }
        image::save_buffer(synth_dir.join(rel), &buf, w, h, image::ColorType::Rgba8).unwrap();
    };
    write_solid("img/hp_base.png", 39, 487, [16, 40, 64, 220]);
    write_solid("img/hp_bar_clear.png", 39, 487, [40, 230, 190, 255]);
    write_solid("img/1080/approach_arrow.png", 64, 64, [255, 220, 90, 180]);
    write_solid("img/track_lane_hit.png", 1, 64, [90, 230, 255, 220]);
    write_solid("img/cutoff_dia_2.png", 226, 49, [40, 120, 210, 240]);
    write_solid("img/hit_pure.png", 114, 108, [90, 255, 220, 255]);

    let size_spec = gpu::Extent3d {
        width: 1487,
        height: 720,
        depth_or_array_layers: 1,
    };
    let color_spec = device.create_texture(&gpu::TextureDescriptor {
        label: None,
        size: size_spec,
        mip_level_count: 1,
        sample_count: 1,
        dimension: gpu::TextureDimension::D2,
        format,
        usage: gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let depth_spec = device
        .create_texture(&gpu::TextureDescriptor {
            label: None,
            size: size_spec,
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: gpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&Default::default());
    let target_spec = color_spec.create_view(&Default::default());
    let layout_spec = Layout::new([size_spec.width, size_spec.height], 1.0).unwrap();

    let mut light_cases: Vec<(&str, Option<std::path::PathBuf>, bool)> = vec![
        ("light-1487x720-default", None, true),
        (
            "light-1487x720-synth-native",
            Some(synth_dir.clone()),
            false,
        ),
    ];
    if let Some(ext) = std::env::var_os("ARCADE_GAMEPLAY_SKIN_TEST") {
        light_cases.push((
            "light-1487x720-external",
            Some(std::path::PathBuf::from(ext)),
            true,
        ));
    }
    let mut light_default_pixels = None;
    for (tag, folder, save_capture) in light_cases {
        let prefs = Preferences {
            skin_folder: folder,
            selected_side: "light".into(),
            ..Default::default()
        };
        let assets = SkinAssets::load(&prefs);
        playfield_pass
            .set_skin(&device, &queue, &assets, None)
            .unwrap();
        ui_pass.set_skin(&queue, &assets.ui_root);
        ui_pass.set_cover(&queue, Some(&assets.cover));

        let mut field = Playfield::default();
        field.side = assets.side;
        field.camera_rig_mix = 1.0;
        field.note_skin = assets.notes;
        let scene = field.prepare_preview(
            layout_spec.viewport().unwrap(),
            None,
            Preview {
                chart: &chart,
                timeline: &timeline,
                time: ChartTimeMs(520),
                group: None,
                grid_density: 0.,
                selected: &[],
                draft: None,
                auto_judge: true,
                play_start: Some(ChartTimeMs(0)),
            },
        );
        let mut hud = Frame::new(None, None);
        let state = EditorHud {
            chart_loaded: true,
            chrome_opacity: 1.,
            project: true,
            playing: true,
            full_window: true,
            pressed: None,
            density: 4.,
            clock: 520,
            chart_clock: true,
            progress: 0.42,
            score: 7_845_123,
            combo: 248,
            combo_break_from: 248,
            combo_pulse: 0.35,
            combo_color: assets.combo_color,
            rate: 100,
            velocity: 150,
            offset: 0,
            bpm: 175.,
            group: "默认".into(),
            title: "Arcahv",
            artist: "Feryquitous",
            rating: "10",
            difficulty: Some(2),
            can_undo: false,
            can_redo: false,
            watch: false,
            auto: true,
            sort_by_type: false,
            mcp_active: false,
            has_proposal: false,
            focused: None,
            notice: None,
        };
        editor_hud(&mut hud, &layout_spec, &state);
        playfield_pass.stage(&device, &queue, &scene);
        let draw_s = playfield_pass.encode(&device, &target_spec, &depth_spec, &scene);
        let draw_u = ui_pass.render(&device, &queue, &target_spec, &layout_spec, &hud);
        let pixels = read_pixels(&device, &queue, &color_spec, [draw_s, draw_u]);
        if let Some(prev) = &light_default_pixels {
            assert!(
                &pixels != prev,
                "synthetic external native skin rendered identically to default"
            );
        } else {
            light_default_pixels = Some(pixels.clone());
        }
        if save_capture && let Some(dir) = std::env::var_os("ARCADE_UI_CAPTURE_DIR") {
            let dir = std::path::Path::new(&dir);
            image::save_buffer(
                dir.join(format!("preview-official-{tag}.png")),
                &pixels,
                size_spec.width,
                size_spec.height,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
    }
    let _ = std::fs::remove_dir_all(&synth_dir);
}

#[test]
#[ignore = "requires Vulkan and an AFF path in ARCADE_PERF_CHART"]
fn chart_perf_and_golden_regression() {
    use arcade_presentation::playfield::SkinSide;
    use std::env;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    fn env_number<T: std::str::FromStr>(name: &str, default: T) -> T {
        match env::var(name) {
            Ok(value) => value
                .parse()
                .unwrap_or_else(|_| panic!("invalid {name}: {value:?}")),
            Err(env::VarError::NotPresent) => default,
            Err(error) => panic!("cannot read {name}: {error}"),
        }
    }

    fn print_samples(label: &str, samples: &mut [f64]) {
        let count = samples.len();
        if count == 0 {
            println!("{label} prepare_preview count=0");
            return;
        }
        samples.sort_by(f64::total_cmp);
        let percentile = |percent: usize| samples[(count * percent).div_ceil(100) - 1];
        let avg = samples.iter().sum::<f64>() / count as f64;
        println!(
            "{label} prepare_preview count={count} avg={avg:.3} p50={:.3} p95={:.3} max={:.3} ms",
            percentile(50),
            percentile(95),
            samples[count - 1],
        );
    }

    let Some(chart_path) = env::var_os("ARCADE_PERF_CHART").map(PathBuf::from) else {
        println!("Set ARCADE_PERF_CHART to an AFF file to run the performance probe.");
        return;
    };
    let bpm = env_number("ARCADE_PERF_BPM", 174.0_f32);
    assert!(
        bpm.is_finite() && bpm > 0.0,
        "ARCADE_PERF_BPM must be positive and finite"
    );
    let sweep_step = env_number("ARCADE_PERF_SWEEP_STEP_MS", 500_usize);
    assert!(sweep_step > 0, "ARCADE_PERF_SWEEP_STEP_MS must be positive");
    let golden_dir = env::var_os("ARCADE_GOLDEN_DIR").map(PathBuf::from);
    let golden_record = match env::var("ARCADE_GOLDEN_MODE").as_deref() {
        Ok("record") => Some(true),
        Ok("verify") => Some(false),
        Err(env::VarError::NotPresent) => None,
        _ => panic!("ARCADE_GOLDEN_MODE must be record or verify"),
    };
    let allowed_max_diff = env_number("ARCADE_GOLDEN_MAX_DIFF", 0_u8);
    let ms = |elapsed: Duration| elapsed.as_secs_f64() * 1_000.0;

    let instance = gpu::Instance::new(gpu::InstanceDescriptor {
        backends: gpu::Backends::VULKAN,
        ..gpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let info = adapter.get_info();
    println!(
        "adapter name={:?} backend={:?} driver={:?} driver_info={:?}",
        info.name, info.backend, info.driver, info.driver_info,
    );
    let features = adapter.features();
    for (name, feature) in [
        (
            "TEXTURE_BINDING_ARRAY",
            gpu::Features::TEXTURE_BINDING_ARRAY,
        ),
        (
            "SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING",
            gpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING,
        ),
        (
            "PARTIALLY_BOUND_BINDING_ARRAY",
            gpu::Features::PARTIALLY_BOUND_BINDING_ARRAY,
        ),
        (
            "INDIRECT_FIRST_INSTANCE",
            gpu::Features::INDIRECT_FIRST_INSTANCE,
        ),
        ("TIMESTAMP_QUERY", gpu::Features::TIMESTAMP_QUERY),
    ] {
        println!("{name}={}", features.contains(feature));
    }
    // wgpu 29 can emulate fixed-count multi-draw. Query native Vulkan support.
    // SAFETY: The guard keeps the adapter alive for this read-only query. Both
    // Vulkan handles come from the same adapter and remain owned by wgpu.
    let native_multi_draw = unsafe {
        let vulkan = adapter.as_hal::<gpu::hal::api::Vulkan>().unwrap();
        vulkan
            .shared_instance()
            .raw_instance()
            .get_physical_device_features(vulkan.raw_physical_device())
            .multi_draw_indirect
            != 0
    };
    println!("MULTI_DRAW_INDIRECT={native_multi_draw} (native Vulkan)");
    let limits = adapter.limits();
    println!(
        "max_binding_array_elements_per_shader_stage={} max_storage_buffers_per_shader_stage={}",
        limits.max_binding_array_elements_per_shader_stage,
        limits.max_storage_buffers_per_shader_stage,
    );

    let bytes = std::fs::read(&chart_path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", chart_path.display()));
    let start = Instant::now();
    let decoded = arcade_aff::decode(&bytes);
    let decode_ms = ms(start.elapsed());
    let chart = decoded
        .unwrap_or_else(|error| panic!("cannot decode {}: {error}", chart_path.display()))
        .chart;
    println!(
        "arcade_aff::decode={decode_ms:.3} ms events={} timing_groups={}",
        chart.event_count(),
        chart.timing_groups().len(),
    );
    let build_timeline = |speed, flow| {
        let start = Instant::now();
        let timeline = Timeline::new(&chart, bpm, speed);
        println!(
            "Timeline::new flow={flow} speed={speed} bpm={bpm} elapsed={:.3} ms",
            ms(start.elapsed())
        );
        timeline
    };
    let timeline_f50 = build_timeline(150, "5.0");
    let timeline_f10 = build_timeline(30, "1.0");

    let (device, queue) = pollster::block_on(super::request_playfield_device(&adapter)).unwrap();
    let size = gpu::Extent3d {
        width: 1280,
        height: 720,
        depth_or_array_layers: 1,
    };
    let texture = |format, usage| {
        device.create_texture(&gpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let format = gpu::TextureFormat::Rgba8Unorm;
    let color = texture(
        format,
        gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::COPY_SRC,
    );
    let target = color.create_view(&Default::default());
    let depth = texture(DEPTH_FORMAT, gpu::TextureUsages::RENDER_ATTACHMENT)
        .create_view(&Default::default());
    let mut pass = PlayfieldPass::new(&device, &queue, format).unwrap();
    let (mut note_skin, background_aspect) =
        if let Some(path) = env::var_os("ARCADE_GAMEPLAY_SKIN_TEST") {
            let assets = SkinAssets::load(&Preferences {
                skin_folder: Some(PathBuf::from(path)),
                selected_side: "conflict".into(),
                ..Default::default()
            });
            let aspect = pass.set_skin(&device, &queue, &assets, None).unwrap();
            (assets.notes, aspect)
        } else {
            (Default::default(), None)
        };
    let new_field = |editor_view| {
        let mut field = Playfield::default();
        field.side = SkinSide::Conflict;
        field.editor_view = editor_view;
        field.camera_rig_mix = if editor_view { 0.0 } else { 1.0 };
        field.track.background_aspect = background_aspect;
        field
    };
    let viewport = Viewport::new([0, 0], [size.width, size.height]).unwrap();
    let play_preview = Preview {
        chart: &chart,
        timeline: &timeline_f50,
        time: ChartTimeMs(0),
        group: None,
        grid_density: 0.0,
        selected: &[],
        draft: None,
        auto_judge: true,
        play_start: Some(ChartTimeMs(0)),
    };
    let edit_preview = Preview {
        grid_density: 4.0,
        play_start: None,
        ..play_preview
    };
    let slow_preview = Preview {
        timeline: &timeline_f10,
        ..play_preview
    };
    let cases: [(_, _, _, &[i64]); 3] = [
        (
            "play_f50",
            false,
            play_preview,
            &[0, 72_500, 94_500, 102_500, 136_250, 163_000, 166_500],
        ),
        ("edit_f50", true, edit_preview, &[72_500, 166_500]),
        ("play_f10", false, slow_preview, &[72_500, 163_000]),
    ];
    for (case, editor_view, preview, times) in cases {
        for &time in times {
            let mut field = new_field(editor_view);
            field.note_skin = std::mem::take(&mut note_skin);
            if !editor_view && std::env::var_os("ARCADE_PERF_CPU_TRACES").is_none() {
                field.set_static_trace_capacity(super::trace_gpu::TraceGpu::capacity(&device));
            }
            let start = Instant::now();
            let frame = field.prepare_preview(
                viewport,
                None,
                Preview {
                    time: ChartTimeMs(time),
                    ..preview
                },
            );
            let prepare_ms = ms(start.elapsed());
            let start = Instant::now();
            pass.stage(&device, &queue, &frame);
            let stage_ms = ms(start.elapsed());
            let (gpu_vertices, mesh_bytes) = pass.staged_mesh_size();
            let start = Instant::now();
            let draw = pass.encode(&device, &target, &depth, &frame);
            let encode_ms = ms(start.elapsed());
            println!(
                "{case} time={time} prepare_preview={prepare_ms:.3} ms stage={stage_ms:.3} ms encode={encode_ms:.3} ms vertices={} gpu_vertices={gpu_vertices} mesh_bytes={mesh_bytes} draw_calls={}",
                frame.vertices.len(),
                pass.last_draw_calls(),
            );
            if let Some(traces) = frame.static_traces {
                println!(
                    "{case} time={time} gpu_traces={} gpu_buckets={}",
                    traces.data.traces.len(),
                    1 + traces.arc_body_splits.len()
                );
            }
            note_skin = field.note_skin;
            let Some(dir) = &golden_dir else {
                queue.submit([draw]);
                continue;
            };
            let path = dir.join(format!("golden_{case}_{time}.png"));
            let record = golden_record.unwrap_or_else(|| !path.try_exists().unwrap());
            let pixels = read_pixels(&device, &queue, &color, [draw]);
            if record {
                std::fs::create_dir_all(dir).unwrap();
                image::save_buffer(
                    &path,
                    &pixels,
                    size.width,
                    size.height,
                    image::ColorType::Rgba8,
                )
                .unwrap_or_else(|error| panic!("cannot save {}: {error}", path.display()));
                println!("recorded {}", path.display());
            } else {
                let expected = image::open(&path)
                    .unwrap_or_else(|error| panic!("cannot open {}: {error}", path.display()))
                    .to_rgba8();
                assert_eq!(
                    expected.dimensions(),
                    (size.width, size.height),
                    "{} dimensions",
                    path.display()
                );
                let mut max_diff = 0;
                let mut changed_pixels = 0;
                for (actual, expected) in pixels
                    .chunks_exact(4)
                    .zip(expected.as_raw().chunks_exact(4))
                {
                    let pixel_diff = actual
                        .iter()
                        .zip(expected)
                        .map(|(&a, &b)| a.abs_diff(b))
                        .max()
                        .unwrap();
                    max_diff = max_diff.max(pixel_diff);
                    changed_pixels += u32::from(pixel_diff != 0);
                }
                let diff_pct =
                    100.0 * f64::from(changed_pixels) / f64::from(size.width * size.height);
                println!("{case} time={time} max_diff={max_diff} diff_pct={diff_pct:.6}%");
                assert!(
                    max_diff <= allowed_max_diff,
                    "{} max_diff={max_diff} exceeds {allowed_max_diff}",
                    path.display()
                );
                if allowed_max_diff > 0 {
                    assert!(
                        diff_pct < 0.05,
                        "{} diff_pct={diff_pct:.6}% reaches 0.05%",
                        path.display()
                    );
                }
            }
        }
    }

    let mut field = new_field(false);
    field.note_skin = note_skin;
    if env::var_os("ARCADE_PERF_CPU_TRACES").is_none() {
        field.set_static_trace_capacity(super::trace_gpu::TraceGpu::capacity(&device));
    }
    let budget = Duration::from_secs(15);
    let sweep_start = Instant::now();
    let mut sample = |times: &mut dyn Iterator<Item = i64>| {
        let mut samples = Vec::new();
        for time in times {
            if sweep_start.elapsed() >= budget {
                break;
            }
            let start = Instant::now();
            let frame = field.prepare_preview(
                viewport,
                None,
                Preview {
                    time: ChartTimeMs(time),
                    ..play_preview
                },
            );
            samples.push(ms(start.elapsed()));
            std::hint::black_box(frame);
        }
        samples
    };
    let mut sequential = sample(&mut (0..=176_500).step_by(sweep_step));
    // Fixed non-monotonic jumps keep the seek workload repeatable across runs.
    let mut seeks = sample(
        &mut [
            141_250, 8_000, 169_000, 61_500, 104_000, 2_500, 155_750, 38_500, 90_250, 0,
        ]
        .into_iter(),
    );
    if sequential.len() < 176_500 / sweep_step + 1 || seeks.len() < 10 {
        println!(
            "CPU sampling reached 15 s after {} frames",
            sequential.len() + seeks.len()
        );
    }
    print_samples("play_f50 sequential", &mut sequential);
    print_samples("play_f50 seek", &mut seeks);

    let playback_start = Instant::now();
    let end = timeline_f50.end().0;
    let step = 16;
    println!("play_f50 Arc state sweep end={end} ms step={step} ms");
    let mut peak_states = 0;
    for round in 0..10 {
        let mut round_peak = 0;
        for time in (0..=end)
            .step_by(step)
            .chain((end % step as i64 != 0).then_some(end))
        {
            let frame = field.render_preview(
                viewport,
                None,
                Preview {
                    time: ChartTimeMs(time),
                    ..play_preview
                },
                playback_start + Duration::from_millis((round * (end + step as i64) + time) as u64),
            );
            std::hint::black_box(frame);
            round_peak = round_peak.max(field.arc_visual_state_count());
        }
        peak_states = peak_states.max(round_peak);
        println!(
            "play_f50 loop={} peak_arc_states={round_peak} final_arc_states={}",
            round + 1,
            field.arc_visual_state_count()
        );
    }
    assert!(
        peak_states < 128,
        "retained {peak_states} Arc visual states"
    );
}

#[test]
#[ignore = "requires Vulkan and measures release frame preparation"]
fn synthetic_300k_trace_gpu_stress() {
    use arcade_chart::{
        ArcCurve, ArcLineType, ArcSpec, Chart, EventKind, Timing, TimingGroupAttributes,
    };
    use std::time::Instant;

    let mut chart = Chart::default();
    for group_index in 0..100 {
        let gold = group_index % 2 == 0;
        let attributes = if gold {
            "noinput_tracecolf4b942"
        } else {
            "noinput"
        };
        let group = chart.push_timing_group(TimingGroupAttributes::from_text(attributes));
        chart.push_group_event(
            group,
            EventKind::Timing(Timing {
                timing: ChartTimeMs(0),
                bpm: 174.0,
                beats_per_line: 4.0,
            }),
        );
        for index in 0..3000 {
            let start = 100_100 + i64::from(index) * 17 + i64::from(group_index);
            let x = f32::from((index % 80) as u8) / 80.0;
            let y = f32::from((group_index % 40) as u8) / 40.0;
            chart.push_group_arc(
                group,
                ArcSpec {
                    timing: ChartTimeMs(start),
                    end_timing: ChartTimeMs(start + 24),
                    start_position: [x, y],
                    end_position: [x + 0.03, y + 0.05],
                    curve: ArcCurve::S,
                    color: 0,
                    effect: "none".into(),
                    line_type: ArcLineType::Void,
                    smoothness: None,
                },
                [],
            );
        }
    }
    let timeline = Timeline::new(&chart, 174.0, 150);
    assert_eq!(timeline.render_index().static_traces.traces.len(), 300_000);
    let instance = gpu::Instance::new(gpu::InstanceDescriptor {
        backends: gpu::Backends::VULKAN,
        ..gpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    println!("stress adapter={:?}", adapter.get_info());
    let (device, queue) = pollster::block_on(super::request_playfield_device(&adapter)).unwrap();
    let size = gpu::Extent3d {
        width: 1280,
        height: 720,
        depth_or_array_layers: 1,
    };
    let texture = |format, usage| {
        device.create_texture(&gpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let format = gpu::TextureFormat::Rgba8Unorm;
    let color = texture(
        format,
        gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::COPY_SRC,
    );
    let target = color.create_view(&Default::default());
    let depth = texture(DEPTH_FORMAT, gpu::TextureUsages::RENDER_ATTACHMENT)
        .create_view(&Default::default());
    let viewport = Viewport::new([0, 0], [size.width, size.height]).unwrap();
    let mut pass = PlayfieldPass::new(&device, &queue, format).unwrap();
    let mut field = Playfield::default();
    field.camera_rig_mix = 1.0;
    field.set_static_trace_capacity(super::trace_gpu::TraceGpu::capacity(&device));
    let preview = Preview {
        chart: &chart,
        timeline: &timeline,
        group: None,
        grid_density: 0.0,
        selected: &[],
        draft: None,
        auto_judge: false,
        play_start: Some(ChartTimeMs(0)),
        time: ChartTimeMs(100_000),
    };
    let prepare = |field: &mut Playfield, time, pass: &mut PlayfieldPass| {
        let start = Instant::now();
        let frame = field.prepare_preview(viewport, None, Preview { time, ..preview });
        assert!(
            frame.static_traces.is_some(),
            "300,000 traces must use the GPU path"
        );
        let after_prepare = Instant::now();
        pass.stage(&device, &queue, &frame);
        let after_stage = Instant::now();
        let commands = pass.encode(&device, &target, &depth, &frame);
        let after_encode = Instant::now();
        let ms = |duration: std::time::Duration| duration.as_secs_f64() * 1000.0;
        let times = [
            ms(after_prepare - start),
            ms(after_stage - after_prepare),
            ms(after_encode - after_stage),
            ms(after_encode - start),
        ];
        (commands, times)
    };
    let (warmup, cold) = prepare(&mut field, preview.time, &mut pass);
    read_pixels(&device, &queue, &color, [warmup]);
    println!(
        "stress cold prepare={:.3} stage={:.3} encode={:.3} total={:.3} ms (includes static upload)",
        cold[0], cold[1], cold[2], cold[3]
    );
    let mut totals = Vec::new();
    for index in 0..100 {
        let (commands, times) = prepare(&mut field, ChartTimeMs(100_001 + index), &mut pass);
        let submit = Instant::now();
        let submission = queue.submit([commands]);
        device
            .poll(gpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(10)),
            })
            .unwrap();
        println!(
            "stress frame={index} prepare={:.3} stage={:.3} encode={:.3} total={:.3} ms submit_to_complete={:.3} ms draw_calls={}",
            times[0],
            times[1],
            times[2],
            times[3],
            submit.elapsed().as_secs_f64() * 1000.0,
            pass.last_draw_calls()
        );
        totals.push(times[3]);
    }
    totals.sort_by(f64::total_cmp);
    let p95 = totals[(totals.len() * 95).div_ceil(100) - 1];
    println!(
        "stress steady frames={} p50={:.3} p95={p95:.3} max={:.3} ms",
        totals.len(),
        totals[49],
        totals[99]
    );
    assert!(p95 < 4.167, "300k CPU frame p95 exceeds 240 FPS budget");
    let mut frame = field.prepare_preview(viewport, None, preview);
    pass.stage(&device, &queue, &frame);
    let draw = pass.encode(&device, &target, &depth, &frame);
    let pixels = read_pixels(&device, &queue, &color, [draw]);
    let draw_calls = pass.last_draw_calls();
    // Keep the camera, timeline, track and CPU mesh identical in the control.
    assert!(frame.static_traces.take().is_some());
    let blank = pass.encode(&device, &target, &depth, &frame);
    let blank_pixels = read_pixels(&device, &queue, &color, [blank]);
    let blank_draw_calls = pass.last_draw_calls();
    assert!(draw_calls > blank_draw_calls);
    let changed = pixels
        .chunks_exact(4)
        .zip(blank_pixels.chunks_exact(4))
        .filter(|(trace, blank)| trace != blank)
        .count();
    println!(
        "stress rendered {changed} changed pixels at {}x{} draw_calls={draw_calls} control_draw_calls={blank_draw_calls}",
        size.width, size.height
    );
    assert!(
        changed > 1000,
        "visible traces must reach the Vulkan render target"
    );
}
