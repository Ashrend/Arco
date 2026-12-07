use std::{
    borrow::Cow,
    hash::{Hash, Hasher},
};

use arcade_presentation::playfield::{MAX_GPU_BUCKETS, SkinSide, StaticTraceFrame};
use rustc_hash::FxHasher;
use wgpu as gpu;

use super::playfield::DEPTH_FORMAT;

const WORKGROUP: usize = 256;
const INDIRECT_SIZE: u64 = 16;
pub const HEAD_DRAW: usize = MAX_GPU_BUCKETS + 1;
const DRAW_COUNT: usize = HEAD_DRAW + 1;
const TRACE_BYTES: usize = 48;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Parameters {
    count: u32,
    now: i32,
    conflict: u32,
    splits: u32,
    void_color: [f32; 4],
    cuts: [u32; MAX_GPU_BUCKETS],
}

pub(super) struct TraceGpu {
    compute_layout: gpu::BindGroupLayout,
    render_layout: gpu::BindGroupLayout,
    count: gpu::ComputePipeline,
    prefix: gpu::ComputePipeline,
    scatter: gpu::ComputePipeline,
    draw: gpu::RenderPipeline,
    buffers: Option<TraceBuffers>,
    fingerprint: Option<(u64, u64)>,
    group_words: Vec<[u32; 4]>,
}

struct TraceBuffers {
    generation: u64,
    traces: gpu::Buffer,
    slopes: gpu::Buffer,
    groups: gpu::Buffer,
    params: gpu::Buffer,
    args: gpu::Buffer,
    compute: gpu::BindGroup,
    render: gpu::BindGroup,
}

impl TraceGpu {
    pub fn capacity(device: &gpu::Device) -> usize {
        let limits = device.limits();
        if !device
            .features()
            .contains(gpu::Features::INDIRECT_FIRST_INSTANCE)
        {
            return 0;
        }
        (limits.max_storage_buffer_binding_size as usize / TRACE_BYTES)
            .min(limits.max_compute_workgroups_per_dimension as usize * WORKGROUP / 2)
    }

    pub fn new(
        device: &gpu::Device,
        camera: &gpu::BindGroupLayout,
        skin: &gpu::BindGroupLayout,
        format: gpu::TextureFormat,
    ) -> Option<Self> {
        if Self::capacity(device) == 0 {
            return None;
        }
        let compute_layout = layout(
            device,
            gpu::ShaderStages::COMPUTE,
            &[
                Storage, Storage, Storage, Uniform, Writable, Writable, Writable, Writable,
            ],
        );
        let render_layout = layout(
            device,
            gpu::ShaderStages::VERTEX,
            &[Storage, Storage, Uniform, Storage],
        );
        let compute_pipeline_layout =
            device.create_pipeline_layout(&gpu::PipelineLayoutDescriptor {
                label: Some("Static trace compute layout"),
                bind_group_layouts: &[Some(&compute_layout)],
                immediate_size: 0,
            });
        let render_pipeline_layout =
            device.create_pipeline_layout(&gpu::PipelineLayoutDescriptor {
                label: Some("Static trace render layout"),
                bind_group_layouts: &[Some(camera), Some(skin), Some(&render_layout)],
                immediate_size: 0,
            });
        let common = include_str!("trace_gpu.wgsl")
            .split_once("// Compute entry points")
            .unwrap();
        let shader = |label, source| {
            device.create_shader_module(gpu::ShaderModuleDescriptor {
                label: Some(label),
                source: gpu::ShaderSource::Wgsl(Cow::Owned(source)),
            })
        };
        let compute_shader = shader(
            "Static trace compute",
            [
                common.0,
                common.1.split_once("// Render entry points").unwrap().0,
            ]
            .concat(),
        );
        let render_shader = shader(
            "Static trace render",
            [
                include_str!("playfield.wgsl"),
                common.0,
                common.1.split_once("// Render entry points").unwrap().1,
            ]
            .concat(),
        );
        let compute = |entry| {
            device.create_compute_pipeline(&gpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&compute_pipeline_layout),
                module: &compute_shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let draw = device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
            label: Some("Static trace instanced draw"),
            layout: Some(&render_pipeline_layout),
            vertex: gpu::VertexState {
                module: &render_shader,
                entry_point: Some("trace_vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: Some(gpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(gpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(gpu::FragmentState {
                module: &render_shader,
                entry_point: Some("trace_fragment"),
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
        Some(Self {
            compute_layout,
            render_layout,
            draw,
            count: compute("count_visible"),
            prefix: compute("prefix_counts"),
            scatter: compute("scatter_visible"),
            buffers: None,
            fingerprint: None,
            group_words: Vec::new(),
        })
    }

    pub fn stage(
        &mut self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        frame: Option<&StaticTraceFrame<'_>>,
    ) -> bool {
        let Some(frame) = frame else {
            return self.fingerprint.take().is_some();
        };
        let generation = frame.data.generation;
        let count = frame.data.traces.len();
        if self
            .buffers
            .as_ref()
            .is_none_or(|buffers| buffers.generation != generation)
        {
            let buffers = self.allocate(device, generation, count, frame.groups.len());
            let mut records = Vec::with_capacity(count * TRACE_BYTES / 4);
            for trace in &frame.data.traces {
                records.extend(
                    trace
                        .world_start
                        .into_iter()
                        .chain(trace.world_end)
                        .chain(trace.start_offset)
                        .chain(trace.end_offset)
                        .map(f32::to_bits),
                );
                records.extend([
                    trace.timing_ms as u32,
                    trace.group_slot,
                    trace.flags,
                    trace.event_order,
                ]);
            }
            let slopes: Vec<_> = frame
                .data
                .slopes
                .iter()
                .map(|slope| slope.instance)
                .collect();
            queue.write_buffer(&buffers.traces, 0, bytemuck::cast_slice(&records));
            queue.write_buffer(&buffers.slopes, 0, bytemuck::cast_slice(&slopes));
            self.buffers = Some(buffers);
        }
        let mut cuts = [0; MAX_GPU_BUCKETS];
        for (dest, split) in cuts.iter_mut().zip(frame.arc_body_splits) {
            *dest = split.static_before;
        }
        let params = Parameters {
            count: count as u32,
            now: frame.now_ms,
            conflict: u32::from(frame.side == SkinSide::Conflict),
            splits: frame.arc_body_splits.len() as u32,
            void_color: frame.void_color,
            cuts,
        };
        // 16 bytes per group, in the same group order as the static table.
        let mut hash = FxHasher::default();
        self.group_words.clear();
        self.group_words.extend(frame.groups.iter().map(|group| {
            [
                group.now_offset[0].to_bits(),
                group.now_offset[1].to_bits(),
                group.hidden,
                0,
            ]
        }));
        self.group_words.hash(&mut hash);
        let buffers = self.buffers.as_ref().unwrap();
        let params_bytes = bytemuck::bytes_of(&params);
        hash.write(params_bytes);
        for split in frame.arc_body_splits {
            split.vertex.hash(&mut hash);
        }
        let next = (generation, hash.finish());
        let changed = self.fingerprint.replace(next) != Some(next);
        if changed {
            queue.write_buffer(&buffers.params, 0, params_bytes);
            queue.write_buffer(&buffers.groups, 0, bytemuck::cast_slice(&self.group_words));
        }
        changed
    }

    fn allocate(
        &self,
        device: &gpu::Device,
        generation: u64,
        count: usize,
        group_count: usize,
    ) -> TraceBuffers {
        let storage = gpu::BufferUsages::STORAGE;
        let upload = storage | gpu::BufferUsages::COPY_DST;
        let buffer = |label, size, usage| {
            device.create_buffer(&gpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage,
                mapped_at_creation: false,
            })
        };
        let traces = buffer("Trace records", count * TRACE_BYTES, upload);
        let slopes = buffer("Trace sorted slopes", count * 8, upload);
        let groups = buffer("Trace group offsets", group_count * 16, upload);
        let params = buffer(
            "Trace frame parameters",
            size_of::<Parameters>(),
            gpu::BufferUsages::UNIFORM | gpu::BufferUsages::COPY_DST,
        );
        let ranks = buffer("Trace local ranks", count * 16, storage);
        let counts = buffer(
            "Trace workgroup prefixes",
            (2 * count).div_ceil(WORKGROUP) * 3 * 8,
            storage,
        );
        let compact = buffer("Trace compact instances", count * 16, storage);
        let args = buffer(
            "Trace indirect draws",
            DRAW_COUNT * 16,
            storage | gpu::BufferUsages::INDIRECT,
        );
        let bind = |layout, buffers: &[&gpu::Buffer]| {
            let entries: Vec<_> = buffers
                .iter()
                .enumerate()
                .map(|(index, buffer)| gpu::BindGroupEntry {
                    binding: index as u32,
                    resource: buffer.as_entire_binding(),
                })
                .collect();
            device.create_bind_group(&gpu::BindGroupDescriptor {
                label: Some("Static trace bindings"),
                layout,
                entries: &entries,
            })
        };
        let compute = bind(
            &self.compute_layout,
            &[
                &traces, &slopes, &groups, &params, &ranks, &counts, &compact, &args,
            ],
        );
        let render = bind(&self.render_layout, &[&traces, &groups, &params, &compact]);
        TraceBuffers {
            generation,
            traces,
            slopes,
            groups,
            params,
            args,
            compute,
            render,
        }
    }

    pub fn compute(&self, encoder: &mut gpu::CommandEncoder, frame: &StaticTraceFrame<'_>) {
        let buffers = self.buffers.as_ref().unwrap();
        let blocks = (2 * frame.data.traces.len()).div_ceil(WORKGROUP) as u32;
        let mut pass = encoder.begin_compute_pass(&gpu::ComputePassDescriptor {
            label: Some("Static trace cull and compact"),
            timestamp_writes: None,
        });
        pass.set_bind_group(0, &buffers.compute, &[]);
        pass.set_pipeline(&self.count);
        pass.dispatch_workgroups(blocks, 3, 1);
        pass.set_pipeline(&self.prefix);
        pass.dispatch_workgroups(1, 3, 1);
        pass.set_pipeline(&self.scatter);
        pass.dispatch_workgroups(blocks, 3, 1);
    }

    pub fn draw(&self, pass: &mut gpu::RenderPass<'_>, slot: usize) {
        let buffers = self.buffers.as_ref().unwrap();
        pass.set_pipeline(&self.draw);
        pass.set_bind_group(2, &buffers.render, &[]);
        pass.draw_indirect(&buffers.args, slot as u64 * INDIRECT_SIZE);
    }
}

enum BufferKind {
    Storage,
    Writable,
    Uniform,
}
use BufferKind::*;

fn layout(
    device: &gpu::Device,
    visibility: gpu::ShaderStages,
    kinds: &[BufferKind],
) -> gpu::BindGroupLayout {
    let entries: Vec<_> = kinds
        .iter()
        .enumerate()
        .map(|(index, kind)| gpu::BindGroupLayoutEntry {
            binding: index as u32,
            visibility,
            ty: gpu::BindingType::Buffer {
                ty: match kind {
                    Storage => gpu::BufferBindingType::Storage { read_only: true },
                    Writable => gpu::BufferBindingType::Storage { read_only: false },
                    Uniform => gpu::BufferBindingType::Uniform,
                },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        })
        .collect();
    device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
        label: Some("Static trace layout"),
        entries: &entries,
    })
}
