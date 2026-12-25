//! Shared window chrome and the document-open confirmation.
use super::*;
use plico::Route;

mod home;
mod preferences;

pub(super) const NAV_HEIGHT: f32 = 56.;
pub(super) const STATUS_HEIGHT: f32 = 32.;

const MARK: plico::SvgAsset = plico::SvgAsset::new(
    r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 32 32">
    <path fill="#bb2551" d="M2 3h28v22H13l-8 6v-6H2z"/>
    <path fill="white" d="M6 21V7h4l6 8 6-8h4v14h-4v-8l-6 8-6-8v8z"/></svg>"##,
);

enum OpenDecision {
    Cancel,
    Discard,
    Save,
}

impl Workspace {
    #[component]
    #[rustfmt::skip]
    pub(super) fn navigation(&mut self, ui: &mut Ui<'_>) {
        row().height(NAV_HEIGHT).padding_x(20.).gap(8.).align(Align::Center).background(Color::Panel)
            .shrink(0.).show(ui, |ui| {
                svg(&MARK).size(28., 28.).show(ui);
                TextRole::Title2.emphasized().text("Mangarita").show(ui);
                box_().width(16.).show(ui);
                for (route, glyph) in [
                    (Screen::Home, &icons::HOUSE),
                    (Screen::Reader, &icons::BOOK_OPEN),
                    (Screen::Settings, &icons::SLIDERS_HORIZONTAL),
                ] {
                    let active = self.router.show(route);
                    let tab = nova::button(route.label()).icon(glyph).key(route.id()).ghost().selected(active);
                    let tab = if active {
                        tab.text_color(Color::Accent).background(Color::Selection).hover_background(Color::Selection)
                    } else {
                        tab
                    };
                    if tab.show(ui).clicked() {
                        self.router.go(route);
                    }
                }
                spacer().show(ui);
                if self.router.can_back()
                    && nova::button("返回").icon(&icons::ARROW_LEFT).ghost().show(ui).clicked()
                {
                    self.router.back();
                }
            });
    }

    #[component]
    #[rustfmt::skip]
    pub(super) fn status_bar(&self, ui: &mut Ui<'_>) {
        let error = self.open_error.as_deref().or(self.preview_message.as_deref());
        let color = if error.is_some() {
            Color::Danger
        } else if self.busy { Color::Accent } else { Color::Muted };
        row().height(STATUS_HEIGHT).padding_x(nova::INSET).gap(12.).align(Align::Center).background(Color::Panel)
            .shrink(0.).show(ui, |ui| {
                TextRole::Caption.text(error.unwrap_or(&self.message)).color(color).ellipsis(true).grow(1.).show(ui);
                let usage = &self.usage;
                if usage.requests > 0 {
                    let extra = if usage.unpriced > 0 { " + 未知费用" } else { "" };
                    let cost = usage.reported_cost;
                    let (requests, input, output) =
                        (usage.requests, usage.input_tokens, usage.output_tokens);
                    fmt!("{requests} 请求 · {input} / {output} token · ${cost:.6}{extra}").font_size(12.)
                        .color(Color::Muted).show(ui);
                }
            });
    }

    #[component]
    #[rustfmt::skip]
    pub(super) fn confirm_open_dialog(&mut self, ui: &mut Ui<'_>) {
        let title = "工程有未保存的更改";
        let response = nova::dialog(title, self.open_confirmation).width(468.)
            .dismiss_on_backdrop(false).show(ui, |ui| {
                column().width_full().gap(6.).show(ui, |ui| {
                    TextRole::Title3.emphasized().text(title).aria_heading(2).show(ui);
                    TextRole::Body.text("在打开其他漫画前，保存当前工程以保留标框、原文和译文。").color(Color::Muted).show(ui);
                });
                let mut decision = None;
                row().width_full().gap(8.).wrap(true).justify(Justify::End).show(ui, |ui| {
                    if nova::button("取消").ghost().show(ui).clicked() {
                        decision = Some(OpenDecision::Cancel);
                    }
                    if nova::button("放弃更改").ghost().text_color(Color::Danger).show(ui).clicked() {
                        decision = Some(OpenDecision::Discard);
                    }
                    if nova::button("保存后打开").primary().show(ui).clicked() {
                        decision = Some(OpenDecision::Save);
                    }
                });
                decision
            });
        if response.dismissed() {
            self.open_confirmation = false;
            self.pending_open = None;
        }
        if let Some(decision) = response.inner.flatten() {
            self.open_confirmation = false;
            match decision {
                OpenDecision::Cancel => self.pending_open = None,
                OpenDecision::Discard => {
                    if let Some(request) = self.pending_open.take() {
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
