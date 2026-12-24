mod arc_tap_gpu;
mod backdrop;
mod copy;
mod filter;
mod image_job;
mod note_quad_gpu;
mod playfield;
mod selection;
mod skin;
mod spectrum;
mod trace_gpu;
mod ui;
mod video;

use std::{
    error::Error,
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use arco_presentation::{
    playfield::{PlayfieldFrame, Viewport},
    ui::{Color, EditMark, Frame, Layout, OverlaySprite, Paint, Rect, Thumbnail},
};
use wgpu as gpu;
use winit::{dpi::PhysicalSize, window::Window};

use playfield::{DEPTH_FORMAT, PlayfieldPass};

use crate::project::{Preferences, ShutterStyle, SkinAssets};
pub(crate) use image_job::ImageJob;

pub(crate) struct PreparedSkin {
    assets: SkinAssets,
    playfield: skin::Skin,
}

const RING_SLOTS: usize = 3;

async fn request_playfield_device(
    adapter: &gpu::Adapter,
) -> Result<(gpu::Device, gpu::Queue), gpu::RequestDeviceError> {
    let required_features = gpu::Features::TEXTURE_BINDING_ARRAY
        | gpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING
        | (adapter.features()
            & (gpu::Features::INDIRECT_FIRST_INSTANCE | gpu::Features::DUAL_SOURCE_BLENDING));
    adapter
        .request_device(&gpu::DeviceDescriptor {
            required_features,
            required_limits: gpu::Limits {
                max_binding_array_elements_per_shader_stage: skin::TEXTURE_COUNT,
                ..Default::default()
            },
            ..Default::default()
        })
        .await
}

pub struct Graphics {
    backend: gpu::Backend,
    surface: gpu::Surface<'static>,
    device: gpu::Device,
    queue: gpu::Queue,
    config: gpu::SurfaceConfiguration,
    depth: Option<gpu::TextureView>,
    filter: Option<filter::SceneFilter>,
    filter_settings: (bool, bool),
    playfield: PlayfieldPass,
    ui: ui::UiPass,
    /// The playfield scene of the frame on screen, reused while the scene stays the same.
    scene: Option<copy::SceneCopy>,
    backdrop: Option<backdrop::BackdropBlur>,
    scene_state: Option<SceneState>,
    scene_cache: SceneCache,
    ui_state: Option<u64>,
    overlay_state: u64,
    /// Set whenever the surface or the cached image can no longer be trusted.
    force: bool,
    /// Bumped whenever textures change behind the passes.
    generation: u64,
    /// Bumped whenever the video background frame updates.
    video_generation: u64,
}

pub enum DrawStatus {
    Presented,
    /// Only the performance overlay changed.
    OverlayPresented,
    /// The frame on screen already shows the requested image.
    Unchanged,
    Occluded,
    Retry,
    Lost,
}

/// Everything the cached scene image depends on besides the staged geometry and camera.
#[derive(Clone, Copy, PartialEq)]
struct SceneState {
    viewport: Viewport,
    size: [u32; 2],
    filter: (bool, bool),
    generation: u64,
    video_generation: u64,
    spectrum: Option<(u64, arco_presentation::playfield::SpectrumStyle)>,
}

/// What a frame has to redraw once its scene is staged.
struct FramePlan {
    scene: bool,
    state: SceneState,
    ui: u64,
    overlay: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SceneRoute {
    DrawDirect,
    DrawAndCache,
    ReuseCache,
}

#[derive(Default)]
struct SceneCache {
    scene_cache_valid: bool,
    consecutive_scene_redraws: u32,
}

impl SceneCache {
    fn advance(&mut self, redraw_scene: bool, acrylic: bool) -> SceneRoute {
        let route = if !acrylic && redraw_scene && self.consecutive_scene_redraws >= 1 {
            SceneRoute::DrawDirect
        } else if redraw_scene || !self.scene_cache_valid {
            SceneRoute::DrawAndCache
        } else {
            SceneRoute::ReuseCache
        };
        self.consecutive_scene_redraws = if redraw_scene {
            self.consecutive_scene_redraws.saturating_add(1)
        } else {
            0
        };
        self.scene_cache_valid = route != SceneRoute::DrawDirect;
        route
    }
}

impl Graphics {
    pub fn measure_label_width(
        &mut self,
        locale: arco_presentation::ui::FontLocale,
        value: &str,
        size: u16,
        font: arco_presentation::ui::Font,
    ) -> f32 {
        self.ui
            .measure_label_width(&self.queue, locale, value, size, font)
    }

    pub fn text_caret_index(
        &self,
        value: &str,
        mark: arco_presentation::ui::EditMark,
        pointer: [f64; 2],
    ) -> Option<usize> {
        self.ui.text_caret_index(value, mark, pointer)
    }

    pub fn measure_text_caret(
        &mut self,
        layout: &Layout,
        frame: &Frame,
        field: arco_presentation::ui::TextField,
        point: [f32; 2],
    ) -> Option<usize> {
        self.ui
            .measure_text_caret(&self.queue, layout, frame, field, point)
    }

    pub fn rendering_api(&self) -> &'static str {
        match self.backend {
            gpu::Backend::Noop => "—",
            gpu::Backend::Vulkan => "Vulkan",
            gpu::Backend::Metal => "Metal",
            gpu::Backend::Dx12 => "Direct3D 12",
            gpu::Backend::Gl => "OpenGL",
            gpu::Backend::BrowserWebGpu => "WebGPU",
        }
    }

    pub fn static_trace_capacity(&self) -> usize {
        trace_gpu::TraceGpu::capacity(&self.device)
    }

    pub fn set_skin(
        &mut self,
        assets: &crate::project::SkinAssets,
        cover: Option<&std::path::Path>,
    ) -> io::Result<Option<f32>> {
        let aspect = self
            .playfield
            .set_skin(&self.device, &self.queue, assets, cover)?;
        self.ui.set_cover(&self.queue, cover);
        self.ui.set_skin(&self.queue, &assets.ui_root);
        self.generation += 1;
        self.force = true;
        self.ui_state = None;
        Ok(aspect)
    }

    pub(crate) fn prepare_skin(
        &self,
        window: &Arc<Window>,
        preferences: Preferences,
        cover: Option<PathBuf>,
    ) -> io::Result<ImageJob<PreparedSkin>> {
        let device = self.device.clone();
        let queue = self.queue.clone();
        let layout = self.playfield.skin_layout().clone();
        ImageJob::spawn(window, move || {
            let assets = SkinAssets::load(&preferences);
            let playfield =
                skin::Skin::with_assets(&device, &queue, &layout, Some(&assets), cover.as_deref())?;
            Ok(PreparedSkin { assets, playfield })
        })
    }

    pub(crate) fn install_skin(&mut self, skin: PreparedSkin) -> (SkinAssets, Option<f32>) {
        self.ui.set_skin(&self.queue, &skin.assets.ui_root);
        let aspect = self.playfield.install_skin(skin.playfield);
        self.generation += 1;
        self.force = true;
        self.ui_state = None;
        (skin.assets, aspect)
    }

    pub(crate) fn reload_overlays(&mut self, root: &Path, cover: Option<&Path>) {
        self.ui
            .reload_overlays(&self.device, &self.queue, root, cover);
        self.generation += 1;
        self.force = true;
    }

    pub(crate) fn select_shutter(&mut self, style: ShutterStyle, jacket_side: u8) {
        if self
            .ui
            .select_shutter(&self.device, &self.queue, style, jacket_side)
        {
            self.generation += 1;
            self.force = true;
        }
    }

    pub(crate) fn overlay_size(&self, sprite: OverlaySprite) -> Option<[u32; 2]> {
        self.ui.overlay_size(sprite)
    }

    pub(crate) fn set_video_frame(&mut self, frame: Option<&crate::project::video::VideoFrame>) {
        self.playfield
            .set_video_frame(&self.device, &self.queue, frame);
        self.video_generation = self.video_generation.wrapping_add(1);
    }

    pub(crate) fn reload_thumbnails(&mut self) {
        self.ui.reload_thumbnails();
        self.ui_state = None;
    }

    pub async fn new(window: Arc<Window>) -> Result<Self, Box<dyn Error>> {
        let size = window.inner_size();
        let instance = gpu::Instance::new(gpu::InstanceDescriptor {
            backends: gpu::Backends::VULKAN,
            ..gpu::InstanceDescriptor::new_without_display_handle()
        });
        let surface = instance.create_surface(window).map_err(|err| {
            io::Error::other(format!(
                "无法创建 Vulkan 窗口表面。请检查 Vulkan 驱动或 macOS 的 MoltenVK 运行时。{err}"
            ))
        })?;
        let adapter = instance
            .request_adapter(&gpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|err| io::Error::other(format!("没有可向此窗口呈现的 Vulkan 设备。{err}")))?;
        let info = adapter.get_info();
        eprintln!("图形设备 · {:?} · {}", info.backend, info.name);
        let (device, queue) = request_playfield_device(&adapter).await?;
        let width = size.width.max(1);
        let height = size.height.max(1);
        let mut config = surface
            .get_default_config(&adapter, width, height)
            .ok_or_else(|| io::Error::other("No supported window surface configuration"))?;
        // The pass uses gamma-encoded values for texture sampling and alpha blending.
        config.format = surface
            .get_capabilities(&adapter)
            .formats
            .into_iter()
            .find(|format| {
                matches!(
                    format,
                    gpu::TextureFormat::Bgra8Unorm | gpu::TextureFormat::Rgba8Unorm
                )
            })
            .ok_or_else(|| io::Error::other("No supported Gamma-space window texture format"))?;
        let playfield = PlayfieldPass::new(&device, &queue, config.format)?;
        let ui = ui::UiPass::new(&device, &queue, config.format)?;
        let mut graphics = Self {
            backend: info.backend,
            surface,
            device,
            queue,
            config,
            depth: None,
            filter: None,
            filter_settings: (false, false),
            playfield,
            ui,
            scene: None,
            backdrop: None,
            scene_state: None,
            scene_cache: SceneCache::default(),
            ui_state: None,
            overlay_state: 0,
            force: true,
            generation: 0,
            video_generation: 0,
        };
        graphics.resize(size);
        Ok(graphics)
    }

    pub fn resize(&mut self, size: PhysicalSize<u32>) {
        if size.width == 0 || size.height == 0 {
            self.depth = None;
            return;
        }
        if self.depth.is_some()
            && self.config.width == size.width
            && self.config.height == size.height
        {
            return;
        }
        self.config.width = size.width;
        self.config.height = size.height;
        self.surface.configure(&self.device, &self.config);
        self.depth = Some(self.create_depth_view());
        self.refresh_filter();
        self.scene = Some(copy::SceneCopy::new(&self.device, &self.config));
        self.backdrop = None;
        self.ui.set_backdrop(&self.device, None);
        self.scene_cache = SceneCache::default();
        self.scene_state = None;
        self.force = true;
    }

    pub fn configure_video(&mut self, vsync: bool, aa: bool, sharpen: bool) {
        let mode = if vsync {
            gpu::PresentMode::AutoVsync
        } else {
            gpu::PresentMode::AutoNoVsync
        };
        if self.config.present_mode != mode {
            self.config.present_mode = mode;
            if self.depth.is_some() {
                self.surface.configure(&self.device, &self.config);
            }
            self.force = true;
        }
        if self.filter_settings != (aa, sharpen) {
            self.filter_settings = (aa, sharpen);
            self.refresh_filter();
            self.force = true;
        }
    }
    fn refresh_filter(&mut self) {
        let (aa, sharpen) = self.filter_settings;
        self.filter = (self.depth.is_some() && (aa || sharpen))
            .then(|| filter::SceneFilter::new(&self.device, &self.config, aa, sharpen));
    }
    /// Stage the scene and work out what the next frame has to redraw.
    fn plan(
        &mut self,
        frame: &PlayfieldFrame<'_>,
        layout: &Layout,
        ui: &Frame,
        overlay_start: Option<usize>,
    ) -> FramePlan {
        let moved = self.playfield.stage(&self.device, &self.queue, frame);
        let state = SceneState {
            viewport: frame.viewport,
            size: [self.config.width, self.config.height],
            filter: self.filter_settings,
            generation: self.generation,
            video_generation: self.video_generation,
            spectrum: frame
                .spectrum
                .as_ref()
                .map(|layer| (layer.generation, layer.style)),
        };
        let (base, overlay) = ui.paint.split_at(overlay_start.unwrap_or(ui.paint.len()));
        FramePlan {
            scene: moved || self.scene_state != Some(state),
            state,
            ui: ui_fingerprint(layout, ui, base, self.generation),
            overlay: paint_fingerprint(Fingerprint::default(), overlay),
        }
    }

    /// Whether the image on screen already shows the scene and desktop UI.
    fn base_is_current(&self, plan: &FramePlan) -> bool {
        // Populate the cache on the first static frame after drawing directly to the surface.
        !self.force
            && !plan.scene
            && self.scene_cache.scene_cache_valid
            && self.ui_state == Some(plan.ui)
    }

    /// Remember what the image on screen shows.
    fn remember(&mut self, plan: FramePlan) {
        self.scene_state = Some(plan.state);
        self.ui_state = Some(plan.ui);
        self.overlay_state = plan.overlay;
        self.force = false;
    }

    fn compose(
        &mut self,
        target: &gpu::TextureView,
        frame: &PlayfieldFrame<'_>,
        layout: &Layout,
        ui: &Frame,
        plan: &FramePlan,
    ) -> gpu::CommandBuffer {
        let depth = self.depth.as_ref().expect("drawable depth");
        let cache = self.scene.as_ref().expect("drawable scene cache");
        use arco_presentation::ui::SurfaceKind::{Acrylic, Scrim};
        let acrylic = ui.acrylic_enabled()
            && ui.paint.iter().any(|paint| {
                matches!(
                    paint,
                    Paint::Material {
                        kind: Acrylic | Scrim,
                        ..
                    } | Paint::Sector { acrylic: true, .. }
                )
            });
        let route = self.scene_cache.advance(plan.scene, acrylic);
        let scene_output = if route == SceneRoute::DrawDirect {
            target
        } else {
            &cache.view
        };
        let mut encoder = self
            .device
            .create_command_encoder(&gpu::CommandEncoderDescriptor {
                label: Some("Frame encoder"),
            });
        if route != SceneRoute::ReuseCache {
            let input = self.filter.as_ref().map_or(scene_output, |f| &f.input);
            self.playfield
                .encode_into(&mut encoder, &self.device, input, depth, frame);
            if let Some(filter) = &self.filter {
                filter.encode_into(&mut encoder, scene_output);
            }
        }
        if acrylic && self.backdrop.is_none() {
            let backdrop = backdrop::BackdropBlur::new(
                &self.device,
                [self.config.width, self.config.height],
                &cache.view,
            );
            self.ui.set_backdrop(&self.device, Some(&backdrop.view));
            self.backdrop = Some(backdrop);
        }
        if let Some(backdrop) = &mut self.backdrop {
            backdrop.valid &= route == SceneRoute::ReuseCache;
            if acrylic && !backdrop.valid {
                backdrop.update(&mut encoder);
            }
        }
        if route != SceneRoute::DrawDirect {
            cache.encode_into(&mut encoder, target);
        }
        self.ui.encode_into(
            &mut encoder,
            &self.device,
            &self.queue,
            target,
            layout,
            ui,
            Some(plan.ui.rotate_left(17) ^ plan.overlay),
            acrylic,
        );
        encoder.finish()
    }

    /// Forget the cached image, so the next frame is composed from scratch.
    pub fn invalidate(&mut self) {
        self.scene_cache = SceneCache::default();
        self.force = true;
    }

    /// Renders `frame` to an offscreen Vulkan texture and reads it back as a PNG byte buffer.
    pub fn render_playfield_png(
        &mut self,
        frame: &PlayfieldFrame<'_>,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, String> {
        let width = width.clamp(160, 1920);
        let height = height.clamp(90, 1080);
        let extent = gpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let color_tex = self.device.create_texture(&gpu::TextureDescriptor {
            label: Some("MCP offscreen color"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format: self.config.format,
            usage: gpu::TextureUsages::RENDER_ATTACHMENT | gpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let depth_tex = self.device.create_texture(&gpu::TextureDescriptor {
            label: Some("MCP offscreen depth"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: gpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let color_view = color_tex.create_view(&Default::default());
        let depth_view = depth_tex.create_view(&Default::default());

        self.playfield.stage(&self.device, &self.queue, frame);
        let row_bytes = width * 4;
        let padded = row_bytes.next_multiple_of(gpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let readback = self.device.create_buffer(&gpu::BufferDescriptor {
            label: Some("MCP offscreen readback"),
            size: u64::from(padded * height),
            usage: gpu::BufferUsages::COPY_DST | gpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.playfield
            .encode_into(&mut encoder, &self.device, &color_view, &depth_view, frame);
        encoder.copy_texture_to_buffer(
            color_tex.as_image_copy(),
            gpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: gpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(height),
                },
            },
            extent,
        );
        let submission = self.queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        readback.map_async(gpu::MapMode::Read, .., move |res| {
            let _ = tx.send(res);
        });
        self.device
            .poll(gpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(std::time::Duration::from_secs(5)),
            })
            .map_err(|e| format!("GPU 离屏渲染同步失败: {e}"))?;
        rx.recv()
            .map_err(|_| "GPU 回读通道已关闭".to_owned())?
            .map_err(|e| format!("GPU 回读映射失败: {e}"))?;

        let mut rgba = Vec::with_capacity((row_bytes * height) as usize);
        {
            let mapped = readback.get_mapped_range(..);
            let is_bgra = self.config.format == gpu::TextureFormat::Bgra8Unorm;
            for line in mapped.chunks_exact(padded as usize) {
                let row = &line[..row_bytes as usize];
                if is_bgra {
                    for px in row.chunks_exact(4) {
                        rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
                    }
                } else {
                    for px in row.chunks_exact(4) {
                        rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
                    }
                }
            }
        }
        readback.unmap();
        self.scene_state = None;
        self.force = true;
        arco_protocol::encode_rgba_png(width, height, &rgba)
    }

    pub fn draw(
        &mut self,
        window: &Arc<Window>,
        frame: &PlayfieldFrame<'_>,
        layout: &Layout,
        ui: &Frame,
        overlay_start: Option<usize>,
    ) -> Result<DrawStatus, io::Error> {
        use gpu::CurrentSurfaceTexture;

        if self.depth.is_none() {
            return Ok(DrawStatus::Occluded);
        }
        if self.ui.prepare_thumbnails(window, &self.queue, ui) {
            self.ui_state = None;
        }
        let plan = self.plan(frame, layout, ui, overlay_start);
        let base_is_current = self.base_is_current(&plan);
        if base_is_current && self.overlay_state == plan.overlay {
            self.scene_cache.consecutive_scene_redraws = 0;
            return Ok(DrawStatus::Unchanged);
        }
        let (surface_texture, should_reconfigure) = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(texture) => (texture, false),
            CurrentSurfaceTexture::Suboptimal(texture) => (texture, true),
            CurrentSurfaceTexture::Timeout => {
                self.force = true;
                return Ok(DrawStatus::Retry);
            }
            CurrentSurfaceTexture::Occluded => {
                self.force = true;
                return Ok(DrawStatus::Occluded);
            }
            CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                self.force = true;
                return Ok(DrawStatus::Retry);
            }
            CurrentSurfaceTexture::Lost => {
                self.force = true;
                return Ok(DrawStatus::Lost);
            }
            CurrentSurfaceTexture::Validation => {
                return Err(io::Error::other("Window surface validation failed"));
            }
        };
        let target = surface_texture.texture.create_view(&Default::default());
        let command = self.compose(&target, frame, layout, ui, &plan);
        self.queue.submit([command]);
        self.remember(plan);
        window.pre_present_notify();
        surface_texture.present();
        if should_reconfigure {
            self.surface.configure(&self.device, &self.config);
            self.force = true;
        }
        Ok(if base_is_current {
            DrawStatus::OverlayPresented
        } else {
            DrawStatus::Presented
        })
    }

    fn create_depth_view(&self) -> gpu::TextureView {
        self.device
            .create_texture(&gpu::TextureDescriptor {
                label: Some("Playfield depth"),
                size: gpu::Extent3d {
                    width: self.config.width,
                    height: self.config.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: gpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default())
    }
}

/// Accumulates what a frame draws. Speed matters more than collision resistance here: the
/// fingerprint only decides whether the image on screen can stay.
#[derive(Default)]
struct Fingerprint(u64);

impl Fingerprint {
    const SEED: u64 = 0x51_7c_c1_b7_27_22_0a_95;

    fn word(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(Self::SEED);
    }
    fn float(&mut self, value: f32) {
        self.word(u64::from(value.to_bits()));
    }
    fn rect(&mut self, rect: Rect) {
        for value in [rect.x, rect.y, rect.width, rect.height] {
            self.float(value);
        }
    }
    fn color(&mut self, color: Color) {
        self.word(u64::from_le_bytes([
            color[0], color[1], color[2], color[3], 0, 0, 0, 0,
        ]));
    }
    fn bytes(&mut self, bytes: &[u8]) {
        self.word(bytes.len() as u64);
        for chunk in bytes.chunks(8) {
            let mut word = [0; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            self.word(u64::from_le_bytes(word));
        }
    }
}

/// Everything the UI pass reads, so an unchanged frame does not have to be composed again.
fn ui_fingerprint(layout: &Layout, ui: &Frame, paint: &[Paint], generation: u64) -> u64 {
    let mut hash = Fingerprint::default();
    hash.word(generation);
    hash.float(layout.scale);
    hash.rect(layout.bounds);
    hash.word(ui.font_locale as u64);
    paint_fingerprint(hash, paint)
}

fn paint_fingerprint(mut hash: Fingerprint, paint: &[Paint]) -> u64 {
    for paint in paint {
        match paint {
            Paint::Clip(rect) => {
                hash.word(13);
                hash.word(u64::from(rect.is_some()));
                if let Some(rect) = rect {
                    hash.rect(*rect);
                }
            }
            Paint::Transform(transform) => {
                hash.word(17);
                hash.word(u64::from(transform.is_some()));
                if let Some(transform) = transform {
                    for value in transform.offset.into_iter().chain(transform.pivot) {
                        hash.float(value);
                    }
                    hash.float(transform.scale);
                }
            }
            Paint::Material {
                rect,
                kind,
                corners,
                color,
            } => {
                hash.word(14);
                hash.rect(*rect);
                hash.word(*kind as u64);
                hash.word(*corners as u64);
                hash.color(*color);
            }
            Paint::SkinFill { rect, color } => {
                hash.word(0);
                hash.rect(*rect);
                hash.color(*color);
            }
            Paint::Surface {
                rect,
                sprite,
                fill,
                stroke,
            } => {
                hash.word(1);
                hash.rect(*rect);
                hash.word(*sprite as u64);
                hash.color(*fill);
                hash.color(*stroke);
            }
            Paint::Shadow {
                rect,
                corners,
                radius,
                blur,
                color,
            } => {
                hash.word(2);
                hash.rect(*rect);
                hash.word(*corners as u64);
                hash.float(*radius);
                hash.float(*blur);
                hash.color(*color);
            }
            Paint::Ring {
                rect,
                radius,
                width,
                color,
            } => {
                hash.word(3);
                hash.rect(*rect);
                hash.float(*radius);
                hash.float(*width);
                hash.color(*color);
            }
            Paint::Sector {
                sector,
                width,
                color,
                acrylic,
            } => {
                hash.word(9);
                hash.word(u64::from(*acrylic));
                for value in [
                    sector.center[0],
                    sector.center[1],
                    sector.inner,
                    sector.outer,
                    sector.angle,
                    sector.half_angle,
                    *width,
                ] {
                    hash.float(value);
                }
                hash.color(*color);
            }
            Paint::Fill { rect, color } => {
                hash.word(4);
                hash.rect(*rect);
                hash.color(*color);
            }
            Paint::Image {
                rect,
                sprite,
                color,
            } => {
                hash.word(5);
                hash.rect(*rect);
                hash.word(*sprite as u64);
                hash.color(*color);
            }
            Paint::OverlayImage {
                rect,
                sprite,
                color,
                multiply,
            } => {
                hash.word(15);
                hash.rect(*rect);
                hash.word(*sprite as u64);
                hash.color(*color);
                hash.word(u64::from(*multiply));
            }
            Paint::ImageClipped {
                rect,
                sprite,
                color,
                uv,
            } => {
                hash.word(12);
                hash.rect(*rect);
                hash.word(*sprite as u64);
                hash.color(*color);
                for v in uv {
                    hash.float(*v);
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
                placement,
            } => {
                hash.word(11);
                hash.rect(*rect);
                hash.bytes(value.as_bytes());
                hash.float(*size);
                hash.float(*spacing);
                hash.color(*color);
                match effect {
                    arco_presentation::ui::TextEffect::None => hash.word(0),
                    arco_presentation::ui::TextEffect::Shadow { color, offset } => {
                        hash.word(1);
                        hash.color(*color);
                        hash.float(offset[0]);
                        hash.float(offset[1]);
                    }
                    arco_presentation::ui::TextEffect::Outline { color, radius } => {
                        hash.word(2);
                        hash.color(*color);
                        hash.float(*radius);
                    }
                    arco_presentation::ui::TextEffect::OutlineShadow {
                        outline,
                        outline_radius,
                        shadow,
                        shadow_offset,
                    } => {
                        hash.word(3);
                        hash.color(*outline);
                        hash.float(*outline_radius);
                        hash.color(*shadow);
                        hash.float(shadow_offset[0]);
                        hash.float(shadow_offset[1]);
                    }
                }
                hash.word(*align as u64);
                hash.word(*font as u64);
                hash.word(u64::from(*tabular));
                hash.word(u64::from(*compress));
                match placement {
                    arco_presentation::ui::HudLabelPlacement::OpticalCenter => hash.word(0),
                    arco_presentation::ui::HudLabelPlacement::Top => hash.word(1),
                    arco_presentation::ui::HudLabelPlacement::CenterWithBackdrop {
                        rect,
                        sprite,
                        color,
                    } => {
                        hash.word(2);
                        hash.rect(*rect);
                        hash.word(*sprite as u64);
                        hash.color(*color);
                    }
                }
            }
            Paint::Thumbnail {
                rect,
                slot,
                source,
                selected,
                opacity,
            } => {
                hash.word(6);
                hash.rect(*rect);
                hash.word(u64::from(*slot));
                hash.word(u64::from(*selected));
                hash.word(u64::from(*opacity));
                match source {
                    Thumbnail::Light => hash.word(0),
                    Thumbnail::Conflict => hash.word(1),
                    Thumbnail::File(path) => {
                        hash.word(2);
                        hash.bytes(path.as_os_str().as_encoded_bytes());
                    }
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
                hash.word(7);
                hash.rect(*rect);
                hash.bytes(value.as_bytes());
                hash.float(*size);
                hash.color(*color);
                hash.word(*align as u64);
                hash.word(*font as u64);
                hash.word(u64::from(*fit));
                match edit {
                    Some(EditMark {
                        field,
                        cursor,
                        selection,
                        preedit,
                    }) => {
                        hash.word(1);
                        use std::hash::{Hash, Hasher};
                        let mut id = rustc_hash::FxHasher::default();
                        field.hash(&mut id);
                        hash.word(id.finish());
                        hash.word(*cursor as u64);
                        hash.word(selection[0] as u64);
                        hash.word(selection[1] as u64);
                        hash.word(u64::from(*preedit));
                    }
                    None => hash.word(0),
                }
            }
            Paint::Line {
                from,
                to,
                width,
                color,
            } => {
                hash.word(8);
                for value in [from[0], from[1], to[0], to[1], *width] {
                    hash.float(value);
                }
                hash.color(*color);
            }
        }
    }
    hash.0
}
