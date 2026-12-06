use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use arcade_presentation::playfield::{NoteSkin, SfxMesh, SkinSide, Texture};
use serde_json::Value;

use super::{Preferences, media::AudioFile};

#[derive(Clone, Debug)]
pub struct BackgroundChoice {
    pub name: String,
    pub image: Option<PathBuf>,
    pub side: Option<String>,
    pub theme: Option<String>,
    pub external: bool,
}

pub struct SkinAssets {
    pub textures: HashMap<Texture, PathBuf>,
    colorless: bool,
    pub cover: PathBuf,
    pub ui_root: PathBuf,
    pub sounds: SkinSounds,
    pub side: SkinSide,
    pub notes: NoteSkin,
    pub combo_color: [u8; 4],
}

#[derive(Clone, Default)]
pub struct SkinSounds {
    pub tap: Option<AudioFile>,
    pub arc: Option<AudioFile>,
    pub shutter_open: Option<AudioFile>,
    pub shutter_close: Option<AudioFile>,
}

impl SkinAssets {
    /// Display name for the currently active skin pack (for Settings -> Skin).
    pub fn pack_label(preferences: &Preferences) -> String {
        let Some(root) = &preferences.skin_folder else {
            return "内置默认 (Arcade-Go)".into();
        };
        if let Some(name) = read_pack_manifest(root)
            .and_then(|value| value["name"].as_str().map(str::trim).map(str::to_owned))
            .filter(|name| !name.is_empty())
        {
            return name;
        }
        root.file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| root.display().to_string())
    }

    /// Original asset hierarchy under an external Arcaea-layout third-party skin pack.
    pub fn gameplay_texture(&self, texture: Texture) -> Option<PathBuf> {
        use SkinSide::{Conflict, Light};
        use Texture::*;
        let candidates: &[&str] = match texture {
            Background(Light) => &["img/bg/1080/base_light.jpg", "img/bg/base_light.jpg"],
            Background(Conflict) => &["img/bg/1080/base_conflict.jpg", "img/bg/base_conflict.jpg"],
            BackgroundDarken => &["img/bg/bg_darken.png"],
            Tap(Light) => &["img/note.png"],
            Tap(Conflict) => &["img/note_dark.png"],
            Hold(Light, false) => &["img/note_hold.png"],
            Hold(Light, true) => &["img/note_hold_hi.png"],
            Hold(Conflict, false) => &["img/note_hold_dark.png"],
            Hold(Conflict, true) => &["img/note_hold_dark_hi.png"],
            Flick => &["img/arr.png"],
            Bar => &["img/grey.png"],
            ArcBody(false) => &["img/arc_body.png"],
            ArcBody(true) => &["img/arc_body_hi.png"],
            ArcCap => &["img/1080/arc_cap.png", "img/arc_cap.png"],
            ApproachArrow => &["img/1080/approach_arrow.png", "img/approach_arrow.png"],
            HeightIndicator => &["img/height_indicator.png"],
            ArcTap(Light) => &["models/tap_l.png"],
            ArcTap(Conflict) => &["models/tap_d.png"],
            SfxArcTap(Light, false) => &["models/sfx_l_note.jpg"],
            SfxArcTap(Light, true) => &["models/sfx_l_core.jpg"],
            SfxArcTap(Conflict, false) => &["models/sfx_d_note.jpg"],
            SfxArcTap(Conflict, true) => &["models/sfx_d_core.jpg"],
            Track(Light) if self.colorless => &["img/track_colorless.png"],
            Track(Light) => &["img/track.png"],
            Track(Conflict) => &["img/track_dark.png"],
            ExtraLane(Light) => &["img/track_extralane_light.png"],
            ExtraLane(Conflict) => &["img/track_extralane_dark.png"],
            Divider => &["img/track_lane_divider.png"],
            LaneHit => &["img/lane_hit.png", "img/track_lane_hit.png"],
            CriticalLine if self.colorless => &["img/track_critical_line_colorless.png"],
            CriticalLine => &["img/track_critical_line.png"],
            ExtraCriticalLine if self.side == Conflict => &["img/track_critical_extra_dark.png"],
            ExtraCriticalLine => &["img/track_critical_extra_light.png"],
            SkyInputLine => &["img/air_input.png"],
            SkyInputLabel => &["img/1080/skylabel.png", "img/skylabel.png"],
            ParticleNote if self.colorless => &["particle/note_colorless.png"],
            ParticleNote if self.side == Conflict => &["particle/note_conflict.png"],
            ParticleNote => &["particle/note_light.png"],
            ParticleSfxTap => &["particle/note_sfx.png"],
            ParticleArc => &["particle/particle_arc.png"],
            HitPure => &["img/hit_pure.png"],
            HitFar => &["img/hit_far.png"],
            HitLost => &["img/hit_lost.png"],
            _ => return None,
        };
        candidates
            .iter()
            .map(|relative| self.ui_root.join(relative))
            .find(|path| path.is_file())
    }

    pub fn choices(preferences: &Preferences, kind: &str) -> Vec<String> {
        let spec = read_skin_spec(&skin_folder(preferences));
        collection_names(&spec[kind]).map(str::to_owned).collect()
    }

    pub fn backgrounds(preferences: &Preferences) -> Vec<BackgroundChoice> {
        let root = skin_folder(preferences);
        let spec = read_skin_spec(&root);
        let themes: Vec<_> = collection_names(&spec["theme"]).collect();
        let mut choices = Vec::<BackgroundChoice>::new();
        if let Some(entries) = spec["background"].as_array() {
            for entry in entries {
                let Some(name) = entry["name"].as_str() else {
                    continue;
                };
                let filename = entry["file"].as_str().unwrap_or(name);
                let Some(image) = asset(&root.join("Playfield/Background"), filename, "jpg")
                    .filter(|path| path.is_file())
                else {
                    continue;
                };
                if choices.iter().any(|choice| choice.name == name) {
                    continue;
                }
                choices.push(BackgroundChoice {
                    name: name.into(),
                    image: Some(image),
                    external: false,
                    side: entry["side"]
                        .as_str()
                        .map(str::to_ascii_lowercase)
                        .filter(|side| {
                            matches!(side.as_str(), "light" | "conflict" | "colorless" | "lephon")
                        }),
                    theme: entry["theme"]
                        .as_str()
                        .filter(|name| themes.contains(name))
                        .map(str::to_owned),
                });
            }
        }
        if choices.is_empty() {
            let native_bg = root.join("img/bg/1080");
            if native_bg.is_dir() {
                let default_theme = themes[0];
                let mut files: Vec<_> = fs::read_dir(&native_bg)
                    .into_iter()
                    .flatten()
                    .filter_map(Result::ok)
                    .map(|entry| entry.path())
                    .filter(|path| {
                        path.is_file()
                            && path
                                .extension()
                                .is_some_and(|ext| ext.eq_ignore_ascii_case("jpg"))
                    })
                    .collect();
                files.sort();
                for path in files {
                    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                        continue;
                    };
                    if stem.ends_with("_grey") {
                        continue;
                    }
                    let lower = stem.to_ascii_lowercase();
                    let side = if lower.contains("conflict") || lower.contains("dark") {
                        "conflict"
                    } else if lower.contains("colorless") {
                        "colorless"
                    } else if lower.contains("lephon") {
                        "lephon"
                    } else {
                        "light"
                    };
                    choices.push(BackgroundChoice {
                        name: stem.to_owned(),
                        image: Some(path),
                        side: Some(side.into()),
                        theme: Some(default_theme.into()),
                        external: false,
                    });
                }
            }
        }
        if choices.is_empty() {
            let default_theme = themes[0];
            for (name, side) in [
                ("DefaultLight", "light"),
                ("DefaultConflict", "conflict"),
                ("DefaultColorless", "colorless"),
                ("DefaultLephon", "colorless"),
            ] {
                choices.push(BackgroundChoice {
                    name: format!("\"{name}\""),
                    image: None,
                    side: Some(side.into()),
                    theme: Some(default_theme.into()),
                    external: false,
                });
            }
        }
        choices.extend(
            external_backgrounds()
                .into_iter()
                .map(|(name, path)| BackgroundChoice {
                    name,
                    image: Some(path),
                    side: None,
                    theme: None,
                    external: true,
                }),
        );
        choices
    }

    pub fn load(preferences: &Preferences) -> Self {
        let root = skin_folder(preferences);
        let spec = read_skin_spec(&root);
        let background = spec["background"].as_array().and_then(|entries| {
            match &preferences.selected_background {
                Some(name) => entries
                    .iter()
                    .find(|entry| entry["name"].as_str() == Some(name)),
                None => entries
                    .iter()
                    .find(|entry| entry["name"].as_str().is_some()),
            }
        });
        let selected_side = if preferences.selected_side.is_empty() {
            background
                .and_then(|entry| entry["side"].as_str())
                .unwrap_or("light")
        } else {
            &preferences.selected_side
        }
        .to_ascii_lowercase();
        let side = if selected_side == "conflict" {
            SkinSide::Conflict
        } else {
            SkinSide::Light
        };
        let theme = preferences
            .selected_theme
            .as_deref()
            .or_else(|| background.and_then(|entry| entry["theme"].as_str()));
        let mut textures = HashMap::new();
        let field = root.join("Playfield");
        let note_directory = field.join("Note");
        let track_directory = field.join("Track");
        let particle_directory = field.join("Particle");
        for (texture, name) in [
            (Texture::BackgroundDarken, "BackgroundDarken.png"),
            (Texture::SkyInputLabel, "SkyInput/SkyInputLabel.png"),
            (Texture::SkyInputLine, "SkyInput/SkyInputLine.png"),
            (Texture::Divider, "Track/TrackLaneDivider.png"),
            (Texture::LaneHit, "Track/LaneHit.png"),
            (Texture::ParticleArc, "Particle/ParticleArc.png"),
            (Texture::ParticleSfxTap, "Particle/ParticleSfxTap.png"),
            (Texture::HitPure, "Particle/HitPure.png"),
            (Texture::HitFar, "Particle/HitFar.png"),
            (Texture::HitLost, "Particle/HitLost.png"),
            (Texture::ArcCap, "Note/ArcCap.png"),
            (Texture::ApproachArrow, "Note/ApproachArrow.png"),
            (Texture::ArcTapShadow, "Note/ArcTapShadow.png"),
            (Texture::HeightIndicator, "Note/HeightIndicator.png"),
            (Texture::ArcBody(false), "Note/ArcBody/ArcBody.png"),
            (Texture::ArcBody(true), "Note/ArcBody/ArcBodyHighlight.png"),
        ] {
            textures.insert(texture, field.join(name));
        }
        let note = collection(&spec["note"], preferences.selected_note.as_deref());
        let theme = collection(&spec["theme"], theme);
        for (texture, key, folder, extension) in [
            (
                Texture::Tap(side),
                "tapnote",
                note_directory.join("TapNote"),
                "png",
            ),
            (
                Texture::Hold(side, false),
                "holdnote",
                note_directory.join("HoldNote"),
                "png",
            ),
            (
                Texture::Hold(side, true),
                "holdnote-highlight",
                note_directory.join("HoldNote"),
                "png",
            ),
            (
                Texture::ArcTap(side),
                "arctap",
                note_directory.join("ArcTap"),
                "png",
            ),
            (
                Texture::SfxArcTap(side, false),
                "sfx-arctap-note",
                note_directory.join("SfxArcTap"),
                "jpg",
            ),
            (
                Texture::SfxArcTap(side, true),
                "sfx-arctap-core",
                note_directory.join("SfxArcTap"),
                "jpg",
            ),
            (
                Texture::Track(side),
                "track",
                track_directory.join("TrackBase"),
                "png",
            ),
            (
                Texture::ExtraLane(side),
                "track-extra",
                track_directory.join("TrackExtra"),
                "png",
            ),
            (
                Texture::CriticalLine,
                "track-critical-line",
                track_directory.join("CriticalLine"),
                "png",
            ),
            (
                Texture::ExtraCriticalLine,
                "track-critical-line-extra",
                track_directory.join("CriticalLine"),
                "png",
            ),
            (
                Texture::ParticleNote,
                "particle-note",
                particle_directory.join("ParticleNote"),
                "png",
            ),
        ] {
            let collection = if key.starts_with("track") || key == "particle-note" {
                theme
            } else {
                note
            };
            if let Some(path) = named_asset(collection, &selected_side, key, &folder, extension) {
                textures.insert(texture, path);
            }
        }
        if let Some(path) = preferences
            .external_background
            .clone()
            .or_else(|| {
                let entry = background?;
                let name = entry["file"].as_str().or(entry["name"].as_str())?;
                asset(&field.join("Background"), name, "jpg")
            })
            .or_else(|| {
                let name = preferences.selected_background.as_deref()?;
                asset(&root.join("img/bg/1080"), name, "jpg").filter(|path| path.is_file())
            })
        {
            textures.insert(Texture::Background(side), path);
        }
        let note_color = |key| named_color(note, &selected_side, key);
        let theme_color = |key| named_color(theme, &selected_side, key);
        let hit_sound = |legacy: &str, native: &str| {
            [
                root.join("Sound").join(legacy),
                root.join("sfx").join(native),
                root.join("audio").join(native),
            ]
            .into_iter()
            .find_map(AudioFile::open)
        };
        let gameplay_model = match side {
            SkinSide::Light => "models/sfx_l.obj",
            SkinSide::Conflict => "models/sfx_d.obj",
        };
        let model = [
            field.join("Note/SfxArcTap/SfxArcTap.obj"),
            root.join(gameplay_model),
        ]
        .into_iter()
        .find_map(|path| {
            let text = fs::read_to_string(&path).ok()?;
            let model = SfxMesh::parse(&text);
            if model.is_none() {
                eprintln!("SFX ArcTap 模型读取失败 · {}", path.display());
            }
            model
        });
        let cover = [
            "UI/UnknownCover.jpg",
            "UI/UnknownCover.png",
            "img/default_jacket_256.jpg",
            "img/default_jacket.jpg",
        ]
        .into_iter()
        .map(|relative| root.join(relative))
        .find(|path| path.is_file())
        .unwrap_or_else(|| root.join("UI/UnknownCover.jpg"));
        Self {
            textures,
            colorless: selected_side == "colorless",
            cover,
            ui_root: root.clone(),
            side,
            combo_color: theme_color("combo-text-color").map_or_else(
                || {
                    if side == SkinSide::Conflict {
                        [150, 100, 175, 191]
                    } else {
                        [120, 60, 120, 191]
                    }
                },
                |[r, g, b, _]| [r, g, b, 0.75].map(|v| (v * 255.).round() as u8),
            ),
            notes: NoteSkin {
                // Arcaea 7.0.260c (§1.7 & §3.6) verified startColor / endColor pairs,
                // used for both default open-source skin and native external packs unless overridden.
                arc_end: [
                    note_color("arc-blue-low").or(Some([25. / 255., 160. / 255., 235. / 255., 1.])),
                    note_color("arc-red-low").or(Some([240. / 255., 105. / 255., 155. / 255., 1.])),
                    note_color("arc-green-low").or(Some([114. / 255., 165. / 255., 0., 1.])),
                    note_color("arc-unknown-low"),
                ],
                arc_start: [
                    note_color("arc-blue-high").or(Some([
                        12. / 255.,
                        212. / 255.,
                        212. / 255.,
                        1.,
                    ])),
                    note_color("arc-red-high").or(Some([1., 150. / 255., 220. / 255., 1.])),
                    note_color("arc-green-high").or(Some([143. / 255., 207. / 255., 0., 1.])),
                    note_color("arc-unknown-high"),
                ],
                void: note_color("arc-void").or(Some(if side == SkinSide::Conflict {
                    [192. / 255., 105. / 255., 155. / 255., 1.]
                } else {
                    [145. / 255., 120. / 255., 170. / 255., 1.]
                })),
                designant: note_color("arc-designant").or(Some([
                    240. / 255.,
                    41. / 255.,
                    97. / 255.,
                    1.,
                ])),
                tap_designant: note_color("arctap-designant").or(Some([
                    240. / 255.,
                    41. / 255.,
                    97. / 255.,
                    1.,
                ])),
                connection: note_color("connection-line-color"),
                particle: ["particle-arc-start-color", "particle-arc-end-color"].map(theme_color),
                hold_opacity: Some(220.0 / 255.0),
                sfx_model: model,
            },
            sounds: SkinSounds {
                tap: hit_sound("Tap.wav", "tap.wav"),
                arc: hit_sound("Arc.wav", "arc.wav"),
                shutter_open: hit_sound("ShutterOpen.wav", "shutter_open.wav"),
                shutter_close: hit_sound("ShutterClose.wav", "shutter_close.wav"),
            },
        }
    }
}

fn skin_folder(preferences: &Preferences) -> PathBuf {
    preferences
        .skin_folder
        .clone()
        .unwrap_or_else(|| executable_folder().join("Skin"))
}

fn read_skin_spec(root: &Path) -> Value {
    let path = root.join("Arcade-editor-skin.json");
    fs::read(&path)
        .ok()
        .and_then(|bytes| {
            serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes))
                .map_err(|error| eprintln!("皮肤配置读取失败 · {} · {error}", path.display()))
                .ok()
        })
        .unwrap_or(Value::Null)
}

fn read_pack_manifest(root: &Path) -> Option<Value> {
    let path = root.join("skin.json");
    let bytes = fs::read(&path).ok()?;
    serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)).ok()
}

type Collection<'a> = (&'a Value, &'a Value);

fn collection_names(base: &Value) -> impl Iterator<Item = &str> {
    let default = base["default-name"]
        .as_str()
        .or_else(|| base["default"].as_str())
        .unwrap_or("\"Default\"");
    std::iter::once(default).chain(
        base["additional"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entry| entry["name"].as_str()),
    )
}

fn collection<'a>(base: &'a Value, selected: Option<&str>) -> Collection<'a> {
    let chosen = selected
        .filter(|name| {
            base["default"].as_str() != Some(*name) && base["default-name"].as_str() != Some(*name)
        })
        .and_then(|name| {
            base["additional"]
                .as_array()?
                .iter()
                .find(|entry| entry["name"].as_str() == Some(name))
        });
    (chosen.unwrap_or(base), base)
}

fn named_asset(
    collection: Collection<'_>,
    selected_side: &str,
    key: &str,
    folder: &Path,
    extension: &str,
) -> Option<PathBuf> {
    side_fields(collection, selected_side)
        .into_iter()
        .filter_map(|fields| fields[key].as_str())
        .filter_map(|name| asset(folder, name, extension))
        .find(|path| path.is_file())
}

fn named_color(collection: Collection<'_>, selected_side: &str, key: &str) -> Option<[f32; 4]> {
    side_fields(collection, selected_side)
        .into_iter()
        .filter_map(|fields| fields[key].as_str())
        .find_map(|color| {
            let text = color.strip_prefix('#')?;
            let rgb = (text.len() == 6)
                .then(|| u32::from_str_radix(text, 16).ok())
                .flatten()?;
            Some([
                (rgb >> 16) as f32 / 255.0,
                ((rgb >> 8) & 255) as f32 / 255.0,
                (rgb & 255) as f32 / 255.0,
                1.0,
            ])
        })
}

fn side_fields<'a>((chosen, base): Collection<'a>, selected_side: &str) -> [&'a Value; 2] {
    [&chosen[selected_side], &base[selected_side]]
}

fn asset(folder: &Path, name: &str, extension: &str) -> Option<PathBuf> {
    let mut pieces = Path::new(name).components();
    if let Some(std::path::Component::Normal(name)) = pieces.next()
        && pieces.next().is_none()
    {
        let mut name = name.to_os_string();
        name.push(format!(".{extension}"));
        return Some(folder.join(name));
    }
    None
}

pub fn background_folder() -> PathBuf {
    executable_folder().join("Background")
}

fn external_backgrounds() -> std::collections::BTreeMap<String, PathBuf> {
    fs::read_dir(background_folder())
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("jpg"))
                && path.is_file()
        })
        .filter_map(|path| Some((path.file_stem()?.to_str()?.to_owned(), path)))
        .collect()
}

pub fn resolve_background(value: &str) -> std::io::Result<PathBuf> {
    let path = Path::new(value);
    if path.is_file() {
        return fs::canonicalize(path);
    }
    external_backgrounds().remove(value).ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotFound, format!("找不到背景 {value}"))
    })
}

fn executable_folder() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_owned))
        .unwrap_or_else(|| PathBuf::from("."))
}
