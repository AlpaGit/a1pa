//! A fork of the conversation shown (`alpaa_engine::fork`): asked of the host off the screen's
//! thread, opened once made, with Ctrl+Z to take it back a moment.

use alpaa_engine::conversations::Meta;

use super::App;
use super::list::Undo;
use crate::port::Port;

impl<P: Port> App<P> {
    /// Whether the conversation shown can be forked: it holds something and is no room.
    pub(super) fn forkable(&self) -> bool {
        self.current
            .as_deref()
            .and_then(|id| self.meta(id))
            .is_some_and(|m| alpaa_engine::fork::offered(m, None))
    }

    /// The conversation shown forked as it stands.
    pub(super) fn fork_shown(&mut self) {
        if !self.forkable() {
            return;
        }
        if let Some(id) = self.current.as_deref() {
            self.port.fork(id, None);
        }
    }

    /// The host made fork `made` of `from` (None: it could not): opened, offered back.
    pub(super) fn forked(&mut self, from: String, made: Option<Box<Meta>>) {
        let Some(meta) = made else {
            self.said_line = Some(alpaa_engine::fork::said::fork_failed().into());
            return;
        };
        let meta = *meta;
        // The id is needed after the meta moves into the terminal's list.
        let id = meta.id.clone();
        if let Some(old) = self.list.iter_mut().find(|old| old.id == id) {
            *old = meta;
        } else {
            self.list.insert(0, meta);
        }
        self.select(&id);
        self.undo = Some((Undo::Fork { id, from }, self.now));
    }

    /// Ctrl+Z on a fork: it goes to the trash (restorable there), its original shown again.
    pub(super) fn trash_fork(&mut self, id: &str, from: &str) {
        self.port.trash(id);
        if let Some(m) = self.list.iter_mut().find(|m| m.id == id) {
            // Shown at once; the engine's list follows.
            m.trashed = Some(self.now_ms);
        }
        if self.current.as_deref() == Some(id) {
            self.select(from);
        }
    }
}
