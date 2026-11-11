//! Where the user was reading each conversation, kept across restarts: a message and how far
//! into it, for the conversations last read away from their end. One small file for all of them
//! (`reading.json`), written off the caller's thread; a conversation read at its end has no entry,
//! and with no entry at all there is no file (AGENTS.md §1: every byte justified).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::Engine;
use crate::saver::Saver;

/// Conversations whose place is kept, the most recently left last.
pub const KEPT: usize = 100;

/// A place in a conversation: the message at the top of the view, and how far below its start
/// the view begins, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "(u64, i32)", into = "(u64, i32)")]
pub struct ReadAt {
    pub message: u64,
    pub offset: i32,
}

impl From<(u64, i32)> for ReadAt {
    fn from((message, offset): (u64, i32)) -> ReadAt {
        ReadAt { message, offset }
    }
}

impl From<ReadAt> for (u64, i32) {
    fn from(r: ReadAt) -> (u64, i32) {
        (r.message, r.offset)
    }
}

pub(crate) struct Reading {
    path: PathBuf,
    /// By conversation, the most recently left last.
    places: Mutex<Vec<(String, ReadAt)>>,
    saver: Arc<Saver>,
}

impl Reading {
    /// The places kept in `data`; none if the file is missing or does not read (a place is a
    /// convenience: losing one costs a scroll, never a message).
    pub(crate) fn load(data: &Path, saver: Arc<Saver>) -> Reading {
        let path = data.join("reading.json");
        let places = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Vec<(String, ReadAt)>>(&b).ok())
            .unwrap_or_default();
        Reading {
            path,
            places: Mutex::new(places),
            saver,
        }
    }

    pub(crate) fn get(&self, id: &str) -> Option<ReadAt> {
        self.places
            .lock()
            .iter()
            .find(|(k, _)| k == id)
            .map(|(_, at)| *at)
    }

    /// Keeps `id`'s place, or forgets it (None: read at its end). Writes only on a change.
    pub(crate) fn set(&self, id: &str, at: Option<ReadAt>) {
        let bytes = {
            let mut places = self.places.lock();
            let before = places.clone();
            places.retain(|(k, _)| k != id);
            if let Some(at) = at {
                places.push((id.to_string(), at));
            }
            while places.len() > KEPT {
                places.remove(0);
            }
            if *places == before {
                return;
            }
            if places.is_empty() {
                None
            } else {
                serde_json::to_vec(&*places).ok()
            }
        };
        match bytes {
            Some(bytes) => self.saver.put(self.path.clone(), bytes),
            None => self.saver.remove(self.path.clone()),
        }
    }
}

impl Engine {
    /// Where the user was reading `id` when they left it, if not at its end.
    pub fn reading(&self, id: &str) -> Option<ReadAt> {
        self.inner.reading.get(id)
    }

    /// Keeps where the user is reading `id` (None: at its end), across restarts.
    pub fn set_reading(&self, id: &str, at: Option<ReadAt>) {
        self.inner.reading.set(id, at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A place survives a restart; at the end, nothing is kept, and with nothing kept there is no
    /// file; the oldest places go past `KEPT`.
    #[test]
    fn places_survive_a_restart_and_cost_nothing_at_the_end() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("reading.json");
        let r = Reading::load(dir.path(), Saver::inline());
        let at = ReadAt {
            message: 1234,
            offset: 57,
        };
        r.set("a", Some(at));
        assert_eq!(
            Reading::load(dir.path(), Saver::inline()).get("a"),
            Some(at)
        );
        // `[["a",[1234,57]]]`: a few bytes per conversation.
        assert!(std::fs::metadata(&file).unwrap().len() < 32);

        r.set("a", None);
        assert!(!file.exists(), "read at its end: no byte");
        assert_eq!(Reading::load(dir.path(), Saver::inline()).get("a"), None);

        for k in 0..KEPT + 5 {
            r.set(&format!("c{k}"), Some(at));
        }
        let back = Reading::load(dir.path(), Saver::inline());
        assert_eq!(back.get("c0"), None, "the oldest went");
        assert_eq!(back.get(&format!("c{}", KEPT + 4)), Some(at));
        assert_eq!(back.places.lock().len(), KEPT);

        // A file that does not read is no place, and no failure.
        std::fs::write(&file, "not json").unwrap();
        assert_eq!(Reading::load(dir.path(), Saver::inline()).get("c9"), None);
    }
}
