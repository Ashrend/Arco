use arcade_playback::spectrum::{BINS, MAGMA};
use arcade_presentation::playfield::{
    SPECTRUM_BLOCK_ROWS, SpectrumSpan, SpectrumStyle, TrackSpectrum, spectrum_block,
};
use wgpu as gpu;

type Vertex = [f32; 5];
const ATTRIBUTES: [gpu::VertexAttribute; 2] =
    gpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2];

pub(super) struct SpectrumPass {
    pipeline: gpu::RenderPipeline,
    texture_layout: gpu::BindGroupLayout,
    style_group: gpu::BindGroup,
    style_buffer: gpu::Buffer,
    style: Option<SpectrumStyle>,
    blocks: Vec<gpu::BindGroup>,
    generation: Option<u64>,
    vertices: gpu::Buffer,
    staging: Vec<Vertex>,
    spans: Vec<SpectrumSpan>,
    width: f32,
}

impl SpectrumPass {
    pub fn new(
        device: &gpu::Device,
        queue: &gpu::Queue,
        color_format: gpu::TextureFormat,
        camera: &gpu::BindGroupLayout,
    ) -> Self {
        let texture_binding = |binding| gpu::BindGroupLayoutEntry {
            binding,
            visibility: gpu::ShaderStages::FRAGMENT,
            ty: gpu::BindingType::Texture {
                sample_type: gpu::TextureSampleType::Float { filterable: true },
                view_dimension: gpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let texture_layout = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("Spectrum block layout"),
            entries: &[texture_binding(0)],
        });
        let style_layout = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("Spectrum style layout"),
            entries: &[
                gpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: gpu::ShaderStages::FRAGMENT,
                    ty: gpu::BindingType::Buffer {
                        ty: gpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                gpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: gpu::ShaderStages::FRAGMENT,
                    ty: gpu::BindingType::Sampler(gpu::SamplerBindingType::Filtering),
                    count: None,
                },
                texture_binding(2),
            ],
        });
        let palette = upload(
            device,
            queue,
            gpu::TextureFormat::Rgba8Unorm,
            [256, 1],
            256 * 4,
            bytemuck::cast_slice(&MAGMA),
        );
        let sampler = device.create_sampler(&gpu::SamplerDescriptor {
            label: Some("Spectrum linear sampling"),
            mag_filter: gpu::FilterMode::Linear,
            min_filter: gpu::FilterMode::Linear,
            ..Default::default()
        });
        let style_buffer = device.create_buffer(&gpu::BufferDescriptor {
            label: Some("Spectrum uniforms"),
            size: 16,
            usage: gpu::BufferUsages::UNIFORM | gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let style_group = device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("Spectrum style"),
            layout: &style_layout,
            entries: &[
                gpu::BindGroupEntry {
                    binding: 0,
                    resource: style_buffer.as_entire_binding(),
                },
                gpu::BindGroupEntry {
                    binding: 1,
                    resource: gpu::BindingResource::Sampler(&sampler),
                },
                gpu::BindGroupEntry {
                    binding: 2,
                    resource: gpu::BindingResource::TextureView(&palette),
                },
            ],
        });
        let layout = device.create_pipeline_layout(&gpu::PipelineLayoutDescriptor {
            label: Some("Spectrum pipeline layout"),
            bind_group_layouts: &[Some(camera), Some(&style_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(gpu::include_wgsl!("spectrum.wgsl"));
        let pipeline = device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
            label: Some("Track spectrogram"),
            layout: Some(&layout),
            vertex: gpu::VertexState {
                module: &shader,
                entry_point: Some("vertex_main"),
                compilation_options: Default::default(),
                buffers: &[gpu::VertexBufferLayout {
                    array_stride: size_of::<Vertex>() as u64,
                    step_mode: gpu::VertexStepMode::Vertex,
                    attributes: &ATTRIBUTES,
                }],
            },
            primitive: Default::default(),
            depth_stencil: Some(gpu::DepthStencilState {
                format: super::playfield::DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(gpu::CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(gpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment_main"),
                compilation_options: Default::default(),
                targets: &[Some(gpu::ColorTargetState {
                    format: color_format,
                    blend: Some(gpu::BlendState::ALPHA_BLENDING),
                    write_mask: gpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            pipeline,
            texture_layout,
            style_group,
            style_buffer,
            style: None,
            blocks: Vec::new(),
            generation: None,
            vertices: vertex_buffer(device, 6 * size_of::<Vertex>()),
            spans: Vec::new(),
            staging: Vec::new(),
            width: 0.,
        }
    }

    pub fn stage(
        &mut self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        layer: Option<&TrackSpectrum<'_>>,
    ) -> bool {
        let Some(layer) = layer else {
            return false;
        };
        if self.generation != Some(layer.generation) {
            self.blocks.clear();
            let levels = layer.data.levels();
            let mut tile = Vec::with_capacity((SPECTRUM_BLOCK_ROWS + 2) * BINS);
            for index in 0..levels.len().div_ceil(SPECTRUM_BLOCK_ROWS) {
                let rows = spectrum_block(levels, index, &mut tile);
                let texture = upload(
                    device,
                    queue,
                    gpu::TextureFormat::R8Unorm,
                    [BINS as u32, rows],
                    BINS as u32,
                    &tile,
                );
                self.blocks
                    .push(device.create_bind_group(&gpu::BindGroupDescriptor {
                        label: Some("Spectrum block"),
                        layout: &self.texture_layout,
                        entries: &[gpu::BindGroupEntry {
                            binding: 0,
                            resource: gpu::BindingResource::TextureView(&texture),
                        }],
                    }));
            }
            self.generation = Some(layer.generation);
        }
        if self.style != Some(layer.style) {
            let SpectrumStyle {
                floor_db,
                gain_db,
                opacity,
                centered,
            } = layer.style;
            let values = [floor_db, gain_db, opacity, f32::from(u8::from(centered))];
            queue.write_buffer(&self.style_buffer, 0, bytemuck::bytes_of(&values));
            self.style = Some(layer.style);
        }
        if self.spans == layer.spans && self.width == layer.half_width {
            return false;
        }
        self.width = layer.half_width;
        self.spans.clear();
        self.spans.extend_from_slice(layer.spans);
        self.staging.clear();
        for span in layer.spans {
            let [a, b] = span.z;
            let [s, t] = span.v;
            let x = self.width;
            let corners = [
                [-x, 0., a, 0., s],
                [-x, 0., b, 0., t],
                [x, 0., b, 1., t],
                [x, 0., a, 1., s],
            ];
            self.staging.extend([0, 1, 2, 0, 2, 3].map(|i| corners[i]));
        }
        let bytes = bytemuck::cast_slice(&self.staging);
        if bytes.len() as u64 > self.vertices.size() {
            self.vertices = vertex_buffer(device, bytes.len().next_power_of_two());
        }
        if !bytes.is_empty() {
            queue.write_buffer(&self.vertices, 0, bytes);
        }
        true
    }

    pub fn draw(&self, pass: &mut gpu::RenderPass<'_>, camera: &gpu::BindGroup) {
        if self.spans.is_empty() {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(1, &self.style_group, &[]);
        pass.set_vertex_buffer(0, self.vertices.slice(..));
        for (index, span) in self.spans.iter().enumerate() {
            pass.set_bind_group(2, &self.blocks[span.block], &[]);
            let start = index as u32 * 6;
            pass.draw(start..start + 6, 0..1);
        }
    }
}

fn vertex_buffer(device: &gpu::Device, size: usize) -> gpu::Buffer {
    device.create_buffer(&gpu::BufferDescriptor {
        label: Some("Spectrum track strips"),
        size: size as u64,
        usage: gpu::BufferUsages::VERTEX | gpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn upload(
    device: &gpu::Device,
    queue: &gpu::Queue,
    format: gpu::TextureFormat,
    size: [u32; 2],
    bytes_per_row: u32,
    bytes: &[u8],
) -> gpu::TextureView {
    let size = gpu::Extent3d {
        width: size[0],
        height: size[1],
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&gpu::TextureDescriptor {
        label: Some("Spectrum texture"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: gpu::TextureDimension::D2,
        format,
        usage: gpu::TextureUsages::TEXTURE_BINDING | gpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        texture.as_image_copy(),
        bytes,
        gpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(bytes_per_row),
            rows_per_image: Some(size.height),
        },
        size,
    );
    texture.create_view(&Default::default())
}
