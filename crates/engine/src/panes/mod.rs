//! The window's panes: up to four conversations side by side (two side by side, three with one
//! alone on its row at the top or the bottom, four in a square), the one where the user types
//! (the active one), and where the columns and the rows split. Pure, so every rule is tested
//! here; the layout is kept across restarts in one small file (`panes.json`), written off the
//! caller's thread, and absent for a single pane (AGENTS.md §1: every byte justified).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::Engine;
use crate::saver::Saver;

/// The most panes at once: four make a square (the user's choice).
pub const MAX: usize = 4;

/// Where a split goes back to (a double click on it): the middle, in thousandths of the area.
pub const EVEN: u16 = 500;

/// The least share of the area a pane keeps when a split is dragged, in thousandths: the window
/// adds its own floor in pixels.
const LEAST: u16 = 150;

/// A pane: a key that stays as long as it is open (its views follow it), and its conversation
/// (none only for the one pane shown before any conversation exists).
#[derive(Debug, PartialEq, Eq)]
pub struct Slot {
    pub key: u64,
    pub conv: Option<String>,
}

/// A side of the panes' area: a conversation dragged there opens beside the others. A tag,
/// copied as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

/// A pane's place, in shares of the panes' area (from 0 to 1). Four numbers, copied as they are.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// A pane just closed: what brings it back where it was (`Panes::reopen`). Cloned with the
/// event that carries it to a notice's Undo (a room merged away, its pane closed with it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Closed {
    /// Its conversation.
    pub conv: String,
    at: usize,
    /// The other panes' conversations, in order, as they were left.
    left: Vec<Option<String>>,
    wide_top: bool,
}

#[derive(Debug, PartialEq)]
pub struct Panes {
    /// In reading order: the top row from the left, then the bottom row. Never empty.
    slots: Vec<Slot>,
    active: usize,
    /// Where the columns split, and the rows, in thousandths of the area.
    pub x: u16,
    pub y: u16,
    /// Three panes: the one alone on its row is at the top (else at the bottom).
    pub wide_top: bool,
    next_key: u64,
}

impl Default for Panes {
    fn default() -> Panes {
        Panes {
            slots: vec![Slot { key: 0, conv: None }],
            active: 0,
            x: EVEN,
            y: EVEN,
            wide_top: false,
            next_key: 1,
        }
    }
}

impl Panes {
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// Never: there is always one pane. Here for the lint that pairs it with `len`.
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn slots(&self) -> &[Slot] {
        &self.slots
    }

    pub fn active(&self) -> usize {
        self.active
    }

    pub fn active_key(&self) -> u64 {
        self.slots[self.active].key
    }

    /// The conversation of the active pane: the one shown, for all that is not a pane's own.
    pub fn current(&self) -> Option<&String> {
        self.slots[self.active].conv.as_ref()
    }

    /// The conversation of the pane `key`, while it is open.
    pub fn conv(&self, key: u64) -> Option<&String> {
        self.slots
            .iter()
            .find(|s| s.key == key)
            .and_then(|s| s.conv.as_ref())
    }

    /// The place of the pane `key`, while it is open.
    pub fn index_of(&self, key: u64) -> Option<usize> {
        self.slots.iter().position(|s| s.key == key)
    }

    /// The pane that shows `id`, if one does: a conversation is open once.
    pub fn find(&self, id: &str) -> Option<usize> {
        self.slots
            .iter()
            .position(|s| s.conv.as_deref() == Some(id))
    }

    /// Whether a pane shows `id`.
    pub fn holds(&self, id: &str) -> bool {
        self.find(id).is_some()
    }

    /// The conversations the panes show.
    pub fn convs(&self) -> impl Iterator<Item = &str> {
        self.slots.iter().filter_map(|s| s.conv.as_deref())
    }

    fn slot(&mut self, conv: Option<String>) -> Slot {
        let key = self.next_key;
        self.next_key += 1;
        Slot { key, conv }
    }

    /// `id` shown where the user is: in the pane that already shows it (which becomes the active
    /// one), else in the active pane, in place of what it showed.
    pub fn show(&mut self, id: Option<String>) {
        if let Some(k) = id.as_deref().and_then(|id| self.find(id)) {
            self.active = k;
            return;
        }
        self.slots[self.active].conv = id;
    }

    /// The pane `k` is where the user types now. Whether it was another one.
    pub fn activate(&mut self, k: usize) -> bool {
        if k >= self.slots.len() || k == self.active {
            return false;
        }
        self.active = k;
        true
    }

    /// `id` shown in the pane `k` (a conversation dropped on it), which becomes the active one;
    /// if another pane shows it already, that one does.
    pub fn put(&mut self, k: usize, id: String) {
        if let Some(j) = self.find(&id) {
            self.active = j;
            return;
        }
        if k < self.slots.len() {
            self.slots[k].conv = Some(id);
            self.active = k;
        }
    }

    /// `id` opened beside the others (by `edge` when dragged to a side of the area), in the pane
    /// that becomes the active one. Already open: its pane is. A fifth: it takes the active pane's
    /// place, rather than be refused.
    pub fn open(&mut self, id: String, edge: Option<Edge>) {
        if let Some(k) = self.find(&id) {
            self.active = k;
            return;
        }
        if self.slots.len() >= MAX {
            self.slots[self.active].conv = Some(id);
            return;
        }
        // The one pane without a conversation (before any exists) takes it.
        if self.slots.len() == 1 && self.slots[0].conv.is_none() {
            self.slots[0].conv = Some(id);
            return;
        }
        let new = self.slot(Some(id));
        let at = match (self.slots.len(), edge) {
            (1, Some(Edge::Left)) => 0,
            (1, _) => 1,
            (2, Some(Edge::Top)) => {
                self.wide_top = true;
                0
            }
            (2, _) => {
                self.wide_top = false;
                2
            }
            // Three: beside the one alone on its row.
            _ if self.wide_top => match edge {
                Some(Edge::Left) => 0,
                _ => 1,
            },
            _ => match edge {
                Some(Edge::Left) => 2,
                _ => 3,
            },
        };
        self.slots.insert(at, new);
        self.active = at;
    }

    /// The pane `k` closes, never the last one: what brings it back.
    pub fn close(&mut self, k: usize) -> Option<Closed> {
        if self.slots.len() <= 1 || k >= self.slots.len() {
            return None;
        }
        let gone = self.slots.remove(k);
        let closed = gone.conv.map(|conv| Closed {
            conv,
            at: k,
            // Copied: the panes left, to know them again when the close is undone.
            left: self.slots.iter().map(|s| s.conv.clone()).collect(),
            wide_top: self.wide_top,
        });
        // Four become three: the row the pane left keeps one pane, alone on it.
        if self.slots.len() == 3 {
            self.wide_top = k < 2;
        }
        if k < self.active || self.active >= self.slots.len() {
            self.active = self.active.saturating_sub(1);
        }
        closed
    }

    /// A close undone: the pane back in its place if the others are as it left them, else beside
    /// them (or its pane, if its conversation was opened again meanwhile).
    pub fn reopen(&mut self, closed: Closed) {
        if let Some(k) = self.find(&closed.conv) {
            self.active = k;
            return;
        }
        let same = self.slots.iter().map(|s| &s.conv).eq(closed.left.iter());
        if same && self.slots.len() < MAX {
            let back = self.slot(Some(closed.conv));
            self.slots.insert(closed.at.min(self.slots.len()), back);
            self.wide_top = closed.wide_top;
            self.active = closed.at.min(self.slots.len() - 1);
            return;
        }
        self.open(closed.conv, None);
    }

    /// `id` went (to the trash): its pane closes (what brings it back), or shows nothing if it is
    /// the only one.
    pub fn forget(&mut self, id: &str) -> Option<Closed> {
        let k = self.find(id)?;
        if self.slots.len() > 1 {
            return self.close(k);
        }
        self.slots[0].conv = None;
        None
    }

    /// Three panes: the one alone on its row goes to the other row (the palette's way to do what
    /// a drag to the top or the bottom does). Whether there were three.
    pub fn flip_row(&mut self) -> bool {
        if self.slots.len() != 3 {
            return false;
        }
        // The lone pane keeps its conversation, now on the other row; the two others keep their
        // order.
        let lone = if self.wide_top { 0 } else { 2 };
        let to = if self.wide_top { 2 } else { 0 };
        let active = self.active_key();
        let slot = self.slots.remove(lone);
        self.slots.insert(to, slot);
        self.wide_top = !self.wide_top;
        self.active = self.index_of(active).unwrap_or(to);
        true
    }

    /// Whether the area holds two columns (a split to drag sideways).
    pub fn has_columns(&self) -> bool {
        self.slots.len() >= 2
    }

    /// Whether the area holds two rows.
    pub fn has_rows(&self) -> bool {
        self.slots.len() >= 3
    }

    /// The columns split at `x` thousandths of the width, kept off the edges.
    pub fn set_x(&mut self, x: u16) {
        self.x = x.clamp(LEAST, 1000 - LEAST);
    }

    pub fn set_y(&mut self, y: u16) {
        self.y = y.clamp(LEAST, 1000 - LEAST);
    }

    /// Each pane's place, in the order of `slots` (the places past `len` unused), the splits as
    /// kept.
    pub fn rects(&self) -> [Rect; MAX] {
        self.rects_at(f32::from(self.x) / 1000., f32::from(self.y) / 1000.)
    }

    /// Each pane's place with the columns split at share `x` and the rows at `y` (the window
    /// keeps each pane its least size).
    pub fn rects_at(&self, x: f32, y: f32) -> [Rect; MAX] {
        let r = |x, y, w, h| Rect { x, y, w, h };
        let none = Rect::default();
        match self.slots.len() {
            1 => [r(0., 0., 1., 1.), none, none, none],
            2 => [r(0., 0., x, 1.), r(x, 0., 1. - x, 1.), none, none],
            3 if self.wide_top => [
                r(0., 0., 1., y),
                r(0., y, x, 1. - y),
                r(x, y, 1. - x, 1. - y),
                none,
            ],
            3 => [
                r(0., 0., x, y),
                r(x, 0., 1. - x, y),
                r(0., y, 1., 1. - y),
                none,
            ],
            _ => [
                r(0., 0., x, y),
                r(x, 0., 1. - x, y),
                r(0., y, x, 1. - y),
                r(x, y, 1. - x, 1. - y),
            ],
        }
    }

    /// The layout kept across restarts: none for a single pane.
    pub fn layout(&self) -> Option<Layout> {
        if self.slots.len() < 2 {
            return None;
        }
        Some(Layout(
            // Copied: the file keeps them. A pane without a conversation is only ever alone, and
            // alone nothing is kept.
            self.slots.iter().filter_map(|s| s.conv.clone()).collect(),
            self.active as u8,
            self.x,
            self.y,
            self.wide_top,
        ))
    }

    /// The panes of a layout kept, its conversations still `there` (one gone leaves its place
    /// to the others); none left, a single pane.
    pub fn from_layout(layout: Layout, there: impl Fn(&str) -> bool) -> Panes {
        let Layout(convs, active, x, y, wide_top) = layout;
        let mut panes = Panes::default();
        let active = usize::from(active);
        let mut picked = None;
        // Allocated: the panes, four at most, once at the start.
        let mut slots = Vec::with_capacity(MAX);
        for (k, conv) in convs.into_iter().enumerate().take(MAX) {
            if conv.is_empty()
                || !there(&conv)
                || slots.iter().any(|s: &Slot| s.conv.as_ref() == Some(&conv))
            {
                continue;
            }
            if k == active {
                picked = Some(slots.len());
            }
            slots.push(panes.slot(Some(conv)));
        }
        if slots.is_empty() {
            return panes;
        }
        panes.active = picked.unwrap_or(0);
        panes.slots = slots;
        panes.set_x(x);
        panes.set_y(y);
        panes.wide_top = wide_top;
        panes
    }
}

/// What `panes.json` holds: the conversations in reading order, the active one, the splits and
/// whether the pane alone on its row is at the top. `[["a","b"],1,500,500,false]`: a few bytes.
/// Copied once at the start, from what the engine keeps to the panes rebuilt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout(pub Vec<String>, pub u8, pub u16, pub u16, pub bool);

/// The layout kept on disk.
pub(crate) struct PaneBook {
    path: PathBuf,
    kept: Mutex<Option<Layout>>,
    saver: Arc<Saver>,
}

impl PaneBook {
    /// The layout kept in `data`; none if the file is missing or does not read (a layout is a
    /// convenience: losing it costs the panes, never a message).
    pub(crate) fn load(data: &Path, saver: Arc<Saver>) -> PaneBook {
        let path = data.join("panes.json");
        let kept = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Layout>(&b).ok());
        PaneBook {
            path,
            kept: Mutex::new(kept),
            saver,
        }
    }

    /// Keeps `layout` (none: a single pane, no file). Writes only on a change.
    pub(crate) fn set(&self, layout: Option<Layout>) {
        let bytes = {
            let mut kept = self.kept.lock();
            if *kept == layout {
                return;
            }
            let bytes = layout.as_ref().and_then(|l| serde_json::to_vec(l).ok());
            *kept = layout;
            bytes
        };
        // Copied: the saver keeps the path with the write it queues.
        match bytes {
            Some(bytes) => self.saver.put(self.path.clone(), bytes),
            None => self.saver.remove(self.path.clone()),
        }
    }

    /// The layout kept (none: a single pane). Copied: the caller rebuilds the panes from it,
    /// once at the start.
    pub(crate) fn kept(&self) -> Option<Layout> {
        self.kept.lock().clone()
    }
}

impl Engine {
    /// The window's panes as they were left (none: a single pane).
    pub fn panes_kept(&self) -> Option<Layout> {
        self.inner.panes.kept()
    }

    /// Keeps the window's panes for the next run (none: a single pane, nothing on disk).
    pub fn keep_panes(&self, layout: Option<Layout>) {
        self.inner.panes.set(layout);
    }
}

#[cfg(test)]
mod tests;
