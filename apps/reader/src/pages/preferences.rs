use super::*;

pub(super) enum Action {
    Browse,
    ChooseFolder,
    Save,
}

pub(super) struct ModelSettings<'a> {
    pub form: &'a mut crate::models::ModelForm,
    pub error: Option<&'a str>,
    pub loading: bool,
    pub status: &'a str,
    pub busy: bool,
    pub read_only: bool,
}

impl ModelSettings<'_> {
    #[component]
    #[rustfmt::skip]
    pub fn show(&mut self, ui: &mut Ui<'_>) -> Option<Action> {
        let mut action = None;
        nova::card().gap(12.).show(ui, |ui| {
            row().width_full().gap(8.).align(Align::Center).show(ui, |ui| {
                icon(&icons::SCAN_TEXT).size(18., 18.).color(Color::Accent).show(ui);
                TextRole::Title3.emphasized().text("本地模型").grow(1.).show(ui);
                if self.form.managed.is_some()
                    && nova::button("编辑路径").ghost().disabled(self.busy).show(ui).clicked()
                {
                    self.form.managed = None;
                    ui.request_rebuild();
                }
                if nova::button("选择模型目录").icon(&icons::FOLDER).disabled(self.busy).show(ui).clicked() {
                    action = Some(Action::ChooseFolder);
                }
                if nova::button("从 ModelScope 下载").icon(&icons::DOWNLOAD).disabled(self.busy || self.read_only)
                    .show(ui).clicked()
                {
                    action = Some(Action::Browse);
                }
            });
            if self.loading {
                row().align(Align::Center).gap(8.).show(ui, |ui| {
                    spinner(ui, 16.);
                    TextRole::Body.text(self.status).color(Color::Muted).show(ui);
                });
            } else if let Some(error) = self.error {
                TextRole::Body.text(error).color(Color::Danger).show(ui);
            }
            if let Some([detector, ocr]) = &self.form.managed {
                row().width_full().gap(12.).show(ui, |ui| {
                    installed_model(ui, "文字检测", detector, "可调 NMS");
                    installed_model(ui, "日文 OCR", ocr, "已配对独立词表");
                });
                if self.error.is_some()
                    && nova::button("重新加载").primary().disabled(self.busy || self.read_only).show(ui).clicked()
                {
                    action = Some(Action::Save);
                }
                return;
            }
            TextRole::Body.text("下载检测和 OCR 模型，或选择本地目录。下载后可离线识别。").color(Color::Muted).show(ui);
            form().show(ui, |ui| {
                settings_input(ui, "检测模型", &mut self.form.detector, "text.onnx", self.busy);
                settings_input(ui, "OCR 模型", &mut self.form.ocr, "ocr.onnx", self.busy);
                settings_input(ui, "OCR 词表", &mut self.form.vocab, "ocr-vocab.json 或 vocab.json", self.busy);
                settings_input(ui, "ONNX Runtime", &mut self.form.runtime, "留空时自动查找", self.busy);
            });
            row().show(ui, |ui| {
                if nova::button(if self.loading { "正在加载…" } else { "加载并保存" }).primary()
                    .disabled(self.busy || self.read_only).show(ui).clicked()
                {
                    action = Some(Action::Save);
                }
            });
        });
        action
    }
}

#[component]
#[rustfmt::skip]
fn installed_model(ui: &mut Ui<'_>, role: &str, name: &str, detail: &str) {
    column().width(0.).grow(1.).gap(5.).padding(12.).radius(nova::RADIUS).background(Color::Surface).show(ui, |ui| {
        TextRole::Caption.text(format!("{role} · {detail}")).color(Color::Muted).ellipsis(true).show(ui);
        TextRole::Headline.text(name).ellipsis(true).show(ui);
    });
}

#[component]
#[rustfmt::skip]
pub(super) fn settings_input(
    ui: &mut Ui<'_>,
    label: &'static str,
    value: &mut String,
    hint: &'static str,
    busy: bool,
) -> bool {
    field(label).show(ui, |ui| {
        nova::field(text_input(label, value)).placeholder(hint).width_full().disabled(busy).show(ui).changed()
    })
}
