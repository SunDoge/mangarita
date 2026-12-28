//! Window controls have no project or service access.
use super::*;
use plico::Route;

const MARK: plico::SvgAsset = plico::SvgAsset::new(
    r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 32 32">
    <path fill="#bb2551" d="M2 3h28v22H13l-8 6v-6H2z"/>
    <path fill="white" d="M6 21V7h4l6 8 6-8h4v14h-4v-8l-6 8-6-8v8z"/></svg>"##,
);

pub(super) enum OpenDecision {
    Cancel,
    Discard,
    Save,
}

pub(super) enum Navigation {
    Go(Screen),
    Back,
}

#[component]
#[rustfmt::skip]
pub(super) fn navigation(ui: &mut Ui<'_>, current: Screen, can_back: bool) -> Option<Navigation> {
    let mut action = None;
    row().height(NAV_HEIGHT).padding_x(20.).gap(8.).align(Align::Center).background(Color::Panel)
        .shrink(0.).show(ui, |ui| {
            svg(&MARK).size(28., 28.).show(ui);
            TextRole::Title2.emphasized().text("Mangarita").show(ui);
            box_().width(16.).show(ui);
            let routes = [
                (Screen::Home, &icons::HOUSE),
                (Screen::Reader, &icons::BOOK_OPEN),
                (Screen::Settings, &icons::SLIDERS_HORIZONTAL),
            ];
            let items = routes.map(|(route, glyph)| (route.label(), glyph));
            let selected = routes.iter().position(|&(route, _)| route == current).unwrap_or_default();
            if let Some(index) = plico_sakuga::streak_tabs(ui, &items, selected) {
                action = Some(Navigation::Go(routes[index].0));
            }
            spacer().show(ui);
            if can_back
                && nova::button("返回").icon(&icons::ARROW_LEFT).ghost().show(ui).clicked()
            {
                action = Some(Navigation::Back);
            }
        });
    action
}

pub(super) struct StatusBar<'a> {
    pub message: &'a str,
    pub error: Option<&'a str>,
    pub busy: bool,
    pub usage: &'a usage::UsageTotals,
}

impl StatusBar<'_> {
    #[component]
    #[rustfmt::skip]
    pub fn show(&self, ui: &mut Ui<'_>, errors: &mut errors::ErrorLog) {
        let error = self.error;
        let color = if error.is_some() {
            Color::Danger
        } else if self.busy { Color::Accent } else { Color::Muted };
        row().height(STATUS_HEIGHT).padding_x(nova::INSET).gap(12.).align(Align::Center).background(Color::Panel)
            .shrink(0.).show(ui, |ui| {
                TextRole::Caption.text(error.unwrap_or(self.message)).color(color).ellipsis(true).grow(1.).show(ui);
                let usage = self.usage;
                if usage.requests > 0 {
                    let extra = if usage.unpriced > 0 { " + 未知费用" } else { "" };
                    let cost = usage.reported_cost;
                    let (requests, input, output) =
                        (usage.requests, usage.input_tokens, usage.output_tokens);
                    fmt!("{requests} 请求 · {input} / {output} token · ${cost:.6}{extra}").font_size(12.)
                        .color(Color::Muted).show(ui);
                }
                errors.button(ui);
            });
    }
}

#[component]
#[rustfmt::skip]
pub(super) fn confirm_open(ui: &mut Ui<'_>, open: bool) -> Option<OpenDecision> {
    let title = "工程有未保存的更改";
    let response = nova::dialog(title, open).width(468.).dismiss_on_backdrop(false).show(ui, |ui| {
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
    if response.dismissed() { Some(OpenDecision::Cancel) } else { response.inner.flatten() }
}
