use std::{
    hash::{Hash, Hasher},
    ops::Range,
};

use arcade_presentation::playfield::{NoteQuadBatch, PlayfieldFrame};
use rustc_hash::FxHasher;
use wgpu as gpu;

use super::{
    playfield::{DrawMode, create_pipeline_with_vertex, upload_mesh},
    skin::texture_info,
};

#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct Instance {
    corners: [[f32; 3]; 4],
    color: [f32; 4],
    texture: u32,
}

const ATTRIBUTES: [gpu::VertexAttribute; 6] = gpu::vertex_attr_array![
    0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x3,
    4 => Float32x4, 5 => Uint32
];

#[derive(Clone, Copy)]
pub(super) enum QuadLayer {
    Ground,
    TapShadows,
    BackCaps,
    Heights,
    FrontCaps,
    Connections,
}

impl QuadLayer {
    pub fn batch<'a>(self, frame: &PlayfieldFrame<'a>) -> Option<NoteQuadBatch<'a>> {
        match self {
            Self::Ground => frame.ground_notes,
            Self::TapShadows => frame.tap_shadows,
            Self::BackCaps => frame.back_caps,
            Self::Heights => frame.heights,
            Self::FrontCaps => frame.front_caps,
            Self::Connections => frame.connections,
        }
    }
}

pub(super) struct NoteQuadGpu {
    pipeline: gpu::RenderPipeline,
    buffer: gpu::Buffer,
    staging: Vec<Instance>,
    ranges: [Range<u32>; 6],
    fingerprint: Option<u64>,
}

impl NoteQuadGpu {
    pub fn new(
        device: &gpu::Device,
        layout: &gpu::PipelineLayout,
        shader: &gpu::ShaderModule,
        format: gpu::TextureFormat,
    ) -> Self {
        Self {
            pipeline: create_pipeline_with_vertex(
                device,
                layout,
                format,
                gpu::VertexState {
                    module: shader,
                    entry_point: Some("vertex_note_quad"),
                    compilation_options: Default::default(),
                    buffers: &[gpu::VertexBufferLayout {
                        array_stride: size_of::<Instance>() as u64,
                        step_mode: gpu::VertexStepMode::Instance,
                        attributes: &ATTRIBUTES,
                    }],
                },
                DrawMode::Transparent,
            ),
            buffer: device.create_buffer(&gpu::BufferDescriptor {
                label: Some("Note quad instances"),
                size: size_of::<Instance>() as u64,
                usage: gpu::BufferUsages::VERTEX | gpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            staging: Vec::new(),
            ranges: std::array::from_fn(|_| 0..0),
            fingerprint: None,
        }
    }

    pub fn stage(
        &mut self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        frame: &PlayfieldFrame<'_>,
    ) -> bool {
        self.staging.clear();
        let mut hash = FxHasher::default();
        for layer in [
            QuadLayer::Ground,
            QuadLayer::TapShadows,
            QuadLayer::BackCaps,
            QuadLayer::Heights,
            QuadLayer::FrontCaps,
            QuadLayer::Connections,
        ] {
            let first = self.staging.len() as u32;
            if let Some(batch) = layer.batch(frame) {
                self.staging
                    .extend(
                        batch
                            .primary
                            .iter()
                            .chain(batch.secondary)
                            .map(|quad| Instance {
                                corners: quad.corners,
                                color: quad.color,
                                texture: texture_info(quad.texture),
                            }),
                    );
                batch.before_vertex.hash(&mut hash);
            }
            let range = first..self.staging.len() as u32;
            range.hash(&mut hash);
            self.ranges[layer as usize] = range;
        }
        if self.staging.is_empty() {
            return self.fingerprint.take().is_some();
        }
        let bytes = bytemuck::cast_slice(&self.staging);
        hash.write(bytes);
        let fingerprint = hash.finish();
        if self.fingerprint.replace(fingerprint) == Some(fingerprint) {
            return false;
        }
        upload_mesh(
            device,
            queue,
            &mut self.buffer,
            bytes,
            gpu::BufferUsages::VERTEX,
        );
        true
    }

    pub fn draw(&self, pass: &mut gpu::RenderPass<'_>, layer: QuadLayer) {
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..6, self.ranges[layer as usize].clone());
    }

    #[cfg(test)]
    pub fn instance_bytes(&self) -> usize {
        self.staging.len() * size_of::<Instance>()
    }
}
