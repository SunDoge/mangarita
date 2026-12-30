use super::preferences::settings_input;
use super::*;
use crate::providers::{Dialog, Draft, HeaderDraft, Template};
use manga_ai::Protocol;
use settings::Preset;

pub(super) enum Action {
    Choose(Option<usize>),
    Configure(Template),
    Fetch,
    Save,
    Delete(usize),
    Cancel,
}

pub(super) struct ProviderDialog<'a> {
    pub dialog: Option<&'a mut Dialog>,
    pub error: Option<&'a str>,
    pub busy: bool,
    pub read_only: bool,
}

impl ProviderDialog<'_> {
    #[component]
    #[rustfmt::skip]
    pub fn show(&mut self, ui: &mut Ui<'_>) -> Option<Action> {
        let title = match self.dialog.as_deref() {
            Some(Dialog::Choose { editing: Some(_) }) => "更换服务商类型",
            Some(Dialog::Form(draft)) if draft.editing.is_some() => "编辑服务商",
            Some(Dialog::Delete { .. }) => "删除服务商",
            _ => "添加服务商",
        };
        let busy = self.busy;
        let dialog = nova::dialog(title, self.dialog.is_some()).width(504.).padding(20.).dismiss_on_backdrop(false)
            .dismiss_on_escape(!busy).show(ui, |ui| {
                let dialog = self.dialog.as_deref_mut()?;
                if !matches!(dialog, Dialog::Form(_)) {
                    TextRole::Title2.emphasized().text(title).aria_heading(2).show(ui);
                }
                let mut action = None;
                let mut confirm = None;
                match dialog {
                    Dialog::Choose { editing } => {
                        if editing.is_some() {
                            TextRole::Body.text("更换类型后需重新填写密钥和请求头，保存后生效。").color(Color::Muted).show(ui);
                        }
                        action = template_picker(ui).map(Action::Configure);
                    }
                    Dialog::Form(draft) => {
                        action = provider_form(ui, draft, busy);
                        confirm = Some((
                            if draft.editing.is_none() { "添加" } else { "保存" },
                            Action::Save,
                        ));
                    }
                    Dialog::Delete { index, name } => {
                        TextRole::Body.text(format!("从本机删除「{name}」及其 API 密钥？")).show(ui);
                        confirm = Some(("确认删除", Action::Delete(*index)));
                    }
                }
                if let Some(message) = self.error {
                    TextRole::Body.text(message).color(Color::Danger).show(ui);
                }
                row().width_full().align(Align::Center).gap(8.).show(ui, |ui| {
                    if let Dialog::Form(draft) = dialog {
                        let editing = draft.editing;
                        let label = if editing.is_none() { "上一步" } else { "更换类型" };
                        if nova::button(label).ghost().icon(&icons::CHEVRON_LEFT).disabled(busy).show(ui).clicked() {
                            action = Some(Action::Choose(editing));
                        }
                    }
                    spacer().show(ui);
                    if nova::button("取消").ghost().disabled(busy).show(ui).clicked() {
                        action = Some(Action::Cancel);
                    }
                    if let Some((label, intent)) = confirm
                        && nova::button(if busy { "正在保存…" } else { label }).primary()
                            .disabled(busy || self.read_only).show(ui).clicked()
                    {
                        action = Some(intent);
                    }
                });
                action
            });
        if busy {
            return None;
        }
        if dialog.dismissed() {
            return Some(Action::Cancel);
        }
        dialog.inner.flatten()
    }
}

#[component]
#[rustfmt::skip]
fn template_picker(ui: &mut Ui<'_>) -> Option<Template> {
    let mut chosen = None;
    column().width_full().gap(8.).show(ui, |ui| {
        TextRole::Headline.text("服务商预设").show(ui);
        for pair in Preset::ALL.chunks(2) {
            row().key(pair[0].name).width_full().gap(8.).show(ui, |ui| {
                for &preset in pair {
                    let host = preset.base_url.trim_start_matches("https://").split('/').next().unwrap_or_default();
                    template_button(ui, Template::Preset(preset), host, &mut chosen);
                }
            });
        }
    });
    column().width_full().gap(8.).show(ui, |ui| {
        TextRole::Headline.text("自定义接口").show(ui);
        row().width_full().gap(8.).show(ui, |ui| {
            template_button(ui, Template::Compatible(Protocol::OpenAi), "Chat Completions", &mut chosen);
            template_button(ui, Template::Compatible(Protocol::Anthropic), "Messages", &mut chosen);
        });
    });
    chosen
}

#[component]
#[rustfmt::skip]
fn template_button(ui: &mut Ui<'_>, template: Template, hint: &str, chosen: &mut Option<Template>) {
    let name = template.name();
    if nova::button(name).key(name).width(0.).grow(1.).height(62.).padding_x(12.).align(Align::Center)
        .background(Color::Panel).border(1., Color::Border)
        .hover_background(Color::ControlHover).show_children(ui, |ui| {
            column().width(0.).grow(1.).gap(2.).show(ui, |ui| {
                TextRole::Headline.text(name).show(ui);
                TextRole::Caption.text(hint).color(Color::Muted).show(ui);
            });
            icon(&icons::CHEVRON_RIGHT).size(16., 16.).color(Color::Muted).show(ui);
        }).response.clicked()
    {
        *chosen = Some(template);
    }
}

#[component]
#[rustfmt::skip]
fn provider_form(ui: &mut Ui<'_>, draft: &mut Draft, busy: bool) -> Option<Action> {
    let custom = matches!(draft.template, Template::Compatible(_));
    let focus = std::mem::take(&mut draft.focus_first);
    let mut action = None;
    column().width_full().gap(3.).show(ui, |ui| {
        let verb = if draft.editing.is_none() { "添加" } else { "编辑" };
        TextRole::Title2.emphasized().text(format!("{verb} {}", draft.template.name())).aria_heading(2).show(ui);
        let detail = match draft.template {
            Template::Preset(preset) => preset.base_url,
            Template::Compatible(Protocol::OpenAi) => {
                "填写支持 Chat Completions 的服务地址和模型 ID。"
            }
            Template::Compatible(Protocol::Anthropic) => "填写支持 Messages 的服务地址和模型 ID。",
        };
        TextRole::Caption.text(detail).color(Color::Muted).show(ui);
    });
    form().row_gap(12.).show(ui, |ui| {
        field("服务商名称").show(ui, |ui| {
            nova::field(text_input("服务商名称", &mut draft.name)).placeholder("用于切换的名称").width_full()
                .request_focus(focus && custom).disabled(busy).show(ui);
        });
        if custom
            && settings_input(ui, "API 地址", &mut draft.base_url, "https://example.com/v1", busy)
        {
            draft.key.clear();
            draft.headers.clear();
            draft.reset_catalog();
        }
        field("API 密钥").show(ui, |ui| {
            let hint = if custom { "本机免鉴权服务可留空" } else { "粘贴 API 密钥" };
            let response = nova::field(password_input("API 密钥", &draft.key)).ime_enabled(false).placeholder(hint)
                .width_full().request_focus(focus && !custom).disabled(busy).show(ui);
            if response.changed() && draft.template != Template::Preset(Preset::OPENROUTER) {
                draft.reset_catalog();
            }
            if response.submitted() {
                action = Some(Action::Save);
            }
        });
        field("模型 ID").show(ui, |ui| {
            if super::model_picker::model_picker(ui, draft, busy) {
                action = Some(Action::Fetch);
            }
        });
    });
    if let Some(message) = &draft.catalog.error {
        TextRole::Caption.text(message.as_str()).color(Color::Danger).show(ui);
    }
    header_editor(ui, draft, busy);
    TextRole::Caption.text("密钥和请求头以明文保存在本机。").color(Color::Muted).show(ui);
    action
}

#[component]
#[rustfmt::skip]
fn header_editor(ui: &mut Ui<'_>, draft: &mut Draft, busy: bool) {
    let mut changed = false;
    row().width_full().align(Align::Center).gap(8.).show(ui, |ui| {
        TextRole::Headline.text("自定义请求头").grow(1.).show(ui);
        if nova::button("添加请求头").ghost().icon(&icons::PLUS).disabled(busy).show(ui).clicked() {
            draft.headers.push(HeaderDraft { name: String::new(), value: TextBuffer::secret() });
            changed = true;
        }
    });
    if draft.headers.is_empty() {
        return;
    }
    let mut remove = None;
    let height = draft.headers.len().min(3) as f32 * 42.;
    scroll().width_full().height(height).show(ui, |ui| {
        column().width_full().show(ui, |ui| {
            for (i, header) in draft.headers.iter_mut().enumerate() {
                let n = i + 1;
                row().key(format!("header-{n}")).width_full().height(42.).align(Align::Center).gap(6.).show(ui, |ui| {
                    changed |= nova::field(text_input(format!("请求头名称 {n}"), &mut header.name))
                        .placeholder("名称，如 X-Project").width(0.).grow(1.).disabled(busy).show(ui).changed();
                    changed |= nova::field(password_input(format!("请求头值 {n}"), &header.value))
                        .placeholder("值").width(0.).grow(1.).disabled(busy).show(ui).changed();
                    if nova::icon_button(format!("删除请求头 {n}")).tooltip("删除请求头")
                        .disabled(busy).show_children(ui, |ui| {
                            icon(&icons::TRASH).size(nova::ICON_SIZE, nova::ICON_SIZE).color(Color::Muted).show(ui);
                        }).clicked()
                    {
                        remove = Some(i);
                    }
                });
            }
        });
    });
    if let Some(i) = remove {
        draft.headers.remove(i);
        changed = true;
    }
    if changed {
        draft.reset_catalog();
    }
}
