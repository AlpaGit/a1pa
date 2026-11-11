//! a1pa's own review of a turn's work: after a turn that changed files or ran commands that do
//! more than read, whatever opened it (the user, a wake-up, a scheduled task, a child's report),
//! in a conversation whose review is on (the settings' "Adversarial review", or the
//! conversation's own choice), a fresh reviewer starts: a child conversation (`subchats`) in the
//! same folders, in Plan mode (it reads, it changes nothing), on the settings' reviewer model or
//! the conversation's own. It gets what the turn was asked, what it changed and ran, and what its
//! reply claims, never the agent's reasoning; its report (`subchats::prompt::reviewed`: its
//! model, its findings counted, its reply) opens a turn where the agent fixes or contests each
//! point, or, with nothing found, waits in the journal without opening one. The turn a
//! reviewer's report opens is not reviewed again, whatever the report says; nor a child's turn
//! (the conversation that started it reads what it reports), a turn in Plan mode, nor while a
//! goal runs its rounds (its own reviewer reads them): one review per request, and a1pa knows it
//! took place. A turn that queued messages sent behind it is reviewed with them, once the
//! conversation rests. No new kind; the reviewer is an ordinary child whose meta says what it is
//! (`Meta::reviewer`), stopped with the Stop of the conversation it reviews.

mod turn;

use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Mode, Pick};

use crate::Inner;
use crate::chat::Chat;
#[cfg(test)]
use turn::turn_of;
pub(crate) use turn::{Turn, findings, instruction};

// The texts of the reviewer's conversation, in the interface's language.
crate::texts! {
    /// Its title, after the first words of what the turn was asked (or the conversation's title).
    review_title { fr: "Relecture : {title}", en: "Review: {title}" }
}

/// Whether a turn is reviewed: the conversation's review on, it no child (a reviewer is one), no
/// goal at work in it, not in Plan mode, and `turn` one that did work and no review's answer.
pub(crate) fn wanted(review: bool, child: bool, idle: bool, turn: Option<&Turn>) -> bool {
    review && !child && !idle && turn.is_some_and(Turn::worked)
}

/// What the review of a work list's item came to (`Inner::review_work`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum WorkReview {
    /// A reviewer reads it: its id.
    Started(String),
    /// That work changed nothing and ran nothing: nothing to review.
    Nothing,
    /// No reviewer could be started (no model to run one): the item stays done, unverified.
    Unavailable,
}

impl Inner {
    /// Conversation `chat`'s turn of its messages from `from` to `end` ended: its review starts
    /// when the turn did work, answers no review, and the conversation reviews. A turn whose
    /// queue started another at once is reviewed with it, once the conversation rests.
    pub(crate) fn review_after(self: &Arc<Self>, chat: &Chat, from: Option<u64>, end: u64) {
        let Some(from) = from else {
            return;
        };
        // Read under the list's lock: only flags, nothing copied unless a review starts.
        let (review, child) = {
            let convs = self.convs.lock();
            let Some(m) = convs.get(&chat.id) else {
                return;
            };
            if m.trashed.is_some() {
                return;
            }
            (m.review, m.launched_by.is_some())
        };
        let review = review.unwrap_or_else(|| self.config.read().review());
        if !review || child {
            return;
        }
        // The queue sent what waited behind it: one review for both, once it rests.
        let from = {
            let mut pending = self.reviews.lock();
            let from = pending.remove(&chat.id).map_or(from, |p| p.min(from));
            if self.at_work(&chat.id) {
                // Owned: kept while the next turn runs.
                pending.insert(chat.id.clone(), from);
                return;
            }
            from
        };
        // A goal at work runs its rounds, and its own reviewer reads them; Plan mode changes
        // nothing.
        let goal_on = self
            .goal_of(&chat.id)
            .is_some_and(|g| g.state == crate::goal::GoalState::On);
        let plan = self.work_of(&chat.id).is_some_and(|w| w.mode == Mode::Plan);
        // An item of a work list it holds is reviewed once done, by its list: one review.
        if goal_on || plan || self.reviewed_by_its_list(&chat.id) {
            return;
        }
        let turn = turn::read_turn(&chat.mem, from, end, |id| self.is_reviewer(id));
        if !wanted(review, child, false, turn.as_ref()) {
            return;
        }
        let Some(turn) = turn else {
            return;
        };
        let Some(pick) = self.review_pick(&chat.id) else {
            return;
        };
        self.start_review(chat, &turn, pick, None);
    }

    /// Whether a turn of conversation `id` is a work list's to review (`worklists`): it holds an
    /// item, whose own review reads its work once it is done, not each turn.
    fn reviewed_by_its_list(&self, id: &str) -> bool {
        !self
            .worklists
            .each(|l| crate::worklists::foreman::holds_unverified(l, id).then_some(()))
            .is_empty()
    }

    /// The review of a work list's item (`worklists`): the work of conversation `chat` from its
    /// message `from` (where it took the item) to `end`, read by a fresh reviewer on `pick` (None:
    /// the settings' reviewer, else the conversation's own). `item`: the item, as the reviewer reads
    /// it (its 'done when' among them: an item an agent took mid-conversation has it nowhere else).
    pub(crate) fn review_work(
        self: &Arc<Self>,
        chat: &Chat,
        from: u64,
        end: u64,
        pick: Option<Pick>,
        item: &str,
    ) -> WorkReview {
        let Some(turn) = turn::read_turn(&chat.mem, from, end, |id| self.is_reviewer(id)) else {
            return WorkReview::Nothing;
        };
        if !turn.worked() {
            return WorkReview::Nothing;
        }
        let started = pick
            .or_else(|| self.review_pick(&chat.id))
            .and_then(|pick| self.start_review(chat, &turn, pick, Some(item)));
        match started {
            Some(id) => WorkReview::Started(id),
            None => WorkReview::Unavailable,
        }
    }

    /// The reviewer of `turn`, started: its task is its first message, in its meta from its first
    /// write (a crash never leaves it made without it). `item`: the work list item the work was
    /// for, as the reviewer reads it (`worklists::prompt::for_review`). Its id.
    fn start_review(
        self: &Arc<Self>,
        chat: &Chat,
        turn: &Turn,
        pick: Pick,
        item: Option<&str>,
    ) -> Option<String> {
        let named = turn.named();
        let child = {
            let mut convs = self.convs.lock();
            let m = convs.get(&chat.id)?;
            let parent_title = crate::subchats::prompt::name(&m.title);
            let about = if named.is_empty() {
                parent_title
            } else {
                named.as_str()
            };
            // Allocated: the reviewer's title, once.
            let title = review_title().replace("{title}", about);
            // The report goes back under the parent's title.
            let mut task = instruction(turn);
            if let Some(item) = item {
                task.push_str("\n\n");
                task.push_str(item);
            }
            let text = crate::subchats::prompt::task(&m.title, &chat.id, &task, None);
            // Copied: the reviewer works in the same folders, its meta keeps its own.
            let folders = m.folders.clone();
            let made = convs.create(Some(pick), None, title, folders);
            convs.update(&made.id, |r| {
                // Owned: the reviewer reports to the conversation it reviews.
                r.launched_by = Some(chat.id.clone());
                r.mode = Some(Mode::Plan);
                r.review = Some(false);
                r.reviewer = true;
                r.mail.push(crate::conversations::Mail { at: None, text });
            });
            // A scheduled run put away at the end of its turn comes back for the review's answer;
            // that answer's end puts it away again.
            convs.update(&chat.id, |p| {
                if let Some(run) = p.run.as_mut()
                    && p.settled
                {
                    run.settle = true;
                    p.settled = false;
                }
            });
            made.id
        };
        self.emit_conversations();
        crate::subchats::mail::arm(self, &child, Duration::ZERO);
        Some(child)
    }

    /// Whether conversation `id` is a1pa's reviewer of another one's turn.
    pub(crate) fn is_reviewer(&self, id: &str) -> bool {
        self.convs.lock().get(id).is_some_and(|m| m.reviewer)
    }

    /// The model that reviews conversation `id`'s turns: the settings' reviewer while its
    /// connector still offers it, else the conversation's own, at its normal speed (the speed
    /// chosen is for its turns).
    fn review_pick(&self, id: &str) -> Option<Pick> {
        // Copied: the pick outlives the settings' lock.
        let set = self.config.read().review_model.clone();
        set.filter(|p| self.offered(p))
            .or_else(|| self.pick_of(id).map(|p| Pick { speed: None, ..p }))
    }

    /// Whether pick `p`'s connector is there and offers its model.
    fn offered(&self, p: &Pick) -> bool {
        // Shared out of the usage book: what the connector was told it offers.
        let offer = self.usage.lock().offered(&p.connector);
        let cfg = self.config.read();
        self.provider(&p.connector).is_some()
            && cfg.connector(&p.connector).is_some_and(|c| {
                crate::connect::Offering::with_offer(c, offer.as_deref()).offers(&p.model)
            })
    }

    /// The report of reviewer `id`'s review: its model, its findings counted, its reply.
    pub(crate) fn review_report(&self, title: &str, id: &str, reply: &str) -> String {
        let model = match self.pick_of(id) {
            Some(p) => self.model_name(&p),
            // Allocated: no name to give (a pick gone): the line says a1pa's.
            None => "a1pa".to_string(),
        };
        crate::subchats::prompt::reviewed(title, id, &model, findings(reply), reply)
    }

    /// A model's name as people say it, as its connector offers it (`Offering::label`).
    /// Allocated: a short name, written once in a report.
    fn model_name(&self, pick: &Pick) -> String {
        // Shared out of the usage book: what the connector was told it offers, read off its lock.
        let offer = self.usage.lock().offered(&pick.connector);
        let cfg = self.config.read();
        match cfg.connector(&pick.connector) {
            Some(c) => crate::connect::Offering::with_offer(c, offer.as_deref())
                .label(&pick.model, crate::demo::word()),
            None => crate::connect::model_label(&pick.model, crate::demo::word()),
        }
    }

    /// The reviewers of conversation `id`'s turns, whatever they do (at work, waiting for a
    /// limit or an outage, about to start): its Stop stops them.
    pub(crate) fn reviewers_of(&self, id: &str) -> Vec<String> {
        self.reviews.lock().remove(id);
        // Owned: the ids outlive the list's lock (a few).
        self.convs
            .lock()
            .iter()
            .filter(|m| m.reviewer && m.trashed.is_none() && m.launched_by.as_deref() == Some(id))
            .map(|m| m.id.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests;
