//! What turns left heavy in a conversation's repository, and its last commit when it carries far
//! more than usual (item 50 of the list of reprises, docs/GIT.md §7). Weighed off the panel's way
//! when it looks (at most every `EVERY`, and after each action of the user's), told to the window
//! as `GitUpdate::Weighed` when it changed. A row says which conversation left it only on proof:
//! a call of one that works in the repository names it (`proof`). An entry put aside
//! (`Op::SetAside`) waits in the git folder for its Undo, then goes on to the system's trash
//! (`trash`); one a1pa left there when it quit goes on at the next look.

mod proof;
#[cfg(all(windows, not(test)))]
mod recycle;
mod trash;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

pub use alpaa_git::{Heavy, HeavyKind, Unusual};

use crate::git::GitUpdate;

/// A panel's look within this long of the last weighing leaves it as it was: a folder is walked
/// at most this often unless the user acts.
const EVERY: Duration = Duration::from_secs(120);
/// How long an entry put aside waits in the git folder for its Undo before it goes on to the
/// system's trash: the notice's 5 seconds, and Ctrl+Z a while after.
pub(crate) const UNDO_FOR: Duration = Duration::from_secs(60);

/// A repository weighed, as the git panel shows it: its heavy rows (the heaviest first), how many
/// past them, and its last commit when it is unusual.
// Clone: the event that tells it carries it, and the engine keeps what it told.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Weighed {
    pub rows: Vec<Leftover>,
    pub past: usize,
    pub unusual: Option<Unusual>,
    /// Entries put aside that the system's trash would not take: how many stay in the git
    /// folder, what they weigh, and where they are (`trash`).
    pub kept: usize,
    pub kept_bytes: u64,
    pub kept_at: Option<std::path::PathBuf>,
}

/// A heavy entry, and the conversation one of whose calls names it (its id), when one does.
// Clone: a part of `Weighed`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leftover {
    pub heavy: Heavy,
    pub by: Option<String>,
}

/// Each folder's weighing, as last looked at. Shared: a look lands from the runtime.
#[derive(Default)]
pub(crate) struct Weights(Mutex<HashMap<PathBuf, Seen>>);

#[derive(Default)]
struct Seen {
    /// When the last look began; one runs; one was asked meanwhile.
    at: Option<Instant>,
    running: bool,
    again: bool,
    /// What the window was told last; forgotten after an action of the user's, whose look is
    /// always told (the window hid a row it put aside, which a failure leaves in place).
    told: Option<Weighed>,
    /// Who names each entry, by its path: a journal is read once per entry (the conversation
    /// that left it stays the same as it grows).
    named: HashMap<String, Option<String>>,
    /// What the last commit carries, weighed once for its id.
    carried: Option<alpaa_git::Carried>,
}

impl Weights {
    /// A look at `folder` to begin now: none while one runs (asked again once it lands, when
    /// `asked`), nor within `EVERY` of the last unless `asked`.
    fn begin(&self, folder: &Path, asked: bool) -> bool {
        let mut seen = self.0.lock();
        // Owned: the map keeps the folder, copied the first time only.
        let s = seen.entry(folder.to_path_buf()).or_default();
        if s.running {
            s.again |= asked;
            return false;
        }
        if !asked && s.at.is_some_and(|at| at.elapsed() < EVERY) {
            return false;
        }
        if asked {
            s.told = None;
        }
        s.running = true;
        s.at = Some(Instant::now());
        true
    }

    /// Who names each of `rows`, as already found (None: not read yet). Owned: read out of the
    /// lock, one place per row.
    fn named(&self, folder: &Path, rows: &[Heavy]) -> Vec<Option<Option<String>>> {
        let seen = self.0.lock();
        let named = seen.get(folder).map(|s| &s.named);
        rows.iter()
            .map(|h| {
                named
                    .and_then(|n| n.get(h.path.as_str()))
                    // Cloned: a conversation's id, out of the lock.
                    .cloned()
            })
            .collect()
    }

    /// What the last commit carried at the last look. Cloned: out of the lock, to the look.
    fn carried(&self, folder: &Path) -> Option<alpaa_git::Carried> {
        self.0.lock().get(folder).and_then(|s| s.carried.clone())
    }

    /// A look landed: what it found kept, whether it changed, and whether to look again now.
    fn landed(
        &self,
        folder: &Path,
        w: &Weighed,
        carried: Option<alpaa_git::Carried>,
    ) -> (bool, bool) {
        let mut seen = self.0.lock();
        let s = seen.entry(folder.to_path_buf()).or_default();
        s.running = false;
        s.carried = carried;
        // What is no longer there is forgotten; what is, kept with who names it.
        s.named = w
            .rows
            .iter()
            // Cloned: the path and the id, once per row and look.
            .map(|l| (l.heavy.path.clone(), l.by.clone()))
            .collect();
        let changed = s.told.as_ref() != Some(w);
        if changed {
            // Cloned: what the window was told, to compare the next look with.
            s.told = Some(w.clone());
        }
        let again = std::mem::take(&mut s.again);
        if again {
            s.told = None;
            s.running = true;
            s.at = Some(Instant::now());
        }
        (changed, again)
    }
}

impl crate::Inner {
    /// Weighs `folder`'s repository off the panel's way (`asked`: after an action of the user's,
    /// whatever the last look), and tells the window when it changed.
    pub(crate) fn weigh(self: &Arc<Self>, folder: &Path, asked: bool) {
        if !self.weights.begin(folder, asked) {
            return;
        }
        // Shared with the look, which outlives this call; the folder owned by it.
        let (inner, folder) = (Arc::clone(self), folder.to_path_buf());
        self.rt.spawn(async move {
            loop {
                let (w, carried) = look(&inner, &folder).await;
                let (changed, again) = inner.weights.landed(&folder, &w, carried);
                if changed {
                    let _ = inner.events.send(crate::EngineEvent::Git {
                        // Owned: the event carries its folder.
                        folder: folder.clone(),
                        update: GitUpdate::Weighed(w),
                    });
                }
                if !again {
                    break;
                }
            }
        });
    }

    /// Entry `path` of `folder`'s repository was put aside with `stamp`: once its Undo has had
    /// its time, it goes on to the system's trash, unless it was brought back.
    pub(crate) fn trash_later(self: &Arc<Self>, folder: &Path, path: String, stamp: u64) {
        // Shared with the wait, which outlives this call; the folder owned by it.
        let (inner, folder) = (Arc::clone(self), folder.to_path_buf());
        self.rt.spawn(async move {
            // A played run marks it at once (it may end within the wait): never sent, and put
            // back by a run of the user's own.
            if trash::played() {
                if let Some(kept) = alpaa_git::aside_at(&folder, &path, stamp).await {
                    alpaa_git::mark_aside(&kept, alpaa_git::Mark::Played, true);
                }
                return;
            }
            tokio::time::sleep(UNDO_FOR).await;
            if let Some(at) = alpaa_git::trash_dir(&folder).await {
                trash::send_on(&folder, &path, stamp, inner.git.of(&at)).await;
            }
            // What the send left (a refusal) shows at once.
            inner.weigh(&folder, true);
        });
    }
}

/// One look at `folder`: its heavy entries and who names them, its last commit when unusual
/// (and what it carries, for the next look); and what a1pa left aside when it quit sent on to the
/// system's trash.
async fn look(inner: &Arc<crate::Inner>, folder: &Path) -> (Weighed, Option<alpaa_git::Carried>) {
    // A repository that holds the user's whole home, or a whole drive, is not looked at.
    if alpaa_git::top_of(folder)
        .await
        .is_none_or(|root| too_wide(&root))
    {
        return (Weighed::default(), None);
    }
    let now = chrono::Utc::now().timestamp();
    let known = inner.weights.carried(folder);
    // Where its entries wait: one lock for every folder of the repository (`trash::Lock`).
    let waiting = alpaa_git::trash_dir(folder).await;
    let swept = async {
        match &waiting {
            Some(at) => trash::sweep(folder, now, inner.git.of(at)).await,
            None => (0, 0),
        }
    };
    // Its git reads wait for an action at work in the repository, as every git of a1pa's there
    // does (`Git::of`): under Windows a git that reads the index keeps it from being replaced, and
    // one that opens it while it is replaced fails, so a sync's step could fail on a1pa's own
    // look. The walk that weighs what git listed reads the disk only: done once the lock is let
    // go, so that no action waits for a folder's size.
    let lock = inner.git.of(folder);
    let read = async {
        let (listed, unusual) = {
            let _guard = lock.lock().await;
            tokio::join!(
                alpaa_git::untracked(folder),
                alpaa_git::unusual(folder, now, known)
            )
        };
        let heavies = match listed {
            Ok(listed) => listed.weigh().await,
            Err(e) => Err(e),
        };
        (heavies, unusual)
    };
    let ((heavies, (unusual, carried)), (kept, kept_bytes)) = tokio::join!(read, swept);
    // A look git could not make shows nothing: the panel says git's words of its own look.
    let heavies = heavies.unwrap_or_default();
    let known = inner.weights.named(folder, &heavies.rows);
    // Borrowed: the rows no journal was read for yet, a few.
    let unknown: Vec<&Heavy> = heavies
        .rows
        .iter()
        .zip(&known)
        .filter(|(_, k)| k.is_none())
        .map(|(h, _)| h)
        .collect();
    let mut found = proof::names(inner, &heavies.root, &unknown)
        .await
        .into_iter();
    // The rows moved into the answer, each with who names it.
    let rows = heavies
        .rows
        .into_iter()
        .zip(known)
        .map(|(heavy, k)| {
            let by = match k {
                Some(by) => by,
                None => found.next().flatten(),
            };
            Leftover { heavy, by }
        })
        .collect();
    let kept_at = match kept {
        0 => None,
        _ => waiting,
    };
    let w = Weighed {
        rows,
        past: heavies.past,
        unusual,
        kept,
        kept_bytes,
        kept_at,
    };
    (w, carried)
}

/// A repository at the home folder (dotfiles kept in git) or at a drive's root holds every file
/// of the user's: nothing in it is a turn's leftover, and a walk would read the whole disk. The
/// home folder compared part by part, as the sync does: git writes `C:/x` where Windows writes
/// `C:\x`.
fn too_wide(root: &Path) -> bool {
    root.parent().is_none() || crate::git_sync::is_home(root)
}

#[cfg(test)]
mod tests;
