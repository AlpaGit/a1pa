//! The forge as the git panel asks it: off the UI thread, each answer back as `EngineEvent::Git`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio_util::sync::CancellationToken;

use super::ForgeError;
use crate::commit_msg::Draft;
use crate::git::GitUpdate;
use crate::{Engine, EngineEvent, Inner};

/// The number of each look at a pull request: a later look's answer wins over an earlier one's.
static LOOKS: AtomicU64 = AtomicU64::new(1);

impl Inner {
    /// The pull request of `folder`'s branch, told as `GitUpdate::Pr`; a working copy's is
    /// noted (`copies`: its merge may tidy it).
    async fn look_pr(self: &Arc<Self>, folder: &Path) {
        let at = LOOKS.fetch_add(1, Ordering::Relaxed);
        let (branch, look) = super::look(folder).await;
        if let super::PrLook::Pr(_, pr) = &look
            && let Some(root) = alpaa_git::top_of(folder).await
        {
            self.copy_pr_seen(&root, pr.number, pr.state).await;
        }
        self.tell_git(folder, GitUpdate::Pr { at, branch, look });
    }

    fn tell_git(&self, folder: &Path, update: GitUpdate) {
        let _ = self.events.send(EngineEvent::Git {
            // Owned: the event names its folder.
            folder: folder.to_path_buf(),
            update,
        });
    }
}

impl Engine {
    /// Looks at the pull request of `folder`'s branch (its forge's CLI goes to the network):
    /// the answer comes as `GitUpdate::Pr`.
    pub fn forge_look(&self, folder: PathBuf) {
        // Shared with the task that asks.
        let inner = Arc::clone(&self.inner);
        self.inner
            .rt
            .spawn(async move { inner.look_pr(&folder).await });
    }

    /// Writes the pull request of `folder`'s branch (its title, then its description); it
    /// streams as `GitUpdate::PrMessage`, each update with the number this answers.
    pub fn write_pr(&self, folder: PathBuf, conversation: Option<String>) -> u64 {
        let stop = CancellationToken::new();
        // Shared: the locks keep a handle to stop it, the task waits on the other.
        let at = self.inner.git.start_pr(&folder, stop.clone());
        // Shared with the task that writes it.
        let inner = Arc::clone(&self.inner);
        self.inner.rt.spawn(async move {
            let send = |d: Draft| inner.tell_git(&folder, GitUpdate::PrMessage(at, d));
            let end = tokio::select! {
                d = super::write::write(&inner, &folder, conversation.as_deref(), &send) => d,
                _ = stop.cancelled() => Draft::Stopped,
            };
            send(end);
            inner.git.end_pr(&folder, at);
        });
        at
    }

    /// Stops the pull request being written for `folder`; what streamed stays in its field.
    pub fn stop_pr_message(&self, folder: &Path) {
        self.inner.git.stop_pr(folder);
    }

    /// Makes the pull request of `folder`'s branch from `text` (its first line the title): its
    /// look comes as `GitUpdate::Pr` (what the forge says of it once made), then its outcome as
    /// `GitUpdate::PrCreated`.
    pub fn create_pr(&self, folder: PathBuf, text: String) {
        // Shared with the task that makes it.
        let inner = Arc::clone(&self.inner);
        self.inner.rt.spawn(async move {
            let (title, body) = super::write::split(&text);
            let made = match title {
                "" => Err(ForgeError::NoTitle),
                title => super::create(&folder, title, body).await,
            };
            let made = made.map(|(kind, branch, pr)| {
                let at = LOOKS.fetch_add(1, Ordering::Relaxed);
                let look = super::PrLook::Pr(kind, pr);
                let branch = Some(branch);
                inner.tell_git(&folder, GitUpdate::Pr { at, branch, look });
            });
            inner.tell_git(&folder, GitUpdate::PrCreated(made));
        });
    }

    /// Issue or pull request `number` of `folder`'s forge, as a file joins a message: its name
    /// and its text.
    pub async fn forge_item(
        &self,
        folder: PathBuf,
        number: u64,
    ) -> Result<(String, String), ForgeError> {
        // Its own task on the engine's runtime: the CLI runs there.
        let task = self.inner.rt.spawn(async move {
            let (kind, item) = super::item(&folder, number).await?;
            Ok(super::said::joined(kind, &item))
        });
        // A task that panicked says so in its own words (never an empty line).
        task.await
            .unwrap_or_else(|e| Err(ForgeError::Failed(e.to_string())))
    }
}
