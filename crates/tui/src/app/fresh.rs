//! Starting fresh with the key points (`alpaa_engine::fresh`), in a dialog over the thread: the
//! brief the conversation's model writes comes into an editable field as it is written (the cursor
//! the user moved stays there); Enter starts the new conversation with it (Shift+Enter or
//! Alt+Enter, a new line), Escape stops a brief being written (what it wrote stays) and closes
//! otherwise, as the side question's does, Ctrl+R writes it again while the field holds nothing
//! typed. Typing takes it over: the brief stops where it was. What
//! the user typed is kept as it is typed, so the dialog finds it again however it closed
//! (AGENTS.md §3: nothing typed is lost); a brief written for the conversation as it is now shows
//! again without being asked twice.

use alpaa_engine::fresh::{Brief, BriefUpdate};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::dialog_keys::edit_field;
use super::{App, Overlay};
use crate::composer::Composer;
use crate::port::{Fresh, Port};

/// The dialog: the conversation it starts fresh from, its field, whether the user typed in it
/// (what the engine tells no longer replaces it then), when its new conversation was asked for
/// (Enter waits for it; milliseconds since the epoch), whether none came, and the field's width
/// when last drawn (its lines, for up and down).
pub struct FreshDialog {
    pub id: String,
    pub input: Composer,
    pub typed: bool,
    pub starting: Option<i64>,
    pub missed: bool,
    pub width: std::cell::Cell<usize>,
}

impl FreshDialog {
    /// Whether the field holds words the user typed (which "write again" would replace).
    pub fn holds_typed(&self) -> bool {
        self.typed && !self.input.is_empty()
    }
}

impl<P: Port> App<P> {
    /// Opens the dialog for the conversation shown: what the user typed there before, else a
    /// brief being written or written for the conversation as it is now, else one asked now.
    pub(super) fn open_fresh(&mut self) {
        let Some(id) = self.current.clone() else {
            return;
        };
        let mut d = FreshDialog {
            // Copied: the dialog names its conversation.
            id: id.clone(),
            input: Composer::default(),
            typed: false,
            starting: None,
            missed: false,
            width: std::cell::Cell::new(1),
        };
        let count = self.threads.get(&id).and_then(|t| t.count);
        if let Some(text) = self.fresh_typed.get(&id) {
            d.input.replace(text);
            d.typed = true;
        } else {
            match self.briefs.get(&id) {
                Some(b) if b.shows(count) => d.input.replace(&b.text),
                _ => self.ask_brief(&id),
            }
        }
        self.overlay = Some(Overlay::Fresh(d));
    }

    /// A brief asked for `id`: the field empties, the model's words come into it.
    fn ask_brief(&mut self, id: &str) {
        let at = self.threads.get(id).and_then(|t| t.count);
        // The map keeps its key (an id, once per brief).
        self.briefs.insert(id.to_string(), Brief::asked(at));
        self.port.fresh(id, Fresh::Brief);
    }

    /// What the engine tells of the brief of `id`: its words go into the dialog's field, unless
    /// the user typed there; a cursor the user moved off the end stays where it is.
    pub(super) fn brief_update(&mut self, id: String, update: BriefUpdate) {
        let shown = matches!(&self.overlay, Some(Overlay::Fresh(d)) if d.id == id && !d.typed);
        let brief = self.briefs.entry(id).or_insert_with(|| Brief::asked(None));
        brief.apply(update);
        if shown
            && let Some(Overlay::Fresh(d)) = &mut self.overlay
            && d.input.text != brief.text
        {
            let at = d.input.cursor;
            let follows = at == d.input.text.len() || !brief.text.starts_with(&d.input.text);
            d.input.replace(&brief.text);
            if !follows {
                d.input.cursor = at;
            }
        }
    }

    /// The engine this terminal speaks to changed: a brief it was writing tells no more, so one
    /// still shown as being written is stopped (written again on a gesture).
    pub(super) fn briefs_relinked(&mut self) {
        for b in self.briefs.values_mut().filter(|b| b.writing()) {
            b.apply(BriefUpdate::Failed(None));
        }
    }

    /// The brief of the dialog's conversation, as the engine told it.
    pub fn fresh_brief(&self) -> Option<&Brief> {
        match &self.overlay {
            Some(Overlay::Fresh(d)) => self.briefs.get(&d.id),
            _ => None,
        }
    }

    /// The dialog closes: a brief being written stops.
    fn close_fresh(&mut self) {
        if let Some(Overlay::Fresh(d)) = self.overlay.take()
            && self.briefs.get(&d.id).is_some_and(Brief::writing)
        {
            self.port.fresh(&d.id, Fresh::Stop);
        }
    }

    /// A key in the dialog.
    pub(super) fn fresh_key(&mut self, k: KeyEvent, ctrl: bool) {
        let shift_or_alt = k
            .modifiers
            .intersects(KeyModifiers::SHIFT | KeyModifiers::ALT);
        let Some(Overlay::Fresh(d)) = &mut self.overlay else {
            return;
        };
        // Copied: the dialog's conversation, past its borrow.
        let id = d.id.clone();
        let writing = self.briefs.get(&id).is_some_and(Brief::writing);
        match k.code {
            // A first Escape stops the brief being written, what it wrote kept; a second closes.
            // Ctrl+C does what Escape does here, never stops the conversation nor quits. Closed
            // while its new conversation is asked for, that one still opens when it comes.
            KeyCode::Esc | KeyCode::Char('c')
                if (k.code == KeyCode::Esc || ctrl) && writing && d.starting.is_none() =>
            {
                self.port.fresh(&id, Fresh::Stop);
                // Stopped here at once, as the engine will say: a second Escape before its word
                // closes.
                if let Some(b) = self.briefs.get_mut(&id) {
                    b.apply(BriefUpdate::Failed(None));
                }
            }
            KeyCode::Esc => self.close_fresh(),
            KeyCode::Char('c') if ctrl => self.close_fresh(),
            // Its new conversation asked for: nothing more until it comes.
            _ if d.starting.is_some() => {}
            KeyCode::Enter if shift_or_alt => {
                d.input.insert("\n");
                self.typed_in_brief();
            }
            KeyCode::Enter => {
                if d.input.is_empty() {
                    return;
                }
                d.starting = Some(alpaa_engine::conversations::now_ms());
                d.missed = false;
                if writing {
                    self.port.fresh(&id, Fresh::Stop);
                }
                // Owned: the brief travels to the engine; the new conversation comes back.
                let brief = d.input.text.trim().to_string();
                self.port.fresh(&id, Fresh::Start(brief));
            }
            // Written again, over nothing the user typed: the model's words fill the field.
            KeyCode::Char('r')
                if ctrl
                    && self
                        .briefs
                        .get(&id)
                        .is_none_or(|b| b.again(d.holds_typed())) =>
            {
                self.fresh_typed.remove(&id);
                d.input = Composer::default();
                d.typed = false;
                self.ask_brief(&id);
            }
            KeyCode::Up => {
                d.input.up(d.width.get());
            }
            KeyCode::Down => {
                d.input.down(d.width.get());
            }
            _ => {
                if edit_field(&mut d.input, k, ctrl) {
                    self.typed_in_brief();
                }
            }
        }
    }

    /// The user typed in the brief: it is theirs, kept as typed, and a brief being written stops.
    pub(super) fn typed_in_brief(&mut self) {
        self.keystroke(std::time::Instant::now());
        let Some(Overlay::Fresh(d)) = &mut self.overlay else {
            return;
        };
        let first = !d.typed;
        d.typed = true;
        if d.input.text.trim().is_empty() {
            self.fresh_typed.remove(&d.id);
        } else {
            // Owned: kept past the dialog (an id and the words typed), at each key, so that no
            // way of closing it loses them.
            self.fresh_typed.insert(d.id.clone(), d.input.text.clone());
        }
        if first && self.briefs.get(&d.id).is_some_and(Brief::writing) {
            self.port.fresh(&d.id, Fresh::Stop);
        }
    }

    /// The new conversation started from `from`, by its id (None: no answer in time; one made
    /// meanwhile, found in the list, opens all the same, else the dialog says so and takes keys
    /// again, its text as it was).
    pub(super) fn fresh_started(&mut self, from: String, made: Option<String>) {
        let asked = match &self.overlay {
            Some(Overlay::Fresh(d)) if d.id == from => d.starting,
            _ => None,
        };
        // Owned: the id opened past the list's borrow.
        let made = made.or_else(|| {
            let since = asked?;
            self.list
                .iter()
                .filter(|m| m.carries_on.as_deref() == Some(from.as_str()) && m.created >= since)
                .max_by_key(|m| m.created)
                .map(|m| m.id.clone())
        });
        let Some(made) = made else {
            if let Some(Overlay::Fresh(d)) = &mut self.overlay
                && d.id == from
            {
                d.starting = None;
                d.missed = true;
            }
            return;
        };
        self.fresh_typed.remove(&from);
        self.briefs.remove(&from);
        if matches!(&self.overlay, Some(Overlay::Fresh(d)) if d.id == from) {
            self.overlay = None;
        }
        self.select(&made);
    }

    /// The conversation the one shown carries on from, then the one that carries it on: each,
    /// when there is one and it is out of the trash.
    pub fn fresh_links(
        &self,
    ) -> (
        Option<&alpaa_engine::conversations::Meta>,
        Option<&alpaa_engine::conversations::Meta>,
    ) {
        let Some(id) = self.current.as_deref() else {
            return (None, None);
        };
        let from = self
            .meta(id)
            .and_then(|m| m.carries_on.as_deref())
            .and_then(|from| self.meta(from))
            .filter(|m| m.trashed.is_none());
        (from, alpaa_engine::fresh::next_of(&self.list, id))
    }

    /// Opens the conversation the one shown carries on from (`next`: the one that carries it on).
    pub(super) fn open_fresh_link(&mut self, next: bool) {
        let (from, on) = self.fresh_links();
        // Owned: the selection takes the id past the list's borrow.
        if let Some(id) = if next { on } else { from }.map(|m| m.id.clone()) {
            self.select(&id);
        }
    }

    /// The conversation shown changes: a brief being written for the one left stops with its
    /// dialog.
    pub(super) fn leave_fresh(&mut self) {
        if matches!(self.overlay, Some(Overlay::Fresh(_))) {
            self.close_fresh();
        }
    }
}
