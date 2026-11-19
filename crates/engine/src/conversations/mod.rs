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
        subagents: None,
        ended: false,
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
    /// Metas there at the start that did not read: never written until one reads (`adopt`),
    /// nothing of them being in RAM; their changes here meanwhile are merged in then.
    unread: HashSet<String>,
    /// How a meta is written, merged with the disk's (none: written as it is, in unit tests).
    writer: Option<Arc<dyn Merge>>,
}

impl Conversations {
    pub(crate) fn load(root: &Path, saver: Arc<Saver>) -> Conversations {
        let mut metas = BTreeMap::new();
        let mut base = HashMap::new();
        let mut unread = HashSet::new();
        if let Ok(entries) = fs::read_dir(root) {
            for e in entries.flatten() {
                let path = e.path().join("meta.json");
                let read = crate::saver::read_tried(&path);
                match read
                    .as_ref()
                    .ok()
                    .and_then(|b| serde_json::from_slice::<Meta>(b).ok())
                {
                    Some(mut m) => {
                        base.insert(m.id.clone(), m.clone());
                        normalize_mode(&mut m);
                        // Older builds could end a child without archiving it. This derived
                        // state needs no eager rewrite; the next normal save carries it.
                        if m.ended && m.launched_by.is_some() {
                            m.settled = true;
                        }
                        metas.insert(m.id.clone(), m);
                    }
                    None if e.path().join("lock").exists() => {
                        // A memory without its meta (a crash at creation): listed again.
                        let id = e.file_name().to_string_lossy().to_string();
                        let m = fresh(id.clone(), None, None, String::new(), Vec::new());
                        match &read {
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                            // No JSON at all, which no version writes (the zeros a machine that
                            // stopped right after a write leaves): it will never read, so it is
                            // written again from here on, the title and folders the user gives
                            // it back kept. The saver keeps it aside first unless it holds only
                            // zeros; with a base, its write is not refused.
                            Ok(bytes)
                                if serde_json::from_slice::<serde::de::IgnoredAny>(bytes)
                                    .is_err() =>
                            {
                                tracing::warn!(
                                    "{}: damaged; listed afresh and written again",
                                    path.display()
                                );
                                base.insert(id.clone(), m.clone());
                            }
                            // A meta there that did not read (a newer version's, a drive not
                            // there yet): this fresh one is all this process knows of it, so its
                            // first write or reading keeps the disk's fields but those changed
                            // here since, never the fresh ones over the user's (`merge_meta`);
                            // none goes while it can't be read.
                            _ => {
                                tracing::warn!(
                                    "{}: not read; listed afresh until it reads",
                                    path.display()
                                );
                                base.insert(id.clone(), m.clone());
                                unread.insert(id.clone());
                            }
                        }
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
            unread,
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

    /// `m` in RAM, what another process wrote now in it, and written again from there
    /// (`Merge::written`): bytes queued before it came in are replaced, and when it is what the
    /// disk holds, the saver writes nothing.
    pub(crate) fn took_in(&mut self, mut m: Meta) {
        normalize_mode(&mut m);
        self.write(&m);
        // Owned: the map keys each meta by its id.
        self.metas.insert(m.id.clone(), m);
    }

    /// A meta as another process left it on disk (`disk`, read whole: a torn file never comes
    /// here): merged with this process's copy, the base moved on, and the result written back
    /// if it holds something the disk lacks. None: nothing new on disk.
    pub(crate) fn adopt(&mut self, mut disk: Meta) -> Option<Merged> {
        let id = disk.id.clone();
        // Read at last: written from now on, merged from the fresh meta it was known as.
        let first = self.unread.remove(&id);
        if self.base.get(&id).is_some_and(|b| same_meta(b, &disk)) {
            return None;
        }
        let Some(ours) = self.metas.get(&id).cloned() else {
            self.base.insert(id.clone(), disk.clone());
            normalize_mode(&mut disk);
            self.write(&disk);
            self.metas.insert(id, disk.clone());
            return Some(Merged {
                meta: disk,
                extra: String::new(),
            });
        };
        let mut merged = merge_meta(self.base.get(&id), &ours, &disk);
        // A meta read at last: its receipts (a launch that stopped with messages on their way)
        // are the disk's, unless this process has its own since (`merge_meta` keeps ours).
        if first && ours.sending.is_empty() {
            // Cloned: the merged meta owns its receipts; the disk's stays the base.
            merged.meta.sending = disk.sending.clone();
        }
        self.base.insert(id.clone(), disk.clone());
        normalize_mode(&mut merged.meta);
        self.metas.insert(id, merged.meta.clone());
        // Written even when it is the disk's (the saver then writes nothing): bytes queued from
        // the RAM before the disk came in would write it over (`Merge::written`).
        self.write(&merged.meta);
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
    pub fn insert(&mut self, mut m: Meta) {
        normalize_mode(&mut m);
        self.metas.insert(m.id.clone(), m.clone());
        self.write(&m);
    }

    /// Changes a conversation's meta and writes it; None: no such conversation.
    pub fn update(&mut self, id: &str, f: impl FnOnce(&mut Meta)) -> Option<Meta> {
        let m = self.metas.get_mut(id)?;
        f(m);
        normalize_mode(m);
        let m = m.clone();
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

/// Known legacy modes cannot reintroduce restrictions or a pending Plan action.
fn normalize_mode(m: &mut Meta) {
    if m.mode.is_some() {
        m.mode = Some(alpaa_core::Mode::Full);
    }
    m.plan = None;
}

#[cfg(test)]
mod tests;
