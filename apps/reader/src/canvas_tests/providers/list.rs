use super::*;
use plico_renderer::SemanticToggleState;

fn configured(root: &Path) -> TreeTester<Workspace> {
    let mut ui = editor(root);
    let mut saved = settings::Providers::default();
    for preset in [Preset::DEEPSEEK, Preset::OPENAI] {
        let mut entry = preset.provider();
        entry.api_key = zeroize::Zeroizing::new(format!("key-{}", preset.name));
        saved.save_entry(None, entry).unwrap();
    }
    ui.source.update(|app| app.providers.saved = saved);
    ui.frame();
    ui
}

fn toggle(ui: &mut TreeTester<Workspace>, name: &str) {
    click_named(ui, SemanticRole::Switch, &format!("启用 {name}"));
    wait(ui);
}

#[test]
fn switching_off_a_row_retains_its_details_and_removes_it_from_the_reader() {
    let root = tempfile::tempdir().unwrap();
    let mut ui = configured(root.path());
    assert!(ui.find("当前服务商").is_none());
    let first = ui.node(SemanticRole::Switch, "启用 DeepSeek");
    let second = ui.node(SemanticRole::Switch, "启用 OpenAI");
    assert!(first.bounds[3] < second.bounds[1] && second.bounds[3] <= 688.);
    assert_eq!(first.states.checked, Some(SemanticToggleState::On));
    toggle(&mut ui, "DeepSeek");
    assert_eq!(
        ui.node(SemanticRole::Switch, "启用 DeepSeek")
            .states
            .checked,
        Some(SemanticToggleState::Off)
    );
    let path = root.path().join("credentials.json");
    let saved = settings::Providers::load(&path).unwrap();
    assert!(saved.active().is_none());
    assert_eq!(saved.entries()[0].api_key.as_str(), "key-DeepSeek");
    ui.source
        .update(|app| app.providers = ProviderEditor::new(Some(saved), None));
    ui.frame();
    ui.click_button("返回工作台");
    assert!(ui.view().providers.api().is_err());
    assert!(ui.node(SemanticRole::Button, "翻译全部").disabled);
    assert_eq!(
        ui.node(SemanticRole::ComboBox, "当前服务商")
            .value
            .as_deref(),
        Some("选择服务商")
    );
    click_named(&mut ui, SemanticRole::ComboBox, "当前服务商");
    assert!(ui.find("DeepSeek").is_none());
    assert!(ui.find("OpenAI").is_some());
    ui.press_key("Home");
    ui.press_key("Enter");
    wait(&mut ui);
    assert!(!ui.node(SemanticRole::Button, "翻译全部").disabled);
    assert_eq!(
        ui.view().providers.api().unwrap().key.as_str(),
        "key-OpenAI"
    );
    assert_eq!(settings::Providers::load(&path).unwrap().index(), Some(1));
    assert_eq!(ui.view().editor.translation, "translated");
}

#[test]
fn editing_a_disabled_row_does_not_change_the_selected_service_or_enable_it() {
    let root = tempfile::tempdir().unwrap();
    let mut ui = configured(root.path());
    toggle(&mut ui, "OpenAI");
    click_named(&mut ui, SemanticRole::Button, "编辑 OpenAI");
    assert_eq!(draft(&ui).editing, Some(1));
    assert!(draft(&ui).key.with_value(|s| s == "key-OpenAI"));
    replace(&mut ui, "服务商名称", "Secondary");
    ui.click_button("保存");
    wait(&mut ui);
    assert!(ui.find("启用 Secondary").is_some());
    let saved = settings::Providers::load(&root.path().join("credentials.json")).unwrap();
    assert!(!saved.entries()[1].enabled);
    assert_eq!(saved.entries()[1].name, "Secondary");
    assert_eq!(saved.active().unwrap().name, "DeepSeek");
    toggle(&mut ui, "Secondary");
    assert_eq!(ui.view().providers.saved.enabled().count(), 2);
    assert_eq!(
        ui.view().providers.api().unwrap().key.as_str(),
        "key-DeepSeek"
    );
}

#[test]
fn all_services_can_be_disabled_without_deleting_or_auto_sending() {
    let root = tempfile::tempdir().unwrap();
    let mut ui = configured(root.path());
    toggle(&mut ui, "DeepSeek");
    toggle(&mut ui, "OpenAI");
    let saved = settings::Providers::load(&root.path().join("credentials.json")).unwrap();
    assert_eq!(saved.entries().len(), 2);
    assert_eq!(saved.enabled().count(), 0);
    assert!(saved.active().is_none());
    ui.click_button("返回工作台");
    assert!(ui.find("当前服务商").is_none());
    assert!(ui.node(SemanticRole::Button, "翻译全部").disabled);
    ui.click_button("启用服务商");
    assert!(ui.view().router.show(Screen::Settings));
    assert!(ui.view().providers.dialog.is_none());
    toggle(&mut ui, "OpenAI");
    ui.click_button("返回工作台");
    pick(&mut ui, "End");
    assert_eq!(
        ui.view().providers.api().unwrap().key.as_str(),
        "key-OpenAI"
    );
}

#[test]
fn a_failed_switch_write_leaves_the_original_selection_and_switch_intact() {
    let root = tempfile::tempdir().unwrap();
    let mut ui = configured(root.path());
    std::fs::create_dir(root.path().join("credentials.json")).unwrap();
    toggle(&mut ui, "DeepSeek");
    assert!(ui.view().providers.error.is_some());
    assert_eq!(
        ui.node(SemanticRole::Switch, "启用 DeepSeek")
            .states
            .checked,
        Some(SemanticToggleState::On)
    );
    assert_eq!(
        ui.view().providers.api().unwrap().key.as_str(),
        "key-DeepSeek"
    );
}

#[test]
fn a_new_row_scrolls_into_view_without_changing_the_workbench_selection() {
    let root = tempfile::tempdir().unwrap();
    let mut ui = configured(root.path());
    add(&mut ui, "Anthropic");
    ui.type_text("secret");
    ui.click_button("添加");
    wait(&mut ui);
    ui.advance(Duration::from_millis(500));
    let last = ui.node(SemanticRole::Switch, "启用 Anthropic").bounds;
    assert!(last[3] <= 688., "{last:?}");
    assert_eq!(ui.view().providers.saved.index(), Some(0));
    toggle(&mut ui, "Anthropic");
    assert!(!ui.view().providers.saved.entries()[2].enabled);
    ui.click_button("返回工作台");
    assert_eq!(
        ui.node(SemanticRole::ComboBox, "当前服务商")
            .value
            .as_deref(),
        Some("DeepSeek")
    );
    click_named(&mut ui, SemanticRole::ComboBox, "当前服务商");
    assert!(ui.find("OpenAI").is_some());
    assert!(ui.find("Anthropic").is_none());
}

#[test]
fn reader_shortcuts_open_the_add_dialog_or_reveal_the_selected_row_on_short_screens() {
    let root = tempfile::tempdir().unwrap();
    let mut ui = editor(root.path());
    ui.click_button("返回工作台");
    assert!(ui.node(SemanticRole::Button, "翻译全部").disabled);
    click(&mut ui, "添加服务商");
    assert!(ui.view().router.show(Screen::Settings));
    assert!(matches!(
        ui.view().providers.dialog,
        Some(Dialog::Choose { editing: None })
    ));
    click(&mut ui, "取消");
    let mut ui = configured(root.path());
    ui.click_button("返回工作台");
    pick(&mut ui, "End");
    ui.resize(1120, 540);
    ui.click_button("翻译设置");
    ui.advance(Duration::from_millis(500));
    let bounds = ui.node(SemanticRole::Switch, "启用 OpenAI").bounds;
    assert!(bounds[1] > 56. && bounds[3] <= 508., "{bounds:?}");
}
