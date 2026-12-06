mod copy;
mod filter;
#[cfg(test)]
mod gameplay_probe;
mod image_job;
mod playfield;
mod selection;
mod skin;
mod spectrum;
mod ui;

use std::{error::Error, io, path::PathBuf, sync::Arc};

use arcade_presentation::{
    playfield::{PlayfieldFrame, Viewport},
    ui::{Color, EditMark, Frame, Layout, Paint, Rect, Thumbnail},
};
use wgpu as gpu;
use winit::{dpi::PhysicalSize, window::Window};

use playfield::{DEPTH_FORMAT, PlayfieldPass};

use crate::project::{Preferences, SkinAssets};
pub(crate) use image_job::ImageJob;

pub(crate) struct PreparedSkin {
    assets: SkinAssets,
    playfield: skin::Skin,
}

pub struct Graphics {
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
    scene_state: Option<SceneState>,
    ui_state: Option<u64>,
    /// Set whenever the surface or the cached image can no longer be trusted.
    force: bool,
    /// Bumped whenever textures change behind the passes.
    generation: u64,
}

pub enum DrawStatus {
    Presented,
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
    spectrum: Option<(u64, arcade_presentation::playfield::SpectrumStyle)>,
}

/// What a frame has to redraw once its scene is staged.
struct FramePlan {
    scene: bool,
    state: SceneState,
    ui: u64,
}

impl Graphics {
    pub fn set_skin(
        &mut self,
        assets: &crate::project::SkinAssets,
        cover: Option<&std::path::Path>,
    ) -> io::Result<Option<f32>> {
        self.ui.set_cover(&self.queue, cover);
        self.ui.set_skin(&self.queue, &assets.ui_root);
        let aspect = self
            .playfield
            .set_skin(&self.device, &self.queue, assets, cover)?;
        self.generation += 1;
        self.force = true;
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
        let aspect = self.playfield.install_skin(skin.playfield);
        self.generation += 1;
        (skin.assets, aspect)
    }

    pub(crate) fn reload_thumbnails(&mut self) {
        self.ui.reload_thumbnails();
        self.ui_state = None;
    }

    #[cfg(all(test, windows))]
    pub(crate) fn thumbnail_ready(&self, slot: u8, source: &Thumbnail) -> bool {
        self.ui.thumbnail_ready(slot, source)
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
        let (device, queue) = adapter.request_device(&Default::default()).await?;
        let width = size.width.max(1);
        let height = size.height.max(1);
        let mut config = surface
            .get_default_config(&adapter, width, height)
            .ok_or_else(|| io::Error::other("No supported window surface configuration"))?;
        // The reference Unity project uses Gamma space for texture sampling and alpha blending.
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
            scene_state: None,
            ui_state: None,
            force: true,
            generation: 0,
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
    fn plan(&mut self, frame: &PlayfieldFrame<'_>, layout: &Layout, ui: &Frame) -> FramePlan {
        let moved = self.playfield.stage(&self.device, &self.queue, frame);
        let state = SceneState {
            viewport: frame.viewport,
            size: [self.config.width, self.config.height],
            filter: self.filter_settings,
            generation: self.generation,
            spectrum: frame
                .spectrum
                .as_ref()
                .map(|layer| (layer.generation, layer.style)),
        };
        FramePlan {
            scene: moved || self.scene_state != Some(state),
            state,
            ui: ui_fingerprint(layout, ui, self.generation),
        }
    }

    /// Whether the image on screen already shows what the plan describes.
    fn is_current(&self, plan: &FramePlan) -> bool {
        !self.force && !plan.scene && self.ui_state == Some(plan.ui)
    }

    /// Remember what the image on screen shows.
    fn remember(&mut self, plan: FramePlan) {
        self.scene_state = Some(plan.state);
        self.ui_state = Some(plan.ui);
        self.force = false;
    }

    /// Copy the cached scene into the target and draw the UI over it, drawing the scene again
    /// first when it changed.
    fn compose(
        &mut self,
        target: &gpu::TextureView,
        frame: &PlayfieldFrame<'_>,
        layout: &Layout,
        ui: &Frame,
        redraw_scene: bool,
    ) -> Vec<gpu::CommandBuffer> {
        let depth = self.depth.as_ref().expect("drawable depth");
        let cache = self.scene.as_ref().expect("drawable scene cache");
        let mut commands = Vec::with_capacity(4);
        if redraw_scene {
            let input = self.filter.as_ref().map_or(&cache.view, |f| &f.input);
            commands.push(self.playfield.encode(&self.device, input, depth, frame));
            commands.extend(
                self.filter
                    .as_ref()
                    .map(|f| f.render(&self.device, &cache.view)),
            );
        }
        commands.push(cache.blit(&self.device, target));
        commands.push(
            self.ui
                .render(&self.device, &self.queue, target, layout, ui),
        );
        commands
    }

    /// Forget the cached image, so the next frame is composed from scratch.
    pub fn invalidate(&mut self) {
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
        let draw_cmd = self
            .playfield
            .encode(&self.device, &color_view, &depth_view, frame);

        let row_bytes = width * 4;
        let padded = row_bytes.next_multiple_of(gpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let readback = self.device.create_buffer(&gpu::BufferDescriptor {
            label: Some("MCP offscreen readback"),
            size: u64::from(padded * height),
            usage: gpu::BufferUsages::COPY_DST | gpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut copy = self.device.create_command_encoder(&Default::default());
        copy.copy_texture_to_buffer(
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
        let submission = self.queue.submit([draw_cmd, copy.finish()]);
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
        arcade_protocol::encode_rgba_png(width, height, &rgba)
    }

    pub fn draw(
        &mut self,
        window: &Arc<Window>,
        frame: &PlayfieldFrame<'_>,
        layout: &Layout,
        ui: &Frame,
    ) -> Result<DrawStatus, io::Error> {
        use gpu::CurrentSurfaceTexture;

        if self.depth.is_none() {
            return Ok(DrawStatus::Occluded);
        }
        if self.ui.prepare_thumbnails(window, &self.queue, ui) {
            self.ui_state = None;
        }
        let plan = self.plan(frame, layout, ui);
        if self.is_current(&plan) {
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
        let commands = self.compose(&target, frame, layout, ui, plan.scene);
        self.queue.submit(commands);
        self.remember(plan);
        window.pre_present_notify();
        surface_texture.present();
        if should_reconfigure {
            self.surface.configure(&self.device, &self.config);
            self.force = true;
        }
        Ok(DrawStatus::Presented)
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
fn ui_fingerprint(layout: &Layout, ui: &Frame, generation: u64) -> u64 {
    let mut hash = Fingerprint::default();
    hash.word(generation);
    hash.float(layout.scale);
    hash.rect(layout.bounds);
    hash.word(ui.font_locale as u64);
    for paint in &ui.paint {
        match paint {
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
                radius,
                blur,
                color,
            } => {
                hash.word(2);
                hash.rect(*rect);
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
            } => {
                hash.word(9);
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
            } => {
                hash.word(11);
                hash.rect(*rect);
                hash.bytes(value.as_bytes());
                hash.float(*size);
                hash.float(*spacing);
                hash.color(*color);
                match effect {
                    arcade_presentation::ui::TextEffect::None => hash.word(0),
                    arcade_presentation::ui::TextEffect::Shadow(c) => {
                        hash.word(1);
                        hash.color(*c);
                    }
                    arcade_presentation::ui::TextEffect::Outline(c) => {
                        hash.word(2);
                        hash.color(*c);
                    }
                }
                hash.word(*align as u64);
                hash.word(*font as u64);
                hash.word(u64::from(*tabular));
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
                        cursor,
                        selection,
                        preedit,
                    }) => {
                        hash.word(1);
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
