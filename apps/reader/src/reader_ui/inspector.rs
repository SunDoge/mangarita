use super::*;
use manga_core::WritingDirection;

const REGION_HEIGHT: f32 = 56.;
const REGION_PITCH: f32 = REGION_HEIGHT + 4.;

impl Workspace {
    #[component]
    #[rustfmt::skip]
    pub(super) fn inspector(&mut self, ui: &mut Ui<'_>, height: f32) {
        // Reserve space for both proofreaders even when there are hundreds of results.
        let visible_rows = ((height - 378.) / REGION_PITCH).floor().clamp(2., 5.);
        column().width(INSPECTOR_WIDTH).height(height).background(Color::Panel).shrink(0.).show(ui, |ui| {
            row().height(PANE_HEADER).padding_x(12.).gap(8.).align(Align::Center).shrink(0.).show(ui, |ui| {
                TextRole::Headline.text("OCR 结果").grow(1.).show(ui);
                let count = self.current().map_or(0, |page| page.regions.len());
                fmt!("{} 个区域", count).font_size(12.).color(Color::Muted).show(ui);
                if nova::button("添加框").icon(&icons::PLUS).ghost().disabled(self.busy).show(ui).clicked() {
                    self.add_region();
                }
            });
            let count = self.current().map_or(0, |page| page.regions.len());
            self.region_list(ui, (count as f32).min(visible_rows) * REGION_PITCH);
            divider().show(ui);
            scroll().height(0.).grow(1.).show(ui, |ui| {
                column().width_full().padding(nova::INSET).gap(12.).show(ui, |ui| {
                    if self.selected.is_some() {
                        self.proofreading(ui);
                    } else if count > 0 {
                        TextRole::Body.text("选择上方的识别结果，校对原文和译文。").color(Color::Muted).show(ui);
                    }
                    self.region_actions(ui);
                    self.inspector_options(ui);
                });
            });
        });
    }

    #[component]
    #[rustfmt::skip]
    fn region_list(&mut self, ui: &mut Ui<'_>, height: f32) {
        let Some(page) = self.current() else { return };
        if page.regions.is_empty() {
            column().width_full().padding(12.).gap(8.).shrink(0.).show(ui, |ui| {
                TextRole::Body.text(if self.busy { "正在检测文本…" } else { "在图片上拖动画框，结果会显示在这里。" }).color(Color::Muted)
                    .show(ui);
                if !self.busy
                    && nova::button("画框").aria_label("画文本框").show(ui).clicked()
                {
                    self.editing = true;
                    self.canvas_state.set_tool(CanvasTool::Draw);
                    self.sync_regions();
                }
            });
            return;
        }
        let current = (page.id, self.selected);
        let reveal = ui.local(
            || None,
            |previous, _| {
                if previous.replace(current) != Some(current) {
                    page.regions.iter().position(|region| Some(region.id) == self.selected)
                } else {
                    None
                }
            },
        );
        let mut clicked = None;
        column().width_full().height(height).padding_x(8.).shrink(0.).show(ui, |ui| {
            each(&page.regions).key(|region| region.id).item_height(REGION_PITCH).height(height).reveal(reveal)
                .show_indexed(ui, |ui, index, region| {
                if region_item(ui, index, region, self.selected == Some(region.id)) {
                    clicked = Some(region.id);
                }
            });
        });
        if let Some(id) = clicked {
            if !self.editing {
                self.editing = true;
                self.canvas_state.set_tool(CanvasTool::Select);
            }
            self.select(Some(id));
            self.sync_regions();
        }
    }

    #[component]
    #[rustfmt::skip]
    fn proofreading(&mut self, ui: &mut Ui<'_>) {
        if editor(ui, "原文", "输入或校对原文", &mut self.source) {
            let value = self.source.clone();
            if let Some(region) = self.selected_region_mut()
                && region.source != value
            {
                region.edit_source(value);
                self.mark_project_changed();
                self.translation.clear();
                self.invalidate_preview();
            }
        }
        if let Some(region) = self.selected_region()
            && let Status::Failed(error) = &region.ocr
        {
            TextRole::Caption.text(error.as_str()).color(Color::Danger).show(ui);
        }
        if editor(ui, "译文", "输入译文，或点击「翻译全部」", &mut self.translation) {
            let value = self.translation.clone();
            if let Some(region) = self.selected_region_mut()
                && region.translation != value
            {
                region.edit_translation(value);
                self.mark_project_changed();
                self.invalidate_preview();
            }
        }
        self.direction_field(ui);
        TextRole::Caption.text("在图片上拖动框体移动，拖动角点调整大小。").color(Color::Muted).show(ui);
    }

    #[component]
    #[rustfmt::skip]
    fn region_actions(&mut self, ui: &mut Ui<'_>) {
        row().justify(Justify::SpaceBetween).align(Align::Center).show(ui, |ui| {
            if nova::toolbar_button(ui, "翻译设置").show_children(ui, |ui| {
                TextRole::Label.text("翻译设置").show(ui);
                icon(&icons::ARROW_RIGHT).size(nova::ICON_SIZE, nova::ICON_SIZE).show(ui);
            }).response.clicked()
            {
                self.router.go(Screen::Settings);
            }
            if let Some(id) = self.selected
                && nova::button("删除区域").icon(&icons::TRASH).ghost().text_color(Color::Danger).show(ui).clicked()
            {
                self.delete_region(id);
            }
        });
        divider().show(ui);
    }

    #[component]
    #[rustfmt::skip]
    fn direction_field(&mut self, ui: &mut Ui<'_>) {
        let Some(region) = self.selected_region() else {
            return;
        };
        let directions = [
            WritingDirection::Auto,
            WritingDirection::Horizontal,
            WritingDirection::Vertical,
        ];
        let mut index = directions.iter().position(|value| *value == region.writing_direction).unwrap_or(0);
        field("回填方向").show(ui, |ui| {
            column().disabled(self.busy).align(Align::Start).show(ui, |ui| {
                if segmented(&mut index, &["自动", "横排", "竖排"]).aria_label("回填方向").show(ui)
                    && let Some(region) = self.selected_region_mut()
                    && region.set_writing_direction(directions[index])
                {
                    self.mark_project_changed();
                    self.invalidate_preview();
                    self.pending_fill = true;
                }
            });
        });
    }

    #[component]
    #[rustfmt::skip]
    fn inspector_options(&mut self, ui: &mut Ui<'_>) {
        section(ui, "页面处理", |ui| {
            if nova::button("重新检测本页").icon(&icons::ROTATE_CCW).disabled(self.busy).show(ui).clicked() {
                self.detect_current();
            }
        });
        section(ui, "全局回填", |ui| {
            field("回填字号").description("实际字号按页面分辨率和区域空间调整。").show(ui, |ui| {
                if number_input("回填字号", &mut self.font_size, 12.0..=72.0, 1.).show(ui) {
                    self.invalidate_preview();
                }
            });
            if nova::button("回填当前页译文").disabled(self.busy || self.current().is_none_or(|p| !has_translations(p)))
                .show(ui).clicked()
                && let Some(page) = self.current().cloned()
            {
                self.start_preview(page);
            }
            TextRole::Caption.text("横排居中换行，竖排从右向左换列。").color(Color::Muted).show(ui);
        });
        section(ui, "本次会话用量", |ui| {
            fmt!("请求 {} · 失败 {}", self.usage.requests, self.usage.failed).show(ui);
            fmt!(
                "输入 {} / 输出 {} token",
                self.usage.input_tokens,
                self.usage.output_tokens
            ).font_size(12.).show(ui);
            fmt!(
                "缓存 {} token · 已报告 ${:.6}",
                self.usage.cached_tokens,
                self.usage.reported_cost
            ).font_size(12.).show(ui);
            if self.usage.unmetered > 0 {
                fmt!("{} 次请求未返回完整 token 用量", self.usage.unmetered).font_size(12.).color(Color::Muted).show(ui);
            }
            if self.usage.unpriced > 0 {
                fmt!("另有 {} 次费用未知", self.usage.unpriced).font_size(12.).color(Color::Muted).show(ui);
            }
        });
    }

    fn add_region(&mut self) {
        let Some(page) = self.current() else { return };
        let (w, h) = (page.width as f32, page.height as f32);
        self.editing = true;
        self.canvas_state.set_tool(CanvasTool::Select);
        self.insert_manual_region(Rect([w * 0.35, h * 0.25, w * 0.65, h * 0.5]));
    }
}

#[component]
#[rustfmt::skip]
fn region_item(ui: &mut Ui<'_>, index: usize, region: &Region, selected: bool) -> bool {
    let summary = match (&region.ocr, region.source.trim().is_empty()) {
        (Status::Running, _) => "识别中",
        (Status::Failed(_), _) => "识别失败",
        (Status::Done, true) => "未识别到文字",
        (Status::Idle, true) => "等待识别",
        _ => &region.source,
    };
    list_row(format!("区域 {}", index + 1), selected, REGION_HEIGHT).show_children(ui, |ui| {
        column().width(0.).min_width(0.).grow(1.).gap(2.).show(ui, |ui| {
            let kind = if region.origin == Origin::Manual { " · 手动" } else { "" };
            fmt!("区域 {}{kind}", index + 1).font_size(12.).weight(600)
                .color(if selected { Color::Accent } else { Color::Muted }).show(ui);
            TextRole::Body.text(summary).ellipsis(true).show(ui);
        });
        if !region.translation.trim().is_empty() {
            TextRole::Section.text("已译").color(Color::Accent).show(ui);
        } else if matches!(region.translate, Status::Failed(_)) {
            TextRole::Caption.text("翻译失败").color(Color::Danger).show(ui);
        }
    }).response.clicked()
}

#[component]
#[rustfmt::skip]
fn editor(
    ui: &mut Ui<'_>,
    label: &'static str,
    placeholder: &'static str,
    value: &mut String,
) -> bool {
    field(label).show(ui, |ui| {
        nova::field(text_area(label, value)).placeholder(placeholder).width_full().height(78.).padding_y(8.).show(ui)
            .changed()
    })
}

#[component]
fn section(ui: &mut Ui<'_>, title: &str, content: impl FnOnce(&mut Ui<'_>)) {
    ui.local(
        || false,
        |open, ui| {
            collapsible(title, open).show(ui, content);
        },
    );
}
