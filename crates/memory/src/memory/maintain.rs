//! Maintenance at rest (docs/STORAGE.md §5): full segments sealed off the lock, and what that
//! did, for the report the user can read.

use super::Memory;

/// What a maintenance pass did (docs/STORAGE.md §5): raw segments replaced by their sealed copy,
/// the bytes those copies hold and the bytes that freed (a raw copy the system kept a moment
/// longer is freed at the next opening: counted in `later`), the segments left raw because
/// sealing failed (nothing lost: they stay as they were), with why, and what the conversation
/// keeps as it is: bytes already sealed, and the raw bytes of its active segments, written to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Maintenance {
    pub sealed: usize,
    pub written: u64,
    pub freed: u64,
    pub later: u64,
    pub failed: Vec<String>,
    pub kept_sealed: u64,
    pub kept_raw: u64,
}

impl Memory {
    /// Maintenance at rest (docs/STORAGE.md §5): closes the active segments holding at least
    /// `roll` bytes and seals every full one, compressing off the lock. Says what it did: one
    /// that fails is left raw (nothing lost) and the others go on.
    pub async fn maintain(&self, roll: u64) -> std::io::Result<Maintenance> {
        let pending = {
            let mut st = self.shared().state.lock();
            st.store.roll(roll)?;
            st.store.unsealed()
        };
        let mut report = Maintenance::default();
        for (log, raw) in pending {
            let before = std::fs::metadata(&raw).map_or(0, |m| m.len());
            let done = tokio::task::spawn_blocking(move || crate::store::seal_file(&raw))
                .await
                .map_err(std::io::Error::other)?;
            let installed = done.and_then(|path| {
                let after = std::fs::metadata(&path).map_or(0, |m| m.len());
                let removed = self
                    .shared()
                    .state
                    .lock()
                    .store
                    .install_sealed(log, &path)?;
                Ok((after, removed))
            });
            match installed {
                Ok((after, true)) => {
                    report.sealed += 1;
                    report.written += after;
                    report.freed += before.saturating_sub(after);
                }
                Ok((after, false)) => {
                    report.sealed += 1;
                    report.written += after;
                    report.later += before.saturating_sub(after);
                }
                Err(e) => {
                    tracing::warn!("sealing a segment: {e}; left raw");
                    report.failed.push(e.to_string());
                }
            }
        }
        // What stays as it is: what was sealed before this pass, and the active segments.
        if let Ok(b) = self.shared().state.lock().store.disk_bytes() {
            let sealed = b.main_sealed + b.tree_sealed;
            report.kept_sealed = sealed.saturating_sub(report.written);
            report.kept_raw = b.main_raw + b.tree_raw;
        }
        Ok(report)
    }
}
