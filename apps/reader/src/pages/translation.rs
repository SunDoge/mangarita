use super::*;

pub(super) enum Action {
    Back,
    Add,
    Edit(usize),
    Delete(usize),
    Enable(usize, bool),
}

pub(super) struct ProviderRow<'a> {
    pub name: &'a str,
    pub model: &'a str,
    pub enabled: bool,
    pub status: &'a str,
}

pub(super) struct ProviderList<'a> {
    pub rows: Vec<ProviderRow<'a>>,
    pub reveal: Option<usize>,
    pub error: Option<&'a str>,
    pub busy: bool,
    pub read_only: bool,
    pub can_return: bool,
}

impl ProviderList<'_> {
    #[component]
    #[rustfmt::skip]
    pub fn show(&self, ui: &mut Ui<'_>) -> Option<Action> {
        let mut action = None;
        nova::card().gap(8.).show(ui, |ui| {
            let (header, _) = row().width_full().gap(8.).align(Align::Center).show_id(ui, |ui| {
                icon(&icons::SPARKLES).size(18., 18.).color(Color::Accent).show(ui);
                TextRole::Title3.emphasized().text("翻译服务").show(ui);
                if !self.rows.is_empty() {
                    TextRole::Caption.text("在工作台选择已启用的服务商").color(Color::Muted).show(ui);
                }
                spacer().show(ui);
                if self.can_return && nova::button("返回工作台").ghost().show(ui).clicked() {
                    action = Some(Action::Back);
                }
                if nova::button("添加服务商").icon(&icons::PLUS).disabled(self.busy).show(ui).clicked() {
                    action = Some(Action::Add);
                }
            });
            if self.rows.is_empty() {
                if self.reveal.is_some() {
                    ui.reveal_in_scroll(header);
                }
                TextRole::Body.text("选择服务商预设，或连接 OpenAI、Anthropic 兼容接口。").color(Color::Muted).show(ui);
            }
            for (index, provider) in self.rows.iter().enumerate() {
                let (id, intent) = provider.show(ui, index, self.busy, self.read_only);
                if self.reveal == Some(index) {
                    ui.reveal_in_scroll(id);
                }
                if intent.is_some() {
                    action = intent;
                }
            }
            if let Some(message) = self.error {
                TextRole::Body.text(message).color(Color::Danger).show(ui);
            }
        });
        action
    }
}

impl ProviderRow<'_> {
    #[component]
    #[rustfmt::skip]
    fn show(
        &self,
        ui: &mut Ui<'_>,
        index: usize,
        busy: bool,
        read_only: bool,
    ) -> (plico_tree::NodeId, Option<Action>) {
        let name = self.name;
        let enabled = self.enabled;
        let mut action = None;
        let (id, _) = column().key(name).width_full().gap(8.).show_id(ui, |ui| {
            divider().show(ui);
            row().width_full().gap(12.).align(Align::Center).show(ui, |ui| {
                column().width(0.).min_width(0.).grow(1.).gap(2.).show(ui, |ui| {
                    let color = if enabled { Color::Foreground } else { Color::Muted };
                    TextRole::Headline.text(name).color(color).ellipsis(true).show(ui);
                    TextRole::Caption.text(self.model).color(Color::Muted).ellipsis(true).show(ui);
                });
                TextRole::Caption.text(self.status).color(Color::Muted).show(ui);
                row().gap(2.).align(Align::Center).show(ui, |ui| {
                    if nova::button("编辑").aria_label(format!("编辑 {name}")).ghost().disabled(busy).show(ui).clicked() {
                        action = Some(Action::Edit(index));
                    }
                    if nova::icon_button(format!("删除 {name}")).tooltip("删除服务商")
                        .disabled(busy || read_only).show_children(ui, |ui| {
                            icon(&icons::TRASH).size(nova::ICON_SIZE, nova::ICON_SIZE).color(Color::Muted).show(ui);
                        }).clicked()
                    {
                        action = Some(Action::Delete(index));
                    }
                });
                if switch_base(format!("启用 {name}"), enabled).size(40., nova::CONTROL).radius(6.)
                    .align(Align::Center).justify(Justify::Center)
                    .disabled(busy || read_only).show_children(ui, |ui| {
                        nova::switch_track(enabled).show(ui);
                    }).clicked()
                {
                    action = Some(Action::Enable(index, !enabled));
                }
            });
        });
        (id, action)
    }
}
