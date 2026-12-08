use std::hash::{Hash, Hasher};

use arcade_presentation::playfield::{
    ArcTapBatch, ArcTapModelVertex, SkinSide, Texture, arc_tap_box_model,
};
use rustc_hash::FxHasher;
use wgpu::{self as gpu, util::DeviceExt};

use super::{
    playfield::{DrawMode, create_pipeline_with_vertex, upload_mesh},
    skin::texture_info,
};

#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct ModelVertex {
    offset: [f32; 3],
    uv: [f32; 2],
    textures: [u32; 2],
}

const MODEL_ATTRIBUTES: [gpu::VertexAttribute; 3] =
    gpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Uint32x2];

#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct Instance {
    position: [f32; 3],
    half_width: f32,
    color: [f32; 4],
    conflict: u32,
}

const INSTANCE_ATTRIBUTES: [gpu::VertexAttribute; 4] =
    gpu::vertex_attr_array![3 => Float32x3, 4 => Float32, 5 => Float32x4, 6 => Uint32];

struct Model {
    buffer: gpu::Buffer,
    len: u32,
}

impl Model {
    fn new(
        device: &gpu::Device,
        vertices: impl IntoIterator<Item = ArcTapModelVertex>,
        texture: impl Fn(SkinSide, bool) -> Texture,
    ) -> Self {
        let vertices: Vec<_> = vertices
            .into_iter()
            .map(|vertex| ModelVertex {
                offset: vertex.offset,
                uv: vertex.uv,
                textures: [SkinSide::Light, SkinSide::Conflict]
                    .map(|side| texture_info(texture(side, vertex.core))),
            })
            .collect();
        Self {
            buffer: device.create_buffer_init(&gpu::util::BufferInitDescriptor {
                label: Some("ArcTap static model"),
                contents: bytemuck::cast_slice(&vertices),
                usage: gpu::BufferUsages::VERTEX,
            }),
            len: vertices.len() as u32,
        }
    }
}

pub(super) struct ArcTapGpu {
    pipeline: gpu::RenderPipeline,
    regular: Model,
    sfx: Option<(u64, Model)>,
    instances: gpu::Buffer,
    staging: Vec<Instance>,
    fingerprint: Option<u64>,
}

impl ArcTapGpu {
    pub fn new(
        device: &gpu::Device,
        layout: &gpu::PipelineLayout,
        shader: &gpu::ShaderModule,
        format: gpu::TextureFormat,
    ) -> Self {
        let pipeline = create_pipeline_with_vertex(
            device,
            layout,
            format,
            gpu::VertexState {
                module: shader,
                entry_point: Some("vertex_arc_tap"),
                compilation_options: Default::default(),
                buffers: &[
                    gpu::VertexBufferLayout {
                        array_stride: size_of::<ModelVertex>() as u64,
                        step_mode: gpu::VertexStepMode::Vertex,
                        attributes: &MODEL_ATTRIBUTES,
                    },
                    gpu::VertexBufferLayout {
                        array_stride: size_of::<Instance>() as u64,
                        step_mode: gpu::VertexStepMode::Instance,
                        attributes: &INSTANCE_ATTRIBUTES,
                    },
                ],
            },
            DrawMode::DepthWrite,
        );
        Self {
            pipeline,
            regular: Model::new(device, arc_tap_box_model(), |side, _| Texture::ArcTap(side)),
            sfx: None,
            instances: device.create_buffer(&gpu::BufferDescriptor {
                label: Some("ArcTap instances"),
                size: 32 * size_of::<Instance>() as u64,
                usage: gpu::BufferUsages::VERTEX | gpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            staging: Vec::new(),
            fingerprint: None,
        }
    }

    pub fn stage(
        &mut self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        batch: Option<&ArcTapBatch<'_>>,
        side: SkinSide,
    ) -> bool {
        let Some(batch) = batch else {
            self.staging.clear();
            return self.fingerprint.take().is_some();
        };
        let model = batch.sfx_model;
        if batch.sfx_count != 0
            && self
                .sfx
                .as_ref()
                .is_none_or(|(generation, _)| *generation != model.generation())
        {
            self.sfx = Some((
                model.generation(),
                Model::new(device, model.model_vertices(), Texture::SfxArcTap),
            ));
        }
        self.staging.clear();
        self.staging
            .extend(batch.instances.iter().map(|instance| Instance {
                position: instance.position,
                half_width: instance.half_width,
                color: instance.color,
                conflict: u32::from(side == SkinSide::Conflict),
            }));
        let bytes = bytemuck::cast_slice(&self.staging);
        let mut hash = FxHasher::default();
        batch.before_vertex.hash(&mut hash);
        batch.sfx_count.hash(&mut hash);
        model.generation().hash(&mut hash);
        hash.write(bytes);
        let fingerprint = hash.finish();
        if self.fingerprint == Some(fingerprint) {
            return false;
        }
        self.fingerprint = Some(fingerprint);
        upload_mesh(
            device,
            queue,
            &mut self.instances,
            bytes,
            gpu::BufferUsages::VERTEX,
        );
        true
    }

    pub fn draw(&self, pass: &mut gpu::RenderPass<'_>, batch: &ArcTapBatch<'_>) -> usize {
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(1, self.instances.slice(..));
        let sfx_count = batch.sfx_count as u32;
        let total = batch.instances.len() as u32;
        if sfx_count != 0 {
            let (_, model) = self.sfx.as_ref().unwrap();
            pass.set_vertex_buffer(0, model.buffer.slice(..));
            pass.draw(0..model.len, 0..sfx_count);
        }
        if sfx_count != total {
            pass.set_vertex_buffer(0, self.regular.buffer.slice(..));
            pass.draw(0..self.regular.len, sfx_count..total);
        }
        usize::from(sfx_count != 0) + usize::from(sfx_count != total)
    }

    #[cfg(test)]
    pub fn instance_bytes(&self) -> usize {
        self.staging.len() * size_of::<Instance>()
    }
}
