//! Drafts put aside (Cmd/Ctrl+S in the composer): taken out of the field, kept until the user
//! takes them back, from the composer or the palette, in any conversation. Never lost (AGENTS.md
//! §3), so never a cap that drops the oldest.
//!
//! One small file for all of them (`stash.json`, `[[ms, text], …]`, the newest last), written off
//! the caller's thread; with none put aside there is no file (AGENTS.md §1: every byte justified).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;

use crate::Engine;
use crate::conversations::now_ms;
use crate::saver::Saver;

/// A draft put aside: when (ms since the epoch, which tells it apart too), and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stashed {
    pub at: i64,
    pub text: String,
}

pub(crate) struct Stash {
    path: PathBuf,
    /// The oldest first.
    drafts: Mutex<Vec<(i64, String)>>,
    saver: Arc<Saver>,
}

impl Stash {
    /// The drafts put aside in `data`; a file that does not read is set aside under a name of its
    /// own (`stash.<ms>.json.bad`), so nothing the user wrote is ever written over.
    pub(crate) fn load(data: &Path, saver: Arc<Saver>) -> Stash {
        let path = data.join("stash.json");
        let drafts = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice::<Vec<(i64, String)>>(&bytes).unwrap_or_else(|e| {
                tracing::warn!("stash.json does not read ({e}): set aside");
                // A name of its own: an earlier copy set aside is never written over.
                let aside = data.join(format!("stash.{}.json.bad", now_ms()));
                let _ = std::fs::rename(&path, aside);
                Vec::new()
            }),
            Err(_) => Vec::new(),
        };
        Stash {
            path,
            drafts: Mutex::new(drafts),
            saver,
        }
    }

    fn list(&self) -> Vec<Stashed> {
        self.drafts
            .lock()
            .iter()
            .rev()
            .map(|(at, text)| Stashed {
                at: *at,
                text: text.clone(),
            })
            .collect()
    }

    fn put(&self, text: String) -> i64 {
        let mut drafts = self.drafts.lock();
        // Each its own moment, even two within a millisecond.
        let at = drafts
            .last()
            .map_or(now_ms(), |(last, _)| now_ms().max(last + 1));
        drafts.push((at, text));
        self.save(&drafts);
        at
    }

    /// A draft thrown away comes back at its own moment, in its place.
    fn put_back(&self, at: i64, text: String) {
        let mut drafts = self.drafts.lock();
        if drafts.iter().any(|(a, _)| *a == at) {
            return;
        }
        let k = drafts.partition_point(|(a, _)| *a < at);
        drafts.insert(k, (at, text));
        self.save(&drafts);
    }

    fn take(&self, at: i64) -> Option<String> {
        let mut drafts = self.drafts.lock();
        let k = drafts.iter().position(|(a, _)| *a == at)?;
        let (_, text) = drafts.remove(k);
        self.save(&drafts);
        Some(text)
    }

    fn save(&self, drafts: &[(i64, String)]) {
        if drafts.is_empty() {
            self.saver.remove(self.path.clone());
        } else if let Ok(bytes) = serde_json::to_vec(drafts) {
            self.saver.put(self.path.clone(), bytes);
        }
    }
}

impl Engine {
    /// The drafts put aside, the newest first.
    pub fn stashed(&self) -> Vec<Stashed> {
        self.inner.stash.list()
    }

    /// How many drafts are put aside.
    pub fn stash_count(&self) -> usize {
        self.inner.stash.drafts.lock().len()
    }

    /// Puts a draft thrown away back where it was (the notice's Undo).
    pub fn put_back(&self, at: i64, text: String) {
        self.inner.stash.put_back(at, text);
    }

    /// Puts a draft aside; answers its moment, which takes it back.
    pub fn stash(&self, text: String) -> i64 {
        self.inner.stash.put(text)
    }

    /// Takes back the draft put aside at `at`: out of the stash, its text to the caller.
    pub fn unstash(&self, at: i64) -> Option<String> {
        self.inner.stash.take(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A draft put aside survives a restart, comes back once, and with none left there is no
    /// file; a file that does not read is set aside, never written over.
    #[test]
    fn a_draft_put_aside_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("stash.json");
        let s = Stash::load(dir.path(), Saver::inline());
        let first = s.put("brouillon du matin".into());
        let second = s.put("une autre idée".into());
        assert!(second > first, "each its own moment");

        let back = Stash::load(dir.path(), Saver::inline());
        let texts: Vec<String> = back.list().into_iter().map(|d| d.text).collect();
        assert_eq!(
            texts,
            ["une autre idée", "brouillon du matin"],
            "newest first"
        );

        assert_eq!(back.take(first).as_deref(), Some("brouillon du matin"));
        assert_eq!(back.take(first), None, "once");
        // Thrown away then brought back: in its place again, the oldest last.
        back.put_back(first, "brouillon du matin".into());
        let texts: Vec<String> = back.list().into_iter().map(|d| d.text).collect();
        assert_eq!(texts, ["une autre idée", "brouillon du matin"]);
        assert_eq!(back.take(first).as_deref(), Some("brouillon du matin"));
        assert_eq!(back.take(second).as_deref(), Some("une autre idée"));
        assert!(!file.exists(), "none left: no byte");

        let set_aside = || {
            std::fs::read_dir(dir.path())
                .unwrap()
                .filter_map(|e| e.ok())
                .filter(|e| e.file_name().to_string_lossy().ends_with(".json.bad"))
                .map(|e| std::fs::read_to_string(e.path()).unwrap())
                .collect::<Vec<_>>()
        };
        std::fs::write(&file, "not json").unwrap();
        let broken = Stash::load(dir.path(), Saver::inline());
        assert!(broken.list().is_empty());
        assert_eq!(set_aside(), ["not json"]);
        broken.put("x".into());
        // A second one that does not read: both copies kept.
        std::thread::sleep(std::time::Duration::from_millis(2));
        std::fs::write(&file, "still not json").unwrap();
        Stash::load(dir.path(), Saver::inline());
        let mut both = set_aside();
        both.sort();
        assert_eq!(both, ["not json", "still not json"]);
    }
}
