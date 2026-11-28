//! A conversation as the app holds it: a few pages of its messages (never all of a conversation
//! that never ends), its items, and the state of its turn. What the engine answers is applied
//! here, in plain functions the tests drive without an engine.

use std::collections::{BTreeMap, VecDeque};

use alpaa_core::Kind;
use alpaa_engine::{Failure, TurnState};
use alpaa_memory::Root;

use super::PAGE;
use super::items::{Item, items_in};
use super::window::{arrived, belongs};

/// Items rebuilt by the latest edits that a view may still have to look at.
const GROWN: usize = 256;

#[derive(Default)]
pub struct Thread {
    /// Messages in the conversation (None: not known yet).
    pub count: Option<u64>,
    /// The conversation's memory answered (`Opened`) and its last page was asked for. False
    /// again once its pages were given back (not shown for a while): showing it opens it again.
    pub(super) opened: bool,
    pub roots: BTreeMap<u64, Root>,
    /// The first message loaded.
    pub loaded_from: u64,
    /// Where a window ends (`window`); None: loaded to the end.
    pub loaded_to: Option<u64>,
    /// Newer messages were asked for, up to this one, and have not come yet.
    pub loading_newer: Option<u64>,
    /// The page asked for above what is loaded (or a window's first page), by its first message:
    /// no other is asked for until it comes, whatever comes meanwhile.
    pub loading_older: Option<u64>,
    /// The reply and thought being written.
    pub streaming: String,
    pub thinking: String,
    /// Counts the times the reply being written started over (emptied): a view that draws it
    /// now and then knows its copy is void even if the new text is already longer.
    pub stream_gen: u64,
    pub turn: Option<TurnState>,
    /// When the turn at work began and the message it opened with, as the engine says it; once
    /// it is over, the turn that ended (its duration is kept from there).
    pub began: Option<alpaa_engine::Began>,
    /// When each turn this window saw at work began, in order (in memory only: two numbers
    /// a turn), for the durations of the turns that ended.
    pub begans: Vec<alpaa_engine::Began>,
    pub failure: Option<Failure>,
    /// The items of the messages loaded, kept up to date around what changes only.
    pub items: Vec<Item>,
    /// Counts the times the items were replaced wholesale (a window opened, the end brought
    /// back, the pages given back): a view following them edit by edit starts over then.
    pub epoch: u64,
    /// Counts the edits of `items`; `grown` names the items each one rebuilt (their text may
    /// have grown), the latest `GROWN` of them, all of those from edit `grown_from` on.
    pub rev: u64,
    pub grown: VecDeque<(u64, u64)>,
    pub grown_from: u64,
    /// The message of the user the last turn logged here started from, and whether the user
    /// had just sent it (else it left the queue on its own, or came from elsewhere).
    pub turn_start: Option<(u64, bool)>,
    /// Open in another a1pa process (the terminal): said in a quiet line, tried again until it
    /// is free. What is sent meanwhile waits in its queue, on disk.
    pub elsewhere: bool,
    /// The items are still those of what was held before (a window opened, the end brought
    /// back): they stay shown until the first page of what is held now comes, never an empty
    /// thread meanwhile. What is logged meanwhile waits among the messages.
    pub(super) replacing: bool,
    /// The coding agent's approvals in this turn, and its mode's line (`asks`).
    pub asks: super::asks::Asks,
    /// The last call ran slower than the speed it asked for: that speed, and the provider's
    /// reason (`EngineEvent::SpeedRan`); the line under the composer says it while the
    /// conversation still asks for that speed.
    pub slower: Option<(String, Option<String>)>,
    /// Where the context of its last call of each kind went (`EngineEvent::Context`), for the
    /// inspector, and the turn's for the model's button.
    pub spreads: alpaa_engine::context::Last,
    /// What its coding agent runs in the background now (`EngineEvent::Jobs`).
    pub jobs: Vec<alpaa_core::Job>,
    /// The agent's own list in the turn at work (`EngineEvent::Todos`), gone once it ends.
    pub todos: Vec<alpaa_core::Todo>,
    /// Its CLI's own subagents (`cli_agents`): as told, and those kept beside it once read.
    pub agents: Vec<alpaa_engine::cli_agents::CliAgent>,
    pub(super) agents_read: bool,
}

impl Thread {
    /// The thread holds a window, not the conversation's end.
    pub fn windowed(&self) -> bool {
        self.loaded_to.is_some()
    }

    /// The thread holds the whole conversation, from its first message to its end.
    pub fn holds_all(&self) -> bool {
        self.loaded_from == 0 && !self.windowed()
    }

    /// A turn running or settling: what the list shows at work (one waiting for a limit's end or a
    /// retry waits, possibly for hours).
    pub fn at_work(&self) -> bool {
        matches!(self.turn, Some(TurnState::Running | TurnState::Settling))
    }

    pub fn running(&self) -> bool {
        matches!(
            self.turn,
            Some(TurnState::Running | TurnState::Settling | TurnState::Waiting { .. })
        )
    }

    /// The items are still those held before a window opened (or the end came back): what
    /// they show is not where the thread stands yet.
    pub fn replacing(&self) -> bool {
        self.replacing
    }

    /// The index in `items` of the item starting at message `first`.
    pub fn item_index(&self, first: u64) -> Option<usize> {
        self.items.binary_search_by_key(&first, Item::first).ok()
    }

    /// Adds messages (a page, or what was just logged) and rebuilds the items around them only:
    /// from the one holding the message just before (a message may go on into the new ones) to
    /// the one holding the message just after (the new ones may go on into it). An event costs
    /// what it brings, never what is loaded (AGENTS.md §8).
    pub(super) fn insert(&mut self, roots: Vec<Root>) {
        let span = roots.iter().fold(None, |span: Option<(u64, u64)>, r| {
            Some(span.map_or((r.i, r.i), |(lo, hi)| (lo.min(r.i), hi.max(r.i))))
        });
        let Some((lo, hi)) = span else {
            return;
        };
        for r in roots {
            self.roots.insert(r.i, r);
        }
        if self.replacing {
            return;
        }
        let a = match lo.checked_sub(1) {
            Some(before) => {
                let a = self
                    .items
                    .partition_point(|it| it.first() <= before)
                    .saturating_sub(1);
                // A result may go back past the user's messages (and the agent's) to the steps
                // whose call it ends (`answered_steps`), and the steps that took such results
                // hold messages after those messages: the rebuild starts at them, so those
                // results go back again.
                let mut k = a;
                while k > 0
                    && matches!(
                        self.items.get(k),
                        Some(Item::User { .. } | Item::Agent { .. })
                    )
                {
                    k -= 1;
                }
                match self.items.get(k) {
                    Some(Item::Steps { last, activity, .. })
                        if k < a
                            && (activity.running() > 0
                                || self.items.get(k + 1).is_some_and(|u| *last > u.first())) =>
                    {
                        k
                    }
                    _ => a,
                }
            }
            None => 0,
        };
        let b = self
            .items
            .partition_point(|it| it.first() <= hi.saturating_add(1));
        let start = self.items.get(a).map_or(lo, |it| it.first().min(lo));
        let fresh = match self.items.get(b).map(Item::first) {
            Some(end) => items_in(&self.roots, start..end),
            None => items_in(&self.roots, start..),
        };
        self.rev += 1;
        for it in &fresh {
            self.grown.push_back((self.rev, it.first()));
        }
        while self.grown.len() > GROWN {
            if let Some((rev, _)) = self.grown.pop_front() {
                self.grown_from = rev + 1;
            }
        }
        self.items.splice(a..b, fresh);
    }

    /// The items replaced wholesale: a view following them edit by edit starts over.
    fn clear_items(&mut self) {
        self.items.clear();
        self.epoch += 1;
        self.grown.clear();
        self.grown_from = self.rev + 1;
    }

    /// Gives back the items before item `k`, and their messages.
    pub(super) fn drop_front(&mut self, k: usize) {
        let Some(cut) = self.items.get(k).map(Item::first) else {
            return;
        };
        self.items.drain(..k);
        self.roots = self.roots.split_off(&cut);
        self.loaded_from = cut;
        // A page asked for above is no longer next to what is held: it will be dropped.
        self.loading_older = None;
    }

    /// Gives back item `k` and the ones after it: the thread holds a window from now on.
    pub(super) fn drop_back(&mut self, k: usize) {
        let Some(cut) = self.items.get(k).map(Item::first) else {
            return;
        };
        self.items.truncate(k);
        drop(self.roots.split_off(&cut));
        self.loaded_to = Some(cut);
        self.loading_newer = None;
    }

    /// The conversation's memory answered: what to load, the last page less what is there
    /// already (messages logged while it opened, a branch's first message).
    pub(super) fn opened(&mut self, count: u64) -> Option<(u64, u64)> {
        self.count = Some(self.count.unwrap_or(0).max(count));
        if self.opened {
            return None;
        }
        self.opened = true;
        let first = self.roots.keys().next().copied();
        let from = count.saturating_sub(PAGE).min(first.unwrap_or(u64::MAX));
        let to = first.unwrap_or(count).min(count);
        self.loaded_from = from;
        self.loaded_to = None;
        self.loading_newer = None;
        if from >= to {
            return None;
        }
        self.loading_older = Some(from);
        Some((from, to))
    }

    /// A page asked for came. None: it is dropped (asked for before the thread moved, or gave
    /// its pages back); else whether it came above what was loaded.
    pub(super) fn page(&mut self, from: u64, roots: Vec<Root>) -> Option<bool> {
        // The page asked for above came: another may be asked for, whatever came before it.
        if self.loading_older == Some(from) {
            self.loading_older = None;
        }
        let span = roots.first().zip(roots.last()).map(|(a, b)| (a.i, b.i));
        // While what was held stays shown, only the first page of what is held now counts:
        // another, asked for before, would end it early and leave a gap.
        if !self.opened || !belongs(self, span) || (self.replacing && from != self.loaded_from) {
            return None;
        }
        let older = from < self.loaded_from || (self.roots.is_empty() && from > 0);
        arrived(self, from);
        if self.replacing {
            // The first page of what is held now: what was held before goes, what was logged
            // meanwhile stays.
            self.replacing = false;
            let (start, end) = (self.loaded_from, self.loaded_to);
            self.roots
                .retain(|i, _| *i >= start && end.is_none_or(|end| *i < end));
            for r in roots {
                self.roots.insert(r.i, r);
            }
            self.clear_items();
            self.items = items_in(&self.roots, ..);
        } else {
            self.insert(roots);
        }
        self.loaded_from = self.loaded_from.min(from);
        Some(older)
    }

    /// Messages logged now: the user's, replies, steps. Shown (`shown_now`), opened, or holding
    /// messages already, the thread takes them in (a window holds what it holds: what comes
    /// after it loads with its pages); else only the count moves, and opening it loads them.
    /// `sent`: the user sent a message here a moment ago. Says whether a message of the user
    /// started a turn.
    pub(super) fn logged(&mut self, roots: Vec<Root>, shown_now: bool, sent: bool) -> bool {
        // What it holds already (logged before it opened) goes on without a gap.
        let shown = shown_now || self.opened || !self.roots.is_empty();
        let mut starts = Vec::new();
        for (k, r) in roots.iter().enumerate() {
            self.count = Some(self.count.unwrap_or(0).max(r.i + 1));
            let before = match k.checked_sub(1) {
                Some(p) => Some(&roots[p]),
                None => r.i.checked_sub(1).and_then(|p| self.roots.get(&p)),
            };
            let goes_on = before.is_some_and(|p| p.more && p.kind == Kind::User);
            if r.kind == Kind::User && !goes_on {
                starts.push(r.i);
            }
        }
        // One message of the user starts a turn; many logged at once are a conversation's past
        // (a demo, an import), shown as it is.
        let start = match starts[..] {
            [i] => Some(i),
            _ => None,
        };
        if let Some(i) = start {
            self.turn_start = Some((i, sent));
        }
        // What the call wrote is logged: its live text goes. Mail logged meanwhile (a command
        // the user ran, a report) is no part of the reply being written, which stays.
        if roots
            .iter()
            .any(|r| !matches!(r.kind, Kind::User | Kind::Work))
        {
            self.streaming.clear();
            self.thinking.clear();
            self.stream_gen += 1;
        }
        if shown {
            let to = self.loaded_to;
            let kept: Vec<Root> = roots
                .into_iter()
                .filter(|r| to.is_none_or(|to| r.i < to))
                .collect();
            self.insert(kept);
        }
        start.is_some()
    }

    /// Gives back every page: shown again, the conversation opens again and loads its end.
    pub(super) fn unload_all(&mut self) {
        self.roots.clear();
        self.clear_items();
        self.replacing = false;
        self.opened = false;
        self.loaded_from = 0;
        self.loaded_to = None;
        self.loading_newer = None;
        self.loading_older = None;
    }
}

#[cfg(test)]
#[path = "thread_tests.rs"]
mod tests;
