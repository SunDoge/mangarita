use super::*;

impl Workspace {
    #[component]
    #[rustfmt::skip]
    pub(crate) fn settings_page(&mut self, ui: &mut Ui<'_>, height: f32) {
        page_body(ui, height, 800., |ui| {
            column().gap(6.).show(ui, |ui| {
                TextRole::LargeTitle.emphasized().text("设置").show(ui);
                TextRole::Body.text("识别和排版在本机完成。只有主动翻译时才会发送文字。").color(Color::Muted).show(ui);
            });
            self.model_settings(ui);
            self.translation_settings(ui);
        });
    }

    #[component]
    #[rustfmt::skip]
    fn model_settings(&mut self, ui: &mut Ui<'_>) {
        nova::card().gap(12.).show(ui, |ui| {
            row().width_full().gap(8.).align(Align::Center).show(ui, |ui| {
                icon(&icons::SCAN_TEXT).size(18., 18.).color(Color::Accent).show(ui);
                TextRole::Title3.emphasized().text("本地模型").grow(1.).show(ui);
                if nova::button("选择模型目录").icon(&icons::FOLDER).disabled(self.busy).show(ui).clicked() {
                    self.queue_picker(Picker::Models);
                }
            });
            if let Some(error) = &self.model_error {
                TextRole::Body.text(error.as_str()).color(Color::Danger).show(ui);
            }
            TextRole::Body.text("选择包含检测模型、OCR 模型和词表的目录，或分别填写路径。").color(Color::Muted).show(ui);
            form().show(ui, |ui| {
                model_path(ui, "检测模型", &mut self.model_form.detector, "text.onnx", self.busy);
                model_path(ui, "OCR 模型", &mut self.model_form.ocr, "ocr.onnx", self.busy);
                model_path(ui, "OCR 词表", &mut self.model_form.vocab, "ocr-vocab.json", self.busy);
                model_path(ui, "ONNX Runtime", &mut self.model_form.runtime, "留空时自动查找", self.busy);
            });
            row().show(ui, |ui| {
                if nova::button(if self.model_loading { "正在加载…" } else { "加载并保存" }).primary()
                    .disabled(self.busy || self.paths.is_none()).show(ui).clicked()
                {
                    self.save_models();
                }
            });
        });
    }

    #[component]
    #[rustfmt::skip]
    fn translation_settings(&mut self, ui: &mut Ui<'_>) {
        nova::card().gap(12.).show(ui, |ui| {
            row().gap(8.).align(Align::Center).show(ui, |ui| {
                icon(&icons::SPARKLES).size(18., 18.).color(Color::Accent).show(ui);
                TextRole::Title3.emphasized().text("DeepSeek 翻译").show(ui);
            });
            TextRole::Body.text("翻译当前页需要 DeepSeek 官方密钥。").color(Color::Muted).show(ui);
            field("DeepSeek API 密钥").show(ui, |ui| {
                nova::field(password_input("DeepSeek API 密钥", &self.key)).ime_enabled(false)
                    .placeholder("粘贴 DeepSeek 官方密钥").width_full().disabled(self.busy).show(ui);
            });
            row().gap(8.).align(Align::Center).wrap(true).show(ui, |ui| {
                if nova::button("保存密钥").primary().disabled(self.busy || self.paths.is_none()).show(ui).clicked() {
                    self.save_key();
                }
                if !self.project.pages.is_empty()
                    && nova::button("返回工作台").ghost().show(ui).clicked()
                {
                    self.router.go(Screen::Reader);
                }
                TextRole::Caption.text(&self.key_status).color(Color::Muted).show(ui);
            });
        });
    }
}

#[component]
#[rustfmt::skip]
fn model_path(
    ui: &mut Ui<'_>,
    label: &'static str,
    value: &mut String,
    hint: &'static str,
    busy: bool,
) {
    field(label).show(ui, |ui| {
        nova::field(text_input(label, value)).placeholder(hint).width_full().disabled(busy).show(ui);
    });
}
