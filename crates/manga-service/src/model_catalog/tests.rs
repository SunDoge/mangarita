use super::*;
use serde_json::{Value, json};

fn detector(nms: bool) -> Value {
    json!({
        "format":"onnx","arch":"yolox","task":"text-detection",
        "variant":if nms { "nano" } else { "tiny" }, "exposes_nms_threshold":nms,
        "input_width":960,"input_height":960
    })
}

fn ocr(embedded: bool) -> Value {
    json!({
        "format":"onnx","arch":"repvit","task":"ocr-recognition",
        "variant":"m0.9","version":"0.1.0","language":"ja","input_width":384,
        "input_height":384,"vocabulary_embedded":embedded,"vocabulary_sha256":"chars-v1"
    })
}

#[test]
fn only_offer_records_with_the_expected_inference_contract() {
    let dir = tempfile::tempdir().unwrap();
    let mut repo = Repository::init(dir.path()).unwrap();
    repo.add_bytes(b"archive", detector(false)).unwrap();
    let mut archive = detector(true);
    archive["variant"] = json!("tiny");
    repo.add_bytes(b"archived variant", archive).unwrap();
    let mut unsupported = detector(false);
    unsupported["variant"] = json!("nano");
    repo.add_bytes(b"missing nms input", unsupported).unwrap();
    repo.add_bytes(b"unrelated", json!({"format":"onnx"}))
        .unwrap();
    repo.add_bytes(b"ocr", ocr(true)).unwrap();
    let nano = repo.add_bytes(b"detector", detector(true)).unwrap();
    let models = compatible_models(Kind::Detector, repo.root()).unwrap();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].name, "YOLOX Nano");
    assert_eq!(models[0].id(), nano.id);
    assert_eq!(models[0].resolution, [960, 960]);
    assert_eq!(models[0].size(), 8);
    assert_eq!(models[0].download_size(), 0);
}

#[test]
fn browsing_reads_only_metadata_and_install_fetches_only_the_selected_file() {
    use artim_sync::{Download, LocalStore, Sync, UploadProgress};

    let dir = tempfile::tempdir().unwrap();
    let mut publisher = Repository::init(dir.path().join("publisher")).unwrap();
    let archive = publisher
        .add_bytes(b"not requested", detector(false))
        .unwrap();
    let nano = publisher.add_bytes(b"selected", detector(true)).unwrap();
    // ModelScope publishes artifact entries alongside file records in its log.
    publisher
        .create_artifact(detector(true), [artim_core::Member::new("model", &nano.id)])
        .unwrap();
    let source = LocalStore::new(dir.path().join("remote"));
    let kind = Kind::Detector;
    let local = kind.directory(dir.path());
    registry::run(&|| true, async {
        Sync::from_repository(publisher, "local")
            .await
            .unwrap()
            .prepare()
            .await
            .unwrap()
            .upload(&source, &UploadProgress::default())
            .await
            .unwrap();
        registry::sync(
            Repository::init(&local).unwrap(),
            kind,
            &source,
            Download::Metadata,
        )
        .await
        .unwrap();
        let models = compatible_models(kind, &local).unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].download_size(), 8);
        assert!(!models[0].path().exists());
        let repo = Repository::open(&local).unwrap();
        let archived_path = repo.blob_path(&archive.blake3).unwrap();
        assert!(!archived_path.exists());
        registry::sync(repo, kind, &source, Download::File(models[0].id()))
            .await
            .unwrap();
        assert!(!archived_path.exists());
        let repo = Repository::open(&local).unwrap();
        assert_eq!(repo.verify(&nano.id).unwrap(), nano);
        assert_eq!(
            compatible_models(kind, &local).unwrap()[0].download_size(),
            0
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn require_a_matching_artim_vocabulary_even_if_the_model_embeds_one() {
    let dir = tempfile::tempdir().unwrap();
    let directory = Kind::Ocr.directory(dir.path());
    let mut repo = Repository::init(&directory).unwrap();
    repo.add_bytes(b"standalone", ocr(true)).unwrap();
    repo.add_bytes(b"paired", ocr(false)).unwrap();
    repo.add_bytes(
        b"wrong",
        json!({"format":"json","role":"vocab","schema":"bubble-ocr-characters-v1","vocabulary_sha256":"chars-v2"}),
    )
    .unwrap();
    repo.add_bytes(
        b"unrelated",
        json!({"format":"json","vocabulary_sha256":"chars-v1"}),
    )
    .unwrap();
    assert!(compatible_models(Kind::Ocr, &directory).unwrap().is_empty());

    let vocab = repo
        .add_bytes(
            b"right",
            json!({
                "format":"json","role":"vocab","schema":"bubble-ocr-characters-v1","vocabulary_sha256":"chars-v1"
            }),
        )
        .unwrap();
    let path = registry::asset_path(&repo, &directory, &vocab.blake3).unwrap();
    let models = compatible_models(Kind::Ocr, &directory).unwrap();
    assert_eq!(models.len(), 2);
    assert!(
        models
            .iter()
            .all(|m| m.vocabulary() == Some(path.as_path()))
    );
    let steps = std::cell::RefCell::new(Vec::new());
    download_with_progress(dir.path(), &models[..1], &|| true, &|_, done, total| {
        steps.borrow_mut().push((done, total));
    })
    .unwrap();
    assert_eq!(steps.into_inner(), [(0, 2), (1, 2)]);
}

#[test]
fn verified_artifacts_load_offline_and_an_updated_id_requires_reselection() {
    let dir = tempfile::tempdir().unwrap();
    let directory = Kind::Detector.directory(dir.path());
    let mut repo = Repository::init(&directory).unwrap();
    let record = repo.add_bytes(b"original", detector(true)).unwrap();
    let models = compatible_models(Kind::Detector, &directory).unwrap();
    download(dir.path(), &models, &|| true, &|_| {}).unwrap();
    let found = Model::installed(dir.path(), Kind::Detector, models[0].path(), None).unwrap();
    assert_eq!(found.name, "YOLOX Nano");
    assert_eq!(std::fs::read(models[0].path()).unwrap(), b"original");
    let new = dir.path().join("new.onnx");
    std::fs::write(&new, b"replacement").unwrap();
    repo.replace_file(&record.id, new).unwrap();
    let error = download(dir.path(), &models, &|| true, &|_| {}).unwrap_err();
    assert!(error.contains("刷新"));
    assert_eq!(std::fs::read(models[0].path()).unwrap(), b"original");
}

#[test]
fn cancellation_does_not_start_a_transfer() {
    let result: Result<(), _> =
        registry::run(&|| false, async { panic!("cancelled work was polled") });
    assert!(result.unwrap_err().contains("取消"));
}

#[test]
#[ignore = "downloads two public ModelScope models and requires ONNX Runtime"]
fn live_catalog_from_empty_cache() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().join("便携版/data/models");
    let catalog = Catalog::refresh(&root, &|| true).unwrap();
    assert!(catalog.warnings.is_empty(), "{:?}", catalog.warnings);
    let models = Kind::ALL.map(|kind| {
        catalog
            .models
            .iter()
            .filter(|m| m.kind == kind)
            .min_by_key(|m| m.size())
            .unwrap()
            .clone()
    });
    download(&root, &models, &|| true, &|msg| eprintln!("{msg}")).unwrap();
    for model in &models {
        assert!(Model::installed(&root, model.kind, model.path(), model.vocabulary()).is_some());
    }
    let library = crate::settings::default_ort_library();
    manga_inference::Detector::load(models[0].path(), library.as_deref()).unwrap();
    manga_inference::Ocr::load(
        models[1].path(),
        models[1].vocabulary().unwrap(),
        library.as_deref(),
    )
    .unwrap();
}
