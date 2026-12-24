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
