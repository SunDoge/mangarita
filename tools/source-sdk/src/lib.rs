#![doc = include_str!("../README.md")]
mod transport;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, path::Path, time::Duration};
pub use transport::Access;
use tyle::{Host, Script, Tyle};

#[derive(Debug, snafu::Snafu)]
#[snafu(display("{message}"))]
pub struct Error {
    message: String,
}

fn error(message: impl ToString) -> Error {
    Error {
        message: message.to_string(),
    }
}
type Result<T> = std::result::Result<T, Error>;
type Reply<T> = std::result::Result<T, String>;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api: u32,
    pub hosts: Vec<String>,
}

#[derive(Debug, Tyle, Serialize)]
pub struct Gallery {
    pub id: String,
    pub title: String,
    pub cover: String,
}

#[derive(Debug, Tyle, Serialize)]
pub struct SearchPage {
    pub items: Vec<Gallery>,
    pub has_more: bool,
}

#[derive(Debug, Tyle, Serialize)]
pub struct Detail {
    pub gallery: Gallery,
    pub description: String,
}

#[derive(Debug, Tyle, Serialize)]
pub struct Chapter {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Tyle, Serialize)]
pub struct Page {
    pub url: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum Request {
    Search { query: String, page: i64 },
    Detail { id: String },
    Chapters { id: String },
    Pages { id: String },
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Output {
    Search(SearchPage),
    Detail(Detail),
    Chapters(Vec<Chapter>),
    Pages(Vec<Page>),
}

pub struct Source {
    manifest: Manifest,
    script: Script,
}

fn read(path: &Path, limit: u64) -> Result<String> {
    use std::io::Read;
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(limit + 1).read_to_string(&mut text))
        .map_err(|e| error(format!("{}: {e}", path.display())))?;
    if text.len() as u64 > limit {
        return Err(error(format!("{} too large", path.display())));
    }
    Ok(text)
}

impl Source {
    pub fn load(dir: &Path, access: Access) -> Result<Self> {
        let manifest: Manifest =
            toml::from_str(&read(&dir.join("plugin.toml"), 16384)?).map_err(error)?;
        if manifest.api != 1
            || manifest.id.is_empty()
            || !manifest
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
            || manifest.name.trim().is_empty()
            || manifest.version.trim().is_empty()
        {
            return Err(error("expected API 1, a valid plugin id, name and version"));
        }
        let net = transport::Network::new(&manifest.hosts, access)?;
        let path = dir.join("main.tyl");
        let source = read(&path, tyle::MAX_BYTES as u64)?;
        let script = Host::new()
            .ty::<SearchPage>()
            .ty::<Detail>()
            .ty::<Chapter>()
            .ty::<Page>()
            .bind_async("http_get", 100_000, move |url: String| {
                let net = net.clone();
                async move { net.get(url).await.map_err(|e| e.to_string()) }
            })
            .bind("url_encode", 100, |value: String| {
                url::form_urlencoded::byte_serialize(value.as_bytes()).collect::<String>()
            })
            .bind("select", 50_000, transport::select)
            .bind("url_join", 100, |base: String, path: String| {
                url::Url::parse(&base)
                    .and_then(|u| u.join(&path))
                    .map(String::from)
                    .map_err(|e| e.to_string())
            })
            .compile(&source)
            .map_err(|e| {
                if let tyle::BindError::Compile { source: diagnostic } = &e
                    && let Some(before) = source.get(..diagnostic.span.start)
                {
                    let line = before.bytes().filter(|b| *b == b'\n').count() + 1;
                    let column = before
                        .rsplit('\n')
                        .next()
                        .unwrap_or_default()
                        .chars()
                        .count()
                        + 1;
                    return error(format!("{}:{line}:{column}: {e}", path.display()));
                }
                error(format!("{}: {e}", path.display()))
            })?;
        let module = script.module();
        macro_rules! require {
            ($name:literal, $args:ty, $ret:ty) => {
                module
                    .function::<$args, Reply<$ret>>($name)
                    .map_err(|e| error(format!("invalid export {}: {e}", $name)))?;
            };
        }
        require!("search", (String, i64), SearchPage);
        require!("detail", (String,), Detail);
        require!("chapters", (String,), Vec<Chapter>);
        require!("pages", (String,), Vec<Page>);
        Ok(Self { manifest, script })
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// Each call has its own VM and budget. Drop the future to cancel pending I/O.
    pub async fn run(&self, request: Request) -> Result<Output> {
        tokio::time::timeout(Duration::from_secs(20), self.execute(request))
            .await
            .map_err(|_| error("source timed out"))?
    }

    async fn execute(&self, request: Request) -> Result<Output> {
        macro_rules! call {
            ($name:literal, $args:expr, $ty:ty) => {
                self.script
                    .call_async::<Reply<$ty>>($name, $args, 1_000_000)
                    .await
                    .map_err(|e| error(format!("{} VM: {e}", $name)))?
                    .map_err(|e| error(format!("{}: {e}", $name)))?
            };
        }
        let gallery = |item: &Gallery| {
            nonempty(&item.id)?;
            nonempty(&item.title)?;
            transport::validate(&item.cover, &self.manifest.hosts).map(|_| ())
        };
        match request {
            Request::Search { query, page } => {
                if page < 1 {
                    return Err(error("page must be positive"));
                }
                let result = call!("search", (query, page), SearchPage);
                unique(result.items.iter().map(|item| item.id.as_str()))?;
                for item in &result.items {
                    gallery(item)?;
                }
                Ok(Output::Search(result))
            }
            Request::Detail { id } => {
                nonempty(&id)?;
                let detail = call!("detail", (id.clone(),), Detail);
                gallery(&detail.gallery)?;
                if detail.gallery.id != id {
                    return Err(error("detail id mismatch"));
                }
                Ok(Output::Detail(detail))
            }
            Request::Chapters { id } => {
                nonempty(&id)?;
                let chapters = call!("chapters", (id,), Vec<Chapter>);
                unique(chapters.iter().map(|c| c.id.as_str()))?;
                for chapter in &chapters {
                    nonempty(&chapter.title)?;
                }
                Ok(Output::Chapters(chapters))
            }
            Request::Pages { id } => {
                nonempty(&id)?;
                let pages = call!("pages", (id,), Vec<Page>);
                for page in &pages {
                    transport::validate(&page.url, &self.manifest.hosts)?;
                }
                Ok(Output::Pages(pages))
            }
        }
    }
}

fn nonempty(s: &str) -> Result<()> {
    if s.trim().is_empty() {
        return Err(error("empty id or title"));
    }
    Ok(())
}

fn unique<'a>(ids: impl Iterator<Item = &'a str>) -> Result<()> {
    let mut seen = HashSet::new();
    for id in ids {
        nonempty(id)?;
        if !seen.insert(id) {
            return Err(error(format!("duplicate id {id}")));
        }
    }
    Ok(())
}
