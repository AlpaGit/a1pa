//! `@` at the start of a word (`alpaa_engine::plus::mention`): the list above the field of the
//! other conversations found by what follows it, the most recent first (the arrows up and down
//! move in it, Tab or Enter picks, Escape puts it away while the field keeps its words). The one
//! picked is named in the field (`@Title`) and its key points join the draft as a text file, as
//! the palette's context does (`read_context`).
//!
//! The offer is read after each key or paste, never on a drawing: its rows stay where they are
//! while another conversation moves up the list.

use std::ops::Range;

use alpaa_engine::plus::context::Shape;
use alpaa_engine::plus::mention::{offered, written};
use crossterm::event::{KeyCode, KeyEvent};

use super::*;

/// The list's state for the field shown.
#[derive(Default)]
pub struct Mention {
    /// The line chosen.
    pub sel: usize,
    /// The field's words when Escape (or a pick) put the list away: it stays away while they do.
    hidden: Option<String>,
    /// The offer as last read, and the field it was read for.
    kept: Option<Kept>,
}

/// An offer and its field: shown only while the field is still as it was.
struct Kept {
    conv: Option<String>,
    text: String,
    cursor: usize,
    found: Option<Found>,
}

/// What the list offers: the bytes of the field a pick replaces, and the conversations found, by
/// id and title.
pub struct Found {
    pub replaced: Range<usize>,
    pub rows: Vec<(String, String)>,
}

impl<P: Port> App<P> {
    /// The list for the field shown, while its cursor types after an `@` (as last read).
    pub fn mention_list(&self) -> Option<&Found> {
        // In a room, `@` names a member by its short name: the field keeps it as typed.
        if self.in_room() {
            return None;
        }
        let c = self.composer()?;
        let k = self.mention.kept.as_ref()?;
        let same = k.text == c.text && k.cursor == c.cursor && k.conv == self.current;
        if !same || self.mention.hidden.as_deref() == Some(c.text.as_str()) {
            return None;
        }
        k.found.as_ref()
    }

    /// The offer read again for the field as it is now, if it changed: after a key or a paste.
    pub(super) fn mention_refresh(&mut self) {
        let Some(c) = self.composer() else {
            self.mention.kept = None;
            return;
        };
        let same =
            self.mention.kept.as_ref().is_some_and(|k| {
                k.text == c.text && k.cursor == c.cursor && k.conv == self.current
            });
        if same {
            return;
        }
        // Escape's words, forgotten once they are no longer the field's.
        let forget = self.mention.hidden.as_deref() != Some(c.text.as_str());
        let here = self.current.as_deref();
        // Borrowed: the draft's file names, to tell a mention already made.
        let joined: Vec<&str> = here.and_then(|id| self.meta(id)).map_or(Vec::new(), |m| {
            m.files.iter().map(|f| f.name.as_str()).collect()
        });
        let found = offered(&self.list, here, &c.text, c.cursor, &joined).map(|o| Found {
            replaced: o.replaced,
            // Copied: the rows outlive the list's borrow (eight short titles at most, read
            // after a key).
            rows: o
                .found
                .into_iter()
                .map(|m| (m.id.clone(), m.title.clone()))
                .collect(),
        });
        // Copied: the key the offer is kept for (the field's words, once a key).
        let kept = Kept {
            conv: self.current.clone(),
            text: c.text.clone(),
            cursor: c.cursor,
            found,
        };
        self.mention.kept = Some(kept);
        if forget {
            self.mention.hidden = None;
        }
    }

    /// A key while the list shows: true when it was the list's.
    pub(super) fn mention_key(&mut self, k: &KeyEvent) -> bool {
        let Some(found) = self.mention_list() else {
            return false;
        };
        let n = found.rows.len();
        // Copied: the line picked and the range it replaces outlive the offer's borrow.
        let chosen = found
            .rows
            .get(self.mention.sel.min(n.saturating_sub(1)))
            .cloned();
        let replaced = found.replaced.clone();
        match k.code {
            KeyCode::Up => self.mention.sel = (self.mention.sel + n - 1) % n,
            KeyCode::Down => self.mention.sel = (self.mention.sel + 1) % n,
            KeyCode::Esc => {
                // Copied: the words the list stays away for.
                self.mention.hidden = self.composer().map(|c| c.text.clone());
            }
            KeyCode::Tab | KeyCode::Enter => {
                let (Some((from, title)), Some(id)) = (chosen, self.current.as_deref()) else {
                    return false;
                };
                // Copied: the conversation the context is read for, and the drafts' key (a map
                // entry owns it).
                let id = id.to_string();
                let c = self.drafts.entry(id.clone()).or_default();
                let mention = written(&title, &c.text[replaced.end..]);
                c.replace_range(replaced, &mention);
                // Copied: the words the list stays away for, as the pick left them.
                self.mention.hidden = Some(c.text.clone());
                self.typed(&id);
                self.read_context(&from, Shape::Points);
            }
            _ => return false,
        }
        true
    }
}
