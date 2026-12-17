use std::{
    io::{self, Cursor},
    path::Path,
    sync::OnceLock,
};

use crate::project::{SkinAssets, assets, load_image};
use arco_presentation::playfield::{
    SkinSide::{Conflict, Light},
    Texture,
};
use wgpu as gpu;

macro_rules! playfield_asset {
    ($file:literal) => {
        concat!("skins/Arco/Playfield/", $file)
    };
}

const SPRITES: &[(Texture, &str)] = &[
    (
        Texture::Background(Light),
        playfield_asset!("Background/BaseLight.png"),
    ),
    (
        Texture::Background(Conflict),
        playfield_asset!("Background/BaseConflict.png"),
    ),
    (
        Texture::BackgroundDarken,
        playfield_asset!("BackgroundDarken.png"),
    ),
    (
        Texture::Track(Light),
        playfield_asset!("Track/TrackBase/TrackWhite.png"),
    ),
    (
        Texture::Track(Conflict),
        playfield_asset!("Track/TrackBase/TrackDark.png"),
    ),
    (
        Texture::ExtraLane(Light),
        playfield_asset!("Track/TrackExtra/ExtraLaneLight.png"),
    ),
    (
        Texture::ExtraLane(Conflict),
        playfield_asset!("Track/TrackExtra/ExtraLaneConflict.png"),
    ),
    (
        Texture::CriticalLine,
        playfield_asset!("Track/CriticalLine/TrackCriticalLine.png"),
    ),
    (
        Texture::ExtraCriticalLine,
        playfield_asset!("Track/CriticalLine/TrackCriticalLineExtraLight.png"),
    ),
    (
        Texture::Divider,
        playfield_asset!("Track/TrackLaneDivider.png"),
    ),
    (Texture::LaneHit, playfield_asset!("Track/LaneHit.png")),
    (
        Texture::SkyInputLine,
        playfield_asset!("SkyInput/SkyInputLine.png"),
    ),
    (
        Texture::SkyInputLabel,
        playfield_asset!("SkyInput/SkyInputLabel.png"),
    ),
    (
        Texture::ParticleNote,
        playfield_asset!("Particle/ParticleNote/NoteParticles.png"),
    ),
    (
        Texture::ParticleSfxTap,
        playfield_asset!("Particle/ParticleSfxTap.png"),
    ),
    (
        Texture::ParticleArc,
        playfield_asset!("Particle/ParticleArc.png"),
    ),
    (
        Texture::ArcBody(false),
        playfield_asset!("Note/ArcBody/ArcBody.png"),
    ),
    (
        Texture::ArcBody(true),
        playfield_asset!("Note/ArcBody/ArcBodyHighlight.png"),
    ),
    (
        Texture::ArcTap(Light),
        playfield_asset!("Note/ArcTap/ArcTapLight.png"),
    ),
    (
        Texture::ArcTap(Conflict),
        playfield_asset!("Note/ArcTap/ArcTapDark.png"),
    ),
    (
        Texture::ArcTapShadow,
        playfield_asset!("Note/ArcTapShadow.png"),
    ),
    (Texture::ArcCap, playfield_asset!("Note/ArcCap.png")),
    (
        Texture::HeightIndicator,
        playfield_asset!("Note/HeightIndicator.png"),
    ),
    (
        Texture::SfxArcTap(Light, false),
        playfield_asset!("Note/SfxArcTap/SfxArcTapNoteLight.png"),
    ),
    (
        Texture::SfxArcTap(Light, true),
        playfield_asset!("Note/SfxArcTap/SfxArcTapCoreLight.png"),
    ),
    (
        Texture::SfxArcTap(Conflict, false),
        playfield_asset!("Note/SfxArcTap/SfxArcTapNoteDark.png"),
    ),
    (
        Texture::SfxArcTap(Conflict, true),
        playfield_asset!("Note/SfxArcTap/SfxArcTapCoreDark.png"),
    ),
    (
        Texture::Tap(Light),
        playfield_asset!("Note/TapNote/TapNoteLight.png"),
    ),
    (
        Texture::Tap(Conflict),
        playfield_asset!("Note/TapNote/TapNoteDark.png"),
    ),
    (
        Texture::Hold(Light, false),
        playfield_asset!("Note/HoldNote/HoldNoteLight.png"),
    ),
    (
        Texture::Hold(Conflict, false),
        playfield_asset!("Note/HoldNote/HoldNoteDark.png"),
    ),
    (
        Texture::Hold(Light, true),
        playfield_asset!("Note/HoldNote/HoldNoteLightHighlight.png"),
    ),
    (
        Texture::Hold(Conflict, true),
        playfield_asset!("Note/HoldNote/HoldNoteDarkHighlight.png"),
    ),
    (Texture::Cover, assets::DEFAULT_COVER),
];

#[cfg(test)]
pub(super) fn default_sprite_paths() -> impl Iterator<Item = &'static str> {
    SPRITES.iter().map(|&(_, relative)| relative)
}

// Keep this count in sync with skin_textures in playfield.wgsl.
pub(super) const TEXTURE_COUNT: u32 = 46;

fn texture_slot(texture: Texture) -> u32 {
    match texture {
        Texture::Solid | Texture::ArcShadow | Texture::ArcConnection => 0,
        Texture::Bar => 1,
        Texture::Background(Light) => 2,
        Texture::Background(Conflict) => 3,
        Texture::BackgroundDarken => 4,
        Texture::Track(Light) => 5,
        Texture::Track(Conflict) => 6,
        Texture::ExtraLane(Light) => 7,
        Texture::ExtraLane(Conflict) => 8,
        Texture::CriticalLine => 9,
        Texture::ExtraCriticalLine => 10,
        Texture::Divider => 11,
        Texture::LaneHit => 12,
        Texture::SkyInputLine => 13,
        Texture::SkyInputLabel => 14,
        Texture::ParticleNote => 15,
        Texture::ParticleSfxTap => 16,
        Texture::ParticleArc => 17,
        Texture::ArcBody(false) => 18,
        Texture::ArcBody(true) => 19,
        Texture::ArcTap(Light) => 20,
        Texture::ArcTap(Conflict) => 21,
        Texture::ArcTapShadow | Texture::SfxArcTapShadow => 22,
        Texture::Flick => 23,
        Texture::ArcCap | Texture::ArcBackCap => 24,
        Texture::HeightIndicator => 25,
        Texture::SfxArcTap(Light, false) => 26,
        Texture::SfxArcTap(Light, true) => 27,
        Texture::SfxArcTap(Conflict, false) => 28,
        Texture::SfxArcTap(Conflict, true) => 29,
        Texture::Tap(Light) => 30,
        Texture::Tap(Conflict) => 31,
        Texture::Hold(Light, false) => 32,
        Texture::Hold(Conflict, false) => 33,
        Texture::Hold(Light, true) => 34,
        Texture::Hold(Conflict, true) => 35,
        Texture::Cover => 36,
        Texture::HitPure => 37,
        Texture::HitFar => 38,
        Texture::HitLost => 39,
        Texture::ApproachArrow => 40,
        Texture::TraceBodyGold => 41,
        Texture::Redline => 42,
        Texture::ArcahvDistort => 43,
        Texture::ArcahvDebris => 44,
        Texture::VideoBackground => 45,
    }
}

pub(super) fn texture_info(texture: Texture) -> u32 {
    let repeat_v = u32::from(matches!(texture, Texture::Track(_)));
    texture_slot(texture) | (repeat_v << 16)
}

struct SkinBindingResources {
    views: [gpu::TextureView; TEXTURE_COUNT as usize],
    clamp: gpu::Sampler,
    repeat: gpu::Sampler,
    default_video_view: gpu::TextureView,
    video_texture: Option<(gpu::Texture, [u32; 2])>,
}

pub struct Skin {
    pub binding: gpu::BindGroup,
    pub background_aspect: Option<f32>,
    resources: Box<SkinBindingResources>,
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
        let mut views = [const { None }; TEXTURE_COUNT as usize];
        let mut upload = |texture, image: &SkinImage| {
            views[texture_slot(texture) as usize] = Some(image.upload(device, queue));
        };
        let white = SkinImage {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
        };
        upload(Texture::Solid, &white);
        let limit = device.limits().max_texture_dimension_2d;
        let gameplay_image = |texture| {
            assets
                .and_then(|assets| assets.gameplay_texture(texture))
                .and_then(|path| SkinImage::open(&path, limit))
        };
        let override_image = |texture| {
            assets.and_then(|assets| {
                let path = if texture == Texture::Cover {
                    cover.or(Some(assets.cover.as_path()))
                } else {
                    assets.textures.get(&texture).map(|path| path.as_path())
                };
                path.and_then(|path| SkinImage::open(path, limit))
            })
        };
        let bar = gameplay_image(Texture::Bar).unwrap_or(white);
        upload(Texture::Bar, &bar);
        let mut background_aspect = None;
        for &(texture, relative) in SPRITES {
            // SkinAssets resolves selected backgrounds, including explicit external files.
            let prefer_native = assets.is_some_and(SkinAssets::prefers_native)
                && !matches!(texture, Texture::Background(_) | Texture::Cover);
            let (chosen_external, _) = select_skin_image(
                prefer_native,
                || override_image(texture),
                || gameplay_image(texture),
            );
            if let (Texture::Background(side), Some(image), Some(assets)) =
                (texture, &chosen_external, assets)
                && side == assets.side
            {
                background_aspect = Some(image.width as f32 / image.height as f32);
            }
            let mut image = match chosen_external {
                Some(image) => image,
                None => SkinImage::decode(&assets::read_bytes(relative)?).map_err(|error| {
                    io::Error::new(
                        error.kind(),
                        format!("无法解码皮肤贴图 {relative}。{error}"),
                    )
                })?,
            };
            // Hold, ArcTap (including SFX), and track opacity come from the
            // material color; ignore alpha from the source texture.
            if matches!(
                texture,
                Texture::Hold(..) | Texture::ArcTap(_) | Texture::SfxArcTap(..) | Texture::Track(_)
            ) {
                for pixel in image.rgba.chunks_exact_mut(4) {
                    pixel[3] = 255;
                }
            }
            upload(texture, &image);
        }
        for (texture, label, kind) in [
            (Texture::HitPure, "PURE", HitTextKind::Pure),
            (Texture::HitFar, "FAR", HitTextKind::Far),
            (Texture::HitLost, "LOST", HitTextKind::Lost),
        ] {
            let (image, _) = select_skin_image(
                assets.is_some_and(SkinAssets::prefers_native),
                || override_image(texture),
                || gameplay_image(texture),
            );
            let image = image.map_or_else(|| procedural_hit_label(label, kind), Ok)?;
            upload(texture, &image);
        }
        for (texture, fallback) in [
            (Texture::Flick, procedural_flick as fn() -> SkinImage),
            (Texture::ApproachArrow, procedural_approach_arrow),
            (Texture::TraceBodyGold, procedural_trace_body_gold),
            (Texture::Redline, procedural_redline),
            (Texture::ArcahvDistort, procedural_arcahv_distort),
            (Texture::ArcahvDebris, procedural_arcahv_debris),
        ] {
            let (image, _) = select_skin_image(
                assets.is_some_and(SkinAssets::prefers_native),
                || override_image(texture),
                || gameplay_image(texture),
            );
            let image = image.unwrap_or_else(fallback);
            upload(texture, &image);
        }
        let transparent = SkinImage {
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        };
        let default_video_view = transparent.upload(device, queue);
        views[texture_slot(Texture::VideoBackground) as usize] = Some(default_video_view.clone());
        let views = views.map(|view| view.expect("skin texture slot"));
        let binding = create_skin_bind_group(device, layout, &views, &clamp, &repeat);
        Ok(Self {
            binding,
            background_aspect,
            resources: Box::new(SkinBindingResources {
                views,
                clamp,
                repeat,
                default_video_view,
                video_texture: None,
            }),
        })
    }

    pub fn update_video_frame(
        &mut self,
        device: &gpu::Device,
        queue: &gpu::Queue,
        layout: &gpu::BindGroupLayout,
        frame: Option<(u32, u32, &[u8])>,
    ) {
        let slot = texture_slot(Texture::VideoBackground) as usize;
        let res = &mut *self.resources;
        let Some((width, height, rgba)) = frame else {
            if res.video_texture.take().is_some() {
                res.views[slot] = res.default_video_view.clone();
                self.binding =
                    create_skin_bind_group(device, layout, &res.views, &res.clamp, &res.repeat);
            }
            return;
        };
        if width == 0 || height == 0 || rgba.len() < (width as usize) * (height as usize) * 4 {
            return;
        }
        let size = gpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let recreated = match &res.video_texture {
            Some((_, dims)) if *dims == [width, height] => false,
            _ => {
                let texture = device.create_texture(&gpu::TextureDescriptor {
                    label: Some("Arco video background texture"),
                    size,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: gpu::TextureDimension::D2,
                    format: gpu::TextureFormat::Rgba8Unorm,
                    usage: gpu::TextureUsages::COPY_DST | gpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                });
                res.views[slot] = texture.create_view(&Default::default());
                res.video_texture = Some((texture, [width, height]));
                true
            }
        };
        if let Some((texture, _)) = &res.video_texture {
            queue.write_texture(
                texture.as_image_copy(),
                &rgba[..(width as usize) * (height as usize) * 4],
                gpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(width * 4),
                    rows_per_image: Some(height),
                },
                size,
            );
        }
        if recreated {
            self.binding =
                create_skin_bind_group(device, layout, &res.views, &res.clamp, &res.repeat);
        }
    }
}

fn create_skin_bind_group(
    device: &gpu::Device,
    layout: &gpu::BindGroupLayout,
    views: &[gpu::TextureView; TEXTURE_COUNT as usize],
    clamp: &gpu::Sampler,
    repeat: &gpu::Sampler,
) -> gpu::BindGroup {
    let view_refs = views.each_ref();
    device.create_bind_group(&gpu::BindGroupDescriptor {
        label: Some("Playfield skin texture array"),
        layout,
        entries: &[
            gpu::BindGroupEntry {
                binding: 0,
                resource: gpu::BindingResource::TextureViewArray(&view_refs),
            },
            gpu::BindGroupEntry {
                binding: 1,
                resource: gpu::BindingResource::Sampler(clamp),
            },
            gpu::BindGroupEntry {
                binding: 2,
                resource: gpu::BindingResource::Sampler(repeat),
            },
        ],
    })
}

// The bool identifies native provenance; alpha semantics are set by the material above.
fn select_skin_image<T>(
    prefer_native: bool,
    legacy: impl FnOnce() -> Option<T>,
    native: impl FnOnce() -> Option<T>,
) -> (Option<T>, bool) {
    if prefer_native {
        if let Some(image) = native() {
            return (Some(image), true);
        }
        (legacy(), false)
    } else if let Some(image) = legacy() {
        (Some(image), false)
    } else {
        let image = native();
        let is_native = image.is_some();
        (image, is_native)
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
fn procedural_hit_label(text: &str, kind: HitTextKind) -> io::Result<SkinImage> {
    static FONT: OnceLock<io::Result<fontdue::Font>> = OnceLock::new();
    let font = FONT
        .get_or_init(|| {
            fontdue::Font::from_bytes(
                assets::read_bytes(assets::DEFAULT_EXO)?,
                fontdue::FontSettings::default(),
            )
            .map_err(|error| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{}: {error}", assets::DEFAULT_EXO),
                )
            })
        })
        .as_ref()
        .map_err(|error| io::Error::new(error.kind(), error.to_string()))?;
    let (width, height) = (114u32, 108u32);
    let mut rgba = vec![0u8; (width * height * 4) as usize];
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
    Ok(SkinImage {
        width,
        height,
        rgba,
    })
}

/// Upward arrow; the note quad rotates it to match the Flick velocity.
fn procedural_flick() -> SkinImage {
    let (width, height) = (82, 99);
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let dx = ((x as f32 + 0.5) - width as f32 * 0.5).abs();
            let y = y as f32 + 0.5;
            let head = (y - 6.0 - dx * 1.2).min(51.0 - y);
            let shaft = (12.0 - dx).min(y - 45.0).min(90.0 - y);
            let alpha = ((head.max(shaft) + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
            rgba.extend_from_slice(&[255, 255, 255, alpha]);
        }
    }
    SkinImage {
        width,
        height,
        rgba,
    }
}

/// Procedural approach halo for the Arc cap, designed for additive blending.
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

/// Open-source procedural golden trace body (`trace_body_gold.png`, `#f4b942` with bright core).
fn procedural_trace_body_gold() -> SkinImage {
    let (width, height) = (64u32, 64u32);
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let u = (x as f32 + 0.5) / width as f32;
            let d = (u - 0.5).abs() * 2.0; // 0 at center, 1 at edge
            let core = (1.0 - (d / 0.42).min(1.0)).powi(2);
            let body = (1.0 - ((d - 0.72).max(0.0) / 0.28).min(1.0)).powf(1.4);
            let r = (244.0 + (255.0 - 244.0) * core).clamp(0.0, 255.0);
            let g = (185.0 + (248.0 - 185.0) * core).clamp(0.0, 255.0);
            let b = (66.0 + (214.0 - 66.0) * core).clamp(0.0, 255.0);
            let a = (body * 255.0).round().clamp(0.0, 255.0);
            let i = ((y * width + x) * 4) as usize;
            rgba[i] = r as u8;
            rgba[i + 1] = g as u8;
            rgba[i + 2] = b as u8;
            rgba[i + 3] = a as u8;
        }
    }
    SkinImage {
        width,
        height,
        rgba,
    }
}

/// Open-source procedural horizontal warning laser beam for `scenecontrol(t, redline, dur, 0)`.
fn procedural_redline() -> SkinImage {
    let (width, height) = (256u32, 64u32);
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        let v = ((y as f32 + 0.5) / height as f32 - 0.5).abs() * 2.0;
        let core = (1.0 - (v / 0.14).min(1.0)).powi(2);
        let halo = (1.0 - v.min(1.0)).powf(2.6);
        for x in 0..width {
            let u = (x as f32 + 0.5) / width as f32;
            let pulse = 0.88 + 0.12 * (u * 37.0).sin() * (u * 13.0).cos();
            let intensity = ((halo * 0.78 + core * 0.95) * pulse).clamp(0.0, 1.0);
            let r = 255.0_f32;
            let g = (24.0 + 216.0 * core).clamp(0.0, 255.0);
            let b = (56.0 + 188.0 * core).clamp(0.0, 255.0);
            let i = ((y * width + x) * 4) as usize;
            rgba[i] = r as u8;
            rgba[i + 1] = g as u8;
            rgba[i + 2] = b as u8;
            rgba[i + 3] = (intensity * 255.0).round() as u8;
        }
    }
    SkinImage {
        width,
        height,
        rgba,
    }
}

/// Open-source procedural anomaly distortion veil for `scenecontrol(t, arcahvdistort, dur, alpha)`.
fn procedural_arcahv_distort() -> SkinImage {
    let (width, height) = (256u32, 256u32);
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    for y in 0..height {
        let ny = (y as f32 + 0.5) / height as f32 * 2.0 - 1.0;
        let scan = 0.5 + 0.5 * (y as f32 * 0.85).sin();
        for x in 0..width {
            let nx = (x as f32 + 0.5) / width as f32 * 2.0 - 1.0;
            let r_dist = (nx * nx * 0.85 + ny * ny).sqrt().clamp(0.0, 1.4);
            let vignette = ((r_dist - 0.25) / 1.05).clamp(0.0, 1.0).powf(1.3);
            let streak = ((ny * 14.0 + (nx * 5.0).sin() * 1.4).sin().abs().powi(6)) * 0.35;
            let alpha = ((vignette * 0.72 + streak * (0.4 + 0.6 * vignette))
                * (0.82 + 0.18 * scan))
                .clamp(0.0, 0.92);
            let r = (74.0 + 130.0 * streak + 40.0 * vignette).clamp(0.0, 255.0);
            let g = (14.0 + 26.0 * streak).clamp(0.0, 255.0);
            let b = (56.0 + 70.0 * (1.0 - vignette) + 45.0 * streak).clamp(0.0, 255.0);
            let i = ((y * width + x) * 4) as usize;
            rgba[i] = r as u8;
            rgba[i + 1] = g as u8;
            rgba[i + 2] = b as u8;
            rgba[i + 3] = (alpha * 255.0).round() as u8;
        }
    }
    SkinImage {
        width,
        height,
        rgba,
    }
}

/// Open-source procedural fractured glass shards for `scenecontrol(t, arcahvdebris, dur, alpha)`.
fn procedural_arcahv_debris() -> SkinImage {
    let (width, height) = (512u32, 198u32);
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    // Deterministic fractured shards distributed predominantly along the left & right flanks.
    let mut state = 0x5EED_CAFE_u32;
    let mut next_f32 = || -> f32 {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((state >> 8) as f32) / ((1u32 << 24) as f32)
    };
    for shard in 0..46u32 {
        let side = if shard % 2 == 0 { -1.0_f32 } else { 1.0 };
        let cx = if shard < 36 {
            (0.5 + side * (0.22 + next_f32() * 0.27)) * width as f32
        } else {
            (0.15 + next_f32() * 0.70) * width as f32
        };
        let cy = (0.08 + next_f32() * 0.84) * height as f32;
        let rx = 10.0 + next_f32() * 28.0;
        let ry = 4.0 + next_f32() * 14.0;
        let angle = next_f32() * std::f32::consts::TAU;
        let (sin_a, cos_a) = angle.sin_cos();
        let tint_pick = next_f32();
        let (cr, cg, cb) = if tint_pick < 0.45 {
            (235.0_f32, 72.0, 128.0)
        } else if tint_pick < 0.8 {
            (168.0, 96.0, 224.0)
        } else {
            (242.0, 224.0, 250.0)
        };
        let shard_alpha = 0.42 + next_f32() * 0.45;
        let bound = rx.max(ry).ceil() as i32 + 2;
        let x0 = (cx as i32 - bound).max(0) as u32;
        let x1 = (cx as i32 + bound).min(width as i32 - 1) as u32;
        let y0 = (cy as i32 - bound).max(0) as u32;
        let y1 = (cy as i32 + bound).min(height as i32 - 1) as u32;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let dx = x as f32 + 0.5 - cx;
                let dy = y as f32 + 0.5 - cy;
                let lx = (dx * cos_a + dy * sin_a) / rx;
                let ly = (-dx * sin_a + dy * cos_a) / ry;
                // Faceted asymmetric diamond shard.
                let dist = lx.abs() * 0.9 + ly.abs() * 1.15;
                if dist <= 1.0 {
                    let edge = ((1.0 - dist) * 5.0).clamp(0.0, 1.0);
                    let facet = if ly < 0.0 { 1.15 } else { 0.82 };
                    let a = (edge * shard_alpha).clamp(0.0, 1.0);
                    let i = ((y * width + x) * 4) as usize;
                    let dst_a = rgba[i + 3] as f32 / 255.0;
                    let out_a = a + dst_a * (1.0 - a);
                    if out_a > 0.0 {
                        let blend = |src: f32, dst: u8| {
                            ((src * facet).clamp(0.0, 255.0) * a + dst as f32 * dst_a * (1.0 - a))
                                / out_a
                        };
                        rgba[i] = blend(cr, rgba[i]).round().clamp(0.0, 255.0) as u8;
                        rgba[i + 1] = blend(cg, rgba[i + 1]).round().clamp(0.0, 255.0) as u8;
                        rgba[i + 2] = blend(cb, rgba[i + 2]).round().clamp(0.0, 255.0) as u8;
                        rgba[i + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
                    }
                }
            }
        }
    }
    SkinImage {
        width,
        height,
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

    fn upload(&self, device: &gpu::Device, queue: &gpu::Queue) -> gpu::TextureView {
        let size = gpu::Extent3d {
            width: self.width,
            height: self.height,
            depth_or_array_layers: 1,
        };
        let texture = device.create_texture(&gpu::TextureDescriptor {
            label: Some("Arco skin texture"),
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
        texture.create_view(&Default::default())
    }
}

#[cfg(test)]
mod skin_selection_tests {
    use super::select_skin_image;

    #[test]
    fn skin_texture_priority_preserves_native_alpha_and_falls_back() {
        assert_eq!(
            select_skin_image(true, || Some("legacy"), || Some("native")),
            (Some("native"), true)
        );
        assert_eq!(
            select_skin_image(false, || Some("legacy"), || Some("native")),
            (Some("legacy"), false)
        );
        assert_eq!(
            select_skin_image(true, || Some("legacy"), || None),
            (Some("legacy"), false)
        );
        assert_eq!(
            select_skin_image(false, || None, || Some("native")),
            (Some("native"), true)
        );
        assert_eq!(
            select_skin_image::<()>(true, || None, || None),
            (None, false)
        );
    }
}
