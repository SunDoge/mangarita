//! The page rail retains only the visible window, prefetch margin and current page.
use super::*;
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};
const WINDOW_LIMIT: usize = 63;

#[derive(Default)]
pub(super) struct Thumbnails {
    pub images: HashMap<u64, ImageAsset>,
    pub window: Range<usize>,
    failed: HashSet<u64>,
}

impl Thumbnails {
    pub fn insert(&mut self, id: u64, bytes: &[u8]) {
        self.images.insert(id, ImageAsset::from_bytes(bytes));
    }

    pub fn receive(&mut self, id: u64, bytes: Option<Vec<u8>>) {
        match bytes {
            Some(bytes) => self.insert(id, &bytes),
            None => {
                self.failed.insert(id);
            }
        }
    }

    pub fn leave(&mut self, page: &Page, index: usize) {
        if !self.window.contains(&index) {
            self.images.remove(&page.id);
        }
    }

    fn request(&mut self, worker: &Worker, pages: &[Page], current: usize, rendered: Range<usize>) {
        if rendered.is_empty() {
            return;
        }
        let start = rendered.start.saturating_sub(4).min(pages.len());
        let end = rendered
            .end
            .saturating_add(4)
            .min(start.saturating_add(WINDOW_LIMIT))
            .min(pages.len());
        let window = start..end;
        if self.window == window {
            return;
        }
        let current = pages.get(current).map(|page| page.id);
        let visible = &pages[window.clone()];
        let keep = |id| Some(id) == current || visible.iter().any(|page| page.id == id);
        self.images.retain(|&id, _| keep(id));
        self.failed.retain(|&id| keep(id));
        self.window = window;
        worker.thumbnail_window_tagged(
            0,
            visible.iter().filter(|page| {
                !self.images.contains_key(&page.id) && !self.failed.contains(&page.id)
            }),
        );
    }
}

impl Workspace {
    pub(super) fn request_thumbnails(&mut self, rendered: Range<usize>) {
        self.thumbnails.request(
            &self.worker,
            &self.project.pages,
            self.editor.page,
            rendered,
        );
    }
}
