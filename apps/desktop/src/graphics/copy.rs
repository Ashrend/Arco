use wgpu as gpu;

/// The playfield scene of the last rendered frame. Keeping it lets an unchanged scene be copied
/// into the next frame instead of being drawn and filtered again.
pub(super) struct SceneCopy {
    pub view: gpu::TextureView,
    pipeline: gpu::RenderPipeline,
    binding: gpu::BindGroup,
}

impl SceneCopy {
    pub fn new(device: &gpu::Device, config: &gpu::SurfaceConfiguration) -> Self {
        let shader = device.create_shader_module(gpu::include_wgsl!("copy.wgsl"));
        let pipeline = device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
            label: Some("Scene copy"),
            layout: None,
            vertex: gpu::VertexState {
                module: &shader,
                entry_point: Some("vertex_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: gpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: gpu::MultisampleState::default(),
            fragment: Some(gpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment_main"),
                compilation_options: Default::default(),
                targets: &[Some(gpu::ColorTargetState {
                    format: config.format,
                    blend: None,
                    write_mask: gpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let view = device
            .create_texture(&gpu::TextureDescriptor {
                label: Some("Cached playfield scene"),
                size: gpu::Extent3d {
                    width: config.width,
                    height: config.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                format: config.format,
                usage: gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let binding = device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("Scene copy binding"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[gpu::BindGroupEntry {
                binding: 0,
                resource: gpu::BindingResource::TextureView(&view),
            }],
        });
        Self {
            view,
            pipeline,
            binding,
        }
    }

    /// Copy the cached scene into `target` texel for texel.
    #[cfg(test)]
    #[allow(dead_code)]
    pub fn blit(&self, device: &gpu::Device, target: &gpu::TextureView) -> gpu::CommandBuffer {
        let mut encoder = device.create_command_encoder(&gpu::CommandEncoderDescriptor {
            label: Some("Scene copy encoder"),
        });
        self.encode_into(&mut encoder, target);
        encoder.finish()
    }

    pub(super) fn encode_into(&self, encoder: &mut gpu::CommandEncoder, target: &gpu::TextureView) {
        let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
            label: Some("Scene copy"),
            color_attachments: &[Some(gpu::RenderPassColorAttachment {
                view: target,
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
        pass.set_bind_group(0, &self.binding, &[]);
        pass.draw(0..3, 0..1);
    }
}
