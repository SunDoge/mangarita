//! Session-only diagnostics. Capture failures at their source, never from rendered text.
use super::*;
use plico_renderer::platform::{EffectCompletion, EffectPayload, EffectQueue, EffectResult};
use std::collections::VecDeque;

const LIMIT: usize = 100;

struct Entry {
    id: u64,
    source: &'static str,
    detail: String,
}

impl Entry {
    fn copy_text(&self) -> String {
        format!("[{}] {}", self.source, self.detail)
    }
}

#[derive(Default)]
pub(super) struct ErrorLog {
    entries: VecDeque<Entry>,
    next: u64,
    pub open: bool,
    query: String,
    pub feedback: &'static str,
    pub effects: EffectQueue,
    pub changed: bool,
}

impl Workspace {
    pub(super) fn record_error(&mut self, source: &'static str, detail: &str) {
        self.errors.push(source, self.providers.redact(detail));
    }
}

impl ErrorLog {
    pub fn push(&mut self, source: &'static str, detail: String) {
        if self.entries.len() == LIMIT {
            self.entries.pop_back();
        }
        self.next += 1;
        self.entries.push_front(Entry {
            id: self.next,
            source,
            detail,
        });
        self.feedback = "";
        self.changed = true;
    }

    pub fn copy(&mut self, text: String) {
        self.effects.push(EffectPayload::ClipboardWrite { text });
    }

    pub fn complete(&mut self, completion: EffectCompletion) {
        self.feedback = match completion.result {
            EffectResult::Unit => "已复制到剪贴板",
            _ => "复制失败，请选中文字后手动复制",
        };
        self.changed = true;
    }

    #[component]
    #[rustfmt::skip]
    pub fn button(&mut self, ui: &mut Ui<'_>) {
        let count = self.entries.len();
        let label = if count == 0 { "错误记录".into() } else { format!("错误记录 ({count})") };
        if nova::button(label).ghost().height(26.).text_color(if count > 0 { Color::Danger } else { Color::Muted })
            .show(ui).clicked()
        {
            self.open = true;
            self.feedback = "";
            self.query.clear();
            ui.request_rebuild();
        }
    }

    #[component]
    #[rustfmt::skip]
    pub fn dialog(&mut self, ui: &mut Ui<'_>) {
        let mut close = false;
        let mut clear = false;
        let mut copy = None;
        let dialog = nova::dialog("错误记录", self.open).width(660.).padding(20.).show(ui, |ui| {
            row().width_full().align(Align::Center).gap(10.).show(ui, |ui| {
                TextRole::Title2.emphasized().text("错误记录").aria_heading(2).grow(1.).show(ui);
                TextRole::Caption.text(format!("仅保留本次运行的最近 {LIMIT} 条")).color(Color::Muted).show(ui);
            });
            if nova::field(text_input("筛选错误", &mut self.query)).placeholder("输入或粘贴关键词筛选").width_full().show(ui)
                .changed()
            {
                self.feedback = "";
            }
            let query = self.query.trim().to_lowercase();
            let matches = self.entries.iter().filter(|e| {
                query.is_empty()
                    || e.source.to_lowercase().contains(&query)
                    || e.detail.to_lowercase().contains(&query)
            }).collect::<Vec<_>>();
            let content_height = match self.entries.len() {
                0 => 64.,
                1 => 148.,
                2 => 244.,
                _ => 380.,
            };
            let height = (ui.viewport_size()[1] - 240.).clamp(64., content_height);
            scroll().width_full().height(height).key(&query).show(ui, |ui| {
                column().width_full().gap(10.).padding(2.).show(ui, |ui| {
                    if matches.is_empty() {
                        let message = if self.entries.is_empty() { "本次运行暂无错误" } else { "没有匹配的错误" };
                        TextRole::Body.text(message).color(Color::Muted).show(ui);
                    }
                    for entry in &matches {
                        column().key(entry.id).width_full().padding(12.).gap(6.).background(Color::Surface)
                            .radius(nova::RADIUS).show(ui, |ui| {
                                row().width_full().align(Align::Center).show(ui, |ui| {
                                    TextRole::Headline.text(entry.source).color(Color::Danger).grow(1.)
                                        .show(ui);
                                    if nova::button("复制").ghost().height(28.).show(ui).clicked() {
                                        copy = Some(entry.copy_text());
                                    }
                                });
                                TextRole::Body.text(&entry.detail).wrap(true).selectable(true).show(ui);
                            });
                    }
                });
            });
            row().width_full().align(Align::Center).gap(8.).show(ui, |ui| {
                if nova::button("清空记录").ghost().disabled(self.entries.is_empty()).show(ui).clicked() {
                    clear = true;
                }
                TextRole::Caption.text(self.feedback).color(Color::Muted).grow(1.).show(ui);
                let label = if query.is_empty() { "复制全部" } else { "复制筛选结果" };
                if nova::button(label).disabled(matches.is_empty()).show(ui).clicked() {
                    copy = Some(matches.iter().map(|entry| entry.copy_text()).collect::<Vec<_>>().join("\n\n"));
                }
                close = nova::button("关闭").primary().show(ui).clicked();
            });
        });
        if close || dialog.dismissed() {
            self.open = false;
            self.query.clear();
            ui.request_rebuild();
        } else if clear {
            self.entries.clear();
            self.query.clear();
            self.feedback = "";
            ui.request_rebuild();
        } else if let Some(text) = copy {
            self.copy(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plico_renderer::FrameSource;
    use plico_tree::{Size, TreeTester};

    #[test]
    fn copy_filter_clear_and_redact() {
        let mut app = Workspace::isolated_preview();
        app.providers =
            ProviderEditor::new(None, Some(zeroize::Zeroizing::new("secret-token".into())));
        app.record_error("翻译", "HTTP 401\nsecret-token");
        app.record_error("本地模型", "缺少词表");
        let mut ui = TreeTester::with_viewport(app, Size::new(1120., 720.));
        ui.click_button("错误记录 (2)");
        ui.click_button("复制全部");
        let request = ui.source.take_effect().unwrap();
        assert!(
            matches!(&request.payload, EffectPayload::ClipboardWrite { text }
            if text == "[本地模型] 缺少词表\n\n[翻译] HTTP 401\n[REDACTED]")
        );
        ui.source.complete_effect(request.reply(EffectResult::Unit));
        ui.source.poll_async();
        ui.frame();
        assert!(ui.find("已复制到剪贴板").is_some());
        ui.focus_input("筛选错误");
        ui.type_text("http");
        assert!(ui.find("缺少词表").is_none());
        ui.click_button("复制");
        let request = ui.source.take_effect().unwrap();
        assert!(
            matches!(&request.payload, EffectPayload::ClipboardWrite { text }
            if text == "[翻译] HTTP 401\n[REDACTED]")
        );
        ui.source
            .complete_effect(request.reply(EffectResult::Cancelled));
        ui.source.poll_async();
        ui.frame();
        assert!(ui.find("复制失败，请选中文字后手动复制").is_some());
        ui.click_button("清空记录");
        assert!(ui.find("本次运行暂无错误").is_some());
        ui.click_button("关闭");
        assert!(ui.find("筛选错误").is_none());
        assert!(ui.view().errors.entries.is_empty());
    }

    #[test]
    fn newest_errors_evict_the_oldest() {
        let mut log = ErrorLog::default();
        for i in 0..=LIMIT {
            log.push("测试", i.to_string());
        }
        assert_eq!(log.entries.len(), LIMIT);
        assert_eq!(log.entries.back().unwrap().detail, "1");
    }
}
