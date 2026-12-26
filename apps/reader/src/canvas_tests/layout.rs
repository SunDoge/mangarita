use super::*;

#[test]
fn hosted_canvas_routes_pointer_and_zoom_through_the_tree() {
    use plico_renderer::FrameSource;
    let (mut app, _) = fixture();
    app.router.go(Screen::Reader);
    app.select(None);
    app.sync_regions();
    let mut ui = TreeTester::with_viewport(app, Size::new(1120., 720.));
    let [left, top, right, bottom] = ui.find("漫画画布").unwrap().bounds;
    let scale = ui.view().canvas.state.scale() as f32;
    // Hit the middle of the region at (35, 50) in the centered 100 × 200 page.
    ui.click_point(
        (left + right) * 0.5 - 15. * scale,
        (top + bottom) * 0.5 - 50. * scale,
    );
    ui.source.poll_async();
    ui.frame();
    assert_eq!(ui.view().editor.source, "original");
    ui.click("放大图片");
    ui.source.poll_async();
    ui.frame();
    assert!(ui.view().canvas.state.scale() > f64::from(scale));
    assert!(!ui.view().document.dirty());
}

#[test]
fn page_panel_is_optional_and_preserves_the_editor() {
    let (mut app, _) = fixture();
    app.router.go(Screen::Reader);
    let mut ui = TreeTester::with_viewport(app, Size::new(1120., 720.));
    assert!(ui.find("收起页面").is_none());
    ui.source.update(|app| {
        let mut next = app.current().unwrap().clone();
        next.id = app.project.id();
        next.regions.clear();
        app.project.pages.push(next);
    });
    ui.frame();
    let selected = ui.view().editor.selected;
    let [left, _, right, _] = ui.find("第 1 / 2 页    100 × 200 px").unwrap().bounds;
    assert!(right - left > 100., "工具栏应留出显示页码和尺寸的空间");
    assert!(ui.find("下一页").is_some());
    ui.click("收起页面");
    assert!(ui.find("下一页").is_none());
    ui.click("展开页面");
    assert!(ui.find("下一页").is_some());
    assert_eq!(ui.view().editor.selected, selected);
    assert_eq!(ui.view().editor.translation, "translated");
}

#[test]
fn proofreading_inputs_are_visible_and_keep_identity_while_typing() {
    use plico_renderer::SemanticRole;
    let (mut app, _) = fixture();
    app.router.go(Screen::Reader);
    let mut driver = TreeTester::with_viewport(app, Size::new(1120., 720.));
    let original = driver.node(SemanticRole::TextInput, "原文");
    let translated = driver.node(SemanticRole::TextInput, "译文");
    assert!(original.bounds[1] >= 116. && translated.bounds[3] < 688.);
    assert!(original.bounds[2] <= 1120. && translated.bounds[2] <= 1120.);
    let original_id = original.id;
    driver.focus_input("原文");
    driver.type_text("校对");
    assert_eq!(driver.node_id(SemanticRole::TextInput, "原文"), original_id);
    let view = driver.view();
    let region = &view.project.pages[0].regions[0];
    assert!(region.source.contains("校对"));
    assert!(
        region.translation.is_empty(),
        "editing source invalidates the old translation"
    );
    assert_eq!(view.editor.source, region.source);
}

#[test]
fn selecting_ocr_result_preserves_translation_and_page_preview() {
    let (mut app, _) = fixture();
    app.router.go(Screen::Reader);
    let id = app.project.id();
    let page = &mut app.project.pages[0];
    let mut region = Region::new(id, Rect([60., 20., 90., 80.]), Origin::Manual, None);
    region.edit_source("次の吹き出し".into());
    region.edit_translation("下一句".into());
    page.regions.push(region);
    let page_id = page.id;
    let stamps = page
        .regions
        .iter()
        .map(|region| (region.id, region.revision))
        .collect::<Vec<_>>();
    let scene = Arc::new(plico_renderer::Scene::new());
    assert!(app.apply_preview(
        page_id,
        &stamps,
        app.canvas.font_size as f32,
        scene.clone(),
        &[]
    ));
    let mut driver = TreeTester::with_viewport(app, Size::new(1440., 900.));
    driver.click("区域 2");
    let view = driver.view();
    assert_eq!(view.editor.selected, Some(id));
    assert_eq!(view.current().unwrap().regions[1].translation, "下一句");
    assert!(!view.document.dirty());
    assert!(Arc::ptr_eq(view.canvas.preview.as_ref().unwrap(), &scene));
    driver.focus_input("译文");
    assert!(driver.view().canvas.preview.is_some());
}

#[test]
fn ocr_list_shows_results_by_default_and_selection_updates_the_editor() {
    use plico_renderer::SemanticRole;
    let (mut app, _) = fixture();
    app.router.go(Screen::Reader);
    for id in 100..1100 {
        let mut region = Region::new(id, Rect([10., 20., 60., 80.]), Origin::Manual, None);
        region.edit_source(format!("OCR {id}"));
        app.project.pages[0].regions.push(region);
    }
    let mut driver = TreeTester::with_viewport(app, Size::new(1120., 720.));
    let snapshot = driver.semantics();
    assert!(snapshot.nodes.len() < 180);
    assert!(
        snapshot
            .node_by_role(SemanticRole::Label, "OCR 100", None)
            .is_some()
    );
    driver.click("区域 2");
    assert_eq!(driver.view().editor.selected, Some(100));
    assert_eq!(driver.view().editor.source, "OCR 100");
}

#[test]
fn selected_region_can_override_automatic_direction() {
    use manga_core::WritingDirection;
    let (mut app, _) = fixture();
    app.router.go(Screen::Reader);
    let mut driver = TreeTester::with_viewport(app, Size::new(1120., 900.));
    driver.click("横排");
    let view = driver.view();
    let region = &view.current().unwrap().regions[0];
    assert_eq!(region.writing_direction, WritingDirection::Horizontal);
    assert_eq!(region.translation, "translated");
    assert!(view.document.dirty());
}

#[test]
fn compact_settings_scroll_as_one_column_on_short_screens() {
    use plico_renderer::WheelDeltaMode;
    for width in [720., 1120., 1440.] {
        let mut app = Workspace::isolated_preview();
        app.providers.saved = settings::Preset::DEEPSEEK.into();
        app.navigate(Screen::Settings);
        let mut ui = TreeTester::with_viewport(app, Size::new(width, 540.));
        let model = ui.find("本地模型").unwrap().bounds;
        let translation = ui.find("翻译服务").unwrap().bounds;
        assert!((model[0] - translation[0]).abs() < 1.);
        assert!(translation[1] > ui.find("加载并保存").unwrap().bounds[3]);
        ui.dispatch_event(UiEvent::scroll(
            Point {
                x: f64::from(width) / 2.,
                y: 170.,
            },
            [0., 600.],
            WheelDeltaMode::Pixel,
        ));
        ui.advance(std::time::Duration::from_millis(500));
        assert!(ui.find("翻译服务").unwrap().bounds[1] < translation[1]);
        assert!(ui.find("编辑 DeepSeek").unwrap().bounds[3] < 508.);
    }
}

#[test]
fn unconfigured_settings_show_model_paths_and_add_without_a_fake_provider() {
    use plico_renderer::SemanticRole;
    for width in [720., 1120.] {
        let mut app = Workspace::isolated_preview();
        app.router.go(Screen::Settings);
        let driver = TreeTester::with_viewport(app, Size::new(width, 720.));
        let snapshot = driver.semantics();
        for label in ["检测模型", "OCR 模型", "OCR 词表", "ONNX Runtime"] {
            assert!(
                snapshot
                    .node_by_role(SemanticRole::TextInput, label, None)
                    .is_some(),
                "missing {label}"
            );
        }
        assert!(
            snapshot
                .node_by_role(SemanticRole::TextInput, "API 密钥", None)
                .is_none()
        );
        assert!(
            snapshot
                .node_by_role(SemanticRole::ComboBox, "当前服务商", None)
                .is_none()
        );
        assert!(driver.find("添加服务商").unwrap().bounds[3] < 688.);
        assert!(
            snapshot
                .node_by_role(SemanticRole::Button, "本地模型", None)
                .is_none()
        );
    }
}

#[test]
fn idle_workspace_does_not_translate_and_explicit_action_opens_settings_without_a_key() {
    let (mut app, _) = fixture();
    app.providers = ProviderEditor::default();
    app.project.pages[0].regions[0].translation.clear();
    app.run_automatic_step();
    assert!(!app.is_busy());
    app.translate_all();
    assert!(app.router.show(Screen::Settings));
    assert!(!app.is_busy());
}
