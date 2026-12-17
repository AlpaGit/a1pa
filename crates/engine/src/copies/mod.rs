//! A git working copy per conversation (`git worktree`), made only on the user's gesture ("Work in
//! a copy", offered and never ticked in advance, before anything is said): the conversation works
//! there instead of the repository, on a branch of its own that follows nothing, so that several
//! agents can work on one repository at once without stepping on each other. The copy lies in the
//! machine's own data folder (never roamed), grouped by repository
//! (`copies/<repository>-<hash>/<name>`), born under a name drawn at random that no copy, branch
//! or conversation uses; the first turn names its branch (`naming`). Before its setup it gets the
//! untracked files `.worktreeinclude` names (`.env`), never over a file it has; then the setup
//! commands of `.a1pa/worktree.toml`, read as committed at its base (`setup`). When the last
//! conversation working in it goes to the trash, its cleanup runs and it goes, but only once its
//! branch keeps everything it holds (nothing uncommitted, its HEAD on the branch) and nothing runs
//! in it (a turn, a background job, its setup): work of the user's is never removed (`life`).
//! Undo makes it again on its branch. One copy operation at a time.
//!
//! Three ways to make one (`CopyFrom`): a new branch from the base; a branch that exists (a
//! local one, else the remote's, followed); a pull request's head (its forge's CLI names its
//! branch, git fetches it). A pull request from a fork holds its setup until the user says so
//! (`WorkCopy::held`): its code is a stranger's. A copy on a new branch integrates into its base
//! branch from the git panel, while its repository has that branch checked out
//! (`Inner::probe_git`); with the setting on (`tidy_copies`), a copy whose pull request was seen
//! open then merged, or just integrated, is tidied (`tidy`). At the start, copies left behind are
//! made again or removed (`tidy`).
//!
//! What it came from is in the conversation's meta (`Meta::copy`): the repository, the copy's
//! own folder, the branch, the base and its commit. The conversation's first folder is the copy,
//! or the same subfolder of it as in the repository. A new conversation started from it works in
//! the repository (`outside`), and the folders it lists among the recent ones are the
//! repository's.

mod life;
mod naming;
pub mod said;
pub(crate) mod setup;
mod tidy;
mod ways;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::{Engine, Inner};

/// One copy operation at a time in the process (making, removing, making again): a quick Undo
/// never finds a copy half removed, and two gestures never make two copies.
static BUSY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Where a conversation's copy comes from. Cloned with the meta it is part of.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkCopy {
    /// The repository it was made from (its root).
    pub repo: PathBuf,
    /// The copy's own folder (its root): the only folder a copy operation touches.
    pub path: PathBuf,
    /// The copy's branch.
    pub branch: String,
    /// What it was made from (`origin/main`, `main`), and that commit: its setup and cleanup are
    /// read there, whatever the name points at since.
    pub base: String,
    #[serde(default)]
    pub at: String,
    /// Its branch was named from the first message (else it still has the name drawn at random).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub named: bool,
    /// Made on a branch that existed, or a pull request's: its pull and push go to its remote,
    /// it is never renamed nor integrated.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub given: bool,
    /// The pull request seen open for its branch (made from it, or seen in the git panel): its
    /// merge may tidy the copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr: Option<u64>,
    /// Its setup waits for the user's word: a pull request from a fork, whose code is a
    /// stranger's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
    /// Its setup began and has not ended yet: one cut by a1pa closing runs again at the start.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unprepared: bool,
    /// Its removal was cut short (a file held open) when its conversations went to the trash:
    /// the start finishes it, Undo makes the copy whole again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
}

impl crate::conversations::Meta {
    /// The copy this conversation works in: its record, while its first folder is in that copy.
    /// A conversation set to work elsewhere by hand keeps a record that says nothing more (put
    /// back by Undo, its folder works in the copy again).
    pub fn in_copy(&self) -> Option<&WorkCopy> {
        self.copy.as_ref().filter(|c| {
            self.folders
                .first()
                .is_some_and(|f| within(f, &c.path).is_some())
        })
    }

    /// Whether one of its folders is in the copy in `path` (a branch of the conversation that
    /// made it, a conversation it started, one carried on from it: each works there too).
    pub(crate) fn works_in(&self, path: &Path) -> bool {
        self.folders.iter().any(|f| within(f, path).is_some())
    }
}

impl WorkCopy {
    /// The branch its work integrates into: its base's (`origin/main` integrates into `main`),
    /// for a copy made on a new branch; None for one made on a branch that existed, or from a
    /// detached HEAD.
    pub fn target_branch(&self) -> Option<&str> {
        let b = self.base.strip_prefix("origin/").unwrap_or(&self.base);
        (!self.given && !b.is_empty() && b != "HEAD").then_some(b)
    }
}

/// How a copy is made. Cloned: a command's argument.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CopyFrom {
    /// A new branch from the base.
    #[default]
    New,
    /// A branch that exists: a local one, else the remote's of that name.
    Branch(String),
    /// A pull request's head, by its number.
    Pr(u64),
}

/// A copy made, and the setup steps that failed, said under the composer. Cloned: a command's
/// answer, said where it was asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Made {
    pub copy: WorkCopy,
    pub failed: Vec<StepFailed>,
}

/// A setup step that did not go through: its line (the file's name when the file cannot be read),
/// why, and the last line it wrote on its error stream. Each interface says it in its own
/// language (`said::step`). Cloned with what it is part of (`Made`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepFailed {
    pub line: String,
    pub why: StepWhy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
}

/// What a copy's work nobody asked for (Undo, the start) came to, said under the composer of its
/// conversations (`EngineEvent::CopyAside`). Cloned: an event's part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Aside {
    /// Its setup ran, and these steps failed.
    Setup(Vec<StepFailed>),
    /// It could not be made again (given back by Undo): git's words.
    NotMadeAgain(String),
}

impl Aside {
    /// A setup's outcome (None: one ran already, nothing to say).
    pub(crate) fn of(failed: Option<Vec<StepFailed>>) -> Aside {
        Aside::Setup(failed.unwrap_or_default())
    }
}

/// Why a setup step did not go through.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepWhy {
    /// It ended with this code (None: ended by a signal).
    Exit(Option<i32>),
    /// It ran past its time and was ended.
    TooLong,
    /// It could not start: the system's words.
    Start(String),
    /// `.a1pa/worktree.toml` could not be read: the reader's words.
    Unreadable(String),
    /// The setup stopped on its way (a fault of a1pa's): what was left did not run.
    Lost,
}

/// Why a copy could not be made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CopyFailed {
    /// The conversation has no folder, or its first one is in no git repository.
    NotRepo,
    /// The repository has no commit yet: nothing to copy.
    NoCommit,
    /// Something was said in it already: its agent's work would stay behind.
    Said,
    /// No branch of that name, locally nor on the remote.
    NoBranch(String),
    /// The pull request could not be read from the forge.
    Forge(crate::forge::ForgeError),
    /// Git's own words (none: no answer came).
    Git(String),
}

/// What the copies keep in memory.
#[derive(Default)]
pub(crate) struct Kept {
    /// The copies left behind with work in them that no conversation alive works in: found at
    /// the start, or kept when their conversation went to the trash (the palette names them).
    pub(crate) left: Mutex<Vec<PathBuf>>,
    /// The copies whose setup runs: never removed meanwhile.
    pub(crate) preparing: Mutex<HashSet<PathBuf>>,
}

impl Engine {
    /// Conversation `id` works in a copy of the repository of its first folder from now on, made
    /// as `from` says, in the data folder. Answers the copy and its setup's failures, or why it
    /// could not be made (said where it was asked). The conversation's other folders stay.
    pub fn work_in_copy(
        &self,
        id: &str,
        from: CopyFrom,
    ) -> impl Future<Output = Result<Made, CopyFailed>> + Send + use<> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // Shared with the task, which outlives this call; the id owned for it.
        let (inner, id) = (Arc::clone(&self.inner), id.to_string());
        self.inner.rt.spawn(async move {
            let _ = tx.send(make(&inner, &id, from).await);
        });
        // The runtime gone before it answered: nothing was made.
        async move {
            rx.await
                .unwrap_or_else(|_| Err(CopyFailed::Git(String::new())))
        }
    }

    /// The setup conversation `id`'s copy held for the user's word (a pull request from a fork)
    /// runs now: the steps that failed. Nothing for a copy that holds none, or whose setup runs
    /// already.
    pub fn prepare_copy(
        &self,
        id: &str,
    ) -> impl Future<Output = Result<Vec<StepFailed>, CopyFailed>> + Send + use<> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // Shared with the task, which outlives this call; the id owned for it.
        let (inner, id) = (Arc::clone(&self.inner), id.to_string());
        self.inner.rt.spawn(async move {
            let _ = tx.send(prepare_held(&inner, &id).await);
        });
        // The runtime gone before it answered: nothing ran.
        async move {
            rx.await
                .unwrap_or_else(|_| Err(CopyFailed::Git(String::new())))
        }
    }
}

/// Makes conversation `id`'s copy (`Engine::work_in_copy`); one it has already is the answer
/// (asked twice, or sent again to the next host).
async fn make(inner: &Arc<Inner>, id: &str, from: CopyFrom) -> Result<Made, CopyFailed> {
    let _busy = BUSY.lock().await;
    // Copied: read out of the list's lock.
    let (first, copy) = match inner.convs.lock().get(id) {
        Some(m) => (m.folders.first().cloned(), m.in_copy().cloned()),
        None => return Err(CopyFailed::NotRepo),
    };
    if let Some(copy) = copy {
        return Ok(Made {
            copy,
            failed: Vec::new(),
        });
    }
    let first = first.ok_or(CopyFailed::NotRepo)?;
    if inner.chat(id).await.is_some_and(|c| c.mem.count() > 0) {
        return Err(CopyFailed::Said);
    }
    let repo = match alpaa_git::probe(&first).await {
        alpaa_git::Probe::Repo(s) => s.root,
        alpaa_git::Probe::Error(words) => return Err(CopyFailed::Git(words)),
        alpaa_git::Probe::NoGit => return Err(CopyFailed::Git(said::no_git().into())),
        _ => return Err(CopyFailed::NotRepo),
    };
    // A home kept in git (its dotfiles) is no project to copy: the folder is on its own there,
    // as in the list (`sections::project_key`).
    // Owned: the lookup it comes from is dropped at once.
    let home = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf());
    if home.is_some_and(|h| within(&h, &repo).is_some_and(|rel| rel.as_os_str().is_empty())) {
        return Err(CopyFailed::NotRepo);
    }
    let (path, name) = naming::place(inner, &repo).await;
    let made = match from {
        CopyFrom::New => ways::new_branch(&repo, path, &name).await?,
        CopyFrom::Branch(branch) => ways::on_branch(&repo, path, &branch).await?,
        CopyFrom::Pr(number) => ways::on_pr(&repo, path, number).await?,
    };
    // Something said meanwhile (the fetch and checkout take a while): its turn works in the
    // repository, so the copy is taken back, its new branch too; so too when the conversation
    // went to the trash meanwhile.
    let trashed = inner
        .convs
        .lock()
        .get(id)
        .is_none_or(|m| m.trashed.is_some());
    if trashed || inner.chat(id).await.is_some_and(|c| c.mem.count() > 0) {
        let _ = alpaa_git::worktree::remove(&repo, &made.path).await;
        if !made.given {
            alpaa_git::worktree::drop_if_merged(&repo, &made.branch).await;
        }
        return Err(CopyFailed::Said);
    }
    // Written as soon as the copy is there, before its setup: a message sent meanwhile works in
    // the copy, never in the repository.
    inner.convs.lock().update(id, |m| {
        // Each folder of the repository becomes the same subfolder of the copy, the others stay:
        // the agent never edits the user's own tree beside its copy. Owned: the meta keeps them.
        m.folders = m
            .folders
            .iter()
            .map(|f| match within(f, &repo) {
                Some(rel) if rel.as_os_str().is_empty() => made.path.clone(),
                Some(rel) => made.path.join(rel),
                None => f.clone(),
            })
            .collect();
        // Cloned: the meta keeps it, the answer says it. Its setup runs from here on (none
        // while held): a1pa closing meanwhile prepares it at the next start.
        m.copy = Some(WorkCopy {
            unprepared: !made.held,
            ..made.clone()
        });
    });
    inner.emit_conversations();
    // The setup may run for minutes: other copies, the trash and Undo do not wait on it (a copy
    // whose setup runs is never removed meanwhile: `Kept::preparing`).
    drop(_busy);
    let failed = match made.held {
        true => Vec::new(),
        // A new copy: no setup runs in it yet.
        false => setup::prepare(inner, &made).await.unwrap_or_default(),
    };
    Ok(Made { copy: made, failed })
}

/// `Engine::prepare_copy`: the held setup runs, then the copy holds nothing more (a setup cut by
/// a closing app is offered again).
async fn prepare_held(inner: &Arc<Inner>, id: &str) -> Result<Vec<StepFailed>, CopyFailed> {
    // Copied: read out of the list's lock.
    let copy = inner
        .convs
        .lock()
        .get(id)
        .and_then(|m| m.in_copy().cloned());
    let Some(copy) = copy.filter(|c| c.held) else {
        return Ok(Vec::new());
    };
    // Copied: the setup runs on the copy as it will be, holding nothing (the meta keeps `held`
    // until it ran).
    let mut ready = copy.clone();
    ready.held = false;
    let Some(failed) = setup::prepare(inner, &ready).await else {
        // Asked twice (another interface): answered once the setup under way is done.
        while inner.copies.preparing.lock().contains(&copy.path) {
            tokio::time::sleep(life::LOOK).await;
        }
        return Ok(Vec::new());
    };
    // Every conversation in that copy holds nothing more (a branch of it too).
    inner.on_copy(&copy.path, |c| c.held = false);
    inner.emit_conversations();
    Ok(failed)
}

/// Where `folder` lies within `repo`, as a relative path (empty: the root itself; None: not
/// within it), read part by part: git writes `C:/x` where Windows writes `C:\x`, and Windows
/// compares without case.
pub(crate) fn within(folder: &Path, repo: &Path) -> Option<PathBuf> {
    let mut parts = folder.components();
    for r in repo.components() {
        if !parts.next().is_some_and(|f| same_part(&f, &r)) {
            return None;
        }
    }
    // Owned: the subfolder, once.
    Some(parts.as_path().to_path_buf())
}

/// Whether `a` and `b` name the same folder, part by part: git writes `C:/x` where Windows
/// writes `C:\x`, and Windows names a folder in any case.
pub(crate) fn same_place(a: &Path, b: &Path) -> bool {
    let (mut a, mut b) = (a.components(), b.components());
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) if same_part(&x, &y) => {}
            _ => return false,
        }
    }
}

fn same_part(a: &std::path::Component, b: &std::path::Component) -> bool {
    match cfg!(windows) {
        true => a.as_os_str().eq_ignore_ascii_case(b.as_os_str()),
        false => a == b,
    }
}

/// `folders` as a conversation started from one working in `copy` gets them, and as the recent
/// folders list them: a folder within the copy is the same place in its repository (the copy is
/// its conversation's; another one starting there would work beside it, unseen).
pub fn outside(folders: &[PathBuf], copy: Option<&WorkCopy>) -> Vec<PathBuf> {
    folders
        .iter()
        // Copied: the list handed out owns its paths (a few).
        .map(|f| {
            copy.and_then(|c| in_repo(f, c))
                .unwrap_or_else(|| f.clone())
        })
        .collect()
}

/// `folder` as the same place in `copy`'s repository; None when it is not within the copy.
pub(crate) fn in_repo(folder: &Path, copy: &WorkCopy) -> Option<PathBuf> {
    let rel = within(folder, &copy.path)?;
    Some(match rel.as_os_str().is_empty() {
        // Owned: the folder handed out.
        true => copy.repo.clone(),
        // Allocated: as above.
        false => copy.repo.join(rel),
    })
}

impl Inner {
    /// `change` made to the record of the copy in `path` in each conversation that keeps it (in
    /// the trash too, a branch of it too); a meta it leaves as it was is not written.
    pub(crate) fn on_copy(&self, path: &Path, change: impl Fn(&mut WorkCopy)) {
        // Owned: the ids outlive the list's lock (a few).
        let ids: Vec<String> = self
            .convs
            .lock()
            .iter()
            .filter(|m| m.copy.as_ref().is_some_and(|c| c.path == path))
            .filter(|m| {
                m.copy.as_ref().is_some_and(|c| {
                    // Copied: to see whether the change changes anything (a few paths).
                    let mut changed = c.clone();
                    change(&mut changed);
                    changed != *c
                })
            })
            .map(|m| m.id.clone())
            .collect();
        for id in &ids {
            self.convs.lock().update(id, |m| {
                // Looked at again under the lock: a record that moved meanwhile is left be.
                if let Some(c) = m.copy.as_mut().filter(|c| c.path == path) {
                    change(c);
                }
            });
        }
    }

    /// The copy whose own folder is `root` (as git writes it), that a conversation alive works
    /// in.
    pub(crate) fn copy_at(&self, root: &Path) -> Option<WorkCopy> {
        self.convs
            .lock()
            .iter()
            .filter(|m| m.trashed.is_none())
            .filter_map(|m| m.in_copy())
            .find(|c| within(root, &c.path).is_some_and(|rel| rel.as_os_str().is_empty()))
            // Copied: read out of the list's lock.
            .cloned()
    }

    /// `folders` for a new conversation: each within a copy a conversation alive works in is the
    /// same place in its repository (`outside`).
    pub(crate) fn outside_copies(&self, folders: Vec<PathBuf>) -> Vec<PathBuf> {
        folders
            .into_iter()
            // Each folder in its long form, as git names it (`long_path`).
            .map(|f| crate::long_path::long(&f))
            .map(|f| match self.copy_at_folder(&f) {
                Some(c) => in_repo(&f, &c).unwrap_or(f),
                None => f,
            })
            .collect()
    }

    /// Folders read from elsewhere (where a CLI worked) as the user should be offered them: one in
    /// a copy as its repository's, the copies of conversations in the trash too; one in a copy no
    /// conversation names left out (a1pa's own place, never the user's folder); each once.
    pub(crate) fn outside_all(&self, folders: Vec<PathBuf>) -> Vec<PathBuf> {
        let copies = crate::own_git::place(&self.paths.data).join("copies");
        let convs = self.convs.lock();
        // Allocated: the folders handed out, a few.
        let mut out: Vec<PathBuf> = Vec::with_capacity(folders.len());
        for f in folders {
            let mapped = convs
                .iter()
                .filter_map(|m| m.copy.as_ref())
                .find_map(|c| in_repo(&f, c));
            let f = match mapped {
                Some(repo) => repo,
                None if within(&f, &copies).is_some() => continue,
                None => f,
            };
            if !out.contains(&f) {
                out.push(f);
            }
        }
        out
    }

    /// Waits, before a call of conversation `id`, until the copy it works in is there: one that
    /// went is made again at the start (`copies_at_start`, which holds the copies' lock from the
    /// start on), else the conversation goes back to its repository. Nothing to wait for most
    /// often: one file check.
    pub(crate) async fn copy_ready(&self, id: &str) {
        // Gone, or marked as lacking files (a removal cut short): the start makes it whole.
        let gone = self
            .convs
            .lock()
            .get(id)
            .and_then(|m| m.in_copy())
            .is_some_and(|c| c.cut || !c.path.exists());
        if gone {
            drop(BUSY.lock().await);
        }
    }

    /// The copy a conversation alive works in that holds `folder` (its root, or a folder in it).
    pub(crate) fn copy_at_folder(&self, folder: &Path) -> Option<WorkCopy> {
        self.convs
            .lock()
            .iter()
            .filter(|m| m.trashed.is_none())
            .filter_map(|m| m.in_copy())
            .find(|c| within(folder, &c.path).is_some())
            // Copied: read out of the list's lock.
            .cloned()
    }

    /// A folder's repository looked at; a copy made on a new branch says what it has to
    /// integrate into its base branch, while its repository has that branch checked out
    /// (`Status::integrable`: the git panel's Integrate).
    pub(crate) async fn probe_git(&self, folder: &Path) -> alpaa_git::Probe {
        let mut probe = alpaa_git::probe(folder).await;
        if let alpaa_git::Probe::Repo(s) = &mut probe
            && let alpaa_git::Head::Branch(own) = &s.head
            && let Some(copy) = self.copy_at(&s.root)
            && let Some(into) = copy.target_branch()
        {
            s.integrable = alpaa_git::worktree::integration_into(&copy.repo, own, into, &copy.at)
                .await
                .unwrap_or(0);
        }
        probe
    }

    /// Pull request `number` of the copy in `root` was seen in `state`: an open one is kept as the
    /// copy's (its merge may tidy it); a merged one that was seen open tidies it, with the
    /// setting on, once the copy is neither ahead nor behind.
    pub(crate) async fn copy_pr_seen(
        self: &Arc<Self>,
        root: &Path,
        number: u64,
        state: crate::forge::PrState,
    ) {
        use crate::forge::PrState;
        let Some(copy) = self.copy_at(root) else {
            return;
        };
        match state {
            PrState::Open | PrState::Draft if copy.pr != Some(number) => {
                self.on_copy(&copy.path, |c| c.pr = Some(number));
            }
            PrState::Merged if copy.pr == Some(number) && self.config.read().tidy_copies() => {
                let in_sync = match alpaa_git::probe(&copy.path).await {
                    alpaa_git::Probe::Repo(s) => s.ahead == 0 && s.behind == 0,
                    _ => false,
                };
                self.tidy_copy(copy.path, in_sync, None);
            }
            _ => {}
        }
    }
}

/// The folder where `repo`'s copies lie: `copies/<repository's name>-<hash of its path>` in the
/// machine's own data folder, so two repositories of one name keep theirs apart.
pub(crate) fn group_of(data: &Path, repo: &Path) -> PathBuf {
    use sha2::Digest;
    let hash = sha2::Sha256::digest(repo.to_string_lossy().as_bytes());
    let name = repo
        .file_name()
        .map_or_else(|| "repo".into(), |n| n.to_string_lossy());
    let slug = naming::slug(&name, 32);
    // Allocated: the folder's name, once per copy.
    crate::own_git::place(data).join("copies").join(format!(
        "{}-{:02x}{:02x}{:02x}{:02x}",
        if slug.is_empty() { "repo" } else { &slug },
        hash[0],
        hash[1],
        hash[2],
        hash[3]
    ))
}

#[cfg(test)]
mod tests;
