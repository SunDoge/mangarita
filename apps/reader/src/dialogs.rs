//! Window-owned file pickers. Only file I/O and inference run on the worker.
use super::*;
use plico_tree::dialogs::{
    DialogFilter, OpenDialogRequest, PickDirectoryRequest, SaveDialogRequest,
};

pub(super) enum Picker {
    OpenFile,
    OpenFolder,
    Models,
    Save(Project, String),
    Export(Page, f32),
}

pub(super) enum Reply {
    File(NativeDialog<Option<Vec<String>>>),
    Path(NativeDialog<Option<String>>),
}

fn filter(name: &str, extensions: &[&str]) -> DialogFilter {
    DialogFilter {
        name: name.into(),
        extensions: extensions.iter().map(|s| s.to_string()).collect(),
    }
}

impl Picker {
    fn title(&self) -> &'static str {
        match self {
            Self::OpenFile => "打开图片或工程",
            Self::OpenFolder => "打开漫画文件夹",
            Self::Models => "选择模型目录",
            Self::Save(..) => "保存工程",
            Self::Export(..) => "导出 PNG",
        }
    }

    fn show(&self, ui: &mut Ui<'_>) -> Reply {
        let title = Some(self.title().into());
        match self {
            Self::OpenFile => Reply::File(ui.open_files(OpenDialogRequest {
                title,
                filters: vec![filter(
                    "漫画图片或工程",
                    &["png", "jpg", "jpeg", "webp", "gif", "manga"],
                )],
                ..Default::default()
            })),
            Self::OpenFolder | Self::Models => {
                Reply::Path(ui.pick_directory(PickDirectoryRequest {
                    title,
                    ..Default::default()
                }))
            }
            Self::Save(_, name) => Reply::Path(ui.save_file(SaveDialogRequest {
                title,
                default_name: Some(name.clone()),
                filters: vec![filter("Mangarita 工程", &["manga"])],
                ..Default::default()
            })),
            Self::Export(..) => Reply::Path(ui.save_file(SaveDialogRequest {
                title,
                default_name: Some("translated.png".into()),
                filters: vec![filter("PNG", &["png"])],
                ..Default::default()
            })),
        }
    }
}

impl Foreground {
    pub fn show_picker(&mut self, ui: &mut Ui<'_>) {
        if let Self::Picking { picker, reply } = self {
            reply.get_or_insert_with(|| picker.show(ui));
        }
    }
}

impl Workspace {
    // Keyboard shortcuts and save-before-open completions can arrive outside Ui::show.
    pub(super) fn queue_picker(&mut self, picker: Picker) {
        self.message = picker.title().into();
        self.foreground = Foreground::Picking {
            picker,
            reply: None,
        };
    }

    pub(super) fn collect_picker(&mut self) {
        let Foreground::Picking {
            reply: Some(reply), ..
        } = &mut self.foreground
        else {
            return;
        };
        let result = match reply {
            Reply::File(dialog) => dialog
                .take()
                .map(|answer| answer.map(|paths| paths.and_then(|mut v| v.pop()))),
            Reply::Path(dialog) => dialog.take(),
        };
        let Some(result) = result else { return };
        let Foreground::Picking { picker, .. } = std::mem::take(&mut self.foreground) else {
            return;
        };
        let path = match result {
            Ok(Some(path)) => PathBuf::from(path),
            other => {
                self.document.cancel_io();
                self.message = match other {
                    Err(error) => {
                        self.record_error(picker.title(), &error.to_string());
                        format!("{}失败：{error}", picker.title())
                    }
                    _ => format!("已取消{}", picker.title()),
                };
                return;
            }
        };
        match picker {
            Picker::OpenFile | Picker::OpenFolder => self.start(Job::Open(path)),
            Picker::Models => {
                self.models.form.choose_folder(&path);
                self.models.error = None;
                self.message = "已选择模型目录，请加载并保存。".into();
            }
            Picker::Save(project, _) => self.start(Job::Save(project, path)),
            Picker::Export(page, size) => self.start(Job::Export(page, path, size)),
        }
    }
}
