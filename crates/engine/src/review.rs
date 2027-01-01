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
//! (the conversation that started it reads what it reports), a turn in Plan mode, nor a round of
//! a goal at work: once its judge says the goal is met, the work of all its rounds is reviewed
//! once (`review_goal`), from the first round skipped. One review per request, and a1pa knows
//! it took place. A turn that queued messages sent behind it is reviewed with them, once the
//! conversation rests. No new kind; the reviewer is an ordinary child whose meta says what it is
//! (`Meta::reviewer`), stopped with the Stop of the conversation it reviews. Each review is
//! counted for the Analytics (`tally::Reviews`): started, its findings, and those its answer
//! addressed by changing files (`count_addressed`).

pub(crate) mod turn;

use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Mode, Pick};

use crate::Inner;
use crate::chat::Chat;
#[cfg(test)]
use turn::turn_of;
pub(crate) use turn::{Turn, findings, instruction};

/// The messages a met goal's review reads back at most, from the end: the work of its rounds.
const GOAL_BACK: u64 = 4_096;

// The texts of the reviewer's conversation, in the interface's language.
crate::texts! {
    /// Its title, after the first words of what the turn was asked (or the conversation's title).
    review_title { fr: "Relecture : {title}", en: "Review: {title}" }
}

/// Whether a turn is reviewed: the conversation's review on, it no child (a reviewer is one), at
/// rest, and `turn` one that did work and no review's answer (the goal, Plan mode and a work
/// list are the callers').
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
        if !review || child || self.holds() {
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
        // Its goal's rounds are read once it is met, from the first one skipped (`review_goal`).
        if goal_on && !plan {
            // Owned: kept while the goal runs.
            self.goal_work
                .lock()
                .entry(chat.id.clone())
                .and_modify(|f| *f = (*f).min(from))
                .or_insert(from);
        }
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

    /// Conversation `chat`'s turn from its message `from` ended, stopped or not: the findings of
    /// each review report it read (one from its opening, one handed to it between two tool calls)
    /// that a change gone through after the report addressed are counted for the Analytics, each
    /// report once (a turn asked again after a reconnection reads the same report). Whatever the
    /// conversation is: a work list's executor answers its item's review. Off the runtime's
    /// threads: it reads the journal.
    pub(crate) fn count_addressed(self: &Arc<Self>, chat: &Arc<Chat>, from: Option<u64>) {
        let Some(from) = from else {
            return;
        };
        // Shared with the read, which outlives this call.
        let (inner, chat) = (Arc::clone(self), Arc::clone(chat));
        self.rt.spawn_blocking(move || {
            let after = inner.addressed.lock().get(&chat.id).copied();
            let end = chat.mem.count();
            let (addressed, last) = turn::addressed(&chat.mem, from, end, after);
            if let Some(last) = last {
                // Owned: kept for the conversation's next turns.
                inner.addressed.lock().insert(chat.id.clone(), last);
            }
            if addressed > 0 {
                inner.tally.add_reviews(crate::tally::Reviews {
                    addressed,
                    ..Default::default()
                });
            }
        });
    }

    /// Conversation `chat`'s goal, set at `since` (ms), was just met by its judge: the work of its
    /// rounds, from the first message logged since then, is reviewed once, as a turn would be
    /// (none while it ran its rounds). The report opens the turn that answers it, as for a turn.
    pub(crate) fn review_goal(self: &Arc<Self>, chat: &Arc<Chat>, since: i64) {
        // Where its rounds' work began: the first turn the review skipped for it, else (after a
        // restart, none kept) the first message logged since the goal was set.
        let kept = self.goal_work.lock().remove(&chat.id);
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
        let plan = self.work_of(&chat.id).is_some_and(|w| w.mode == Mode::Plan);
        if !review || child || plan || self.reviewed_by_its_list(&chat.id) {
            return;
        }
        let Some(pick) = self.review_pick(&chat.id) else {
            return;
        };
        // Copied: what the reviewer is told the goal was, read once out of the meta.
        let goal = self.goal_of(&chat.id).map(|g| g.text.clone());
        // Off the runtime's threads: a goal's rounds may be thousands of messages to read.
        // Shared with the read, which outlives this call.
        let (inner, chat) = (Arc::clone(self), Arc::clone(chat));
        // The read counted until the reviewer is made, or not (`Following`).
        chat.st.lock().following += 1;
        let following = crate::chat::Following(Arc::clone(&chat));
        self.rt.spawn_blocking(move || {
            let _following = following;
            let end = chat.mem.count();
            let from = kept.unwrap_or_else(|| {
                // Read back from the end by date, `GOAL_BACK` messages at most (past them, the
                // latest work is what is read).
                let floor = end.saturating_sub(GOAL_BACK);
                let mut from = end;
                while from > floor && chat.mem.message(from - 1).is_some_and(|r| r.date >= since) {
                    from -= 1;
                }
                from
            });
            let turn = turn::read_turn(&chat.mem, from, end, |id| inner.is_reviewer(id));
            if !wanted(review, child, false, turn.as_ref()) {
                return;
            }
            let Some(mut turn) = turn else {
                return;
            };
            // The goal is what the rounds were asked, whoever set it (the agent's tool too).
            if let Some(goal) = goal {
                // Allocated: the goal before what the turn was asked, once.
                turn.asked = format!("The goal: {goal}\n\n{}", turn.asked);
            }
            inner.start_review(&chat, &turn, pick, None);
        });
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
    /// `forced`: read however little the work changed (an item a1pa marked done for its agent,
    /// which never said it was: its reply alone may say it is blocked).
    pub(crate) fn review_work(
        self: &Arc<Self>,
        chat: &Chat,
        from: u64,
        end: u64,
        pick: Option<Pick>,
        item: &str,
        forced: bool,
    ) -> WorkReview {
        let turn = match turn::read_turn(&chat.mem, from, end, |id| self.is_reviewer(id)) {
            Some(turn) if forced || turn.worked() => turn,
            // Nothing written since it took the item: the reviewer reads the item alone.
            None if forced => turn::Turn::default(),
            _ => return WorkReview::Nothing,
        };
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
        // A reviewer is a child like any: which of the user's accounts of its provider runs it
        // is a1pa's choice (`chat::switch::started`). Read before the list's lock below: the
        // choice locks the usage and the limits. Cloned: the folder outlives that lock.
        let first = self
            .convs
            .lock()
            .get(&chat.id)
            .and_then(|m| m.folders.first().cloned());
        let (pick, redirected) = match crate::redirect::resolve_inner(self, &pick) {
            Some(target) => (target, true),
            None => (
                crate::chat::switch::started::account(self, &pick, first.as_deref())
                    .unwrap_or(pick),
                false,
            ),
        };
        let child = {
            let _launch = self.subchats.launching.lock();
            self.admit_subagent(&chat.id).ok()?;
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
                r.mode = Some(Mode::Supervised);
                r.review = Some(false);
                r.reviewer = true;
                if redirected {
                    r.by_hand = true;
                }
                r.mail.push(crate::conversations::Mail::new(text));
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
        // Counted for the Analytics: a review a1pa started.
        self.tally.add_reviews(crate::tally::Reviews {
            started: 1,
            ..Default::default()
        });
        Some(child)
    }

    /// Whether conversation `id` is a1pa's reviewer of another one's turn.
    pub(crate) fn is_reviewer(&self, id: &str) -> bool {
        self.convs.lock().get(id).is_some_and(|m| m.reviewer)
    }

    /// The model that reviews conversation `id`'s turns: the settings' reviewer while its
    /// connector still offers it; on Automatic, the ready-made Reviewer (another provider's best
    /// when the user has one, `ready`), whether or not the agents see it; else the conversation's
    /// own, at its normal speed (the speed chosen is for its turns).
    fn review_pick(&self, id: &str) -> Option<Pick> {
        // Copied: the pick outlives the settings' lock.
        let set = self.config.read().review_model.clone();
        if let Some(p) = set.filter(|p| self.offered(p)) {
            return Some(p);
        }
        let own = self.pick_of(id)?;
        // Read before the settings' lock: both read the settings.
        let views = self.connector_views();
        let ready = crate::ready::resolve(
            &self.config.read(),
            crate::ready::Agent::Reviewer,
            Some(&own),
            &views,
        );
        Some(ready.map_or(Pick { speed: None, ..own }, |(pick, _)| pick))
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
