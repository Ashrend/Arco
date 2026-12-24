//! Resolve the desktop application's shipped assets independently of the working directory.
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    sync::OnceLock,
};

const SENTINEL: &str = "fonts/Inter-Regular.ttf";
const DATA_DIR: &str = "Arco_Data";
const INSTALL_HINT: &str = "请保持 Arco_Data 目录与 Arco.exe 位于同一目录。";

pub(crate) const DEFAULT_COVER: &str = "skins/Arco/UI/UnknownCover.png";
pub(crate) const DEFAULT_EXO: &str = "skins/Arco/Fonts/Exo-Regular.ttf";
pub(crate) const DEFAULT_EXO_SEMIBOLD: &str = "skins/Arco/Fonts/Exo-SemiBold.ttf";
pub(crate) const DEFAULT_NOTO_SANS: &str = "skins/Arco/Fonts/NotoSans-Regular.ttf";
pub(crate) const DEFAULT_TAP: &str = "skins/Arco/Sound/Tap.wav";
pub(crate) const DEFAULT_ARC: &str = "skins/Arco/Sound/Arc.wav";
pub(crate) const DEFAULT_SHUTTER_OPEN: &str = "skins/Arco/Sound/ShutterOpen.wav";
pub(crate) const DEFAULT_SHUTTER_CLOSE: &str = "skins/Arco/Sound/ShutterClose.wav";

fn workspace_assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets")
}

fn resolve_data_root(
    env_override: Option<&Path>,
    exe_dir: Option<&Path>,
    dev_fallback: Option<&Path>,
) -> io::Result<PathBuf> {
    if let Some(root) = env_override.filter(|path| !path.as_os_str().is_empty()) {
        return root.join(SENTINEL).is_file().then(|| root.to_owned()).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "ARCO_DATA_DIR 指定的目录 {} 缺少资源 {SENTINEL}。请修正或取消 ARCO_DATA_DIR。{INSTALL_HINT}",
                    root.display()
                ),
            )
        });
    }

    let sibling = exe_dir.map(|dir| dir.join(DATA_DIR));
    let bundle = exe_dir
        .and_then(Path::parent)
        .map(|dir| dir.join("Resources").join(DATA_DIR));
    sibling
        .iter()
        .map(PathBuf::as_path)
        .chain(bundle.as_deref())
        .chain(dev_fallback)
        .find(|root| root.join(SENTINEL).is_file())
        .map(Path::to_owned)
        .ok_or_else(|| {
            let expected = sibling.unwrap_or_else(|| PathBuf::from(DATA_DIR));
            io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "找不到资源 {SENTINEL}，预期位于 {}。{INSTALL_HINT}",
                    expected.display()
                ),
            )
        })
}

pub(crate) fn data_root() -> io::Result<&'static Path> {
    static ROOT: OnceLock<io::Result<PathBuf>> = OnceLock::new();
    ROOT.get_or_init(|| {
        let override_path = env::var_os("ARCO_DATA_DIR");
        let exe = env::current_exe().ok();
        resolve_data_root(
            override_path.as_deref().map(Path::new),
            exe.as_deref().and_then(Path::parent),
            Some(&workspace_assets()),
        )
    })
    .as_deref()
    .map_err(|error| io::Error::new(error.kind(), error.to_string()))
}

pub(crate) fn asset_path(relative: &str) -> io::Result<PathBuf> {
    let path = path_in_data(relative)?;
    let metadata = fs::metadata(&path).map_err(|error| read_error(relative, &path, error))?;
    if !metadata.is_file() {
        return Err(read_error(
            relative,
            &path,
            io::Error::new(io::ErrorKind::InvalidData, "需要普通文件"),
        ));
    }
    Ok(path)
}

pub(crate) fn read_bytes(relative: &str) -> io::Result<Vec<u8>> {
    let path = path_in_data(relative)?;
    fs::read(&path).map_err(|error| read_error(relative, &path, error))
}

pub(crate) fn read_to_string(relative: &str) -> io::Result<String> {
    let path = path_in_data(relative)?;
    fs::read_to_string(&path).map_err(|error| read_error(relative, &path, error))
}

fn path_in_data(relative: &str) -> io::Result<PathBuf> {
    Ok(super::join_rel(data_root()?, relative))
}

fn read_error(relative: &str, path: &Path, error: io::Error) -> io::Error {
    io::Error::new(
        error.kind(),
        format!(
            "无法读取资源 {relative}（{}）。{error}。{INSTALL_HINT}",
            path.display()
        ),
    )
}
