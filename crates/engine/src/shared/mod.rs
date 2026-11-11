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
use crate::sync::{ConfigWrite, MetaWrite, UsageMap, UsageWrite};
use crate::{Failure, FailureKind, Inner};

/// What this process knows of the files it shares.
pub(crate) struct Shared {
    /// Conversations another process holds, as of the last try to open them.
    elsewhere: Mutex<HashSet<String>>,
    /// Those of them tried again on their own, for the messages queued in them.
    retried: Mutex<HashSet<String>>,
    /// The settings and the usage as this process last knew them on disk.
    pub config_base: Mutex<Option<Config>>,
    pub usage_base: Mutex<Option<UsageMap>>,
    /// How the settings and the usage are written, merged (set once the engine stands).
    writers: std::sync::OnceLock<(Arc<dyn Merge>, Arc<dyn Merge>)>,
}

impl Shared {
    pub(crate) fn new() -> Shared {
        Shared {
            elsewhere: Mutex::new(HashSet::new()),
            retried: Mutex::new(HashSet::new()),
            config_base: Mutex::new(None),
            usage_base: Mutex::new(None),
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
    /// settings, the usage; and what is on disk now is what this process knows of them.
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
        *self.shared.config_base.lock() = Config::read(&self.paths.config);
        *self.shared.usage_base.lock() = std::fs::read(self.paths.usage())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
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
            Some((writer, _)) => {
                let base = self
                    .shared
                    .config_base
                    .lock()
                    .as_ref()
                    .and_then(Config::to_bytes)
                    .unwrap_or_default();
                self.saver.put_shared(path, base, bytes, writer.clone());
            }
            None => self.saver.put(path, bytes),
        }
    }

    /// The usage to its file, merged with what another process counted there.
    pub(crate) fn save_usage(&self) {
        let (path, bytes) = {
            let usage = self.usage.lock();
            (usage.path().to_path_buf(), usage.to_bytes())
        };
        let Some(bytes) = bytes else {
            return;
        };
        match self.shared.writers.get() {
            Some((_, writer)) => {
                let base = self
                    .shared
                    .usage_base
                    .lock()
                    .as_ref()
                    .and_then(|b| serde_json::to_vec(b).ok())
                    .unwrap_or_default();
                self.saver.put_shared(path, base, bytes, writer.clone());
            }
            None => self.saver.put(path, bytes),
        }
    }

    /// A conversation just opened here: its meta read again first, as the previous owner left
    /// it, and merged with this process's copy (its draft lines to the composer, its queue
    /// kept), so that nothing another process wrote is lost or sent twice.
    pub(crate) async fn reread_meta(self: &Arc<Self>, id: &str) {
        self.reread_meta_then(id, || {}).await;
    }

    /// `reread_meta`, with `between` run after the read and before it is taken in (tests).
    ///
    /// The read and the merge happen with this process's writes held: a write of its own landing
    /// between them would make the read older than the base, and the merge would take the read's
    /// stale fields for the other process's changes (a new conversation's title briefly gone).
    pub(crate) async fn reread_meta_then(
        self: &Arc<Self>,
        id: &str,
        between: impl FnOnce() + Send + 'static,
    ) {
        let path = self.paths.conversations().join(id).join("meta.json");
        let inner = self.clone();
        let merged = tokio::task::spawn_blocking(move || {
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
