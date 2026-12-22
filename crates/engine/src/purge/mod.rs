//! Conversations deleted for good, and the room they free (docs/STORAGE.md §8, "Corbeille et
//! suppression définitive"): until then nothing ever left the disk (the trash kept everything).
//!
//! - `due`: what goes now, by the user's settings: a conversation settled for
//!   `Config::trash_settled_days` goes to the trash, one in the trash for `TRASH_DAYS` goes for
//!   good. Pure: the metas and the moment come in.
//! - `erase`: a conversation deleted for good: its folder (journal, index, sub-agents' threads),
//!   its place in the list, then its agent's session in its account's folder (`SessionEraser`).
//! - `sweep`: the files of the store nothing names any more go, a day after they were last kept,
//!   after each pass that deleted a conversation, and at the first pass after the start.
//! - `orphans`: agy's and Codex's sessions no conversation names, in the account folders a1pa
//!   keeps, go a day after they were last touched.
//! - `measure`: what takes the room on the disk, by kind, read only.
//! - `pasts`: a conversation deleted for good whose journal a branch still reads keeps it, until
//!   no branch reads it.
//!
//! The upkeep runs on its own once the app gives the session eraser (`Engine::erase_sessions`):
//! a few minutes after the start, then every few hours, off the interfaces' threads. It never
//! asks the user anything (AGENTS.md §3); what it moves to the trash comes back from there.

mod due;
mod erase;
pub mod measure;
mod orphans;
mod pasts;
mod sweep;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use alpaa_core::BoxFuture;

use crate::config::{ConnectorConfig, Paths};
use crate::{Engine, Inner};

pub use measure::{DiskUse, Kind as DiskKind};

/// How long a conversation stays in the trash before it is deleted for good.
pub const TRASH_DAYS: u32 = 30;
/// A one-time order in the data folder (an empty file): at the next start, every settled
/// conversation is deleted for good, then the file goes (`Engine::erase_sessions`). The user's
/// answer of 2026-12-17 for the settled conversations of before this upkeep existed.
pub const DELETE_SETTLED: &str = "delete-settled";
/// The upkeep's first pass after the start (the start's own work done first), and how often it
/// comes again while a1pa runs.
const FIRST: Duration = Duration::from_secs(3 * 60);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const DAY_MS: i64 = 86_400_000;

/// Erases sessions of an account (its agent's own history) from where its CLI keeps them, as
/// `Erase` says; the app passes `connect::session_eraser()` (tests pass fakes). How many went.
pub type SessionEraser = Arc<
    dyn Fn(&ConnectorConfig, &Paths, Erase) -> BoxFuture<'static, Result<usize, String>>
        + Send
        + Sync,
>;

/// What the session eraser erases in an account.
pub enum Erase {
    /// These sessions, of conversations deleted for good.
    Sessions(Vec<String>),
    /// The sessions a1pa made that no conversation names (`named`: every conversation's, those
    /// in the trash included), untouched since `before`: an account folder's that a1pa keeps
    /// itself. Only Codex's are erased so (agy's are, by `orphans`; Claude Code's share the
    /// user's own folder, where nothing tells a1pa's apart).
    Unnamed {
        named: Arc<HashSet<String>>,
        before: SystemTime,
        /// Whether a1pa is leaving: work that takes a while (the free pages of Codex's
        /// databases given back) stops between two steps.
        leaving: Leaving,
    },
}

/// Whether the engine is leaving, asked from any thread.
pub type Leaving = Arc<dyn Fn() -> bool + Send + Sync>;

/// The eraser once given, whether a pass runs (one at a time), and whether a collection of the
/// store's files finished since the start.
#[derive(Default)]
pub(crate) struct Purge {
    eraser: std::sync::OnceLock<SessionEraser>,
    running: AtomicBool,
    swept: AtomicBool,
}

/// What a pass did: for the log, and the tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Done {
    /// Conversations moved to the trash (settled long enough).
    pub trashed: usize,
    /// Conversations deleted for good.
    pub deleted: usize,
    /// Agents' sessions erased.
    pub sessions: usize,
    /// Files of the store taken away, and their bytes.
    pub files: usize,
    pub file_bytes: u64,
    /// Agents' sessions no conversation named, erased (agy's and Codex's), and the bytes of
    /// agy's (`orphans`; Codex's go back with its databases' free pages, logged by
    /// `CodexCli::reclaim_space`).
    pub orphans: usize,
    pub orphan_bytes: u64,
}

impl Engine {
    /// From now on, erases the agents' sessions of conversations deleted for good with `eraser`
    /// (the app passes `connect::session_eraser()` once its window shows), and runs the upkeep
    /// on its own: settled conversations to the trash, the trash emptied of what waited
    /// `TRASH_DAYS`, the files nothing names. Given again, it changes nothing.
    pub fn erase_sessions(&self, eraser: SessionEraser) {
        if self.inner.purge.eraser.set(eraser).is_err() {
            return;
        }
        // A one-time order left in the data folder: carried out now, then taken away.
        // Shared with its task.
        let inner = Arc::clone(&self.inner);
        self.inner.rt.spawn(async move {
            let order = inner.paths.data.join(DELETE_SETTLED);
            let ordered = {
                // Owned: the path goes to the blocking task.
                let order = order.clone();
                tokio::task::spawn_blocking(move || order.exists())
                    .await
                    .unwrap_or(false)
            };
            if ordered {
                let done = delete_settled(&inner).await;
                tracing::info!("settled conversations deleted for good, as ordered: {done:?}");
                if let Err(e) = std::fs::remove_file(&order) {
                    tracing::warn!("{}: stays: {e}", order.display());
                }
            }
        });
        // Shared with the upkeep's task, which stops once the engine is gone.
        let weak = Arc::downgrade(&self.inner);
        self.inner.rt.spawn(async move {
            tokio::time::sleep(FIRST).await;
            loop {
                let Some(inner) = weak.upgrade() else {
                    return;
                };
                if inner.leaving() {
                    return;
                }
                let done = upkeep(&inner, crate::conversations::now_ms()).await;
                if done != Done::default() {
                    tracing::info!("upkeep of the trash: {done:?}");
                }
                drop(inner);
                tokio::time::sleep(EVERY).await;
            }
        });
    }

    /// Every settled conversation deleted for good now, without waiting in the trash (what
    /// `DELETE_SETTLED` orders at a start), but those at work or waiting for the user. What it
    /// did, once done.
    pub async fn delete_settled(&self) -> Done {
        delete_settled(&self.inner).await
    }

    /// One pass of the upkeep now, at `now` (ms since the epoch): what the timer does (tests).
    pub async fn upkeep_at(&self, now: i64) -> Done {
        upkeep(&self.inner, now).await
    }

    /// Conversations `ids` deleted for good now, those still in the trash ("Empty trash": the
    /// window calls it once its notice's Undo has passed, with what the trash held at the
    /// click). Off the caller's thread.
    pub fn empty_trash(&self, ids: Vec<String>) {
        // Shared with the task.
        let inner = Arc::clone(&self.inner);
        self.inner.rt.spawn(async move {
            let done = delete(&inner, &ids).await;
            tracing::info!("trash emptied: {done:?}");
        });
    }

    /// Every conversation among the settled ones to the trash now (the palette's "Move settled
    /// conversations to the trash"), as `trash` moves one, but those at work or waiting for the
    /// user. The ids moved, for the notice's Undo (`restore` each).
    pub fn trash_settled(&self) -> Vec<String> {
        let now = crate::conversations::now_ms();
        let ids = due::settled_now(&self.inner, now);
        ids.into_iter().filter(|id| self.trash(id)).collect()
    }
}

/// The settled families to the trash (so that everything they do stops, as for any trash),
/// then, with the conversations they started that went with them, deleted for good.
async fn delete_settled(inner: &Arc<Inner>) -> Done {
    // A pass at work (emptying the trash) ends first: one at a time.
    while inner.purge.running.load(Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let ids = due::settled_now(inner, crate::conversations::now_ms());
    // Allocated: every conversation that goes, the settled ones and what went with them.
    let mut all = Vec::with_capacity(ids.len());
    for id in ids {
        if !inner.trash_set(&id, None) {
            continue;
        }
        let at = inner.convs.lock().get(&id).and_then(|m| m.trashed);
        let with = inner.descendants(&id);
        {
            let convs = inner.convs.lock();
            all.extend(
                with.into_iter()
                    .filter(|c| convs.get(c).is_some_and(|m| m.trashed == at)),
            );
        }
        all.push(id);
    }
    let mut done = delete(inner, &all).await;
    done.trashed = 0;
    done
}

/// One pass: settled conversations to the trash, the trash's oldest deleted for good, the files
/// nothing names, then the agents' sessions no conversation names. Never two at once.
async fn upkeep(inner: &Arc<Inner>, now: i64) -> Done {
    if inner.purge.running.swap(true, Ordering::AcqRel) {
        return Done::default();
    }
    let days = inner.config.read().trash_settled_days();
    let mut done = Done::default();
    if days > 0 {
        for id in due::settled_for(inner, days, now) {
            done.trashed += usize::from(inner.trash_set(&id, None));
        }
    }
    let old = due::trashed_before(inner, now - i64::from(TRASH_DAYS) * DAY_MS);
    inner.purge.running.store(false, Ordering::Release);
    let gone = delete(inner, &old).await;
    done.deleted = gone.deleted;
    done.sessions = gone.sessions;
    done.files = gone.files;
    done.file_bytes = gone.file_bytes;
    // No collection finished since the start (none ran, or one stopped): this pass makes one,
    // nothing deleted or not, so that what an earlier run deleted, or a run cut short before
    // its collection, does not wait for the next deletion.
    if gone.deleted == 0
        && !inner.purge.swept.load(Ordering::Acquire)
        && !inner.purge.running.swap(true, Ordering::AcqRel)
    {
        if let Some(swept) = collect(inner).await {
            done.files = swept.files;
            done.file_bytes = swept.bytes;
        }
        inner.purge.running.store(false, Ordering::Release);
    }
    // Shared with the blocking task.
    let held = Arc::clone(inner);
    let found = tokio::task::spawn_blocking(move || {
        let now = SystemTime::now();
        (orphans::google(&held, now), orphans::codex_accounts(&held))
    })
    .await;
    if let Ok((erased, codex)) = found {
        done.orphans = erased.sessions + unnamed_sessions(inner, codex).await;
        done.orphan_bytes = erased.bytes;
    }
    done
}

/// Deletes conversations `ids` for good (those still in the trash and at rest), erases their
/// agents' sessions, then takes away the files nothing names any more.
async fn delete(inner: &Arc<Inner>, ids: &[String]) -> Done {
    if inner.purge.running.swap(true, Ordering::AcqRel) {
        return Done::default();
    }
    // Shared with the blocking task.
    let held = Arc::clone(inner);
    // Owned: the ids go to the blocking task.
    let ids = ids.to_vec();
    let gone = tokio::task::spawn_blocking(move || held.delete_for_good(&ids))
        .await
        .unwrap_or_default();
    let mut done = Done {
        deleted: gone.deleted,
        ..Done::default()
    };
    done.sessions = erase_sessions(inner, gone.sessions).await;
    // The collection reads every journal (seconds over gigabytes): once something went (and
    // once after the start, `upkeep`).
    if done.deleted > 0
        && let Some(swept) = collect(inner).await
    {
        done.files = swept.files;
        done.file_bytes = swept.bytes;
    }
    inner.purge.running.store(false, Ordering::Release);
    done
}

/// One collection of the store's files nothing names, off the runtime's threads; the caller
/// holds the pass. None: it stopped (said in the log), nothing taken away.
async fn collect(inner: &Arc<Inner>) -> Option<sweep::Swept> {
    // Shared with the blocking task.
    let held = Arc::clone(inner);
    let swept = tokio::task::spawn_blocking(move || {
        // What waits to be written lands first, and the metas are read as RAM holds them too:
        // a file a change names before its meta reaches the disk stays.
        held.saver.flush();
        // Allocated: every meta as JSON, once per collection (a few megabytes at most).
        let mut ram = Vec::new();
        for m in held.convs.lock().iter() {
            if serde_json::to_writer(&mut ram, m).is_ok() {
                ram.push(b'\n');
            }
        }
        sweep::sweep(&held.paths.data, SystemTime::now(), &ram)
    })
    .await;
    match swept {
        Ok(Ok(swept)) => {
            inner.purge.swept.store(true, Ordering::Release);
            Some(swept)
        }
        Ok(Err(e)) => {
            tracing::warn!("files of the store stay for now: {e}");
            None
        }
        Err(e) => {
            tracing::warn!("files of the store stay for now: the collection stopped: {e}");
            None
        }
    }
}

/// The sessions `by` connector erased by the eraser the app gave (none: they stay, said in the
/// log). How many went.
async fn erase_sessions(inner: &Arc<Inner>, by: HashMap<String, Vec<String>>) -> usize {
    if by.is_empty() {
        return 0;
    }
    let Some(eraser) = inner.purge.eraser.get() else {
        tracing::info!("sessions of conversations deleted for good stay: no eraser given");
        return 0;
    };
    let mut gone = 0;
    for (connector, ids) in by {
        // Cloned: the connector's settings outlive the settings' lock (a few per pass).
        let Some(config) = inner.config.read().connector(&connector).cloned() else {
            tracing::info!(
                "{} sessions of connector {connector} stay: it is not in the settings",
                ids.len()
            );
            continue;
        };
        match eraser(&config, &inner.paths, Erase::Sessions(ids)).await {
            Ok(n) => gone += n,
            Err(e) => tracing::warn!("connector {connector}: its sessions stay: {e}"),
        }
    }
    gone
}

/// The sessions a1pa made in `accounts` (ChatGPT account folders a1pa keeps) that no
/// conversation names, untouched for `sweep::GRACE`, erased by the eraser the app gave. How
/// many went.
async fn unnamed_sessions(inner: &Arc<Inner>, accounts: Vec<ConnectorConfig>) -> usize {
    let Some(eraser) = inner.purge.eraser.get() else {
        return 0;
    };
    if accounts.is_empty() {
        return 0;
    }
    let Some(before) = SystemTime::now().checked_sub(sweep::GRACE) else {
        return 0;
    };
    // Shared by the accounts' erasers; owned: the ids outlive the list's lock (a few thousand,
    // once a pass).
    let named: Arc<HashSet<String>> = Arc::new(
        inner
            .convs
            .lock()
            .iter()
            .filter_map(|m| m.sessions.session.as_ref())
            .map(|s| s.id.clone())
            .collect(),
    );
    // Weak: the pass holds the engine; the check never keeps it alive.
    let weak = Arc::downgrade(inner);
    // Shared by the accounts' erasers, once a pass.
    let leaving: Leaving = Arc::new(move || weak.upgrade().is_none_or(|i| i.leaving()));
    let mut gone = 0;
    for config in &accounts {
        let named = Arc::clone(&named);
        let leaving = Arc::clone(&leaving);
        let erase = Erase::Unnamed {
            named,
            before,
            leaving,
        };
        match eraser(config, &inner.paths, erase).await {
            Ok(n) => gone += n,
            Err(e) => tracing::warn!(
                "connector {}: its sessions no conversation names stay: {e}",
                config.id
            ),
        }
    }
    gone
}

#[cfg(test)]
mod tests;
