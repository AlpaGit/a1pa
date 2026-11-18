//! What ended while the user looked elsewhere (`alpaa_engine::unseen`), as the window sees it:
//! the conversation shown counts as looked at only while the window is the user's (active) and
//! shows it, not another page.

use super::Model;

impl Model {
    /// A turn of `id` ended (it was at work, now idle), failed or not: marked unless the user
    /// looks at it now.
    pub(super) fn ended_unseen(&mut self, id: &str, failed: bool) {
        // Every pane drawn is looked at, the active one or not (as tabs, the active one only).
        let looking = (self.looking && self.drawn(id)).then_some(id);
        self.seen.ended(id, failed, looking);
    }

    /// Marks conversation `id` unread by hand (`alpaa_engine::unseen`): its mark comes back, a
    /// failure's when it shows one, and stays until it is opened again; no notification.
    pub fn mark_unread(&mut self, id: &str, cx: &mut gpui::Context<Model>) {
        let failed = self.threads.get(id).is_some_and(|t| t.failure.is_some());
        self.seen.mark(id, failed);
        cx.emit(super::Change::List);
        cx.notify();
    }

    /// Whether the user looks at the conversations the panes draw; looking, their marks go.
    /// True when one went: the list's rows and the badge follow.
    pub fn set_looking(&mut self, looking: bool) -> bool {
        let back = looking && !self.looking;
        self.looking = looking;
        let mut went = false;
        if looking {
            for id in self.panes.convs() {
                if !self.tabs || self.current.as_deref() == Some(id) {
                    went |= self.seen.looked(id);
                    // Seen from now on: a card that waited unseen counts its 1.5 s from here.
                    if back && let Some(t) = self.threads.get_mut(id) {
                        t.asks.shown();
                    }
                }
            }
        }
        went
    }
}
