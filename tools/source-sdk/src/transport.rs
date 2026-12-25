use super::{Reply, Result, error, read};
use std::{collections::HashMap, path::Path, sync::Arc, time::Duration};
use url::Url;

const MAX_BODY: usize = 512 * 1024;

pub enum Access {
    Offline,
    Fixtures(HashMap<String, String>),
    /// A separate host grant, independent of the plugin's declaration.
    Https(Vec<String>),
}
impl Access {
    pub fn fixtures(path: &Path) -> Result<Self> {
        serde_json::from_str(&read(path, 8 << 20)?)
            .map(Self::Fixtures)
            .map_err(error)
    }
}

pub(super) fn validate(raw: &str, hosts: &[String]) -> Result<Url> {
    let url = Url::parse(raw).map_err(error)?;
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || !hosts.iter().any(|h| Some(h.as_str()) == url.domain())
    {
        return Err(error(
            "expected HTTPS URL on an allowed domain without credentials, custom port or fragment",
        ));
    }
    Ok(url)
}

#[derive(Clone)]
pub(super) struct Network {
    hosts: Arc<[String]>,
    fixtures: Arc<HashMap<String, String>>,
    client: Option<reqwest::Client>,
}
impl Network {
    pub fn new(declared: &[String], access: Access) -> Result<Self> {
        for host in declared {
            if host.contains('*')
                || Url::parse(&format!("https://{host}/"))
                    .ok()
                    .and_then(|u| u.domain().map(str::to_owned))
                    .as_ref()
                    != Some(host)
            {
                return Err(error(format!("invalid domain {host}")));
            }
        }
        let mut fixtures = HashMap::new();
        let mut client = None;
        let mut hosts = declared.to_vec();
        match access {
            Access::Offline => hosts.clear(),
            Access::Fixtures(map) => fixtures = map,
            Access::Https(granted) => {
                if granted.iter().any(|h| !declared.contains(h)) {
                    return Err(error("grant includes undeclared domain"));
                }
                hosts = granted;
                client = Some(
                    reqwest::Client::builder()
                        .https_only(true)
                        .redirect(reqwest::redirect::Policy::none())
                        .timeout(Duration::from_secs(10))
                        .build()
                        .map_err(error)?,
                );
            }
        }
        Ok(Self {
            hosts: hosts.into(),
            fixtures: Arc::new(fixtures),
            client,
        })
    }

    pub async fn get(&self, raw: String) -> Result<String> {
        let url = validate(&raw, &self.hosts)?;
        let Some(client) = &self.client else {
            let body = self
                .fixtures
                .get(url.as_str())
                .ok_or_else(|| error(format!("missing fixture for {url}")))?;
            if body.len() > MAX_BODY {
                return Err(error("fixture too large"));
            }
            return Ok(body.clone());
        };
        let mut response = client
            .get(url)
            .send()
            .await
            .map_err(|e| error(e.without_url()))?;
        if !response.status().is_success() {
            return Err(error(response.status()));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| error(e.without_url()))? {
            if bytes.len() + chunk.len() > MAX_BODY {
                return Err(error("response too large"));
            }
            bytes.extend_from_slice(&chunk);
        }
        String::from_utf8(bytes).map_err(error)
    }
}

pub(super) fn select(html: String, css: String, attr: String) -> Reply<Vec<String>> {
    if html.len() > MAX_BODY || css.len() > 256 {
        return Err("selector or HTML too large".into());
    }
    let selector = scraper::Selector::parse(&css).map_err(|_| "invalid CSS selector")?;
    let document = scraper::Html::parse_document(&html);
    let mut result = Vec::new();
    let mut size = 0;
    for node in document.select(&selector) {
        let value = if attr.is_empty() {
            node.text().collect::<String>()
        } else {
            node.attr(&attr).unwrap_or_default().to_owned()
        };
        size += value.len();
        if size > MAX_BODY || result.len() >= 2048 {
            return Err("selection too large".into());
        }
        result.push(value);
    }
    Ok(result)
}
