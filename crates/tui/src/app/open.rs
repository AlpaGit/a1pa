//! Which conversation shows: one opened from the list or a search hit (what it needs loads,
//! `window`), a new one, the older messages of the one shown.

use std::time::Instant;

use alpaa_core::Pick;

use super::{App, Asked, Focus, Overlay, PAGE, Thread};
use crate::composer::Composer;
use crate::port::Port;

impl<P: Port> App<P> {
    /// Shows a conversation, opening it.
    pub fn select(&mut self, id: &str) {
        self.remember_branch(id);
        // Shown: what ended there unseen is seen.
        self.seen.clear(id);
        if self.current.as_deref() == Some(id) {
            return;
        }
        self.save_drafts();
        // A turn kept whole for the reader folds once its conversation shows again.
        self.fold_whole = None;
        // Another conversation: its card, if any, waits its moment, and no answer carries over;
        // a selection was of the thread left.
        self.choice = 0;
        self.selection = None;
        // The side question was beside the conversation left: it closes (kept in the engine);
        // a fresh start's dialog too, its brief stopped.
        if matches!(self.overlay, Some(Overlay::Side(_))) {
            self.overlay = None;
        }
        self.leave_fresh();
        self.current = Some(id.to_string());
        self.threads.entry(id.to_string()).or_default();
        self.port.open(id);
        // What "Optimize the instructions" offers there, and its folders' TEMP markers.
        self.look_instructions();
        self.look_unfinished();
        self.note_card(Instant::now());
        if !self.drafts.contains_key(id) {
            let draft = self.meta(id).map(|m| m.draft.clone()).unwrap_or_default();
            self.drafts.insert(id.to_string(), Composer::with(&draft));
            self.saved.insert(id.to_string(), draft);
        }
        // A child of a track, in no row of its own: the row of the conversation it comes from.
        // Owned: the id outlives the list's borrow.
        let row = alpaa_engine::subchats::track::Tracks::new(&self.list)
            .top(id)
            .to_string();
        if let Some(k) = self.list_row_of(&row) {
            self.list_sel = k;
        }
    }

    /// A new conversation, shown (nothing if no engine answered: its host was changing).
    pub fn new_conversation(&mut self) {
        // In the folders of the conversation shown, as everywhere: in its project. Copied: the
        // new conversation owns them (a path or two).
        let folders = self
            .current
            .as_ref()
            .and_then(|id| self.meta(id))
            .map(|m| m.folders.clone())
            .unwrap_or_default();
        self.new_in(folders);
    }

    /// A new conversation tied to `folders` (none: none), shown, the composer's.
    pub fn new_in(&mut self, folders: Vec<std::path::PathBuf>) {
        let Some(meta) = self.port.create_in(folders) else {
            return;
        };
        let id = meta.id.clone();
        if !self.list.iter().any(|m| m.id == id) {
            self.list.insert(0, meta);
        }
        self.threads.insert(
            id.clone(),
            Thread {
                count: Some(0),
                history: true,
                ..Thread::default()
            },
        );
        self.select(&id);
        self.focus = Focus::Composer;
    }

    pub fn choose(&mut self, pick: Pick) {
        if let Some(id) = &self.current {
            self.port.set_pick(id, pick);
        }
    }

    /// Opens a conversation on one of its messages (a search hit, "Go to a message"): what it
    /// needs loads (`load_around`); not opened yet, its opening does.
    pub fn reveal(&mut self, id: &str, index: u64) {
        self.select(id);
        // The view goes to the message: a selection was of the lines left.
        self.selection = None;
        let Some(t) = self.threads.get_mut(id) else {
            return;
        };
        t.reveal = Some(index);
        if t.history {
            self.load_around(id, index);
        }
    }

    /// Loads the page of messages before the first one loaded (the reader came near the top).
    pub fn load_older(&mut self) {
        // Nothing comes above a selection being made.
        if self.selection.is_some_and(|s| s.held) {
            return;
        }
        let Some(id) = self.current.clone() else {
            return;
        };
        let Some(t) = self.threads.get_mut(&id) else {
            return;
        };
        if t.loaded_from == 0 || t.loading_older || t.roots.is_empty() || t.asked.is_some() {
            return;
        }
        t.loading_older = true;
        let to = t.loaded_from;
        let from = to.saturating_sub(PAGE);
        // Under a window, only the page asked is taken in.
        if t.detached() {
            t.asked = Some(Asked {
                from,
                to,
                replaces: None,
            });
        }
        self.port.load(&id, from, to);
    }
}
