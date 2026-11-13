//! Going to a message in the terminal (Ctrl+G, the palette): the messages the user sent in the
//! conversation shown (`alpaa_engine::goto`), found by the words typed in the dialog's filter,
//! read on the host a pause after the last key, the newest first. Enter (or a click) opens the
//! thread on the one highlighted, Ctrl+C copies it as it was logged, and Ctrl+E edits it in a
//! dialog of its own (not in a room, which never branches): Enter there sends it on a branch cut
//! before it, its files with it (AGENTS.md §3, "Messages"). What is typed in an edit is kept at
//! each key, so however its dialog closes, the same message edited again finds it.

use std::cell::Cell;
use std::time::{Duration, Instant};

use alpaa_engine::conversations::Meta;
use alpaa_engine::goto::{Sents, looks_for};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::App;
use super::dialog_keys::edit_field;
use super::overlay::Overlay;
use crate::composer::Composer;
use crate::port::Port;

/// How long typing in the filter pauses before the messages are read again: a word typed reads
/// them once, not at each letter.
const PAUSE: Duration = Duration::from_millis(150);
/// While the index catches up (or the host did not answer), the messages are read again this
/// often.
const AGAIN: Duration = Duration::from_secs(1);

/// What is done with a message's text once the host gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WithText {
    Copy,
    Edit,
}

/// The dialog of the messages to go to.
pub struct GotoDialog {
    /// The conversation it lists: the one shown when it opened.
    pub id: String,
    pub filter: Composer,
    /// The latest answer, and the words it was for; None until the first comes.
    pub found: Option<(Sents, String)>,
    pub sel: usize,
    /// When the words typed are looked for: a pause after the last key, or a moment while the
    /// index catches up.
    due: Option<Instant>,
    /// A look was asked and its answer has not come yet.
    waiting: bool,
    /// Enter came while a look was due or on its way: its first message is gone to once it comes.
    take_first: bool,
    /// A message's text asked of the host (its number, the message's first id, what for).
    pub text_asked: Option<(u64, u64, WithText)>,
}

impl GotoDialog {
    pub fn due_at(&self) -> Option<Instant> {
        self.due
    }

    /// Words typed (or pasted) in the filter: looked for a pause after.
    pub fn typed(&mut self, now: Instant) {
        self.due = Some(now + PAUSE);
    }

    /// Whether the answer shown looked for words (two letters at least): it then says so when
    /// nothing holds them.
    pub fn searched(&self) -> bool {
        self.found.as_ref().is_some_and(|(_, w)| looks_for(w))
    }
}

/// A message sent, edited in a dialog: sending makes a branch cut before it.
pub struct EditDialog {
    pub id: String,
    /// The message's first id: where the branch is cut.
    pub first: u64,
    pub input: Composer,
    /// What ends the message as it was logged: its files (a blank line, then each file), sent
    /// with the words edited, and their names, shown. Empty for a message of words alone.
    pub files: String,
    pub names: Vec<String>,
    /// The field's width when last drawn: its lines, for up and down.
    pub width: Cell<usize>,
    /// The branch asked for (ms since the epoch): Enter waits for it.
    pub sending: Option<i64>,
    /// What came back for the last send, when no branch did.
    pub missed: Option<Missed>,
}

/// Why no branch came back for an edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missed {
    /// The host did not answer (it was changing): Enter asks again.
    NoAnswer,
    /// The engine made none (the conversation is gone, or never branches).
    Refused,
}

/// A message's own words, what ends it (its files), and their names, as the window's edit splits
/// them.
fn split(text: &str) -> (&str, &str, Vec<String>) {
    match alpaa_engine::sent_files::split(text) {
        // Owned: the names, a few short ones, shown by the dialog.
        Some(s) => (
            &text[..s.words],
            &text[s.words..],
            s.files
                .iter()
                .map(|f| text[f.name.clone()].to_string())
                .collect(),
        ),
        None => (text, "", Vec::new()),
    }
}

impl<P: Port> App<P> {
    pub(super) fn open_goto(&mut self) {
        // Copied: the dialog names the conversation it lists.
        let Some(id) = self.current.clone() else {
            return;
        };
        self.overlay = Some(Overlay::Goto(GotoDialog {
            id,
            filter: Composer::default(),
            found: None,
            sel: 0,
            due: None,
            waiting: false,
            take_first: false,
            text_asked: None,
        }));
        self.look_goto();
    }

    /// Asks the host for the messages holding the words in the filter, under a new number: an
    /// earlier answer, come late, is dropped.
    fn look_goto(&mut self) {
        let Some(Overlay::Goto(d)) = &mut self.overlay else {
            return;
        };
        d.due = None;
        d.waiting = true;
        self.goto_asked += 1;
        self.port
            .sent_in(&d.id, d.filter.text.trim(), self.goto_asked);
    }

    /// The answer to look `n` (the words it was for, as asked); while the index catches up, the
    /// same words are read again in a moment.
    pub(super) fn goto_found(&mut self, n: u64, words: String, found: Sents) {
        let Some(Overlay::Goto(d)) = &mut self.overlay else {
            return;
        };
        if n != self.goto_asked {
            return;
        }
        let again = d.found.as_ref().is_some_and(|(_, w)| *w == words);
        if !again {
            d.sel = 0;
        }
        d.sel = d.sel.min(found.items.len().saturating_sub(1));
        if found.partial && d.due.is_none() {
            d.due = Some(Instant::now() + AGAIN);
        }
        d.found = Some((found, words));
        d.waiting = false;
        if std::mem::take(&mut d.take_first) {
            self.goto_now();
        }
    }

    /// The words typed are looked for once the pause after the last key is over.
    pub(super) fn goto_tick(&mut self, now: Instant) {
        if let Some(Overlay::Goto(d)) = &self.overlay
            && d.due.is_some_and(|at| now >= at)
        {
            self.look_goto();
        }
    }

    pub(super) fn goto_key(&mut self, k: KeyEvent, ctrl: bool) {
        let Some(Overlay::Goto(d)) = &mut self.overlay else {
            return;
        };
        let n = d.found.as_ref().map_or(0, |(f, _)| f.items.len());
        let fresh = d
            .found
            .as_ref()
            .is_some_and(|(_, w)| *w == d.filter.text.trim());
        match k.code {
            KeyCode::Up | KeyCode::BackTab => d.sel = d.sel.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => d.sel = (d.sel + 1).min(n.saturating_sub(1)),
            KeyCode::Esc => self.overlay = None,
            // Words whose look is still due: the first message it finds, once it comes (never one
            // found for older words), asked at once.
            KeyCode::Enter if !fresh => {
                d.take_first = true;
                if !d.waiting {
                    self.look_goto();
                }
            }
            KeyCode::Enter => self.goto_now(),
            KeyCode::Char('c') if ctrl => self.ask_text(WithText::Copy),
            KeyCode::Char('e') if ctrl => self.ask_text(WithText::Edit),
            _ => {
                if edit_field(&mut d.filter, k, ctrl) {
                    d.typed(Instant::now());
                }
            }
        }
    }

    /// A row clicked: the thread opens on it, whatever look is due.
    pub(super) fn goto_click(&mut self, k: usize) {
        if let Some(Overlay::Goto(d)) = &mut self.overlay {
            d.sel = k;
            d.take_first = false;
        }
        self.goto_now();
    }

    /// The message highlighted: its conversation and first id.
    fn goto_highlighted(&self) -> Option<(String, u64)> {
        let Some(Overlay::Goto(d)) = &self.overlay else {
            return None;
        };
        let m = d.found.as_ref()?.0.items.get(d.sel)?;
        // Owned: the dialog closes, the id leaves it.
        Some((d.id.clone(), m.first))
    }

    /// The thread opens on the message highlighted; the dialog closes.
    fn goto_now(&mut self) {
        let Some((id, first)) = self.goto_highlighted() else {
            return;
        };
        self.overlay = None;
        self.reveal(&id, first);
    }

    /// Whether conversation `id` takes an edit: a room never branches.
    pub fn edits_in(&self, id: &str) -> bool {
        self.meta(id).is_some_and(|m| m.room.is_none())
    }

    /// The highlighted message's text asked of the host, to copy it or edit it once it comes.
    fn ask_text(&mut self, with: WithText) {
        let Some((id, first)) = self.goto_highlighted() else {
            return;
        };
        if with == WithText::Edit && !self.edits_in(&id) {
            return;
        }
        self.goto_asked += 1;
        let n = self.goto_asked;
        if let Some(Overlay::Goto(d)) = &mut self.overlay {
            d.text_asked = Some((n, first, with));
        }
        self.port.sent_text(&id, first, n);
    }

    /// A message's text, the answer to ask `n`: copied (the dialog stays), or edited in a dialog
    /// of its own (what an earlier edit of it typed comes back).
    pub(super) fn goto_text(&mut self, n: u64, text: Option<String>) {
        let Some(Overlay::Goto(d)) = &mut self.overlay else {
            return;
        };
        let Some((_, first, with)) = d.text_asked.filter(|(a, _, _)| *a == n) else {
            return;
        };
        d.text_asked = None;
        let Some(text) = text else {
            return;
        };
        if with == WithText::Copy {
            self.copied = Some(text);
            return;
        }
        // Copied: the edit names the conversation.
        let id = d.id.clone();
        let (words, files, names) = split(&text);
        let typed = self
            .edits_typed
            .get(&id)
            .filter(|(at, _)| *at == first)
            .map(|(_, t)| t.as_str());
        let input = Composer::with(typed.unwrap_or(words));
        self.reveal(&id, first);
        self.overlay = Some(Overlay::EditSent(EditDialog {
            // Owned: the dialog keeps the message's files with the edit.
            files: files.to_string(),
            names,
            id,
            first,
            input,
            width: Cell::new(1),
            sending: None,
            missed: None,
        }));
    }

    /// A key in the edit's dialog: Enter sends it on a branch (Shift, Alt or Ctrl+J, a new line),
    /// Escape or Ctrl+C closes it. What it holds is kept at each key.
    pub(super) fn edit_sent_key(&mut self, k: KeyEvent, ctrl: bool) {
        let new_line = k
            .modifiers
            .intersects(KeyModifiers::SHIFT | KeyModifiers::ALT);
        let Some(Overlay::EditSent(d)) = &mut self.overlay else {
            return;
        };
        match k.code {
            KeyCode::Esc => self.overlay = None,
            KeyCode::Char('c') if ctrl => self.overlay = None,
            // A branch asked for: nothing more until it comes.
            _ if d.sending.is_some() => {}
            KeyCode::Enter if new_line => {
                d.input.insert("\n");
                self.keep_edit_typed();
            }
            KeyCode::Char('j') if ctrl => {
                d.input.insert("\n");
                self.keep_edit_typed();
            }
            KeyCode::Enter => self.send_edit_sent(),
            KeyCode::Up => {
                d.input.up(d.width.get());
            }
            KeyCode::Down => {
                d.input.down(d.width.get());
            }
            _ => {
                if edit_field(&mut d.input, k, ctrl) {
                    self.keep_edit_typed();
                }
            }
        }
    }

    /// What the edit's dialog holds, kept for its message until another message of the
    /// conversation is edited or the edit is sent.
    pub(super) fn keep_edit_typed(&mut self) {
        if let Some(Overlay::EditSent(d)) = &self.overlay {
            // Owned: kept past the dialog (an id and the words typed), at each key, so that no
            // way of closing it loses them.
            self.edits_typed
                .insert(d.id.clone(), (d.first, d.input.text.clone()));
        }
    }

    /// The words edited, with the message's files, go on a branch cut before it, asked of the
    /// host off the screen's thread; the dialog waits for it.
    fn send_edit_sent(&mut self) {
        let Some(Overlay::EditSent(d)) = &mut self.overlay else {
            return;
        };
        let words = alpaa_engine::conversations::as_sent(&d.input.text);
        if words.is_empty() && d.files.is_empty() {
            return;
        }
        // Allocated: the message as it goes, its words then its files.
        let text = format!("{words}{}", d.files);
        d.sending = Some(alpaa_engine::conversations::now_ms());
        d.missed = None;
        self.port.branch(&d.id, d.first, text);
    }

    /// The branch of message `first` of `from` an edit asked for: shown, the edit done. No answer
    /// (the host was changing): one made meanwhile, found in the list, opens all the same, else
    /// the dialog says so and takes Enter again. None made: the dialog says so.
    pub(super) fn branched(&mut self, from: String, first: u64, made: Option<Option<Box<Meta>>>) {
        let Some(Overlay::EditSent(d)) = &mut self.overlay else {
            return;
        };
        if d.id != from || d.first != first {
            return;
        }
        let since = d.sending.take().unwrap_or(0);
        // Owned: the new conversation's meta joins the list.
        let made = match made {
            Some(Some(meta)) => Some(*meta),
            Some(None) => {
                d.missed = Some(Missed::Refused);
                return;
            }
            None => self
                .list
                .iter()
                .filter(|m| {
                    m.parent
                        .as_ref()
                        .is_some_and(|p| p.id == from && p.at == first)
                        && m.created >= since
                })
                .max_by_key(|m| m.created)
                .cloned(),
        };
        let Some(meta) = made else {
            if let Some(Overlay::EditSent(d)) = &mut self.overlay {
                d.missed = Some(Missed::NoAnswer);
            }
            return;
        };
        self.edits_typed.remove(&from);
        self.overlay = None;
        let id = meta.id.clone();
        if !self.list.iter().any(|m| m.id == id) {
            self.list.insert(0, meta);
        }
        // The edit sent from here: its turn may call the user back.
        self.sent_from_here(&id);
        self.select(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::split;

    /// An edit holds a message's own words; its files go with the branch as they were.
    #[test]
    fn an_edit_keeps_the_messages_files_apart() {
        let text = "Look at this\n\nnotes.txt:\n```file\nthe host\n```";
        assert_eq!(
            split(text),
            (
                "Look at this",
                "\n\nnotes.txt:\n```file\nthe host\n```",
                vec!["notes.txt".to_string()]
            )
        );
        assert_eq!(split("Words alone"), ("Words alone", "", Vec::new()));
    }
}
