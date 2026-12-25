//! Provider model catalogue; no billable completion requests.
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub image_input: bool,
}
pub fn list_models(base: &str, key: &str) -> Result<Vec<ModelInfo>, super::Error> {
    let http = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()?;
    let mut request = http.get(format!("{}/models", base.trim_end_matches('/')));
    if !key.is_empty() {
        request = request.bearer_auth(key);
    }
    let body: serde_json::Value = request.send()?.error_for_status()?.json()?;
    let models = body["data"].as_array().ok_or(super::Error::Empty)?;
    Ok(models
        .iter()
        .filter_map(|m| {
            Some(ModelInfo {
                id: m["id"].as_str()?.into(),
                name: m["name"].as_str().unwrap_or(m["id"].as_str()?).into(),
                image_input: m["architecture"]["input_modalities"]
                    .as_array()
                    .is_some_and(|v| v.iter().any(|x| x == "image")),
            })
        })
        .collect())
}
