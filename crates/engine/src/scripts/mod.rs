//! A project's scripts and services (item 21 of the list of reprises), declared in the file a
//! working copy reads (`copies::setup::FILE`, `.a1pa/worktree.toml`), beside its setup:
//!
//! ```toml
//! [scripts.test]
//! run = "cargo test --workspace"
//!
//! [scripts.web]
//! run = "npm run dev -- --port $A1PA_PORT"
//! service = true
//! health = "/healthz"
//! ```
//!
//! A script is a command that ends (tests, lint); a service runs until stopped (a dev server), on
//! a port of its own for its root, looked at for its health. The file is read in the working tree
//! of the folder it is in: the conversation's copy (`copies`), else its repository's root, else
//! the folder itself, each time a front end or an agent asks; a copy that holds a stranger's code
//! not let run yet (a pull request from a fork, `WorkCopy::held`) runs none. Each script runs at
//! most once at a time per root, in that root, in a shell with no window (`run`), and dies with
//! the app; its output (the end of it, `KEEP` bytes, `SENT` given at a time, each change
//! numbered) is kept in memory for the front ends and the agents. A service gets a port the
//! system gives, kept for its root while the app runs (`A1PA_PORT`, `A1PA_URL`, and its
//! neighbours' `A1PA_SERVICE_<NAME>_URL`); it is healthy once its port answers, or its `health`
//! path answers below 500. Nothing is written on disk.
//!
//! Every front end is told the runs as they change (`EngineEvent::Scripts`); the window shows
//! them in the git panel, the terminal in a dialog, the phone in a sheet; the agents have
//! `list_scripts`, `start_script` and `stop_script` (`prompt`), the last two not in Plan.

pub mod prompt;
mod run;
pub mod said;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::{Engine, EngineEvent, Inner};

/// The end of a run's output kept, in bytes.
pub(crate) const KEEP: usize = 64 << 10;
/// The end of it given at a time: far more than the dozen lines an interface shows.
pub(crate) const SENT: usize = 8 << 10;

/// A script as the file declares it. Cloned: each front end and each run keeps its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Script {
    pub name: String,
    /// The command, run in a shell.
    pub run: String,
    /// A long process, kept running, on a port of its own.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub service: bool,
    /// The path a service answers on when healthy (else its port answering is enough).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<String>,
}

/// Where a run stands. Cloned with the run it is part of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    /// At work; a service not answering yet.
    Running,
    /// A service answering.
    Healthy,
    /// A service that answered and no longer does, still running.
    Unhealthy,
    /// A service still running that never answered on its port (a watcher, a server on a port
    /// of its own).
    NoAnswer,
    /// Ended by itself, with its code (None: ended by a signal).
    Exited(Option<i32>),
    /// Ended by a stop.
    Stopped,
    /// It could not start: the system's words.
    Failed(String),
}

impl State {
    /// Whether it is still at work.
    pub fn running(&self) -> bool {
        matches!(
            self,
            State::Running | State::Healthy | State::Unhealthy | State::NoAnswer
        )
    }

    /// Whether it stands failed: it did not start, it ended with an error, or a service stopped
    /// answering. The same in every interface.
    pub fn failed(&self) -> bool {
        match self {
            State::Failed(_) | State::Unhealthy => true,
            State::Exited(Some(code)) => *code != 0,
            _ => false,
        }
    }
}

/// A script's last run in a root, as every front end is told it. Cloned: each front end keeps
/// the runs it was told.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    /// The folder it runs in: a copy's, a repository's root, or a folder.
    pub root: PathBuf,
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub service: bool,
    pub state: State,
    /// A service's port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// When it started (ms since the epoch): it tells one run from the next.
    pub started: i64,
}

/// What conversation `id`'s project declares, and the folder its scripts run in (each one's last
/// run there is told apart, `EngineEvent::Scripts`). Cloned: a command's answer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    pub root: PathBuf,
    pub scripts: Vec<Script>,
}

/// The end of a run's output as an interface reads it again: the number of its last change, and
/// its text only when it changed since the one the interface had. Cloned: a command's answer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Output {
    pub seq: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// Why no scripts are offered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unoffered {
    /// The conversation has no folder.
    NoFolder,
    /// Its copy holds a stranger's code not let run yet (a pull request from a fork).
    Held,
    /// The file could not be read: the reader's words.
    Unreadable(String),
    /// No script of that name.
    NoScript(String),
    /// a1pa could not read them now (it is closing): asked again, it may.
    NotNow,
}

/// The scripts' runs and ports, in memory.
#[derive(Default)]
pub(crate) struct Scripts {
    runs: Mutex<HashMap<(PathBuf, String), Arc<run::Live>>>,
    /// The port of each service, by root and name, kept while the app runs: its address stays
    /// the same from one start to the next.
    ports: Mutex<HashMap<(PathBuf, String), u16>>,
}

/// `.a1pa/worktree.toml`'s scripts, as read: each entry read alone, so one written wrong leaves
/// the others.
#[derive(Deserialize)]
struct File {
    #[serde(default)]
    scripts: std::collections::BTreeMap<String, toml::Value>,
}

#[derive(Deserialize)]
struct Declared {
    run: String,
    #[serde(default)]
    service: bool,
    #[serde(default)]
    health: Option<String>,
}

/// The scripts a file's text declares, in their names' order, or why it cannot be read (the
/// reader's own words). A script with nothing to run, a name that no line could show (empty, or
/// with a control character) and an entry written wrong are left out, said in the log.
pub(crate) fn declared(text: &str) -> Result<Vec<Script>, String> {
    let file: File = toml::from_str(text).map_err(|e| {
        // Allocated: the reader's reason on one line, once.
        let why = e.message().lines().collect::<Vec<_>>().join(", ");
        let line = e
            .span()
            .map(|s| text.get(..s.start).unwrap_or(text).lines().count().max(1));
        match line {
            Some(n) => format!("{why} (line {n})"),
            None => why,
        }
    })?;
    // Allocated: the scripts, a few, once per read.
    let mut out = Vec::new();
    for (name, value) in file.scripts {
        if name.trim().is_empty() || name.chars().any(char::is_control) {
            tracing::info!("scripts: a name no line could show left out");
            continue;
        }
        let d: Declared = match value.try_into() {
            Ok(d) => d,
            Err(e) => {
                tracing::info!("scripts: {name} left out: {}", e.message());
                continue;
            }
        };
        if d.run.trim().is_empty() {
            continue;
        }
        out.push(Script {
            name,
            run: d.run,
            service: d.service,
            health: d.health.filter(|h| !h.trim().is_empty()),
        });
    }
    Ok(out)
}

/// Whether `folder` is in `root` (or is it), as the system compares folders: the git panel shows
/// a project's scripts only for a folder in their root.
pub fn holds(root: &Path, folder: &Path) -> bool {
    crate::copies::within(folder, root).is_some()
}

/// Whether two folders are the same, as Windows compares them (without case) or as written.
fn same(a: &Path, b: &Path) -> bool {
    crate::copies::within(a, b).is_some_and(|rel| rel.as_os_str().is_empty())
}

/// A service's neighbour's address variable: `A1PA_SERVICE_<NAME>_URL`, its name in capitals,
/// what a variable cannot hold as `_`.
pub(crate) fn neighbour_var(name: &str) -> String {
    let upper: String = name
        .chars()
        .map(|c| match c.is_ascii_alphanumeric() {
            true => c.to_ascii_uppercase(),
            false => '_',
        })
        // Allocated: the variable's name, once per neighbour per start.
        .collect();
    format!("A1PA_SERVICE_{upper}_URL")
}

/// Where conversation `id`'s scripts run: the folder, its copy's repository (`A1PA_SOURCE`), and
/// whether that copy holds a stranger's code not let run yet.
struct Root {
    root: PathBuf,
    source: PathBuf,
    held: bool,
}

impl Inner {
    /// The folder conversation `id`'s scripts run in, and its copy's repository when it works in
    /// one; NoFolder without a folder.
    async fn script_root(&self, id: &str) -> Result<Root, Unoffered> {
        // Copied: read out of the list's lock.
        let (first, copy) = match self.convs.lock().get(id) {
            Some(m) => (m.folders.first().cloned(), m.in_copy().cloned()),
            None => (None, None),
        };
        if let Some(copy) = copy {
            return Ok(Root {
                root: copy.path,
                source: copy.repo,
                held: copy.held,
            });
        }
        let first = first.ok_or(Unoffered::NoFolder)?;
        let top = match self.pretend.get() {
            // A scenario's folders are not there: the folder itself.
            Some(_) => None,
            None => alpaa_git::top_of(&first).await,
        };
        // A home kept in git (its dotfiles) is no project: the folder is on its own there, as in
        // the list (`sections::project_key`).
        let home = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf());
        let root = match top {
            Some(top) if home.is_none_or(|h| !same(&h, &top)) => top,
            _ => first,
        };
        Ok(Root {
            // Copied: the root is also the repository its scripts know as their source.
            source: root.clone(),
            root,
            held: false,
        })
    }

    /// The scripts the file in `root` declares (none when there is no file); a held copy that
    /// declares some runs none.
    async fn declared_in(&self, root: &Root) -> Result<Vec<Script>, Unoffered> {
        let scripts = match self.pretend.get() {
            Some(_) => crate::demo::scripts(),
            None => {
                let file = root.root.join(crate::copies::setup::FILE);
                match tokio::fs::read_to_string(&file).await {
                    Ok(text) => declared(&text).map_err(Unoffered::Unreadable)?,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
                    // Allocated: the system's words, on a failure only.
                    Err(e) => return Err(Unoffered::Unreadable(e.to_string())),
                }
            }
        };
        if root.held && !scripts.is_empty() {
            return Err(Unoffered::Held);
        }
        Ok(scripts)
    }

    /// Script `name`'s run that conversation `id` reaches: in its copy, else in the deepest root
    /// that holds its first folder. Read without git, as often as an interface reads an output.
    fn run_for(&self, id: &str, name: &str) -> Option<Arc<run::Live>> {
        // Copied: read out of the list's lock.
        let (first, copy) = match self.convs.lock().get(id) {
            Some(m) => (
                m.folders.first().cloned(),
                m.in_copy().map(|c| c.path.clone()),
            ),
            None => (None, None),
        };
        let at = copy.or(first)?;
        let runs = self.scripts.runs.lock();
        runs.iter()
            .filter(|((root, n), _)| n == name && crate::copies::within(&at, root).is_some())
            .max_by_key(|((root, _), _)| root.components().count())
            .map(|(_, live)| Arc::clone(live))
    }

    /// Every run, as the front ends are told them.
    pub(crate) fn script_runs(&self) -> Vec<Run> {
        let mut runs: Vec<Run> = self
            .scripts
            .runs
            .lock()
            .values()
            // Copied: what the front ends are told (a few short strings a run).
            .map(|l| l.run.lock().clone())
            .collect();
        runs.sort_by(|a, b| (&a.root, &a.name).cmp(&(&b.root, &b.name)));
        runs
    }

    /// Tells every front end the runs as they stand.
    pub(crate) fn emit_scripts(&self) {
        self.emit(EngineEvent::Scripts(self.script_runs()));
    }

    /// The services that run now: they keep a1pa working once its window is closed.
    pub(crate) fn services_running(&self) -> usize {
        self.scripts
            .runs
            .lock()
            .values()
            .filter(|l| {
                let r = l.run.lock();
                r.service && r.state.running()
            })
            .count()
    }

    /// Whether a script runs in the folder `path` (a copy about to be removed waits for it).
    pub(crate) fn scripts_run_in(&self, path: &Path) -> bool {
        self.scripts
            .runs
            .lock()
            .iter()
            .any(|((root, _), live)| same(root, path) && live.run.lock().state.running())
    }

    /// The port of each service the file in `root` declares, given by the system the first time
    /// and kept while the app runs.
    fn ports_of(&self, root: &Path, scripts: &[Script]) -> Vec<(String, u16)> {
        let mut ports = self.scripts.ports.lock();
        // Allocated: a port per service, a few, once per start.
        let mut out = Vec::new();
        for s in scripts.iter().filter(|s| s.service) {
            // Owned: the map keeps its key.
            let key = (root.to_path_buf(), s.name.clone());
            let port = match ports.get(&key) {
                Some(p) => *p,
                None => match run::free_port() {
                    Some(p) => {
                        ports.insert(key, p);
                        p
                    }
                    None => continue,
                },
            };
            // Owned: the answer names each service.
            out.push((s.name.clone(), port));
        }
        out
    }
}

impl Engine {
    /// Every script's run since the app started, as the front ends are told them.
    pub fn script_runs(&self) -> Vec<Run> {
        self.inner.script_runs()
    }

    /// What conversation `id`'s project declares; why none is offered.
    pub fn scripts(
        &self,
        id: &str,
    ) -> impl Future<Output = Result<Listed, Unoffered>> + Send + use<> {
        // Shared with the task; the id owned for it.
        let (inner, id) = (Arc::clone(&self.inner), id.to_string());
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.inner.rt.spawn(async move {
            let listed = async {
                let root = inner.script_root(&id).await?;
                let scripts = inner.declared_in(&root).await?;
                Ok(Listed {
                    root: root.root,
                    scripts,
                })
            };
            let _ = tx.send(listed.await);
        });
        // The runtime gone before it answered: not now.
        async move { rx.await.unwrap_or(Err(Unoffered::NotNow)) }
    }

    /// Script `name` of conversation `id`'s project starts (one at work there already is the
    /// answer): its run, or why it could not.
    pub fn start_script(
        &self,
        id: &str,
        name: &str,
    ) -> impl Future<Output = Result<Run, Unoffered>> + Send + use<> {
        // Shared with the task; the id and name owned for it.
        let (inner, id, name) = (Arc::clone(&self.inner), id.to_string(), name.to_string());
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.inner.rt.spawn(async move {
            let _ = tx.send(start(&inner, &id, &name).await.map(|(run, _)| run));
        });
        async move { rx.await.unwrap_or(Err(Unoffered::NotNow)) }
    }

    /// Script `name` of conversation `id`'s project stops, with all it started; nothing when it
    /// does not run.
    pub fn stop_script(&self, id: &str, name: &str) {
        // Shared with the task; the id and name owned for it.
        let (inner, id, name) = (Arc::clone(&self.inner), id.to_string(), name.to_string());
        self.inner.rt.spawn(async move {
            stop(&inner, &id, &name).await;
        });
    }

    /// The end of script `name`'s last output in conversation `id`'s project (`SENT` bytes at
    /// most), only when it changed since change `seen` (`Output`); None when it never ran there.
    pub fn script_output(&self, id: &str, name: &str, seen: u64) -> Option<Output> {
        self.inner.run_for(id, name).map(|l| l.output(seen))
    }
}

/// `Engine::start_script`: its run, and whether this call started it (else it was at work).
async fn start(inner: &Arc<Inner>, id: &str, name: &str) -> Result<(Run, bool), Unoffered> {
    let root = inner.script_root(id).await?;
    if root.held {
        return Err(Unoffered::Held);
    }
    let scripts = inner.declared_in(&root).await?;
    let Some(script) = scripts.iter().find(|s| s.name == name) else {
        // Owned: the answer names it.
        return Err(Unoffered::NoScript(name.to_string()));
    };
    // The user's tools found as the connectors find theirs (a dev server's `npm`).
    crate::login_env::ready().await;
    let ports = inner.ports_of(&root.root, &scripts);
    let own = ports.iter().find(|(n, _)| n == name).map(|(_, p)| *p);
    let neighbours: Vec<(String, String)> = ports
        .iter()
        .filter(|(n, _)| n != name)
        // Allocated: a variable per neighbour, a few, once per start.
        .map(|(n, p)| (neighbour_var(n), format!("http://127.0.0.1:{p}")))
        .collect();
    let shell = crate::copies::setup::shell(&inner.paths.data);
    let pretend = inner.pretend.get().is_some();
    // Owned: the map keeps its key.
    let key = (root.root.clone(), name.to_string());
    // Looked at and started under one lock: two starts at once (a double click, the user and an
    // agent) start it once.
    let live = {
        let mut runs = inner.scripts.runs.lock();
        if let Some(live) = runs.get(&key).filter(|l| l.live()) {
            // Copied: the answer.
            return Ok((live.run.lock().clone(), false));
        }
        let live = run::Live::start(run::Start {
            root: &root.root,
            source: &root.source,
            script,
            port: own,
            neighbours: &neighbours,
            shell: &shell,
            pretend,
        });
        // Shared: the map and the run's watcher each hold it.
        let live = Arc::new(live);
        runs.insert(key, Arc::clone(&live));
        live
    };
    // Copied: the answer.
    let first = live.run.lock().clone();
    inner.emit_scripts();
    // The browser watcher owns this conversation's id until the script ends.
    run::watch(
        Arc::clone(inner),
        live,
        script.health.clone(),
        id.to_owned(),
    );
    Ok((first, true))
}

/// Stops script `name` of conversation `id`, with all it started: whether it ran.
async fn stop(inner: &Arc<Inner>, id: &str, name: &str) -> bool {
    let Some(live) = inner.run_for(id, name).filter(|l| l.live()) else {
        return false;
    };
    let _ = tokio::task::spawn_blocking(move || live.stop()).await;
    inner.emit_scripts();
    true
}

#[cfg(test)]
mod tests;
