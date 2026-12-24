use std::path::{Path, PathBuf};

use arco_presentation::ui::OverlaySprite::{self, *};
use image::{RgbaImage, imageops};
use wgpu as gpu;

use crate::project::{ShutterStyle, SkinAssets, load_image};

const RESULT_SPRITES: [OverlaySprite; 5] = [
    EndBackPure,
    EndMidPure,
    EndStripeTopPure,
    EndStripeBottomPure,
    ClearPure,
];

pub(super) struct OverlaySprites {
    sprites: Box<[OverlayTexture; ClearPure as usize + 1]>,
    root: PathBuf,
    style: Option<ShutterStyle>,
    jacket_side: Option<u8>,
    layout: gpu::BindGroupLayout,
}

struct OverlayTexture {
    _texture: gpu::Texture,
    binding: gpu::BindGroup,
    size: Option<[u32; 2]>,
}

impl OverlaySprites {
    pub(super) fn new(device: &gpu::Device, queue: &gpu::Queue, sampler: &gpu::Sampler) -> Self {
        let layout = device.create_bind_group_layout(&gpu::BindGroupLayoutDescriptor {
            label: Some("Overlay sprite layout"),
            entries: &[
                gpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: gpu::ShaderStages::FRAGMENT,
                    ty: gpu::BindingType::Texture {
                        sample_type: gpu::TextureSampleType::Float { filterable: true },
                        view_dimension: gpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                gpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: gpu::ShaderStages::FRAGMENT,
                    ty: gpu::BindingType::Sampler(gpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        Self {
            sprites: Box::new(std::array::from_fn(|_| {
                OverlayTexture::new(device, queue, &layout, sampler, None)
            })),
            root: PathBuf::new(),
            style: None,
            jacket_side: None,
            layout,
        }
    }

    pub(super) fn layout(&self) -> &gpu::BindGroupLayout {
        &self.layout
    }

    pub(super) fn size(&self, sprite: OverlaySprite) -> Option<[u32; 2]> {
        self.sprites[sprite as usize].size
    }

    pub(super) fn binding(&self, sprite: OverlaySprite) -> &gpu::BindGroup {
        &self.sprites[sprite as usize].binding
    }

    pub(super) fn reload(
        &mut self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        sampler: &gpu::Sampler,
        root: &Path,
        cover: Option<&Path>,
    ) {
        self.root = root.to_owned();
        self.style = None;
        self.jacket_side = None;
        let load = |sprite| SkinAssets::overlay_image(root, sprite, ShutterStyle::Default, 0);
        let max_size = device.limits().max_texture_dimension_2d;
        let cover = cover
            .and_then(|path| load_image(path).ok())
            .or_else(|| load(Cover))
            .map(|image| {
                if image.width().max(image.height()) > max_size {
                    imageops::resize(&image, 512, 512, imageops::FilterType::Lanczos3)
                } else {
                    image
                }
            });
        let images = [(Cover, cover), (TitleBack, load(TitleBack))]
            .into_iter()
            .chain(
                RESULT_SPRITES
                    .into_iter()
                    .map(|sprite| (sprite, load(sprite))),
            );
        for (sprite, image) in images {
            self.sprites[sprite as usize] =
                OverlayTexture::new(device, queue, &self.layout, sampler, image);
        }
    }

    pub(super) fn select_shutter(
        &mut self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        sampler: &gpu::Sampler,
        style: ShutterStyle,
        jacket_side: u8,
    ) -> bool {
        let style_changed = self.style != Some(style);
        let side_changed = self.jacket_side != Some(jacket_side);
        if style_changed {
            self.style = Some(style);
            for sprite in [ShutterLeft, ShutterRight, ShutterShadow] {
                let image = SkinAssets::overlay_image(&self.root, sprite, style, jacket_side);
                self.sprites[sprite as usize] =
                    OverlayTexture::new(device, queue, &self.layout, sampler, image);
            }
        }
        if side_changed {
            self.jacket_side = Some(jacket_side);
            let image = SkinAssets::overlay_image(&self.root, JacketBack, style, jacket_side);
            self.sprites[JacketBack as usize] =
                OverlayTexture::new(device, queue, &self.layout, sampler, image);
        }
        style_changed || side_changed
    }
}

impl OverlayTexture {
    fn new(
        device: &gpu::Device,
        queue: &gpu::Queue,
        layout: &gpu::BindGroupLayout,
        sampler: &gpu::Sampler,
        image: Option<RgbaImage>,
    ) -> Self {
        let max = device.limits().max_texture_dimension_2d;
        let image = image.filter(|image| {
            (1..=max).contains(&image.width()) && (1..=max).contains(&image.height())
        });
        let size = image.as_ref().map(|image| [image.width(), image.height()]);
        let [width, height] = size.unwrap_or([1, 1]);
        let extent = gpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&gpu::TextureDescriptor {
            label: Some("Overlay sprite"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format: gpu::TextureFormat::Rgba8Unorm,
            usage: gpu::TextureUsages::TEXTURE_BINDING | gpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            texture.as_image_copy(),
            image.as_ref().map_or(&[0; 4][..], |image| image.as_raw()),
            gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            extent,
        );
        let binding = device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("Overlay sprite"),
            layout,
            entries: &[
                gpu::BindGroupEntry {
                    binding: 0,
                    resource: gpu::BindingResource::TextureView(
                        &texture.create_view(&Default::default()),
                    ),
                },
                gpu::BindGroupEntry {
                    binding: 1,
                    resource: gpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        Self {
            _texture: texture,
            binding,
            size,
        }
    }
}
