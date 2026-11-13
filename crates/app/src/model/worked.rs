//! The folders the user last worked in with a CLI, offered on the empty state of a conversation
//! without a folder (`alpaa_engine::import::worked`): the engine reads them once for every front
//! end, asked again when the first frame is on its way and when the window comes back (at most
//! once a minute), and tells them (`EngineEvent::Worked`).

use std::path::PathBuf;

use gpui::Context;

use super::Model;

impl Model {
    /// Asks the engine to read the folders worked in again; they come back as an event.
    pub fn look_for_worked(&mut self) {
        self.engine.look_for_worked();
    }

    /// The folders the engine read: the empty state redraws only when they change.
    pub(super) fn worked(&mut self, found: Vec<PathBuf>, cx: &mut Context<Model>) {
        // The same folders in another order keep the order shown: nothing moves under the
        // pointer of a user coming back to the window (AGENTS.md §3.5).
        let same =
            self.worked_in.len() == found.len() && found.iter().all(|f| self.worked_in.contains(f));
        if !same {
            self.worked_in = found;
            cx.notify();
        }
    }
}
