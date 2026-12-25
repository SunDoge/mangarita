//! Load an ONNX super-resolution model and upscale one page.
//!
//! ```sh
//! cargo run -p manga-inference --features super-resolution --example upscale_probe -- \
//!   --model models/mangajanai_2x_1920.onnx --input page.png --output out.png
//! ```
use manga_inference::{UpscaleOptions, Upscaler};
use std::path::PathBuf;
use std::time::Instant;

#[derive(usage_rs::Cli)]
#[usage(about = "Upscale one manga page with an ONNX super-resolution model")]
struct Options {
    #[usage(long)]
    model: PathBuf,
    #[usage(long)]
    input: PathBuf,
    #[usage(long)]
    output: PathBuf,
    /// ONNX Runtime dynamic library; defaults to ORT_DYLIB_PATH or the local models directory.
    #[usage(long)]
    library: Option<PathBuf>,
    #[usage(long, default = "512")]
    tile: u32,
    #[usage(long, default = "16")]
    overlap: u32,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = Options::parse();
    let image = image::open(&options.input)?.to_rgb8();
    let mut upscaler = Upscaler::load(&options.model, options.library.as_deref())?;
    eprintln!(
        "input {:?} -> output {:?}, fixed tile {:?}, scale {}",
        upscaler.input_shape(),
        upscaler.output_shape(),
        upscaler.fixed_tile(),
        upscaler.scale()
    );
    let started = Instant::now();
    let output = upscaler.upscale_with_progress(
        &image,
        UpscaleOptions {
            tile: options.tile,
            overlap: options.overlap,
        },
        |done, total| eprintln!("tile {done}/{total}"),
    )?;
    output.save(&options.output)?;
    eprintln!(
        "{}x{} -> {}x{} in {:.2?}",
        image.width(),
        image.height(),
        output.width(),
        output.height(),
        started.elapsed()
    );
    Ok(())
}
