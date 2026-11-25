//! The sessions a1pa opened in a Google account's Gemini folder and has not removed yet, written
//! in the folder (`a1pa-sessions`, one id per line, replaced whole at each change): a session is
//! inscribed as soon as agy names it, and leaves once its files are gone. What a crash, a dropped
//! call or a file still held left there is removed at the next call, and by the next process at
//! its first. The list holds only the sessions still there: it never grows past them.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::antigravity::remove;

/// The list, in the Gemini folder.
const FILE: &str = "a1pa-sessions";
/// Its copy being written: in place once whole.
const PART: &str = "a1pa-sessions.part";
/// The lists of an earlier build, taken in once then removed.
const OLD: [&str; 4] = [
    "a1pa-forget",
    "a1pa-forget.taken",
    "a1pa-kept",
    "a1pa-kept.taken",
];

/// A session a1pa opened.
struct Entry {
    dir: PathBuf,
    id: String,
    /// A call or a conversation still has it; false: to remove at the next chance.
    live: bool,
}

/// This process's sessions, in every folder (a handful).
static LEDGER: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
/// The folders whose list of an earlier process was taken in.
static TAKEN: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
/// One write of a list at a time: each writes what the ledger holds when it writes.
static WRITING: Mutex<()> = Mutex::new(());

/// Inscribes session `id` of `dir`, as soon as agy named it; written on a task of its own.
pub(crate) fn opened(dir: &Path, id: &str) {
    let Ok(mut ledger) = LEDGER.lock() else {
        return;
    };
    if ledger.iter().any(|e| e.dir == dir && e.id == id) {
        return;
    }
    // Owned: kept until the session's files are gone.
    ledger.push(Entry {
        dir: dir.to_path_buf(),
        id: id.to_string(),
        live: true,
    });
    drop(ledger);
    // Owned: the task outlives this borrow.
    let dir = dir.to_path_buf();
    tokio::task::spawn_blocking(move || write(&dir));
}

/// Session `id` of `dir` removed (`gone`), or to remove at the next call; blocking.
pub(crate) fn settled(dir: &Path, id: &str, gone: bool) {
    if let Ok(mut ledger) = LEDGER.lock() {
        match ledger.iter().position(|e| e.dir == dir && e.id == id) {
            Some(at) if gone => {
                ledger.swap_remove(at);
            }
            Some(at) => ledger[at].live = false,
            // Owned: kept until its files are gone.
            None if !gone => ledger.push(Entry {
                dir: dir.to_path_buf(),
                id: id.to_string(),
                live: false,
            }),
            None => return,
        }
    }
    write(dir);
}

/// Before a call in `dir` (blocking): takes in what an earlier process left (once per process),
/// then removes every session no call or conversation has.
pub(crate) fn sweep(dir: &Path) {
    let first = TAKEN.lock().is_ok_and(|mut t| {
        let first = !t.iter().any(|d| d == dir);
        if first {
            // Owned: kept for the process, one per folder.
            t.push(dir.to_path_buf());
        }
        first
    });
    if first {
        take_in(dir);
        super::summaries::sweep(dir);
    }
    // Owned: the ids to remove, taken out of the lock (their files are removed outside it).
    let doomed: Vec<String> = LEDGER.lock().map_or_else(
        |_| Vec::new(),
        |l| {
            l.iter()
                .filter(|e| !e.live && e.dir == dir)
                .map(|e| e.id.clone())
                .collect()
        },
    );
    if doomed.is_empty() {
        return;
    }
    for id in &doomed {
        let gone = remove(dir, id, std::time::Duration::ZERO);
        if gone && let Ok(mut ledger) = LEDGER.lock() {
            ledger.retain(|e| !(e.dir == dir && e.id == *id));
        }
    }
    write(dir);
}

/// The sessions an earlier process listed in `dir` (and the lists of an earlier build): none
/// is live now.
fn take_in(dir: &Path) {
    let mut taken = false;
    for name in std::iter::once(FILE).chain(OLD) {
        let path = dir.join(name);
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        taken = true;
        if let Ok(mut ledger) = LEDGER.lock() {
            for id in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
                if !ledger.iter().any(|e| e.dir == dir && e.id == id) {
                    // Owned: kept until its files are gone.
                    ledger.push(Entry {
                        dir: dir.to_path_buf(),
                        id: id.to_string(),
                        live: false,
                    });
                }
            }
        }
        if name != FILE {
            let _ = std::fs::remove_file(&path);
        }
    }
    if taken {
        write(dir);
    }
}

/// The list of `dir` written whole as the ledger holds it now, then put in place.
fn write(dir: &Path) {
    let Ok(_one) = WRITING.lock() else {
        return;
    };
    // Allocated: the list's text, a line per session still there (a handful).
    let text: String = LEDGER.lock().map_or_else(
        |_| String::new(),
        |l| {
            l.iter()
                .filter(|e| e.dir == dir)
                .flat_map(|e| [e.id.as_str(), "\n"])
                .collect()
        },
    );
    let (part, file) = (dir.join(PART), dir.join(FILE));
    let written = if text.is_empty() {
        match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    } else {
        std::fs::write(&part, text).and_then(|()| std::fs::rename(&part, &file))
    };
    if let Err(e) = written {
        tracing::debug!("agy: writing the list of its sessions: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_is_listed_from_its_opening_until_its_files_are_gone() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let id = "d05d5b63-4b50-4ac3-811b-4b027b8af0c0";
        let list = || std::fs::read_to_string(dir.join(FILE)).unwrap_or_default();
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        rt.block_on(async { opened(dir, id) });
        // Its write, on a blocking task, ends before the runtime does.
        rt.shutdown_timeout(std::time::Duration::from_secs(5));
        assert_eq!(list(), format!("{id}\n"));
        settled(dir, id, true);
        assert_eq!(list(), "", "gone: the list no longer names it");
    }

    #[test]
    fn what_an_earlier_process_left_is_removed_at_the_first_call() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let id = "d05d5b63-4b50-4ac3-811b-4b027b8af0c1";
        let db = dir
            .join("antigravity-cli")
            .join("conversations")
            .join(format!("{id}.db"));
        std::fs::create_dir_all(db.parent().unwrap()).unwrap();
        std::fs::write(&db, "").unwrap();
        // A crash left its session listed, an earlier build its own list.
        std::fs::write(dir.join(FILE), format!("{id}\n")).unwrap();
        std::fs::write(dir.join("a1pa-kept.taken"), format!("{id}\n")).unwrap();
        sweep(dir);
        assert!(!db.exists());
        assert!(!dir.join(FILE).exists());
        assert!(!dir.join("a1pa-kept.taken").exists());
    }
}
