//! Bind the reader's independent panels to the workspace and apply their actions.
use super::*;
use crate::pages::tool_button;
use plico_ui::SelectionState;

mod canvas_view;
mod inspector;
mod rail;
mod toolbar;

const TOOLBAR_HEIGHT: f32 = 52.;
const PAGES_WIDTH: f32 = 184.;
const INSPECTOR_WIDTH: f32 = 328.;
const PANE_HEADER: f32 = 48.;

#[derive(Default)]
struct PageStats {
    total: usize,
    ocr: usize,
    translated: usize,
    has_source: bool,
}

impl PageStats {
    fn collect(page: &Page) -> Self {
        let mut stats = Self {
            total: page.regions.len(),
            ..Self::default()
        };
        for region in &page.regions {
            stats.has_source |= !region.source.trim().is_empty();
            stats.ocr += usize::from(region.ocr == Status::Done);
            stats.translated += usize::from(!region.translation.trim().is_empty());
        }
        stats
    }
}

impl Workspace {
    #[component]
    #[rustfmt::skip]
    pub(super) fn reader(&mut self, ui: &mut Ui<'_>, width: f32, height: f32) {
        let Some(page) = self.current() else {
            return;
        };
        let stats = PageStats::collect(page);
        if let Some(action) = self.toolbar(page, &stats).show(ui) {
            self.toolbar_action(action);
            ui.request_rebuild();
        }
        let sidebar = self.project.pages.len() > 1 && !self.editor.pages_collapsed;
        let canvas_width = width - INSPECTOR_WIDTH - if sidebar { PAGES_WIDTH } else { 0. };
        let body = height - TOOLBAR_HEIGHT;
        row().width_full().height(body).align(Align::Stretch).show(ui, |ui| {
            if sidebar {
                self.page_rail(ui);
            }
            let canvas = canvas_view::CanvasView {
                canvas: &self.canvas,
                stats: &stats,
                busy: self.foreground.busy(),
            };
            if let Some(action) = canvas.show(ui, canvas_width.max(320.), body) {
                match action {
                    canvas_view::Action::Tool(tool) => self.set_tool(tool),
                    canvas_view::Action::Preview => self.preview_current(),
                    canvas_view::Action::Restore => self.canvas.restore_original(),
                }
                ui.request_rebuild();
            }
            self.proofreader(ui, body, stats.translated > 0);
        });
    }

    fn toolbar<'a>(&'a self, page: &'a Page, stats: &PageStats) -> toolbar::Toolbar<'a> {
        let saved = &self.providers.saved;
        toolbar::Toolbar {
            path: self.document.path.as_ref().unwrap_or(&page.path),
            dirty: self.document.dirty(),
            page: self.editor.page,
            count: self.project.pages.len(),
            size: [page.width, page.height],
            collapsed: self.editor.pages_collapsed,
            editing: self.editor.editing,
            busy: self.foreground.busy(),
            can_cancel: self.foreground.can_cancel(),
            has_source: stats.has_source,
            providers: toolbar::ProviderPicker {
                options: saved
                    .enabled()
                    .map(|(i, p)| SelectOption::new(&p.name, Some(i), &p.name))
                    .collect(),
                selected: saved.index(),
                empty: saved.entries().is_empty(),
                read_only: self.paths.is_none(),
            },
        }
    }

    fn toolbar_action(&mut self, action: toolbar::Action) {
        use toolbar::Action;
        match action {
            Action::TogglePages => self.editor.pages_collapsed = !self.editor.pages_collapsed,
            Action::ConfigureProviders => {
                self.open_provider_settings();
                if self.providers.saved.entries().is_empty() {
                    self.providers.add();
                }
            }
            Action::SelectProvider(index) => self.choose_provider(index),
            Action::Translate => self.translate_all(),
            Action::ToggleEditing => {
                self.editor.editing = !self.editor.editing;
                self.canvas.state.set_tool(if self.editor.editing {
                    CanvasTool::Select
                } else {
                    CanvasTool::Pan
                });
                self.sync_regions();
            }
            Action::Cancel => self.cancel(),
            Action::Save => self.save_project(false),
            Action::SaveAs => self.save_project(true),
            Action::Export => {
                if let Some(page) = self.current() {
                    self.queue_picker(Picker::Export(page.clone(), self.canvas.font_size as f32));
                }
            }
        }
    }

    #[component]
    fn page_rail(&mut self, ui: &mut Ui<'_>) {
        let rail = rail::PageRail {
            pages: &self.project.pages,
            current: self.editor.page,
            thumbnails: &self.thumbnails.images,
            busy: self.foreground.busy(),
        };
        let output = rail.show(ui);
        self.request_thumbnails(output.rendered);
        if let Some(index) = output.selected {
            self.go_to_page(index);
        }
    }

    #[component]
    fn proofreader(&mut self, ui: &mut Ui<'_>, height: f32, can_preview: bool) {
        let mut inspector = inspector::Inspector {
            page: &self.project.pages[self.editor.page],
            selected: self.editor.selected_region(&self.project),
            busy: self.foreground.busy(),
            can_preview,
            usage: &self.usage,
            source: &mut self.editor.source,
            translation: &mut self.editor.translation,
            font_size: &mut self.canvas.font_size,
        };
        let output = inspector.show(ui, height);
        if output.action.is_some() {
            ui.request_rebuild();
        }
        self.apply_inspector(output);
    }

    fn apply_inspector(&mut self, output: inspector::Output) {
        use crate::editor::EditResult;
        use inspector::Action;
        let result = self.editor.commit(&mut self.project, output.edits);
        let changed = !matches!(result, EditResult::Unchanged);
        if changed {
            self.document.changed();
        }
        if changed || output.font_changed {
            self.canvas.invalidate();
        }
        if matches!(result, EditResult::Reflow) {
            self.canvas.pending_fill = true;
        }
        let Some(action) = output.action else {
            return;
        };
        match action {
            Action::Add => self.add_region(),
            Action::Draw => self.set_tool(CanvasTool::Draw),
            Action::Select(id) => {
                self.select(Some(id));
                if self.editor.editing {
                    self.sync_regions();
                } else {
                    self.set_tool(CanvasTool::Select);
                }
            }
            Action::Settings => self.open_provider_settings(),
            Action::Delete(id) => self.delete_region(id),
            Action::Detect => self.detect_current(),
            Action::Preview => self.preview_current(),
        }
    }

    fn set_tool(&mut self, tool: CanvasTool) {
        self.editor.editing = true;
        self.canvas.state.set_tool(tool);
        self.sync_regions();
    }

    fn preview_current(&mut self) {
        if let Some(page) = self.current() {
            self.start_preview(page.clone());
        }
    }
}

// Keep Nova's selected/hover colors and inset keyboard ring on taller, two-line rows.
fn list_row(label: String, selected: bool, height: f32) -> plico_tree::widgets::Button<'static> {
    nova::sidebar_item(label, SelectionState::new(selected, false), 0)
        .height(height)
        .min_height(height)
        .max_height(height)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{canvas_tests::fixture, editor::Edits};

    #[test]
    fn a_final_edit_belongs_to_the_previous_selection() {
        let (mut app, _) = fixture();
        let next = app.project.id();
        let mut second = Region::new(next, Rect([10., 100., 60., 150.]), Origin::Manual, None);
        second.source = "second".into();
        second.translation = "下一格".into();
        app.project.pages[0].regions.push(second);

        app.editor.source = "corrected".into();
        app.apply_inspector(inspector::Output {
            edits: Edits {
                source: true,
                ..Default::default()
            },
            action: Some(inspector::Action::Select(next)),
            ..Default::default()
        });

        let regions = &app.project.pages[0].regions;
        assert_eq!(regions[0].source, "corrected");
        assert!(regions[0].translation.is_empty());
        assert!(app.document.dirty());
        assert_eq!(regions[1].source, "second");
        assert_eq!(regions[1].translation, "下一格");
        assert_eq!(app.editor.selected, Some(next));
        assert_eq!(app.editor.source, "second");
        assert_eq!(app.editor.translation, "下一格");
    }
}
