//! a1pa's own copy of Git for Windows (docs/CONNECTORS.md §6.10). Coding agents run their
//! commands in Bash by default; where the machine has no Git Bash, a1pa installs one, in the
//! background and without a question (the user's request, which stands for this network call):
//! Git for Windows' portable package, from its official releases, checked against the size and
//! SHA-256 pinned here (`steps`) before anything in it runs, unpacked in the machine's own data
//! folder (never roamed), with no administrator rights, no PATH change and nothing written to the
//! system. The user's own Git for Windows, when there is one, always comes first, and the copy
//! then goes (hundreds of megabytes).
//!
//! While it comes, Claude Code runs in PowerShell (`shell`) and one calm line in the settings
//! says so; a failed try is made again later and blocks nothing. The copy follows a1pa's
//! updates: a newer a1pa pins a newer package, fetched in the background and put in place at the
//! next start, when nothing of the old copy can run: never in the middle of a call, never with a
//! question.

pub(crate) mod steps;

#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub(crate) use steps::{home, place, same as same_digest, settle_at_start};

use crate::{Engine, EngineEvent, Inner};

/// Git for Windows' release whose portable package a1pa installs.
pub const VERSION: &str = "2.56.0.windows.4";

/// Git Bash, as the settings show it under the agents' shell. Copied: it is kept in the engine
/// and each event carries its own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GitBash {
    /// On the machine: the user's Git for Windows, or a1pa's copy; or of no concern here (not
    /// Windows).
    #[default]
    Ready,
    /// Not on the machine: a1pa fetches its copy, `got` bytes of `of` so far.
    Fetching { got: u64, of: u64 },
    /// Fetched and checked: being unpacked.
    Unpacking,
    /// The last try failed; another comes later.
    Failed { why: Why },
    /// Not on the machine, and nothing comes: PowerShell is chosen, or Git for Windows has no
    /// portable package for this processor.
    Missing,
}

/// Why a try failed, said in the interface's language (`shell::said`). Copied with the state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Why {
    /// The network's words.
    Network(String),
    /// The package is not the one published (its size or its SHA-256).
    Fingerprint,
    /// The system's words (a file, a program that could not start).
    System(String),
    /// The package unpacked without what Git Bash needs.
    Unpacked,
    /// Git for Windows' setup step did not finish.
    Setup,
    /// A step took far longer than it ever does.
    Slow,
}

/// What the engine keeps of it.
#[derive(Default)]
pub(crate) struct Keeper {
    state: parking_lot::Mutex<GitBash>,
    /// The app asked for it (`Engine::keep_git_bash`): an engine under test fetches nothing.
    allowed: AtomicBool,
    /// A try runs: one at a time in this process.
    busy: AtomicBool,
    /// Tries failed in a row, for the wait before the next.
    failed: AtomicU32,
    /// Tries started: a retry that wakes after another started stays asleep.
    started: AtomicU64,
    /// A scenario pretends the state (`A1PA_GIT_BASH`): nothing is fetched, nothing changes it.
    pretended: AtomicBool,
}

impl Engine {
    /// Git Bash, as the settings show it.
    pub fn git_bash(&self) -> GitBash {
        // Copied: a small value, read out of the lock.
        self.inner.git_bash.state.lock().clone()
    }

    /// From now on, installs a1pa's own Git Bash where the agents need it and the machine has
    /// none, now and whenever the setting asks for it (the app passes it once its window is
    /// shown). Asked again, it changes nothing. A scenario pretends instead (`A1PA_GIT_BASH`:
    /// `missing`, `fetching`, `unpacking`, `failed`) and fetches nothing, as does a scripted run.
    /// Never blocks.
    pub fn keep_git_bash(&self) {
        let keeper = &self.inner.git_bash;
        if self.inner.pretend.get().is_some() {
            if let Some(state) = pretended(std::env::var("A1PA_GIT_BASH").ok().as_deref()) {
                keeper.pretended.store(true, Ordering::SeqCst);
                self.inner.tell_git_bash(state);
            }
            return;
        }
        if std::env::var_os("A1PA_SCRIPT").is_some_and(|s| !s.is_empty()) {
            return;
        }
        if !keeper.allowed.swap(true, Ordering::SeqCst) {
            ensure(&self.inner);
        }
    }
}

/// The state a scenario pretends, as `A1PA_GIT_BASH` names it.
fn pretended(said: Option<&str>) -> Option<GitBash> {
    Some(match said? {
        "missing" => GitBash::Missing,
        "fetching" => GitBash::Fetching {
            got: 23_500_000,
            of: 60_087_472,
        },
        "unpacking" => GitBash::Unpacking,
        "failed" => GitBash::Failed {
            // Allocated: the pretended words, once.
            why: Why::Network("error sending request: connection refused".into()),
        },
        _ => return None,
    })
}

impl Inner {
    /// Git Bash's state from now on, told to every front end when it changed: under the lock, so
    /// two changes are told in the order they were made.
    pub(crate) fn tell_git_bash(&self, state: GitBash) {
        let mut now = self.git_bash.state.lock();
        if *now == state {
            return;
        }
        // Copied: kept here, and the event carries its own.
        *now = state.clone();
        self.emit(EngineEvent::GitBash(state));
    }

    /// Looks for Git Bash again (`shell::look`), and says what was found: ready where it is,
    /// missing where it is not and no try runs or failed. Outside Windows, nothing to say.
    pub(crate) fn look_for_bash(&self) {
        crate::shell::look(&self.paths.data);
        self.tell_bash_found();
    }

    /// Startup variant reusing the `PATH` scan from `own_git::settle_at_start`.
    pub(crate) fn look_for_bash_with(&self, users: Option<std::path::PathBuf>, git_on_path: bool) {
        crate::shell::look_with(&self.paths.data, users, git_on_path);
        self.tell_bash_found();
    }

    fn tell_bash_found(&self) {
        let keeper = &self.git_bash;
        if !cfg!(windows) || keeper.pretended.load(Ordering::SeqCst) {
            return;
        }
        // One look at a time: the state it tells is the one it saw.
        let mut now = keeper.state.lock();
        let next = if crate::shell::found().is_some() {
            GitBash::Ready
        } else if keeper.busy.load(Ordering::SeqCst) || matches!(*now, GitBash::Failed { .. }) {
            return;
        } else {
            GitBash::Missing
        };
        if *now != next {
            // Copied: kept here, and the event carries its own.
            *now = next.clone();
            self.emit(EngineEvent::GitBash(next));
        }
    }
}

/// Starts a try where one is needed and allowed, unless one runs; a failed one is tried again
/// later (`retry_after`), as long as the engine lives and no other try started meanwhile.
pub(crate) fn ensure(inner: &Arc<Inner>) {
    let keeper = &inner.git_bash;
    if !cfg!(windows)
        || !keeper.allowed.load(Ordering::SeqCst)
        || keeper.pretended.load(Ordering::SeqCst)
        || inner.leaving()
        || keeper.busy.swap(true, Ordering::SeqCst)
    {
        return;
    }
    let this = keeper.started.fetch_add(1, Ordering::SeqCst) + 1;
    // Shared with the try, which outlives this call.
    let owned = Arc::clone(inner);
    inner.rt.spawn(async move {
        let inner = owned;
        let result = steps::try_install(&inner).await;
        inner.git_bash.busy.store(false, Ordering::SeqCst);
        if inner.leaving() {
            return;
        }
        match result {
            Ok(placed) => {
                inner.git_bash.failed.store(0, Ordering::SeqCst);
                inner.look_for_bash();
                if placed {
                    // Claude Code gets Git Bash from its next call.
                    inner.rebuild_providers();
                }
            }
            Err(why) => {
                tracing::warn!("a1pa's Git Bash: {why:?}");
                let n = inner.git_bash.failed.fetch_add(1, Ordering::SeqCst) + 1;
                inner.tell_git_bash(GitBash::Failed { why });
                let weak = Arc::downgrade(&inner);
                drop(inner);
                tokio::time::sleep(retry_after(n)).await;
                if let Some(inner) = weak.upgrade()
                    && inner.git_bash.started.load(Ordering::SeqCst) == this
                {
                    ensure(&inner);
                }
            }
        }
    });
}

/// The wait before trying again, after `failed` tries in a row: soon, then less often.
fn retry_after(failed: u32) -> Duration {
    Duration::from_secs(match failed {
        0 | 1 => 10 * 60,
        2 => 30 * 60,
        _ => 60 * 60,
    })
}
