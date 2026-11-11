//! "Optimize the instructions" (`alpaa_engine::optimize`), as the terminal offers it in its
//! palette: what the conversation shown offers (asked of the host when it is shown and when the
//! palette opens), the work started in a conversation of its own, its files put back; what came
//! of it in the status line.

use alpaa_core::Pick;
use alpaa_engine::optimize::{Instructions, Refused, said};

use super::{Action, App, Entry};
use crate::port::Port;

impl<P: Port> App<P> {
    /// What the action offers in the conversation shown, as last asked.
    pub fn instructions(&self) -> Option<&Instructions> {
        let id = self.current.as_deref()?;
        self.instructions
            .as_ref()
            .filter(|(of, _)| of == id)
            .map(|(_, i)| i)
    }

    /// Asks the host what the action offers in the conversation shown (it comes back as
    /// `Msg::Instructions`).
    pub(super) fn look_instructions(&self) {
        if let Some(id) = &self.current {
            self.port.instructions(id);
        }
    }

    pub(super) fn instructions_came(&mut self, id: String, found: Instructions) {
        if self.current.as_deref() == Some(id.as_str()) {
            self.instructions = Some((id, found));
        }
    }

    /// The palette's actions for it: optimize on the agent offered first, put a work's files
    /// back.
    pub(super) fn optimize_actions(&self, out: &mut Vec<Action>) {
        let Some(i) = self.instructions() else {
            return;
        };
        // Without a coding agent too: the gesture says how to get one.
        if !i.files.is_empty() {
            out.push(Action::Optimize);
        }
        if i.kept {
            out.push(Action::OptimizeUndo);
        }
    }

    /// The other agents it may run on, found by their names once words are typed.
    pub(super) fn optimize_entries(&self, out: &mut Vec<Entry>) {
        let Some(i) = self.instructions().filter(|i| !i.files.is_empty()) else {
            return;
        };
        for a in i.agents.iter().skip(1) {
            out.push(Entry::Optimize(
                // Copied: the entry keeps the agent it starts.
                a.pick.clone(),
                said::optimize_with().replace("{agent}", &a.label),
            ));
        }
    }

    /// Starts the work on `pick` (None: the agent offered first).
    pub(super) fn optimize(&mut self, pick: Option<Pick>) {
        let Some(id) = self.current.clone() else {
            return;
        };
        self.port.optimize(&id, pick);
        // Owned: the status line's words, for this conversation.
        self.optimize_line = Some((id, said::optimize_starting().to_string()));
    }

    pub(super) fn optimize_undo(&mut self) {
        if let Some(id) = &self.current {
            self.port.optimize_undo(id);
        }
    }

    /// What came of a work asked from conversation `id`: its own conversation shown, or why not.
    pub(super) fn optimized(&mut self, id: String, started: Result<String, Refused>) {
        self.optimize_line = None;
        match started {
            // Shown only if the user is still where the gesture was made.
            Ok(new) if self.current.as_deref() == Some(id.as_str()) => self.select(&new),
            Ok(_) => {}
            Err(r) => self.optimize_line = said::refused(&r).map(|line| (id, line)),
        }
    }

    /// What came of the files of work `id` put back.
    pub(super) fn optimize_undone(
        &mut self,
        id: String,
        done: Result<alpaa_engine::optimize::Undone, Refused>,
    ) {
        self.optimize_line = match done {
            Ok(u) => Some((id, said::undone(&u))),
            Err(r) => said::refused(&r).map(|line| (id, line)),
        };
        // Asked again: what it keeps changed with the swap.
        self.look_instructions();
    }

    /// The quiet line where the action offers itself in the conversation shown, until its
    /// palette was opened there (`said::offer`).
    pub fn optimize_offer(&self) -> Option<String> {
        let id = self.current.as_deref()?;
        if self.offer_seen.contains(id) {
            return None;
        }
        said::offer(self.instructions()?, "Ctrl+K")
    }

    /// The status line's words for the action, in the conversation shown.
    pub fn optimize_line(&self) -> Option<&str> {
        let (of, line) = self.optimize_line.as_ref()?;
        (self.current.as_deref() == Some(of.as_str())).then_some(line.as_str())
    }
}
