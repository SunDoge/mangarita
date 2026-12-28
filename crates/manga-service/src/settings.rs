//! User-wide settings and local translation profiles.
mod providers;
pub use providers::{Preset, Provider, Providers};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;
#[derive(Clone)]
pub struct AppPaths {
    pub config: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
}
impl AppPaths {
    pub fn discover() -> Option<Self> {
        if let Some(root) = executable_dir().filter(|root| is_portable_root(root)) {
            return Some(Self {
                config: root.join("data").join("settings.json"),
                data: root.join("data"),
                cache: root.join("cache"),
            });
        }
        let paths = |dirs: directories::ProjectDirs| Self {
            config: dirs.config_dir().join("settings.json"),
            data: dirs.data_local_dir().to_owned(),
            cache: dirs.cache_dir().to_owned(),
        };
        let current = paths(directories::ProjectDirs::from(
            "dev",
            "Mangarita",
            "Mangarita",
        )?);
        let legacy =
            directories::ProjectDirs::from("dev", "RawManga", "RawMangaReader2").map(paths);
        Some(match legacy {
            Some(legacy)
                if !current.config.exists()
                    && !current.credentials_file().exists()
                    && legacy.config.exists() =>
            {
                legacy
            }
            _ => current,
        })
    }
}

pub fn executable_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
}

fn is_portable_root(root: &Path) -> bool {
    root.join("portable.flag").is_file()
}

/// Paths inside a portable install are shown and saved relative to its executable.
pub fn portable_asset_path(path: impl AsRef<Path>) -> PathBuf {
    let root = executable_dir().filter(|root| is_portable_root(root));
    asset_path_for_storage(path.as_ref(), root.as_deref())
}

fn asset_path_for_storage(path: &Path, root: Option<&Path>) -> PathBuf {
    root.and_then(|root| path.strip_prefix(root).ok())
        .filter(|path| {
            !path.as_os_str().is_empty()
                && path
                    .components()
                    .all(|component| matches!(component, std::path::Component::Normal(_)))
        })
        .unwrap_or(path)
        .to_owned()
}

/// Text copied with Windows Explorer’s “Copy as path” includes double quotes.
pub fn pasted_path(input: &str) -> &str {
    let input = input.trim();
    input
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(input)
}

/// Resolve packaged assets next to the executable without breaking repository
/// development, where `models/` lives under the current workspace directory.
pub fn resolve_asset(path: impl AsRef<Path>) -> PathBuf {
    let path = manga_core::native_path(path.as_ref());
    let working = std::env::current_dir().ok();
    let executable = executable_dir();
    resolve_asset_from(&path, working.as_deref(), executable.as_deref())
}

/// Prefer an existing configured file and recover from stale saved paths using the bundled asset.
pub fn installed_asset(configured: impl AsRef<Path>, bundled: impl AsRef<Path>) -> PathBuf {
    prefer_installed_file(resolve_asset(configured), resolve_asset(bundled))
}

fn prefer_installed_file(configured: PathBuf, bundled: PathBuf) -> PathBuf {
    if !configured.is_file() && bundled.is_file() {
        bundled
    } else {
        configured
    }
}

pub fn default_ort_library() -> Option<PathBuf> {
    if std::env::var_os("ORT_DYLIB_PATH").is_some() {
        return None;
    }
    if let Some(contents) = executable_dir().as_deref().and_then(app_contents) {
        let library = contents.join("Frameworks").join(ort_library_filename());
        if library.is_file() {
            return Some(library);
        }
    }
    let path = resolve_asset(Path::new("models").join(ort_library_filename()));
    path.is_file().then_some(path)
}

pub const fn ort_library_filename() -> &'static str {
    if cfg!(target_os = "windows") {
        "onnxruntime.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime.dylib"
    } else {
        "libonnxruntime.so"
    }
}

fn app_contents(executable: &Path) -> Option<&Path> {
    let contents = executable.parent()?;
    (executable.ends_with("Contents/MacOS") && contents.join("Info.plist").is_file())
        .then_some(contents)
}

fn resolve_asset_from(path: &Path, working: Option<&Path>, executable: Option<&Path>) -> PathBuf {
    if path.is_absolute() {
        return path.to_owned();
    }
    if let Some(root) = executable.filter(|root| is_portable_root(root)) {
        return root.join(path);
    }
    if path.starts_with("models")
        && let Some(contents) = executable.and_then(app_contents)
    {
        let resource = contents.join("Resources").join(path);
        if resource.is_file() {
            return resource;
        }
    }
    let working = working.map(|directory| directory.join(path));
    if let Some(found) = working.as_ref().filter(|candidate| candidate.exists()) {
        return found.clone();
    }
    if let Some(found) = executable
        .map(|directory| directory.join(path))
        .filter(|candidate| candidate.exists())
    {
        return found;
    }
    working.unwrap_or_else(|| path.to_owned())
}
pub fn environment_key() -> Option<Zeroizing<String>> {
    std::env::var("DEEPSEEK_API_KEY")
        .ok()
        .filter(|key| !key.trim().is_empty())
        .map(Zeroizing::new)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    pub model: PathBuf,
    pub library: Option<PathBuf>,
    pub ocr_model: PathBuf,
    pub ocr_vocab: PathBuf,
    pub font_size: f64,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            model: Path::new("models").join("text.onnx"),
            library: None,
            ocr_model: Path::new("models").join("ocr.onnx"),
            ocr_vocab: Path::new("models").join("ocr-vocab.json"),
            font_size: 28.,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum RecentKind {
    Folder,
    Image,
    Project,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Recent {
    pub path: PathBuf,
    pub kind: RecentKind,
}
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct History {
    pub entries: Vec<Recent>,
}
impl History {
    pub fn load(path: &Path) -> Result<Self, Error> {
        match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|source| Error::Json { source }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(source) => Err(Error::Io { source }),
        }
    }
    pub fn save(&self, path: &Path) -> Result<(), Error> {
        write_json(self, path)
    }
    pub fn record(&mut self, item: Recent) {
        self.entries.retain(|r| r.path != item.path);
        self.entries.insert(0, item);
        self.entries.truncate(40);
    }
}
#[derive(Debug, snafu::Snafu)]
pub enum Error {
    #[snafu(display("设置读写失败：{source}"))]
    Io { source: std::io::Error },
    #[snafu(display("设置格式无效：{source}"))]
    Json { source: serde_json::Error },
    #[snafu(display("设置版本或内容无效"))]
    Invalid,
    #[snafu(display("{reason}"))]
    Provider { reason: &'static str },
    #[snafu(display("{source}"))]
    Api { source: manga_ai::Error },
    #[snafu(display("密钥文件格式无效，请检查 credentials.json。"))]
    Credentials,
}
impl Settings {
    pub fn load(path: &Path) -> Result<Self, Error> {
        let bytes = match std::fs::read(path) {
            Ok(v) => v,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(source) => return Err(Error::Io { source }),
        };
        let settings: Self =
            serde_json::from_slice(&bytes).map_err(|source| Error::Json { source })?;
        settings.validate()?;
        Ok(settings)
    }
    fn validate(&self) -> Result<(), Error> {
        if self.version != 1
            || !self.font_size.is_finite()
            || !(12.0..=72.0).contains(&self.font_size)
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }
    pub fn save(&self, path: &Path) -> Result<(), Error> {
        self.validate()?;
        let portable_root = path
            .parent()
            .filter(|directory| directory.file_name().is_some_and(|name| name == "data"))
            .and_then(Path::parent)
            .filter(|root| is_portable_root(root));
        let Some(root) = portable_root else {
            return write_json(self, path);
        };
        let mut relative = self.clone();
        for asset in [
            &mut relative.model,
            &mut relative.ocr_model,
            &mut relative.ocr_vocab,
        ]
        .into_iter()
        .chain(relative.library.iter_mut())
        {
            *asset = asset_path_for_storage(asset, Some(root));
        }
        write_json(&relative, path)
    }
}
fn write_json(value: &impl Serialize, path: &Path) -> Result<(), Error> {
    let parent = path.parent().ok_or(Error::Invalid)?;
    std::fs::create_dir_all(parent).map_err(|source| Error::Io { source })?;
    let temp = tempfile::NamedTempFile::new_in(parent).map_err(|source| Error::Io { source })?;
    serde_json::to_writer_pretty(temp.as_file(), value).map_err(|source| Error::Json { source })?;
    temp.as_file()
        .sync_all()
        .map_err(|source| Error::Io { source })?;
    temp.persist(path)
        .map_err(|e| Error::Io { source: e.error })?;
    Ok(())
}
impl AppPaths {
    pub fn credentials_file(&self) -> PathBuf {
        self.config.with_file_name("credentials.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_model_paths_and_quoted_input() {
        let defaults = Settings::default();
        for path in [defaults.model, defaults.ocr_model, defaults.ocr_vocab] {
            assert_eq!(
                path.as_os_str(),
                Path::new("models")
                    .join(path.file_name().unwrap())
                    .as_os_str()
            );
        }
        assert_eq!(pasted_path(r#"  "漫画 第 1 页.png"  "#), "漫画 第 1 页.png");
        assert_eq!(pasted_path(r#""unfinished"#), r#""unfinished"#);
        #[cfg(windows)]
        assert_eq!(
            resolve_asset(r"C:\漫画\models/text.onnx").as_os_str(),
            r"C:\漫画\models\text.onnx"
        );
        #[cfg(unix)]
        assert_eq!(
            resolve_asset(r"/tmp/漫画\1.png").as_os_str(),
            r"/tmp/漫画\1.png"
        );
    }

    #[test]
    fn round_trip_atomic_replace_and_missing_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        assert_eq!(Settings::load(&path).unwrap(), Settings::default());
        let mut settings = Settings {
            model: "/models/custom.onnx".into(),
            ..Default::default()
        };
        settings.save(&path).unwrap();
        settings.font_size = 36.;
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), settings);
        assert!(!std::fs::read_to_string(path).unwrap().contains("api_key"));
    }
    #[test]
    fn stale_saved_model_falls_back_to_a_bundled_file() {
        let dir = tempfile::tempdir().unwrap();
        let stale = dir.path().join("removed.onnx");
        let bundled = dir.path().join("text.onnx");
        assert_eq!(prefer_installed_file(stale.clone(), bundled.clone()), stale);
        std::fs::write(&bundled, []).unwrap();
        assert_eq!(
            prefer_installed_file(stale.clone(), bundled.clone()),
            bundled
        );
        std::fs::write(&stale, []).unwrap();
        assert_eq!(prefer_installed_file(stale.clone(), bundled), stale);
    }

    #[test]
    fn app_bundle_prefers_its_models_and_keeps_absolute_overrides() {
        let root = tempfile::tempdir().unwrap();
        let contents = root.path().join("Mangarita.app/Contents");
        let executable = contents.join("MacOS");
        let model = Path::new("models/text.onnx");
        let bundled = contents.join("Resources").join(model);
        let custom = root.path().join(model);
        std::fs::create_dir_all(&executable).unwrap();
        for path in [&custom, &bundled] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"model").unwrap();
        }
        assert!(app_contents(&executable).is_none());
        std::fs::write(contents.join("Info.plist"), b"plist").unwrap();
        assert_eq!(app_contents(&executable), Some(contents.as_path()));
        let resolve = |path: &Path| resolve_asset_from(path, Some(root.path()), Some(&executable));
        assert_eq!(resolve(model), bundled);
        assert_eq!(resolve(&custom), custom);
    }

    #[test]
    fn packaged_assets_fall_back_to_the_executable_directory() {
        let working = tempfile::tempdir().unwrap();
        let executable = tempfile::tempdir().unwrap();
        std::fs::create_dir(executable.path().join("models")).unwrap();
        std::fs::write(executable.path().join("models/text.onnx"), b"model").unwrap();
        assert_eq!(
            resolve_asset_from(
                Path::new("models/text.onnx"),
                Some(working.path()),
                Some(executable.path())
            ),
            executable.path().join("models/text.onnx")
        );
        std::fs::create_dir(working.path().join("models")).unwrap();
        std::fs::write(working.path().join("models/text.onnx"), b"override").unwrap();
        assert_eq!(
            resolve_asset_from(
                Path::new("models/text.onnx"),
                Some(working.path()),
                Some(executable.path())
            ),
            working.path().join("models/text.onnx")
        );
    }

    #[test]
    fn portable_model_paths_survive_moving_the_package() {
        let temporary = tempfile::tempdir().unwrap();
        let original = temporary.path().join("original package");
        let relocated = temporary.path().join("relocated package");
        let working = temporary.path().join("working");
        for directory in [&original, &working] {
            std::fs::create_dir_all(directory.join("models/custom")).unwrap();
        }
        std::fs::write(original.join("portable.flag"), []).unwrap();
        let assets = [
            "text.onnx",
            "ocr.onnx",
            "ocr-vocab.json",
            ort_library_filename(),
        ];
        for asset in assets {
            std::fs::write(original.join("models/custom").join(asset), b"bundled").unwrap();
            std::fs::write(working.join("models/custom").join(asset), b"unrelated").unwrap();
        }
        let model = |name| original.join("models/custom").join(name);
        let settings = Settings {
            model: model(assets[0]),
            ocr_model: model(assets[1]),
            ocr_vocab: model(assets[2]),
            library: Some(model(assets[3])),
            ..Settings::default()
        };
        settings.save(&original.join("data/settings.json")).unwrap();
        std::fs::rename(&original, &relocated).unwrap();
        let saved = Settings::load(&relocated.join("data/settings.json")).unwrap();
        for (path, filename) in [
            saved.model,
            saved.ocr_model,
            saved.ocr_vocab,
            saved.library.unwrap(),
        ]
        .into_iter()
        .zip(assets)
        {
            assert_eq!(path, Path::new("models/custom").join(filename));
            let resolved = resolve_asset_from(&path, Some(&working), Some(&relocated));
            assert_eq!(resolved, relocated.join(path));
            assert_eq!(std::fs::read(resolved).unwrap(), b"bundled");
        }

        let external = working.join("models/custom/text.onnx");
        Settings {
            model: external.clone(),
            ..Settings::default()
        }
        .save(&relocated.join("data/settings.json"))
        .unwrap();
        assert_eq!(
            Settings::load(&relocated.join("data/settings.json"))
                .unwrap()
                .model,
            external
        );
    }
    #[test]
    fn history_is_deduplicated_recent_first_and_bounded() {
        let mut history = History::default();
        for i in 0..50 {
            history.record(Recent {
                path: format!("/tmp/{i}.png").into(),
                kind: RecentKind::Image,
            });
        }
        history.record(Recent {
            path: "/tmp/49.png".into(),
            kind: RecentKind::Image,
        });
        assert_eq!(history.entries.len(), 40);
        assert_eq!(history.entries[0].path, PathBuf::from("/tmp/49.png"));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.json");
        history.save(&path).unwrap();
        assert_eq!(History::load(&path).unwrap().entries, history.entries);
    }
    #[test]
    fn malformed_settings_do_not_silently_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, "not JSON").unwrap();
        assert!(Settings::load(&path).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "not JSON");
        let invalid = Settings {
            font_size: 0.,
            ..Settings::default()
        };
        assert!(invalid.save(&path).is_err());
    }
}
