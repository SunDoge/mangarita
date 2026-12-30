//! Keep an unsaved form separate from the provider used for translation.
mod catalog;
use super::{
    Job, TextBuffer, Workspace,
    settings::{self, Preset, Provider, Providers},
};
use catalog::Catalog;
use manga_ai::Protocol;
use plico_renderer::WakeCallback;
use zeroize::Zeroizing;

#[derive(Default)]
pub(super) struct ProviderEditor {
    pub saved: Providers,
    pub dialog: Option<Dialog>,
    pub error: Option<String>,
    pub reveal: Option<usize>,
    deepseek_key: Option<Zeroizing<String>>,
    pub wake: Option<WakeCallback>,
}

pub(super) enum Dialog {
    Choose { editing: Option<usize> },
    Form(Box<Draft>),
    Delete { index: usize, name: String },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Template {
    Preset(Preset),
    Compatible(Protocol),
}

impl Template {
    pub fn name(self) -> &'static str {
        match self {
            Self::Preset(preset) => preset.name,
            Self::Compatible(Protocol::OpenAi) => "OpenAI 兼容",
            Self::Compatible(Protocol::Anthropic) => "Anthropic 兼容",
        }
    }

    pub fn protocol(self) -> Protocol {
        match self {
            Self::Preset(preset) => preset.protocol,
            Self::Compatible(protocol) => protocol,
        }
    }
}

pub(super) struct HeaderDraft {
    pub name: String,
    pub value: TextBuffer,
}

pub(super) struct Draft {
    pub headers: Vec<HeaderDraft>,
    pub name: String,
    pub template: Template,
    pub base_url: String,
    pub model: String,
    pub key: TextBuffer,
    pub editing: Option<usize>,
    pub focus_first: bool,
    pub catalog: Catalog,
}

impl Draft {
    fn from_saved(index: usize, provider: &Provider) -> Self {
        let key = TextBuffer::secret();
        key.set(provider.api_key.clone());
        let template = provider
            .matching_preset()
            .map(Template::Preset)
            .unwrap_or(Template::Compatible(provider.protocol));
        Self {
            name: provider.name.clone(),
            template,
            base_url: provider.base_url.clone(),
            model: provider.model.clone(),
            key,
            headers: provider
                .headers
                .iter()
                .map(|h| {
                    let value = TextBuffer::secret();
                    value.set(h.value.clone());
                    HeaderDraft {
                        name: h.name.clone(),
                        value,
                    }
                })
                .collect(),
            editing: Some(index),
            focus_first: true,
            catalog: Catalog::for_template(template),
        }
    }

    pub fn custom_headers(&self) -> Vec<manga_ai::CustomHeader> {
        self.headers
            .iter()
            .map(|h| manga_ai::CustomHeader {
                name: h.name.trim().into(),
                value: h.value.with_value(|s| Zeroizing::new(s.trim().to_owned())),
            })
            .collect()
    }

    fn entry(&self) -> Provider {
        Provider {
            enabled: true,
            name: self.name.trim().into(),
            preset: match self.template {
                Template::Preset(preset) => Some(preset.name.into()),
                Template::Compatible(_) => None,
            },
            protocol: self.template.protocol(),
            base_url: self.base_url.trim().trim_end_matches('/').into(),
            model: self.model.trim().into(),
            headers: self.custom_headers(),
            api_key: self.key.with_value(|s| Zeroizing::new(s.trim().to_owned())),
        }
    }
}

impl ProviderEditor {
    pub fn redact(&self, detail: &str) -> String {
        let mut text = detail.to_owned();
        let mut mask = |key: &str| {
            if !key.trim().is_empty() && text.contains(key.trim()) {
                text = text.replace(key.trim(), "[REDACTED]");
            }
        };
        if let Some(key) = &self.deepseek_key {
            mask(key);
        }
        for entry in self.saved.entries() {
            mask(&entry.api_key);
            for header in &entry.headers {
                mask(&header.value);
            }
        }
        if let Some(Dialog::Form(draft)) = &self.dialog {
            draft.key.with_value(&mut mask);
            for header in &draft.headers {
                header.value.with_value(&mut mask);
            }
        }
        text
    }

    pub fn new(saved: Option<Providers>, deepseek_key: Option<Zeroizing<String>>) -> Self {
        // A deliberately emptied provider list stays empty after a restart.
        let saved = saved.unwrap_or_else(|| {
            if deepseek_key.is_some() {
                Preset::DEEPSEEK.into()
            } else {
                Providers::default()
            }
        });
        Self {
            saved,
            deepseek_key,
            ..Self::default()
        }
    }

    pub fn show(&mut self, mut dialog: Option<Dialog>) {
        self.error = None;
        if let Some(Dialog::Form(draft)) = &mut dialog
            && draft.template == Template::Preset(Preset::OPENROUTER)
            && draft.headers.is_empty()
            && self.wake.is_some()
        {
            draft.lookup_models(self.wake.as_ref(), None, false);
        }
        self.dialog = dialog;
    }

    pub fn add(&mut self) {
        self.show(Some(Dialog::Choose { editing: None }));
    }

    pub fn edit(&mut self, index: usize) {
        if let Some(provider) = self.saved.entries().get(index) {
            self.show(Some(Dialog::Form(Box::new(Draft::from_saved(
                index, provider,
            )))));
        }
    }

    pub fn confirm_delete(&mut self, index: usize) {
        if let Some(provider) = self.saved.entries().get(index) {
            self.show(Some(Dialog::Delete {
                index,
                name: provider.name.clone(),
            }));
        }
    }

    pub fn select_template(&mut self, template: Template) {
        let Some(Dialog::Choose { editing }) = self.dialog else {
            return;
        };
        let (mut name, base_url, model) = match template {
            Template::Preset(p) => (p.name.to_owned(), p.base_url, p.model),
            Template::Compatible(_) => (String::new(), "", ""),
        };
        let original = editing.and_then(|i| self.saved.entries().get(i));
        if let Some(provider) = original
            && provider.preset.as_deref() != Some(&provider.name)
        {
            name.clone_from(&provider.name);
        } else if let Template::Preset(preset) = template {
            let mut number = 2;
            while self
                .saved
                .entries()
                .iter()
                .enumerate()
                .any(|(i, p)| Some(i) != editing && p.name.eq_ignore_ascii_case(&name))
            {
                name = format!("{} {number}", preset.name);
                number += 1;
            }
        }
        self.show(Some(Dialog::Form(Box::new(Draft {
            name,
            template,
            base_url: base_url.into(),
            model: model.into(),
            key: TextBuffer::secret(),
            headers: Vec::new(),
            editing,
            focus_first: true,
            catalog: Catalog::for_template(template),
        }))));
    }

    pub fn fetch_models(&mut self) {
        if let Some(Dialog::Form(draft)) = &mut self.dialog {
            let reveal = !draft.catalog.open;
            draft.lookup_models(self.wake.as_ref(), self.deepseek_key.as_ref(), reveal);
        }
    }

    pub fn poll_catalog(&mut self) -> bool {
        if let Some(Dialog::Form(draft)) = &mut self.dialog {
            return draft.catalog.poll();
        }
        false
    }

    fn environment_key(&self, provider: &Provider) -> Option<&Zeroizing<String>> {
        self.deepseek_key.as_ref().filter(|_| {
            provider.api_key.is_empty()
                && provider.protocol == Protocol::OpenAi
                && manga_ai::is_deepseek_endpoint(&provider.base_url)
        })
    }

    pub fn key_status(&self, provider: &Provider) -> &'static str {
        if !provider.api_key.is_empty() {
            "已保存 API 密钥"
        } else if self.environment_key(provider).is_some() {
            "使用环境变量中的密钥"
        } else if provider
            .protocol
            .request_url(&provider.base_url, "")
            .is_ok()
        {
            "本地接口 · 未设置密钥"
        } else {
            "尚未设置 API 密钥"
        }
    }

    pub fn selection_hint(&self) -> &'static str {
        if self.saved.entries().is_empty() {
            "请先添加翻译服务商。"
        } else if self.saved.enabled().next().is_none() {
            "请在设置中启用翻译服务商。"
        } else {
            "请在工作台选择翻译服务商。"
        }
    }

    pub fn api(&self) -> Result<manga_ai::Config, String> {
        if self.dialog.is_some() {
            return Err("请先完成服务商设置。".into());
        }
        let Some(provider) = self.saved.active() else {
            return Err(self.selection_hint().into());
        };
        let key = self
            .environment_key(provider)
            .unwrap_or(&provider.api_key)
            .clone();
        provider
            .protocol
            .request_url(&provider.base_url, &key)
            .map_err(|error| format!("{}：{error}", provider.name))?;
        Ok(manga_ai::Config {
            protocol: provider.protocol,
            base_url: provider.base_url.clone(),
            text_model: provider.model.clone(),
            vision_model: provider.model.clone(),
            headers: provider.headers.clone(),
            key,
        })
    }
}

impl Workspace {
    pub(super) fn open_provider_settings(&mut self) {
        self.providers.reveal = Some(self.providers.saved.index().unwrap_or(0));
        self.router.go(super::Screen::Settings);
    }

    pub(super) fn log_catalog_error(&mut self) {
        if let Some(Dialog::Form(draft)) = &self.providers.dialog
            && let Some(error) = &draft.catalog.error
        {
            self.errors
                .push("服务商模型列表", self.providers.redact(error));
        }
    }

    // Only publish a new selection after the atomic write succeeds.
    fn update_providers(
        &mut self,
        edit: impl FnOnce(&mut Providers) -> Result<(), settings::Error>,
    ) {
        if self.foreground.busy() {
            return;
        }
        let Some(paths) = &self.paths else { return };
        let mut next = self.providers.saved.clone();
        if let Err(error) = edit(&mut next) {
            self.record_error("翻译服务商", &error.to_string());
            self.providers.error = Some(error.to_string());
            return;
        }
        self.providers.error = None;
        self.start(Job::SaveProviders {
            path: paths.credentials_file(),
            providers: next,
        });
    }

    pub(super) fn save_provider(&mut self) {
        let Some(Dialog::Form(draft)) = &self.providers.dialog else {
            return;
        };
        let entry = draft.entry();
        let editing = draft.editing;
        self.update_providers(|providers| providers.save_entry(editing, entry));
    }

    pub(super) fn choose_provider(&mut self, index: usize) {
        if Some(index) != self.providers.saved.index() && self.providers.dialog.is_none() {
            self.update_providers(|providers| providers.select(index));
        }
    }

    pub(super) fn set_provider_enabled(&mut self, index: usize, enabled: bool) {
        self.update_providers(|providers| providers.set_enabled(index, enabled));
    }

    pub(super) fn remove_provider(&mut self, index: usize) {
        self.update_providers(|providers| providers.remove(index));
    }

    pub(super) fn providers_saved(&mut self, providers: Providers) {
        let count = providers.entries().len();
        if count > self.providers.saved.entries().len() {
            self.providers.reveal = Some(count - 1);
        }
        self.providers.saved = providers;
        self.message = match self.providers.saved.active() {
            None => self.providers.selection_hint().into(),
            Some(_) if self.router.show(super::Screen::Settings) => {
                self.toast.notify("翻译服务已保存");
                let enabled = self.providers.saved.enabled().count();
                format!("翻译服务已保存，已启用 {enabled} / {count} 个服务商。")
            }
            Some(provider) => {
                format!("当前翻译服务商：{} · {}", provider.name, provider.model)
            }
        };
        self.providers.show(None);
    }
}
