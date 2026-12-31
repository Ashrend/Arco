use std::{collections::HashMap, io, path::Path, sync::Arc};

use arco_presentation::ui::{CUTOFF_SLOPE, Font, Frame, Paint, Sprite, Thumbnail};
use fontdue::{FontSettings, Metrics};
use image::{RgbaImage, imageops::FilterType};
use wgpu as gpu;
use winit::window::Window;

use super::super::ImageJob;
use super::hud_fallback::HudFallback;
use crate::project::assets;

const COMMAND_COUNT: u32 = Sprite::PlayPreview as u32 - Sprite::Save as u32 + 1;
const COMMAND_SHEET: &[u8] = include_bytes!("../../../icons/commands.png");
const COMMAND_SIZES: [u32; 5] = [16, 20, 24, 32, 48];
const SKIN_LIGHT_SC: usize = 6;
const SKIN_LIGHT_TC: usize = 7;
const SIZE: u32 = 2048;
const HEIGHT: u32 = 4096;
const GLYPH_ROW: u32 = 2200;
const THUMBNAIL_ROW: u32 = HEIGHT - 260;
const THUMBNAIL_SIZE: [u32; 2] = [224, 126];
const THUMBNAIL_SLOTS: usize = 16;
const COVER_SIZE: u32 = 128;
const LIGHT_THUMBNAIL: &str = "Playfield/Background/BaseLight.png";
const CONFLICT_THUMBNAIL: &str = "Playfield/Background/BaseConflict.png";
const COVER: Tile = Tile {
    x: 1,
    y: 1,
    width: COVER_SIZE,
    height: COVER_SIZE,
};
pub const WHITE: Tile = Tile {
    x: 134,
    y: 1,
    width: 1,
    height: 1,
};

#[derive(Clone, Copy, Debug)]
pub struct Tile {
    x: u32,
    y: u32,
    pub width: u32,
    pub height: u32,
}

impl Tile {
    pub fn uv(self) -> [f32; 4] {
        [
            (self.x as f32 + 0.5) / SIZE as f32,
            (self.y as f32 + 0.5) / HEIGHT as f32,
            ((self.x + self.width) as f32 - 0.5) / SIZE as f32,
            ((self.y + self.height) as f32 - 0.5) / HEIGHT as f32,
        ]
    }

    pub fn edges(self) -> [f32; 4] {
        [
            self.x as f32 / SIZE as f32,
            self.y as f32 / HEIGHT as f32,
            (self.x + self.width) as f32 / SIZE as f32,
            (self.y + self.height) as f32 / HEIGHT as f32,
        ]
    }
    pub fn segment(self, x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x: self.x + x,
            y: self.y + y,
            width,
            height,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Glyph {
    pub metrics: Metrics,
    pub tile: Option<Tile>,
}

impl Glyph {
    fn can_cache(self) -> bool {
        self.tile.is_some() || self.metrics.width == 0 || self.metrics.height == 0
    }
}

struct PreparedThumbnail {
    slot: usize,
    source: Thumbnail,
    image: Option<RgbaImage>,
}

struct SkinFont {
    fontdue: fontdue::Font,
    outline: Option<ab_glyph::FontVec>,
}

impl std::ops::Deref for SkinFont {
    type Target = fontdue::Font;

    fn deref(&self) -> &Self::Target {
        &self.fontdue
    }
}

impl SkinFont {
    fn rasterize_scaled(
        &self,
        character: char,
        index: u16,
        size_x: u16,
        size_y: u16,
        subpixel: u8,
    ) -> (Metrics, Vec<u8>) {
        use ab_glyph::Font as _;
        if let Some(outline) = &self.outline
            && outline.units_per_em().is_some()
        {
            let id = outline.glyph_id(character);
            if id.0 != 0 {
                return super::text::rasterize_outline(
                    outline, id, size_x, size_y, subpixel, false, false,
                );
            }
        }
        let (metrics, coverage) = self.fontdue.rasterize_indexed(index, f32::from(size_y));
        super::text::trim_ink(metrics, coverage)
    }
}

struct GlyphCache {
    skin: HashMap<(usize, u16, u16, u16, u8), Glyph>,
    fallback: HashMap<(char, u16, u16, u8, u8), Glyph>,
    outline: HashMap<(u8, char, u16, u16, u16, u8), Glyph>,
    shelf: Shelf,
    full: bool,
}

impl GlyphCache {
    fn new() -> Self {
        Self {
            skin: HashMap::new(),
            fallback: HashMap::new(),
            outline: HashMap::new(),
            shelf: Shelf::new(GLYPH_ROW, THUMBNAIL_ROW),
            full: false,
        }
    }

    fn reset(&mut self) {
        self.skin.clear();
        self.fallback.clear();
        self.outline.clear();
        self.shelf = Shelf::new(GLYPH_ROW, THUMBNAIL_ROW);
        self.full = false;
    }

    fn alloc(&mut self, width: u32, height: u32) -> Option<Tile> {
        if width > SIZE - 2 || height >= THUMBNAIL_ROW - GLYPH_ROW {
            return None;
        }
        let tile = self.shelf.alloc(width, height);
        self.full |= tile.is_none();
        tile
    }
}

pub struct Atlas {
    pub texture: gpu::Texture,
    images: Vec<Tile>,
    default_cover: RgbaImage,
    glyphs: GlyphCache,
    default_fonts: Vec<Option<Arc<SkinFont>>>,
    fonts: Vec<Option<Arc<SkinFont>>>,
    combo_embolden: bool,
    desktop_fonts: super::text::DesktopFonts,
    hud_fallback: HudFallback,
    locale: arco_presentation::ui::FontLocale,
    small_commands: Vec<[Tile; COMMAND_SIZES.len()]>,
    thumbnails: [Option<(Thumbnail, bool)>; THUMBNAIL_SLOTS],
    thumbnail_job: Option<ImageJob<PreparedThumbnail>>,
    accept_thumbnail_job: bool,
}

impl Atlas {
    pub fn new(device: &gpu::Device, queue: &gpu::Queue) -> io::Result<Self> {
        let texture = device.create_texture(&gpu::TextureDescriptor {
            label: Some("Editor UI atlas"),
            size: gpu::Extent3d {
                width: SIZE,
                height: HEIGHT,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: gpu::TextureDimension::D2,
            format: gpu::TextureFormat::Rgba8Unorm,
            usage: gpu::TextureUsages::TEXTURE_BINDING | gpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut images = Vec::new();
        let mut shelf = Shelf::new(COVER_SIZE + 4, GLYPH_ROW);
        for &(sprite, relative, limit) in IMAGES {
            let image = fit(default_image(relative)?, limit);
            let tile = shelf
                .alloc(image.width(), image.height())
                .ok_or_else(|| io::Error::other("Not enough room in the UI sprite atlas"))?;
            upload(queue, &texture, tile, image.as_raw());
            debug_assert_eq!(images.len(), sprite as usize);
            images.push(tile);
        }
        let commands = decode(COMMAND_SHEET)?;
        debug_assert_eq!(commands.dimensions(), (COMMAND_COUNT * 96, 96));
        debug_assert_eq!(images.len(), Sprite::Save as usize);
        // Reserve all full-size cells first to preserve the atlas layout.
        let first_command = images.len();
        for _ in 0..COMMAND_COUNT {
            let tile = shelf
                .alloc(96, 96)
                .ok_or_else(|| io::Error::other("Command icon atlas full"))?;
            images.push(tile);
        }
        let mut small_commands = Vec::with_capacity(COMMAND_COUNT as usize);
        for (cell, &tile) in images[first_command..].iter().enumerate() {
            let original =
                image::imageops::crop_imm(&commands, cell as u32 * 96, 0, 96, 96).to_image();
            upload(queue, &texture, tile, original.as_raw());
            let mut variants = [WHITE; COMMAND_SIZES.len()];
            for (slot, size) in variants.iter_mut().zip(COMMAND_SIZES) {
                *slot = shelf
                    .alloc(size, size)
                    .ok_or_else(|| io::Error::other("Command icon atlas full"))?;
                let mut mask = image::imageops::resize(&original, size, size, FilterType::Lanczos3);
                for pixel in mask.pixels_mut() {
                    pixel.0[..3].fill(255);
                }
                upload(queue, &texture, *slot, mask.as_raw());
            }
            small_commands.push(variants);
        }
        for (sprite, size, radius) in [
            (Sprite::Control, 24, 7.),
            (Sprite::Knob, 20, 10.),
            (Sprite::Card, 40, 16.),
        ] {
            let tile = shelf
                .alloc(size, size)
                .ok_or_else(|| io::Error::other("Not enough room for UI controls"))?;
            let pixels = control_sprite(size, radius, sprite == Sprite::Knob);
            upload(queue, &texture, tile, &pixels);
            debug_assert_eq!(images.len(), sprite as usize);
            images.push(tile);
        }
        for &(sprite, width, height, _) in HUD_SPRITES {
            let tile = shelf
                .alloc(width, height)
                .ok_or_else(|| io::Error::other("HUD sprite atlas full"))?;
            let pixels = procedural_hud_sprite(sprite, width, height);
            upload(queue, &texture, tile, &pixels);
            debug_assert_eq!(images.len(), sprite as usize);
            images.push(tile);
        }
        upload(queue, &texture, WHITE, &[255; 4]);
        let default_cover = image::imageops::resize(
            &decode(&assets::read_bytes(assets::DEFAULT_COVER)?)?,
            COVER_SIZE,
            COVER_SIZE,
            FilterType::Triangle,
        );
        let default_fonts = default_skin_fonts()?;
        debug_assert_eq!(small_commands.len(), COMMAND_COUNT as usize);
        let atlas = Self {
            texture,
            images,
            default_cover,
            small_commands,
            desktop_fonts: super::text::DesktopFonts::load()?,
            hud_fallback: HudFallback::load()?,
            locale: Default::default(),
            fonts: default_fonts.clone(),
            default_fonts,
            combo_embolden: false,
            glyphs: GlyphCache::new(),
            thumbnails: Default::default(),
            thumbnail_job: None,
            accept_thumbnail_job: false,
        };
        atlas.set_cover(queue, None);
        Ok(atlas)
    }

    pub fn set_cover(&self, queue: &gpu::Queue, path: Option<&Path>) {
        let cover = path
            .and_then(|path| crate::project::load_image(path).ok())
            .map(|image| {
                image::imageops::resize(&image, COVER_SIZE, COVER_SIZE, FilterType::Triangle)
            });
        upload(
            queue,
            &self.texture,
            COVER,
            cover.as_ref().unwrap_or(&self.default_cover).as_raw(),
        );
    }

    pub fn set_skin(&mut self, queue: &gpu::Queue, root: &Path) {
        self.reload_thumbnails();
        let prefer_native = crate::project::SkinAssets::prefers_native_root(root);
        for &(sprite, relative, limit) in IMAGES {
            if !is_customizable(sprite) {
                continue;
            }
            let tile = self.images[sprite as usize];
            let image =
                load_first_skin_image(root, relative, native_ui_candidates(sprite), prefer_native)
                    .map(|image| {
                        image::imageops::resize(
                            &image,
                            tile.width,
                            tile.height,
                            FilterType::Triangle,
                        )
                    })
                    .map_or_else(
                        || default_image(relative).map(|image| fit(image, limit)),
                        Ok,
                    );
            match image {
                Ok(image) => upload(queue, &self.texture, tile, image.as_raw()),
                Err(error) => eprintln!("{error}"),
            }
        }
        for &(sprite, width, height, candidates) in HUD_SPRITES {
            let tile = self.images[sprite as usize];
            if let Some((&first, aliases)) = candidates.split_first()
                && let Some(image) = load_first_skin_image(root, first, aliases, prefer_native)
            {
                let resized =
                    image::imageops::resize(&image, tile.width, tile.height, FilterType::Triangle);
                upload(queue, &self.texture, tile, resized.as_raw());
            } else {
                let pixels = procedural_hud_sprite(sprite, width, height);
                upload(queue, &self.texture, tile, &pixels);
            }
        }
        self.reload_skin_fonts(root);
    }

    fn reload_skin_fonts(&mut self, root: &Path) {
        let (fonts, combo_embolden) = resolve_skin_fonts(root, &self.default_fonts);
        self.fonts = fonts;
        self.combo_embolden = combo_embolden;
        self.glyphs.reset();
    }

    pub fn combo_embolden(&self) -> bool {
        self.combo_embolden
    }

    pub fn sprite(&self, sprite: Sprite) -> Tile {
        if sprite == Sprite::Cover {
            return COVER;
        }
        self.images[sprite as usize]
    }

    pub fn command(&self, sprite: Sprite, size: f32) -> Option<Tile> {
        let index = (sprite as usize).checked_sub(Sprite::Save as usize)?;
        let tiles = self.small_commands.get(index)?;
        let available = COMMAND_SIZES.into_iter().position(|s| s as f32 >= size);
        Some(available.map_or(self.images[sprite as usize], |i| tiles[i]))
    }
    pub fn begin_frame(&mut self, locale: arco_presentation::ui::FontLocale) {
        if self.locale != locale || self.glyphs.full {
            self.locale = locale;
            self.glyphs.reset();
        }
    }

    pub(super) fn restart_glyph_layout(&mut self) -> bool {
        if self.glyphs.full {
            self.glyphs.reset();
            return true;
        }
        false
    }

    pub(super) fn glyph_shelf_full(&self) -> bool {
        self.glyphs.full
    }

    pub fn reload_thumbnails(&mut self) {
        self.thumbnails.fill(None);
        self.accept_thumbnail_job = false;
    }

    pub fn prepare_thumbnails(
        &mut self,
        window: &Arc<Window>,
        queue: &gpu::Queue,
        frame: &Frame,
    ) -> bool {
        let mut visible = [None; THUMBNAIL_SLOTS];
        for paint in &frame.paint {
            if let Paint::Thumbnail { slot, source, .. } = paint
                && let Some(entry) = visible.get_mut(usize::from(*slot))
            {
                *entry = Some(source);
            }
        }
        let mut changed = false;
        if let Some(result) = self.thumbnail_job.as_ref().and_then(ImageJob::poll) {
            self.thumbnail_job = None;
            match result {
                Ok(PreparedThumbnail {
                    slot,
                    source,
                    image,
                }) if self.accept_thumbnail_job && visible[slot] == Some(&source) => {
                    if let Some(image) = &image {
                        upload(queue, &self.texture, thumbnail_tile(slot), image.as_raw());
                        changed = true;
                    }
                    self.thumbnails[slot] = Some((source, image.is_some()));
                }
                Ok(_) => {}
                Err(error) => eprintln!("背景缩略图加载失败 · {error}"),
            }
        }
        if self.thumbnail_job.is_none()
            && let Some((slot, source)) =
                visible.into_iter().enumerate().find_map(|(slot, source)| {
                    let source = source?;
                    let cached = self.thumbnails[slot].as_ref().map(|(source, _)| source);
                    (cached != Some(source)).then(|| (slot, source.clone()))
                })
        {
            match ImageJob::spawn(window, move || {
                Ok(PreparedThumbnail {
                    slot,
                    image: prepare_thumbnail(&source),
                    source,
                })
            }) {
                Ok(job) => {
                    self.thumbnail_job = Some(job);
                    self.accept_thumbnail_job = true;
                }
                Err(error) => eprintln!("背景缩略图加载失败 · {error}"),
            }
        }
        changed
    }

    pub fn thumbnail(&self, slot: u8, source: &Thumbnail) -> Option<Tile> {
        let slot = usize::from(slot);
        let (cached, found) = self.thumbnails.get(slot)?.as_ref()?;
        (*found && cached == source).then(|| thumbnail_tile(slot))
    }

    pub fn glyph(&mut self, queue: &gpu::Queue, character: char, size: u16, face: Font) -> Glyph {
        self.glyph_scaled_at(queue, character, [size, size], face, 0)
    }

    pub fn glyph_at(
        &mut self,
        queue: &gpu::Queue,
        character: char,
        size: u16,
        face: Font,
        subpixel: u8,
    ) -> Glyph {
        self.glyph_scaled_at(queue, character, [size, size], face, subpixel)
    }

    pub fn glyph_scaled_at(
        &mut self,
        queue: &gpu::Queue,
        character: char,
        [size_x, size_y]: [u16; 2],
        face: Font,
        subpixel: u8,
    ) -> Glyph {
        let Some((preferred, index)) = self.skin_glyph(face, character) else {
            let key = (character, size_x, size_y, face as u8, subpixel);
            if let Some(glyph) = self.glyphs.fallback.get(&key) {
                return *glyph;
            }
            let (metrics, coverage) = self.fallback_mask(face, character, size_x, size_y, subpixel);
            let glyph = self.upload_glyph(queue, metrics, coverage);
            if glyph.can_cache() {
                self.glyphs.fallback.insert(key, glyph);
            }
            return glyph;
        };
        let key = (preferred, index, size_x, size_y, subpixel);
        if let Some(glyph) = self.glyphs.skin.get(&key) {
            return *glyph;
        }
        let (metrics, coverage) = self.fonts[preferred]
            .as_ref()
            .expect("indexed skin font")
            .rasterize_scaled(character, index, size_x, size_y, subpixel);
        let glyph = self.upload_glyph(queue, metrics, coverage);
        if glyph.can_cache() {
            self.glyphs.skin.insert(key, glyph);
        }
        glyph
    }

    fn skin_glyph(&self, face: Font, character: char) -> Option<(usize, u16)> {
        if face.is_desktop() {
            return None;
        }
        let preferred = Self::skin_face(face);
        let lookup = |slot: usize| {
            let index = self.fonts[slot].as_ref()?.lookup_glyph_index(character);
            (index != 0).then_some((slot, index))
        };
        lookup(preferred).or_else(|| {
            if face != Font::SkinLight {
                return None;
            }
            let mut fallbacks = [SKIN_LIGHT_SC, SKIN_LIGHT_TC];
            if self.locale == arco_presentation::ui::FontLocale::ZhHk {
                fallbacks.swap(0, 1);
            }
            fallbacks.into_iter().find_map(lookup)
        })
    }

    /// Returns the font's pair adjustment in device pixels.
    pub fn kern(&self, left: char, right: char, size: u16, face: Font) -> f32 {
        if face.is_desktop() {
            return self
                .desktop_fonts
                .kern(self.locale, left, right, size, face == Font::Semibold);
        }
        if face == Font::SkinLight {
            return match (self.skin_glyph(face, left), self.skin_glyph(face, right)) {
                (Some((a, left)), Some((b, right))) if a == b => self.fonts[a]
                    .as_ref()
                    .and_then(|font| font.horizontal_kern_indexed(left, right, f32::from(size)))
                    .unwrap_or(0.),
                (None, None) => self
                    .desktop_fonts
                    .kern(self.locale, left, right, size, false),
                _ => 0.,
            };
        }
        Self::skin_kern(&self.fonts, left, right, size, face)
    }

    fn skin_kern(
        fonts: &[Option<Arc<SkinFont>>],
        left: char,
        right: char,
        size: u16,
        face: Font,
    ) -> f32 {
        if face.is_desktop() {
            return 0.0;
        }
        let Some(font) = &fonts[Self::skin_face(face)] else {
            return 0.0;
        };
        let left_idx = font.lookup_glyph_index(left);
        let right_idx = font.lookup_glyph_index(right);
        if left_idx == 0 || right_idx == 0 {
            return 0.0;
        }
        font.horizontal_kern_indexed(left_idx, right_idx, f32::from(size))
            .unwrap_or(0.0)
    }

    /// Rasterizes a solid glyph silhouette expanded by `radius_tenths / 10.0` device pixels.
    pub fn dilated_glyph_scaled_at(
        &mut self,
        queue: &gpu::Queue,
        character: char,
        [size_x, size_y]: [u16; 2],
        face: Font,
        radius_tenths: u16,
        subpixel: u8,
    ) -> Glyph {
        let radius_tenths = radius_tenths.max(5);
        let key = (
            face as u8,
            character,
            size_x,
            size_y,
            radius_tenths,
            subpixel,
        );
        if let Some(glyph) = self.glyphs.outline.get(&key) {
            return *glyph;
        }
        let (metrics, coverage) = if let Some((preferred, index)) = self.skin_glyph(face, character)
        {
            self.fonts[preferred]
                .as_ref()
                .expect("indexed skin font")
                .rasterize_scaled(character, index, size_x, size_y, subpixel)
        } else {
            self.fallback_mask(face, character, size_x, size_y, subpixel)
        };
        let glyph = if coverage.is_empty() || metrics.width == 0 || metrics.height == 0 {
            Glyph {
                metrics,
                tile: None,
            }
        } else {
            let (out_metrics, dilated) =
                dilate_glyph(metrics, &coverage, f32::from(radius_tenths) * 0.1);
            self.upload_glyph(queue, out_metrics, dilated)
        };
        if glyph.can_cache() {
            self.glyphs.outline.insert(key, glyph);
        }
        glyph
    }

    fn fallback_mask(
        &self,
        face: Font,
        character: char,
        size_x: u16,
        size_y: u16,
        subpixel: u8,
    ) -> (Metrics, Vec<u8>) {
        if face.is_desktop() || face == Font::SkinLight {
            self.desktop_fonts.rasterize_scaled(
                self.locale,
                character,
                size_x,
                size_y,
                face == Font::Semibold,
                subpixel,
            )
        } else {
            Self::skin_fallback_mask_scaled(
                &self.hud_fallback,
                face,
                character,
                size_x,
                size_y,
                subpixel,
            )
        }
    }

    fn skin_fallback_mask_scaled(
        fallback: &HudFallback,
        face: Font,
        character: char,
        size_x: u16,
        size_y: u16,
        subpixel: u8,
    ) -> (Metrics, Vec<u8>) {
        fallback.rasterize_scaled(
            character,
            size_x,
            size_y,
            matches!(face, Font::SkinSemibold | Font::Difficulty),
            subpixel,
        )
    }

    pub(super) fn line_bounds(&self, face: Font, size: u16) -> [f32; 2] {
        if face.is_desktop() {
            return self
                .desktop_fonts
                .line_bounds(self.locale, size, face == Font::Semibold);
        }
        self.fonts[Self::skin_face(face)]
            .as_ref()
            .and_then(|font| font.horizontal_line_metrics(f32::from(size)))
            .map_or_else(
                || self.hud_fallback.line_bounds(size),
                |m| [-m.ascent, -m.descent],
            )
    }

    fn skin_face(face: Font) -> usize {
        match face {
            Font::Skin => 0,
            Font::SkinSemibold => 1,
            Font::Score => 2,
            Font::SkinCombo => 3,
            Font::Difficulty => 4,
            Font::SkinLight => 5,
            Font::Regular | Font::Semibold | Font::Caption | Font::Tabular => 0,
        }
    }

    fn upload_glyph(&mut self, queue: &gpu::Queue, metrics: Metrics, coverage: Vec<u8>) -> Glyph {
        let tile = if coverage.is_empty() {
            None
        } else {
            self.glyphs
                .alloc(metrics.width as u32, metrics.height as u32)
        };
        if let Some(tile) = tile {
            // The shelf leaves one texel on each side. Rewrite it on every allocation,
            // including after a cache reset, so linear filtering always sees white RGB.
            let padded = Tile {
                x: tile.x - 1,
                y: tile.y - 1,
                width: tile.width + 2,
                height: tile.height + 2,
            };
            let rgba = glyph_pixels(tile.width as usize, tile.height as usize, &coverage);
            upload(queue, &self.texture, padded, &rgba);
        }
        Glyph { metrics, tile }
    }
}

fn dilate_glyph(metrics: Metrics, coverage: &[u8], radius_px: f32) -> (Metrics, Vec<u8>) {
    let r = radius_px.ceil() as i32;
    let pad = r as usize;
    let src_w = metrics.width;
    let src_h = metrics.height;
    let out_w = src_w + pad * 2;
    let out_h = src_h + pad * 2;
    let mut offsets = Vec::new();
    for dy in -r..=r {
        for dx in -r..=r {
            let dist = ((dx * dx + dy * dy) as f32).sqrt();
            if dist <= radius_px + 1.0 {
                offsets.push((dx, dy, dist));
            }
        }
    }
    let mut dilated = vec![0u8; out_w * out_h];
    for oy in 0..out_h {
        let sy_base = oy as i32 - r;
        for ox in 0..out_w {
            let sx_base = ox as i32 - r;
            let mut out = 0.0_f32;
            for &(dx, dy, dist) in &offsets {
                let sx = sx_base + dx;
                let sy = sy_base + dy;
                if sx >= 0 && (sx as usize) < src_w && sy >= 0 && (sy as usize) < src_h {
                    let c = coverage[sy as usize * src_w + sx as usize];
                    if c > 0 {
                        let sample = (f32::from(c) / 255.0 + radius_px - dist).clamp(0.0, 1.0);
                        out = out.max(sample);
                    }
                }
            }
            dilated[oy * out_w + ox] = (out * 255.0).round() as u8;
        }
    }
    let out_metrics = Metrics {
        xmin: metrics.xmin - r,
        ymin: metrics.ymin - r,
        width: out_w,
        height: out_h,
        ..metrics
    };
    (out_metrics, dilated)
}

fn glyph_pixels(width: usize, height: usize, coverage: &[u8]) -> Vec<u8> {
    let stride = width + 2;
    let mut rgba = vec![[255, 255, 255, 0]; stride * (height + 2)];
    for (row, alpha) in rgba
        .chunks_exact_mut(stride)
        .skip(1)
        .zip(coverage.chunks_exact(width))
    {
        for (pixel, &alpha) in row[1..width + 1].iter_mut().zip(alpha) {
            pixel[3] = alpha;
        }
    }
    rgba.into_flattened()
}

struct Shelf {
    x: u32,
    y: u32,
    height: u32,
    limit: u32,
}

impl Shelf {
    fn new(y: u32, limit: u32) -> Self {
        Self {
            x: 1,
            y,
            height: 0,
            limit,
        }
    }

    fn alloc(&mut self, width: u32, height: u32) -> Option<Tile> {
        if self.x + width + 1 > SIZE {
            self.x = 1;
            self.y += self.height + 2;
            self.height = 0;
        }
        if self.y + height + 1 > self.limit {
            return None;
        }
        let tile = Tile {
            x: self.x,
            y: self.y,
            width,
            height,
        };
        self.x += width + 2;
        self.height = self.height.max(height);
        Some(tile)
    }
}

fn upload(queue: &gpu::Queue, texture: &gpu::Texture, tile: Tile, data: &[u8]) {
    queue.write_texture(
        gpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: gpu::Origin3d {
                x: tile.x,
                y: tile.y,
                z: 0,
            },
            aspect: gpu::TextureAspect::All,
        },
        data,
        gpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * tile.width),
            rows_per_image: None,
        },
        gpu::Extent3d {
            width: tile.width,
            height: tile.height,
            depth_or_array_layers: 1,
        },
    );
}

fn decode(bytes: &[u8]) -> io::Result<RgbaImage> {
    image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map(|image| image.to_rgba8())
        .map_err(io::Error::other)
}

fn thumbnail_tile(slot: usize) -> Tile {
    let [width, height] = THUMBNAIL_SIZE;
    let col = slot as u32 % 8;
    let row = slot as u32 / 8;
    Tile {
        x: 1 + col * (width + 2),
        y: THUMBNAIL_ROW + 1 + row * (height + 2),
        width,
        height,
    }
}

fn prepare_thumbnail(source: &Thumbnail) -> Option<RgbaImage> {
    let image = match source {
        Thumbnail::Light => default_thumbnail(LIGHT_THUMBNAIL),
        Thumbnail::Conflict => default_thumbnail(CONFLICT_THUMBNAIL),
        Thumbnail::File(path) => crate::project::load_image(path).ok(),
    }?;
    let [width, height] = THUMBNAIL_SIZE;
    let [source_width, source_height] = [u64::from(image.width()), u64::from(image.height())];
    let [width_ratio, height_ratio] = [u64::from(width), u64::from(height)];
    let crop_width = source_width.min((source_height * width_ratio / height_ratio).max(1));
    let crop_height = source_height.min((source_width * height_ratio / width_ratio).max(1));
    let crop = image::imageops::crop_imm(
        &image,
        ((source_width - crop_width) / 2) as u32,
        ((source_height - crop_height) / 2) as u32,
        crop_width as u32,
        crop_height as u32,
    );
    Some(image::imageops::resize(
        &*crop,
        width,
        height,
        FilterType::Triangle,
    ))
}

fn fit(image: RgbaImage, limit: u32) -> RgbaImage {
    let longest = image.width().max(image.height());
    if longest <= limit {
        return image;
    }
    image::imageops::resize(
        &image,
        (image.width() * limit / longest).max(1),
        (image.height() * limit / longest).max(1),
        FilterType::Triangle,
    )
}

fn control_sprite(size: u32, radius: f32, shaded: bool) -> Vec<u8> {
    let half = size as f32 / 2.;
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let along = |value: u32| (value as f32 + 0.5 - half).abs() - half + radius;
            let [dx, dy] = [along(x), along(y)];
            let distance = dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - radius;
            let inset = (-distance - 1.).clamp(0., 1.);
            let gray = if shaded {
                (153. + 102. * inset).round() as u8
            } else {
                255
            };
            let alpha = ((0.5 - distance).clamp(0., 1.) * 255.).round() as u8;
            pixels.extend([gray, gray, gray, alpha]);
        }
    }
    pixels
}

fn default_image(relative: &str) -> io::Result<RgbaImage> {
    let path = format!("skins/Arco/{relative}");
    decode(&assets::read_bytes(&path)?)
        .map_err(|error| io::Error::new(error.kind(), format!("无法解码皮肤贴图 {path}。{error}")))
}

fn default_thumbnail(relative: &str) -> Option<RgbaImage> {
    default_image(relative)
        .inspect_err(|error| eprintln!("{error}"))
        .ok()
}

fn font(bytes: impl AsRef<[u8]>) -> io::Result<Arc<SkinFont>> {
    let bytes = bytes.as_ref();
    let fontdue =
        fontdue::Font::from_bytes(bytes, FontSettings::default()).map_err(io::Error::other)?;
    let outline = ab_glyph::FontVec::try_from_vec(bytes.to_vec()).ok();
    Ok(Arc::new(SkinFont { fontdue, outline }))
}

fn default_skin_fonts() -> io::Result<Vec<Option<Arc<SkinFont>>>> {
    let load = |relative| {
        font(assets::read_bytes(relative)?)
            .map_err(|error| io::Error::new(error.kind(), format!("{relative}: {error}")))
    };
    let exo = load(assets::DEFAULT_EXO)?;
    Ok(vec![
        Some(load(assets::DEFAULT_NOTO_SANS)?),
        // Fall through to the semibold HUD fallback for the default skin's artist label.
        None,
        Some(exo.clone()),
        Some(exo),
        Some(load(assets::DEFAULT_EXO_SEMIBOLD)?),
        None,
        None,
        None,
    ])
}

fn skin_manifest_fonts(root: &Path) -> [Option<String>; 5] {
    let Ok(bytes) = std::fs::read(root.join("skin.json")) else {
        return Default::default();
    };
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
        return Default::default();
    };
    let Some(fonts) = value.get("fonts").and_then(serde_json::Value::as_object) else {
        return Default::default();
    };
    const KEYS: [&str; 5] = ["title", "artist", "score", "combo", "difficulty"];
    KEYS.map(|key| {
        fonts
            .get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|path| !path.is_empty())
            .map(str::to_owned)
    })
}

fn safe_skin_path(root: &Path, relative: &str) -> Option<std::path::PathBuf> {
    let mut path = root.to_path_buf();
    let mut segments = 0usize;
    for part in relative.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains(':') {
            return None;
        }
        path.push(part);
        segments += 1;
    }
    (segments > 0).then_some(path)
}

fn resolve_skin_fonts(
    root: &Path,
    default_fonts: &[Option<Arc<SkinFont>>],
) -> (Vec<Option<Arc<SkinFont>>>, bool) {
    let manifest = skin_manifest_fonts(root)
        .into_iter()
        .chain([None, None, None]);
    let candidates: [&[&str]; 8] = [
        &[
            "Fonts/L2-Regular.ttf",
            "fonts/L2-Regular.ttf",
            "Fonts/NotoSans-Regular.ttf",
            "fonts/NotoSans-Regular.ttf",
        ],
        &[
            "Fonts/L2-Semibold.ttf",
            "fonts/L2-Semibold.ttf",
            "Fonts/Exo-SemiBold.ttf",
            "fonts/Exo-SemiBold.ttf",
        ],
        &["Fonts/Exo-Regular.ttf", "fonts/Exo-Regular.ttf"],
        &[
            "Fonts/GeosansLight-Bold.ttf",
            "fonts/GeosansLight-Bold.ttf",
            "Fonts/GeosansLight.ttf",
            "fonts/GeosansLight.ttf",
            "Fonts/Exo-Regular.ttf",
            "fonts/Exo-Regular.ttf",
        ],
        &[
            "Fonts/L2-Semibold.ttf",
            "fonts/L2-Semibold.ttf",
            "Fonts/Exo-SemiBold.ttf",
            "fonts/Exo-SemiBold.ttf",
        ],
        &["Fonts/L2-Light.ttf", "fonts/L2-Light.ttf"],
        &[
            "Fonts/NotoSansCJKsc-Light.otf",
            "fonts/NotoSansCJKsc-Light.otf",
        ],
        &[
            "Fonts/NotoSansCJKtc-Light.otf",
            "fonts/NotoSansCJKtc-Light.otf",
        ],
    ];
    let mut combo_embolden = false;
    let fonts = default_fonts
        .iter()
        .cloned()
        .zip(manifest)
        .zip(candidates)
        .enumerate()
        .map(|(index, ((fallback, explicit), files))| {
            let load_at = |path: &Path| {
                let face = font(std::fs::read(path).ok()?).ok()?;
                Some((face, path.to_path_buf()))
            };
            let resolved = explicit
                .as_deref()
                .and_then(|relative| safe_skin_path(root, relative))
                .and_then(|path| load_at(&path))
                .or_else(|| {
                    files.iter().find_map(|relative| {
                        let path = crate::project::join_rel(root, relative);
                        load_at(&path)
                    })
                });
            match resolved {
                Some((face, path)) => {
                    if index == 3 {
                        combo_embolden = path
                            .file_name()
                            .is_some_and(|name| name.eq_ignore_ascii_case("GeosansLight.ttf"));
                    }
                    Some(face)
                }
                None => fallback,
            }
        })
        .collect();
    (fonts, combo_embolden)
}

fn load_first_skin_image(
    root: &Path,
    primary: &str,
    fallbacks: &[&str],
    prefer_native: bool,
) -> Option<RgbaImage> {
    let primary = std::slice::from_ref(&primary);
    let (first, second) = if prefer_native {
        (fallbacks, primary)
    } else {
        (primary, fallbacks)
    };
    first.iter().chain(second).find_map(|relative| {
        crate::project::load_image(&crate::project::join_rel(root, relative)).ok()
    })
}

fn native_ui_candidates(sprite: Sprite) -> &'static [&'static str] {
    match sprite {
        Sprite::Play | Sprite::Pause => &[
            "layouts/1080/ingame/uileft.png",
            "layouts/ingame/uileft.png",
        ],
        Sprite::PlayDown | Sprite::PauseDown => &[
            "layouts/1080/ingame/uileft_pressed.png",
            "layouts/ingame/uileft_pressed.png",
        ],
        Sprite::SongInfo => &["layouts/ingame/uiright.png"],
        Sprite::ProgressGlow => &["layouts/ingame/progress_glow.png"],
        Sprite::ShutterLeft => &["img/shutter_l.png"],
        Sprite::ShutterRight => &["img/shutter_r.png"],
        Sprite::Tutorial => &["layouts/ingame/tutorial_back.png"],
        _ => &[],
    }
}

const HUD_SPRITES: &[(Sprite, u32, u32, &[&str])] = &[
    (
        Sprite::CutoffPast,
        226,
        49,
        &["UI/Difficulties/CutoffPast.png", "img/cutoff_dia_0.png"],
    ),
    (
        Sprite::CutoffPresent,
        226,
        49,
        &["UI/Difficulties/CutoffPresent.png", "img/cutoff_dia_1.png"],
    ),
    (
        Sprite::CutoffFuture,
        226,
        49,
        &[
            "UI/Difficulties/CutoffFuture.png",
            "img/cutoff_dia_2.png",
            "layouts/ingame/cutoff_dia_2.png",
        ],
    ),
    (
        Sprite::CutoffBeyond,
        226,
        49,
        &["UI/Difficulties/CutoffBeyond.png", "img/cutoff_dia_3.png"],
    ),
    (
        Sprite::CutoffEternal,
        226,
        49,
        &["UI/Difficulties/CutoffEternal.png", "img/cutoff_dia_4.png"],
    ),
    (Sprite::Diamond, 24, 24, &[]),
];

/// Procedural HUD ribbons and difficulty menu diamond.
fn procedural_hud_sprite(sprite: Sprite, width: u32, height: u32) -> Vec<u8> {
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    if sprite == Sprite::Diamond {
        let cx = width as f32 * 0.5;
        let cy = height as f32 * 0.5;
        let r = width.min(height) as f32 * 0.5 - 1.5;
        for y in 0..height {
            for x in 0..width {
                let px = x as f32 + 0.5;
                let py = y as f32 + 0.5;
                let d = (px - cx).abs() + (py - cy).abs();
                let cov = (r - d + 0.5).clamp(0.0, 1.0);
                let i = ((y * width + x) * 4) as usize;
                pixels[i..i + 4].copy_from_slice(&[255, 255, 255, (cov * 255.0).round() as u8]);
            }
        }
    } else {
        let base = match sprite {
            Sprite::CutoffPast => [58.0_f32, 162.0, 198.0],
            Sprite::CutoffPresent => [124.0, 168.0, 82.0],
            Sprite::CutoffFuture => [124.0, 82.0, 122.0],
            Sprite::CutoffBeyond => [156.0, 42.0, 62.0],
            Sprite::CutoffEternal => [92.0, 80.0, 134.0],
            _ => return pixels,
        };
        // 45-degree slanted left edge (matching Arcaea cutoff_dia sprites) and flat right edge.
        let slant = height as f32 * CUTOFF_SLOPE;
        for y in 0..height {
            let left_edge = slant * (1.0 - (y as f32 + 0.5) / height as f32);
            let shade = 0.92 + 0.14 * (1.0 - y as f32 / height as f32);
            let rgb = base.map(|channel| (channel * shade).clamp(0.0, 255.0) as u8);
            for x in 0..width {
                let dist = (x as f32 + 0.5) - left_edge + 0.5;
                let cov = dist.clamp(0.0, 1.0);
                let i = ((y * width + x) * 4) as usize;
                pixels[i..i + 3].copy_from_slice(&rgb);
                pixels[i + 3] = (cov * 255.0).round() as u8;
            }
        }
    }

    pixels
}

macro_rules! sprites {
    ($( $name:ident $file:literal $limit:literal ),+ $(,)?) => {
        const IMAGES: &[(Sprite, &str, u32)] = &[
            $((Sprite::$name, $file, $limit)),+
        ];
    };
}

sprites!(
    Top "UI/Top.png" 80, Bottom "UI/Bottom.png" 80, Left "UI/Left.png" 80, Right "UI/Right.png" 80,
    Tool "UI/ToolBackground.png" 100, Play "UI/PlayPause/Play.png" 356,
    PlayDown "UI/PlayPause/PlayPressed.png" 356, Pause "UI/PlayPause/Pause.png" 356,
    PauseDown "UI/PlayPause/PausePressed.png" 356, SongInfo "UI/SongInfo.png" 550,
    Cover "UI/UnknownCover.png" 1, ProgressGlow "UI/ProgressGlow.png" 33,
    Past "UI/Difficulties/Past.png" 96, Present "UI/Difficulties/Present.png" 96,
    Future "UI/Difficulties/Future.png" 96, Beyond "UI/Difficulties/Beyond.png" 96,
    Eternal "UI/Difficulties/Eternal.png" 96, Dialog "UI/Dialog/DialogBackground.png" 448,
    DialogTop "UI/Dialog/DialogTop.png" 448, DialogButton "UI/Dialog/ButtonSingle.png" 256,
    DialogButtonDown "UI/Dialog/ButtonSinglePressed.png" 256,
    DialogButtonDisabled "UI/Dialog/ButtonSingleDisabled.png" 256,
    DialogLeft "UI/Dialog/ButtonDualLeft.png" 196, DialogLeftDown "UI/Dialog/ButtonDualLeftPressed.png" 196,
    DialogLeftDisabled "UI/Dialog/ButtonDualLeftDisabled.png" 196,
    DialogRight "UI/Dialog/ButtonDualRight.png" 196, DialogRightDown "UI/Dialog/ButtonDualRightPressed.png" 196,
    DialogRightDisabled "UI/Dialog/ButtonDualRightDisabled.png" 196,
    ShutterLeft "UI/Shutter/ShutterLeft.png" 540, ShutterRight "UI/Shutter/ShutterRight.png" 438,
    Tutorial "Playfield/Tutorial.png" 768,
);

fn is_customizable(sprite: Sprite) -> bool {
    (Sprite::Play as usize..=Sprite::ShutterRight as usize).contains(&(sprite as usize))
        && sprite != Sprite::Cover
        || sprite == Sprite::Tutorial
}
