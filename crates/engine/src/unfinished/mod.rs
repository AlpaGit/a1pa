//! What is left to do in a conversation's folders (item 43 of the list of reprises, AGENTS.md §9):
//! the TEMP markers an agent left in comments where its work waits for something else, found in
//! every language (`read`), by git in a repository (it keeps to `.gitignore`), by a short walk
//! elsewhere. A derived index, in memory only, rebuilt from the files at will: looked at again
//! when a front end shows a conversation or comes back to the window, and at the end of each of
//! its turns, off the turns' way. Told to every front end per folder (`EngineEvent::Unfinished`);
//! the agents read a short list after the view (`block`) and the whole one through the local MCP
//! server (`prompt`).

mod prompt;
pub(crate) mod read;
pub mod said;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

pub(crate) use prompt::{TOOL, spec};

/// The built-in skill that tells agents how to leave and lift these markers: the list goes to a
/// turn while it is on.
pub(crate) const SKILL: &str = "unfinished-work";

/// The markers a folder keeps at most; past them, counted.
pub const MOST: usize = 500;
/// A front end's look within this long of the last one leaves the folder as it was found.
const FRESH: Duration = Duration::from_secs(10);
/// A file larger than this is no one's own writing (generated, minified): not read.
const FILE_BYTES: u64 = 1 << 20;
/// Bytes read at most over a walk's files, so a large folder outside git stays quick.
const WALK_BYTES: u64 = 64 << 20;

/// One marker: where it is (a path from its folder with `/`, its line from 1), what is left, and
/// what it waits for when it says. Cloned by the front ends that keep a folder's list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    pub file: String,
    pub line: u32,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waits: Option<String>,
}

/// A folder's markers, as last found, in its files' order; `more`: those past `MOST`. Cloned by
/// the front ends that keep it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Marks {
    pub folder: PathBuf,
    pub marks: Vec<Mark>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub more: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl Mark {
    /// Where it is, as a row shows it: `file:line`. Allocated: one short line, where it shows.
    pub fn place(&self) -> String {
        format!("{}:{}", self.file, self.line)
    }

    /// Where it is on the machine, as copied: its folder's path, its file and its line, which
    /// opens it from anywhere. Allocated: one line, once per copy.
    pub fn path_place(&self, folder: &Path) -> String {
        format!("{}:{}", folder.join(&self.file).display(), self.line)
    }
}

impl Marks {
    /// How many there are, those past `MOST` counted.
    pub fn count(&self) -> usize {
        self.marks.len() + self.more as usize
    }
}

/// What each folder holds, as last looked at. Shared: a look lands from the runtime.
#[derive(Default)]
pub(crate) struct Index(Mutex<HashMap<PathBuf, Seen>>);

#[derive(Default)]
struct Seen {
    /// When the last look began.
    at: Option<Instant>,
    /// The look under way, by its number; a look asked meanwhile, run once it lands.
    running: Option<u64>,
    again: bool,
    /// The next look's number, and that of the look whose markers are kept: a look that lands
    /// after a newer one is left out.
    next: u64,
    kept: u64,
    /// Shared with the turns that read it and the event that tells it.
    marks: Option<Arc<Marks>>,
}

/// What a look that landed leaves: the markers kept and whether they changed (None: it was
/// older than the kept ones), and whether a look asked meanwhile runs now.
struct Landed {
    kept: Option<(Arc<Marks>, bool)>,
    again: bool,
}

impl Index {
    /// The entry of `folder`, made when it has none. Owned: the map keeps the folder, copied
    /// only the first time.
    fn entry<'a>(seen: &'a mut HashMap<PathBuf, Seen>, folder: &Path) -> &'a mut Seen {
        if !seen.contains_key(folder) {
            seen.insert(folder.to_path_buf(), Seen::default());
        }
        // INVARIANT: inserted just above when it was not there.
        seen.get_mut(folder).expect("the entry made above")
    }

    /// The markers of `folders` as known now (a folder never looked at gives none).
    pub(crate) fn of(&self, folders: &[PathBuf]) -> Vec<Arc<Marks>> {
        let seen = self.0.lock();
        folders
            .iter()
            .filter_map(|f| seen.get(f).and_then(|s| s.marks.as_ref()).map(Arc::clone))
            // Collected: a few shared handles, read out of the lock.
            .collect()
    }

    /// The folders of `folders` never looked at.
    fn unseen<'a>(&self, folders: &'a [PathBuf]) -> Vec<&'a PathBuf> {
        let seen = self.0.lock();
        // Collected: a few borrowed paths, out of the lock.
        folders.iter().filter(|f| !seen.contains_key(*f)).collect()
    }

    /// The markers of the folders `linked` keeps, as known now (a front end that joins is told
    /// them; a folder no conversation works in any more is left out).
    fn all(&self, linked: impl Fn(&Path) -> bool) -> Vec<Arc<Marks>> {
        self.0
            .lock()
            .iter()
            .filter(|(f, _)| linked(f))
            .filter_map(|(_, s)| s.marks.as_ref().map(Arc::clone))
            // Collected: a few shared handles, read out of the lock.
            .collect()
    }

    /// No look runs, nor waits to run again, in any folder (one an agent asks for itself aside,
    /// which its tool call waits on).
    fn settled(&self) -> bool {
        self.0
            .lock()
            .values()
            .all(|s| s.running.is_none() && !s.again)
    }

    /// A look at `folder` to begin now, by its number: none while one runs (it is asked again
    /// once that lands, unless `fresh`), nor when one began within `fresh`. `asked`: the agent
    /// asks the list itself, a look of its own whatever runs.
    fn begin(&self, folder: &Path, fresh: Option<Duration>, asked: bool) -> Option<u64> {
        let mut seen = self.0.lock();
        let s = Self::entry(&mut seen, folder);
        if !asked {
            if s.running.is_some() {
                s.again |= fresh.is_none();
                return None;
            }
            if fresh.is_some_and(|f| s.at.is_some_and(|at| at.elapsed() < f)) {
                return None;
            }
        }
        s.next += 1;
        if !asked {
            s.running = Some(s.next);
            s.at = Some(Instant::now());
        }
        Some(s.next)
    }

    /// Look `n` at `folder` found `marks` (None: the folder is not there any more, its markers
    /// gone with it): kept unless a newer look's are.
    fn found(&self, folder: &Path, n: u64, marks: Option<Marks>) -> Landed {
        let mut seen = self.0.lock();
        let s = Self::entry(&mut seen, folder);
        let mut again = false;
        if s.running == Some(n) {
            s.running = None;
            again = std::mem::take(&mut s.again);
        }
        if n < s.kept {
            return Landed { kept: None, again };
        }
        s.kept = n;
        let marks = match marks {
            Some(m) => m,
            // A folder gone: an empty list, told once, for those that showed its markers.
            None => Marks {
                // Owned: the empty list names its folder.
                folder: folder.to_path_buf(),
                ..Marks::default()
            },
        };
        if let Some(known) = s.marks.as_ref().filter(|k| ***k == marks) {
            return Landed {
                kept: Some((Arc::clone(known), false)),
                again,
            };
        }
        let marks = Arc::new(marks);
        s.marks = Some(Arc::clone(&marks));
        Landed {
            kept: Some((marks, true)),
            again,
        }
    }
}

/// Set by tests: git looks only in a folder that holds its own repository (`look`).
static OWN_REPOS_ONLY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(cfg!(test));

/// Tests only: git never looks for markers above a test's folder (`look`), which a repository of
/// the user's may hold.
#[doc(hidden)]
pub fn tests_with_own_repos_only() {
    OWN_REPOS_ONLY.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// The markers of `folder`: its files that hold the marker as git finds them, else those a short
/// walk sees (`skills::facts::scan`, the same bounds); None when the folder is not there.
pub(crate) async fn look(folder: &Path) -> Option<Marks> {
    if !folder.is_dir() {
        return None;
    }
    // Under test, git only looks in a folder that is a repository of its own: a test's folder
    // sits in the system's temporary folder, which may lie inside a repository of the user's.
    let git =
        !OWN_REPOS_ONLY.load(std::sync::atomic::Ordering::Relaxed) || folder.join(".git").exists();
    let listed = match git {
        true => alpaa_git::files_holding(folder, read::MARKER).await,
        false => None,
    };
    // Owned: the blocking read takes the folder.
    let at = folder.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let files = match listed {
            Some(files) => files,
            None => crate::skills::facts::scan(&at).files,
        };
        marks_in(&at, &files)
    })
    .await
    .ok()
}

/// The markers of `files` (paths from `folder`, git's that hold the marker or all a walk saw)
/// read from the disk, in their order; a file of a language not known, over `FILE_BYTES`, past
/// the walk's bytes or binary is left out.
pub(crate) fn marks_in(folder: &Path, files: &[String]) -> Marks {
    let mut out = Marks {
        // Owned: the marks keep their folder.
        folder: folder.to_path_buf(),
        ..Marks::default()
    };
    let mut read_bytes = 0u64;
    for file in files {
        let name = file.rsplit('/').next().unwrap_or(file);
        if !read::known(name) {
            continue;
        }
        let path = folder.join(file);
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.len() > FILE_BYTES || read_bytes > WALK_BYTES {
            continue;
        }
        read_bytes += meta.len();
        // Allocated: the file's bytes, read once (within `FILE_BYTES`); a walk reads every file
        // of a known language, git only those that hold the marker.
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        // A NUL in its head: a binary file. No marker in its bytes: nothing to read.
        let marker = read::MARKER.as_bytes();
        if bytes[..bytes.len().min(8192)].contains(&0)
            || !bytes.windows(marker.len()).any(|w| w == marker)
        {
            continue;
        }
        // Borrowed when it is UTF-8 already; a copy only for a file that is not.
        let text = String::from_utf8_lossy(&bytes);
        for found in read::markers(name, &text) {
            if out.marks.len() >= MOST {
                out.more += 1;
                continue;
            }
            out.marks.push(Mark {
                // Owned: the mark keeps its file's path.
                file: file.clone(),
                line: found.line,
                text: found.text,
                waits: found.waits,
            });
        }
    }
    out
}

impl crate::Inner {
    /// Looks at `folders` again off the turns' way: a folder whose look runs is looked at once
    /// more when it lands (`fresh`: unless a front end asks it, which a look that began within
    /// `FRESH` answers too); tells every front end a folder whose markers changed.
    pub(crate) fn look_unfinished(self: &Arc<Self>, folders: &[PathBuf], fresh: bool) {
        for folder in folders {
            let Some(n) = self.unfinished.begin(folder, fresh.then_some(FRESH), false) else {
                continue;
            };
            // Shared with the look, which outlives this call; the folder owned by it.
            let (inner, folder) = (Arc::clone(self), folder.clone());
            self.rt.spawn(async move {
                let mut n = n;
                loop {
                    let found = look(&folder).await;
                    if !inner.keep_unfinished(&folder, n, found).1 {
                        break;
                    }
                    match inner.unfinished.begin(&folder, None, false) {
                        Some(next) => n = next,
                        None => break,
                    }
                }
            });
        }
    }

    /// The folders of `folders` never looked at, looked at now: a turn that starts in them (a
    /// scheduled task, a subconversation, a new working copy) has the list from its next turn.
    pub(crate) fn look_unfinished_new(self: &Arc<Self>, folders: &[PathBuf]) {
        let new = self.unfinished.unseen(folders);
        if !new.is_empty() {
            // Owned: a few paths, for the looks that outlive this call.
            let new: Vec<PathBuf> = new.into_iter().cloned().collect();
            self.look_unfinished(&new, false);
        }
    }

    /// What look `n` at `folder` found, kept unless a newer look's markers are; told to every
    /// front end when it changed. Shared: the list as kept; and whether a look asked meanwhile
    /// runs now.
    fn keep_unfinished(
        &self,
        folder: &Path,
        n: u64,
        found: Option<Marks>,
    ) -> (Option<Arc<Marks>>, bool) {
        let landed = self.unfinished.found(folder, n, found);
        let kept = landed.kept.map(|(marks, changed)| {
            if changed {
                // Copied: the event owns its list (it crosses to the front ends), once per change.
                self.emit(crate::EngineEvent::Unfinished(Marks::clone(&marks)));
            }
            marks
        });
        (kept, landed.again)
    }

    /// The folders of conversation `id`. Copied: a few paths, out of the conversations' lock.
    pub(crate) fn folders_of(&self, id: &str) -> Vec<PathBuf> {
        self.convs
            .lock()
            .get(id)
            .map(|m| m.folders.clone())
            .unwrap_or_default()
    }

    /// The block a turn of conversation `id` reads after the view while it has markers open in
    /// its folders and the skill that says what to do with them is present (`present`); `tool`:
    /// its agent lists them all with `TOOL`. Folders never looked at are looked at now, for the
    /// next turn.
    pub(crate) fn unfinished_block(
        self: &Arc<Self>,
        id: &str,
        present: bool,
        tool: bool,
    ) -> Option<String> {
        if !present {
            return None;
        }
        let folders = self.folders_of(id);
        self.look_unfinished_new(&folders);
        prompt::block(&self.unfinished.of(&folders), folders.len() > 1, tool)
    }
}

impl crate::Engine {
    /// The folders of conversation `id` looked at again for their markers, unless one was
    /// within the last seconds: a front end shows it, or comes back to the window.
    pub fn look_unfinished(&self, id: &str) {
        let folders = self.inner.folders_of(id);
        self.inner.look_unfinished(&folders, true);
    }

    /// Tests only: conversation `id` rests, what follows its turn done (`rest_of`), and no look
    /// at a folder's markers runs nor waits to run again, nor any task of the sync with no
    /// gesture (their git ended; one an agent asks for itself aside): a test waits for it before
    /// its folder goes, which a git at work there would keep.
    #[doc(hidden)]
    pub fn tests_settled(&self, id: &str) -> bool {
        self.inner.rest_of(id).rest
            && self.inner.unfinished.settled()
            && self
                .inner
                .git
                .sync_tasks
                .load(std::sync::atomic::Ordering::Acquire)
                == 0
    }

    /// The markers of every folder a conversation works in, as known now (a front end that
    /// joins is told them).
    pub fn unfinished(&self) -> Vec<Marks> {
        // Owned: the folders linked, read out of the conversations' lock, a few.
        let linked: std::collections::HashSet<PathBuf> = self
            .inner
            .convs
            .lock()
            .iter()
            .flat_map(|m| m.folders.iter().cloned())
            .collect();
        self.inner
            .unfinished
            .all(|f| linked.contains(f))
            .into_iter()
            // Copied: each folder's list, into the events that tell it.
            .map(|m| Marks::clone(&m))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks(folder: &Path, n: usize) -> Marks {
        Marks {
            folder: folder.to_path_buf(),
            marks: (0..n)
                .map(|i| Mark {
                    file: "a.rs".into(),
                    line: i as u32 + 1,
                    text: "x".into(),
                    waits: None,
                })
                .collect(),
            more: 0,
        }
    }

    /// A look that lands after a newer one is left out, one asked while another runs runs once
    /// that lands, a front end's look right after another is left out, and a folder gone takes
    /// its markers with it, told once.
    #[test]
    fn looks_land_in_order_and_a_folder_gone_takes_its_markers() {
        let index = Index::default();
        let f = Path::new("/w/app");
        let first = index.begin(f, None, false).expect("the first look");
        assert_eq!(index.begin(f, None, false), None, "one runs");
        let asked = index.begin(f, None, true).expect("the agent's own");
        let landed = index.found(f, asked, Some(marks(f, 2)));
        assert_eq!(
            landed.kept.map(|(m, changed)| (m.count(), changed)),
            Some((2, true))
        );
        let late = index.found(f, first, Some(marks(f, 5)));
        assert!(late.kept.is_none(), "older than the agent's look");
        assert!(late.again, "asked while it ran");
        assert_eq!(index.of(&[f.to_path_buf()])[0].count(), 2);
        let next = index.begin(f, None, false).expect("asked again");
        assert_eq!(
            index.begin(f, Some(FRESH), false),
            None,
            "a front end's, too soon"
        );
        let gone = index.found(f, next, None);
        assert_eq!(
            gone.kept.map(|(m, changed)| (m.count(), changed)),
            Some((0, true))
        );
        assert_eq!(index.of(&[f.to_path_buf()])[0].count(), 0);
    }
}
