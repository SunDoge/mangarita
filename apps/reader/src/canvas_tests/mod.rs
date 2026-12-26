mod document;
mod editing;
mod layout;
mod models;
mod nova;
mod providers;
use super::*;
use ::image;
use plico_tree::{Size, TreeTester};

use plico_renderer::{Point, PointerPhase, UiEvent, Widget, WidgetGeometry};

pub(super) fn fixture() -> (Workspace, ImageCanvas) {
    let mut app = Workspace::new("unused.onnx".into(), None);
    app.editor.editing = true;
    let page_id = app.project.id();
    let region_id = app.project.id();
    let mut region = Region::new(
        region_id,
        Rect([10., 20., 60., 80.]),
        Origin::Detected,
        Some(0.9),
    );
    region.source = "original".into();
    region.translation = "translated".into();
    region.ocr = Status::Done;
    region.translate = Status::Done;
    app.project.pages.push(Page {
        id: page_id,
        path: "unused.png".into(),
        width: 100,
        height: 200,
        regions: vec![region],
    });
    let image = Arc::new(RasterImage::from_rgba(image::RgbaImage::from_pixel(
        100,
        200,
        image::Rgba([255; 4]),
    )));
    app.canvas.original = Some((page_id, image.clone()));
    app.canvas.state.set_document(Some(image), vec![]);
    app.select(Some(region_id));
    app.sync_regions();
    app.canvas.state.set_tool(CanvasTool::Select);
    let mut widget = ImageCanvas::new(app.canvas.state.clone());
    widget.layout_changed(WidgetGeometry {
        content_size: [200., 400.],
        device_scale: 2.,
        local_to_window: [1., 0., 0., 1., 0., 0.],
        window_to_local: [1., 0., 0., 1., 0., 0.],
    });
    (app, widget)
}

fn pointer(widget: &mut ImageCanvas, phase: PointerPhase, x: f64, y: f64) {
    widget.handle_event(&UiEvent::mouse_drag(
        phase,
        Point { x, y },
        Default::default(),
    ));
}

fn drain_foreground(app: &mut Workspace) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while app.is_busy() && std::time::Instant::now() < deadline {
        app.poll();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(
        !app.is_busy(),
        "foreground job did not finish: {}",
        app.message
    );
}
