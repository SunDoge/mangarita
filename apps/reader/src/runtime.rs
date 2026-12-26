//! The host drains worker events before scheduling more work. The individual
//! handlers own validation and updates for their part of the workspace.
use super::*;

/// Exactly one operation owns the reader controls. History, thumbnails and
/// model suggestions run independently and never disable the reader.
#[derive(Default)]
pub(super) enum Foreground {
    #[default]
    Idle,
    Working,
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
        matches!(self, Self::Working | Self::LoadingModels)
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
        self.foreground = match &job {
            Job::LoadDetector(_) | Job::LoadModels { .. } => {
                self.models.error = None;
                // Attempt a given configuration only once, even if the native load fails.
                self.models.auto_load = false;
                Foreground::LoadingModels
            }
            Job::SaveProviders { .. } => Foreground::SavingProviders,
            _ => Foreground::Working,
        };
        self.message = match &job {
            Job::Open(_) => "正在打开漫画…",
            Job::Load(_) => "正在读取页面…",
            Job::SaveProviders { .. } => "正在保存翻译服务商…",
            Job::Save(_, _) => "正在保存工程…",
            Job::Export(..) => "正在导出 PNG…",
            Job::LoadDetector(_) => "正在加载检测模型…",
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
        let mut changed = self.canvas_events();
        changed |= self.canvas.scale_changed();
        changed |= self.providers.poll_catalog();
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
                self.message = error.clone();
                self.models.error = Some(error);
                self.router.go(Screen::Settings);
            }
            Event::ModelLoadFailed { error, .. } => self.show_model_error(error),
            Event::HistorySaved(result) => {
                self.home.history_error = result
                    .err()
                    .map(|error| format!("无法保存最近记录：{error}"));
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
