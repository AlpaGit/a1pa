use alpaa_core::Kind;
use alpaa_memory::{Memory, NewMsg};

/// A memory (in a folder of its own, kept while the first value lives) holding `msgs`, in
/// order; within a tokio runtime.
pub(crate) fn memory_of(msgs: &[(Kind, String)]) -> (tempfile::TempDir, Memory) {
    let dir = tempfile::tempdir().expect("a folder");
    let mem = Memory::open(dir.path()).expect("a memory");
    let news = msgs
        .iter()
        .map(|(kind, text)| NewMsg::new(*kind, text.clone()))
        .collect();
    mem.push(news).expect("logged");
    (dir, mem)
}
