mod atlas;
#[cfg(test)]
pub(super) use atlas::default_sprite_paths;
mod fit;
mod hud_fallback;
mod text;

use std::{io, ops::Range, path::Path, sync::Arc};

use arco_presentation::ui::{
    Align, Color, Corners, EditMark, Font, Frame, LayerTransform, Layout, Paint, RADIUS_CARD,
    RADIUS_CONTROL, Rect, Sector, Sprite, SurfaceKind, TextEffect, TextField,
};
use atlas::{Atlas, Tile, WHITE};
use wgpu as gpu;
use winit::window::Window;

use super::RING_SLOTS;

#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct Vertex {
    position: [f32; 2],
    uv: [f32; 2],
    color: [f32; 4],
    shape: [f32; 4],
    border: [f32; 4],
}

pub struct UiPass {
    atlas: Atlas,
    binding: gpu::BindGroup,
    backdrop: Option<gpu::BindGroup>,
    atlas_view: gpu::TextureView,
    sampler: gpu::Sampler,
    pipeline: gpu::RenderPipeline,
    buffers: [gpu::Buffer; RING_SLOTS],
    cached_fingerprint: Option<u64>,
    cached_slot: usize,
    batches: Vec<(Option<[u32; 4]>, Range<u32>)>,
    vertices: Vec<Vertex>,
    layer_transform: Option<LayerTransform>,
    text_caret: Option<TextCaret>,
}

struct TextCaret {
    mark: EditMark,
    value: String,
    scale: f32,
    inverse: Option<LayerTransform>,
    origin: f32,
    font: Font,
    size: u16,
    width: f32,
    scroll: f32,
    midpoints: Vec<f32>,
}

impl TextCaret {
    fn matches(&self, value: &str, mark: EditMark) -> bool {
        self.mark.field == mark.field
            && self.value == value
            && self.mark.preedit == mark.preedit
            && (!mark.preedit || self.mark.selection == mark.selection)
    }

    fn index(&self, point: [f32; 2]) -> usize {
        let x = local_text_x(point, self.scale, self.inverse);
        caret_index(&self.midpoints, x - self.origin)
    }
}

fn local_text_x(point: [f32; 2], scale: f32, inverse: Option<LayerTransform>) -> f32 {
    inverse.map_or(point, |transform| transform.point(point))[0] * scale
}

fn caret_index(midpoints: &[f32], x: f32) -> usize {
    midpoints
        .iter()
        .position(|&mid| x < mid)
        .unwrap_or(midpoints.len())
}

impl UiPass {
    pub(super) fn measure_label_width(
        &mut self,
        queue: &gpu::Queue,
        locale: arco_presentation::ui::FontLocale,
        value: &str,
        size: u16,
        font: Font,
    ) -> f32 {
        self.atlas.begin_frame(locale);
        self.cached_fingerprint = None;
        let label = Label {
            rect: Rect::default(),
            value,
            size: f32::from(size),
            color: [255; 4],
            align: Align::Right,
            font,
            edit: None,
        };
        let glyphs = self.label_glyphs(queue, label, size, font);
        fit::Line::measure(&glyphs).span.width(label.align)
    }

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
                    attributes: &gpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4],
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
        let placeholder = device
            .create_texture(&gpu::TextureDescriptor {
                label: Some("Transparent backdrop"),
                size: gpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                format: gpu::TextureFormat::Rgba8Unorm,
                usage: gpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let binding = ui_binding(device, &pipeline, &view, &sampler, &placeholder);
        Ok(Self {
            atlas,
            binding,
            backdrop: None,
            atlas_view: view,
            sampler,
            pipeline,
            buffers: std::array::from_fn(|_| vertex_buffer(device, 65536)),
            cached_fingerprint: None,
            cached_slot: RING_SLOTS - 1,
            batches: Vec::new(),
            vertices: Vec::new(),
            layer_transform: None,
            text_caret: None,
        })
    }

    pub(super) fn set_backdrop(&mut self, device: &gpu::Device, view: Option<&gpu::TextureView>) {
        self.backdrop = view.map(|view| {
            ui_binding(
                device,
                &self.pipeline,
                &self.atlas_view,
                &self.sampler,
                view,
            )
        });
    }

    pub fn set_cover(&mut self, queue: &gpu::Queue, cover: Option<&Path>) {
        self.atlas.set_cover(queue, cover);
        self.cached_fingerprint = None;
    }

    pub fn set_skin(&mut self, queue: &gpu::Queue, root: &Path) {
        self.atlas.set_skin(queue, root);
        self.cached_fingerprint = None;
    }

    pub(super) fn reload_thumbnails(&mut self) {
        self.atlas.reload_thumbnails();
        self.cached_fingerprint = None;
    }

    pub(super) fn prepare_thumbnails(
        &mut self,
        window: &Arc<Window>,
        queue: &gpu::Queue,
        frame: &Frame,
    ) -> bool {
        let changed = self.atlas.prepare_thumbnails(window, queue, frame);
        if changed {
            self.cached_fingerprint = None;
        }
        changed
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "shares encoder and GPU resources with frame composition"
    )]
    pub(super) fn encode_into(
        &mut self,
        encoder: &mut gpu::CommandEncoder,
        device: &gpu::Device,
        queue: &gpu::Queue,
        target: &gpu::TextureView,
        layout: &Layout,
        frame: &Frame,
        fingerprint: Option<u64>,
        acrylic: bool,
    ) {
        if fingerprint.is_none() || fingerprint != self.cached_fingerprint {
            self.upload_vertices(device, queue, layout, frame, fingerprint);
        }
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
            let binding = if acrylic {
                self.backdrop.as_ref().unwrap_or(&self.binding)
            } else {
                &self.binding
            };
            pass.set_bind_group(0, binding, &[]);
            pass.set_vertex_buffer(0, self.buffers[self.cached_slot].slice(..));
            let full = scissor(layout, layout.bounds);
            for (clip, range) in &self.batches {
                let [x, y, width, height] = clip.unwrap_or(full);
                if width > 0 && height > 0 {
                    pass.set_scissor_rect(x, y, width, height);
                    pass.draw(range.clone(), 0..1);
                }
            }
        }
    }

    fn upload_vertices(
        &mut self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        layout: &Layout,
        frame: &Frame,
        fingerprint: Option<u64>,
    ) {
        self.atlas.begin_frame(frame.font_locale);
        self.build_vertices(queue, layout, frame, true);
        if self.atlas.restart_glyph_layout() {
            // Discard every UV from the old shelf before submitting any vertices.
            self.build_vertices(queue, layout, frame, false);
        }
        self.cached_slot = (self.cached_slot + 1) % RING_SLOTS;
        let buffer = &mut self.buffers[self.cached_slot];
        let bytes = bytemuck::cast_slice(&self.vertices);
        if bytes.len() as u64 > buffer.size() {
            *buffer = vertex_buffer(device, (bytes.len() as u64).next_power_of_two());
        }
        if !bytes.is_empty() {
            queue.write_buffer(buffer, 0, bytes);
        }
        // A full shelf can still be retried on a later composition, as before.
        self.cached_fingerprint = fingerprint.filter(|_| !self.atlas.glyph_shelf_full());
    }

    fn build_vertices(
        &mut self,
        queue: &gpu::Queue,
        layout: &Layout,
        frame: &Frame,
        retry_on_full: bool,
    ) {
        self.vertices.clear();
        self.batches.clear();
        let mut batch_start = 0;
        let mut active = None;
        let mut clips: Vec<Rect> = Vec::new();
        self.layer_transform = None;
        let previous_caret = self.text_caret.take();
        for (index, paint) in frame.paint.iter().enumerate() {
            match paint {
                Paint::Surface {
                    rect,
                    sprite,
                    fill,
                    stroke,
                } => {
                    let radius = match sprite {
                        Sprite::Control => RADIUS_CONTROL,
                        Sprite::Thumb => rect.height * 0.5,
                        _ => RADIUS_CARD,
                    };
                    let accent = (stroke[0] > stroke[1].saturating_add(18)
                        && stroke[2] > stroke[1].saturating_add(32))
                        && (fill[0] > fill[1].saturating_add(18)
                            && fill[2] > fill[1].saturating_add(32));
                    self.surface(
                        layout,
                        *rect,
                        radius,
                        *fill,
                        *stroke,
                        if accent { 6. } else { 2. },
                        Corners::All,
                    );
                }
                Paint::Clip(clip) => {
                    let end = self.vertices.len() as u32;
                    if end > batch_start {
                        self.batches.push((active, batch_start..end));
                    }
                    batch_start = end;
                    if let Some(rect) = clip {
                        let rect = self
                            .layer_transform
                            .map_or(*rect, |transform| transform.rect(*rect));
                        clips.push(clips.last().map_or(rect, |outer| outer.intersect(rect)));
                    } else {
                        clips.pop();
                    }
                    active = clips.last().map(|rect| scissor(layout, *rect));
                }
                Paint::Transform(transform) => self.layer_transform = *transform,
                Paint::Material {
                    rect,
                    kind,
                    color,
                    corners,
                } => {
                    let (radius, code) = match kind {
                        SurfaceKind::Acrylic if frame.acrylic_enabled() => (RADIUS_CARD, 3.),
                        SurfaceKind::MicaBar => (0., 4.),
                        SurfaceKind::Scrim if frame.acrylic_enabled() => (0., 5.),
                        SurfaceKind::Acrylic => (RADIUS_CARD, 2.),
                        SurfaceKind::Scrim => (0., 7.),
                        SurfaceKind::Matte => (RADIUS_CARD, 7.),
                    };
                    self.surface(layout, *rect, radius, *color, [0; 4], code, *corners);
                }
                Paint::Shadow {
                    rect,
                    corners,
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
                        corners: *corners,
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
                            thickness: (width * layout.scale).round().max(1.),
                            corners: Corners::All,
                        },
                    );
                }
                Paint::Sector {
                    sector,
                    width,
                    color,
                    acrylic,
                } => {
                    self.sector(
                        layout,
                        *sector,
                        *width,
                        *color,
                        *acrylic && frame.acrylic_enabled(),
                    );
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
                Paint::ImageClipped {
                    rect,
                    sprite,
                    color,
                    uv,
                } => {
                    let tile = self.atlas.sprite(*sprite);
                    let [tu0, tv0, tu1, tv1] = tile.uv();
                    let sub_uv = [
                        tu0 + (tu1 - tu0) * uv[0],
                        tv0 + (tv1 - tv0) * uv[1],
                        tu0 + (tu1 - tu0) * uv[2],
                        tv0 + (tv1 - tv0) * uv[3],
                    ];
                    self.quad_uv(layout, *rect, sub_uv, *color, layout.bounds);
                }
                Paint::Thumbnail {
                    rect,
                    slot,
                    source,
                    selected: _,
                    opacity,
                } => {
                    if let Some(tile) = self.atlas.thumbnail(*slot, source) {
                        self.quad(
                            layout,
                            *rect,
                            tile,
                            [255, 255, 255, *opacity],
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
                        self.label(queue, layout, label, previous_caret.as_ref());
                    }
                }
                Paint::HudLabel {
                    rect,
                    value,
                    size,
                    spacing,
                    color,
                    effect,
                    align,
                    font,
                    tabular,
                    compress,
                } => {
                    self.hud_label(
                        queue,
                        layout,
                        HudLabel {
                            rect: *rect,
                            value,
                            size: *size,
                            spacing: *spacing,
                            color: *color,
                            effect: *effect,
                            align: *align,
                            font: *font,
                            tabular: *tabular,
                            compress: *compress,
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
            if retry_on_full && self.atlas.glyph_shelf_full() {
                break;
            }
        }
        let end = self.vertices.len() as u32;
        if end > batch_start {
            self.batches.push((active, batch_start..end));
        }
    }

    fn layer_clip_point(&self, layout: &Layout, point: [f32; 2]) -> [f32; 2] {
        clip_point(
            layout,
            self.layer_transform
                .map_or(point, |layer| layer.point(point)),
        )
    }

    fn label_clip(&self, layout: &Layout, rect: Rect) -> Rect {
        if self.layer_transform.is_some() {
            rect
        } else {
            rect.intersect(layout.bounds)
        }
    }

    pub(super) fn text_caret_index(
        &self,
        value: &str,
        mark: EditMark,
        pointer: [f64; 2],
    ) -> Option<usize> {
        let caret = self.text_caret.as_ref()?;
        caret
            .matches(value, mark)
            .then(|| caret.index(pointer.map(|coord| coord as f32 / caret.scale)))
    }

    pub(super) fn measure_text_caret(
        &mut self,
        queue: &gpu::Queue,
        layout: &Layout,
        frame: &Frame,
        field: TextField,
        point: [f32; 2],
    ) -> Option<usize> {
        let mut transform = None;
        let mut target = None;
        for paint in &frame.paint {
            match paint {
                Paint::Transform(layer) => transform = *layer,
                Paint::Label {
                    rect,
                    value,
                    size,
                    color,
                    align,
                    font,
                    edit: Some(edit),
                    ..
                } if edit.field == field => {
                    target = Some((
                        transform,
                        Label {
                            rect: *rect,
                            value,
                            size: *size,
                            color: *color,
                            align: *align,
                            font: *font,
                            edit: Some(*edit),
                        },
                    ));
                }
                _ => {}
            }
        }
        let (transform, label) = target?;
        let clip = if transform.is_some() {
            label.rect
        } else {
            label.rect.intersect(layout.bounds)
        };
        if clip.width <= 0. || clip.height <= 0. {
            return None;
        }
        self.atlas.begin_frame(frame.font_locale);
        self.cached_fingerprint = None;
        let size = Font::physical_size(label.size, layout.scale);
        let glyphs = self.label_glyphs(queue, label, size, label.font);
        let line = fit::Line::measure(&glyphs);
        let x = local_text_x(point, layout.scale, transform.map(LayerTransform::inverse));
        let origin = label.edit_origin(layout, clip, &line, label.origin(layout, &line));
        let mut midpoints = line.caret_midpoints();
        Some(
            midpoints
                .position(|mid| x - origin < mid)
                .unwrap_or(glyphs.len()),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn surface(
        &mut self,
        layout: &Layout,
        rect: Rect,
        radius: f32,
        fill: Color,
        stroke: Color,
        kind: f32,
        corners: Corners,
    ) {
        let rect = pixel_rect(rect, layout.scale);
        let [x, y] = [
            rect.width * layout.scale * 0.5,
            rect.height * layout.scale * 0.5,
        ];
        if x <= 0. || y <= 0. {
            return;
        }
        let center = rect.center();
        let vertex = |dx, dy| Vertex {
            position: self.layer_clip_point(
                layout,
                [center[0] + dx / layout.scale, center[1] + dy / layout.scale],
            ),
            uv: [dx, dy],
            color: normalized_color(fill),
            shape: [
                x,
                y,
                (radius * layout.scale).min(x).min(y),
                1000. + kind + 16. * f32::from(corners as u8),
            ],
            border: normalized_color(stroke),
        };
        let [x, y] = [x + 1., y + 1.];
        let [a, b, c, d] = [vertex(-x, -y), vertex(x, -y), vertex(x, y), vertex(-x, y)];
        self.vertices.extend([a, b, c, a, c, d]);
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
                    corners: Corners::All,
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

    fn hud_label(&mut self, queue: &gpu::Queue, layout: &Layout, label: HudLabel<'_>) {
        let clip = self.label_clip(layout, label.rect);
        if clip.width <= 0. || clip.height <= 0. || label.value.is_empty() {
            return;
        }
        let size = Font::physical_size(label.size, layout.scale);
        let glyphs: Vec<(char, atlas::Glyph)> = label
            .value
            .chars()
            .map(|ch| {
                if ch.is_whitespace() && ch != '\u{3000}' {
                    ' '
                } else {
                    ch
                }
            })
            .map(|ch| (ch, self.atlas.glyph(queue, ch, size, label.font)))
            .collect();
        let cell_width = label.tabular.then(|| {
            let max_advance = ('0'..='9')
                .map(|digit| {
                    self.atlas
                        .glyph(queue, digit, size, label.font)
                        .metrics
                        .advance_width
                })
                .fold(0.0_f32, f32::max);
            (max_advance * 0.95).round().max(1.0)
        });
        let edges = [
            label.rect.x * layout.scale,
            label.rect.right() * layout.scale,
        ];
        let layout_run = layout_hud_run(
            &glyphs,
            cell_width,
            label.spacing * layout.scale,
            label.align,
            edges,
            |left, right| self.atlas.kern(left, right, size, label.font),
        );
        let compression = layout_run.compression(label.compress, label.align, edges);
        // Center optically on cap-height ('0' for digits, 'H' for mixed text) so labels with or
        // without descenders (e.g. "Beyond 11" vs "Future 10") share the exact same baseline.
        let reference_ch = if label.tabular || matches!(label.font, Font::Score | Font::SkinCombo) {
            '0'
        } else {
            'H'
        };
        let reference = self.atlas.glyph(queue, reference_ch, size, label.font);
        let bounds = if reference.tile.is_some() {
            [
                -(reference.metrics.height as f32 + reference.metrics.ymin as f32),
                -(reference.metrics.ymin as f32),
            ]
        } else {
            self.atlas.line_bounds(label.font, size)
        };
        let mut vertical = fit::VerticalBounds::default();
        vertical.include(bounds, 0.0);
        let cy = label.rect.center()[1] * layout.scale;
        let baseline = (cy + vertical.center_offset()).round();
        let embolden_combo = label.font == Font::SkinCombo
            && matches!(label.effect, TextEffect::None)
            && self.atlas.combo_embolden();
        let dilation_radius = match label.effect {
            // Expand each edge of GeosansLight to match Arcade-One's GeosansLight-Bold weight.
            TextEffect::None if embolden_combo => Some((f32::from(size) * 0.006).clamp(0.5, 2.5)),
            TextEffect::Outline { radius, .. }
            | TextEffect::OutlineShadow {
                outline_radius: radius,
                ..
            } => Some((radius * layout.scale).clamp(0.55, 3.0)),
            TextEffect::None | TextEffect::Shadow { .. } => None,
        };
        let dilated_glyphs: Vec<(char, atlas::Glyph)> = if let Some(radius) = dilation_radius {
            let radius_tenths = (radius * 10.0).round() as u16;
            glyphs
                .iter()
                .map(|&(ch, _)| {
                    (
                        ch,
                        self.atlas
                            .dilated_glyph(queue, ch, size, label.font, radius_tenths),
                    )
                })
                .collect()
        } else {
            Vec::new()
        };

        let effect_clip = if compression.is_some() {
            hud_outline_clip(label.rect, layout.bounds, dilation_radius, layout.scale)
        } else {
            layout.bounds
        };
        let mut draw_glyphs =
            |list: &[(char, atlas::Glyph)], offset: [f32; 2], color: Color, clip| {
                for ((&(ch, glyph), &cursor), &(_, base)) in
                    list.iter().zip(&layout_run.positions).zip(&glyphs)
                {
                    if let Some(tile) = glyph.tile {
                        let metrics = glyph.metrics;
                        // Apply symmetric padding after snapping the base position.
                        let ink_x = hud_ink_x(
                            cursor,
                            base.metrics,
                            cell_width.filter(|_| ch.is_ascii_digit()),
                        );
                        let padding_offset = (metrics.xmin - base.metrics.xmin) as f32;
                        let top = baseline - (metrics.height as f32 + metrics.ymin as f32);
                        let (position, size) = if let Some(compression) = compression {
                            let [sx, sy] = compression.scale;
                            (
                                [
                                    compression.x(ink_x + padding_offset) + offset[0],
                                    cy + (top - cy) * sy + offset[1],
                                ],
                                [tile.width as f32 * sx, tile.height as f32 * sy],
                            )
                        } else {
                            (
                                [
                                    layout_run.start_x + ink_x + padding_offset + offset[0],
                                    top + offset[1],
                                ],
                                [tile.width as f32, tile.height as f32],
                            )
                        };
                        let rect = device_rect(layout, position, size);
                        self.quad_uv(layout, rect, tile.edges(), color, clip);
                    }
                }
            };

        match label.effect {
            TextEffect::None => {}
            TextEffect::Shadow { color, offset } => {
                let [dx, dy] = offset;
                let shadow_clip = Rect::new(
                    label.rect.x + dx.min(0.0),
                    label.rect.y + dy.min(0.0),
                    label.rect.width + dx.abs(),
                    label.rect.height + dy.abs(),
                )
                .intersect(layout.bounds);
                let px_offset = offset.map(|v| v * layout.scale);
                draw_glyphs(
                    &glyphs,
                    px_offset,
                    hud_effect_color(color, label.color[3]),
                    shadow_clip,
                );
            }
            TextEffect::Outline { color, .. } => {
                draw_glyphs(
                    &dilated_glyphs,
                    [0.0, 0.0],
                    hud_effect_color(color, label.color[3]),
                    effect_clip,
                );
            }
            TextEffect::OutlineShadow {
                outline,
                shadow,
                shadow_offset,
                ..
            } => {
                draw_glyphs(
                    &dilated_glyphs,
                    shadow_offset.map(|offset| offset * layout.scale),
                    hud_effect_color(shadow, label.color[3]),
                    effect_clip,
                );
                draw_glyphs(
                    &dilated_glyphs,
                    [0.0, 0.0],
                    hud_effect_color(outline, label.color[3]),
                    effect_clip,
                );
            }
        }
        // Use one silhouette pass so overlapping masks cannot change Combo's opacity.
        let face = if embolden_combo {
            &dilated_glyphs
        } else {
            &glyphs
        };
        draw_glyphs(face, [0.0, 0.0], label.color, clip);
    }

    fn label(
        &mut self,
        queue: &gpu::Queue,
        layout: &Layout,
        label: Label<'_>,
        previous: Option<&TextCaret>,
    ) {
        let clip = self.label_clip(layout, label.rect);
        if clip.width <= 0. || clip.height <= 0. {
            return;
        }

        let em = label.size * layout.scale;
        let size = Font::physical_size(label.size, layout.scale);
        let glyphs = self.label_glyphs(queue, label, size, label.font);
        let pixel_width = clip.width * layout.scale;
        let line_height = em * 1.18;
        let mut vertical = fit::VerticalBounds::default();
        let mut needs_fit = false;
        let lines: Vec<_> = fit::paragraphs(&glyphs)
            .enumerate()
            .map(|(index, glyphs)| {
                let line = fit::Line::measure(glyphs);
                needs_fit |= line.span.width(label.align) > pixel_width;
                vertical.include(
                    line.span
                        .vertical
                        .unwrap_or_else(|| self.atlas.line_bounds(label.font, size)),
                    index as f32 * line_height,
                );
                line
            })
            .collect();

        if needs_fit && label.font.is_desktop() && label.edit.is_none() {
            self.fitted_label(queue, layout, label);
            return;
        }
        let cy = label.rect.center()[1] * layout.scale;
        for (index, line) in lines.iter().enumerate() {
            let baseline = (cy + vertical.center_offset() + index as f32 * line_height).round();
            let origin = label.origin(layout, line);
            let mut x = origin;
            let mut caret = None;
            if let Some(edit) = label.edit {
                let advance = |index| line.advance_at(index).round();
                let cursor = advance(edit.cursor);
                let scroll = previous
                    .filter(|previous| {
                        previous.matches(label.value, edit)
                            && previous.size == size
                            && previous.font == label.font
                            && previous.width == pixel_width
                    })
                    .map_or(0., |previous| previous.scroll);
                x = label.edit_origin(layout, clip, line, origin + scroll);
                self.text_caret = Some(TextCaret {
                    mark: edit,
                    value: label.value.to_owned(),
                    scale: layout.scale,
                    inverse: self.layer_transform.map(LayerTransform::inverse),
                    origin: x,
                    font: label.font,
                    size,
                    width: pixel_width,
                    scroll: x - origin,
                    midpoints: line.caret_midpoints().collect(),
                });
                let [begin, end] = edit.selection.map(advance);
                let mark_y = if edit.preedit {
                    baseline + line.span.vertical.unwrap_or_default()[1] + 1.
                } else {
                    cy - em * 0.5
                };
                let marking = device_rect(
                    layout,
                    [x + begin, mark_y],
                    [end - begin, if edit.preedit { 1. } else { em }],
                );
                let mark_color = if edit.preedit {
                    [64, 49, 85, 255]
                } else {
                    [192, 169, 215, 180]
                };
                self.quad(
                    layout,
                    marking,
                    WHITE,
                    hud_effect_color(mark_color, label.color[3]),
                    clip,
                );
                caret = Some(x + cursor);
            }
            self.draw_text_line(
                queue,
                layout,
                line,
                [x, baseline, 1.],
                (label.font, size),
                (label.color, clip),
            );
            if let Some(x) = caret {
                self.quad(
                    layout,
                    device_rect(layout, [x, cy - em * 0.5], [1.3, em]),
                    WHITE,
                    label.color,
                    clip,
                );
            }
        }
    }

    fn fitted_label(&mut self, queue: &gpu::Queue, layout: &Layout, label: Label<'_>) {
        let clip = self.label_clip(layout, label.rect);
        if clip.width <= 0. || clip.height <= 0. || label.value.trim().is_empty() {
            return;
        }
        let bounds = [clip.width * layout.scale, clip.height * layout.scale];
        let mut size = Font::physical_size(label.size, layout.scale);
        let mut em = label.size * layout.scale;
        let mut font = label.font;
        loop {
            let glyphs = self.label_glyphs(queue, label, size, font);
            let fitted = fit::fit_text(&glyphs, em, bounds, self.atlas.line_bounds(font, size));
            if fitted.scale < 1. && size > 1 {
                // Keep glyphs at native resolution by rasterizing the reduced em.
                size = (f32::from(size) * fitted.scale).floor().max(1.) as u16;
                em = f32::from(size);
                if size <= 8 && font == Font::Semibold {
                    font = Font::Regular;
                }
                continue;
            }
            let cy = label.rect.center()[1] * layout.scale;
            let edges = [
                label.rect.x * layout.scale,
                label.rect.right() * layout.scale,
            ];
            let baseline = cy + fitted.first_baseline() * fitted.scale;
            for (index, line) in fitted.lines.iter().enumerate() {
                let offset = match label.align {
                    Align::Left => -line.span.horizontal.unwrap_or_default()[0],
                    align => line.span.origin(align, [0.; 2]),
                };
                let anchor = match label.align {
                    Align::Left => edges[0],
                    Align::Center => (edges[0] + edges[1]) * 0.5,
                    Align::Right => edges[1],
                };
                let mut origin = [
                    anchor + offset * fitted.scale,
                    baseline + index as f32 * fitted.line_height * fitted.scale,
                ];
                if fitted.scale == 1. && !font.is_desktop() {
                    origin = origin.map(f32::round);
                }
                self.draw_text_line(
                    queue,
                    layout,
                    line,
                    [origin[0], origin[1], fitted.scale],
                    (font, size),
                    (label.color, clip),
                );
            }
            break;
        }
    }

    fn label_glyphs(
        &mut self,
        queue: &gpu::Queue,
        label: Label<'_>,
        size: u16,
        font: Font,
    ) -> Vec<fit::Glyph> {
        let font = if font == Font::Tabular {
            Font::Regular
        } else {
            font
        };
        let cell = (label.font == Font::Tabular).then(|| {
            ('0'..='9')
                .map(|digit| {
                    self.atlas
                        .glyph(queue, digit, size, font)
                        .metrics
                        .advance_width
                })
                .fold(0., f32::max)
                .ceil()
        });
        let mut previous = None;
        label
            .value
            .chars()
            .map(|character| {
                let character = if label.edit.is_some() && character == '\n' {
                    ' '
                } else {
                    character
                };
                let printable = if character.is_whitespace() && character != '\u{3000}' {
                    ' '
                } else {
                    character
                };
                let desktop = font.is_desktop();
                let digit_cell = cell.filter(|_| printable.is_ascii_digit());
                let kern_before = previous
                    .replace(printable)
                    .filter(|left: &char| {
                        desktop
                            && digit_cell.is_none()
                            && !(cell.is_some() && left.is_ascii_digit())
                    })
                    .map_or(0., |left| self.atlas.kern(left, printable, size, font));
                fit::Glyph {
                    character,
                    printable,
                    raster: self.atlas.glyph(queue, printable, size, font),
                    kern_before,
                    desktop,
                    digit_cell,
                }
            })
            .collect()
    }

    fn draw_text_line(
        &mut self,
        queue: &gpu::Queue,
        layout: &Layout,
        line: &fit::Line<'_>,
        [x, baseline, scale]: [f32; 3],
        (font, size): (Font, u16),
        (color, clip): (Color, Rect),
    ) {
        let font = if font == Font::Tabular {
            Font::Regular
        } else {
            font
        };
        for (advance, glyph) in line.glyphs() {
            let position = x + (advance + glyph.ink_offset()) * scale;
            let (position, baseline, raster) = if glyph.desktop && scale == 1. {
                let (pixel, phase) = text::subpixel_x(position);
                let raster = if phase == 0 || glyph.raster.metrics.width == 0 {
                    glyph.raster
                } else {
                    self.atlas
                        .glyph_at(queue, glyph.printable, size, font, phase)
                };
                (pixel, baseline.round(), raster)
            } else {
                (position, baseline, glyph.raster)
            };
            let metrics = raster.metrics;
            if let Some(tile) = raster.tile {
                let rect = device_rect(
                    layout,
                    [
                        position + metrics.xmin as f32 * scale,
                        baseline - (metrics.height as f32 + metrics.ymin as f32) * scale,
                    ],
                    [tile.width as f32 * scale, tile.height as f32 * scale],
                );
                self.textured_quad(layout, rect, tile.edges(), color, clip, glyph.desktop);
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
        self.textured_quad(layout, rect, uv_rect, color, clip, false);
    }

    fn textured_quad(
        &mut self,
        layout: &Layout,
        rect: Rect,
        uv_rect: [f32; 4],
        color: Color,
        clip: Rect,
        desktop_text: bool,
    ) {
        let clip = match self.layer_transform {
            Some(transform) if clip == layout.bounds => transform.inverse().rect(clip),
            _ => clip,
        };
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
            position: self.layer_clip_point(layout, [x, y]),
            uv: uv(x, y),
            shape: [0., 0., 0., u8::from(desktop_text) as f32],
            border: [0.; 4],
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
                corners: Corners::All,
            },
        );
    }

    /// Interpolate in device pixels so both the inner and outer curve retain fractional coverage.
    fn sector(&mut self, layout: &Layout, sector: Sector, width: f32, color: Color, acrylic: bool) {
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
            position: self.layer_clip_point(layout, [cx + x / layout.scale, cy + y / layout.scale]),
            uv: [cos * x + sin * y, cos * y - sin * x],
            color,
            shape: parameters,
            border: [f32::from(u8::from(acrylic)), 0., 0., 0.],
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
            position: self.layer_clip_point(
                layout,
                [
                    shape.center[0] + (shape.axis[0] * x - shape.axis[1] * y) / layout.scale,
                    shape.center[1] + (shape.axis[1] * x + shape.axis[0] * y) / layout.scale,
                ],
            ),
            uv: [x, y],
            color,
            shape: [shape.half[0], shape.half[1], shape.radius, shape.thickness],
            border: [f32::from(shape.corners as u8), 0., 0., 0.],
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

fn ui_binding(
    device: &gpu::Device,
    pipeline: &gpu::RenderPipeline,
    atlas: &gpu::TextureView,
    sampler: &gpu::Sampler,
    backdrop: &gpu::TextureView,
) -> gpu::BindGroup {
    use gpu::BindingResource::{Sampler, TextureView};
    device.create_bind_group(&gpu::BindGroupDescriptor {
        label: Some("Editor UI textures"),
        layout: &pipeline.get_bind_group_layout(0),
        entries: &[
            gpu::BindGroupEntry {
                binding: 0,
                resource: TextureView(atlas),
            },
            gpu::BindGroupEntry {
                binding: 1,
                resource: Sampler(sampler),
            },
            gpu::BindGroupEntry {
                binding: 2,
                resource: TextureView(backdrop),
            },
            gpu::BindGroupEntry {
                binding: 3,
                resource: Sampler(sampler),
            },
        ],
    })
}

fn scissor(layout: &Layout, rect: Rect) -> [u32; 4] {
    let rect = rect.intersect(layout.bounds);
    let [width, height] = layout.size;
    let x = (rect.x * layout.scale).round().clamp(0., width as f32) as u32;
    let y = (rect.y * layout.scale).round().clamp(0., height as f32) as u32;
    let right = (rect.right() * layout.scale)
        .round()
        .clamp(x as f32, width as f32) as u32;
    let bottom = (rect.bottom() * layout.scale)
        .round()
        .clamp(y as f32, height as f32) as u32;
    [x, y, right - x, bottom - y]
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
    corners: Corners,
}

#[derive(Clone, Copy)]
struct Label<'a> {
    rect: Rect,
    value: &'a str,
    size: f32,
    color: Color,
    align: Align,
    font: Font,
    edit: Option<EditMark>,
}

impl Label<'_> {
    fn origin(&self, layout: &Layout, line: &fit::Line<'_>) -> f32 {
        let edges = [self.rect.x, self.rect.right()].map(|x| x * layout.scale);
        line.origin(self.align, edges, !self.font.is_desktop())
    }

    fn edit_origin(&self, layout: &Layout, clip: Rect, line: &fit::Line<'_>, origin: f32) -> f32 {
        self.edit.map_or(origin, |edit| {
            let bounds = [clip.x, clip.right()].map(|x| x * layout.scale);
            fit::edit_origin(origin, line.advance_at(edit.cursor).round(), bounds)
        })
    }
}

#[derive(Clone, Copy)]
struct HudLabel<'a> {
    rect: Rect,
    value: &'a str,
    size: f32,
    spacing: f32,
    color: Color,
    effect: TextEffect,
    align: Align,
    font: Font,
    tabular: bool,
    compress: bool,
}

struct HudRunLayout {
    positions: Vec<f32>,
    start_x: f32,
    ink_min: f32,
    ink_max: f32,
    total_width: f32,
}

#[derive(Clone, Copy)]
struct HudCompression {
    scale: [f32; 2],
    anchor_x: f32,
    origin_x: f32,
}

impl HudCompression {
    fn x(self, ink_x: f32) -> f32 {
        self.anchor_x + (ink_x - self.origin_x) * self.scale[0]
    }
}

impl HudRunLayout {
    fn compression(
        &self,
        compress: bool,
        align: Align,
        [left, right]: [f32; 2],
    ) -> Option<HudCompression> {
        let has_ink = self.ink_min <= self.ink_max;
        let (anchor_x, origin_x, natural_width) = match align {
            Align::Left if has_ink => (left, 0.0, self.ink_max.max(self.total_width)),
            Align::Left => (left, 0.0, self.total_width),
            Align::Center if has_ink => (
                (left + right) * 0.5,
                (self.ink_min + self.ink_max) * 0.5,
                (self.ink_max - self.ink_min).max(self.total_width),
            ),
            Align::Center => (
                (left + right) * 0.5,
                self.total_width * 0.5,
                self.total_width,
            ),
            Align::Right => (right, self.total_width, self.total_width),
        };
        let scale = hud_compression(compress, natural_width, right - left);
        (scale[0] < 1.0).then(|| HudCompression {
            scale,
            anchor_x: anchor_x.round(),
            origin_x,
        })
    }
}

fn hud_compression(compress: bool, natural_width: f32, avail_width: f32) -> [f32; 2] {
    if !compress || avail_width <= 0.0 || natural_width <= avail_width {
        return [1.0, 1.0];
    }
    let sx = (avail_width / natural_width).clamp(0.35, 1.0);
    [sx, 0.5 + 0.5 * sx]
}

fn layout_hud_run(
    glyphs: &[(char, atlas::Glyph)],
    cell_width: Option<f32>,
    spacing: f32,
    align: Align,
    [left, right]: [f32; 2],
    kern: impl Fn(char, char) -> f32,
) -> HudRunLayout {
    let mut positions = Vec::with_capacity(glyphs.len());
    let mut cursor = 0.0;
    let mut ink_min = f32::INFINITY;
    let mut ink_max = f32::NEG_INFINITY;
    let mut previous = None;
    for &(ch, glyph) in glyphs {
        if cell_width.is_none()
            && let Some(prev) = previous
        {
            cursor += kern(prev, ch);
        }
        positions.push(cursor);
        let digit_cell = cell_width.filter(|_| ch.is_ascii_digit());
        if glyph.tile.is_some() {
            let ink_x = hud_ink_x(cursor, glyph.metrics, digit_cell);
            ink_min = ink_min.min(ink_x);
            ink_max = ink_max.max(ink_x + glyph.metrics.width as f32);
        }
        cursor += digit_cell.unwrap_or(glyph.metrics.advance_width) + spacing;
        previous = Some(ch);
    }
    let total_width = if glyphs.is_empty() {
        0.0
    } else {
        cursor - spacing
    };
    let start_x = match align {
        Align::Left => left,
        // Arcade-One centers Combo by the geometry of the visible glyphs.
        Align::Center if ink_min <= ink_max => (left + right - (ink_min + ink_max)) * 0.5,
        Align::Center => (left + right - total_width) * 0.5,
        Align::Right => right - total_width,
    }
    .round();
    HudRunLayout {
        positions,
        start_x,
        ink_min,
        ink_max,
        total_width,
    }
}

fn hud_ink_x(cursor: f32, metrics: fontdue::Metrics, digit_cell: Option<f32>) -> f32 {
    let center_bias = digit_cell.map_or(0.0, |width| (width - metrics.advance_width) * 0.5);
    (cursor + center_bias + metrics.xmin as f32).round()
}

fn hud_outline_clip(rect: Rect, bounds: Rect, dilation_px: Option<f32>, scale: f32) -> Rect {
    let pad = dilation_px.unwrap_or(0.0).ceil() / scale;
    rect.outset(pad).intersect(bounds)
}

fn hud_effect_color([r, g, b, a]: Color, label_alpha: u8) -> Color {
    [r, g, b, mul_alpha(a, label_alpha)]
}

fn mul_alpha(a: u8, b: u8) -> u8 {
    ((u16::from(a) * u16::from(b)) / 255) as u8
}

/// The part of a shadow that an opaque card drawn right after it hides, in the shadow's device-pixel
/// space. Skipping it changes no pixel: the card covers the whole hole.
fn covered_hole(next: Option<&Paint>, center: [f32; 2], scale: f32) -> Option<[f32; 4]> {
    let (rect, opaque) = match next? {
        Paint::Surface {
            rect,
            sprite: Sprite::Card,
            fill,
            stroke,
        } => (rect, fill[3] == 255 && stroke[3] == 255),
        Paint::Material {
            rect,
            kind: SurfaceKind::Acrylic | SurfaceKind::Matte,
            color,
            ..
        } => (rect, color[3] == 255),
        _ => return None,
    };
    let radius = RADIUS_CARD * scale;
    if !opaque || radius < 2. {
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

fn device_rect(layout: &Layout, [x, y]: [f32; 2], [width, height]: [f32; 2]) -> Rect {
    let scale = layout.scale;
    Rect::new(x / scale, y / scale, width / scale, height / scale)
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

#[cfg(test)]
mod tests {
    use super::{Align, Rect, atlas, hud_compression, hud_ink_x, hud_outline_clip, layout_hud_run};
    use fontdue::Metrics;

    #[test]
    fn editable_labels_hit_the_rendered_character_midpoints() {
        use super::{
            EditMark, Font, Label, LayerTransform, Layout, TextCaret, TextField, fit,
            text::DesktopFonts,
        };
        use arco_presentation::ui::FontLocale;

        let fonts = DesktopFonts::load().unwrap();
        let layout = Layout::new([1280, 720], 0.).unwrap();
        let transform = LayerTransform {
            offset: [37., -12.],
            pivot: [100., 64.],
            scale: 1.4,
        };
        let rect = Rect::new(42., 28., 180., 30.);
        for (value, font, align, layer) in [
            ("Wave", Font::Regular, Align::Left, None),
            ("1907", Font::Tabular, Align::Center, Some(transform)),
            ("譜aかな🙂", Font::Semibold, Align::Right, Some(transform)),
            ("•••", Font::Caption, Align::Center, None),
            ("タイトル", Font::Skin, Align::Left, Some(transform)),
            ("作曲者", Font::SkinSemibold, Align::Right, Some(transform)),
            ("100", Font::Score, Align::Center, None),
            ("123", Font::SkinCombo, Align::Center, None),
            ("10+", Font::Difficulty, Align::Left, Some(transform)),
        ] {
            let mark = EditMark {
                field: TextField::Title,
                cursor: 1,
                selection: [1, 1],
                preedit: false,
            };
            let label = Label {
                rect,
                value,
                size: 24.,
                color: [255; 4],
                align,
                font,
                edit: Some(mark),
            };
            let size = Font::physical_size(label.size, layout.scale);
            let glyphs = value
                .chars()
                .map(|character| {
                    let (metrics, _) = fonts.rasterize(
                        FontLocale::JaJp,
                        character,
                        size,
                        font == Font::Semibold,
                        0,
                    );
                    fit::Glyph {
                        character,
                        printable: character,
                        raster: atlas::Glyph {
                            metrics,
                            tile: None,
                        },
                        kern_before: 0.,
                        desktop: font.is_desktop(),
                        digit_cell: (font == Font::Tabular).then_some(12.),
                    }
                })
                .collect::<Vec<_>>();
            let line = fit::Line::measure(&glyphs);
            let origin = label.edit_origin(&layout, rect, &line, label.origin(&layout, &line));
            let caret = TextCaret {
                mark,
                value: value.into(),
                scale: layout.scale,
                inverse: layer.map(LayerTransform::inverse),
                origin,
                size,
                font,
                width: rect.width * layout.scale,
                scroll: 0.,
                midpoints: line.caret_midpoints().collect(),
            };
            for index in 0..glyphs.len() {
                let left = line.advance_at(index).round();
                let right = line.advance_at(index + 1).round();
                if font == Font::Tabular {
                    assert_eq!(right - left, 12.);
                }
                let mid = (left + right) * 0.5;
                for (delta, expected) in [(-0.1, index), (0.1, index + 1)] {
                    let local = [(origin + mid + delta) / layout.scale, rect.center()[1]];
                    let point = layer.map_or(local, |layer| layer.point(local));
                    assert_eq!(caret.index(point), expected, "{value} · {index}");
                }
            }
        }
    }

    #[test]
    fn overflow_keeps_the_caret_visible_at_both_edges_without_resetting_scroll() {
        use super::{caret_index, fit::edit_origin};
        let bounds = [20.25, 53.75];
        let at_end = edit_origin(20.25, 100., bounds);
        assert_eq!(at_end + 100., 52.);
        assert_eq!(edit_origin(at_end, 80., bounds), at_end);
        assert_eq!(
            caret_index(
                &[5., 15., 25., 35., 45., 55., 65., 75., 85., 95.],
                32. - at_end
            ),
            8
        );
        let at_start = edit_origin(at_end, 0., bounds);
        assert_eq!(at_start, 21.);
        assert_eq!(edit_origin(-80., 0., bounds), 21.);
    }

    #[test]
    #[ignore = "requires a Vulkan adapter"]
    fn ui_vertex_fingerprint_reuses_upload_and_invalidates_on_asset_changes() {
        use super::{Frame, Layout, Paint, RING_SLOTS, UiPass, gpu};
        use std::path::Path;

        let instance = gpu::Instance::new(gpu::InstanceDescriptor {
            backends: gpu::Backends::VULKAN,
            ..gpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) =
            pollster::block_on(crate::graphics::request_playfield_device(&adapter)).unwrap();
        let layout = Layout::new([800, 450], 0.0).unwrap();
        let format = gpu::TextureFormat::Rgba8Unorm;
        let target = device
            .create_texture(&gpu::TextureDescriptor {
                label: None,
                size: gpu::Extent3d {
                    width: layout.size[0],
                    height: layout.size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                format,
                usage: gpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let mut ui = UiPass::new(&device, &queue, format).unwrap();
        let mut frame = Frame::default();
        frame.paint.push(Paint::SkinFill {
            rect: layout.bounds,
            color: [255; 4],
        });
        let draw = |ui: &mut UiPass| {
            let mut encoder = device.create_command_encoder(&Default::default());
            ui.encode_into(
                &mut encoder,
                &device,
                &queue,
                &target,
                &layout,
                &frame,
                Some(42),
                false,
            );
            queue.submit([encoder.finish()]);
        };

        draw(&mut ui);
        let slot = ui.cached_slot;
        assert_eq!(ui.batches, [(None, 0..6)]);
        ui.vertices.clear();
        draw(&mut ui);
        assert_eq!(ui.cached_slot, slot, "cache hit rotated the upload buffer");
        assert_eq!(ui.batches, [(None, 0..6)]);
        assert!(ui.vertices.is_empty(), "cache hit rebuilt the vertices");

        ui.set_cover(&queue, None);
        assert_eq!(ui.cached_fingerprint, None);
        draw(&mut ui);
        assert_eq!(ui.cached_slot, (slot + 1) % RING_SLOTS);
        assert_eq!(ui.vertices.len(), 6);

        ui.set_skin(&queue, Path::new("nonexistent-ui-test-skin"));
        assert_eq!(ui.cached_fingerprint, None);
        draw(&mut ui);
        assert_eq!(ui.cached_slot, (slot + 2) % RING_SLOTS);

        ui.reload_thumbnails();
        assert_eq!(ui.cached_fingerprint, None);
        draw(&mut ui);
        assert_eq!(ui.cached_slot, slot);
    }

    fn combo_glyphs(value: &str) -> Vec<(char, atlas::Glyph)> {
        value
            .chars()
            .map(|ch| {
                let (xmin, width, advance_width) = match ch {
                    ' ' => (0, 0, 40.0),
                    '0' => (3, 89, 94.4),
                    '1' => (30, 28, 94.0),
                    '4' => (2, 92, 95.2),
                    _ => (4, 85, 94.5),
                };
                let height = if width == 0 { 0 } else { 120 };
                let metrics = Metrics {
                    xmin,
                    width,
                    height,
                    advance_width,
                    ..Metrics::default()
                };
                let tile =
                    (width > 0).then(|| atlas::WHITE.segment(0, 0, width as u32, height as u32));
                (ch, atlas::Glyph { metrics, tile })
            })
            .collect()
    }

    const COMBO_EM: f32 = 172.5;

    fn combo_kern(left: char, right: char) -> f32 {
        let units: i16 = match (left, right) {
            ('1', '1') => -273,
            ('1', '0') => -103,
            ('2', '4') => -197,
            ('7', '4') => -311,
            _ => 0,
        };
        f32::from(units) * COMBO_EM / 1000.0
    }

    #[test]
    fn combo_centers_rendered_ink_across_digit_counts() {
        let rect = Rect::new(200.25, 0.0, 879.75, 200.0);
        for value in [
            "2", "7", "10", "11", "14", "24", "74", "100", "111", "248", "999", "1000", "1111",
            "1234", "2480",
        ] {
            let glyphs = combo_glyphs(value);
            let run = layout_hud_run(
                &glyphs,
                None,
                0.0,
                Align::Center,
                [rect.x, rect.right()],
                combo_kern,
            );
            assert_eq!(run.positions.len(), glyphs.len());
            let mut ink_min = f32::INFINITY;
            let mut ink_max = f32::NEG_INFINITY;
            for ((_, glyph), cursor) in glyphs.iter().zip(run.positions) {
                let x = run.start_x + (cursor + glyph.metrics.xmin as f32).round();
                ink_min = ink_min.min(x);
                ink_max = ink_max.max(x + glyph.metrics.width as f32);
            }
            let ink_center = (ink_min + ink_max) * 0.5;
            let drift = (ink_center - rect.center()[0]).abs();
            assert!(drift <= 0.5, "{value} drifted by {drift} px");
        }
    }

    #[test]
    fn combo_kern_pairs_reduce_the_run_width() {
        for (value, expected_units) in [
            ("11", 273_i16),
            ("24", 197),
            ("74", 311),
            ("100", 103),
            ("1111", 819),
        ] {
            let glyphs = combo_glyphs(value);
            let spacing = 1.5;
            let run = layout_hud_run(
                &glyphs,
                None,
                spacing,
                Align::Center,
                [0.0, 800.0],
                combo_kern,
            );
            let width =
                run.positions.last().unwrap() + glyphs.last().unwrap().1.metrics.advance_width;
            let unkerned_width = glyphs
                .iter()
                .map(|(_, g)| g.metrics.advance_width)
                .sum::<f32>()
                + spacing * (glyphs.len() - 1) as f32;
            let reduction = f32::from(expected_units) * COMBO_EM / 1000.0;
            assert!(
                (unkerned_width - width - reduction).abs() < 0.001,
                "{value}"
            );
        }
    }

    #[test]
    fn score_keeps_its_left_anchor_when_the_first_digit_changes() {
        let left: f32 = 100.625;
        for value in ["00000000", "10000000"] {
            let glyphs = combo_glyphs(value);
            let run = layout_hud_run(&glyphs, None, 0.0, Align::Left, [left, 1000.0], combo_kern);
            assert_eq!(run.start_x, left.round(), "{value}");
            assert_eq!(run.positions[0], 0.0);
        }
    }

    #[test]
    fn tabular_hud_keeps_digit_cells_and_blank_runs_use_advances() {
        let no_kern = |_, _| panic!("tabular HUD text skips kerning");
        let glyphs = combo_glyphs("1 0");
        let edges = [10.0, 500.0];
        let run = layout_hud_run(&glyphs, Some(90.0), 1.0, Align::Right, edges, no_kern);
        assert_eq!(run.positions, [0.0, 91.0, 132.0]);
        assert_eq!(run.start_x, 278.0);

        let spaces = combo_glyphs("  ");
        let blank = layout_hud_run(&spaces, Some(90.0), 1.0, Align::Center, edges, no_kern);
        assert_eq!(blank.start_x, 215.0);
        let empty = layout_hud_run(&[], None, 1.0, Align::Center, edges, no_kern);
        assert_eq!(empty.start_x, 255.0);
    }

    #[test]
    fn hud_compression_fits_overwide_text_with_the_reference_vertical_scale() {
        assert_eq!(hud_compression(false, 500.0, 120.0), [1.0, 1.0]);
        assert_eq!(hud_compression(true, 500.0, 0.0), [1.0, 1.0]);
        assert_eq!(hud_compression(true, 100.0, 120.0), [1.0, 1.0]);
        assert_eq!(hud_compression(true, 120.0, 120.0), [1.0, 1.0]);
        assert_eq!(hud_compression(true, 200.0, 120.0), [0.6, 0.8]);
        assert_eq!(hud_compression(true, 500.0, 120.0), [0.35, 0.675]);
    }

    #[test]
    fn hud_outline_clip_expands_by_rounded_dilation_within_bounds() {
        let rect = Rect::new(10.0, 20.0, 30.0, 40.0);
        let bounds = Rect::new(0.0, 0.0, 100.0, 100.0);
        assert_eq!(
            hud_outline_clip(rect, bounds, Some(1.5), 2.0),
            Rect::new(9.0, 19.0, 32.0, 42.0)
        );
        assert_eq!(
            hud_outline_clip(rect, Rect::new(9.5, 0.0, 50.0, 60.5), Some(1.5), 2.0),
            Rect::new(9.5, 19.0, 31.5, 41.5)
        );
        assert_eq!(hud_outline_clip(rect, bounds, None, 2.0), rect);
    }

    #[test]
    fn compressed_song_text_fits_and_the_badge_ink_stays_centered() {
        // Use deterministic glyph metrics and a positive first bearing to exercise both anchors.
        for (value, align, width) in [
            ("A long title for the song panel", Align::Left, 307.5),
            ("Present 11+", Align::Center, 162.0),
        ] {
            let glyphs: Vec<_> = value
                .chars()
                .map(|ch| {
                    let metrics = if ch == ' ' {
                        Metrics {
                            advance_width: 9.0,
                            ..Metrics::default()
                        }
                    } else {
                        Metrics {
                            xmin: 2,
                            width: 17,
                            height: 24,
                            advance_width: 19.0,
                            ..Metrics::default()
                        }
                    };
                    let tile = (metrics.width > 0).then(|| atlas::WHITE.segment(0, 0, 17, 24));
                    (ch, atlas::Glyph { metrics, tile })
                })
                .collect();
            let edges = [100.0, 100.0 + width];
            let run = layout_hud_run(&glyphs, None, 0.0, align, edges, |_, _| 0.0);
            let compression = run.compression(true, align, edges).unwrap();
            let [sx, _] = compression.scale;
            assert!(sx > 0.35 && sx < 1.0);
            let mut ink_left = f32::INFINITY;
            let mut ink_right = f32::NEG_INFINITY;
            for ((_, glyph), cursor) in glyphs.iter().zip(run.positions) {
                if let Some(tile) = glyph.tile {
                    let x = compression.x(hud_ink_x(cursor, glyph.metrics, None));
                    ink_left = ink_left.min(x);
                    ink_right = ink_right.max(x + tile.width as f32 * sx);
                }
            }
            assert!(ink_left >= edges[0] && ink_right <= edges[1], "{value}");
            if align == Align::Center {
                assert!((ink_left - edges[0] - (edges[1] - ink_right)).abs() < 0.001);
            } else {
                assert_eq!(ink_left, edges[0] + 2.0 * sx);
            }
        }
    }
}
