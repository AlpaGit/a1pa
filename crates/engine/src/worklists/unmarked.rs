//! An item its executor worked on and never marked done goes to its review all the same: the
//! agent may forget the tool call, nothing essential hangs on it (docs/MEMORY.md §7.9). Its
//! reviewer reads it even when the work changed nothing (a reply alone, a blocker said), and
//! judges it against its "done when". Found unfinished the first time, it goes back to its agent,
//! whose turn on the findings ends in a second review; past that, it answers its findings as an
//! item marked done does. Only once the executor waits on no one: an approval, a question that
//! blocks, a child at work or waiting to ask again, a message on its way, a report held, work in
//! the background each still lead to a turn of its own. Never in Plan, where nothing is done.

use std::sync::Arc;

use alpaa_core::Mode;

use super::event::Event;
use super::list::{Phase, State};
use crate::Inner;

/// Whether conversation `id` waits on someone before its work goes on (its turn just ended).
pub(super) fn waits_on_others(inner: &Inner, id: &str) -> bool {
    if inner.approvals.waits(id) {
        return true;
    }
    // A message released from its queue, on its way to a turn of its own.
    if inner.lanes.lock().get(id).is_some_and(|l| !l.is_empty()) {
        return true;
    }
    // Messages logged after the turn's end, waiting for the next one (mail just delivered).
    // Shared: the chat's handle, read past the chats' lock.
    let chat = inner.chats.lock().get(id).map(Arc::clone);
    if chat.is_some_and(|c| !c.st.lock().wait.is_empty()) {
        return true;
    }
    // Work in the background reports back and opens a turn (its few jobs read once).
    if !inner.jobs.of(id).is_empty() {
        return true;
    }
    // Only flags read under the list's lock; the children's ids copied out of it (a few).
    let children: Vec<String> = {
        let convs = inner.convs.lock();
        // Mail not delivered yet: what was delivered is in the journal, handed to its turn,
        // and stays in the meta only until the journal is on the disk.
        if convs.get(id).is_some_and(|m| {
            crate::questions::waits_for_user(m)
                || m.mail.iter().any(|x| x.at.is_none())
                || !m.queue.is_empty()
        }) {
            return true;
        }
        convs
            .iter()
            .filter(|m| m.launched_by.as_deref() == Some(id) && m.trashed.is_none())
            .map(|m| m.id.clone())
            .collect()
    };
    children.iter().any(|c| {
        // Shared: the child's handle, read past the chats' lock, as above.
        let chat = inner.chats.lock().get(c).map(Arc::clone);
        inner.at_work(c) || chat.is_some_and(|ch| !ch.st.lock().wait.is_empty())
    })
}

/// The items of `list` that conversation `id` works on as the list's executor (a chat the list
/// started for it, its coordinator's child), not marked done and with no question the user has
/// not answered: marked done for their review, which reads them however little the work changed
/// (`forced`). An item a conversation of the user's took itself stays as its agent says.
pub(super) fn mark(inner: &Inner, list: &str, id: &str) {
    // Copied: read out of the list's lock.
    let (launcher, plan) = inner
        .convs
        .lock()
        .get(id)
        .map(|m| (m.launched_by.clone(), m.mode == Some(Mode::Plan)))
        .unwrap_or_default();
    if launcher.is_none() || plan {
        return;
    }
    let marked = inner
        .worklists
        .change(list, |l| {
            if launcher != l.coordinator {
                return (Vec::new(), Vec::new());
            }
            // Allocated: an item id per item marked, and its event, a few at most.
            let items: Vec<u32> = l
                .items
                .iter()
                .filter(|i| {
                    i.holder.as_deref() == Some(id)
                        && i.state == State::Doing
                        && i.review == Phase::None
                        && i.open_questions() == 0
                })
                .map(|i| i.id)
                .collect();
            let events = items
                .iter()
                .map(|&item| Event::State {
                    item,
                    state: State::Done,
                })
                .collect();
            (events, items)
        })
        .unwrap_or_default();
    for item in marked {
        inner.worklists.auto_marked(list, item);
    }
}

/// Whether item `item` of `list` was marked done by a1pa rather than its agent: its review reads
/// it however little the work changed.
pub(super) fn forced(inner: &Inner, list: &str, item: u32) -> bool {
    inner.worklists.auto_rounds(list, item) > 0
}

/// The review of item `item` of `list`, marked done by a1pa once only, found it unfinished: the
/// events that send it back to its agent (None: it answers its findings, as any item does).
pub(super) fn back_to_work(inner: &Arc<Inner>, list: &str, item: u32) -> Option<Vec<Event>> {
    (inner.worklists.auto_rounds(list, item) == 1).then(|| {
        // Allocated: the two events, once.
        vec![
            Event::Review {
                item,
                phase: Phase::None,
            },
            Event::State {
                item,
                state: State::Doing,
            },
        ]
    })
}

impl super::Book {
    /// Item `item` of `list` was marked done by a1pa once more (in memory: a restart forgets it).
    fn auto_marked(&self, list: &str, item: u32) {
        // Owned: the key, kept while the item is at work.
        *self
            .auto
            .lock()
            .entry((list.to_string(), item))
            .or_default() += 1;
    }

    /// How many times a1pa marked item `item` of `list` done.
    fn auto_rounds(&self, list: &str, item: u32) -> u8 {
        // Allocated: the key, once per question.
        self.auto
            .lock()
            .get(&(list.to_string(), item))
            .copied()
            .unwrap_or(0)
    }

    /// Item `item` of `list` is verified: what a1pa marked of it goes.
    pub(super) fn auto_forget(&self, list: &str, item: u32) {
        // Allocated: the key, once.
        self.auto.lock().remove(&(list.to_string(), item));
    }
}
