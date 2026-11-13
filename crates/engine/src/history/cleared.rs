//! The texts the user cleared from a field, kept for the composer's history: one small file for
//! all of them (`cleared.json`, `[[ms, text], …]`, the newest last), written off the caller's
//! thread; with none kept there is no file (AGENTS.md §1: every byte justified). Unlike a draft put
//! aside, a text cleared was let go on purpose: the oldest go past `KEPT` of them or `BYTES` in all
//! (a single text over `BYTES` is kept alone).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;

use super::CLEARED_MIN;
use crate::conversations::now_ms;
use crate::saver::Saver;

/// Texts kept at most.
const KEPT: usize = 50;
/// Bytes of text kept at most, all of them together (one text over it is kept alone).
const BYTES: usize = 1 << 20;

pub(crate) struct Cleared {
    path: PathBuf,
    /// The oldest first. Shared with a look, which reads them past the lock.
    texts: Mutex<Vec<(i64, Arc<str>)>>,
    /// The file is there but could not be read now (another program holds it): never written
    /// over in this run, so nothing it holds is lost.
    held: bool,
    saver: Arc<Saver>,
}

impl Cleared {
    /// The texts kept in `data`; a file that does not parse is set aside under a name of its own
    /// (`cleared.<ms>.json.bad`), never written over.
    pub(crate) fn load(data: &Path, saver: Arc<Saver>) -> Cleared {
        let path = data.join("cleared.json");
        let (texts, held) = match std::fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Vec<(i64, String)>>(&bytes) {
                // Shared from here on: each text once, read by every look.
                Ok(t) => (
                    t.into_iter().map(|(at, t)| (at, Arc::from(t))).collect(),
                    false,
                ),
                Err(e) => {
                    tracing::warn!("cleared.json does not read ({e}): set aside");
                    // A name of its own: an earlier copy set aside is never written over.
                    let aside = data.join(format!("cleared.{}.json.bad", now_ms()));
                    let _ = std::fs::rename(&path, aside);
                    (Vec::new(), false)
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Vec::new(), false),
            Err(e) => {
                tracing::warn!("cleared.json: {e}: left as it is until the next start");
                (Vec::new(), true)
            }
        };
        Cleared {
            path,
            texts: Mutex::new(texts),
            held,
            saver,
        }
    }

    /// The texts kept, the oldest first.
    pub(crate) fn texts(&self) -> Vec<(i64, Arc<str>)> {
        // Shared out of the lock: 50 handles at most, the texts themselves not copied.
        self.texts.lock().clone()
    }

    /// Keeps `text` when it holds `CLEARED_MIN` characters or more: as the newest, the same
    /// text kept before taken out (it comes once); the oldest go past the bounds.
    pub(crate) fn keep(&self, text: String) {
        if text.trim().chars().count() < CLEARED_MIN {
            return;
        }
        let mut texts = self.texts.lock();
        texts.retain(|(_, t)| **t != *text);
        // Each its own moment, even two within a millisecond.
        let at = texts
            .last()
            .map_or(now_ms(), |(last, _)| now_ms().max(last + 1));
        // Shared: kept once, handed to each look.
        texts.push((at, Arc::from(text)));
        let mut bytes: usize = texts.iter().map(|(_, t)| t.len()).sum();
        while texts.len() > KEPT || (bytes > BYTES && texts.len() > 1) {
            bytes -= texts.remove(0).1.len();
        }
        if self.held {
            return;
        }
        match serde_json::to_vec(&*texts) {
            // Owned: the saver writes the path later, off this thread.
            Ok(bytes) => self.saver.put(self.path.clone(), bytes),
            Err(e) => tracing::warn!("cleared.json: {e}"),
        }
    }
}
