use super::*;

const THUMB_WIDTH: f32 = 52.;
const THUMB_HEIGHT: f32 = 74.;
const PAGE_HEIGHT: f32 = THUMB_HEIGHT + 12.;

pub(super) struct PageRail<'a> {
    pub pages: &'a [Page],
    pub thumbnails: &'a std::collections::HashMap<u64, ImageAsset>,
    pub current: usize,
    pub busy: bool,
}

pub(super) struct Output {
    pub selected: Option<usize>,
    pub rendered: std::ops::Range<usize>,
}

impl PageRail<'_> {
    #[component]
    #[rustfmt::skip]
    pub fn show(&self, ui: &mut Ui<'_>) -> Output {
        let mut selected = None;
        column().width(PAGES_WIDTH).height_full().background(Color::Panel).padding_x(8.).shrink(0.).show(ui, |ui| {
            row().height(PANE_HEADER).shrink(0.).padding_left(4.).gap(4.).align(Align::Center).show(ui, |ui| {
                TextRole::Headline.text("页面").grow(1.).show(ui);
                if tool_button(
                    ui,
                    "上一页",
                    &icons::CHEVRON_LEFT,
                    self.busy || self.current == 0,
                ) && let Some(index) = self.current.checked_sub(1)
                {
                    selected = Some(index);
                }
                let last = self.current + 1 >= self.pages.len();
                if tool_button(ui, "下一页", &icons::CHEVRON_RIGHT, self.busy || last) {
                    selected = Some(self.current + 1);
                }
            });
            let reveal = ui.local(
                || None,
                |last, _| {
                    (last.replace(self.current) != Some(self.current)).then_some(self.current)
                },
            );
            let (_, rendered) = each(0..self.pages.len()).key(|i| self.pages[i].id).item_height(PAGE_HEIGHT + 4.)
                .reveal(reveal).show_with_range(ui, |ui, index| {
                if self.page_item(ui, index) {
                    selected = Some(index);
                }
            });
            Output { selected, rendered }
        }).inner
    }

    #[component]
    #[rustfmt::skip]
    fn page_item(&self, ui: &mut Ui<'_>, index: usize) -> bool {
        let page = &self.pages[index];
        let on = self.current == index;
        list_row(format!("选择页面 {}", index + 1), on, PAGE_HEIGHT).disabled(self.busy).show_children(ui, |ui| {
            if let Some(asset) = self.thumbnails.get(&page.id) {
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
