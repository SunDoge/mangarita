//! Manual, single-request contextual translation smoke test. Never runs in CI.
use serde::Deserialize;
use serde_json::json;
use std::{path::PathBuf, time::Instant};
#[derive(usage_rs::Cli)]
struct Options {
    #[usage(long)]
    input: PathBuf,
    #[usage(long)]
    live: bool,
}
#[derive(Deserialize)]
struct Input {
    targets: Vec<manga_ai::TranslationUnit>,
    context: Vec<manga_ai::TranslationUnit>,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = Options::parse();
    if !options.live {
        return Err("--live is required: one billable API request".into());
    }
    let input: Input = serde_json::from_slice(&std::fs::read(options.input)?)?;
    let key = zeroize::Zeroizing::new(std::env::var("OPENROUTER_API_KEY")?);
    let client = manga_ai::Client::new(manga_ai::Config {
        protocol: manga_ai::Protocol::OpenAi,
        base_url: manga_ai::OPENROUTER_BASE_URL.into(),
        key,
        headers: Vec::new(),
        vision_model: manga_ai::OPENROUTER_VISION_MODEL.into(),
        text_model: manga_ai::OPENROUTER_TEXT_MODEL.into(),
    })?;
    let start = Instant::now();
    let result = client.translate_page(&input.targets, &input.context)?;
    let translations: Vec<_> = result
        .translations
        .iter()
        .map(|t| json!({"id":t.id,"translation":t.text}))
        .collect();
    println!(
        "{}",
        json!({"elapsed_ms":start.elapsed().as_millis(),"translations":translations,"usage":result.usage})
    );
    Ok(())
}
