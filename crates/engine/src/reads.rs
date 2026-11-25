//! What the front ends read from the engine without changing anything: a conversation opened
//! and its pages, its memory as it stands, its levels (the inspector), the search in what was
//! said (the palette, the thread's find); and messages logged straight in (demos, imports, tests).

use crate::drafts::{LOCAL, Writer};
use crate::{Engine, EngineEvent, Failure, FailureKind, Root, Snapshot, search};

impl Engine {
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
        let inner = self.inner.clone();
        let id = id.to_string();
        self.inner.rt.spawn(async move {
            match inner.chat(&id).await {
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
        let inner = self.inner.clone();
        let id = id.to_string();
        self.inner.rt.spawn(async move {
            if let Some(chat) = inner.chat(&id).await {
                let roots: Vec<Root> = (from..to.min(chat.mem.count()))
                    .filter_map(|i| chat.mem.message(i))
                    .collect();
                inner
                    .events
                    .send_to(w, EngineEvent::Messages { id, from, roots });
            }
        });
    }

    pub fn snapshot(&self, id: &str) -> Option<Snapshot> {
        self.inner.chats.lock().get(id).map(|c| c.mem.snapshot())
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

    /// The memory's nodes of level `l` (inspector); answers None if the conversation is closed.
    pub fn level(
        &self,
        id: &str,
        l: u32,
        from: u64,
        limit: usize,
    ) -> Option<Vec<(alpaa_core::Part, String)>> {
        self.inner
            .chats
            .lock()
            .get(id)
            .map(|c| c.mem.level(l, from, limit))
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
                        folder: None,
                    };
                    inner.emit(EngineEvent::Failure { id, failure });
                }
            }
        });
    }
}
