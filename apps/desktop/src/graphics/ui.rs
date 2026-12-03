mod atlas;

use std::{io, path::Path};

use arcade_presentation::ui::{Align, Color, EditMark, Font, Frame, Layout, Paint, Rect, Sprite};
use atlas::{Atlas, Tile, WHITE};
use wgpu as gpu;

#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct Vertex {
    position: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
}

pub struct UiPass {
    atlas: Atlas,
    binding: gpu::BindGroup,
    pipeline: gpu::RenderPipeline,
    buffer: gpu::Buffer,
    vertices: Vec<Vertex>,
}

impl UiPass {
    pub fn new(
        device: &gpu::Device,
        queue: &gpu::Queue,
        format: gpu::TextureFormat,
    ) -> io::Result<Self> {
        let atlas = Atlas::new(device, queue)?;
        let shader = device.create_shader_module(gpu::include_wgsl!("ui.wgsl"));
        let pipeline = device.create_render_pipeline(&gpu::RenderPipelineDescriptor {
            label: Some("Editor UI pipeline"),
            layout: None,
            vertex: gpu::VertexState {
                module: &shader, entry_point: Some("vertex_main"), compilation_options: Default::default(),
                buffers: &[gpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: gpu::VertexStepMode::Vertex,
                    attributes: &gpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4],
                }],
            },
            primitive: Default::default(), depth_stencil: None, multisample: Default::default(),
            fragment: Some(gpu::FragmentState {
                module: &shader, entry_point: Some("fragment_main"), compilation_options: Default::default(),
                targets: &[Some(gpu::ColorTargetState {
                    format, blend: Some(gpu::BlendState::ALPHA_BLENDING), write_mask: gpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None, cache: None,
        });
        let view = atlas.texture.create_view(&Default::default());
        let sampler = device.create_sampler(&gpu::SamplerDescriptor {
            mag_filter: gpu::FilterMode::Linear,
            min_filter: gpu::FilterMode::Linear,
            ..Default::default()
        });
        let binding = device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("Editor UI atlas"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                gpu::BindGroupEntry {
                    binding: 0,
                    resource: gpu::BindingResource::TextureView(&view),
                },
                gpu::BindGroupEntry {
                    binding: 1,
                    resource: gpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        Ok(Self {
            atlas,
            binding,
            pipeline,
            buffer: vertex_buffer(device, 65536),
            vertices: Vec::new(),
        })
    }

    pub fn set_cover(&self, queue: &gpu::Queue, cover: Option<&Path>) {
        self.atlas.set_cover(queue, cover);
    }

    pub fn set_skin(&mut self, queue: &gpu::Queue, root: &Path) {
        self.atlas.set_skin(queue, root);
    }

    pub fn render(
        &mut self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        target: &gpu::TextureView,
        layout: &Layout,
        frame: &Frame,
    ) -> gpu::CommandBuffer {
        self.vertices.clear();
        self.atlas.begin_frame();
        for paint in &frame.paint {
            match paint {
                Paint::Fill { rect, color } => {
                    self.quad(layout, *rect, WHITE, *color, layout.bounds)
                }
                Paint::Image {
                    rect,
                    sprite,
                    color,
                } => {
                    self.sprite(layout, *rect, *sprite, *color);
                }
                Paint::Thumbnail {
                    rect,
                    slot,
                    source,
                    selected,
                } => {
                    if let Some(tile) = self.atlas.thumbnail(queue, *slot, source) {
                        self.quad(
                            layout,
                            *rect,
                            tile,
                            if *selected {
                                [181, 181, 181, 255]
                            } else {
                                [255; 4]
                            },
                            layout.bounds,
                        );
                    }
                }
                Paint::Label {
                    rect,
                    value,
                    size,
                    color,
                    align,
                    font,
                    edit,
                } => {
                    self.label(
                        queue,
                        layout,
                        Label {
                            rect: *rect,
                            value,
                            size: *size,
                            color: *color,
                            align: *align,
                            font: *font,
                            edit: *edit,
                        },
                    );
                }
                Paint::Line {
                    from,
                    to,
                    width,
                    color,
                } => self.line(layout, *from, *to, *width, *color),
            }
        }
        let bytes = bytemuck::cast_slice(&self.vertices);
        if bytes.len() as u64 > self.buffer.size() {
            self.buffer = vertex_buffer(device, (bytes.len() as u64).next_power_of_two());
        }
        if !bytes.is_empty() {
            queue.write_buffer(&self.buffer, 0, bytes);
        }
        let mut encoder = device.create_command_encoder(&gpu::CommandEncoderDescriptor {
            label: Some("Editor UI encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&gpu::RenderPassDescriptor {
                label: Some("Editor UI composite"),
                color_attachments: &[Some(gpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: gpu::Operations {
                        load: gpu::LoadOp::Load,
                        store: gpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.binding, &[]);
            pass.set_vertex_buffer(0, self.buffer.slice(..));
            pass.draw(0..self.vertices.len() as u32, 0..1);
        }
        encoder.finish()
    }

    fn sprite(&mut self, layout: &Layout, rect: Rect, sprite: Sprite, color: Color) {
        let tile = self.atlas.sprite(sprite);
        let (border, source_scale) = match sprite {
            Sprite::Top => ([0, 0, 0, 20], 1.),
            Sprite::Bottom => ([0, 20, 0, 0], 1.),
            Sprite::Left => ([0, 0, 20, 0], 1.),
            Sprite::Right => ([20, 0, 0, 0], 1.),
            Sprite::Tool => ([8; 4], 1.),
            Sprite::Control => ([4; 4], 1.),
            Sprite::Dialog => ([36, 0, 40, 60], 448. / 801.),
            Sprite::DialogTop => ([36, 0, 40, 0], 448. / 801.),
            _ => {
                self.quad(layout, rect, tile, color, layout.bounds);
                return;
            }
        };
        let [left, top, right, bottom] = border;
        let (x, u) = split_axis(rect.x, rect.width, tile.width, left, right, source_scale);
        let (y, v) = split_axis(rect.y, rect.height, tile.height, top, bottom, source_scale);
        for row in 0..3 {
            for column in 0..3 {
                let width = u[column + 1] - u[column];
                let height = v[row + 1] - v[row];
                if width == 0 || height == 0 {
                    continue;
                }
                let tile = tile.segment(u[column], v[row], width, height);
                let patch = Rect::new(
                    x[column],
                    y[row],
                    x[column + 1] - x[column],
                    y[row + 1] - y[row],
                );
                self.quad(layout, patch, tile, color, layout.bounds);
            }
        }
    }

    fn label(&mut self, queue: &gpu::Queue, layout: &Layout, label: Label<'_>) {
        let font_size = (label.size * layout.scale).round().clamp(1., 160.) as u16;
        let line_size = f32::from(font_size) / layout.scale;
        let line_height = 1.18 * line_size;
        let line_count = label.value.split('\n').count() as f32;
        let top = label.rect.center()[1] - line_height * line_count * 0.5;
        let clip = label.rect.intersect(layout.bounds);
        for (line_number, line) in label.value.split('\n').enumerate() {
            let baseline = top + line_number as f32 * line_height + line_height * 0.78;
            let glyphs: Vec<_> = line
                .chars()
                .map(|character| self.atlas.glyph(queue, character, font_size, label.font))
                .collect();
            let width = glyphs
                .iter()
                .map(|glyph| glyph.metrics.advance_width)
                .sum::<f32>()
                / layout.scale;
            let mut x = match label.align {
                Align::Left => label.rect.x,
                Align::Center => label.rect.x + (label.rect.width - width).max(0.) * 0.5,
                Align::Right => (label.rect.right() - width).max(label.rect.x),
            };
            let mut caret = None;
            if let Some(edit) = label.edit {
                let advance = |index| {
                    glyphs
                        .iter()
                        .take(index)
                        .map(|glyph| glyph.metrics.advance_width)
                        .sum::<f32>()
                        / layout.scale
                };
                let cursor = advance(edit.cursor);
                if x + cursor > clip.right() - 2. {
                    x = clip.right() - cursor - 2.;
                }
                let [begin, end] = edit.selection.map(advance);
                let marking = if edit.preedit {
                    Rect::new(x + begin, baseline + 3., end - begin, 1.5)
                } else {
                    Rect::new(
                        x + begin,
                        baseline - line_size * 0.76,
                        end - begin,
                        line_size,
                    )
                };
                self.quad(
                    layout,
                    marking,
                    WHITE,
                    if edit.preedit {
                        [64, 49, 85, 255]
                    } else {
                        [192, 169, 215, 180]
                    },
                    clip,
                );
                caret = Some(x + cursor);
            }
            for glyph in glyphs {
                let metrics = glyph.metrics;
                if let Some(tile) = glyph.tile {
                    let rect = Rect::new(
                        x + metrics.xmin as f32 / layout.scale,
                        baseline - (metrics.height as f32 + metrics.ymin as f32) / layout.scale,
                        tile.width as f32 / layout.scale,
                        tile.height as f32 / layout.scale,
                    );
                    self.quad(layout, rect, tile, label.color, clip);
                }
                x += metrics.advance_width / layout.scale;
            }
            if let Some(x) = caret {
                self.quad(
                    layout,
                    Rect::new(
                        x,
                        baseline - line_size * 0.75,
                        1.3 / layout.scale,
                        line_size,
                    ),
                    WHITE,
                    label.color,
                    clip,
                );
            }
        }
    }

    fn quad(&mut self, layout: &Layout, rect: Rect, tile: Tile, color: Color, clip: Rect) {
        let visible = rect.intersect(clip);
        if visible.width <= 0. || visible.height <= 0. {
            return;
        }
        let [u0, v0, u1, v1] = tile.uv();
        let uv = |x, y| {
            [
                u0 + (u1 - u0) * (x - rect.x) / rect.width,
                v0 + (v1 - v0) * (y - rect.y) / rect.height,
            ]
        };
        let color = normalized_color(color);
        let vertex = |x, y| Vertex {
            position: clip_point(layout, [x, y]),
            uv: uv(x, y),
            color,
        };
        let [left, top, right, bottom] = [visible.x, visible.y, visible.right(), visible.bottom()];
        let [a, b, c, d] = [
            vertex(left, top),
            vertex(right, top),
            vertex(right, bottom),
            vertex(left, bottom),
        ];
        self.vertices.extend([a, b, c, a, c, d]);
    }

    fn line(&mut self, layout: &Layout, from: [f32; 2], to: [f32; 2], width: f32, color: Color) {
        let [dx, dy] = [to[0] - from[0], to[1] - from[1]];
        let length = dx.hypot(dy);
        if length < 0.01 {
            return;
        }
        let [x, y] = [-dy * width * 0.5 / length, dx * width * 0.5 / length];
        let [u, v, ..] = WHITE.uv();
        let color = normalized_color(color);
        let vertex = |x, y| Vertex {
            position: clip_point(layout, [x, y]),
            uv: [u, v],
            color,
        };
        let [a, b, c, d] = [
            vertex(from[0] + x, from[1] + y),
            vertex(to[0] + x, to[1] + y),
            vertex(to[0] - x, to[1] - y),
            vertex(from[0] - x, from[1] - y),
        ];
        self.vertices.extend([a, b, c, a, c, d]);
    }
}

struct Label<'a> {
    rect: Rect,
    value: &'a str,
    size: f32,
    color: Color,
    align: Align,
    font: Font,
    edit: Option<EditMark>,
}

fn clip_point(layout: &Layout, [x, y]: [f32; 2]) -> [f32; 2] {
    [
        2. * x / layout.bounds.width - 1.,
        1. - 2. * y / layout.bounds.height,
    ]
}

fn split_axis(
    start: f32,
    length: f32,
    source: u32,
    before: u32,
    after: u32,
    scale: f32,
) -> ([f32; 4], [u32; 4]) {
    let edge_scale = (length / (before + after).max(1) as f32).clamp(0., 1.);
    let near = (before as f32 * scale).round() as u32;
    let far = (after as f32 * scale).round() as u32;
    (
        [
            start,
            start + before as f32 * edge_scale,
            start + length - after as f32 * edge_scale,
            start + length,
        ],
        [
            0,
            near.min(source),
            source.saturating_sub(far).max(near.min(source)),
            source,
        ],
    )
}

fn normalized_color(color: Color) -> [f32; 4] {
    color.map(|channel| f32::from(channel) / 255.)
}

fn vertex_buffer(device: &gpu::Device, size: u64) -> gpu::Buffer {
    device.create_buffer(&gpu::BufferDescriptor {
        label: Some("Editor UI vertices"),
        size,
        usage: gpu::BufferUsages::VERTEX | gpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
