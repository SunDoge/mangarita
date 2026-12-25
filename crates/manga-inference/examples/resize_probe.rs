//! Export resize candidates from the same decoded input for external comparison.
use image::imageops::{self, FilterType};
use std::path::PathBuf;
#[derive(usage_rs::Cli)]
struct Options {
    #[usage(long)]
    input: PathBuf,
    #[usage(long)]
    output: PathBuf,
    #[usage(long, default = "960")]
    size: u32,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = Options::parse();
    if options.size == 0 {
        return Err("size must be positive".into());
    }
    let image = image::open(&options.input)?.to_rgb8();
    let ratio = (options.size as f64 / image.width() as f64)
        .min(options.size as f64 / image.height() as f64);
    let (width, height) = (
        ((image.width() as f64 * ratio) as u32).max(1),
        ((image.height() as f64 * ratio) as u32).max(1),
    );
    std::fs::create_dir_all(&options.output)?;
    image.save(options.output.join("decoded.png"))?;
    for (name, filter) in [
        ("nearest", FilterType::Nearest),
        ("triangle", FilterType::Triangle),
        ("cubic", FilterType::CatmullRom),
        ("gaussian", FilterType::Gaussian),
        ("lanczos3", FilterType::Lanczos3),
    ] {
        imageops::resize(&image, width, height, filter)
            .save(options.output.join(format!("{name}.png")))?;
    }
    // Existing image crate bilinear sampling: half-pixel centres, no resize antialiasing.
    let bilinear = manga_inference::resize_linear(&image, width, height);
    bilinear.save(options.output.join("bilinear.png"))?;
    Ok(())
}
