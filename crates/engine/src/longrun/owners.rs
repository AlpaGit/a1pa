//! Whose a command is: one conversation's at any time, from one to its branch, across a restart,
//! and until no conversation names it.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use super::{Run, end_now, keeper, read, remove};
use crate::Inner;
use crate::conversations::Meta;

/// The conversation command `id` belongs to. Two may name it when a1pa stopped while it went from
/// one to its branch (`Inner::runs_moved`): it is the branch's, made later.
pub(super) fn owner<'a>(convs: impl Iterator<Item = &'a Meta>, id: &str) -> Option<&'a Meta> {
    convs
        .filter(|m| m.background.iter().any(|r| r.id == id))
        .max_by(|a, b| (a.created, &a.id).cmp(&(b.created, &b.id)))
}

impl Inner {
    /// The commands conversation `from` runs, started at `before` at the latest, go on in its
    /// branch `to`, where the user goes on: their ends are said there.
    pub(crate) fn runs_moved(self: &Arc<Self>, from: &str, to: &str, before: i64) {
        // Allocated: the few that move, once per branch, cloned from one meta to the other.
        let moved: Vec<Run> = {
            let mut convs = self.convs.lock();
            let goes = |r: &&Run| r.ended.is_none() && r.since <= before;
            let moved: Vec<Run> = convs.get(from).map_or_else(Vec::new, |m| {
                m.background.iter().filter(goes).cloned().collect()
            });
            if moved.is_empty() || convs.get(to).is_none() {
                return;
            }
            convs.update(to, |m| m.background.extend(moved.iter().cloned()));
            moved
        };
        // The branch's first, on the disk: whatever stops a1pa in between, two name them and the
        // next start keeps the branch's (`owner`), never none.
        match self.saved(to) {
            Ok(()) => {
                let stays = |r: &Run| !moved.iter().any(|m| m.id == r.id);
                self.convs
                    .lock()
                    .update(from, |m| m.background.retain(stays));
            }
            Err(e) => tracing::warn!("conversation {from}: still names what {to} runs: {e}"),
        }
        for run in &moved {
            if let Some(ready) = read::<keeper::Ready>(&self.run_dir(&run.id), keeper::READY) {
                alpaa_connectors::bench_held(to, &ready.name);
            }
        }
        self.tell_runs(from);
        self.tell_runs(to);
    }

    /// The commands an earlier a1pa left running, at the start: followed again, each one that
    /// ended meanwhile said now. The folders no conversation names go.
    pub(crate) fn runs_at_start(self: &Arc<Self>) {
        let root = self.paths.data.join("background");
        // Listed before any agent starts another: one no conversation names is then left over.
        // Allocated: a name per command kept; most often, no such folder.
        let mut folders: HashSet<String> = std::fs::read_dir(&root)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        // Allocated: what is still followed, past the list's lock.
        let mut live: Vec<(String, Option<i64>, Run)> = Vec::new();
        let known = {
            let mut convs = self.convs.lock();
            // Named by two, a1pa stopped on the way from one to its branch: the branch's alone.
            let twice: Vec<(String, String)> = convs
                .iter()
                .flat_map(|m| m.background.iter().map(move |r| (m, r)))
                .filter(|(m, r)| owner(convs.iter(), &r.id).is_some_and(|o| o.id != m.id))
                .map(|(m, r)| (m.id.clone(), r.id.clone()))
                .collect();
            for (chat, id) in twice {
                convs.update(&chat, |m| m.background.retain(|r| r.id != id));
            }
            for m in convs.iter() {
                for r in &m.background {
                    folders.remove(&r.id);
                    if r.ended.is_none_or(|e| e.windows) {
                        live.push((m.id.clone(), m.trashed, r.clone()));
                    }
                }
            }
            // One that did not read may name any of them.
            !convs.any_unread()
        };
        for (chat, trashed, run) in live {
            self.follow(&chat, &run, None);
            self.tell_runs(&chat);
            if run.ended.is_some() {
                continue;
            }
            if run.stopped || self.run_dir(&run.id).join(keeper::STOP).exists() {
                // Shared with the thread that ends it.
                let inner = Arc::clone(self);
                std::thread::spawn(move || inner.stop_run(&run.id));
            } else if let Some(at) = trashed {
                self.arm_bin(chat, at);
            }
        }
        for name in folders {
            let dir = root.join(name);
            // A thread each: it waits for the end of one that still runs. Rarely any.
            std::thread::spawn(move || finish_orphan(&dir, known));
        }
    }
}

/// A command no conversation names: it ends if it still runs, and its folder goes. `known`: every
/// conversation read; else one that did not may name it, unless it was marked to end.
fn finish_orphan(dir: &Path, known: bool) {
    if !known && !dir.join(keeper::STOP).exists() {
        return;
    }
    end_now(dir);
    for lock in [keeper::ALIVE, keeper::WINDOWS] {
        let lock = dir.join(lock);
        if lock.exists() && keeper::lock(&lock).is_err() {
            return;
        }
    }
    remove(dir);
}
