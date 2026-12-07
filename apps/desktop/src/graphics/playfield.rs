use std::{
    hash::{Hash, Hasher},
    io,
    num::NonZeroU32,
    ops::Range,
};

use arcade_presentation::playfield::{GuideAxis, PlayfieldFrame, SkinSide, Texture, Vertex};
use rustc_hash::FxHasher;
use wgpu as gpu;

use super::{
    RING_SLOTS,
    selection::SelectionPass,
    skin::{Skin, TEXTURE_COUNT, texture_info},
    spectrum::SpectrumPass,
    trace_gpu::{HEAD_DRAW, TraceGpu},
};

pub const DEPTH_FORMAT: gpu::TextureFormat = gpu::TextureFormat::Depth32Float;

#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct GpuVertex {
    attributes: [f32; 12],
    tex_info: u32,
}
const VERTEX_ATTRIBUTES: [gpu::VertexAttribute; 5] = gpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4, 2 => Float32x2, 3 => Float32x3, 4 => Uint32];

pub struct PlayfieldPass {
    pipeline: gpu::RenderPipeline,
    depth_write_pipeline: gpu::RenderPipeline,
    additive_pipeline: gpu::RenderPipeline,
    tap_effect_pipeline: gpu::RenderPipeline,
    tap_effect_conflict_pipeline: gpu::RenderPipeline,
    popup_pipeline: gpu::RenderPipeline,
    long_effect_pipeline: gpu::RenderPipeline,
    camera_group: gpu::BindGroup,
    camera_buffer: gpu::Buffer,
    vertex_buffers: [gpu::Buffer; RING_SLOTS],
    index_buffers: [gpu::Buffer; RING_SLOTS],
    slot: usize,
    staging: Vec<GpuVertex>,
    indices: Vec<u32>,
    geometry_fingerprint: Option<(usize, u64)>,
    has_selection: bool,
    last_draw_calls: usize,
    camera: [[f32; 4]; 5],
    skin: Skin,
    skin_layout: gpu::BindGroupLayout,
    selection: SelectionPass,
    mask_pipeline: gpu::RenderPipeline,
    spectrum: SpectrumPass,
    traces: Option<TraceGpu>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DrawMode {
    Transparent,
    DepthWrite,
    Additive,
    TapEffect,
    TapEffectConflict,
    Popup,
    LongEffect,
    SelectionMask,
}

impl DrawMode {
    fn for_texture(texture: Texture, side: SkinSide) -> Self {
        match texture {
            Texture::ArcTap(_) | Texture::SfxArcTap(..) => Self::DepthWrite,
            Texture::ApproachArrow => Self::Additive,
            Texture::ParticleNote | Texture::ParticleSfxTap => match side {
                SkinSide::Conflict => Self::TapEffectConflict,
                SkinSide::Light => Self::TapEffect,
            },
            Texture::HitPure | Texture::HitFar | Texture::HitLost => Self::Popup,
            Texture::ParticleArc => Self::LongEffect,
            _ => Self::Transparent,
        }
    }

    fn blend(self) -> Option<gpu::BlendState> {
        match self {
            Self::SelectionMask => None,
            // Affdata `ArcTapNoteEffectComponent.SetConflictBlend(true)`:
            // `_SrcFactor = DstAlpha (7)`, `_DstFactor = OneMinusSrcAlpha (10)` (Unity BlendMode).
            Self::TapEffectConflict => Some(gpu::BlendState {
                color: gpu::BlendComponent {
                    src_factor: gpu::BlendFactor::DstAlpha,
                    dst_factor: gpu::BlendFactor::OneMinusSrcAlpha,
                    operation: gpu::BlendOperation::Add,
                },
                alpha: gpu::BlendComponent {
                    src_factor: gpu::BlendFactor::DstAlpha,
                    dst_factor: gpu::BlendFactor::OneMinusSrcAlpha,
                    operation: gpu::BlendOperation::Add,
                },
            }),
            // Additive glow (SrcAlpha + One) for approach arrows and long VFX.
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
                gpu::BindGroupLayoutEntry {
                    count: NonZeroU32::new(TEXTURE_COUNT),
                    ..binding(
                        0,
                        gpu::ShaderStages::FRAGMENT,
                        gpu::BindingType::Texture {
                            sample_type: gpu::TextureSampleType::Float { filterable: true },
                            view_dimension: gpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                    )
                },
                binding(
                    1,
                    gpu::ShaderStages::FRAGMENT,
                    gpu::BindingType::Sampler(gpu::SamplerBindingType::Filtering),
                ),
                binding(
                    2,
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
        let tap_effect_conflict_pipeline = create_pipeline(
            device,
            &layout,
            &shader,
            color_format,
            DrawMode::TapEffectConflict,
        );
        let popup_pipeline =
            create_pipeline(device, &layout, &shader, color_format, DrawMode::Popup);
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
        let traces = TraceGpu::new(device, &camera_layout, &skin_layout, color_format);
        let skin = Skin::load(device, queue, &skin_layout)?;
        Ok(Self {
            pipeline,
            depth_write_pipeline,
            additive_pipeline,
            tap_effect_pipeline,
            tap_effect_conflict_pipeline,
            popup_pipeline,
            long_effect_pipeline,
            camera_group,
            camera_buffer,
            vertex_buffers: std::array::from_fn(|_| {
                mesh_buffer(
                    device,
                    64 * size_of::<GpuVertex>() as u64,
                    gpu::BufferUsages::VERTEX,
                )
            }),
            index_buffers: std::array::from_fn(|_| {
                mesh_buffer(
                    device,
                    64 * size_of::<u32>() as u64,
                    gpu::BufferUsages::INDEX,
                )
            }),
            slot: RING_SLOTS - 1,
            staging: Vec::new(),
            indices: Vec::new(),
            geometry_fingerprint: None,
            has_selection: false,
            last_draw_calls: 0,
            camera: [[0.; 4]; 5],
            skin,
            skin_layout,
            selection: SelectionPass::new(device, color_format),
            mask_pipeline,
            spectrum: SpectrumPass::new(device, queue, color_format, &camera_layout),
            traces,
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
    #[cfg(test)]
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
        self.encode_into(&mut encoder, device, target, depth, frame);
        encoder.finish()
    }

    pub(super) fn encode_into(
        &mut self,
        encoder: &mut gpu::CommandEncoder,
        device: &gpu::Device,
        target: &gpu::TextureView,
        depth: &gpu::TextureView,
        frame: &PlayfieldFrame<'_>,
    ) {
        self.last_draw_calls = 0;
        if let Some(traces) = &frame.static_traces {
            self.traces.as_ref().unwrap().compute(encoder, traces);
        }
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
            self.bind_geometry(&mut pass);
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
                self.last_draw_calls +=
                    self.draw_geometry(&mut pass, backdrop, 0, frame.side, false);
            }
            set_viewport(&mut pass, frame.viewport);
            if let Some(layer) = &frame.spectrum {
                let (surface, foreground) = scene.split_at(layer.after_surface - backdrop_count);
                self.last_draw_calls += self.draw_geometry(
                    &mut pass,
                    surface,
                    backdrop_count as u32,
                    frame.side,
                    false,
                );
                self.spectrum.draw(&mut pass, &self.camera_group);
                self.bind_geometry(&mut pass);
                self.last_draw_calls +=
                    self.draw_foreground(&mut pass, foreground, layer.after_surface, frame);
            } else {
                self.last_draw_calls +=
                    self.draw_foreground(&mut pass, scene, backdrop_count, frame);
            }
        }
        if self.has_selection {
            self.selection.resize(device, target.texture().size());
            {
                let mut mask = self.selection.begin_mask(encoder);
                self.bind_geometry(&mut mask);
                set_viewport(&mut mask, frame.viewport);
                self.last_draw_calls +=
                    self.draw_geometry(&mut mask, frame.vertices, 0, frame.side, true);
            }
            self.selection.compose(encoder, target, frame.viewport);
        }
    }

    fn draw_foreground(
        &self,
        pass: &mut gpu::RenderPass<'_>,
        vertices: &[Vertex],
        start: usize,
        frame: &PlayfieldFrame<'_>,
    ) -> usize {
        let Some(traces) = frame.static_traces else {
            return self.draw_geometry(pass, vertices, start as u32, frame.side, false);
        };
        let gpu = self.traces.as_ref().unwrap();
        let mut cursor = start;
        let mut calls = 0;
        let mut draw_until = |pass: &mut gpu::RenderPass<'_>, vertex, slot| {
            calls += self.draw_geometry(
                pass,
                &frame.vertices[cursor..vertex],
                cursor as u32,
                frame.side,
                false,
            );
            gpu.draw(pass, slot);
            calls += 1;
            cursor = vertex;
        };
        draw_until(pass, traces.layers.shadow, 0);
        for (bucket, split) in traces.arc_body_splits.iter().enumerate() {
            draw_until(pass, split.vertex, 1 + bucket);
        }
        draw_until(
            pass,
            traces.layers.body_end,
            1 + traces.arc_body_splits.len(),
        );
        draw_until(pass, traces.layers.head, HEAD_DRAW);
        calls
            + self.draw_geometry(
                pass,
                &frame.vertices[cursor..],
                cursor as u32,
                frame.side,
                false,
            )
    }

    fn bind_geometry(&self, pass: &mut gpu::RenderPass<'_>) {
        pass.set_bind_group(0, &self.camera_group, &[]);
        pass.set_bind_group(1, &self.skin.binding, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffers[self.slot].slice(..));
        pass.set_index_buffer(
            self.index_buffers[self.slot].slice(..),
            gpu::IndexFormat::Uint32,
        );
    }

    fn draw_geometry(
        &self,
        pass: &mut gpu::RenderPass<'_>,
        vertices: &[Vertex],
        start: u32,
        side: SkinSide,
        only_selected: bool,
    ) -> usize {
        let mut draw_calls = 0;
        let mut current_mode = None;
        for (mode, range) in draw_batches(vertices, start, side, only_selected) {
            if current_mode != Some(mode) {
                pass.set_pipeline(match mode {
                    DrawMode::Transparent => &self.pipeline,
                    DrawMode::DepthWrite => &self.depth_write_pipeline,
                    DrawMode::Additive => &self.additive_pipeline,
                    DrawMode::TapEffect => &self.tap_effect_pipeline,
                    DrawMode::TapEffectConflict => &self.tap_effect_conflict_pipeline,
                    DrawMode::Popup => &self.popup_pipeline,
                    DrawMode::LongEffect => &self.long_effect_pipeline,
                    DrawMode::SelectionMask => &self.mask_pipeline,
                });
                current_mode = Some(mode);
            }
            pass.draw_indexed(range, 0, 0..1);
            draw_calls += 1;
        }
        draw_calls
    }

    #[cfg(test)]
    pub(super) fn last_draw_calls(&self) -> usize {
        self.last_draw_calls
    }

    #[cfg(test)]
    pub(super) fn staged_mesh_size(&self) -> (usize, usize) {
        (
            self.staging.len(),
            self.staging.len() * size_of::<GpuVertex>() + self.indices.len() * size_of::<u32>(),
        )
    }

    /// Upload the geometry and camera when they changed; returns whether the GPU inputs moved.
    pub fn stage(
        &mut self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        frame: &PlayfieldFrame<'_>,
    ) -> bool {
        let mut hash = FxHasher::default();
        frame.side.hash(&mut hash);
        frame
            .spectrum
            .as_ref()
            .map(|layer| layer.after_surface)
            .hash(&mut hash);
        self.staging.clear();
        self.indices.clear();
        self.has_selection = false;
        self.indices.reserve(frame.vertices.len());
        let mut pack = |vertex: &Vertex| {
            vertex.selected.hash(&mut hash);
            self.has_selection |= vertex.selected;
            pack_vertex(vertex)
        };
        let mut remaining = frame.vertices;
        while let [a, b, c, next @ ..] = remaining {
            let first = self.staging.len() as u32;
            if let [d, e, f, rest @ ..] = next
                && a == d
                && c == e
            {
                // Match the diagonal, winding and primitive order of Material::quad.
                self.staging.extend([a, b, c, f].map(&mut pack));
                self.indices
                    .extend([first, first + 1, first + 2, first, first + 2, first + 3]);
                remaining = rest;
            } else {
                self.staging.extend([a, b, c].map(&mut pack));
                self.indices.extend([first, first + 1, first + 2]);
                remaining = next;
            }
        }
        // Keep the original offsets even for a directly constructed incomplete triangle.
        for vertex in remaining {
            self.indices.push(self.staging.len() as u32);
            self.staging.push(pack(vertex));
        }
        let vertices: &[u8] = bytemuck::cast_slice(&self.staging);
        let indices: &[u8] = bytemuck::cast_slice(&self.indices);
        hash.write(vertices);
        hash.write(indices);
        let fingerprint = (frame.vertices.len(), hash.finish());
        let mut changed = self.geometry_fingerprint != Some(fingerprint);
        if changed {
            self.slot = (self.slot + 1) % RING_SLOTS;
            upload_mesh(
                device,
                queue,
                &mut self.vertex_buffers[self.slot],
                vertices,
                gpu::BufferUsages::VERTEX,
            );
            upload_mesh(
                device,
                queue,
                &mut self.index_buffers[self.slot],
                indices,
                gpu::BufferUsages::INDEX,
            );
            self.geometry_fingerprint = Some(fingerprint);
        }
        let [width, height] = frame.viewport.size();
        let [x, y, z, w] = frame.view_projection;
        let camera = [x, y, z, w, [width as f32, height as f32, 0., 0.]];
        if camera != self.camera {
            queue.write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&camera));
            self.camera = camera;
            changed = true;
        }
        if let Some(gpu) = &mut self.traces {
            changed |= gpu.stage(device, queue, frame.static_traces.as_ref());
        }
        self.spectrum.stage(device, queue, frame.spectrum.as_ref()) || changed
    }
}

fn pack_vertex(vertex: &Vertex) -> GpuVertex {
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
    GpuVertex {
        attributes: [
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
        ],
        tex_info: texture_info(vertex.texture),
    }
}

fn draw_batches(
    vertices: &[Vertex],
    mut start: u32,
    side: SkinSide,
    only_selected: bool,
) -> impl Iterator<Item = (DrawMode, Range<u32>)> {
    let mode = move |vertex: &Vertex| {
        if only_selected {
            vertex.selected.then_some(DrawMode::SelectionMask)
        } else {
            Some(DrawMode::for_texture(vertex.texture, side))
        }
    };
    vertices
        .chunk_by(move |a, b| mode(a) == mode(b))
        .filter_map(move |batch| {
            let end = start + batch.len() as u32;
            let range = start..end;
            start = end;
            mode(&batch[0]).map(|mode| (mode, range))
        })
}

fn upload_mesh(
    device: &gpu::Device,
    queue: &gpu::Queue,
    buffer: &mut gpu::Buffer,
    bytes: &[u8],
    usage: gpu::BufferUsages,
) {
    if bytes.len() as u64 > buffer.size() {
        *buffer = mesh_buffer(device, bytes.len().next_power_of_two() as u64, usage);
    }
    if !bytes.is_empty() {
        queue.write_buffer(buffer, 0, bytes);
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
                DrawMode::TapEffect
                | DrawMode::TapEffectConflict
                | DrawMode::Popup
                | DrawMode::LongEffect => gpu::CompareFunction::Always,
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
                DrawMode::TapEffect | DrawMode::TapEffectConflict => "fragment_tap_effect",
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

fn mesh_buffer(device: &gpu::Device, size: u64, usage: gpu::BufferUsages) -> gpu::Buffer {
    device.create_buffer(&gpu::BufferDescriptor {
        label: Some("Playfield mesh"),
        size,
        usage: usage | gpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batches_merge_textures_and_keep_mode_and_selection_boundaries() {
        let triangle = |texture, selected| {
            [Vertex {
                position: [0.0; 3],
                color: [1.0; 4],
                uv: [0.0; 2],
                texture,
                screen_space: false,
                guide: Default::default(),
                note: None,
                selected,
            }; 3]
        };
        let side = SkinSide::Light;
        let vertices = [
            triangle(Texture::Track(side), true),
            triangle(Texture::ArcBody(false), true),
            triangle(Texture::Hold(side, false), false),
            triangle(Texture::ArcTap(side), true),
            triangle(Texture::SfxArcTap(side, true), true),
            triangle(Texture::Tap(side), true),
        ]
        .concat();
        assert_eq!(
            draw_batches(&vertices, 12, side, false).collect::<Vec<_>>(),
            [
                (DrawMode::Transparent, 12..21),
                (DrawMode::DepthWrite, 21..27),
                (DrawMode::Transparent, 27..30),
            ]
        );
        assert_eq!(
            draw_batches(&vertices, 12, side, true).collect::<Vec<_>>(),
            [
                (DrawMode::SelectionMask, 12..18),
                (DrawMode::SelectionMask, 21..30)
            ]
        );
    }
}
