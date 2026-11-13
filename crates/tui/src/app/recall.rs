//! The history in the terminal (Ctrl+R where no reconnection is offered, the palette): the
//! messages the user sent, from any conversation, and the texts cleared from the field
//! (`alpaa_engine::history`), found by the words typed in its filter, read on the host a pause
//! after the last key, the newest first. Enter puts the one highlighted in the composer after
//! what it holds, never over it. A run of deletions that empties the composer gives what it held
//! to the history (`kept_if_emptied`).

use std::time::{Duration, Instant};

use alpaa_engine::history::Recall;
use crossterm::event::{KeyCode, KeyEvent};

use super::App;
use super::dialog_keys::edit_field;
use super::overlay::Overlay;
use crate::composer::Composer;
use crate::port::Port;

/// How long typing in the filter pauses before the history is read again: a word typed reads it
/// once, not at each letter.
const PAUSE: Duration = Duration::from_millis(150);

/// The history's dialog.
pub struct RecallDialog {
    pub filter: Composer,
    /// The latest answer; None until the first comes.
    pub found: Option<Recall>,
    pub sel: usize,
    /// When the words typed are looked for: a pause after the last key.
    due: Option<Instant>,
    /// A look was asked and its answer has not come yet.
    waiting: bool,
    /// Enter came while a look was due or on its way: its first text goes back once it comes.
    take_first: bool,
}

impl RecallDialog {
    pub fn due_at(&self) -> Option<Instant> {
        self.due
    }

    /// Words typed (or pasted) in the filter: looked for a pause after.
    pub fn typed(&mut self, now: Instant) {
        self.due = Some(now + PAUSE);
    }
}

impl<P: Port> App<P> {
    pub(super) fn open_recall(&mut self) {
        if self.current.is_none() {
            return;
        }
        self.overlay = Some(Overlay::Recall(RecallDialog {
            filter: Composer::default(),
            found: None,
            sel: 0,
            due: None,
            waiting: false,
            take_first: false,
        }));
        self.look_back();
    }

    /// Asks the host for the history of the words in the filter, under a new number: an
    /// earlier answer, come late, is dropped.
    fn look_back(&mut self) {
        let Some(Overlay::Recall(d)) = &mut self.overlay else {
            return;
        };
        d.due = None;
        d.waiting = true;
        self.recall_asked += 1;
        self.port.recall(d.filter.text.trim(), self.recall_asked);
    }

    /// The history's answer to look `n`.
    pub(super) fn recall_found(&mut self, n: u64, found: Recall) {
        let Some(Overlay::Recall(d)) = &mut self.overlay else {
            return;
        };
        if n != self.recall_asked {
            return;
        }
        d.found = Some(found);
        d.sel = 0;
        d.waiting = false;
        if d.take_first {
            self.recall_now();
        }
    }

    /// The words typed are looked for once the pause after the last key is over.
    pub(super) fn recall_tick(&mut self, now: Instant) {
        if let Some(Overlay::Recall(d)) = &self.overlay
            && d.due.is_some_and(|at| now >= at)
        {
            self.look_back();
        }
    }

    pub(super) fn recall_key(&mut self, k: KeyEvent, ctrl: bool) {
        let Some(Overlay::Recall(d)) = &mut self.overlay else {
            return;
        };
        let n = d.found.as_ref().map_or(0, |f| f.items.len());
        match k.code {
            KeyCode::Up => d.sel = d.sel.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => d.sel = (d.sel + 1).min(n.saturating_sub(1)),
            KeyCode::Esc => self.overlay = None,
            // Words whose look is still due: the first text it finds, once it comes (never one
            // found for older words), asked at once.
            KeyCode::Enter if d.due.is_some() || d.waiting => {
                d.take_first = true;
                if d.due.is_some() {
                    self.look_back();
                }
            }
            KeyCode::Enter => self.recall_now(),
            _ => {
                if edit_field(&mut d.filter, k, ctrl) {
                    d.typed(Instant::now());
                }
            }
        }
    }

    /// The text highlighted, back in the composer; the dialog closes.
    fn recall_now(&mut self) {
        let Some(Overlay::Recall(d)) = &self.overlay else {
            return;
        };
        let back = d.found.as_ref().and_then(|f| f.items.get(d.sel));
        // Owned: the text leaves the dialog, which closes.
        let back = back.map(|r| r.text.clone());
        self.overlay = None;
        if let Some(back) = back {
            self.put_recalled(&back);
        }
    }

    /// `back` in the composer of the conversation shown, after what it holds (never over it, the
    /// rule every interface follows); the keys go to the composer.
    fn put_recalled(&mut self, back: &str) {
        // Copied: the drafts' map and the save each name the conversation.
        let Some(id) = self.current.clone() else {
            return;
        };
        let c = self.drafts.entry(id.clone()).or_default();
        let text = alpaa_engine::history::joined(&c.text, back);
        c.replace(&text);
        self.focus = super::Focus::Composer;
        self.typed(&id);
    }

    /// After an edit of conversation `id`'s composer: a run of deletions that emptied it gives
    /// what it held to the history, when it is long enough to recall (the engine keeps it).
    pub(super) fn kept_if_emptied(&mut self, id: &str) {
        let min = alpaa_engine::history::CLEARED_MIN;
        if let Some(text) = self
            .drafts
            .get_mut(id)
            .and_then(Composer::emptied)
            .filter(|t| t.trim().chars().count() >= min)
        {
            self.port.keep_cleared(text);
        }
    }
}
