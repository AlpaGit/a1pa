//! What is left to do in the folders of the conversation shown (`alpaa_engine::unfinished`):
//! their TEMP markers as the host told them, in a dialog from the palette (arrows, Enter opens
//! the marker in the editor its project goes by, C copies its place); looked at again when a
//! conversation shows and when the terminal comes back to the front.

use std::path::PathBuf;

use alpaa_engine::unfinished::Mark;

use super::{App, Overlay};
use crate::port::Port;

/// The markers listed when the dialog opened, each with its folder; `named`: the conversation
/// has several folders, each row names its own.
pub struct UnfinishedList {
    pub rows: Vec<(PathBuf, Mark)>,
    pub more: usize,
    pub named: bool,
    pub sel: usize,
}

impl UnfinishedList {
    pub fn step(&mut self, by: isize) {
        let last = self.rows.len().saturating_sub(1) as isize;
        self.sel = (self.sel as isize + by).clamp(0, last) as usize;
    }

    /// The place of the row highlighted, as copied: its path on the machine and its line, which
    /// opens it from anywhere.
    pub fn place(&self) -> Option<String> {
        self.rows.get(self.sel).map(|(f, m)| m.path_place(f))
    }
}

impl<P: Port> App<P> {
    /// How many markers the folders of the conversation shown hold.
    pub(super) fn unfinished_count(&self) -> usize {
        let Some(m) = self.current.as_deref().and_then(|id| self.meta(id)) else {
            return 0;
        };
        m.folders
            .iter()
            .filter_map(|f| self.unfinished.get(f))
            .map(|ms| ms.count())
            .sum()
    }

    /// The palette's "Left to do": the dialog, on the conversation shown's markers.
    pub(super) fn open_unfinished(&mut self) {
        let Some(m) = self.current.as_deref().and_then(|id| self.meta(id)) else {
            return;
        };
        // Copied: the dialog keeps the markers it lists, a few, while it is open.
        let mut rows = Vec::new();
        let mut more = 0usize;
        for f in &m.folders {
            if let Some(ms) = self.unfinished.get(f) {
                rows.extend(ms.marks.iter().map(|mark| (f.clone(), mark.clone())));
                more += ms.more as usize;
            }
        }
        let named = m.folders.len() > 1;
        if rows.is_empty() {
            return;
        }
        self.overlay = Some(Overlay::Unfinished(UnfinishedList {
            rows,
            more,
            named,
            sel: 0,
        }));
    }

    /// The row highlighted opened at its line in the editor its project goes by; what did not
    /// open is said on the status line.
    pub(super) fn open_unfinished_row(&mut self, folder: PathBuf, mark: &Mark) {
        // Owned: the host opens it with its own paths.
        let key = self.projects.of(&folder).to_path_buf();
        self.port
            .open_at(folder.join(&mark.file), mark.line, Some(key));
    }

    /// The folders of the conversation shown looked at again (the host leaves alone one it
    /// looked at within the last seconds).
    pub(super) fn look_unfinished(&self) {
        if let Some(id) = self.current.as_deref() {
            self.port.look_unfinished(id);
        }
    }
}
