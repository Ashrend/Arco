use std::{
    collections::HashMap,
    io::{self, Cursor},
    path::Path,
};

use crate::project::{SkinAssets, load_image};
use arcade_presentation::playfield::{
    SkinSide::{Conflict, Light},
    Texture,
};
use wgpu as gpu;

macro_rules! png {
    ($file:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/skins/Arcade-Go/Playfield/",
            $file
        ))
    };
}

const SPRITES: &[(Texture, &[u8])] = &[
    (Texture::Background(Light), png!("Background/BaseLight.png")),
    (
        Texture::Background(Conflict),
        png!("Background/BaseConflict.png"),
    ),
    (Texture::BackgroundDarken, png!("BackgroundDarken.png")),
    (
        Texture::Track(Light),
        png!("Track/TrackBase/TrackWhite.png"),
    ),
    (
        Texture::Track(Conflict),
        png!("Track/TrackBase/TrackDark.png"),
    ),
    (
        Texture::ExtraLane(Light),
        png!("Track/TrackExtra/ExtraLaneLight.png"),
    ),
    (
        Texture::ExtraLane(Conflict),
        png!("Track/TrackExtra/ExtraLaneConflict.png"),
    ),
    (
        Texture::CriticalLine,
        png!("Track/CriticalLine/TrackCriticalLine.png"),
    ),
    (
        Texture::ExtraCriticalLine,
        png!("Track/CriticalLine/TrackCriticalLineExtraLight.png"),
    ),
    (Texture::Divider, png!("Track/TrackLaneDivider.png")),
    (Texture::SkyInputLine, png!("SkyInput/SkyInputLine.png")),
    (Texture::SkyInputLabel, png!("SkyInput/SkyInputLabel.png")),
    (
        Texture::ParticleNote,
        png!("Particle/ParticleNote/NoteParticles.png"),
    ),
    (Texture::ParticleSfxTap, png!("Particle/ParticleSfxTap.png")),
    (Texture::ParticleArc, png!("Particle/ParticleArc.png")),
    (Texture::ArcBody(false), png!("Note/ArcBody/ArcBody.png")),
    (
        Texture::ArcBody(true),
        png!("Note/ArcBody/ArcBodyHighlight.png"),
    ),
    (Texture::ArcTap(Light), png!("Note/ArcTap/ArcTapLight.png")),
    (
        Texture::ArcTap(Conflict),
        png!("Note/ArcTap/ArcTapDark.png"),
    ),
    (Texture::ArcTapShadow, png!("Note/ArcTapShadow.png")),
    (Texture::Flick, png!("Note/Flick.png")),
    (Texture::ArcCap, png!("Note/ArcCap.png")),
    (Texture::HeightIndicator, png!("Note/HeightIndicator.png")),
    (
        Texture::SfxArcTap(Light, false),
        png!("Note/SfxArcTap/SfxArcTapNoteLight.png"),
    ),
    (
        Texture::SfxArcTap(Light, true),
        png!("Note/SfxArcTap/SfxArcTapCoreLight.png"),
    ),
    (
        Texture::SfxArcTap(Conflict, false),
        png!("Note/SfxArcTap/SfxArcTapNoteDark.png"),
    ),
    (
        Texture::SfxArcTap(Conflict, true),
        png!("Note/SfxArcTap/SfxArcTapCoreDark.png"),
    ),
    (Texture::Tap(Light), png!("Note/TapNote/TapNoteLight.png")),
    (Texture::Tap(Conflict), png!("Note/TapNote/TapNoteDark.png")),
    (
        Texture::Hold(Light, false),
        png!("Note/HoldNote/HoldNoteLight.png"),
    ),
    (
        Texture::Hold(Conflict, false),
        png!("Note/HoldNote/HoldNoteDark.png"),
    ),
    (
        Texture::Hold(Light, true),
        png!("Note/HoldNote/HoldNoteLightHighlight.png"),
    ),
    (
        Texture::Hold(Conflict, true),
        png!("Note/HoldNote/HoldNoteDarkHighlight.png"),
    ),
];

pub struct Skin {
    bindings: HashMap<Texture, gpu::BindGroup>,
    pub background_aspect: Option<f32>,
}

impl Skin {
    pub fn load(
        device: &gpu::Device,
        queue: &gpu::Queue,
        layout: &gpu::BindGroupLayout,
    ) -> io::Result<Self> {
        Self::with_assets(device, queue, layout, None, None)
    }

    pub fn with_assets(
        device: &gpu::Device,
        queue: &gpu::Queue,
        layout: &gpu::BindGroupLayout,
        assets: Option<&SkinAssets>,
        cover: Option<&Path>,
    ) -> io::Result<Self> {
        let clamp = sampler(device, gpu::AddressMode::ClampToEdge);
        let repeat = sampler(device, gpu::AddressMode::Repeat);
        let mut bindings = HashMap::new();
        let white = SkinImage {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
        };
        bindings.insert(Texture::Solid, white.upload(device, queue, layout, &clamp));
        let limit = device.limits().max_texture_dimension_2d;
        let gameplay_image = |texture| {
            assets
                .and_then(|assets| assets.gameplay_texture(texture))
                .and_then(|path| SkinImage::open(&path, limit))
        };
        let bar = gameplay_image(Texture::Bar).unwrap_or(white);
        bindings.insert(Texture::Bar, bar.upload(device, queue, layout, &clamp));
        let mut background_aspect = None;
        let default_cover =
            include_bytes!("../../../../assets/skins/Arcade-Go/UI/UnknownCover.png");
        for (texture, bytes) in SPRITES
            .iter()
            .copied()
            .chain([(Texture::Cover, default_cover.as_slice())])
        {
            let override_image = assets.and_then(|assets| {
                let path = if texture == Texture::Cover {
                    cover.or(Some(assets.cover.as_path()))
                } else {
                    assets.textures.get(&texture).map(|path| path.as_path())
                };
                path.and_then(|path| {
                    SkinImage::open(path, device.limits().max_texture_dimension_2d)
                })
            });
            if let (Texture::Background(side), Some(image), Some(assets)) =
                (texture, &override_image, assets)
                && side == assets.side
            {
                background_aspect = Some(image.width as f32 / image.height as f32);
            }
            let native_image = override_image
                .is_none()
                .then(|| gameplay_image(texture))
                .flatten();
            let use_source_alpha = native_image.is_some();
            let mut image = override_image
                .or(native_image)
                .map_or_else(|| SkinImage::decode(bytes), Ok)
                .map_err(|error| {
                    io::Error::new(
                        error.kind(),
                        format!("Skin texture {texture:?} failed to decode. {error}"),
                    )
                })?;
            // These Unity shaders read the texture's RGB and supply alpha from note state.
            if !use_source_alpha
                && matches!(
                    texture,
                    Texture::Hold(..) | Texture::ArcTap(_) | Texture::SfxArcTap(..)
                )
            {
                for pixel in image.rgba.chunks_exact_mut(4) {
                    pixel[3] = 255;
                }
            }
            let sampler = if matches!(texture, Texture::Track(_)) {
                &repeat
            } else {
                &clamp
            };
            bindings.insert(texture, image.upload(device, queue, layout, sampler));
        }
        Ok(Self {
            bindings,
            background_aspect,
        })
    }

    pub fn binding(&self, texture: Texture) -> &gpu::BindGroup {
        let texture = match texture {
            Texture::ArcShadow | Texture::ArcConnection => Texture::Solid,
            Texture::ArcBackCap => Texture::ArcCap,
            Texture::SfxArcTapShadow => Texture::ArcTapShadow,
            _ => texture,
        };
        &self.bindings[&texture]
    }
}

fn sampler(device: &gpu::Device, address_mode_v: gpu::AddressMode) -> gpu::Sampler {
    device.create_sampler(&gpu::SamplerDescriptor {
        address_mode_v,
        mag_filter: gpu::FilterMode::Linear,
        min_filter: gpu::FilterMode::Linear,
        ..Default::default()
    })
}

struct SkinImage {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl SkinImage {
    fn open(path: &Path, limit: u32) -> Option<Self> {
        if !path.is_file() {
            return None;
        }
        match load_image(path) {
            Ok(image) if image.width() <= limit && image.height() <= limit => Some(Self {
                width: image.width(),
                height: image.height(),
                rgba: image.into_raw(),
            }),
            Ok(_) => {
                eprintln!("皮肤图片超过设备尺寸 · {}", path.display());
                None
            }
            Err(error) => {
                eprintln!("皮肤图片读取失败 · {} · {error}", path.display());
                None
            }
        }
    }

    fn decode(data: &[u8]) -> io::Result<Self> {
        let mut decoder = png::Decoder::new(Cursor::new(data));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info()?;
        let mut pixels = vec![
            0;
            reader.output_buffer_size().ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "Invalid image dimensions")
            })?
        ];
        let info = reader.next_frame(&mut pixels)?;
        pixels.truncate(info.buffer_size());
        use png::ColorType;
        let rgba = match info.color_type {
            ColorType::Rgba => pixels,
            ColorType::Rgb => pixels
                .chunks_exact(3)
                .flat_map(|p| [p[0], p[1], p[2], 255])
                .collect(),
            ColorType::GrayscaleAlpha => pixels
                .chunks_exact(2)
                .flat_map(|p| [p[0], p[0], p[0], p[1]])
                .collect(),
            ColorType::Grayscale => pixels
                .into_iter()
                .flat_map(|luma| [luma, luma, luma, 255])
                .collect(),
            ColorType::Indexed => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Unexpanded PNG palette",
                ));
            }
        };
        Ok(Self {
            width: info.width,
            height: info.height,
            rgba,
        })
    }

    fn upload(
        &self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        layout: &gpu::BindGroupLayout,
        sampler: &gpu::Sampler,
    ) -> gpu::BindGroup {
        let size = gpu::Extent3d {
            width: self.width,
            height: self.height,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&gpu::TextureDescriptor {
            label: Some("Arcade-Go skin texture"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format: gpu::TextureFormat::Rgba8Unorm,
            usage: gpu::TextureUsages::COPY_DST | gpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        queue.write_texture(
            texture.as_image_copy(),
            &self.rgba,
            gpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(self.width * 4),
                rows_per_image: Some(self.height),
            },
            size,
        );
        let view = texture.create_view(&Default::default());
        device.create_bind_group(&gpu::BindGroupDescriptor {
            label: Some("Playfield skin texture bindings"),
            layout,
            entries: &[
                gpu::BindGroupEntry {
                    binding: 0,
                    resource: gpu::BindingResource::TextureView(&view),
                },
                gpu::BindGroupEntry {
                    binding: 1,
                    resource: gpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }
}
