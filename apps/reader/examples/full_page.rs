//! Manual end-to-end demo. Requires --live and OPENROUTER_API_KEY.
use std::path::PathBuf;
#[derive(usage_rs::Cli)]
struct Options {
    #[usage(long)]
    input: PathBuf,
    #[usage(long)]
    output: PathBuf,
    #[usage(long)]
    live: bool,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = Options::parse();
    if !options.live {
        return Err("--live required for billable image translation".into());
    }
    std::fs::create_dir_all(&options.output)?;
    let image = image::open(&options.input)?.to_rgb8();
    let mut detector = manga_inference::Detector::load(
        std::path::Path::new("models/text.onnx"),
        Some(std::path::Path::new("models/libonnxruntime.so")),
    )?;
    let detected = detector.detect(&image, 0.25, 0.65)?;
    let mut regions: Vec<_> = detected
        .into_iter()
        .enumerate()
        .map(|(i, d)| {
            manga_core::Region::new(
                i as u64 + 2,
                d.rect,
                manga_core::Origin::Detected,
                Some(d.confidence),
            )
        })
        .collect();
    println!("Detected {} regions", regions.len());
    let mut client = manga_ai::Client::new(manga_ai::Config {
        protocol: manga_ai::Protocol::OpenAi,
        base_url: manga_ai::OPENROUTER_BASE_URL.into(),
        key: zeroize::Zeroizing::new(std::env::var("OPENROUTER_API_KEY")?),
        headers: Vec::new(),
        vision_model: manga_ai::OPENROUTER_VISION_MODEL.into(),
        text_model: manga_ai::OPENROUTER_TEXT_MODEL.into(),
    })?;
    let mut usage = Vec::new();
    for chunk in regions.chunks_mut(4) {
        let targets: Vec<_> = chunk
            .iter()
            .map(|r| {
                let [x1, y1, x2, y2] = r.rect.0;
                let (x, y) = (x1.floor().max(0.) as u32, y1.floor().max(0.) as u32);
                let (right, bottom) = (
                    (x2.ceil() as u32).min(image.width()),
                    (y2.ceil() as u32).min(image.height()),
                );
                manga_ai::ImageUnit {
                    id: r.id,
                    image: image::imageops::crop_imm(&image, x, y, right - x, bottom - y)
                        .to_image(),
                }
            })
            .collect();
        let result = client.translate_images(&targets, None)?;
        usage.push(result.usage);
        for r in chunk {
            let t = result
                .translations
                .iter()
                .find(|t| t.id == r.id)
                .ok_or("missing target")?;
            r.edit_translation(t.text.clone());
            println!("{}: {}", r.id, r.translation);
        }
    }
    assert!(regions.iter().all(|r| !r.translation.trim().is_empty()));
    let count = regions.len();
    let project = manga_core::Project {
        version: 1,
        next_id: count as u64 + 2,
        pages: vec![manga_core::Page {
            id: 1,
            path: options.input.canonicalize()?,
            width: image.width(),
            height: image.height(),
            regions,
        }],
    };
    project.save(&options.output.join("all-filled.manga"))?;
    std::fs::write(
        options.output.join("usage.json"),
        serde_json::to_vec_pretty(&usage)?,
    )?;
    manga_typeset::compose(&project.pages[0].path, &project.pages[0].regions, 28.)?
        .save(options.output.join("all-filled.png"))?;
    println!("Filled {count}/{count}; saved project and PNG");
    Ok(())
}
