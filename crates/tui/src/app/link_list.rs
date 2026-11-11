//! The links the thread shows, opened from the keyboard: the palette offers them where the
//! thread shows any; one opens at once, several are listed in a dialog (arrows, Enter).

use std::sync::Arc;

use super::{App, Overlay};
use crate::port::Port;

/// The links shown when the dialog opened, in their order on screen, each once.
pub struct LinkList {
    pub urls: Vec<Arc<str>>,
    pub sel: usize,
}

impl LinkList {
    pub fn step(&mut self, by: isize) {
        let last = self.urls.len().saturating_sub(1) as isize;
        self.sel = (self.sel as isize + by).clamp(0, last) as usize;
    }
}

impl<P: Port> App<P> {
    /// The thread's links on screen, each once, in their order on screen (top to bottom, left
    /// to right).
    fn links_shown(&self) -> Vec<Arc<str>> {
        // Borrowed: the places, sorted here, a handful.
        let mut spots: Vec<_> = self.areas.thread_links.iter().collect();
        spots.sort_by_key(|(r, _)| (r.y, r.x));
        // Owned: shared targets, a handful; the first place of each kept.
        let mut out: Vec<Arc<str>> = Vec::new();
        for (_, url) in spots {
            if !out.iter().any(|u| u == url) {
                out.push(Arc::clone(url));
            }
        }
        out
    }

    /// The palette's "Open a link": the only one opens; several are listed.
    pub(super) fn open_links(&mut self) {
        let urls = self.links_shown();
        match urls.as_slice() {
            [] => self.overlay = None,
            [one] => {
                self.overlay = None;
                self.port.open_link(one);
            }
            _ => self.overlay = Some(Overlay::Links(LinkList { urls, sel: 0 })),
        }
    }
}
