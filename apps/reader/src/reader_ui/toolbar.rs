//! Project commands receive display data only, including credential-free service options.
use super::*;

pub(super) enum Action {
    TogglePages,
    ConfigureProviders,
    SelectProvider(usize),
    Translate,
    ToggleEditing,
    Cancel,
    Save,
    SaveAs,
    Export,
}

pub(super) struct ProviderPicker<'a> {
    pub options: Vec<SelectOption<'a, Option<usize>>>,
    pub selected: Option<usize>,
    pub empty: bool,
    pub read_only: bool,
}

impl ProviderPicker<'_> {
    #[component]
    #[rustfmt::skip]
    fn show(&self, ui: &mut Ui<'_>, busy: bool) -> Option<Action> {
        if self.options.is_empty() {
            let label = if self.empty { "添加服务商" } else { "启用服务商" };
            return nova::button(label).disabled(busy).show(ui).clicked().then_some(Action::ConfigureProviders);
        }
        let mut index = self.selected;
        if select("当前服务商", &mut index, &self.options).placeholder("选择服务商").width(150.).checkmarks(true)
            .disabled(busy || self.read_only).show(ui)
        {
            return index.map(Action::SelectProvider);
        }
        None
    }
}

pub(super) struct Toolbar<'a> {
    pub path: &'a Path,
    pub dirty: bool,
    pub page: usize,
    pub count: usize,
    pub size: [u32; 2],
    pub collapsed: bool,
    pub editing: bool,
    pub busy: bool,
    pub can_cancel: bool,
    pub has_source: bool,
    pub providers: ProviderPicker<'a>,
}

impl Toolbar<'_> {
    #[component]
    #[rustfmt::skip]
    pub fn show(&self, ui: &mut Ui<'_>) -> Option<Action> {
        let mut action = None;
        toolbar().aria_label("工程操作").radius(0.).height(TOOLBAR_HEIGHT).padding_x(12.).gap(6.).shrink(0.)
            .background(Color::Panel).show(ui, |ui| {
                if self.count > 1 {
                    let (label, glyph) = if self.collapsed {
                        ("展开页面", &icons::PANEL_LEFT_OPEN)
                    } else {
                        ("收起页面", &icons::PANEL_LEFT_CLOSE)
                    };
                    if tool_button(ui, label, glyph, false) {
                        action = Some(Action::TogglePages);
                    }
                }
                self.project_title(ui);
                if let Some(selection) = self.providers.show(ui, self.busy) {
                    action = Some(selection);
                }
                let can_translate =
                    self.has_source && self.providers.selected.is_some() && !self.busy;
                if nova::button("翻译全部").icon(&icons::SPARKLES).primary().disabled(!can_translate).show(ui).clicked() {
                    action = Some(Action::Translate);
                }
                if nova::button(if self.editing { "完成编辑" } else { "编辑标框" }).ghost().show(ui).clicked() {
                    action = Some(Action::ToggleEditing);
                }
                if self.can_cancel && nova::button("取消").ghost().show(ui).clicked() {
                    action = Some(Action::Cancel);
                }
                if nova::button("保存工程").icon(&icons::SAVE).disabled(self.busy).show(ui).clicked() {
                    action = Some(Action::Save);
                }
                if nova::button("另存为").ghost().disabled(self.busy).show(ui).clicked() {
                    action = Some(Action::SaveAs);
                }
                if nova::button("导出 PNG").icon(&icons::DOWNLOAD).disabled(self.busy).show(ui).clicked() {
                    action = Some(Action::Export);
                }
            });
        action
    }

    #[component]
    #[rustfmt::skip]
    fn project_title(&self, ui: &mut Ui<'_>) {
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        let [width, height] = self.size;
        column().width(0.).min_width(180.).grow(1.).show(ui, |ui| {
            row().gap(8.).align(Align::Center).show(ui, |ui| {
                TextRole::Headline.text(name).ellipsis(true).show(ui);
                if self.dirty {
                    TextRole::Caption.text("未保存").color(Color::Accent).show(ui);
                }
            });
            fmt!(
                "第 {} / {} 页    {width} × {height} px",
                self.page + 1,
                self.count
            ).font_size(12.).color(Color::Muted).show(ui);
        });
    }
}
