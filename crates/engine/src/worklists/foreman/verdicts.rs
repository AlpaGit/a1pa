//! What a1pa's reviewer of a work list's item said (`foreman`): nothing found, the item is
//! verified; findings, it waits for its holder's answer; stopped, it stays done, its review
//! stopped.

use std::sync::Arc;

use super::{pump, told_finished};
use crate::Inner;
use crate::worklists::Event;
use crate::worklists::list::{Phase, State};

/// a1pa's reviewer `reviewer` reported (`findings`: its findings counted, None when its reply
/// numbers none): the item it read is verified when it found nothing, else it waits for its
/// holder's answer.
pub(crate) fn reviewed(inner: &Arc<Inner>, reviewer: &str, findings: Option<usize>) {
    let Some((list, item)) = under_review(inner, reviewer) else {
        return;
    };
    let ev = match findings {
        Some(0) => Event::State {
            item,
            state: State::Verified,
        },
        _ => Event::Review {
            item,
            phase: Phase::Answering,
        },
    };
    let verified = matches!(ev, Event::State { .. });
    // Marked done by a1pa and found unfinished: back to its agent, whose turn on the findings
    // ends in a second review (`unmarked`).
    let ev = match (
        verified,
        crate::worklists::unmarked::back_to_work(inner, &list, item),
    ) {
        (false, Some(back)) => back,
        _ => {
            if !verified {
                inner.worklists.reviewed_by(&list, item, reviewer);
            }
            // Allocated: the one event, once per review.
            vec![ev]
        }
    };
    inner.worklists.change(&list, |_| (ev, ()));
    if verified {
        told_finished(inner, &list, item);
    }
    inner.emit_worklists();
    pump(inner, &list);
}

/// a1pa's reviewer `reviewer` stopped before its review (the user's Stop, a failure only the user
/// repairs): the item stays done, its review stopped, not reviewed again on its own (the user asks
/// again, marks it verified, or starts its work anew).
pub(crate) fn review_stopped(inner: &Arc<Inner>, reviewer: &str) {
    let Some((list, item)) = under_review(inner, reviewer) else {
        return;
    };
    inner.worklists.change(&list, |_| {
        let ev = Event::Review {
            item,
            phase: Phase::Stopped,
        };
        // Allocated: the one event, once.
        (vec![ev], ())
    });
    inner.emit_worklists();
    pump(inner, &list);
}

/// The list and item reviewer `reviewer` reads.
fn under_review(inner: &Inner, reviewer: &str) -> Option<(String, u32)> {
    inner
        .worklists
        .each(|l| {
            l.items
                .iter()
                .find(|i| matches!(&i.review, Phase::Running(r) if r == reviewer))
                // Owned: the id outlives the book's lock.
                .map(|i| (l.id.clone(), i.id))
        })
        .into_iter()
        .next()
}

impl crate::worklists::Book {
    /// Item `item` of `list` answers the findings of `reviewer` (in memory: a restart forgets it).
    pub(super) fn reviewed_by(&self, list: &str, item: u32, reviewer: &str) {
        // Owned: kept while the item answers.
        self.reviewers
            .lock()
            .insert((list.to_string(), item), reviewer.to_string());
    }

    /// Who reviewed item `item` of `list`, while it answers.
    pub(super) fn reviewer_of(&self, list: &str, item: u32) -> Option<String> {
        // Copied: the id outlives the lock; the key is built once per question.
        self.reviewers
            .lock()
            .get(&(list.to_string(), item))
            .cloned()
    }
}
