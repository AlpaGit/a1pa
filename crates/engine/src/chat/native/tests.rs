//! What the tests of a turn with Smart-Compact off share: a memory holding given messages.

use std::sync::Arc;

use alpaa_core::{Block, BoxFuture, End, Kind, Stop};
use alpaa_memory::{Attempt, CompactorHost, Memory, NewMsg, Summaries};
use tokio_util::sync::CancellationToken;

/// A compactor never asked: the memory is opened with Smart-Compact off.
struct Never;

impl CompactorHost for Never {
    fn compact(&self, _: Vec<Block>, _: Attempt, _: CancellationToken) -> BoxFuture<'static, End> {
        Box::pin(async { End::failed(Stop::Down, "never asked") })
    }
}

/// A memory (in a folder of its own, kept while the first value lives) holding `msgs`, in
/// order; within a tokio runtime.
pub(crate) fn memory_of(msgs: &[(Kind, String)]) -> (tempfile::TempDir, Memory) {
    let dir = tempfile::tempdir().expect("a folder");
    let mem =
        Memory::open_as(dir.path(), Arc::new(Never), false, Summaries::Off).expect("a memory");
    let news = msgs
        .iter()
        .map(|(kind, text)| NewMsg::new(*kind, text.clone()))
        .collect();
    mem.push(news).expect("logged");
    (dir, mem)
}
