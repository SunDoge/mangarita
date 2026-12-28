//! The host drains worker events before scheduling more work. The individual
//! handlers own validation and updates for their part of the workspace.
use super::*;

/// Exactly one operation owns the reader controls. History, thumbnails and
/// model suggestions run independently and never disable the reader.
#[derive(Default)]
pub(super) enum Foreground {
    #[default]
    Idle,
    Working(&'static str),
    LoadingModels,
    SavingProviders,
    Picking {
        picker: Picker,
        reply: Option<dialogs::Reply>,
    },
}

impl Foreground {
    pub fn busy(&self) -> bool {
        !matches!(self, Self::Idle)
    }

    pub fn can_cancel(&self) -> bool {
        matches!(self, Self::Working(_) | Self::LoadingModels)
    }
}

impl Workspace {
    pub(super) fn start(&mut self, job: Job) {
        if let Job::Preview(page, _) = &job
            && !has_translations(page)
        {
            self.message = "当前页没有译文；请先翻译或选中区域输入译文。".into();
            return;
        }
        self.canvas.pending_fill = false;
        let (foreground, message) = match &job {
            Job::LoadDetector(_) => (Foreground::LoadingModels, "正在加载检测模型…"),
            Job::LoadModels { .. } => (Foreground::LoadingModels, "正在加载本地模型…"),
            Job::SaveProviders { .. } => (Foreground::SavingProviders, "正在保存翻译服务商…"),
            Job::Open(_) => (Foreground::Working("打开漫画"), "正在打开漫画…"),
            Job::Load(_) => (Foreground::Working("读取页面"), "正在读取页面…"),
            Job::Save(..) => (Foreground::Working("保存工程"), "正在保存工程…"),
            Job::Export(..) => (Foreground::Working("导出 PNG"), "正在导出 PNG…"),
            Job::Detect { .. } => (Foreground::Working("文字检测"), "正在检测本页文字区域…"),
            Job::Preview(..) => (Foreground::Working("译文回填"), "正在排版译文…"),
            Job::Remote {
                mode: Workflow::OcrOnly,
                ..
            } => (Foreground::Working("文字识别"), "正在识别文字…"),
            Job::Remote { .. } => (Foreground::Working("翻译"), "正在翻译本页…"),
            Job::SaveHistory { .. } => (Foreground::Working("最近记录"), "正在保存最近记录…"),
        };
        if matches!(foreground, Foreground::LoadingModels) {
            self.models.error = None;
            // Attempt a given configuration only once, even if the native load fails.
            self.models.auto_load = false;
        }
        self.foreground = foreground;
        self.message = message.into();
        self.worker.send(job);
    }

    pub(super) fn cancel(&mut self) {
        self.foreground = Foreground::Idle;
        self.document.cancel_io();
        self.canvas.pending_fill = false;
        self.recognition.cancel_pending();
        self.worker.cancel();
        self.reset_running(None);
        self.message = "已取消；正在执行的请求完成后会丢弃旧结果。".into();
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = self.canvas_events() | std::mem::take(&mut self.errors.changed);
        changed |= self.canvas.scale_changed();
        if self.providers.poll_catalog() {
            self.log_catalog_error();
            changed = true;
        }
        changed |= self.poll_downloads();
        let mut open_after_save = None;
        for event in self.worker.poll() {
            changed = true;
            if let Some(request) = self.apply_event(event) {
                open_after_save = Some(request);
            }
        }
        if let Some(request) = open_after_save {
            self.open_document(request);
            return true;
        }
        if self.document.confirming || self.models.downloads.is_some() || self.is_busy() {
            return changed;
        }
        if self.canvas.pending_fill {
            self.canvas.pending_fill = false;
            if let Some(page) = self.current() {
                self.start_preview(page.clone());
                changed = true;
            }
        }
        self.run_automatic_step();
        if !self.is_busy()
            && self.recognition.detection_pending()
            && !self.models.ready(&self.model)
            && !self.models.auto_load
            && !self.models.blocked
        {
            self.show_model_error("检测模型不可用。请选择模型目录，再加载并保存。".into());
            return true;
        }
        changed || self.is_busy()
    }

    // Finish draining the current batch before replacing the document.
    fn apply_event(&mut self, event: Event) -> Option<document::OpenRequest> {
        match event {
            Event::DetectorLoaded(detector) => self.models_loaded(detector, None),
            Event::ModelsLoaded { detector, ocr } => self.models_loaded(detector, Some(ocr)),
            Event::ModelLoadFailed {
                error,
                attempted_save: true,
            } => {
                self.record_error("本地模型", &error);
                self.message = error.clone();
                self.models.error = Some(error);
                self.router.go(Screen::Settings);
            }
            Event::ModelLoadFailed { error, .. } => self.show_model_error(error),
            Event::HistorySaved(result) => {
                self.home.history_error = result
                    .err()
                    .map(|error| format!("无法保存最近记录：{error}"));
                if let Some(error) = &self.home.history_error {
                    self.errors.push("最近记录", self.providers.redact(error));
                }
            }
            Event::ProvidersSaved(providers) => self.providers_saved(providers),
            Event::ApiUsage { usage, failed } => self.usage.record(usage.as_ref(), failed),
            Event::Saved(path) => self.project_saved(path),
            Event::Opened {
                project,
                recent,
                first,
            } => self.project_opened(project, recent, first),
            Event::Thumbnail { epoch, page, bytes } => {
                if epoch == self.worker.thumbnail_generation()
                    && self.project.pages.iter().any(|p| p.id == page)
                {
                    self.thumbnails.receive(page, bytes);
                }
            }
            Event::Loaded(loaded) => {
                self.load_page(loaded);
                self.message = format!(
                    "第 {} / {} 页",
                    self.editor.page + 1,
                    self.project.pages.len()
                );
            }
            Event::Detected {
                page,
                regions,
                cached,
            } => self.detected(page, regions, cached),
            Event::Source(ticket, value) => self.accept_source(ticket, value),
            Event::SourceDirection(ticket, direction) => self.accept_direction(ticket, direction),
            Event::Translations(sources, entries) => {
                self.apply_translations(&sources, entries);
            }
            Event::Preview {
                page,
                regions,
                size,
                scene,
                failures,
            } => {
                self.apply_preview(page, &regions, size, scene, &failures);
            }
            Event::Message(message) => self.message = message,
            Event::Failed(error) => self.job_failed(error),
            Event::Done => {
                self.foreground = Foreground::Idle;
                self.reset_running(None);
                return self.document.finish_io();
            }
        }
        None
    }

    fn job_failed(&mut self, error: String) {
        let source = match self.foreground {
            Foreground::Working(source) => source,
            Foreground::SavingProviders => "翻译服务商",
            Foreground::LoadingModels => "本地模型",
            _ => "后台任务",
        };
        self.record_error(source, &error);
        if matches!(self.foreground, Foreground::SavingProviders) {
            self.providers.error = Some(error.clone());
        }
        self.canvas.pending_fill = false;
        self.recognition.cancel_pending();
        self.reset_running(Some(&error));
        if self.document.opening() {
            self.document.error = Some(error.clone());
        }
        self.message = error;
    }
}
