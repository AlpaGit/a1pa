//! A conversation's subagents read back for a front end: the rows of the track, one thread.

use std::path::Path;

use alpaa_memory::store::agents::{self, Ending, Head};

use super::{CliAgent, Thread, ThreadEntry, file_of, folder};
use crate::Engine;

/// A row as a file's head says it (`call`: its file's name). A file of the format's first
/// version names no CLI: only Claude Code's subagents were followed then.
fn row(call: String, head: Head) -> CliAgent {
    let cli = match head.cli.is_empty() {
        // Owned: the row says it, a short name.
        true => "Claude Code".to_string(),
        false => head.cli,
    };
    CliAgent {
        call,
        what: head.what,
        kind: head.kind,
        started: head.started,
        ended: Some(head.ended),
        ok: head.ending == Ending::Done,
        background: false,
        cli,
        traffic: head.traffic,
    }
}

/// The call a subagent's file is named after.
fn call_of(file: &Path) -> Option<String> {
    // Owned: the row keeps its call, a short id.
    Some(file.file_stem()?.to_string_lossy().into_owned())
}

/// A subagent's file read back, whole.
pub(super) fn read(file: &Path) -> Option<Thread> {
    let (head, entries) = agents::decode(&std::fs::read(file).ok()?)?;
    Some(Thread {
        agent: row(call_of(file)?, head),
        // Allocated: the thread handed to the front end, moved from what was decoded.
        entries: entries
            .into_iter()
            .map(|e| ThreadEntry {
                kind: e.kind,
                date: e.date,
                text: e.text,
            })
            .collect(),
    })
}

impl Engine {
    /// Conversation `id`'s subagents: those kept beside it (their heads read, not their threads),
    /// then those held, the oldest first; read off the caller's thread.
    pub fn cli_agents(&self, id: &str) -> impl Future<Output = Vec<CliAgent>> + Send + use<> {
        let dir = folder(&self.inner, id);
        // Copied: the held rows, past the lock.
        let held: Vec<CliAgent> = self
            .inner
            .cli_agents
            .held
            .lock()
            .get(id)
            .map(|l| l.iter().map(|h| h.thread().agent.clone()).collect())
            .unwrap_or_default();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.inner.rt.spawn_blocking(move || {
            // Allocated: the rows of the files kept, once per ask.
            let mut rows: Vec<CliAgent> = std::fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "zst"))
                .filter_map(|p| {
                    let call = call_of(&p)?;
                    if held.iter().any(|h| h.call == call) {
                        return None;
                    }
                    Some(row(call, agents::head(&p)?))
                })
                .collect();
            rows.extend(held);
            rows.sort_by_key(|a| a.started);
            let _ = tx.send(rows);
        });
        async move { rx.await.unwrap_or_default() }
    }

    /// One subagent of conversation `id` and its thread (a held one as it stands); read off the
    /// caller's thread. None: no such subagent.
    pub fn cli_agent(
        &self,
        id: &str,
        call: &str,
    ) -> impl Future<Output = Option<Thread>> + Send + use<> {
        // Copied: the held thread as it stands, the front end's own, past the lock.
        let live = self
            .inner
            .cli_agents
            .held
            .lock()
            .get(id)
            .and_then(|l| l.iter().find(|h| h.thread().agent.call == call))
            .map(|h| h.thread().clone());
        let (tx, rx) = tokio::sync::oneshot::channel();
        match live {
            // Held: no file to read.
            Some(thread) => {
                let _ = tx.send(Some(thread));
            }
            None => {
                let file = file_of(&folder(&self.inner, id), call);
                self.inner.rt.spawn_blocking(move || {
                    let _ = tx.send(read(file.as_deref()?));
                    Some(())
                });
            }
        }
        async move { rx.await.ok().flatten() }
    }
}
