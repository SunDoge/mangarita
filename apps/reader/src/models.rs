//! Runtime model selection stays separate from the unsaved form.
use super::*;
mod downloads;
pub(crate) use downloads::Downloads;

#[derive(Default)]
pub(super) struct ModelForm {
    pub managed: Option<[String; 2]>,
    pub detector: String,
    pub ocr: String,
    pub vocab: String,
    pub runtime: String,
}

impl ModelForm {
    pub fn choose_folder(&mut self, path: &Path) {
        self.managed = None;
        self.detector = model_path_label(path.join("text.onnx"));
        self.ocr = model_path_label(path.join("ocr.onnx"));
        let vocab = path.join("ocr-vocab.json");
        let standalone = path.join("vocab.json");
        self.vocab = model_path_label(if !vocab.is_file() && standalone.is_file() {
            standalone
        } else {
            vocab
        });
        let library = path.join(settings::ort_library_filename());
        if library.is_file() {
            self.runtime = model_path_label(library);
        }
    }

    fn resolve(&self, config: PathBuf) -> Result<Job, String> {
        let [detector, ocr, vocab, runtime] =
            [&self.detector, &self.ocr, &self.vocab, &self.runtime]
                .map(|path| settings::pasted_path(path));
        if detector.is_empty() || ocr.is_empty() || vocab.is_empty() {
            return Err("请填写检测模型、OCR 模型和词表路径。".into());
        }
        let library = if runtime.is_empty() {
            settings::default_ort_library()
        } else {
            Some(settings::resolve_asset(runtime))
        };
        Ok(Job::LoadModels {
            detector: worker::ModelSpec {
                model: settings::resolve_asset(detector),
                library: library.clone(),
            },
            ocr: worker::OcrSpec {
                model: settings::resolve_asset(ocr),
                vocab: settings::resolve_asset(vocab),
                library,
            },
            save_to: config,
        })
    }
}

#[derive(Default)]
pub(super) struct Models {
    library: Option<PathBuf>,
    loaded: Option<worker::ModelSpec>,
    pub ocr_model: PathBuf,
    pub ocr_vocab: PathBuf,
    pub form: ModelForm,
    pub auto_load: bool,
    pub needs_setup: bool,
    pub blocked: bool,
    pub error: Option<String>,
    pub downloads: Option<Downloads>,
    pub wake: Option<plico_renderer::WakeCallback>,
}

impl Models {
    pub fn new(detector: &str, library: Option<PathBuf>) -> Self {
        let defaults = settings::Settings::default();
        let mut models = Self {
            library: library.filter(|p| !p.as_os_str().is_empty()),
            ocr_model: defaults.ocr_model,
            ocr_vocab: defaults.ocr_vocab,
            ..Self::default()
        };
        models.refresh_form(detector, None);
        models
    }

    pub fn refresh_form(&mut self, detector: &str, paths: Option<&settings::AppPaths>) {
        use manga_service::model_catalog::{Kind, Model};
        let managed = paths.and_then(|paths| {
            let root = paths.data.join("models");
            let text = Model::installed(&root, Kind::Detector, Path::new(detector), None)?;
            let ocr = Model::installed(&root, Kind::Ocr, &self.ocr_model, Some(&self.ocr_vocab))?;
            Some([text.name, ocr.name])
        });
        self.form = ModelForm {
            managed,
            detector: model_path_label(detector),
            ocr: model_path_label(&self.ocr_model),
            vocab: model_path_label(&self.ocr_vocab),
            runtime: self
                .library
                .as_ref()
                .map(model_path_label)
                .unwrap_or_default(),
        };
    }

    pub fn detector(&self, path: &str) -> worker::ModelSpec {
        worker::ModelSpec {
            model: path.trim().into(),
            library: self.library.clone(),
        }
    }

    pub fn ready(&self, path: &str) -> bool {
        self.loaded.as_ref().is_some_and(|loaded| {
            loaded.model == Path::new(path.trim()) && loaded.library == self.library
        })
    }

    pub fn ocr(&self) -> worker::OcrSpec {
        worker::OcrSpec {
            model: self.ocr_model.clone(),
            vocab: self.ocr_vocab.clone(),
            library: self.library.clone(),
        }
    }
}

impl Workspace {
    pub(super) fn save_models(&mut self) {
        let Some(paths) = &self.paths else {
            return;
        };
        match self.models.form.resolve(paths.config.clone()) {
            Ok(job) => self.start(job),
            Err(error) => {
                self.record_error("本地模型", &error);
                self.models.error = Some(error);
            }
        }
    }

    pub(super) fn models_loaded(
        &mut self,
        detector: worker::ModelSpec,
        ocr: Option<worker::OcrSpec>,
    ) {
        let recovering = self.models.blocked;
        self.models.error = None;
        self.models.blocked = false;
        self.models.needs_setup = false;
        self.message = "检测模型已加载。".into();
        if let Some(ocr) = ocr {
            self.toast.notify("模型已加载并保存");
            self.message = "检测和 OCR 模型已加载并保存。".into();
            self.model = detector.model.to_string_lossy().into_owned();
            self.models.library.clone_from(&detector.library);
            self.models.ocr_model = ocr.model;
            self.models.ocr_vocab = ocr.vocab;
            self.models.refresh_form(&self.model, self.paths.as_ref());
            if let Some(page) = self.project.pages.get_mut(self.editor.page) {
                self.recognition.retry(page);
                if recovering && self.router.show(Screen::Settings) {
                    self.router.go(Screen::Reader);
                }
            }
        }
        self.models.loaded = Some(detector);
    }

    pub(super) fn show_model_error(&mut self, error: String) {
        self.recognition.cancel_pending();
        self.canvas.pending_fill = false;
        self.reset_running(Some(&error));
        if !self.models.blocked || self.models.error.as_ref() != Some(&error) {
            self.record_error("本地模型", &error);
        }
        self.message = error.clone();
        self.models.error = Some(error);
        self.models.blocked = true;
        self.router.go(Screen::Settings);
    }
}

fn model_path_label(path: impl AsRef<Path>) -> String {
    settings::portable_asset_path(path)
        .to_string_lossy()
        .into_owned()
}
