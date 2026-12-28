//! Detection and OCR scheduling are scoped to the currently open document.
use super::*;
use std::collections::HashSet;

pub(super) struct Recognition {
    pub auto_detect: bool,
    pub auto_ocr: bool,
    pending: Option<(u64, bool)>,
    detected: HashSet<u64>,
}

impl Default for Recognition {
    fn default() -> Self {
        Self {
            auto_detect: true,
            auto_ocr: true,
            pending: None,
            detected: HashSet::new(),
        }
    }
}

impl Recognition {
    pub fn clear(&mut self) {
        self.pending = None;
        self.detected.clear();
    }

    pub fn schedule_page(&mut self, page: &Page) {
        self.pending =
            (self.auto_detect && page.regions.is_empty() && !self.detected.contains(&page.id))
                .then_some((page.id, false));
    }

    pub fn cancel_pending(&mut self) {
        self.pending = None;
    }

    pub fn detection_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn idle_ocr_tickets(page: &Page) -> impl Iterator<Item = manga_core::Ticket> + '_ {
        page.regions
            .iter()
            .filter(|region| region.ocr == Status::Idle)
            .map(|region| manga_core::Ticket {
                page: page.id,
                region: region.id,
                revision: region.revision,
            })
    }

    pub fn retry(&mut self, page: &mut Page) {
        if !self.detected.contains(&page.id)
            && page.regions.iter().all(|r| r.origin == Origin::Manual)
        {
            self.pending = Some((page.id, false));
        }
        for region in &mut page.regions {
            if matches!(region.ocr, Status::Failed(_)) {
                region.ocr = Status::Idle;
            }
        }
    }
}

impl Workspace {
    pub(super) fn detect_current(&mut self) {
        if self.models.blocked {
            self.router.go(Screen::Settings);
            return;
        }
        let Some(page) = self.current() else {
            return;
        };
        self.recognition.pending = Some((page.id, true));
        self.models.auto_load = !self.models.ready(&self.model);
        self.run_automatic_step();
    }

    fn detect_job(&self, page: &Page, refresh: bool) -> Job {
        let spec = self.models.detector(&self.model);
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

    fn start_workflow(&mut self, regions: Vec<manga_core::Ticket>, mode: Workflow) {
        if regions.is_empty() {
            return;
        }
        let api = if mode == Workflow::OcrOnly {
            None
        } else {
            match self.providers.api() {
                Ok(api) => Some(api),
                Err(error) => {
                    self.record_error("翻译服务商", &error);
                    self.message = error.clone();
                    if let Some(index) = self.providers.saved.index() {
                        self.open_provider_settings();
                        self.providers.edit(index);
                        self.providers.error = Some(error);
                    } else if self.providers.saved.enabled().next().is_none() {
                        self.open_provider_settings();
                        if self.providers.saved.entries().is_empty() {
                            self.providers.add();
                        }
                    }
                    return;
                }
            }
        };
        // Take the worker's snapshot only when a job will actually run.
        let Some(target) = self.project.pages.get_mut(self.editor.page) else {
            return;
        };
        let page = target.clone();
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
        self.start(Job::Remote {
            page,
            regions,
            mode,
            config: worker::Remote {
                api,
                page_context: false,
                ocr: self.models.ocr(),
            },
        });
    }

    pub(super) fn run_automatic_step(&mut self) {
        if self.foreground.busy() || self.models.blocked {
            return;
        }
        if let Some((id, refresh)) = self.recognition.pending
            && let Some(page) = self.current()
            && id == page.id
            && self.models.ready(&self.model)
        {
            let job = self.detect_job(page, refresh);
            self.recognition.pending = None;
            self.start(job);
            return;
        }
        if self.models.auto_load
            && self.recognition.pending.is_some()
            && !self.models.ready(&self.model)
            && !self.model.is_empty()
        {
            if self.models.needs_setup && matches!(Path::new(&self.model).try_exists(), Ok(false)) {
                self.recognition.cancel_pending();
                self.models.blocked = true;
                self.message = "首次识别前，请从 ModelScope 下载模型或选择本地模型目录。".into();
                self.router.go(Screen::Settings);
                return;
            }
            self.start(Job::LoadDetector(self.models.detector(&self.model)));
            return;
        }
        if self.recognition.auto_ocr
            && let Some(page) = self.current()
        {
            let tickets = Recognition::idle_ocr_tickets(page).collect();
            self.start_workflow(tickets, Workflow::OcrOnly);
        }
    }

    pub(super) fn reset_running(&mut self, error: Option<&str>) {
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

    pub(super) fn translate_all(&mut self) {
        if self.foreground.busy() {
            return;
        }
        let Some(page) = self.current() else {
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
        self.start_workflow(regions, Workflow::TextToTranslation);
    }

    pub(super) fn detected(
        &mut self,
        id: u64,
        detections: Vec<manga_inference::Detection>,
        cached: bool,
    ) {
        self.recognition.pending = None;
        self.recognition.detected.insert(id);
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
                self.document.changed();
            }
        }
        if self.current().is_some_and(|page| page.id == id) {
            self.canvas.invalidate();
            let has_boxes = self.current().is_some_and(|page| !page.regions.is_empty());
            self.canvas.reset_tool(self.editor.editing, has_boxes);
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
}
