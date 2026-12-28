//! Only the two trusted ModelScope repositories supply inference assets.
//! Remote metadata selects compatible artifacts, never a local path or URL.
mod registry;

use artim_core::{FileRecord, Repository};
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Detector,
    Ocr,
}

impl Kind {
    pub const ALL: [Self; 2] = [Self::Detector, Self::Ocr];

    pub fn repository(self) -> &'static str {
        match self {
            Self::Detector => "SunDoge/yolox-manga-text-detection",
            Self::Ocr => "SunDoge/manga-bubble-ocr",
        }
    }

    fn directory(self, root: &Path) -> PathBuf {
        root.join(self.repository().split('/').collect::<PathBuf>())
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Detector => "检测模型",
            Self::Ocr => "OCR 模型",
        }
    }
}

#[derive(Debug, Clone)]
struct Asset {
    id: String,
    hash: String,
    size: u64,
    path: PathBuf,
    cached: bool,
}

impl Asset {
    fn from_record(repo: &Repository, directory: &Path, record: &FileRecord) -> Option<Self> {
        let path = registry::asset_path(repo, directory, &record.blake3).ok()?;
        let size = record.size.try_into().ok()?;
        Some(Self {
            id: record.id.clone(),
            hash: record.blake3.clone(),
            size,
            // Listing and displaying the current selection must not hash all model weights.
            cached: path
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && m.len() == size),
            path,
        })
    }
}

#[derive(Debug, Clone)]
pub struct Model {
    pub kind: Kind,
    pub name: String,
    pub resolution: [u32; 2],
    file: Asset,
    vocabulary: Option<Asset>,
}

impl Model {
    /// Recover a display name from the local index without consulting ModelScope.
    pub fn installed(
        root: &Path,
        kind: Kind,
        file: &Path,
        vocabulary: Option<&Path>,
    ) -> Option<Self> {
        let dir = kind.directory(root);
        if !file.starts_with(&dir) {
            return None;
        }
        compatible_models(kind, &dir)
            .ok()?
            .into_iter()
            .find(|m| m.path() == file && m.vocabulary() == vocabulary && m.download_size() == 0)
    }

    pub fn id(&self) -> &str {
        &self.file.id
    }

    pub fn path(&self) -> &Path {
        &self.file.path
    }

    pub fn vocabulary(&self) -> Option<&Path> {
        self.vocabulary.as_ref().map(|asset| asset.path.as_path())
    }

    fn assets(&self) -> impl Iterator<Item = &Asset> {
        std::iter::once(&self.file).chain(&self.vocabulary)
    }

    pub fn size(&self) -> u64 {
        self.assets().map(|a| a.size).sum()
    }

    pub fn download_size(&self) -> u64 {
        self.assets().filter(|a| !a.cached).map(|a| a.size).sum()
    }
}

#[derive(Debug, Default)]
pub struct Catalog {
    pub models: Vec<Model>,
    pub warnings: Vec<String>,
}

#[derive(Deserialize)]
struct Metadata {
    task: String,
    format: String,
    arch: String,
    variant: String,
    version: Option<String>,
    input_width: u32,
    input_height: u32,
    language: Option<String>,
    #[serde(default)]
    exposes_nms_threshold: bool,
    vocabulary_sha256: Option<String>,
}

// vocabulary_sha256 identifies the character ordering, not the JSON file bytes.
fn paired_vocabulary<'a>(metadata: &Metadata, records: &'a [FileRecord]) -> Option<&'a FileRecord> {
    let id = metadata
        .vocabulary_sha256
        .as_deref()
        .filter(|s| !s.is_empty())?;
    records.iter().find(|r| {
        r.size > 0
            && r.metadata["format"] == "json"
            && r.metadata["role"] == "vocab"
            && r.metadata["schema"] == "bubble-ocr-characters-v1"
            && r.metadata["vocabulary_sha256"] == id
    })
}

fn compatible_models(kind: Kind, directory: &Path) -> artim_core::Result<Vec<Model>> {
    let repo = Repository::open(directory)?;
    let records = repo.list()?;
    let mut models = Vec::new();
    for record in &records {
        let Ok(meta) = record.metadata_as::<Metadata>() else {
            continue;
        };
        if meta.format != "onnx"
            || record.size <= 0
            || meta.input_width == 0
            || meta.input_width != meta.input_height
        {
            continue;
        }
        let (mut name, vocabulary) = match kind {
            Kind::Detector
                if meta.task == "text-detection"
                    && meta.arch == "yolox"
                    && !meta.variant.eq_ignore_ascii_case("tiny")
                    && meta.exposes_nms_threshold =>
            {
                let mut variant = meta.variant;
                if let Some(first) = variant.get_mut(..1) {
                    first.make_ascii_uppercase();
                }
                (format!("YOLOX {variant}"), None)
            }
            Kind::Ocr
                if meta.task == "ocr-recognition"
                    && meta.arch == "repvit"
                    && meta.language.as_deref() == Some("ja") =>
            {
                let Some(vocab) = paired_vocabulary(&meta, &records)
                    .and_then(|r| Asset::from_record(&repo, directory, r))
                else {
                    continue;
                };
                (
                    format!("RepViT {}", meta.variant.to_ascii_uppercase()),
                    Some(vocab),
                )
            }
            _ => continue,
        };
        if let Some(version) = meta.version.filter(|s| !s.is_empty()) {
            name.push_str(&format!(" · v{version}"));
        }
        if let Some(file) = Asset::from_record(&repo, directory, record) {
            models.push(Model {
                kind,
                name,
                resolution: [meta.input_width, meta.input_height],
                file,
                vocabulary,
            });
        }
    }
    Ok(models)
}

impl Catalog {
    /// Refresh metadata only. Each source can still use its last successful snapshot offline.
    pub fn refresh(root: &Path, current: &dyn Fn() -> bool) -> Result<Self, String> {
        registry::run(current, async {
            let (detection, ocr) = tokio::join!(
                registry::refresh(root, Kind::Detector),
                registry::refresh(root, Kind::Ocr),
            );
            let mut catalog = Catalog::default();
            for (kind, result) in Kind::ALL.into_iter().zip([detection, ocr]) {
                if let Err(error) = result {
                    catalog
                        .warnings
                        .push(format!("{}刷新失败：{error}", kind.label()));
                }
                match compatible_models(kind, &kind.directory(root)) {
                    Ok(models) => catalog.models.extend(models),
                    Err(error) => catalog
                        .warnings
                        .push(format!("无法读取{}列表：{error}", kind.label())),
                }
            }
            Ok(catalog)
        })
    }
}

/// Return only after every selected artifact, including cached files, passes Artim verification.
pub fn download(
    root: &Path,
    models: &[Model],
    current: &dyn Fn() -> bool,
    progress: &dyn Fn(&str),
) -> Result<(), String> {
    download_with_progress(root, models, current, &|message, _, _| progress(message))
}

/// Report the number of verified files and total files before each installation.
pub fn download_with_progress(
    root: &Path,
    models: &[Model],
    current: &dyn Fn() -> bool,
    progress: &dyn Fn(&str, usize, usize),
) -> Result<(), String> {
    registry::run(current, async {
        let total = models.iter().flat_map(Model::assets).count();
        let mut completed = 0;
        for model in models {
            for asset in model.assets() {
                let label = if asset.id == model.file.id {
                    &model.name
                } else {
                    "OCR 词表"
                };
                let action = if asset.cached { "校验" } else { "下载" };
                progress(&format!("正在{action} {label}…"), completed, total);
                registry::install(root, model.kind, asset)
                    .await
                    .map_err(|error| format!("{label} {action}失败：{error}"))?;
                completed += 1;
            }
        }
        Ok(())
    })
}
