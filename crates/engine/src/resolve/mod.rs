//! A repository's conflicts resolved by a model, for the user who asked from the git panel (a
//! merge, a pull, a rebase, a cherry-pick or a revert stopped on them). Like a commit message, it
//! is no turn and no part of any conversation: nothing is logged, no memory is touched, no tool
//! is offered.
//!
//! The repository is kept first (`alpaa_git::snapshot`): Undo puts back what the resolution
//! changed, conflicts and markers included, and keeps what the user changed since. Each file in
//! conflict goes to the model with its conflicts, what both sides wrote and what they came from;
//! a file is written and added only once none of its conflicts is left, and only if it still
//! holds what was read. Every file resolved, the operation goes on by itself (the user's hooks
//! run). A file the model leaves (a marker kept, a refusal) stays in conflict, and the operation
//! waits.
//!
//! The model: the conversation's first (a resolution needs a good one), then the commit
//! message's order (`Inner::commit_picks`). An outage is tried again quietly; what needs the
//! user stops it and is said. The repository's lock is held only while git reads or writes it,
//! never while a model thinks: the panel keeps looking meanwhile.

mod prompt;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use alpaa_core::{Ask, Block, Pick};
use alpaa_git::{ConflictFile, Op, Progress, Skip, Written};
use tokio_util::sync::CancellationToken;

pub use prompt::SYSTEM;
pub(crate) use prompt::both_sides;

use crate::commit_msg::{Failure, ask_once};
use crate::context::{Spread, Weighed};
use crate::git::GitUpdate;
use crate::{Engine, EngineEvent, Inner};

/// The waits before each new round of tries while no model answers (an outage).
const ROUNDS: [std::time::Duration; 3] = [
    std::time::Duration::from_secs(2),
    std::time::Duration::from_secs(8),
    std::time::Duration::from_secs(30),
];

/// Bytes a token holds, about, in the code and prose a conflict is made of.
const BYTES_PER_TOKEN: u64 = 3;

/// Where a resolution is.
#[derive(Clone, Debug, PartialEq)]
pub enum Resolving {
    /// Asked: the conflicts are read, a model is reached.
    Asked,
    /// A file being resolved: its place among those a model resolves (from 1), their count, its
    /// path, and the model's id.
    File {
        at: usize,
        of: usize,
        path: String,
        model: String,
    },
    /// Every file resolved: the operation goes on, and the last line git or a hook wrote.
    Continuing(Option<String>),
    /// It ended.
    Done(Box<Resolved>),
}

/// Why a file stays in conflict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Left {
    /// Not text.
    Binary,
    /// Text, but not UTF-8.
    Encoding,
    /// It could not be read.
    Unreadable,
    /// No conflict block in it (deleted on one side, edited by hand): the user's to settle.
    NoBlocks,
    /// Larger than any model at hand reads at once.
    TooLarge,
    /// The model left a conflict, or kept a marker.
    Unresolved,
    /// It changed since it was read (edited by hand, the operation given up): left as it is.
    Changed,
    /// Written, but git did not add it, in its words.
    Git(String),
    /// The model declined, in its words.
    Refused(String),
    /// The resolution was stopped before it.
    Stopped,
}

/// How a resolution ended.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    /// The files resolved and added, from the top.
    pub files: Vec<String>,
    /// The conflicts they held.
    pub conflicts: usize,
    /// The files left in conflict, and why.
    pub left: Vec<(String, Left)>,
    /// For a sync, the files no model settled kept both ways (`alpaa_git::keep_both`): each one,
    /// and the remote's version beside it (None: one side had deleted it, the other's kept).
    pub both: Vec<(String, Option<String>)>,
    /// The model that resolved the most files (its connector and id), when one answered.
    pub pick: Option<Pick>,
    /// The operation went on, or git's words why not (a rebase stopped on its next commit);
    /// None when it waits (a file left, stopped, nothing resolved).
    pub continued: Option<Result<(), alpaa_git::GitError>>,
    /// Stopped by the user: what was resolved stays.
    pub stopped: bool,
    /// Why it stopped early, when something needs the user (signed out, a limit...).
    pub failure: Option<Failure>,
    /// What puts the repository back as it was before (Undo); None when nothing was changed.
    pub undo: Option<Op>,
    /// HEAD before the resolution: what a resolved file is shown against.
    pub before: Option<String>,
}

/// What a sync's resolution needs (the panel's has none): the remote's name, for the versions
/// kept beside (None: nothing is kept both ways), and the record of what its integration left
/// (`alpaa_git::record`), which each file a1pa writes joins at once, noted with the sync
/// (`noted`): giving the integration up takes those back and keeps everything else.
pub(crate) struct ForSync<'a> {
    pub remote: Option<&'a str>,
    pub record: &'a mut Option<alpaa_git::Record>,
    pub noted: &'a (dyn Fn(Option<&alpaa_git::Record>) + Sync),
    /// Set when someone staged or unstaged a path meanwhile (an agent's turn, the user): the
    /// operation does not go on, which would commit their work into it, and is given up instead.
    pub others: &'a std::sync::atomic::AtomicBool,
}

impl ForSync<'_> {
    /// a1pa wrote `bytes` at `path` (from the repository's top) in `folder`'s repository, and
    /// staged it when `added`: both its own, noted at once. Under the repository's lock, before
    /// anyone else stages it.
    async fn wrote(&mut self, folder: &Path, path: &str, bytes: &[u8], added: bool) {
        if let Some(record) = self.record.as_mut() {
            record.wrote(path, bytes);
            if added {
                record.staged(folder, &[path]).await;
            }
        }
        (self.noted)(self.record.as_ref());
    }

    /// a1pa kept `paths` both ways in the repository at `root` (each as git wrote it, added):
    /// its own, noted at once.
    async fn kept(&mut self, root: &Path, paths: &[&str]) {
        if let Some(record) = self.record.as_mut() {
            for p in paths {
                record.wrote_at(root, p);
            }
            record.staged(root, paths).await;
        }
        (self.noted)(self.record.as_ref());
    }
}

impl Inner {
    /// The models that may resolve conflicts, preferred first: the conversation's own (at its
    /// normal speed), then those of a commit message.
    fn resolve_picks(&self, conversation: Option<&str>) -> Vec<Pick> {
        let own = conversation
            .and_then(|id| self.pick_of(id))
            .map(|p| crate::redirect::resolve_inner(self, &p).unwrap_or(p))
            .filter(|p| self.provider(&p.connector).is_some())
            .map(|p| Pick { speed: None, ..p });
        // A handful of picks, gathered once per resolution.
        let mut picks: Vec<Pick> = own.into_iter().collect();
        for p in self.commit_picks(conversation) {
            if !picks.contains(&p) {
                picks.push(p);
            }
        }
        picks
    }

    /// Whether `pick` reads `request` and has room left for its answer (half its window).
    fn fits(&self, pick: &Pick, request: &str) -> bool {
        self.provider(&pick.connector).is_some_and(|p| {
            let window = p.caps(&pick.model).context.saturating_mul(BYTES_PER_TOKEN);
            (request.len() + SYSTEM.len()) as u64 <= window / 2
        })
    }
}

impl Engine {
    /// Resolves the conflicts of `folder`'s repository; it tells where it is as
    /// `GitUpdate::Resolve`, each update with the number this answers. One asked again replaces
    /// the one running.
    pub fn resolve_conflicts(&self, folder: PathBuf, conversation: Option<String>) -> u64 {
        let stop = CancellationToken::new();
        // A handle on the same token: the folder's map stops it, the task watches it.
        let resolution = self.inner.git.start_resolving(&folder, stop.clone());
        let at = resolution.at;
        // A share of the engine's state for the task that resolves.
        let inner = Arc::clone(&self.inner);
        self.inner.rt.spawn(async move {
            let send = |r: Resolving| {
                let _ = inner.events.send(EngineEvent::Git {
                    // Each update names its folder (a small path, per update).
                    folder: folder.clone(),
                    update: GitUpdate::Resolve(at, r),
                });
            };
            let done = resolve(&inner, &folder, conversation.as_deref(), None, &stop, &send).await;
            // The look first: the outcome is shown over the repository as it now is.
            let probe = inner.probe_git(&folder).await;
            let _ = inner.events.send(EngineEvent::Git {
                // Owned: the event outlives the task's folder.
                folder: folder.clone(),
                update: GitUpdate::Probe(probe),
            });
            send(Resolving::Done(Box::new(done)));
            inner.git.end_resolving(&resolution);
        });
        at
    }

    /// Stops the resolution running in `folder`'s repository (what is resolved stays: Undo takes
    /// it back), and a sync at work there, at whatever step (its integration taken back).
    pub fn stop_resolving(&self, folder: &Path) {
        self.inner.git.stop_resolving(folder);
        self.inner.stop_sync(folder);
    }
}

/// Keeps the repository, reads its conflicts, has each file resolved in turn, and goes on with
/// the operation once none is left. For a sync (`sync`), a file no model settles (a binary, one
/// a side deleted, one a model left or refused) is kept both ways rather than left in
/// conflict, each file a1pa writes joins the sync's record, and an operation that stops again
/// (a rebase on its next commit) is recorded anew.
pub(crate) async fn resolve(
    inner: &Arc<Inner>,
    folder: &Path,
    conversation: Option<&str>,
    mut sync: Option<ForSync<'_>>,
    stop: &CancellationToken,
    send: &(impl Fn(Resolving) + Sync),
) -> Resolved {
    let mut out = Resolved {
        files: Vec::new(),
        conflicts: 0,
        left: Vec::new(),
        both: Vec::new(),
        pick: None,
        continued: None,
        stopped: false,
        failure: None,
        undo: None,
        before: None,
    };
    send(Resolving::Asked);
    let picks = inner.resolve_picks(conversation);
    if picks.is_empty() {
        out.failure = Some(Failure::NoConnector);
        return out;
    }
    // Two actions on a repository never overlap: git's reads and writes wait for each other.
    let lock = inner.git.of(folder);
    let read = async {
        let _guard = lock.lock().await;
        let snapshot = alpaa_git::snapshot(folder).await?;
        let conflicts = alpaa_git::conflicts(folder).await?;
        Ok::<_, alpaa_git::GitError>((snapshot, conflicts))
    };
    let (mut snapshot, conflicts) = match read.await {
        Ok(read) => read,
        Err(e) => {
            // Git's words, said once.
            out.failure = Some(Failure::Git(e.to_string()));
            return out;
        }
    };
    // Owned: the outcome outlives the snapshot's borrow.
    out.before = Some(snapshot.head_sha().to_string());
    // Each path below is copied into the outcome, which outlives the conflicts read.
    let (todo, skipped): (Vec<&ConflictFile>, Vec<&ConflictFile>) =
        conflicts.files.iter().partition(|f| f.skip.is_none());
    for f in skipped {
        let why = match f.skip {
            Some(Skip::Binary) => Left::Binary,
            Some(Skip::Encoding) => Left::Encoding,
            Some(Skip::Unreadable) => Left::Unreadable,
            _ => Left::NoBlocks,
        };
        out.left.push((f.path.clone(), why));
    }
    // How many files each model resolved, to name the one that did most.
    let mut by: Vec<(Pick, usize)> = Vec::new();
    let of = todo.len();
    for (k, file) in todo.iter().enumerate() {
        if stop.is_cancelled() || out.failure.is_some() {
            out.stopped |= stop.is_cancelled();
            out.left.push((file.path.clone(), Left::Stopped));
            continue;
        }
        let (request, spread) = prompt::prompt(&conflicts, file);
        // The models that read this file at once, in their order.
        let fit: Vec<Pick> = picks
            .iter()
            .filter(|p| inner.fits(p, &request))
            // Cloned: the file's own list (a few short strings each).
            .cloned()
            .collect();
        if fit.is_empty() {
            out.left.push((file.path.clone(), Left::TooLarge));
            continue;
        }
        let asking = |model: &str| {
            send(Resolving::File {
                at: k + 1,
                of,
                // Owned: the update outlives the file read.
                path: file.path.clone(),
                model: model.to_string(),
            })
        };
        let answer = tokio::select! {
            a = ask(inner, &fit, conversation, &request, &spread, &asking) => a,
            _ = stop.cancelled() => {
                out.stopped = true;
                out.left.push((file.path.clone(), Left::Stopped));
                continue;
            }
        };
        let (pick, text) = match answer {
            Ok(answer) => answer,
            Err(Failure::Refused(why)) => {
                out.left.push((file.path.clone(), Left::Refused(why)));
                continue;
            }
            // Too long an answer for every model at hand: the file's, not the others'.
            Err(Failure::Cut) => {
                out.left.push((file.path.clone(), Left::TooLarge));
                continue;
            }
            Err(f) => {
                out.failure = Some(f);
                out.left.push((file.path.clone(), Left::Stopped));
                continue;
            }
        };
        let found = prompt::answers(&text, &file.blocks);
        let Some(all) = found.into_iter().collect::<Option<Vec<String>>>() else {
            out.left.push((file.path.clone(), Left::Unresolved));
            continue;
        };
        let fixed = alpaa_git::resolved(&file.text, &file.blocks, &all);
        let written = {
            let _guard = lock.lock().await;
            let written =
                alpaa_git::write_resolved(&conflicts.root, &file.path, &file.text, &fixed).await;
            // Its own write, and its own add, joined to the sync's record before anyone else
            // stages it.
            if let Some(s) = sync.as_mut()
                && let Ok(w @ (Written::Added | Written::NotAdded(_))) = &written
            {
                let added = matches!(w, Written::Added);
                s.wrote(folder, &file.path, fixed.as_bytes(), added).await;
            }
            written
        };
        match written {
            Ok(Written::Added) => {
                snapshot.wrote(&file.path, fixed.as_bytes());
                out.files.push(file.path.clone());
                out.conflicts += file.blocks.len();
                match by.iter_mut().find(|(p, _)| *p == pick) {
                    Some((_, n)) => *n += 1,
                    None => by.push((pick, 1)),
                }
            }
            Ok(Written::Changed) => out.left.push((file.path.clone(), Left::Changed)),
            Ok(Written::NotAdded(e)) => {
                // Written all the same: Undo puts back what it held, and giving up a sync's
                // integration takes it back as a1pa's own.
                snapshot.wrote(&file.path, fixed.as_bytes());
                out.left.push((file.path.clone(), Left::Git(e.to_string())));
            }
            Err(alpaa_git::GitError::Conflicts) => {
                out.left.push((file.path.clone(), Left::Unresolved))
            }
            Err(e) => out.left.push((file.path.clone(), Left::Git(e.to_string()))),
        }
    }
    // The first of those that resolved the most.
    let most = by.iter().map(|(_, n)| *n).max().unwrap_or(0);
    out.pick = by.into_iter().find(|(_, n)| *n == most).map(|(p, _)| p);
    if let Some(s) = sync.as_mut()
        && let Some(remote) = s.remote
        && !out.stopped
        && out.failure.is_none()
    {
        let _guard = lock.lock().await;
        keep_left(&conflicts.root, remote, &mut out, s).await;
    }
    let settled = !out.files.is_empty() || !out.both.is_empty();
    let _guard = lock.lock().await;
    // Their work never goes into a1pa's commit: a path staged by someone else since the record
    // holds the operation, given up by the sync, which keeps that work.
    if let Some(s) = sync.as_ref()
        && let Some(record) = s.record.as_ref()
        && out.left.is_empty()
        && settled
        && !out.stopped
        && record.staged_by_others(folder).await
    {
        s.others.store(true, std::sync::atomic::Ordering::Relaxed);
        return out;
    }
    if out.left.is_empty() && settled && !out.stopped {
        // The panel shows the files as resolved while the operation goes on (a hook of the
        // user's may take a while), never the conflicts it stopped on.
        let probe = inner.probe_git(folder).await;
        inner.tell_repo(&conflicts.root, &GitUpdate::Probe(probe));
        send(Resolving::Continuing(None));
        let live = |p: Progress| {
            if let Progress::Line(line) = p {
                send(Resolving::Continuing(Some(line)));
            }
        };
        // A sync's going on, until what it left is recorded, is a step a1pa closing lets end.
        let _critical = sync.is_some().then(|| inner.git.critical());
        // What it moves and leaves is noted (HEAD, branches, files, even when it stops again on
        // the next commit): Undo takes that back too.
        out.continued = Some(snapshot.go_on(folder, &live).await);
        // Stopped again on its next commit (a rebase): what it left now is the sync's record,
        // taken before anyone else writes. Stopped where it was (a merge a hook would not
        // commit), the record it has stays, a1pa's own writes and adds in it. Git still at work
        // past its time: nothing to record yet (what it writes is nobody's).
        let past_time = matches!(out.continued, Some(Err(alpaa_git::GitError::Timeout)));
        if let Some(s) = sync.as_mut()
            && !past_time
            && let Ok(Some(record)) = alpaa_git::record(folder).await
            && s.record.as_ref().is_none_or(|was| !was.same_stop(&record))
        {
            *s.record = Some(record);
            (s.noted)(s.record.as_ref());
        }
    }
    if snapshot.changed() {
        out.undo = Some(Op::Restore(Arc::new(snapshot)));
    }
    out
}

/// The files left that nothing else settles, kept both ways (`alpaa_git::keep_both`): moved
/// from `left` to `both`, both versions a1pa's own writes in the sync's record; one that changed
/// since it was read, a model stopped, git's or the system's refusal, stays left.
async fn keep_left(root: &Path, remote: &str, out: &mut Resolved, sync: &mut ForSync<'_>) {
    let left = std::mem::take(&mut out.left);
    for (path, why) in left {
        let undecided = matches!(
            why,
            Left::Binary
                | Left::Encoding
                | Left::NoBlocks
                | Left::TooLarge
                | Left::Unresolved
                | Left::Refused(_)
        );
        if !undecided {
            out.left.push((path, why));
            continue;
        }
        match alpaa_git::keep_both(root, &path, remote).await {
            Ok(beside) => {
                // As git wrote them, under the lock: nobody else wrote since.
                match beside.as_deref() {
                    Some(b) => sync.kept(root, &[path.as_str(), b]).await,
                    None => sync.kept(root, &[path.as_str()]).await,
                }
                out.both.push((path, beside));
            }
            Err(e) => out.left.push((path, Left::Git(e.to_string()))),
        }
    }
}

/// Asks the models in turn for `request` (its context `spread`), an outage tried again a few
/// rounds: the model that answered and its answer, or why none did (what needs the user most).
async fn ask(
    inner: &Arc<Inner>,
    picks: &[Pick],
    conversation: Option<&str>,
    request: &str,
    spread: &Spread,
    asking: &impl Fn(&str),
) -> Result<(Pick, String), Failure> {
    let mut round = 0;
    loop {
        let mut worst: Option<Failure> = None;
        for pick in picks {
            asking(&pick.model);
            let ask = Ask {
                // Cloned: the call owns its pick (a few short strings).
                pick: pick.clone(),
                // Allocated: the call owns its prompt and its block.
                system: SYSTEM.into(),
                blocks: vec![Block::new(request, false)],
                imgs: Vec::new(),
                tools: None,
                // The user waits on it: a rejection fails it at once.
                foreground: true,
            };
            // Where its context goes, told to the conversation whose folder it is (cloned: each
            // try's spread is its own, a few numbers).
            let weighed = conversation.map(|id| Weighed {
                id,
                spread: spread.clone(),
            });
            // The answer is never shown as it streams: only the files are.
            match ask_once(inner, ask, conversation, weighed, &|_: Option<&str>| {}).await {
                // Cloned: the outcome names the model that answered (a few short strings).
                Ok(text) => return Ok((pick.clone(), text)),
                // A refusal is the file's: the next model is not asked to do what one declined.
                Err(Failure::Refused(why)) => return Err(Failure::Refused(why)),
                Err(f) => {
                    if worst.as_ref().is_none_or(|w| f.weight() > w.weight()) {
                        worst = Some(f);
                    }
                }
            }
        }
        match (worst.unwrap_or(Failure::Down), ROUNDS.get(round)) {
            (Failure::Down, Some(wait)) => {
                tokio::time::sleep(*wait).await;
                round += 1;
            }
            (failure, _) => return Err(failure),
        }
    }
}

#[cfg(test)]
mod tests;
