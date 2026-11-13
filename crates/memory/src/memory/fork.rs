//! Branches (docs/MEMORY.md §8): a new conversation from the same past.
//!
//! v0 copies the parent's prefix into the branch's own logs (docs/STORAGE.md §8); referencing it
//! instead is for the frozen format.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use alpaa_core::{Kind, Part};

use super::{CompactorHost, Memory, Summaries};
use crate::store::{KeptView, MsgRecord, NodeRecord, Store, StoreError};
use crate::text::LOST;

/// Records read at a time under the state lock: the lock is let go between chunks, so turns and
/// summaries go on while a long chat is copied.
const CHUNK: u64 = 256;

impl Memory {
    /// A branch: a new conversation in `dir` holding this one's messages before `k` and every
    /// node covering only them. The cut falls between messages: inside a paged one, it moves to
    /// that message's first page. Its views are this one's cut there: the lines wholly before the
    /// cut stay byte for byte (the branch's first turn reads this chat's cache), the line across
    /// it gives way to its built descendants before it. The compactor builds the few nodes the cut
    /// split. This conversation is only read. The branch opens with this one's limits.
    ///
    /// A message damaged on disk is copied as a placeholder at its id (logged): ids never shift.
    /// Any other read error fails the fork.
    pub fn fork(
        &self,
        k: u64,
        dir: &Path,
        host: Arc<dyn CompactorHost>,
    ) -> Result<Memory, StoreError> {
        self.fork_as(k, dir, host, Summaries::default())
    }

    /// `fork`, the branch's summaries as Smart-Compact has them from its opening on
    /// (docs/MEMORY.md §9 bis).
    pub fn fork_as(
        &self,
        k: u64,
        dir: &Path,
        host: Arc<dyn CompactorHost>,
        summaries: Summaries,
    ) -> Result<Memory, StoreError> {
        let shared = self.shared().clone();
        let (k, view, seen, blob) = {
            let st = shared.state.lock();
            let mut k = k.min(st.count);
            while k > 0 {
                match st.read(k - 1) {
                    Ok(Some(r)) if r.more => k -= 1,
                    Ok(Some(_)) => break,
                    Ok(None) => return Err(StoreError::Io(missing(k - 1))),
                    Err(e) if e.kind() == std::io::ErrorKind::InvalidData => break,
                    Err(e) => return Err(e.into()),
                }
            }
            let view = (st.view.parts.clone(), st.view.batch);
            let seen = (st.seen.parts.clone(), st.seen.batch);
            (k, view, seen, st.blob.clone())
        };
        let (mut store, _, _) = Store::open(dir)?;
        let mut i = 0;
        while i < k {
            let end = (i + CHUNK).min(k);
            let mut recs = Vec::with_capacity((end - i) as usize);
            {
                let st = shared.state.lock();
                for j in i..end {
                    recs.push(match st.read(j) {
                        Ok(Some(r)) => MsgRecord { kind: r.kind, date: r.date, text: r.text, line: r.line, images: r.images, imported: r.imported, more: r.more },
                        Ok(None) => return Err(StoreError::Io(missing(j))),
                        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
                            tracing::warn!("forking: message {j} is damaged on disk; a placeholder takes its place");
                            MsgRecord { kind: Kind::Note, date: 0, text: LOST.to_string(), line: None, images: vec![], imported: false, more: false }
                        }
                        Err(e) => return Err(e.into()),
                    });
                }
            }
            store.append_messages(&recs)?;
            i = end;
        }
        let mut slots = HashSet::new();
        let mut l = 0u32;
        while l < 64 && (1u64 << l) <= k {
            let whole = k >> l;
            let mut i = 0;
            while i < whole {
                let end = (i + CHUNK).min(whole);
                let mut nodes = Vec::new();
                {
                    let st = shared.state.lock();
                    for j in i..end {
                        let p = Part::new(l, j);
                        if let Some(text) = st.node(p) {
                            slots.insert(p.slot());
                            nodes.push(NodeRecord { l, i: j, text });
                        }
                    }
                }
                if !nodes.is_empty() {
                    store.append_nodes(&nodes)?;
                }
                i = end;
            }
            l += 1;
        }
        let built = |p: Part| p.l == 0 || slots.contains(&p.slot());
        let kept = |parts: &[Part], batch: bool| KeptView {
            parts: cut(parts, k, &built),
            batch,
        };
        store.save(kept(&view.0, view.1), kept(&seen.0, seen.1), blob)?;
        // The branch opened under the lock it was written under, never let go in between.
        let lock = store.into_lock()?;
        Memory::open_in(dir, Some(lock), host, shared.limits, false, summaries)
    }
}

fn missing(i: u64) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::NotFound,
        format!("message {i} is missing from the parent"),
    )
}

/// A view's lines cut at message `k`: those wholly before it kept, the one across it replaced by
/// its descendants before `k` that are built (messages always are lines).
fn cut(parts: &[Part], k: u64, built: &impl Fn(Part) -> bool) -> Vec<Part> {
    fn descend(p: Part, k: u64, built: &impl Fn(Part) -> bool, out: &mut Vec<Part>) {
        if p.first() >= k {
            return;
        }
        if p.last() < k && built(p) {
            out.push(p);
            return;
        }
        if let Some([a, b]) = p.halves() {
            descend(a, k, built, out);
            descend(b, k, built, out);
        }
    }
    let mut out = Vec::new();
    for &p in parts {
        if p.first() >= k {
            break;
        }
        if p.last() < k {
            out.push(p);
        } else {
            descend(p, k, built, &mut out);
        }
    }
    out
}
