//! A message sent to several models at once (the model list's Shift+click): the conversation
//! answers it on its own model, and each other model answers it on a branch cut right after it
//! (docs/MEMORY.md §8), a new answer as a regeneration makes one, so the versions show on the
//! reply, where they are compared, and the message itself is logged once.
//!
//! Where it lands is known only once it is logged (a turn may run, a queue go first): the other
//! models go with it through the queue and its lane, in RAM (`Queued::also`). A crash or a quit
//! before it is logged keeps the message (`Meta::sending`, the queue), sent then to the
//! conversation's model alone. A stop of the conversation stops its last message's branches too.

use std::sync::Arc;

use alpaa_core::Pick;

use crate::conversations::{Meta, Out};
use crate::drafts::LOCAL;
use crate::{Edited, Engine, Going, Inner};

/// A message on its way to be logged, with the other models it goes to.
// Clone: the lane keeps its entry while its worker logs a copy outside the lane lock.
#[derive(Clone)]
pub(crate) struct Laned {
    pub out: Out,
    pub also: Vec<Pick>,
    /// Shared only until the worker answers the connector waiting for admission.
    pub handoff: Option<Arc<crate::chat::pending::Handoff>>,
}

impl Engine {
    /// The user's message to conversation `id`, as `going` says (`Going`), and to each model of
    /// `also` on a branch of its own, cut right after it. The conversation's own
    /// model among them goes once.
    pub fn send_to_models(&self, id: &str, out: Out, also: Vec<Pick>, going: Going) {
        let also = self.inner.others(id, also);
        // The steps every message takes, as from any front end: reports held since a stop go,
        // a scheduled run is the user's, a CLI's question takes it as their words.
        if also.is_empty() {
            match going {
                Going::Now => self.send_now_as(LOCAL, id, out, None),
                Going::Send => self.send_as(LOCAL, id, out, None, Vec::new()),
                Going::Answer(cards) => self.send_as(LOCAL, id, out, None, cards),
            }
            return;
        }
        // A line that starts with `!` runs in the conversation's folder, on no model (`bang`).
        let Some(out) = self.inner.bang(LOCAL, id, out, None) else {
            return;
        };
        self.inner.subchats.unhold(id);
        self.inner.run_taken(id);
        self.inner.sent_draft(LOCAL, id);
        self.inner.sent_files(id, &out.files);
        match going {
            Going::Now => self.inner.send_pending(id, out, None, also),
            Going::Send => self.inner.send_or_queue(id, out, None, also, Vec::new()),
            Going::Answer(cards) => self.inner.send_or_queue(id, out, None, also, cards),
        }
    }

    /// The message being edited at `at` of `id`, on a branch of its own answered by `pick`: the
    /// edit sent to another model as well (`branch_edit` makes the one on the conversation's).
    pub fn branch_edit_to(&self, id: &str, at: u64, out: Out, pick: Pick) -> Option<Meta> {
        self.inner
            .branch_on(None, id, at, Some(Edited::Out(out)), Some(pick))
    }
}

impl Inner {
    /// `also` without the conversation's own model (it answers in the conversation) nor twice
    /// the same one.
    fn others(&self, id: &str, also: Vec<Pick>) -> Vec<Pick> {
        if also.is_empty() {
            return also;
        }
        let own = self
            .pick_of(id)
            .map(|p| crate::redirect::resolve_inner(self, &p).unwrap_or(p));
        // Allocated: kept picks and their post-redirect targets for deduplication (a handful).
        let mut kept: Vec<Pick> = Vec::with_capacity(also.len());
        let mut eff: Vec<Pick> = Vec::with_capacity(also.len());
        for p in also {
            // Cloned only when not redirected, so `eff` tracks each candidate's effective target.
            let resolved = crate::redirect::resolve_inner(self, &p).unwrap_or_else(|| p.clone());
            let same = |q: &Pick| q.connector == resolved.connector && q.model == resolved.model;
            if !own.as_ref().is_some_and(same) && !eff.iter().any(same) {
                eff.push(resolved);
                kept.push(p);
            }
        }
        kept
    }

    /// Conversation `id` logged a message, its turn's messages ending before `end`: each model
    /// of `also` answers it anew on a branch cut there. Those branches are its last message's:
    /// a stop of the conversation stops them too.
    pub(crate) fn fan_out(
        self: &Arc<Self>,
        id: &str,
        also: Vec<Pick>,
        end: u64,
        halt: Option<&tokio_util::sync::CancellationToken>,
    ) {
        let mut fanned = self.fanned.lock();
        // Stop cancels before removing this entry: a stopped handoff cannot recreate it.
        if halt.is_some_and(|h| h.is_cancelled()) {
            return;
        }
        if also.is_empty() {
            fanned.remove(id);
            return;
        }
        // Listed before they are made: each branch's answer starts only while it is listed
        // (`branch_on`), so a stop that comes first leaves it unanswered. Owned: the map
        // outlives the call.
        fanned.insert(id.to_string(), Vec::new());
        drop(fanned);
        for pick in also {
            self.branch_on(None, id, end, None, Some(pick));
        }
    }

    /// The branches conversation `id`'s last message went to on other models, taken: a stop.
    /// Those whose answer has not started yet never start it.
    pub(crate) fn take_fanned(&self, id: &str) -> Vec<String> {
        self.fanned.lock().remove(id).unwrap_or_default()
    }
}
