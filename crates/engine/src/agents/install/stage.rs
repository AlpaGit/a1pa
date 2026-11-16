//! Interrupted package installations own their cleanup until extraction has finished.

use std::path::{Path, PathBuf};

/// A staging directory's lifetime is the resolution attempt; failed downloads leave no archive.
pub(crate) struct Stage {
    path: PathBuf,
    /// One OS lock follows the stage into the blocking extractor: even a canceled caller's
    /// next attempt never removes work that the detached extractor still owns.
    owner: Option<std::fs::File>,
}
impl Stage {
    pub(crate) fn new(path: PathBuf) -> std::io::Result<Self> {
        std::fs::create_dir_all(&path)?;
        let owner = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(path.join("owner"))?;
        owner.lock()?;
        Ok(Self {
            path,
            owner: Some(owner),
        })
    }

    pub(crate) fn sweep(parent: &Path) {
        let Ok(entries) = std::fs::read_dir(parent) else {
            return;
        };
        for entry in entries.flatten() {
            if !entry.file_name().to_string_lossy().starts_with("get-")
                || !entry
                    .file_type()
                    .is_ok_and(|kind| kind.is_dir() && !kind.is_symlink())
            {
                continue;
            }
            // Allocated once an abandoned attempt: only private stages with our owner marker,
            // or an empty directory cut before its creation, are candidates for cleanup.
            let at = entry.path();
            match std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(at.join("owner"))
            {
                Ok(owner) if owner.try_lock().is_ok() => {
                    drop(owner);
                    if let Err(error) = std::fs::remove_dir_all(at) {
                        tracing::warn!("Package staging cleanup failed: {error}");
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    let _ = std::fs::remove_dir(at);
                }
                _ => {}
            }
        }
    }

    pub(crate) fn clean(&mut self) {
        if !self.path.as_os_str().is_empty() {
            drop(self.owner.take());
            if let Err(error) = std::fs::remove_dir_all(&self.path) {
                tracing::warn!("Package staging cleanup failed: {error}");
            }
            self.path.clear();
        }
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        self.clean();
    }
}
