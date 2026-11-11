//! Every conversation the import knows of, listed without importing any: the "Import
//! conversations" dialog of the window and the terminal, which picks some (`What::Chosen`).
//!
//! The rows come at once from a listing of the sources' folders (`detect::units`, file sizes and
//! dates only), then each is read off the interfaces' threads, a few at once, the newest first
//! (`glance`): the title the import gives it, its last message, its project's folder (`look`).
//! What was read is kept by path, length and date, so looking again reads only what changed. A
//! row is placed by its last message when it was read before the list first shows (most are: a
//! look waits a moment before it shows), else by its log's last change, and the order then holds
//! while the list is read. An export the user adds is read whole (one file), its
//! chats listed once it is. Listing writes nothing.

mod look;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use super::detect::{self, Unit};
use super::glance::{self, Glance, Held};
use super::job::known;
use super::{Chosen, ImportView, Origin, Outcome, Problem, What, codex};
use crate::Inner;

/// A conversation found, imported or not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    pub origin: Origin,
    /// Its source's key (`src` in the meta of the conversation it becomes).
    pub key: String,
    /// Its log, its folder (a JSONL memory), or the file holding it (an export).
    pub path: PathBuf,
    /// The title the import gives it (the conversation's own once imported); None until read.
    pub title: Option<String>,
    /// The folder its session worked in.
    pub folder: Option<String>,
    /// Its last message's date (milliseconds); None until read.
    pub last: Option<i64>,
    /// The list's order: its last message when it was read before the list showed (a chat's
    /// always is), else when its log was last written; it holds once shown.
    pub when: i64,
    /// Its messages, where counting them reads nothing more (a JSONL memory, a chat).
    pub messages: Option<u64>,
    pub state: State,
    /// What the list shows of it is read.
    pub read: bool,
}

/// What importing a conversation found would do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Never imported.
    New,
    /// Imported as this conversation, nothing new since.
    Imported(String),
    /// Imported as this conversation, and its source grew since: this many messages more (None:
    /// not counted yet).
    Grown(String, Option<u64>),
    /// Its conversation is in the trash: left out, as by every import.
    Trashed,
    /// Read after it showed, it holds nothing to import (the next look at the folders leaves it
    /// out; a look at the states only keeps it, so nothing moves while the list shows).
    Empty,
}

impl Found {
    /// Whether it can be picked: anything but the trash's and what holds nothing (an imported
    /// one picked imports nothing, and opens).
    pub fn pickable(&self) -> bool {
        !matches!(self.state, State::Trashed | State::Empty)
    }

    /// The conversation it was imported as.
    pub fn conversation(&self) -> Option<&str> {
        match &self.state {
            State::Imported(id) | State::Grown(id, _) => Some(id),
            _ => None,
        }
    }

    /// The pick that imports it.
    pub fn chosen(&self) -> Chosen {
        Chosen {
            origin: self.origin,
            // Copied: the pick travels to the engine's queue (a key and a path).
            key: self.key.clone(),
            path: self.path.clone(),
        }
    }
}

/// An export (or one session's log) the user added, as it is read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shelf {
    Reading,
    /// Read: the conversations it holds.
    Read(usize),
    Failed(Problem),
}

/// The import of conversations picked here, under way (or waiting for the import running).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Importing {
    pub done: usize,
    pub total: usize,
    /// Another import runs first.
    pub waiting: bool,
}

/// How the last import of conversations picked here ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Imported {
    /// Counts the imports of picked conversations since the engine started: an interface that
    /// asked one knows its end by a number past the one it saw when it asked, and by its keys.
    pub n: u64,
    /// The picks' keys, as asked.
    pub keys: Vec<String>,
    /// The conversations they are now, in the picks' order (made, given new messages, or already
    /// there); a pick left out (in the trash, nothing to import) names none.
    pub ids: Vec<String>,
    /// Those this import made (an undo puts them in the trash).
    pub created: Vec<String>,
    /// The messages it logged (none: nothing was new).
    pub messages: u64,
    pub problem: Option<Problem>,
}

/// The list, as every interface shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    /// The newest first.
    pub rows: Vec<Found>,
    /// The sources were looked at: every row is there (maybe not read yet).
    pub scanned: bool,
    /// Every row is read, and no look is asked: false as soon as one is.
    pub done: bool,
    /// The files the user added, in their order.
    pub exports: Vec<(PathBuf, Shelf)>,
    pub importing: Option<Importing>,
    pub imported: Option<Imported>,
}

/// What was read of a local conversation, while its log keeps its length and date.
struct Seen {
    len: u64,
    modified: SystemTime,
    glance: Glance,
    /// The messages after byte `.0`, counted: `.1`.
    grown: Option<(u64, u64)>,
}

#[derive(Default)]
struct St {
    listing: Listing,
    /// The list changed since it was last told.
    dirty: bool,
    /// The local conversations as last looked at.
    units: Vec<Unit>,
    seen: HashMap<PathBuf, Seen>,
    /// What each file the user added holds.
    files: Vec<(PathBuf, Vec<Held>)>,
    /// A look runs; another was asked meanwhile (with a look at the folders again, or not).
    running: bool,
    again: Option<bool>,
    /// The list was asked for: imports keep its states up to date.
    asked: bool,
    imports: u64,
}

pub(crate) struct Lister {
    st: Mutex<St>,
    /// The list as last told, shared (a pointer each, never the list copied per reader).
    told: tokio::sync::watch::Sender<Arc<Listing>>,
}

impl Lister {
    pub fn new() -> Lister {
        Lister {
            st: Mutex::new(St::default()),
            told: tokio::sync::watch::Sender::new(Arc::default()),
        }
    }

    /// The list as last told (never rows a look holds back for a moment).
    pub fn now(&self) -> Arc<Listing> {
        Arc::clone(&self.told.borrow())
    }

    pub fn watch(&self) -> tokio::sync::watch::Receiver<Arc<Listing>> {
        self.told.subscribe()
    }

    /// No look runs, none is asked (tests wait for it).
    #[cfg(test)]
    pub fn idle(&self) -> bool {
        let st = self.st.lock();
        !st.running && st.again.is_none()
    }
}

/// Tells the list if it changed: one copy for every reader.
fn emit(inner: &Inner) {
    let lister = &inner.import.listing;
    let listing = {
        let mut st = lister.st.lock();
        if !std::mem::take(&mut st.dirty) {
            return;
        }
        // Allocated: the list as told, shared by every reader until it changes again.
        Arc::new(st.listing.clone())
    };
    lister.told.send_replace(listing);
}

/// Looks again: at the folders too (`rescan`: the dialog opens), or only at what each row's
/// state is now (an import ended, an export was read). One look at a time; one asked meanwhile
/// runs after it. The list says at once that it is being read again.
pub(crate) fn refresh(inner: &Arc<Inner>, rescan: bool) {
    let start = {
        let mut st = inner.import.listing.st.lock();
        st.asked = true;
        st.listing.done = false;
        st.dirty = true;
        if st.running {
            st.again = Some(st.again.unwrap_or(false) || rescan);
            false
        } else {
            st.running = true;
            true
        }
    };
    emit(inner);
    if !start {
        return;
    }
    // Shared with the task that looks.
    let inner = Arc::clone(inner);
    inner.rt.clone().spawn(async move {
        let mut rescan = rescan;
        loop {
            look::look(&inner, rescan).await;
            let mut st = inner.import.listing.st.lock();
            match st.again.take() {
                Some(r) => rescan = r,
                None => {
                    st.running = false;
                    return;
                }
            }
        }
    });
}

/// A file the user picked (an export, or one session's log), read and listed with the rest.
pub(crate) fn add_file(inner: &Arc<Inner>, path: PathBuf) {
    {
        let mut st = inner.import.listing.st.lock();
        st.asked = true;
        st.listing.exports.retain(|(p, _)| *p != path);
        // Copied: the line of the file and the read each keep its path.
        st.listing.exports.push((path.clone(), Shelf::Reading));
        st.dirty = true;
    }
    emit(inner);
    // Shared with the task that reads the file.
    let inner = Arc::clone(inner);
    inner.rt.clone().spawn(async move {
        let tools = inner.import.tools();
        let home = inner.import.home.read().clone();
        // Copied: the blocking read owns its path, the line keeps its own.
        let p = path.clone();
        let read = tokio::task::spawn_blocking(move || {
            let names = codex::names(&detect::place(&home, Origin::Codex));
            glance::file(&p, tools, &|id| names.get(id).cloned())
        })
        .await
        .unwrap_or_else(|e| Err(Problem::Unreadable(e.to_string())));
        {
            let mut st = inner.import.listing.st.lock();
            let shelf = match read {
                Ok(held) => {
                    let n = held.iter().filter(|h| !h.glance.nothing).count();
                    st.files.retain(|(p, _)| *p != path);
                    // Copied: the file's line keeps its path too.
                    st.files.push((path.clone(), held));
                    Shelf::Read(n)
                }
                Err(p) => Shelf::Failed(p),
            };
            if let Some(line) = st.listing.exports.iter_mut().find(|(p, _)| *p == path) {
                line.1 = shelf;
            }
            st.dirty = true;
        }
        refresh(&inner, false);
    });
}

/// The imports as they go (`job::emit`): the one of picked conversations, running or waiting.
pub(crate) fn follow(inner: &Inner, view: &ImportView) {
    let importing = view
        .running
        .as_ref()
        .and_then(|r| match &r.what {
            What::Chosen(c) => Some(Importing {
                done: r.done,
                total: r.total.max(c.len()),
                waiting: false,
            }),
            _ => None,
        })
        .or_else(|| {
            view.queued.iter().find_map(|w| match w {
                What::Chosen(c) => Some(Importing {
                    done: 0,
                    total: c.len(),
                    waiting: true,
                }),
                _ => None,
            })
        });
    {
        let mut st = inner.import.listing.st.lock();
        if st.listing.importing == importing {
            return;
        }
        st.listing.importing = importing;
        st.dirty = true;
    }
    emit(inner);
}

/// An import ended (`job::run`): one of picked conversations says how at once; the rows' states
/// follow, if the list was ever asked for (an import resumed at start, which nobody listed,
/// looks at nothing).
pub(crate) fn ended(inner: &Arc<Inner>, outcome: &Outcome) {
    let asked = inner.import.listing.st.lock().asked;
    // Asked before the outcome is told: a reader that sees it finds the look under way.
    if asked {
        refresh(inner, false);
    }
    let What::Chosen(chosen) = &outcome.what else {
        return;
    };
    let known = known(inner);
    // Copied: the outcome names the picks and their conversations (a few each).
    let keys: Vec<String> = chosen.iter().map(|c| c.key.clone()).collect();
    let ids = keys
        .iter()
        .filter_map(|k| known.get(k).filter(|k| !k.trashed).map(|k| k.id.clone()))
        .collect();
    {
        let mut st = inner.import.listing.st.lock();
        st.imports += 1;
        st.listing.importing = None;
        st.listing.imported = Some(Imported {
            n: st.imports,
            keys,
            ids,
            created: outcome.created.clone(),
            messages: outcome.messages,
            problem: outcome.problem.clone(),
        });
        st.dirty = true;
    }
    emit(inner);
}
