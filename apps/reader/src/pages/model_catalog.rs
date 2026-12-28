use super::*;
use crate::models::Downloads;
use manga_service::model_catalog::{Kind, Model};

pub(super) enum Action {
    Refresh,
    Select(usize),
    Download,
    Cancel,
    Copy(String),
}

#[component]
#[rustfmt::skip]
pub(super) fn dialog(
    ui: &mut Ui<'_>,
    downloads: Option<&Downloads>,
    feedback: &str,
) -> Option<Action> {
    let title = "ModelScope 模型";
    let dialog = nova::dialog(title, downloads.is_some()).width(536.).padding(20.)
        .dismiss_on_backdrop(false).show(ui, |ui| {
            let picker = downloads?;
            let busy = picker.status.is_some();
            let mut action = None;
            let failed = !busy && (picker.error.is_some() || !picker.catalog.warnings.is_empty());
            row().width_full().gap(8.).align(Align::Center).show(ui, |ui| {
                TextRole::Title2.emphasized().text(title).aria_heading(2).grow(1.).show(ui);
                if nova::button("刷新列表").ghost().icon(&icons::ROTATE_CCW).disabled(busy).show(ui).clicked() {
                    action = Some(Action::Refresh);
                }
            });
            if picker.catalog.models.is_empty() && busy {
                column().width_full().height(160.).align(Align::Center).justify(Justify::Center).show(ui, |ui| {
                    spinner(ui, 24.);
                });
            } else {
                let height =
                    (ui.viewport_size()[1] - if failed { 380. } else { 296. }).clamp(130., 360.);
                if picker.catalog.models.len() > 3 || (failed && !picker.catalog.models.is_empty()) {
                    scroll().height(height).width_full().show(ui, |ui| {
                        action = list(ui, picker).or(action.take());
                    });
                } else if let Some(intent) = list(ui, picker) {
                    action = Some(intent);
                }
            }
            if failed {
                let details = picker.error.clone().unwrap_or_else(|| picker.catalog.warnings.join("\n"));
                row().width_full().gap(8.).align(Align::Center).show(ui, |ui| {
                    TextRole::Headline.text("错误详情").color(Color::Danger).show(ui);
                    TextRole::Caption.text(feedback).color(Color::Muted).grow(1.).show(ui);
                    if nova::button("复制错误").ghost().show(ui).clicked() {
                        action = Some(Action::Copy(details.clone()));
                    }
                });
                scroll().width_full().height(100.).show(ui, |ui| {
                    TextRole::Body.text(&details).wrap(true).selectable(true).show(ui);
                });
            }
            if let Some(intent) = footer(ui, picker) {
                action = Some(intent);
            }
            action
        });
    if dialog.dismissed() {
        return Some(Action::Cancel);
    }
    dialog.inner.flatten()
}

#[component]
#[rustfmt::skip]
fn list(ui: &mut Ui<'_>, picker: &Downloads) -> Option<Action> {
    let mut action = None;
    column().width_full().gap(16.).padding(2.).show(ui, |ui| {
        for kind in Kind::ALL {
            column().key(kind.label()).width_full().gap(6.).show(ui, |ui| {
                row().width_full().gap(12.).align(Align::Center).show(ui, |ui| {
                    TextRole::Headline.text(kind.label()).show(ui);
                    TextRole::Caption.text(kind.repository()).color(Color::Muted).ellipsis(true).grow(1.)
                        .show(ui);
                });
                let mut found = false;
                for (index, model) in picker.catalog.models.iter().enumerate().filter(|(_, m)| m.kind == kind)
                {
                    found = true;
                    if model_row(ui, model, picker.is_selected(model), picker.status.is_some()) {
                        action = Some(Action::Select(index));
                    }
                }
                if !found {
                    TextRole::Body.text("暂无可用模型").color(Color::Muted).show(ui);
                }
            });
        }
    });
    action
}

#[component]
#[rustfmt::skip]
fn model_row(ui: &mut Ui<'_>, model: &Model, selected: bool, busy: bool) -> bool {
    let [w, h] = model.resolution;
    let description = match model.kind {
        Kind::Detector => "可调 NMS",
        Kind::Ocr => "日文 · 含独立词表",
    };
    let detail = format!("{w} × {h}  ·  {}  ·  {description}", size(model.size()));
    switch_base(&model.name, selected).key(model.id()).width_full().height(64.).padding_x(12.).gap(12.)
        .align(Align::Center).radius(nova::RADIUS).background(Color::Panel).border(1., Color::Border)
        .hover_background(Color::ControlHover).disabled(busy).show_children(ui, |ui| {
            column().width(0.).grow(1.).gap(3.).show(ui, |ui| {
                TextRole::Headline.text(&model.name).ellipsis(true).show(ui);
                TextRole::Caption.text(detail).color(Color::Muted).ellipsis(true).show(ui);
            });
            if model.download_size() == 0 {
                TextRole::Caption.text("已下载").color(Color::Muted).show(ui);
            }
            nova::switch_track(selected).show(ui);
        }).clicked()
}

fn size(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.)
}

#[component]
#[rustfmt::skip]
fn footer(ui: &mut Ui<'_>, picker: &Downloads) -> Option<Action> {
    if let Some((done, total)) = picker.verified {
        row().width_full().gap(12.).align(Align::Center).show(ui, |ui| {
            plico_sakuga::storm_progress(ui, "模型文件校验进度", done, total);
            fmt!("已校验 {done} / {total} 个文件").font_size(13.).color(Color::Muted).show(ui);
        });
    }
    let bytes = picker.selected.iter().map(Model::download_size).sum();
    let count = picker.selected.len();
    let label = match (count == Kind::ALL.len(), bytes == 0) {
        (true, true) => "加载并保存",
        (true, false) => "下载并使用",
        (false, true) => "填入路径",
        (false, false) => "下载并填入",
    };
    let mut action = None;
    row().width_full().gap(8.).align(Align::Center).show(ui, |ui| {
        let message = if let Some(status) = &picker.status {
            if !picker.catalog.models.is_empty() {
                spinner(ui, 16.);
            }
            status.clone()
        } else if picker.catalog.models.is_empty() {
            "暂无可用模型，请刷新列表".into()
        } else if count == 0 {
            "请选择模型".into()
        } else if bytes == 0 { "将使用已下载的文件".into() } else { format!("需下载 {}", size(bytes)) };
        TextRole::Body.text(message).color(Color::Muted).ellipsis(true).grow(1.).show(ui);
        if nova::button("取消").ghost().show(ui).clicked() {
            action = Some(Action::Cancel);
        }
        if !picker.catalog.models.is_empty()
            && nova::button(label).primary().disabled(picker.status.is_some() || count == 0).show(ui).clicked()
        {
            action = Some(Action::Download);
        }
    });
    action
}
