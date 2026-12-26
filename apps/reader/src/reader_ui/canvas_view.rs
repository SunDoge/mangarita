use super::*;

pub(super) enum Action {
    Tool(CanvasTool),
    Preview,
    Restore,
}

pub(super) struct CanvasView<'a> {
    pub canvas: &'a crate::canvas::PageCanvas,
    pub stats: &'a PageStats,
    pub busy: bool,
}

impl CanvasView<'_> {
    #[component]
    #[rustfmt::skip]
    pub fn show(&self, ui: &mut Ui<'_>, width: f32, height: f32) -> Option<Action> {
        column().width(width).min_width(0.).height(height).clip(true).show(ui, |ui| {
            let action = self.canvas_tools(ui);
            hosted(&self.canvas.widget).key("manga-canvas").aria_label("漫画画布").width_full().height(0.).grow(1.)
                .clip(true).background(Color::Literal(0xe7e6ea)).show(ui);
            self.canvas_status(ui);
            action
        }).inner
    }

    #[component]
    #[rustfmt::skip]
    fn canvas_tools(&self, ui: &mut Ui<'_>) -> Option<Action> {
        let mut action = None;
        row().height(PANE_HEADER).background(Color::Surface).padding_x(12.).gap(4.).align(Align::Center)
            .shrink(0.).show(ui, |ui| {
                let mut tool = match self.canvas.state.tool() {
                    CanvasTool::Select => 0,
                    CanvasTool::Draw => 1,
                    CanvasTool::Pan => 2,
                };
                if segmented(&mut tool, &["选框", "画框", "平移"]).aria_label("画布工具").show(ui) {
                    let tool = [CanvasTool::Select, CanvasTool::Draw, CanvasTool::Pan][tool];
                    action = Some(Action::Tool(tool));
                }
                spacer().show(ui);
                if tool_button(ui, "缩小图片", &icons::MINUS, false) {
                    self.canvas.state.zoom(1. / 1.25);
                }
                if tool_button(ui, "放大图片", &icons::PLUS, false) {
                    self.canvas.state.zoom(1.25);
                }
                if nova::button("适应").ghost().show(ui).clicked() {
                    self.canvas.state.fit();
                }
                if nova::button("原大").ghost().show(ui).clicked() {
                    self.canvas.state.actual_size();
                }
                let preview = self.canvas.preview.is_some();
                if nova::button(if preview { "查看原图" } else { "回填译文" }).disabled(self.busy || self.stats.translated == 0)
                    .show(ui).clicked()
                {
                    action = Some(if preview { Action::Restore } else { Action::Preview });
                }
            });
        action
    }

    #[component]
    #[rustfmt::skip]
    fn canvas_status(&self, ui: &mut Ui<'_>) {
        row().height(nova::CONTROL).padding_x(12.).gap(12.).align(Align::Center).shrink(0.).show(ui, |ui| {
            let preview = self.canvas.preview.is_some();
            TextRole::Section.text(if preview { "译文预览" } else { "原图" })
                .color(if preview { Color::Accent } else { Color::Muted }).show(ui);
            fmt!("{:.0}%", self.canvas.state.scale() * 100.).font_size(12.).show(ui);
            TextRole::Caption.text("滚轮缩放 · 中键平移").color(Color::Muted).show(ui);
            spacer().show(ui);
            let PageStats {
                total,
                ocr,
                translated,
                ..
            } = self.stats;
            fmt!("识别 {ocr}/{total}    翻译 {translated}/{total}").font_size(12.).color(Color::Muted).show(ui);
        });
    }
}
