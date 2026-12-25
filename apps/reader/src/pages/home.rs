use super::*;

const ROOFTOP: plico::SvgAsset = plico::SvgAsset::new(include_str!("../rooftop.svg"));

impl Workspace {
    #[component]
    #[rustfmt::skip]
    pub(crate) fn home_page(&mut self, ui: &mut Ui<'_>, height: f32) {
        let wide = ui.viewport_size()[0] >= 940.;
        page_body(ui, height, 1024., |ui| {
            nova::card().padding(24.).gap(20.).show(ui, |ui| {
                row().width_full().align(Align::Center).gap(16.).show(ui, |ui| {
                    column().width(0.).min_width(0.).grow(1.).gap(24.).show(ui, |ui| {
                        column().gap(8.).show(ui, |ui| {
                            TextRole::LargeTitle.emphasized().text("漫画翻译工作台").show(ui);
                            TextRole::Body.text("在本机识别文字，逐框校对、翻译并回填。").color(Color::Muted).show(ui);
                        });
                        column().gap(10.).show(ui, |ui| {
                            self.open_actions(ui);
                            TextRole::Caption.text("支持 PNG、JPEG、WebP、GIF 和 .manga 工程").color(Color::Muted)
                                .show(ui);
                        });
                    });
                    if wide {
                        svg(&ROOFTOP).size(400., 208.).show(ui);
                    }
                });
                divider().show(ui);
                self.open_by_path(ui);
            });
            if let Some(page) = self.current() {
                let path = self.project_path.as_ref().unwrap_or(&page.path);
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let resume = row().align(Align::Center).gap(12.).show(ui, |ui| {
                    TextRole::Headline.text("当前工程").show(ui);
                    fmt!("{name}  ·  第 {} 页", self.page + 1).grow(1.).ellipsis(true).show(ui);
                    nova::button("继续当前工作台").icon(&icons::BOOK_OPEN).show(ui).clicked()
                }).inner;
                if resume {
                    self.router.go(Screen::Reader);
                }
            }
            self.home_recent(ui);
        });
    }

    #[component]
    #[rustfmt::skip]
    fn open_actions(&mut self, ui: &mut Ui<'_>) {
        row().gap(8.).wrap(true).show(ui, |ui| {
            if nova::button("打开图片或工程").icon(&icons::PLUS).primary().disabled(self.busy).show(ui).clicked() {
                self.pick_open(false);
            }
            if nova::button("打开文件夹").icon(&icons::FOLDER).disabled(self.busy).show(ui).clicked() {
                self.pick_open(true);
            }
        });
    }

    #[component]
    #[rustfmt::skip]
    fn open_by_path(&mut self, ui: &mut Ui<'_>) {
        row().width_full().gap(12.).align(Align::Center).show(ui, |ui| {
            TextRole::Label.text("本地路径").show(ui);
            let submitted = nova::field(text_input("文件或文件夹路径", &mut self.open_path))
                .placeholder("粘贴文件或文件夹路径，按 Enter 打开").width(0.).grow(1.).min_width(0.).show(ui).submitted();
            let available = !self.busy && !self.open_path.trim().is_empty();
            let clicked = nova::button("打开路径").disabled(!available).show(ui).clicked();
            if available && (clicked || submitted) {
                self.open(PathBuf::from(self.open_path.trim()));
            }
        });
        if let Some(error) = &self.open_error {
            TextRole::Body.text(error.as_str()).color(Color::Danger).show(ui);
        }
    }

    #[component]
    #[rustfmt::skip]
    fn home_recent(&mut self, ui: &mut Ui<'_>) {
        row().width_full().height(nova::CONTROL).align(Align::Center).justify(Justify::SpaceBetween).show(ui, |ui| {
            TextRole::Title3.emphasized().text("最近打开").show(ui);
            if !self.history.entries.is_empty()
                && nova::button("清除记录").ghost().disabled(self.busy).show(ui).clicked()
            {
                self.history.entries.clear();
                if let Some(paths) = &self.paths {
                    self.worker.service(Job::SaveHistory {
                        path: paths.data.join("history.json"),
                        history: self.history.clone(),
                    });
                }
            }
        });
        if self.history.entries.is_empty() {
            nova::card().height(128.).gap(10.).align(Align::Center).justify(Justify::Center).show(ui, |ui| {
                icon(&icons::FOLDER).size(24., 24.).color(Color::Muted).show(ui);
                TextRole::Body.text("打开漫画后，可在这里继续上次的校对。").color(Color::Muted).show(ui);
            });
            return;
        }
        let mut open = None;
        nova::card().padding(6.).gap(2.).show(ui, |ui| {
            for recent in &self.history.entries {
                let name = recent.path.file_name().unwrap_or(recent.path.as_os_str()).to_string_lossy();
                let (glyph, kind) = match recent.kind {
                    settings::RecentKind::Folder => (&icons::FOLDER, "文件夹"),
                    settings::RecentKind::Image => (&icons::FILE_IMAGE, "图片"),
                    settings::RecentKind::Project => (&icons::SAVE, "工程"),
                };
                if nova::button(recent.path.to_string_lossy()).key(&recent.path).ghost().width_full().height(60.)
                    .padding_x(12.).gap(12.).align(Align::Center).hover_background(Color::ControlHover)
                    .disabled(self.busy).show_children(ui, |ui| {
                        icon(glyph).size(18., 18.).color(Color::Accent).show(ui);
                        column().width(0.).min_width(0.).grow(1.).gap(2.).show(ui, |ui| {
                            TextRole::Label.text(name.as_ref()).ellipsis(true).show(ui);
                            TextRole::Caption.text(recent.path.to_string_lossy()).color(Color::Muted).ellipsis(true)
                                .show(ui);
                        });
                        TextRole::Caption.text(kind).color(Color::Muted).show(ui);
                        icon(&icons::CHEVRON_RIGHT).size(16., 16.).color(Color::Muted).show(ui);
                    }).response.clicked()
                {
                    open = Some(recent.path.clone());
                }
            }
        });
        if let Some(path) = open {
            self.open(path);
        }
    }

    #[component]
    #[rustfmt::skip]
    pub(crate) fn empty_reader(&mut self, ui: &mut Ui<'_>, height: f32) {
        column().width_full().height(height).gap(16.).align(Align::Center).justify(Justify::Center).show(ui, |ui| {
            svg(&ROOFTOP).size(300., 156.).show(ui);
            TextRole::Title1.emphasized().text("尚未打开漫画").show(ui);
            TextRole::Body.text("选择一张图片或一个文件夹，开始框选与翻译。").color(Color::Muted).show(ui);
            self.open_actions(ui);
        });
    }
}
