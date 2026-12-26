use super::*;

#[test]
fn context_change_rejects_all_translations_without_partial_writes() {
    let (mut app, _) = fixture();
    let page = app.project.pages[0].id;
    let extra = app.project.id();
    let mut context = Region::new(extra, Rect([10., 100., 60., 150.]), Origin::Manual, None);
    context.source = "手術は成功した".into();
    app.project.pages[0].regions.push(context);
    let snapshots: Vec<_> = app.project.pages[0]
        .regions
        .iter()
        .map(|r| worker::SourceSnapshot {
            ticket: manga_core::Ticket {
                page,
                region: r.id,
                revision: r.revision,
            },
            source: r.source.clone(),
        })
        .collect();
    let ticket = app
        .project
        .ticket(page, app.project.pages[0].regions[0].id)
        .unwrap();
    app.project.pages[0].regions[1].edit_source("context changed".into());
    assert!(!app.apply_translations(&snapshots, vec![(ticket, "新译文".into())]));
    assert_eq!(app.project.pages[0].regions[0].translation, "translated");
    assert!(!app.canvas.pending_fill);
}

#[test]
fn validated_translation_is_applied_by_id_and_requests_fill() {
    let (mut app, _) = fixture();
    let page = app.project.pages[0].id;
    let region = &app.project.pages[0].regions[0];
    let ticket = manga_core::Ticket {
        page,
        region: region.id,
        revision: region.revision,
    };
    let snapshots = vec![worker::SourceSnapshot {
        ticket,
        source: region.source.clone(),
    }];
    assert!(app.apply_translations(&snapshots, vec![(ticket, "译文回填".into())]));
    assert_eq!(app.editor.translation, "译文回填");
    assert!(app.canvas.pending_fill);
}

#[test]
fn stale_composition_is_rejected_after_edit_or_font_change() {
    let (mut app, _) = fixture();
    let page = app.project.pages[0].id;
    let stamps: Vec<_> = app.project.pages[0]
        .regions
        .iter()
        .map(|r| (r.id, r.revision))
        .collect();
    let scene = Arc::new(plico_renderer::Scene::new());
    assert!(!app.apply_preview(
        page,
        &stamps,
        app.canvas.font_size as f32 + 1.,
        scene.clone(),
        &[]
    ));
    app.project.pages[0].regions[0].edit_translation("changed".into());
    assert!(!app.apply_preview(page, &stamps, app.canvas.font_size as f32, scene, &[]));
    assert!(app.canvas.preview.is_none());
}

#[test]
fn detected_box_can_be_moved_without_selection_cancelling_the_drag() {
    let (mut app, mut widget) = fixture();
    app.recognition.auto_ocr = false;
    let id = app.project.pages[0].regions[0].id;
    let ticket = app.project.ticket(app.project.pages[0].id, id).unwrap();
    pointer(&mut widget, PointerPhase::Down, 70., 100.);
    assert!(app.poll());
    assert_eq!(app.project.pages[0].regions[0].revision, 0);
    pointer(&mut widget, PointerPhase::Up, 90., 120.);
    assert!(app.poll());
    let region = &app.project.pages[0].regions[0];
    assert_eq!(region.rect, Rect([20., 30., 70., 90.]));
    assert_eq!(region.origin, Origin::Manual);
    assert_eq!(region.revision, 1);
    assert!(region.source.is_empty());
    assert!(region.translation.is_empty());
    assert!(app.project.accept(ticket).is_none());
    assert_eq!(
        recognition::Recognition::idle_ocr_tickets(&app.project.pages[0]).count(),
        1
    );
}

#[test]
fn hand_draw_after_zoom_and_pan_records_original_pixels() {
    let (mut app, mut widget) = fixture();
    app.canvas.state.set_tool(CanvasTool::Draw);
    app.canvas.state.zoom(2.);
    app.canvas.state.pan([20., -10.]);
    pointer(&mut widget, PointerPhase::Down, 100., 110.);
    pointer(&mut widget, PointerPhase::Up, 180., 230.);
    assert!(app.poll());
    let region = app.project.pages[0].regions.last().unwrap();
    assert_eq!(region.rect, Rect([45., 80., 65., 110.]));
    assert_eq!(region.origin, Origin::Manual);
    assert_eq!(app.editor.selected, Some(region.id));
    assert_eq!(app.canvas.state.scale(), 4.);
}

#[test]
fn preview_without_translation_does_not_start_or_claim_success() {
    let (mut app, _) = fixture();
    app.project.pages[0].regions[0].translation.clear();
    let page = app.project.pages[0].clone();
    app.start_preview(page);
    assert!(!app.is_busy());
    assert!(app.canvas.preview.is_none());
    assert!(app.message.contains("没有译文"));
}

#[test]
fn partial_preview_is_visible_and_reports_failed_regions() {
    let (mut app, _) = fixture();
    let page = app.project.pages[0].id;
    let stamps: Vec<_> = app.project.pages[0]
        .regions
        .iter()
        .map(|r| (r.id, r.revision))
        .collect();
    let scene = Arc::new(plico_renderer::Scene::new());
    let failures = [manga_typeset::RegionFailure {
        id: 7,
        message: "区域 7 无法容纳译文".into(),
    }];
    assert!(app.apply_preview(page, &stamps, 28., scene, &failures));
    assert!(app.canvas.preview.is_some());
    assert!(app.message.contains("1 个区域失败"));
    assert!(app.message.contains("区域 7"));
    assert_eq!(app.canvas.warning.as_deref(), Some(app.message.as_str()));
}

#[test]
fn preview_and_restoration_preserve_zoom_and_boxes() {
    let (mut app, mut widget) = fixture();
    let page = app.project.pages[0].id;
    app.canvas.state.zoom(1.5);
    app.canvas.state.pan([12., -7.]);
    let region = &app.project.pages[0].regions[0];
    let stamps = [(region.id, region.revision)];
    assert!(app.apply_preview(
        page,
        &stamps,
        28.,
        Arc::new(plico_renderer::Scene::new()),
        &[]
    ));
    // Original lower-right (60,80) is (142,133) in this viewport.
    pointer(&mut widget, PointerPhase::Down, 142., 133.);
    app.poll();
    pointer(&mut widget, PointerPhase::Up, 172., 163.);
    app.poll();
    assert!(app.canvas.preview.is_none());
    assert_eq!(app.canvas.state.scale(), 3.);
    assert_eq!(
        app.project.pages[0].regions[0].rect,
        Rect([10., 20., 70., 90.])
    );
}

#[test]
fn worker_installs_scene_preview_without_replacing_the_page() {
    let (mut app, _) = fixture();
    let page = app.current().unwrap().clone();
    let original = app.canvas.original.as_ref().unwrap().1.clone();
    app.canvas.state.zoom(1.5);
    app.start_preview(page);
    drain_foreground(&mut app);
    assert!(app.canvas.preview.is_some(), "{}", app.message);
    app.canvas.restore_original();
    assert!(app.canvas.preview.is_none());
    assert!(Arc::ptr_eq(&app.canvas.original.unwrap().1, &original));
    assert_eq!(app.canvas.state.scale(), 3.);
}
