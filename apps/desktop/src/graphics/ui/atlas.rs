use std::{collections::HashMap, io, path::Path};

use arcade_presentation::ui::{Font, Sprite, Thumbnail};
use fontdue::{FontSettings, Metrics};
use image::{RgbaImage, imageops::FilterType};
use wgpu as gpu;

const SIZE: u32 = 2048;
const GLYPH_ROW: u32 = 1600;
const THUMBNAIL_ROW: u32 = SIZE - 112;
const THUMBNAIL_SIZE: [u32; 2] = [144, 108];
const COVER_SIZE: u32 = 128;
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
        let size = SIZE as f32;
        [
            (self.x as f32 + 0.5) / size,
            (self.y as f32 + 0.5) / size,
            ((self.x + self.width) as f32 - 0.5) / size,
            ((self.y + self.height) as f32 - 0.5) / size,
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

pub struct Atlas {
    pub texture: gpu::Texture,
    images: Vec<Tile>,
    glyphs: HashMap<(usize, u16, u16), Glyph>,
    shelf: Shelf,
    fonts: Vec<fontdue::Font>,
    thumbnails: [Option<(Thumbnail, bool)>; 4],
}

impl Atlas {
    pub fn new(device: &gpu::Device, queue: &gpu::Queue) -> io::Result<Self> {
        let texture = device.create_texture(&gpu::TextureDescriptor {
            label: Some("Editor UI atlas"),
            size: gpu::Extent3d {
                width: SIZE,
                height: SIZE,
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
        for (sprite, _, bytes, limit) in IMAGES {
            let image = fit(decode(bytes)?, *limit);
            let tile = shelf
                .alloc(image.width(), image.height())
                .ok_or_else(|| io::Error::other("Not enough room in the UI sprite atlas"))?;
            upload(queue, &texture, tile, image.as_raw());
            debug_assert_eq!(images.len(), *sprite as usize);
            images.push(tile);
        }
        for (sprite, radius) in [(Sprite::Control, 4.), (Sprite::Knob, 10.)] {
            let size = 20;
            let tile = shelf
                .alloc(size, size)
                .ok_or_else(|| io::Error::other("Not enough room for UI controls"))?;
            let pixels = control_sprite(size, radius);
            upload(queue, &texture, tile, &pixels);
            debug_assert_eq!(images.len(), sprite as usize);
            images.push(tile);
        }
        upload(queue, &texture, WHITE, &[255; 4]);
        let mut fonts = vec![
            font(assets!("Fonts/NotoSans-Regular.ttf"))?,
            font(assets!("Fonts/Exo-Regular.ttf"))?,
        ];
        if let Some(fallback) = cjk_font() {
            fonts.push(fallback);
        }
        let atlas = Self {
            texture,
            images,
            fonts,
            glyphs: HashMap::new(),
            shelf: Shelf::new(GLYPH_ROW, THUMBNAIL_ROW),
            thumbnails: Default::default(),
        };
        atlas.set_cover(queue, None);
        Ok(atlas)
    }

    pub fn set_cover(&self, queue: &gpu::Queue, path: Option<&Path>) {
        let image = path
            .and_then(|path| crate::project::load_image(path).ok())
            .unwrap_or_else(|| decode(assets!("UI/UnknownCover.png")).expect("Bundled cover"));
        let cover = image::imageops::resize(&image, COVER_SIZE, COVER_SIZE, FilterType::Triangle);
        upload(queue, &self.texture, COVER, cover.as_raw());
    }

    pub fn set_skin(&mut self, queue: &gpu::Queue, root: &Path) {
        self.thumbnails.fill(None);
        for &(sprite, relative, bytes, limit) in IMAGES {
            if !is_customizable(sprite) {
                continue;
            }
            let tile = self.images[sprite as usize];
            let image = if let Ok(image) = crate::project::load_image(&root.join(relative)) {
                image::imageops::resize(&image, tile.width, tile.height, FilterType::Triangle)
            } else {
                fit(decode(bytes).expect("Bundled editor skin"), limit)
            };
            upload(queue, &self.texture, tile, image.as_raw());
        }
    }

    pub fn sprite(&self, sprite: Sprite) -> Tile {
        if sprite == Sprite::Cover {
            return COVER;
        }
        self.images[sprite as usize]
    }

    pub fn begin_frame(&mut self) {
        if self.shelf.y >= THUMBNAIL_ROW - 145 {
            self.glyphs.clear();
            self.shelf = Shelf::new(GLYPH_ROW, THUMBNAIL_ROW);
        }
    }

    pub fn thumbnail(&mut self, queue: &gpu::Queue, slot: u8, source: &Thumbnail) -> Option<Tile> {
        let [width, height] = THUMBNAIL_SIZE;
        let tile = Tile {
            x: 1 + u32::from(slot) * (width + 2),
            y: THUMBNAIL_ROW,
            width,
            height,
        };
        let entry = self.thumbnails.get_mut(usize::from(slot))?;
        if let Some((cached, found)) = entry
            && cached == source
        {
            return found.then_some(tile);
        }
        let image = match source {
            Thumbnail::Light => decode(assets!("Playfield/Background/BaseLight.png")).ok(),
            Thumbnail::Conflict => decode(assets!("Playfield/Background/BaseConflict.png")).ok(),
            Thumbnail::File(path) => crate::project::load_image(path).ok(),
        };
        if let Some(image) = &image {
            let image = image::imageops::thumbnail(image, width, height);
            let mut canvas = RgbaImage::new(width, height);
            let [left, top] = [(width - image.width()) / 2, (height - image.height()) / 2];
            image::imageops::replace(&mut canvas, &image, i64::from(left), i64::from(top));
            upload(queue, &self.texture, tile, canvas.as_raw());
        }
        *entry = Some((source.clone(), image.is_some()));
        image.is_some().then_some(tile)
    }

    pub fn glyph(&mut self, queue: &gpu::Queue, character: char, size: u16, face: Font) -> Glyph {
        let preferred = usize::from(face == Font::Score);
        let index = self.fonts[preferred].lookup_glyph_index(character);
        let (face, index) = if index != 0 {
            (preferred, index)
        } else {
            self.fonts
                .iter()
                .enumerate()
                .find_map(|(face, font)| {
                    let index = font.lookup_glyph_index(character);
                    (index != 0).then_some((face, index))
                })
                .unwrap_or((preferred, 0))
        };
        let key = (face, index, size);
        if let Some(glyph) = self.glyphs.get(&key) {
            return *glyph;
        }
        let (metrics, coverage) = self.fonts[face].rasterize_indexed(index, f32::from(size));
        let tile = if coverage.is_empty() {
            None
        } else {
            self.shelf
                .alloc(metrics.width as u32, metrics.height as u32)
        };
        if let Some(tile) = tile {
            let rgba: Vec<u8> = coverage
                .iter()
                .flat_map(|&alpha| [255, 255, 255, alpha])
                .collect();
            upload(queue, &self.texture, tile, &rgba);
        }
        let glyph = Glyph { metrics, tile };
        self.glyphs.insert(key, glyph);
        glyph
    }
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

fn control_sprite(size: u32, radius: f32) -> Vec<u8> {
    let half = size as f32 / 2.;
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let along = |value: u32| (value as f32 + 0.5 - half).abs() - half + radius;
            let [dx, dy] = [along(x), along(y)];
            let distance = dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - radius;
            let inset = (-distance - 1.).clamp(0., 1.);
            let gray = (153. + 102. * inset).round() as u8;
            let alpha = ((0.5 - distance).clamp(0., 1.) * 255.).round() as u8;
            pixels.extend([gray, gray, gray, alpha]);
        }
    }
    pixels
}

fn font(bytes: impl AsRef<[u8]>) -> io::Result<fontdue::Font> {
    fontdue::Font::from_bytes(bytes.as_ref(), FontSettings::default()).map_err(io::Error::other)
}

fn cjk_font() -> Option<fontdue::Font> {
    use font_kit::{
        family_name::FamilyName, handle::Handle, properties::Properties, source::SystemSource,
    };

    let source = SystemSource::new();
    let families = [
        "Microsoft YaHei",
        "PingFang SC",
        "Noto Sans CJK SC",
        "WenQuanYi Micro Hei",
        "SimSun",
        "Heiti SC",
        "Songti SC",
    ];
    families.into_iter().find_map(|name| {
        let handle = source
            .select_best_match(&[FamilyName::Title(name.into())], &Properties::new())
            .ok()?;
        let (data, collection_index) = match handle {
            Handle::Path { path, font_index } => (std::fs::read(path).ok()?.into(), font_index),
            Handle::Memory { bytes, font_index } => (bytes, font_index),
        };
        let settings = FontSettings {
            collection_index,
            ..Default::default()
        };
        let face = fontdue::Font::from_bytes(data.as_slice(), settings).ok()?;
        face.has_glyph('谱').then_some(face)
    })
}

macro_rules! assets {
    ($file:literal) => {
        include_bytes!(concat!("../../../../../assets/skins/Arcade-Go/", $file))
    };
}
use assets;

macro_rules! sprites {
    ($( $name:ident $file:literal $limit:literal ),+ $(,)?) => {
        const IMAGES: &[(Sprite, &str, &[u8], u32)] = &[
            $((Sprite::$name, $file, assets!($file), $limit)),+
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
    Save "Icon/MDI/Save.png" 96, Undo "Icon/MDI/Undo.png" 96, Redo "Icon/MDI/Redo.png" 96,
    Watch "Icon/MDI/FileSync.png" 96, Folder "Icon/MDI/Folder.png" 96, Camera "Icon/MDI/Camera.png" 96,
    Settings "Icon/MDI/Setting.png" 96, Timeline "Icon/MDI/Timeline.png" 96, Skin "Icon/MDI/Skin.png" 96,
    Grid "Icon/MDI/Grid.png" 96, Volume "Icon/MDI/Volumn.png" 96, Hotkeys "Icon/MDI/Hotkey.png" 96,
    Check "Icon/MDI/Check.png" 96, Power "Icon/MDI/Power.png" 96,
    Refresh "Icon/MDI/Refresh.png" 96, Swap "Icon/MDI/Swap.png" 96,
    Tutorial "Playfield/Tutorial.png" 768,
);

fn is_customizable(sprite: Sprite) -> bool {
    (Sprite::Play as usize..=Sprite::ShutterRight as usize).contains(&(sprite as usize))
        && sprite != Sprite::Cover
        || sprite == Sprite::Tutorial
}
