//! "Work in a copy" (`alpaa_engine::copies`), as the terminal offers it in its palette and by
//! `/copy`: the conversation shown moves to a git working copy of its repository, made on the
//! host; the status line says it being made, made, its setup's failures or held setup, or why it
//! could not be. A held setup runs from the palette ("Prepare").

use alpaa_engine::copies::{CopyFrom, said};

use super::App;
use crate::port::Port;

impl<P: Port> App<P> {
    /// Whether it is offered for the conversation shown: tied to a folder, no copy yet, and
    /// nothing said in it yet.
    pub(super) fn copy_offered(&self) -> bool {
        let Some(id) = self.current.as_deref() else {
            return false;
        };
        // Being made: offered no more.
        if self
            .copy_line
            .as_ref()
            .is_some_and(|(of, line)| of == id && line == said::making())
        {
            return false;
        }
        let empty = self
            .threads
            .get(id)
            .is_none_or(|t| t.count.unwrap_or(0) == 0);
        empty
            && self
                .meta(id)
                .is_some_and(|m| m.in_copy().is_none() && !m.folders.is_empty())
    }

    pub(super) fn work_in_copy(&mut self, from: CopyFrom) {
        // Copied: the id names the conversation in the line and the call, past this borrow.
        let Some(id) = self.current.clone() else {
            return;
        };
        self.port.work_in_copy(&id, from);
        // Owned: the status line's words, for this conversation.
        self.copy_line = Some((id, said::making().to_string()));
    }

    /// Whether the shown conversation's copy holds its setup for the user's word.
    pub fn copy_held(&self) -> bool {
        let Some(id) = self.current.as_deref() else {
            return false;
        };
        let running = self
            .copy_line
            .as_ref()
            .is_some_and(|(of, line)| of == id && line == said::preparing());
        !running
            && self
                .meta(id)
                .and_then(|m| m.in_copy())
                .is_some_and(|c| c.held)
    }

    pub(super) fn prepare_copy(&mut self) {
        // Copied: as above.
        let Some(id) = self.current.clone().filter(|_| self.copy_held()) else {
            return;
        };
        self.port.prepare_copy(&id);
        // Owned: as above.
        self.copy_line = Some((id, said::preparing().to_string()));
    }

    /// What came of it in conversation `id`, in the status line's words.
    pub(super) fn copy_made(&mut self, id: String, line: String) {
        self.copy_line = Some((id, line));
    }

    /// A copy's work nobody asked for (Undo, the start) came to `aside`: said in the status line
    /// of the one of conversations `ids` shown, else of the first while the line says nothing
    /// (one line kept: what another conversation's copy says never takes its place).
    pub(super) fn copy_aside(&mut self, ids: &[String], aside: &alpaa_engine::copies::Aside) {
        let shown = ids
            .iter()
            .find(|id| self.current.as_deref() == Some(id.as_str()))
            .or(ids.first().filter(|_| self.copy_line.is_none()));
        if let Some(id) = shown {
            // Owned: the line keeps its conversation's id.
            self.copy_line = Some((id.clone(), said::aside_line(aside)));
        }
    }

    /// The status line's words for it, in the conversation shown; a held setup says so first
    /// (Prepare is in the palette), over the line that named its branch.
    pub fn copy_line(&self) -> Option<&str> {
        if self.copy_held() {
            return Some(said::held());
        }
        let line = self
            .copy_line
            .as_ref()
            .filter(|(of, _)| self.current.as_deref() == Some(of.as_str()))
            .map(|(_, line)| line.as_str());
        // Made, its setup running (the meta shows the copy before the setup ends).
        let made = self
            .current
            .as_deref()
            .and_then(|id| self.meta(id))
            .is_some_and(|m| m.in_copy().is_some());
        match line {
            Some(l) if made && l == said::making() => Some(said::preparing()),
            other => other,
        }
    }
}
