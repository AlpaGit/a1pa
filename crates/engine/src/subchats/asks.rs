//! Who waits for the end of whose turn, between conversations neither of which started the other
//! (docs/MEMORY.md §7.2): the writer of a message to one at rest, from the call that takes it; never
//! one whose message a turn about something else read on its way, nor one that only answered.

use std::sync::Arc;

use super::{Book, said};
use crate::Inner;
use crate::chat::{Chat, Range};

impl Book {
    /// Conversation `by` writes to `id`, which is at work.
    pub(super) fn asks(&self, id: &str, by: &str) {
        let mut asked = self.asked.lock();
        // Owned: kept until it answers, or its turn ends.
        asked
            .entry(id.to_string())
            .or_default()
            .insert(by.to_string());
    }
}

impl Inner {
    /// Whether conversation `id` is in a turn, or something still follows its last one (its
    /// report on its way, its goal's reviewer): what is told next is not about a message that
    /// comes now.
    pub(super) fn in_a_turn(&self, id: &str) -> bool {
        // Shared: read past the registry's lock.
        let chat = self.chats.lock().get(id).map(Arc::clone);
        self.at_work(id)
            || chat.is_some_and(|c| {
                let st = c.st.lock();
                st.following > 0 || st.judge.is_some()
            })
    }

    /// Conversation `id` writes to `to`: whether that answers it, `to` waiting for its report or
    /// having written to it at work. It then waits no more.
    pub(super) fn answered(&self, id: &str, to: &str) -> bool {
        let asked = {
            let mut asked = self.subchats.asked.lock();
            asked.get_mut(id).is_some_and(|by| by.remove(to))
        };
        let mut convs = self.convs.lock();
        let waits = |m: &crate::conversations::Meta| m.answer_to.iter().any(|w| w == to);
        let waited = convs.get(id).is_some_and(waits);
        if waited {
            convs.update(id, |m| m.answer_to.retain(|w| w != to));
        }
        asked || waited
    }

    /// A call of conversation `chat` takes the messages `msgs`: those that wrote to ask something
    /// wait for its end from now on.
    pub(crate) fn asked_in(&self, chat: &Chat, msgs: &[Range]) {
        // Allocated: most calls, nothing.
        let by: Vec<String> = msgs
            .iter()
            .filter_map(|&m| self.asker_of(chat, m))
            .map(|(by, _)| by)
            .collect();
        if !by.is_empty() {
            self.convs.lock().update(&chat.id, |m| {
                for by in &by {
                    m.awaited_by(by);
                }
            });
        }
    }

    /// The conversation that asks something by message `msg` of `chat`'s journal, and whether it
    /// was promised the end of the turn that reads it.
    pub(super) fn asker_of(&self, chat: &Chat, msg: Range) -> Option<(String, bool)> {
        // Its head is on its first page.
        let r = chat.mem.message(msg.0)?;
        let (by, promised) = said::asker(r.kind, &r.text)?;
        // A branch answers again what its parent was asked: no one waits for that.
        let past = {
            let convs = self.convs.lock();
            convs
                .get(&chat.id)
                .and_then(|m| m.parent.as_ref().map(|p| p.at))
        };
        // Owned: the text it is read in goes.
        (msg.0 >= past.unwrap_or(0)).then(|| (by.to_string(), promised))
    }
}
