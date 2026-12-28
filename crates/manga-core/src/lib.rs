//! Renderer-free project data and explicit, revision-checked workflow results.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Convert slash-separated paths from project files or settings to native form.
/// Backslashes are legal filename characters on Unix.
pub fn native_path(path: &Path) -> std::borrow::Cow<'_, Path> {
    #[cfg(windows)]
    if let Some(text) = path.to_str().filter(|s| s.contains('/')) {
        return std::borrow::Cow::Owned(PathBuf::from(text.replace('/', "\\")));
    }
    std::borrow::Cow::Borrowed(path)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rect(pub [f32; 4]);
impl Rect {
    pub fn clamped(self, width: u32, height: u32) -> Option<Self> {
        if !self.0.iter().all(|n| n.is_finite()) {
            return None;
        }
        let [x1, y1, x2, y2] = self.0;
        let rect = [
            x1.clamp(0., width as f32),
            y1.clamp(0., height as f32),
            x2.clamp(0., width as f32),
            y2.clamp(0., height as f32),
        ];
        (rect[2] > rect[0] && rect[3] > rect[1]).then_some(Self(rect))
    }
    pub fn size(self) -> [f32; 2] {
        [self.0[2] - self.0[0], self.0[3] - self.0[1]]
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    Detected,
    Manual,
}
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Status {
    #[default]
    Idle,
    Running,
    Done,
    Failed(String),
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WritingDirection {
    #[default]
    Auto,
    Horizontal,
    Vertical,
}

impl WritingDirection {
    pub fn is_auto(&self) -> bool {
        *self == Self::Auto
    }

    pub fn is_horizontal(self, rect: Rect) -> bool {
        match self {
            Self::Auto => {
                let [width, height] = rect.size();
                width > height * 1.18
            }
            Self::Horizontal => true,
            Self::Vertical => false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Region {
    pub id: u64,
    pub revision: u64,
    pub rect: Rect,
    pub origin: Origin,
    pub confidence: Option<f32>,
    pub source: String,
    pub translation: String,
    #[serde(default, skip_serializing_if = "WritingDirection::is_auto")]
    pub writing_direction: WritingDirection,
    #[serde(default, skip_serializing_if = "WritingDirection::is_auto")]
    pub source_direction: WritingDirection,
    pub ocr: Status,
    pub translate: Status,
}
impl Region {
    pub fn new(id: u64, rect: Rect, origin: Origin, confidence: Option<f32>) -> Self {
        Self {
            id,
            revision: 0,
            rect,
            origin,
            confidence,
            source: String::new(),
            translation: String::new(),
            writing_direction: WritingDirection::Auto,
            source_direction: WritingDirection::Auto,
            ocr: Status::Idle,
            translate: Status::Idle,
        }
    }
    pub fn edit_source(&mut self, text: String) {
        self.revision += 1;
        self.source = text;
        self.ocr = Status::Done;
        self.translation.clear();
        self.translate = Status::Idle;
    }
    pub fn edit_translation(&mut self, text: String) {
        self.revision += 1;
        self.translation = text;
        self.translate = Status::Done;
    }
    pub fn horizontal_fill(&self, rect: Rect) -> bool {
        let direction = if self.writing_direction.is_auto() {
            self.source_direction
        } else {
            self.writing_direction
        };
        direction.is_horizontal(rect)
    }

    pub fn set_writing_direction(&mut self, direction: WritingDirection) -> bool {
        if self.writing_direction == direction {
            return false;
        }
        self.writing_direction = direction;
        self.revision += 1;
        true
    }

    pub fn edit_rect(&mut self, rect: Rect) {
        if self.rect == rect {
            return;
        }
        self.revision += 1;
        self.rect = rect;
        self.origin = Origin::Manual;
        self.confidence = None;
        self.source_direction = WritingDirection::Auto;
        self.source.clear();
        self.translation.clear();
        self.ocr = Status::Idle;
        self.translate = Status::Idle;
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Page {
    pub id: u64,
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub regions: Vec<Region>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Workflow {
    ImageToTranslation,
    OcrThenTranslate,
    OcrOnly,
    TextToTranslation,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ticket {
    pub page: u64,
    pub region: u64,
    pub revision: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub pages: Vec<Page>,
    pub next_id: u64,
}
impl Default for Project {
    fn default() -> Self {
        Self {
            version: 1,
            pages: vec![],
            next_id: 1,
        }
    }
}
impl Project {
    pub fn id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }
    pub fn ticket(&self, page: u64, region: u64) -> Option<Ticket> {
        let r = self
            .pages
            .iter()
            .find(|p| p.id == page)?
            .regions
            .iter()
            .find(|r| r.id == region)?;
        Some(Ticket {
            page,
            region,
            revision: r.revision,
        })
    }
    pub fn accept(&mut self, ticket: Ticket) -> Option<&mut Region> {
        self.pages
            .iter_mut()
            .find(|p| p.id == ticket.page)?
            .regions
            .iter_mut()
            .find(|r| r.id == ticket.region && r.revision == ticket.revision)
    }
    pub fn load(path: &Path) -> Result<Self, Error> {
        let file = std::fs::File::open(path).map_err(|source| Error::Io { source })?;
        let mut project: Self =
            serde_json::from_reader(file).map_err(|source| Error::Json { source })?;
        if project.version != 1 {
            return Err(Error::Version {
                version: project.version,
            });
        }
        let absolute = std::path::absolute(path).map_err(|source| Error::Io { source })?;
        let directory = absolute.parent().ok_or(Error::Invalid)?;
        let mut ids = std::collections::HashSet::new();
        for page in &mut project.pages {
            if page.width == 0 || page.height == 0 || !ids.insert(page.id) {
                return Err(Error::Invalid);
            }
            let image = native_path(&page.path);
            page.path = if image.is_relative() {
                directory.join(image)
            } else {
                dunce::simplified(&image).to_owned()
            };
            for region in &mut page.regions {
                if !ids.insert(region.id) {
                    return Err(Error::Invalid);
                }
                region.rect = region
                    .rect
                    .clamped(page.width, page.height)
                    .ok_or(Error::Invalid)?;
                if region.ocr == Status::Running {
                    region.ocr = Status::Idle;
                }
                if region.translate == Status::Running {
                    region.translate = Status::Idle;
                }
            }
        }
        project.next_id = ids
            .into_iter()
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or(Error::Invalid)?;
        Ok(project)
    }
    pub fn save(&self, path: &Path) -> Result<(), Error> {
        self.clone().save_snapshot(path)
    }

    /// Write an owned background save without duplicating pages and translations.
    pub fn save_snapshot(mut self, path: &Path) -> Result<(), Error> {
        let directory = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let temp =
            tempfile::NamedTempFile::new_in(directory).map_err(|source| Error::Io { source })?;
        // Keep the live document absolute for thumbnails, inference and Save As.
        // Only pages within the project directory travel with the project.
        let root = dunce::canonicalize(directory).map_err(|source| Error::Io { source })?;
        for page in &mut self.pages {
            let image = dunce::simplified(&page.path);
            if let Ok(relative) = image.strip_prefix(&root)
                && relative
                    .components()
                    .all(|part| matches!(part, std::path::Component::Normal(_)))
            {
                // Use forward slashes on disk so projects also open on Unix.
                page.path = match relative.to_str() {
                    Some(text) if cfg!(windows) => text.replace('\\', "/").into(),
                    _ => relative.to_owned(),
                };
            }
        }
        serde_json::to_writer_pretty(temp.as_file(), &self)
            .map_err(|source| Error::Json { source })?;
        temp.as_file()
            .sync_all()
            .map_err(|source| Error::Io { source })?;
        temp.persist(path).map(|_| ()).map_err(|error| Error::Io {
            source: error.error,
        })
    }
}
#[derive(Debug, snafu::Snafu)]
pub enum Error {
    #[snafu(display("项目文件读写失败：{source}"))]
    Io { source: std::io::Error },
    #[snafu(display("项目文件格式错误：{source}"))]
    Json { source: serde_json::Error },
    #[snafu(display("不支持项目版本 {version}"))]
    Version { version: u32 },
    #[snafu(display("项目中的尺寸、区域或身份无效"))]
    Invalid,
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_paths_preserve_external_images_and_rebase_on_save_as() {
        let temp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(temp.path()).unwrap();
        let chapter = root.join("漫画");
        std::fs::create_dir(&chapter).unwrap();
        let mut project = Project::default();
        for (id, path) in [(1, chapter.join("封面.png")), (2, root.join("外部.png"))] {
            project.pages.push(Page {
                id,
                path,
                width: 1,
                height: 1,
                regions: vec![],
            });
        }
        let path = chapter.join("第一卷.manga");
        project.save(&path).unwrap();
        let stored: Project = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(stored.pages[0].path, Path::new("封面.png"));
        assert_eq!(stored.pages[1].path, project.pages[1].path);
        let opened = Project::load(&path).unwrap();
        let other = root.join("合订本.manga");
        opened.save(&other).unwrap();
        let reopened = Project::load(&other).unwrap();
        for (original, page) in project.pages.iter().zip(reopened.pages) {
            assert_eq!(original.path, page.path);
        }
    }

    #[test]
    fn old_regions_default_to_automatic_and_manual_orientation_wins() {
        let rect = Rect([0., 0., 40., 100.]);
        let region = Region::new(1, rect, Origin::Manual, None);
        let stored = serde_json::to_value(region).unwrap();
        assert!(stored.get("writing_direction").is_none());
        let mut restored: Region = serde_json::from_value(stored).unwrap();
        assert!(!restored.horizontal_fill(rect));
        restored.source_direction = WritingDirection::Horizontal;
        assert!(restored.horizontal_fill(rect));
        assert!(restored.set_writing_direction(WritingDirection::Vertical));
        assert!(!restored.horizontal_fill(rect));
    }

    #[test]
    fn edited_or_deleted_regions_reject_old_results() {
        let mut p = Project::default();
        p.pages.push(Page {
            id: 1,
            path: "test.png".into(),
            width: 100,
            height: 100,
            regions: vec![Region::new(
                2,
                Rect([1., 2., 20., 30.]),
                Origin::Manual,
                None,
            )],
        });
        let old = p.ticket(1, 2).unwrap();
        p.accept(old).unwrap().edit_source("edited".into());
        assert!(p.accept(old).is_none());
        let new = p.ticket(1, 2).unwrap();
        assert!(p.accept(new).is_some());
        p.pages[0].regions.clear();
        assert!(p.accept(new).is_none());
    }
    #[test]
    fn invalid_and_outside_rectangles_are_rejected() {
        assert!(Rect([f32::NAN, 0., 1., 1.]).clamped(10, 10).is_none());
        assert_eq!(
            Rect([-1., 2., 20., 8.]).clamped(10, 10),
            Some(Rect([0., 2., 10., 8.]))
        );
    }
}
