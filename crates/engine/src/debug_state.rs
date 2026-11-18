//! Read-only live counters for local diagnosis, without messages, paths or credentials.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::Engine;

#[derive(Debug, Serialize, Deserialize)]
pub struct State {
    pub pid: u32,
    pub build: String,
    pub at_ms: i64,
    pub conversations: Vec<Conversation>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Conversation {
    pub id: String,
    pub busy: bool,
    pub call_running: bool,
    pub retry_armed: bool,
    pub waiting_messages: usize,
    pub turn_age_ms: Option<i64>,
    pub memory: alpaa_memory::Status,
}

impl Engine {
    /// Already-open memories only: diagnosis starts no conversation, provider or disk read.
    /// The separate counters are sampled under their own locks: work may advance between them.
    pub fn debug_state(&self) -> State {
        // Shared handles release the registry lock before taking any conversation's lock.
        let chats: Vec<_> = self.inner.chats.lock().values().map(Arc::clone).collect();
        let now = crate::conversations::now_ms();
        // Owned rows cross the host connection; no view or message text is copied.
        let mut conversations: Vec<_> = chats
            .iter()
            .map(|chat| {
                let (busy, call_running, retry_armed, waiting_messages) = {
                    let st = chat.st.lock();
                    (
                        st.busy,
                        st.inbox.is_some(),
                        st.wake.is_some(),
                        st.wait.len(),
                    )
                };
                let turn_age_ms = self
                    .inner
                    .began
                    .lock()
                    .get(&chat.id)
                    .map(|b| now.saturating_sub(b.at).max(0));
                Conversation {
                    // Owned by the response after the registry handles are released.
                    id: chat.id.clone(),
                    busy,
                    call_running,
                    retry_armed,
                    waiting_messages,
                    turn_age_ms,
                    memory: chat.mem.status(),
                }
            })
            .collect();
        conversations.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        State {
            pid: std::process::id(),
            // Owned by the response sent through the host protocol.
            build: crate::host::BUILD.to_string(),
            at_ms: now,
            conversations,
        }
    }
}
