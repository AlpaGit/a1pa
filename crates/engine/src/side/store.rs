//! A side chat as kept: in RAM once read, and beside its conversation (`side.json`, absent while
//! it is empty), so a side chat closed, or a1pa restarted, finds its exchanges again. Every
//! change goes through `edit`, under one lock: two questions, a stop and a clearing never lose
//! each other's work.

use serde::{Deserialize, Serialize};

use crate::Inner;

/// One exchange of a side chat: the question, its answer (empty while it is written), and when
/// it was asked (ms since the epoch, unique within the side chat: it names the exchange).
/// Cloned: the list told to the front ends is a copy of the one kept.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Aside {
    pub q: String,
    pub a: String,
    pub at: i64,
}

impl Aside {
    /// The exchange as a message of the user's, brought back to the conversation: the question,
    /// then the answer quoted (the words are the user's and the model's, in their language).
    pub fn message(&self) -> String {
        // Built once, when it is brought back.
        let mut out = String::with_capacity(self.q.len() + self.a.len() + 64);
        out.push_str(self.q.trim());
        out.push_str("\n\n");
        for line in self.a.trim().lines() {
            out.push('>');
            if !line.is_empty() {
                out.push(' ');
                out.push_str(line);
            }
            out.push('\n');
        }
        out.truncate(out.trim_end().len());
        out
    }
}

fn path(inner: &Inner, id: &str) -> std::path::PathBuf {
    inner.paths.conversations().join(id).join("side.json")
}

/// Reads the side chat of `id` into RAM, if it is not there yet. An exchange without an answer
/// in the file was cut by the end of an earlier run: no call answers it any more, so it is left
/// out. A file that does not read is said in the logs, and read as empty.
pub(super) async fn load(inner: &Inner, id: &str) {
    if inner.sides.kept.lock().contains_key(id) {
        return;
    }
    let mut kept: Vec<Aside> = match tokio::fs::read(path(inner, id)).await {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
            tracing::warn!("conversation {id}: its side chat does not read ({e})");
            Vec::new()
        }),
        Err(_) => Vec::new(),
    };
    kept.retain(|a| !a.a.is_empty());
    // The first read wins: an edit since then holds what is newer. The id is the map's key.
    inner
        .sides
        .kept
        .lock()
        .entry(id.to_string())
        .or_insert(kept);
}

/// Changes the side chat of `id` (read first with `load`) under its lock, then, still under it,
/// tells the front ends the side chat as it now stands and keeps it on disk with the next batch of
/// small files (empty, its file goes): two changes at once are told and written in their order,
/// never an older list after a newer one. Answers what `change` answered, and the list.
pub(super) fn edit<R>(
    inner: &Inner,
    id: &str,
    change: impl FnOnce(&mut Vec<Aside>) -> R,
) -> (R, Vec<Aside>) {
    let mut all = inner.sides.kept.lock();
    if !all.contains_key(id) {
        // The id owned by the map, the first time only.
        all.insert(id.to_string(), Vec::new());
    }
    let Some(kept) = all.get_mut(id) else {
        return (change(&mut Vec::new()), Vec::new());
    };
    let out = change(kept);
    // A copy for the front ends; the list stays in RAM for the next change.
    let now = kept.clone();
    // A copy for the event, which travels to the front ends (a few exchanges).
    super::tell(inner, id, super::SideUpdate::Kept(now.clone()));
    if now.is_empty() {
        inner.saver.remove(path(inner, id));
    } else {
        match serde_json::to_vec(&now) {
            Ok(bytes) => inner.saver.put(path(inner, id), bytes),
            Err(e) => tracing::warn!("conversation {id}: its side chat does not write ({e})"),
        }
    }
    drop(all);
    (out, now)
}
