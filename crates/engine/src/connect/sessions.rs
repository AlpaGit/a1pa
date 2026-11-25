//! The Claude accounts' own sessions joining the store they share (docs/CONNECTORS.md §1.2): at
//! a1pa's start, before any call of theirs, each account whose folder kept Claude Code sessions
//! of its own moves them into the user's `projects` and links its own to it
//! (`alpaa_connectors::join_claude_sessions`). A call that keeps a session waits for that first
//! (`sessions_joined`), so that nothing writes a session while it moves.

use std::sync::Arc;

use alpaa_connectors::Joined;

use super::{account_dir, default_account_dir};
use crate::Inner;
use crate::config::ConnectorKind;

impl Inner {
    /// At the start, off its path: every Claude account's own sessions into the shared store,
    /// then the calls that keep a session go (`sessions_joined`). A scenario's machine touches
    /// none of the user's folders.
    pub(crate) fn join_claude_sessions(self: &Arc<Self>) {
        // Shared with the blocking task.
        let inner = Arc::clone(self);
        self.rt.spawn_blocking(move || {
            if inner.pretend.get().is_none() {
                inner.join_now();
            }
            inner.sessions_joined.send_replace(true);
        });
    }

    fn join_now(&self) {
        let Some(user) = default_account_dir(ConnectorKind::AnthropicAccount, &self.paths) else {
            return;
        };
        // The accounts' folders, a handful, read once.
        let homes: Vec<_> = self
            .config
            .read()
            .connectors
            .iter()
            .filter(|c| c.kind == ConnectorKind::AnthropicAccount)
            .map(|c| (c.id.clone(), account_dir(c, &self.paths)))
            .collect();
        for (id, home) in homes {
            match alpaa_connectors::join_claude_sessions(&user, &home) {
                Ok(Joined::Shared | Joined::Nothing) => {}
                Ok(Joined::Busy) => {
                    tracing::info!(
                        "connector {id}: a Claude Code runs in its folder, its sessions join later"
                    )
                }
                Err(e) => tracing::warn!("connector {id}: its sessions did not all join: {e}"),
            }
        }
    }

    /// Waits until the accounts' own sessions joined their store (at once after the start).
    pub(crate) async fn sessions_joined(&self) {
        let mut joined = self.sessions_joined.subscribe();
        // A closed channel cannot be: the engine owns its sender.
        let _ = joined.wait_for(|done| *done).await;
    }
}
