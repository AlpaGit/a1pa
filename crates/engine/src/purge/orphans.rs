//! Agents' sessions that no conversation names, in the account folders a1pa keeps itself (never
//! one the user's settings point at: those hold the user's own sessions).
//!
//! agy's (`google`): each session in such a Google folder is a1pa's: a temporary agent's (a
//! title, a side question) whose files agy left, a session an account replaced, or one of a
//! conversation deleted before these were erased with it. One untouched for `GRACE` goes, its
//! files and its artifacts with it (`antigravity::erase`); a younger one may be a call that has
//! not named its session yet.
//!
//! Codex's (`codex_accounts`): the ChatGPT account folders where its threads are looked for, the
//! session eraser keeping to those a1pa made (`Erase::Unnamed`), as its folder shares the user's
//! Codex sessions.

use std::collections::HashSet;
use std::path::Path;
use std::time::SystemTime;

use crate::Inner;
use crate::config::{ConnectorConfig, ConnectorKind};

use super::sweep::GRACE;

/// Sessions erased, and their bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Erased {
    pub sessions: usize,
    pub bytes: u64,
}

/// Erases the sessions of a1pa's own Google account folders that no conversation names, untouched
/// since `now - GRACE`. Blocking: it lists and deletes folders.
pub(super) fn google(inner: &Inner, now: SystemTime) -> Erased {
    let Some(before) = now.checked_sub(GRACE) else {
        return Erased::default();
    };
    // Owned: the ids outlive the list's lock (a few thousand).
    let named: HashSet<String> = inner
        .convs
        .lock()
        .iter()
        .filter_map(|m| m.sessions.session.as_ref())
        .map(|s| s.id.clone())
        .collect();
    // Owned: the folders outlive the settings' lock (a few).
    let dirs: Vec<std::path::PathBuf> = inner
        .config
        .read()
        .connectors
        .iter()
        .filter(|c| c.kind == ConnectorKind::GoogleAccount && c.config_dir.is_none())
        .map(|c| crate::google::account_dir(c, &inner.paths))
        .collect();
    let mut erased = Erased::default();
    for dir in &dirs {
        let found = in_folder(dir, &named, before);
        erased.sessions += found.sessions;
        erased.bytes += found.bytes;
    }
    erased
}

/// The ChatGPT account folders a1pa keeps itself: each such account in the settings, and each
/// folder of `accounts/` an account removed from the settings left behind (a Codex login,
/// `auth.json`, in it), as an account of that name. Blocking: it lists a folder.
pub(super) fn codex_accounts(inner: &Inner) -> Vec<ConnectorConfig> {
    // Owned: the settings outlive the settings' lock (a few accounts).
    let mut found: Vec<ConnectorConfig> = Vec::new();
    // Owned: the names of every account in the settings, for the folders left behind.
    let known: HashSet<String>;
    {
        let config = inner.config.read();
        found.extend(
            config
                .connectors
                .iter()
                .filter(|c| c.kind == ConnectorKind::ChatgptAccount && c.config_dir.is_none())
                .cloned(),
        );
        known = config.connectors.iter().map(|c| c.id.clone()).collect();
    }
    let Ok(entries) = std::fs::read_dir(inner.paths.accounts()) else {
        return found;
    };
    for e in entries.flatten() {
        let Ok(id) = e.file_name().into_string() else {
            continue;
        };
        // A folder of its own only: a link or a junction leads to a folder a1pa does not keep.
        if known.contains(&id)
            || !e.file_type().is_ok_and(|t| t.is_dir())
            || !e.path().join("auth.json").is_file()
        {
            continue;
        }
        found.push(ConnectorConfig {
            name: id.clone(),
            id,
            kind: ConnectorKind::ChatgptAccount,
            key: None,
            base_url: None,
            config_dir: None,
            server: None,
            agent: None,
            cli: None,
            own_models: None,
        });
    }
    found
}

/// The sessions of account folder `dir` not in `named` and untouched since `before`, erased.
fn in_folder(dir: &Path, named: &HashSet<String>, before: SystemTime) -> Erased {
    let app = dir.join("antigravity-cli");
    // Allocated: the ids found in the folder, once per pass.
    let mut ids: HashSet<String> = HashSet::new();
    for (sub, cut) in [("conversations", ".db"), ("brain", "")] {
        let Ok(entries) = std::fs::read_dir(app.join(sub)) else {
            continue;
        };
        for e in entries.flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            let id = match cut {
                "" => &name[..],
                cut => name.split(cut).next().unwrap_or(""),
            };
            if is_session(id) && !named.contains(id) {
                ids.insert(id.to_string());
            }
        }
    }
    let mut erased = Erased::default();
    for id in ids {
        // Allocated: a session's places, a handful per session looked at.
        let places = [
            app.join("conversations").join(format!("{id}.db")),
            app.join("conversations").join(format!("{id}.db-wal")),
            app.join("brain").join(&id),
            app.join("annotations").join(format!("{id}.pbtxt")),
        ];
        let touched = places
            .iter()
            .filter_map(|p| p.metadata().and_then(|m| m.modified()).ok())
            .max();
        if touched.is_none_or(|t| t >= before) {
            continue;
        }
        let bytes: u64 = places.iter().map(|p| tree_bytes(p)).sum();
        if alpaa_connectors::antigravity::erase(dir, &id) {
            erased.sessions += 1;
            erased.bytes += bytes;
        }
    }
    erased
}

/// Whether `id` can be a session's: a UUID.
fn is_session(id: &str) -> bool {
    id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// The bytes below `path` (a file's own), links not followed.
fn tree_bytes(path: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(path) else {
        return std::fs::symlink_metadata(path)
            .map_or(0, |m| if m.is_file() { m.len() } else { 0 });
    };
    entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| !t.is_symlink()))
        .map(|e| tree_bytes(&e.path()))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &str = "0d22fe9e-bf89-4afe-87dc-d18d8cbb4d78";
    const NAMED: &str = "3ee07d5d-810c-4347-9cce-be0a721d06aa";
    const YOUNG: &str = "593130b5-d79b-440b-9d53-79e72f609d6a";

    /// A session no conversation names goes once untouched for its grace, its folder with it; a
    /// named one, and one touched within the grace, stay.
    #[test]
    fn a_session_nothing_names_goes_once_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("antigravity-cli");
        for id in [OLD, NAMED, YOUNG] {
            std::fs::create_dir_all(app.join("brain").join(id)).unwrap();
            std::fs::write(app.join("brain").join(id).join("log.txt"), b"words").unwrap();
            std::fs::create_dir_all(app.join("conversations")).unwrap();
            std::fs::write(app.join("conversations").join(format!("{id}.db")), b"db").unwrap();
        }
        let named: HashSet<String> = [NAMED.to_string()].into();
        // Untouched since an hour from now: all of them but YOUNG, written to two hours from now.
        let now = SystemTime::now();
        let before = now + std::time::Duration::from_secs(3600);
        std::fs::File::options()
            .write(true)
            .open(app.join("conversations").join(format!("{YOUNG}.db")))
            .unwrap()
            .set_modified(now + std::time::Duration::from_secs(7200))
            .unwrap();
        let erased = in_folder(dir.path(), &named, before);
        assert_eq!(
            erased,
            Erased {
                sessions: 1,
                bytes: 7
            }
        );
        assert!(!app.join("brain").join(OLD).exists());
        assert!(!app.join("conversations").join(format!("{OLD}.db")).exists());
        assert!(app.join("brain").join(NAMED).exists());
        assert!(app.join("brain").join(YOUNG).exists());
    }
}
