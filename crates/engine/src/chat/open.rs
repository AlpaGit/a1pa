//! A conversation's memory, opened on first use, once (docs/MEMORY.md §2.4: one owner).
//!
//! Openings of one conversation take turns: the first opens it, the others wait and find it
//! open. A branch whose memory does not exist yet is forked from its parent right there
//! (docs/MEMORY.md §8), whoever asks first: the fork of a new branch, a message sent to it, the
//! app showing it. A fork that fails sets its unfinished files aside, so the next opening forks
//! again from scratch.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use alpaa_memory::Memory;
use alpaa_memory::store::StoreError;

use super::Chat;
use crate::drafts::{LOCAL, Writer};
use crate::rest::rest;
use crate::{EngineEvent, Failure, FailureKind, Inner};

pub(super) type OpenPermit = Option<tokio::sync::OwnedSemaphorePermit>;

/// Scheduling priority for opening or loading a conversation's memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OpenPriority {
    /// Bulk remote opens (bridges), startup queue resumption, and retries.
    Background,
    /// Interactive front-end opens, page loads, sends, forks, regenerations, and resumes.
    Urgent,
}

/// Per-conversation opening mutex with priority inheritance: an arriving `Urgent` caller raises
/// `urgent` so an in-progress `Background` opener re-acquires from `urgent_open_permits` if it
/// retries on `StoreError::Locked` or recursively forks its parent.
#[derive(Default)]
pub(crate) struct OpenGate {
    turn: Arc<tokio::sync::Mutex<()>>,
    pub(super) urgent: AtomicBool,
}

impl OpenGate {
    pub(crate) async fn lock(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.turn.lock().await
    }

    pub(crate) fn blocking_lock_owned(&self) -> tokio::sync::OwnedMutexGuard<()> {
        // Shared handle: owned mutex guard outlives the borrow for blocking import writes.
        Arc::clone(&self.turn).blocking_lock_owned()
    }
}

/// Maximum simultaneous in-flight opens a remote `Writer` can run at `Urgent` priority before
/// spilling onto `Background`: interactive remote UIs (`a1pa-tui`, phone) stay instant while bulk
/// callers (such as a bridge opening hundreds of channels) automatically fall back to `Background`.
const WRITER_URGENT_CAP: usize = 2;

/// RAII guard decrementing a remote `Writer`'s in-flight open count when the task finishes.
pub(crate) struct WriterOpenGuard {
    inner: Arc<Inner>,
    writer: Writer,
}

impl Drop for WriterOpenGuard {
    fn drop(&mut self) {
        let mut map = self.inner.writer_opens.lock();
        if let Some(n) = map.get_mut(&self.writer) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                map.remove(&self.writer);
            }
        }
    }
}

impl Inner {
    /// Classifies `open_as` / `load_as` for writer `w`: `LOCAL` is always `Urgent`; remote writers
    /// stay `Urgent` for their first `WRITER_URGENT_CAP` concurrent calls and spill bulk floods
    /// onto `Background`.
    pub(crate) fn open_priority_for(
        self: &Arc<Self>,
        w: Writer,
    ) -> (OpenPriority, Option<WriterOpenGuard>) {
        if w == LOCAL {
            return (OpenPriority::Urgent, None);
        }
        let in_flight = {
            let mut map = self.writer_opens.lock();
            let entry = map.entry(w).or_insert(0);
            *entry += 1;
            *entry
        };
        let priority = if in_flight <= WRITER_URGENT_CAP {
            OpenPriority::Urgent
        } else {
            OpenPriority::Background
        };
        (
            priority,
            Some(WriterOpenGuard {
                // Shared handle: guard decrements `writer_opens` when the open/load task exits.
                inner: Arc::clone(self),
                writer: w,
            }),
        )
    }

    /// The conversation's chat, its memory opened (or forked) on first use at `Background`
    /// priority. Never holds a semaphore permit while blocked on the per-conversation gate.
    pub(crate) async fn chat(self: &Arc<Self>, id: &str) -> Option<Arc<Chat>> {
        self.chat_with(id, OpenPriority::Background).await
    }

    /// Interactive UI open: uses dedicated `urgent_open_permits` so opening, loading, sending,
    /// branching, or resuming a conversation never sits behind hundreds of background opens.
    pub(crate) async fn chat_urgent(self: &Arc<Self>, id: &str) -> Option<Arc<Chat>> {
        self.chat_with(id, OpenPriority::Urgent).await
    }

    pub(crate) async fn acquire_open_permit(&self, priority: OpenPriority) -> OpenPermit {
        let sem = match priority {
            OpenPriority::Urgent => &self.urgent_open_permits,
            OpenPriority::Background => &self.open_permits,
        };
        // Shared semaphore handle: owned permit moves into blocking disk closures.
        Arc::clone(sem).acquire_owned().await.ok()
    }

    pub(crate) async fn chat_with(
        self: &Arc<Self>,
        id: &str,
        priority: OpenPriority,
    ) -> Option<Arc<Chat>> {
        if let Some(c) = self.chats.lock().get(id) {
            // Shared handle: already open, zero permits or disk IO.
            return Some(Arc::clone(c));
        }
        // Shared gate handle: coordinates concurrent openings for `id` out of the registry lock.
        let gate = Arc::clone(self.opening.lock().entry(id.to_string()).or_default());
        // Acquire `(turn, permit)` without EVER holding a semaphore permit while blocked on
        // `gate.turn.lock().await`: prevents deadlock on `fork()` / `Locked` retries and keeps
        // duplicate background callers for the same conversation from wasting permits.
        let (_turn, mut permit) = loop {
            if let Some(c) = self.chats.lock().get(id) {
                return Some(Arc::clone(c));
            }
            match priority {
                OpenPriority::Urgent => {
                    gate.urgent.store(true, Ordering::Release);
                    let turn = gate.turn.lock().await;
                    if let Some(c) = self.chats.lock().get(id) {
                        gate.urgent.store(false, Ordering::Release);
                        return Some(Arc::clone(c));
                    }
                    let permit = self.acquire_open_permit(OpenPriority::Urgent).await;
                    break (turn, permit);
                }
                OpenPriority::Background => {
                    let permit = self.acquire_open_permit(OpenPriority::Background).await;
                    if let Some(c) = self.chats.lock().get(id) {
                        return Some(Arc::clone(c));
                    }
                    if let Ok(turn) = gate.turn.try_lock() {
                        break (turn, permit);
                    }
                    // Another task already holds `gate`: release the background permit BEFORE
                    // waiting on `gate` so blocked waiters hold zero permits.
                    drop(permit);
                    let _waited = gate.turn.lock().await;
                }
            }
        };
        // Letting the folder go: the next engine opens it (`leave`).
        if self.leaving() {
            gate.urgent.store(false, Ordering::Release);
            return None;
        }
        // Its journal opened alone as a branch's past (`chat::past`): adopted as it is.
        let adopted = self.pasts.lock().remove(id);
        // The journal its past is read in: a branch's parent, or what a fork was forked from.
        let parent = {
            let convs = self.convs.lock();
            let meta = convs.get(id)?;
            // Cloned: a short id and a number, out of the list's lock.
            meta.parent.clone().or_else(|| meta.forked.clone())
        };
        let parent = parent.filter(|p| p.id != id);
        let dir = self.paths.conversations().join(id);
        // A branch reads its past in its parent's journal (docs/MEMORY.md §8): forked on its
        // first opening, then opened with its parent's every time. One made before keeps its copy.
        let journal = if adopted.is_some() {
            super::past::Journal::Own
        } else if parent.is_some() {
            // Cloned: path moved into the blocking check.
            let (found, p) = self.journal_of(dir.clone(), permit).await;
            permit = p;
            match found {
                Ok(v) => v,
                Err(e) => {
                    drop(permit);
                    gate.urgent.store(false, Ordering::Release);
                    tracing::error!("checking branch {id}: {e}");
                    self.emit(EngineEvent::Failure {
                        id: id.to_string(),
                        failure: Failure {
                            kind: FailureKind::Unreadable,
                            text: e,
                            connector: None,
                        },
                    });
                    return None;
                }
            }
        } else {
            super::past::Journal::Own
        };
        let (opened, permit) = match (adopted, parent, journal) {
            (Some(m), _, _) => (Ok(m), permit),
            (None, Some(p), super::past::Journal::Fork) => {
                self.fork(&p, &dir, priority, &gate, permit).await
            }
            (None, Some(p), super::past::Journal::OnParent) => {
                self.open_on_parent(&p, &dir, priority, &gate, permit).await
            }
            _ => self.open_memory(&dir, None, priority, &gate, permit).await,
        };
        let mem = match opened {
            Ok(m) => m,
            Err(e) => {
                drop(permit);
                gate.urgent.store(false, Ordering::Release);
                // Held by another a1pa process: expected, said calmly by the app, tried again.
                let elsewhere = e == StoreError::Locked.to_string();
                self.shared.set_elsewhere(id, elsewhere);
                if elsewhere {
                    tracing::debug!("conversation {id}: open in another process");
                } else {
                    tracing::error!("opening conversation {id}: {e}");
                }
                self.emit(EngineEvent::Failure {
                    id: id.to_string(),
                    failure: Failure {
                        kind: if elsewhere {
                            FailureKind::Disk
                        } else {
                            FailureKind::Unreadable
                        },
                        text: e.to_string(),
                        connector: None,
                    },
                });
                return None;
            }
        };
        self.shared.set_elsewhere(id, false);
        // Its meta as the previous owner left it (another process may have held it), merged
        // with this process's copy before anything reads its queue or writes it. Reuses our
        // existing permit and releases it immediately after the blocking disk read finishes.
        self.reread_meta_with_permit(id, permit).await;
        let chat = Chat::new(id, mem);
        {
            // Checked as it is inserted: `leave` sets `leaving` before it takes the chats, so a
            // chat is either taken with them or never inserted.
            let mut chats = self.chats.lock();
            if self.leaving() {
                drop(chats);
                gate.urgent.store(false, Ordering::Release);
                chat.mem.close();
                return None;
            }
            // Shared handle: registry keeps one Arc while this call returns the other.
            chats.insert(id.to_string(), Arc::clone(&chat));
        }
        gate.urgent.store(false, Ordering::Release);
        self.say_went_on(&chat);
        // Messages an earlier engine left waiting for their answer are asked first, before the
        // messages it was logging and its queue (`waits`); what its log does not hold (cut since)
        // is not. Taken under the chat's lock: `leave` keeps them again from there, never between
        // the two. Before the messages it was logging go to their lane (it runs on its own): none
        // of them asks before these, and a Stop finds these in place.
        // A call it cut goes on instead, told so: its note then holds those messages in the view
        // before it; or the approvals it waited on are asked again, or it stays cut (`resume`).
        let count = chat.mem.count();
        let (waited, cut, asked) = {
            let mut st = chat.st.lock();
            let left = self.waits.take(id, &self.saver, || self.leaving());
            let waited: Vec<_> = if left.cut {
                Vec::new()
            } else {
                left.wait
                    .into_iter()
                    .filter(|&(a, b)| a < b && b <= count)
                    .collect()
            };
            st.wait.splice(0..0, waited.iter().copied());
            (!waited.is_empty(), left.cut, left.asked)
        };
        if cut {
            crate::resume::after_cut(self, &chat, asked);
        } else if waited {
            super::kick(self, &chat);
        }
        // Messages an earlier run was logging when it stopped: those its journal does not hold
        // go again (behind any this run sent before it opened), the others are done
        // (`Meta::sending`).
        let (unsent, unasked, mut meta_changed) = self.unsent(id, &chat.mem);
        // One logged, and the engine gone before a turn took it or its wait was written: asked now.
        if !cut && !unasked.is_empty() {
            let mut st = chat.st.lock();
            for range in unasked {
                if !st.wait.contains(&range) {
                    st.wait.push(range);
                }
            }
            st.wait.sort_unstable();
            drop(st);
            super::kick(self, &chat);
        }
        for text in unsent {
            self.lane(id, text, Vec::new());
        }
        // Reports and messages of other conversations an earlier run had not logged go now; those
        // its journal holds are done (`Meta::mail`).
        meta_changed |= crate::subchats::mail::recover(self, &chat);
        // Commands an earlier run had at work for clients' calls ended with it (`Meta::ran`).
        meta_changed |= self.commands_left(id);
        // What earlier sessions left raw gets sealed once the conversation rests.
        rest(self, &chat);
        // A queue an earlier run left (it closed, or crashed, during a turn) has no turn coming
        // to end and send it: it goes now. Messages being logged start a turn whose end sends it.
        let emitted = if !self.at_work(id) {
            self.release_queue(id)
        } else {
            false
        };
        if meta_changed && !emitted {
            self.emit_conversations();
        }
        // A check an earlier run was making when it stopped is not one now; a goal it left on is
        // reviewed again (unless a turn runs: its end does it), as a cut turn resumes, unless the
        // user wants none to (`resume_turns`).
        crate::goal::edit(self, id, |g| g.checking = false);
        if self.config.read().resume_turns() {
            crate::goal::review_after(self, &chat);
        }
        Some(chat)
    }

    /// The journal in `dir`, with `base`, the parent's a branch reads its past in, if any.
    pub(super) async fn open_memory(
        self: &Arc<Self>,
        dir: &Path,
        base: Option<Memory>,
        priority: OpenPriority,
        gate: &OpenGate,
        mut permit: OpenPermit,
    ) -> (Result<Memory, String>, OpenPermit) {
        // Another process may hold the lock for a moment only (a read for its search index):
        // tried again for a while before the conversation counts as held elsewhere.
        let until = Instant::now() + LOCKED_WAIT;
        loop {
            // Owned by the blocking task while the caller retains its path.
            let dir = dir.to_path_buf();
            // Owned permit moves into the blocking task (cancellation-safe) and returns with the
            // result so `reread_meta` reuses it without re-entering the FIFO queue.
            // Shared: the parent's journal, kept by the branch for its life.
            let base = base.clone();
            let opened = tokio::task::spawn_blocking(move || {
                let res = match &base {
                    Some(parent) => Memory::open_on(&dir, parent),
                    None => Memory::open(&dir),
                };
                (res, permit)
            })
            .await;
            match opened {
                Ok((Ok(m), p)) => return (Ok(m), p),
                Ok((Err(StoreError::Locked), p)) if Instant::now() < until => {
                    drop(p);
                    tokio::time::sleep(LOCKED_AGAIN).await;
                    let eff = if gate.urgent.load(Ordering::Acquire) {
                        OpenPriority::Urgent
                    } else {
                        priority
                    };
                    permit = self.acquire_open_permit(eff).await;
                }
                Ok((Err(e), p)) => return (Err(e.to_string()), p),
                Err(e) => return (Err(e.to_string()), None),
            }
        }
    }
}

/// Concurrent background/remote blocking disk opens and meta rereads allowed at once: saturates
/// SSD random IO without letting a burst of opens explode Tokio's blocking thread pool.
pub(crate) const OPEN_CONCURRENCY: usize = 8;

/// Dedicated permits for interactive UI opens (`OpenPriority::Urgent`), isolated from
/// `OPEN_CONCURRENCY`.
pub(crate) const URGENT_OPEN_CONCURRENCY: usize = 4;

/// How long a conversation another process holds is tried again before it counts as held
/// elsewhere (a quarter of it in tests, where another engine lets go at once), and how often.
const LOCKED_WAIT: Duration = if cfg!(test) {
    Duration::from_millis(500)
} else {
    Duration::from_secs(2)
};
const LOCKED_AGAIN: Duration = Duration::from_millis(100);

/// Regenerate: the last message before the branch's cut that opened a turn (the user's, or a
/// report of another conversation), answered anew.
pub(crate) async fn regenerate(inner: &Arc<Inner>, branch: &str) {
    let Some(chat) = inner.chat_urgent(branch).await else {
        return;
    };
    let mem = &chat.mem;
    let opens = |i: u64| mem.message(i).is_some_and(|r| r.kind.starts_turn());
    // `end`: past the last page of that message; `start`: its first page.
    let mut end = mem.count();
    while end > 0 && !opens(end - 1) {
        end -= 1;
    }
    if end == 0 {
        return;
    }
    let kind = mem.message(end - 1).map(|r| r.kind);
    let mut start = end - 1;
    while start > 0
        && mem
            .message(start - 1)
            .is_some_and(|r| Some(r.kind) == kind && r.more)
    {
        start -= 1;
    }
    chat.st.lock().wait.push((start, end));
    super::kick(inner, &chat);
}
