//! What ends a command before it ends by itself: a stop asked, its conversation in the trash for
//! a while, or deleted for good.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use super::{Run, keeper, owner, read, remove, runs};
use crate::Inner;
use crate::conversations::{Meta, now_ms};

/// How long a conversation in the trash keeps its commands running: an Undo loses none.
const TRASHED: Duration = Duration::from_secs(60);

/// What became of a stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stopped {
    /// It ends, with all it started.
    Ends,
    /// It had ended.
    Over,
    /// Its keeper lives and is not reached: nothing is ended, it goes on.
    Unreached,
}

/// Ends the command of folder `dir`, with all it started: whether it ends, or had. On a thread
/// that may wait: it reads the process list.
pub(super) fn end_now(dir: &Path) -> bool {
    // Its keeper gone, nothing is left to end.
    let over = || keeper::open_lock(&dir.join(keeper::ALIVE)).is_ok_and(|l| l.try_lock().is_ok());
    if over() {
        return true;
    }
    let ready: Option<keeper::Ready> = read(dir, keeper::READY);
    let ends = ready
        .is_some_and(|r| alpaa_connectors::end_held(&r.name, &dir.join(keeper::ASK)))
        // It ended meanwhile.
        || over();
    if !ends {
        tracing::warn!("{}: its keeper is not reached: it goes on", dir.display());
    }
    ends
}

impl Inner {
    /// Stops command `id`, with all it started: its end is then not reported. On a thread that may
    /// wait.
    pub(crate) fn stop_run(self: &Arc<Self>, id: &str) -> Stopped {
        let mut ran = false;
        self.update_run(id, |m, k| {
            let run = &mut m.background[k];
            if run.ended.is_none() {
                run.stopped = true;
                ran = true;
            }
        });
        if !ran {
            return Stopped::Over;
        }
        if end_now(&self.run_dir(id)) {
            return Stopped::Ends;
        }
        // It goes on: its end is news.
        self.update_run(id, |m, k| m.background[k].stopped = false);
        Stopped::Unreached
    }

    /// Waits for command `id` to be over, a few seconds at most: what it held (a port, a file) is
    /// free for the next one.
    pub(super) async fn run_over(&self, id: &str) {
        for _ in 0..200 {
            let runs = |m: &Meta| m.background.iter().any(|r| r.id == id && r.ended.is_none());
            if !self.convs.lock().iter().any(runs) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    /// Stops every command of conversation `chat`: it was ended for good.
    pub(crate) fn stop_runs(self: &Arc<Self>, chat: &str) {
        // Allocated: the ids, stopped past the list's lock.
        let live: Vec<String> = self.convs.lock().get(chat).map_or_else(Vec::new, |m| {
            m.background
                .iter()
                .filter(|r| r.ended.is_none())
                .map(|r| r.id.clone())
                .collect()
        });
        if live.is_empty() {
            return;
        }
        // Shared with the thread that ends them.
        let inner = Arc::clone(self);
        std::thread::spawn(move || {
            for id in live {
                inner.stop_run(&id);
            }
        });
    }

    /// Conversations `chats` went to the trash: what they run stops, once an Undo is unlikely.
    pub(crate) fn runs_trashed(self: &Arc<Self>, chats: &[&str]) {
        // Allocated: the few that run something, each with the moment it went there.
        let chats: Vec<(String, i64)> = {
            let convs = self.convs.lock();
            chats
                .iter()
                .filter_map(|c| convs.get(c).filter(|m| runs(m)))
                .filter_map(|m| Some((m.id.clone(), m.trashed?)))
                .collect()
        };
        for (chat, at) in chats {
            self.arm_bin(chat, at);
        }
    }

    /// What conversation `chat` runs stops `TRASHED` after it went to the trash, at `at`: counted
    /// from there, whatever a1pa did meanwhile.
    pub(super) fn arm_bin(self: &Arc<Self>, chat: String, at: i64) {
        let whole = TRASHED.as_millis() as i64;
        // A clock set back waits no longer than the whole.
        let left = (at + whole - now_ms()).clamp(0, whole);
        let weak = Arc::downgrade(self);
        self.rt.spawn(async move {
            tokio::time::sleep(Duration::from_millis(left as u64)).await;
            if let Some(inner) = weak.upgrade().filter(|i| !i.leaving()) {
                inner.binned(&chat, at);
            }
        });
    }

    /// The minute after conversation `chat` went to the trash at `at` is over: nothing if it came
    /// back since, even to go there again.
    pub(super) fn binned(self: &Arc<Self>, chat: &str, at: i64) {
        let there = |m: &Meta| m.trashed == Some(at);
        if self.convs.lock().get(chat).is_some_and(there) {
            self.stop_runs(chat);
        }
    }

    /// Conversation `chat` is about to be deleted for good: what it runs is marked to end, on the
    /// disk, for the next a1pa if this one stops on the way. False: it could not be, and the
    /// conversation stays for now.
    pub(crate) fn runs_condemned(&self, chat: &str) -> bool {
        // Allocated: the ids, marked past the list's lock; most often none.
        let live: Vec<String> = {
            let convs = self.convs.lock();
            let theirs = |r: &&Run| {
                r.ended.is_none() && owner(convs.iter(), &r.id).is_some_and(|m| m.id == chat)
            };
            convs.get(chat).map_or_else(Vec::new, |m| {
                m.background
                    .iter()
                    .filter(theirs)
                    .map(|r| r.id.clone())
                    .collect()
            })
        };
        live.iter().all(|id| {
            let mark = self.run_dir(id).join(keeper::STOP);
            std::fs::File::create(&mark)
                .and_then(|f| f.sync_all())
                .inspect_err(|e| tracing::warn!("{}: {e}: deleted later", mark.display()))
                .is_ok()
        })
    }

    /// A conversation deleted for good, its meta `m` out of the list: its commands and their logs
    /// go. On a thread that may wait.
    pub(crate) fn runs_deleted(&self, m: &Meta) {
        for run in &m.background {
            // Its branch's by now.
            if owner(self.convs.lock().iter(), &run.id).is_some() {
                continue;
            }
            let dir = self.run_dir(&run.id);
            if run.ended.is_none() {
                // Its folder goes once it ended (`run_ended`).
                end_now(&dir);
            } else {
                remove(&dir);
            }
        }
    }
}
