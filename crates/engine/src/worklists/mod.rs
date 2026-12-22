//! Work lists ("Chantiers"): lists of items that a coordinating conversation has chats work on,
//! a few at a time, each item's work reviewed by a fresh reviewer before it counts as verified,
//! the list grown by the user or by an agent. a1pa keeps the lists itself, never in a Markdown
//! file: each list is a compact journal of events in the data folder (`journal`), replayed at the
//! start (`list`); agents touch it only through tools whose answers are bounded (`tools`, an agent
//! gets its item, never the whole list); the user sees and changes it in a panel, and exports it
//! as Markdown in one gesture (`markdown`).
//!
//! a1pa leads the work itself (`foreman`), as it runs the review: a list that runs has a chat
//! started for each free item, `parallel` at once, as a child of its coordinator, in its folders;
//! an item its holder marks done is reviewed (`review`), then verified; the next starts when a
//! slot frees. Its agents' reports reach the coordinator's journal quietly: it opens no turn for
//! them, and the user reads them there. Questions an item's agent asks the user (`ask_user`) are
//! decision cards in the coordinator (`questions`), whose answers go back to that agent.
//!
//! Lock order: the book's lock may take the list of conversations', never the other way.

mod api;
mod event;
pub(crate) mod foreman;
mod journal;
pub mod list;
pub mod markdown;
#[cfg(test)]
mod markdown_tests;
pub mod prompt;
pub mod said;
#[cfg(test)]
mod tests;
mod tools;
mod unmarked;

use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

pub(crate) use journal::Event;
pub use list::{Asked, Handoff, Item, List, Note, PARALLEL, PARALLEL_MOST, Phase, QUIET, State};

use crate::conversations::now_ms;
use crate::{EngineEvent, Inner};

/// A list as the book keeps it: its state, and its file.
struct Kept {
    list: List,
    file: journal::File,
    /// Framed events the disk refused, written again before the next ones (never lost while the
    /// process lives).
    pending: Vec<u8>,
}

/// Every work list, in memory, and the folder of their files.
pub(crate) struct Book {
    dir: PathBuf,
    lists: Mutex<Vec<Kept>>,
    /// One pump of the lists' work at a time (`foreman`), held across its awaits.
    pub(crate) pumping: tokio::sync::Mutex<()>,
    /// The reviewer whose findings each item answering its review waits on (`foreman`).
    reviewers: Mutex<std::collections::HashMap<(String, u32), String>>,
    /// How many times a1pa marked each item done for its agent (`unmarked`).
    auto: Mutex<std::collections::HashMap<(String, u32), u8>>,
}

/// Every list under `data` that reads, the oldest first, from its file as it is: nothing is
/// opened for appends or put aside (an export, with no engine).
pub(crate) fn read_only(data: &Path) -> Vec<List> {
    // Allocated: the lists, once per export (a few files of a few kilobytes).
    let mut lists = Vec::new();
    let entries = std::fs::read_dir(data.join("worklists"))
        .into_iter()
        .flatten();
    for path in entries.flatten().map(|e| e.path()) {
        if path.extension().is_none_or(|x| x != "wl") {
            continue;
        }
        let (Some(id), Ok(bytes)) = (path.file_stem(), std::fs::read(&path)) else {
            continue;
        };
        let read = journal::read(&bytes);
        if read.later || read.foreign {
            continue;
        }
        let mut list = List::new(id.to_string_lossy().into_owned(), 0);
        for (at, ev) in read.events {
            list.apply(ev, at);
        }
        lists.push(list);
    }
    lists.sort_by(|a, b| (a.made, &a.id).cmp(&(b.made, &b.id)));
    lists
}

impl Book {
    /// The lists kept in `data`: none without the folder. A file that is not ours from its first
    /// bytes is put aside (`.bad`), never written over.
    pub(crate) fn load(data: &Path) -> Book {
        let dir = data.join("worklists");
        // Allocated: the lists, once at the start (a few files of a few kilobytes).
        let mut lists = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let path = e.path();
                if path.extension().and_then(|x| x.to_str()) != Some("wl") {
                    continue;
                }
                let Some(id) = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(str::to_string)
                else {
                    continue;
                };
                let bytes = match std::fs::read(&path) {
                    Ok(b) => b,
                    Err(e) => {
                        tracing::warn!("work list {id}: not read ({e}); left as it is");
                        continue;
                    }
                };
                let read = journal::read(&bytes);
                if read.later {
                    tracing::warn!("work list {id}: written by a later a1pa; left as it is");
                    continue;
                }
                if read.foreign {
                    tracing::warn!("work list {id}: not one of ours; put aside");
                    if !crate::saver::keep_aside(&path) {
                        tracing::warn!("work list {id}: could not be put aside");
                    }
                    continue;
                }
                let mut list = List::new(id, 0);
                for (at, ev) in read.events {
                    list.apply(ev, at);
                }
                lists.push(Kept {
                    list,
                    file: journal::File::at(path, read.whole),
                    pending: Vec::new(),
                });
            }
        }
        lists.sort_by(|a, b| (a.list.made, &a.list.id).cmp(&(b.list.made, &b.list.id)));
        Book {
            dir,
            lists: Mutex::new(lists),
            pumping: tokio::sync::Mutex::new(()),
            reviewers: Mutex::default(),
            auto: Mutex::default(),
        }
    }

    /// The items conversation `holder` works on in list `list` heard nothing new from its turn
    /// that just ended: one more quiet turn each (in memory, never a nudge).
    pub(crate) fn quiet_tick(&self, list: &str, holder: &str) {
        let mut lists = self.lists.lock();
        let Some(kept) = lists.iter_mut().find(|k| k.list.id == list) else {
            return;
        };
        for i in kept
            .list
            .items
            .iter_mut()
            .filter(|i| i.holder.as_deref() == Some(holder) && i.state == State::Doing)
        {
            if i.seen == i.changed {
                i.quiet += 1;
            } else {
                i.seen = i.changed;
            }
        }
    }

    /// Every list, as the interfaces get them. Copied: they outlive the book's lock.
    pub(crate) fn all(&self) -> Vec<List> {
        self.lists.lock().iter().map(|k| k.list.clone()).collect()
    }

    /// List `id`, copied out of the book's lock (tests, which compare it).
    #[cfg(test)]
    pub(crate) fn get(&self, id: &str) -> Option<List> {
        self.lists
            .lock()
            .iter()
            .find(|k| k.list.id == id)
            .map(|k| k.list.clone())
    }

    /// Reads list `id` under the book's lock.
    pub(crate) fn read<T>(&self, id: &str, f: impl FnOnce(&List) -> T) -> Option<T> {
        self.lists
            .lock()
            .iter()
            .find(|k| k.list.id == id)
            .map(|k| f(&k.list))
    }

    /// Reads every list under the book's lock.
    pub(crate) fn each<T>(&self, f: impl FnMut(&List) -> Option<T>) -> Vec<T> {
        self.lists
            .lock()
            .iter()
            .map(|k| &k.list)
            .filter_map(f)
            .collect()
    }

    /// A new list, made by its first events. Its id.
    pub(crate) fn make(&self, title: String, project: Option<PathBuf>, more: Vec<Event>) -> String {
        let id = crate::conversations::new_id();
        let at = now_ms();
        let path = self.dir.join(format!("{id}.wl"));
        // Owned: the book keeps the list, the first event its title and project.
        let mut kept = Kept {
            list: List::new(id.clone(), at),
            file: journal::File::at(path, 0),
            pending: Vec::new(),
        };
        let first = Event::Made { title, project };
        let events = std::iter::once(first).chain(more);
        write(&mut kept, events, at);
        self.lists.lock().push(kept);
        id
    }

    /// Changes list `id` by `f`, which reads it and answers the events to apply (none: nothing),
    /// and a value; under the book's lock, so what it read is what the events change (a claim
    /// is taken once). None: no such list.
    pub(crate) fn change<T>(
        &self,
        id: &str,
        f: impl FnOnce(&List) -> (Vec<Event>, T),
    ) -> Option<T> {
        let mut lists = self.lists.lock();
        let kept = lists.iter_mut().find(|k| k.list.id == id)?;
        let (events, out) = f(&kept.list);
        if !events.is_empty() {
            write(kept, events.into_iter(), now_ms());
        }
        Some(out)
    }

    /// A list's file's bytes (the measures).
    #[cfg(test)]
    pub(crate) fn bytes(&self, id: &str) -> u64 {
        self.lists
            .lock()
            .iter()
            .find(|k| k.list.id == id)
            .map_or(0, |k| k.file.len())
    }
}

/// Applies `events` at `at` to `kept`'s list, then writes those that changed it, in one write.
fn write(kept: &mut Kept, events: impl Iterator<Item = Event>, at: i64) {
    // Allocated: the framed events, once per change (a few hundred bytes).
    let mut framed = std::mem::take(&mut kept.pending);
    for ev in events {
        // Encoded first, then moved into the list: dropped again if it changed nothing.
        let mark = framed.len();
        framed.extend_from_slice(&journal::encode(&ev, at));
        if !kept.list.apply(ev, at) {
            framed.truncate(mark);
        }
    }
    if framed.is_empty() {
        return;
    }
    if let Err(e) = kept.file.append(&framed) {
        // Kept for the next write: never lost while the process lives.
        tracing::warn!(
            "work list {}: events not written now ({e}); written with the next",
            kept.list.id
        );
        kept.pending = framed;
    }
}

/// The project a conversation in folders `folders` works in, as a list belongs to it: its first
/// folder's (None: no folder).
pub fn project_of(folders: &[PathBuf], projects: &crate::projects::Projects) -> Option<PathBuf> {
    // Owned: a new list keeps its project.
    folders.first().map(|f| projects.of(f).to_path_buf())
}

/// The live lists of the project of a conversation in folders `folders` (those without a project
/// for a conversation without folder), oldest first: what its interfaces show.
pub fn lists_for<'a>(
    lists: &'a [List],
    folders: &[PathBuf],
    projects: &crate::projects::Projects,
) -> Vec<&'a List> {
    in_project(lists, folders, projects, false)
}

/// The lists of that project in the trash: what the panel offers to bring back.
pub fn trashed_for<'a>(
    lists: &'a [List],
    folders: &[PathBuf],
    projects: &crate::projects::Projects,
) -> Vec<&'a List> {
    in_project(lists, folders, projects, true)
}

fn in_project<'a>(
    lists: &'a [List],
    folders: &[PathBuf],
    projects: &crate::projects::Projects,
    trashed: bool,
) -> Vec<&'a List> {
    let here = folders.first().map(|f| projects.of(f));
    // Borrowed: the lists shown, a few.
    lists
        .iter()
        .filter(|l| l.trashed == trashed)
        .filter(|l| match (&l.project, here) {
            (Some(p), Some(h)) => projects.of(p) == h,
            (None, None) => true,
            _ => false,
        })
        .collect()
}

/// What an interface changes of a list. Cloned: a gesture's undo may send it again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Edit {
    Title(String),
    Rules(String),
    Parallel(u8),
    Profiles {
        executor: Option<String>,
        reviewer: Option<String>,
    },
    /// An item's texts as the user wrote them.
    Texts {
        item: u32,
        title: String,
        what: String,
        done_when: String,
    },
    After {
        item: u32,
        after: Vec<u32>,
    },
    /// Moved before item `before`; None: to the end.
    Move {
        item: u32,
        before: Option<u32>,
    },
    State {
        item: u32,
        state: State,
    },
    /// Taken back from the conversation that holds it.
    Release {
        item: u32,
    },
    /// Given back to conversation `by`, whose work on it read from `from` (a release's undo).
    Hold {
        item: u32,
        by: String,
        from: u64,
    },
    /// Taken out for good: an added item's undo.
    Remove {
        item: u32,
    },
    Note {
        item: u32,
        text: String,
    },
    Trash(bool),
    /// A done item whose review stopped, reviewed again.
    Review {
        item: u32,
    },
}

/// An item to add, as the user or an agent writes it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewItem {
    pub title: String,
    #[serde(default)]
    pub what: String,
    #[serde(default)]
    pub done_when: String,
    #[serde(default)]
    pub after: Vec<u32>,
}

impl Edit {
    /// The event it makes on `list`; None: it changes nothing there.
    fn event(self, list: &List) -> Option<Event> {
        Some(match self {
            Edit::Title(t) => Event::Titled(t.trim().to_string()),
            Edit::Rules(t) => Event::Rules(t.trim().to_string()),
            Edit::Parallel(n) => Event::Parallel(n.max(1)),
            Edit::Profiles { executor, reviewer } => Event::Profiles { executor, reviewer },
            Edit::Texts {
                item,
                title,
                what,
                done_when,
            } => {
                list.item(item)?;
                Event::Texts {
                    item,
                    title: title.trim().to_string(),
                    what: what.trim().to_string(),
                    done_when: done_when.trim().to_string(),
                }
            }
            Edit::After { item, after } => {
                list.item(item)?;
                Event::After {
                    item,
                    after: after.into_iter().filter(|a| *a != item).collect(),
                }
            }
            Edit::Move { item, before } => Event::Moved { item, before },
            Edit::State { item, state } => Event::State { item, state },
            Edit::Release { item } => Event::Released { item },
            Edit::Hold { item, by, from } => Event::Claimed { item, by, from },
            Edit::Remove { item } => Event::Removed { item },
            Edit::Note { item, text } => Event::Note {
                item,
                by: None,
                text: text.trim().to_string(),
            },
            Edit::Trash(on) => Event::Trashed(on),
            Edit::Review { item } => {
                list.item(item)
                    .filter(|i| i.state == State::Done && i.review == Phase::Stopped)?;
                Event::Review {
                    item,
                    phase: Phase::None,
                }
            }
        })
    }
}

impl Inner {
    /// Tells every interface the lists as they are now.
    pub(crate) fn emit_worklists(&self) {
        self.emit(EngineEvent::Worklists(self.worklists.all()));
    }

    /// The lists conversation `id` is tied to: the one it coordinates, those it holds items of
    /// not verified yet (done ones under review included).
    pub(crate) fn lists_of(&self, id: &str) -> Vec<String> {
        self.worklists.each(|l| {
            let tied = !l.trashed
                && (l.coordinator.as_deref() == Some(id) || foreman::holds_unverified(l, id));
            // Owned: the ids outlive the book's lock.
            tied.then(|| l.id.clone())
        })
    }

    /// What the turn about to run reads of the work lists conversation `id` is tied to, after the
    /// view (`prompt::block`); `tools`: its model can call their tools. None: nothing to tell.
    pub(crate) fn worklist_block(&self, id: &str, tools: bool) -> Option<String> {
        if !tools {
            return None;
        }
        let lists = self.worklists.each(|l| {
            let tied = !l.trashed
                && (l.coordinator.as_deref() == Some(id) || l.held_by(id).next().is_some());
            // Copied: the few lists tied to it, read once per turn out of the book's lock.
            tied.then(|| l.clone())
        });
        prompt::block(&lists, id)
    }

    /// Whether `text`, mail for conversation `to`, is the report of a conversation that holds an
    /// item of a list `to` coordinates, or that of a review a1pa started and that was stopped: it
    /// waits in `to`'s journal without opening a turn.
    pub(crate) fn worklist_report(&self, to: &str, text: &str) -> bool {
        let Some(r) = crate::subchats::said::read(alpaa_core::Kind::Work, text) else {
            return false;
        };
        use crate::subchats::said::Said;
        // A review a1pa started, stopped (the user's Stop, an item changed or taken back under
        // it): nothing to answer, whoever held the work since; an item says where it stands.
        if r.said == Said::Stopped && self.is_reviewer(r.id) {
            return true;
        }
        // A failure, an approval waiting or a stop wakes the coordinator, as any child's would.
        if !matches!(r.said, Said::Finished | Said::Silent) {
            return false;
        }
        !self
            .worklists
            .each(|l| {
                let ours = l.coordinator.as_deref() == Some(to)
                    && l.items.iter().any(|i| i.holder.as_deref() == Some(r.id));
                ours.then_some(())
            })
            .is_empty()
    }

    /// Whether conversation `id` is there and not in the trash.
    pub(crate) fn alive(&self, id: &str) -> bool {
        self.convs
            .lock()
            .get(id)
            .is_some_and(|m| m.trashed.is_none())
    }
}

impl Inner {
    /// The user answered the questions of set `n` that `from` asked about an item: the item's
    /// journal keeps the answers (`words`, one per question).
    pub(crate) fn worklist_answered(
        &self,
        from: &crate::questions::Asker,
        n: u32,
        words: &[String],
    ) {
        let Some(item) = from.item else {
            return;
        };
        let text = words.join("\n");
        self.worklists.change(&from.list, |l| {
            // Allocated: the event, once per answer, or none for an item gone.
            let events = l
                .item(item)
                .map(|_| Event::Answered { item, n, text })
                .into_iter()
                .collect();
            (events, ())
        });
        self.emit_worklists();
    }

    /// Item `item` added to list `list` by conversation `by` (None: the user). Its number.
    pub(crate) fn add_item(&self, list: &str, item: NewItem, by: Option<String>) -> Option<u32> {
        self.worklists.change(list, |l| {
            let n = l.next;
            let ev = Event::Added {
                item: n,
                title: item.title.trim().to_string(),
                what: item.what.trim().to_string(),
                done_when: item.done_when.trim().to_string(),
                after: item
                    .after
                    .into_iter()
                    .filter(|a| l.item(*a).is_some())
                    .collect(),
                by,
            };
            (vec![ev], n)
        })
    }
}
