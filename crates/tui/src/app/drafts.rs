//! Sending and drafts: the composer's text sent now or queued, taken back from the queue,
//! stopped; each composer's draft saved to the engine once typing pauses, and a draft another
//! front end saved taken in only when this one holds nothing unsaved (`alpaa_engine` drafts).

use std::time::Instant;

use super::*;

impl<P: Port> App<P> {
    /// The composer's text goes: now, or after the turn at work (the engine queues it, on disk).
    pub fn send(&mut self) {
        let Some(id) = self.current.clone() else {
            return;
        };
        // Files on their way first: the line is read once, when it goes.
        if self.hold_for_files(false) {
            return;
        }
        if self.slash_take(&id) {
            return;
        }
        let text = self.take_text(&id);
        let files = self.take_files(&id);
        if text.is_none() && files.is_empty() {
            return;
        }
        let text = text.unwrap_or_default();
        if let Some(t) = self.threads.get_mut(&id) {
            // A new turn (nothing at work): it shows from its message down. Behind a turn at
            // work, it waits in the queue: the view keeps following.
            let turn = (!t.running() && !t.elsewhere).then(|| t.count.unwrap_or(0));
            t.scroll = Scroll {
                turn,
                ..Scroll::default()
            };
            t.failure = None;
        }
        // A message sent moves on from the action's line, as in the window.
        if self.forge_said.as_ref().is_some_and(|(c, _)| *c == id) {
            self.forge_said = None;
        }
        if self.optimize_line.as_ref().is_some_and(|(c, _)| *c == id) {
            self.optimize_line = None;
        }
        if self.copy_line.as_ref().is_some_and(|(c, _)| *c == id) {
            self.copy_line = None;
        }
        if self.sync_line.as_ref().is_some_and(|(c, _)| *c == id) {
            self.sync_line = None;
        }
        // A card that takes the message is named, the message its answer; one that takes no
        // message yet stays, the message waiting behind it.
        let cards = self.cards_for(&id, Instant::now());
        self.pressed();
        self.sent_from_here(&id);
        if cards.is_empty() {
            self.port.send(&id, text, files);
        } else {
            self.port.send_answer(&id, text, files, cards);
        }
    }

    /// The composer's text goes now, even during a turn; an empty composer sends the first
    /// queued message now.
    pub fn send_now(&mut self) {
        let Some(id) = self.current.clone() else {
            return;
        };
        // Held elsewhere, or a card shows: what was typed (words or files) goes as Enter sends
        // it, the answer of a card that takes it, else waiting in the queue behind the card.
        let typed = self
            .composer()
            .is_some_and(|c| !crate::composer::Composer::is_empty(c))
            || !self.files_of(&id).is_empty();
        if self.thread().is_some_and(|t| t.elsewhere) || (typed && self.approval().is_some()) {
            self.send();
            return;
        }
        // Files on their way first: the line is read once, when it goes.
        if self.hold_for_files(true) {
            return;
        }
        if self.slash_take(&id) {
            return;
        }
        let files = self.take_files(&id);
        match self.take_text(&id) {
            text if text.is_some() || !files.is_empty() => {
                if let Some(t) = self.threads.get_mut(&id) {
                    t.scroll = Scroll::default();
                    t.failure = None;
                }
                self.pressed();
                self.sent_from_here(&id);
                self.port.send_now(&id, text.unwrap_or_default(), files);
            }
            _ => {
                let first = self.meta(&id).and_then(|m| m.queue.first()).map(|q| q.id);
                if let Some(q) = first {
                    self.port.send_queued(&id, q);
                }
            }
        }
    }

    /// The composer's text, taken to be sent: the engine takes what this terminal saved of it
    /// out of the draft (what another front end typed stays).
    pub(super) fn take_text(&mut self, id: &str) -> Option<String> {
        let c = self.drafts.get_mut(id)?;
        if c.is_empty() {
            return None;
        }
        // Owned: the message leaves the composer (what goes: `as_sent`, as in every interface).
        let text = alpaa_engine::conversations::as_sent(&c.take()).to_string();
        self.dirty.remove(id);
        self.saved.insert(id.to_string(), String::new());
        Some(text)
    }

    /// The last message waiting comes back to the composer, to be edited.
    pub fn unqueue_last(&mut self) -> bool {
        let Some(id) = self.current.clone() else {
            return false;
        };
        let Some(q) = self.meta(&id).and_then(|m| m.queue.last()).map(|q| q.id) else {
            return false;
        };
        let Some(text) = self.port.unqueue(&id, q) else {
            return false;
        };
        let c = self.drafts.entry(id.clone()).or_default();
        c.put_back(&text);
        self.sync_draft(&id);
        true
    }

    pub fn stop(&mut self) {
        if let Some(id) = &self.current {
            self.port.stop(id);
        }
    }

    /// The draft goes to the engine a moment later, which keeps it on disk.
    pub(super) fn sync_draft(&mut self, id: &str) {
        self.dirty.insert(id.to_string());
        self.next_save.get_or_insert_with(|| Instant::now() + SAVE);
    }

    /// The user typed in the composer of `id`.
    pub(super) fn typed(&mut self, id: &str) {
        self.keystroke(Instant::now());
        self.slash_typed();
        self.mention.sel = 0;
        // Typed since: Ctrl+Z is the composer's again (AGENTS.md §3).
        self.undo = None;
        self.sync_draft(id);
    }

    /// Whether the user typed a moment ago (what comes on its own waits).
    pub(super) fn typing(&self, now: Instant) -> bool {
        self.typed_at
            .is_some_and(|t| now.saturating_duration_since(t) < TYPING)
    }

    /// The drafts changed, to the engine now (if another front end changed one meanwhile, the
    /// engine keeps both texts).
    pub fn save_drafts(&mut self) {
        self.next_save = None;
        for id in std::mem::take(&mut self.dirty) {
            if let Some(c) = self.drafts.get(&id) {
                self.saved.insert(id.clone(), c.text.clone());
                self.port.set_draft(&id, c.text.clone());
            }
        }
    }

    /// Drafts another front end saved, taken in by the composers that hold nothing more than
    /// what this terminal saved, once the user pauses. Taken in, a draft is saved as this
    /// terminal's own. A composer holding more keeps its text: its next save keeps both.
    pub(super) fn take_drafts(&mut self, now: Instant) {
        if self.drafted.is_empty() || self.typing(now) {
            return;
        }
        for (id, text) in std::mem::take(&mut self.drafted) {
            // No composer yet: showing it reads the list's copy, current already.
            let Some(c) = self.drafts.get_mut(&id) else {
                continue;
            };
            if c.text == text {
                self.saved.insert(id, text);
                continue;
            }
            let untouched = !self.dirty.contains(&id)
                && (c.text.trim().is_empty() || self.saved.get(&id) == Some(&c.text));
            if untouched {
                c.replace(&text);
                self.saved.insert(id.clone(), text.clone());
                self.port.set_draft(&id, text);
            }
        }
    }
}
