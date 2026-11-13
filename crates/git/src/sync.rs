//! Git with no gesture: after a commit, what the remote has is fetched, integrated as the
//! repository says (`branch.<name>.rebase` or `pull.rebase`, else a merge, which rewrites
//! nothing; `pull.ff` kept), and the branch pushed, never with a window (no credential prompt,
//! SSH in batch mode). A push the remote refuses because it moved on starts again from the fetch,
//! as long as each fetch brings something new: no bound of our own. Never a forced push. Before
//! anything is integrated, HEAD is kept under [`KEPT`]; conflicts stop it as git left them, for
//! their resolution. Nothing is integrated under changes to files git follows (an agent at work,
//! the user's edits), on a branch the user rewrote since it went to the remote, nor where commits
//! are signed (gpg would ask with a window); nothing is pushed of a last commit unusually large
//! (`unusual`) before the user saw it. The branch goes to its own name on the remote: one that
//! follows a branch of another name (`main`, as `switch -c feature origin/main` leaves it) is
//! published under its own, never pushed onto the other.

mod held;
mod settings;

use std::path::Path;

use crate::act::{fetch_args, fetch_mode, follow};
use crate::hooks::{How, traced};
use crate::live::{Live, Phase, Progress};
use crate::quick::quick;
use crate::run::{Mode, git};
use crate::stop::Halt;
use crate::{ChangeKind, GitError, HOOKS, Head, LOCAL, NETWORK, find};
use held::{markers, unusual};
pub(crate) use settings::Settings;

/// What names the references a sync keeps HEAD under, before its moment: the one place it is
/// written.
pub const KEPT: &str = "refs/a1pa/before-";

/// The kept references left at most: past them, the oldest go (each one holds its commits).
const KEEP_MOST: usize = 20;

/// Why a sync left the branch as it was. Copy: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// The working tree holds changes to files git follows: nothing is integrated under them, and
    /// the sync goes on once the tree is clean.
    Changes,
    /// The branch was rewritten since it went to the remote (an amend, a rebase): integrating
    /// would bring back what was rewritten, and only a push that overwrites the remote's branch
    /// takes it there, on the user's gesture.
    Rewritten,
    /// The repository signs its commits (`commit.gpgSign`): a merge or a rebase would sign, and
    /// gpg may ask with a window; the user integrates with their own Pull.
    Signs,
    /// The last commit is unusually large (`unusual`) and no remote has it: it goes on the
    /// user's gesture, once they saw it.
    Unusual,
    /// What would go holds conflict markers (an integration left under way that someone
    /// concluded as it was): it goes on the user's gesture.
    Markers,
}

/// What a sync did, as far as it went (a failure leaves it there: its Undo still holds). Shared
/// by its Undo (`Op::Unsync`), never copied.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Synced {
    /// The reference HEAD was kept under before anything was integrated (None: nothing was).
    pub kept: Option<String>,
    pub integrated: bool,
    pub pushed: bool,
    /// Pushed as the branch's first under its name: it made the remote's branch.
    pub published: bool,
    /// Where the remote's branch it went to was just before the push (None: not pushed, or
    /// published); held as rewritten, where the branch it follows is (a push over it expects it
    /// there).
    pub was: Option<String>,
    /// The branch, the remote it goes to (by its name), and the commit it was left on (None:
    /// unread).
    pub branch: String,
    pub remote: String,
    pub head: Option<String>,
    pub held: Option<Held>,
    /// What its integration left when it stopped halfway (conflicts, a merge a hook would not
    /// commit), for giving it up without losing what anyone else did since (`take_back`).
    pub record: Option<crate::Record>,
    /// Its push stopped by the user while it may have reached the remote: its Undo learns first
    /// whether it went.
    pub unsure: Option<Unsure>,
}

/// A push stopped while it may have reached the remote (the remote may take it whole before git
/// is ended): where the remote's branch shows once fetched, and whether the push would have
/// published the branch.
#[derive(Debug, PartialEq, Eq)]
pub struct Unsure {
    pub at: String,
    pub publishes: bool,
}

impl Synced {
    /// Whether it changed anything.
    pub fn changed(&self) -> bool {
        self.integrated || self.pushed
    }

    /// Whether its Undo has something to take back: an integration kept before, a push with
    /// where the remote's branch was before it, a branch it published. A first push to a remote
    /// of the user's own (git chose where) has none.
    pub fn undoable(&self) -> bool {
        let unsure = self
            .unsure
            .as_ref()
            .is_some_and(|u| u.publishes || self.was.is_some());
        match self.pushed {
            true => self.was.is_some() || self.published,
            false => unsure || (self.integrated && self.kept.is_some()),
        }
    }
}

/// The reference a sync keeps HEAD under, for its moment `stamp`.
pub fn kept_ref(stamp: u64) -> String {
    // Allocated: a reference's name, once a sync.
    format!("{KEPT}{stamp}")
}

/// Fetches, integrates and pushes the branch of `folder`'s repository, with no window, from
/// where `done` says an earlier round of the same sync got (its kept reference is kept once).
/// Conflicts come back as `GitError::Conflicts`, the integration left in progress and recorded
/// (`Synced::record`); a hook of the user's that refused as `GitError::Hook`; a remote out of
/// reach as `GitError::Offline`; a stop (`halt`) as `GitError::Stopped`, never in the middle of
/// an integration. A repository with no remote, a detached HEAD or an operation already in
/// progress is left alone.
pub async fn sync(
    folder: &Path,
    stamp: u64,
    done: &mut Synced,
    live: Live<'_>,
    halt: Halt<'_>,
) -> Result<(), GitError> {
    sync_as(folder, stamp, done, false, live, halt).await
}

/// The same; `asked`: on the user's gesture (their credentials and windows), as an Undo is.
pub(crate) async fn sync_as(
    folder: &Path,
    stamp: u64,
    done: &mut Synced,
    asked: bool,
    live: Live<'_>,
    halt: Halt<'_>,
) -> Result<(), GitError> {
    let repo = find(folder).await?;
    let root = repo.root.as_path();
    crate::hooks::sweep(&repo.git_dir);
    let went = round(&repo, stamp, done, asked, live, halt).await;
    done.head = crate::snapshot::head_commit(root).await;
    went
}

async fn round(
    repo: &crate::Repo,
    stamp: u64,
    done: &mut Synced,
    asked: bool,
    live: Live<'_>,
    halt: Halt<'_>,
) -> Result<(), GitError> {
    let (root, git_dir) = (repo.root.as_path(), repo.git_dir.as_path());
    // The state and the settings at once: two git processes for the price of one.
    let (s, raw) = tokio::join!(quick(repo), Settings::raw(root));
    let s = s?;
    // Conflicts of its own integration (HEAD kept before it) are for the resolver; the user's
    // own (a pull of theirs) are left to them.
    if s.conflicts() > 0 {
        return match done.kept {
            Some(_) => Err(GitError::Conflicts),
            None => Ok(()),
        };
    }
    let Head::Branch(name) = &s.head else {
        return Ok(());
    };
    let set = Settings::of(&raw, name);
    if set.remotes.is_empty() || s.operation.is_some() {
        return Ok(());
    }
    // A branch that follows another local branch has nothing to send anywhere.
    if set.remote == "." {
        return Ok(());
    }
    // Owned: the outcome names its branch and its remote past the status.
    done.branch = name.clone();
    done.remote = match set.remote.as_str() {
        "" => set.first_remote().ok_or(GitError::NoRemote)?.to_string(),
        r => r.to_string(),
    };
    let mode = match asked {
        true => Mode::Asked,
        false => fetch_mode(false, set.own_ssh),
    };
    // Where the remote's branch was at the last refused push (None inside: unread), and git's
    // words for it: a refusal with nothing new fetched since is git's to tell, in its words,
    // not a reason to go round again.
    let mut refused: Option<(Option<String>, String)> = None;
    loop {
        if halt() {
            return Err(GitError::Stopped);
        }
        live(Progress::Phase(Phase::Pulling));
        let args = fetch_args(None);
        // Unless the user stops it: git is then ended, and the locks it left taken away.
        let started = std::time::SystemTime::now();
        let fetch = crate::run::command(root, &args, mode);
        match crate::live::run_halting(fetch, NETWORK, &|_| {}, Some(halt)).await {
            Ok(_) => {}
            Err(GitError::Stopped) => {
                crate::stop::clear_locks(git_dir, started);
                return Err(GitError::Stopped);
            }
            Err(e) => return Err(offline(e)),
        }
        let s = quick(repo).await?;
        let Some(upstream) = s.upstream.as_deref() else {
            if unusual(root).await {
                done.held = Some(Held::Unusual);
                return Ok(());
            }
            if markers(root, None).await {
                done.held = Some(Held::Markers);
                return Ok(());
            }
            // Never on the remote: a first push by refspec, to the remote the user pushes to,
            // which it follows then.
            live(Progress::Phase(Phase::Pushing));
            // The branch's own push remote, else the repository's, else the first remote.
            let remote = set
                .push_remote
                .as_deref()
                .or(set.push_default.as_deref())
                .or(set.first_remote())
                .ok_or(GitError::NoRemote)?;
            // Allocated: the refspec, once.
            let refspec = format!("HEAD:refs/heads/{name}");
            let args = ["push", "--quiet", "--", remote, &refspec];
            // Undo takes the branch back from where it went. Owned: the outcome keeps it.
            done.remote = remote.to_string();
            if let Err(e) = push(root, git_dir, &args, mode, live, halt).await {
                if e == GitError::Stopped {
                    done.unsure = Some(Unsure {
                        // Allocated: the remote's branch as fetched, once.
                        at: format!("refs/remotes/{remote}/{name}"),
                        publishes: true,
                    });
                }
                return Err(e);
            }
            follow(root, name, remote).await;
            done.pushed = true;
            done.published = true;
            return Ok(());
        };
        let theirs = tip(root, upstream).await;
        if let Some((at, words)) = refused.take()
            && (theirs.is_none() || at == theirs)
        {
            // Boxed: as the error carries it.
            return Err(GitError::NotPushed(Box::new(GitError::Failed(words))));
        }
        // The last commit unusually large, seen before a merge hides it under one of its own.
        if s.ahead > 0 && unusual(root).await {
            done.held = Some(Held::Unusual);
            return Ok(());
        }
        if s.behind > 0 {
            // A rewrite is the user's to push over only where the branch goes to the one it
            // follows (its own name, on the remote it follows): never over a branch of another
            // name.
            if s.ahead > 0
                && set.pushes_to_upstream(name)
                && rewritten(root, name, theirs.as_deref()).await
            {
                done.held = Some(Held::Rewritten);
                done.was = theirs;
                return Ok(());
            }
            if s.changes.iter().any(|c| c.kind != ChangeKind::Untracked) {
                done.held = Some(Held::Changes);
                return Ok(());
            }
            // A merge commit or replayed commits would be signed, and gpg may ask.
            if s.ahead > 0 && set.signs {
                done.held = Some(Held::Signs);
                return Ok(());
            }
            // Stopped before anything moves.
            if halt() {
                return Err(GitError::Stopped);
            }
            // Before anything moves, HEAD kept once: Undo comes back to it. Not kept, nothing
            // is integrated.
            if done.kept.is_none() {
                let kept = kept_ref(stamp);
                git(root, &["update-ref", &kept, "HEAD"], LOCAL).await?;
                done.kept = Some(kept);
                tidy(root).await;
            }
            // Stopped on conflicts, it is integrated once they are resolved. Said as such: no stop
            // reaches it until it ends.
            live(Progress::Phase(Phase::Integrating));
            let went = integrate(repo, &set, upstream, mode).await;
            done.integrated |= matches!(went, Ok(()) | Err(GitError::Conflicts));
            if went.is_err() {
                // Left halfway (conflicts, a merge a hook would not commit): recorded at once,
                // before anyone else writes. Unread, giving it up is refused (it stays).
                done.record = crate::record::record(root).await.ok().flatten();
            }
            went?;
        }
        done.held = None;
        // Ahead before, ahead after (a merge or a rebase keeps our commits); only behind, a
        // merge may still have made a commit of its own (`--no-ff`).
        let ahead = s.ahead > 0 || (s.behind > 0 && quick(repo).await?.ahead > 0);
        // Weighed before the integration already: a merge is never unusual, a rebase replays
        // the commit weighed.
        if !ahead {
            return Ok(());
        }
        if markers(root, Some(upstream)).await {
            done.held = Some(Held::Markers);
            return Ok(());
        }
        live(Progress::Phase(Phase::Pushing));
        let to = Destination::of(root, name, &set, &done.remote).await;
        match push_to(root, git_dir, &to, mode, live, halt).await {
            Ok(()) => {
                done.pushed = true;
                done.published = to.was.is_none() && to.refspec.is_some();
                done.was = to.was;
                return Ok(());
            }
            Err(GitError::Failed(words)) if moved_on(&words) => refused = Some((theirs, words)),
            Err(GitError::Stopped) => {
                done.unsure = Some(Unsure {
                    at: to.tracking(name),
                    publishes: to.was.is_none() && to.refspec.is_some(),
                });
                done.was = to.was;
                return Err(GitError::Stopped);
            }
            Err(e) => return Err(e),
        }
    }
}

/// A failure of the network's (a fetch, a push that never reached the remote's answer): only a
/// delay. Git's words for a refusal of the remote's (`! [rejected]`, `! [remote rejected]`)
/// stay git's.
fn offline(e: GitError) -> GitError {
    match e {
        GitError::Failed(words) if !words.lines().any(|l| l.trim_start().starts_with("! [")) => {
            GitError::Offline(words)
        }
        // Owned: the error said in words.
        GitError::Timeout => GitError::Offline(e.to_string()),
        e => e,
    }
}

/// Where a push of the branch goes: by the user's own push setup (a remote of its own to push
/// to, refspecs of the remote's: `refspec` None, git decides), else to the remote's branch of
/// the same name; and where that branch was before (None: the remote has none, or unread).
struct Destination {
    remote: String,
    refspec: Option<String>,
    was: Option<String>,
}

impl Destination {
    /// Where the remote's branch it goes to shows once fetched.
    fn tracking(&self, name: &str) -> String {
        // Allocated: a reference's name, once a stop.
        match self.refspec {
            Some(_) => format!("refs/remotes/{}/{name}", self.remote),
            None => "@{push}".into(),
        }
    }

    async fn of(root: &Path, name: &str, set: &Settings, remote: &str) -> Destination {
        if set.push_own || set.push_spec {
            return Destination {
                // Owned: the push names it.
                remote: remote.to_string(),
                refspec: None,
                was: tip(root, "@{push}").await,
            };
        }
        // Allocated: the refspec and the remote's branch as last fetched, once a push.
        let refspec = format!("HEAD:refs/heads/{name}");
        let tracked = format!("refs/remotes/{remote}/{name}");
        Destination {
            // Owned: the push names it.
            remote: remote.to_string(),
            refspec: Some(refspec),
            was: tip(root, &tracked).await,
        }
    }
}

/// A push to `to`.
async fn push_to(
    root: &Path,
    git_dir: &Path,
    to: &Destination,
    mode: Mode,
    live: Live<'_>,
    halt: Halt<'_>,
) -> Result<(), GitError> {
    match &to.refspec {
        None => push(root, git_dir, &["push", "--quiet"], mode, live, halt).await,
        Some(refspec) => {
            let args = ["push", "--quiet", "--", &to.remote, refspec];
            push(root, git_dir, &args, mode, live, halt).await
        }
    }
}

/// The remote's commits into the branch from `upstream` as just fetched: a rebase when
/// `branch.<name>.rebase` or `pull.rebase` says so (its merges kept for `merges`), else a merge
/// as `pull.ff` says. Conflicts are left as git left them; a merge a hook refused to commit is
/// left staged, the hook named by git's trace (`hooks`).
async fn integrate(
    repo: &crate::Repo,
    set: &Settings,
    upstream: &str,
    mode: Mode,
) -> Result<(), GitError> {
    let (root, git_dir) = (repo.root.as_path(), repo.git_dir.as_path());
    // A few words, once a round.
    let mut args = Vec::with_capacity(6);
    match set.rebase.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" | "interactive" | "i" => args.extend(["rebase", "--quiet"]),
        "merges" | "m" => args.extend(["rebase", "--quiet", "--rebase-merges"]),
        _ => {
            args.extend(["merge", "--quiet", "--no-edit"]);
            match set.ff.as_str() {
                "only" => args.push("--ff-only"),
                "false" => args.push("--no-ff"),
                _ => {}
            }
        }
    }
    args.push(upstream);
    // Never ended halfway (a stop waits for it, a1pa closing leaves it to finish).
    let went = traced(root, git_dir, &args, HOOKS, mode, &|_| {}, How::Settled).await;
    let failed = match went {
        Ok(_) => return Ok(()),
        Err(e @ (GitError::Failed(_) | GitError::Hook(_))) => e,
        Err(e) => return Err(e),
    };
    // Conflicts before any hook's word: a hook that said no stopped no merge that conflicts.
    match quick(repo).await {
        Ok(s) if s.conflicts() > 0 => Err(GitError::Conflicts),
        _ => Err(failed),
    }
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

/// Where `name` (a reference, `@{push}`) points now (None: unread).
pub(crate) async fn tip(root: &Path, name: &str) -> Option<String> {
    git(root, &["rev-parse", "--verify", "--quiet", name], LOCAL)
        .await
        .ok()
        // Owned: kept across a round of the loop.
        .map(|t| t.trim().to_string())
}

/// Whether branch `name` was where the remote's branch is now (`theirs`), and left it by
/// something else than a commit on top (it has gone apart from it since): an amend, a rebase, a
/// reset, the user's rewrite. Its reflog says, its latest thousand moves read.
async fn rewritten(root: &Path, name: &str, theirs: Option<&str>) -> bool {
    let Some(theirs) = theirs else { return false };
    // Allocated: the branch's full name, once.
    let branch = format!("refs/heads/{name}");
    git(
        root,
        &["reflog", "show", "--format=%H", "-n", "1000", &branch, "--"],
        LOCAL,
    )
    .await
    .is_ok_and(|log| log.lines().any(|l| l.trim() == theirs))
}

/// Leaves the latest `KEEP_MOST` kept references, the older ones gone; a failure leaves them.
async fn tidy(root: &Path) {
    let Some(dir) = KEPT.rsplit_once('/').map(|(d, _)| d) else {
        return;
    };
    let Ok(out) = git(root, &["for-each-ref", "--format=%(refname)", dir], LOCAL).await else {
        return;
    };
    // Borrowed from git's output: each kept reference and its moment.
    let mut kept: Vec<(u64, &str)> = out
        .lines()
        .filter_map(|r| Some((r.strip_prefix(KEPT)?.parse().ok()?, r)))
        .collect();
    kept.sort_unstable_by_key(|k| std::cmp::Reverse(k.0));
    for (_, r) in kept.iter().skip(KEEP_MOST) {
        let _ = git(root, &["update-ref", "-d", r], LOCAL).await;
    }
}

/// Whether git's words for a refused push say the remote moved on (its branch has commits this
/// one has not, or it moved while the push was made: its ref "is at" one commit "but expected"
/// another, or, from git 2.50 on, the remote refused an "incorrect old value provided"), as git
/// writes them in every language it ships (`non-fast-forward`, `fetch first` and the remote's
/// reference errors are not translated).
fn moved_on(words: &str) -> bool {
    words.contains("non-fast-forward")
        || words.contains("fetch first")
        || words.contains("but expected")
        || words.contains("incorrect old value provided")
}
