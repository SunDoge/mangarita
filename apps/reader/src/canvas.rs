//! A canvas owns the hosted widget, the original image and the optional text overlay.
use super::*;
use std::{cell::RefCell, rc::Rc};

pub(super) struct PageCanvas {
    pub state: ImageCanvasState,
    pub widget: Rc<RefCell<ImageCanvas>>,
    last_scale: f64,
    pub original: Option<(u64, Arc<RasterImage>)>,
    pub preview: Option<Arc<plico_renderer::Scene>>,
    pub warning: Option<String>,
    pub font_size: f64,
    pub pending_fill: bool,
}

impl Default for PageCanvas {
    fn default() -> Self {
        let state = ImageCanvasState::default();
        Self {
            widget: Rc::new(RefCell::new(ImageCanvas::new(state.clone()))),
            state,
            last_scale: 0.,
            original: None,
            preview: None,
            warning: None,
            font_size: 28.,
            pending_fill: false,
        }
    }
}

impl PageCanvas {
    pub fn set_page(&mut self, id: u64, image: Arc<RasterImage>) {
        self.preview = None;
        self.warning = None;
        self.original = Some((id, image.clone()));
        self.state.set_document(Some(image), vec![]);
    }

    pub fn reset_tool(&self, editing: bool, has_regions: bool) {
        self.state.set_tool(if !editing {
            CanvasTool::Pan
        } else if has_regions {
            CanvasTool::Select
        } else {
            CanvasTool::Draw
        });
    }

    pub fn scale_changed(&mut self) -> bool {
        let scale = self.state.scale();
        std::mem::replace(&mut self.last_scale, scale) != scale
    }

    pub fn restore_original(&mut self) {
        self.preview = None;
        self.warning = None;
        self.state.set_scene_overlay(None);
    }

    pub fn invalidate(&mut self) {
        if self.preview.is_some() {
            self.restore_original();
        }
    }
}

impl Workspace {
    pub(super) fn sync_regions(&self) {
        let regions = self
            .current()
            .filter(|_| self.editor.editing)
            .map_or_else(Vec::new, |p| {
                p.regions
                    .iter()
                    .map(|r| CanvasRegion {
                        id: r.id,
                        rect: r.rect.0.map(f64::from),
                    })
                    .collect()
            });
        self.canvas.state.set_regions(regions, self.editor.selected);
    }

    pub(super) fn canvas_events(&mut self) -> bool {
        let mut changed = false;
        while let Some(event) = self.canvas.state.take_event() {
            changed = true;
            match event {
                CanvasEvent::Selected(id) => self.select(id),
                CanvasEvent::Added(rect) => {
                    self.canvas.invalidate();
                    if let Some(page) = self.current()
                        && let Some(rect) =
                            Rect(rect.map(|n| n as f32)).clamped(page.width, page.height)
                    {
                        self.insert_manual_region(rect);
                    }
                }
                CanvasEvent::Edited(edit) => {
                    self.canvas.invalidate();
                    if let Some(page) = self.project.pages.get_mut(self.editor.page)
                        && let Some(r) = page.regions.iter_mut().find(|r| r.id == edit.id)
                    {
                        if let Some(rect) =
                            Rect(edit.rect.map(|n| n as f32)).clamped(page.width, page.height)
                            && r.rect != rect
                        {
                            r.edit_rect(rect);
                            self.document.changed();
                        }
                        self.select(Some(edit.id));
                        self.sync_regions();
                    }
                }
                CanvasEvent::Delete(id) => self.delete_region(id),
            }
        }
        changed
    }

    pub(super) fn start_preview(&mut self, page: Page) {
        self.start(Job::Preview(page, self.canvas.font_size as f32));
    }

    pub(super) fn apply_preview(
        &mut self,
        id: u64,
        regions: &[(u64, u64)],
        size: f32,
        scene: Arc<plico_renderer::Scene>,
        failures: &[manga_typeset::RegionFailure],
    ) -> bool {
        if self.current().is_none_or(|page| {
            page.id != id
                || page
                    .regions
                    .iter()
                    .map(|r| (r.id, r.revision))
                    .ne(regions.iter().copied())
        }) || size != self.canvas.font_size as f32
        {
            self.message = "内容或字号已变化，请重新回填译文。".into();
            self.errors.push("译文回填", self.message.clone());
            return false;
        }
        if !self.canvas.state.set_scene_overlay(Some(scene.clone())) {
            self.canvas.preview = None;
            self.canvas.warning = None;
            self.message = "画布图片尚未就绪，请重新回填译文。".into();
            self.errors.push("译文回填", self.message.clone());
            return false;
        }
        for failure in failures {
            self.record_error(
                "译文回填",
                &format!("区域 {}：{}", failure.id, failure.message),
            );
        }
        self.canvas.preview = Some(scene);
        self.canvas.warning = failures.first().map(|first| {
            format!(
                "已回填其他区域；{} 个区域失败：{}",
                failures.len(),
                first.message
            )
        });
        self.message = self
            .canvas
            .warning
            .clone()
            .unwrap_or_else(|| "译文已回填；白底覆盖原文，可切换原图核对并导出 PNG。".into());
        true
    }
}
