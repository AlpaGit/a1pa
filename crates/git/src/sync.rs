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
mod push;
mod settings;

use std::path::Path;

use crate::act::{fetch_args, fetch_mode, follow};
use crate::hooks::{How, traced};
use crate::live::{Live, Phase, Progress};
use crate::quick::quick_followed;
use crate::run::{Mode, git};
use crate::stop::Halt;
use crate::{GitError, HOOKS, Head, LOCAL, NETWORK, find};
use held::{markers, unusual};
pub(crate) use push::push;
use push::{Destination, moved_on, offline, push_to};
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
    /// A round of it fetched what the remote had: the next round, once its conflicts are
    /// resolved, goes on from there. A copy's merge keeps HEAD first and fetches nothing, so the
    /// round after it fetches before it pushes (a push that cannot go would run the user's
    /// pre-push hook for nothing).
    pub fetched: bool,
}

/// A push stopped while it may have reached the remote (the remote may take it whole before git
/// is ended): where the remote's branch shows once fetched, whether the push would have
/// published the branch, and the remote it went to (fetched to know).
#[derive(Debug, PartialEq, Eq)]
pub struct Unsure {
    pub at: String,
    pub publishes: bool,
    pub remote: String,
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
    // A git a1pa left to run on alone still at work (a resolution's going on, a1pa closed): its
    // work is nobody's to take for a change, and its locks are not old ones. Tried again later.
    if crate::settled::left_running(&repo.git_dir) {
        return Err(GitError::Timeout);
    }
    crate::hooks::sweep(&repo.git_dir);
    crate::stop::clear_stale_locks(&repo.git_dir);
    // HEAD as the round last read it with its state, read again at once after an integration
    // and pushed by its id: a commit someone makes meanwhile (while the push runs) is no commit
    // the sync left, and is seen, and synced, at the next look. Read here only when the round
    // stopped inside an integration (conflicts, a hook that would not commit).
    let mut head = None;
    let went = round(&repo, stamp, done, asked, live, halt, &mut head).await;
    done.head = match head {
        // Owned: the outcome keeps the id past the round's state.
        Some(read) => read.map(String::from),
        None => crate::snapshot::head_commit(root).await,
    };
    went
}

/// HEAD's commit as a round last read it (None inside: unborn), None while an integration may
/// have moved it unread.
type LastHead = Option<Option<Box<str>>>;

async fn round(
    repo: &crate::Repo,
    stamp: u64,
    done: &mut Synced,
    asked: bool,
    live: Live<'_>,
    halt: Halt<'_>,
    head: &mut LastHead,
) -> Result<(), GitError> {
    let (root, git_dir) = (repo.root.as_path(), repo.git_dir.as_path());
    // The state and the settings at once: two git processes for the price of one.
    let (s, raw) = tokio::join!(quick_followed(repo), Settings::raw(root));
    let s = s?;
    // Cloned: the round reads its state on, the sync keeps where HEAD is (an id).
    *head = Some(s.oid.clone());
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
    let push_from = set
        .push_remote
        .as_deref()
        .or(set.push_default.as_deref())
        .filter(|r| *r != done.remote && set.remotes.iter().any(|known| known == r));
    // Where the remote's branch was at the last refused push (None inside: unread), and git's
    // words for it: a refusal with nothing new fetched since is git's to tell, in its words,
    // not a reason to go round again.
    let mut refused: Option<(Option<String>, String)> = None;
    // A round after an earlier one of the same sync stopped on conflicts, now resolved: that
    // round fetched what the remote had, and a push it refuses for having moved on fetches
    // again. Its first turn goes on from the state just read.
    let mut resumed = done.fetched;
    loop {
        if halt() {
            return Err(GitError::Stopped);
        }
        let fetched = !std::mem::take(&mut resumed);
        if fetched {
            live(Progress::Phase(Phase::Pulling));
        }
        // The remote the user pushes to too, when it is another: what it has says where the
        // push goes from, and whether a push stopped halfway reached it. One git each, so that a
        // stop ends the one at work (git's own fetch of several would go on in its children).
        let remotes = if fetched {
            1 + usize::from(push_from.is_some())
        } else {
            0
        };
        // The remote it follows, else the one chosen for it (a plain fetch would go to `origin`
        // only, or the one remote there is).
        for remote in [Some(done.remote.as_str()), push_from]
            .into_iter()
            .take(remotes)
        {
            let args = fetch_args(remote);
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
        }
        done.fetched |= fetched;
        // The state after the fetch; on a resumed turn, the one read at the start stands.
        let looked;
        let s = match fetched {
            true => {
                looked = quick_followed(repo).await?;
                // Cloned: as above.
                *head = Some(looked.oid.clone());
                &looked
            }
            false => &s,
        };
        let Some(upstream) = s.upstream.as_deref() else {
            // Followed nowhere: a first push by refspec, to the remote the user pushes to (the
            // branch's own push remote, else the repository's, else the remote it names, else
            // the first, the one fetched), which it follows then. Owned: the outcome keeps it.
            let remote = set.push_remote_for(&done.remote).to_string();
            // Allocated: the branch's full name, once.
            let branch = format!("refs/heads/{name}");
            // Where the remote's branch of its name shows once fetched. One the remote has
            // already (made elsewhere, the branch made `--no-track`) is not published here: its
            // Undo takes it back to where it was. Not fetched at all (a single-branch clone):
            // unknown, never taken for a publication.
            let at = set.tracking(&remote, &branch);
            let there = match &at {
                Some(at) => tip(root, at).await,
                None => None,
            };
            let publishes = at.is_some() && there.is_none();
            // The commit just read, sent by its id: one made while the push runs is not this
            // sync's to send.
            let from = s.oid.as_deref().unwrap_or("HEAD");
            // Under refspecs of that remote's own, it goes where they send it (a review's
            // `HEAD:refs/for/main`), this branch only, and follows only one they send under its
            // name; `:` sends it only where the remote has it already; refspecs that push
            // nothing of it send nothing: nothing goes, nothing is said. Allocated: the
            // refspecs git is given, once a publication.
            let refspecs: Vec<String> = match set.sent(&remote, name) {
                settings::Sent::Alone => vec![format!("{from}:{branch}")],
                settings::Sent::Matching if there.is_some() => vec![format!("{from}:{branch}")],
                // Allocated: a refspec each, a few.
                settings::Sent::To(dest) => dest.iter().map(|d| format!("{from}:{d}")).collect(),
                settings::Sent::Matching | settings::Sent::Nowhere => return Ok(()),
            };
            let under_name = refspecs
                .iter()
                .any(|r| r.split_once(':').map(|(_, to)| to) == Some(branch.as_str()));
            if unusual(root, s.oid.as_deref()).await {
                done.held = Some(Held::Unusual);
                return Ok(());
            }
            if markers(root, None).await {
                done.held = Some(Held::Markers);
                return Ok(());
            }
            live(Progress::Phase(Phase::Pushing));
            // A few words, once.
            let mut args = vec!["push", "--quiet", "--", remote.as_str()];
            args.extend(refspecs.iter().map(String::as_str));
            let went = push(root, git_dir, &args, mode, live, halt).await;
            if let Err(e) = went {
                if e == GitError::Stopped && under_name {
                    done.unsure = Some(Unsure {
                        // Allocated: the remote's branch as a fetch writes it by default.
                        at: at.unwrap_or_else(|| format!("refs/remotes/{remote}/{name}")),
                        publishes,
                        // Cloned: the Undo fetches it, the outcome names it.
                        remote: remote.clone(),
                    });
                    done.was = there;
                }
                done.remote = remote;
                return Err(e);
            }
            done.pushed = true;
            if under_name {
                follow(root, name, &remote).await;
                done.published = publishes;
                done.was = there;
            }
            // Undo takes the branch back from where it went.
            done.remote = remote;
            return Ok(());
        };
        // Where the remote's branch is, read only where something reads it (a refusal to tell
        // apart, a rewrite to tell, a push to another branch): nothing moves it within a turn,
        // neither an integration nor a refused push.
        let mut theirs = Theirs::default();
        // A refusal with nothing new fetched since (nothing to integrate, and the remote's
        // branch where the refused push saw it) is git's to tell, in its words, not a reason to
        // go round again. Commits to integrate are a reason, even fetched by someone else's
        // fetch before the push.
        if let Some((at, words)) = refused.take()
            && s.behind == 0
            && theirs
                .read(root, upstream)
                .await
                .is_none_or(|now| at.as_deref() == Some(now))
        {
            // Boxed: as the error carries it.
            return Err(GitError::NotPushed(Box::new(GitError::Failed(words))));
        }
        // The last commit unusually large, seen before a merge hides it under one of its own.
        if s.ahead > 0 && unusual(root, s.oid.as_deref()).await {
            done.held = Some(Held::Unusual);
            return Ok(());
        }
        if s.behind > 0 {
            // A rewrite is the user's to push over only where the branch goes to the one it
            // follows (its own name, on the remote it follows): never over a branch of another
            // name.
            if s.ahead > 0 && set.pushes_to_upstream(name) {
                let at = theirs.read(root, upstream).await;
                if rewritten(root, name, at).await {
                    done.held = Some(Held::Rewritten);
                    // Owned: the outcome keeps where the remote's branch was.
                    done.was = at.map(String::from);
                    return Ok(());
                }
            }
            if !s.changes.is_empty() {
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
            // HEAD moves with it: read again just after it, or once the round ends where it
            // stopped.
            *head = None;
            let went = integrate(repo, &set, upstream, mode).await;
            done.integrated |= matches!(went, Ok(()) | Err(GitError::Conflicts));
            // Left halfway (conflicts, a merge a hook would not commit): recorded at once,
            // before anyone else writes. Unread, giving it up is refused (it stays). Git still
            // at work past its time: nothing to record yet.
            if went.is_err() && went != Err(GitError::Timeout) {
                done.record = crate::record::record(root).await.ok().flatten();
            }
            went?;
        }
        done.held = None;
        // Integrated: HEAD read again at once, before the push, so that a commit made while the
        // push runs is never taken for this sync's. Ahead before, ahead after (a merge or a
        // rebase keeps our commits); only behind, a merge may still have made a commit of its
        // own (`--no-ff`).
        let ahead = match s.behind > 0 {
            true => {
                let after = quick_followed(repo).await?;
                *head = Some(after.oid);
                s.ahead > 0 || after.ahead > 0
            }
            false => s.ahead > 0,
        };
        // Weighed before the integration already: a merge is never unusual, a rebase replays
        // the commit weighed.
        if !ahead {
            return Ok(());
        }
        if markers(root, Some(upstream)).await {
            done.held = Some(Held::Markers);
            return Ok(());
        }
        // HEAD as just read, sent by its id (it is always read by now; HEAD itself otherwise).
        let from = head.as_ref().and_then(|h| h.as_deref()).unwrap_or("HEAD");
        // Refspecs of the user's that push nothing of this branch: nothing goes, nothing is said.
        let Some(to) = Destination::of(root, name, &set, &done.remote, from).await else {
            return Ok(());
        };
        // Where the remote's branch it follows was as the push went, for a refusal to tell
        // apart: read by the push itself when it goes there, else now. Owned: kept for the next
        // turn.
        let followed = to.tracking.strip_prefix("refs/remotes/") == Some(upstream);
        let at = match followed {
            true => None,
            false => theirs.read(root, upstream).await.map(String::from),
        };
        live(Progress::Phase(Phase::Pushing));
        match push_to(root, git_dir, &to, mode, live, halt).await {
            Ok(()) => {
                done.pushed = true;
                done.published = to.publishes();
                done.was = to.was;
                return Ok(());
            }
            Err(GitError::Failed(words)) if moved_on(&words) => {
                refused = Some((if followed { to.was } else { at }, words));
            }
            Err(GitError::Stopped) => {
                done.unsure = Some(Unsure {
                    publishes: to.publishes(),
                    at: to.tracking,
                    remote: to.remote,
                });
                done.was = to.was;
                return Err(GitError::Stopped);
            }
            Err(e) => return Err(e),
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
    let mut args = Vec::with_capacity(8);
    // A rebase moves the branch it is on and no other (`rebase.updateRefs` would move the
    // branches stacked on it too, which its Undo would not take back).
    let rebase = ["-c", "rebase.updateRefs=false", "rebase", "--quiet"];
    match set.rebase.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" | "interactive" | "i" => args.extend(rebase),
        "merges" | "m" => args.extend(rebase.into_iter().chain(["--rebase-merges"])),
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
    match quick_followed(repo).await {
        Ok(s) if s.conflicts() > 0 => Err(GitError::Conflicts),
        _ => Err(failed),
    }
}

/// The remote's branch a turn follows, read once at most in that turn.
#[derive(Default)]
struct Theirs(Option<Option<String>>);

impl Theirs {
    /// Where it is (None: unread), read by git the first time only.
    async fn read(&mut self, root: &Path, upstream: &str) -> Option<&str> {
        if self.0.is_none() {
            self.0 = Some(tip(root, upstream).await);
        }
        self.0.as_ref().and_then(Option::as_deref)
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
pub(crate) async fn tidy(root: &Path) {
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
