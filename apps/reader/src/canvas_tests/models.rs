use super::*;

#[test]
fn managed_models_show_names_and_keep_the_real_paths_editable() {
    let mut app = Workspace::isolated_preview();
    app.navigate(Screen::Settings);
    app.models.form.managed = Some(["YOLOX Nano".into(), "RepViT M0.9".into()]);
    app.models.error = Some("模型加载失败".into());
    let previous = app.models.form.ocr.clone();
    let mut ui = TreeTester::with_viewport(app, Size::new(1120., 720.));
    assert!(ui.find("重新加载").is_some());
    assert!(ui.find("YOLOX Nano").is_some());
    assert!(ui.find("RepViT M0.9").is_some());
    assert!(ui.find("从 ModelScope 下载").is_some());
    assert!(ui.find("OCR 词表").is_none());
    ui.click_button("编辑路径");
    assert!(ui.find("OCR 词表").is_some());
    assert_eq!(ui.view().models.form.ocr, previous);
}

#[test]
fn choosing_a_directory_replaces_the_pair_and_rejects_missing_assets_before_saving() {
    let root = tempfile::tempdir().unwrap();
    let config = root.path().join("settings.json");
    settings::Settings::default().save(&config).unwrap();
    let original = std::fs::read(&config).unwrap();
    let mut app = Workspace::isolated_preview();
    app.paths = Some(settings::AppPaths {
        config: config.clone(),
        data: root.path().into(),
        cache: root.path().join("cache"),
    });
    let vocab = root.path().join("vocab.json");
    std::fs::write(&vocab, b"{}").unwrap();
    app.models.form.managed = Some(["old detector".into(), "old OCR".into()]);
    app.models.form.choose_folder(root.path());
    assert!(app.models.form.managed.is_none());
    assert_eq!(app.models.form.vocab, vocab.to_string_lossy());
    app.save_models();
    drain_foreground(&mut app);
    assert!(app.models.error.is_some());
    assert_eq!(std::fs::read(config).unwrap(), original);
}

#[test]
fn missing_vocabulary_is_reported_before_initializing_the_detector() {
    let root = tempfile::tempdir().unwrap();
    let mut app = Workspace::isolated_preview();
    app.paths = Some(settings::AppPaths {
        config: root.path().join("settings.json"),
        data: root.path().into(),
        cache: root.path().join("cache"),
    });
    for file in ["text.onnx", "ocr.onnx"] {
        std::fs::write(root.path().join(file), b"invalid").unwrap();
    }
    app.models.form.choose_folder(root.path());
    app.save_models();
    drain_foreground(&mut app);
    assert!(app.models.error.as_deref().unwrap().contains("OCR 词表"));
    assert!(!root.path().join("settings.json").exists());
}

#[test]
#[ignore = "requires the local detector, OCR, vocabulary and runtime in models/"]
fn detection_is_lazy_and_failed_replacement_keeps_the_saved_pair() {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../models")
        .canonicalize()
        .unwrap();
    let root = tempfile::tempdir().unwrap();
    let image = root.path().join("blank.png");
    image::RgbImage::from_pixel(64, 64, image::Rgb([255; 3]))
        .save(&image)
        .unwrap();
    let mut app = Workspace::new(
        assets.join("text.onnx"),
        Some(assets.join(settings::ort_library_filename())),
    );
    app.models.ocr_model = root.path().join("absent.onnx");
    app.models.auto_load = true;
    app.open(image);
    drain_foreground(&mut app);
    assert!(app.models.ready(&app.model), "{}", app.message);
    assert!(!app.models.blocked && !app.recognition.detection_pending());
    app.add_region();
    app.poll();
    drain_foreground(&mut app);
    assert!(app.models.blocked && app.router.show(Screen::Settings));
    assert!(app.models.error.as_deref().unwrap().contains("absent.onnx"));
    let config = root.path().join("settings.json");
    app.paths = Some(settings::AppPaths {
        config: config.clone(),
        data: root.path().into(),
        cache: root.path().join("cache"),
    });
    app.models.form.choose_folder(&assets);
    app.save_models();
    drain_foreground(&mut app);
    assert!(app.models.error.is_none(), "{}", app.message);
    assert!(!app.models.blocked && app.router.show(Screen::Reader));
    let original = std::fs::read(&config).unwrap();
    let vocab = root.path().join("invalid.json");
    std::fs::write(&vocab, b"{}").unwrap();
    app.models.form.vocab = vocab.display().to_string();
    app.save_models();
    drain_foreground(&mut app);
    assert!(app.models.error.is_some());
    assert_eq!(app.models.ocr_vocab, assets.join("ocr-vocab.json"));
    assert_eq!(std::fs::read(config).unwrap(), original);
    assert!(app.models.ready(&app.model));
}

#[test]
fn catalog_failure_offers_copy_for_both_repositories() {
    use plico_renderer::{FrameSource, platform::EffectPayload};
    let root = tempfile::tempdir().unwrap();
    // A regular file in place of the data directory fails before any network access.
    let data = root.path().join("data");
    std::fs::write(&data, b"occupied").unwrap();
    let mut app = Workspace::isolated_preview();
    app.paths = Some(settings::AppPaths {
        config: root.path().join("settings.json"),
        data,
        cache: root.path().join("cache"),
    });
    app.navigate(Screen::Settings);
    app.browse_models();
    drain_foreground(&mut app);
    let mut ui = TreeTester::with_viewport(app, Size::new(1120., 720.));
    assert!(ui.find("错误详情").is_some());
    assert!(ui.find("填入路径").is_none());
    ui.click_button("复制错误");
    let request = ui.source.take_effect().unwrap();
    assert!(
        matches!(request.payload, EffectPayload::ClipboardWrite { text }
        if text.contains("检测模型刷新失败") && text.contains("OCR 模型刷新失败"))
    );
}
