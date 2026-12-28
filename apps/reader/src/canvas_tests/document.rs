use super::*;

#[test]
fn missing_model_opens_setup_and_keeps_the_loaded_page() {
    let folder = tempfile::tempdir().unwrap();
    let model = folder.path().join("text.onnx");
    let runtime = folder.path().join(settings::ort_library_filename());
    let image = folder.path().join("page.png");
    image::RgbImage::from_pixel(32, 32, image::Rgb([255; 3]))
        .save(&image)
        .unwrap();
    let mut app = Workspace::new(model.clone(), Some(runtime));
    app.models.auto_load = true;
    app.open(image.clone());
    drain_foreground(&mut app);
    assert!(app.router.show(Screen::Settings));
    // Windows can supply an 8.3 alias for the temporary directory.
    assert_eq!(
        app.current().unwrap().path.canonicalize().unwrap(),
        image.canonicalize().unwrap()
    );
    assert!(app.canvas.original.is_some());
    assert!(
        app.models
            .error
            .as_deref()
            .unwrap()
            .contains("找不到检测模型文件")
    );
    assert_eq!(app.models.form.detector, model.to_string_lossy());
    let mut ui = TreeTester::with_viewport(app, Size::new(1120., 720.));
    ui.click_button("首页");
    ui.click_button("错误记录 (1)");
    assert!(
        ui.find(&format!("找不到检测模型文件：{}", model.display()))
            .is_some()
    );
    ui.click_button("清空记录");
    ui.click_button("关闭");
    ui.click_button("设置");
    assert!(ui.find("错误记录").is_some());
    assert!(ui.view().models.error.is_some());
}

#[test]
fn first_page_exposes_boxes_without_enabling_edit_mode() {
    let mut app = Workspace::new("unused.onnx".into(), None);
    let page = app.project.id();
    let region = app.project.id();
    app.project.pages.push(Page {
        id: page,
        path: "unused.png".into(),
        width: 100,
        height: 200,
        regions: vec![Region::new(
            region,
            Rect([10., 20., 60., 80.]),
            Origin::Detected,
            Some(0.9),
        )],
    });
    app.load_page(worker::Loaded {
        id: page,
        image: Arc::new(RasterImage::from_rgba(image::RgbaImage::from_pixel(
            100,
            200,
            image::Rgba([255; 4]),
        ))),
        thumbnail: vec![],
    });
    let mut canvas = ImageCanvas::new(app.canvas.state.clone());
    canvas.layout_changed(WidgetGeometry {
        content_size: [100., 200.],
        device_scale: 1.,
        local_to_window: [1., 0., 0., 1., 0., 0.],
        window_to_local: [1., 0., 0., 1., 0., 0.],
    });
    assert_eq!(app.canvas.state.tool(), CanvasTool::Select);
    pointer(&mut canvas, PointerPhase::Down, 30., 50.);
    assert!(
        matches!(app.canvas.state.take_event(), Some(CanvasEvent::Selected(Some(id))) if id == region)
    );
}

#[test]
fn folder_import_orders_numeric_names_and_failed_navigation_keeps_current_page() {
    let directory = tempfile::tempdir().unwrap();
    for name in ["page10.PNG", "page2.png", "page1.png"] {
        image::RgbImage::new(48, 64)
            .save_with_format(directory.path().join(name), image::ImageFormat::Png)
            .unwrap();
    }
    let mut app = Workspace::isolated_preview();
    app.open(directory.path().to_path_buf());
    drain_foreground(&mut app);
    let names: Vec<_> = app
        .project
        .pages
        .iter()
        .map(|page| page.path.file_name().unwrap().to_str().unwrap())
        .collect();
    assert_eq!(names, ["page1.png", "page2.png", "page10.PNG"]);
    let previous = app.current().unwrap().id;
    let original = app.canvas.original.as_ref().unwrap().1.clone();
    std::fs::remove_file(directory.path().join("page2.png")).unwrap();
    assert!(TreeView::on_unhandled_key(
        &mut app,
        &plico::KeyEvent::logical(plico::KeyPhase::Down, "PageDown", plico::Modifiers::empty()),
        std::time::Duration::ZERO
    ));
    drain_foreground(&mut app);
    assert_eq!(app.current().unwrap().id, previous);
    assert!(Arc::ptr_eq(
        &original,
        &app.canvas.original.as_ref().unwrap().1
    ));
    assert!(app.message.contains("page2.png"));

    assert!(app.go_to_page(2));
    drain_foreground(&mut app);
    assert_eq!(app.editor.page, 2);
    assert_eq!(
        app.canvas.original.as_ref().unwrap().0,
        app.current().unwrap().id
    );
}

#[test]
fn unreadable_project_does_not_replace_the_current_canvas() {
    let directory = tempfile::tempdir().unwrap();
    let valid = directory.path().join("readable.png");
    image::RgbImage::new(48, 64).save(&valid).unwrap();
    let mut app = Workspace::isolated_preview();
    app.open(valid.clone());
    drain_foreground(&mut app);
    let original = app.canvas.original.as_ref().unwrap().1.clone();
    let mut missing = app.project.clone();
    missing.pages[0].path = directory.path().join("missing.png");
    let project_file = directory.path().join("missing.manga");
    missing.save(&project_file).unwrap();
    app.open(project_file);
    drain_foreground(&mut app);
    assert_eq!(
        app.current().unwrap().path.canonicalize().unwrap(),
        std::fs::canonicalize(valid).unwrap()
    );
    assert!(Arc::ptr_eq(
        &original,
        &app.canvas.original.as_ref().unwrap().1
    ));
    assert!(
        app.document
            .error
            .as_deref()
            .unwrap()
            .contains("missing.png")
    );
    assert_eq!(app.home.history.entries.len(), 1);
}

#[test]
fn native_open_returns_one_path_to_the_worker() {
    use plico_renderer::{
        FrameSource,
        platform::{EffectPayload, EffectResult},
    };
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("漫画.png");
    image::RgbImage::new(64, 80).save(&path).unwrap();
    let mut ui = TreeTester::with_viewport(Workspace::isolated_preview(), Size::new(1120., 720.));
    ui.click("打开图片或工程");
    let request = ui.source.take_effect().unwrap();
    assert!(
        matches!(&request.payload, EffectPayload::DialogOpen(options)
        if !options.multiple && options.filters[0].extensions.iter().any(|ext| ext == "manga"))
    );
    ui.frame();
    assert!(ui.source.take_effect().is_none());
    ui.source
        .complete_effect(request.reply(EffectResult::DialogPaths(Some(vec![
            path.display().to_string(),
        ]))));
    ui.frame();
    drain_foreground(ui.view_mut());
    assert_eq!(
        ui.view().current().unwrap().path.canonicalize().unwrap(),
        path.canonicalize().unwrap()
    );
    assert!(ui.view().router.show(Screen::Reader));
}

#[test]
fn cancelling_native_save_aborts_pending_open_and_preserves_edits() {
    use plico_renderer::{
        FrameSource,
        platform::{EffectPayload, EffectResult},
    };
    let (mut app, _) = fixture();
    app.navigate(Screen::Reader);
    app.document.changed();
    app.pick_open(true);
    let mut ui = TreeTester::with_viewport(app, Size::new(1120., 720.));
    ui.click("保存后打开");
    let request = ui.source.take_effect().unwrap();
    assert!(
        matches!(&request.payload, EffectPayload::DialogSave(options)
        if options.default_name.as_deref() == Some("unused.manga"))
    );
    ui.source
        .complete_effect(request.reply(EffectResult::Cancelled));
    ui.frame();
    assert!(ui.source.take_effect().is_none());
    let view = ui.view();
    assert!(!view.is_busy());
    assert!(view.document.pending_open.is_none() && view.document.saving_revision.is_none());
    assert!(view.document.dirty());
    assert_eq!(view.editor.translation, "translated");
}

#[test]
fn save_before_open_uses_the_existing_project_path_and_commits_before_switching() {
    let directory = tempfile::tempdir().unwrap();
    let first = directory.path().join("first.png");
    let second = directory.path().join("second.png");
    for image in [&first, &second] {
        image::RgbImage::new(64, 80).save(image).unwrap();
    }
    let mut app = Workspace::isolated_preview();
    app.open(first);
    drain_foreground(&mut app);
    let path = directory.path().join("chapter.manga");
    app.project.save(&path).unwrap();
    app.open(path.clone());
    drain_foreground(&mut app);
    let id = app.project.id();
    app.project.pages[0].regions.push(Region::new(
        id,
        Rect([4., 4., 36., 40.]),
        Origin::Manual,
        None,
    ));
    app.document.changed();
    app.project.pages[0].regions[0].edit_translation("待保存译文".into());
    assert!(app.document.dirty());
    app.open(second.clone());
    assert!(app.document.confirming);
    assert!(!app.is_busy());

    let mut driver = TreeTester::with_viewport(app, Size::new(1120., 720.));
    driver.click("保存后打开");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while driver.view().is_busy() && std::time::Instant::now() < deadline {
        plico_renderer::FrameSource::poll_async(&mut driver.source);
        driver.frame();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(!driver.view().is_busy());
    assert_eq!(
        driver
            .view()
            .current()
            .unwrap()
            .path
            .canonicalize()
            .unwrap(),
        std::fs::canonicalize(second).unwrap()
    );
    assert!(!driver.view().document.dirty());
    let saved = Project::load(&path).unwrap();
    assert_eq!(saved.pages[0].regions[0].translation, "待保存译文");
}

#[test]
fn edits_received_during_save_leave_the_current_project_dirty() {
    let directory = tempfile::tempdir().unwrap();
    let image = directory.path().join("page.png");
    image::RgbImage::new(32, 32).save(&image).unwrap();
    let mut app = Workspace::isolated_preview();
    app.open(image);
    drain_foreground(&mut app);
    let project_file = directory.path().join("chapter.manga");
    app.project.save(&project_file).unwrap();
    app.document.path = Some(project_file.clone());

    let id = app.project.id();
    let mut region = Region::new(id, Rect([1., 1., 12., 12.]), Origin::Manual, None);
    region.edit_translation("第一版".into());
    app.project.pages[0].regions.push(region);
    app.document.changed();
    app.open(directory.path().join("never-open.png"));
    app.document.confirming = false;
    app.save_project(false);

    app.project.pages[0].regions[0].edit_translation("第二版".into());
    app.document.changed();
    drain_foreground(&mut app);
    assert!(app.document.dirty());
    assert!(app.document.pending_open.is_none());
    assert!(app.document.error.is_none());
    assert_eq!(
        Project::load(&project_file).unwrap().pages[0].regions[0].translation,
        "第一版"
    );
    assert_eq!(app.project.pages[0].regions[0].translation, "第二版");
}

#[test]
fn thumbnail_cache_evicts_pages_outside_the_visible_window() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("page.png");
    image::RgbImage::new(16, 16).save(&path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let asset = ImageAsset::from_bytes(&bytes);
    let mut app = Workspace::isolated_preview();
    for id in 1..=120 {
        app.project.pages.push(Page {
            id,
            path: path.clone(),
            width: 16,
            height: 16,
            regions: Vec::new(),
        });
        app.thumbnails.images.insert(id, asset.clone());
    }

    app.request_thumbnails(54..119);
    assert_eq!(app.thumbnails.window, 50..113);
    assert_eq!(app.thumbnails.images.len(), 64);
    assert!(app.thumbnails.images.contains_key(&1));
    assert!(app.thumbnails.images.contains_key(&51));
    assert!(!app.thumbnails.images.contains_key(&50));
    assert!(!app.thumbnails.images.contains_key(&114));

    app.request_thumbnails(5..9);
    assert_eq!(app.thumbnails.window, 1..13);
    assert_eq!(app.thumbnails.images.len(), 1);
    assert!(app.thumbnails.images.contains_key(&1));
}

#[test]
fn unvisited_pages_receive_background_thumbnails() {
    let directory = tempfile::tempdir().unwrap();
    for name in ["a.png", "b.png", "c.png"] {
        image::RgbImage::from_pixel(20, 30, image::Rgb([200, 100, 50]))
            .save(directory.path().join(name))
            .unwrap();
    }
    let mut app = Workspace::new("unused.onnx".into(), None);
    app.open(directory.path().into());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        app.poll();
        if !app.is_busy() && app.thumbnails.images.len() == 3 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(app.project.pages.len(), 3);
    assert_eq!(app.thumbnails.images.len(), 3);
    assert_eq!(app.editor.page, 0);
    assert_eq!(
        app.canvas.original.as_ref().unwrap().0,
        app.project.pages[0].id
    );
}

#[test]
fn every_route_declares_with_empty_and_populated_history() {
    for route in [Screen::Home, Screen::Reader, Screen::Settings] {
        let mut app = Workspace::new("unused.onnx".into(), None);
        app.paths = Some(settings::AppPaths {
            config: "/tmp/config/settings.json".into(),
            data: "/tmp/data".into(),
            cache: "/tmp/cache".into(),
        });
        for history in [false, true] {
            if history {
                app.home.history.record(settings::Recent {
                    path: "/tmp/a.png".into(),
                    kind: settings::RecentKind::Image,
                });
                app.home.history.record(settings::Recent {
                    path: "/tmp/folder".into(),
                    kind: settings::RecentKind::Folder,
                });
            }
            app.router.replace(route);
            let ui = TreeTester::with_viewport(app, Size::new(1500., 1000.));
            assert!(ui.has_text("Mangarita"), "{route:?}, history={history}");
            app = ui.source.view;
        }
    }
}

#[test]
fn failed_history_save_does_not_interrupt_the_open_picker() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("not-a-directory");
    std::fs::write(&file, b"").unwrap();
    let mut app = Workspace::isolated_preview();
    app.paths = Some(settings::AppPaths {
        config: dir.path().join("settings.json"),
        data: file,
        cache: dir.path().join("cache"),
    });
    app.pick_open(false);
    let message = app.message.clone();
    let save = |app: &mut Workspace| {
        app.save_history();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !app.worker.pending() {
            assert!(
                std::time::Instant::now() < deadline,
                "missing history result"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(app.poll());
    };
    save(&mut app);
    assert!(app.home.history_error.is_some());
    assert!(app.document.error.is_none());
    assert!(app.document.opening());
    assert!(matches!(app.foreground, Foreground::Picking { .. }));
    assert_eq!(app.message, message);

    app.paths.as_mut().unwrap().data = dir.path().into();
    save(&mut app);
    assert!(app.home.history_error.is_none());
    assert!(dir.path().join("history.json").is_file());
    assert!(matches!(app.foreground, Foreground::Picking { .. }));
    assert_eq!(app.message, message);
}

#[test]
fn quoted_folder_and_relocated_project_load_images_and_thumbnails() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("原稿 01");
    let images = root.join("第 1 话");
    std::fs::create_dir_all(&images).unwrap();
    for name in ["页 1.PNG", "页 2.png"] {
        image::RgbImage::new(36, 48)
            .save_with_format(images.join(name), image::ImageFormat::Png)
            .unwrap();
    }

    let mut app = Workspace::isolated_preview();
    app.home.path = format!(r#"  "{}"  "#, images.display());
    let mut ui = TreeTester::with_viewport(app, Size::new(1120., 720.));
    ui.click_button("打开路径");
    let mut app = ui.source.view;
    drain_foreground(&mut app);
    assert_eq!(app.project.pages.len(), 2, "{}", app.message);
    let project = root.join("第一卷.manga");
    app.project.save(&project).unwrap();
    assert!(app.project.pages[0].path.is_absolute());
    let json: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&project).unwrap()).unwrap();
    assert_eq!(json["pages"][0]["path"], "第 1 话/页 1.PNG");
    drop(app);

    let moved = temp.path().join("移动 后");
    std::fs::rename(root, &moved).unwrap();
    let mut app = Workspace::isolated_preview();
    app.open(moved.join("第一卷.manga"));
    drain_foreground(&mut app);
    assert!(app.canvas.original.is_some(), "{}", app.message);
    assert!(app.thumbnails.images.contains_key(&app.project.pages[0].id));
    assert!(app.go_to_page(1));
    drain_foreground(&mut app);
    assert_eq!(app.editor.page, 1);
    let second = app.current().unwrap();
    assert!(app.thumbnails.images.contains_key(&second.id));
    assert_eq!(
        second.path.canonicalize().unwrap(),
        moved
            .join("第 1 话")
            .join("页 2.png")
            .canonicalize()
            .unwrap()
    );
    #[cfg(windows)]
    assert!(!second.path.to_string_lossy().contains('/'));
}

#[test]
fn first_run_without_models_keeps_image_and_offers_setup_without_error() {
    let temp = tempfile::tempdir().unwrap();
    let image = temp.path().join("封面 1.png");
    image::RgbImage::new(20, 30).save(&image).unwrap();
    let mut app = Workspace::new(temp.path().join("text.onnx"), None);
    app.models.needs_setup = true;
    app.models.auto_load = true;
    app.open(image);
    drain_foreground(&mut app);
    assert!(app.router.show(Screen::Settings));
    assert!(app.canvas.original.is_some());
    assert!(app.models.error.is_none());
    assert!(app.message.contains("首次识别"));
    let ui = TreeTester::with_viewport(app, Size::new(1120., 720.));
    assert!(ui.find("错误记录").is_some());
}
