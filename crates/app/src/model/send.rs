//! Sending: the user's message to a conversation (a pane's, or a new one in the active pane),
//! to its turn or its queue, or now, during the turn; the queue; stopping a turn.

use std::time::Instant;

use gpui::Context;

use super::Model;

impl Model {
    pub fn send(&mut self, text: String, cx: &mut Context<Model>) {
        // Owned: the conversation outlives the borrow of `self`.
        self.send_in(self.current.clone(), text, cx);
    }

    /// `send` to conversation `to` (a pane's), or to a new one in the active pane.
    pub fn send_in(&mut self, to: Option<String>, text: String, cx: &mut Context<Model>) {
        self.send_to(to, text, Vec::new(), false, cx);
    }

    /// `send_in` (`now`: `send_now_in`), and to each model of `also` on a branch of its own,
    /// cut where the message lands (`Engine::send_to_models`).
    pub fn send_to(
        &mut self,
        to: Option<String>,
        text: String,
        also: Vec<alpaa_core::Pick>,
        now: bool,
        cx: &mut Context<Model>,
    ) {
        if now {
            self.send_now_to(to, text, also, cx);
            return;
        }
        let id = match to {
            Some(id) => id,
            None => self.new_conversation(cx),
        };
        // A card waiting on the user that took no keystroke for 1.5 s takes it as their answer
        // (named to the engine): it goes now. One that takes no message yet (it came, or the
        // user typed, in the last 1.5 s) stays, the message behind it in the queue.
        let cards = self.cards_for(&id);
        self.send_with(id, text, also, cards, cx);
    }

    /// `send_to`, the cards it answers decided (`cards_for`).
    fn send_with(
        &mut self,
        id: String,
        text: String,
        also: Vec<alpaa_core::Pick>,
        cards: Vec<String>,
        cx: &mut Context<Model>,
    ) {
        // During a turn it waits in the queue, shown above the composer: the reader stays where
        // they read, and it comes into view when it leaves (if they read the end then).
        let queued = cards.is_empty() && self.threads.get(&id).is_some_and(|t| t.running());
        if let Some(t) = self.threads.get_mut(&id) {
            t.failure = None;
        }
        if !queued {
            // What is sent shows at the end, read from a window or not.
            self.back_to_end(Some(&id));
            self.sent.insert(id.clone(), Instant::now());
        }
        // Copied: the set keeps the conversation's id past the send.
        self.sent_here.insert(id.clone());
        // Written in: read, whatever mark the user put on it by hand.
        self.seen.clear(&id);
        let out = self.take_files(&id, text);
        let going = match cards.is_empty() {
            true => alpaa_engine::Going::Send,
            false => alpaa_engine::Going::Answer(cards),
        };
        self.engine.send_to_models(&id, out, also, going);
        if let Some((project, req_id)) = self.prepared_requests.remove(&id) {
            self.engine.start_request(project, req_id);
        }
        cx.notify();
    }

    /// The message to send: `text` and the draft's files, which leave the draft now (the engine
    /// takes them out of its own copy too).
    fn take_files(&mut self, id: &str, text: String) -> alpaa_engine::conversations::Out {
        // Sent: a file that could not be joined is said no more, nor an editor that had nothing.
        if self.join_failed.as_deref() == Some(id) {
            self.join_failed = None;
        }
        if self.editor_miss.as_ref().is_some_and(|(c, _)| c == id) {
            self.editor_miss = None;
        }
        if self.context_empty.as_deref() == Some(id) {
            self.context_empty = None;
        }
        if self.optimize_said.as_ref().is_some_and(|(c, _)| c == id) {
            self.optimize_said = None;
        }
        if self.forge_said.as_ref().is_some_and(|(c, _)| c == id) {
            self.forge_said = None;
        }
        self.copy_said.remove(id);
        self.sync_said.remove(id);
        let files = self
            .meta_mut(id)
            .map(|m| std::mem::take(&mut m.files))
            .unwrap_or_default();
        alpaa_engine::conversations::Out { text, files }
    }

    /// The user's message, now, even during a turn: the running call takes it between two
    /// tool calls (AGENTS.md §3, "File").
    pub fn send_now(&mut self, text: String, cx: &mut Context<Model>) {
        // Owned: the conversation outlives the borrow of `self`.
        self.send_now_in(self.current.clone(), text, cx);
    }

    /// `send_now` to conversation `to` (a pane's), or to a new one in the active pane.
    pub fn send_now_in(&mut self, to: Option<String>, text: String, cx: &mut Context<Model>) {
        self.send_now_to(to, text, Vec::new(), cx);
    }

    fn send_now_to(
        &mut self,
        to: Option<String>,
        text: String,
        also: Vec<alpaa_core::Pick>,
        cx: &mut Context<Model>,
    ) {
        let id = match to {
            Some(id) => id,
            None => self.new_conversation(cx),
        };
        // A card that takes it answers it, as Enter does; one that takes no message yet stays,
        // the message in the queue behind it (sent now, it would ride along with an Enter that
        // was not its answer).
        let cards = self.cards_for(&id);
        if !cards.is_empty() || self.threads.get(&id).is_some_and(|t| t.asks.waits()) {
            self.send_with(id, text, also, cards, cx);
            return;
        }
        if let Some(t) = self.threads.get_mut(&id) {
            t.failure = None;
        }
        self.back_to_end(Some(&id));
        self.sent.insert(id.clone(), Instant::now());
        // Copied: the set keeps the conversation's id past the send.
        self.sent_here.insert(id.clone());
        let out = self.take_files(&id, text);
        self.engine
            .send_to_models(&id, out, also, alpaa_engine::Going::Now);
        if let Some((project, req_id)) = self.prepared_requests.remove(&id) {
            self.engine.start_request(project, req_id);
        }
        cx.notify();
    }

    /// The messages of the conversation shown that wait for its turn to end.
    pub fn queue(&self) -> &[alpaa_engine::conversations::Queued] {
        self.queue_of(self.current.as_deref())
    }

    /// The messages of conversation `id` (a pane's) that wait for its turn to end.
    pub fn queue_of(&self, id: Option<&str>) -> &[alpaa_engine::conversations::Queued] {
        id.and_then(|id| self.meta(id))
            .map_or(&[], |m| m.queue.as_slice())
    }

    pub fn stop(&mut self, cx: &mut Context<Model>) {
        if let Some(id) = &self.current {
            self.engine.stop(id);
        }
        cx.notify();
    }

    /// Stops the turn of conversation `id` (a pane's).
    pub fn stop_in(&mut self, id: Option<&str>, cx: &mut Context<Model>) {
        if let Some(id) = id {
            self.engine.stop(id);
        }
        cx.notify();
    }
}
