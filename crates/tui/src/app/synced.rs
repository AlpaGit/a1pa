//! The sync with no gesture of a conversation's repository (`alpaa_engine::git_sync`), as the
//! terminal says it: its line in the status line of the conversation shown, until a send. The
//! terminal has no git panel: the window holds the rest (its detail, Undo).

use alpaa_engine::git_sync::{SyncSaid, said};

use super::App;
use crate::port::Port;

impl<P: Port> App<P> {
    /// A sync came to `said` for conversations `ids`: said in the status line of the one shown,
    /// else of the first while the line says nothing of another (one line kept). A plain push
    /// says nothing, and takes a line said before for them away.
    pub(super) fn synced(&mut self, ids: Vec<String>, said: SyncSaid) {
        if !said.worth_a_line() {
            if self
                .sync_line
                .as_ref()
                .is_some_and(|(of, _)| ids.contains(of))
            {
                self.sync_line = None;
            }
            return;
        }
        // The one shown, else the one whose line is kept (its line made new), else the first
        // while no line is kept.
        let kept = self.sync_line.as_ref().map(|(of, _)| of.as_str());
        let shown = ids
            .iter()
            .position(|id| self.current.as_deref() == Some(id.as_str()))
            .or_else(|| ids.iter().position(|id| kept == Some(id.as_str())))
            .or((self.sync_line.is_none() && !ids.is_empty()).then_some(0));
        if let Some(at) = shown {
            // Owned: the line keeps its conversation's id, moved out of the event.
            let id = ids.into_iter().nth(at);
            self.sync_line = id.map(|id| (id, said));
        }
    }

    /// The project of the conversation shown's first folder, by its key (None: no folder, or
    /// none where the sync acts: a working copy of a1pa's, a folder in no repository of its own).
    fn sync_project(&self) -> Option<std::path::PathBuf> {
        let m = self.current.as_deref().and_then(|id| self.meta(id))?;
        let folder = m.folders.first()?;
        if m.in_copy().is_some() || !alpaa_engine::git_sync::in_own_repo(folder) {
            return None;
        }
        // Owned: the key outlives the list's borrow.
        Some(self.projects.of(folder).to_path_buf())
    }

    /// Whether the sync after each commit is on in the project of the conversation shown (None:
    /// it has no folder).
    pub(super) fn sync_on(&self) -> Option<bool> {
        let key = self.sync_project()?;
        Some(!self.projects.state(&key).sync_off)
    }

    /// Turns the sync after each commit on or off in the project of the conversation shown.
    pub(super) fn set_sync(&mut self, on: bool) {
        let Some(key) = self.sync_project() else {
            return;
        };
        let state = alpaa_engine::projects::ProjectState {
            sync_off: !on,
            ..self.projects.state(&key)
        };
        self.set_project(key, state);
    }

    /// The status line's words for it, in the conversation shown.
    pub fn sync_line(&self) -> Option<String> {
        self.sync_line
            .as_ref()
            .filter(|(of, _)| self.current.as_deref() == Some(of.as_str()))
            .map(|(_, s)| said::line(s))
    }
}
