//! A picker owns its worker. Closing it cancels the current pull and discards
//! late replies, including results already queued for the next frame.
use super::{ModelForm, Workspace, model_path_label};
use manga_service::model_catalog::{self, Catalog, Kind, Model};
use plico_platform::background;
use std::path::Path;

enum Request {
    Refresh,
    Download(Vec<Model>),
}

enum Response {
    Catalog(Catalog),
    Progress(String, usize, usize),
    Downloaded(Vec<Model>),
    Failed(String),
}

pub(crate) struct Downloads {
    pub catalog: Catalog,
    pub selected: Vec<Model>,
    pub status: Option<String>,
    pub verified: Option<(usize, usize)>,
    pub error: Option<String>,
    worker: background::Worker<Request, Response>,
}

impl Downloads {
    fn new(root: &Path, wake: Option<&plico_renderer::WakeCallback>) -> Self {
        let root = root.join("models");
        let worker = background::Worker::new(
            || (),
            move |_, request, context| {
                let current = || context.is_current();
                let result = match request {
                    Request::Refresh => Catalog::refresh(&root, &current).map(Response::Catalog),
                    Request::Download(models) => {
                        let progress = |message: &str, done, total| {
                            context.emit(Response::Progress(message.into(), done, total))
                        };
                        model_catalog::download_with_progress(&root, &models, &current, &progress)
                            .map(|()| Response::Downloaded(models))
                    }
                };
                context.emit(result.unwrap_or_else(Response::Failed));
            },
        );
        if let Some(wake) = wake {
            worker.set_wake_callback(wake.clone());
        }
        let mut state = Self {
            catalog: Catalog::default(),
            selected: Vec::new(),
            status: None,
            verified: None,
            error: None,
            worker,
        };
        state.refresh();
        state
    }

    pub fn refresh(&mut self) {
        self.start(Request::Refresh, "正在获取模型列表…");
    }

    pub fn download(&mut self) {
        if !self.selected.is_empty() {
            self.start(Request::Download(self.selected.clone()), "正在准备模型…");
        }
    }

    fn start(&mut self, request: Request, message: &str) {
        if self.status.is_some() {
            return;
        }
        if self.worker.send_latest(request).is_ok() {
            self.error = None;
            self.status = Some(message.into());
        } else {
            self.error = Some("无法启动下载任务，请重新打开模型列表。".into());
        }
    }

    pub fn is_selected(&self, model: &Model) -> bool {
        self.selected
            .iter()
            .any(|m| m.kind == model.kind && m.id() == model.id())
    }

    pub fn toggle(&mut self, index: usize) {
        let model = &self.catalog.models[index];
        let selected = self.is_selected(model);
        self.selected.retain(|m| m.kind != model.kind);
        if !selected {
            self.selected.push(model.clone());
        }
    }

    fn update(&mut self, catalog: Catalog, form: &ModelForm) {
        let mut selected = Vec::new();
        for kind in Kind::ALL {
            let path = match kind {
                Kind::Detector => &form.detector,
                Kind::Ocr => &form.ocr,
            };
            let mut choices = catalog.models.iter().filter(|model| model.kind == kind);
            let pick = if self.catalog.models.iter().any(|m| m.kind == kind) {
                choices.find(|model| self.is_selected(model))
            } else {
                choices.min_by_key(|model| {
                    (
                        model_path_label(model.path()) != *path,
                        model.download_size(),
                    )
                })
            };
            if let Some(model) = pick {
                selected.push(model.clone());
            }
        }
        self.selected = selected;
        self.catalog = catalog;
        self.status = None;
    }
}

impl ModelForm {
    fn apply(&mut self, models: &[Model]) {
        self.managed = None;
        for model in models {
            match model.kind {
                Kind::Detector => self.detector = model_path_label(model.path()),
                Kind::Ocr => {
                    self.ocr = model_path_label(model.path());
                    self.vocab = model.vocabulary().map(model_path_label).unwrap_or_default();
                }
            }
        }
    }
}

impl Workspace {
    pub(crate) fn browse_models(&mut self) {
        if let Some(paths) = &self.paths {
            self.errors.feedback = "";
            self.models.downloads = Some(Downloads::new(&paths.data, self.models.wake.as_ref()));
        }
    }

    pub(crate) fn poll_downloads(&mut self) -> bool {
        let Some(picker) = &mut self.models.downloads else {
            return false;
        };
        let mut changed = false;
        let responses = picker.worker.drain().collect::<Vec<_>>();
        for response in responses {
            changed = true;
            match response {
                Response::Catalog(mut catalog) => {
                    for warning in &mut catalog.warnings {
                        *warning = self.providers.redact(warning);
                        self.errors.push("ModelScope", warning.clone());
                    }
                    picker.update(catalog, &self.models.form);
                }
                Response::Progress(status, done, total) => {
                    picker.verified = Some((done, total));
                    picker.status = Some(status);
                }
                Response::Failed(error) => {
                    let error = self.providers.redact(&error);
                    self.errors.push("ModelScope", error.clone());
                    picker.verified = None;
                    picker.error = Some(error);
                    picker.status = None;
                }
                Response::Downloaded(models) => {
                    self.toast.notify("所选文件已校验");
                    self.models.form.apply(&models);
                    self.models.downloads = None;
                    self.models.error = None;
                    if models.len() == Kind::ALL.len() {
                        self.save_models();
                    } else {
                        self.message = "已填入所选模型，请确认其他路径后加载并保存。".into();
                    }
                    return true;
                }
            }
        }
        changed
    }
}
