//! List model IDs without creating a completion or sending any page data.
use super::{Error, OPENROUTER_BASE_URL, Protocol};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub image_input: bool,
}

#[derive(Deserialize)]
struct Page {
    data: Vec<Model>,
    #[serde(default)]
    has_more: bool,
    last_id: Option<String>,
}

#[derive(Deserialize)]
struct Model {
    #[serde(default)]
    id: String,
    name: Option<String>,
    display_name: Option<String>,
    architecture: Option<Architecture>,
}

#[derive(Deserialize)]
struct Architecture {
    #[serde(default)]
    input_modalities: Vec<String>,
}

impl Protocol {
    fn models_url(self, base: &str, key: &str) -> Result<Url, Error> {
        let mut url = if key.is_empty() {
            self.endpoint(base)?
        } else {
            self.request_url(base, key)?
        };
        // Reuse the completion endpoint normalization for versioned API roots,
        // gateway prefixes and full /chat/completions or /messages addresses.
        let root = url
            .path()
            .strip_suffix(self.suffix())
            .ok_or(Error::Address)?;
        url.set_path(&format!("{root}/models"));
        Ok(url)
    }

    pub fn list_models(self, base: &str, key: &str) -> Result<Vec<ModelInfo>, Error> {
        self.list_models_with_headers(base, key, &[])
    }

    pub fn list_models_with_headers(
        self,
        base: &str,
        key: &str,
        headers: &[crate::CustomHeader],
    ) -> Result<Vec<ModelInfo>, Error> {
        let url = self.models_url(base, key)?;
        let key = if url.as_str() == format!("{OPENROUTER_BASE_URL}/models") {
            // OpenRouter's public catalogue does not need a credential.
            ""
        } else {
            key
        };
        let http = reqwest::blocking::Client::builder()
            .default_headers(crate::headers::header_map(headers)?)
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(12))
            .connect_timeout(Duration::from_secs(5))
            .build()?;
        let mut models = Vec::new();
        let mut cursor = None;
        // Bound pagination even for a server that always reports more pages.
        for _ in 0..32 {
            let mut request = self.authorize(http.get(url.clone()), key)?;
            if let Some(after) = &cursor {
                request = request.query(&[("after_id", after)]);
            }
            let response = request.send()?;
            let status = response.status();
            if !status.is_success() {
                return Err(Error::Response {
                    status: status.as_u16(),
                    message: match status.as_u16() {
                        401 | 403 => "请检查 API 密钥及模型列表权限",
                        404 | 405 => "服务商未提供模型列表，请手动填写模型 ID",
                        _ => "获取模型列表失败，请稍后重试",
                    }
                    .into(),
                });
            }
            let page: Page = response.json()?;
            for model in page.data {
                let id = model.id.trim();
                if id.is_empty() || id.chars().any(char::is_control) {
                    continue;
                }
                models.push(ModelInfo {
                    id: id.to_owned(),
                    name: model
                        .name
                        .or(model.display_name)
                        .unwrap_or_else(|| id.to_owned()),
                    image_input: model.architecture.is_some_and(|info| {
                        info.input_modalities.iter().any(|item| item == "image")
                    }),
                });
            }
            if !page.has_more || page.last_id.is_none() || page.last_id == cursor {
                break;
            }
            cursor = page.last_id;
        }
        models.sort_by(|a, b| a.id.cmp(&b.id));
        models.dedup_by(|a, b| a.id == b.id);
        if models.is_empty() {
            return Err(Error::EmptyCatalog);
        }
        Ok(models)
    }
}

#[cfg(test)]
mod tests;
