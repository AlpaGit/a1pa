//! Where a turn's messages start whole after the view, and the wait for the summaries before
//! them (docs/MEMORY.md §7: `whole`, `settle`).

use std::sync::Arc;
use std::time::Duration;

use futures::FutureExt;
use tokio_util::sync::CancellationToken;

use super::call::{Next, no_compactor};
use super::{Chat, TurnState};
use crate::Inner;
use crate::attach::Reader;

/// How often a turn that settles checks that some compactor can still write its summaries.
const STUCK: Duration = Duration::from_secs(1);

/// Where the waiting messages start whole beside the view, as `reader`'s model gets them; None:
/// nothing waits. A coding agent gets a large text file by where it is kept, which counts at that
/// size (docs/MEMORY.md §7); another model, at the journal's size.
pub(super) fn start(inner: &Inner, chat: &Chat, reader: Reader) -> Option<u64> {
    if !reader.tools {
        let st = chat.st.lock();
        return st.wait.first().map(|m| chat.mem.whole(m.0));
    }
    // Copied out of the lock: the messages are read from the disk to be measured.
    let wait = chat.st.lock().wait.clone();
    let first = wait.first()?.0;
    let sent = crate::attach::sent(&inner.files, &chat.mem, &wait);
    Some(chat.mem.whole_sent(first, &sent))
}

/// Waits until the view is whole before the messages, as `reader`'s model gets them: their
/// summaries (seconds). Answers where the messages start, or what the turns do instead.
pub(super) async fn settle(
    inner: &Arc<Inner>,
    chat: &Arc<Chat>,
    halt: &CancellationToken,
    reader: Reader,
) -> Result<u64, Next> {
    let id = &chat.id;
    let mut from = u64::MAX;
    loop {
        let Some(now) = start(inner, chat, reader) else {
            return Err(Next::Go);
        };
        if now == from {
            return Ok(from);
        }
        from = now;
        let mut settle = Box::pin(chat.mem.settle(from));
        let settled = match (&mut settle).now_or_never() {
            Some(r) => r,
            None => {
                inner.turn_state(id, TurnState::Settling);
                loop {
                    tokio::select! {
                        r = &mut settle => break r,
                        _ = halt.cancelled() => return Err(Next::Go),
                        _ = tokio::time::sleep(STUCK) => {
                            if let Some(next) = no_compactor(inner, id) {
                                return Err(next);
                            }
                        }
                    }
                }
            }
        };
        if let Err(e) = settled {
            // The memory stopped (the engine quits): nothing more to do here.
            tracing::info!("turn {id}: {e}");
            return Err(Next::Park);
        }
    }
}
