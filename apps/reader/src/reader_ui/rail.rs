use super::*;

const THUMB_WIDTH: f32 = 52.;
const THUMB_HEIGHT: f32 = 74.;
const PAGE_HEIGHT: f32 = THUMB_HEIGHT + 12.;

impl Workspace {
    #[component]
    #[rustfmt::skip]
    pub(super) fn sidebar(&mut self, ui: &mut Ui<'_>) {
        column().width(PAGES_WIDTH).height_full().background(Color::Panel).padding_x(8.).shrink(0.).show(ui, |ui| {
            row().height(PANE_HEADER).shrink(0.).padding_left(4.).gap(4.).align(Align::Center).show(ui, |ui| {
                TextRole::Headline.text("页面").grow(1.).show(ui);
                if tool_button(
                    ui,
                    "上一页",
                    &icons::CHEVRON_LEFT,
                    self.busy || self.page == 0,
                ) && let Some(index) = self.page.checked_sub(1)
                {
                    self.go_to_page(index);
                }
                let last = self.page + 1 >= self.project.pages.len();
                if tool_button(ui, "下一页", &icons::CHEVRON_RIGHT, self.busy || last) {
                    self.go_to_page(self.page + 1);
                }
            });
            let mut selected = None;
            let reveal = ui.local(|| None,
                |last, _| (last.replace(self.page) != Some(self.page)).then_some(self.page));
            let (_, rendered) = each(0..self.project.pages.len()).key(|i| self.project.pages[i].id)
                .item_height(PAGE_HEIGHT + 4.).reveal(reveal).show_with_range(ui, |ui, index| {
                if self.page_item(ui, index) {
                    selected = Some(index);
                }
            });
            self.request_thumbnails(rendered);
            if let Some(index) = selected {
                self.go_to_page(index);
            }
        });
    }

    #[component]
    #[rustfmt::skip]
    fn page_item(&self, ui: &mut Ui<'_>, index: usize) -> bool {
        let page = &self.project.pages[index];
        let on = self.page == index;
        list_row(format!("选择页面 {}", index + 1), on, PAGE_HEIGHT).disabled(self.busy).show_children(ui, |ui| {
            if let Some(asset) = self.thumbs.get(&page.id) {
                image(asset).size(THUMB_WIDTH, THUMB_HEIGHT).show(ui);
            } else {
                column().width(THUMB_WIDTH).height(THUMB_HEIGHT).shrink(0.).background(Color::Control).radius(4.)
                    .align(Align::Center).justify(Justify::Center).show(ui, |ui| {
                        fmt!("{:02}", index + 1).font_size(16.).color(Color::Muted).show(ui);
                    });
            }
            column().width(0.).min_width(0.).grow(1.).gap(4.).show(ui, |ui| {
                TextRole::Section.text(page.path.file_name().unwrap_or_default().to_string_lossy())
                    .ellipsis(true).show(ui);
                fmt!("第 {} 页", index + 1).font_size(12.).color(if on { Color::Accent } else { Color::Muted })
                    .show(ui);
                if page.regions.is_empty() {
                    TextRole::Caption.text("等待检测").color(Color::Muted).show(ui);
                } else {
                    let done = page.regions.iter().filter(|r| !r.translation.trim().is_empty()).count();
                    fmt!("已译 {done}/{}", page.regions.len()).font_size(12.).color(Color::Muted).show(ui);
                }
            });
        }).response.clicked()
    }
}
