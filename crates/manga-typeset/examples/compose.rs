//! Offline composition of one project's page; no network requests.
use std::path::PathBuf;
#[derive(usage_rs::Cli)]
struct Options {
    #[usage(long)]
    project: PathBuf,
    #[usage(long)]
    output: PathBuf,
    #[usage(long, default = "1")]
    page: usize,
    #[usage(long, default = "28")]
    font_size: f32,
    /// Reuse the same GPU compositor to distinguish initialization from warm jobs.
    #[usage(long, default = "1")]
    repeat: usize,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = Options::parse();
    let project = manga_core::Project::load(&options.project)?;
    let page = options
        .page
        .checked_sub(1)
        .and_then(|i| project.pages.get(i))
        .ok_or("page is out of range")?;
    if options.repeat == 0 {
        return Err("--repeat must be positive".into());
    }
    let init = std::time::Instant::now();
    let mut compositor = manga_typeset::Compositor::new()?;
    eprintln!(
        "adapter={} init_ms={:.2}",
        compositor.adapter_name(),
        init.elapsed().as_secs_f64() * 1000.
    );
    for index in 0..options.repeat {
        let start = std::time::Instant::now();
        let pixels = compositor.compose(&page.path, &page.regions, options.font_size)?;
        eprintln!(
            "job={} compose_ms={:.2} size={}x{}",
            index + 1,
            start.elapsed().as_secs_f64() * 1000.,
            pixels.width(),
            pixels.height()
        );
        if index + 1 == options.repeat {
            pixels.save(&options.output)?;
        }
    }
    Ok(())
}
