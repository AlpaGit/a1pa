//! The list of conversations: each one's folder holds its memory and a small `meta.json` (title,
//! pick, branch parent, trash, draft), read at start so the sidebar never opens a memory. Changes
//! apply in RAM at once; their files are written off the caller's thread.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use alpaa_core::Pick;

pub use crate::files::Attachment;
use crate::saver::{Merge, Saver};
use crate::sync::{Merged, merge_meta, same_meta};

mod meta;

pub use meta::*;

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// A new id: sortable by creation, unique without coordination.
pub fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
    );
    format!("{:012x}{:04x}", now_ms(), h.finish() & 0xffff)
}

/// A title from a first message: its first line, cut on a word near 60 characters.
pub fn title_from(text: &str) -> String {
    let first = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    if first.chars().count() <= 60 {
        return first.to_string();
    }
    let cut: String = first.chars().take(60).collect();
    match cut.rfind(' ') {
        Some(k) if k > 30 => format!("{}…", &cut[..k]),
        _ => format!("{cut}…"),
    }
}

/// What of a composer's text is sent, in every interface: its blank lines at the start and the
/// whitespace at its end go; the rest goes word for word, the indentation of its first line of
/// text with it (a pasted block of code).
pub fn as_sent(text: &str) -> &str {
    let text = text.trim_end();
    let start = text
        .char_indices()
        .take_while(|(_, c)| c.is_whitespace())
        .filter(|&(_, c)| c == '\n')
        .last()
        .map_or(0, |(ix, _)| ix + 1);
    &text[start..]
}

/// The list's order: most recently updated first (a client sorts what its host sends alike).
pub fn sort_list(v: &mut [Meta]) {
    v.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| b.id.cmp(&a.id)));
}

/// A conversation as it is made, nothing in it yet.
pub fn fresh(
    id: String,
    pick: Option<Pick>,
    parent: Option<Parent>,
    title: String,
    folders: Vec<PathBuf>,
) -> Meta {
    let t = now_ms();
    Meta {
        id,
        title,
        created: t,
        updated: t,
        pick,
        parent,
        trashed: None,
        draft: String::new(),
        edit: None,
        files: Vec::new(),
        queue: Vec::new(),
        folders,
        src: None,
        marks: Vec::new(),
        pinned: None,
        snoozed: None,
        settled: false,
        back: None,
        mode: None,
        python_only: false,
        sessions: Default::default(),
        review: None,
        web: None,
        unreleased: false,
        to_project: false,
        by_hand: false,
        sending: Vec::new(),
        profile: None,
        goal: None,
        launched_by: None,
        reviewer: false,
        copy: None,
        answer_to: Vec::new(),
        run: None,
        mail: Vec::new(),
        ran: Vec::new(),
        wakes: Vec::new(),
        prompt: PROMPT,
        questions: Vec::new(),
        auto_answers: None,
        subagents: None,
        ended: false,
        room: None,
        carries_on: None,
        forked: None,
        plan: None,
        came_back: None,
        background: Vec::new(),
        background_tools: false,
        late_tools: 0,
        titled: None,
        known_as: Vec::new(),
    }
}

/// Minimum folder count before `Conversations::load` fans out across scoped reader threads.
const PARALLEL_LOAD_MIN: usize = 64;

enum Loaded {
    Parsed {
        id: String,
        meta: Arc<Meta>,
        base: Arc<Meta>,
    },
    Recovered {
        id: String,
        meta: Arc<Meta>,
        base: Option<Arc<Meta>>,
        unread: bool,
    },
}

fn load_one(dir: &Path) -> Option<Loaded> {
    let path = dir.join("meta.json");
    let read = crate::saver::read_tried(&path);
    match read
        .as_ref()
        .ok()
        .and_then(|b| serde_json::from_slice::<Meta>(b).ok())
    {
        Some(m) => {
            // Shared copy-on-write: `base` and `metas` share one Arc unless legacy normalization
            // adjusts `meta`, avoiding thousands of full `Meta` clones at startup.
            let base = Arc::new(m);
            let mut meta = Arc::clone(&base);
            let needs_norm = meta.mode.is_some_and(|mode| mode != alpaa_core::Mode::Full)
                || meta.plan.is_some()
                || (meta.ended && meta.launched_by.is_some() && !meta.settled);
            if needs_norm {
                let m = Arc::make_mut(&mut meta);
                normalize_mode(m);
                // Older builds could end a child without archiving it. This derived
                // state needs no eager rewrite; the next normal save carries it.
                if m.ended && m.launched_by.is_some() {
                    m.settled = true;
                }
            }
            Some(Loaded::Parsed {
                // Cloned: short conversation id keys `metas` and `base`.
                id: base.id.clone(),
                meta,
                base,
            })
        }
        // A memory without its meta (a crash at creation): listed again; not the journal of one
        // deleted for good that a branch still reads (`chat::past`).
        None if dir.join("lock").exists() && !dir.join(crate::chat::past::PAST).exists() => {
            // Owned: recovered directory name becomes the conversation id.
            let id = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            // Shared copy-on-write: `base` may share this fresh meta; `id` cloned for `Meta.id`.
            let meta = Arc::new(fresh(id.clone(), None, None, String::new(), Vec::new()));
            let (base, unread) = match &read {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (None, false),
                // No JSON at all, which no version writes (the zeros a machine that
                // stopped right after a write leaves): it will never read, so it is
                // written again from here on, the title and folders the user gives
                // it back kept. The saver keeps it aside first unless it holds only
                // zeros; with a base, its write is not refused.
                Ok(bytes) if serde_json::from_slice::<serde::de::IgnoredAny>(bytes).is_err() => {
                    tracing::warn!(
                        "{}: damaged; listed afresh and written again",
                        path.display()
                    );
                    (Some(Arc::clone(&meta)), false)
                }
                // A meta there that did not read (a newer version's, a drive not
                // there yet): this fresh one is all this process knows of it, so its
                // first write or reading keeps the disk's fields but those changed
                // here since, never the fresh ones over the user's (`merge_meta`);
                // none goes while it can't be read.
                _ => {
                    tracing::warn!("{}: not read; listed afresh until it reads", path.display());
                    (Some(Arc::clone(&meta)), true)
                }
            };
            Some(Loaded::Recovered {
                id,
                meta,
                base,
                unread,
            })
        }
        None => None,
    }
}

pub struct Conversations {
    root: PathBuf,
    metas: BTreeMap<String, Arc<Meta>>,
    saver: Arc<Saver>,
    /// Each meta as this process last knew it on disk: what another process changed since is
    /// merged in, never overwritten (`sync`). Shares an `Arc` with `metas` until modified.
    base: HashMap<String, Arc<Meta>>,
    /// Metas there at the start that did not read: never written until one reads (`adopt`),
    /// nothing of them being in RAM; their changes here meanwhile are merged in then.
    unread: HashSet<String>,
    /// Conversations created or modified since the last delta broadcast (`take_delta`).
    dirty: HashSet<String>,
    /// Conversations deleted for good since the last delta broadcast (`remove`).
    gone: HashSet<String>,
    /// How a meta is written, merged with the disk's (none: written as it is, in unit tests).
    writer: Option<Arc<dyn Merge>>,
}

impl Conversations {
    pub(crate) fn load(root: &Path, saver: Arc<Saver>) -> Conversations {
        // Allocated once: folder paths so parallel workers can read and parse in chunks.
        let dirs: Vec<PathBuf> = fs::read_dir(root)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .collect();
        let loaded: Vec<Loaded> = if dirs.len() < PARALLEL_LOAD_MIN {
            // Allocated: sequential parse results below the parallel threshold.
            dirs.iter().filter_map(|dir| load_one(dir)).collect()
        } else {
            let workers = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(2, 8));
            let chunk = dirs.len().div_ceil(workers);
            std::thread::scope(|scope| {
                // Allocated: bounded to at most 8 worker thread handles.
                let mut handles = Vec::with_capacity(workers);
                for slice in dirs.chunks(chunk) {
                    handles.push(scope.spawn(move || {
                        // Allocated: this worker's parsed entries, returned without shared locks.
                        let mut out = Vec::with_capacity(slice.len());
                        for dir in slice {
                            if let Some(item) = load_one(dir) {
                                out.push(item);
                            }
                        }
                        out
                    }));
                }
                // Allocated: merged entries across workers, pre-sized to folder count.
                let mut all = Vec::with_capacity(dirs.len());
                for h in handles {
                    if let Ok(part) = h.join() {
                        all.extend(part);
                    }
                }
                all
            })
        };
        let mut metas = BTreeMap::new();
        // Pre-sized: one base entry per loaded conversation, avoiding rehashes during load.
        let mut base = HashMap::with_capacity(loaded.len());
        let mut unread = HashSet::new();
        for item in loaded {
            match item {
                Loaded::Parsed { id, meta, base: b } => {
                    // Cloned: short id keys both `base` and `metas`.
                    base.insert(id.clone(), b);
                    metas.insert(id, meta);
                }
                Loaded::Recovered {
                    id,
                    meta,
                    base: b,
                    unread: is_unread,
                } => {
                    if let Some(b) = b {
                        // Cloned: short id keys `base` alongside `metas`.
                        base.insert(id.clone(), b);
                    }
                    if is_unread {
                        // Cloned: short id tracked in `unread` alongside `metas`.
                        unread.insert(id.clone());
                    }
                    metas.insert(id, meta);
                }
            }
        }
        Conversations {
            root: root.to_path_buf(),
            metas,
            saver,
            base,
            unread,
            dirty: HashSet::new(),
            gone: HashSet::new(),
            writer: None,
        }
    }

    /// From now on, metas are written merged with what another process wrote meanwhile.
    pub(crate) fn set_writer(&mut self, writer: Arc<dyn Merge>) {
        self.writer = Some(writer);
    }

    /// `m` is what the disk holds now.
    pub(crate) fn set_base(&mut self, m: Meta) {
        // Shared: base keeps the disk snapshot; subsequent edits copy-on-write via `Arc::make_mut`.
        self.base.insert(m.id.clone(), Arc::new(m));
    }

    /// `m` in RAM, what another process wrote now in it, and written again from there
    /// (`Merge::written`): bytes queued before it came in are replaced, and when it is what the
    /// disk holds, the saver writes nothing.
    pub(crate) fn took_in(&mut self, mut m: Meta) {
        normalize_mode(&mut m);
        self.write(&m);
        // Owned: short id marks this conversation dirty for the next incremental broadcast.
        self.dirty.insert(m.id.clone());
        // Owned: the map keys each meta by its id, stored in an Arc for copy-on-write sharing.
        self.metas.insert(m.id.clone(), Arc::new(m));
    }

    /// A meta as another process left it on disk (`disk`, read whole: a torn file never comes
    /// here): merged with this process's copy, the base moved on, and the result written back
    /// if it holds something the disk lacks. None: nothing new on disk.
    pub(crate) fn adopt(&mut self, disk: Meta) -> Option<Merged> {
        let id = disk.id.clone();
        // Read at last: written from now on, merged from the fresh meta it was known as.
        let first = self.unread.remove(&id);
        if self.base.get(&id).is_some_and(|b| same_meta(b, &disk)) {
            return None;
        }
        // Shared handle: keeps `ours` alive across mutable updates to `self.base` and `self.metas`.
        let Some(ours) = self.metas.get(&id).map(Arc::clone) else {
            // Shared copy-on-write: `base` and `metas` share one Arc unless normalization mutates.
            let base = Arc::new(disk);
            let mut meta = Arc::clone(&base);
            if meta.mode.is_some_and(|mode| mode != alpaa_core::Mode::Full) || meta.plan.is_some() {
                normalize_mode(Arc::make_mut(&mut meta));
            }
            // Cloned: short id keys `base` and `dirty`, and `Merged` owns a `Meta` for the caller.
            self.base.insert(id.clone(), base);
            self.write(&meta);
            self.dirty.insert(id.clone());
            let out = meta.as_ref().clone();
            self.metas.insert(id, meta);
            return Some(Merged {
                meta: out,
                extra: String::new(),
            });
        };
        let mut merged = merge_meta(self.base.get(&id).map(Arc::as_ref), &ours, &disk);
        // A meta read at last: its receipts (a launch that stopped with messages on their way)
        // are the disk's, unless this process has its own since (`merge_meta` keeps ours).
        if first && ours.sending.is_empty() {
            // Cloned: the merged meta owns its receipts; the disk's stays the base.
            merged.meta.sending = disk.sending.clone();
        }
        // Cloned: short id keys `base` and `dirty`; `disk` wrapped in Arc for CoW base storage.
        self.base.insert(id.clone(), Arc::new(disk));
        normalize_mode(&mut merged.meta);
        self.dirty.insert(id.clone());
        // Cloned: map keeps an Arc copy while returning `merged` to the caller.
        self.metas.insert(id, Arc::new(merged.meta.clone()));
        // Written even when it is the disk's (the saver then writes nothing): bytes queued from
        // the RAM before the disk came in would write it over (`Merge::written`).
        self.write(&merged.meta);
        Some(merged)
    }

    /// Whether a meta there at the start never read: what it names is not known.
    pub(crate) fn any_unread(&self) -> bool {
        !self.unread.is_empty()
    }

    /// Whether `id`'s meta is written at all (`unread`).
    pub(crate) fn is_written(&self, id: &str) -> bool {
        !self.unread.contains(id)
    }

    pub fn dir(&self, id: &str) -> PathBuf {
        self.root.join(id)
    }

    pub fn get(&self, id: &str) -> Option<&Meta> {
        self.metas.get(id).map(Arc::as_ref)
    }

    /// Every meta, in no order, borrowed (`list` copies them).
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Meta> {
        self.metas.values().map(Arc::as_ref)
    }

    /// Drains conversations created or modified since the last broadcast, sorted as `list()`.
    pub(crate) fn take_delta(&mut self) -> (Vec<Meta>, Vec<String>) {
        // Allocated: the ids deleted for good since, told once (usually none).
        let gone: Vec<String> = self.gone.drain().collect();
        if self.dirty.is_empty() {
            return (Vec::new(), gone);
        }
        // Allocated: only the conversations touched since the last broadcast (typically 1).
        let mut set = Vec::with_capacity(self.dirty.len());
        for id in self.dirty.drain() {
            if let Some(m) = self.metas.get(&id) {
                // Cloned: the incremental event owns its copy out of the conversations lock.
                set.push(m.as_ref().clone());
            }
        }
        sort_list(&mut set);
        (set, gone)
    }

    /// Clears pending dirty markers when a full list snapshot supersedes earlier deltas.
    pub(crate) fn clear_dirty(&mut self) {
        self.dirty.clear();
        self.gone.clear();
    }

    /// Conversation `id` out of the list for good (`purge`): its meta, as it was; told as gone
    /// by the next delta. Its folder is the caller's to take away. None: no such conversation.
    pub(crate) fn remove(&mut self, id: &str) -> Option<Meta> {
        let meta = self.metas.remove(id)?;
        self.base.remove(id);
        self.unread.remove(id);
        self.dirty.remove(id);
        // Owned: the id is told in the next delta.
        self.gone.insert(id.to_string());
        Some(Arc::unwrap_or_clone(meta))
    }

    /// Most recently updated first; the trash apart.
    pub fn list(&self) -> Vec<Meta> {
        // Allocated: full sorted snapshot requested by callers needing every conversation.
        let mut v: Vec<Meta> = self.metas.values().map(|m| m.as_ref().clone()).collect();
        sort_list(&mut v);
        v
    }

    pub fn create(
        &mut self,
        pick: Option<Pick>,
        parent: Option<Parent>,
        title: String,
        folders: Vec<PathBuf>,
    ) -> Meta {
        let mut m = fresh(new_id(), pick, parent, title, folders);
        // A branch begins with its parent's prompt: its first turn reads the parent's cache. It
        // carries on from where its parent does (a fresh start's note is in its past too).
        if let Some(p) = m.parent.as_ref().and_then(|p| self.metas.get(&p.id)) {
            m.prompt = p.prompt;
            m.background_tools = p.background_tools;
            m.late_tools = p.late_tools;
            // Its title is its parent's.
            m.titled = p.titled;
            // Copied: the link names the conversation by its id.
            m.carries_on = p.carries_on.clone();
        }
        // Made to work in a copy another conversation made (a branch, a conversation it started,
        // one carried on from it): it takes the copy's record, so the copy stays while it works
        // there, and its git panel integrates as the first one's (`copies`).
        if let Some(first) = m.folders.first() {
            m.copy = self
                .metas
                .values()
                .filter_map(|o| o.in_copy())
                .find(|c| crate::copies::within(first, &c.path).is_some())
                // Copied: a few short strings and paths.
                .cloned();
        }
        // Cloned: short id marks dirty; map keeps an Arc copy while returning `m` to the caller.
        self.dirty.insert(m.id.clone());
        self.metas.insert(m.id.clone(), Arc::new(m.clone()));
        self.write(&m);
        m
    }

    /// A new conversation under the id a client gave it (it showed it at once); the one it
    /// names if it exists already (the command came twice).
    pub fn create_as(&mut self, id: String, pick: Option<Pick>, folders: Vec<PathBuf>) -> Meta {
        if let Some(m) = self.metas.get(&id) {
            // Cloned: existing meta returned owned to the caller out of the lock.
            return m.as_ref().clone();
        }
        let m = fresh(id, pick, None, String::new(), folders);
        // Cloned: short id marks dirty; map keeps an Arc copy while returning `m` to the caller.
        self.dirty.insert(m.id.clone());
        self.metas.insert(m.id.clone(), Arc::new(m.clone()));
        self.write(&m);
        m
    }

    /// A conversation made elsewhere (an import), as it is; written at once.
    pub fn insert(&mut self, mut m: Meta) {
        normalize_mode(&mut m);
        // Cloned: short id marks dirty and keys `metas`; `m` wrapped in Arc for CoW storage.
        self.dirty.insert(m.id.clone());
        self.write(&m);
        self.metas.insert(m.id.clone(), Arc::new(m));
    }

    /// Changes a conversation's meta and writes it; None: no such conversation.
    pub fn update(&mut self, id: &str, f: impl FnOnce(&mut Meta)) -> Option<Meta> {
        let entry = self.metas.get_mut(id)?;
        // Copy-on-write: only clones this single Meta when `base` still shares its Arc.
        let m = Arc::make_mut(entry);
        f(m);
        normalize_mode(m);
        // Cloned: returned snapshot and dirty id outlive the mutable borrow of `self.metas`.
        let m = m.clone();
        self.dirty.insert(m.id.clone());
        self.write(&m);
        Some(m)
    }

    fn write(&self, m: &Meta) {
        if self.unread.contains(&m.id) {
            tracing::debug!("{}: its meta not read yet, kept in RAM", m.id);
            return;
        }
        let bytes = match serde_json::to_vec(m) {
            Ok(bytes) => bytes,
            Err(e) => {
                tracing::error!("serializing {}'s meta: {e}", m.id);
                return;
            }
        };
        let path = self.dir(&m.id).join("meta.json");
        match &self.writer {
            Some(writer) => {
                // Serialized only when the write would read it (the first write of a file this
                // process does not know yet): a meta changes several times per message.
                let base = if self.saver.needs_base(&path) {
                    self.base
                        .get(&m.id)
                        .and_then(|b| serde_json::to_vec(b.as_ref()).ok())
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                self.saver.put_shared(path, base, bytes, writer.clone());
            }
            None => self.saver.put(path, bytes),
        }
    }
}

/// Known legacy modes cannot reintroduce restrictions or a pending Plan action.
fn normalize_mode(m: &mut Meta) {
    if m.mode.is_some() {
        m.mode = Some(alpaa_core::Mode::Full);
    }
    m.plan = None;
}

#[cfg(test)]
mod tests;
