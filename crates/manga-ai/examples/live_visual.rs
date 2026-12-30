//! Manual direct image translation test; never performs OCR or runs in CI.
use serde::Deserialize;
use serde_json::json;
use std::path::PathBuf;
#[derive(usage_rs::Cli)]
struct Options {
    #[usage(long)]
    input: PathBuf,
    #[usage(long)]
    live: bool,
}
#[derive(Deserialize)]
struct Target {
    id: u64,
    image: PathBuf,
}
#[derive(Deserialize)]
struct Input {
    targets: Vec<Target>,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = Options::parse();
    if !options.live {
        return Err("--live is required: one billable image translation request".into());
    }
    let input: Input = serde_json::from_slice(&std::fs::read(options.input)?)?;
    let targets = input
        .targets
        .into_iter()
        .map(|t| {
            Ok(manga_ai::ImageUnit {
                id: t.id,
                image: image::open(t.image)?.to_rgb8(),
            })
        })
        .collect::<Result<Vec<_>, image::ImageError>>()?;
    let mut client = manga_ai::Client::new(manga_ai::Config {
        protocol: manga_ai::Protocol::OpenAi,
        base_url: manga_ai::OPENROUTER_BASE_URL.into(),
        key: zeroize::Zeroizing::new(std::env::var("OPENROUTER_API_KEY")?),
        headers: Vec::new(),
        vision_model: manga_ai::OPENROUTER_VISION_MODEL.into(),
        text_model: manga_ai::OPENROUTER_TEXT_MODEL.into(),
    })?;
    let result = client.translate_images(&targets, None)?;
    let translations: Vec<_> = result
        .translations
        .iter()
        .map(|t| json!({"id":t.id,"translation":t.text}))
        .collect();
    println!(
        "{}",
        json!({"translations":translations,"usage":result.usage,"ocr_requests":0})
    );
    Ok(())
}
