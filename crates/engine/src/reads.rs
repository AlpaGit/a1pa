//! What the front ends read from the engine without changing anything: a conversation opened
//! and its pages, its memory as it stands, its levels (the inspector), the search in what was
//! said (the palette, the thread's find); and messages logged straight in (demos, imports, tests).

use std::sync::Arc;

use crate::drafts::{LOCAL, Writer};
use crate::{Engine, EngineEvent, Failure, FailureKind, Root, search};

impl Engine {
    pub(crate) fn message_count(&self, id: &str) -> Option<u64> {
        self.inner.chats.lock().get(id).map(|chat| chat.mem.count())
    }

    /// Opens a conversation's memory; answers with `Opened` (or `Unopened`). A release under
    /// way is void.
    pub fn open(&self, id: &str) {
        self.open_as(LOCAL, id);
    }

    /// `open`, for front end `w`: the answer goes to it alone. Returns the draft as `w` has it
    /// from now on (`drafts`).
    pub(crate) fn open_as(&self, w: Writer, id: &str) -> String {
        let base = self.inner.draft_seen(w, id);
        // What its CLI offers at `/` in its folders, read now (no model call), unless lately.
        self.inner.read_commands_of(id);
        // Shared handle and owned id moved into the async open task.
        let inner = Arc::clone(&self.inner);
        let id = id.to_string();
        let (priority, writer_guard) = inner.open_priority_for(w);
        self.inner.rt.spawn(async move {
            let _writer_guard = writer_guard;
            match inner.chat_with(&id, priority).await {
                Some(chat) => inner.events.send_to(
                    w,
                    EngineEvent::Opened {
                        id,
                        count: chat.mem.count(),
                    },
                ),
                // Held elsewhere, it opens later on its own (the front end tries again); the
                // engine letting the folder go: the next one opens it.
                None if inner.shared.is_elsewhere(&id) || inner.leaving() => {}
                None => inner.events.send_to(w, EngineEvent::Unopened { id }),
            }
        });
        base
    }

    /// Messages `[from, to)`; answers with `Messages`.
    pub fn load(&self, id: &str, from: u64, to: u64) {
        self.load_as(LOCAL, id, from, to);
    }

    /// `load`, for front end `w`: the page goes to it alone.
    pub(crate) fn load_as(&self, w: Writer, id: &str, from: u64, to: u64) {
        // Shared handle and owned id moved into the async page-load task.
        let inner = Arc::clone(&self.inner);
        let id = id.to_string();
        let (priority, writer_guard) = inner.open_priority_for(w);
        self.inner.rt.spawn(async move {
            let _writer_guard = writer_guard;
            if let Some(chat) = inner.chat_with(&id, priority).await {
                let permit = inner.acquire_open_permit(priority).await;
                // Cheap handle clone moved to the blocking pool so disk/zstd page reads never
                // stall Tokio's async worker threads, bounded by the priority semaphore.
                let mem = chat.mem.clone();
                let Ok(roots) = tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    let end = to.min(mem.count());
                    // Allocated: requested page of messages returned to the front end.
                    (from..end)
                        .filter_map(|i| mem.message(i))
                        .collect::<Vec<Root>>()
                })
                .await
                else {
                    return;
                };
                if inner.leaving() {
                    return;
                }
                inner
                    .events
                    .send_to(w, EngineEvent::Messages { id, from, roots });
            }
        });
    }

    /// The user's and the agent's messages holding every word of `query` (palette), `limit` at
    /// most, the best first. Runs on the engine's runtime; the answer comes through the future.
    pub fn search(
        &self,
        query: &str,
        limit: usize,
    ) -> impl Future<Output = search::Found> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let (inner, query) = (self.inner.clone(), query.to_string());
        self.inner.rt.spawn(async move {
            let _ = tx.send(search::find(&inner, &query, limit).await);
        });
        async move { rx.await.unwrap_or_default() }
    }

    /// The messages of conversation `id` holding every word of `query` (the thread's find), the
    /// whole conversation, in order. Runs on the engine's runtime.
    pub fn search_in(
        &self,
        id: &str,
        query: &str,
    ) -> impl Future<Output = search::Within> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let (inner, id, query) = (self.inner.clone(), id.to_string(), query.to_string());
        self.inner.rt.spawn(async move {
            let _ = tx.send(search::find_in(&inner, &id, &query).await);
        });
        async move { rx.await.unwrap_or_default() }
    }

    /// Logs messages straight into a conversation, unanswered (demos, imports, tests).
    pub fn seed(&self, id: &str, msgs: Vec<alpaa_memory::NewMsg>) {
        let inner = self.inner.clone();
        let id = id.to_string();
        self.inner.rt.spawn(async move {
            let Some(chat) = inner.chat(&id).await else {
                return;
            };
            match chat.mem.push(msgs) {
                Ok(roots) => inner.emit(EngineEvent::Logged { id, roots }),
                Err(e) => {
                    tracing::error!("conversation {id}: seeded messages not logged: {e}");
                    let failure = Failure {
                        kind: FailureKind::Disk,
                        text: e.to_string(),
                        connector: None,
                    };
                    inner.emit(EngineEvent::Failure { id, failure });
                }
            }
        });
    }
}
