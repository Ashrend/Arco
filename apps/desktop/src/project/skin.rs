use crate::project::Issue;
use arco_presentation::ui::i18n::Text;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use arco_presentation::playfield::{NoteSkin, SfxMesh, SkinSide, Texture};
use serde_json::Value;

use super::{Preferences, media::AudioFile};

#[derive(Clone, Debug)]
pub struct BackgroundChoice {
    pub name: String,
    pub image: Option<PathBuf>,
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
        pack_label_for_root(&resolve_skin_root(preferences))
    }

    pub fn prefers_native(&self) -> bool {
        Self::prefers_native_root(&self.ui_root)
    }

    pub(crate) fn prefers_native_root(root: &Path) -> bool {
        !root.join("Arcade-editor-skin.json").exists() && has_native_assets(root)
    }

    /// Original asset hierarchy under an external Arcaea-layout third-party skin pack.
    pub fn gameplay_texture(&self, texture: Texture) -> Option<PathBuf> {
        use SkinSide::{Conflict, Light};
        use Texture::*;
        let candidates: &[&str] = match texture {
            Background(Light) => &[
                "img/bg/1080/base_light.jpg",
                "img/bg/1080/base_light.png",
                "img/bg/base_light.jpg",
                "img/bg/base_light.png",
            ],
            Background(Conflict) => &[
                "img/bg/1080/base_conflict.jpg",
                "img/bg/1080/base_conflict.png",
                "img/bg/base_conflict.jpg",
                "img/bg/base_conflict.png",
            ],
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
            TraceBodyGold => &[
                "img/trace_body_gold.png",
                "Playfield/Note/TraceBodyGold.png",
                "Playfield/Note/ArcBody/TraceBodyGold.png",
            ],
            Redline => &["img/redline.png", "Playfield/SceneControl/Redline.png"],
            ArcahvDistort => &[
                "img/bg/1080/arcahv-srt.png",
                "img/bg/arcahv-srt.png",
                "img/arcahv_distort.png",
                "Playfield/SceneControl/ArcahvDistort.png",
            ],
            ArcahvDebris => &[
                "img/bg/1080/arcahv-debris.png",
                "img/bg/arcahv-debris.png",
                "img/arcahv_debris.png",
                "Playfield/SceneControl/ArcahvDebris.png",
            ],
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
            .map(|relative| join_rel(&self.ui_root, relative))
            .find(|path| path.is_file())
    }

    pub fn choices(preferences: &Preferences, kind: &str) -> Vec<String> {
        let spec = read_skin_spec(&resolve_skin_root(preferences));
        collection_names(&spec[kind]).map(str::to_owned).collect()
    }

    pub fn backgrounds(preferences: &Preferences) -> Vec<BackgroundChoice> {
        let root = resolve_skin_root(preferences);
        let spec = read_skin_spec(&root);
        let mut choices = Vec::<BackgroundChoice>::new();
        if let Some(entries) = spec["background"].as_array() {
            for entry in entries {
                let Some(name) = entry["name"].as_str() else {
                    continue;
                };
                let filename = entry["file"].as_str().unwrap_or(name);
                let Some(image) = editor_background(&root, filename) else {
                    continue;
                };
                if choices.iter().any(|choice| choice.name == name) {
                    continue;
                }
                choices.push(BackgroundChoice {
                    name: name.into(),
                    image: Some(image),
                    external: false,
                });
            }
        }
        for path in native_backgrounds(&root) {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap();
            if !choices.iter().any(|choice| choice.name == stem) {
                choices.push(BackgroundChoice {
                    name: stem.to_owned(),
                    image: Some(path),
                    external: false,
                });
            }
        }
        if choices.is_empty() {
            for (name, file) in DEFAULT_BACKGROUNDS {
                choices.push(BackgroundChoice {
                    name: name.into(),
                    image: default_background(&root, file),
                    external: false,
                });
            }
        }
        if let Some(default) =
            resolve_pack_background(&root, &spec, None, Self::prefers_native_root(&root))
            && let Some(index) = choices
                .iter()
                .position(|choice| choice.image.as_ref() == Some(&default))
        {
            choices[..=index].rotate_right(1);
        }
        choices.extend(
            external_backgrounds()
                .into_iter()
                .map(|(name, path)| BackgroundChoice {
                    name,
                    image: Some(path),
                    external: true,
                }),
        );
        choices
    }

    pub fn load(preferences: &Preferences) -> Self {
        let root = resolve_skin_root(preferences);
        let prefer_native = Self::prefers_native_root(&root);
        let spec = read_skin_spec(&root);
        let track_side = preferences.selected_side.to_ascii_lowercase();
        let track_side_key = match track_side.as_str() {
            "conflict" | "colorless" | "lephon" => track_side.as_str(),
            _ => "light",
        };
        let side = if track_side_key == "conflict" {
            SkinSide::Conflict
        } else {
            SkinSide::Light
        };
        let note_side = match preferences.selected_note_side.as_deref() {
            Some("light") => SkinSide::Light,
            Some("conflict") => SkinSide::Conflict,
            _ => side,
        };
        let note_conflict = note_side == SkinSide::Conflict;
        let note_side_key = if note_conflict { "conflict" } else { "light" };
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
            (Texture::Flick, "Note/Flick.png"),
            (Texture::ArcCap, "Note/ArcCap.png"),
            (Texture::ApproachArrow, "Note/ApproachArrow.png"),
            (Texture::ArcTapShadow, "Note/ArcTapShadow.png"),
            (Texture::HeightIndicator, "Note/HeightIndicator.png"),
            (Texture::ArcBody(false), "Note/ArcBody/ArcBody.png"),
            (Texture::ArcBody(true), "Note/ArcBody/ArcBodyHighlight.png"),
        ] {
            let path = join_rel(&field, name);
            if path.is_file() {
                textures.insert(texture, path);
            }
        }
        let note = collection(&spec["note"], preferences.selected_note.as_deref());
        let theme = collection(&spec["theme"], preferences.selected_theme.as_deref());
        let is_conflict = side == SkinSide::Conflict;
        for (texture, key, folder, extension, fallback_files) in [
            (
                Texture::Tap(note_side),
                "tapnote",
                note_directory.join("TapNote"),
                "png",
                if note_conflict {
                    &["TapNoteDark.png"][..]
                } else {
                    &["TapNoteLight.png"][..]
                },
            ),
            (
                Texture::Hold(note_side, false),
                "holdnote",
                note_directory.join("HoldNote"),
                "png",
                if note_conflict {
                    &["HoldNoteDark.png"][..]
                } else {
                    &["HoldNoteLight.png"][..]
                },
            ),
            (
                Texture::Hold(note_side, true),
                "holdnote-highlight",
                note_directory.join("HoldNote"),
                "png",
                if note_conflict {
                    &["HoldNoteDarkHighlight.png"][..]
                } else {
                    &["HoldNoteLightHighlight.png"][..]
                },
            ),
            (
                Texture::ArcTap(note_side),
                "arctap",
                note_directory.join("ArcTap"),
                "png",
                if note_conflict {
                    &["ArcTapDark.png"][..]
                } else {
                    &["ArcTapLight.png"][..]
                },
            ),
            (
                Texture::SfxArcTap(note_side, false),
                "sfx-arctap-note",
                note_directory.join("SfxArcTap"),
                "jpg",
                if note_conflict {
                    &["SfxArcTapNoteDark.png", "SfxArcTapNoteDark.jpg"][..]
                } else {
                    &["SfxArcTapNoteLight.png", "SfxArcTapNoteLight.jpg"][..]
                },
            ),
            (
                Texture::SfxArcTap(note_side, true),
                "sfx-arctap-core",
                note_directory.join("SfxArcTap"),
                "jpg",
                if note_conflict {
                    &["SfxArcTapCoreDark.png", "SfxArcTapCoreDark.jpg"][..]
                } else {
                    &["SfxArcTapCoreLight.png", "SfxArcTapCoreLight.jpg"][..]
                },
            ),
            (
                Texture::Track(side),
                "track",
                track_directory.join("TrackBase"),
                "png",
                if is_conflict {
                    &["TrackDark.png"][..]
                } else {
                    &["TrackWhite.png"][..]
                },
            ),
            (
                Texture::ExtraLane(side),
                "track-extra",
                track_directory.join("TrackExtra"),
                "png",
                if is_conflict {
                    &["ExtraLaneConflict.png"][..]
                } else {
                    &["ExtraLaneLight.png"][..]
                },
            ),
            (
                Texture::CriticalLine,
                "track-critical-line",
                track_directory.join("CriticalLine"),
                "png",
                &["TrackCriticalLine.png"][..],
            ),
            (
                Texture::ExtraCriticalLine,
                "track-critical-line-extra",
                track_directory.join("CriticalLine"),
                "png",
                if is_conflict {
                    &[
                        "TrackCriticalLineExtraConflict.png",
                        "TrackCriticalLineExtraLight.png",
                    ][..]
                } else {
                    &["TrackCriticalLineExtraLight.png"][..]
                },
            ),
            (
                Texture::ParticleNote,
                "particle-note",
                particle_directory.join("ParticleNote"),
                "png",
                &["NoteParticles.png"][..],
            ),
        ] {
            let (collection, side_key) = if key.starts_with("track") || key == "particle-note" {
                (theme, track_side_key)
            } else {
                (note, note_side_key)
            };
            let resolved =
                named_asset(collection, side_key, key, &folder, extension).or_else(|| {
                    fallback_files
                        .iter()
                        .map(|file| folder.join(file))
                        .find(|path| path.is_file())
                });
            if let Some(path) = resolved {
                textures.insert(texture, path);
            }
        }
        if let Some(path) = preferences.external_background.clone().or_else(|| {
            resolve_pack_background(
                &root,
                &spec,
                preferences.selected_background.as_deref(),
                prefer_native,
            )
        }) {
            textures.insert(Texture::Background(side), path);
        }
        let note_color = |key| named_color(note, note_side_key, key);
        let theme_color = |key| named_color(theme, track_side_key, key);
        let hit_sound = |legacy: &str, native: &str| {
            let legacy = root.join("Sound").join(legacy);
            let sfx = root.join("sfx").join(native);
            let audio = root.join("audio").join(native);
            if prefer_native {
                [sfx, audio, legacy]
            } else {
                [legacy, sfx, audio]
            }
            .into_iter()
            .find_map(AudioFile::open)
        };
        let gameplay_model = match note_side {
            SkinSide::Light => "models/sfx_l.obj",
            SkinSide::Conflict => "models/sfx_d.obj",
        };
        let legacy_model = join_rel(&field, "Note/SfxArcTap/SfxArcTap.obj");
        let native_model = join_rel(&root, gameplay_model);
        let model = [native_model, legacy_model].into_iter().find_map(|path| {
            let text = fs::read_to_string(&path).ok()?;
            let model = SfxMesh::parse(&text);
            if model.is_none() {
                eprintln!("SFX ArcTap 模型读取失败 · {}", path.display());
            }
            model
        });
        let cover = if prefer_native {
            [
                "img/default_jacket_256.jpg",
                "img/default_jacket.jpg",
                "UI/UnknownCover.jpg",
                "UI/UnknownCover.png",
            ]
        } else {
            [
                "UI/UnknownCover.jpg",
                "UI/UnknownCover.png",
                "img/default_jacket_256.jpg",
                "img/default_jacket.jpg",
            ]
        }
        .into_iter()
        .map(|relative| join_rel(&root, relative))
        .find(|path| path.is_file())
        .unwrap_or_else(|| join_rel(&root, "UI/UnknownCover.jpg"));
        Self {
            textures,
            colorless: track_side_key == "colorless",
            cover,
            ui_root: root.clone(),
            side,
            combo_color: theme_color("combo-text-color").map_or_else(
                || {
                    if track_side_key == "colorless" {
                        [85, 45, 115, 175]
                    } else if side == SkinSide::Conflict {
                        [150, 100, 175, 175]
                    } else {
                        [120, 60, 120, 175]
                    }
                },
                |[r, g, b, _]| [r, g, b, 175. / 255.].map(|v| (v * 255.).round() as u8),
            ),
            notes: NoteSkin {
                side: Some(note_side),
                // High (start) and Low (end) color pairs,
                // used for both default open-source skin and native external packs unless overridden.
                arc_end: [
                    note_color("arc-blue-low").or(Some([25. / 255., 160. / 255., 235. / 255., 1.])),
                    note_color("arc-red-low").or(Some([240. / 255., 105. / 255., 155. / 255., 1.])),
                    note_color("arc-green-low").or(Some([40. / 255., 200. / 255., 30. / 255., 1.])),
                    note_color("arc-unknown-low").or(Some([
                        170. / 255.,
                        170. / 255.,
                        170. / 255.,
                        1.,
                    ])),
                ],
                arc_start: [
                    note_color("arc-blue-high").or(Some([
                        12. / 255.,
                        212. / 255.,
                        212. / 255.,
                        1.,
                    ])),
                    note_color("arc-red-high").or(Some([1., 150. / 255., 220. / 255., 1.])),
                    note_color("arc-green-high").or(Some([35. / 255., 1., 108. / 255., 1.])),
                    note_color("arc-unknown-high").or(Some([
                        220. / 255.,
                        220. / 255.,
                        220. / 255.,
                        1.,
                    ])),
                ],
                // Trace uses (145, 120, 170)
                // on both Light and Conflict sides.
                void: note_color("arc-void").or(Some([145. / 255., 120. / 255., 170. / 255., 1.])),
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

/// Resolve the active pack from explicit, executable-local, then working-directory candidates.
pub fn resolve_skin_root(preferences: &Preferences) -> PathBuf {
    let executable = executable_folder();
    let mut candidates: Vec<_> = preferences
        .skin_folder
        .as_deref()
        .map(|path| dunce::simplified(path).to_path_buf())
        .into_iter()
        .collect();
    candidates.extend([executable.join("Skin"), executable.join("skin")]);
    if let Ok(current) = std::env::current_dir() {
        candidates.extend([current.join("Skin"), current.join("skin")]);
    }
    resolve_skin_candidates(&candidates, &executable.join("Skin"))
}

// Candidate injection keeps tests independent of process-wide cwd and executable location.
fn resolve_skin_candidates(candidates: &[PathBuf], fallback: &Path) -> PathBuf {
    candidates
        .iter()
        .find_map(|dir| resolve_pack_in_dir(dir))
        .unwrap_or_else(|| fallback.to_path_buf())
}

fn has_native_assets(root: &Path) -> bool {
    ["img", "layouts", "models", "particle"]
        .iter()
        .any(|name| root.join(name).exists())
}

fn is_default_skin(root: &Path) -> bool {
    !has_native_assets(root)
        && read_pack_manifest(root)
            .is_some_and(|manifest| manifest["name"].as_str() == Some("Arco 默认皮肤"))
}

fn resolve_pack_in_dir(dir: &Path) -> Option<PathBuf> {
    let is_root = is_skin_root(dir);
    if !is_root || is_default_skin(dir) {
        let mut children: Vec<_> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            // Asset folders themselves are not nested packs (notably Playfield/Particle).
            .filter(|path| {
                !SKIN_ENTRIES.iter().any(|name| {
                    path.file_name()
                        .is_some_and(|file| file.eq_ignore_ascii_case(name))
                })
            })
            .collect();
        children.sort();
        let mut packs: Vec<_> = children
            .into_iter()
            .filter_map(|sub| {
                if is_skin_root(&sub) {
                    return Some(sub);
                }
                [sub.join("Skin"), sub.join("skin")]
                    .into_iter()
                    .find(|path| is_skin_root(path))
            })
            .collect();
        packs.sort_by_key(|path| {
            (
                is_default_skin(path),
                !["skin.json", "img", "layouts", "Playfield"]
                    .iter()
                    .any(|name| path.join(name).exists()),
            )
        });
        if let Some(pack) = packs
            .into_iter()
            .find(|pack| !is_root || !is_default_skin(pack))
        {
            return Some(pack);
        }
    }
    is_root.then(|| dir.to_path_buf())
}

fn pack_label_for_root(root: &Path) -> String {
    if !is_skin_root(root) {
        return "内置默认 (Arco)".into();
    }
    read_pack_manifest(root)
        .and_then(|value| value["name"].as_str().map(str::trim).map(str::to_owned))
        .filter(|name| !name.is_empty())
        .or_else(|| {
            root.file_name()
                .and_then(|name| name.to_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| root.display().to_string())
}

const DEFAULT_BACKGROUNDS: [(&str, &str); 4] = [
    ("\"DefaultLight\"", "BaseLight"),
    ("\"DefaultConflict\"", "BaseConflict"),
    ("\"DefaultColorless\"", "BaseColorless"),
    ("\"DefaultLephon\"", "BaseLephon"),
];

fn editor_background(root: &Path, name: &str) -> Option<PathBuf> {
    let folder = join_rel(root, "Playfield/Background");
    let file = Path::new(name);
    if file.file_name() == Some(file.as_os_str())
        && file
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("png"))
    {
        return Some(folder.join(file)).filter(|path| path.is_file());
    }
    ["png", "jpg"]
        .into_iter()
        .filter_map(|extension| asset(&folder, name, extension))
        .find(|path| path.is_file())
}

fn default_background(root: &Path, name: &str) -> Option<PathBuf> {
    editor_background(root, name).or_else(|| {
        let bundled = match name {
            "BaseConflict" => "skins/Arco/Playfield/Background/BaseConflict.png",
            _ => "skins/Arco/Playfield/Background/BaseLight.png",
        };
        super::assets::asset_path(bundled).ok()
    })
}

fn resolve_pack_background(
    root: &Path,
    spec: &Value,
    selected: Option<&str>,
    prefer_native: bool,
) -> Option<PathBuf> {
    let entries = || spec["background"].as_array().into_iter().flatten();
    let entry_image = |entry: &Value| {
        let name = entry["name"].as_str()?;
        editor_background(root, entry["file"].as_str().unwrap_or(name))
    };
    let native = native_backgrounds(root);
    let native_image = |name| {
        native
            .iter()
            .find(|path| path.file_stem().and_then(|stem| stem.to_str()) == Some(name))
            .cloned()
    };
    if let Some(name) = selected {
        let selected = entries()
            .find(|entry| {
                entry["name"]
                    .as_str()
                    .is_some_and(|key| key.trim_matches('"') == name.trim_matches('"'))
            })
            .and_then(entry_image)
            .or_else(|| {
                let (_, file) = DEFAULT_BACKGROUNDS
                    .iter()
                    .find(|(key, _)| key.trim_matches('"') == name.trim_matches('"'))?;
                default_background(root, file)
            })
            .or_else(|| native_image(name))
            .or_else(|| editor_background(root, name));
        if selected.is_some() {
            return selected;
        }
    }
    if prefer_native && let Some(path) = native_image("base_light") {
        return Some(path);
    }
    entries()
        .find_map(entry_image)
        .or_else(|| editor_background(root, "BaseLight"))
        .or_else(|| native_image("base_light"))
        .or_else(|| native.into_iter().next())
        .or_else(|| default_background(root, "BaseLight"))
}

fn native_backgrounds(root: &Path) -> Vec<PathBuf> {
    ["img/bg/1080", "img/bg"]
        .into_iter()
        .flat_map(|relative| {
            let mut files: Vec<_> = fs::read_dir(join_rel(root, relative))
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| {
                    path.is_file()
                        && path.extension().is_some_and(|ext| {
                            ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("png")
                        })
                })
                .filter(|path| {
                    path.file_stem()
                        .and_then(|stem| stem.to_str())
                        .is_some_and(|stem| {
                            let lower = stem.to_ascii_lowercase();
                            !matches!(
                                lower.as_str(),
                                "bg_darken" | "arcahv-debris" | "arcahv-srt" | "arcahv_clear"
                            ) && !lower.ends_with("_grey")
                        })
                })
                .collect();
            files.sort();
            files
        })
        .collect()
}

pub(crate) fn join_rel(root: &Path, relative: &str) -> PathBuf {
    relative
        .split('/')
        .filter(|part| !part.is_empty())
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

const SKIN_ENTRIES: &[&str] = &[
    "img",
    "Playfield",
    "UI",
    "Fonts",
    "layouts",
    "models",
    "particle",
    "audio",
    "sfx",
    "Sound",
    "Arcade-editor-skin.json",
    "skin.json",
];

fn is_skin_root(root: &Path) -> bool {
    root.is_dir() && SKIN_ENTRIES.iter().any(|entry| root.join(entry).exists())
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
        .map(|name| name.trim_matches('"'))
        .filter(|name| {
            collection_names(base)
                .next()
                .map(|key| key.trim_matches('"'))
                != Some(*name)
        })
        .and_then(|name| {
            base["additional"].as_array()?.iter().find(|entry| {
                entry["name"]
                    .as_str()
                    .is_some_and(|key| key.trim_matches('"') == name.trim_matches('"'))
            })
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
        return dunce::canonicalize(path);
    }
    external_backgrounds().remove(value).ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            Issue::Context(Text::MissingBackground, value.to_owned()),
        )
    })
}

fn executable_folder() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_owned))
        .unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_background_and_note_resources_resolve_independently() {
        let dir = SkinTestDir::new("independent");
        dir.write("Arcade-editor-skin.json", br##"{
            "background":[{"name":"Dusk","file":"Sky","side":"conflict","theme":"Neon"}],
            "theme":{"light":{"track":"BaseTrack"},"additional":[{"name":"Neon",
                "colorless":{"track":"NeonTrack","track-extra":"NeonExtra",
                "track-critical-line":"NeonLine","track-critical-line-extra":"NeonExtraLine",
                "particle-note":"NeonParticles","combo-text-color":"#cc8811"}}]},
            "note":{"additional":[{"name":"Glass",
                "light":{"tapnote":"TapL","holdnote":"HoldL","arctap":"ArcL","sfx-arctap-note":"SfxL","arc-blue-low":"#112233"},
                "conflict":{"tapnote":"TapD","holdnote":"HoldD","arctap":"ArcD","sfx-arctap-note":"SfxD","arc-blue-low":"#775533"}}]}
        }"##);
        let sky = dir.write("Playfield/Background/Sky.png", b"sky");
        let dark = dir.write("Playfield/Background/BaseConflict.png", b"dark");
        let base_track = dir.write("Playfield/Track/TrackBase/BaseTrack.png", b"base");
        let tracks = [
            (
                Texture::Track(SkinSide::Light),
                dir.write("Playfield/Track/TrackBase/NeonTrack.png", b"track"),
            ),
            (
                Texture::ExtraLane(SkinSide::Light),
                dir.write("Playfield/Track/TrackExtra/NeonExtra.png", b"extra"),
            ),
            (
                Texture::CriticalLine,
                dir.write("Playfield/Track/CriticalLine/NeonLine.png", b"line"),
            ),
            (
                Texture::ExtraCriticalLine,
                dir.write(
                    "Playfield/Track/CriticalLine/NeonExtraLine.png",
                    b"extra line",
                ),
            ),
            (
                Texture::ParticleNote,
                dir.write(
                    "Playfield/Particle/ParticleNote/NeonParticles.png",
                    b"particles",
                ),
            ),
        ];
        let mut preferences = dir.preferences();
        preferences.selected_side.clear();
        preferences.selected_background = Some("Dusk".into());
        let first = SkinAssets::load(&preferences);
        assert_eq!(first.side, SkinSide::Light);
        assert_eq!(first.textures[&Texture::Track(SkinSide::Light)], base_track);
        assert_eq!(first.textures[&Texture::Background(SkinSide::Light)], sky);

        for (side, suffix, x, color) in [
            (SkinSide::Light, "L", 1, [0x11u8, 0x22, 0x33]),
            (SkinSide::Conflict, "D", 2, [0x77u8, 0x55, 0x33]),
        ] {
            let model = format!("v {x} 0 0\nv 0 1 0\nv 0 0 1\nf 1 2 3\n");
            dir.write(
                &format!("models/sfx_{}.obj", suffix.to_ascii_lowercase()),
                model.as_bytes(),
            );
            let notes = [
                (
                    Texture::Tap(side),
                    dir.write(&format!("Playfield/Note/TapNote/Tap{suffix}.png"), b"tap"),
                ),
                (
                    Texture::Hold(side, false),
                    dir.write(
                        &format!("Playfield/Note/HoldNote/Hold{suffix}.png"),
                        b"hold",
                    ),
                ),
                (
                    Texture::ArcTap(side),
                    dir.write(&format!("Playfield/Note/ArcTap/Arc{suffix}.png"), b"arc"),
                ),
                (
                    Texture::SfxArcTap(side, false),
                    dir.write(&format!("Playfield/Note/SfxArcTap/Sfx{suffix}.jpg"), b"sfx"),
                ),
            ];
            preferences.selected_side = "colorless".into();
            preferences.selected_background = Some("\"DefaultConflict\"".into());
            preferences.selected_note = Some("Glass".into());
            preferences.selected_theme = Some("Neon".into());
            preferences.selected_note_side = Some(
                if side == SkinSide::Conflict {
                    "conflict"
                } else {
                    "light"
                }
                .into(),
            );
            let selected = SkinAssets::load(&preferences);
            assert_eq!(selected.side, SkinSide::Light);
            assert_eq!(selected.notes.side, Some(side));
            assert_eq!(selected.combo_color, [0xcc, 0x88, 0x11, 175]);
            assert_eq!(
                selected.textures[&Texture::Background(SkinSide::Light)],
                dark
            );
            assert_eq!(
                selected.notes.arc_end[0],
                Some([color[0], color[1], color[2], 255].map(|v| f32::from(v) / 255.))
            );
            assert_eq!(
                selected
                    .notes
                    .sfx_model
                    .unwrap()
                    .model_vertices()
                    .next()
                    .unwrap()
                    .offset[0],
                -(x as f32 * 4.2)
            );
            for (texture, path) in tracks.iter().chain(notes.iter()) {
                assert_eq!(selected.textures.get(texture), Some(path));
            }
        }
        preferences.selected_note_side = None;
        for (track, side) in [
            ("conflict", SkinSide::Conflict),
            ("colorless", SkinSide::Light),
            ("lephon", SkinSide::Light),
        ] {
            preferences.selected_side = track.into();
            let assets = SkinAssets::load(&preferences);
            assert_eq!(assets.notes.side, Some(side));
            assert!(assets.textures.contains_key(&Texture::Tap(side)));
            assert_eq!(assets.textures[&Texture::Background(side)], dark);
        }
        preferences.external_background = Some(sky.clone());
        assert_eq!(
            SkinAssets::load(&preferences).textures[&Texture::Background(SkinSide::Light)],
            sky
        );
    }

    struct SkinTestDir(PathBuf);

    impl SkinTestDir {
        fn new(name: &str) -> Self {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root = std::env::temp_dir()
                .join(format!("arcade-skin-{name}-{}-{stamp}", std::process::id()));
            fs::create_dir_all(&root).unwrap();
            Self(root)
        }

        fn write(&self, relative: &str, bytes: &[u8]) -> PathBuf {
            let path = join_rel(&self.0, relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, bytes).unwrap();
            path
        }

        fn preferences(&self) -> Preferences {
            Preferences {
                skin_folder: Some(self.0.clone()),
                selected_side: "light".into(),
                ..Default::default()
            }
        }
    }

    impl Drop for SkinTestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn skin_nested_packs_and_wrappers_share_loaded_root_and_label() {
        for (layout, root) in [
            ("Skin/ThirdParty/img/note.png", "Skin/ThirdParty"),
            (
                "Skin/Skin/Playfield/Note/TapNote/TapNoteLight.png",
                "Skin/Skin",
            ),
            ("Skin/Wrapper/Skin/img/note.png", "Skin/Wrapper/Skin"),
        ] {
            let dir = SkinTestDir::new("nested");
            dir.write(layout, b"image");
            let expected = dir.0.join(root);
            let preferences = Preferences {
                skin_folder: Some(dir.0.join("Skin")),
                ..Default::default()
            };
            assert_eq!(resolve_skin_root(&preferences), expected);
            assert_eq!(SkinAssets::load(&preferences).ui_root, expected);
            assert_eq!(
                SkinAssets::pack_label(&preferences),
                expected.file_name().unwrap().to_str().unwrap()
            );
            dir.write(
                &format!("{root}/skin.json"),
                br#"{"name":"Third Party Name"}"#,
            );
            assert_eq!(SkinAssets::pack_label(&preferences), "Third Party Name");
        }
    }

    #[test]
    fn skin_default_root_selects_ranked_third_party_but_explicit_pack_stays_selected() {
        let dir = SkinTestDir::new("default");
        dir.write("skin.json", "{\"name\":\"Arco 默认皮肤\"}".as_bytes());
        dir.write("Playfield/Particle/NoteParticles.png", b"default");
        assert_eq!(resolve_skin_root(&dir.preferences()), dir.0);
        dir.write("AFonts/Fonts/font.ttf", b"font");
        dir.write("ZPack/img/note.png", b"native");
        dir.write("BPack/skin.json", br#"{"name":"B"}"#);
        assert_eq!(resolve_skin_root(&dir.preferences()), dir.0.join("BPack"));
        dir.write("skin.json", br#"{"name":"Explicit pack"}"#);
        assert_eq!(resolve_skin_root(&dir.preferences()), dir.0);
    }

    #[test]
    fn skin_candidate_fallback_skips_missing_empty_and_unrelated_directories() {
        let dir = SkinTestDir::new("fallback");
        fs::create_dir_all(dir.0.join("empty")).unwrap();
        dir.write("unrelated/readme.txt", b"readme");
        let local = dir
            .write("Skin/skin.json", br#"{"name":"Local pack"}"#)
            .parent()
            .unwrap()
            .to_path_buf();
        let preferences = Preferences {
            skin_folder: Some(dir.0.join("missing")),
            ..Default::default()
        };
        let candidates = [
            preferences.skin_folder.unwrap(),
            dir.0.join("empty"),
            dir.0.join("unrelated"),
            local.clone(),
        ];
        let root = resolve_skin_candidates(&candidates, &dir.0.join("absent/Skin"));
        assert_eq!(root, local);
        assert_eq!(pack_label_for_root(&root), "Local pack");
        let fallback = dir.0.join("absent/Skin");
        assert_eq!(
            resolve_skin_candidates(&candidates[..3], &fallback),
            fallback
        );
        assert_eq!(pack_label_for_root(&fallback), "内置默认 (Arco)");
        dir.write("cwd/skin/ThirdParty/models/sfx_l.obj", b"model");
        assert_eq!(
            resolve_skin_candidates(&[dir.0.join("cwd/skin")], &fallback),
            dir.0.join("cwd/skin/ThirdParty")
        );
    }

    #[test]
    fn skin_root_recognizes_all_supported_markers() {
        for name in SKIN_ENTRIES {
            let dir = SkinTestDir::new("marker");
            dir.write(name, b"marker");
            assert!(is_skin_root(&dir.0), "{name}");
        }
    }

    #[test]
    fn skin_mixed_assets_prefer_native_until_editor_manifest_is_present() {
        let dir = SkinTestDir::new("mixed");
        let legacy = dir.write("UI/UnknownCover.jpg", b"legacy");
        let native = dir.write("img/default_jacket_256.jpg", b"native");
        let legacy_bg = dir.write("Playfield/Background/BaseLight.png", b"legacy");
        let native_bg = dir.write("img/bg/base_light.png", b"native");
        let wav = crate::project::assets::read_bytes(crate::project::assets::DEFAULT_TAP).unwrap();
        let wav = wav.as_slice();
        let legacy_sound = dir.write("Sound/Tap.wav", wav);
        let native_sound = dir.write("audio/tap.wav", wav);
        let assets = SkinAssets::load(&dir.preferences());
        assert!(assets.prefers_native());
        assert_eq!(assets.cover, native);
        assert_eq!(
            assets.textures[&Texture::Background(SkinSide::Light)],
            native_bg
        );
        assert_eq!(assets.sounds.tap.unwrap().path, native_sound);
        let sfx = dir.write("sfx/tap.wav", wav);
        assert_eq!(
            SkinAssets::load(&dir.preferences())
                .sounds
                .tap
                .unwrap()
                .path,
            sfx
        );
        dir.write("Arcade-editor-skin.json", b"{}");
        let assets = SkinAssets::load(&dir.preferences());
        assert!(!assets.prefers_native());
        assert_eq!(assets.cover, legacy);
        assert_eq!(
            assets.textures[&Texture::Background(SkinSide::Light)],
            legacy_bg
        );
        assert_eq!(assets.sounds.tap.unwrap().path, legacy_sound);
    }

    #[test]
    fn skin_native_background_formats_locations_and_filters_match_loading() {
        let dir = SkinTestDir::new("backgrounds");
        for name in [
            "img/bg/1080/one.jpg",
            "img/bg/1080/two.png",
            "img/bg/three.jpg",
            "img/bg/four.png",
        ] {
            dir.write(name, b"image");
        }
        for name in [
            "img/bg/bg_darken.png",
            "img/bg/1080/BG_DARKEN.jpg",
            "img/bg/four_grey.png",
            "img/bg/1080/one_GREY.jpg",
            "img/bg/1080/arcahv-srt.png",
            "img/bg/1080/arcahv-debris.png",
            "img/bg/1080/arcahv_clear.png",
        ] {
            dir.write(name, b"filtered");
        }
        dir.write("img/trace_body_gold.png", b"gold");
        dir.write("img/redline.png", b"redline");
        let mut preferences = dir.preferences();
        let choices: Vec<_> = SkinAssets::backgrounds(&preferences)
            .into_iter()
            .filter(|choice| !choice.external)
            .collect();
        assert_eq!(choices.len(), 4);
        let assets = SkinAssets::load(&preferences);
        assert!(assets.gameplay_texture(Texture::TraceBodyGold).is_some());
        assert!(assets.gameplay_texture(Texture::Redline).is_some());
        assert!(assets.gameplay_texture(Texture::ArcahvDistort).is_some());
        assert!(assets.gameplay_texture(Texture::ArcahvDebris).is_some());
        for choice in choices {
            preferences.selected_background = Some(choice.name);
            let assets = SkinAssets::load(&preferences);
            assert_eq!(
                assets.textures.get(&Texture::Background(SkinSide::Light)),
                choice.image.as_ref()
            );
        }
        let external = dir.write("external.png", b"external");
        preferences.external_background = Some(external.clone());
        assert_eq!(
            SkinAssets::load(&preferences).textures[&Texture::Background(SkinSide::Light)],
            external
        );
    }

    #[test]
    fn join_rel_and_verbatim_skin_folder_resolve_native_and_playfield_overrides() {
        let root = std::env::temp_dir().join(format!("arco-skin-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(join_rel(&root, "img/1080")).unwrap();
        fs::create_dir_all(join_rel(&root, "Playfield/Note/TapNote")).unwrap();
        fs::write(join_rel(&root, "img/note.png"), b"native").unwrap();
        let native_flick = join_rel(&root, "img/arr.png");
        let playfield_flick = join_rel(&root, "Playfield/Note/Flick.png");
        fs::write(&native_flick, b"native flick").unwrap();
        fs::write(&playfield_flick, b"playfield flick").unwrap();
        fs::write(
            join_rel(&root, "Playfield/Note/TapNote/TapNoteLight.png"),
            b"playfield",
        )
        .unwrap();

        let verbatim = fs::canonicalize(&root).unwrap();
        let prefs = Preferences {
            skin_folder: Some(verbatim),
            selected_side: "light".into(),
            ..Default::default()
        };
        let assets = SkinAssets::load(&prefs);
        assert!(
            assets
                .gameplay_texture(Texture::Tap(SkinSide::Light))
                .is_some()
        );
        assert!(assets.textures.contains_key(&Texture::Tap(SkinSide::Light)));
        assert_eq!(assets.gameplay_texture(Texture::Flick), Some(native_flick));
        assert_eq!(assets.textures[&Texture::Flick], playfield_flick);
        let _ = fs::remove_dir_all(&root);
    }
}
