mod dialogs;
use dialogs::Picker;
mod icons;
mod pages;
mod reader_ui;
pub use manga_service::settings;
mod usage;
use manga_core::{Origin, Page, Project, Rect, Region, Status, Workflow};
use manga_service::worker;
use plico::{ImageAsset, TextBuffer};
use plico_renderer::image::RasterImage;
use plico_renderer::image_canvas::{
    CanvasEvent, CanvasRegion, CanvasTool, ImageCanvas, ImageCanvasState,
};
use plico_tree::prelude::*;
use plico_ui::nova::{self, TextRole};

use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};
use worker::{Event, Job, Worker};

const THUMBNAIL_WINDOW_LIMIT: usize = 63;

#[derive(
    Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, plico::Route,
)]
#[serde(rename_all = "snake_case")]
pub enum Screen {
    #[default]
    #[route(label = "首页")]
    Home,
    #[route(label = "工作台")]
    Reader,
    #[route(label = "设置")]
    Settings,
}
enum OpenRequest {
    Path(PathBuf),
    Picker { folder: bool },
}

#[derive(Default)]
struct ModelForm {
    detector: String,
    ocr: String,
    vocab: String,
    runtime: String,
}

pub struct Workspace {
    pub project: Project,
    project_path: Option<PathBuf>,
    project_revision: u64,
    saved_revision: u64,
    saving_revision: Option<u64>,
    pending_open: Option<OpenRequest>,
    opening_revision: Option<u64>,
    open_error: Option<String>,
    open_confirmation: bool,
    picker: Option<(Picker, Option<dialogs::Reply>)>,
    worker: Worker,
    page: usize,
    selected: Option<u64>,
    editing: bool,
    pages_collapsed: bool,
    busy: bool,
    message: String,
    canvas_state: ImageCanvasState,
    canvas_widget: Rc<RefCell<ImageCanvas>>,
    last_canvas_scale: f64,
    original: Option<(u64, Arc<RasterImage>)>,
    thumbs: HashMap<u64, ImageAsset>,
    thumbnail_window: std::ops::Range<usize>,
    thumbnail_failures: std::collections::HashSet<u64>,
    preview: Option<Arc<plico_renderer::Scene>>,
    preview_message: Option<String>,
    pub model: String,
    library_input: String,
    loaded_model: Option<worker::ModelSpec>,
    model_loading: bool,
    model_error: Option<String>,
    models_blocked: bool,
    model_form: ModelForm,
    ocr_model: String,
    ocr_vocab: String,
    paths: Option<settings::AppPaths>,
    open_path: String,
    router: plico::Router<Screen>,
    history: settings::History,
    key_status: String,
    usage: usage::UsageTotals,
    key: TextBuffer,
    source: String,
    translation: String,
    font_size: f64,
    auto_detect: bool,
    auto_ocr: bool,
    auto_load_model: bool,
    pending_detection: Option<(u64, bool)>,
    auto_detected_pages: std::collections::HashSet<u64>,
    pending_fill: bool,
}
impl Workspace {
    pub fn new(model: PathBuf, library: Option<PathBuf>) -> Self {
        let key = TextBuffer::secret();
        if let Some(value) = settings::environment_key() {
            key.set(value);
        }
        Self::with_key(model, library, key)
    }

    fn with_key(model: PathBuf, library: Option<PathBuf>, key: TextBuffer) -> Self {
        let canvas_state = ImageCanvasState::default();
        let mut app = Self {
            project: Project::default(),
            project_path: None,
            project_revision: 0,
            saved_revision: 0,
            saving_revision: None,
            pending_open: None,
            opening_revision: None,
            open_error: None,
            open_confirmation: false,
            picker: None,
            worker: Worker::new(),
            page: 0,
            selected: None,
            editing: true,
            pages_collapsed: false,
            busy: false,
            message: "就绪".into(),
            canvas_widget: Rc::new(RefCell::new(ImageCanvas::new(canvas_state.clone()))),
            canvas_state,
            last_canvas_scale: 0.,
            original: None,
            thumbs: HashMap::new(),
            thumbnail_window: 0..0,
            thumbnail_failures: Default::default(),
            preview: None,
            preview_message: None,
            model: model.to_string_lossy().into_owned(),
            library_input: library
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
            loaded_model: None,
            model_loading: false,
            model_error: None,
            models_blocked: false,
            model_form: ModelForm::default(),
            ocr_model: "models/ocr.onnx".into(),
            ocr_vocab: "models/ocr-vocab.json".into(),
            paths: None,
            open_path: String::new(),
            router: Default::default(),
            history: Default::default(),
            key_status: "密钥以明文保存在本机的 credentials.json。".into(),
            usage: Default::default(),
            key,
            source: String::new(),
            translation: String::new(),
            font_size: 28.,
            auto_detect: true,
            auto_ocr: true,
            auto_load_model: false,
            pending_detection: None,
            auto_detected_pages: Default::default(),
            pending_fill: false,
        };
        app.refresh_model_form();
        app
    }
    /// Construct the desktop application with user-wide settings. `new` stays
    /// isolated for embedded hosts and deterministic tests.
    pub fn configured(model: Option<PathBuf>, library: Option<PathBuf>) -> Self {
        let paths = settings::AppPaths::discover();
        let loaded = paths.as_ref().map(|p| settings::Settings::load(&p.config));
        let (config, warning) = match loaded {
            Some(Ok(config)) => (config, None),
            Some(Err(error)) => (settings::Settings::default(), Some(error.to_string())),
            None => (
                settings::Settings::default(),
                Some("找不到应用配置目录".into()),
            ),
        };
        let model = model
            .map(settings::resolve_asset)
            .unwrap_or_else(|| settings::installed_asset(&config.model, "models/text.onnx"));
        let library = library.map(settings::resolve_asset).or_else(|| {
            if std::env::var_os("ORT_DYLIB_PATH").is_some() {
                return None;
            }
            let configured = config.library.as_ref().map(settings::resolve_asset);
            configured
                .clone()
                .filter(|path| path.is_file())
                .or_else(settings::default_ort_library)
                .or(configured)
        });
        let mut app = Self::new(model, library);
        app.font_size = config.font_size;
        let (mut ocr_model, mut ocr_vocab) = (
            settings::resolve_asset(&config.ocr_model),
            settings::resolve_asset(&config.ocr_vocab),
        );
        if !ocr_model.is_file() || !ocr_vocab.is_file() {
            let bundled_model = settings::resolve_asset("models/ocr.onnx");
            let bundled_vocab = settings::resolve_asset("models/ocr-vocab.json");
            if bundled_model.is_file() && bundled_vocab.is_file() {
                (ocr_model, ocr_vocab) = (bundled_model, bundled_vocab);
            }
        }
        app.ocr_model = ocr_model.to_string_lossy().into_owned();
        app.ocr_vocab = ocr_vocab.to_string_lossy().into_owned();
        app.refresh_model_form();
        if let Some(paths) = &paths {
            match settings::History::load(&paths.data.join("history.json")) {
                Ok(history) => app.history = history,
                Err(error) => app.message = error.to_string(),
            }
        }
        app.paths = paths;
        app.auto_load_model = true;
        if let Some(warning) = warning {
            app.message = warning;
        }
        if app.key.is_empty()
            && let Some(paths) = &app.paths
        {
            match settings::load_deepseek_key(&paths.credentials_file()) {
                Ok(Some(key)) => {
                    app.key.set(key);
                    app.key_status = "已加载本地密钥。".into();
                }
                Ok(None) => {}
                Err(error) => app.key_status = error.to_string(),
            }
        }
        app
    }
    fn model_spec(&self) -> worker::ModelSpec {
        let library = (!self.library_input.trim().is_empty())
            .then(|| PathBuf::from(self.library_input.trim()));
        worker::ModelSpec {
            model: self.model.trim().into(),
            library,
        }
    }
    fn model_ready(&self) -> bool {
        self.loaded_model.as_ref() == Some(&self.model_spec())
    }
    fn ocr_spec(&self) -> worker::OcrSpec {
        worker::OcrSpec {
            model: PathBuf::from(self.ocr_model.trim()),
            vocab: PathBuf::from(self.ocr_vocab.trim()),
            library: (!self.library_input.trim().is_empty())
                .then(|| PathBuf::from(self.library_input.trim())),
        }
    }
    fn refresh_model_form(&mut self) {
        self.model_form = ModelForm {
            detector: model_path_label(&self.model),
            ocr: model_path_label(&self.ocr_model),
            vocab: model_path_label(&self.ocr_vocab),
            runtime: model_path_label(&self.library_input),
        };
    }

    fn save_models(&mut self) {
        let Some(paths) = &self.paths else {
            return;
        };
        let form = &self.model_form;
        if [&form.detector, &form.ocr, &form.vocab]
            .iter()
            .any(|path| path.trim().is_empty())
        {
            self.model_error = Some("请填写检测模型、OCR 模型和词表路径。".into());
            return;
        }
        let library = if form.runtime.trim().is_empty() {
            settings::default_ort_library()
        } else {
            Some(settings::resolve_asset(form.runtime.trim()))
        };
        self.start(Job::LoadModels {
            detector: worker::ModelSpec {
                model: settings::resolve_asset(form.detector.trim()),
                library: library.clone(),
            },
            ocr: worker::OcrSpec {
                model: settings::resolve_asset(form.ocr.trim()),
                vocab: settings::resolve_asset(form.vocab.trim()),
                library,
            },
            save_to: Some(paths.config.clone()),
        });
    }

    fn show_model_error(&mut self, error: String) {
        self.pending_detection = None;
        self.pending_fill = false;
        self.reset_running(Some(&error));
        self.message = error.clone();
        self.model_error = Some(error);
        self.models_blocked = true;
        self.router.go(Screen::Settings);
    }

    fn detect_current(&mut self) {
        if self.models_blocked {
            self.router.go(Screen::Settings);
            return;
        }
        let Some(page) = self.current() else {
            return;
        };
        self.pending_detection = Some((page.id, true));
        self.auto_load_model = !self.model_ready();
        self.run_automatic_step();
    }
    fn save_key(&mut self) {
        let Some(paths) = &self.paths else {
            return;
        };
        let path = paths.credentials_file();
        let key = self
            .key
            .with_value(|value| zeroize::Zeroizing::new(value.trim().to_owned()));
        self.start(Job::SaveDeepSeekKey { path, key });
    }
    pub fn open(&mut self, path: PathBuf) {
        self.request_open(OpenRequest::Path(path));
    }
    fn pick_open(&mut self, folder: bool) {
        if !self.busy {
            self.request_open(OpenRequest::Picker { folder });
        }
    }
    fn request_open(&mut self, request: OpenRequest) {
        if self.project_dirty() {
            self.pending_open = Some(request);
            self.open_confirmation = true;
        } else {
            self.open_document(request);
        }
    }
    fn open_document(&mut self, request: OpenRequest) {
        let reload_model = self.model_loading;
        self.cancel();
        self.auto_load_model |= reload_model;
        self.open_error = None;
        self.opening_revision = Some(self.project_revision);
        match request {
            OpenRequest::Path(path) => self.start(Job::Open(path)),
            OpenRequest::Picker { folder } => self.queue_picker(if folder {
                Picker::OpenFolder
            } else {
                Picker::OpenFile
            }),
        }
    }
    fn project_dirty(&self) -> bool {
        self.project_revision != self.saved_revision
    }
    fn mark_project_changed(&mut self) {
        self.project_revision += 1;
    }
    fn save_project(&mut self, save_as: bool) {
        if self.busy || self.project.pages.is_empty() {
            return;
        }
        self.open_error = None;
        if let Some(path) = &self.project_path
            && !save_as
        {
            self.start(Job::Save(self.project.clone(), path.clone()));
        } else {
            let stem = self
                .project_path
                .as_ref()
                .or_else(|| self.current().map(|page| &page.path))
                .and_then(|path| path.file_stem())
                .map_or_else(|| "comic".into(), |stem| stem.to_string_lossy());
            self.queue_picker(Picker::Save(self.project.clone(), format!("{stem}.manga")));
        }
        self.saving_revision = Some(self.project_revision);
    }
    fn go_to_page(&mut self, index: usize) -> bool {
        if self.busy || index == self.page {
            return false;
        }
        let Some(page) = self.project.pages.get(index).cloned() else {
            return false;
        };
        self.open_error = None;
        self.start(Job::Load(page));
        true
    }
    pub fn is_busy(&self) -> bool {
        self.busy
    }
    /// Fixture preview: no user settings, credentials, model loading or network.
    pub fn isolated_preview() -> Self {
        let mut app = Self::with_key(
            settings::Settings::default().model,
            None,
            TextBuffer::secret(),
        );
        app.editing = false;
        app.auto_detect = false;
        app.auto_ocr = false;
        app.auto_load_model = false;
        app
    }
    pub fn for_preview(path: PathBuf, editing: bool) -> Self {
        let mut app = Self::isolated_preview();
        app.editing = editing;
        app.open(path);
        app
    }
    pub fn navigate(&mut self, screen: Screen) {
        self.router.go(screen);
    }
    pub fn ensure_preview_ready(&self) -> Result<(), String> {
        let translated = self
            .current()
            .is_some_and(|p| p.regions.iter().any(|r| !r.translation.trim().is_empty()));
        if self.original.is_none() || (translated && self.preview.is_none()) {
            Err(self.message.clone())
        } else {
            Ok(())
        }
    }
    fn sync_regions(&self) {
        let regions = self
            .current()
            .filter(|_| self.editing)
            .map_or_else(Vec::new, |p| {
                p.regions
                    .iter()
                    .map(|r| CanvasRegion {
                        id: r.id,
                        rect: r.rect.0.map(f64::from),
                    })
                    .collect()
            });
        self.canvas_state.set_regions(regions, self.selected);
    }
    fn restore_original(&mut self) {
        self.preview = None;
        self.preview_message = None;
        self.canvas_state.set_scene_overlay(None);
    }
    fn invalidate_preview(&mut self) {
        if self.preview.is_some() {
            self.restore_original();
        }
    }
    fn canvas_events(&mut self) -> bool {
        let mut changed = false;
        while let Some(event) = self.canvas_state.take_event() {
            changed = true;
            match event {
                CanvasEvent::Selected(id) => self.select(id),
                CanvasEvent::Added(rect) => {
                    self.invalidate_preview();
                    if let Some(page) = self.current()
                        && let Some(rect) =
                            Rect(rect.map(|n| n as f32)).clamped(page.width, page.height)
                    {
                        self.insert_manual_region(rect);
                    }
                }
                CanvasEvent::Edited(edit) => {
                    self.invalidate_preview();
                    if let Some(page) = self.project.pages.get_mut(self.page)
                        && let Some(r) = page.regions.iter_mut().find(|r| r.id == edit.id)
                    {
                        if let Some(rect) =
                            Rect(edit.rect.map(|n| n as f32)).clamped(page.width, page.height)
                            && r.rect != rect
                        {
                            r.edit_rect(rect);
                            self.mark_project_changed();
                        }
                        self.select(Some(edit.id));
                        self.sync_regions();
                    }
                }
                CanvasEvent::Delete(id) => self.delete_region(id),
            }
        }
        changed
    }
    fn current(&self) -> Option<&Page> {
        self.project.pages.get(self.page)
    }
    fn start_preview(&mut self, page: Page) {
        self.start(Job::Preview(page, self.font_size as f32));
    }
    fn start(&mut self, job: Job) {
        if let Job::Preview(page, _) = &job
            && !has_translations(page)
        {
            self.message = "当前页没有译文；请先翻译或选中区域输入译文。".into();
            return;
        }
        self.pending_fill = false;
        self.model_loading = matches!(&job, Job::LoadModels { .. });
        if self.model_loading {
            // One automatic attempt per selected configuration. A failure must
            // not turn every UI poll into another native-library load attempt.
            self.auto_load_model = false;
        }
        self.busy = true;
        self.message = match &job {
            Job::Open(_) => "正在打开漫画…",
            Job::Load(_) => "正在读取页面…",
            Job::Save(_, _) => "正在保存工程…",
            Job::Export(..) => "正在导出 PNG…",
            Job::LoadModels { .. } => "正在加载本地模型…",
            Job::Detect { .. } => "正在检测本页文字区域…",
            Job::Preview(..) => "正在排版译文…",
            Job::Remote {
                mode: Workflow::TextToTranslation,
                ..
            } => "正在翻译本页…",
            Job::Remote { .. } => "正在识别文字…",
            _ => "正在处理…",
        }
        .into();
        self.worker.send(job);
    }
    fn cancel(&mut self) {
        self.picker = None;
        self.saving_revision = None;
        self.opening_revision = None;
        self.pending_open = None;
        self.open_confirmation = false;
        self.pending_fill = false;
        self.pending_detection = None;
        self.worker.cancel();
        self.model_loading = false;
        self.busy = false;
        self.reset_running(None);
        self.message = "已取消；正在执行的请求完成后会丢弃旧结果。".into();
    }
    fn detect_job(&self, page: &Page, refresh: bool) -> Job {
        let spec = self.model_spec();
        Job::Detect {
            page: page.clone(),
            model: spec.model,
            library: spec.library,
            confidence: 0.25,
            cache: self
                .paths
                .as_ref()
                .map(|paths| paths.cache.join("detections.sqlite3")),
            refresh,
        }
    }
    fn workflow_job(&self, page: Page, regions: Vec<manga_core::Ticket>, mode: Workflow) -> Job {
        Job::Remote {
            page,
            regions,
            mode,
            config: worker::Remote {
                base_url: manga_ai::DEEPSEEK_BASE_URL.into(),
                key: self
                    .key
                    .with_value(|s| zeroize::Zeroizing::new(s.trim().to_owned())),
                vision: manga_ai::DEEPSEEK_FLASH.into(),
                text: manga_ai::DEEPSEEK_FLASH.into(),
                page_context: false,
                ocr: self.ocr_spec(),
            },
        }
    }
    fn start_workflow(
        &mut self,
        page: Page,
        regions: Vec<manga_core::Ticket>,
        mode: Workflow,
    ) -> bool {
        if regions.is_empty() {
            return false;
        }
        if mode != Workflow::OcrOnly && self.key.is_empty() {
            self.message = "请在设置中填写 DeepSeek API 密钥。".into();
            return false;
        }
        if let Some(target) = self
            .project
            .pages
            .iter_mut()
            .find(|item| item.id == page.id)
        {
            for region in &mut target.regions {
                if regions.iter().any(|ticket| ticket.region == region.id) {
                    if matches!(mode, Workflow::OcrOnly | Workflow::OcrThenTranslate) {
                        region.ocr = Status::Running;
                    }
                    if mode != Workflow::OcrOnly {
                        region.translate = Status::Running;
                    }
                }
            }
        }
        self.start(self.workflow_job(page, regions, mode));
        true
    }
    fn idle_ocr_tickets(page: &Page) -> Vec<manga_core::Ticket> {
        page.regions
            .iter()
            .filter(|region| region.ocr == Status::Idle)
            .map(|region| manga_core::Ticket {
                page: page.id,
                region: region.id,
                revision: region.revision,
            })
            .collect()
    }
    fn run_automatic_step(&mut self) {
        if self.busy || self.models_blocked {
            return;
        }
        if let Some(page) = self.current().cloned()
            && let Some((id, refresh)) = self.pending_detection
            && id == page.id
            && self.model_ready()
        {
            self.pending_detection = None;
            let job = self.detect_job(&page, refresh);
            self.start(job);
            return;
        }
        if self.auto_load_model
            && self.pending_detection.is_some()
            && !self.model_ready()
            && !self.model.is_empty()
        {
            self.start(Job::LoadModels {
                detector: self.model_spec(),
                ocr: self.ocr_spec(),
                save_to: None,
            });
            return;
        }
        if self.auto_ocr
            && let Some(page) = self.current().cloned()
        {
            let tickets = Self::idle_ocr_tickets(&page);
            self.start_workflow(page, tickets, Workflow::OcrOnly);
        }
    }
    fn reset_running(&mut self, error: Option<&str>) {
        for page in &mut self.project.pages {
            for r in &mut page.regions {
                for status in [&mut r.ocr, &mut r.translate] {
                    if *status == Status::Running {
                        *status = error.map_or(Status::Idle, |e| Status::Failed(e.into()));
                    }
                }
            }
        }
    }
    fn selected_region(&self) -> Option<&Region> {
        let id = self.selected?;
        self.current()?
            .regions
            .iter()
            .find(|region| region.id == id)
    }

    fn selected_region_mut(&mut self) -> Option<&mut Region> {
        let id = self.selected?;
        self.project
            .pages
            .get_mut(self.page)?
            .regions
            .iter_mut()
            .find(|region| region.id == id)
    }

    fn select(&mut self, id: Option<u64>) {
        self.selected = id;
        (self.source, self.translation) = self
            .selected_region()
            .map(|region| (region.source.clone(), region.translation.clone()))
            .unwrap_or_default();
    }

    fn insert_manual_region(&mut self, rect: Rect) {
        let id = self.project.id();
        if let Some(page) = self.project.pages.get_mut(self.page) {
            page.regions
                .push(Region::new(id, rect, Origin::Manual, None));
            self.mark_project_changed();
            self.select(Some(id));
            self.sync_regions();
        }
    }

    fn delete_region(&mut self, id: u64) {
        self.invalidate_preview();
        if let Some(page) = self.project.pages.get_mut(self.page) {
            let before = page.regions.len();
            page.regions.retain(|region| region.id != id);
            if page.regions.len() != before {
                self.mark_project_changed();
            }
        }
        self.select(None);
        self.sync_regions();
    }

    fn apply_translations(
        &mut self,
        sources: &[worker::SourceSnapshot],
        entries: Vec<(manga_core::Ticket, String)>,
    ) -> bool {
        let valid = sources.iter().all(|snapshot| {
            self.project
                .pages
                .iter()
                .find(|p| p.id == snapshot.ticket.page)
                .and_then(|p| p.regions.iter().find(|r| r.id == snapshot.ticket.region))
                .is_some_and(|r| {
                    r.revision == snapshot.ticket.revision && r.source == snapshot.source
                })
        }) && entries
            .iter()
            .all(|(ticket, _)| self.project.accept(*ticket).is_some());
        if !valid {
            self.message = "翻译期间原文或区域发生了变化，已丢弃旧译文，请重试。".into();
            return false;
        }
        if !entries.is_empty() {
            self.mark_project_changed();
        }
        for (ticket, value) in entries {
            let region = self.project.accept(ticket).expect("validated revision");
            if value.trim().is_empty() {
                region.translate = Status::Failed("服务未读出这个区域".into());
                continue;
            }
            region.translation = value;
            region.translate = Status::Done;
            if self.selected == Some(ticket.region) {
                self.translation.clone_from(&region.translation);
            }
        }
        self.invalidate_preview();
        self.pending_fill = true;
        true
    }
    fn apply_preview(
        &mut self,
        id: u64,
        regions: &[(u64, u64)],
        size: f32,
        scene: Arc<plico_renderer::Scene>,
        failures: &[manga_typeset::RegionFailure],
    ) -> bool {
        if self.current().is_none_or(|page| {
            page.id != id
                || page
                    .regions
                    .iter()
                    .map(|r| (r.id, r.revision))
                    .ne(regions.iter().copied())
        }) || size != self.font_size as f32
        {
            self.message = "内容或字号已变化，请重新回填译文。".into();
            return false;
        }
        if !self.canvas_state.set_scene_overlay(Some(scene.clone())) {
            self.preview = None;
            self.preview_message = None;
            self.message = "画布图片尚未就绪，请重新回填译文。".into();
            return false;
        }
        self.preview = Some(scene);
        self.preview_message = failures.first().map(|first| {
            format!(
                "已回填其他区域；{} 个区域失败：{}",
                failures.len(),
                first.message
            )
        });
        self.message = self
            .preview_message
            .clone()
            .unwrap_or_else(|| "译文已回填；白底覆盖原文，可切换原图核对并导出 PNG。".into());
        true
    }
    fn record_recent(&mut self, recent: settings::Recent) {
        self.history.record(recent);
        if let Some(paths) = &self.paths {
            self.worker.service(Job::SaveHistory {
                path: paths.data.join("history.json"),
                history: self.history.clone(),
            });
        }
    }
    fn request_thumbnails(&mut self, rendered: std::ops::Range<usize>) {
        if rendered.is_empty() {
            return;
        }
        let start = rendered.start.saturating_sub(4);
        let end = rendered
            .end
            .saturating_add(4)
            .min(start.saturating_add(THUMBNAIL_WINDOW_LIMIT))
            .min(self.project.pages.len());
        let window = start..end;
        if self.thumbnail_window == window {
            return;
        }
        let pages = &self.project.pages[window.clone()];
        let current = self.current().map(|page| page.id);
        let keep = |id| Some(id) == current || pages.iter().any(|page| page.id == id);
        self.thumbs.retain(|&id, _| keep(id));
        self.thumbnail_failures.retain(|&id| keep(id));
        self.thumbnail_window = window;
        self.worker.thumbnail_window_tagged(
            0,
            pages.iter().filter(|page| {
                !self.thumbs.contains_key(&page.id) && !self.thumbnail_failures.contains(&page.id)
            }),
        );
    }
    fn load_page(&mut self, loaded: worker::Loaded) {
        let Some(index) = self
            .project
            .pages
            .iter()
            .position(|page| page.id == loaded.id)
        else {
            return;
        };
        if index != self.page {
            if !self.thumbnail_window.contains(&self.page)
                && let Some(old) = self.current().map(|page| page.id)
            {
                self.thumbs.remove(&old);
            }
            self.page = index;
            self.select(None);
        }
        self.preview = None;
        self.preview_message = None;
        self.original = Some((loaded.id, loaded.image.clone()));
        self.canvas_state.set_document(Some(loaded.image), vec![]);
        let has_regions = self.current().is_some_and(|page| !page.regions.is_empty());
        self.canvas_state.set_tool(if !self.editing {
            CanvasTool::Pan
        } else if has_regions {
            CanvasTool::Select
        } else {
            CanvasTool::Draw
        });
        if self.selected.is_none() {
            let first = self.current().and_then(|p| p.regions.first()).map(|r| r.id);
            self.select(first);
        }
        self.sync_regions();
        self.thumbs
            .insert(loaded.id, ImageAsset::from_bytes(&loaded.thumbnail));
        self.pending_fill = self.current().is_some_and(has_translations);
        self.pending_detection =
            (self.auto_detect && !has_regions && !self.auto_detected_pages.contains(&loaded.id))
                .then_some((loaded.id, false));
        if self.models_blocked
            && let Some(error) = self.model_error.clone()
            && (self.pending_detection.is_some()
                || self
                    .current()
                    .is_some_and(|page| !Self::idle_ocr_tickets(page).is_empty()))
        {
            self.show_model_error(error);
        }
    }
    pub fn poll(&mut self) -> bool {
        let canvas_changed = self.canvas_events();
        let scale = self.canvas_state.scale();
        let scale_changed = self.last_canvas_scale != scale;
        self.last_canvas_scale = scale;
        let events = self.worker.poll();
        let changed = canvas_changed || scale_changed || !events.is_empty();
        let mut open_after_save = None;
        for event in events {
            match event {
                Event::ModelsLoaded {
                    detector,
                    ocr,
                    saved,
                } => {
                    self.loaded_model = Some(detector.clone());
                    let recovering = self.models_blocked;
                    self.model_error = None;
                    self.models_blocked = false;
                    self.message = "检测和 OCR 模型已加载。".into();
                    if saved {
                        self.model = detector.model.to_string_lossy().into_owned();
                        self.library_input = detector
                            .library
                            .as_ref()
                            .map_or_else(String::new, |p| p.to_string_lossy().into_owned());
                        self.ocr_model = ocr.model.to_string_lossy().into_owned();
                        self.ocr_vocab = ocr.vocab.to_string_lossy().into_owned();
                        self.refresh_model_form();
                        if let Some(page) = self.project.pages.get_mut(self.page) {
                            if !self.auto_detected_pages.contains(&page.id)
                                && page.regions.iter().all(|r| r.origin == Origin::Manual)
                            {
                                self.pending_detection = Some((page.id, false));
                            }
                            for region in &mut page.regions {
                                if matches!(region.ocr, Status::Failed(_)) {
                                    region.ocr = Status::Idle;
                                }
                            }
                            if recovering && self.router.show(Screen::Settings) {
                                self.router.go(Screen::Reader);
                            }
                        }
                    }
                }
                Event::ModelLoadFailed {
                    error,
                    attempted_save,
                } => {
                    if attempted_save {
                        self.model_error = Some(error);
                        self.router.go(Screen::Settings);
                    } else {
                        self.show_model_error(error);
                    }
                }
                Event::DeepSeekKeySaved { cleared } => {
                    self.key_status = if cleared {
                        "已清除本地密钥。"
                    } else {
                        "密钥已保存在本机。"
                    }
                    .into();
                    self.message = self.key_status.clone();
                }
                Event::ApiUsage { usage, failed } => self.usage.record(usage.as_ref(), failed),

                Event::Saved(path) => {
                    if let Some(revision) = self.saving_revision {
                        self.saved_revision = revision;
                        self.project_path = Some(path.clone());
                        self.record_recent(settings::Recent {
                            path: path.clone(),
                            kind: settings::RecentKind::Project,
                        });
                        if self.project_dirty() {
                            self.pending_open = None;
                            self.message = "已保存先前版本；保存期间产生的新更改仍待保存。".into();
                        } else {
                            self.message = format!("工程已保存：{}", path.display());
                        }
                    }
                }
                Event::Opened {
                    project,
                    recent,
                    first,
                } => {
                    if self.opening_revision != Some(self.project_revision) {
                        self.message = "打开期间产生了新更改，已保留当前工程。".into();
                        self.open_error = Some(self.message.clone());
                        continue;
                    }
                    self.pending_detection = None;
                    self.auto_detected_pages.clear();
                    self.router.go(Screen::Reader);
                    self.project_path =
                        (recent.kind == settings::RecentKind::Project).then(|| recent.path.clone());
                    self.record_recent(recent);
                    self.project_revision = 0;
                    self.saved_revision = 0;
                    self.project = project;
                    if self.auto_detect {
                        self.editing = true;
                    }
                    self.page = 0;
                    self.selected = None;
                    self.thumbs.clear();
                    self.thumbnail_failures.clear();
                    self.thumbnail_window = 0..0;
                    self.preview = None;
                    self.preview_message = None;
                    self.select(None);
                    self.load_page(first);
                    self.request_thumbnails(0..self.project.pages.len().min(6));
                    self.message = format!("已打开 {} 页", self.project.pages.len());
                }
                Event::Thumbnail { epoch, page, bytes } => {
                    if epoch == self.worker.thumbnail_generation()
                        && self.project.pages.iter().any(|p| p.id == page)
                    {
                        match bytes {
                            Some(bytes) => {
                                self.thumbs.insert(page, ImageAsset::from_bytes(&bytes));
                            }
                            None => {
                                self.thumbnail_failures.insert(page);
                            }
                        }
                    }
                }
                Event::Loaded(loaded) => {
                    self.load_page(loaded);
                    self.message =
                        format!("第 {} / {} 页", self.page + 1, self.project.pages.len());
                }
                Event::Detected {
                    page: id,
                    regions: detections,
                    cached,
                } => {
                    self.pending_detection = None;
                    self.auto_detected_pages.insert(id);
                    let regions: Vec<_> = detections
                        .into_iter()
                        .map(|d| {
                            let id = self.project.id();
                            Region::new(id, d.rect, Origin::Detected, Some(d.confidence))
                        })
                        .collect();
                    let count = regions.len();
                    if let Some(page) = self.project.pages.iter_mut().find(|p| p.id == id) {
                        let before = page.regions.len();
                        page.regions.retain(|r| r.origin == Origin::Manual);
                        let changed = page.regions.len() != before || !regions.is_empty();
                        page.regions.extend(regions);
                        if changed {
                            self.mark_project_changed();
                        }
                    }
                    if self.current().is_some_and(|page| page.id == id) {
                        self.invalidate_preview();
                        let has_boxes = self.current().is_some_and(|page| !page.regions.is_empty());
                        self.canvas_state.set_tool(if !self.editing {
                            CanvasTool::Pan
                        } else if has_boxes {
                            CanvasTool::Select
                        } else {
                            CanvasTool::Draw
                        });
                        let first = self.current().and_then(|p| p.regions.first()).map(|r| r.id);
                        self.select(first);
                        self.sync_regions();
                        self.message = if cached {
                            format!("从缓存恢复 {count} 个检测框。")
                        } else if count == 0 {
                            "模型未检出文字，可在图片上手动画框。".into()
                        } else {
                            format!("检测到 {count} 个文本区域。")
                        };
                    }
                }
                Event::Source(ticket, value) => {
                    if let Some(r) = self.project.accept(ticket) {
                        r.source = value;
                        r.ocr = Status::Done;
                        if self.selected == Some(ticket.region) {
                            self.source.clone_from(&r.source);
                        }
                        self.mark_project_changed();
                    }
                }
                Event::SourceDirection(ticket, direction) => {
                    if let Some(region) = self.project.accept(ticket)
                        && region.source_direction != direction
                    {
                        region.source_direction = direction;
                        self.mark_project_changed();
                    }
                }
                Event::Translations(sources, entries) => {
                    self.apply_translations(&sources, entries);
                }
                Event::Preview {
                    page: id,
                    regions,
                    size,
                    scene,
                    failures,
                } => {
                    self.apply_preview(id, &regions, size, scene, &failures);
                }
                Event::Message(message) => self.message = message,
                Event::Failed(error) => {
                    self.pending_fill = false;
                    self.pending_detection = None;
                    self.reset_running(Some(&error));
                    if self.opening_revision.is_some() {
                        self.open_error = Some(error.clone());
                    }
                    self.message = error;
                }
                Event::Done => {
                    self.model_loading = false;
                    self.busy = false;
                    self.opening_revision = None;
                    if let Some(revision) = self.saving_revision.take() {
                        let request = self.pending_open.take();
                        if self.saved_revision == revision && !self.project_dirty() {
                            open_after_save = request;
                        }
                    }
                    self.reset_running(None);
                }
            }
        }
        if let Some(request) = open_after_save {
            self.open_document(request);
            return true;
        }
        if self.open_confirmation {
            return changed;
        }
        if self.pending_fill && !self.busy {
            self.pending_fill = false;
            if let Some(page) = self.current().cloned() {
                self.start_preview(page);
            }
        }
        self.run_automatic_step();
        if !self.busy
            && self.pending_detection.is_some()
            && !self.model_ready()
            && !self.auto_load_model
            && !self.models_blocked
        {
            self.show_model_error("检测模型不可用。请选择模型目录，再加载并保存。".into());
        }
        changed
    }
    fn translate_all(&mut self) {
        if self.busy {
            return;
        }
        let Some(page) = self.current().cloned() else {
            return;
        };
        let regions = page
            .regions
            .iter()
            .filter(|region| !region.source.trim().is_empty())
            .map(|region| manga_core::Ticket {
                page: page.id,
                region: region.id,
                revision: region.revision,
            })
            .collect::<Vec<_>>();
        if regions.is_empty() {
            self.message = "没有可翻译的原文。请添加或校对文本区域。".into();
            return;
        }
        if self.key.is_empty() {
            self.router.go(Screen::Settings);
            self.message = "请填写 DeepSeek API 密钥，然后返回工作台翻译。".into();
            return;
        }
        self.start_workflow(page, regions, Workflow::TextToTranslation);
    }
}

impl TreeView for Workspace {
    fn theme(&self) -> Theme {
        Theme {
            foreground: 0x242338,
            muted: 0x686674,
            accent: 0xbb2551,
            accent_hover: 0xa21d47,
            accent_pressed: 0x881638,
            selection: 0xfce7ee,
            focus: 0xbb2551,
            ..nova::theme(false)
        }
    }

    #[component]
    #[rustfmt::skip]
    fn show(&mut self, ui: &mut Ui<'_>) {
        self.collect_picker();
        let [width, height] = ui.viewport_size();
        let body_height = (height - pages::NAV_HEIGHT - pages::STATUS_HEIGHT).max(300.);
        column().size_full().background(Color::Surface).show(ui, |ui| {
            self.navigation(ui);
            match self.router.current() {
                Screen::Home => self.home_page(ui, body_height),
                Screen::Settings => self.settings_page(ui, body_height),
                Screen::Reader if self.project.pages.is_empty() => {
                    self.empty_reader(ui, body_height)
                }
                Screen::Reader => self.reader(ui, width, body_height),
            }
            self.status_bar(ui);
            self.confirm_open_dialog(ui);
            self.show_picker(ui);
        });
    }

    fn on_unhandled_key(&mut self, event: &plico::KeyEvent, _now: std::time::Duration) -> bool {
        use plico::{Modifiers, Shortcut};
        if Shortcut::primary("o").shift().matches(event) {
            self.pick_open(true);
        } else if Shortcut::primary("o").matches(event) {
            self.pick_open(false);
        } else if Shortcut::primary("s").shift().matches(event) {
            self.save_project(true);
        } else if Shortcut::primary("s").matches(event) {
            self.save_project(false);
        } else if self.router.show(Screen::Reader) {
            if Shortcut::new("PageUp", Modifiers::empty()).matches(event) {
                return self
                    .page
                    .checked_sub(1)
                    .is_some_and(|page| self.go_to_page(page));
            }
            if Shortcut::new("PageDown", Modifiers::empty()).matches(event) {
                return self.go_to_page(self.page + 1);
            }
            return false;
        } else {
            return false;
        }
        true
    }
    fn poll_updates(&mut self) -> bool {
        self.poll()
    }

    fn set_wake_callback(&mut self, wake: plico_renderer::WakeCallback) {
        self.worker.wake(wake);
    }
}

fn model_path_label(path: impl AsRef<Path>) -> String {
    settings::portable_asset_path(path)
        .to_string_lossy()
        .into_owned()
}

fn has_translations(page: &Page) -> bool {
    page.regions
        .iter()
        .any(|region| !region.translation.trim().is_empty())
}

#[cfg(test)]
mod canvas_tests {
    mod nova;
    use super::*;
    use ::image;
    use plico_tree::{Size, TreeTester};

    use plico_renderer::{Point, PointerPhase, UiEvent, Widget, WidgetGeometry};
    fn fixture() -> (Workspace, ImageCanvas) {
        let mut app = Workspace::new("unused.onnx".into(), None);
        app.editing = true;
        let page_id = app.project.id();
        let region_id = app.project.id();
        let mut region = Region::new(
            region_id,
            Rect([10., 20., 60., 80.]),
            Origin::Detected,
            Some(0.9),
        );
        region.source = "original".into();
        region.translation = "translated".into();
        region.ocr = Status::Done;
        region.translate = Status::Done;
        app.project.pages.push(Page {
            id: page_id,
            path: "unused.png".into(),
            width: 100,
            height: 200,
            regions: vec![region],
        });
        let image = Arc::new(RasterImage::from_rgba(image::RgbaImage::from_pixel(
            100,
            200,
            image::Rgba([255; 4]),
        )));
        app.original = Some((page_id, image.clone()));
        app.canvas_state.set_document(Some(image), vec![]);
        app.select(Some(region_id));
        app.sync_regions();
        app.canvas_state.set_tool(CanvasTool::Select);
        let mut widget = ImageCanvas::new(app.canvas_state.clone());
        widget.layout_changed(WidgetGeometry {
            content_size: [200., 400.],
            device_scale: 2.,
            local_to_window: [1., 0., 0., 1., 0., 0.],
            window_to_local: [1., 0., 0., 1., 0., 0.],
        });
        (app, widget)
    }
    #[test]
    fn missing_model_opens_setup_and_keeps_the_loaded_page() {
        let folder = tempfile::tempdir().unwrap();
        let model = folder.path().join("text.onnx");
        let runtime = folder.path().join(settings::ort_library_filename());
        let image = folder.path().join("page.png");
        image::RgbImage::from_pixel(32, 32, image::Rgb([255; 3]))
            .save(&image)
            .unwrap();
        let mut app = Workspace::new(model.clone(), Some(runtime));
        app.auto_load_model = true;
        app.open(image.clone());
        drain_foreground(&mut app);
        assert!(app.router.show(Screen::Settings));
        assert_eq!(app.current().unwrap().path, image);
        assert!(app.original.is_some());
        assert!(
            app.model_error
                .as_deref()
                .unwrap()
                .contains("找不到检测模型文件")
        );
        assert_eq!(app.model_form.detector, model.to_string_lossy());
    }

    #[test]
    fn first_page_exposes_boxes_without_enabling_edit_mode() {
        let mut app = Workspace::new("unused.onnx".into(), None);
        let page = app.project.id();
        let region = app.project.id();
        app.project.pages.push(Page {
            id: page,
            path: "unused.png".into(),
            width: 100,
            height: 200,
            regions: vec![Region::new(
                region,
                Rect([10., 20., 60., 80.]),
                Origin::Detected,
                Some(0.9),
            )],
        });
        app.load_page(worker::Loaded {
            id: page,
            image: Arc::new(RasterImage::from_rgba(image::RgbaImage::from_pixel(
                100,
                200,
                image::Rgba([255; 4]),
            ))),
            thumbnail: vec![],
        });
        let mut canvas = ImageCanvas::new(app.canvas_state.clone());
        canvas.layout_changed(WidgetGeometry {
            content_size: [100., 200.],
            device_scale: 1.,
            local_to_window: [1., 0., 0., 1., 0., 0.],
            window_to_local: [1., 0., 0., 1., 0., 0.],
        });
        assert_eq!(app.canvas_state.tool(), CanvasTool::Select);
        pointer(&mut canvas, PointerPhase::Down, 30., 50.);
        assert!(
            matches!(app.canvas_state.take_event(), Some(CanvasEvent::Selected(Some(id))) if id == region)
        );
    }

    fn pointer(widget: &mut ImageCanvas, phase: PointerPhase, x: f64, y: f64) {
        widget.handle_event(&UiEvent::mouse_drag(
            phase,
            Point { x, y },
            Default::default(),
        ));
    }
    fn drain_foreground(app: &mut Workspace) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.is_busy() && std::time::Instant::now() < deadline {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(
            !app.is_busy(),
            "foreground job did not finish: {}",
            app.message
        );
    }

    #[test]
    fn folder_import_orders_numeric_names_and_failed_navigation_keeps_current_page() {
        let directory = tempfile::tempdir().unwrap();
        for name in ["page10.PNG", "page2.png", "page1.png"] {
            image::RgbImage::new(48, 64)
                .save_with_format(directory.path().join(name), image::ImageFormat::Png)
                .unwrap();
        }
        let mut app = Workspace::isolated_preview();
        app.open(directory.path().to_path_buf());
        drain_foreground(&mut app);
        let names: Vec<_> = app
            .project
            .pages
            .iter()
            .map(|page| page.path.file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(names, ["page1.png", "page2.png", "page10.PNG"]);
        let previous = app.current().unwrap().id;
        let original = app.original.as_ref().unwrap().1.clone();
        std::fs::remove_file(directory.path().join("page2.png")).unwrap();
        assert!(TreeView::on_unhandled_key(
            &mut app,
            &plico::KeyEvent::logical(plico::KeyPhase::Down, "PageDown", plico::Modifiers::empty()),
            std::time::Duration::ZERO
        ));
        drain_foreground(&mut app);
        assert_eq!(app.current().unwrap().id, previous);
        assert!(Arc::ptr_eq(&original, &app.original.as_ref().unwrap().1));
        assert!(app.message.contains("page2.png"));

        assert!(app.go_to_page(2));
        drain_foreground(&mut app);
        assert_eq!(app.page, 2);
        assert_eq!(app.original.as_ref().unwrap().0, app.current().unwrap().id);
    }

    #[test]
    fn unreadable_project_does_not_replace_the_current_canvas() {
        let directory = tempfile::tempdir().unwrap();
        let valid = directory.path().join("readable.png");
        image::RgbImage::new(48, 64).save(&valid).unwrap();
        let mut app = Workspace::isolated_preview();
        app.open(valid.clone());
        drain_foreground(&mut app);
        let original = app.original.as_ref().unwrap().1.clone();
        let mut missing = app.project.clone();
        missing.pages[0].path = directory.path().join("missing.png");
        let project_file = directory.path().join("missing.manga");
        missing.save(&project_file).unwrap();
        app.open(project_file);
        drain_foreground(&mut app);
        assert_eq!(
            app.current().unwrap().path,
            std::fs::canonicalize(valid).unwrap()
        );
        assert!(Arc::ptr_eq(&original, &app.original.as_ref().unwrap().1));
        assert!(app.open_error.as_deref().unwrap().contains("missing.png"));
        assert_eq!(app.history.entries.len(), 1);
    }

    #[test]
    fn native_open_returns_one_path_to_the_worker() {
        use plico_renderer::{
            FrameSource,
            platform::{EffectPayload, EffectResult},
        };
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("漫画.png");
        image::RgbImage::new(64, 80).save(&path).unwrap();
        let mut ui =
            TreeTester::with_viewport(Workspace::isolated_preview(), Size::new(1120., 720.));
        ui.click("打开图片或工程");
        let request = ui.source.take_effect().unwrap();
        assert!(
            matches!(&request.payload, EffectPayload::DialogOpen(options)
            if !options.multiple && options.filters[0].extensions.iter().any(|ext| ext == "manga"))
        );
        ui.frame();
        assert!(ui.source.take_effect().is_none());
        ui.source
            .complete_effect(request.reply(EffectResult::DialogPaths(Some(vec![
                path.display().to_string(),
            ]))));
        ui.frame();
        drain_foreground(ui.view_mut());
        assert_eq!(
            ui.view().current().unwrap().path,
            path.canonicalize().unwrap()
        );
        assert!(ui.view().router.show(Screen::Reader));
    }

    #[test]
    fn cancelling_native_save_aborts_pending_open_and_preserves_edits() {
        use plico_renderer::{
            FrameSource,
            platform::{EffectPayload, EffectResult},
        };
        let (mut app, _) = fixture();
        app.navigate(Screen::Reader);
        app.mark_project_changed();
        app.pick_open(true);
        let mut ui = TreeTester::with_viewport(app, Size::new(1120., 720.));
        ui.click("保存后打开");
        let request = ui.source.take_effect().unwrap();
        assert!(
            matches!(&request.payload, EffectPayload::DialogSave(options)
            if options.default_name.as_deref() == Some("unused.manga"))
        );
        ui.source
            .complete_effect(request.reply(EffectResult::Cancelled));
        ui.frame();
        assert!(ui.source.take_effect().is_none());
        let view = ui.view();
        assert!(!view.is_busy());
        assert!(view.pending_open.is_none() && view.saving_revision.is_none());
        assert!(view.project_dirty());
        assert_eq!(view.translation, "translated");
    }

    #[test]
    fn save_before_open_uses_the_existing_project_path_and_commits_before_switching() {
        let directory = tempfile::tempdir().unwrap();
        let first = directory.path().join("first.png");
        let second = directory.path().join("second.png");
        for image in [&first, &second] {
            image::RgbImage::new(64, 80).save(image).unwrap();
        }
        let mut app = Workspace::isolated_preview();
        app.open(first);
        drain_foreground(&mut app);
        let path = directory.path().join("chapter.manga");
        app.project.save(&path).unwrap();
        app.open(path.clone());
        drain_foreground(&mut app);
        let id = app.project.id();
        app.project.pages[0].regions.push(Region::new(
            id,
            Rect([4., 4., 36., 40.]),
            Origin::Manual,
            None,
        ));
        app.mark_project_changed();
        app.project.pages[0].regions[0].edit_translation("待保存译文".into());
        assert!(app.project_dirty());
        app.open(second.clone());
        assert!(app.open_confirmation);
        assert!(!app.busy);

        let mut driver = TreeTester::with_viewport(app, Size::new(1120., 720.));
        driver.click("保存后打开");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while driver.view().busy && std::time::Instant::now() < deadline {
            plico_renderer::FrameSource::poll_async(&mut driver.source);
            driver.frame();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(!driver.view().busy);
        assert_eq!(
            driver.view().current().unwrap().path,
            std::fs::canonicalize(second).unwrap()
        );
        assert!(!driver.view().project_dirty());
        let saved = Project::load(&path).unwrap();
        assert_eq!(saved.pages[0].regions[0].translation, "待保存译文");
    }

    #[test]
    fn edits_received_during_save_leave_the_current_project_dirty() {
        let directory = tempfile::tempdir().unwrap();
        let image = directory.path().join("page.png");
        image::RgbImage::new(32, 32).save(&image).unwrap();
        let mut app = Workspace::isolated_preview();
        app.open(image);
        drain_foreground(&mut app);
        let project_file = directory.path().join("chapter.manga");
        app.project.save(&project_file).unwrap();
        app.project_path = Some(project_file.clone());

        let id = app.project.id();
        let mut region = Region::new(id, Rect([1., 1., 12., 12.]), Origin::Manual, None);
        region.edit_translation("第一版".into());
        app.project.pages[0].regions.push(region);
        app.mark_project_changed();
        app.open(directory.path().join("never-open.png"));
        app.open_confirmation = false;
        app.save_project(false);

        app.project.pages[0].regions[0].edit_translation("第二版".into());
        app.mark_project_changed();
        drain_foreground(&mut app);
        assert!(app.project_dirty());
        assert!(app.pending_open.is_none());
        assert!(app.open_error.is_none());
        assert_eq!(
            Project::load(&project_file).unwrap().pages[0].regions[0].translation,
            "第一版"
        );
        assert_eq!(app.project.pages[0].regions[0].translation, "第二版");
    }

    #[test]
    fn thumbnail_cache_evicts_pages_outside_the_visible_window() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("page.png");
        image::RgbImage::new(16, 16).save(&path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let asset = ImageAsset::from_bytes(&bytes);
        let mut app = Workspace::isolated_preview();
        for id in 1..=120 {
            app.project.pages.push(Page {
                id,
                path: path.clone(),
                width: 16,
                height: 16,
                regions: Vec::new(),
            });
            app.thumbs.insert(id, asset.clone());
        }

        app.request_thumbnails(54..119);
        assert_eq!(app.thumbnail_window, 50..113);
        assert_eq!(app.thumbs.len(), 64);
        assert!(app.thumbs.contains_key(&1));
        assert!(app.thumbs.contains_key(&51));
        assert!(!app.thumbs.contains_key(&50));
        assert!(!app.thumbs.contains_key(&114));

        app.request_thumbnails(5..9);
        assert_eq!(app.thumbnail_window, 1..13);
        assert_eq!(app.thumbs.len(), 1);
        assert!(app.thumbs.contains_key(&1));
    }

    #[test]
    fn unvisited_pages_receive_background_thumbnails() {
        let directory = tempfile::tempdir().unwrap();
        for name in ["a.png", "b.png", "c.png"] {
            image::RgbImage::from_pixel(20, 30, image::Rgb([200, 100, 50]))
                .save(directory.path().join(name))
                .unwrap();
        }
        let mut app = Workspace::new("unused.onnx".into(), None);
        app.open(directory.path().into());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::time::Instant::now() < deadline {
            app.poll();
            if !app.busy && app.thumbs.len() == 3 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(app.project.pages.len(), 3);
        assert_eq!(app.thumbs.len(), 3);
        assert_eq!(app.page, 0);
        assert_eq!(app.original.as_ref().unwrap().0, app.project.pages[0].id);
    }
    #[test]
    fn every_route_declares_with_empty_and_populated_history() {
        for route in [Screen::Home, Screen::Reader, Screen::Settings] {
            let mut app = Workspace::new("unused.onnx".into(), None);
            app.paths = Some(settings::AppPaths {
                config: "/tmp/config/settings.json".into(),
                data: "/tmp/data".into(),
                cache: "/tmp/cache".into(),
            });
            for history in [false, true] {
                if history {
                    app.history.record(settings::Recent {
                        path: "/tmp/a.png".into(),
                        kind: settings::RecentKind::Image,
                    });
                    app.history.record(settings::Recent {
                        path: "/tmp/folder".into(),
                        kind: settings::RecentKind::Folder,
                    });
                }
                app.router.replace(route);
                let ui = TreeTester::with_viewport(app, Size::new(1500., 1000.));
                assert!(ui.has_text("Mangarita"), "{route:?}, history={history}");
                app = ui.source.view;
            }
        }
    }
    #[test]
    fn context_change_rejects_all_translations_without_partial_writes() {
        let (mut app, _) = fixture();
        let page = app.project.pages[0].id;
        let extra = app.project.id();
        let mut context = Region::new(extra, Rect([10., 100., 60., 150.]), Origin::Manual, None);
        context.source = "手術は成功した".into();
        app.project.pages[0].regions.push(context);
        let snapshots: Vec<_> = app.project.pages[0]
            .regions
            .iter()
            .map(|r| worker::SourceSnapshot {
                ticket: manga_core::Ticket {
                    page,
                    region: r.id,
                    revision: r.revision,
                },
                source: r.source.clone(),
            })
            .collect();
        let ticket = app
            .project
            .ticket(page, app.project.pages[0].regions[0].id)
            .unwrap();
        app.project.pages[0].regions[1].edit_source("context changed".into());
        assert!(!app.apply_translations(&snapshots, vec![(ticket, "新译文".into())]));
        assert_eq!(app.project.pages[0].regions[0].translation, "translated");
        assert!(!app.pending_fill);
    }
    #[test]
    fn validated_translation_is_applied_by_id_and_requests_fill() {
        let (mut app, _) = fixture();
        let page = app.project.pages[0].id;
        let region = &app.project.pages[0].regions[0];
        let ticket = manga_core::Ticket {
            page,
            region: region.id,
            revision: region.revision,
        };
        let snapshots = vec![worker::SourceSnapshot {
            ticket,
            source: region.source.clone(),
        }];
        assert!(app.apply_translations(&snapshots, vec![(ticket, "译文回填".into())]));
        assert_eq!(app.translation, "译文回填");
        assert!(app.pending_fill);
    }
    #[test]
    fn stale_composition_is_rejected_after_edit_or_font_change() {
        let (mut app, _) = fixture();
        let page = app.project.pages[0].id;
        let stamps: Vec<_> = app.project.pages[0]
            .regions
            .iter()
            .map(|r| (r.id, r.revision))
            .collect();
        let scene = Arc::new(plico_renderer::Scene::new());
        assert!(!app.apply_preview(page, &stamps, app.font_size as f32 + 1., scene.clone(), &[]));
        app.project.pages[0].regions[0].edit_translation("changed".into());
        assert!(!app.apply_preview(page, &stamps, app.font_size as f32, scene, &[]));
        assert!(app.preview.is_none());
    }
    #[test]
    fn detected_box_can_be_moved_without_selection_cancelling_the_drag() {
        let (mut app, mut widget) = fixture();
        app.auto_ocr = false;
        let id = app.project.pages[0].regions[0].id;
        let ticket = app.project.ticket(app.project.pages[0].id, id).unwrap();
        pointer(&mut widget, PointerPhase::Down, 70., 100.);
        assert!(app.poll());
        assert_eq!(app.project.pages[0].regions[0].revision, 0);
        pointer(&mut widget, PointerPhase::Up, 90., 120.);
        assert!(app.poll());
        let region = &app.project.pages[0].regions[0];
        assert_eq!(region.rect, Rect([20., 30., 70., 90.]));
        assert_eq!(region.origin, Origin::Manual);
        assert_eq!(region.revision, 1);
        assert!(region.source.is_empty());
        assert!(region.translation.is_empty());
        assert!(app.project.accept(ticket).is_none());
        assert_eq!(Workspace::idle_ocr_tickets(&app.project.pages[0]).len(), 1);
    }
    #[test]
    fn hand_draw_after_zoom_and_pan_records_original_pixels() {
        let (mut app, mut widget) = fixture();
        app.canvas_state.set_tool(CanvasTool::Draw);
        app.canvas_state.zoom(2.);
        app.canvas_state.pan([20., -10.]);
        pointer(&mut widget, PointerPhase::Down, 100., 110.);
        pointer(&mut widget, PointerPhase::Up, 180., 230.);
        assert!(app.poll());
        let region = app.project.pages[0].regions.last().unwrap();
        assert_eq!(region.rect, Rect([45., 80., 65., 110.]));
        assert_eq!(region.origin, Origin::Manual);
        assert_eq!(app.selected, Some(region.id));
        assert_eq!(app.canvas_state.scale(), 4.);
    }
    #[test]
    fn preview_without_translation_does_not_start_or_claim_success() {
        let (mut app, _) = fixture();
        app.project.pages[0].regions[0].translation.clear();
        let page = app.project.pages[0].clone();
        app.start_preview(page);
        assert!(!app.busy);
        assert!(app.preview.is_none());
        assert!(app.message.contains("没有译文"));
    }
    #[test]
    fn partial_preview_is_visible_and_reports_failed_regions() {
        let (mut app, _) = fixture();
        let page = app.project.pages[0].id;
        let stamps: Vec<_> = app.project.pages[0]
            .regions
            .iter()
            .map(|r| (r.id, r.revision))
            .collect();
        let scene = Arc::new(plico_renderer::Scene::new());
        let failures = [manga_typeset::RegionFailure {
            id: 7,
            message: "区域 7 无法容纳译文".into(),
        }];
        assert!(app.apply_preview(page, &stamps, 28., scene, &failures));
        assert!(app.preview.is_some());
        assert!(app.message.contains("1 个区域失败"));
        assert!(app.message.contains("区域 7"));
        assert_eq!(app.preview_message.as_deref(), Some(app.message.as_str()));
    }
    #[test]
    fn preview_and_restoration_preserve_zoom_and_boxes() {
        let (mut app, mut widget) = fixture();
        let page = app.project.pages[0].id;
        app.canvas_state.zoom(1.5);
        app.canvas_state.pan([12., -7.]);
        let region = &app.project.pages[0].regions[0];
        let stamps = [(region.id, region.revision)];
        assert!(app.apply_preview(
            page,
            &stamps,
            28.,
            Arc::new(plico_renderer::Scene::new()),
            &[]
        ));
        // Original lower-right (60,80) is (142,133) in this viewport.
        pointer(&mut widget, PointerPhase::Down, 142., 133.);
        app.poll();
        pointer(&mut widget, PointerPhase::Up, 172., 163.);
        app.poll();
        assert!(app.preview.is_none());
        assert_eq!(app.canvas_state.scale(), 3.);
        assert_eq!(
            app.project.pages[0].regions[0].rect,
            Rect([10., 20., 70., 90.])
        );
    }
    #[test]
    fn worker_installs_scene_preview_without_replacing_the_page() {
        let (mut app, _) = fixture();
        let page = app.current().unwrap().clone();
        let original = app.original.as_ref().unwrap().1.clone();
        app.canvas_state.zoom(1.5);
        app.start_preview(page);
        drain_foreground(&mut app);
        assert!(app.preview.is_some(), "{}", app.message);
        app.restore_original();
        assert!(app.preview.is_none());
        assert!(Arc::ptr_eq(&app.original.unwrap().1, &original));
        assert_eq!(app.canvas_state.scale(), 3.);
    }

    #[test]
    fn hosted_canvas_routes_pointer_and_zoom_through_the_tree() {
        use plico_renderer::FrameSource;
        let (mut app, _) = fixture();
        app.router.go(Screen::Reader);
        app.select(None);
        app.sync_regions();
        let mut ui = TreeTester::with_viewport(app, Size::new(1120., 720.));
        let [left, top, right, bottom] = ui.find("漫画画布").unwrap().bounds;
        let scale = ui.view().canvas_state.scale() as f32;
        // Hit the middle of the region at (35, 50) in the centered 100 × 200 page.
        ui.click_point(
            (left + right) * 0.5 - 15. * scale,
            (top + bottom) * 0.5 - 50. * scale,
        );
        ui.source.poll_async();
        ui.frame();
        assert_eq!(ui.view().source, "original");
        ui.click("放大图片");
        ui.source.poll_async();
        ui.frame();
        assert!(ui.view().canvas_state.scale() > f64::from(scale));
        assert!(!ui.view().project_dirty());
    }

    #[test]
    fn page_panel_is_optional_and_preserves_the_editor() {
        let (mut app, _) = fixture();
        app.router.go(Screen::Reader);
        let mut ui = TreeTester::with_viewport(app, Size::new(1120., 720.));
        assert!(ui.find("收起页面").is_none());
        ui.source.update(|app| {
            let mut next = app.current().unwrap().clone();
            next.id = app.project.id();
            next.regions.clear();
            app.project.pages.push(next);
        });
        ui.frame();
        let selected = ui.view().selected;
        let [left, _, right, _] = ui.find("第 1 / 2 页    100 × 200 px").unwrap().bounds;
        assert!(right - left > 100., "工具栏应留出显示页码和尺寸的空间");
        assert!(ui.find("下一页").is_some());
        ui.click("收起页面");
        assert!(ui.find("下一页").is_none());
        ui.click("展开页面");
        assert!(ui.find("下一页").is_some());
        assert_eq!(ui.view().selected, selected);
        assert_eq!(ui.view().translation, "translated");
    }

    #[test]
    fn proofreading_inputs_are_visible_and_keep_identity_while_typing() {
        use plico_renderer::SemanticRole;
        let (mut app, _) = fixture();
        app.router.go(Screen::Reader);
        let mut driver = TreeTester::with_viewport(app, Size::new(1120., 720.));
        let original = driver.node(SemanticRole::TextInput, "原文");
        let translated = driver.node(SemanticRole::TextInput, "译文");
        assert!(original.bounds[1] >= 116. && translated.bounds[3] < 688.);
        assert!(original.bounds[2] <= 1120. && translated.bounds[2] <= 1120.);
        let original_id = original.id;
        driver.focus_input("原文");
        driver.type_text("校对");
        assert_eq!(driver.node_id(SemanticRole::TextInput, "原文"), original_id);
        let view = driver.view();
        let region = &view.project.pages[0].regions[0];
        assert!(region.source.contains("校对"));
        assert!(
            region.translation.is_empty(),
            "editing source invalidates the old translation"
        );
        assert_eq!(view.source, region.source);
    }

    #[test]
    fn selecting_ocr_result_preserves_translation_and_page_preview() {
        let (mut app, _) = fixture();
        app.router.go(Screen::Reader);
        let id = app.project.id();
        let page = &mut app.project.pages[0];
        let mut region = Region::new(id, Rect([60., 20., 90., 80.]), Origin::Manual, None);
        region.edit_source("次の吹き出し".into());
        region.edit_translation("下一句".into());
        page.regions.push(region);
        let page_id = page.id;
        let stamps = page
            .regions
            .iter()
            .map(|region| (region.id, region.revision))
            .collect::<Vec<_>>();
        let scene = Arc::new(plico_renderer::Scene::new());
        assert!(app.apply_preview(page_id, &stamps, app.font_size as f32, scene.clone(), &[]));
        let mut driver = TreeTester::with_viewport(app, Size::new(1440., 900.));
        driver.click("区域 2");
        let view = driver.view();
        assert_eq!(view.selected, Some(id));
        assert_eq!(view.current().unwrap().regions[1].translation, "下一句");
        assert!(!view.project_dirty());
        assert!(Arc::ptr_eq(view.preview.as_ref().unwrap(), &scene));
        driver.focus_input("译文");
        assert!(driver.view().preview.is_some());
    }

    #[test]
    fn ocr_list_shows_results_by_default_and_selection_updates_the_editor() {
        use plico_renderer::SemanticRole;
        let (mut app, _) = fixture();
        app.router.go(Screen::Reader);
        for id in 100..1100 {
            let mut region = Region::new(id, Rect([10., 20., 60., 80.]), Origin::Manual, None);
            region.edit_source(format!("OCR {id}"));
            app.project.pages[0].regions.push(region);
        }
        let mut driver = TreeTester::with_viewport(app, Size::new(1120., 720.));
        let snapshot = driver.semantics();
        assert!(snapshot.nodes.len() < 180);
        assert!(
            snapshot
                .node_by_role(SemanticRole::Label, "OCR 100", None)
                .is_some()
        );
        driver.click("区域 2");
        assert_eq!(driver.view().selected, Some(100));
        assert_eq!(driver.view().source, "OCR 100");
    }
    #[test]
    fn selected_region_can_override_automatic_direction() {
        use manga_core::WritingDirection;
        let (mut app, _) = fixture();
        app.router.go(Screen::Reader);
        let mut driver = TreeTester::with_viewport(app, Size::new(1120., 900.));
        driver.click("横排");
        let view = driver.view();
        let region = &view.current().unwrap().regions[0];
        assert_eq!(region.writing_direction, WritingDirection::Horizontal);
        assert_eq!(region.translation, "translated");
        assert!(view.project_dirty());
    }

    #[test]
    fn settings_scroll_as_one_column_to_the_key_actions() {
        use plico_renderer::WheelDeltaMode;
        for width in [720., 1120., 1440.] {
            let mut app = Workspace::isolated_preview();
            app.navigate(Screen::Settings);
            let mut ui = TreeTester::with_viewport(app, Size::new(width, 720.));
            let model = ui.find("本地模型").unwrap().bounds;
            let translation = ui.find("DeepSeek 翻译").unwrap().bounds;
            assert!((model[0] - translation[0]).abs() < 1.);
            assert!(translation[1] > ui.find("加载并保存").unwrap().bounds[3]);
            ui.dispatch_event(UiEvent::scroll(
                Point {
                    x: f64::from(width) / 2.,
                    y: 170.,
                },
                [0., 600.],
                WheelDeltaMode::Pixel,
            ));
            ui.advance(std::time::Duration::from_millis(500));
            assert!(ui.find("DeepSeek 翻译").unwrap().bounds[1] < translation[1]);
            assert!(ui.find("保存密钥").unwrap().bounds[3] < 688.);
        }
    }

    #[test]
    fn settings_show_model_paths_and_the_deepseek_key_without_navigation() {
        use plico_renderer::SemanticRole;
        for width in [720., 1120.] {
            let mut app = Workspace::isolated_preview();
            app.router.go(Screen::Settings);
            let driver = TreeTester::with_viewport(app, Size::new(width, 720.));
            let snapshot = driver.semantics();
            for label in [
                "检测模型",
                "OCR 模型",
                "OCR 词表",
                "ONNX Runtime",
                "DeepSeek API 密钥",
            ] {
                assert!(
                    snapshot
                        .node_by_role(SemanticRole::TextInput, label, None)
                        .is_some(),
                    "missing {label}"
                );
            }
            assert!(
                snapshot
                    .node_by_role(SemanticRole::Button, "本地模型", None)
                    .is_none()
            );
        }
    }

    #[test]
    fn idle_workspace_does_not_translate_and_explicit_action_opens_settings_without_a_key() {
        let (mut app, _) = fixture();
        app.key.clear();
        app.project.pages[0].regions[0].translation.clear();
        app.run_automatic_step();
        assert!(!app.busy);
        app.translate_all();
        assert!(app.router.show(Screen::Settings));
        assert!(!app.busy);
    }
}
