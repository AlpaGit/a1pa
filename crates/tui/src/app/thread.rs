//! A conversation as the terminal knows it: its messages loaded, what is being written, where the
//! thread is scrolled.

use std::collections::BTreeMap;

use alpaa_core::Mode;
use alpaa_engine::{Failure, Root, TurnState};

use crate::items::{self, Item};

/// Where the thread is scrolled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scroll {
    /// At the end, following what comes.
    pub follow: bool,
    /// Else, the line at the top: an item and a line in it, so that what arrives above or below
    /// never moves what the user reads.
    pub anchor: Option<(u64, usize)>,
    /// Lines to move by at the next drawing (keys and the wheel).
    pub delta: isize,
    /// A turn sent from here, by the index its first message takes: while following, the view
    /// starts at that message (AGENTS.md §3, "Streaming") until what follows it fills the screen.
    pub turn: Option<u64>,
}

impl Default for Scroll {
    fn default() -> Scroll {
        Scroll {
            follow: true,
            anchor: None,
            delta: 0,
            turn: None,
        }
    }
}

/// A conversation as the terminal knows it.
#[derive(Default)]
pub struct Thread {
    /// Messages in the conversation (None: not opened yet).
    pub count: Option<u64>,
    pub roots: BTreeMap<u64, Root>,
    /// Its last page of messages was asked for (messages logged before that, by a turn that
    /// ran in the background, are not its history).
    pub history: bool,
    pub loaded_from: u64,
    pub loading_older: bool,
    pub items: Vec<Item>,
    /// The reply and thought being written.
    pub streaming: String,
    pub thinking: String,
    /// Counts the times the reply being written started over.
    pub stream_gen: u64,
    pub turn: Option<TurnState>,
    /// When the turn at work began and the message it opened with, as the engine says it; once
    /// it is over, the turn that ended (its duration is kept from there).
    pub began: Option<alpaa_engine::Began>,
    /// When each turn this terminal saw at work began, in order (in memory only), for the
    /// durations of the turns that ended.
    pub begans: Vec<alpaa_engine::Began>,
    pub failure: Option<Failure>,
    /// The last automatic switch, said before message `at`.
    pub switched: Option<(u64, String)>,
    /// Open in another a1pa process: shown here once it is free.
    pub elsewhere: bool,
    /// The coding agent could not work in the mode asked and works in this one, said before
    /// message `at`.
    pub ran_in: Option<(u64, Mode)>,
    /// The last call ran slower than the speed it asked for: that speed, and the provider's
    /// reason; the status line says it while the conversation still asks for it.
    pub slower: Option<(String, Option<String>)>,
    /// Where the context of its last call of each kind went (`EngineEvent::Context`), for its
    /// dialog.
    pub spreads: alpaa_engine::context::Last,
    pub scroll: Scroll,
    /// A message to bring into view (a search hit), by its index.
    pub reveal: Option<u64>,
    /// What its coding agent runs in the background now (`EngineEvent::Jobs`).
    pub jobs: Vec<alpaa_core::Job>,
}

impl Thread {
    pub(super) fn rebuild(&mut self) {
        self.items = items::items(&self.roots);
        self.mark_live();
    }

    /// The last steps are the turn at work while it runs: their calls without a result run,
    /// and once it ends, they were cut short.
    pub(super) fn mark_live(&mut self) {
        let running = alpaa_engine::activity::live(self.turn.as_ref());
        let last = self.items.len().saturating_sub(1);
        for (k, item) in self.items.iter_mut().enumerate() {
            if let items::Item::Steps { live, .. } = item {
                *live = running && k == last;
            }
        }
    }

    pub fn running(&self) -> bool {
        matches!(
            self.turn,
            Some(TurnState::Running | TurnState::Settling | TurnState::Waiting { .. })
        )
    }

    /// At work: running or settling, never a turn waiting for a limit's end or a retry (the
    /// list's mark, as the window's and the phone's).
    pub fn at_work(&self) -> bool {
        matches!(self.turn, Some(TurnState::Running | TurnState::Settling))
    }

    pub(super) fn clear_stream(&mut self) {
        self.streaming.clear();
        self.thinking.clear();
        self.stream_gen += 1;
    }
}
