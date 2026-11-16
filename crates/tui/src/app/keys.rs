//! The keyboard (AGENTS.md §3: keyboard first; the mouse and a paste: `mouse`). The bindings are
//! the window's where a terminal can tell them apart: Ctrl+N, Ctrl+K, Ctrl+B, Escape; the others
//! are what terminals pass reliably (Ctrl+J for a new line, Ctrl+S to send now, Ctrl+P for the
//! model, Shift+Tab for the coding agent's mode). F1 shows them all; the palette (Ctrl+K) shows
//! each action with its key.

use std::time::Instant;

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use super::overlay::{Action, Overlay, Palette};
use super::{ANSWERS, App, Focus};
use crate::port::Port;

/// Lines the wheel and Shift+arrows scroll by.
pub(super) const STEP: isize = 3;

impl<P: Port> App<P> {
    pub fn input(&mut self, ev: Event) {
        match ev {
            Event::Key(k) if k.kind != KeyEventKind::Release => {
                self.key(k);
                // The `@` list follows the field's words and its cursor, read once a key.
                self.mention_refresh();
            }
            Event::Paste(text) => {
                self.paste(&text);
                self.mention_refresh();
            }
            Event::Mouse(m) => self.mouse(m),
            Event::FocusGained => {
                self.term_focused = true;
                self.focused();
                // Back in front: the TEMP markers of the conversation shown's folders, which an
                // agent or an editor elsewhere may have changed (`unfinished`).
                self.look_unfinished();
            }
            Event::FocusLost => self.term_focused = false,
            _ => {}
        }
        self.settings_forget();
    }

    pub fn key(&mut self, k: KeyEvent) {
        // Said until the user does something: then it has been read. Where the launch options
        // asked to open, not found yet, gives way too: the screen never switches under the user.
        self.put_back = false;
        self.start = None;
        // AltGr is Ctrl+Alt on Windows: with both, it is text ("@", "€").
        let ctrl =
            k.modifiers.contains(KeyModifiers::CONTROL) && !k.modifiers.contains(KeyModifiers::ALT);
        if k.modifiers.contains(KeyModifiers::ALT)
            && !k.modifiers.contains(KeyModifiers::CONTROL)
            && k.code == KeyCode::Char('b')
        {
            self.open_bench();
            return;
        }
        if ctrl {
            match k.code {
                KeyCode::Char('q') => {
                    self.quit = true;
                    return;
                }
                // In the side question's dialog, the brief's, the messages to go to and an
                // edit's, Ctrl+C is the dialog's.
                KeyCode::Char('c')
                    if !matches!(
                        self.overlay,
                        Some(
                            Overlay::Side(_)
                                | Overlay::Fresh(_)
                                | Overlay::Goto(_)
                                | Overlay::EditSent(_)
                        )
                    ) && !self.writing_in_dialog() =>
                {
                    // Text selected in the thread and shown: Ctrl+C copies it, as a terminal does,
                    // even under a dialog.
                    if self.copy_selection() {
                        return;
                    }
                    if self.thread().is_some_and(|t| t.running()) {
                        self.stop();
                    } else {
                        self.quit = true;
                    }
                    return;
                }
                KeyCode::Char('n') => {
                    self.run(Action::New);
                    return;
                }
                // The clipboard's image or files (a text is the terminal's own paste); none into
                // a dialog of fields (a server's key, a connector's variables).
                KeyCode::Char('v') => {
                    if !self.fields_dialog() {
                        self.clipboard_files();
                    }
                    return;
                }
                KeyCode::Char('k') => {
                    self.overlay = match self.overlay {
                        Some(Overlay::Palette(_)) => None,
                        _ => {
                            // What "Optimize the instructions" offers, asked again: the files
                            // may have changed since the conversation was shown. Its quiet line
                            // has told where the action is.
                            self.look_instructions();
                            // The project's scripts too, found by their words once typed.
                            self.look_for_scripts();
                            if let Some(id) = &self.current {
                                // Owned: the set keeps the conversation's id, once.
                                self.offer_seen.insert(id.clone());
                            }
                            Some(Overlay::Palette(Palette::new()))
                        }
                    };
                    return;
                }
                KeyCode::Char('p') => {
                    if matches!(self.overlay, Some(Overlay::Picker(_) | Overlay::Panel)) {
                        self.overlay = None;
                    } else {
                        self.run(Action::Model);
                    }
                    return;
                }
                KeyCode::Char('b') => {
                    self.run(Action::List);
                    return;
                }
                // In the side question's dialog, Ctrl+L clears it (`side_key`).
                KeyCode::Char('l') if !matches!(self.overlay, Some(Overlay::Side(_))) => {
                    self.run(Action::NextUnseen);
                    return;
                }
                // In the brief's dialog, Ctrl+R writes it again (`fresh_key`). Elsewhere it
                // reconnects the account a card says is signed out, else opens the history (or
                // closes it) where no other dialog holds the keys.
                KeyCode::Char('r')
                    if !matches!(self.overlay, Some(Overlay::Side(_) | Overlay::Fresh(_)))
                        && (self.reconnectable().is_some()
                            || matches!(
                                self.overlay,
                                None | Some(Overlay::Palette(_) | Overlay::Recall(_))
                            )) =>
                {
                    match self.reconnectable() {
                        Some(_) => self.reconnect(),
                        None if matches!(self.overlay, Some(Overlay::Recall(_))) => {
                            self.overlay = None;
                        }
                        None => self.open_recall(),
                    }
                    return;
                }
                KeyCode::Char('o') => {
                    self.run(Action::UnfoldSteps);
                    return;
                }
                // The messages sent in the conversation shown, to go to one; open, it closes.
                KeyCode::Char('g')
                    if matches!(
                        self.overlay,
                        None | Some(Overlay::Palette(_) | Overlay::Goto(_))
                    ) =>
                {
                    match self.overlay {
                        Some(Overlay::Goto(_)) => self.overlay = None,
                        _ => self.run(Action::Goto),
                    }
                    return;
                }
                // The editor's selection, joined to the draft.
                KeyCode::Char('e') if self.overlay.is_none() => {
                    self.run(Action::AttachEditor);
                    return;
                }
                // The folders the conversation works in ("D" for directory).
                KeyCode::Char('d') if self.overlay.is_none() => {
                    self.run(Action::Folders);
                    return;
                }
                // What was just undone with a notice (an unpinning, a side chat cleared), while it
                // is offered.
                // Never while a work list's field or form is written in: what was just changed of the
                // list is not what the user is typing.
                KeyCode::Char('z')
                    if (matches!(
                        self.overlay,
                        None | Some(Overlay::Side(_) | Overlay::Track(_) | Overlay::Tasks(_))
                    ) || matches!(&self.overlay, Some(Overlay::Worklists(d)) if d.field.is_none() && d.form.is_none())
                        || self.undo_in_dialog())
                        && self.undo() =>
                {
                    return;
                }
                _ => {}
            }
        }
        if k.code == KeyCode::F(1) {
            self.overlay = match self.overlay {
                Some(Overlay::Help(_)) => None,
                _ => Some(Overlay::Help(0)),
            };
            return;
        }
        // Alt without Ctrl (Ctrl+Alt is AltGr, which types text).
        let alt_alone =
            k.modifiers.contains(KeyModifiers::ALT) && !k.modifiers.contains(KeyModifiers::CONTROL);
        // Alt+M, and Alt+Shift+M the other way: the conversation's recent models.
        if alt_alone && matches!(k.code, KeyCode::Char('m' | 'M')) && self.overlay.is_none() {
            let back = k.modifiers.contains(KeyModifiers::SHIFT) || k.code == KeyCode::Char('M');
            self.run(if back {
                Action::PreviousModel
            } else {
                Action::NextModel
            });
            return;
        }
        // Alt+. and Alt+, (Alt+; beside it on a French keyboard): the next and previous model of
        // the conversation's connector; Alt+F: its speed; Alt+D: dictation, as in the window.
        if alt_alone && self.overlay.is_none() {
            let action = match k.code {
                KeyCode::Char('c' | 'C') => Some(Action::CopyReply),
                KeyCode::Char('.' | ';') => Some(Action::StepModel),
                KeyCode::Char(',') => Some(Action::StepBackModel),
                KeyCode::Char('f' | 'F') => Some(Action::CycleSpeed),
                KeyCode::Char('d' | 'D') => Some(Action::Dictate),
                KeyCode::Char('e' | 'E') => Some(Action::Outside),
                _ => None,
            };
            if let Some(action) = action {
                self.run(action);
                return;
            }
        }
        if self.overlay.is_some() {
            self.overlay_key(k, ctrl);
            return;
        }
        if self.focus == Focus::Approval && self.approval().is_none() {
            self.focus = Focus::Composer;
        }
        match self.focus {
            Focus::List => self.list_key(k),
            Focus::Approval => self.approval_key(k),
            Focus::Composer => self.composer_key(k, ctrl),
        }
    }

    fn composer_key(&mut self, k: KeyEvent, ctrl: bool) {
        let shift = k.modifiers.contains(KeyModifiers::SHIFT);
        let alt = k.modifiers.contains(KeyModifiers::ALT);
        let Some(id) = self.current.clone() else {
            return;
        };
        // The list of `/` commands, or of conversations at `@`, takes its keys while it shows
        // (Shift+Enter stays a new line).
        if !ctrl
            && !alt
            && !shift
            && k.kind == KeyEventKind::Press
            && (self.slash_key(&k) || self.mention_key(&k))
        {
            return;
        }
        // Dictation's keys: Enter writes what was said (or, while it is written, sends it once
        // it is in), Escape drops it or its offer.
        if !ctrl && !alt && !shift && k.kind == KeyEventKind::Press {
            match k.code {
                KeyCode::Enter if self.finish_dictation() || self.send_when_written() => {
                    return;
                }
                KeyCode::Esc if self.cancel_dictation() => return,
                _ => {}
            }
        }
        // The keys that do nothing in an empty composer reach the card shown once it is ready
        // (`card_ready`); a key held down never answers it.
        if !ctrl && !alt && k.kind == KeyEventKind::Press && self.card_ready(Instant::now()) {
            match k.code {
                KeyCode::Left => {
                    self.choice = self.choice.saturating_sub(1);
                    return;
                }
                KeyCode::Right => {
                    self.choice = (self.choice + 1).min(ANSWERS.len() - 1);
                    return;
                }
                KeyCode::Enter if !shift => {
                    self.answer();
                    return;
                }
                _ => {}
            }
        }
        // Alt+V: the clipboard's image, where the terminal keeps Ctrl+V for its own paste.
        if alt && k.code == KeyCode::Char('v') {
            self.clipboard_files();
            return;
        }
        // Backspace in an empty field: the last file joined goes (Ctrl+Z brings it back). A key
        // held down repeats: only its first press takes one out, and the repeats do nothing (a
        // keystroke in the field would end the offer to undo).
        if k.code == KeyCode::Backspace
            && !ctrl
            && !alt
            && self.drafts.get(&id).is_none_or(|c| c.is_empty())
            && (k.kind != KeyEventKind::Press || self.drop_last_file())
        {
            return;
        }
        let width = self.areas.composer_width.max(1);
        let mut edited = true;
        {
            let c = self.drafts.entry(id.clone()).or_default();
            match k.code {
                KeyCode::Enter if ctrl => {
                    self.send_now();
                    return;
                }
                KeyCode::Enter if shift || alt => c.insert("\n"),
                KeyCode::Char('j') if ctrl => c.insert("\n"),
                KeyCode::Enter => {
                    self.send();
                    return;
                }
                KeyCode::Char('s') if ctrl => {
                    self.send_now();
                    return;
                }
                KeyCode::Char('w' | 'h') if ctrl => c.delete_word(),
                KeyCode::Char('u') if ctrl => c.delete_to_line_start(),
                KeyCode::Backspace if ctrl || alt => c.delete_word(),
                KeyCode::Backspace => c.backspace(),
                KeyCode::Delete => c.delete(),
                KeyCode::Left if ctrl || alt => c.word_left(),
                KeyCode::Left => c.left(),
                KeyCode::Right if ctrl || alt => c.word_right(),
                KeyCode::Right => c.right(),
                KeyCode::Home if ctrl => {
                    self.scroll_top();
                    return;
                }
                KeyCode::End if ctrl => {
                    self.scroll_bottom();
                    return;
                }
                KeyCode::Home => c.home(),
                KeyCode::End => c.end(),
                KeyCode::Up if shift => {
                    self.scroll(-STEP);
                    return;
                }
                KeyCode::Down if shift => {
                    self.scroll(STEP);
                    return;
                }
                KeyCode::Up if ctrl || alt => {
                    self.step_conversation(-1);
                    return;
                }
                KeyCode::Down if ctrl || alt => {
                    self.step_conversation(1);
                    return;
                }
                KeyCode::Up => {
                    if c.is_empty() {
                        self.unqueue_last();
                        return;
                    }
                    c.up(width);
                    edited = false;
                }
                KeyCode::Down => {
                    c.down(width);
                    edited = false;
                }
                KeyCode::PageUp => {
                    self.scroll(-self.page());
                    return;
                }
                KeyCode::PageDown => {
                    self.scroll(self.page());
                    return;
                }
                KeyCode::Esc => {
                    // Escape puts a selection away, and stops a turn at once all the same.
                    self.selection = None;
                    if self.thread().is_some_and(|t| t.running()) {
                        self.stop();
                    }
                    return;
                }
                KeyCode::BackTab => {
                    // The agent menu includes tool-set choices even when no permissions apply.
                    if self.current.is_none() {
                        self.focus_list();
                    } else {
                        self.run(Action::Mode);
                    }
                    return;
                }
                KeyCode::Tab => {
                    // An approval first, then the agent's questions, else the list.
                    if self.approval().is_some() {
                        self.focus = Focus::Approval;
                    } else if alpaa_engine::questions::open(self.questions_shown()) > 0 {
                        // Questions waiting; answered ones are a palette's entry away.
                        self.open_decisions();
                    } else {
                        self.focus_list();
                    }
                    return;
                }
                KeyCode::Char(ch) if !ctrl => {
                    let mut buf = [0u8; 4];
                    c.insert(ch.encode_utf8(&mut buf));
                }
                _ => edited = false,
            }
        }
        if edited {
            self.typed(&id);
            self.kept_if_emptied(&id);
        }
    }

    /// The approval card, focused (Tab from the composer): its answers, then back.
    fn approval_key(&mut self, k: KeyEvent) {
        match k.code {
            KeyCode::Left | KeyCode::Up => self.choice = self.choice.saturating_sub(1),
            KeyCode::Right | KeyCode::Down => {
                self.choice = (self.choice + 1).min(ANSWERS.len() - 1)
            }
            KeyCode::Enter if k.kind == KeyEventKind::Press => self.answer(),
            KeyCode::Tab => self.focus_list(),
            KeyCode::Esc | KeyCode::BackTab => self.focus = Focus::Composer,
            KeyCode::Char(_) => self.type_in_composer(k),
            _ => {}
        }
    }

    fn list_key(&mut self, k: KeyEvent) {
        let n = self.listed().len();
        match k.code {
            KeyCode::Up => self.list_sel = self.list_sel.saturating_sub(1),
            KeyCode::Down => self.list_sel = (self.list_sel + 1).min(n.saturating_sub(1)),
            KeyCode::PageUp => self.list_sel = self.list_sel.saturating_sub(10),
            KeyCode::PageDown => self.list_sel = (self.list_sel + 10).min(n.saturating_sub(1)),
            KeyCode::Home => self.list_sel = 0,
            KeyCode::End => self.list_sel = n.saturating_sub(1),
            KeyCode::Enter | KeyCode::Right | KeyCode::Left => {
                use crate::items::Listed;
                let row = self.listed().into_iter().nth(self.list_sel);
                // A section or a project: Enter folds or unfolds it, Right opens it, Left closes
                // it (else goes back to the composer); the list keeps the focus.
                let open = match &row {
                    Some(
                        Listed::Section { open, .. }
                        | Listed::Project { open, .. }
                        | Listed::More { open, .. },
                    ) => Some(*open),
                    _ => None,
                };
                let fold = match (k.code, open) {
                    (KeyCode::Enter, Some(_)) => true,
                    (KeyCode::Right, Some(open)) => !open,
                    (KeyCode::Left, Some(open)) => open,
                    _ => false,
                };
                if fold && let Some(row) = row {
                    self.fold(row);
                    return;
                }
                match row {
                    _ if k.code == KeyCode::Left => {}
                    // The branch marked, so it is seen; else the newest.
                    Some(Listed::Family(f)) => {
                        let id = self
                            .seen
                            .worst(f.members.iter())
                            .map_or(&f.latest.id, |(m, _)| m);
                        // Owned: the selection outlives the borrow of the list.
                        let id = id.clone();
                        self.select(&id)
                    }
                    // A section or a project already as Right asks: the list keeps the focus.
                    Some(_) => return,
                    None => {}
                }
                self.focus = Focus::Composer;
                if k.code != KeyCode::Left {
                    self.pressed();
                }
            }
            KeyCode::Esc | KeyCode::Tab | KeyCode::BackTab => self.focus = Focus::Composer,
            // Typed anywhere, written in the composer (AGENTS.md §3).
            KeyCode::Char(_) => self.type_in_composer(k),
            _ => {}
        }
    }

    /// A letter typed where nothing takes text: it goes to the composer, which takes the focus.
    pub(super) fn type_in_composer(&mut self, k: KeyEvent) {
        self.close_dialog();
        self.focus = Focus::Composer;
        self.composer_key(k, false);
    }

    fn focus_list(&mut self) {
        self.focus = Focus::List;
        self.list_shown = true;
    }

    fn page(&self) -> isize {
        (self.areas.thread.height as isize - 2).max(1)
    }

    pub fn scroll(&mut self, by: isize) {
        if let Some(t) = self.thread_mut() {
            t.scroll.delta += by;
        }
    }

    pub(super) fn scroll_bottom(&mut self) {
        if let Some(t) = self.thread_mut() {
            // The end, as it stands (a turn sent from here still shows from its message).
            t.scroll = super::Scroll {
                turn: t.scroll.turn,
                ..super::Scroll::default()
            };
        }
    }

    fn scroll_top(&mut self) {
        if let Some(t) = self.thread_mut() {
            t.scroll.delta = isize::MIN / 2;
        }
    }
}
