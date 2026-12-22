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

/// A page asked of the engine under a window, or one that replaces what is loaded.
// Copy: three numbers, read by value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asked {
    /// Its messages, `[from, to)`.
    pub from: u64,
    pub to: u64,
    /// What it replaces what is loaded with, once it comes (what was loaded shows until then):
    /// a window ending at this message (`Some(Some(end))`), or the end (`Some(None)`). None: a
    /// page added to what is loaded.
    pub replaces: Option<Option<u64>>,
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
    /// A window around a far message (a search hit, "Go to a message"): the messages loaded end
    /// before this one, and what is logged meanwhile does not come in (only the count follows).
    /// None: loaded to the end, following what is logged. "Go to bottom", a message sent or the
    /// way back from the scrollback load the last page again.
    pub loaded_to: Option<u64>,
    /// The page asked for a window, for its next page, or for the way back to the end: only its
    /// answer is taken in (`takes`), never one asked before the window took the place.
    pub asked: Option<Asked>,
    /// Counts the times what was loaded was replaced (a window, its way back): the lines drawn
    /// for the messages left go with them.
    pub window: u64,
    /// In the terminal's own scrollback, a message a search brings that is not loaded: asked
    /// alone (the end stays loaded), by its index; then its messages, written once (`found`).
    pub finding: Option<u64>,
    pub found: Option<BTreeMap<u64, Root>>,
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
    /// The agent's own list in the turn at work (`EngineEvent::Todos`), gone once it ends.
    pub todos: Vec<alpaa_core::Todo>,
    /// Its CLI's own subagents (`subagents`): as told, and those kept beside it once read.
    pub agents: Vec<alpaa_engine::cli_agents::CliAgent>,
    pub agents_read: bool,
}

impl Thread {
    pub(super) fn rebuild(&mut self) {
        self.items = items::items(&self.roots);
        self.mark_live();
    }

    /// The steps of the turn at work run while it runs (`activity::steps_live`), even with the
    /// agent's words after them; once it ends, their calls without a result were cut short.
    pub(super) fn mark_live(&mut self) {
        // Under a window, the turn at work is past what is loaded.
        let turn = self.turn.as_ref().filter(|_| !self.detached());
        let opener = alpaa_engine::waiting::at_work(self.began, &self.roots).map(|(at, _)| at);
        for item in &mut self.items {
            if let items::Item::Steps { first, live, .. } = item {
                *live = alpaa_engine::activity::steps_live(turn, opener, *first);
            }
        }
    }

    /// A window around a far message is loaded, not the end of the conversation.
    pub fn detached(&self) -> bool {
        self.loaded_to.is_some()
    }

    /// Held off the end: a window is loaded, or one is on its way to replace what is.
    pub fn held(&self) -> bool {
        self.detached()
            || matches!(
                self.asked,
                Some(Asked {
                    replaces: Some(Some(_)),
                    ..
                })
            )
    }

    /// Whether a page of messages from `from` is taken in: the page asked; none other while one
    /// replaces what is loaded or a window is loaded (it was for what they replaced); else any.
    pub(super) fn takes(&self, from: u64) -> bool {
        match self.asked {
            Some(a) if a.from == from => true,
            Some(Asked {
                replaces: Some(_), ..
            }) => false,
            _ => !self.detached(),
        }
    }

    pub fn running(&self) -> bool {
        matches!(
            self.turn,
            Some(TurnState::Running | TurnState::Waiting { .. })
        )
    }

    /// At work: running, never a turn waiting for a limit's end or a retry (the
    /// list's mark, as the window's and the phone's).
    pub fn at_work(&self) -> bool {
        matches!(self.turn, Some(TurnState::Running))
    }

    pub(super) fn clear_stream(&mut self) {
        self.streaming.clear();
        self.thinking.clear();
        self.stream_gen += 1;
    }
}
