use std::io;

use arcade_presentation::playfield::{GuideAxis, PlayfieldFrame, Texture, Vertex};
use wgpu as gpu;

use super::{selection::SelectionPass, skin::Skin, spectrum::SpectrumPass};

pub const DEPTH_FORMAT: gpu::TextureFormat = gpu::TextureFormat::Depth32Float;

type GpuVertex = [f32; 12];
const VERTEX_ATTRIBUTES: [gpu::VertexAttribute; 4] =
    gpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4, 2 => Float32x2, 3 => Float32x3];

pub struct PlayfieldPass {
    pipeline: gpu::RenderPipeline,
    depth_write_pipeline: gpu::RenderPipeline,
    additive_pipeline: gpu::RenderPipeline,
    tap_effect_pipeline: gpu::RenderPipeline,
    long_effect_pipeline: gpu::RenderPipeline,
    camera_group: gpu::BindGroup,
    camera_buffer: gpu::Buffer,
    vertex_buffer: gpu::Buffer,
    staging: Vec<GpuVertex>,
    /// Geometry and camera the GPU buffers currently hold, so an unchanged scene is not sent
    /// again.
    sent: Vec<Vertex>,
    camera: [[f32; 4]; 5],
    skin: Skin,
    skin_layout: gpu::BindGroupLayout,
    selection: SelectionPass,
    mask_pipeline: gpu::RenderPipeline,
    spectrum: SpectrumPass,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DrawMode {
    Transparent,
    DepthWrite,
    Additive,
    TapEffect,
    LongEffect,
    SelectionMask,
}

impl DrawMode {
    fn for_texture(texture: Texture) -> Self {
        match texture {
            Texture::ArcTap(_) | Texture::SfxArcTap(..) => Self::DepthWrite,
            Texture::LaneHit | Texture::ApproachArrow => Self::Additive,
            Texture::ParticleNote
            | Texture::ParticleSfxTap
            | Texture::HitPure
            | Texture::HitFar
            | Texture::HitLost => Self::TapEffect,
            Texture::ParticleArc => Self::LongEffect,
            _ => Self::Transparent,
        }
    }

    fn blend(self) -> Option<gpu::BlendState> {
        match self {
            Self::SelectionMask => None,
            // Additive glow (SrcAlpha + One) for lane hit flashes, approach arrows, and long VFX.
            Self::Additive | Self::LongEffect => Some(gpu::BlendState {
                color: gpu::BlendComponent {
                    src_factor: gpu::BlendFactor::SrcAlpha,
                    dst_factor: gpu::BlendFactor::One,
                    operation: gpu::BlendOperation::Add,
                },
                alpha: gpu::BlendComponent {
                    src_factor: gpu::BlendFactor::One,
                    dst_factor: gpu::BlendFactor::One,
                    operation: gpu::BlendOperation::Add,
                },
            }),
            _ => Some(gpu::BlendState::ALPHA_BLENDING),
        }
    }
}

impl PlayfieldPass {
    pub fn new(
        device: &gpu::Device,
        queue: &gpu::Queue,
        color_format: gpu::TextureFormat,
    ) -> io::Result<Self> {
        let camera_layout = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("Playfield camera layout"),
            entries: &[binding(
                0,
                gpu::ShaderStages::VERTEX,
                gpu::BindingType::Buffer {
                    ty: gpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            )],
        });
        let skin_layout = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("Playfield skin layout"),
            entries: &[
                binding(
                    0,
                    gpu::ShaderStages::FRAGMENT,
                    gpu::BindingType::Texture {
                        sample_type: gpu::TextureSampleType::Float { filterable: true },
                        view_dimension: gpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                binding(
                    1,
                    gpu::ShaderStages::FRAGMENT,
                    gpu::BindingType::Sampler(gpu::SamplerBindingType::Filtering),
                ),
            ],
        });
        let layout = device.create_pipeline_layout(&gpu::PipelineLayoutDescriptor {
            label: Some("Playfield pipeline layout"),
            bind_group_layouts: &[Some(&camera_layout), Some(&skin_layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(gpu::include_wgsl!("playfield.wgsl"));
        let pipeline = create_pipeline(
            device,
            &layout,
            &shader,
            color_format,
            DrawMode::Transparent,
        );
        let depth_write_pipeline =
            create_pipeline(device, &layout, &shader, color_format, DrawMode::DepthWrite);
        let additive_pipeline =
            create_pipeline(device, &layout, &shader, color_format, DrawMode::Additive);
        let tap_effect_pipeline =
            create_pipeline(device, &layout, &shader, color_format, DrawMode::TapEffect);
        let long_effect_pipeline =
            create_pipeline(device, &layout, &shader, color_format, DrawMode::LongEffect);
        let mask_pipeline = create_pipeline(
            device,
            &layout,
            &shader,
            super::selection::MASK_FORMAT,
            DrawMode::SelectionMask,
        );
        let camera_buffer = device.create_buffer(&gpu::BufferDescriptor {
            label: Some("Playfield camera"),
            size: size_of::<[[f32; 4]; 5]>() as u64,
            usage: gpu::BufferUsages::UNIFORM | gpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let camera_group = device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("Playfield camera bindings"),
            layout: &camera_layout,
            entries: &[gpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            }],
        });
        let skin = Skin::load(device, queue, &skin_layout)?;
        Ok(Self {
            pipeline,
            depth_write_pipeline,
            additive_pipeline,
            tap_effect_pipeline,
            long_effect_pipeline,
            camera_group,
            camera_buffer,
            vertex_buffer: create_vertex_buffer(device, (64 * size_of::<GpuVertex>()) as u64),
            staging: Vec::new(),
            sent: Vec::new(),
            camera: [[0.; 4]; 5],
            skin,
            skin_layout,
            selection: SelectionPass::new(device, color_format),
            mask_pipeline,
            spectrum: SpectrumPass::new(device, queue, color_format, &camera_layout),
        })
    }

    pub fn set_skin(
        &mut self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        assets: &crate::project::SkinAssets,
        cover: Option<&std::path::Path>,
    ) -> io::Result<Option<f32>> {
        let skin = Skin::with_assets(device, queue, &self.skin_layout, Some(assets), cover)?;
        Ok(self.install_skin(skin))
    }

    pub(super) fn skin_layout(&self) -> &gpu::BindGroupLayout {
        &self.skin_layout
    }

    pub(super) fn install_skin(&mut self, skin: Skin) -> Option<f32> {
        self.skin = skin;
        self.skin.background_aspect
    }

    /// Draw the staged geometry into the target.
    pub fn encode(
        &mut self,
        device: &gpu::Device,
        target: &gpu::TextureView,
        depth: &gpu::TextureView,
        frame: &PlayfieldFrame<'_>,
    ) -> gpu::CommandBuffer {
        let mut encoder = device.create_command_encoder(&gpu::CommandEncoderDescriptor {
            label: Some("Playfield encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                label: Some("Playfield 3D pass"),
                color_attachments: &[Some(gpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: gpu::Operations {
                        load: gpu::LoadOp::Clear(gpu::Color {
                            r: 0.008,
                            g: 0.012,
                            b: 0.019,
                            a: 1.0,
                        }),
                        store: gpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(gpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(gpu::Operations {
                        load: gpu::LoadOp::Clear(1.0),
                        store: gpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            let backdrop_count = frame
                .vertices
                .iter()
                .take_while(|v| {
                    matches!(
                        v.texture,
                        Texture::Background(_) | Texture::BackgroundDarken
                    )
                })
                .count();
            let (backdrop, scene) = frame.vertices.split_at(backdrop_count);
            if !backdrop.is_empty() {
                set_viewport(&mut pass, frame.viewport.backdrop());
                self.draw_geometry(&mut pass, backdrop, 0, false);
            }
            set_viewport(&mut pass, frame.viewport);
            if let Some(layer) = &frame.spectrum {
                let (surface, foreground) = scene.split_at(layer.after_surface - backdrop_count);
                self.draw_geometry(&mut pass, surface, backdrop_count as u32, false);
                self.spectrum.draw(&mut pass, &self.camera_group);
                pass.set_pipeline(&self.pipeline);
                self.draw_geometry(&mut pass, foreground, layer.after_surface as u32, false);
            } else {
                self.draw_geometry(&mut pass, scene, backdrop_count as u32, false);
            }
        }
        if frame.vertices.iter().any(|vertex| vertex.selected) {
            self.selection.resize(device, target.texture().size());
            {
                let mut mask = self.selection.begin_mask(&mut encoder);
                mask.set_pipeline(&self.mask_pipeline);
                set_viewport(&mut mask, frame.viewport);
                self.draw_geometry(&mut mask, frame.vertices, 0, true);
            }
            self.selection.compose(&mut encoder, target, frame.viewport);
        }
        encoder.finish()
    }

    fn draw_geometry(
        &self,
        pass: &mut gpu::RenderPass<'_>,
        vertices: &[Vertex],
        mut start: u32,
        only_selected: bool,
    ) {
        pass.set_bind_group(0, &self.camera_group, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        let mut mode = if only_selected {
            DrawMode::SelectionMask
        } else {
            DrawMode::Transparent
        };
        for batch in vertices
            .chunk_by(|a, b| a.texture == b.texture && (!only_selected || a.selected == b.selected))
        {
            let end = start + batch.len() as u32;
            if !only_selected || batch[0].selected {
                let texture = batch[0].texture;
                if !only_selected {
                    let next = DrawMode::for_texture(texture);
                    if next != mode {
                        pass.set_pipeline(match next {
                            DrawMode::Transparent => &self.pipeline,
                            DrawMode::DepthWrite => &self.depth_write_pipeline,
                            DrawMode::Additive => &self.additive_pipeline,
                            DrawMode::TapEffect => &self.tap_effect_pipeline,
                            DrawMode::LongEffect => &self.long_effect_pipeline,
                            DrawMode::SelectionMask => &self.mask_pipeline,
                        });
                        mode = next;
                    }
                }
                pass.set_bind_group(1, self.skin.binding(texture), &[]);
                pass.draw(start..end, 0..1);
            }
            start = end;
        }
    }

    /// Upload the geometry and camera when they changed; returns whether the GPU inputs moved.
    pub fn stage(
        &mut self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        frame: &PlayfieldFrame<'_>,
    ) -> bool {
        let mut changed = false;
        if frame.vertices != self.sent.as_slice() {
            self.staging.clear();
            self.staging.extend(frame.vertices.iter().map(|vertex| {
                let [x, y, z] = vertex.position;
                let [red, green, blue, alpha] = vertex.color;
                let [u, v] = vertex.uv;
                let kind = if vertex.screen_space {
                    1.
                } else {
                    match vertex.guide.axis {
                        GuideAxis::None => 0.,
                        GuideAxis::Lane => 2.,
                        GuideAxis::Beat => 3.,
                        GuideAxis::WallLane => 4.,
                        GuideAxis::WallBeat => 5.,
                    }
                };
                [
                    x,
                    y,
                    z,
                    red,
                    green,
                    blue,
                    alpha,
                    u,
                    v,
                    kind,
                    vertex.guide.offset,
                    vertex.guide.minimum,
                ]
            }));
            let vertices: &[u8] = bytemuck::cast_slice(&self.staging);
            if vertices.len() as u64 > self.vertex_buffer.size() {
                self.vertex_buffer =
                    create_vertex_buffer(device, vertices.len().next_power_of_two() as u64);
            }
            if !vertices.is_empty() {
                queue.write_buffer(&self.vertex_buffer, 0, vertices);
            }
            self.sent.clear();
            self.sent.extend_from_slice(frame.vertices);
            changed = true;
        }
        let [width, height] = frame.viewport.size();
        let [x, y, z, w] = frame.view_projection;
        let camera = [x, y, z, w, [width as f32, height as f32, 0., 0.]];
        if camera != self.camera {
            queue.write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&camera));
            self.camera = camera;
            changed = true;
        }
        self.spectrum.stage(device, queue, frame.spectrum.as_ref()) || changed
    }
}

fn set_viewport(
    pass: &mut gpu::RenderPass<'_>,
    viewport: arcade_presentation::playfield::Viewport,
) {
    let [x, y] = viewport.origin();
    let [width, height] = viewport.size();
    pass.set_viewport(x as f32, y as f32, width as f32, height as f32, 0., 1.);
}

fn create_pipeline(
    device: &gpu::Device,
    layout: &gpu::PipelineLayout,
    shader: &gpu::ShaderModule,
    color_format: gpu::TextureFormat,
    mode: DrawMode,
) -> gpu::RenderPipeline {
    device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
        label: Some("Playfield pipeline"),
        layout: Some(layout),
        vertex: gpu::VertexState {
            module: shader,
            entry_point: Some("vertex_main"),
            compilation_options: Default::default(),
            buffers: &[gpu::VertexBufferLayout {
                array_stride: size_of::<GpuVertex>() as u64,
                step_mode: gpu::VertexStepMode::Vertex,
                attributes: &VERTEX_ATTRIBUTES,
            }],
        },
        primitive: gpu::PrimitiveState::default(),
        depth_stencil: (mode != DrawMode::SelectionMask).then_some(gpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(mode == DrawMode::DepthWrite),
            depth_compare: Some(match mode {
                DrawMode::TapEffect | DrawMode::LongEffect => gpu::CompareFunction::Always,
                _ => gpu::CompareFunction::LessEqual,
            }),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: gpu::MultisampleState::default(),
        fragment: Some(gpu::FragmentState {
            module: shader,
            entry_point: Some(match mode {
                DrawMode::SelectionMask => "fragment_mask",
                DrawMode::LongEffect => "fragment_long_effect",
                _ => "fragment_main",
            }),
            compilation_options: Default::default(),
            targets: &[Some(gpu::ColorTargetState {
                format: color_format,
                blend: mode.blend(),
                write_mask: gpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn binding(
    binding: u32,
    visibility: gpu::ShaderStages,
    ty: gpu::BindingType,
) -> gpu::BindGroupLayoutEntry {
    gpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty,
        count: None,
    }
}

fn create_vertex_buffer(device: &gpu::Device, size: u64) -> gpu::Buffer {
    device.create_buffer(&gpu::BufferDescriptor {
        label: Some("Playfield vertices"),
        size,
        usage: gpu::BufferUsages::VERTEX | gpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
