//! Where a sync's push goes and how it is made: by the user's own push setup, else to the
//! remote's branch of the same name; git's words for a refusal read for what they say.

use std::path::Path;

use super::{Settings, tip};
use crate::hooks::{How, traced};
use crate::live::Live;
use crate::run::Mode;
use crate::stop::Halt;
use crate::{GitError, HOOKS};

/// A failure of the network's (a fetch, a push that never reached the remote's answer): only a
/// delay. Git's words for a refusal of the remote's (`! [rejected]`, `! [remote rejected]`)
/// stay git's.
pub(super) fn offline(e: GitError) -> GitError {
    match e {
        GitError::Failed(words) if !words.lines().any(|l| l.trim_start().starts_with("! [")) => {
            GitError::Offline(words)
        }
        // Owned: the error said in words.
        GitError::Timeout => GitError::Offline(e.to_string()),
        e => e,
    }
}

/// Where a push of the branch goes: the remote and what is pushed there, by the user's own push
/// setup (`own`: a remote of its own to push to, refspecs of the remote's, which say where the
/// branch alone goes), else to the remote's branch of the same name; where that branch shows once
/// fetched, and where it was before (None: the remote has none, or unread).
pub(super) struct Destination {
    pub(super) remote: String,
    pub(super) refspec: String,
    pub(super) own: bool,
    pub(super) tracking: String,
    pub(super) was: Option<String>,
}

impl Destination {
    pub(super) async fn of(root: &Path, name: &str, set: &Settings, remote: &str) -> Destination {
        let own = set.push_own || set.push_spec;
        // The user's own remote to push to, else the one it follows.
        let to = match own {
            true => set
                .push_remote
                .as_deref()
                .or(set.push_default.as_deref())
                .unwrap_or(remote),
            false => remote,
        };
        // Allocated: the refspec and where the remote's branch shows, once a push. The branch
        // alone, whatever `push.default` says (`matching` would push every other); where the
        // remote's refspecs send it, git alone knows (`@{push}`), else its own name there.
        let (refspec, tracking) = match (own, set.push_spec) {
            (false, _) => (format!("HEAD:refs/heads/{name}"), None),
            (true, false) => (format!("refs/heads/{name}"), None),
            (true, true) => (format!("refs/heads/{name}"), Some("@{push}".into())),
        };
        let tracking = tracking.unwrap_or_else(|| format!("refs/remotes/{to}/{name}"));
        let was = tip(root, &tracking).await;
        Destination {
            // Owned: the push names it.
            remote: to.to_string(),
            refspec,
            own,
            tracking,
            was,
        }
    }
}

/// A push to `to`.
pub(super) async fn push_to(
    root: &Path,
    git_dir: &Path,
    to: &Destination,
    mode: Mode,
    live: Live<'_>,
    halt: Halt<'_>,
) -> Result<(), GitError> {
    let args = ["push", "--quiet", "--", &to.remote, &to.refspec];
    push(root, git_dir, &args, mode, live, halt).await
}

/// A push, its lines told as they come, unless the user stops it (`halt`); a hook of the
/// user's that refused it is said as such (`GitError::Hook`, from git's trace), a remote out of
/// reach as `GitError::Offline`.
pub(crate) async fn push(
    root: &Path,
    git_dir: &Path,
    args: &[&str],
    mode: Mode,
    live: Live<'_>,
    halt: Halt<'_>,
) -> Result<(), GitError> {
    match traced(root, git_dir, args, HOOKS, mode, live, How::Halting(halt)).await {
        Ok(_) => Ok(()),
        Err(GitError::Failed(words)) if moved_on(&words) => Err(GitError::Failed(words)),
        Err(e @ (GitError::Hook(_) | GitError::Stopped)) => Err(e),
        Err(e) => Err(offline(e)),
    }
}

/// Whether git's words for a refused push say the remote moved on (its branch has commits this
/// one has not, or it moved while the push was made: its ref "is at" one commit "but expected"
/// another, or, from git 2.50 on, the remote refused an "incorrect old value provided"), as git
/// writes them in every language it ships (`non-fast-forward`, `fetch first` and the remote's
/// reference errors are not translated).
pub(super) fn moved_on(words: &str) -> bool {
    words.contains("non-fast-forward")
        || words.contains("fetch first")
        || words.contains("but expected")
        || words.contains("incorrect old value provided")
}
