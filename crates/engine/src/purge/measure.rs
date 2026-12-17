//! What takes the room on the disk, by kind (the settings' "Disk space"), read only: nothing is
//! written, moved nor locked, and a file that can't be read counts for nothing.
//!
//! The data folder's parts, and outside it what a1pa's conversations keep in their agents'
//! folders: the ChatGPT and Claude accounts' own folders (Codex keeps its threads there), the
//! Claude Code sessions of a1pa's conversations in the store all Claude accounts share (only
//! theirs: the user's own sessions are not a1pa's), and the Google accounts' folders (agy keeps
//! its sessions there). A link is never followed (an account's shared folders are the user's),
//! and a file's links count once (the store's `files/<id>.<ext>`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::config::ConnectorKind;
use crate::{Engine, Inner};

/// A kind of what the disk holds for a1pa.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The conversations' folders out of the trash: journals, their indexes, sub-agents'
    /// threads.
    Conversations,
    /// The conversations' folders in the trash.
    Trash,
    /// The files joined to messages, drafts and queues (`files/`).
    Files,
    /// The search index (`search.db`).
    Search,
    /// The ChatGPT and Claude accounts' own folders (`accounts/`): Codex's threads, the CLIs'
    /// settings and caches.
    Accounts,
    /// The Claude Code sessions of a1pa's conversations, in the store the accounts share.
    ClaudeSessions,
    /// The Google accounts' folders: agy's sessions.
    GoogleSessions,
    /// The shared browser's profile and runtime.
    Browser,
    /// The rest of the data folder.
    Other,
}

/// The bytes of each kind, the largest first, without the empty ones.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiskUse {
    pub kinds: Vec<(Kind, u64)>,
}

impl DiskUse {
    /// Every kind's bytes together.
    pub fn total(&self) -> u64 {
        self.kinds.iter().map(|(_, b)| b).sum()
    }
}

impl Engine {
    /// What takes the room on the disk, by kind. Blocking (it walks folders: seconds over tens
    /// of gigabytes): the caller runs it off its interface's thread.
    pub fn disk_use(&self) -> DiskUse {
        measure(&self.inner)
    }
}

fn measure(inner: &Arc<Inner>) -> DiskUse {
    let data = &inner.paths.data;
    let (trashed, claude_ids): (HashSet<String>, Vec<String>) = {
        let convs = inner.convs.lock();
        let config = inner.config.read();
        let claude = |c: &str| {
            config
                .connector(c)
                .is_some_and(|c| c.kind == ConnectorKind::AnthropicAccount)
        };
        (
            convs
                .iter()
                .filter(|m| m.trashed.is_some())
                // Owned: the ids outlive the list's lock.
                .map(|m| m.id.clone())
                .collect(),
            convs
                .iter()
                .filter_map(|m| m.sessions.session.as_ref())
                .filter(|s| claude(&s.connector))
                // Owned: the ids outlive the list's lock.
                .map(|s| s.id.clone())
                .collect(),
        )
    };
    let mut conversations = 0;
    let mut trash = 0;
    if let Ok(entries) = std::fs::read_dir(inner.paths.conversations()) {
        for e in entries.flatten() {
            let bytes = tree_bytes(&e.path());
            match trashed.contains(e.file_name().to_string_lossy().as_ref()) {
                true => trash += bytes,
                false => conversations += bytes,
            }
        }
    }
    let files = store_bytes(&data.join("files"));
    let search: u64 = ["search.db", "search.db-wal", "search.db-shm"]
        .iter()
        .map(|n| file_bytes(&data.join(n)))
        .sum();
    let accounts = tree_bytes(&inner.paths.accounts());
    let browser = tree_bytes(&data.join("browser"));
    // The Google accounts' folders, wherever they are (the machine's own data folder).
    let google_dirs: Vec<PathBuf> = inner
        .config
        .read()
        .connectors
        .iter()
        .filter(|c| c.kind == ConnectorKind::GoogleAccount)
        .map(|c| crate::connect::account_dir(c, &inner.paths))
        .collect();
    let google: u64 = google_dirs
        .iter()
        .filter(|d| !d.starts_with(data))
        .map(|d| tree_bytes(d))
        .sum();
    let google_inside: u64 = google_dirs
        .iter()
        .filter(|d| d.starts_with(data))
        .map(|d| tree_bytes(d))
        .sum();
    let claude = crate::connect::default_account_dir(ConnectorKind::AnthropicAccount, &inner.paths)
        .map_or(0, |user| {
            sessions_bytes(&user.join("projects"), &claude_ids)
        });
    // The rest: the data folder's other entries (a Google account's folder there is counted
    // with the others).
    let counted = |p: &Path| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        matches!(name, "conversations" | "files" | "accounts" | "browser")
            || name.starts_with("search.db")
            || google_dirs.iter().any(|d| d.starts_with(p))
    };
    let other: u64 = std::fs::read_dir(data)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| !counted(p))
        .map(|p| tree_bytes(&p))
        .sum();
    let mut kinds = vec![
        (Kind::Conversations, conversations),
        (Kind::Trash, trash),
        (Kind::Files, files),
        (Kind::Search, search),
        (Kind::Accounts, accounts),
        (Kind::ClaudeSessions, claude),
        (Kind::GoogleSessions, google + google_inside),
        (Kind::Browser, browser),
        (Kind::Other, other),
    ];
    kinds.retain(|(_, b)| *b > 0);
    kinds.sort_by_key(|(_, b)| std::cmp::Reverse(*b));
    DiskUse { kinds }
}

fn file_bytes(path: &Path) -> u64 {
    std::fs::symlink_metadata(path).map_or(0, |m| if m.is_file() { m.len() } else { 0 })
}

/// The bytes of the files below `dir`, its links not followed.
fn tree_bytes(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return file_bytes(dir);
    };
    let mut total = 0;
    for e in entries.flatten() {
        let Ok(kind) = e.file_type() else {
            continue;
        };
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            total += tree_bytes(&e.path());
        } else {
            total += e.metadata().map_or(0, |m| m.len());
        }
    }
    total
}

/// The store's bytes: each file once (its `<id>.<ext>` links are the same bytes).
fn store_bytes(store: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(store) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let b = name.as_encoded_bytes();
            !(b.len() > 33 && b[32] == b'.' && b[..32].iter().all(u8::is_ascii_hexdigit))
        })
        .map(|e| e.metadata().map_or(0, |m| m.len()))
        .sum()
}

/// The bytes of Claude Code sessions `ids` in its `projects` folder: each one's log and folder,
/// in whichever project folder holds it.
fn sessions_bytes(projects: &Path, ids: &[String]) -> u64 {
    if ids.is_empty() {
        return 0;
    }
    let ids: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let Ok(entries) = std::fs::read_dir(projects) else {
        return 0;
    };
    let mut total = 0;
    for project in entries.flatten() {
        let Ok(inside) = std::fs::read_dir(project.path()) else {
            continue;
        };
        for e in inside.flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            let id = name.strip_suffix(".jsonl").unwrap_or(&name);
            if ids.contains(id) {
                total += tree_bytes(&e.path());
            }
        }
    }
    total
}
