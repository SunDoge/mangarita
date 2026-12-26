use super::*;
use crate::providers::Draft;

/// Typing accepts any model ID. The list is a discovery aid, not a whitelist.
#[component]
#[rustfmt::skip]
pub(super) fn model_picker(ui: &mut Ui<'_>, draft: &mut Draft, busy: bool) -> bool {
    let catalog = &mut draft.catalog;
    let mut fetch = false;
    let (anchor, _) = row().width_full().gap(6.).align(Align::Center).show_id(ui, |ui| {
        column().width(0.).min_width(0.).grow(1.).show(ui, |ui| {
            if busy {
                nova::field(text_input("模型 ID", &mut draft.model)).disabled(true).width_full().show(ui);
            } else {
                let ids = catalog.models.iter().map(|model| model.id.as_str()).collect::<Vec<_>>();
                if autocomplete("模型 ID", &mut draft.model, &ids).width(400.).placeholder("输入或选择模型").show(ui).changed {
                    catalog.open = false;
                }
            }
        });
        if catalog.models.is_empty() {
            fetch = nova::button(if catalog.loading() { "获取中…" } else { "获取模型" })
                .disabled(busy || catalog.loading()).show(ui).clicked();
        } else {
            let label = if catalog.loading() { "获取中…" } else { "模型列表" };
            if nova::button(label).disabled(busy).show(ui).clicked() {
                catalog.open = !catalog.open;
                fetch = catalog.open
                    && !catalog.loaded
                    && !catalog.loading()
                    && !draft.key.is_empty();
            }
            fetch |= tool_button(ui, "刷新模型列表", &icons::ROTATE_CCW, busy || catalog.loading());
        }
    });
    let mut chosen = None;
    popover_at("可用模型", anchor, &mut catalog.open).width(380.).max_height(256.).gap(4.)
        .dismiss_on_tab(true).show(ui, |ui| {
            let height = (catalog.models.len() as f32 * 36.).min(216.);
            scroll().height(height).width_full().show(ui, |ui| {
                each(&catalog.models).key(|model| model.id.as_str()).item_height(36.).show(ui, |ui, model| {
                    let selected = draft.model == model.id;
                    let option = nova::button(&model.id).ghost().width_full().height(36.).align(Align::Center)
                        .tooltip(&model.name);
                    let option = if selected { option.background(Color::Selection) } else { option };
                    if option.show_children(ui, |ui| {
                        let color = if selected { Color::Accent } else { Color::Foreground };
                        TextRole::Body.text(&model.id).color(color).ellipsis(true).grow(1.).show(ui);
                    }).response.clicked()
                    {
                        chosen = Some(model.id.clone());
                    }
                });
            });
        });
    if let Some(id) = chosen {
        draft.model = id;
        catalog.open = false;
        ui.request_rebuild();
    }
    fetch
}
