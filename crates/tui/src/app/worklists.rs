//! The work lists in the terminal (`alpaa_engine::worklists`): the palette opens the dialog of
//! the lists of the conversation shown's project, one list at a time (Tab the next), its items in
//! their rank with their state and who holds each. Its keys start or pause the list, add an item
//! or a list in a field at its foot, mark the highlighted item done, drop it (Ctrl+Z puts it
//! back), move it (Alt and the arrows), and Enter opens the conversation that holds it.

use std::time::Instant;

use alpaa_engine::worklists::{Edit, List, NewItem, State, said};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::App;
use super::list::Undo;
use super::overlay::Overlay;
use crate::composer::Composer;
use crate::port::Port;

/// What the field at the dialog's foot writes. Copied: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Writes {
    /// An item: the field's text is its title.
    Item,
    /// A new list's name.
    List,
}

/// The work lists' dialog.
pub struct WorklistsDialog {
    /// The highlighted item, by its row.
    pub sel: usize,
    /// The list shown, by id; None: the project's first.
    pub list: Option<String>,
    /// The field at the foot, while it writes.
    pub field: Option<(Writes, Composer)>,
}

impl<P: Port> App<P> {
    /// The lists of the conversation shown's project, oldest first.
    pub fn worklists_here(&self) -> Vec<&List> {
        alpaa_engine::worklists::lists_for(&self.worklists, self.folders(), &self.projects)
    }

    /// The list the dialog shows: the one picked while it is still the project's, else its
    /// first.
    pub fn worklist_shown(&self, d: &WorklistsDialog) -> Option<&List> {
        let lists = self.worklists_here();
        d.list
            .as_deref()
            .and_then(|id| lists.iter().find(|l| l.id == id).copied())
            .or_else(|| lists.first().copied())
    }

    pub(super) fn open_worklists(&mut self) {
        self.overlay = Some(Overlay::Worklists(WorklistsDialog {
            sel: 0,
            list: None,
            field: None,
        }));
    }

    /// The line an item finished leaves under the composer, a moment.
    pub fn worklist_note(&self) -> Option<&str> {
        self.worklist_line
            .as_ref()
            .filter(|(_, at)| self.now.saturating_duration_since(*at) < super::usage::SAID)
            .map(|(l, _)| l.as_str())
    }

    /// When that line goes, if it shows.
    pub(super) fn worklist_note_ends(&self) -> Option<Instant> {
        self.worklist_line
            .as_ref()
            .map(|(_, at)| *at + super::usage::SAID)
    }

    pub(super) fn worklists_key(&mut self, k: KeyEvent, ctrl: bool) {
        let Some(Overlay::Worklists(d)) = &mut self.overlay else {
            return;
        };
        if let Some((writes, field)) = &mut d.field {
            let writes = *writes;
            match k.code {
                KeyCode::Esc => d.field = None,
                KeyCode::Enter => {
                    let text = field.take().trim().to_string();
                    d.field = None;
                    if !text.is_empty() {
                        self.worklist_write(writes, text);
                    }
                }
                _ => {
                    super::dialog_keys::edit_field(field, k, ctrl);
                }
            }
            return;
        }
        // Copied: the list's id and its items' numbers, out of the dialog's borrow.
        let (list, items, running) = match self.overlay_list() {
            Some(l) => (
                Some(l.id.clone()),
                l.items.iter().map(|i| (i.id, i.state)).collect::<Vec<_>>(),
                l.running,
            ),
            None => (None, Vec::new(), false),
        };
        let Some(Overlay::Worklists(d)) = &mut self.overlay else {
            return;
        };
        let n = items.len();
        d.sel = d.sel.min(n.saturating_sub(1));
        let sel = d.sel;
        let item = items.get(sel).copied();
        let alt = k.modifiers.contains(KeyModifiers::ALT);
        match k.code {
            KeyCode::Esc => self.overlay = None,
            KeyCode::Up if alt => self.worklist_move(sel, true),
            KeyCode::Down if alt => self.worklist_move(sel, false),
            KeyCode::Up => d.sel = sel.saturating_sub(1),
            KeyCode::Down => d.sel = (sel + 1).min(n.saturating_sub(1)),
            KeyCode::Tab => {
                let lists = self.worklists_here();
                // Copied: the next list's id, out of the lists' borrow.
                let next = list
                    .as_deref()
                    .and_then(|id| lists.iter().position(|l| l.id == id))
                    .and_then(|k| lists.get((k + 1) % lists.len()))
                    .map(|l| l.id.clone());
                if let (Some(next), Some(Overlay::Worklists(d))) = (next, &mut self.overlay) {
                    d.list = Some(next);
                    d.sel = 0;
                }
            }
            KeyCode::Enter => {
                let holder = list
                    .as_deref()
                    .zip(item)
                    .and_then(|(l, (n, _))| self.worklist_item(l, n))
                    .and_then(|i| i.holder.clone());
                if let Some(id) = holder {
                    self.overlay = None;
                    self.select(&id);
                }
            }
            KeyCode::Char('a' | 'A') if !ctrl => {
                d.field = Some((Writes::Item, Composer::default()))
            }
            KeyCode::Char('n' | 'N') if !ctrl => {
                d.field = Some((Writes::List, Composer::default()))
            }
            KeyCode::Char('s' | 'S') if !ctrl => {
                if let Some(l) = &list {
                    self.port.worklist_run(l, !running, self.current.as_deref());
                }
            }
            KeyCode::Char('d' | 'D') if !ctrl => {
                if let (Some(l), Some((n, was))) = (&list, item)
                    && was != State::Done
                {
                    self.worklist_change(l, n, State::Done, was, said::changed());
                }
            }
            KeyCode::Char('v' | 'V') if !ctrl => {
                if let (Some(l), Some((n, was))) = (&list, item)
                    && was != State::Verified
                {
                    self.worklist_change(l, n, State::Verified, was, said::changed());
                }
            }
            KeyCode::Char('r' | 'R') if !ctrl => {
                // Taken back from the chat that holds it; Ctrl+Z gives it back to that chat.
                let held = list
                    .as_deref()
                    .zip(item)
                    .and_then(|(l, (n, _))| self.worklist_item(l, n))
                    .and_then(|i| i.holder.clone().map(|h| (i.id, h, i.from)));
                if let (Some(l), Some((n, by, from))) = (list, held) {
                    self.port.worklist_edit(&l, Edit::Release { item: n });
                    self.undo = Some((
                        Undo::Worklist {
                            list: l,
                            edits: vec![Edit::Hold { item: n, by, from }],
                            said: said::released(),
                        },
                        self.now,
                    ));
                }
            }
            KeyCode::Delete => {
                if let (Some(l), Some((n, was))) = (&list, item)
                    && was != State::Dropped
                {
                    self.worklist_change(l, n, State::Dropped, was, said::dropped());
                }
            }
            // The dialog's letters are its keys: none goes to the composer while it is open, so
            // no word typed by habit starts, marks or drops anything.
            _ => {}
        }
    }

    /// The list the open dialog shows.
    fn overlay_list(&self) -> Option<&List> {
        match &self.overlay {
            Some(Overlay::Worklists(d)) => self.worklist_shown(d),
            _ => None,
        }
    }

    fn worklist_item(&self, list: &str, n: u32) -> Option<&alpaa_engine::worklists::Item> {
        self.worklists
            .iter()
            .find(|l| l.id == list)
            .and_then(|l| l.item(n))
    }

    /// What the field wrote: an item added to the list shown (a list made first when the project
    /// has none), or a new list, shown at once.
    fn worklist_write(&mut self, writes: Writes, text: String) {
        let project = alpaa_engine::worklists::project_of(self.folders(), &self.projects);
        let list = match (writes, self.overlay_list().map(|l| l.id.clone())) {
            (Writes::Item, Some(l)) => Some(l),
            // Owned: the engine keeps the title.
            (Writes::Item, None) => self
                .port
                .worklist_new(project, said::untitled().to_string()),
            (Writes::List, _) => {
                let made = self.port.worklist_new(project, text);
                if let (Some(id), Some(Overlay::Worklists(d))) = (&made, &mut self.overlay) {
                    // Copied: the dialog keeps the list it shows.
                    d.list = Some(id.clone());
                    d.sel = 0;
                }
                return;
            }
        };
        let Some(list) = list else {
            return;
        };
        if let Some(Overlay::Worklists(d)) = &mut self.overlay {
            // Copied: the dialog keeps the list it shows, the command takes it too.
            d.list = Some(list.clone());
        }
        let item = NewItem {
            title: text,
            ..NewItem::default()
        };
        if let Some(n) = self.port.worklist_add(&list, item) {
            self.undo = Some((
                Undo::Worklist {
                    list,
                    edits: vec![Edit::Remove { item: n }],
                    said: said::added(),
                },
                self.now,
            ));
        }
    }

    /// Item `n` to state `to`, with Ctrl+Z back to `was`.
    fn worklist_change(&mut self, list: &str, n: u32, to: State, was: State, words: &'static str) {
        self.port
            .worklist_edit(list, Edit::State { item: n, state: to });
        self.undo = Some((
            Undo::Worklist {
                // Owned: the undo outlives the dialog.
                list: list.to_string(),
                edits: vec![Edit::State {
                    item: n,
                    state: was,
                }],
                said: words,
            },
            self.now,
        ));
    }

    /// The item at row `sel` one place up (`up`) or down, the highlight with it.
    fn worklist_move(&mut self, sel: usize, up: bool) {
        // Copied: the items' numbers in their rank, once per key.
        let Some((list, order)) = self.overlay_list().map(|l| {
            (
                l.id.clone(),
                l.items.iter().map(|i| i.id).collect::<Vec<_>>(),
            )
        }) else {
            return;
        };
        let Some(&n) = order.get(sel) else {
            return;
        };
        let (before, to) = match up {
            true if sel > 0 => (Some(order[sel - 1]), sel - 1),
            false if sel + 1 < order.len() => (order.get(sel + 2).copied(), sel + 1),
            _ => return,
        };
        self.port
            .worklist_edit(&list, Edit::Move { item: n, before });
        if let Some(Overlay::Worklists(d)) = &mut self.overlay {
            d.sel = to;
        }
        self.undo = Some((
            Undo::Worklist {
                list,
                edits: vec![Edit::Move {
                    item: n,
                    before: order.get(sel + 1).copied(),
                }],
                said: said::moved(),
            },
            self.now,
        ));
    }
}
