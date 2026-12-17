//! The files of a data folder that more than one a1pa process may write: a conversation's meta,
//! the settings, the usage. One engine runs per data folder (`host`), but two may meet on the
//! same files for a moment: a crash, a handover, a run that could not take the folder's lock.
//! Then nothing one wrote is lost by the other: every write merges what was written since this
//! process last knew the file (`sync`), and opening a conversation reads its meta again first.
//!
//! A conversation another process holds (its memory's lock, docs/MEMORY.md §2.4) is "elsewhere":
//! opening it waits a moment for a lock held only for a read, then says so calmly
//! (`Failure::elsewhere`), never as an error; a message sent to it waits in its queue, on disk.

use std::collections::HashSet;
use std::sync::Arc;

use alpaa_memory::store::StoreError;
use parking_lot::Mutex;

use crate::config::Config;
use crate::conversations::Meta;
use crate::saver::Merge;
use crate::sync::{ConfigWrite, MetaWrite, UsageWrite};
use crate::{Failure, FailureKind, Inner};

/// What this process knows of the files it shares.
pub(crate) struct Shared {
    /// Conversations another process holds, as of the last try to open them.
    elsewhere: Mutex<HashSet<String>>,
    /// Those of them tried again on their own, for the messages queued in them.
    retried: Mutex<HashSet<String>>,
    /// How the settings and the usage are written, merged (set once the engine stands).
    writers: std::sync::OnceLock<(Arc<dyn Merge>, Arc<dyn Merge>)>,
}

impl Shared {
    pub(crate) fn new() -> Shared {
        Shared {
            elsewhere: Mutex::new(HashSet::new()),
            retried: Mutex::new(HashSet::new()),
            writers: std::sync::OnceLock::new(),
        }
    }

    pub(crate) fn is_elsewhere(&self, id: &str) -> bool {
        self.elsewhere.lock().contains(id)
    }

    pub(crate) fn set_elsewhere(&self, id: &str, held: bool) {
        let mut set = self.elsewhere.lock();
        if held {
            set.insert(id.to_string());
        } else {
            set.remove(id);
        }
    }
}

impl Failure {
    /// The conversation is open in another a1pa process: it opens here once that one lets it go.
    pub fn elsewhere(&self) -> bool {
        self.kind == FailureKind::Disk && self.text == StoreError::Locked.to_string()
    }
}

/// How often a conversation held elsewhere, with messages queued in it, is tried again
/// (shorter under test).
const FREE_AGAIN: std::time::Duration = if cfg!(test) {
    std::time::Duration::from_millis(100)
} else {
    std::time::Duration::from_secs(3)
};

impl Inner {
    /// A message waits in a conversation another process holds: it is tried again on its own
    /// until it opens here (opening sends its queue) or nothing waits in it any more. So the
    /// queue goes without anyone showing the conversation meanwhile.
    pub(crate) fn open_when_free(self: &Arc<Self>, id: &str) {
        if !self.shared.retried.lock().insert(id.to_string()) {
            return;
        }
        let (inner, id) = (self.clone(), id.to_string());
        self.rt.spawn(async move {
            loop {
                tokio::time::sleep(FREE_AGAIN).await;
                let queued = inner
                    .convs
                    .lock()
                    .get(&id)
                    .is_some_and(|m| !m.queue.is_empty());
                if !queued || inner.leaving() || inner.chat(&id).await.is_some() {
                    break;
                }
            }
            inner.shared.retried.lock().remove(&id);
        });
    }

    /// From now on, the files another process may write too are written merged: the metas, the
    /// settings, the usage. The saver knows the settings and the usage as they were read at the
    /// start (`Config::load_known`, `UsageBook::load_known`).
    pub(crate) fn share_files(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        self.saver.share_lock(self.paths.data.join("write.lock"));
        self.convs.lock().set_writer(Arc::new(MetaWrite {
            inner: weak.clone(),
        }));
        let config: Arc<dyn Merge> = Arc::new(ConfigWrite {
            inner: weak.clone(),
        });
        let usage: Arc<dyn Merge> = Arc::new(UsageWrite { inner: weak });
        let _ = self.shared.writers.set((config, usage));
        // The settings or the usage there, but not read at the start: what RAM holds is written
        // merged, tried until the file reads, and what it holds comes in (`Merge::written`),
        // never the defaults over it. Nothing to wait for by hand.
        if !self.saver.knows(&self.paths.config) && self.paths.config.exists() {
            self.save_config(&self.config.read());
        }
        // Allocated: the usage file's path, once.
        let usage_file = self.paths.usage();
        if !self.saver.knows(&usage_file) && usage_file.exists() {
            self.save_usage();
        }
        // The search index a terminal kept of its own when it ran an engine beside the window's:
        // one engine per folder now, so one index; that one goes (derived, never read again).
        let old = self.paths.data.join("terminal");
        self.rt.spawn_blocking(move || {
            if old.is_dir()
                && let Err(e) = std::fs::remove_dir_all(&old)
            {
                tracing::debug!("an old terminal index stays: {e}");
            }
        });
    }

    /// The settings to their file, merged with what another process wrote there.
    pub(crate) fn save_config(&self, c: &Config) {
        let Some(bytes) = c.to_bytes() else {
            return;
        };
        let path = self.paths.config.clone();
        match self.shared.writers.get() {
            // No base of its own: the saver knows the file as it was read at the start
            // (`Config::load_known`), then as it wrote it; one not read then stands on nothing.
            Some((writer, _)) => self
                .saver
                .put_shared(path, Vec::new(), bytes, writer.clone()),
            None => self.saver.put(path, bytes),
        }
    }

    /// The usage to its file, merged with what another process counted there.
    pub(crate) fn save_usage(&self) {
        // Queued under the lock: never after a write from a newer RAM (`Merge::written`).
        let usage = self.usage.lock();
        let Some(bytes) = usage.to_bytes() else {
            return;
        };
        // Owned: the saver keeps the path with the bytes it writes later.
        let path = usage.path().to_path_buf();
        match self.shared.writers.get() {
            // No base of its own, as the settings' (`save_config`).
            Some((_, writer)) => self
                .saver
                .put_shared(path, Vec::new(), bytes, writer.clone()),
            None => self.saver.put(path, bytes),
        }
    }

    /// A conversation just opened here: its meta read again first, as the previous owner left
    /// it, and merged with this process's copy (its draft lines to the composer, its queue
    /// kept), so that nothing another process wrote is lost or sent twice. Reuses the caller's
    /// open permit and releases it immediately after the blocking disk read completes.
    pub(crate) async fn reread_meta_with_permit(
        self: &Arc<Self>,
        id: &str,
        permit: Option<tokio::sync::OwnedSemaphorePermit>,
    ) {
        self.reread_meta_then_with_permit(id, permit, || {}).await;
    }

    /// `reread_meta`, with `between` run after the read and before it is taken in (tests).
    ///
    /// The read and the merge happen with this process's writes held: a write of its own landing
    /// between them would make the read older than the base, and the merge would take the read's
    /// stale fields for the other process's changes (a new conversation's title briefly gone).
    #[cfg(test)]
    pub(crate) async fn reread_meta_then(
        self: &Arc<Self>,
        id: &str,
        between: impl FnOnce() + Send + 'static,
    ) {
        let permit = Arc::clone(&self.open_permits).acquire_owned().await.ok();
        self.reread_meta_then_with_permit(id, permit, between).await;
    }

    async fn reread_meta_then_with_permit(
        self: &Arc<Self>,
        id: &str,
        permit: Option<tokio::sync::OwnedSemaphorePermit>,
        between: impl FnOnce() + Send + 'static,
    ) {
        let path = self.paths.conversations().join(id).join("meta.json");
        // Shared with the blocking read task; the owned permit moves into the closure
        // (cancellation-safe) and drops as soon as the disk read finishes (before emitting).
        let inner = Arc::clone(self);
        let merged = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let _writes = inner.saver.hold();
            let bytes = std::fs::read(&path).ok()?;
            let disk = serde_json::from_slice::<Meta>(&bytes).ok();
            between();
            let disk = disk?;
            // Taken in below: the next write of this meta merges from it.
            inner.saver.knew(path, bytes);
            inner.convs.lock().adopt(disk)
        })
        .await;
        if let Ok(Some(m)) = merged {
            if !m.extra.is_empty() {
                self.draft_back(id, m.extra);
            }
            self.emit_conversations();
        }
    }
}

#[cfg(test)]
mod tests;
