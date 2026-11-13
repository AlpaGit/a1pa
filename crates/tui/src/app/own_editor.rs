//! A long draft written in the user's own editor (Alt+E, the palette): asked here, run by the
//! screen's loop, which holds the terminal (`crate::own_editor`).

use super::App;
use crate::own_editor::{Ask, Back, Miss};
use crate::port::Port;

impl<P: Port> App<P> {
    /// Asks for the draft of the conversation shown to be written in the user's editor (the
    /// screen's loop lends it the terminal); with a file still open there for it, its text is
    /// taken instead.
    pub(super) fn write_outside(&mut self) {
        // Copied: the ask names the conversation past this borrow.
        let Some(id) = self.current.clone() else {
            return;
        };
        self.said_line = None;
        self.outside = Some(match &self.outside_open {
            // Copied: the path goes with the ask; the open file stays known until its text came.
            Some((of, at)) if *of == id => Ask::Take(id, at.clone()),
            _ => Ask::Edit(id),
        });
    }

    /// The draft of conversation `id` as it stands, read right before the editor opens (what was
    /// typed after Alt+E goes too). Allocated: the text, for the file.
    pub fn draft_of(&self, id: &str) -> String {
        self.drafts
            .get(id)
            .map(|c| c.text.clone())
            .unwrap_or_default()
    }

    /// What the editor left for conversation `id`: its draft from now on (what it held goes to
    /// the history, Ctrl+R: replaced, never lost); a file open there, taken on the next Alt+E;
    /// or why nothing came, under the composer, the draft as it was.
    pub fn wrote_outside(&mut self, id: String, back: Result<Back, Miss>) {
        let open = matches!(back, Ok(Back::Open(_)));
        if !open && self.outside_open.as_ref().is_some_and(|(of, _)| *of == id) {
            self.outside_open = None;
        }
        match back {
            Ok(Back::Text { text, failed }) => {
                let c = self.drafts.entry(id.clone()).or_default();
                if c.text != text {
                    let before = c.take();
                    c.replace(&text);
                    if !before.trim().is_empty() {
                        self.port.keep_cleared(before);
                    }
                    self.typed(&id);
                }
                if failed {
                    self.said_line = Some(crate::texts::own_editor_failed_wrote().into());
                }
            }
            Ok(Back::Open(at)) => {
                self.outside_open = Some((id, at));
                self.said_line = Some(crate::texts::own_editor_open().into());
            }
            Err(miss) => self.said_line = Some(miss.said().into()),
        }
    }
}
