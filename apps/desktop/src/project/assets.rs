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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = env::temp_dir().join(format!("arco-assets-{}-{nonce}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn valid_root(&self, relative: &str) -> PathBuf {
            let root = self.0.join(relative);
            fs::create_dir_all(root.join("fonts")).unwrap();
            fs::write(root.join(SENTINEL), []).unwrap();
            root
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn resolves_override_sibling_bundle_then_workspace() {
        let fixture = Fixture::new();
        let exe_dir = fixture.0.join("Arco.app/Contents/MacOS");
        let dev = fixture.valid_root("workspace/assets");
        let resolve = |over| resolve_data_root(over, Some(&exe_dir), Some(&dev)).unwrap();
        assert_eq!(resolve(None), dev);
        let bundle = fixture.valid_root("Arco.app/Contents/Resources/Arco_Data");
        assert_eq!(resolve(None), bundle);
        let sibling = fixture.valid_root("Arco.app/Contents/MacOS/Arco_Data");
        assert_eq!(resolve(None), sibling);
        assert_eq!(resolve(Some(Path::new(""))), sibling);
        let override_root = fixture.valid_root("custom assets");
        assert_eq!(resolve(Some(&override_root)), override_root);
    }

    #[test]
    fn missing_and_incomplete_roots_report_the_install_hint() {
        let fixture = Fixture::new();
        let sibling = fixture.0.join(DATA_DIR);
        for _ in 0..2 {
            let error = resolve_data_root(None, Some(&fixture.0), None).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::NotFound);
            assert!(error.to_string().contains(SENTINEL));
            assert!(error.to_string().contains(&*sibling.to_string_lossy()));
            assert!(error.to_string().contains(INSTALL_HINT));
            fs::create_dir_all(sibling.join(SENTINEL)).unwrap();
        }
        let dev = fixture.valid_root("workspace/assets");
        assert_eq!(
            resolve_data_root(None, Some(&fixture.0), Some(&dev)).unwrap(),
            dev
        );
        let error = resolve_data_root(Some(&sibling), Some(&fixture.0), Some(&dev)).unwrap_err();
        assert!(error.to_string().contains("ARCO_DATA_DIR"));
        assert!(error.to_string().contains(SENTINEL));
        assert!(error.to_string().contains(INSTALL_HINT));
    }

    #[test]
    fn workspace_contains_all_default_desktop_assets() {
        let root = workspace_assets();
        let resources = [
            SENTINEL,
            "fonts/Inter-SemiBold.ttf",
            "fonts/IBMPlexSansSC-Regular.otf",
            "fonts/IBMPlexSansSC-SemiBold.otf",
            "fonts/IBMPlexSansTC-Regular.otf",
            "fonts/IBMPlexSansTC-SemiBold.otf",
            "fonts/IBMPlexSansJP-Regular.otf",
            "fonts/IBMPlexSansJP-SemiBold.otf",
            "hud/SongInfoFallback.otf",
            DEFAULT_EXO,
            DEFAULT_EXO_SEMIBOLD,
            DEFAULT_NOTO_SANS,
            DEFAULT_TAP,
            DEFAULT_ARC,
            DEFAULT_SHUTTER_OPEN,
            DEFAULT_SHUTTER_CLOSE,
            "user-agreement.txt",
            "user-agreement.zh_hk.txt",
            "user-agreement.ja_jp.txt",
            "user-agreement.en_us.txt",
            "fonts/README.md",
            "fonts/OFL-Inter.txt",
            "fonts/OFL-IBMPlex.txt",
            "hud/NOTICE.txt",
            "skins/Arco/Fonts/OFL-NotoSans.txt",
        ];
        for relative in resources
            .into_iter()
            .map(str::to_owned)
            .chain(crate::graphics::default_sprite_paths())
        {
            assert!(root.join(&relative).is_file(), "Missing asset {relative}");
        }
        let bytes = fs::read(root.join(DEFAULT_EXO_SEMIBOLD)).unwrap();
        assert!(bytes.starts_with(&[0, 1, 0, 0]));
        let face = fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()).unwrap();
        assert!(
            ('A'..='Z')
                .chain('a'..='z')
                .chain('0'..='9')
                .chain(['-', '+'])
                .all(|ch| face.lookup_glyph_index(ch) != 0)
        );
    }
}
