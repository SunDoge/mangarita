use super::*;

impl Workspace {
    pub fn new(model: PathBuf, library: Option<PathBuf>) -> Self {
        Self::with_providers(
            model,
            library,
            ProviderEditor::new(None, settings::environment_key()),
        )
    }

    fn with_providers(model: PathBuf, library: Option<PathBuf>, providers: ProviderEditor) -> Self {
        let model = model.to_string_lossy().into_owned();
        Self {
            models: models::Models::new(&model, library),
            model,
            project: Project::default(),
            document: Default::default(),
            home: Default::default(),
            editor: Default::default(),
            canvas: Default::default(),
            thumbnails: Default::default(),
            recognition: Default::default(),
            providers,
            usage: Default::default(),
            paths: None,
            router: Default::default(),
            foreground: Foreground::Idle,
            worker: Worker::new(),
            errors: Default::default(),
            toast: Default::default(),
            message: "就绪".into(),
        }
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
        let defaults = settings::Settings::default();
        let first_setup = model.is_none()
            && config.model == defaults.model
            && paths.as_ref().is_some_and(|paths| !paths.config.exists());
        let model = model
            .map(settings::resolve_asset)
            .unwrap_or_else(|| settings::installed_asset(&config.model, defaults.model));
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
        let providers = match paths
            .as_ref()
            .map(settings::AppPaths::credentials_file)
            .filter(|path| path.exists())
            .map(|path| settings::Providers::load(&path))
        {
            Some(Ok(book)) => ProviderEditor::new(Some(book), settings::environment_key()),
            Some(Err(error)) => {
                let mut editor = ProviderEditor::default();
                editor.error = Some(format!("{error} 保存将替换原文件。"));
                editor
            }
            None => ProviderEditor::new(None, settings::environment_key()),
        };

        let mut app = Self::with_providers(model, library, providers);
        app.models.needs_setup = first_setup;
        if let Some(error) = &app.providers.error {
            app.errors.push("翻译服务商", app.providers.redact(error));
        }
        app.canvas.font_size = config.font_size;
        let (mut ocr_model, mut ocr_vocab) = (
            settings::resolve_asset(&config.ocr_model),
            settings::resolve_asset(&config.ocr_vocab),
        );
        if !ocr_model.is_file() || !ocr_vocab.is_file() {
            let bundled_model = settings::resolve_asset(defaults.ocr_model);
            let bundled_vocab = settings::resolve_asset(defaults.ocr_vocab);
            if bundled_model.is_file() && bundled_vocab.is_file() {
                (ocr_model, ocr_vocab) = (bundled_model, bundled_vocab);
            }
        }
        app.models.ocr_model = ocr_model;
        app.models.ocr_vocab = ocr_vocab;
        app.models.refresh_form(&app.model, paths.as_ref());
        if let Some(paths) = &paths {
            match settings::History::load(&paths.data.join("history.json")) {
                Ok(history) => app.home.history = history,
                Err(error) => {
                    let detail = format!("无法读取最近记录：{error}");
                    app.record_error("最近记录", &detail);
                    app.home.history_error = Some(detail);
                }
            }
        }
        app.paths = paths;
        app.models.auto_load = true;
        if let Some(warning) = warning {
            app.record_error("读取设置", &warning);
            app.message = warning;
        }
        app
    }

    /// Fixture preview: no user settings, credentials, model loading or network.
    pub fn isolated_preview() -> Self {
        let mut app = Self::with_providers(
            settings::Settings::default().model,
            None,
            ProviderEditor::default(),
        );
        app.editor.editing = false;
        app.recognition.auto_detect = false;
        app.recognition.auto_ocr = false;
        app.models.auto_load = false;
        app
    }

    pub fn for_preview(path: PathBuf, editing: bool) -> Self {
        let mut app = Self::isolated_preview();
        app.editor.editing = editing;
        app.open(path);
        app
    }
}
