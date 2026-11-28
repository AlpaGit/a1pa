//! Where a sync's push goes and how it is made: by the user's own push setup, else to the
//! remote's branch of the same name; git's words for a refusal read for what they say.

use std::path::Path;

use super::settings::Sent;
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

/// Where a push of the branch goes: the remote and the refspecs pushed there, this branch only,
/// by the user's own push setup (`own`: a remote of its own to push to; refspecs of the
/// remote's, which say where it goes, `refs/for/main` for a review), else to the remote's branch
/// of the same name; where that branch shows once fetched (`tracked`: a fetch shows it there),
/// and where it was before (None: the remote has none, or unread).
pub(super) struct Destination {
    pub(super) remote: String,
    pub(super) refspecs: Vec<String>,
    pub(super) own: bool,
    pub(super) tracking: String,
    pub(super) tracked: bool,
    pub(super) was: Option<String>,
}

impl Destination {
    /// Whether this push made the remote's branch: it had none there before, a fetch shows the
    /// branch there (else nobody knows), and no setup of the user's chose where it went.
    pub(super) fn publishes(&self) -> bool {
        self.was.is_none() && self.tracked && !self.own
    }
}

impl Destination {
    /// Where a push of branch `name`, which follows `remote`, goes, sending `from` (a commit's
    /// id, or `HEAD`); None where the user's refspecs push nothing of it (nothing is pushed then,
    /// and nothing said pushed).
    pub(super) async fn of(
        root: &Path,
        name: &str,
        set: &Settings,
        remote: &str,
        from: &str,
    ) -> Option<Destination> {
        // The user's own remote to push to, else the one it follows; refspecs of that remote's
        // own, or none (another remote's say nothing of this push).
        let to = set.push_remote_for(remote);
        let sent = set.sent(to, name);
        let own = set.push_own || sent != Sent::Alone;
        // Allocated: the refspecs and where the remote's branch shows, once a push. The branch
        // alone, whatever `push.default` says (`matching` would push every other), to each
        // place the remote's refspecs send it (never another branch they would push too, whose
        // refusal would read as this one's; never forced); seen where a fetch shows the branch
        // it goes to (one of its own name first); a review's `refs/for/main` shows nowhere: git
        // is asked (`@{push}`).
        let branch = format!("refs/heads/{name}");
        let (refspecs, tracking) = match &sent {
            Sent::Alone | Sent::Matching => {
                (vec![format!("{from}:{branch}")], set.tracking(to, &branch))
            }
            Sent::To(dest) => {
                let head = dest
                    .iter()
                    .find(|d| **d == branch)
                    .or_else(|| dest.iter().find(|d| d.starts_with("refs/heads/")));
                let refspecs = dest.iter().map(|d| format!("{from}:{d}")).collect();
                (refspecs, head.and_then(|d| set.tracking(to, d)))
            }
            Sent::Nowhere => return None,
        };
        let tracked = tracking.is_some();
        // Owned: where it shows, kept until a stopped push is known. Untracked: the remote's
        // branch of its own name as a fetch writes it by default, or git's word for a review.
        let tracking = tracking.unwrap_or_else(|| match sent {
            Sent::To(_) => "@{push}".into(),
            _ => format!("refs/remotes/{to}/{name}"),
        });
        let was = tip(root, &tracking).await;
        Some(Destination {
            // Owned: the push names it.
            remote: to.to_string(),
            refspecs,
            own,
            tracking,
            tracked,
            was,
        })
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
    // A few words, once a push.
    let mut args = vec!["push", "--quiet", "--", &to.remote];
    args.extend(to.refspecs.iter().map(String::as_str));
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
