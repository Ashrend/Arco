use gpu::util::DeviceExt;
use wgpu as gpu;

pub(super) struct SceneFilter {
    pub input: gpu::TextureView,
    pipeline: gpu::RenderPipeline,
    resources: gpu::BindGroup,
}
impl SceneFilter {
    pub fn new(
        device: &gpu::Device,
        config: &gpu::SurfaceConfiguration,
        aa: bool,
        sharpen: bool,
    ) -> Self {
        let shader = device.create_shader_module(gpu::include_wgsl!("filter.wgsl"));
        let pipeline = device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
            label: Some("Viewport edge and sharpening filters"),
            layout: None,
            vertex: gpu::VertexState {
                module: &shader,
                entry_point: Some("vertex_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(gpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment_main"),
                compilation_options: Default::default(),
                targets: &[Some(config.format.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let input = device
            .create_texture(&gpu::TextureDescriptor {
                label: Some("Unfiltered playfield"),
                size: gpu::Extent3d {
                    width: config.width,
                    height: config.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                format: config.format,
                usage: gpu::TextureUsages::TEXTURE_BINDING | gpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let options = device.create_buffer_init(&gpu::util::BufferInitDescriptor {
            label: Some("Video preferences"),
            contents: bytemuck::cast_slice(&[u32::from(aa), u32::from(sharpen), 0, 0]),
            usage: gpu::BufferUsages::UNIFORM,
        });
        let resources = device.create_bind_group(&gpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                gpu::BindGroupEntry {
                    binding: 0,
                    resource: gpu::BindingResource::TextureView(&input),
                },
                gpu::BindGroupEntry {
                    binding: 1,
                    resource: options.as_entire_binding(),
                },
            ],
        });
        Self {
            input,
            pipeline,
            resources,
        }
    }
    #[cfg(test)]
    #[allow(dead_code)]
    pub fn render(&self, device: &gpu::Device, output: &gpu::TextureView) -> gpu::CommandBuffer {
        let mut encoder = device.create_command_encoder(&Default::default());
        self.encode_into(&mut encoder, output);
        encoder.finish()
    }

    pub(super) fn encode_into(&self, encoder: &mut gpu::CommandEncoder, output: &gpu::TextureView) {
        let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
            label: Some("Viewport filtering"),
            color_attachments: &[Some(gpu::RenderPassColorAttachment {
                view: output,
                depth_slice: None,
                resolve_target: None,
                ops: gpu::Operations {
                    load: gpu::LoadOp::Clear(gpu::Color::BLACK),
                    store: gpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.resources, &[]);
        pass.draw(0..3, 0..1);
    }
}
