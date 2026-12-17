//! The folders of the system's temporary folder a CLI's call works with: one of its own for a
//! call (`Scratch`), removed with it, and a chat's steady one (`steady`), kept. A call whose
//! process ends before its folder is removed (killed, a crash, a quit during a background call, a
//! folder still held when the process went) leaves it behind: the next a1pa that hosts the
//! engine removes it (`tidy`), knowing it by its name and its process gone (AGENTS.md §3, every
//! blocker repairs itself; docs/STORAGE.md, no byte kept without a reason).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// What a call's scratch folder serves: the word its name carries, by which `tidy` knows a1pa's
/// own from anything else in the temporary folder. Copied: a word's tag, passed by value.
#[derive(Clone, Copy)]
pub(crate) enum ScratchFor {
    Claude,
    Codex,
    CodexImage,
    Probe,
}

impl ScratchFor {
    const ALL: [ScratchFor; 4] = [
        ScratchFor::Claude,
        ScratchFor::Codex,
        ScratchFor::CodexImage,
        ScratchFor::Probe,
    ];

    fn word(self) -> &'static str {
        match self {
            ScratchFor::Claude => "claude",
            ScratchFor::Codex => "codex",
            ScratchFor::CodexImage => "codex-image",
            ScratchFor::Probe => "probe",
        }
    }
}

/// A scratch directory for one call, removed with it: `a1pa-<for>-<process id>-<n>`. Made only
/// by `new`, so that each one counts once in `LIVE`.
pub(crate) struct Scratch {
    path: PathBuf,
    /// Whether it counts in `LIVE`: a folder kept past its call (`outlives`) no longer does.
    counted: bool,
}

/// The scratch directories of this process that a departure waits for (`scratch_settled`): made,
/// not removed yet, and not kept past their call.
static LIVE: AtomicUsize = AtomicUsize::new(0);

impl Scratch {
    pub(crate) async fn new(serves: ScratchFor) -> std::io::Result<Scratch> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        // Empty: a process that ended with this id may have left one of the same name, emptied
        // here; one that cannot be (still held) is passed for the next name, a few times at most.
        let mut tries = 0;
        let path = loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            // Allocated: the folder's name and path, once a call; the scratch keeps the path.
            let name = format!("a1pa-{}-{}-{n}", serves.word(), std::process::id());
            let path = std::env::temp_dir().join(name);
            match tokio::fs::create_dir(&path).await {
                Ok(()) => break path,
                Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(e),
                Err(e) => {
                    let emptied = tokio::fs::remove_dir_all(&path).await.is_ok()
                        && tokio::fs::create_dir(&path).await.is_ok();
                    tries += 1;
                    if emptied {
                        break path;
                    }
                    if tries == 4 {
                        return Err(e);
                    }
                }
            }
        };
        LIVE.fetch_add(1, Ordering::SeqCst);
        Ok(Scratch {
            path,
            counted: true,
        })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// Kept past its call, with what still runs from it (a turn's background work): a
    /// departure no longer waits for it, and it goes with that work.
    pub(crate) fn outlives(&mut self) {
        if std::mem::replace(&mut self.counted, false) {
            LIVE.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// The folder a chat of `kind` works in, the same for every call and kept: empty, outside any
/// project (no project's settings reach it), and steady, as the CLI may name its working
/// directory in what it puts before our text (a folder per call would change every prefix).
pub(crate) async fn steady(kind: &str) -> std::io::Result<PathBuf> {
    let path = std::env::temp_dir().join(format!("a1pa-{kind}-chat"));
    tokio::fs::create_dir_all(&path).await?;
    Ok(path)
}

/// How often, and how far apart, a scratch directory still held is tried again (a tenth as far
/// apart in tests, where the process holding it ends at once, as long in all); the first try
/// again comes soon, as a process of the CLI's tree mostly lets go within milliseconds.
const SCRATCH_TRIES: u32 = if cfg!(test) { 200 } else { 20 };
const SCRATCH_FIRST: Duration = Duration::from_millis(25);
const SCRATCH_PAUSE: Duration = if cfg!(test) {
    Duration::from_millis(25)
} else {
    Duration::from_millis(250)
};

impl Drop for Scratch {
    fn drop(&mut self) {
        let counted = self.counted;
        let settled = move || {
            if counted {
                LIVE.fetch_sub(1, Ordering::SeqCst);
            }
        };
        // A few small files; the CLI that used them has exited or been killed. On Windows a
        // process of its tree can hold the directory a moment longer (seen live after a Codex
        // probe): it is tried again for a while, apart, so no directory stays behind.
        if gone(&self.path) {
            settled();
            return;
        }
        let path = std::mem::take(&mut self.path);
        let tried = std::thread::Builder::new()
            .name("a1pa-scratch".into())
            .spawn(move || {
                let mut removed = false;
                for k in 0..SCRATCH_TRIES {
                    std::thread::sleep(if k == 0 { SCRATCH_FIRST } else { SCRATCH_PAUSE });
                    if gone(&path) {
                        removed = true;
                        break;
                    }
                }
                if !removed {
                    tracing::debug!("could not remove {}", path.display());
                }
                settled();
            });
        if let Err(e) = tried {
            settled();
            tracing::debug!("could not try a scratch directory again: {e}");
        }
    }
}

/// Removes `path`; whether it is gone.
fn gone(path: &Path) -> bool {
    match std::fs::remove_dir_all(path) {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Waits until the scratch directories of this process are removed, `within` at most: a process
/// about to end (a quit) lets the calls it just stopped take theirs, and a directory still held
/// a moment longer go, rather than leave them for the next start's repair.
pub fn scratch_settled(within: Duration) {
    let start = Instant::now();
    while LIVE.load(Ordering::SeqCst) > 0 && start.elapsed() < within {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Removes, once per process, the scratch directories that processes now ended left in the
/// system's temporary folder (`tidy`); the count, logged. On the calling thread: it reads the
/// folder and, when one is there, the process list.
pub fn tidy_scratch() -> usize {
    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::SeqCst) {
        return 0;
    }
    let removed = tidy(&std::env::temp_dir(), crate::platform::running);
    if removed > 0 {
        tracing::info!("scratch: {removed} folders that ended processes left behind, removed");
    }
    removed
}

/// Removes from `temp` each scratch directory (`a1pa-<for>-<process id>-<n>`, a directory and
/// not a link) whose process is not among those `running` lists; never a chat's steady folder,
/// nor anything else. The process list is read only when there is one, and an empty list (the
/// system gave none) removes nothing. The count removed.
fn tidy(temp: &Path, running: impl FnOnce() -> Vec<u32>) -> usize {
    let Ok(entries) = std::fs::read_dir(temp) else {
        return 0;
    };
    // The candidates: a handful, each with its process id.
    let found: Vec<(PathBuf, u32)> = entries
        .flatten()
        .filter_map(|e| {
            let pid = owner(e.file_name().to_str()?)?;
            e.file_type().ok()?.is_dir().then(|| (e.path(), pid))
        })
        .collect();
    if found.is_empty() {
        return 0;
    }
    let mut live = running();
    if live.is_empty() {
        return 0;
    }
    live.sort_unstable();
    let mut removed = 0;
    for (path, pid) in found {
        if live.binary_search(&pid).is_ok() {
            continue;
        }
        match std::fs::remove_dir_all(&path) {
            Ok(()) => removed += 1,
            Err(e) => tracing::debug!("scratch {:?}: {e}", path.file_name()),
        }
    }
    removed
}

/// The process id a scratch directory's name carries; None: no scratch directory's name.
fn owner(name: &str) -> Option<u32> {
    let rest = name.strip_prefix("a1pa-")?;
    let (rest, n) = rest.rsplit_once('-')?;
    let (serves, pid) = rest.rsplit_once('-')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(n) || !digits(pid) || !ScratchFor::ALL.iter().any(|f| f.word() == serves) {
        return None;
    }
    pid.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_scratch_directory_goes_even_while_a_process_holds_it() {
        let scratch = Scratch::new(ScratchFor::Probe).await.unwrap();
        let path = scratch.path().to_path_buf();
        std::fs::write(path.join("instructions.md"), "x").unwrap();
        // A process still working in it as its scratch is dropped (Windows refuses the removal
        // then): it says it runs, then waits on its input until it is ended.
        #[cfg(windows)]
        let mut held = std::process::Command::new("cmd");
        #[cfg(windows)]
        held.args(["/Q", "/C", "echo ready& pause >NUL"]);
        #[cfg(not(windows))]
        let mut held = std::process::Command::new("sh");
        #[cfg(not(windows))]
        held.args(["-c", "echo ready; exec cat"]);
        let mut held = held
            .current_dir(&path)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut ready = String::new();
        std::io::BufRead::read_line(
            &mut std::io::BufReader::new(held.stdout.take().unwrap()),
            &mut ready,
        )
        .unwrap();
        assert_eq!(ready.trim(), "ready");
        drop(scratch);
        #[cfg(windows)]
        assert!(path.exists(), "the process held the directory");
        let _ = held.kill();
        let _ = held.wait();
        let mut waited = Duration::ZERO;
        while path.exists() && waited < SCRATCH_FIRST + SCRATCH_PAUSE * SCRATCH_TRIES {
            tokio::time::sleep(SCRATCH_PAUSE).await;
            waited += SCRATCH_PAUSE;
        }
        assert!(!path.exists(), "the scratch directory stayed behind");
    }

    /// Only a1pa's scratch directories whose process ended go: a running process's, a chat's
    /// steady folder, another program's, a test's account folder, a file and a link all stay.
    #[test]
    fn the_repair_removes_only_the_scratch_of_ended_processes() {
        // A folder of the test's own, never the system's temporary folder itself.
        let own = tempfile::tempdir().unwrap();
        let temp = own.path();
        let dir = |name: &str| {
            let path = temp.join(name);
            std::fs::create_dir(&path).unwrap();
            std::fs::write(path.join("system.txt"), "x").unwrap();
            path
        };
        let ended = [
            dir("a1pa-claude-404-3"),
            dir("a1pa-codex-image-404-7"),
            dir("a1pa-probe-405-0"),
        ];
        let kept = [
            dir("a1pa-claude-77-1"),
            dir("a1pa-claude-chat"),
            dir("a1pa-codex-chat"),
            dir("a1pa-pi-Alpa"),
            dir("a1pa-test-claude-404-1"),
            dir("a1pa-claude-404-x"),
            dir("other-claude-404-1"),
        ];
        let file = temp.join("a1pa-claude-404-9");
        std::fs::write(&file, "x").unwrap();
        #[cfg(unix)]
        let link = {
            let link = temp.join("a1pa-claude-404-5");
            std::os::unix::fs::symlink(&kept[0], &link).unwrap();
            link
        };
        assert_eq!(tidy(temp, || vec![9, 77]), 3);
        #[cfg(unix)]
        assert!(link.exists(), "a link is never followed nor removed");
        assert!(ended.iter().all(|p| !p.exists()));
        assert!(kept.iter().all(|p| p.exists()));
        assert!(file.exists());
        // A process list the system did not give removes nothing.
        let left = dir("a1pa-codex-404-2");
        assert_eq!(tidy(temp, Vec::new), 0);
        assert!(left.exists());
    }
}
