//! The conversation list from the keyboard (AGENTS.md §3: keyboard first). The list is one tab
//! stop; inside it, Up and Down move a cursor from row to row, Enter opens, F2 renames, Delete puts
//! in the trash. The cursor's row shows its actions, as a row under the pointer does, and its card
//! after a moment (`side_card`). A section, a project and a project's "Show more" are rows of
//! their own: Enter unfolds them or folds them.

use gpui::{Context, Window};

use super::Workspace;
use super::sidebar::SideRow;

/// The rows the cursor stops at, by key (`SideRow::stop`), made once per move.
fn stops(rows: &[SideRow]) -> Vec<String> {
    rows.iter().filter_map(SideRow::stop).collect()
}

impl Workspace {
    /// The list has the keyboard's focus.
    pub(super) fn side_focused(&self, window: &Window) -> bool {
        self.side_focus.is_focused(window)
    }

    /// The family the cursor is on, if it is still in the list: else the one shown, else the
    /// first.
    pub(super) fn side_cursor_root(&self, cx: &gpui::App) -> Option<String> {
        let roots = || {
            self.side_rows.iter().filter_map(|r| match r {
                SideRow::Conversation(f) => Some(f),
                _ => None,
            })
        };
        if let Some(c) = &self.side_cursor
            && stops(&self.side_rows).contains(c)
        {
            return Some(c.clone());
        }
        let current = self.model.read(cx).current.clone();
        roots()
            .find(|f| current.as_ref().is_some_and(|c| f.members.contains(c)))
            .or_else(|| roots().find(|f| self.side_selected.as_deref() == Some(f.root.as_str())))
            .or_else(|| roots().next())
            .map(|f| f.root.clone())
    }

    /// The list took the focus from the keyboard (Tab, the key to the list): the cursor comes on
    /// the row of the conversation shown, brought into view. A press on a row gives the list the
    /// focus too: the list scrolling then moved another row under the pointer before the button
    /// came up, so the click was lost. From the pointer, no cursor is left out of sight: the next
    /// key starts from the conversation shown, the one the click opens.
    pub(super) fn side_focus_in(&mut self, cx: &mut Context<Self>) {
        if alpaa_ui::focus::focus_visible(cx) {
            self.side_cursor = self.side_cursor_root(cx);
            self.reveal_side_cursor();
        } else {
            self.side_cursor = None;
        }
        cx.notify();
    }

    /// The cursor one row down (`delta` 1) or up (-1), staying in the list.
    pub(super) fn side_move(&mut self, delta: isize, cx: &mut Context<Self>) {
        let roots = stops(&self.side_rows);
        if roots.is_empty() {
            return;
        }
        let at = self
            .side_cursor_root(cx)
            .and_then(|c| roots.iter().position(|r| *r == c))
            .unwrap_or(0) as isize;
        let next = (at + delta).clamp(0, roots.len() as isize - 1) as usize;
        self.side_cursor = roots.get(next).cloned();
        self.reveal_side_cursor();
        self.card_on_cursor(cx);
        cx.notify();
    }

    /// The cursor came on a row: a conversation's card comes after a moment, as under the
    /// pointer; on any other row, the card goes.
    fn card_on_cursor(&mut self, cx: &mut Context<Self>) {
        let on = self
            .side_cursor
            .as_ref()
            .filter(|c| super::side_section::is_root(c))
            // Copied: the card keeps the row it is for.
            .cloned();
        match on {
            Some(root) => {
                if self.side_card.as_ref().is_some_and(|c| c.root != root) {
                    self.close_card(cx);
                }
                self.hover_row(&root, true, cx);
                if let Some(card) = self.side_card.as_mut() {
                    card.keyed = true;
                }
            }
            None => self.close_card(cx),
        }
    }

    /// Scrolls the list so the cursor's row shows.
    pub(super) fn reveal_side_cursor(&self) {
        let Some(c) = &self.side_cursor else { return };
        if let Some(ix) = self
            .side_rows
            .iter()
            .position(|r| r.stop().as_ref() == Some(c))
        {
            self.side_list.scroll_to_reveal_item(ix);
        }
    }

    /// The conversation the cursor's row opens: the branch shown if it is that family's (where
    /// the user types, else in another pane), else its newest.
    pub(super) fn side_cursor_id(&self, cx: &gpui::App) -> Option<String> {
        let root = self.side_cursor_root(cx)?;
        let model = self.model.read(cx);
        self.side_rows.iter().find_map(|r| match r {
            // Copied: the caller acts on it past the borrow of the list.
            SideRow::Conversation(f) if f.root == root => Some(
                model
                    .shown_member(&f.members)
                    .unwrap_or(&f.latest.id)
                    .clone(),
            ),
            _ => None,
        })
    }

    /// Enter: the cursor's conversation opens, and the composer takes the focus.
    pub(super) fn side_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.side_cursor_root(cx);
        let row = self
            .side_rows
            .iter()
            .find(|r| r.stop().is_some() && r.stop() == at);
        match row {
            Some(SideRow::Section { section, .. }) => {
                let section = *section;
                self.toggle_section(section, cx);
                return;
            }
            Some(SideRow::Project { key, .. }) => {
                // Copied: the row is the list's.
                let key = key.clone();
                self.toggle_project(&key, cx);
                return;
            }
            Some(SideRow::More { key, .. }) => {
                // Copied: as above.
                let key = key.clone();
                self.toggle_more(&key, cx);
                return;
            }
            _ => {}
        }
        if let Some(id) = self.side_cursor_id(cx) {
            self.select(&id, window, cx);
        }
    }

    /// Right (`open`) or Left on the list: the cursor's project or section opens or closes; Left on
    /// a conversation inside a project takes the cursor up to it.
    pub(super) fn side_fold(&mut self, open: bool, cx: &mut Context<Self>) {
        let Some(at) = self.side_cursor_root(cx) else {
            return;
        };
        let Some(ix) = self
            .side_rows
            .iter()
            .position(|r| r.stop().as_ref() == Some(&at))
        else {
            return;
        };
        if let Some(node) = self.side_tree.get(&at) {
            if node.children && node.open != open {
                self.toggle_side_tree(&at, cx);
                return;
            }
            let next = if !open {
                // Owned: the cursor outlives the navigation facts borrowed for this key.
                node.parent.clone()
            } else if node.children {
                self.side_rows.get(ix + 1).and_then(SideRow::stop)
            } else {
                None
            };
            if let Some(next) = next {
                self.side_cursor = Some(next);
                self.reveal_side_cursor();
                self.card_on_cursor(cx);
                cx.notify();
                return;
            }
        }
        match &self.side_rows[ix] {
            SideRow::Project { key, open: now, .. } if *now != open => {
                // Copied: the row is the list's.
                let key = key.clone();
                self.toggle_project(&key, cx);
            }
            SideRow::Section {
                section, open: now, ..
            } if *now != open => {
                let section = *section;
                self.toggle_section(section, cx);
            }
            SideRow::Conversation(_) if !open => {
                // Up to the project above it, if it is in one: the first row above that heads
                // something is its project, or a section (then it is in none).
                let up = self.side_rows[..ix]
                    .iter()
                    .rev()
                    .find(|r| matches!(r, SideRow::Project { .. } | SideRow::Section { .. }))
                    .filter(|r| matches!(r, SideRow::Project { .. }))
                    .and_then(SideRow::stop);
                if let Some(up) = up {
                    self.side_cursor = Some(up);
                    self.reveal_side_cursor();
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    /// F2 or the row's pencil: the conversation opens and its title becomes a field.
    pub(super) fn side_rename(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.read(cx).current.as_deref() != Some(id.as_str()) {
            self.select(&id, window, cx);
        }
        self.start_rename(window, cx);
    }

    /// Delete: the cursor's conversation goes to the trash (with Undo), the cursor to the row
    /// that takes its place.
    pub(super) fn side_trash(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.side_cursor_id(cx) else {
            return;
        };
        let roots: Vec<String> = self
            .side_rows
            .iter()
            .filter_map(|r| match r {
                SideRow::Conversation(f) => Some(f.root.clone()),
                _ => None,
            })
            .collect();
        let at = self
            .side_cursor
            .as_ref()
            .and_then(|c| roots.iter().position(|r| r == c));
        self.trash_conversation(id, cx);
        self.side_cursor =
            at.and_then(|k| roots.get(k + 1).or(roots.get(k.wrapping_sub(1))).cloned());
        cx.notify();
    }
}
