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

use std::path::Path;

use crate::act::{fetch_args, fetch_mode, first_remote, follow};
use crate::live::{Live, Phase, Progress, run_live};
use crate::run::{Mode, git, run};
use crate::{ChangeKind, GitError, HOOKS, Head, LOCAL, NETWORK, Operation, find, status};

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
        match self.pushed {
            true => self.was.is_some() || self.published,
            false => self.integrated && self.kept.is_some(),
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
/// Conflicts come back as `GitError::Conflicts`, the integration left in progress; a hook of the
/// user's that refused as `GitError::Hook`; a remote out of reach as `GitError::Offline`. A
/// repository with no remote, a detached HEAD or an operation already in progress is left alone.
pub async fn sync(
    folder: &Path,
    stamp: u64,
    done: &mut Synced,
    live: Live<'_>,
) -> Result<(), GitError> {
    sync_as(folder, stamp, done, false, live).await
}

/// The same; `asked`: on the user's gesture (their credentials and windows), as an Undo is.
pub(crate) async fn sync_as(
    folder: &Path,
    stamp: u64,
    done: &mut Synced,
    asked: bool,
    live: Live<'_>,
) -> Result<(), GitError> {
    let repo = find(folder).await?;
    let root = repo.root.as_path();
    let went = round(&repo, stamp, done, asked, live).await;
    done.head = crate::snapshot::head_commit(root).await;
    went
}

async fn round(
    repo: &crate::Repo,
    stamp: u64,
    done: &mut Synced,
    asked: bool,
    live: Live<'_>,
) -> Result<(), GitError> {
    let root = repo.root.as_path();
    let s = status(repo).await?;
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
    if !s.remote || s.operation.is_some() {
        return Ok(());
    }
    let set = Settings::read(root, name).await;
    // A branch that follows another local branch has nothing to send anywhere.
    if set.remote == "." {
        return Ok(());
    }
    // Owned: the outcome names its branch and its remote past the status.
    done.branch = name.clone();
    done.remote = match set.remote.as_str() {
        "" => first_remote(root).await?,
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
        live(Progress::Phase(Phase::Pulling));
        run(root, &fetch_args(None), NETWORK, mode)
            .await
            .map_err(offline)?;
        let s = status(repo).await?;
        let Some(upstream) = s.upstream.as_deref() else {
            if unusual(root).await {
                done.held = Some(Held::Unusual);
                return Ok(());
            }
            // Never on the remote: a first push by refspec, to the remote the user pushes to,
            // which it follows then.
            live(Progress::Phase(Phase::Pushing));
            let first;
            let remote = match set.push_default.as_deref() {
                Some(r) => r,
                None => {
                    first = first_remote(root).await?;
                    first.as_str()
                }
            };
            // Allocated: the refspec, once.
            let refspec = format!("HEAD:refs/heads/{name}");
            let args = ["push", "--quiet", "--", remote, &refspec];
            push(root, &args, mode, live).await?;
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
            // Before anything moves, HEAD kept once: Undo comes back to it. Not kept, nothing
            // is integrated.
            if done.kept.is_none() {
                let kept = kept_ref(stamp);
                git(root, &["update-ref", &kept, "HEAD"], LOCAL).await?;
                done.kept = Some(kept);
                tidy(root).await;
            }
            // Stopped on conflicts, it is integrated once they are resolved.
            let went = integrate(root, &set, upstream, mode).await;
            done.integrated |= matches!(went, Ok(()) | Err(GitError::Conflicts));
            went?;
        }
        done.held = None;
        // Ahead before, ahead after (a merge or a rebase keeps our commits); only behind, a
        // merge may still have made a commit of its own (`--no-ff`).
        let ahead = s.ahead > 0 || (s.behind > 0 && status(repo).await?.ahead > 0);
        // Weighed before the integration already: a merge is never unusual, a rebase replays
        // the commit weighed.
        if !ahead {
            return Ok(());
        }
        live(Progress::Phase(Phase::Pushing));
        let to = Destination::of(root, name, &set, &done.remote).await;
        match push_to(root, &to, mode, live).await {
            Ok(()) => {
                done.pushed = true;
                done.published = to.was.is_none() && to.refspec.is_some();
                done.was = to.was;
                return Ok(());
            }
            Err(GitError::Failed(words)) if moved_on(&words) => refused = Some((theirs, words)),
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

/// Whether the last commit of the branch is unusually large (`unusual`) and no remote has it
/// yet: it waits for the user to have seen it.
async fn unusual(root: &Path) -> bool {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    matches!(crate::unusual::unusual(root, now, None).await.0, Some(u) if !u.pushed)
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
    to: &Destination,
    mode: Mode,
    live: Live<'_>,
) -> Result<(), GitError> {
    match &to.refspec {
        None => push(root, &["push", "--quiet"], mode, live).await,
        Some(refspec) => {
            let args = ["push", "--quiet", "--", &to.remote, refspec];
            push(root, &args, mode, live).await
        }
    }
}

/// What the repository's settings say of a sync of its branch, read in one go (a git process
/// costs tens of milliseconds): where the branch is pushed, how it integrates, whether the user
/// has an SSH command of their own, whether commits are signed.
#[derive(Default)]
pub(crate) struct Settings {
    /// `branch.<name>.remote` and `.merge` (empty when unset).
    pub(crate) remote: String,
    pub(crate) merge: String,
    /// `branch.<name>.rebase`, else `pull.rebase`; `pull.ff`.
    rebase: String,
    ff: String,
    /// A push remote of the user's own (`branch.<name>.pushRemote`, `remote.pushDefault`, the
    /// latter's value kept for a first push), refspecs of a remote's own (`remote.<r>.push`).
    push_own: bool,
    push_default: Option<String>,
    push_spec: bool,
    pub(crate) own_ssh: bool,
    signs: bool,
}

/// The keys `Settings` reads, as `git config --get-regexp` matches them (in lower case).
const SETTINGS: &str = r"^(branch\..*\.(remote|merge|rebase|pushremote)|pull\.(rebase|ff)|remote\.pushdefault|remote\..*\.push|core\.sshcommand|commit\.gpgsign)$";

impl Settings {
    /// Whether a push of branch `name` goes to the branch it follows: its own name there, on the
    /// remote it follows, no push setup of the user's sending it elsewhere.
    pub(crate) fn pushes_to_upstream(&self, name: &str) -> bool {
        !self.push_own
            && !self.push_spec
            && !self.remote.is_empty()
            && self.merge.strip_prefix("refs/heads/") == Some(name)
    }

    pub(crate) async fn read(root: &Path, name: &str) -> Settings {
        let out = git(root, &["config", "--get-regexp", SETTINGS], LOCAL)
            .await
            .unwrap_or_default();
        // Allocated: the branch's keys, once a sync (git writes section and key in lower case,
        // the branch's name as it is).
        let own = format!("branch.{name}.");
        let mut set = Settings::default();
        let mut pull_rebase = String::new();
        for line in out.lines() {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            // Owned: each value outlives git's output.
            let value = value.trim().to_string();
            match key.strip_prefix(own.as_str()) {
                Some("remote") => set.remote = value,
                Some("merge") => set.merge = value,
                Some("rebase") => set.rebase = value,
                Some("pushremote") => set.push_own = true,
                _ => match key {
                    "pull.rebase" => pull_rebase = value,
                    "pull.ff" => set.ff = value,
                    "remote.pushdefault" => {
                        set.push_own = true;
                        set.push_default = Some(value);
                    }
                    "core.sshcommand" => set.own_ssh = true,
                    "commit.gpgsign" => {
                        set.signs = matches!(value.as_str(), "true" | "yes" | "on" | "1");
                    }
                    k if k.starts_with("remote.") && k.ends_with(".push") => set.push_spec = true,
                    _ => {}
                },
            }
        }
        if set.rebase.is_empty() {
            set.rebase = pull_rebase;
        }
        set.own_ssh |=
            std::env::var_os("GIT_SSH_COMMAND").is_some() || std::env::var_os("GIT_SSH").is_some();
        set
    }
}

/// The remote's commits into the branch from `upstream` as just fetched: a rebase when
/// `branch.<name>.rebase` or `pull.rebase` says so (its merges kept for `merges`), else a merge
/// as `pull.ff` says. Conflicts are left as git left them; a merge a hook refused to commit is
/// left staged.
async fn integrate(
    root: &Path,
    set: &Settings,
    upstream: &str,
    mode: Mode,
) -> Result<(), GitError> {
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
    let rebase = args[0] == "rebase";
    args.push(upstream);
    let words = match run(root, &args, HOOKS, mode).await {
        Ok(_) => return Ok(()),
        Err(GitError::Failed(words)) => words,
        Err(e) => return Err(e),
    };
    match crate::probe(root).await {
        crate::Probe::Repo(s) if s.conflicts() > 0 => Err(GitError::Conflicts),
        // Merged and staged, but not committed: a hook of the user's said no, when one is there
        // (else git's words say why).
        crate::Probe::Repo(s) if !rebase && s.operation == Some(Operation::Merge) => {
            match refusing_hook(root, MERGE_HOOKS).await {
                Some(hook) => Err(GitError::hook(hook, words)),
                None => Err(GitError::Failed(words)),
            }
        }
        _ if rebase && words.contains("pre-rebase hook refused") => {
            Err(GitError::hook("pre-rebase", words))
        }
        _ => Err(GitError::Failed(words)),
    }
}

/// A push, its lines told as they come; a pre-push hook of the user's that refused is said as
/// such (`GitError::Hook`), a remote out of reach as `GitError::Offline`.
pub(crate) async fn push(
    root: &Path,
    args: &[&str],
    mode: Mode,
    live: Live<'_>,
) -> Result<(), GitError> {
    match run_live(root, args, HOOKS, mode, live).await {
        Ok(_) => Ok(()),
        Err(GitError::Failed(words)) if hook_refused_push(&words) => {
            match hook_of(root, &["pre-push"]).await {
                Some(hook) => Err(GitError::hook(hook, words)),
                None => Err(GitError::Failed(words)),
            }
        }
        Err(GitError::Failed(words)) if moved_on(&words) => Err(GitError::Failed(words)),
        Err(e) => Err(offline(e)),
    }
}

/// Whether git's words for a failed push are those of a push stopped before it reached the
/// remote: no reference refused by the remote (`! [rejected]`, `! [remote rejected]`), yet
/// "failed to push some refs" (the network's failures say no such thing).
fn hook_refused_push(words: &str) -> bool {
    words.contains("failed to push some refs")
        && !words.lines().any(|l| l.trim_start().starts_with("! ["))
}

/// The hooks a merge's commit runs, in the order git runs them.
const MERGE_HOOKS: &[&str] = &["pre-merge-commit", "prepare-commit-msg", "commit-msg"];
/// The hooks a commit runs (a rebase going on, a merge concluded), in the order git runs them.
pub const COMMIT_HOOKS: &[&str] = &["pre-commit", "prepare-commit-msg", "commit-msg"];

/// The hook that said no to a commit git did not make, when nothing of git's own explains it (an
/// identity it lacks, changes it would not commit under): the first of `hooks` the repository
/// has, git's words naming none.
pub async fn refusing_hook<'h>(folder: &Path, hooks: &[&'h str]) -> Option<&'h str> {
    let known = git(folder, &["var", "GIT_COMMITTER_IDENT"], LOCAL)
        .await
        .is_ok();
    let unstaged = git(folder, &["diff", "--quiet"], LOCAL).await.is_err();
    if !known || unstaged {
        return None;
    }
    hook_of(folder, hooks).await
}

/// The first of `hooks` the repository has (where `core.hooksPath` says, else the git folder).
async fn hook_of<'h>(folder: &Path, hooks: &[&'h str]) -> Option<&'h str> {
    for hook in hooks {
        // Allocated: the hook's place, a few a failure.
        let place = format!("hooks/{hook}");
        let Ok(at) = git(folder, &["rev-parse", "--git-path", &place], LOCAL).await else {
            continue;
        };
        let at = Path::new(at.trim());
        // Owned: a path joined to the folder, or as git gave it.
        let at = if at.is_absolute() {
            at.to_path_buf()
        } else {
            folder.join(at)
        };
        if at.is_file() {
            return Some(hook);
        }
    }
    None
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
/// another), as git writes them in every language it ships (`non-fast-forward` and `fetch
/// first` are not translated).
fn moved_on(words: &str) -> bool {
    words.contains("non-fast-forward")
        || words.contains("fetch first")
        || words.contains("but expected")
}
