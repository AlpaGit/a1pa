//! Keys and moments the notice goes by: a key that acts once per press, and when the user's
//! git actions began.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// A key that acts once per press: held down, its repeats do nothing until it is let go (or
/// another key is pressed, or the window loses the focus, when its release may never come).
#[derive(Default)]
pub(super) struct OncePerPress {
    down: bool,
}

impl OncePerPress {
    /// The key went down (or repeats): whether it acts.
    pub(super) fn press(&mut self) -> bool {
        !std::mem::replace(&mut self.down, true)
    }

    pub(super) fn release(&mut self) {
        self.down = false;
    }
}

/// When the user's last git action began, by folder: the notice that comes once it ends loses
/// Cmd/Ctrl+Z only to what is typed after that moment.
#[derive(Default)]
pub(super) struct GitStarts {
    running: HashSet<PathBuf>,
    began: HashMap<PathBuf, Instant>,
}

impl GitStarts {
    /// The folder's repository as it is now: busy with an action of the user's, or not. An
    /// action that starts is noted; the moment stays until the next one starts.
    pub(super) fn follow(&mut self, folder: &Path, by_user: bool, now: Instant) {
        if !by_user {
            self.running.remove(folder);
        } else if self.running.insert(folder.to_path_buf()) {
            self.began.insert(folder.to_path_buf(), now);
        }
    }

    pub(super) fn began(&self, folder: &Path) -> Option<Instant> {
        self.began.get(folder).copied()
    }
}
