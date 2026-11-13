//! The work lists in the terminal (`alpaa_engine::worklists`): the palette opens the dialog of
//! the lists of the conversation shown's project, one list at a time (Tab the next), its items in
//! their rank with their state and who holds each. Its keys start or pause the list, add an item
//! or a list in a field at its foot, edit the highlighted item's texts, mark it done or
//! verified, take it back from its agent, drop it (Ctrl+Z puts it back), move it (Alt and the
//! arrows), and Enter opens the conversation that holds it. M opens the list's other actions,
//! as the window's menu has them: how many items at once, its executor's and reviewer's presets,
//! its coordinator, its rules, its name, its export as Markdown, the trash (and the lists in it).

use std::path::PathBuf;
use std::time::Instant;

use alpaa_engine::worklists::{Edit, List, NewItem, State, said};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::App;
use super::list::Undo;
use super::overlay::Overlay;
use crate::composer::Composer;
use crate::port::Port;

/// The lists in the trash the other actions offer to bring back, the latest first: the dialog
/// stays within the smallest terminal.
const RESTORED: usize = 3;

/// What the field at the dialog's foot writes. Copied: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Writes {
    /// An item: the field's text is its title.
    Item,
    /// A new list's name.
    List,
    /// The list shown's new name.
    Rename,
    /// The list shown's rules (empty: the project's instructions file).
    Rules,
    /// The file the list shown is exported to.
    Export,
}

/// A row of the list's other actions (M), in the order the window's menu has them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum More {
    /// How many items at once: Enter or the arrows go round 1 to the engine's `PARALLEL_MOST`.
    Parallel,
    /// The executor's or the reviewer's preset (`reviewer`): Enter or the arrows go round the
    /// user's presets and none.
    Profile {
        reviewer: bool,
    },
    Coordinator,
    Rules,
    Rename,
    Export,
    Trash,
    /// A list of the project in the trash, by id, brought back.
    Restore(String),
}

/// The highlighted item's texts, edited in place of the keys: its title, what to do, when it is
/// done (`at`: the field with the keys).
pub struct ItemForm {
    /// The list it was opened on: saved there, whatever the dialog shows by then.
    pub list: String,
    pub item: u32,
    pub fields: [Composer; 3],
    pub at: usize,
}

/// The work lists' dialog.
pub struct WorklistsDialog {
    /// The highlighted item, by its row.
    pub sel: usize,
    /// The highlighted item by its number, once a key moved to it: followed when the list
    /// changes under the dialog (another interface moves or adds an item).
    pub item: Option<u32>,
    /// The list shown, by id; None: the project's first.
    pub list: Option<String>,
    /// The field at the foot, while it writes.
    pub field: Option<(Writes, Composer)>,
    /// The list a name, its rules or its export are written for: the one shown when the field
    /// opened, whatever the dialog shows by then.
    pub target: Option<String>,
    /// The list an export is being written for and the file typed: offered again in its field
    /// if the write fails.
    pub exporting: Option<(String, String)>,
    /// The highlighted item's texts, while they are edited.
    pub form: Option<ItemForm>,
    /// The list's other actions, while they show: the highlighted row.
    pub more: Option<usize>,
}

impl WorklistsDialog {
    /// The highlighted row of `list`: its item, wherever it went, else the row.
    pub fn row(&self, list: &List) -> usize {
        self.item
            .and_then(|n| list.items.iter().position(|i| i.id == n))
            .unwrap_or(self.sel)
            .min(list.items.len().saturating_sub(1))
    }

    /// Another list shown (or none): its first row highlighted.
    fn shows(&mut self, list: Option<String>) {
        self.list = list;
        self.sel = 0;
        self.item = None;
    }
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
            item: None,
            list: None,
            field: None,
            target: None,
            exporting: None,
            form: None,
            more: None,
        }));
    }

    /// The rows of the list's other actions (None: the project has no live list, only those in
    /// the trash): the presets only when the user has some (else the conversation's choice is
    /// the only one), the coordinator only when there is one elsewhere, then the latest lists of
    /// the project in the trash (`RESTORED`; the window's menu of lists has them all).
    pub fn more_rows(&self, list: Option<&List>) -> Vec<More> {
        let mut rows = Vec::new();
        if let Some(list) = list {
            rows.push(More::Parallel);
            if !self.order.presets.is_empty() {
                rows.push(More::Profile { reviewer: false });
                rows.push(More::Profile { reviewer: true });
            }
            // Not when it is the conversation shown: there is nowhere to go.
            if list
                .coordinator
                .as_deref()
                .is_some_and(|c| Some(c) != self.current.as_deref())
            {
                rows.push(More::Coordinator);
            }
            rows.extend([More::Rules, More::Rename, More::Export, More::Trash]);
        }
        let trashed =
            alpaa_engine::worklists::trashed_for(&self.worklists, self.folders(), &self.projects);
        // Copied: each row keeps its list's id, out of the lists' borrow.
        rows.extend(
            trashed
                .iter()
                .rev()
                .take(RESTORED)
                .map(|l| More::Restore(l.id.clone())),
        );
        rows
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
                // The rules may hold several lines, as the window writes them.
                KeyCode::Char('j') if ctrl && writes == Writes::Rules => field.insert("\n"),
                KeyCode::Enter
                    if writes == Writes::Rules && k.modifiers.contains(KeyModifiers::SHIFT) =>
                {
                    field.insert("\n")
                }
                KeyCode::Enter => {
                    // Owned: the text goes to the engine, out of the field it leaves.
                    let text = field.take().trim().to_string();
                    d.field = None;
                    let target = d.target.take();
                    // Empty rules are rules too: the project's instructions file then.
                    if !text.is_empty() || writes == Writes::Rules {
                        self.worklist_write(writes, text, target);
                    }
                }
                _ => {
                    super::dialog_keys::edit_field(field, k, ctrl);
                }
            }
            return;
        }
        if d.form.is_some() {
            self.worklist_form_key(k, ctrl);
            return;
        }
        if d.more.is_some() {
            self.worklist_more_key(k);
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
        // Whether the list runs: a review asked again on a paused one waits for it.
        let paused = self.overlay_list().is_some_and(|l| !l.running);
        // With no live list, M offers the lists of the project in the trash, if there are some.
        let restorable = list.is_some() || !self.more_rows(None).is_empty();
        let Some(Overlay::Worklists(d)) = &mut self.overlay else {
            return;
        };
        let n = items.len();
        let row = d
            .item
            .and_then(|m| items.iter().position(|(id, _)| *id == m));
        d.sel = row.unwrap_or(d.sel).min(n.saturating_sub(1));
        let sel = d.sel;
        let item = items.get(sel).copied();
        let alt = k.modifiers.contains(KeyModifiers::ALT);
        match k.code {
            KeyCode::Esc => self.overlay = None,
            KeyCode::Up if alt => self.worklist_move(sel, true),
            KeyCode::Down if alt => self.worklist_move(sel, false),
            KeyCode::Up | KeyCode::Down => {
                d.sel = match k.code {
                    KeyCode::Up => sel.saturating_sub(1),
                    _ => (sel + 1).min(n.saturating_sub(1)),
                };
                d.item = items.get(d.sel).map(|(id, _)| *id);
            }
            KeyCode::Tab => {
                let lists = self.worklists_here();
                // Copied: the next list's id, out of the lists' borrow.
                let next = list
                    .as_deref()
                    .and_then(|id| lists.iter().position(|l| l.id == id))
                    .and_then(|k| lists.get((k + 1) % lists.len()))
                    .map(|l| l.id.clone());
                if let (Some(next), Some(Overlay::Worklists(d))) = (next, &mut self.overlay) {
                    d.shows(Some(next));
                }
            }
            KeyCode::Enter => {
                // Copied: the holder's id, out of the lists' borrow, for the selection.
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
            KeyCode::Char('e' | 'E') if !ctrl => {
                // Allocated: the item's three texts in their fields, once per gesture.
                let texts = list
                    .as_deref()
                    .zip(item)
                    .and_then(|(l, (n, _))| self.worklist_item(l, n))
                    .map(|i| {
                        (
                            i.id,
                            [
                                Composer::with(&i.title),
                                Composer::with(&i.what),
                                Composer::with(&i.done_when),
                            ],
                        )
                    });
                if let (Some((item, fields)), Some(l), Some(Overlay::Worklists(d))) =
                    (texts, list, &mut self.overlay)
                {
                    d.form = Some(ItemForm {
                        list: l,
                        item,
                        fields,
                        at: 0,
                    });
                }
            }
            // The other actions; with no live list, the lists of the project in the trash.
            KeyCode::Char('m' | 'M') if !ctrl && restorable => d.more = Some(0),
            KeyCode::Char('n' | 'N') if !ctrl => {
                d.field = Some((Writes::List, Composer::default()))
            }
            KeyCode::Char('s' | 'S') if !ctrl => {
                if let Some(l) = &list {
                    self.port.worklist_run(l, !running, self.current.as_deref());
                }
            }
            KeyCode::Char('d' | 'D') if !ctrl => match (&list, item) {
                // Done already, its review stopped and its holder there: marked done again, it is
                // reviewed again.
                (Some(l), Some((n, State::Done))) if self.review_stopped(l, n) => {
                    self.port.worklist_edit(l, Edit::Review { item: n });
                    let words = match paused {
                        true => said::review_asked_paused(),
                        false => said::review_asked(),
                    };
                    // Owned: the line said, a moment.
                    self.worklist_line = Some((words.to_string(), self.now));
                }
                (Some(l), Some((n, was))) if was != State::Done => {
                    self.worklist_change(l, n, State::Done, was, said::changed());
                }
                _ => {}
            },
            KeyCode::Char('v' | 'V') if !ctrl => {
                if let (Some(l), Some((n, was))) = (&list, item)
                    && was != State::Verified
                {
                    self.worklist_change(l, n, State::Verified, was, said::changed());
                }
            }
            KeyCode::Char('r' | 'R') if !ctrl => {
                // Taken back from the chat that works on it (to do or in progress, as the
                // window offers it); Ctrl+Z gives it back to that chat, in the state it had.
                // Copied: the holder's id, out of the lists' borrow, for the undo.
                let held = list
                    .as_deref()
                    .zip(item)
                    .and_then(|(l, (n, _))| self.worklist_item(l, n))
                    .filter(|i| matches!(i.state, State::Todo | State::Doing))
                    .and_then(|i| i.holder.clone().map(|h| (i.id, h, i.from, i.state)));
                if let (Some(l), Some((n, by, from, state))) = (list, held) {
                    self.port.worklist_edit(&l, Edit::Release { item: n });
                    self.undo = Some((
                        Undo::Worklist {
                            list: l,
                            edits: vec![
                                Edit::Hold { item: n, by, from },
                                Edit::State { item: n, state },
                            ],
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

    /// Whether item `n` of `list`, done, had its review stopped, its holder still there to read.
    fn review_stopped(&self, list: &str, n: u32) -> bool {
        self.worklist_item(list, n).is_some_and(|i| {
            i.review == alpaa_engine::worklists::Phase::Stopped
                && i.holder
                    .as_deref()
                    .and_then(|h| self.meta(h))
                    .is_some_and(|m| m.trashed.is_none())
        })
    }

    fn worklist_item(&self, list: &str, n: u32) -> Option<&alpaa_engine::worklists::Item> {
        self.worklists
            .iter()
            .find(|l| l.id == list)
            .and_then(|l| l.item(n))
    }

    /// What the field wrote: an item added to the list shown (a list made first when the project
    /// has none), or a new list, shown at once; or the name, the rules or the export of list
    /// `target`, the one shown when the field opened. That list gone meanwhile, the field stays
    /// open with what was typed: nothing is written to another.
    fn worklist_write(&mut self, writes: Writes, text: String, target: Option<String>) {
        let project = alpaa_engine::worklists::project_of(self.folders(), &self.projects);
        if matches!(writes, Writes::Rename | Writes::Rules | Writes::Export) {
            let Some(l) = target
                .as_deref()
                .and_then(|t| self.worklists.iter().find(|l| l.id == t && !l.trashed))
            else {
                if let Some(Overlay::Worklists(d)) = &mut self.overlay {
                    d.field = Some((writes, Composer::with(&text)));
                    d.target = target;
                }
                return;
            };
            // Copied: the list's id and its texts, out of the lists' borrow, for the undo.
            let (id, title, rules) = (l.id.clone(), l.title.clone(), l.rules.clone());
            match writes {
                Writes::Rename => self.worklist_list_edit(
                    id,
                    Edit::Title(text),
                    Edit::Title(title),
                    said::renamed(),
                ),
                Writes::Rules => self.worklist_list_edit(
                    id,
                    Edit::Rules(text),
                    Edit::Rules(rules),
                    said::rules_changed(),
                ),
                _ => {
                    let markdown = alpaa_engine::worklists::markdown::export(l);
                    let file = export_path(&text, l.project.as_deref());
                    if let Some(Overlay::Worklists(d)) = &mut self.overlay {
                        // Kept: offered again in its field if the write fails.
                        d.exporting = Some((id, text));
                    }
                    self.port.write_export(file, markdown);
                }
            }
            return;
        }
        let list = match (writes, self.overlay_list().map(|l| l.id.clone())) {
            (Writes::Rename | Writes::Rules | Writes::Export, _) => return,
            (Writes::Item, Some(l)) => Some(l),
            // Owned: the engine keeps the title.
            (Writes::Item, None) => self
                .port
                .worklist_new(project, said::untitled().to_string()),
            (Writes::List, _) => {
                let made = self.port.worklist_new(project, text);
                if let (Some(id), Some(Overlay::Worklists(d))) = (&made, &mut self.overlay) {
                    // Copied: the dialog keeps the list it shows.
                    d.shows(Some(id.clone()));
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
            d.item = Some(n);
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

    /// A change of list `list` itself, with Ctrl+Z sending `back`.
    fn worklist_list_edit(&mut self, list: String, edit: Edit, back: Edit, words: &'static str) {
        self.port.worklist_edit(&list, edit);
        self.undo = Some((
            Undo::Worklist {
                list,
                edits: vec![back],
                said: words,
            },
            self.now,
        ));
    }

    /// A key while the highlighted item's texts are edited: Tab and the arrows go from field to
    /// field, Enter saves them (an empty title keeps the one it had), Esc leaves them as they
    /// were.
    fn worklist_form_key(&mut self, k: KeyEvent, ctrl: bool) {
        let Some(Overlay::Worklists(d)) = &mut self.overlay else {
            return;
        };
        let Some(form) = &mut d.form else {
            return;
        };
        let back = k.code == KeyCode::BackTab || k.modifiers.contains(KeyModifiers::SHIFT);
        match k.code {
            KeyCode::Esc => d.form = None,
            KeyCode::Tab | KeyCode::BackTab if back => form.at = (form.at + 2) % 3,
            KeyCode::Up => form.at = (form.at + 2) % 3,
            KeyCode::Tab | KeyCode::Down => form.at = (form.at + 1) % 3,
            KeyCode::Enter => {
                let Some(form) = d.form.take() else {
                    return;
                };
                self.worklist_save_texts(form);
            }
            _ => {
                super::dialog_keys::edit_field(&mut form.fields[form.at], k, ctrl);
            }
        }
    }

    /// The edited texts of an item saved on the list the form was opened on, with Ctrl+Z back to
    /// those it had. That list or item gone meanwhile, the form stays open with what was typed:
    /// nothing is written to another.
    fn worklist_save_texts(&mut self, form: ItemForm) {
        let Some(was) = self.worklist_item(&form.list, form.item) else {
            if let Some(Overlay::Worklists(d)) = &mut self.overlay {
                d.form = Some(form);
            }
            return;
        };
        // Copied: the texts it had, sent back by Ctrl+Z.
        let back = Edit::Texts {
            item: form.item,
            title: was.title.clone(),
            what: was.what.clone(),
            done_when: was.done_when.clone(),
        };
        let ItemForm {
            list, item, fields, ..
        } = form;
        // Owned: the texts go to the engine, out of the fields they leave.
        let [title, what, done_when] = fields.map(|f| f.text.trim().to_string());
        let title = if title.is_empty() {
            // Copied: an empty title keeps the one the item had.
            was.title.clone()
        } else {
            title
        };
        let edit = Edit::Texts {
            item,
            title,
            what,
            done_when,
        };
        if edit == back {
            return;
        }
        self.worklist_list_edit(list, edit, back, said::changed());
    }

    /// A key on the list's other actions: the arrows move, Left and Right turn a value (how many
    /// at once, a preset), Enter acts, Esc goes back to the items.
    fn worklist_more_key(&mut self, k: KeyEvent) {
        let rows = self.more_rows(self.overlay_list());
        let Some(Overlay::Worklists(d)) = &mut self.overlay else {
            return;
        };
        if rows.is_empty() {
            d.more = None;
            return;
        }
        let at = d.more.unwrap_or(0).min(rows.len() - 1);
        let turns = matches!(rows.get(at), Some(More::Parallel | More::Profile { .. }));
        match k.code {
            KeyCode::Esc => d.more = None,
            KeyCode::Up => d.more = Some(at.saturating_sub(1)),
            KeyCode::Down => d.more = Some((at + 1).min(rows.len() - 1)),
            KeyCode::Left if turns => self.worklist_more_act(rows.get(at), -1),
            KeyCode::Right if turns => self.worklist_more_act(rows.get(at), 1),
            KeyCode::Enter => self.worklist_more_act(rows.get(at), 1),
            _ => {}
        }
    }

    /// What row `row` of the list's other actions does: a value turned by `by` (how many at
    /// once, a preset), the coordinator opened, a field opened with what is there now, the list
    /// to the trash or one brought back.
    fn worklist_more_act(&mut self, row: Option<&More>, by: i8) {
        // A list of the project in the trash, brought back: with or without a list shown.
        if let Some(More::Restore(other)) = row {
            // Copied: the list brought back shows, and its undo names it.
            let other = other.clone();
            self.worklist_list_edit(
                other.clone(),
                Edit::Trash(false),
                Edit::Trash(true),
                said::restored(),
            );
            if let Some(Overlay::Worklists(d)) = &mut self.overlay {
                d.more = None;
                d.shows(Some(other));
            }
            return;
        }
        let Some(l) = self.overlay_list() else {
            return;
        };
        // Copied: what the row needs of the list, out of the dialog's borrow (a value turned
        // writes the other one back as it was).
        let (id, parallel, executor, reviewer, coordinator) = (
            l.id.clone(),
            l.parallel,
            l.executor.clone(),
            l.reviewer.clone(),
            l.coordinator.clone(),
        );
        let opens = match row {
            None | Some(More::Restore(_)) => return,
            Some(More::Parallel) => {
                let most = alpaa_engine::worklists::PARALLEL_MOST as i16;
                let n = (parallel as i16 - 1 + by as i16).rem_euclid(most) + 1;
                let back = Edit::Parallel(parallel);
                self.worklist_list_edit(
                    id,
                    Edit::Parallel(n as u8),
                    back,
                    said::parallel_changed(),
                );
                return;
            }
            Some(More::Profile {
                reviewer: of_reviewer,
            }) => {
                // The presets by name, and none first: the conversation's choice. Copied: a few
                // names, out of the settings' borrow, once per key.
                let names: Vec<Option<String>> = std::iter::once(None)
                    .chain(self.order.presets.iter().map(|p| Some(p.name.clone())))
                    .collect();
                let now = if *of_reviewer { &reviewer } else { &executor };
                let at = names.iter().position(|n| n == now).unwrap_or(0) as isize;
                // Copied: the name taken out of the list of choices.
                let next =
                    names[(at + by as isize).rem_euclid(names.len() as isize) as usize].clone();
                let back = Edit::Profiles {
                    // Copied: the one that does not change goes in both edits.
                    executor: executor.clone(),
                    reviewer: reviewer.clone(),
                };
                let to = match of_reviewer {
                    true => Edit::Profiles {
                        executor,
                        reviewer: next,
                    },
                    false => Edit::Profiles {
                        executor: next,
                        reviewer,
                    },
                };
                self.worklist_list_edit(id, to, back, said::profiles_changed());
                return;
            }
            Some(More::Coordinator) => {
                if let Some(c) = coordinator {
                    self.overlay = None;
                    self.select(&c);
                }
                return;
            }
            // Allocated: each field opens on what is there now, once per gesture.
            Some(More::Rules) => (Writes::Rules, Composer::with(&l.rules)),
            Some(More::Rename) => (Writes::Rename, Composer::with(&l.title)),
            Some(More::Export) => {
                // Allocated: the path offered in the field, once per gesture: its project's
                // folder first, else where the terminal runs (a relative path is read from it).
                let file = alpaa_engine::worklists::markdown::file_name(l);
                let shown = match l.project.as_deref() {
                    Some(dir) => dir.join(file).display().to_string(),
                    None => file,
                };
                (Writes::Export, Composer::with(&shown))
            }
            Some(More::Trash) => {
                self.worklist_list_edit(id, Edit::Trash(true), Edit::Trash(false), said::trashed());
                if let Some(Overlay::Worklists(d)) = &mut self.overlay {
                    d.more = None;
                    d.shows(None);
                }
                return;
            }
        };
        if let Some(Overlay::Worklists(d)) = &mut self.overlay {
            d.more = None;
            d.field = Some(opens);
            d.target = Some(id);
        }
    }
}

/// Where an export typed in the field goes: `~` at its start is the user's folder, and a
/// relative path is read from the list's project (else where the terminal runs), as the path
/// offered in the field is.
fn export_path(typed: &str, project: Option<&std::path::Path>) -> PathBuf {
    let home = || std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    let path = match typed.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => match home() {
            Some(h) => PathBuf::from(h).join(rest.trim_start_matches(['/', '\\'])),
            None => PathBuf::from(typed),
        },
        _ => PathBuf::from(typed),
    };
    if path.is_absolute() {
        return path;
    }
    let base = project
        .map(std::path::Path::to_path_buf)
        .or_else(|| std::env::current_dir().ok());
    match base {
        Some(base) => base.join(path),
        None => path,
    }
}
