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
    (Texture::LaneHit, png!("Track/LaneHit.png")),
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
            let native_image = override_image
                .is_none()
                .then(|| gameplay_image(texture))
                .flatten();
            let use_source_alpha = native_image.is_some();
            let chosen_external = override_image.or(native_image);
            if let (Texture::Background(side), Some(image), Some(assets)) =
                (texture, &chosen_external, assets)
                && side == assets.side
            {
                background_aspect = Some(image.width as f32 / image.height as f32);
            }
            let mut image = chosen_external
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
        for (texture, label, kind) in [
            (Texture::HitPure, "PURE", HitTextKind::Pure),
            (Texture::HitFar, "FAR", HitTextKind::Far),
            (Texture::HitLost, "LOST", HitTextKind::Lost),
        ] {
            let override_image = assets
                .and_then(|assets| assets.textures.get(&texture))
                .and_then(|path| SkinImage::open(path, limit));
            let image = override_image
                .or_else(|| gameplay_image(texture))
                .unwrap_or_else(|| procedural_hit_label(label, kind));
            bindings.insert(texture, image.upload(device, queue, layout, &clamp));
        }
        // Arcaea 7.0.260c (§7.10): approach_arrow centered on arc_cap, procedural open-source fallback.
        let approach_arrow = assets
            .and_then(|assets| assets.textures.get(&Texture::ApproachArrow))
            .and_then(|path| SkinImage::open(path, limit))
            .or_else(|| gameplay_image(Texture::ApproachArrow))
            .unwrap_or_else(procedural_approach_arrow);
        bindings.insert(
            Texture::ApproachArrow,
            approach_arrow.upload(device, queue, layout, &clamp),
        );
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

#[derive(Clone, Copy)]
enum HitTextKind {
    Pure,
    Far,
    Lost,
}

/// Procedural open-source default judgment sprite (114x108 to match official aspect ratio).
fn procedural_hit_label(text: &str, kind: HitTextKind) -> SkinImage {
    let (width, height) = (114u32, 108u32);
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    let font_bytes = include_bytes!("../../../../assets/skins/Arcade-Go/Fonts/Exo-Regular.ttf");
    let Ok(font) =
        fontdue::Font::from_bytes(font_bytes.as_slice(), fontdue::FontSettings::default())
    else {
        return SkinImage {
            width,
            height,
            rgba,
        };
    };
    let px_size = 28.0_f32;
    let glyphs: Vec<_> = text.chars().map(|ch| font.rasterize(ch, px_size)).collect();
    let spacing = 1.5_f32;
    let total_w: f32 = glyphs.iter().map(|(m, _)| m.advance_width).sum::<f32>()
        + spacing * glyphs.len().saturating_sub(1) as f32;
    let mut mask = vec![0.0_f32; (width * height) as usize];
    let start_x = (width as f32 - total_w) * 0.5;
    let baseline = height as f32 * 0.5 + px_size * 0.34;
    let mut cursor_x = start_x;
    for (metrics, cov) in &glyphs {
        let gx0 = (cursor_x + metrics.xmin as f32).round() as i32;
        let gy0 = (baseline - (metrics.height as f32 + metrics.ymin as f32)).round() as i32;
        for row in 0..metrics.height {
            for col in 0..metrics.width {
                let x = gx0 + col as i32;
                let y = gy0 + row as i32;
                if x >= 0 && x < width as i32 && y >= 0 && y < height as i32 {
                    let v = cov[row * metrics.width + col] as f32 / 255.0;
                    let idx = (y as u32 * width + x as u32) as usize;
                    mask[idx] = mask[idx].max(v);
                }
            }
        }
        cursor_x += metrics.advance_width + spacing;
    }
    let cy = height as f32 * 0.5;
    if matches!(kind, HitTextKind::Pure) {
        // Flanking magenta & cyan faceted diamonds matching Arcaea's PURE framing.
        for (cx, is_right) in [(11.5_f32, false), (width as f32 - 11.5, true)] {
            let r = 6.5_f32;
            for y in 0..height {
                for x in 0..width {
                    let dx = (x as f32 + 0.5 - cx).abs();
                    let dy = (y as f32 + 0.5 - cy).abs();
                    let d = dx + dy - r;
                    let cov = (0.7 - d).clamp(0.0, 1.0);
                    let glow = (1.0 - (d.max(0.0) / 5.5)).clamp(0.0, 1.0).powi(2) * 0.45;
                    if cov > 0.0 || glow > 0.0 {
                        let upper = (y as f32 + 0.5) < cy;
                        let rgb = match (is_right, upper) {
                            (false, true) => [170.0_f32, 20.0, 130.0],
                            (false, false) => [215.0, 70.0, 235.0],
                            (true, true) => [10.0, 75.0, 185.0],
                            (true, false) => [40.0, 165.0, 215.0],
                        };
                        let alpha = (cov + glow * (1.0 - cov)).clamp(0.0, 1.0);
                        let i = ((y * width + x) * 4) as usize;
                        rgba[i] = rgb[0] as u8;
                        rgba[i + 1] = rgb[1] as u8;
                        rgba[i + 2] = rgb[2] as u8;
                        rgba[i + 3] = (alpha * 255.0).round() as u8;
                    }
                }
            }
        }
    }
    // Soft bloom halo behind text + gradient fill on top.
    for y in 0..height {
        for x in 0..width {
            let idx = (y * width + x) as usize;
            let cov = mask[idx];
            let mut halo = 0.0_f32;
            for oy in -2..=2_i32 {
                for ox in -2..=2_i32 {
                    let nx = x as i32 + ox;
                    let ny = y as i32 + oy;
                    if nx >= 0 && nx < width as i32 && ny >= 0 && ny < height as i32 {
                        let dist = ((ox * ox + oy * oy) as f32).sqrt();
                        let w = (1.0 - dist / 3.0).max(0.0);
                        halo = halo.max(mask[(ny as u32 * width + nx as u32) as usize] * w);
                    }
                }
            }
            if cov <= 0.001 && halo <= 0.001 {
                continue;
            }
            let tx = ((x as f32 - 22.0) / (width as f32 - 44.0)).clamp(0.0, 1.0);
            let upper = (y as f32 + 0.5) < cy;
            let (fg, glow_col) = match kind {
                HitTextKind::Pure => {
                    let top = [
                        198.0 + (20.0 - 198.0) * tx,
                        28.0 + (142.0 - 28.0) * tx,
                        162.0 + (182.0 - 162.0) * tx,
                    ];
                    let bot = [
                        236.0 + (62.0 - 236.0) * tx,
                        108.0 + (194.0 - 108.0) * tx,
                        248.0 + (235.0 - 248.0) * tx,
                    ];
                    (if upper { top } else { bot }, [225.0_f32, 165.0, 255.0])
                }
                HitTextKind::Far => (
                    if upper {
                        [224.0, 148.0, 42.0]
                    } else {
                        [250.0, 198.0, 96.0]
                    },
                    [255.0, 200.0, 110.0],
                ),
                HitTextKind::Lost => (
                    if upper {
                        [196.0, 44.0, 62.0]
                    } else {
                        [238.0, 92.0, 108.0]
                    },
                    [255.0, 105.0, 120.0],
                ),
            };
            let halo_a = halo * 0.45;
            let out_a = (cov + halo_a * (1.0 - cov)).clamp(0.0, 1.0);
            let i = idx * 4;
            let bg_a = rgba[i + 3] as f32 / 255.0;
            let final_a = (out_a + bg_a * (1.0 - out_a)).clamp(0.0, 1.0);
            if final_a > 0.001 {
                for c in 0..3 {
                    let text_c =
                        (fg[c] * cov + glow_col[c] * halo_a * (1.0 - cov)) / out_a.max(0.001);
                    let blended =
                        (text_c * out_a + rgba[i + c] as f32 * bg_a * (1.0 - out_a)) / final_a;
                    rgba[i + c] = blended.round().clamp(0.0, 255.0) as u8;
                }
                rgba[i + 3] = (final_a * 255.0).round() as u8;
            }
        }
    }
    SkinImage {
        width,
        height,
        rgba,
    }
}

/// Procedural open-source approach halo diamond/ring for ArcCap (§7.10), designed for additive blend.
fn procedural_approach_arrow() -> SkinImage {
    let size = 128u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let c = (size as f32 - 1.0) * 0.5;
    let outer_r = size as f32 * 0.42;
    let inner_r = size as f32 * 0.34;
    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32 - c).abs();
            let dy = (y as f32 - c).abs();
            let d = dx + dy;
            // Thin diamond ring + 4 corner chevron accents.
            let ring_dist = ((d - outer_r).abs()).min((d - inner_r).abs());
            let ring = (1.0 - (ring_dist / 3.2)).clamp(0.0, 1.0).powi(2) * 0.55;
            let between = if d >= inner_r && d <= outer_r {
                0.22
            } else {
                0.0
            };
            let corner_accent = if (dx < 5.0 || dy < 5.0) && (d - outer_r).abs() < 7.0 {
                (1.0 - (d - outer_r).abs() / 7.0) * 0.45
            } else {
                0.0
            };
            let alpha = (ring + between + corner_accent).clamp(0.0, 1.0);
            if alpha > 0.002 {
                let i = ((y * size + x) * 4) as usize;
                rgba[i] = 235;
                rgba[i + 1] = 228;
                rgba[i + 2] = 255;
                rgba[i + 3] = (alpha * 255.0).round() as u8;
            }
        }
    }
    SkinImage {
        width: size,
        height: size,
        rgba,
    }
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
