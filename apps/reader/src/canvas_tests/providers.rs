mod catalog;
mod list;
use super::*;
use crate::providers::{Dialog, Draft, Template};
use manga_ai::Protocol;
use plico_renderer::SemanticRole;
use settings::Preset;
use std::time::{Duration, Instant};

fn editor(root: &Path) -> TreeTester<Workspace> {
    let (mut app, _) = fixture();
    app.providers = ProviderEditor::default();
    app.recognition.auto_detect = false;
    app.recognition.auto_ocr = false;
    app.paths = Some(settings::AppPaths {
        config: root.join("settings.json"),
        cache: root.join("cache"),
        data: root.into(),
    });
    app.navigate(Screen::Settings);
    TreeTester::with_viewport(app, Size::new(1120., 720.))
}

fn draft(ui: &TreeTester<Workspace>) -> &Draft {
    let Some(Dialog::Form(draft)) = &ui.view().providers.dialog else {
        panic!("expected provider form")
    };
    draft
}

fn click(ui: &mut TreeTester<Workspace>, label: &str) {
    ui.click_button(label);
    ui.advance(Duration::from_millis(180));
}

fn add(ui: &mut TreeTester<Workspace>, label: &str) {
    click(ui, "添加服务商");
    assert!(matches!(
        ui.view().providers.dialog,
        Some(Dialog::Choose { editing: None })
    ));
    assert!(ui.find("API 密钥").is_none());
    click(ui, label);
    assert!(draft(ui).editing.is_none() && draft(ui).key.is_empty());
    let bounds = ui.node(SemanticRole::Button, "添加").bounds;
    assert!(bounds[1] > 0. && bounds[3] < 720.);
}

fn replace(ui: &mut TreeTester<Workspace>, label: &str, value: &str) {
    ui.focus_input(label);
    ui.dispatch_event(UiEvent::key_down("a", plico::Modifiers::PRIMARY));
    ui.type_text(value);
}

fn wait(ui: &mut TreeTester<Workspace>) {
    let start = Instant::now();
    while ui.view().is_busy() {
        assert!(start.elapsed() < Duration::from_secs(5));
        ui.source.update(|app| {
            app.poll();
        });
        ui.frame();
        std::thread::yield_now();
    }
    ui.advance(Duration::from_millis(200));
}

fn click_named(ui: &mut TreeTester<Workspace>, role: SemanticRole, name: &str) {
    let [left, top, right, bottom] = ui.node(role, name).bounds;
    ui.click_point((left + right) / 2., (top + bottom) / 2.);
    ui.advance(Duration::from_millis(180));
}

fn pick(ui: &mut TreeTester<Workspace>, key: &str) {
    let [x0, y0, x1, y1] = ui.node(SemanticRole::ComboBox, "当前服务商").bounds;
    ui.click_point((x0 + x1) / 2., (y0 + y1) / 2.);
    ui.advance(Duration::from_millis(200));
    ui.press_key(key);
    ui.press_key("Enter");
    wait(ui);
}

#[test]
fn saves_two_protocols_switches_from_reader_and_confirms_removal() {
    let root = tempfile::tempdir().unwrap();
    let mut ui = editor(root.path());
    for (name, token, protocol) in [
        ("OpenAI", "first", Protocol::OpenAi),
        ("Anthropic", "second", Protocol::Anthropic),
    ] {
        add(&mut ui, name);
        assert_eq!(draft(&ui).template.protocol(), protocol);
        ui.focus_input("API 密钥");
        ui.type_text(token);
        ui.click_button("添加");
        wait(&mut ui);
        assert_eq!(ui.view().providers.saved.active().unwrap().name, "OpenAI");
        assert!(ui.find("当前服务商").is_none());
        assert!(ui.find(&format!("启用 {name}")).is_some());
    }
    ui.click_button("返回工作台");
    assert!(ui.view().router.show(Screen::Reader));
    pick(&mut ui, "End");
    let request = ui.view().providers.api().unwrap();
    assert_eq!(request.protocol, Protocol::Anthropic);
    assert_eq!(request.key.as_str(), "second");
    pick(&mut ui, "ArrowUp");
    let request = ui.view().providers.api().unwrap();
    assert_eq!(request.base_url, manga_ai::OPENAI_BASE_URL);
    assert_eq!(request.key.as_str(), "first");
    assert_eq!(ui.view().editor.translation, "translated");
    let file = root.path().join("credentials.json");
    assert_eq!(
        settings::Providers::load(&file)
            .unwrap()
            .active()
            .unwrap()
            .name,
        "OpenAI"
    );
    ui.click_button("设置");
    assert!(ui.find("当前服务商").is_none());
    click(&mut ui, "删除 Anthropic");
    click(&mut ui, "取消");
    assert_eq!(ui.view().providers.saved.entries().len(), 2);
    click(&mut ui, "删除 Anthropic");
    ui.click_button("确认删除");
    wait(&mut ui);
    let saved = settings::Providers::load(&file).unwrap();
    assert_eq!(saved.entries().len(), 1);
    assert_eq!(saved.active().unwrap().name, "OpenAI");
    assert!(!std::fs::read_to_string(&file).unwrap().contains("second"));
    click(&mut ui, "删除 OpenAI");
    ui.click_button("确认删除");
    wait(&mut ui);
    assert!(settings::Providers::load(&file).unwrap().active().is_none());
    assert!(ui.find("编辑 OpenAI").is_none());
    assert!(ui.find("添加服务商").is_some());
}

#[test]
fn changing_endpoint_clears_secret_cancel_restores_it_and_a_duplicate_name_is_rejected() {
    let root = tempfile::tempdir().unwrap();
    let mut ui = editor(root.path());
    add(&mut ui, "OpenAI");
    ui.focus_input("API 密钥");
    ui.type_text("key");
    ui.click_button("添加");
    wait(&mut ui);
    click_named(&mut ui, SemanticRole::Button, "编辑 OpenAI");
    assert!(draft(&ui).key.with_value(|key| key == "key"));
    click(&mut ui, "更换类型");
    click(&mut ui, "OpenAI 兼容");
    assert!(draft(&ui).key.is_empty());
    replace(&mut ui, "API 地址", "http://localhost:8080/v1");
    replace(&mut ui, "API 密钥", "new-key");
    assert!(!draft(&ui).key.is_empty());
    ui.focus_input("API 地址");
    ui.press_key("End");
    ui.type_text("/other");
    assert!(draft(&ui).key.is_empty());
    assert!(ui.view().providers.api().is_err());
    click(&mut ui, "取消");
    assert_eq!(ui.view().providers.api().unwrap().key.as_str(), "key");
    add(&mut ui, "OpenAI");
    assert_eq!(draft(&ui).name, "OpenAI 2");
    ui.focus_input("服务商名称");
    ui.press_key("End");
    ui.press_key("Backspace");
    ui.press_key("Backspace");
    ui.click_button("添加");
    assert!(
        ui.view()
            .providers
            .error
            .as_deref()
            .unwrap()
            .contains("已存在")
    );
    assert_eq!(ui.view().providers.saved.entries().len(), 1);
    click(&mut ui, "取消");
    assert_eq!(ui.view().providers.api().unwrap().key.as_str(), "key");
}

#[test]
fn failed_write_does_not_publish_new_provider_or_lose_edits() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("credentials.json")).unwrap();
    let mut ui = editor(root.path());
    add(&mut ui, "OpenAI");
    ui.focus_input("API 密钥");
    ui.type_text("token");
    ui.click_button("添加");
    wait(&mut ui);
    assert!(ui.view().providers.saved.active().is_none());
    assert!(ui.view().providers.error.is_some());
    assert!(draft(&ui).editing.is_none());
    assert!(draft(&ui).key.with_value(|key| key == "token"));
}

#[test]
fn preset_picker_never_changes_live_settings_until_save() {
    let root = tempfile::tempdir().unwrap();
    let mut ui = editor(root.path());
    for preset in Preset::ALL {
        add(&mut ui, preset.name);
        let form = draft(&ui);
        assert!(form.template == Template::Preset(preset));
        assert_eq!(form.base_url, preset.base_url);
        assert_eq!(form.model, preset.model);
        assert_eq!(form.template.protocol(), preset.protocol);
        assert_eq!(form.name, preset.name);
        assert!(ui.find("API 地址").is_none());
        assert!(ui.find("接口协议").is_none());
        ui.type_text("key");
        assert!(draft(&ui).key.with_value(|key| key == "key"));
        ui.press_key("Escape");
        ui.advance(Duration::from_millis(180));
        assert!(ui.view().providers.dialog.is_none());
        assert!(ui.view().providers.saved.active().is_none());
        assert!(ui.view().providers.saved.entries().is_empty());
    }
    assert!(!root.path().join("credentials.json").exists());
}

#[test]
fn custom_connections_start_empty_and_can_use_an_unlisted_model() {
    let root = tempfile::tempdir().unwrap();
    let mut ui = editor(root.path());
    for (label, protocol) in [
        ("OpenAI 兼容", Protocol::OpenAi),
        ("Anthropic 兼容", Protocol::Anthropic),
    ] {
        add(&mut ui, label);
        let form = draft(&ui);
        assert!(form.name.is_empty() && form.base_url.is_empty() && form.model.is_empty());
        assert!(form.template == Template::Compatible(protocol));
        replace(
            &mut ui,
            "服务商名称",
            if protocol == Protocol::OpenAi {
                "Local"
            } else {
                "Backup"
            },
        );
        replace(&mut ui, "API 地址", "http://127.0.0.1:8999/v1");
        replace(&mut ui, "模型 ID", "local/custom");
        ui.click_button("添加");
        wait(&mut ui);
        let saved = ui.view().providers.saved.entries().last().unwrap();
        assert_eq!(saved.protocol, protocol);
        assert_eq!(saved.model, "local/custom");
        assert!(saved.api_key.is_empty());
    }
}

#[test]
fn deepseek_models_accept_pointer_selection_and_keyboard_completion() {
    let root = tempfile::tempdir().unwrap();
    let mut ui = editor(root.path());
    add(&mut ui, "DeepSeek");
    click(&mut ui, "模型列表");
    click(&mut ui, "deepseek-v4-pro");
    assert_eq!(draft(&ui).model, "deepseek-v4-pro");
    replace(&mut ui, "模型 ID", "flash");
    ui.press_key("ArrowDown");
    ui.press_key("Enter");
    assert_eq!(draft(&ui).model, manga_ai::DEEPSEEK_FLASH);
    click(&mut ui, "刷新模型列表");
    assert!(draft(&ui).catalog.error.as_ref().unwrap().contains("密钥"));
    assert_eq!(draft(&ui).model, manga_ai::DEEPSEEK_FLASH);
}

#[test]
fn deepseek_environment_only_bootstraps_a_fresh_install_and_never_leaks_into_other_profiles() {
    let key = zeroize::Zeroizing::new("env-key".to_string());
    let mut editor = ProviderEditor::new(None, Some(key.clone()));
    assert_eq!(editor.api().unwrap().key.as_str(), "env-key");
    assert!(editor.saved.active().unwrap().api_key.is_empty());
    editor
        .saved
        .save_entry(None, Preset::OPENROUTER.provider())
        .unwrap();
    assert_eq!(editor.api().unwrap().key.as_str(), "env-key");
    editor.saved.select(1).unwrap();
    assert!(editor.api().is_err());
    let empty = ProviderEditor::new(Some(settings::Providers::default()), Some(key));
    assert!(empty.saved.active().is_none());
}

#[test]
fn changing_a_default_presets_type_updates_its_suggested_name_and_never_reuses_the_key() {
    let root = tempfile::tempdir().unwrap();
    let mut ui = editor(root.path());
    add(&mut ui, "DeepSeek");
    ui.type_text("ds-token");
    ui.click_button("添加");
    wait(&mut ui);
    click_named(&mut ui, SemanticRole::Button, "编辑 DeepSeek");
    click(&mut ui, "更换类型");
    click(&mut ui, "Anthropic");
    assert_eq!(draft(&ui).name, "Anthropic");
    assert_eq!(draft(&ui).template.protocol(), Protocol::Anthropic);
    assert!(draft(&ui).key.is_empty());
    click(&mut ui, "取消");
    assert_eq!(ui.view().providers.api().unwrap().key.as_str(), "ds-token");
}

#[test]
fn a_custom_service_using_an_official_address_stays_editable_after_restart() {
    let root = tempfile::tempdir().unwrap();
    let mut ui = editor(root.path());
    add(&mut ui, "OpenAI 兼容");
    replace(&mut ui, "服务商名称", "Manual");
    replace(&mut ui, "API 地址", manga_ai::OPENAI_BASE_URL);
    replace(&mut ui, "API 密钥", "test");
    replace(&mut ui, "模型 ID", "my-model");
    ui.click_button("添加");
    wait(&mut ui);
    let saved = settings::Providers::load(&root.path().join("credentials.json")).unwrap();
    ui.source
        .update(|app| app.providers = ProviderEditor::new(Some(saved), None));
    ui.frame();
    click_named(&mut ui, SemanticRole::Button, "编辑 Manual");
    assert!(draft(&ui).template == Template::Compatible(Protocol::OpenAi));
    assert_eq!(draft(&ui).name, "Manual");
    assert!(ui.find("API 地址").is_some());
}

#[test]
fn duplicate_header_names_keep_the_form_open_and_allow_correction() {
    let root = tempfile::tempdir().unwrap();
    let mut ui = editor(root.path());
    add(&mut ui, "Anthropic");
    for (n, name, value) in [
        (1, "X-Project", "first-value"),
        (2, "x-project", "second-value"),
    ] {
        click(&mut ui, "添加请求头");
        replace(&mut ui, &format!("请求头名称 {n}"), name);
        replace(&mut ui, &format!("请求头值 {n}"), value);
    }
    click(&mut ui, "添加");
    assert!(
        ui.view()
            .providers
            .error
            .as_deref()
            .unwrap()
            .contains("名称重复")
    );
    assert!(!root.path().join("credentials.json").exists());
    click(&mut ui, "删除请求头 1");
    click(&mut ui, "添加");
    wait(&mut ui);
    let headers = &ui.view().providers.saved.active().unwrap().headers;
    assert_eq!(headers.len(), 1);
    assert_eq!(headers[0].value.as_str(), "second-value");
}
