//! The list of conversations: each one's folder holds its memory and a small `meta.json` (title,
//! pick, branch parent, trash, draft), read at start so the sidebar never opens a memory. Changes
//! apply in RAM at once; their files are written off the caller's thread.

use std::collections::{BTreeMap, HashMap};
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
        smart: Default::default(),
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
        room: None,
        carries_on: None,
        plan: None,
    }
}

pub struct Conversations {
    root: PathBuf,
    metas: BTreeMap<String, Meta>,
    saver: Arc<Saver>,
    /// Each meta as this process last knew it on disk: what another process changed since is
    /// merged in, never overwritten (`sync`).
    base: HashMap<String, Meta>,
    /// How a meta is written, merged with the disk's (none: written as it is, in unit tests).
    writer: Option<Arc<dyn Merge>>,
}

impl Conversations {
    pub(crate) fn load(root: &Path, saver: Arc<Saver>) -> Conversations {
        let mut metas = BTreeMap::new();
        let mut base = HashMap::new();
        if let Ok(entries) = fs::read_dir(root) {
            for e in entries.flatten() {
                let path = e.path().join("meta.json");
                match fs::read(&path)
                    .ok()
                    .and_then(|b| serde_json::from_slice::<Meta>(&b).ok())
                {
                    Some(m) => {
                        base.insert(m.id.clone(), m.clone());
                        metas.insert(m.id.clone(), m);
                    }
                    None if e.path().join("lock").exists() => {
                        // A memory without its meta (a crash at creation): listed again.
                        let id = e.file_name().to_string_lossy().to_string();
                        let m = fresh(id.clone(), None, None, String::new(), Vec::new());
                        metas.insert(id, m);
                    }
                    None => {}
                }
            }
        }
        Conversations {
            root: root.to_path_buf(),
            metas,
            saver,
            base,
            writer: None,
        }
    }

    /// From now on, metas are written merged with what another process wrote meanwhile.
    pub(crate) fn set_writer(&mut self, writer: Arc<dyn Merge>) {
        self.writer = Some(writer);
    }

    /// `m` is what the disk holds now.
    pub(crate) fn set_base(&mut self, m: Meta) {
        self.base.insert(m.id.clone(), m);
    }

    /// `m` in RAM, not written (it holds nothing the disk lacks, or its write is under way).
    pub(crate) fn set_quiet(&mut self, m: Meta) {
        self.metas.insert(m.id.clone(), m);
    }

    /// A meta as another process left it on disk (`disk`, read whole: a torn file never comes
    /// here): merged with this process's copy, the base moved on, and the result written back
    /// if it holds something the disk lacks. None: nothing new on disk.
    pub(crate) fn adopt(&mut self, disk: Meta) -> Option<Merged> {
        let id = disk.id.clone();
        if self.base.get(&id).is_some_and(|b| same_meta(b, &disk)) {
            return None;
        }
        let Some(ours) = self.metas.get(&id).cloned() else {
            self.base.insert(id.clone(), disk.clone());
            self.metas.insert(id, disk.clone());
            return Some(Merged {
                meta: disk,
                extra: String::new(),
            });
        };
        let merged = merge_meta(self.base.get(&id), &ours, &disk);
        self.base.insert(id.clone(), disk.clone());
        self.metas.insert(id, merged.meta.clone());
        if !same_meta(&merged.meta, &disk) {
            self.write(&merged.meta);
        }
        Some(merged)
    }

    pub fn dir(&self, id: &str) -> PathBuf {
        self.root.join(id)
    }

    pub fn get(&self, id: &str) -> Option<&Meta> {
        self.metas.get(id)
    }

    /// Every meta, in no order, borrowed (`list` copies them).
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Meta> {
        self.metas.values()
    }

    /// Most recently updated first; the trash apart.
    pub fn list(&self) -> Vec<Meta> {
        let mut v: Vec<Meta> = self.metas.values().cloned().collect();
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
        self.metas.insert(m.id.clone(), m.clone());
        self.write(&m);
        m
    }

    /// A new conversation under the id a client gave it (it showed it at once); the one it
    /// names if it exists already (the command came twice).
    pub fn create_as(&mut self, id: String, pick: Option<Pick>, folders: Vec<PathBuf>) -> Meta {
        if let Some(m) = self.metas.get(&id) {
            return m.clone();
        }
        let m = fresh(id, pick, None, String::new(), folders);
        self.metas.insert(m.id.clone(), m.clone());
        self.write(&m);
        m
    }

    /// A conversation made elsewhere (an import), as it is; written at once.
    pub fn insert(&mut self, m: Meta) {
        self.metas.insert(m.id.clone(), m.clone());
        self.write(&m);
    }

    /// Changes a conversation's meta and writes it; None: no such conversation.
    pub fn update(&mut self, id: &str, f: impl FnOnce(&mut Meta)) -> Option<Meta> {
        let m = self.metas.get_mut(id)?;
        f(m);
        let m = m.clone();
        self.write(&m);
        Some(m)
    }

    fn write(&self, m: &Meta) {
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
                        .and_then(|b| serde_json::to_vec(b).ok())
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

#[cfg(test)]
mod tests;
