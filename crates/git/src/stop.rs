//! A run of git's the user stops (a sync's fetch or push): git asked to end so that it lets go
//! of what it holds, ended if it does not, waited for; and the locks a run ended halfway leaves
//! in the repository taken away, so that no later git finds them and refuses.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Whether the user stopped the sync (asked between its steps, and while git reaches the
/// remote).
pub type Halt<'a> = &'a (dyn Fn() -> bool + Send + Sync);

/// How often a stop is looked for while git reaches the remote.
pub(crate) const HALT_EVERY: Duration = Duration::from_millis(50);

/// How long git gets to end once asked (it takes its own locks away), before it is ended.
#[cfg(unix)]
const LET_GO: Duration = Duration::from_secs(1);

/// Ends `child`, a git the user stopped, and waits for it: under Unix asked first (a terminate
/// signal, on which git takes its own lock files away), ended if it does not within `LET_GO`;
/// Windows has no word to send a process with no console, it is ended at once.
pub(crate) async fn end(child: &mut tokio::process::Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // Allocated: the process's number in words, once a stop.
        let pid = pid.to_string();
        let asked = tokio::process::Command::new("kill")
            .args(["-TERM", &pid])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .await
            .is_ok_and(|s| s.success());
        if asked && tokio::time::timeout(LET_GO, child.wait()).await.is_ok() {
            return;
        }
    }
    // Ended, then waited for: what it held is let go once this returns.
    let _ = child.kill().await;
}

/// How old a lock a fetch or a push takes is before nothing can be holding it any more (a git
/// holds one for an instant): one a git ended where nobody saw left it (a1pa closing on it).
const STALE: Duration = Duration::from_secs(10 * 60);

/// Takes away the lock files a git ended halfway left where a fetch or a push takes them (the
/// references, `packed-refs`, `shallow`, in the repository's common git folder): only those
/// written since it started (`since`), once it ended. A git of the user's own that took one of
/// those same locks in that same moment, outside a1pa, would lose it: a1pa's own never do (the
/// repository's lock), and a git holds such a lock for an instant.
pub(crate) fn clear_locks(git_dir: &Path, since: SystemTime) {
    clear(git_dir, &["packed-refs.lock", "shallow.lock"], |t| {
        t >= since
    });
}

/// The same for those of the references left long enough ago (`STALE`) that no git holds them: by
/// a git ended where nobody waited for it (a1pa closing on a fetch or a push), which would refuse
/// every later one. Not `shallow.lock`, which a long fetch of the user's holds all along.
pub(crate) fn clear_stale_locks(git_dir: &Path) {
    let Some(before) = SystemTime::now().checked_sub(STALE) else {
        return;
    };
    clear(git_dir, &["packed-refs.lock"], |t| t <= before);
}

/// Takes away the locks where a fetch or a push takes them (`names` in the common git folder,
/// and the references') whose time `pick` says.
fn clear(git_dir: &Path, names: &[&str], pick: impl Fn(SystemTime) -> bool) {
    let common = common_dir(git_dir);
    let fresh = |path: &Path| {
        std::fs::symlink_metadata(path)
            .and_then(|m| m.modified())
            .is_ok_and(&pick)
    };
    for name in names {
        let lock = common.join(name);
        if fresh(&lock) {
            let _ = std::fs::remove_file(&lock);
        }
    }
    // Built once: the folders of references still to walk, a few.
    let mut dirs = vec![common.join("refs")];
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "lock") && fresh(&path) {
                let _ = std::fs::remove_file(&path);
            }
        }
    }
}

/// The repository's common git folder: a linked working tree's git folder names it (its
/// references live there), else the git folder itself.
fn common_dir(git_dir: &Path) -> PathBuf {
    match std::fs::read_to_string(git_dir.join("commondir")) {
        Ok(rel) => git_dir.join(rel.trim()),
        // Owned: the folder outlives the borrow.
        Err(_) => git_dir.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lock a git ended halfway left goes; one from before it started (another git's, or
    /// older) stays, and so does a file that is no lock.
    #[test]
    fn only_the_locks_a_stopped_git_left_go() {
        let dir = tempfile::tempdir().expect("tempdir");
        let git_dir = dir.path();
        let refs = git_dir.join("refs").join("remotes").join("origin");
        std::fs::create_dir_all(&refs).expect("refs");
        let old = refs.join("old.lock");
        std::fs::write(&old, b"").expect("old lock");
        let before = SystemTime::now() - Duration::from_secs(60);
        std::fs::File::options()
            .write(true)
            .open(&old)
            .and_then(|f| f.set_modified(before))
            .expect("aged");
        let since = SystemTime::now() - Duration::from_secs(1);
        let left = refs.join("main.lock");
        let packed = git_dir.join("packed-refs.lock");
        let branch = refs.join("main");
        for f in [&left, &packed, &branch] {
            std::fs::write(f, b"x").expect("write");
        }
        clear_locks(git_dir, since);
        assert!(!left.exists() && !packed.exists());
        assert!(old.exists() && branch.exists());
        // Left long ago (a git ended where nobody waited): it goes at the next sync.
        std::fs::File::options()
            .write(true)
            .open(&old)
            .and_then(|f| f.set_modified(before - STALE))
            .expect("aged");
        clear_stale_locks(git_dir);
        assert!(!old.exists() && branch.exists());
    }
}
