//! The journals of conversations deleted for good that branches still read their past in
//! (`chat::past`, docs/STORAGE.md §8): what a deletion keeps of them, and when they go.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use crate::Inner;
use crate::chat::past::{Journal, PAST, Past};
use crate::conversations::Parent;

/// What a kept journal's folder holds: its journal, its cut, its lock and `PAST`.
fn kept_file(name: &str) -> bool {
    matches!(name, "main" | "main.idx" | "main.state" | "lock" | PAST) || name == alpaa_memory::BASE
}

impl Inner {
    /// The conversations whose journal a branch that stays reads its past in, its parents'
    /// before it (a branch of a branch): every one a conversation not in `leaving` leads to. A
    /// branch or a fork whose journal is not made yet (forked at its first opening) reads it too.
    /// Blocking: it reads what each branch's folder holds (`Journal::of`).
    pub(super) fn pasts_needed(&self, leaving: &HashSet<&str>) -> HashSet<String> {
        let dir = |id: &str| self.paths.conversations().join(id);
        // Not a journal of its own (an error reading it counts as one that reads: kept, never
        // lost).
        let reads_parent = |id: &str| !matches!(Journal::of(&dir(id)), Ok(Journal::Own));
        // Copied: each branch's parent, by the branch, out of the list's lock (one pass).
        let (mut todo, parents): (Vec<String>, HashMap<String, String>) = {
            let convs = self.convs.lock();
            let parents: HashMap<String, String> = convs
                .iter()
                .filter_map(|m| {
                    let past = m.parent.as_ref().or(m.forked.as_ref());
                    past.map(|p| (m.id.clone(), p.id.clone()))
                })
                .collect();
            let todo = parents
                .keys()
                .filter(|id| !leaving.contains(id.as_str()))
                .cloned()
                .collect();
            (todo, parents)
        };
        let mut needed = HashSet::new();
        while let Some(id) = todo.pop() {
            if !reads_parent(&id) {
                continue;
            }
            let parent = match parents.get(&id) {
                // Copied: the parent's id joins the set and the walk.
                Some(p) => Some(p.clone()),
                None => read_past(&dir(&id)).and_then(|p| p.parent.map(|p| p.id)),
            };
            if let Some(parent) = parent
                && needed.insert(parent.clone())
            {
                todo.push(parent);
            }
        }
        needed
    }

    /// Conversation `id`, deleted for good, keeps its journal for the branches that read it: its
    /// chat's memory stays open for them, its meta gives way to `PAST`, and the rest of its
    /// folder goes. Blocking.
    pub(super) fn keep_past(&self, id: &str, parent: Option<Parent>) {
        if let Some(chat) = self.chats.lock().remove(id) {
            // Shared: the branches that read it hold the same journal.
            self.pasts.lock().insert(id.to_string(), chat.mem.clone());
        }
        let dir = self.paths.conversations().join(id);
        // Flushed before the meta goes: a machine that stops finds one or the other, whole.
        let written = serde_json::to_vec(&Past { parent })
            .map_err(std::io::Error::other)
            .and_then(|past| crate::saver::write_flushed(&dir.join(PAST), &past));
        if let Err(e) = written {
            // Its meta stays: listed again in the trash at the next start, deleted later.
            tracing::warn!("conversation {id}: its journal could not be kept apart: {e}");
            return;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return;
        };
        for e in entries.flatten() {
            if e.file_name().to_str().is_some_and(kept_file) {
                continue;
            }
            let path = e.path();
            let gone = match path.is_dir() {
                true => std::fs::remove_dir_all(&path),
                false => std::fs::remove_file(&path),
            };
            if let Err(err) = gone {
                tracing::debug!("{}: stays for now: {err}", path.display());
            }
        }
    }

    /// The kept journals no branch reads any more, closed and moved to `purging` (the caller
    /// clears it): how many. Blocking.
    pub(super) fn release_pasts(
        self: &Arc<Self>,
        purging: &Path,
        needed: &HashSet<String>,
    ) -> usize {
        let root = self.paths.conversations();
        let Ok(entries) = std::fs::read_dir(&root) else {
            return 0;
        };
        // Owned: the kept journals' ids, a few at most.
        let kept: Vec<String> = entries
            .flatten()
            .filter(|e| {
                let dir = e.path();
                dir.join(PAST).exists() && !dir.join("meta.json").exists()
            })
            .filter_map(|e| e.file_name().to_str().map(str::to_string))
            .collect();
        if kept.is_empty() {
            return 0;
        }
        let mut gone = 0;
        for id in kept.iter().filter(|id| !needed.contains(*id)) {
            if let Some(mem) = self.pasts.lock().remove(id) {
                mem.close();
            }
            match super::erase::move_out(&root.join(id), &purging.join(id)) {
                Ok(()) => gone += 1,
                Err(e) => tracing::debug!("the kept journal of {id} stays for now: {e}"),
            }
        }
        gone
    }
}

/// What the kept journal in `dir` says of itself.
fn read_past(dir: &Path) -> Option<Past> {
    serde_json::from_slice(&std::fs::read(dir.join(PAST)).ok()?).ok()
}
