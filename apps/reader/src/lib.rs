//! Desktop reader. The workspace coordinates document, editing and service state.
mod canvas;
mod dialogs;
mod document;
mod editor;
mod errors;
mod icons;
mod models;
mod pages;
mod providers;
mod reader_ui;
mod recognition;
mod runtime;
mod startup;
mod thumbnails;
mod usage;

#[cfg(test)]
mod canvas_tests;

use dialogs::Picker;
use manga_core::{Origin, Page, Project, Rect, Region, Status, Workflow};
pub use manga_service::settings;
use manga_service::worker::{self, Event, Job, Worker};
use plico::{ImageAsset, TextBuffer};
use plico_renderer::image::RasterImage;
use plico_renderer::image_canvas::{
    CanvasEvent, CanvasRegion, CanvasTool, ImageCanvas, ImageCanvasState,
};
use plico_tree::prelude::*;
use plico_ui::nova::{self, TextRole};
use providers::ProviderEditor;
use runtime::Foreground;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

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

pub struct Workspace {
    pub project: Project,
    pub model: String,
    document: document::DocumentState,
    home: document::HomeState,
    editor: editor::Editor,
    canvas: canvas::PageCanvas,
    thumbnails: thumbnails::Thumbnails,
    models: models::Models,
    recognition: recognition::Recognition,
    providers: ProviderEditor,
    usage: usage::UsageTotals,
    paths: Option<settings::AppPaths>,
    router: plico::Router<Screen>,
    foreground: Foreground,
    worker: Worker,
    message: String,
    errors: errors::ErrorLog,
    toast: plico_sakuga::StreakToast,
}

impl Workspace {
    pub fn is_busy(&self) -> bool {
        self.foreground.busy()
            || self
                .models
                .downloads
                .as_ref()
                .is_some_and(|d| d.status.is_some())
    }

    pub fn navigate(&mut self, screen: Screen) {
        self.router.go(screen);
    }

    pub fn ensure_preview_ready(&self) -> Result<(), String> {
        let translated = self.current().is_some_and(has_translations);
        if self.canvas.original.is_none() || (translated && self.canvas.preview.is_none()) {
            Err(self.message.clone())
        } else {
            Ok(())
        }
    }

    fn current(&self) -> Option<&Page> {
        self.project.pages.get(self.editor.page)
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
            self.toast.show(ui);
            self.model_dialog(ui);
            self.provider_dialog(ui);
            self.confirm_open_dialog(ui);
            self.errors.dialog(ui);
            self.foreground.show_picker(ui);
        });
    }

    fn on_unhandled_key(&mut self, event: &plico::KeyEvent, _now: std::time::Duration) -> bool {
        use plico::{Modifiers, Shortcut};
        if self.errors.open || self.providers.dialog.is_some() || self.models.downloads.is_some() {
            return false;
        }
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
                    .editor
                    .page
                    .checked_sub(1)
                    .is_some_and(|page| self.go_to_page(page));
            }
            if Shortcut::new("PageDown", Modifiers::empty()).matches(event) {
                return self.go_to_page(self.editor.page + 1);
            }
            return false;
        } else {
            return false;
        }
        true
    }

    fn take_effect(&mut self) -> Option<plico_renderer::platform::EffectRequest> {
        self.errors.effects.pop()
    }

    fn complete_effect(&mut self, completion: plico_renderer::platform::EffectCompletion) {
        self.errors.complete(completion);
    }

    fn poll_updates(&mut self) -> bool {
        self.poll()
    }

    fn set_wake_callback(&mut self, wake: plico_renderer::WakeCallback) {
        self.models.wake = Some(wake.clone());
        self.providers.wake = Some(wake.clone());
        self.worker.wake(wake);
    }
}

fn has_translations(page: &Page) -> bool {
    page.regions
        .iter()
        .any(|region| !region.translation.trim().is_empty())
}
