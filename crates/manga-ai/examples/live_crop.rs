//! Explicit live smoke test. Uploads one already-cropped image in two workflows.
//! Run only with user authorization; three billable requests, no automatic retries.
use manga_ai::{Client, Completion, Config};
use serde_json::json;
use std::{path::PathBuf, time::Instant};
#[derive(usage_rs::Cli)]
struct Options {
    #[usage(long)]
    input: PathBuf,
    /// Required opt-in: this example performs three live, billable API requests.
    #[usage(long)]
    live: bool,
}
fn record(stage: &str, start: Instant, result: Completion) -> String {
    println!(
        "{}",
        json!({"stage":stage,"elapsed_ms":start.elapsed().as_millis(),"text":result.text,"usage":result.usage})
    );
    result.text
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = Options::parse();
    if !options.live {
        return Err(
            "--live is required: this uploads the crop and makes three billable requests".into(),
        );
    }
    let key = zeroize::Zeroizing::new(std::env::var("OPENROUTER_API_KEY")?);
    let mut client = Client::new(Config {
        protocol: manga_ai::Protocol::OpenAi,
        base_url: manga_ai::OPENROUTER_BASE_URL.into(),
        key,
        headers: Vec::new(),
        vision_model: manga_ai::OPENROUTER_VISION_MODEL.into(),
        text_model: manga_ai::OPENROUTER_TEXT_MODEL.into(),
    })?;
    let image = image::open(options.input)?.to_rgb8();
    let start = Instant::now();
    let result = client.image_with_usage(&image, false)?;
    let source = record("ocr", start, result);
    let start = Instant::now();
    let result = client.translate_with_usage(&source)?;
    record("translation", start, result);
    let start = Instant::now();
    let result = client.image_with_usage(&image, true)?;
    record("direct_translation", start, result);
    Ok(())
}
