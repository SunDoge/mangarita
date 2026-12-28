//! Page selection and live editor buffers. The project owns the versioned source text.
use super::*;

/// A text commit and a selection click may arrive in the same frame.
/// Apply these changes to the old selection before handling the click.
#[derive(Default)]
pub(super) struct Edits {
    pub source: bool,
    pub translation: bool,
    pub direction: Option<manga_core::WritingDirection>,
}

pub(super) enum EditResult {
    Unchanged,
    Changed,
    Reflow,
}

pub(super) struct Editor {
    pub page: usize,
    pub selected: Option<u64>,
    pub source: String,
    pub translation: String,
    pub editing: bool,
    pub pages_collapsed: bool,
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            page: 0,
            selected: None,
            source: String::new(),
            translation: String::new(),
            editing: true,
            pages_collapsed: false,
        }
    }
}

impl Editor {
    pub fn selected_region<'a>(&self, project: &'a Project) -> Option<&'a Region> {
        let id = self.selected?;
        project
            .pages
            .get(self.page)?
            .regions
            .iter()
            .find(|r| r.id == id)
    }

    fn select(&mut self, project: &Project, id: Option<u64>) {
        self.selected = id;
        self.source.clear();
        self.translation.clear();
        if let Some(region) = self.selected_region(project) {
            self.source.clone_from(&region.source);
            self.translation.clone_from(&region.translation);
        }
    }

    pub fn commit(&mut self, project: &mut Project, edits: Edits) -> EditResult {
        if !edits.source && !edits.translation && edits.direction.is_none() {
            return EditResult::Unchanged;
        }
        let Some(region) = project
            .pages
            .get_mut(self.page)
            .and_then(|p| p.regions.iter_mut().find(|r| Some(r.id) == self.selected))
        else {
            return EditResult::Unchanged;
        };
        let revision = region.revision;
        if edits.source && region.source != self.source {
            region.edit_source(self.source.clone());
            if !edits.translation {
                self.translation.clear();
            }
        }
        if edits.translation && region.translation != self.translation {
            region.edit_translation(self.translation.clone());
        }
        if let Some(direction) = edits.direction
            && region.set_writing_direction(direction)
        {
            EditResult::Reflow
        } else if region.revision != revision {
            EditResult::Changed
        } else {
            EditResult::Unchanged
        }
    }
}

impl Workspace {
    pub(super) fn add_region(&mut self) {
        let Some(page) = self.current() else { return };
        let (w, h) = (page.width as f32, page.height as f32);
        self.editor.editing = true;
        self.canvas.state.set_tool(CanvasTool::Select);
        self.insert_manual_region(Rect([w * 0.35, h * 0.25, w * 0.65, h * 0.5]));
    }

    pub(super) fn select(&mut self, id: Option<u64>) {
        self.editor.select(&self.project, id);
    }

    pub(super) fn insert_manual_region(&mut self, rect: Rect) {
        let id = self.project.id();
        if let Some(page) = self.project.pages.get_mut(self.editor.page) {
            page.regions
                .push(Region::new(id, rect, Origin::Manual, None));
            self.document.changed();
            self.select(Some(id));
            self.sync_regions();
        }
    }

    pub(super) fn delete_region(&mut self, id: u64) {
        self.canvas.invalidate();
        if let Some(page) = self.project.pages.get_mut(self.editor.page) {
            let before = page.regions.len();
            page.regions.retain(|region| region.id != id);
            if page.regions.len() != before {
                self.document.changed();
            }
        }
        self.select(None);
        self.sync_regions();
    }

    pub(super) fn apply_translations(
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
            self.errors.push("翻译", self.message.clone());
            return false;
        }
        if !entries.is_empty() {
            self.document.changed();
        }
        for (ticket, value) in entries {
            let region = self.project.accept(ticket).expect("validated revision");
            if value.trim().is_empty() {
                region.translate = Status::Failed("服务未读出这个区域".into());
                self.record_error(
                    "翻译",
                    &format!("区域 {}：服务未读出这个区域", ticket.region),
                );
                continue;
            }
            region.translation = value;
            region.translate = Status::Done;
            if self.editor.selected == Some(ticket.region) {
                self.editor.translation.clone_from(&region.translation);
            }
        }
        self.canvas.invalidate();
        self.canvas.pending_fill = true;
        true
    }

    pub(super) fn accept_source(&mut self, ticket: manga_core::Ticket, value: String) {
        if let Some(r) = self.project.accept(ticket) {
            r.source = value;
            r.ocr = Status::Done;
            if self.editor.selected == Some(ticket.region) {
                self.editor.source.clone_from(&r.source);
            }
            self.document.changed();
        }
    }

    pub(super) fn accept_direction(
        &mut self,
        ticket: manga_core::Ticket,
        direction: manga_core::WritingDirection,
    ) {
        if let Some(region) = self.project.accept(ticket)
            && region.source_direction != direction
        {
            region.source_direction = direction;
            self.document.changed();
        }
    }
}
