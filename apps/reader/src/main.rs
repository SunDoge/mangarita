#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;

use manga_service::settings::default_ort_library;
#[derive(usage_rs::Cli)]
#[usage(about = "Mangarita — local-first manga reading, OCR, translation and typesetting")]
struct Options {
    #[usage(long)]
    input: Option<PathBuf>,
    #[usage(long)]
    model: Option<PathBuf>,
    #[usage(long)]
    ort_library: Option<PathBuf>,
    /// Run local inference without a window and print original-coordinate boxes.
    #[usage(long)]
    detect: Option<PathBuf>,
    /// Recognize one cropped manga text image with the local OCR model and exit.
    #[usage(long)]
    ocr: Option<PathBuf>,
    /// Local OCR ONNX model; defaults to models/ocr.onnx.
    #[usage(long)]
    ocr_model: Option<PathBuf>,
    /// Local OCR character vocabulary; defaults to models/ocr-vocab.json.
    #[usage(long)]
    ocr_vocab: Option<PathBuf>,
    /// Render one offline UI screenshot, without invoking remote services.
    #[usage(long)]
    capture: Option<PathBuf>,
    /// Load isolated UI fixture state, with no user credentials or remote calls.
    #[usage(long)]
    scenario: Option<PathBuf>,
}
#[derive(Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewState {
    #[serde(default)]
    document: Option<PathBuf>,
    #[serde(default)]
    screen: Option<mangarita::Screen>,
    #[serde(default)]
    editing: bool,
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()),
        )
        .with_writer(std::io::stderr)
        .try_init();
    let options = Options::parse();
    if let Some(path) = options.scenario {
        let output = options.capture.ok_or("--scenario requires --capture")?;
        let scenario = plico_desktop::PreviewScenario::<PreviewState>::load(&path)?;
        let has_document = scenario.state.document.is_some();
        let mut app = if let Some(document) = &scenario.state.document {
            mangarita::Workspace::for_preview(
                path.parent()
                    .unwrap_or(std::path::Path::new("."))
                    .join(document),
                scenario.state.editing,
            )
        } else {
            mangarita::Workspace::isolated_preview()
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while app.is_busy() && std::time::Instant::now() < deadline {
            app.poll();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if app.is_busy() {
            return Err("preview document load timed out".into());
        }
        if has_document {
            app.ensure_preview_ready()?;
        }
        if let Some(screen) = scenario.state.screen {
            app.navigate(screen);
        }
        scenario.render_tree(move |_| app)?.write_png(output)?;
        return Ok(());
    }
    let library = options
        .ort_library
        .map(manga_service::settings::resolve_asset);
    if let Some(path) = options.ocr {
        let image = image::open(path)?.to_rgb8();
        let model = manga_service::settings::resolve_asset(
            options
                .ocr_model
                .unwrap_or_else(|| "models/ocr.onnx".into()),
        );
        let vocab = manga_service::settings::resolve_asset(
            options
                .ocr_vocab
                .unwrap_or_else(|| "models/ocr-vocab.json".into()),
        );
        let library = library.or_else(default_ort_library);
        let ocr = manga_inference::Ocr::load(&model, &vocab, library.as_deref())?;
        let started = std::time::Instant::now();
        let text = ocr.recognize(&image)?;
        println!("{text}");
        eprintln!(
            "{}x{} -> OCR {}px in {:.2?}",
            image.width(),
            image.height(),
            ocr.input_size(),
            started.elapsed()
        );
        return Ok(());
    }
    if let Some(path) = options.detect {
        let image = image::open(path)?.to_rgb8();
        let model = manga_service::settings::resolve_asset(
            options.model.unwrap_or_else(|| "models/text.onnx".into()),
        );
        let library = library.or_else(default_ort_library);
        let mut detector = manga_inference::Detector::load(&model, library.as_deref())?;
        let output = detector.detect(&image, 0.25, 0.65)?;
        let rows: Vec<_> = output
            .iter()
            .map(|r| serde_json::json!({"bbox_xyxy":r.rect.0,"score":r.confidence}))
            .collect();
        println!("{}", serde_json::to_string_pretty(&rows)?);
        return Ok(());
    }
    let mut workspace = mangarita::Workspace::configured(options.model, library);
    if let Some(path) = options.input {
        workspace.open(path);
    }
    if let Some(path) = options.capture {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while workspace.is_busy() && std::time::Instant::now() < deadline {
            workspace.poll();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        if workspace.is_busy() {
            return Err("image load timed out".into());
        }
        let mut source = plico_tree::TreeSource::new(workspace);
        plico_desktop::capture(&mut source, plico_desktop::CaptureOptions::new(1440, 900))?
            .write_png(&path)?;
        return Ok(());
    }
    plico_desktop::run_tree(
        workspace,
        plico_desktop::WindowOptions::new()
            .title("Mangarita")
            .initial_inner_size(1440, 900)
            .min_inner_size(1120, 720),
    )?;
    Ok(())
}
