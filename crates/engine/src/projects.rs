//! The list's projects (`sections`): each linked folder's project, found once per folder off the
//! caller's thread (`sections::project_key` reads a few files on the way up) and told to every
//! interface; and what the user said of a project (its name, closed, pinned), in one small file
//! for all (`projects.json`), absent while every project is as it was at first (AGENTS.md §1:
//! every byte justified). A project may be tied to an account: its new conversations take it,
//! and the automatic switch prefers it (docs/CONNECTORS.md §4).

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::saver::Saver;
use crate::{Engine, EngineEvent, Inner};

/// What the user said of a project. At its default (shown by its folder's name, open, not
/// pinned) it is not written.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectState {
    /// The name it was given, in place of its folder's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Closed in the list: its conversations hidden under it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub closed: bool,
    /// Pinned among the projects, since then (ms since the epoch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<i64>,
    /// The connector its new conversations take, which the automatic switch prefers: the
    /// account of work in the repositories of work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// The editor its folders and files open in (`editors::Editor::id`), last chosen there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<String>,
    /// The icon the user picked for it, a file of the files store by its id (`project_icon`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// In development, as the user said it: nothing is in production yet, every change is a
    /// hard cutover (`cutover`). Not written while in production (the careful default).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dev: bool,
    /// The sync after each commit turned off in its repository (`sync`): on by default, not
    /// written then.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sync_off: bool,
    /// Conversation designated as this project's orchestrator (`requests`): receives new project
    /// requests and handles delegation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orchestrator: Option<String>,
    /// External requests endpoint URL overriding `.a1pa/worktree.toml` (`requests`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requests_url: Option<String>,
    /// Local bearer token for this project's requests endpoint (`requests`, kept out of Git).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requests_token: Option<String>,
    /// Automatic forwarding of new pending requests to the project's orchestrator turned off:
    /// enabled by default when an orchestrator is linked, not written then.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub requests_auto_relay_off: bool,
}

impl ProjectState {
    fn is_default(&self) -> bool {
        *self == ProjectState::default()
    }
}

/// The projects as the interfaces draw them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Projects {
    /// Each linked folder found so far, and its project (`sections::project_key`).
    pub keys: BTreeMap<PathBuf, PathBuf>,
    /// What the user said of a project, by its key: only those not at their default.
    pub states: BTreeMap<PathBuf, ProjectState>,
}

impl Projects {
    /// The project of a conversation whose first folder is `folder`: found, or (until it is)
    /// the folder itself, which most linked folders are.
    pub fn of<'a>(&'a self, folder: &'a Path) -> &'a Path {
        self.keys.get(folder).map_or(folder, PathBuf::as_path)
    }

    /// What the user said of project `key` (its default, if nothing).
    pub fn state(&self, key: &Path) -> ProjectState {
        // Cloned: a few bytes, read when a row is drawn.
        self.states.get(key).cloned().unwrap_or_default()
    }

    /// The name shown for project `key`: the one given, else its folder's.
    pub fn name(&self, key: &Path) -> String {
        match self.states.get(key).and_then(|s| s.name.as_ref()) {
            // Owned: the row keeps it.
            Some(name) => name.clone(),
            None => key
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| key.to_string_lossy().into_owned()),
        }
    }
}

pub(crate) struct ProjectBook {
    path: PathBuf,
    now: Mutex<Projects>,
    /// Folders whose project is being found, not to look twice.
    finding: Mutex<HashSet<PathBuf>>,
    saver: Arc<Saver>,
}

impl ProjectBook {
    /// What the user said of the projects, kept in `data`; nothing if the file is missing or
    /// does not read (a name or a fold costs a gesture to set again, never a message).
    pub(crate) fn load(data: &Path, saver: Arc<Saver>) -> ProjectBook {
        let path = data.join("projects.json");
        let states = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        ProjectBook {
            path,
            now: Mutex::new(Projects {
                keys: BTreeMap::new(),
                states,
            }),
            finding: Mutex::new(HashSet::new()),
            saver,
        }
    }

    pub(crate) fn get(&self) -> Projects {
        // Copied: what the caller keeps (a few paths).
        self.now.lock().clone()
    }

    /// What is in production for a conversation in `folders` (`cutover::of`), read under the
    /// lock: nothing copied.
    pub(crate) fn cutover(&self, folders: &[PathBuf], unreleased: bool) -> crate::skills::Cutover {
        crate::cutover::of(&self.now.lock(), folders, unreleased)
    }

    /// The account tied to the project of a conversation whose first folder is `folder`.
    pub(crate) fn account_of(&self, folder: &Path) -> Option<String> {
        let now = self.now.lock();
        let key = now.of(folder);
        // Owned: the caller keeps the connector's id, once per turn weighed.
        now.states.get(key)?.account.clone()
    }

    /// Sets what the user says of project `key`; true when it changed. Written off the caller's
    /// thread, the file gone when nothing is left in it.
    pub(crate) fn set(&self, key: &Path, state: ProjectState) -> bool {
        let bytes = {
            let mut now = self.now.lock();
            let changed = match state.is_default() {
                true => now.states.remove(key).is_some(),
                // Owned: the book keeps the key.
                false => now.states.insert(key.to_path_buf(), state.clone()) != Some(state),
            };
            if !changed {
                return false;
            }
            (!now.states.is_empty())
                .then(|| serde_json::to_vec(&now.states).ok())
                .flatten()
        };
        match bytes {
            // Owned by the saver, which writes later.
            Some(bytes) => self.saver.put(self.path.clone(), bytes),
            None => self.saver.remove(self.path.clone()),
        }
        true
    }

    /// The folders of `folders` whose project is not known yet nor being found: they are now.
    fn to_find<'a>(&self, folders: impl Iterator<Item = &'a Path>) -> Vec<PathBuf> {
        let now = self.now.lock();
        let mut finding = self.finding.lock();
        folders
            .filter(|f| !now.keys.contains_key(*f))
            // Owned: the search and the book keep them.
            .filter(|f| finding.insert(f.to_path_buf()))
            .map(Path::to_path_buf)
            .collect()
    }

    fn found(&self, keys: Vec<(PathBuf, PathBuf)>) {
        // In `to_find`'s order, the book then the folders being found: taken the other way, a
        // list told while a search lands held each other's lock for good (seen in a test pass).
        let mut now = self.now.lock();
        let mut finding = self.finding.lock();
        for (folder, key) in keys {
            finding.remove(&folder);
            now.keys.insert(folder, key);
        }
    }
}

impl Inner {
    /// Finds, off the caller's thread, the projects of the conversations' folders not known yet,
    /// then tells the interfaces.
    pub(crate) fn find_projects(&self, metas: &[crate::conversations::Meta]) {
        // Every folder of a conversation, not its first alone: what is said of a second folder's
        // project (in development) goes by its project too.
        let missing = self.projects.to_find(
            metas
                .iter()
                .filter(|m| m.trashed.is_none())
                .flat_map(|m| m.folders.iter().map(PathBuf::as_path)),
        );
        if missing.is_empty() {
            return;
        }
        // Shared with the search, which outlives this call (a weak handle: an engine shut down
        // meanwhile is not kept alive by it).
        let Some(inner) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        // A copy's folder goes with its repository's project, even while the copy is not there
        // (made again at the start). Copied: a few paths, for the blocking task.
        let in_copies: Vec<(PathBuf, PathBuf)> = metas
            .iter()
            .filter_map(|m| Some((m.folders.first()?.clone(), m.in_copy()?.repo.clone())))
            .collect();
        self.rt.spawn_blocking(move || {
            let keys = missing
                .into_iter()
                .map(|folder| {
                    let at = in_copies
                        .iter()
                        .find(|(f, _)| *f == folder)
                        .map_or(folder.as_path(), |(_, repo)| repo.as_path());
                    let key = crate::sections::project_key(at);
                    (folder, key)
                })
                .collect();
            inner.projects.found(keys);
            inner.emit(EngineEvent::Projects(inner.projects.get()));
            inner.requests.wake_poller();
        });
    }
}

impl Engine {
    /// The projects as they are known now.
    pub fn projects(&self) -> Projects {
        self.inner.projects.get()
    }

    /// Unties every project tied to connector `id` (removed: its id may be given again).
    pub(crate) fn untie_projects(&self, id: &str) {
        // Copied: the keys of the projects tied to it, a few at most.
        let tied: Vec<(PathBuf, ProjectState)> = self
            .inner
            .projects
            .get()
            .states
            .into_iter()
            .filter(|(_, st)| st.account.as_deref() == Some(id))
            .collect();
        for (key, st) in tied {
            self.set_project(
                &key,
                ProjectState {
                    account: None,
                    ..st
                },
            );
        }
    }

    /// Sets what the user says of project `key` (its name, closed, pinned), and tells every
    /// interface.
    pub fn set_project(&self, key: &Path, state: ProjectState) {
        let was = self.inner.projects.get().state(key).account;
        // Owned: the account outlives the state, given to the book.
        let tied = state.account.clone().filter(|a| was.as_ref() != Some(a));
        let untied = was.is_some() && state.account.is_none();
        if self.inner.projects.set(key, state) {
            if tied.is_some() || untied {
                self.inner.to_project(key, tied.as_deref());
            }
            self.inner
                .emit(EngineEvent::Projects(self.inner.projects.get()));
            self.inner.requests.wake_poller();
        }
    }
}

impl crate::Inner {
    /// Project `key` was tied to `account` (None: untied): each of its conversations not on it
    /// moves to it at its next turn (`chat::switch`), never in the middle of one; untied, none
    /// waits to move any more. Its newest choice wins over the accounts its conversations had,
    /// as a choice by hand after it wins over it.
    fn to_project(&self, key: &Path, account: Option<&str>) {
        let projects = self.projects.get();
        // Copied: the ids to mark, a few, once per tie.
        let ids: Vec<String> = self
            .convs
            .lock()
            .iter()
            .filter(|m| m.trashed.is_none())
            .filter(|m| m.folders.first().is_some_and(|f| projects.of(f) == key))
            .filter(|m| match account {
                Some(a) => m.pick.as_ref().is_some_and(|p| p.connector != a),
                None => m.to_project,
            })
            .map(|m| m.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        let mut convs = self.convs.lock();
        for id in &ids {
            convs.update(id, |m| m.to_project = account.is_some());
        }
        drop(convs);
        self.emit_conversations();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is said of a project survives a restart; back at its default, nothing is written,
    /// and with nothing left there is no file; a project's name is its folder's until given.
    #[test]
    fn a_project_keeps_what_is_said_of_it_and_costs_nothing_at_rest() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("projects.json");
        let book = ProjectBook::load(dir.path(), Saver::inline());
        let key = Path::new("/work/app");
        assert_eq!(book.get().name(key), "app");
        let named = ProjectState {
            name: Some("The app".into()),
            closed: true,
            pinned: None,
            account: None,
            editor: Some("zed".into()),
            icon: None,
            dev: true,
            sync_off: true,
            orchestrator: None,
            requests_url: None,
            requests_token: None,
            requests_auto_relay_off: false,
        };
        assert!(book.set(key, named.clone()));
        assert!(
            !book.set(key, named.clone()),
            "the same again changes nothing"
        );
        let again = ProjectBook::load(dir.path(), Saver::inline());
        assert_eq!(again.get().state(key), named);
        assert_eq!(again.get().name(key), "The app");
        assert!(again.set(key, ProjectState::default()));
        assert!(!file.exists(), "nothing left, no file");
        assert_eq!(again.get().state(key), ProjectState::default());
    }

    /// A folder's project is looked for once: asked again while it is found, or once known,
    /// it is not looked for again; until then a folder is its own project.
    #[test]
    fn a_folders_project_is_found_once() {
        let dir = tempfile::tempdir().unwrap();
        let book = ProjectBook::load(dir.path(), Saver::inline());
        let (a, b) = (Path::new("/work/app/src"), Path::new("/work/site"));
        assert_eq!(book.to_find([a, b].into_iter()), vec![a, b]);
        assert!(book.to_find([a].into_iter()).is_empty(), "being found");
        assert_eq!(book.get().of(a), a, "its own until found");
        book.found(vec![(a.to_path_buf(), PathBuf::from("/work/app"))]);
        assert_eq!(book.get().of(a), Path::new("/work/app"));
        assert!(book.to_find([a].into_iter()).is_empty(), "known");
    }

    /// Folders asked for while others are found, from two threads at once (a list told while a
    /// search lands): neither waits on the other for good.
    #[test]
    fn folders_asked_while_others_land_never_hold_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let book = Arc::new(ProjectBook::load(dir.path(), Saver::inline()));
        let (done, ended) = std::sync::mpsc::channel();
        for asks in [true, false] {
            let (book, done) = (Arc::clone(&book), done.clone());
            std::thread::spawn(move || {
                for k in 0..20_000 {
                    let folder = PathBuf::from(format!("/work/{k}"));
                    match asks {
                        true => drop(book.to_find(std::iter::once(folder.as_path()))),
                        false => book.found(vec![(folder.clone(), folder)]),
                    }
                }
                let _ = done.send(());
            });
        }
        for _ in 0..2 {
            ended
                .recv_timeout(std::time::Duration::from_secs(20))
                .expect("both threads end");
        }
    }
}
