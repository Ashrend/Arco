mod filter;
mod playfield;
mod selection;
mod skin;
mod ui;

use std::{error::Error, io, sync::Arc};

use arcade_presentation::{
    playfield::PlayfieldFrame,
    ui::{Frame, Layout},
};
use wgpu as gpu;
use winit::{dpi::PhysicalSize, window::Window};

use playfield::{DEPTH_FORMAT, PlayfieldPass};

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
}

pub enum DrawStatus {
    Presented,
    Occluded,
    Retry,
    Lost,
}

impl Graphics {
    pub fn set_skin(
        &mut self,
        assets: &crate::project::SkinAssets,
        cover: Option<&std::path::Path>,
    ) -> io::Result<Option<f32>> {
        self.ui.set_cover(&self.queue, cover);
        self.ui.set_skin(&self.queue, &assets.ui_root);
        self.playfield
            .set_skin(&self.device, &self.queue, assets, cover)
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
        }
        if self.filter_settings != (aa, sharpen) {
            self.filter_settings = (aa, sharpen);
            self.refresh_filter();
        }
    }
    fn refresh_filter(&mut self) {
        let (aa, sharpen) = self.filter_settings;
        self.filter = (self.depth.is_some() && (aa || sharpen))
            .then(|| filter::SceneFilter::new(&self.device, &self.config, aa, sharpen));
    }
    fn render_layers(
        &mut self,
        target: &gpu::TextureView,
        frame: &PlayfieldFrame<'_>,
        layout: &Layout,
        ui: &Frame,
    ) -> impl Iterator<Item = gpu::CommandBuffer> + use<> {
        let input = self.filter.as_ref().map_or(target, |f| &f.input);
        let scene = self.playfield.render(
            &self.device,
            &self.queue,
            input,
            self.depth.as_ref().expect("drawable depth"),
            frame,
            layout.player < 1.,
        );
        let filtered = self.filter.as_ref().map(|f| f.render(&self.device, target));
        let chrome = self
            .ui
            .render(&self.device, &self.queue, target, layout, ui);
        [Some(scene), filtered, Some(chrome)].into_iter().flatten()
    }
    pub fn draw(
        &mut self,
        window: &Window,
        frame: &PlayfieldFrame<'_>,
        layout: &Layout,
        ui: &Frame,
    ) -> Result<DrawStatus, io::Error> {
        use gpu::CurrentSurfaceTexture;

        if self.depth.is_none() {
            return Ok(DrawStatus::Occluded);
        }
        let (surface_texture, should_reconfigure) = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(texture) => (texture, false),
            CurrentSurfaceTexture::Suboptimal(texture) => (texture, true),
            CurrentSurfaceTexture::Timeout => return Ok(DrawStatus::Retry),
            CurrentSurfaceTexture::Occluded => return Ok(DrawStatus::Occluded),
            CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                return Ok(DrawStatus::Retry);
            }
            CurrentSurfaceTexture::Lost => return Ok(DrawStatus::Lost),
            CurrentSurfaceTexture::Validation => {
                return Err(io::Error::other("Window surface validation failed"));
            }
        };
        let target = surface_texture.texture.create_view(&Default::default());
        let commands = self.render_layers(&target, frame, layout, ui);
        self.queue.submit(commands);
        window.pre_present_notify();
        surface_texture.present();
        if should_reconfigure {
            self.surface.configure(&self.device, &self.config);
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
