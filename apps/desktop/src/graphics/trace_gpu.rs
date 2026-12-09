use std::{
    borrow::Cow,
    hash::{Hash, Hasher},
};

use arco_presentation::playfield::{SkinSide, StaticTraceFrame};
use rustc_hash::FxHasher;
use wgpu as gpu;

use super::playfield::{DEPTH_FORMAT, GpuVertex, VERTEX_ATTRIBUTES};

const WORKGROUP: usize = 256;
const INDIRECT_SIZE: u64 = size_of::<gpu::util::DrawIndexedIndirectArgs>() as u64;
// First six indices draw a slope/shadow; the next six share the head ridge and tip.
pub const TRACE_INDICES: [u32; 12] = [0, 1, 2, 0, 2, 3, 0, 1, 2, 0, 3, 1];
const TRACE_BYTES: usize = 48;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Parameters {
    count: u32,
    now: i32,
    conflict: u32,
    splits: u32,
    void_color: [f32; 4],
    body_start: u32,
    body_end: u32,
    mesh_index_start: u32,
    judgment_offset: u32,
    normal_palette: [[[f32; 4]; 4]; 2],
    word_offset: u32,
    velocity_scale: f32,
    _pad: [u32; 2],
}

pub(super) struct TraceGpu {
    compute_layout: gpu::BindGroupLayout,
    render_layout: gpu::BindGroupLayout,
    count: gpu::ComputePipeline,
    count_words: gpu::ComputePipeline,
    prefix: gpu::ComputePipeline,
    scatter: gpu::ComputePipeline,
    draw: gpu::RenderPipeline,
    buffers: Option<TraceBuffers>,
    fingerprint: Option<(u64, i32, Option<u64>)>,
    group_words: Vec<[u32; 4]>,
    cuts: Vec<u32>,
    ordered_commands: Vec<[u32; 5]>,
}

struct TraceBuffers {
    generation: u64,
    traces: gpu::Buffer,
    slopes: gpu::Buffer,
    groups: gpu::Buffer,
    params: gpu::Buffer,
    visibility: gpu::Buffer,
    counts: gpu::Buffer,
    compact: gpu::Buffer,
    ordered: gpu::Buffer,
    ordered_args: gpu::Buffer,
    draws: TraceDraws,
    compute: gpu::BindGroup,
    render: gpu::BindGroup,
}

struct TraceDraws {
    bucket_capacity: usize,
    cuts: gpu::Buffer,
    args: gpu::Buffer,
}

impl TraceDraws {
    fn new(device: &gpu::Device, buckets: usize, trace_count: usize) -> Self {
        // Each split advances through at least one slope in the sorted trace table.
        let bucket_capacity = buckets.next_power_of_two().min(2 * trace_count + 1);
        let storage = gpu::BufferUsages::STORAGE;
        Self {
            bucket_capacity,
            cuts: buffer(
                device,
                "Trace body cuts",
                ((bucket_capacity - 1) * 2
                    + 3 * trace_count.div_ceil(32)
                    + 17 * trace_count.div_ceil(256))
                    * size_of::<u32>(),
                storage | gpu::BufferUsages::COPY_DST,
            ),
            args: buffer(
                device,
                "Trace indirect draws",
                2 * bucket_capacity * INDIRECT_SIZE as usize,
                storage | gpu::BufferUsages::INDIRECT,
            ),
        }
    }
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
        let storage = limits.max_storage_buffer_binding_size as usize;
        (storage / TRACE_BYTES)
            // Two commands per bucket and at most two splits per trace.
            .min((storage / INDIRECT_SIZE as usize).saturating_sub(4) / 4)
            .min(limits.max_compute_workgroups_per_dimension as usize * WORKGROUP / 2)
    }

    #[cfg(test)]
    pub fn frame_bytes(frame: &StaticTraceFrame<'_>) -> usize {
        size_of::<Parameters>()
            + frame.groups.len() * 16
            + frame.arc_body_splits.len() * 8
            + std::mem::size_of_val(frame.excluded)
            + std::mem::size_of_val(frame.judgment)
            + std::mem::size_of_val(frame.visible_slopes)
            + std::mem::size_of_val(frame.ordered)
            + (frame.shadow_runs.len() + frame.head_runs.len()) * INDIRECT_SIZE as usize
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
                Storage, Storage, Storage, Uniform, Writable, Writable, Writable, Writable, Storage,
            ],
        );
        let render_layout = layout(
            device,
            gpu::ShaderStages::VERTEX,
            &[Storage, Storage, Uniform, Storage, Storage],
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
                buffers: &[gpu::VertexBufferLayout {
                    array_stride: size_of::<GpuVertex>() as u64,
                    step_mode: gpu::VertexStepMode::Vertex,
                    attributes: &VERTEX_ATTRIBUTES,
                }],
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
            count_words: compute("count_words"),
            prefix: compute("prefix_counts"),
            scatter: compute("scatter_visible"),
            buffers: None,
            fingerprint: None,
            group_words: Vec::new(),
            cuts: Vec::new(),
            ordered_commands: Vec::new(),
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
        let buckets = frame.arc_body_splits.len() + 1;
        if self
            .buffers
            .as_ref()
            .is_none_or(|buffers| buffers.generation != generation)
        {
            let buffers = self.allocate(device, generation, count, frame.groups.len(), buckets);
            let mut records = Vec::with_capacity(count * TRACE_BYTES / 4);
            for trace in &frame.data.traces {
                let start_offset =
                    arco_playback::split_offset(trace.start_offset / frame.data.velocity_scale);
                let end_offset = arco_playback::split_offset(
                    (trace.start_offset + trace.native_travel) / frame.data.velocity_scale,
                );
                records.extend(
                    trace
                        .world_start
                        .into_iter()
                        .chain(trace.world_end)
                        .chain(start_offset)
                        .chain(end_offset)
                        .map(f32::to_bits),
                );
                records.extend([
                    if trace.is_normal() {
                        trace.normal_start_height.to_bits()
                    } else {
                        trace.timing_ms as u32
                    },
                    trace.group_slot,
                    trace.flags,
                    if trace.is_normal() {
                        trace.normal_height.to_bits()
                    } else {
                        trace.zero_length_end_ms as u32
                    },
                ]);
            }
            let mut slopes: Vec<_> = frame
                .data
                .slopes
                .iter()
                .map(|slope| {
                    let trace = &frame.data.traces[slope.instance as usize / 2];
                    slope.instance | (u32::from(trace.cpu_visible_segment()) << 31)
                })
                .collect();
            slopes.extend_from_slice(&frame.data.depth_masks);
            queue.write_buffer(&buffers.traces, 0, bytemuck::cast_slice(&records));
            queue.write_buffer(&buffers.slopes, 0, bytemuck::cast_slice(&slopes));
            self.buffers = Some(buffers);
        }
        let buffers = self.buffers.as_mut().unwrap();
        if buckets > buffers.draws.bucket_capacity {
            buffers.draws = TraceDraws::new(device, buckets, count);
            buffers.compute =
                buffers.compute_bindings(device, &self.compute_layout, &buffers.draws);
        }
        let params = Parameters {
            count: count as u32,
            now: frame.now_ms,
            conflict: u32::from(frame.side == SkinSide::Conflict),
            splits: frame.arc_body_splits.len() as u32,
            void_color: frame.void_color,
            body_start: frame.layers.body_start as u32,
            body_end: frame.layers.body_end as u32,
            mesh_index_start: TRACE_INDICES.len() as u32,
            judgment_offset: if frame.judgment.is_empty() {
                0
            } else {
                (2 * frame.arc_body_splits.len() + frame.excluded.len()) as u32
            },
            word_offset: if frame.visible_slopes.is_empty() {
                0
            } else {
                (2 * frame.arc_body_splits.len() + frame.excluded.len() + frame.judgment.len())
                    as u32
            },
            velocity_scale: frame.data.velocity_scale as f32,
            _pad: [0; 2],
            normal_palette: frame.normal_palette,
        };
        // 16 bytes per group, in the same group order as the static table.
        self.group_words.clear();
        self.group_words.extend(frame.groups.iter().map(|group| {
            [
                group.now_offset[0].to_bits(),
                group.now_offset[1].to_bits(),
                group.hidden,
                0,
            ]
        }));
        let params_bytes = bytemuck::bytes_of(&params);
        self.cuts.clear();
        for split in frame.arc_body_splits {
            self.cuts.extend([split.static_before, split.vertex as u32]);
        }
        self.cuts.extend_from_slice(frame.excluded);
        self.cuts.extend_from_slice(frame.judgment);
        self.cuts.extend_from_slice(frame.visible_slopes);
        self.ordered_commands.clear();
        let mesh = 2 * count as u32;
        self.ordered_commands.extend(
            frame
                .shadow_runs
                .iter()
                .map(|run| (run, 0))
                .chain(frame.head_runs.iter().map(|run| (run, 6)))
                .map(|(run, first_index)| {
                    if run.static_mesh {
                        [6, run.count, first_index, 0, mesh + 1 + run.first]
                    } else {
                        [
                            run.count,
                            1,
                            TRACE_INDICES.len() as u32 + run.first,
                            0,
                            mesh,
                        ]
                    }
                }),
        );
        let repeated_time = self.fingerprint.is_some_and(|(old_generation, time, _)| {
            old_generation == generation && time == frame.now_ms
        });
        let fingerprint = repeated_time.then(|| {
            let mut hash = FxHasher::default();
            hash.write(params_bytes);
            self.group_words.hash(&mut hash);
            self.cuts.hash(&mut hash);
            frame.ordered.hash(&mut hash);
            frame.shadow_runs.len().hash(&mut hash);
            self.ordered_commands.hash(&mut hash);
            hash.finish()
        });
        let next = (generation, frame.now_ms, fingerprint);
        let changed = self.fingerprint.replace(next) != Some(next);
        if changed {
            queue.write_buffer(&buffers.params, 0, params_bytes);
            queue.write_buffer(&buffers.groups, 0, bytemuck::cast_slice(&self.group_words));
            if !self.cuts.is_empty() {
                queue.write_buffer(&buffers.draws.cuts, 0, bytemuck::cast_slice(&self.cuts));
            }
            if !frame.ordered.is_empty() {
                queue.write_buffer(&buffers.ordered, 0, bytemuck::cast_slice(frame.ordered));
            }
            if !self.ordered_commands.is_empty() {
                let bytes = bytemuck::cast_slice(&self.ordered_commands);
                if buffers.ordered_args.size() < bytes.len() as u64 {
                    buffers.ordered_args = buffer(
                        device,
                        "Ordered trace draws",
                        bytes.len().next_power_of_two(),
                        gpu::BufferUsages::INDIRECT | gpu::BufferUsages::COPY_DST,
                    );
                }
                queue.write_buffer(&buffers.ordered_args, 0, bytes);
            }
        }
        changed
    }

    fn allocate(
        &self,
        device: &gpu::Device,
        generation: u64,
        count: usize,
        group_count: usize,
        buckets: usize,
    ) -> TraceBuffers {
        let storage = gpu::BufferUsages::STORAGE;
        let upload = storage | gpu::BufferUsages::COPY_DST;
        let buffer = |label, size, usage| buffer(device, label, size, usage);
        let traces = buffer("Trace records", count * TRACE_BYTES, upload);
        let slopes = buffer(
            "Trace sorted slopes",
            count * 8 + (2 * count).div_ceil(32) * 4,
            upload,
        );
        let groups = buffer("Trace group offsets", group_count * 16, upload);
        let params = buffer(
            "Trace frame parameters",
            size_of::<Parameters>(),
            gpu::BufferUsages::UNIFORM | gpu::BufferUsages::COPY_DST,
        );
        let blocks = (2 * count).div_ceil(WORKGROUP);
        let visibility = buffer(
            "Trace visibility masks and local prefixes",
            blocks * (WORKGROUP / 32) * 8,
            storage,
        );
        let counts = buffer("Trace workgroup prefixes", blocks * 8, storage);
        let compact = buffer("Trace compact instances", count * 8, storage);
        let ordered = buffer(
            "Ordered trace instances",
            count * 2 * size_of::<[u32; 3]>(),
            upload,
        );
        let ordered_args = buffer(
            "Ordered trace draws",
            INDIRECT_SIZE as usize,
            gpu::BufferUsages::INDIRECT | gpu::BufferUsages::COPY_DST,
        );
        let draws = TraceDraws::new(device, buckets, count);
        let compute = bind(
            device,
            &self.compute_layout,
            &[
                &traces,
                &slopes,
                &groups,
                &params,
                &visibility,
                &counts,
                &compact,
                &draws.args,
                &draws.cuts,
            ],
        );
        let render = bind(
            device,
            &self.render_layout,
            &[&traces, &groups, &params, &compact, &ordered],
        );
        TraceBuffers {
            generation,
            traces,
            slopes,
            groups,
            params,
            visibility,
            counts,
            compact,
            ordered,
            ordered_args,
            draws,
            compute,
            render,
        }
    }

    pub fn compute(&self, encoder: &mut gpu::CommandEncoder, frame: &StaticTraceFrame<'_>) {
        let buffers = self.buffers.as_ref().unwrap();
        let (count, candidates) = if frame.visible_slopes.is_empty() {
            (&self.count, 2 * frame.data.traces.len())
        } else {
            (&self.count_words, frame.visible_slopes.len())
        };
        let blocks = candidates.div_ceil(WORKGROUP) as u32;
        let mut pass = encoder.begin_compute_pass(&gpu::ComputePassDescriptor {
            label: Some("Static trace cull and compact"),
            timestamp_writes: None,
        });
        pass.set_bind_group(0, &buffers.compute, &[]);
        pass.set_pipeline(count);
        pass.dispatch_workgroups(blocks, 1, 1);
        pass.set_pipeline(&self.prefix);
        pass.dispatch_workgroups(1, 1, 1);
        pass.set_pipeline(&self.scatter);
        let words = (2 * frame.data.traces.len()).div_ceil(32);
        let scatter_blocks = words
            .max(frame.arc_body_splits.len() + 1)
            .div_ceil(WORKGROUP);
        pass.dispatch_workgroups(scatter_blocks as u32, 1, 1);
    }

    pub fn bind(&self, pass: &mut gpu::RenderPass<'_>) {
        let buffers = self.buffers.as_ref().unwrap();
        pass.set_pipeline(&self.draw);
        pass.set_bind_group(2, &buffers.render, &[]);
    }

    pub fn draw_ordered(&self, pass: &mut gpu::RenderPass<'_>, first: usize, count: usize) {
        if count != 0 {
            let buffers = self.buffers.as_ref().unwrap();
            pass.multi_draw_indexed_indirect(
                &buffers.ordered_args,
                first as u64 * INDIRECT_SIZE,
                count as u32,
            );
        }
    }

    pub fn draw_body(&self, pass: &mut gpu::RenderPass<'_>, buckets: usize) {
        let args = &self.buffers.as_ref().unwrap().draws.args;
        pass.multi_draw_indexed_indirect(args, 0, 2 * buckets as u32);
    }
}

impl TraceBuffers {
    fn compute_bindings(
        &self,
        device: &gpu::Device,
        layout: &gpu::BindGroupLayout,
        draws: &TraceDraws,
    ) -> gpu::BindGroup {
        bind(
            device,
            layout,
            &[
                &self.traces,
                &self.slopes,
                &self.groups,
                &self.params,
                &self.visibility,
                &self.counts,
                &self.compact,
                &draws.args,
                &draws.cuts,
            ],
        )
    }
}

fn buffer(device: &gpu::Device, label: &str, size: usize, usage: gpu::BufferUsages) -> gpu::Buffer {
    device.create_buffer(&gpu::BufferDescriptor {
        label: Some(label),
        size: size as u64,
        usage,
        mapped_at_creation: false,
    })
}

fn bind(
    device: &gpu::Device,
    layout: &gpu::BindGroupLayout,
    buffers: &[&gpu::Buffer],
) -> gpu::BindGroup {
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
