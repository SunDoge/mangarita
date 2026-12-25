//! Reading workspace. The page rail and the inspector share selection and focus chrome.
use super::*;
use plico_ui::SelectionState;

mod inspector;
mod rail;

const TOOLBAR_HEIGHT: f32 = 52.;
const PAGES_WIDTH: f32 = 184.;
const INSPECTOR_WIDTH: f32 = 328.;
const PANE_HEADER: f32 = 48.;

impl Workspace {
    #[component]
    #[rustfmt::skip]
    pub(super) fn reader(&mut self, ui: &mut Ui<'_>, width: f32, height: f32) {
        let sidebar = self.project.pages.len() > 1 && !self.pages_collapsed;
        let canvas_width = width - INSPECTOR_WIDTH - if sidebar { PAGES_WIDTH } else { 0. };
        let body = height - TOOLBAR_HEIGHT;
        self.toolbar(ui);
        row().width_full().height(body).align(Align::Stretch).show(ui, |ui| {
            if sidebar {
                self.sidebar(ui);
            }
            self.canvas(ui, canvas_width.max(320.), body);
            self.inspector(ui, body);
        });
    }

    #[component]
    #[rustfmt::skip]
    fn toolbar(&mut self, ui: &mut Ui<'_>) {
        toolbar().aria_label("工程操作").radius(0.).height(TOOLBAR_HEIGHT).padding_x(12.).gap(6.).shrink(0.)
            .background(Color::Panel).show(ui, |ui| {
                if self.project.pages.len() > 1 {
                    let (label, glyph) = if self.pages_collapsed {
                        ("展开页面", &icons::PANEL_LEFT_OPEN)
                    } else {
                        ("收起页面", &icons::PANEL_LEFT_CLOSE)
                    };
                    if tool_button(ui, label, glyph, false) {
                        self.pages_collapsed = !self.pages_collapsed;
                    }
                }
                self.project_title(ui);
                let has_source = self.current().is_some_and(|page| {
                    page.regions.iter().any(|region| !region.source.trim().is_empty())
                });
                if nova::button("翻译全部").icon(&icons::SPARKLES).primary().disabled(self.busy || !has_source).show(ui)
                    .clicked()
                {
                    self.translate_all();
                }
                if nova::button(if self.editing { "完成编辑" } else { "编辑标框" }).ghost().show(ui).clicked() {
                    self.editing = !self.editing;
                    self.canvas_state.set_tool(if self.editing { CanvasTool::Select } else { CanvasTool::Pan });
                    self.sync_regions();
                }
                if self.busy
                    && self.picker.is_none()
                    && nova::button("取消").ghost().show(ui).clicked()
                {
                    self.cancel();
                }
                if nova::button("保存工程").icon(&icons::SAVE).disabled(self.busy).show(ui).clicked() {
                    self.save_project(false);
                }
                if nova::button("另存为").ghost().disabled(self.busy).show(ui).clicked() {
                    self.save_project(true);
                }
                if nova::button("导出 PNG").icon(&icons::DOWNLOAD).disabled(self.busy).show(ui).clicked()
                    && let Some(page) = self.current().cloned()
                {
                    self.queue_picker(Picker::Export(page, self.font_size as f32));
                }
            });
    }

    #[component]
    #[rustfmt::skip]
    fn project_title(&self, ui: &mut Ui<'_>) {
        if let Some(page) = self.current() {
            let headline = self.project_path.as_ref().unwrap_or(&page.path);
            let name = headline.file_name().unwrap_or_default().to_string_lossy();
            column().width(0.).min_width(180.).grow(1.).show(ui, |ui| {
                row().gap(8.).align(Align::Center).show(ui, |ui| {
                    TextRole::Headline.text(name).ellipsis(true).show(ui);
                    if self.project_dirty() {
                        TextRole::Caption.text("未保存").color(Color::Accent).show(ui);
                    }
                });
                fmt!(
                    "第 {} / {} 页    {} × {} px",
                    self.page + 1,
                    self.project.pages.len(),
                    page.width,
                    page.height
                ).font_size(12.).color(Color::Muted).show(ui);
            });
        }
    }

    #[component]
    #[rustfmt::skip]
    fn canvas(&mut self, ui: &mut Ui<'_>, width: f32, height: f32) {
        column().width(width).min_width(0.).height(height).clip(true).show(ui, |ui| {
            self.canvas_tools(ui);
            hosted(&self.canvas_widget).key("manga-canvas").aria_label("漫画画布").width_full().height(0.).grow(1.)
                .clip(true).background(Color::Literal(0xe7e6ea)).show(ui);
            self.canvas_status(ui);
        });
    }

    #[component]
    #[rustfmt::skip]
    fn canvas_tools(&mut self, ui: &mut Ui<'_>) {
        row().height(PANE_HEADER).background(Color::Surface).padding_x(12.).gap(4.).align(Align::Center)
            .shrink(0.).show(ui, |ui| {
                let mut tool = match self.canvas_state.tool() {
                    CanvasTool::Select => 0,
                    CanvasTool::Draw => 1,
                    CanvasTool::Pan => 2,
                };
                if segmented(&mut tool, &["选框", "画框", "平移"]).aria_label("画布工具").show(ui) {
                    self.editing = true;
                    self.canvas_state.set_tool([CanvasTool::Select, CanvasTool::Draw, CanvasTool::Pan][tool]);
                    self.sync_regions();
                }
                spacer().show(ui);
                if tool_button(ui, "缩小图片", &icons::MINUS, false) {
                    self.canvas_state.zoom(1. / 1.25);
                }
                if tool_button(ui, "放大图片", &icons::PLUS, false) {
                    self.canvas_state.zoom(1.25);
                }
                if nova::button("适应").ghost().show(ui).clicked() {
                    self.canvas_state.fit();
                }
                if nova::button("原大").ghost().show(ui).clicked() {
                    self.canvas_state.actual_size();
                }
                let preview = self.preview.is_some();
                if nova::button(if preview { "查看原图" } else { "回填译文" })
                    .disabled(self.busy || self.current().is_none_or(|page| !has_translations(page))).show(ui).clicked()
                {
                    if preview {
                        self.restore_original();
                    } else if let Some(page) = self.current().cloned() {
                        self.start_preview(page);
                    }
                }
            });
    }

    #[component]
    #[rustfmt::skip]
    fn canvas_status(&self, ui: &mut Ui<'_>) {
        row().height(nova::CONTROL).padding_x(12.).gap(12.).align(Align::Center).shrink(0.).show(ui, |ui| {
            let preview = self.preview.is_some();
            TextRole::Section.text(if preview { "译文预览" } else { "原图" })
                .color(if preview { Color::Accent } else { Color::Muted }).show(ui);
            fmt!("{:.0}%", self.canvas_state.scale() * 100.).font_size(12.).show(ui);
            TextRole::Caption.text("滚轮缩放 · 中键平移").color(Color::Muted).show(ui);
            spacer().show(ui);
            if let Some(page) = self.current() {
                let count = page.regions.len();
                let ocr = page.regions.iter().filter(|r| r.ocr == Status::Done).count();
                let translated = page.regions.iter().filter(|r| !r.translation.trim().is_empty()).count();
                fmt!("识别 {ocr}/{count}    翻译 {translated}/{count}").font_size(12.).color(Color::Muted).show(ui);
            }
        });
    }
}

#[component]
#[rustfmt::skip]
fn tool_button(
    ui: &mut Ui<'_>,
    name: &'static str,
    glyph: &'static plico::SvgAsset,
    disabled: bool,
) -> bool {
    nova::icon_button(name).tooltip(name).disabled(disabled).show_children(ui, |ui| {
        icon(glyph).size(nova::ICON_SIZE, nova::ICON_SIZE).show(ui);
    }).response.clicked()
}

// Keep Nova's selected/hover colors and inset keyboard ring on taller, two-line rows.
fn list_row(label: String, selected: bool, height: f32) -> plico_tree::widgets::Button<'static> {
    nova::sidebar_item(label, SelectionState::new(selected, false), 0)
        .height(height)
        .min_height(height)
        .max_height(height)
}
