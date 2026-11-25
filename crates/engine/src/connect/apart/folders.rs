//! The folders made for logins apart (`accounts/<id>.<n>`): each made empty and marked untaken
//! (`UNTAKEN`, an empty file) until an account takes it; one no account took (its login given
//! up, still running when a1pa stopped waiting, or a1pa closed meanwhile) goes, at once or at the
//! next start (docs/CONNECTORS.md §1.2).

use std::ffi::OsStr;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::same_folder;
use crate::Inner;
use crate::config::ConnectorConfig;

/// The mark of a folder made for a login apart that no account took yet: an empty file, gone
/// once an account takes the folder.
pub(super) const UNTAKEN: &str = ".a1pa-login";

/// A folder made now for account `id`'s login apart, empty but for its mark: the first
/// `<accounts>/<id>.<n>` that does not exist. A folder an earlier login left (signed in, or
/// half) is never taken for this one's, and no account names it: the login's own end alone
/// says it signed in there.
pub(super) fn fresh_folder(accounts: &Path, id: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(accounts)?;
    for n in 1..u32::MAX {
        // Built per try: a name, a try or two per gesture.
        let dir = accounts.join(format!("{id}.{n}"));
        match std::fs::create_dir(&dir) {
            Ok(()) => {
                return match std::fs::File::create(dir.join(UNTAKEN)) {
                    Ok(_) => Ok(dir),
                    Err(e) => {
                        // Unmarked, nothing would ever remove it: it goes now.
                        let _ = std::fs::remove_dir(&dir);
                        Err(e)
                    }
                };
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("no folder left to make"))
}

/// The account whose login apart made `name` (`<id>.<n>`, `n` from 1); None: another folder.
fn login_of(name: &OsStr) -> Option<&str> {
    let (id, n) = name.to_str()?.rsplit_once('.')?;
    let made = !id.is_empty() && n.parse::<u32>().is_ok_and(|n| n >= 1);
    made.then_some(id)
}

/// Removes from `accounts` the folders made for logins apart that no account took: marked
/// untaken, none of `used` (the folders the connectors name), and no login apart of their
/// account under way (`runs`). Answers how many went; one that cannot go yet (a file held open)
/// stays for the next start.
pub(super) fn untaken_go(accounts: &Path, used: &[PathBuf], runs: impl Fn(&str) -> bool) -> usize {
    let Ok(entries) = std::fs::read_dir(accounts) else {
        return 0;
    };
    let mut gone = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(id) = login_of(&name) else {
            continue;
        };
        let dir = entry.path();
        if !dir.join(UNTAKEN).is_file() || used.iter().any(|u| same_folder(u, &dir)) || runs(id) {
            continue;
        }
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => gone += 1,
            Err(e) => tracing::debug!("a login apart's folder stays until the next start: {e}"),
        }
    }
    gone
}

/// The folder made for a login apart that no account took: only that login knew it.
pub(super) async fn discard(there: &ConnectorConfig) {
    // Owned: the folder goes on a blocking thread.
    let Some(dir) = there.config_dir.clone() else {
        return;
    };
    match tokio::task::spawn_blocking(move || std::fs::remove_dir_all(dir)).await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => tracing::debug!("a login apart's folder stays: {e}"),
        Err(e) => tracing::debug!("a login apart's folder stays: {e}"),
    }
}

/// The folder a login apart made, taken by its account: its mark goes. One left by a crash is
/// harmless: an account names the folder, which never goes.
pub(super) async fn taken(there: &ConnectorConfig) {
    // Owned: the mark goes on a blocking thread.
    let Some(mark) = there.config_dir.as_deref().map(|d| d.join(UNTAKEN)) else {
        return;
    };
    match tokio::task::spawn_blocking(move || std::fs::remove_file(mark)).await {
        Ok(Ok(())) => {}
        Ok(Err(e)) => tracing::debug!("a login apart's mark stays: {e}"),
        Err(e) => tracing::debug!("a login apart's mark stays: {e}"),
    }
}

impl Inner {
    /// At the start, off its path: the folders made for logins apart that no account took go
    /// (`untaken_go`).
    pub(crate) fn drop_untaken_logins(self: &Arc<Self>) {
        // Shared with the blocking task.
        let inner = Arc::clone(self);
        self.rt.spawn_blocking(move || {
            let accounts = inner.paths.accounts();
            // The folders the accounts name, a handful, read once.
            let used: Vec<PathBuf> = inner
                .config
                .read()
                .connectors
                .iter()
                .filter(|c| c.kind.is_account())
                .map(|c| crate::connect::account_dir(c, &inner.paths))
                .collect();
            let gone = untaken_go(&accounts, &used, |id| inner.aparts.runs(id));
            if gone > 0 {
                tracing::info!("{gone} folder(s) of logins apart no account took removed");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// At the start, a folder made for a login that no account took goes; one an account names
    /// (its mark left by a crash), one whose login runs, an account's own folder and any other
    /// stay.
    #[test]
    fn the_folders_of_logins_no_account_took_go() {
        let dir = tempfile::tempdir().unwrap();
        let accounts = dir.path().join("accounts");
        let made = |name: &str, untaken: bool| {
            let d = accounts.join(name);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("auth.json"), "{}").unwrap();
            if untaken {
                std::fs::write(d.join(UNTAKEN), "").unwrap();
            }
            d
        };
        let given_up = made("acct.1", true);
        let named = made("acct.2", true);
        let running = made("other.1", true);
        let own = made("acct", false);
        let unmarked = made("notes.3", false);
        let gone = untaken_go(&accounts, std::slice::from_ref(&named), |id| id == "other");
        assert_eq!(gone, 1);
        assert!(!given_up.exists());
        for kept in [named, running, own, unmarked] {
            assert!(kept.join("auth.json").is_file(), "{kept:?}");
        }
    }
}
