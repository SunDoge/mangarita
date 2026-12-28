//! File operations keep their revision guards across native pickers and background jobs.
use super::*;

pub(super) enum OpenRequest {
    Path(PathBuf),
    Picker { folder: bool },
}

#[derive(Default)]
pub(super) struct DocumentState {
    pub path: Option<PathBuf>,
    revision: u64,
    saved_revision: u64,
    pub saving_revision: Option<u64>,
    opening_revision: Option<u64>,
    pub pending_open: Option<OpenRequest>,
    pub confirming: bool,
    pub error: Option<String>,
}

impl DocumentState {
    pub fn opening(&self) -> bool {
        self.opening_revision.is_some()
    }

    pub fn dirty(&self) -> bool {
        self.revision != self.saved_revision
    }

    pub fn changed(&mut self) {
        self.revision += 1;
    }

    pub fn cancel_io(&mut self) {
        self.saving_revision = None;
        self.opening_revision = None;
        self.pending_open = None;
        self.confirming = false;
    }

    /// Only follow a deferred open when the saved snapshot still matches the editor.
    pub fn finish_io(&mut self) -> Option<OpenRequest> {
        self.opening_revision = None;
        let saved = self.saving_revision.take()?;
        let request = self.pending_open.take();
        request.filter(|_| self.saved_revision == saved && !self.dirty())
    }
}

#[derive(Default)]
pub(super) struct HomeState {
    pub history: settings::History,
    pub history_error: Option<String>,
    pub path: String,
}

impl Workspace {
    pub fn open(&mut self, path: PathBuf) {
        self.request_open(OpenRequest::Path(path));
    }

    pub(super) fn pick_open(&mut self, folder: bool) {
        if !self.foreground.busy() {
            self.request_open(OpenRequest::Picker { folder });
        }
    }

    fn request_open(&mut self, request: OpenRequest) {
        if self.document.dirty() {
            self.document.pending_open = Some(request);
            self.document.confirming = true;
        } else {
            self.open_document(request);
        }
    }

    pub(super) fn open_document(&mut self, request: OpenRequest) {
        let reload_model = matches!(self.foreground, Foreground::LoadingModels);
        self.cancel();
        self.models.auto_load |= reload_model;
        self.document.error = None;
        self.document.opening_revision = Some(self.document.revision);
        match request {
            OpenRequest::Path(path) => self.start(Job::Open(path)),
            OpenRequest::Picker { folder } => self.queue_picker(if folder {
                Picker::OpenFolder
            } else {
                Picker::OpenFile
            }),
        }
    }

    pub(super) fn save_project(&mut self, save_as: bool) {
        if self.foreground.busy() || self.project.pages.is_empty() {
            return;
        }
        self.document.error = None;
        if let Some(path) = &self.document.path
            && !save_as
        {
            self.start(Job::Save(self.project.clone(), path.clone()));
        } else {
            let stem = self
                .document
                .path
                .as_ref()
                .or_else(|| self.current().map(|page| &page.path))
                .and_then(|path| path.file_stem())
                .map_or_else(|| "comic".into(), |stem| stem.to_string_lossy());
            self.queue_picker(Picker::Save(self.project.clone(), format!("{stem}.manga")));
        }
        self.document.saving_revision = Some(self.document.revision);
    }

    pub(super) fn go_to_page(&mut self, index: usize) -> bool {
        if self.foreground.busy() || index == self.editor.page {
            return false;
        }
        let Some(page) = self.project.pages.get(index).cloned() else {
            return false;
        };
        self.document.error = None;
        self.start(Job::Load(page));
        true
    }

    fn record_recent(&mut self, recent: settings::Recent) {
        self.home.history.record(recent);
        self.save_history();
    }

    pub(super) fn save_history(&self) {
        if let Some(paths) = &self.paths {
            self.worker.service(Job::SaveHistory {
                path: paths.data.join("history.json"),
                history: self.home.history.clone(),
            });
        }
    }

    pub(super) fn project_saved(&mut self, path: PathBuf) {
        if let Some(revision) = self.document.saving_revision {
            self.document.saved_revision = revision;
            self.document.path = Some(path.clone());
            self.record_recent(settings::Recent {
                path: path.clone(),
                kind: settings::RecentKind::Project,
            });
            if self.document.dirty() {
                self.document.pending_open = None;
                self.message = "已保存先前版本；保存期间产生的新更改仍待保存。".into();
            } else {
                self.toast.notify("工程已保存");
                self.message = format!("工程已保存：{}", path.display());
            }
        }
    }

    pub(super) fn project_opened(
        &mut self,
        project: Project,
        recent: settings::Recent,
        first: worker::Loaded,
    ) {
        if self.document.opening_revision != Some(self.document.revision) {
            self.message = "打开期间产生了新更改，已保留当前工程。".into();
            self.errors.push("打开漫画", self.message.clone());
            self.document.error = Some(self.message.clone());
            return;
        }
        self.recognition.clear();
        self.router.go(Screen::Reader);
        self.document = DocumentState {
            path: (recent.kind == settings::RecentKind::Project).then(|| recent.path.clone()),
            ..Default::default()
        };
        self.record_recent(recent);
        self.project = project;
        if self.recognition.auto_detect {
            self.editor.editing = true;
        }
        self.editor.page = 0;
        self.thumbnails = Default::default();
        self.select(None);
        self.load_page(first);
        self.request_thumbnails(0..self.project.pages.len().min(6));
        self.message = format!("已打开 {} 页", self.project.pages.len());
    }

    pub(super) fn load_page(&mut self, loaded: worker::Loaded) {
        let Some(index) = self
            .project
            .pages
            .iter()
            .position(|page| page.id == loaded.id)
        else {
            return;
        };
        if index != self.editor.page {
            if let Some(old) = self.project.pages.get(self.editor.page) {
                self.thumbnails.leave(old, self.editor.page);
            }
            self.editor.page = index;
            self.select(None);
        }
        self.canvas.set_page(loaded.id, loaded.image);
        let has_regions = self.current().is_some_and(|page| !page.regions.is_empty());
        self.canvas.reset_tool(self.editor.editing, has_regions);
        if self.editor.selected.is_none() {
            let first = self.current().and_then(|p| p.regions.first()).map(|r| r.id);
            self.select(first);
        }
        self.sync_regions();
        self.thumbnails.insert(loaded.id, &loaded.thumbnail);
        self.canvas.pending_fill = self.current().is_some_and(has_translations);
        let page = &self.project.pages[index];
        self.recognition.schedule_page(page);
        if self.models.blocked
            && (self.recognition.detection_pending()
                || recognition::Recognition::idle_ocr_tickets(page)
                    .next()
                    .is_some())
            && let Some(error) = self.models.error.clone()
        {
            self.show_model_error(error);
        }
    }
}
