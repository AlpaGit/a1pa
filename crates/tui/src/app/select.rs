//! Copying in the terminal (item 1): text selected with the mouse in the thread, copied when the
//! button is let go (and again by a right click or Ctrl+C while it shows), and the last reply as
//! written, in Markdown. What is copied goes to the system's clipboard and to the terminal's own
//! (OSC 52, which reaches the clipboard of the machine the terminal runs on, over SSH too).

use std::time::{Duration, Instant};

use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use super::App;
use crate::items::Item;
use crate::port::Port;

/// How long the status line says a copy was made.
pub const COPIED_FOR: Duration = Duration::from_secs(2);

/// An end of a selection: the piece of the thread it is in (an item, by its first message; None
/// for a line about the thread, the reply being written), its line there and its cell from the
/// thread's left; and the thread's line it was at, for a piece with no message. Anchored to its
/// piece, it stays on the same words when lines come or go above them. Copied: a few numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    pub piece: Option<u64>,
    pub line: usize,
    pub col: u16,
    pub at: usize,
}

/// Text selected in the thread. Copied: two ends and two flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub from: Spot,
    pub to: Spot,
    /// The button is held: the thread stays where it is, whatever comes.
    pub held: bool,
    /// Its text goes to the clipboard at the next drawing (`view::thread`).
    pub copy: bool,
}

impl<P: Port> App<P> {
    /// The mouse in the thread, for a selection: true when it was taken (a drag, a release, a
    /// right click that copies). A press with Ctrl is a link's (`mouse`); a release always ends
    /// the selection, wherever it comes from.
    pub(super) fn select_mouse(&mut self, m: &MouseEvent) -> bool {
        let area = self.areas.thread;
        let inside = m.column >= area.x
            && m.column < area.right()
            && m.row >= area.y
            && m.row < area.bottom();
        // Where the pointer is, kept inside the thread, as the last drawing laid it out.
        let spot = || {
            let row = usize::from(m.row.clamp(area.y, area.bottom().saturating_sub(1)) - area.y);
            let col = m.column.clamp(area.x, area.right().saturating_sub(1)) - area.x;
            let (piece, line) = self
                .areas
                .thread_rows
                .get(row)
                .copied()
                .unwrap_or((None, 0));
            Spot {
                piece,
                line,
                col,
                at: self.areas.thread_top + row,
            }
        };
        let ctrl = m.modifiers.contains(KeyModifiers::CONTROL);
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) if inside && !ctrl => {
                let at = spot();
                self.selection = Some(Selection {
                    from: at,
                    to: at,
                    held: true,
                    copy: false,
                });
                false
            }
            MouseEventKind::Down(MouseButton::Left) => {
                self.selection = None;
                false
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                let at = spot();
                match &mut self.selection {
                    Some(s) if s.held => {
                        s.to = at;
                        true
                    }
                    _ => false,
                }
            }
            // Let go, or a move with no button (it was let go outside the terminal).
            MouseEventKind::Up(_) | MouseEventKind::Moved
                if self.selection.is_some_and(|s| s.held) =>
            {
                self.let_go();
                true
            }
            MouseEventKind::Down(MouseButton::Right) if inside && self.copy_selection() => true,
            _ => false,
        }
    }

    /// The button let go: a drag is copied, a click selects nothing.
    pub(super) fn let_go(&mut self) {
        let Some(s) = &mut self.selection else {
            return;
        };
        s.held = false;
        if s.from == s.to {
            self.selection = None;
        } else {
            s.copy = true;
        }
    }

    /// The selection copied again (a right click, Ctrl+C) while some of it shows: false when
    /// none does.
    pub(super) fn copy_selection(&mut self) -> bool {
        let shown = self.areas.selection_shown;
        match &mut self.selection {
            Some(s) if !s.held && shown => {
                s.copy = true;
                true
            }
            _ => false,
        }
    }

    /// The last reply of the conversation shown, as written (its Markdown), to the clipboard.
    pub(super) fn copy_last_reply(&mut self) {
        // Under a window, the conversation's last reply is past it: copied once the end is back.
        if self.after_the_end(super::window::AfterEnd::Copy) {
            return;
        }
        let last = self.thread().and_then(|t| {
            t.items.iter().rev().find_map(|i| match i {
                // Copied: the text leaves for the clipboard.
                Item::Agent { text, .. } => Some(text.clone()),
                _ => None,
            })
        });
        if let Some(text) = last.filter(|t| !t.trim().is_empty()) {
            self.copied = Some(text);
        }
    }

    /// What was just copied, sent to the system's clipboard and said on the status line; the
    /// screen's loop writes it to the terminal's clipboard too (`term::copy`), and draws again.
    pub fn take_copied(&mut self, now: Instant) -> Option<String> {
        let text = self.copied.take()?;
        self.port.copy(&text);
        self.copied_at = Some(now);
        self.now = now;
        Some(text)
    }

    /// Whether the status line says a copy was just made.
    pub fn just_copied(&self) -> bool {
        self.copied_at
            .is_some_and(|at| self.now.saturating_duration_since(at) < COPIED_FOR)
    }
}
