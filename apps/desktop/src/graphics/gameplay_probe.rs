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
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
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
    let chart = arcade_aff::decode(b"-\ntiming(0,100,4);(650,1);hold(800,1500,3);flick(580,0.9,0.55,1,0);arc(800,1750,0.05,0.8,siso,0.3,0.8,0,none,false);arc(630,1200,0.15,0.4,s,0.3,0.7,0,none,true)[arctap(760)];").unwrap().chart;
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
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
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
