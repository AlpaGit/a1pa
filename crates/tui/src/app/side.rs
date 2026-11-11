//! A side question (`alpaa_engine::side`), in a dialog over the thread: asked beside the
//! conversation shown, answered from what it holds, without touching it. Enter asks (a question
//! asked while another is answered replaces it), Escape stops an answer being written (else
//! closes), Ctrl+R brings the last exchange back to the conversation, Ctrl+L clears the side chat
//! at once and Ctrl+Z puts it back a moment after (AGENTS.md §3: undo rather than confirm). The
//! exchanges scroll with the arrows and Page Up and Down. What the engine keeps of it comes back
//! when the dialog opens again, in this terminal or another front end.

use alpaa_engine::side::{SideChat, SideUpdate};
use crossterm::event::{KeyCode, KeyEvent};

use super::dialog_keys::edit_field;
use super::{App, Overlay, Undo};
use crate::composer::Composer;
use crate::port::{Port, Side};

/// The dialog: its field, how far its exchanges are scrolled up from their end (lines), and how
/// far they can be (told by the last drawing: the keys never scroll past the first line).
#[derive(Default)]
pub struct SideDialog {
    pub input: Composer,
    pub up: usize,
    pub most: std::cell::Cell<usize>,
}

/// Lines a Page Up or Down scrolls the exchanges.
const PAGE: usize = 8;

impl<P: Port> App<P> {
    /// Opens the side chat of the conversation shown, its exchanges asked of the engine.
    pub(super) fn open_side(&mut self) {
        let Some(id) = self.current.clone() else {
            return;
        };
        self.port.side(&id, Side::Show);
        let mut dialog = SideDialog::default();
        // A question that came back while the dialog was closed waits in its field.
        if let Some(question) = self.sides.get_mut(&id).and_then(SideChat::take_back) {
            dialog.input.insert(&question);
        }
        self.overlay = Some(Overlay::Side(dialog));
    }

    /// What the engine tells of the side chat of `id`.
    pub(super) fn side_update(&mut self, id: &str, update: SideUpdate) {
        // Owned: the map keeps the conversation's side chat.
        let chat = self.sides.entry(id.to_string()).or_default();
        chat.apply(update);
        // A question without an answer comes back to the field, where the user left it empty
        // (else it waits there for one).
        if self.current.as_deref() == Some(id)
            && let Some(Overlay::Side(d)) = &mut self.overlay
            && d.input.is_empty()
            && let Some(question) = chat.take_back()
        {
            d.input.insert(&question);
        }
    }

    /// The side chat of the conversation shown.
    pub fn side_chat(&self) -> Option<&SideChat> {
        self.current.as_ref().and_then(|id| self.sides.get(id))
    }

    /// A key in the side chat's dialog.
    pub(super) fn side_key(&mut self, k: KeyEvent, ctrl: bool) {
        let Some(id) = self.current.clone() else {
            return;
        };
        let answering = self.side_chat().is_some_and(SideChat::answering);
        let can_bring = self.side_chat().is_some_and(SideChat::can_bring);
        let kept = self.side_chat().is_some_and(|c| !c.kept.is_empty());
        let Some(Overlay::Side(d)) = &mut self.overlay else {
            return;
        };
        match k.code {
            KeyCode::Enter => {
                if d.input.is_empty() {
                    return;
                }
                let question = d.input.take();
                // The user asked: the latest exchange shows.
                d.up = 0;
                // Asked here: if it gets no answer, it comes back to this field (the id owned by the
                // map the first time only).
                self.sides.entry(id.clone()).or_default().asked(&question);
                self.port.side(&id, Side::Ask(question));
            }
            KeyCode::Esc if answering => self.port.side(&id, Side::Stop),
            KeyCode::Esc => self.overlay = None,
            // Ctrl+C does what Escape does here: it stops the side answer, never the conversation's
            // turn nor the app from inside the dialog.
            KeyCode::Char('c') if ctrl && answering => self.port.side(&id, Side::Stop),
            KeyCode::Char('c') if ctrl => self.overlay = None,
            KeyCode::Up => d.up = (d.up + 1).min(d.most.get()),
            KeyCode::Down => d.up = d.up.saturating_sub(1),
            KeyCode::PageUp => d.up = (d.up + PAGE).min(d.most.get()),
            KeyCode::PageDown => d.up = d.up.saturating_sub(PAGE),
            KeyCode::Char('r') if ctrl => {
                if can_bring {
                    self.port.side(&id, Side::Bring);
                }
            }
            KeyCode::Char('l') if ctrl => {
                if kept {
                    self.port.side(&id, Side::Clear);
                    d.up = 0;
                    self.undo = Some((Undo::Side { id }, self.now));
                }
            }
            _ => {
                // Typed in the field: Ctrl+Z is no longer the clearing's, and what comes on its
                // own waits (AGENTS.md §3).
                if edit_field(&mut d.input, k, ctrl) {
                    self.typed_at = Some(std::time::Instant::now());
                    self.undo = None;
                }
            }
        }
    }
}
