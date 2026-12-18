//! The background is drawn in the existing playfield pass. The video pipeline
//! is created only when the first decoded frame arrives and survives skin swaps.
use super::playfield::{DrawMode, binding, create_pipeline};
use crate::project::video::{FrameLayout, VideoFrame};
use wgpu as gpu;

pub(super) struct VideoPass {
    pub pipeline: gpu::RenderPipeline,
    layout: gpu::BindGroupLayout,
    planes: Option<Planes>,
    // Keep full-resolution bindings alive while the slider uses a thumbnail.
    preview: Option<Planes>,
    showing_preview: bool,
}

struct Planes {
    format: FrameLayout,
    textures: [gpu::Texture; 3],
    group: gpu::BindGroup,
}

impl VideoPass {
    pub fn new(
        device: &gpu::Device,
        camera: &gpu::BindGroupLayout,
        format: gpu::TextureFormat,
    ) -> Self {
        let frag = gpu::ShaderStages::FRAGMENT;
        let plane = |slot| {
            binding(
                slot,
                frag,
                gpu::BindingType::Texture {
                    sample_type: gpu::TextureSampleType::Float { filterable: true },
                    view_dimension: gpu::TextureViewDimension::D2,
                    multisampled: false,
                },
            )
        };
        let layout = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("Video YUV planes"),
            entries: &[
                plane(0),
                plane(1),
                plane(2),
                binding(
                    3,
                    frag,
                    gpu::BindingType::Sampler(gpu::SamplerBindingType::Filtering),
                ),
                binding(
                    4,
                    frag,
                    gpu::BindingType::Buffer {
                        ty: gpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&gpu::PipelineLayoutDescriptor {
            label: Some("Video background layout"),
            bind_group_layouts: &[Some(camera), Some(&layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(gpu::include_wgsl!("video.wgsl"));
        let pipeline = create_pipeline(device, &pipeline_layout, &shader, format, DrawMode::Video);
        Self {
            pipeline,
            layout,
            planes: None,
            preview: None,
            showing_preview: false,
        }
    }

    pub fn binding(&self) -> &gpu::BindGroup {
        let active = if self.showing_preview {
            &self.preview
        } else {
            &self.planes
        };
        &active.as_ref().expect("video frame uploaded").group
    }

    pub fn upload(&mut self, device: &gpu::Device, queue: &gpu::Queue, frame: &VideoFrame) {
        self.showing_preview = frame.preview;
        let active = if frame.preview {
            &mut self.preview
        } else {
            &mut self.planes
        };
        if active.as_ref().is_none_or(|p| p.format != frame.layout) {
            *active = Some(Planes::new(device, queue, &self.layout, frame.layout));
        }
        let mut bytes = frame.pixels.as_slice();
        for texture in &active.as_ref().unwrap().textures {
            let size = texture.size();
            let (plane, rest) = bytes.split_at((size.width * size.height) as usize);
            queue.write_texture(
                texture.as_image_copy(),
                plane,
                gpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(size.width),
                    rows_per_image: Some(size.height),
                },
                size,
            );
            bytes = rest;
        }
    }
}

impl Planes {
    fn new(
        device: &gpu::Device,
        queue: &gpu::Queue,
        layout: &gpu::BindGroupLayout,
        format: FrameLayout,
    ) -> Self {
        let textures = [format.size, format.chroma, format.chroma].map(|[width, height]| {
            device.create_texture(&gpu::TextureDescriptor {
                label: Some("Video plane"),
                size: gpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                format: gpu::TextureFormat::R8Unorm,
                usage: gpu::TextureUsages::TEXTURE_BINDING | gpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        });
        let views = textures
            .each_ref()
            .map(|t| t.create_view(&Default::default()));
        let sampler = device.create_sampler(&gpu::SamplerDescriptor {
            mag_filter: gpu::FilterMode::Linear,
            min_filter: gpu::FilterMode::Linear,
            ..Default::default()
        });
        let constants = conversion(format);
        let uniform = device.create_buffer(&gpu::BufferDescriptor {
            label: Some("Video color and orientation"),
            size: size_of_val(&constants) as u64,
            usage: gpu::BufferUsages::COPY_DST | gpu::BufferUsages::UNIFORM,
            mapped_at_creation: false,
        });
        queue.write_buffer(&uniform, 0, bytemuck::bytes_of(&constants));
        let plane = |i: usize| gpu::BindGroupEntry {
            binding: i as u32,
            resource: gpu::BindingResource::TextureView(&views[i]),
        };
        let group = device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("Video background"),
            layout,
            entries: &[
                plane(0),
                plane(1),
                plane(2),
                gpu::BindGroupEntry {
                    binding: 3,
                    resource: gpu::BindingResource::Sampler(&sampler),
                },
                gpu::BindGroupEntry {
                    binding: 4,
                    resource: uniform.as_entire_binding(),
                },
            ],
        });
        Self {
            textures,
            group,
            format,
        }
    }
}

fn conversion(format: FrameLayout) -> [[f32; 4]; 5] {
    let (kr, kb) = match format.matrix {
        709 => (0.2126, 0.0722),
        2020 => (0.2627, 0.0593),
        _ => (0.299, 0.114),
    };
    let kg = 1. - kr - kb;
    let (y, c, black) = if format.full {
        (1., 1., 0.)
    } else {
        (255. / 219., 255. / 224., 16. / 255.)
    };
    let red = 2. * (1. - kr) * c;
    let blue = 2. * (1. - kb) * c;
    let [w, h] = format.size;
    let [u, v] = format.chroma;
    // AVChromaLocation left/top/bottom sit half a luma texel from centre.
    let dx = if w > u && matches!(format.chroma_location, 1 | 3 | 5) {
        0.25 / u as f32
    } else {
        0.
    };
    let dy = if h == v {
        0.
    } else {
        match format.chroma_location {
            3 | 4 => 0.25 / v as f32,
            5 | 6 => -0.25 / v as f32,
            _ => 0.,
        }
    };
    [
        [y, 0., red, black],
        [y, -kb * blue / kg, -kr * red / kg, format.turns as f32],
        [y, blue, 0., 0.],
        [dx, dy, 0., 0.],
        [
            w as f32 / (u * w.div_ceil(u)) as f32,
            h as f32 / (v * h.div_ceil(v)) as f32,
            0.,
            0.,
        ],
    ]
}

#[test]
#[ignore = "requires Vulkan and packaging/media/fixtures.py"]
fn renders_video_on_vulkan() {
    use crate::project::video::{VideoPlayer, VideoStatus};
    use arco_presentation::playfield::{Playfield, Texture, VideoBackgroundStyle, Viewport};
    use std::time::{Duration, Instant};
    let mut player = VideoPlayer::new();
    let path = std::path::PathBuf::from(std::env::var_os("ARCO_VIDEO_FIXTURES").unwrap())
        .join("红 色.mp4");
    let start = Instant::now();
    loop {
        if player.sync(Some(path.clone()), 0, 0, false, false, None) {
            break;
        }
        assert!(
            !matches!(player.status(), VideoStatus::Error(_))
                && start.elapsed() < Duration::from_secs(3),
            "{:?}",
            player.status()
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    let video = player.current_frame().unwrap().clone();
    player.set_scrubbing(true);
    let start = Instant::now();
    while !player.sync(Some(path.clone()), 400, 0, false, false, None) {
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(1));
    }
    let thumb = player.current_frame().unwrap();
    assert!(thumb.preview);
    let instance = gpu::Instance::new(gpu::InstanceDescriptor {
        backends: gpu::Backends::VULKAN,
        ..gpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapters = pollster::block_on(instance.enumerate_adapters(gpu::Backends::VULKAN));
    let mut tested = 0;
    for adapter in adapters {
        if !adapter
            .features()
            .contains(gpu::Features::TEXTURE_BINDING_ARRAY)
        {
            continue;
        }
        let (device, queue) =
            pollster::block_on(super::request_playfield_device(&adapter)).unwrap();
        tested += 1;
        let format = gpu::TextureFormat::Rgba8Unorm;
        let mut pass = super::PlayfieldPass::new(&device, &queue, format).unwrap();
        let mut field = Playfield::default();
        let extent = gpu::Extent3d {
            width: 1280,
            height: 720,
            depth_or_array_layers: 1,
        };
        let target = |fmt, usage| {
            device.create_texture(&gpu::TextureDescriptor {
                label: None,
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                format: fmt,
                usage,
                view_formats: &[],
            })
        };
        let color = target(
            format,
            gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::COPY_SRC,
        );
        let depth = target(super::DEPTH_FORMAT, gpu::TextureUsages::RENDER_ATTACHMENT);
        let buffer = device.create_buffer(&gpu::BufferDescriptor {
            label: None,
            size: 256,
            usage: gpu::BufferUsages::COPY_DST | gpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        for (source, darken, red) in [(&video, 0., 254u8), (thumb, 0., 254), (&video, 0.5, 127u8)] {
            pass.set_video_frame(&device, &queue, Some(source));
            field.track.video_background = Some(VideoBackgroundStyle {
                aspect: video.aspect,
                opacity: 1.,
                darken,
            });
            let mut frame = field.prepare_frame(Viewport::new([0, 0], [1280, 720]).unwrap(), None);
            let at = frame
                .vertices
                .iter()
                .position(|v| v.texture == Texture::VideoBackground)
                .unwrap();
            frame.vertices = &frame.vertices[..at + if darken > 0. { 12 } else { 6 }];
            pass.stage(&device, &queue, &frame);
            let mut encoder = device.create_command_encoder(&Default::default());
            pass.encode_into(
                &mut encoder,
                &device,
                &color.create_view(&Default::default()),
                &depth.create_view(&Default::default()),
                &frame,
            );
            encoder.copy_texture_to_buffer(
                gpu::TexelCopyTextureInfo {
                    origin: gpu::Origin3d {
                        x: 320,
                        y: 180,
                        z: 0,
                    },
                    ..color.as_image_copy()
                },
                gpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: Default::default(),
                },
                gpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
            queue.submit([encoder.finish()]);
            buffer.map_async(gpu::MapMode::Read, .., |result| result.unwrap());
            device.poll(gpu::PollType::wait_indefinitely()).unwrap();
            {
                let data = buffer.get_mapped_range(..);
                eprintln!(
                    "{} darken={darken} RGBA={:?}",
                    adapter.get_info().name,
                    &data[..4]
                );
                assert!(data[0].abs_diff(red) <= 2 && data[1] <= 2 && data[2] <= 2);
            }
            buffer.unmap();
        }
        // Include the real decoder, mailbox, texture writes and playfield pass.
        // Wait for each distinct PTS here only to measure throughput without skips.
        let path = path.with_file_name("bench.mp4");
        let mut playback = VideoPlayer::new();
        let mut uploads = Vec::new();
        let started = Instant::now();
        let color = color.create_view(&Default::default());
        let depth = depth.create_view(&Default::default());
        for n in 0..300_i64 {
            let t = (n * 1000 + 59) / 60;
            let wait = Instant::now();
            while !playback.sync(Some(path.clone()), t, 0, false, true, None) {
                assert!(
                    wait.elapsed() < Duration::from_secs(3),
                    "frame {n}: {:?}",
                    playback.status()
                );
                std::thread::yield_now();
            }
            let frame = playback.current_frame().unwrap();
            assert_eq!(frame.pts_us, (n * 1_000_000 + 30) / 60);
            let now = Instant::now();
            pass.set_video_frame(&device, &queue, Some(frame));
            if n > 0 {
                uploads.push(now.elapsed().as_secs_f64() * 1e3);
            }
            let scene = field.prepare_frame(Viewport::new([0, 0], [1280, 720]).unwrap(), None);
            pass.stage(&device, &queue, &scene);
            let mut encoder = device.create_command_encoder(&Default::default());
            pass.encode_into(&mut encoder, &device, &color, &depth, &scene);
            queue.submit([encoder.finish()]);
        }
        device.poll(gpu::PollType::wait_indefinitely()).unwrap();
        uploads.sort_by(f64::total_cmp);
        eprintln!(
            "{} 300 frames 1080p60 -> 1280x720 elapsed={:?} upload p50={:.3}ms p95={:.3}ms",
            adapter.get_info().name,
            started.elapsed(),
            uploads[149],
            uploads[284]
        );
    }
    assert!(tested > 0);
}
