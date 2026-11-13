//! A side question (docs/MEMORY.md §8 bis): asked beside a conversation, answered from what it
//! holds, without touching it. A hidden branch at the conversation's end, never a second
//! memory: the call is a turn's, [system] [the view, settled] [the turn's state] [the side
//! exchanges and the question, whole], with no tool, and nothing of it enters the journal.
//! Its exchanges are kept beside the conversation (`side.json`) until cleared, so a side chat
//! closed is found again; "bring back" sends one to the conversation as a message of the user's.

mod ask;
pub mod said;
mod store;
#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::commit_msg::Failure;
use crate::{Engine, EngineEvent, Inner};

pub use ask::Sides;
pub(crate) use ask::{History, aside};
pub use store::Aside;

/// How many clearings of one side chat can be undone (the notice offers them 5 s).
const UNDOS: usize = 8;

/// What a side chat tells its front ends. Cloned: an event goes to each front end.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SideUpdate {
    /// The side chat as kept, its last exchange's answer empty while it is written. Told when
    /// asked for (`side_chat`) and after every change, in their order.
    Kept(Vec<Aside>),
    /// The question asked at `at` waits a moment for the conversation's summaries.
    Settling { at: i64 },
    /// The answer to the question asked at `at`, as far as it came (whole words); empty when
    /// the wait is over, or a new attempt starts over.
    Text { at: i64, text: String },
    /// A question that got no answer comes back to its field (it left the side chat): why, when
    /// it failed; nothing when the user stopped it before a word came. Only the front end that
    /// asked it takes it (`SideChat::asked`).
    Back {
        question: String,
        why: Option<SideFailure>,
    },
}

/// Why a side question got no answer: what the user can do about it. Cloned with the update
/// that carries it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SideFailure {
    /// No connector can take the call.
    NoConnector,
    /// The model is at its usage limit; back then (ms since the epoch), when known.
    Limit(Option<i64>),
    /// Its connector is signed out (its name).
    SignedOut(String),
    /// An API key out of credit (its name).
    Credit(String),
    /// The model declined, in its words.
    Refused(String),
    /// No model answers for now.
    Down,
}

impl SideFailure {
    /// Whether the settings are where the user mends it (a connector to add, to sign in again,
    /// a key to top up).
    pub fn in_settings(&self) -> bool {
        matches!(
            self,
            SideFailure::NoConnector | SideFailure::SignedOut(_) | SideFailure::Credit(_)
        )
    }
}

/// A conversation's side chat as a front end shows it, from what the engine tells: the same
/// rule for every interface. Cloned only by tests.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SideChat {
    /// Its exchanges as kept; the last one's answer empty while it is written.
    pub kept: Vec<Aside>,
    /// The answer being written, as far as it came (whole words), and to which question.
    pub live: String,
    live_at: i64,
    /// The question waits a moment for the conversation's summaries.
    pub settling: bool,
    /// Why the last question got no answer.
    pub failed: Option<SideFailure>,
    /// The questions this front end asked that are not answered yet: only they come back to it.
    mine: Vec<String>,
    /// Questions that got no answer, for the field they came from (`take_back`).
    back: Option<String>,
}

impl SideChat {
    /// This front end asks `question` (as the engine will trim it): if it gets no answer, it
    /// comes back here, to no other front end.
    pub fn asked(&mut self, question: &str) {
        // Owned: kept until the question is answered or comes back (a few words).
        self.mine.push(question.trim().to_string());
        self.failed = None;
    }

    /// Takes in what the engine told.
    pub fn apply(&mut self, update: SideUpdate) {
        match update {
            SideUpdate::Kept(kept) => {
                let asked = kept.last().filter(|a| a.a.is_empty()).map(|a| a.at);
                // A new question is asked (here or elsewhere): what failed before is past.
                if asked.is_some() && asked != self.asking() {
                    self.failed = None;
                }
                if asked != Some(self.live_at) {
                    self.live.clear();
                }
                if asked.is_none() {
                    self.settling = false;
                }
                // Answered: no longer waiting to come back.
                self.mine
                    .retain(|q| !kept.iter().any(|a| a.q == *q && !a.a.is_empty()));
                self.kept = kept;
            }
            SideUpdate::Settling { at } => self.settling = self.asking() == Some(at),
            SideUpdate::Text { at, text } => {
                if self.asking() == Some(at) {
                    self.settling = false;
                    self.failed = None;
                    self.live = text;
                    self.live_at = at;
                }
            }
            SideUpdate::Back { question, why } => {
                // Asked by another front end: it is that one's to take back.
                let Some(k) = self.mine.iter().position(|q| *q == question) else {
                    return;
                };
                self.mine.remove(k);
                self.settling = false;
                self.failed = why;
                // Two that came back before a field took them: both kept, one after the other.
                self.back = Some(match self.back.take() {
                    Some(before) => format!("{before}\n{question}"),
                    None => question,
                });
            }
        }
    }

    /// The moment of the question being answered.
    fn asking(&self) -> Option<i64> {
        self.kept.last().filter(|a| a.a.is_empty()).map(|a| a.at)
    }

    /// Whether a question is being answered.
    pub fn answering(&self) -> bool {
        self.asking().is_some()
    }

    /// The answer being written under the exchange asked at `at`, if it is that one's.
    pub fn live_of(&self, at: i64) -> Option<&str> {
        (self.asking() == Some(at) && self.live_at == at && !self.live.is_empty())
            .then_some(self.live.as_str())
    }

    /// Whether an exchange can be brought back to the conversation (and a clearing undone).
    pub fn can_bring(&self) -> bool {
        self.kept.iter().any(|a| !a.a.trim().is_empty())
    }

    /// The questions that came back, taken by the field that shows them (they stay here until
    /// one does: a closed dialog loses nothing).
    pub fn take_back(&mut self) -> Option<String> {
        self.back.take()
    }

    /// The quiet line of the dialog: waiting on the summaries, answering, or why the last
    /// question got no answer.
    pub fn state(&self) -> Option<Cow<'static, str>> {
        if self.settling {
            return Some(Cow::Borrowed(said::side_settling()));
        }
        if self.answering() && self.live.is_empty() {
            return Some(Cow::Borrowed(said::side_answering()));
        }
        self.failed.as_ref().map(said::why)
    }
}

impl From<Failure> for SideFailure {
    fn from(f: Failure) -> SideFailure {
        match f {
            Failure::NoConnector => SideFailure::NoConnector,
            Failure::Limit(at) => SideFailure::Limit(at),
            Failure::SignedOut(name) => SideFailure::SignedOut(name),
            Failure::Credit(name) => SideFailure::Credit(name),
            Failure::Refused(words) => SideFailure::Refused(words),
            Failure::Nothing | Failure::Down | Failure::Cut | Failure::Git(_) => SideFailure::Down,
        }
    }
}

impl Engine {
    /// Tells the side chat of `id` as kept (`SideUpdate::Kept`), to the front ends.
    pub fn side_chat(&self, id: &str) {
        let inner = Arc::clone(&self.inner);
        // Owned: the task outlives the call.
        let id = id.to_string();
        self.inner.rt.spawn(async move {
            store::load(&inner, &id).await;
            store::edit(&inner, &id, |_| ());
        });
    }

    /// Asks `question` beside the conversation `id`: answered as a turn of a hidden branch at its
    /// end would be, with no tool, nothing journaled. A question asked while another is being
    /// answered replaces it (its answer as far as it came is kept).
    pub fn side_ask(&self, id: &str, question: String) {
        // Trimmed, owned again: it travels to the task (a few words).
        let question = question.trim().to_string();
        if question.is_empty() {
            return;
        }
        let (n, stop) = self.inner.sides.start(id);
        let inner = Arc::clone(&self.inner);
        // Owned: the task outlives the call.
        let id = id.to_string();
        self.inner.rt.spawn(async move {
            ask::ask(&inner, &id, n, question, &stop).await;
        });
    }

    /// Stops the side question being answered in `id`: its answer as far as it came is kept
    /// (nothing came: the question goes back to its field).
    pub fn side_stop(&self, id: &str) {
        self.inner.sides.stop(id, false);
    }

    /// Sends the last answered exchange of the side chat of `id` to the conversation, as a
    /// message of the user's (the question, then the answer quoted), queued behind a turn at
    /// work as any; it leaves the side chat.
    pub fn side_bring(&self, id: &str) {
        let inner = Arc::clone(&self.inner);
        // Owned: the task outlives the call.
        let id = id.to_string();
        self.inner.rt.spawn(async move {
            store::load(&inner, &id).await;
            let (brought, _) = store::edit(&inner, &id, |kept| {
                let at = kept.iter().rposition(|a| !a.a.trim().is_empty())?;
                Some(kept.remove(at))
            });
            if let Some(brought) = brought {
                inner.send_or_queue(
                    &id,
                    crate::conversations::Out::text(brought.message()),
                    None,
                    Vec::new(),
                    // A gesture's message: it answers no card (docs/CONNECTORS.md §6.3).
                    Vec::new(),
                );
            }
        });
    }

    /// Empties the side chat of `id` (its file goes), a question being answered with it (it
    /// does not come back to its field: the user cleared it); what was answered comes back with
    /// `side_restore` (AGENTS.md §3.7: undo rather than confirm). Every clearing can be undone
    /// once, even one that took nothing back: an undo never brings an older one.
    pub fn side_clear(&self, id: &str) {
        self.inner.sides.stop(id, true);
        when_loaded(&self.inner, id, |inner, id| {
            let (mut was, _) = store::edit(inner, id, std::mem::take);
            was.retain(|a| !a.a.is_empty());
            // The map keeps its own copy of the id; a few clearings back at most.
            let mut cleared = inner.sides.cleared.lock();
            let undos = cleared.entry(id.to_string()).or_default();
            if undos.len() == UNDOS {
                undos.remove(0);
            }
            undos.push(was);
        });
    }

    /// Puts back what the latest clearing of the side chat of `id` took, before what was asked
    /// since (a group of clearings undone: one call each, the latest first).
    pub fn side_restore(&self, id: &str) {
        when_loaded(&self.inner, id, |inner, id| {
            let was = inner.sides.cleared.lock().get_mut(id).and_then(Vec::pop);
            let Some(was) = was.filter(|w| !w.is_empty()) else {
                return;
            };
            store::edit(inner, id, |kept| {
                let since = std::mem::take(kept);
                kept.extend(was);
                kept.extend(since);
            });
        });
    }
}

/// Runs `f` on the side chat of `id` now when it is in RAM (a dialog showed it): a clearing and its
/// undo then happen in the order they were asked. Else once it is read.
fn when_loaded(inner: &Arc<Inner>, id: &str, f: impl FnOnce(&Inner, &str) + Send + 'static) {
    if inner.sides.kept.lock().contains_key(id) {
        f(inner, id);
        return;
    }
    let inner = Arc::clone(inner);
    // Owned: the task outlives the call.
    let id = id.to_string();
    // A handle to spawn on (a counted share), while `inner` moves into the task.
    let rt = inner.rt.clone();
    rt.spawn(async move {
        store::load(&inner, &id).await;
        f(&inner, &id);
    });
}

fn tell(inner: &Inner, id: &str, update: SideUpdate) {
    inner.emit(EngineEvent::Side {
        // Owned: the event travels to the front ends.
        id: id.to_string(),
        update,
    });
}

/// Whether the side chat of `id` answered `question` since then (ms since the epoch): a call
/// sent again to the next host asks it no more (`host::commands`).
pub(crate) async fn asked_since(inner: &Inner, id: &str, question: &str, since: i64) -> bool {
    store::load(inner, id).await;
    inner
        .sides
        .kept
        .lock()
        .get(id)
        .is_some_and(|kept| kept.iter().any(|a| a.at >= since && a.q == question.trim()))
}
