//! Independent Plugins API v1. Only explicitly approved package bytes can run.
use arco_chart::{CurveLibrary, CurveSamples, PluginKey};
mod curves;
mod stage;
use mlua::{ChunkMode, HookTriggers, Lua, LuaOptions, StdLib, Table, VmState};
use serde::Deserialize;
use sha2::{Digest, Sha256};
pub use stage::StageType;
use std::{
    cell::Cell,
    collections::{BTreeMap, HashMap},
    fs,
    io::{self, Read},
    path::Path,
};

#[derive(Deserialize)]
struct Manifest {
    id: String,
    name: String,
    version: String,
    #[serde(default)]
    author: String,
    api: u32,
    entry: Option<String>,
    #[serde(default)]
    types: Vec<Definition>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Definition {
    #[serde(rename = "scenecontrol")]
    SceneControl(stage::ControlDef),
    Camera(stage::CameraDef),
    ArcCurve {
        name: String,
        #[serde(rename = "displayName")]
        display: Option<String>,
        points: Vec<[f32; 2]>,
    },
    ArcColor {
        name: String,
        #[serde(rename = "displayName")]
        display: Option<String>,
        base: String,
        highlight: Option<String>,
    },
}

pub struct Package {
    pub name: String,
    pub id: String,
    pub version: String,
    pub author: String,
    pub digest: String,
    pub error: Option<String>,
    pub enabled: bool,
    pub colors: usize,
    pub curves: usize,
    pub controls: usize,
    pub cameras: usize,
}

#[derive(Clone)]
pub struct Color {
    pub key: PluginKey,
    pub label: String,
    pub gradient: [[f32; 4]; 2],
}

#[derive(Default)]
pub struct Registry {
    pub controls: Vec<StageType>,
    pub cameras: Vec<StageType>,
    pub curves: Vec<Curve>,
    pub packages: Vec<Package>,
    pub colors: Vec<Color>,
}

pub struct Curve {
    pub key: PluginKey,
    pub label: String,
    pub samples: CurveSamples,
}

struct Candidate {
    manifest: Manifest,
    source: Option<Vec<u8>>,
    digest: String,
}

fn read_file(path: &Path) -> io::Result<Vec<u8>> {
    if !fs::symlink_metadata(path)?.file_type().is_file() {
        return Err(io::Error::other("Expected a regular plugin file"));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(262145).read_to_end(&mut bytes)?;
    if bytes.len() > 262144 {
        return Err(io::Error::other("Plugin file exceeds 256 KiB"));
    }
    Ok(bytes)
}

fn read_package(path: &Path) -> io::Result<Candidate> {
    let bytes = read_file(&path.join("plugin.json"))?;
    let manifest: Manifest = serde_json::from_slice(&bytes)?;
    if PluginKey::parse(&format!("{}.x", manifest.id)).is_none()
        || manifest.name.trim().is_empty()
        || manifest.version.trim().is_empty()
    {
        return Err(io::Error::other("Invalid plugin ID, name or version"));
    }
    let source = match manifest.entry.as_deref() {
        None => None,
        Some("main.lua") => Some(read_file(&path.join("main.lua"))?),
        Some(_) => return Err(io::Error::other("API v1 entry must be main.lua")),
    };
    let mut hash = Sha256::new();
    hash.update((bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
    if let Some(code) = &source {
        hash.update(code);
    }
    Ok(Candidate {
        manifest,
        source,
        digest: format!("{:x}", hash.finalize()),
    })
}

fn rgba(text: &str) -> Result<[f32; 4], String> {
    let hex = text
        .strip_prefix('#')
        .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| "Expected #RRGGBB".to_owned())?;
    let value = u32::from_str_radix(hex, 16).map_err(|e| e.to_string())?;
    let channel = |shift: u32| ((value >> shift) & 255) as f32 / 255.0;
    Ok([channel(16), channel(8), channel(0), 1.0])
}

// Script entry returns an array of type descriptors. No filesystem, module
// loader, debug library, protected calls or editor handles are exposed.
fn script_definitions(source: &[u8]) -> mlua::Result<Vec<Definition>> {
    let lua = Lua::new_with(StdLib::MATH, LuaOptions::default())?;
    lua.set_memory_limit(4 * 1024 * 1024)?;
    let budget = Cell::new(200);
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(1000),
        move |_, _| {
            let left = budget.get() - 1;
            budget.set(left);
            if left <= 0 {
                return Err(mlua::Error::runtime("Plugin instruction limit exceeded"));
            }
            Ok(VmState::Continue)
        },
    );
    let env = lua.create_table()?;
    let math: Table = lua.globals().get("math")?;
    math.set("random", mlua::Value::Nil)?;
    math.set("randomseed", mlua::Value::Nil)?;
    env.set("math", math)?;
    let table: Table = lua
        .load(source)
        .set_name("main.lua")
        .set_mode(ChunkMode::Text)
        .set_environment(env)
        .eval()?;
    if table.raw_len() == 0 || table.raw_len() > 64 {
        return Err(mlua::Error::runtime("Expected 1–64 definitions"));
    }
    (1..=table.raw_len())
        .map(|i| {
            let item: Table = table.raw_get(i)?;
            let kind: String = item.raw_get("kind")?;
            if matches!(kind.as_str(), "scenecontrol" | "camera") {
                return stage::read_script(&item, kind == "camera");
            }
            if kind == "arc_curve" {
                let sample: mlua::Function = item.raw_get("sample")?;
                return Ok(Definition::ArcCurve {
                    name: item.raw_get("name")?,
                    display: item.raw_get("displayName")?,
                    points: curves::compile(sample)?,
                });
            }
            if kind != "arc_color" {
                return Err(mlua::Error::runtime("Unsupported type"));
            }
            Ok(Definition::ArcColor {
                name: item.raw_get("name")?,
                display: item.raw_get("displayName")?,
                base: item.raw_get("base")?,
                highlight: item.raw_get("highlight")?,
            })
        })
        .collect()
}

fn build_types(manifest: &mut Manifest, source: Option<&[u8]>) -> Result<Registry, String> {
    if let Some(code) = source {
        manifest
            .types
            .extend(script_definitions(code).map_err(|e| e.to_string())?);
    }
    if !(1..=64).contains(&manifest.types.len()) {
        return Err("Expected 1–64 definitions".into());
    }
    let mut types = Registry::default();
    let mut keys = std::collections::HashSet::new();
    for definition in manifest.types.drain(..) {
        let (name, display) = match &definition {
            Definition::SceneControl(d) => (&d.name, &d.display),
            Definition::Camera(d) => (&d.name, &d.display),
            Definition::ArcColor { name, display, .. }
            | Definition::ArcCurve { name, display, .. } => (name, display),
        };
        let key = PluginKey::parse(&format!("{}.{}", manifest.id, name))
            .filter(|_| !name.contains('.'))
            .ok_or("Invalid type ID")?;
        if !keys.insert(key) {
            return Err("Duplicate type ID".into());
        }
        let label = format!("{} · {}", display.as_ref().unwrap_or(name), manifest.id);
        match definition {
            Definition::Camera(def) => types.cameras.push(StageType::camera(key, label, def)?),
            Definition::SceneControl(def) => {
                types.controls.push(StageType::control(key, label, def)?)
            }
            Definition::ArcColor {
                base, highlight, ..
            } => types.colors.push(Color {
                key,
                label,
                gradient: [rgba(&base)?, rgba(highlight.as_ref().unwrap_or(&base))?],
            }),
            Definition::ArcCurve { points, .. } => {
                let samples =
                    CurveSamples::new(points).ok_or("Invalid arc_curve points or endpoints")?;
                types.curves.push(Curve {
                    key,
                    label,
                    samples,
                });
            }
        }
    }
    Ok(types)
}

impl Registry {
    pub fn stage_library(&self) -> arco_chart::StageLibrary {
        self.controls
            .iter()
            .chain(&self.cameras)
            .map(|t| (t.key, t.track.clone()))
            .collect()
    }
    pub fn curve_library(&self) -> CurveLibrary {
        self.curves
            .iter()
            .map(|c| (c.key, c.samples.clone()))
            .collect()
    }

    pub fn scan(root: &Path, trusted: &BTreeMap<String, String>, safe: bool) -> io::Result<Self> {
        if !root.try_exists()? {
            return Ok(Self::default());
        }
        let mut dirs = Vec::new();
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                dirs.push(entry.path());
            }
        }
        if dirs.len() > 256 {
            return Err(io::Error::other("Too many plugin directories (256 max)"));
        }
        dirs.sort();
        let packages: Vec<_> = dirs.iter().map(|p| read_package(p)).collect();
        let mut counts = HashMap::new();
        for item in packages.iter().flatten() {
            *counts.entry(item.manifest.id.clone()).or_insert(0usize) += 1;
        }
        let mut registry = Self::default();
        for (path, candidate) in dirs.into_iter().zip(packages) {
            let Candidate {
                mut manifest,
                source,
                digest,
            } = match candidate {
                Ok(c) => c,
                Err(e) => {
                    registry.packages.push(Package {
                        name: path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        id: String::new(),
                        version: String::new(),
                        author: String::new(),
                        digest: String::new(),
                        enabled: false,
                        error: Some(e.to_string()),
                        colors: 0,
                        curves: 0,
                        controls: 0,
                        cameras: 0,
                    });
                    continue;
                }
            };
            let mut enabled = false;
            let mut colors = 0;
            let mut curves = 0;
            let mut cameras = 0;
            let mut controls = 0;
            let error = if counts[&manifest.id] > 1 {
                Some("Duplicate plugin ID".into())
            } else if manifest.api != 1 {
                Some(format!("Unsupported API {}", manifest.api))
            } else if !safe && trusted.get(&manifest.id) == Some(&digest) {
                match build_types(&mut manifest, source.as_deref()) {
                    Ok(types)
                        if registry.colors.len() + types.colors.len() <= 252
                            && registry.curves.len() + types.curves.len() <= 248
                            && registry.controls.len() + types.controls.len() <= 247
                            && registry.cameras.len() + types.cameras.len() <= 251 =>
                    {
                        enabled = true;
                        colors = types.colors.len();
                        curves = types.curves.len();
                        cameras = types.cameras.len();
                        controls = types.controls.len();
                        registry.colors.extend(types.colors);
                        registry.curves.extend(types.curves);
                        registry.controls.extend(types.controls);
                        registry.cameras.extend(types.cameras);
                        None
                    }
                    Ok(_) => Some("Too many plugin menu entries".into()),
                    Err(message) => Some(message),
                }
            } else {
                None
            };
            registry.packages.push(Package {
                name: manifest.name,
                id: manifest.id,
                version: manifest.version,
                author: manifest.author,
                digest,
                enabled,
                error,
                colors,
                curves,
                controls,
                cameras,
            });
        }
        Ok(registry)
    }
}
