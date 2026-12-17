//! The imports: one at a time, in the order asked, on the engine's runtime (`run` does one). What
//! is asked stays in `import.json` until it is done, so an import cut short (a crash, a quit) goes
//! on at the next start, from where each conversation stopped.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};

use super::detect::{self, Measured};
use super::write::Known;
use super::{ImportView, Running, What};
use crate::Inner;

/// The file of what is asked and of the options, in the data folder.
const FILE: &str = "import.json";

/// What outlives a run: the option, what is asked and not done, the sessions found empty.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    tools: bool,
    queue: VecDeque<What>,
    /// Sessions that hold nothing to import, at the length they had then.
    empty: HashMap<String, u64>,
}

struct State {
    kept: Kept,
    view: ImportView,
    running: bool,
    measured: Measured,
}

pub(crate) struct Importer {
    /// The folder holding `.claude`, `.codex`, `.gemini` and `.unii`.
    pub home: RwLock<PathBuf>,
    file: PathBuf,
    state: Mutex<State>,
    /// Stops the import running (the user's stop, or the quit).
    stop: Arc<AtomicBool>,
    /// The app quits: nothing more starts, what is asked stays for the next start.
    quit: AtomicBool,
    /// What the window shows, each time it changes (the latest only: progress is a state).
    told: tokio::sync::watch::Sender<ImportView>,
    /// Every conversation the import knows of, listed without importing (`listing`).
    pub listing: super::listing::Lister,
}

/// What tests set: see `tests_home` (always on in this crate's own tests).
struct TestHomes {
    on: bool,
    by_data: Vec<(PathBuf, PathBuf)>,
}

static TEST_HOMES: Mutex<TestHomes> = Mutex::new(TestHomes {
    on: cfg!(test),
    by_data: Vec::new(),
});

/// For tests only, in any crate that starts an engine. The machine's home is the user's: a test
/// must neither scan it (slow, and different on every machine) nor import from it, and an
/// import resumed at start would read it before the test could point the engine elsewhere
/// (`Engine::set_import_home`). From now on, an engine on the data folder `data` starts on
/// `home`, and any other on a folder that does not exist.
pub fn tests_home(data: &Path, home: Option<PathBuf>) {
    let mut t = TEST_HOMES.lock();
    t.on = true;
    if let Some(home) = home {
        // Owned: the list outlives the test's borrow; a few paths per test process.
        t.by_data.push((data.to_path_buf(), home));
    }
}

/// The user's home: `A1PA_IMPORT_HOME` if set (demos, copies), else the system's.
fn home(paths: &crate::config::Paths) -> PathBuf {
    let data = paths.data.as_path();
    {
        let t = TEST_HOMES.lock();
        if t.on {
            // A copy: the importer owns its home, and the list stays for the next engine.
            return t.by_data.iter().rev().find(|(d, _)| d == data).map_or_else(
                || std::env::temp_dir().join("a1pa-tests-have-no-home"),
                |(_, h)| h.clone(),
            );
        }
    }
    if let Some(h) = std::env::var_os("A1PA_IMPORT_HOME").filter(|h| !h.is_empty()) {
        return PathBuf::from(h);
    }
    // A scenario (a capture, a demo) never reads the user's sessions, not even at its first
    // scan: its home is a folder of its own throwaway data, empty (`Engine::pretend` too).
    if std::env::var_os("A1PA_SCENARIO").is_some_and(|s| !s.is_empty()) {
        return data.join(crate::user_mcp::PRETEND_HOME);
    }
    // The home these paths reach: never the user's in a test (`Paths::in_dir`).
    paths.home().unwrap_or_default()
}

impl Importer {
    pub fn new(paths: &crate::config::Paths) -> Importer {
        let data = paths.data.as_path();
        let file = data.join(FILE);
        let kept: Kept = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let view = ImportView {
            tools: kept.tools,
            queued: kept.queue.iter().cloned().collect(),
            ..Default::default()
        };
        let told = tokio::sync::watch::Sender::new(view.clone());
        Importer {
            home: RwLock::new(home(paths)),
            file,
            state: Mutex::new(State {
                kept,
                view,
                running: false,
                measured: HashMap::new(),
            }),
            stop: Arc::new(AtomicBool::new(false)),
            quit: AtomicBool::new(false),
            told,
            listing: super::listing::Lister::new(),
        }
    }

    pub fn view(&self) -> ImportView {
        self.state.lock().view.clone()
    }

    pub fn watch(&self) -> tokio::sync::watch::Receiver<ImportView> {
        self.told.subscribe()
    }

    pub(super) fn tools(&self) -> bool {
        self.state.lock().kept.tools
    }

    pub(super) fn stop_flag(&self) -> Arc<AtomicBool> {
        self.stop.clone()
    }

    /// The sessions known to hold nothing to import, at the length they had then.
    pub(super) fn empty(&self) -> HashMap<String, u64> {
        self.state.lock().kept.empty.clone()
    }

    pub(super) fn found_empty(&self, key: &str, len: u64) {
        self.state.lock().kept.empty.insert(key.to_string(), len);
    }

    /// Runs `f` with the compressed logs' lengths measured so far (kept for the next look).
    pub(super) fn measuring<T>(&self, f: impl FnOnce(&mut Measured) -> T) -> T {
        let mut measured = std::mem::take(&mut self.state.lock().measured);
        let out = f(&mut measured);
        self.state.lock().measured = measured;
        out
    }

    /// The import running's progress, for the next time it is told.
    pub(super) fn progress(&self, done: usize, total: usize, messages: u64) {
        if let Some(r) = self.state.lock().view.running.as_mut() {
            (r.done, r.total, r.messages) = (done, total, messages);
        }
    }
}

pub(super) fn emit(inner: &Inner) {
    let view = inner.import.view();
    super::listing::follow(inner, &view);
    inner.import.told.send_if_modified(|v| {
        let changed = *v != view;
        *v = view;
        changed
    });
}

fn save(inner: &Inner) {
    let bytes = serde_json::to_vec(&inner.import.state.lock().kept);
    match bytes {
        Ok(b) => inner.saver.put(inner.import.file.clone(), b),
        Err(e) => tracing::error!("import: {e}"),
    }
}

/// Sources `keys` left out of the imports from now on: their conversations were deleted for good
/// (`purge`), the user's choice, as the trash's is. Kept as sessions holding nothing at any
/// length: a few dozen bytes each in `import.json`.
pub(crate) fn left_out(inner: &Inner, keys: Vec<String>) {
    if keys.is_empty() {
        return;
    }
    {
        let mut st = inner.import.state.lock();
        for key in keys {
            st.kept.empty.insert(key, u64::MAX);
        }
    }
    save(inner);
}

/// The conversations imported before, by their source's key.
pub(super) fn known(inner: &Inner) -> HashMap<String, Known> {
    inner
        .convs
        .lock()
        .list()
        .into_iter()
        .filter_map(|m| {
            let src = m.src?;
            Some((
                src.key.clone(),
                Known {
                    id: m.id,
                    src,
                    trashed: m.trashed.is_some(),
                },
            ))
        })
        .collect()
}

/// At start: the local sources are looked at (a listing, file sizes: the settings show them at
/// once), and what was asked and not done goes on.
pub(crate) fn resume(inner: &Arc<Inner>) {
    scan(inner);
    if !inner.import.state.lock().kept.queue.is_empty() {
        start(inner);
    }
}

pub(crate) fn scan(inner: &Arc<Inner>) {
    let inner = inner.clone();
    inner.rt.clone().spawn(async move {
        let me = inner.clone();
        let _ = tokio::task::spawn_blocking(move || rescan(&me)).await;
        emit(&inner);
    });
}

/// Looks at the local sources again (a blocking thread).
fn rescan(inner: &Inner) {
    let home = inner.import.home.read().clone();
    let known = known(inner);
    let (empty, mut measured) = {
        let mut st = inner.import.state.lock();
        (st.kept.empty.clone(), std::mem::take(&mut st.measured))
    };
    let sources = detect::scan(&home, &known, &empty, &mut measured);
    let mut st = inner.import.state.lock();
    st.measured = measured;
    // A look at a folder no longer the one to look at (tests, demos move it) tells nothing.
    if *inner.import.home.read() == home {
        st.view.sources = sources;
        st.view.scanned = true;
    }
}

pub(crate) fn push(inner: &Arc<Inner>, what: What) {
    {
        let mut st = inner.import.state.lock();
        let running = st.view.running.as_ref().map(|r| &r.what);
        if running == Some(&what) || st.kept.queue.contains(&what) {
            return;
        }
        st.kept.queue.push_back(what);
        st.view.queued = st.kept.queue.iter().cloned().collect();
    }
    save(inner);
    start(inner);
    emit(inner);
}

pub(crate) fn stop(inner: &Arc<Inner>) {
    {
        let mut st = inner.import.state.lock();
        if !st.running {
            return;
        }
        st.kept.queue.clear();
        st.view.queued.clear();
    }
    inner.import.stop.store(true, Ordering::Relaxed);
    save(inner);
    emit(inner);
}

/// At quit: the import running stops where it is, and stays asked for (the next start goes on).
pub(crate) fn halt(inner: &Arc<Inner>) {
    inner.import.quit.store(true, Ordering::Relaxed);
    inner.import.stop.store(true, Ordering::Relaxed);
}

pub(crate) fn set_tools(inner: &Arc<Inner>, on: bool) {
    {
        let mut st = inner.import.state.lock();
        st.kept.tools = on;
        st.view.tools = on;
    }
    save(inner);
    emit(inner);
}

/// The conversations the last import made, given up: an undo puts them in the trash, and the
/// outcome it undoes is no longer told.
pub(crate) fn take_created(inner: &Arc<Inner>) -> Vec<String> {
    let ids = {
        let mut st = inner.import.state.lock();
        st.view.last.take().map(|o| o.created).unwrap_or_default()
    };
    emit(inner);
    ids
}

fn start(inner: &Arc<Inner>) {
    {
        let mut st = inner.import.state.lock();
        if st.running {
            return;
        }
        st.running = true;
    }
    inner.import.stop.store(false, Ordering::Relaxed);
    let inner = inner.clone();
    inner.rt.clone().spawn(async move { run(inner).await });
}

/// The queue, one import at a time, until it is empty.
async fn run(inner: Arc<Inner>) {
    loop {
        let what = {
            let mut st = inner.import.state.lock();
            match st.kept.queue.front().cloned() {
                Some(w) if !inner.import.quit.load(Ordering::Relaxed) => {
                    // A stop ends the import it was pressed for; what was asked after it goes.
                    inner.import.stop.store(false, Ordering::Relaxed);
                    st.view.running = Some(Running {
                        what: w.clone(),
                        done: 0,
                        total: 0,
                        messages: 0,
                    });
                    st.view.queued = st.kept.queue.iter().skip(1).cloned().collect();
                    w
                }
                _ => {
                    st.running = false;
                    st.view.running = None;
                    st.view.queued = st.kept.queue.iter().cloned().collect();
                    break;
                }
            }
        };
        emit(&inner);
        let outcome = super::run::one(&inner, &what).await;
        {
            let mut st = inner.import.state.lock();
            // Done (or given up on a problem): it no longer waits. The user's stop cleared the
            // queue; a quit leaves it, for the next start.
            let quit = inner.import.quit.load(Ordering::Relaxed);
            if !quit && st.kept.queue.front() == Some(&what) {
                st.kept.queue.pop_front();
            }
            // Copied: the list says how an import of picked conversations ended.
            st.view.last = Some(outcome.clone());
        }
        save(&inner);
        super::listing::ended(&inner, &outcome);
    }
    let me = inner.clone();
    let _ = tokio::task::spawn_blocking(move || rescan(&me)).await;
    inner.emit_conversations();
    emit(&inner);
}
