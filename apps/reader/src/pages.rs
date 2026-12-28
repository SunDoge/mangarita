//! Window chrome, page composition and dispatch of UI actions.
use super::*;

mod chrome;
mod home;
mod model_catalog;
mod model_picker;
mod preferences;
mod provider_dialog;
mod translation;

pub(super) const NAV_HEIGHT: f32 = 56.;
pub(super) const STATUS_HEIGHT: f32 = 32.;

impl Workspace {
    #[component]
    pub(super) fn home_page(&mut self, ui: &mut Ui<'_>, height: f32) {
        let page = self.editor.page;
        let current = self
            .project
            .pages
            .get(page)
            .map(|item| (self.document.path.as_deref().unwrap_or(&item.path), page));
        let mut home = home::HomePage {
            path: &mut self.home.path,
            history: &self.home.history,
            history_error: self.home.history_error.as_deref(),
            current,
            error: self.document.error.as_deref(),
            busy: self.foreground.busy(),
        };
        if let Some(action) = home.show(ui, height) {
            self.home_action(action);
            ui.request_rebuild();
        }
    }

    #[component]
    pub(super) fn empty_reader(&mut self, ui: &mut Ui<'_>, height: f32) {
        if let Some(action) = home::empty_reader(ui, height, self.foreground.busy()) {
            self.home_action(action);
            ui.request_rebuild();
        }
    }

    fn home_action(&mut self, action: home::Action) {
        use home::Action;
        match action {
            Action::File => self.pick_open(false),
            Action::Folder => self.pick_open(true),
            Action::Open(path) => self.open(path),
            Action::ClearHistory => {
                self.home.history.entries.clear();
                self.save_history();
            }
            Action::Resume => {
                self.router.go(Screen::Reader);
            }
        }
    }

    #[component]
    #[rustfmt::skip]
    pub(super) fn settings_page(&mut self, ui: &mut Ui<'_>, height: f32) {
        page_body(ui, height, 800., |ui| {
            column().gap(6.).show(ui, |ui| {
                TextRole::LargeTitle.emphasized().text("设置").show(ui);
                TextRole::Body.text("识别和排版在本机完成。只有主动翻译时才会发送文字。").color(Color::Muted).show(ui);
            });
            let mut models = preferences::ModelSettings {
                form: &mut self.models.form,
                error: self.models.error.as_deref(),
                loading: matches!(self.foreground, Foreground::LoadingModels),
                status: &self.message,
                busy: self.foreground.busy(),
                read_only: self.paths.is_none(),
            };
            match models.show(ui) {
                Some(preferences::Action::Browse) => {
                    self.browse_models();
                    ui.request_rebuild();
                }
                Some(preferences::Action::ChooseFolder) => self.queue_picker(Picker::Models),
                Some(preferences::Action::Save) => self.save_models(),
                None => {}
            }
            self.translation_settings(ui);
        });
    }

    #[component]
    pub(super) fn model_dialog(&mut self, ui: &mut Ui<'_>) {
        use model_catalog::Action;
        let Some(action) =
            model_catalog::dialog(ui, self.models.downloads.as_ref(), self.errors.feedback)
        else {
            return;
        };
        let Some(downloads) = &mut self.models.downloads else {
            return;
        };
        self.errors.feedback = "";
        match action {
            Action::Copy(details) => self.errors.copy(details),
            Action::Refresh => downloads.refresh(),
            Action::Select(index) => downloads.toggle(index),
            Action::Download => downloads.download(),
            Action::Cancel => self.models.downloads = None,
        }
        ui.request_rebuild();
    }

    #[component]
    fn translation_settings(&mut self, ui: &mut Ui<'_>) {
        use translation::Action;
        let reveal = self.providers.reveal.take();
        let list = translation::ProviderList {
            rows: self
                .providers
                .saved
                .entries()
                .iter()
                .map(|p| translation::ProviderRow {
                    name: &p.name,
                    model: &p.model,
                    enabled: p.enabled,
                    status: self.providers.key_status(p),
                })
                .collect(),
            reveal,
            error: if self.providers.dialog.is_none() {
                self.providers.error.as_deref()
            } else {
                None
            },
            busy: self.foreground.busy(),
            read_only: self.paths.is_none(),
            can_return: !self.project.pages.is_empty(),
        };
        let Some(action) = list.show(ui) else {
            return;
        };
        match action {
            Action::Back => {
                self.router.go(Screen::Reader);
            }
            Action::Add => self.providers.add(),
            Action::Edit(index) => self.providers.edit(index),
            Action::Delete(index) => self.providers.confirm_delete(index),
            Action::Enable(index, enabled) => self.set_provider_enabled(index, enabled),
        }
        ui.request_rebuild();
    }

    #[component]
    pub(super) fn provider_dialog(&mut self, ui: &mut Ui<'_>) {
        use provider_dialog::Action;
        let mut dialog = provider_dialog::ProviderDialog {
            dialog: self.providers.dialog.as_mut(),
            error: self.providers.error.as_deref(),
            busy: matches!(self.foreground, Foreground::SavingProviders),
            read_only: self.paths.is_none(),
        };
        let Some(action) = dialog.show(ui) else {
            return;
        };
        match action {
            Action::Choose(editing) => self
                .providers
                .show(Some(providers::Dialog::Choose { editing })),
            Action::Configure(template) => self.providers.select_template(template),
            Action::Cancel => self.providers.show(None),
            Action::Fetch => {
                self.providers.fetch_models();
                self.log_catalog_error();
            }
            Action::Save if self.paths.is_none() => return,
            Action::Save => self.save_provider(),
            Action::Delete(index) => self.remove_provider(index),
        }
        ui.request_rebuild();
    }

    #[component]
    pub(super) fn navigation(&mut self, ui: &mut Ui<'_>) {
        match chrome::navigation(ui, self.router.current(), self.router.can_back()) {
            Some(chrome::Navigation::Go(screen)) => self.navigate(screen),
            Some(chrome::Navigation::Back) => {
                self.router.back();
            }
            None => {}
        }
    }

    #[component]
    pub(super) fn status_bar(&mut self, ui: &mut Ui<'_>) {
        chrome::StatusBar {
            message: &self.message,
            error: self
                .document
                .error
                .as_deref()
                .or(self.canvas.warning.as_deref()),
            busy: self.foreground.busy(),
            usage: &self.usage,
        }
        .show(ui, &mut self.errors);
    }

    #[component]
    pub(super) fn confirm_open_dialog(&mut self, ui: &mut Ui<'_>) {
        use chrome::OpenDecision;
        if let Some(decision) = chrome::confirm_open(ui, self.document.confirming) {
            self.document.confirming = false;
            match decision {
                OpenDecision::Cancel => self.document.pending_open = None,
                OpenDecision::Discard => {
                    if let Some(request) = self.document.pending_open.take() {
                        self.open_document(request);
                    }
                }
                OpenDecision::Save => self.save_project(false),
            }
        }
    }
}

#[component]
#[rustfmt::skip]
fn page_body(ui: &mut Ui<'_>, height: f32, max_width: f32, content: impl FnOnce(&mut Ui<'_>)) {
    scroll().width_full().height(height).show(ui, |ui| {
        column().width_full().padding(32.).align(Align::Center).show(ui, |ui| {
            column().width_full().max_width(max_width).gap(20.).shrink(0.).show(ui, content);
        });
    });
}

#[component]
#[rustfmt::skip]
pub(super) fn tool_button(
    ui: &mut Ui<'_>,
    name: &'static str,
    glyph: &'static plico::SvgAsset,
    disabled: bool,
) -> bool {
    let trigger = nova::icon_button(name).disabled(disabled);
    plico_sakuga::speech_tooltip(ui, trigger, name, nova::CONTROL, |ui| {
        icon(glyph).size(nova::ICON_SIZE, nova::ICON_SIZE).show(ui);
    })
}
