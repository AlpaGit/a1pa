//! The panes side by side (`alpaa_engine::panes`), as the window holds them: each shows its
//! conversation, the active one is "the conversation shown" for all the rest (`Model::current`),
//! and the layout is kept for the next run.

use alpaa_engine::panes::{Closed, Edge};
use gpui::Context;

use super::{Change, Model};

impl Model {
    /// The panes changed: `current` follows the active one, the layout is kept, the views told.
    pub(super) fn panes_changed(&mut self, cx: &mut Context<Model>) {
        // Copied: `current` is the active pane's conversation, read everywhere.
        self.current = self.panes.current().cloned();
        self.engine.keep_panes(self.panes.layout());
        // What "Optimize the instructions" offers there, looked at again; its project's scripts
        // too, for the palette (a few seconds apart at most for the same conversation).
        self.look_instructions(cx);
        self.look_for_scripts(false, cx);
        // Its folders' TEMP markers, looked at again (the engine leaves a folder alone a few
        // seconds after its last look).
        self.look_unfinished(self.current.as_deref());
        cx.emit(Change::Panes);
        cx.notify();
    }

    /// The conversation of the pane `key`: what its thread and its composer show.
    pub fn pane_conv(&self, key: u64) -> Option<&String> {
        self.panes.conv(key)
    }

    /// Whether a pane shows conversation `id`.
    pub fn shown(&self, id: &str) -> bool {
        self.panes.holds(id)
    }

    /// The conversations the panes show, opened at the start (the panes the last run left).
    pub fn open_panes(&mut self, cx: &mut Context<Model>) {
        // Owned: opening borrows the model mutably.
        let convs: Vec<String> = self.panes.convs().map(str::to_string).collect();
        for id in &convs {
            self.opened(id, false, cx);
        }
        self.panes_changed(cx);
    }

    /// Conversation `id` opened beside those shown (dragged to `edge` of their area), where the
    /// user types next; already open, its pane is; a fifth takes the active pane's place.
    pub fn open_beside(&mut self, id: &str, edge: Option<Edge>, cx: &mut Context<Model>) {
        // Owned: the pane keeps it.
        self.panes.open(id.to_string(), edge);
        self.opened(id, true, cx);
        self.panes_changed(cx);
    }

    /// Conversation `id` in the pane at `k` (dropped on it), where the user types next.
    pub fn put_in_pane(&mut self, k: usize, id: &str, cx: &mut Context<Model>) {
        // Owned: the pane keeps it.
        self.panes.put(k, id.to_string());
        self.opened(id, true, cx);
        self.panes_changed(cx);
    }

    /// The pane at `k` is where the user types now: its conversation is the one shown.
    pub fn activate_pane(&mut self, k: usize, cx: &mut Context<Model>) {
        if !self.panes.activate(k) {
            return;
        }
        self.panes_changed(cx);
        // Copied: the event names the conversation.
        if let Some(id) = self.current.clone() {
            // Looked at now: what ended there unseen is seen, a card waiting there counts its
            // 1.5 s from here. The views that follow the one shown (the git panel, the list's
            // mark) are told it is another.
            self.seen.looked(&id);
            if let Some(t) = self.threads.get_mut(&id) {
                t.asks.shown();
            }
            cx.emit(Change::Thread(id));
        }
        cx.emit(Change::List);
    }

    /// The pane `key` is where the user acts: made the active one if it was not, so that what
    /// acts on "the conversation shown" acts on its conversation.
    pub fn activate_key(&mut self, key: u64, cx: &mut Context<Model>) {
        if let Some(k) = self.panes.index_of(key) {
            self.activate_pane(k, cx);
        }
    }

    /// The pane at `k` closes (never the last one): what brings it back.
    pub fn close_pane(&mut self, k: usize, cx: &mut Context<Model>) -> Option<Closed> {
        let closed = self.panes.close(k)?;
        self.panes_changed(cx);
        cx.emit(Change::List);
        Some(closed)
    }

    /// A pane closed comes back where it was (or beside, if the panes changed meanwhile).
    pub fn reopen_pane(&mut self, closed: Closed, cx: &mut Context<Model>) {
        // Copied: the pane takes the conversation in.
        let id = closed.conv.clone();
        self.panes.reopen(closed);
        self.opened(&id, false, cx);
        self.panes_changed(cx);
    }

    /// Conversations `ids` went (to the trash): their panes close, and the last one left
    /// shows `next` if it is left without a conversation. The panes closed, to bring back with
    /// the conversations.
    pub fn went(
        &mut self,
        ids: &[String],
        next: Option<&str>,
        cx: &mut Context<Model>,
    ) -> Vec<Closed> {
        if !ids.iter().any(|id| self.panes.holds(id)) {
            return Vec::new();
        }
        // Allocated: the panes closed, a few at most, kept by the notice's Undo.
        let closed: Vec<Closed> = ids.iter().filter_map(|id| self.panes.forget(id)).collect();
        self.panes_changed(cx);
        match next {
            Some(n) if self.current.is_none() => self.show_in_pane(n, false, cx),
            _ => cx.emit(Change::List),
        }
        closed
    }

    /// Three panes: the one alone on its row goes to the other row (the palette).
    pub fn flip_row(&mut self, cx: &mut Context<Model>) {
        if self.panes.flip_row() {
            self.panes_changed(cx);
        }
    }

    /// Whether the panes show as tabs (too small side by side): only the active one is drawn,
    /// and looked at.
    pub fn set_tabs(&mut self, tabs: bool) {
        if self.tabs != tabs {
            self.tabs = tabs;
            let looking = self.looking;
            // A mark that goes as the panes become tabs waits for the next change of the list:
            // the active pane, the one looked at, kept its own.
            let _ = self.set_looking(looking);
        }
    }

    /// Whether conversation `id` is drawn in a pane now (the active one only, as tabs).
    pub fn drawn(&self, id: &str) -> bool {
        if self.tabs {
            self.current.as_deref() == Some(id)
        } else {
            self.panes.holds(id)
        }
    }

    /// The conversation of family `members` a row opens: the one shown where the user types,
    /// else one a pane shows, else none (its newest, the caller's choice).
    pub fn shown_member<'a>(&self, members: &'a [String]) -> Option<&'a String> {
        members
            .iter()
            .find(|m| self.current.as_ref() == Some(*m))
            .or_else(|| members.iter().find(|m| self.panes.holds(m)))
    }

    /// A split dragged: the columns' (`x`) or the rows' (`y`), in thousandths of the area. Kept
    /// for the next run once the drag ends (`keep_split`), not at each move.
    pub fn set_split(&mut self, x: Option<u16>, y: Option<u16>, cx: &mut Context<Model>) {
        let before = (self.panes.x, self.panes.y);
        if let Some(x) = x {
            self.panes.set_x(x);
        }
        if let Some(y) = y {
            self.panes.set_y(y);
        }
        if before != (self.panes.x, self.panes.y) {
            self.split_moved = true;
            // The window alone lays the panes out again: nothing else changed.
            cx.emit(Change::Split);
            cx.notify();
        }
    }

    /// The splits as the drag left them, kept for the next run; nothing when no split moved
    /// (a press anywhere ends a drag the window may not have seen start).
    pub fn keep_split(&mut self) {
        if std::mem::take(&mut self.split_moved) {
            self.engine.keep_panes(self.panes.layout());
        }
    }

    /// A split double-clicked: the panes even again.
    pub fn even_split(&mut self, cx: &mut Context<Model>) {
        let even = alpaa_engine::panes::EVEN;
        self.set_split(Some(even), Some(even), cx);
        self.keep_split();
    }
}
