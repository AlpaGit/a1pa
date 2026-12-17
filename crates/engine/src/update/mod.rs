//! a1pa updates itself (docs/INTERFACE.md §7, "Mises à jour"). Two parts, each of use alone:
//!
//! - Knowing that a newer version is in place of the one running (`watch`), whoever put it
//!   there: the interfaces then offer to restart on it (the window's notice, the palette, the
//!   terminal's line). Nothing is looked at again and again: the system wakes a sleeping thread
//!   when the program's folder changes.
//! - The updater: a look a while after the start, then every few hours, never on an interface's
//!   thread, for a newer release of this build's line among the public releases on GitHub
//!   (`fetch`: no account, no token, asked only if it changed); downloaded in the background,
//!   checked against its SHA-256, and put in place by the Windows installer, which runs
//!   `tools/install.ps1` (the version before kept, the new one on trial: `versions`). A failed
//!   look breaks nothing: the settings say it in a line, and the next look comes at its time. A
//!   version put in place that did not start is never offered again.
//!
//! Only a build that carries its version, installed where the installer puts it, on Windows (the
//! one system with an installer yet) updates itself; the others say why in the settings.

mod fetch;
mod release;
pub mod said;
mod version;
mod watch;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub use version::shown as version_shown;

use crate::{Engine, EngineEvent, Inner};

/// The first look, a while after the window showed: never during the start.
const FIRST: Duration = Duration::from_secs(2 * 60);
/// The looks after it.
const EVERY: Duration = Duration::from_secs(4 * 60 * 60);
/// The look after one that found the release being made again.
const SOON: Duration = Duration::from_secs(10 * 60);
/// The file, in the machine's data folder, that names the version the updater put in place last:
/// a run older than it is the version before, back after that one did not start.
const INSTALLED: &str = "update-installed";

/// Where the updater stands, as the interfaces show it. Copied: kept in the engine, and each
/// event carries its own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Update {
    /// Not told yet.
    #[default]
    Quiet,
    /// This build does not update itself.
    Unavailable {
        why: Unable,
    },
    /// It updates itself; nothing looked at yet.
    Idle,
    Checking,
    /// The version running is the latest of its line.
    Latest,
    Fetching {
        version: String,
    },
    Installing {
        version: String,
    },
    /// A newer version is in place: restarting starts it. Its version when the updater put it
    /// there (an install by hand does not say it).
    Ready {
        version: Option<String>,
    },
    /// The last look failed; the next one comes at its time.
    Failed {
        why: Why,
    },
}

impl Update {
    pub fn ready(&self) -> bool {
        matches!(self, Update::Ready { .. })
    }
}

/// Why a build does not update itself. Copy: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unable {
    /// Built without its version, or run from its build folder.
    Dev,
    /// Not where an install is (a copy unzipped somewhere).
    Portable,
    /// No installer for this system yet.
    System,
}

/// Why a look failed. Copied with the state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Why {
    /// The network's words.
    Network(String),
    /// GitHub answered with this status.
    Http(u16),
    /// GitHub's limit of requests without an account is reached for now.
    Limited,
    /// GitHub's servers failed.
    Down,
    /// The installer is not the file the release's sums name.
    Fingerprint,
    /// The installer ended with this code (its log's end is in a1pa.log).
    Setup(i32),
    /// The system's words.
    System(String),
}

/// What the engine keeps of it.
#[derive(Default)]
pub(crate) struct Keeper {
    state: parking_lot::Mutex<Update>,
    /// The app asked for it (`Engine::keep_updated`): an engine under test looks at nothing.
    allowed: AtomicBool,
    /// This build updates itself (set once its place is known).
    updates: AtomicBool,
    /// A look runs: one at a time.
    busy: AtomicBool,
    /// A scenario pretends the state (`A1PA_UPDATE`): nothing is looked at.
    pretended: AtomicBool,
    /// The watch of the program's folder, stopped when the engine lets its folder go.
    watch: parking_lot::Mutex<Option<watch::Stop>>,
    /// The tag of the last answer that said nothing newer: the next look asks only if it changed.
    etag: parking_lot::Mutex<Option<String>>,
}

impl Engine {
    /// Where the updater stands.
    pub fn update(&self) -> Update {
        // Copied: a small value, read out of the lock.
        self.inner.update.state.lock().clone()
    }

    /// Whether the settings ask for the looks now and then, read in place.
    pub fn auto_update_setting(&self) -> bool {
        self.inner.config.read().auto_update()
    }

    /// From now on, knows when a newer version is put in place, and looks for one now and then
    /// when the setting asks for it (the app passes it once its window is shown). Asked again, it
    /// changes nothing. A scenario pretends instead (`A1PA_UPDATE`), as a scripted run looks at
    /// nothing. Never blocks: the program's place is read on a thread that may.
    pub fn keep_updated(&self) {
        let keeper = &self.inner.update;
        if self.inner.pretend.get().is_some() {
            if let Some(state) = pretended(std::env::var("A1PA_UPDATE").ok().as_deref()) {
                keeper.pretended.store(true, Ordering::SeqCst);
                if state != Update::Quiet && !matches!(state, Update::Unavailable { .. }) {
                    keeper.updates.store(true, Ordering::SeqCst);
                }
                self.inner.tell_update(state);
            }
            return;
        }
        if std::env::var_os("A1PA_SCRIPT").is_some_and(|s| !s.is_empty())
            || keeper.allowed.swap(true, Ordering::SeqCst)
        {
            return;
        }
        // Shared with the start, which outlives this call.
        let inner = Arc::clone(&self.inner);
        self.inner.rt.spawn_blocking(move || start(&inner));
    }

    /// Looks for a newer version now (the user's gesture), whatever the setting says.
    pub fn check_update(&self) {
        let keeper = &self.inner.update;
        if keeper.allowed.load(Ordering::SeqCst)
            && keeper.updates.load(Ordering::SeqCst)
            && !keeper.pretended.load(Ordering::SeqCst)
        {
            // Shared with the look, which outlives this call.
            let inner = Arc::clone(&self.inner);
            self.inner.rt.spawn(async move { look(&inner).await });
        }
    }
}

/// The state a scenario pretends, as `A1PA_UPDATE` names it.
fn pretended(said: Option<&str>) -> Option<Update> {
    // Allocated: the pretended words, once.
    Some(match said? {
        "ready" => Update::Ready {
            version: Some("0.1.0-dev.952".into()),
        },
        "idle" => Update::Idle,
        "latest" => Update::Latest,
        "fetching" => Update::Fetching {
            version: "0.1.0-dev.952".into(),
        },
        "portable" => Update::Unavailable {
            why: Unable::Portable,
        },
        "failed" => Update::Failed { why: Why::Limited },
        _ => return None,
    })
}

/// Where the program this process started from lives.
#[derive(Debug, PartialEq, Eq)]
enum Place {
    /// A build folder of cargo: nothing installs there.
    Build,
    /// Where the installer puts a1pa, or a folder it already keeps (its uninstaller there):
    /// watched, and updated.
    Install,
    /// A folder `tools/install.ps1` was told to use (the version before, or a trial, there):
    /// watched, never given to the installer, which would take the place of the real install.
    OwnFolder,
    /// Elsewhere: a copy unzipped somewhere.
    Portable,
}

/// The program's place, read on the disk (never on an interface's thread).
fn place_of(program: &Path) -> Place {
    let Some(dir) = program.parent() else {
        return Place::Portable;
    };
    if dir.join(".fingerprint").exists() {
        return Place::Build;
    }
    let default = std::env::var_os("LOCALAPPDATA")
        .map(|local| Path::new(&local).join("Programs").join("a1pa"));
    // Without case, as Windows compares names.
    let is_default = default.is_some_and(|d| d.as_os_str().eq_ignore_ascii_case(dir));
    if is_default || dir.join("uninstall").is_dir() {
        Place::Install
    } else if dir.join("previous").is_dir() || dir.join("trial").is_dir() {
        Place::OwnFolder
    } else {
        Place::Portable
    }
}

/// Once the window showed: where the program lives says what is watched and looked for.
fn start(inner: &Arc<Inner>) {
    let Some(program) = crate::versions::start_path() else {
        inner.tell_update(Update::Unavailable { why: Unable::Dev });
        return;
    };
    let place = place_of(program);
    if matches!(place, Place::Install | Place::OwnFolder) {
        follow(inner, program);
    }
    let why = match (place, version::own(), cfg!(windows)) {
        (Place::Build, _, _) | (_, None, _) => Unable::Dev,
        (_, _, false) => Unable::System,
        (Place::Portable | Place::OwnFolder, _, true) => Unable::Portable,
        (Place::Install, Some(_), true) => {
            inner.update.updates.store(true, Ordering::SeqCst);
            inner.tell_update(Update::Idle);
            every(inner);
            return;
        }
    };
    inner.tell_update(Update::Unavailable { why });
}

impl Inner {
    /// The updater's state from now on, told to every front end when it changed: under the lock,
    /// so two changes are told in the order they were made. Once a version is in place, only
    /// what says its version replaces it (a restart is what comes next).
    pub(crate) fn tell_update(&self, state: Update) {
        let mut now = self.update.state.lock();
        if *now == state || (now.ready() && !matches!(state, Update::Ready { version: Some(_) })) {
            return;
        }
        // Copied: kept here, and the event carries its own.
        *now = state.clone();
        self.emit(EngineEvent::Update(state));
    }

    /// The engine lets its folder go: the watch ends.
    pub(crate) fn stop_update(&self) {
        // Dropped, it stops.
        drop(self.update.watch.lock().take());
    }
}

/// Watches the folder of `program` until a newer version is in place there.
fn follow(inner: &Arc<Inner>, program: &'static Path) {
    let Some(dir) = program.parent() else {
        return;
    };
    let weak = Arc::downgrade(inner);
    let then = move || {
        if let Some(inner) = weak.upgrade() {
            inner.tell_update(Update::Ready { version: None });
        }
    };
    match watch::follow(dir, watch::QUIET, move || in_place(program), then) {
        Ok(stop) => *inner.update.watch.lock() = Some(stop),
        Err(e) => tracing::warn!("update: the program's folder is not watched: {e}"),
    }
}

/// Whether a newer version is in place of the one running: another file at `program`'s path,
/// and its version whole (its trial mark, written last, is there).
fn in_place(program: &Path) -> bool {
    let (Some(own), Some(dir), Some(name)) = (
        crate::versions::own_file(),
        program.parent(),
        program.file_name(),
    ) else {
        return false;
    };
    watch::replaced(own, program) && crate::versions::mark_of(dir, name).is_file()
}

/// The looks: the first a while after the start, then every few hours, each when the setting
/// asks for it, until a version is in place or the engine goes.
fn every(inner: &Arc<Inner>) {
    let weak = Arc::downgrade(inner);
    inner.rt.spawn(async move {
        let mut wait = FIRST;
        loop {
            tokio::time::sleep(wait).await;
            let Some(inner) = weak.upgrade() else {
                return;
            };
            if inner.leaving() || inner.update.state.lock().ready() {
                return;
            }
            let moving = inner.config.read().auto_update() && look(&inner).await;
            // Once soon after a release being made again, never twice in a row.
            wait = if moving && wait != SOON { SOON } else { EVERY };
        }
    });
}

/// One look, unless one runs or a version is in place already. True: the release was being made
/// again, a look again soon finds it.
async fn look(inner: &Arc<Inner>) -> bool {
    let keeper = &inner.update;
    if keeper.state.lock().ready() || keeper.busy.swap(true, Ordering::SeqCst) {
        return false;
    }
    let result = looked(inner).await;
    keeper.busy.store(false, Ordering::SeqCst);
    if inner.leaving() {
        return false;
    }
    let moving = result == Ok(fetch::Looked::Moving);
    if let Ok(fetch::Looked::Latest(etag)) = &result {
        // Copied: kept for the next look.
        keeper.etag.lock().clone_from(etag);
    }
    inner.tell_update(match result {
        Ok(fetch::Looked::Latest(_) | fetch::Looked::Moving) => Update::Latest,
        Ok(fetch::Looked::Installed(version)) => Update::Ready {
            version: Some(version),
        },
        Err(state) => {
            if let Update::Failed { why } = &state {
                tracing::warn!("update: a look failed: {why:?}");
            }
            state
        }
    });
    moving
}

async fn looked(inner: &Arc<Inner>) -> Result<fetch::Looked, Update> {
    let (Some(own), Some(folder)) = (
        version::own(),
        crate::versions::start_path().and_then(Path::parent),
    ) else {
        return Err(Update::Unavailable { why: Unable::Dev });
    };
    inner.tell_update(Update::Checking);
    // The machine's own data folder: never roamed with the profile.
    let place = crate::own_git::place(&inner.paths.data);
    // The version the updater put in place last, read on a thread that may block. Owned: the
    // path goes there.
    let file = place.join(INSTALLED);
    let declined = tokio::task::spawn_blocking(move || std::fs::read_to_string(file).ok())
        .await
        .ok()
        .flatten();
    // A version put in place here that this run is older than: it did not start.
    let declined = declined
        .as_deref()
        .map(str::trim)
        .filter(|v| version::Version::parse(v).is_some_and(|v| own.older_than(&v)));
    let stage = place.join("update");
    // Copied: the tag is read out of the lock, which is not held across the look.
    let etag = inner.update.etag.lock().clone();
    // Owned: the folder is moved into the installer's run.
    let folder: PathBuf = folder.to_path_buf();
    let result = fetch::look(
        &fetch::Web,
        &own,
        etag.as_deref(),
        declined,
        &stage,
        |state| inner.tell_update(state),
        move |setup| fetch::run_setup(setup, folder),
    )
    .await;
    if let Ok(fetch::Looked::Installed(version)) = &result {
        // Owned: the version goes to the thread that writes it (its folder made first).
        let (dir, version) = (place, version.clone());
        let _ = tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join(INSTALLED), version)
        })
        .await;
    }
    result
}
