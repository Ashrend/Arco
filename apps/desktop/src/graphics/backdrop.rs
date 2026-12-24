use wgpu as gpu;

/// Downsample to one eighth resolution and reconstruct the half-resolution backdrop.
pub(super) struct BackdropBlur {
    pub view: gpu::TextureView,
    quarter: gpu::TextureView,
    eighth: gpu::TextureView,
    down: gpu::RenderPipeline,
    up: gpu::RenderPipeline,
    bindings: [gpu::BindGroup; 4],
    pub valid: bool,
}

impl BackdropBlur {
    pub fn new(device: &gpu::Device, size: [u32; 2], source: &gpu::TextureView) -> Self {
        let format = gpu::TextureFormat::Rgba8Unorm;
        let texture = |divisor| {
            device
                .create_texture(&gpu::TextureDescriptor {
                    label: Some("Desktop backdrop"),
                    size: gpu::Extent3d {
                        width: size[0].div_ceil(divisor),
                        height: size[1].div_ceil(divisor),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: gpu::TextureDimension::D2,
                    format,
                    usage: gpu::TextureUsages::RENDER_ATTACHMENT
                        | gpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let view = texture(2);
        let quarter = texture(4);
        let eighth = texture(8);
        let shader = device.create_shader_module(gpu::include_wgsl!("backdrop.wgsl"));
        let layout = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("Backdrop input"),
            entries: &[
                gpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: gpu::ShaderStages::FRAGMENT,
                    count: None,
                    ty: gpu::BindingType::Texture {
                        sample_type: gpu::TextureSampleType::Float { filterable: true },
                        view_dimension: gpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                },
                gpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: gpu::ShaderStages::FRAGMENT,
                    count: None,
                    ty: gpu::BindingType::Sampler(gpu::SamplerBindingType::Filtering),
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&gpu::PipelineLayoutDescriptor {
            label: Some("Backdrop pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |entry| {
            device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
                label: Some("Backdrop filter"),
                layout: Some(&pipeline_layout),
                vertex: gpu::VertexState {
                    module: &shader,
                    entry_point: Some("vertex_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(gpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(format.into())],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let sampler = device.create_sampler(&gpu::SamplerDescriptor {
            mag_filter: gpu::FilterMode::Linear,
            min_filter: gpu::FilterMode::Linear,
            ..Default::default()
        });
        let binding = |source| {
            device.create_bind_group(&gpu::BindGroupDescriptor {
                label: Some("Backdrop source"),
                layout: &layout,
                entries: &[
                    gpu::BindGroupEntry {
                        binding: 0,
                        resource: gpu::BindingResource::TextureView(source),
                    },
                    gpu::BindGroupEntry {
                        binding: 1,
                        resource: gpu::BindingResource::Sampler(&sampler),
                    },
                ],
            })
        };
        let bindings = [
            binding(source),
            binding(&view),
            binding(&quarter),
            binding(&eighth),
        ];
        Self {
            view,
            quarter,
            eighth,
            down: pipeline("downsample"),
            up: pipeline("upsample"),
            bindings,
            valid: false,
        }
    }

    pub fn update(&mut self, encoder: &mut gpu::CommandEncoder) {
        for (target, pipeline, source) in [
            (&self.view, &self.down, 0),
            (&self.quarter, &self.down, 1),
            (&self.eighth, &self.down, 2),
            (&self.quarter, &self.up, 3),
            (&self.view, &self.up, 2),
        ] {
            let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                label: Some("Backdrop filter"),
                color_attachments: &[Some(gpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: gpu::Operations {
                        load: gpu::LoadOp::Clear(gpu::Color::TRANSPARENT),
                        store: gpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &self.bindings[source], &[]);
            pass.draw(0..3, 0..1);
        }
        self.valid = true;
    }
}
