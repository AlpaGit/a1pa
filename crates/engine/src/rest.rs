//! Maintenance at rest (docs/STORAGE.md §5): an idle conversation's full segments are sealed.

use std::sync::Arc;
use std::time::Duration;

use crate::chat::Chat;
use crate::{Engine, Inner};

impl Engine {
    /// Maintenance at rest (tuning, tests): how long a conversation stays idle before its full
    /// segments are sealed, and the bytes from which its active segments are closed for it.
    pub fn set_maintenance(&self, after: Duration, roll: u64) {
        *self.inner.maintenance.lock() = (after, roll);
    }
}

/// How long a conversation stays idle before its maintenance at rest.
pub(crate) const REST: Duration = Duration::from_secs(30);
/// An active segment holding this much is closed at rest, to be sealed (zstd keeps ~22 %).
pub(crate) const ROLL: u64 = 256 << 10;

/// Maintenance at rest (docs/STORAGE.md §5): once the conversation has been idle for a while
/// (no turn), its full segments are sealed, off the runtime's threads. A
/// turn coming meanwhile puts it off.
pub(crate) fn rest(inner: &Arc<Inner>, chat: &Arc<Chat>) {
    let planned = {
        let mut st = chat.st.lock();
        st.rests += 1;
        st.rests
    };
    let (after, roll) = *inner.maintenance.lock();
    let chat = chat.clone();
    let inner = inner.clone();
    inner.clone().rt.spawn(async move {
        tokio::time::sleep(after).await;
        {
            let st = chat.st.lock();
            if st.rests != planned || st.busy {
                return;
            }
        }
        let pass = match chat.mem.maintain(roll).await {
            Ok(pass) => pass,
            Err(e) => {
                tracing::warn!("conversation {}: maintenance at rest: {e}", chat.id);
                alpaa_memory::Maintenance {
                    failed: vec![e.to_string()],
                    ..Default::default()
                }
            }
        };
        if pass.sealed > 0 {
            tracing::debug!(
                "conversation {}: {} segments sealed at rest, {} bytes freed",
                chat.id,
                pass.sealed,
                pass.freed
            );
        }
        let now = crate::conversations::now_ms();
        inner.cleanup.lock().add(&chat.id, now, pass);
    });
}

/// Maintenance of a journal opened alone, a branch's past (`chat::past`): as `rest`, once, after
/// the same while: nothing is written to it there, so one pass seals what was left raw.
pub(crate) fn rest_journal(inner: &Arc<Inner>, id: &str, mem: &alpaa_memory::Memory) {
    let (after, roll) = *inner.maintenance.lock();
    // Shared with the pass, and owned: the journal and its id outlive this call.
    let (inner, mem, id) = (Arc::clone(inner), mem.clone(), id.to_string());
    inner.clone().rt.spawn(async move {
        tokio::time::sleep(after).await;
        match mem.maintain(roll).await {
            Ok(pass) => inner
                .cleanup
                .lock()
                .add(&id, crate::conversations::now_ms(), pass),
            Err(e) => tracing::debug!("journal {id}: maintenance at rest: {e}"),
        }
    });
}
