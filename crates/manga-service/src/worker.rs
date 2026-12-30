use crate::detection_cache::{self, DetectionCache};
use manga_core::{Page, Project, Ticket, Workflow, WritingDirection};
use plico_platform::background;
use std::{io::Cursor, path::PathBuf, sync::Arc};

type Wake = Arc<dyn Fn() + Send + Sync>;
pub struct Remote {
    pub api: Option<manga_ai::Config>,
    pub page_context: bool,
    pub ocr: OcrSpec,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelSpec {
    pub model: PathBuf,
    pub library: Option<PathBuf>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcrSpec {
    pub model: PathBuf,
    pub vocab: PathBuf,
    pub library: Option<PathBuf>,
}
struct LoadedModel {
    spec: ModelSpec,
    detector: manga_inference::Detector,
    fingerprint: Option<detection_cache::Hash>,
}
struct LoadedOcr {
    spec: OcrSpec,
    ocr: manga_inference::Ocr,
}
pub enum Job {
    LoadDetector(ModelSpec),
    LoadModels {
        detector: ModelSpec,
        ocr: OcrSpec,
        save_to: PathBuf,
    },
    SaveHistory {
        path: PathBuf,
        history: crate::settings::History,
    },
    SaveProviders {
        path: PathBuf,
        providers: crate::settings::Providers,
    },
    Open(PathBuf),
    Load(Page),
    Detect {
        page: Page,
        model: PathBuf,
        library: Option<PathBuf>,
        confidence: f32,
        cache: Option<PathBuf>,
        refresh: bool,
    },
    Remote {
        page: Page,
        regions: Vec<Ticket>,
        mode: Workflow,
        config: Remote,
    },
    Save(Project, PathBuf),
    Export(Page, PathBuf, f32),
    Preview(Page, f32),
}
pub struct Loaded {
    pub id: u64,
    pub image: Arc<plico_renderer::image::RasterImage>,
    pub thumbnail: Vec<u8>,
}
#[derive(Clone)]
pub struct SourceSnapshot {
    pub ticket: Ticket,
    pub source: String,
}
pub enum Event {
    DetectorLoaded(ModelSpec),
    ModelsLoaded {
        detector: ModelSpec,
        ocr: OcrSpec,
    },
    ModelLoadFailed {
        error: String,
        attempted_save: bool,
    },
    /// A background history write must never fail or finish the foreground job.
    HistorySaved(Result<(), String>),
    ProvidersSaved(crate::settings::Providers),
    ApiUsage {
        usage: Option<serde_json::Value>,
        failed: bool,
    },
    Opened {
        project: Project,
        recent: crate::settings::Recent,
        first: Loaded,
    },
    Saved(PathBuf),
    Loaded(Loaded),
    Thumbnail {
        epoch: usize,
        page: u64,
        bytes: Option<Vec<u8>>,
    },
    Detected {
        page: u64,
        regions: Vec<manga_inference::Detection>,
        cached: bool,
    },
    Source(Ticket, String),
    SourceDirection(Ticket, WritingDirection),
    Translations(Vec<SourceSnapshot>, Vec<(Ticket, String)>),
    Preview {
        page: u64,
        regions: Vec<(u64, u64)>,
        size: f32,
        scene: Arc<plico_renderer::Scene>,
        failures: Vec<manga_typeset::RegionFailure>,
    },
    Message(String),
    Failed(String),
    Done,
}
#[derive(Default)]
struct WorkerState {
    detector: Option<LoadedModel>,
    detection_cache: Option<DetectionCache>,
    ocr: Option<LoadedOcr>,
    compositor: Option<manga_typeset::Compositor>,
}
impl WorkerState {
    fn compositor(&mut self) -> Result<&mut manga_typeset::Compositor, String> {
        if self.compositor.is_none() {
            self.compositor =
                Some(manga_typeset::Compositor::new().map_err(|error| error.to_string())?);
        }
        Ok(self.compositor.as_mut().unwrap())
    }
}
type ThumbnailBatch = (u64, Vec<(u64, PathBuf)>);

pub struct Worker {
    jobs: background::Worker<(u64, Job), (u64, Event)>,
    thumbnails: background::Worker<ThumbnailBatch, (u64, Event)>,
}
impl Worker {
    pub fn new() -> Self {
        let jobs = background::Worker::new(WorkerState::default, |state, (tag, job), context| {
            let auxiliary = matches!(&job, Job::SaveHistory { .. });
            let current = || context.is_current();
            let emit = |event| {
                if matches!(&event, Event::ApiUsage { .. }) {
                    context.emit_always((tag, event))
                } else {
                    context.emit((tag, event))
                }
            };
            if let Err(error) = execute(job, state, &current, &emit) {
                emit(Event::Failed(error));
            }
            if !auxiliary {
                context.emit_latest((tag, Event::Done));
            }
        });
        let thumbnails = background::Worker::new(
            || (),
            |_, (tag, pages): (u64, Vec<(u64, PathBuf)>), context| {
                for (page, path) in pages {
                    if !context.is_current() {
                        break;
                    }
                    let bytes = image::open(path)
                        .ok()
                        .and_then(|image| png(&image.thumbnail(140, 180)).ok());
                    context.emit((
                        tag,
                        Event::Thumbnail {
                            epoch: context.generation(),
                            page,
                            bytes,
                        },
                    ));
                }
            },
        );
        Self { jobs, thumbnails }
    }
    pub fn send(&self, job: Job) {
        self.send_tagged(0, job);
    }
    pub fn send_tagged(&self, tag: u64, job: Job) {
        if matches!(&job, Job::SaveHistory { .. }) {
            let _ = self.jobs.send_background((tag, job));
        } else {
            let _ = self.jobs.send_latest((tag, job));
        }
    }
    pub fn service(&self, job: Job) {
        let _ = self.jobs.send_background((0, job));
    }
    pub fn cancel(&self) {
        self.jobs.cancel();
    }
    pub fn thumbnails(&self, pages: &[Page]) {
        self.thumbnails_tagged(0, pages);
    }
    pub fn thumbnails_tagged(&self, tag: u64, pages: &[Page]) {
        let _ = self.thumbnails.send_latest((
            tag,
            pages
                .iter()
                .skip(1)
                .map(|p| (p.id, p.path.clone()))
                .collect(),
        ));
    }
    /// Replace the thumbnail decode window; unlike legacy eager loading, include
    /// every supplied page and do not implicitly skip the first one.
    pub fn thumbnail_window_tagged<'a>(&self, tag: u64, pages: impl IntoIterator<Item = &'a Page>) {
        let _ = self.thumbnails.send_latest((
            tag,
            pages
                .into_iter()
                .map(|page| (page.id, page.path.clone()))
                .collect(),
        ));
    }
    pub fn thumbnail_generation(&self) -> usize {
        self.thumbnails.generation()
    }
    pub fn poll(&self) -> Vec<Event> {
        self.poll_tagged()
            .into_iter()
            .map(|(_, event)| event)
            .collect()
    }
    pub fn poll_tagged(&self) -> Vec<(u64, Event)> {
        let mut events: Vec<_> = self.jobs.drain().collect();
        events.extend(self.thumbnails.drain());
        events
    }
    pub fn pending(&self) -> bool {
        self.jobs.pending() || self.thumbnails.pending()
    }
    pub fn wake(&self, wake: Wake) {
        self.jobs.set_wake_callback(wake.clone());
        self.thumbnails.set_wake_callback(wake);
    }
}
fn png(image: &image::DynamicImage) -> Result<Vec<u8>, String> {
    let mut output = Cursor::new(Vec::new());
    image
        .write_to(&mut output, image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(output.into_inner())
}
fn load(page: &Page) -> Result<Loaded, String> {
    let image = image::open(&page.path)
        .map_err(|error| format!("无法读取 {}：{error}", page.path.display()))?;
    let thumbnail = png(&image.thumbnail(140, 180))?;
    Ok(Loaded {
        id: page.id,
        image: Arc::new(plico_renderer::image::RasterImage::from_rgba(
            image.to_rgba8(),
        )),
        thumbnail,
    })
}

fn compare_page_names(left: &str, right: &str) -> std::cmp::Ordering {
    // Compare digit runs by their numeric magnitude without parsing them into
    // a bounded integer. Use the original names to break ties.
    fn leading_run(name: &[u8]) -> (&[u8], &[u8]) {
        let digits = name[0].is_ascii_digit();
        name.split_at(
            name.iter()
                .position(|byte| byte.is_ascii_digit() != digits)
                .unwrap_or(name.len()),
        )
    }
    let (mut a, mut b) = (left.as_bytes(), right.as_bytes());
    while !a.is_empty() && !b.is_empty() {
        let (x, rest_a) = leading_run(a);
        let (y, rest_b) = leading_run(b);
        let order = if x[0].is_ascii_digit() && y[0].is_ascii_digit() {
            let strip_zeros = |run: &[u8]| {
                run.iter()
                    .position(|&byte| byte != b'0')
                    .unwrap_or(run.len())
            };
            let x = &x[strip_zeros(x)..];
            let y = &y[strip_zeros(y)..];
            x.len().cmp(&y.len()).then_with(|| x.cmp(y))
        } else {
            x.iter()
                .map(u8::to_ascii_lowercase)
                .cmp(y.iter().map(u8::to_ascii_lowercase))
        };
        if !order.is_eq() {
            return order;
        }
        (a, b) = (rest_a, rest_b);
    }
    a.len().cmp(&b.len()).then_with(|| left.cmp(right))
}

fn has_extension(path: &std::path::Path, extension: &str) -> bool {
    path.extension()
        .is_some_and(|value| value.eq_ignore_ascii_case(extension))
}

fn open(path: PathBuf, current: &impl Fn() -> bool, emit: &impl Fn(Event)) -> Result<(), String> {
    let path = dunce::canonicalize(&path)
        .map_err(|error| format!("无法打开 {}：{error}", path.display()))?;
    let kind = if path.is_dir() {
        crate::settings::RecentKind::Folder
    } else if has_extension(&path, "manga") {
        crate::settings::RecentKind::Project
    } else {
        crate::settings::RecentKind::Image
    };
    let project = if kind == crate::settings::RecentKind::Project {
        Project::load(&path).map_err(|error| format!("{}：{error}", path.display()))?
    } else {
        let paths = if path.is_dir() {
            let mut files = std::fs::read_dir(&path)
                .map_err(|error| format!("无法读取 {}：{error}", path.display()))?
                .map(|entry| entry.map(|entry| entry.path()))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|error| format!("无法读取 {}：{error}", path.display()))?;
            files.retain(|file| {
                file.is_file()
                    && ["png", "jpg", "jpeg", "webp", "gif"]
                        .iter()
                        .any(|extension| has_extension(file, extension))
            });
            files.sort_by(|left, right| {
                compare_page_names(
                    &left.file_name().unwrap_or_default().to_string_lossy(),
                    &right.file_name().unwrap_or_default().to_string_lossy(),
                )
                .then_with(|| left.cmp(right))
            });
            files
        } else {
            vec![path.clone()]
        };
        let mut project = Project::default();
        for path in paths {
            if !current() {
                return Ok(());
            }
            let (width, height) = image::image_dimensions(&path)
                .map_err(|error| format!("无法读取 {}：{error}", path.display()))?;
            let id = project.id();
            project.pages.push(Page {
                id,
                path,
                width,
                height,
                regions: vec![],
            });
        }
        project
    };
    let first = project.pages.first().ok_or("没有找到支持的图片")?;
    let first = load(first)?;
    if current() {
        emit(Event::Opened {
            project,
            recent: crate::settings::Recent { path, kind },
            first,
        });
    }
    Ok(())
}
fn crop_rgb(rgb: &image::RgbImage, rect: manga_core::Rect) -> Result<image::RgbImage, String> {
    let rect = rect.clamped(rgb.width(), rgb.height()).ok_or("标框无效")?;
    let [x1, y1, x2, y2] = rect.0;
    let padding = ((x2 - x1).max(y2 - y1) * 0.03).max(3.);
    let left = (x1 - padding).max(0.).floor() as u32;
    let top = (y1 - padding).max(0.).floor() as u32;
    let right = (x2 + padding).min(rgb.width() as f32).ceil() as u32;
    let bottom = (y2 + padding).min(rgb.height() as f32).ceil() as u32;
    Ok(image::imageops::crop_imm(rgb, left, top, right - left, bottom - top).to_image())
}
fn remote_call<T>(
    call: impl FnOnce() -> Result<T, manga_ai::Error>,
    usage: impl Fn(&T) -> &serde_json::Value,
    emit: &impl Fn(Event),
) -> Result<T, String> {
    match call() {
        Ok(result) => {
            emit(Event::ApiUsage {
                usage: Some(usage(&result).clone()),
                failed: false,
            });
            Ok(result)
        }
        Err(error) => {
            emit(Event::ApiUsage {
                usage: None,
                failed: true,
            });
            Err(error.to_string())
        }
    }
}
fn require_asset(path: &std::path::Path, name: &str) -> Result<(), String> {
    if path.is_file() {
        Ok(())
    } else {
        Err(format!("找不到{name}文件：{}", path.display()))
    }
}

fn load_detector(spec: &ModelSpec, emit: &impl Fn(Event)) -> Result<LoadedModel, String> {
    require_asset(&spec.model, "检测模型")?;
    if let Some(library) = &spec.library {
        require_asset(library, " ONNX Runtime")?;
    }
    emit(Event::Message("正在加载检测模型…".into()));
    let detector = manga_inference::Detector::load(&spec.model, spec.library.as_deref())
        .map_err(|error| format!("检测模型加载失败（{}）：{error}", spec.model.display()))?;
    Ok(LoadedModel {
        fingerprint: detection_cache::file_hash(&spec.model).ok(),
        spec: spec.clone(),
        detector,
    })
}

fn check_ocr_assets(spec: &OcrSpec) -> Result<(), String> {
    require_asset(&spec.model, " OCR 模型")?;
    require_asset(&spec.vocab, " OCR 词表")?;
    if let Some(library) = &spec.library {
        require_asset(library, " ONNX Runtime")?;
    }
    Ok(())
}

fn load_ocr(spec: &OcrSpec, emit: &impl Fn(Event)) -> Result<LoadedOcr, String> {
    emit(Event::Message("正在加载 OCR 模型…".into()));
    let ocr = manga_inference::Ocr::load(&spec.model, &spec.vocab, spec.library.as_deref())
        .map_err(|error| format!("OCR 模型加载失败（{}）：{error}", spec.model.display()))?;
    Ok(LoadedOcr {
        spec: spec.clone(),
        ocr,
    })
}

fn execute(
    job: Job,
    state: &mut WorkerState,
    current: &impl Fn() -> bool,
    emit: &impl Fn(Event),
) -> Result<(), String> {
    let detector = &mut state.detector;
    match job {
        Job::LoadDetector(spec) => {
            if detector.as_ref().is_none_or(|loaded| loaded.spec != spec) {
                match load_detector(&spec, emit) {
                    Ok(loaded) if current() => *detector = Some(loaded),
                    Ok(_) => return Ok(()),
                    Err(error) => {
                        emit(Event::ModelLoadFailed {
                            error,
                            attempted_save: false,
                        });
                        return Ok(());
                    }
                }
            }
            emit(Event::DetectorLoaded(spec));
            Ok(())
        }
        Job::LoadModels {
            detector: spec,
            ocr,
            save_to,
        } => {
            // Validate both replacements before touching the active sessions or settings.
            let result = (|| {
                require_asset(&spec.model, "检测模型")?;
                check_ocr_assets(&ocr)?;
                let replacement = load_detector(&spec, emit)?;
                if !current() {
                    return Ok(());
                }
                let next_ocr = load_ocr(&ocr, emit)?;
                if !current() {
                    return Ok(());
                }
                let mut settings =
                    crate::settings::Settings::load(&save_to).map_err(|error| error.to_string())?;
                settings.model = spec.model.clone();
                settings.library = spec.library.clone();
                settings.ocr_model = ocr.model.clone();
                settings.ocr_vocab = ocr.vocab.clone();
                settings.save(&save_to).map_err(|error| error.to_string())?;
                *detector = Some(replacement);
                state.ocr = Some(next_ocr);
                emit(Event::ModelsLoaded {
                    detector: spec,
                    ocr,
                });
                Ok::<(), String>(())
            })();
            if let Err(error) = result {
                emit(Event::ModelLoadFailed {
                    error,
                    attempted_save: true,
                });
            }
            Ok(())
        }
        Job::SaveHistory { path, history } => {
            emit(Event::HistorySaved(
                history.save(&path).map_err(|e| e.to_string()),
            ));
            Ok(())
        }
        Job::SaveProviders { path, providers } => {
            providers.save(&path).map_err(|error| error.to_string())?;
            emit(Event::ProvidersSaved(providers));
            Ok(())
        }
        Job::Open(path) => open(path, current, emit),
        Job::Load(page) => {
            emit(Event::Loaded(load(&page)?));
            Ok(())
        }
        Job::Detect {
            page,
            model,
            library,
            confidence,
            cache,
            refresh,
        } => {
            emit(Event::Message("正在检测文本区域…".into()));
            let spec = ModelSpec { model, library };
            let Some(loaded) = detector.as_mut().filter(|loaded| loaded.spec == spec) else {
                return Err("请先加载选定的检测模型".into());
            };
            if let Some(path) = &cache
                && state
                    .detection_cache
                    .as_ref()
                    .is_none_or(|db| db.path != *path)
            {
                state.detection_cache = DetectionCache::open(path);
            }
            let db = state
                .detection_cache
                .as_mut()
                .filter(|db| cache.as_ref() == Some(&db.path));
            let bytes = std::fs::read(&page.path).map_err(|e| e.to_string())?;
            let nms = 0.65;
            let key = loaded
                .fingerprint
                .filter(|_| db.is_some())
                .map(|model| detection_cache::detection_key(&bytes, model, confidence, nms));
            if !refresh
                && let Some(regions) = db
                    .as_ref()
                    .zip(key.as_ref())
                    .and_then(|(db, key)| db.get(key))
            {
                emit(Event::Detected {
                    page: page.id,
                    regions,
                    cached: true,
                });
                return Ok(());
            }
            let image = image::load_from_memory(&bytes)
                .map_err(|e| e.to_string())?
                .to_rgb8();
            let regions = loaded
                .detector
                .detect(&image, confidence, nms)
                .map_err(|e| e.to_string())?;
            if current() {
                if let Some((db, key)) = db.zip(key.as_ref()) {
                    db.put(key, &regions);
                }
                emit(Event::Detected {
                    page: page.id,
                    regions,
                    cached: false,
                });
            }
            Ok(())
        }
        Job::Remote {
            mut page,
            regions,
            mode,
            config,
        } => {
            let needs_ocr = matches!(mode, Workflow::OcrOnly | Workflow::OcrThenTranslate);
            if needs_ocr
                && state
                    .ocr
                    .as_ref()
                    .is_none_or(|loaded| loaded.spec != config.ocr)
            {
                match check_ocr_assets(&config.ocr).and_then(|()| load_ocr(&config.ocr, emit)) {
                    Ok(loaded) if current() => state.ocr = Some(loaded),
                    Ok(_) => return Ok(()),
                    Err(error) => {
                        emit(Event::ModelLoadFailed {
                            error,
                            attempted_save: false,
                        });
                        return Ok(());
                    }
                }
            }
            let deepseek = config
                .api
                .as_ref()
                .is_some_and(|api| manga_ai::is_deepseek_endpoint(&api.base_url));
            let mut client = if mode == Workflow::OcrOnly {
                None
            } else {
                let api = config.api.ok_or("请先配置翻译服务商。")?;
                Some(manga_ai::Client::new(api).map_err(|error| error.to_string())?)
            };
            if mode == Workflow::ImageToTranslation {
                let rgb = image::open(&page.path)
                    .map_err(|e| e.to_string())?
                    .to_rgb8();
                let context = config
                    .page_context
                    .then(|| image::imageops::thumbnail(&rgb, 1280, 1280));
                for batch in regions.chunks(if deepseek { 16 } else { 4 }) {
                    if !current() {
                        return Ok(());
                    }
                    let targets = batch
                        .iter()
                        .map(|ticket| {
                            let region = page
                                .regions
                                .iter()
                                .find(|r| r.id == ticket.region)
                                .ok_or("区域已移除")?;
                            Ok(manga_ai::ImageUnit {
                                id: region.id,
                                image: crop_rgb(&rgb, region.rect)?,
                            })
                        })
                        .collect::<Result<Vec<_>, String>>()?;
                    emit(Event::Message(format!(
                        "正在直接翻译 {} 个区域图片（无需 OCR）…",
                        targets.len()
                    )));
                    let result = remote_call(
                        || {
                            client
                                .as_mut()
                                .expect("non-OCR workflow has a client")
                                .translate_images(&targets, context.as_ref())
                        },
                        |r| &r.usage,
                        emit,
                    )?;
                    let entries = result
                        .translations
                        .into_iter()
                        .map(|t| {
                            let ticket = *batch
                                .iter()
                                .find(|ticket| ticket.region == t.id)
                                .expect("validated target ID");
                            if let Some(source) = t.source {
                                let image = &targets
                                    .iter()
                                    .find(|target| target.id == t.id)
                                    .expect("validated target ID")
                                    .image;
                                let direction = manga_inference::speech_direction(image);
                                emit(Event::Source(ticket, source));
                                emit(Event::SourceDirection(
                                    ticket,
                                    if direction.is_auto() {
                                        t.source_direction
                                    } else {
                                        direction
                                    },
                                ));
                            }
                            (ticket, t.text)
                        })
                        .collect();
                    emit(Event::Translations(vec![], entries));
                }
                return Ok(());
            }
            let rgb = needs_ocr
                .then(|| image::open(&page.path).map(|image| image.to_rgb8()))
                .transpose()
                .map_err(|error| error.to_string())?;
            for (index, ticket) in regions.iter().enumerate() {
                if !current() {
                    return Ok(());
                }
                let region = page
                    .regions
                    .iter()
                    .find(|r| r.id == ticket.region)
                    .ok_or("区域已被移除")?;
                if mode == Workflow::TextToTranslation {
                    continue;
                }
                emit(Event::Message(format!(
                    "正在识别区域 {} / {}",
                    index + 1,
                    regions.len()
                )));

                let image = crop_rgb(
                    rgb.as_ref().expect("OCR workflow loaded a page"),
                    region.rect,
                )?;
                let text = state
                    .ocr
                    .as_ref()
                    .expect("OCR workflow loaded a model")
                    .ocr
                    .recognize(&image)
                    .map_err(|error| error.to_string())?;
                emit(Event::Source(*ticket, text.clone()));
                emit(Event::SourceDirection(
                    *ticket,
                    manga_inference::speech_direction(&image),
                ));
                page.regions
                    .iter_mut()
                    .find(|r| r.id == ticket.region)
                    .unwrap()
                    .source = text;
            }
            if !current() {
                return Ok(());
            }
            if mode == Workflow::OcrOnly {
                emit(Event::Message("本地识别完成。".into()));
                return Ok(());
            }
            if matches!(
                mode,
                Workflow::TextToTranslation | Workflow::OcrThenTranslate
            ) {
                let targets = regions
                    .iter()
                    .map(|ticket| {
                        let region = page
                            .regions
                            .iter()
                            .find(|r| r.id == ticket.region)
                            .ok_or("区域已被移除")?;
                        Ok(manga_ai::TranslationUnit {
                            id: region.id,
                            source: region.source.clone(),
                        })
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                let context = page
                    .regions
                    .iter()
                    .filter(|r| !r.source.trim().is_empty())
                    .take(256)
                    .map(|r| manga_ai::TranslationUnit {
                        id: r.id,
                        source: r.source.clone(),
                    })
                    .collect::<Vec<_>>();
                let sources: Vec<SourceSnapshot> = page
                    .regions
                    .iter()
                    .filter(|r| !r.source.trim().is_empty())
                    .take(256)
                    .map(|r| SourceSnapshot {
                        ticket: Ticket {
                            page: page.id,
                            region: r.id,
                            revision: r.revision,
                        },
                        source: r.source.clone(),
                    })
                    .collect();
                emit(Event::Message("结合已识别的同页原文翻译…".into()));
                for batch in targets.chunks(64) {
                    if !current() {
                        return Ok(());
                    }
                    let result = remote_call(
                        || {
                            client
                                .as_mut()
                                .expect("translation workflow has a client")
                                .translate_page(batch, &context)
                        },
                        |r| &r.usage,
                        emit,
                    )?;
                    let entries = result
                        .translations
                        .into_iter()
                        .map(|translation| {
                            let ticket = *regions
                                .iter()
                                .find(|ticket| ticket.region == translation.id)
                                .expect("validated target ID");
                            (ticket, translation.text)
                        })
                        .collect();
                    emit(Event::Translations(sources.clone(), entries));
                }
            }
            Ok(())
        }
        Job::Save(project, path) => {
            if !has_extension(&path, "manga") {
                return Err("请使用 .manga 扩展名保存工程".into());
            }
            if !current() {
                return Ok(());
            }
            project.save_snapshot(&path).map_err(|e| e.to_string())?;
            emit(Event::Saved(path));
            Ok(())
        }
        Job::Preview(page, size) => {
            let overlay =
                manga_typeset::preview_overlay([page.width, page.height], &page.regions, size)
                    .map_err(|e| e.to_string())?;
            emit(Event::Preview {
                page: page.id,
                regions: page.regions.iter().map(|r| (r.id, r.revision)).collect(),
                size,
                scene: Arc::new(overlay.scene),
                failures: overlay.failures,
            });
            Ok(())
        }
        Job::Export(page, path, size) => {
            let pixels = state
                .compositor()?
                .compose(&page.path, &page.regions, size)
                .map_err(|e| e.to_string())?;
            if !current() {
                return Ok(());
            }
            pixels.save(&path).map_err(|e| e.to_string())?;
            emit(Event::Message(format!("图片已导出：{}", path.display())));
            Ok(())
        }
    }
}

impl Default for Worker {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use manga_ai::Protocol;
    use manga_core::{Origin, Rect, Region};
    use serde_json::{Value, json};
    use std::{
        io::{Read, Write},
        net::TcpListener,
        time::Duration,
    };

    fn request(socket: &mut std::net::TcpStream) -> (String, Value) {
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut bytes = Vec::new();
        let mut chunk = [0_u8; 8192];
        let header_end;
        loop {
            let read = socket.read(&mut chunk).unwrap();
            assert!(read > 0, "connection closed before request headers");
            bytes.extend_from_slice(&chunk[..read]);
            if let Some(position) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                header_end = position + 4;
                break;
            }
        }
        let headers = String::from_utf8_lossy(&bytes[..header_end]);
        let length = headers
            .lines()
            .find_map(|line| {
                line.to_ascii_lowercase()
                    .strip_prefix("content-length: ")
                    .and_then(|value| value.parse::<usize>().ok())
            })
            .unwrap();
        while bytes.len() < header_end + length {
            let read = socket.read(&mut chunk).unwrap();
            assert!(read > 0, "connection closed before request body");
            bytes.extend_from_slice(&chunk[..read]);
        }
        (
            String::from_utf8_lossy(&bytes[..header_end]).to_lowercase(),
            serde_json::from_slice(&bytes[header_end..header_end + length]).unwrap(),
        )
    }

    fn respond(socket: &mut std::net::TcpStream, protocol: Protocol, text: &str) {
        let body = match protocol {
            Protocol::OpenAi => json!({
                "choices": [{"finish_reason":"stop","message":{"content":text}}],
                "usage": {"prompt_tokens":10,"completion_tokens":3}
            }),
            Protocol::Anthropic => json!({
                "stop_reason":"end_turn",
                "content":[
                    {"type":"thinking","thinking":"Ignore this block"},
                    {"type":"text","text":"```json\n"},
                    {"type":"text","text":text},
                    {"type":"text","text":"\n```"}
                ],
                "usage": {"input_tokens":10,"output_tokens":3}
            }),
        }
        .to_string();
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
        .unwrap();
    }

    #[test]
    fn rejects_redirects_and_redacts_echoed_credentials() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let (headers, _) = request(&mut socket);
            assert!(headers.contains("x-api-key: test-key"));
            let body = r#"{"error":{"message":"invalid test-key hidden-project"}}"#;
            write!(socket,
                "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{address}/redirect\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ).unwrap();
        });
        let client = manga_ai::Client::new(manga_ai::Config {
            protocol: Protocol::Anthropic,
            base_url: format!("http://{address}"),
            key: zeroize::Zeroizing::new("test-key".into()),
            text_model: "text".into(),
            headers: vec![manga_ai::CustomHeader {
                name: "X-Project".into(),
                value: zeroize::Zeroizing::new("hidden-project".into()),
            }],
            vision_model: "vision".into(),
        })
        .unwrap();
        let error = client.translate("test").unwrap_err();
        server.join().unwrap();
        assert!(matches!(
            error,
            manga_ai::Error::Response { status: 307, .. }
        ));
        assert!(error.to_string().contains("[REDACTED]"));
        assert!(!error.to_string().contains("test-key"));
        assert!(!error.to_string().contains("hidden-project"));
    }

    #[test]
    fn text_translation_batches_sources_with_page_context() {
        check_text_batch(Protocol::OpenAi);
    }

    #[test]
    fn anthropic_messages_maps_text_blocks_back_to_regions() {
        check_text_batch(Protocol::Anthropic);
    }

    fn check_text_batch(protocol: Protocol) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let received = request(&mut socket);
            respond(
                &mut socket,
                protocol,
                r#"{"translations":[{"id":"2","translation":"谢谢医生"},{"id":"3","translation":"手术成功了"}]}"#,
            );
            received
        });

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("page.png");
        image::RgbImage::from_pixel(120, 120, image::Rgb([255; 3]))
            .save(&path)
            .unwrap();
        let mut first = Region::new(2, Rect([5., 5., 50., 80.]), Origin::Detected, None);
        first.source = "先生、\nありがとう".into();
        let mut second = Region::new(3, Rect([60., 5., 110., 80.]), Origin::Detected, None);
        second.source = "手術は成功した".into();
        let page = Page {
            id: 1,
            path,
            width: 120,
            height: 120,
            regions: vec![first, second],
        };
        let regions = vec![
            Ticket {
                page: 1,
                region: 2,
                revision: 0,
            },
            Ticket {
                page: 1,
                region: 3,
                revision: 0,
            },
        ];
        let events = std::cell::RefCell::new(Vec::new());
        execute(
            Job::Remote {
                page,
                regions,
                mode: Workflow::TextToTranslation,
                config: Remote {
                    api: Some(manga_ai::Config {
                        protocol,
                        key: zeroize::Zeroizing::new("test-key".into()),
                        base_url: format!("http://{address}/v1"),
                        headers: vec![manga_ai::CustomHeader {
                            name: "X-Project".into(),
                            value: zeroize::Zeroizing::new("test-project".into()),
                        }],
                        vision_model: "vision-test".into(),
                        text_model: "text-test".into(),
                    }),
                    page_context: false,
                    ocr: OcrSpec {
                        model: "unused.onnx".into(),
                        vocab: "unused.json".into(),
                        library: None,
                    },
                },
            },
            &mut WorkerState::default(),
            &|| true,
            &|event| events.borrow_mut().push(event),
        )
        .unwrap();

        let events = events.into_inner();
        let (headers, request) = server.join().unwrap();
        assert_eq!(request["model"], "text-test");
        assert_eq!(request["max_tokens"], 8192);
        assert_eq!(request["stream"], false);
        assert!(request.get("thinking").is_none());
        assert!(request.get("reasoning").is_none());
        assert!(request.get("response_format").is_none());
        assert!(headers.contains("x-project: test-project"));
        let prompt = match protocol {
            Protocol::OpenAi => {
                assert!(headers.starts_with("post /v1/chat/completions "));
                assert!(headers.contains("authorization: bearer test-key\r\n"));
                assert!(!headers.contains("x-api-key:"));
                assert_eq!(request["messages"][0]["role"], "system");
                &request["messages"][1]["content"]
            }
            Protocol::Anthropic => {
                assert!(headers.starts_with("post /v1/messages "));
                assert!(headers.contains("x-api-key: test-key\r\n"));
                assert!(headers.contains("anthropic-version: 2023-06-01\r\n"));
                assert!(!headers.contains("authorization:"));
                assert!(request["system"].is_string());
                assert_eq!(request["messages"].as_array().unwrap().len(), 1);
                assert_eq!(request["messages"][0]["role"], "user");
                let content = request["messages"][0]["content"].as_array().unwrap();
                assert_eq!(content.len(), 1);
                assert_eq!(content[0]["type"], "text");
                &content[0]["text"]
            }
        }
        .as_str()
        .unwrap();
        assert!(events.iter().any(|e| matches!(
            e,
            Event::ApiUsage {
                usage: Some(_),
                failed: false
            }
        )));
        assert!(prompt.contains("page_context_unordered"));
        assert!(prompt.contains("先生、ありがとう"));
        assert!(prompt.contains("手術は成功した"));

        let translated = events.iter().find_map(|event| match event {
            Event::Translations(sources, entries) => Some((sources, entries)),
            _ => None,
        });
        let (snapshots, entries) = translated.expect("validated translation event");
        assert_eq!(snapshots.len(), 2);
        assert_eq!(entries.len(), 2);
        assert!(
            entries
                .iter()
                .any(|(ticket, text)| { ticket.region == 2 && text == "谢谢医生" })
        );
        assert!(
            entries
                .iter()
                .any(|(ticket, text)| { ticket.region == 3 && text == "手术成功了" })
        );
    }
}
