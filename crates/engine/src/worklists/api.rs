//! What the interfaces ask of the work lists (`worklists`): the lists, a new one, an item added,
//! a change, a list started or paused, its Markdown out and in.

use std::path::PathBuf;

use super::{Edit, List, NewItem, State, markdown, prompt, said};
use crate::Engine;

impl Engine {
    /// Every work list (the panel's), the trashed ones too (an undo brings them back).
    pub fn worklists(&self) -> Vec<List> {
        self.inner.worklists.all()
    }

    /// A new list in project `project` (None: no folder), titled `title`. Its id.
    pub fn worklist_new(&self, project: Option<PathBuf>, title: String) -> String {
        let title = match title.trim() {
            "" => said::untitled().to_string(),
            t => t.to_string(),
        };
        let id = self.inner.worklists.make(title, project, Vec::new());
        self.inner.emit_worklists();
        id
    }

    /// An item the user adds to list `list`. Its number; None: no such list.
    pub fn worklist_add(&self, list: &str, item: NewItem) -> Option<u32> {
        let n = self.inner.add_item(list, item, None)?;
        self.inner.emit_worklists();
        crate::worklists::foreman::pump(&self.inner, list);
        Some(n)
    }

    /// A change the user makes to list `list`. Whether it changed something. A gesture that
    /// takes an item from the chat at work on it (removed, dropped, taken back, to do again)
    /// stops that chat's turn; an item given back to a chat while another one took it meanwhile
    /// is refused (two chats never hold one item).
    pub fn worklist_edit(&self, list: &str, edit: Edit) -> bool {
        let inner = &self.inner;
        // Owned: the chat stopped after the book's lock.
        let mut taken: Option<String> = None;
        // The reviewer of an item the user changes under its review (owned, stopped after the
        // lock): its review is of an item that is no longer as it read it.
        let mut reviewing: Option<String> = None;
        // The chat at work on an item whose texts change, and what it is told of them (owned:
        // posted after the book's lock).
        let mut tell: Option<(String, String)> = None;
        let changed = inner
            .worklists
            .change(list, |l| {
                let holder = |n: u32| l.item(n).and_then(|i| i.holder.as_deref());
                match &edit {
                    Edit::Hold { item, by, .. }
                        if holder(*item).is_some_and(|h| h != by && inner.alive(h)) =>
                    {
                        return (Vec::new(), false);
                    }
                    // A review asked again reads its holder's work: gone, nothing to read.
                    Edit::Review { item } if !holder(*item).is_some_and(|h| inner.alive(h)) => {
                        return (Vec::new(), false);
                    }
                    Edit::Remove { item }
                    | Edit::Release { item }
                    | Edit::State {
                        item,
                        state: State::Dropped | State::Todo,
                    } => taken = holder(*item).map(str::to_string),
                    _ => {}
                }
                if let Edit::Remove { item } | Edit::Release { item } | Edit::State { item, .. } =
                    &edit
                    && let Some(super::Phase::Running(r)) = l.item(*item).map(|i| &i.review)
                {
                    reviewing = Some(r.clone());
                }
                // The texts of an item a chat works on: it reads them again, as they are now.
                let told = match &edit {
                    Edit::Texts {
                        item,
                        title,
                        what,
                        done_when,
                    } => l
                        .item(*item)
                        .filter(|i| matches!(i.state, State::Todo | State::Doing))
                        .and_then(|i| i.holder.as_deref())
                        .filter(|h| inner.alive(h))
                        // Owned: the chat's id and its words outlive the book's lock.
                        .map(|h| {
                            let words = prompt::changed(l, *item, [title, what, done_when]);
                            (h.to_string(), words)
                        }),
                    _ => None,
                };
                let Some(ev) = edit.event(l) else {
                    return (Vec::new(), false);
                };
                tell = told;
                // Allocated: the one event, once per gesture.
                (vec![ev], true)
            })
            .unwrap_or(false);
        if !changed {
            return false;
        }
        if let Some(h) = taken.filter(|h| inner.at_work(h)) {
            self.stop(&h);
        }
        if let Some(r) = reviewing {
            self.stop(&r);
        }
        if let Some((h, text)) = tell {
            inner.post_mail(&h, text);
        }
        inner.emit_worklists();
        crate::worklists::foreman::pump(inner, list);
        true
    }

    /// List `list` runs (a1pa starts its items' chats) or pauses (none starts; those at work go
    /// on). Started from conversation `from`, which coordinates it when it has no coordinator
    /// yet (None: a new conversation in its project does).
    pub fn worklist_run(&self, list: &str, on: bool, from: Option<String>) {
        crate::worklists::foreman::run(&self.inner, list, on, from);
    }

    /// List `list` as Markdown, to read, share or put in git.
    pub fn worklist_export(&self, list: &str) -> Option<String> {
        self.inner.worklists.read(list, markdown::export)
    }

    /// A list read from Markdown (`markdown::import`), in project `project`. Its id; Err: the
    /// text holds no item.
    pub fn worklist_import(
        &self,
        project: Option<PathBuf>,
        text: String,
    ) -> Result<String, String> {
        let read = markdown::import(&text);
        if read.items.is_empty() {
            return Err(said::import_empty().to_string());
        }
        let title = match read.title.trim() {
            "" => said::untitled().to_string(),
            t => t.to_string(),
        };
        let events = read.events();
        let id = self.inner.worklists.make(title, project, events);
        self.inner.emit_worklists();
        Ok(id)
    }
}
