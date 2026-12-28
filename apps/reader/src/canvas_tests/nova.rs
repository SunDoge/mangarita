//! Exercise actual pointer hits, including nested buttons and the modal focus scope.
use super::*;
use plico_renderer::{FrameSource, SemanticRole};
use std::time::Duration;

fn min_window(app: Workspace) -> TreeTester<Workspace> {
    TreeTester::with_viewport(app, Size::new(1120., 720.))
}

#[test]
fn icon_tools_keep_their_hit_area_and_zoom_the_hosted_canvas() {
    let (mut app, _) = fixture();
    app.navigate(Screen::Reader);
    let mut ui = min_window(app);
    let scale = ui.view().canvas.state.scale();
    let original = ui.find("漫画画布").unwrap();
    for label in ["缩小图片", "放大图片"] {
        let [left, top, right, bottom] = ui.node(SemanticRole::Button, label).bounds;
        assert_eq!([right - left, bottom - top], [plico_ui::nova::CONTROL; 2]);
        assert!(bottom <= original.bounds[1]);
    }
    ui.click_button("放大图片");
    assert!(ui.view().canvas.state.scale() > scale);
    ui.click_button("适应");
    assert!((ui.view().canvas.state.scale() - scale).abs() < 1e-5);
    assert_eq!(ui.find("漫画画布").unwrap().id, original.id);
}

#[test]
fn proofreading_actions_stay_visible_and_return_to_the_same_region() {
    let (mut app, _) = fixture();
    app.navigate(Screen::Reader);
    let selected = app.editor.selected;
    for id in 100..1100 {
        let mut region = Region::new(id, Rect([10., 20., 60., 80.]), Origin::Manual, None);
        region.edit_source(format!("OCR {id}"));
        app.project.pages[0].regions.push(region);
    }
    let mut ui = min_window(app);
    let settings = ui.node(SemanticRole::Button, "翻译设置").bounds;
    let delete = ui.node(SemanticRole::Button, "删除区域").bounds;
    assert!(settings[2] < delete[0] && settings[1] == delete[1]);
    assert!(settings[3] < 720. - pages::STATUS_HEIGHT && delete[2] <= 1120.);
    ui.click_button("翻译设置");
    assert!(ui.view().router.show(Screen::Settings));
    ui.click_button("返回");
    assert!(ui.view().router.show(Screen::Reader));
    assert_eq!(ui.view().editor.selected, selected);
    assert_eq!(ui.view().editor.translation, "translated");
    assert!(!ui.view().document.dirty());
}

#[test]
fn settings_fields_have_independent_state_and_a_private_key_buffer() {
    let mut app = Workspace::isolated_preview();
    app.navigate(Screen::Settings);
    let mut ui = min_window(app);
    for label in ["检测模型", "OCR 模型", "OCR 词表", "ONNX Runtime"] {
        let [_, top, _, bottom] = ui.node(SemanticRole::TextInput, label).bounds;
        assert_eq!(bottom - top, plico_ui::nova::CONTROL, "{label}");
    }
    let previous = ui.view().models.form.ocr.clone();
    ui.focus_input("ONNX Runtime");
    ui.type_text("runtime");
    assert_eq!(ui.view().models.form.runtime, "runtime");
    assert_eq!(ui.view().models.form.ocr, previous);
    ui.click_button("添加服务商");
    ui.advance(Duration::from_millis(180));
    ui.click_button("DeepSeek");
    ui.advance(Duration::from_millis(180));
    ui.focus_input("API 密钥");
    ui.type_text("example");
    let Some(crate::providers::Dialog::Form(draft)) = &ui.view().providers.dialog else {
        panic!("missing form")
    };
    assert!(draft.key.with_value(|key| key == "example"));
    let field = ui.node(SemanticRole::TextInput, "API 密钥");
    assert_eq!(field.bounds[3] - field.bounds[1], plico_ui::nova::CONTROL);
    assert_eq!(field.value, None);
    assert!(!ui.semantics().input_text.contains_key(&field.id));
    assert!(ui.source.ime_state().is_none());
}

#[test]
fn cancelling_the_nova_dialog_repeatedly_preserves_the_project() {
    let (mut app, _) = fixture();
    app.navigate(Screen::Home);
    app.document.changed();
    let mut ui = min_window(app);
    for open in ["打开图片或工程", "打开文件夹"] {
        ui.click_button(open);
        ui.advance(Duration::from_millis(160));
        assert!(ui.view().document.confirming);
        let heading = ui.text_bounds("工程有未保存的更改").unwrap();
        let cancel = ui.node(SemanticRole::Button, "取消");
        assert!(heading.height() > 0. && heading.y1 < f64::from(cancel.bounds[1]));
        assert!(ui.source.take_effect().is_none());
        ui.click_button("取消");
        ui.advance(Duration::from_millis(160));
        assert!(!ui.view().document.confirming && ui.view().document.pending_open.is_none());
        assert!(ui.source.take_effect().is_none());
        assert!(ui.view().document.dirty());
        assert_eq!(ui.view().editor.translation, "translated");
    }
}

#[test]
fn first_manual_region_opens_the_editors_and_deletes_cleanly() {
    let (mut app, _) = fixture();
    app.recognition.auto_ocr = false;
    app.project.pages[0].regions.clear();
    app.select(None);
    app.sync_regions();
    app.navigate(Screen::Reader);
    let mut ui = min_window(app);
    ui.click_button("添加框");
    ui.advance(Duration::from_millis(200));
    let region = ui
        .view()
        .editor
        .selected_region(&ui.view().project)
        .unwrap();
    assert_eq!(region.origin, Origin::Manual);
    let [_, top, _, bottom] = ui.find("区域 1").unwrap().bounds;
    assert!(bottom > top && top >= ui.find("添加框").unwrap().bounds[3]);
    ui.focus_input("原文");
    ui.type_text("Hello");
    ui.focus_input("译文");
    ui.type_text("你好");
    let region = ui
        .view()
        .editor
        .selected_region(&ui.view().project)
        .unwrap();
    assert_eq!(region.source, "Hello");
    assert_eq!(region.translation, "你好");
    ui.click_button("删除区域");
    ui.advance(Duration::from_millis(200));
    assert!(ui.view().current().unwrap().regions.is_empty());
    assert!(ui.view().editor.selected.is_none());
    assert!(ui.find("删除区域").is_none());
    assert!(ui.find("画文本框").is_some());
}

#[test]
fn success_toast_expires_without_changing_navigation() {
    let mut app = Workspace::isolated_preview();
    app.toast.notify("工程已保存");
    let mut ui = min_window(app);
    ui.advance(Duration::from_millis(500));
    assert!(ui.find("工程已保存").is_some());
    ui.click_button("工作台");
    ui.advance(Duration::from_secs(3));
    assert!(ui.find("工程已保存").is_none());
    assert!(ui.view().router.show(Screen::Reader));
    ui.click_button("返回");
    assert!(ui.view().router.show(Screen::Home));
}
