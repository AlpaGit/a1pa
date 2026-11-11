//! What the disk's maintenance did since the app started (docs/STORAGE.md §5): segments sealed
//! (their raw copy replaced), the bytes freed, what failed, with why, what each conversation
//! keeps as it is, and the search index's size and tidies. The user reads it from the palette;
//! nothing of it goes to disk.

use std::collections::BTreeMap;

use alpaa_memory::Maintenance;

use crate::Engine;

/// Passes kept in detail, the latest last.
const KEPT: usize = 20;

/// The maintenance since the app started.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CleanupReport {
    /// Passes that sealed or failed something (a pass with nothing to do is not one).
    pub passes: usize,
    pub sealed: usize,
    pub written: u64,
    pub freed: u64,
    /// Freed at the next opening (a raw copy the system kept a moment longer).
    pub later: u64,
    pub failed: usize,
    /// The latest passes: the conversation, when (ms since the epoch), what it did.
    pub latest: Vec<(String, i64, Maintenance)>,
    /// What each conversation looked at keeps as it is, after its latest pass: bytes sealed,
    /// bytes of its active segments.
    pub kept: BTreeMap<String, (u64, u64)>,
    /// The search index (docs/STORAGE.md §3.8): its bytes now, its tidies at rest since the
    /// start and the bytes they gave back.
    pub index_bytes: u64,
    pub index_tidies: u64,
    pub index_freed: u64,
}

impl CleanupReport {
    /// A pass over `conversation` at `at`.
    pub fn add(&mut self, conversation: &str, at: i64, pass: Maintenance) {
        if pass.kept_sealed + pass.kept_raw > 0 {
            self.kept
                .insert(conversation.to_string(), (pass.kept_sealed, pass.kept_raw));
        }
        if pass.sealed == 0 && pass.failed.is_empty() {
            return;
        }
        self.passes += 1;
        self.sealed += pass.sealed;
        self.written += pass.written;
        self.freed += pass.freed;
        self.later += pass.later;
        self.failed += pass.failed.len();
        self.latest.push((conversation.to_string(), at, pass));
        if self.latest.len() > KEPT {
            self.latest.remove(0);
        }
    }

    /// What the conversations looked at keep as they are: bytes sealed, bytes being written.
    pub fn kept_total(&self) -> (u64, u64) {
        self.kept
            .values()
            .fold((0, 0), |(s, r), (ks, kr)| (s + ks, r + kr))
    }

    /// The last failure's words, if any pass failed.
    pub fn last_failure(&self) -> Option<&str> {
        self.latest
            .iter()
            .rev()
            .find_map(|(_, _, p)| p.failed.last())
            .map(String::as_str)
    }
}

impl Engine {
    /// What the disk's maintenance did since the app started.
    pub fn cleanup_report(&self) -> CleanupReport {
        let mut report = self.inner.cleanup.lock().clone();
        report.index_bytes = self.inner.search.disk_bytes();
        (report.index_tidies, report.index_freed) = self.inner.search.tidied();
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passes_add_up_and_the_latest_are_kept() {
        let mut r = CleanupReport::default();
        r.add("a", 1, Maintenance::default());
        assert_eq!(r, CleanupReport::default(), "nothing done is no pass");
        // Nothing to seal, yet what is kept is told; the latest pass of each counts.
        let kept = |s, r| Maintenance {
            kept_sealed: s,
            kept_raw: r,
            ..Default::default()
        };
        r.add("k", 1, kept(100, 10));
        r.add("k", 2, kept(120, 5));
        r.add("l", 2, kept(1, 1));
        assert_eq!((r.passes, r.kept_total()), (0, (121, 6)));
        r.kept.clear();
        r.add(
            "a",
            2,
            Maintenance {
                sealed: 3,
                written: 300,
                freed: 2700,
                failed: vec![],
                ..Default::default()
            },
        );
        r.add(
            "b",
            3,
            Maintenance {
                sealed: 1,
                written: 50,
                freed: 450,
                failed: vec!["disk full".into()],
                ..Default::default()
            },
        );
        assert_eq!(
            (r.passes, r.sealed, r.written, r.freed, r.failed),
            (2, 4, 350, 3150, 1)
        );
        assert_eq!(r.last_failure(), Some("disk full"));
        for k in 0..KEPT + 3 {
            r.add(
                "c",
                10 + k as i64,
                Maintenance {
                    sealed: 1,
                    ..Default::default()
                },
            );
        }
        assert_eq!(r.latest.len(), KEPT);
        assert_eq!(r.sealed, 4 + KEPT + 3);
    }
}
