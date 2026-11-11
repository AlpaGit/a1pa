//! Conversations pinned at the top of the list, the latest pinned first, out of the groups by day;
//! unpinned, a conversation goes back among them. A pin is the moment it was set, in the
//! conversation's `meta.json` (`Meta::pinned`): a few bytes, none unpinned. Snoozed until a time,
//! or settled by hand, the same way (`Meta::snoozed`, `Meta::settled`): nothing written at rest.

use crate::Engine;
use crate::conversations::now_ms;

/// Whether a family whose latest conversation was active at `updated` goes in the list's folded
/// section at `now` (ms since the epoch), in every interface: unpinned (`pinned`, its root's
/// pin), and inactive for more than `days` (0: never; `Config::put_away_days`).
pub fn put_away(updated: i64, pinned: Option<i64>, days: u32, now: i64) -> bool {
    pinned.is_none() && days > 0 && updated < now - i64::from(days) * 86_400_000
}

impl Engine {
    /// Pins conversation `id` (now), or unpins it.
    pub fn pin(&self, id: &str, pinned: bool) {
        self.set_pinned(id, pinned.then(now_ms));
    }

    /// Sets when `id` was pinned (None: not pinned): the notice's Undo puts back the moment a
    /// conversation had, its place among the pinned with it.
    pub fn set_pinned(&self, id: &str, at: Option<i64>) {
        self.inner.convs.lock().update(id, |m| m.pinned = at);
        self.inner.emit_conversations();
    }

    /// Snoozes conversation `id` until `until` (ms since the epoch), or wakes it (None). It keeps
    /// working meanwhile, and comes back early when it waits for the user (`sections`).
    pub fn set_snoozed(&self, id: &str, until: Option<i64>) {
        self.inner.convs.lock().update(id, |m| m.snoozed = until);
        self.inner.emit_conversations();
    }

    /// Settles conversation `id` (its work is done), or brings it back: settled for its
    /// inactivity too, it stays back for the inactive delay from now.
    pub fn set_settled(&self, id: &str, settled: bool) {
        self.inner.convs.lock().update(id, |m| {
            m.settled = settled;
            m.back = (!settled).then(now_ms);
        });
        self.inner.emit_conversations();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::config::Paths;
    use crate::{Engine, Options};

    /// A pin is kept across a restart, unpinning leaves no byte of it.
    #[test]
    fn a_pin_survives_a_restart_and_unpinning_leaves_nothing() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let start = || {
            Engine::start_on(
                rt.handle().clone(),
                Options {
                    paths: Paths::in_dir(dir.path()),
                    factory: Arc::new(|_, _| None),
                    pricer: Arc::new(|_, _| 0),
                    features: Default::default(),
                },
            )
            .0
        };
        let e = start();
        let id = e.create().id;
        e.pin(&id, true);
        let pinned = |e: &Engine| {
            e.conversations()
                .into_iter()
                .find(|m| m.id == id)
                .unwrap()
                .pinned
        };
        assert!(pinned(&e).is_some());
        e.shutdown();
        drop(e);
        let e = start();
        assert!(pinned(&e).is_some(), "kept across a restart");
        e.pin(&id, false);
        assert_eq!(pinned(&e), None);
        // Snoozed (until tomorrow: a time past wakes at once) and settled the same way, and
        // nothing of either left once undone.
        let until = crate::conversations::now_ms() + 86_400_000;
        e.set_snoozed(&id, Some(until));
        e.set_settled(&id, true);
        let meta = |e: &Engine| e.conversations().into_iter().find(|m| m.id == id).unwrap();
        assert_eq!((meta(&e).snoozed, meta(&e).settled), (Some(until), true));
        e.set_snoozed(&id, None);
        e.set_settled(&id, false);
        e.shutdown();
        drop(e);
        let meta = std::fs::read_to_string(
            dir.path()
                .join("data")
                .join("conversations")
                .join(&id)
                .join("meta.json"),
        )
        .unwrap();
        assert!(!meta.contains("pinned"), "{meta}");
        assert!(
            !meta.contains("snoozed") && !meta.contains("settled"),
            "{meta}"
        );
    }
}
