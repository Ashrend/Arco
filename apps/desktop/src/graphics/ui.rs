mod atlas;
mod fit;
mod text;

use std::{io, path::Path, sync::Arc};

use arcade_presentation::ui::{
    Align, Color, EditMark, Font, Frame, Layout, Paint, RADIUS_CARD, RADIUS_CONTROL, Rect, Sector,
    Sprite,
};
use atlas::{Atlas, Tile, WHITE};
use wgpu as gpu;
use winit::window::Window;

#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct Vertex {
    position: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
    shape: [f32; 4],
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
                    attributes: &gpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4],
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

    pub(super) fn reload_thumbnails(&mut self) {
        self.atlas.reload_thumbnails();
    }

    pub(super) fn prepare_thumbnails(
        &mut self,
        window: &Arc<Window>,
        queue: &gpu::Queue,
        frame: &Frame,
    ) -> bool {
        self.atlas.prepare_thumbnails(window, queue, frame)
    }

    #[cfg(all(test, windows))]
    pub(super) fn thumbnail_ready(
        &self,
        slot: u8,
        source: &arcade_presentation::ui::Thumbnail,
    ) -> bool {
        self.atlas.thumbnail(slot, source).is_some()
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
        self.atlas.begin_frame(frame.font_locale);
        for (index, paint) in frame.paint.iter().enumerate() {
            match paint {
                Paint::Surface {
                    rect,
                    sprite,
                    fill,
                    stroke,
                } => {
                    let rect = pixel_rect(*rect, layout.scale);
                    let border = (1.5 * layout.scale).round().max(1.) / layout.scale;
                    self.sprite(layout, rect, *sprite, *stroke);
                    self.sprite(layout, rect.inset(border), *sprite, *fill);
                }
                Paint::Shadow {
                    rect,
                    radius,
                    blur,
                    color,
                } => {
                    let rect = pixel_rect(*rect, layout.scale);
                    let half = [
                        rect.width * layout.scale * 0.5,
                        rect.height * layout.scale * 0.5,
                    ];
                    let shape = Shape {
                        center: rect.center(),
                        axis: [1., 0.],
                        half,
                        radius: radius * layout.scale,
                        color: *color,
                        thickness: -blur * layout.scale,
                    };
                    let hole = covered_hole(frame.paint.get(index + 1), shape.center, layout.scale);
                    self.rounded_around(layout, shape, hole);
                }
                Paint::Ring {
                    rect,
                    radius,
                    width,
                    color,
                } => {
                    let rect = pixel_rect(*rect, layout.scale);
                    let half = [
                        rect.width * layout.scale * 0.5,
                        rect.height * layout.scale * 0.5,
                    ];
                    self.rounded(
                        layout,
                        Shape {
                            center: rect.center(),
                            axis: [1., 0.],
                            half,
                            radius: radius * layout.scale,
                            color: *color,
                            thickness: width * layout.scale,
                        },
                    );
                }
                Paint::Sector {
                    sector,
                    width,
                    color,
                } => {
                    self.sector(layout, *sector, *width, *color);
                }
                Paint::SkinFill { rect, color } => {
                    self.quad(layout, *rect, WHITE, *color, layout.bounds)
                }
                Paint::Fill { rect, color } => self.quad(
                    layout,
                    pixel_rect(*rect, layout.scale),
                    WHITE,
                    *color,
                    layout.bounds,
                ),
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
                    opacity,
                } => {
                    if let Some(tile) = self.atlas.thumbnail(*slot, source) {
                        self.quad(
                            layout,
                            *rect,
                            tile,
                            if *selected {
                                [181, 181, 181, *opacity]
                            } else {
                                [255, 255, 255, *opacity]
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
                    fit,
                } => {
                    let label = Label {
                        rect: *rect,
                        value,
                        size: *size,
                        color: *color,
                        align: *align,
                        font: *font,
                        edit: *edit,
                    };
                    if *fit {
                        self.fitted_label(queue, layout, label);
                    } else {
                        self.label(queue, layout, label);
                    }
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
        if matches!(sprite, Sprite::Control | Sprite::Card | Sprite::Thumb) {
            let rect = pixel_rect(rect, layout.scale);
            let half = [
                rect.width * layout.scale * 0.5,
                rect.height * layout.scale * 0.5,
            ];
            let radius = match sprite {
                Sprite::Thumb => half[0].min(half[1]),
                Sprite::Card => RADIUS_CARD * layout.scale,
                _ => RADIUS_CONTROL * layout.scale,
            };
            self.rounded(
                layout,
                Shape {
                    center: rect.center(),
                    axis: [1., 0.],
                    half,
                    radius,
                    color,
                    thickness: 0.,
                },
            );
            return;
        }
        if let Some(icon) = self.atlas.command(sprite, rect.width * layout.scale) {
            self.quad_uv(
                layout,
                pixel_rect(rect, layout.scale),
                icon.edges(),
                color,
                layout.bounds,
            );
            return;
        }
        let tile = self.atlas.sprite(sprite);
        let (border, source_scale) = match sprite {
            Sprite::Top => ([0, 0, 0, 20], 1.),
            Sprite::Bottom => ([0, 20, 0, 0], 1.),
            Sprite::Left => ([0, 0, 20, 0], 1.),
            Sprite::Right => ([20, 0, 0, 0], 1.),
            Sprite::Tool => ([8; 4], 1.),
            Sprite::MicaLight | Sprite::MicaDark => ([17; 4], 1.),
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
        let font_size = label
            .font
            .physical_size(label.size, layout.scale, label.rect.height);
        let line_size = f32::from(font_size) / layout.scale;
        let line_height = 1.18 * line_size;
        let line_count = label.value.split('\n').count() as f32;
        let top = label.rect.center()[1] - line_height * line_count * 0.5;
        let clip = label.rect.intersect(layout.bounds);
        for (line_number, line) in label.value.split('\n').enumerate() {
            let mut baseline = top + line_number as f32 * line_height + line_height * 0.78;
            let mut glyphs: Vec<_> = line
                .chars()
                .map(|character| self.atlas.glyph(queue, character, font_size, label.font))
                .collect();
            let mut advance_px = glyphs.iter().map(|g| g.metrics.advance_width).sum::<f32>();
            if label.font.is_desktop() {
                let available_px = (clip.width * layout.scale).floor();
                if label.edit.is_none() && advance_px > available_px {
                    let ellipsis = self.atlas.glyph(queue, '…', font_size, label.font);
                    let mut used = 0.;
                    glyphs.truncate(
                        glyphs
                            .iter()
                            .take_while(|g| {
                                used += g.metrics.advance_width;
                                used + ellipsis.metrics.advance_width <= available_px
                            })
                            .count(),
                    );
                    if ellipsis.metrics.advance_width <= available_px {
                        glyphs.push(ellipsis);
                    }
                    advance_px = glyphs.iter().map(|g| g.metrics.advance_width).sum();
                }
                let ascent = glyphs
                    .iter()
                    .map(|g| g.metrics.height as i32 + g.metrics.ymin)
                    .max()
                    .unwrap_or(0) as f32;
                let descent = glyphs.iter().map(|g| g.metrics.ymin).min().unwrap_or(0) as f32;
                let min = (clip.y * layout.scale).ceil() + ascent;
                let max = (clip.bottom() * layout.scale).floor() + descent;
                if min <= max {
                    baseline = (baseline * layout.scale).round().clamp(min, max) / layout.scale;
                }
            }
            let width = advance_px / layout.scale;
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
                    let origin = if label.font.is_desktop() {
                        (x * layout.scale).round() / layout.scale
                    } else {
                        x
                    };
                    let rect = Rect::new(
                        origin + metrics.xmin as f32 / layout.scale,
                        baseline - (metrics.height as f32 + metrics.ymin as f32) / layout.scale,
                        tile.width as f32 / layout.scale,
                        tile.height as f32 / layout.scale,
                    );
                    let uv = if label.font.is_desktop() {
                        tile.edges()
                    } else {
                        tile.uv()
                    };
                    self.quad_uv(layout, rect, uv, label.color, clip);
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

    fn fitted_label(&mut self, queue: &gpu::Queue, layout: &Layout, label: Label<'_>) {
        let clip = label.rect.intersect(layout.bounds);
        if clip.width <= 0. || clip.height <= 0. || label.value.trim().is_empty() {
            return;
        }
        let bounds = [clip.width * layout.scale, clip.height * layout.scale];
        let initial_size = label
            .font
            .physical_size(label.size, layout.scale, label.rect.height);
        let rasterize = |atlas: &mut Atlas, size: u16, font: Font| -> Vec<(char, atlas::Glyph)> {
            label
                .value
                .chars()
                .map(|character| {
                    let printable = if character.is_whitespace() && character != '\u{3000}' {
                        ' '
                    } else {
                        character
                    };
                    (character, atlas.glyph(queue, printable, size, font))
                })
                .collect()
        };
        let mut size = initial_size;
        let mut font = label.font;
        let mut glyphs = rasterize(&mut self.atlas, size, font);
        let mut fitted = fit::fit_text(&glyphs, f32::from(size), bounds);
        // Re-rasterize at the actual shrunk pixel size so small wheel labels stay crisp
        // instead of downsampling large glyphs into blurry strokes.
        if fitted.scale < 0.92 {
            let target = (f32::from(size) * fitted.scale)
                .round()
                .clamp(8., f32::from(size)) as u16;
            let refined_font = if target <= 11 && font == Font::Semibold {
                Font::Regular
            } else {
                font
            };
            if target != size || refined_font != font {
                size = target;
                font = refined_font;
                glyphs = rasterize(&mut self.atlas, size, font);
                fitted = fit::fit_text(&glyphs, f32::from(size), bounds);
            }
        }
        let [cx, cy] = clip.center();
        let scale = fitted.scale / layout.scale;
        let top_baseline = cy + fitted.first_baseline() * scale;
        for (index, line) in fitted.lines.iter().enumerate() {
            let baseline = top_baseline + index as f32 * fitted.line_height * scale;
            let mut x = cx - line.center_offset() * scale;
            for (_, glyph) in line.glyphs {
                let metrics = glyph.metrics;
                if let Some(tile) = glyph.tile {
                    let rect = Rect::new(
                        x + metrics.xmin as f32 * scale,
                        baseline - (metrics.height as f32 + metrics.ymin as f32) * scale,
                        tile.width as f32 * scale,
                        tile.height as f32 * scale,
                    );
                    self.quad_uv(layout, rect, tile.edges(), label.color, clip);
                }
                x += metrics.advance_width * scale;
            }
        }
    }

    fn quad(&mut self, layout: &Layout, rect: Rect, tile: Tile, color: Color, clip: Rect) {
        self.quad_uv(layout, rect, tile.uv(), color, clip);
    }
    fn quad_uv(
        &mut self,
        layout: &Layout,
        rect: Rect,
        uv_rect: [f32; 4],
        color: Color,
        clip: Rect,
    ) {
        let visible = rect.intersect(clip);
        if visible.width <= 0. || visible.height <= 0. {
            return;
        }
        let [u0, v0, u1, v1] = uv_rect;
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
            shape: [0.; 4],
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
        let thickness = (width * layout.scale).max(1.);
        self.rounded(
            layout,
            Shape {
                center: [(from[0] + to[0]) * 0.5, (from[1] + to[1]) * 0.5],
                axis: [dx / length, dy / length],
                half: [(length * layout.scale + thickness) * 0.5, thickness * 0.5],
                radius: thickness * 0.5,
                color,
                thickness: 0.,
            },
        );
    }

    /// Interpolate in device pixels so both the inner and outer curve retain fractional coverage.
    fn sector(&mut self, layout: &Layout, sector: Sector, width: f32, color: Color) {
        if sector.outer <= 0. {
            return;
        }
        let outer = sector.outer * layout.scale;
        let thickness = width * layout.scale;
        let distance = outer + 1. + (-thickness).max(0.);
        let [cx, cy] = sector.center;
        let (sin, cos) = sector.angle.sin_cos();
        let parameters = [
            -outer,
            sector.inner * layout.scale,
            sector.half_angle.cos(),
            thickness,
        ];
        let color = normalized_color(color);
        let vertex = |x: f32, y: f32| Vertex {
            position: clip_point(layout, [cx + x / layout.scale, cy + y / layout.scale]),
            uv: [cos * x + sin * y, cos * y - sin * x],
            color,
            shape: parameters,
        };
        let [a, b, c, d] = [
            vertex(-distance, -distance),
            vertex(distance, -distance),
            vertex(distance, distance),
            vertex(-distance, distance),
        ];
        self.vertices.extend([a, b, c, a, c, d]);
    }

    fn rounded(&mut self, layout: &Layout, shape: Shape) {
        self.rounded_around(layout, shape, None);
    }

    /// Emit a rounded shape, or only the bands around `hole` when an opaque surface hides the rest.
    fn rounded_around(&mut self, layout: &Layout, shape: Shape, hole: Option<[f32; 4]>) {
        if shape.half[0] <= 0. || shape.half[1] <= 0. {
            return;
        }
        let shape = Shape {
            radius: shape.radius.min(shape.half[0]).min(shape.half[1]),
            ..shape
        };
        let margin = if shape.thickness < 0. {
            1. - shape.thickness
        } else {
            1.
        };
        let [x, y] = [shape.half[0] + margin, shape.half[1] + margin];
        let hole = hole.map(|hole| {
            [
                hole[0].max(-x),
                hole[1].max(-y),
                hole[2].min(x),
                hole[3].min(y),
            ]
        });
        let [hx0, hy0, hx1, hy1] = match hole {
            Some([hx0, hy0, hx1, hy1]) if hx1 > hx0 && hy1 > hy0 => [hx0, hy0, hx1, hy1],
            _ => return self.rounded_part(layout, &shape, [-x, -y], [x, y]),
        };
        for (from, to) in [
            ([-x, -y], [x, hy0]),
            ([-x, hy1], [x, y]),
            ([-x, hy0], [hx0, hy1]),
            ([hx1, hy0], [x, hy1]),
        ] {
            self.rounded_part(layout, &shape, from, to);
        }
    }

    /// One quad of a rounded shape, given as a rectangle in the shape's own device-pixel space.
    fn rounded_part(&mut self, layout: &Layout, shape: &Shape, from: [f32; 2], to: [f32; 2]) {
        if to[0] <= from[0] || to[1] <= from[1] {
            return;
        }
        let color = normalized_color(shape.color);
        let vertex = |x: f32, y: f32| Vertex {
            position: clip_point(
                layout,
                [
                    shape.center[0] + (shape.axis[0] * x - shape.axis[1] * y) / layout.scale,
                    shape.center[1] + (shape.axis[1] * x + shape.axis[0] * y) / layout.scale,
                ],
            ),
            uv: [x, y],
            color,
            shape: [shape.half[0], shape.half[1], shape.radius, shape.thickness],
        };
        let [a, b, c, d] = [
            vertex(from[0], from[1]),
            vertex(to[0], from[1]),
            vertex(to[0], to[1]),
            vertex(from[0], to[1]),
        ];
        self.vertices.extend([a, b, c, a, c, d]);
    }
}

/// A rounded shape measured in device pixels. A positive thickness draws a ring inside the edge;
/// a negative one draws a soft shadow that fades out over that distance.
#[derive(Clone, Copy)]
struct Shape {
    center: [f32; 2],
    axis: [f32; 2],
    half: [f32; 2],
    radius: f32,
    color: Color,
    thickness: f32,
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

/// The part of a shadow that an opaque card drawn right after it hides, in the shadow's device-pixel
/// space. Skipping it changes no pixel: the card covers the whole hole.
fn covered_hole(next: Option<&Paint>, center: [f32; 2], scale: f32) -> Option<[f32; 4]> {
    let Some(Paint::Surface {
        rect,
        sprite: Sprite::Card,
        fill,
        stroke,
    }) = next
    else {
        return None;
    };
    let radius = RADIUS_CARD * scale;
    if fill[3] != 255 || stroke[3] != 255 || radius < 2. {
        return None;
    }
    // Stay inside the rounded corners and clear of the antialiased edge.
    let cover = pixel_rect(*rect, scale).inset((radius + 1.) / scale);
    if cover.width <= 0. || cover.height <= 0. {
        return None;
    }
    Some([
        (cover.x - center[0]) * scale,
        (cover.y - center[1]) * scale,
        (cover.right() - center[0]) * scale,
        (cover.bottom() - center[1]) * scale,
    ])
}

/// Snap opposite edges together and keep thin rules at least one device pixel wide.
fn pixel_rect(rect: Rect, scale: f32) -> Rect {
    let snap = |v: f32| (v * scale).round() / scale;
    let x = snap(rect.x);
    let y = snap(rect.y);
    let span = |end: f32, start: f32, size: f32| {
        if size > 0. {
            (snap(end) - start).max(1. / scale)
        } else {
            0.
        }
    };
    Rect::new(
        x,
        y,
        span(rect.right(), x, rect.width),
        span(rect.bottom(), y, rect.height),
    )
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
