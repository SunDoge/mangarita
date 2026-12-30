//! The lookup belongs to a single form. Closing it or changing credentials
//! drops its receiver, so a late response cannot populate another provider.
use super::{Draft, Preset, Protocol, Template};
use manga_ai::ModelInfo;
use plico_platform::background;
use plico_renderer::WakeCallback;
use zeroize::Zeroizing;

type Lookup = background::Worker<(), Result<Vec<ModelInfo>, String>>;

#[derive(Default)]
pub(crate) struct Catalog {
    pub models: Vec<ModelInfo>,
    pub error: Option<String>,
    pub open: bool,
    pub loaded: bool,
    pending: Option<Lookup>,
    reveal: bool,
}

impl Catalog {
    pub fn for_template(template: Template) -> Self {
        let ids: &[&str] = match template {
            Template::Preset(Preset::DEEPSEEK) => &[manga_ai::DEEPSEEK_FLASH, "deepseek-v4-pro"],
            Template::Preset(Preset::OPENROUTER) => {
                &[manga_ai::OPENROUTER_TEXT_MODEL, "deepseek/deepseek-v4-pro"]
            }
            _ => &[],
        };
        Self {
            models: ids
                .iter()
                .map(|id| ModelInfo {
                    id: id.to_string(),
                    name: id.to_string(),
                    image_input: false,
                })
                .collect(),
            ..Self::default()
        }
    }

    pub fn loading(&self) -> bool {
        self.pending.is_some()
    }

    pub fn poll(&mut self) -> bool {
        let Some(lookup) = self.pending.as_ref() else {
            return false;
        };
        let Some(result) = lookup.drain().next() else {
            return false;
        };
        self.pending = None;
        match result {
            Ok(models) => {
                self.models = models;
                self.loaded = true;
                self.open |= self.reveal;
            }
            Err(error) => self.error = Some(error),
        }
        true
    }
}

impl Draft {
    pub fn reset_catalog(&mut self) {
        if self.catalog.loaded || self.catalog.loading() || self.catalog.error.is_some() {
            self.catalog = Catalog::for_template(self.template);
        }
    }
    pub fn lookup_models(
        &mut self,
        wake: Option<&WakeCallback>,
        deepseek_key: Option<&Zeroizing<String>>,
        reveal: bool,
    ) {
        if self.catalog.loading() {
            return;
        }
        let protocol = self.template.protocol();
        let base = self.base_url.trim().to_owned();
        let public = protocol == Protocol::OpenAi
            && base.trim_end_matches('/') == manga_ai::OPENROUTER_BASE_URL;
        let mut key = if public {
            Zeroizing::default()
        } else {
            self.key
                .with_value(|key| Zeroizing::new(key.trim().to_owned()))
        };
        if key.is_empty() && protocol == Protocol::OpenAi && manga_ai::is_deepseek_endpoint(&base) {
            key = deepseek_key.cloned().unwrap_or_default();
        }
        if !public && let Err(err) = protocol.request_url(&base, &key) {
            self.catalog.error = Some(err.to_string());
            return;
        }
        let headers = self.custom_headers();
        let lookup = Lookup::new(
            || (),
            move |_, (), cx| {
                cx.emit(
                    protocol
                        .list_models_with_headers(&base, &key, &headers)
                        .map_err(|error| error.to_string()),
                );
            },
        );
        if let Some(wake) = wake {
            lookup.set_wake_callback(wake.clone());
        }
        self.catalog.error = None;
        self.catalog.reveal = reveal;
        if lookup.send_latest(()).is_ok() {
            self.catalog.pending = Some(lookup);
        } else {
            self.catalog.error = Some("无法获取模型列表，请手动填写模型 ID".into());
        }
    }
}
