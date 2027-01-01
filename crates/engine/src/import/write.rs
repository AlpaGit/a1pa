//! A source conversation into its conversation. It is made at its first messages, under its own
//! title and dates; each step is logged, then how far the source was read goes in its meta
//! (`src`). A step cut short (a crash between the journal and the meta) is found at the next
//! import, and the records it logged are skipped: nothing is ever logged twice.
//!
//! The journal is written while the conversation's opening gate is held: an opening, or the
//! search reading it, waits one step at most. A conversation the app has open takes the
//! messages through its memory (they show at once); another one is written on disk directly,
//! its index position saved after each step (so the next opening reads only what came since), then
//! sealed (docs/STORAGE.md §5: maintenance at rest only runs for open conversations).

use std::sync::Arc;

use alpaa_core::Kind;
use alpaa_memory::NewMsg;
use alpaa_memory::store::{MsgRecord, Store, StoreError, seal_file};
use tokio::sync::OwnedMutexGuard;

use super::map::About;
use super::{Origin, Problem};
use crate::chat::Chat;
use crate::conversations::{Meta, Src, new_id};
use crate::{EngineEvent, Inner};

/// A conversation imported before from the same source.
#[derive(Clone, Debug)]
pub(crate) struct Known {
    pub id: String,
    pub src: Src,
    pub trashed: bool,
}

/// Another process holds the conversation: tried again at the next import, not a failure.
pub(crate) fn busy() -> Problem {
    Problem::Disk(StoreError::Locked.to_string())
}

/// A conversation's journal, its gate held. Preserve the existing conversation state on disk.
enum Journal {
    Open(Arc<Chat>),
    Disk(Box<Store>, Vec<u8>),
}

impl Journal {
    fn count(&self) -> u64 {
        match self {
            Journal::Open(c) => c.mem.count(),
            Journal::Disk(s, _) => s.logged(),
        }
    }

    /// Whether record `i` was imported (a record that can't be read counts as one).
    fn imported(&self, i: u64) -> bool {
        match self {
            Journal::Open(c) => c
                .mem
                .try_message(i)
                .map_or(true, |r| r.is_none_or(|r| r.imported)),
            Journal::Disk(s, _) => s.message(i).map_or(true, |r| r.is_none_or(|r| r.imported)),
        }
    }
}

/// The journal must be released before its opening gate.
struct Held {
    journal: Journal,
    _turn: OwnedMutexGuard<()>,
}

fn disk(e: impl std::fmt::Display) -> Problem {
    Problem::Disk(e.to_string())
}

/// Conversation `id`'s journal, its opening gate taken (a blocking thread only).
fn open(inner: &Arc<Inner>, id: &str) -> Result<Held, Problem> {
    let gate = inner
        .opening
        .lock()
        .entry(id.to_string())
        .or_default()
        .clone();
    let turn = gate.blocking_lock_owned();
    let open = inner.chats.lock().get(id).cloned();
    let journal = match open {
        Some(chat) => Journal::Open(chat),
        None => {
            let dir = inner.paths.conversations().join(id);
            // A memory being let go frees its lock a moment later: waited for, a little.
            let mut tries = 0;
            loop {
                match Store::open(&dir) {
                    Ok((store, saved, _)) => {
                        // Move the optional state out once. Box the store to keep the open
                        // variant small on the stack, as the store holds the segment cache.
                        break Journal::Disk(
                            Box::new(store),
                            saved.map_or_else(Vec::new, |s| s.state),
                        );
                    }
                    Err(StoreError::Locked) if tries < 40 => {
                        tries += 1;
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                    Err(StoreError::Locked) => return Err(busy()),
                    Err(e) => return Err(disk(e)),
                }
            }
        }
    };
    Ok(Held {
        journal,
        _turn: turn,
    })
}

/// The records' messages, whole (a memory pages them itself).
fn whole(records: Vec<MsgRecord>) -> Vec<NewMsg> {
    let mut out: Vec<NewMsg> = Vec::new();
    let mut open = false;
    for r in records {
        match out.last_mut() {
            Some(m) if open => m.text.push_str(&r.text),
            _ => out.push(NewMsg {
                kind: r.kind,
                text: r.text,
                date: Some(r.date),
                images: Vec::new(),
                imported: true,
            }),
        }
        open = r.more;
    }
    out
}

pub(crate) struct Writer<'a> {
    inner: &'a Arc<Inner>,
    origin: Origin,
    key: String,
    id: Option<String>,
    /// Made by this import.
    pub created: bool,
    /// Given new messages.
    pub updated: bool,
    /// How far the source was read, and the records the journal held then.
    at: u64,
    end: u64,
    /// Records already in the journal from a step cut short: skipped as they come again.
    skip: u64,
    /// Messages (pages) logged by this import.
    pub records: u64,
}

impl<'a> Writer<'a> {
    /// A writer for the source `key`, imported before as `known`, if it was.
    pub fn new(
        inner: &'a Arc<Inner>,
        origin: Origin,
        key: String,
        known: Option<&Known>,
    ) -> Result<Writer<'a>, Problem> {
        let mut w = Writer {
            inner,
            origin,
            key,
            id: None,
            created: false,
            updated: false,
            at: 0,
            end: 0,
            skip: 0,
            records: 0,
        };
        let Some(k) = known else { return Ok(w) };
        w.id = Some(k.id.clone());
        let (at, end) = (k.src.at, k.src.end);
        (w.at, w.end, w.skip) = w.with_journal(|j| {
            let count = j.count();
            Ok(if count >= end {
                // Records logged after the last step written down: a step cut short.
                (
                    at,
                    end,
                    (end..count).filter(|&i| j.imported(i)).count() as u64,
                )
            } else {
                // The journal holds less than its meta says (a machine crash): the source is
                // read again from its start, past what the journal holds.
                tracing::warn!(
                    "import {}: its journal holds {count} records, {end} were logged; read again",
                    k.id
                );
                (0, 0, (0..count).filter(|&i| j.imported(i)).count() as u64)
            })
        })?;
        Ok(w)
    }

    /// Keep the opening gate only for the duration of a single step.
    fn with_journal<T>(
        &self,
        f: impl FnOnce(&mut Journal) -> Result<T, Problem>,
    ) -> Result<T, Problem> {
        let Some(id) = self.id.as_deref() else {
            return Err(Problem::Disk("no conversation".into()));
        };
        let mut h = open(self.inner, id)?;
        let out = f(&mut h.journal);
        if let Journal::Disk(mut s, _) = h.journal {
            s.close();
        }
        out
    }

    /// Where to read the source from.
    pub fn from(&self) -> u64 {
        self.at
    }

    pub fn id(&self) -> Option<&str> {
        self.id.as_deref()
    }

    /// Logs a step's records, read from the source up to `at`.
    pub fn write(
        &mut self,
        mut records: Vec<MsgRecord>,
        at: u64,
        about: &About,
    ) -> Result<(), Problem> {
        let cut = (self.skip.min(records.len() as u64)) as usize;
        records.drain(..cut);
        self.skip -= cut as u64;
        if records.is_empty() {
            self.at = at;
            if let Some(id) = &self.id {
                let src = self.src();
                self.inner.convs.lock().update(id, |m| m.src = Some(src));
            }
            return Ok(());
        }
        let first = records.iter().map(|r| r.date).min().unwrap_or(0);
        let last = records.iter().map(|r| r.date).max().unwrap_or(0);
        let id = match &self.id {
            Some(id) => id.clone(),
            None => self.make(about, first, last),
        };
        let kinds: Vec<Kind> = records.iter().map(|r| r.kind).collect();
        let n = records.len() as u64;
        let inner = self.inner;
        let end = self.with_journal(|j| match j {
            Journal::Open(chat) => {
                let roots = chat.mem.push(whole(records)).map_err(disk)?;
                inner.emit(EngineEvent::Logged {
                    id: id.clone(),
                    roots,
                });
                Ok(chat.mem.count())
            }
            Journal::Disk(store, state) => {
                store.append_messages(&records).map_err(disk)?;
                store.save(state).map_err(disk)?;
                Ok(store.logged())
            }
        })?;
        inner.search.logged(&id, kinds);
        (self.at, self.end) = (at, end);
        self.records += n;
        self.updated |= !self.created;
        let src = self.src();
        inner.convs.lock().update(&id, |m| {
            m.src = Some(src);
            m.updated = m.updated.max(last);
        });
        Ok(())
    }

    fn src(&self) -> Src {
        Src {
            key: self.key.clone(),
            at: self.at,
            end: self.end,
        }
    }

    /// The conversation, made at its first messages.
    fn make(&mut self, about: &About, first: i64, last: i64) -> String {
        let folders = about
            .cwd
            .as_deref()
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_dir())
            .into_iter()
            .collect();
        let created = about.first.unwrap_or(first).min(first);
        let meta = Meta {
            id: new_id(),
            title: about.title(),
            created,
            updated: last.max(created),
            pick: None,
            parent: None,
            trashed: None,
            draft: String::new(),
            edit: None,
            files: Vec::new(),
            queue: Vec::new(),
            folders,
            src: Some(self.src()),
            marks: Vec::new(),
            pinned: None,
            snoozed: None,
            settled: false,
            back: None,
            mode: None,
            python_only: false,
            sessions: Default::default(),
            review: None,
            web: None,
            unreleased: false,
            to_project: false,
            by_hand: false,
            sending: Vec::new(),
            profile: None,
            goal: None,
            launched_by: None,
            reviewer: false,
            copy: None,
            answer_to: Vec::new(),
            run: None,
            mail: Vec::new(),
            ran: Vec::new(),
            wakes: Vec::new(),
            // A new conversation here: its first turn begins with the prompt of now.
            prompt: crate::conversations::PROMPT,
            questions: Vec::new(),
            auto_answers: None,
            subagents: None,
            ended: false,
            room: None,
            carries_on: None,
            forked: None,
            plan: None,
            came_back: None,
            background: Vec::new(),
            background_tools: false,
            late_tools: 0,
            titled: None,
            known_as: Vec::new(),
        };
        let id = meta.id.clone();
        self.inner.convs.lock().insert(meta);
        tracing::debug!(
            "import: {} {} is conversation {id}",
            self.origin.prefix(),
            self.key
        );
        self.id = Some(id.clone());
        self.created = true;
        id
    }

    /// Ends the import of this conversation: its title (the source's best, for one made now),
    /// its segments sealed.
    pub fn finish(&mut self, about: &About) -> Result<(), Problem> {
        let Some(id) = self.id.as_deref() else {
            return Ok(());
        };
        if self.created {
            let title = about.title();
            if !title.is_empty() {
                self.inner.convs.lock().update(id, |m| m.title = title);
            }
        }
        self.with_journal(|j| {
            if let Journal::Disk(store, state) = j {
                seal(store, self.created);
                store.save(state).map_err(disk)?;
            }
            // Open: its own maintenance seals it at rest.
            Ok(())
        })
    }
}

/// Closes the active segment, then seals what is full: imported text sits compressed on disk
/// (docs/STORAGE.md §3.3). A conversation made by the import is sealed whole: it is complete, and
/// the 256 KiB a conversation at rest waits for would leave most of them raw (measured on this
/// computer's Claude Code and Codex sessions: 5.8 MB sealed, against 9.4 MB). One that grew by an
/// import waits for those 256 KiB, as at rest: no tiny segment per import. A segment that fails
/// stays raw (nothing lost).
fn seal(store: &mut Store, whole: bool) {
    let roll = if whole { 1 } else { crate::rest::ROLL };
    if let Err(e) = store.roll(roll) {
        tracing::warn!("import: closing a segment to seal it: {e}");
    }
    for raw in store.unsealed() {
        match seal_file(&raw).and_then(|sealed| store.install_sealed(&sealed)) {
            Ok(_) => {}
            Err(e) => tracing::warn!("import: sealing {}: {e}; left raw", raw.display()),
        }
    }
}
