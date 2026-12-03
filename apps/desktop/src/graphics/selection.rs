use wgpu as gpu;

pub const MASK_FORMAT: gpu::TextureFormat = gpu::TextureFormat::R8Unorm;

pub struct SelectionPass {
    composite: gpu::RenderPipeline,
    mask: Option<Mask>,
}

struct Mask {
    view: gpu::TextureView,
    binding: gpu::BindGroup,
}

impl SelectionPass {
    pub fn new(device: &gpu::Device, format: gpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(gpu::include_wgsl!("selection.wgsl"));
        let composite = device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
            label: Some("Selection composite"),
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
                targets: &[Some(gpu::ColorTargetState {
                    format,
                    blend: Some(gpu::BlendState::ALPHA_BLENDING),
                    write_mask: gpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            composite,
            mask: None,
        }
    }

    pub fn resize(&mut self, device: &gpu::Device, size: gpu::Extent3d) {
        if self
            .mask
            .as_ref()
            .is_some_and(|mask| mask.view.texture().size() == size)
        {
            return;
        }
        let view = device
            .create_texture(&gpu::TextureDescriptor {
                label: Some("Selected note alpha"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                format: MASK_FORMAT,
                usage: gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let binding = device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("Selection mask binding"),
            layout: &self.composite.get_bind_group_layout(0),
            entries: &[gpu::BindGroupEntry {
                binding: 0,
                resource: gpu::BindingResource::TextureView(&view),
            }],
        });
        self.mask = Some(Mask { view, binding });
    }

    pub fn begin_mask<'a>(&self, encoder: &'a mut gpu::CommandEncoder) -> gpu::RenderPass<'a> {
        let mask = self
            .mask
            .as_ref()
            .expect("resize before rendering the selection mask");
        encoder.begin_render_pass(&gpu::RenderPassDescriptor {
            label: Some("Selected note mask"),
            color_attachments: &[Some(attach(
                &mask.view,
                gpu::LoadOp::Clear(gpu::Color::TRANSPARENT),
            ))],
            ..Default::default()
        })
    }

    pub fn compose(
        &self,
        encoder: &mut gpu::CommandEncoder,
        target: &gpu::TextureView,
        viewport: arcade_presentation::playfield::Viewport,
    ) {
        let mask = self
            .mask
            .as_ref()
            .expect("render the selection mask before composition");
        let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
            label: Some("Selection outline"),
            color_attachments: &[Some(attach(target, gpu::LoadOp::Load))],
            ..Default::default()
        });
        pass.set_pipeline(&self.composite);
        let [x, y] = viewport.origin();
        let [width, height] = viewport.size();
        pass.set_scissor_rect(x, y, width, height);
        pass.set_bind_group(0, &mask.binding, &[]);
        pass.draw(0..3, 0..1);
    }
}

fn attach(
    view: &gpu::TextureView,
    load: gpu::LoadOp<gpu::Color>,
) -> gpu::RenderPassColorAttachment<'_> {
    gpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: gpu::Operations {
            load,
            store: gpu::StoreOp::Store,
        },
    }
}
