//! The process that keeps one background command (`super`): a1pa's own program again, started
//! apart from the app (`alpaa_connectors::start_apart`), so that it goes on when a1pa quits,
//! updates itself or crashes. It runs the command in a hidden console that all it starts shares,
//! writes its output in a bounded log, and says how it ended. It waits on the system, never looks
//! again and again: at rest, it costs its memory alone.
//!
//! What it shares with a1pa is files of the command's folder, and locks: it holds `ALIVE` until its
//! command ended, or it did itself, whoever ends it; `WATCH` until the first line asked about;
//! `WINDOWS` as long as a window the command opened stays. a1pa waits for a lock as one waits for
//! a process, whichever a1pa started it. No process number is kept, which another process may
//! have taken since: a stop goes by the command's job, or is asked of the keeper.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::bang::Interpreter;

/// The argument that makes a1pa's program a keeper; the command's folder follows it.
pub const ARG: &str = "--a1pa-keep";

/// Files of a command's folder. What it runs, read then removed by the keeper (its variables may
/// hold secrets); that it runs, with the name it is held by; the line asked about; how it ended.
pub(super) const SPEC: &str = "spec.json";
pub(super) const READY: &str = "ready.json";
pub(super) const TOLD: &str = "told";
pub(super) const END: &str = "end.json";
/// The locks.
pub(super) const ALIVE: &str = "alive";
pub(super) const WATCH: &str = "watch";
/// Held once the command ended, as long as a window it opened stays: the keeper then lives on
/// only to keep the job those windows are known by.
pub(super) const WINDOWS: &str = "windows";
/// What asks the keeper to end its command (`alpaa_connectors::end_held`; no file on Windows).
pub(super) const ASK: &str = "ask";
/// Its conversation is deleted for good: it must end, whichever a1pa finds it.
pub(super) const STOP: &str = "stop";
/// The output: what came last; its start and what came just before the last, past `PIECE`.
pub(super) const LOG: &str = "output.log";
pub(super) const FIRST: &str = "output.first.log";
pub(super) const BEFORE: &str = "output.before.log";

/// The log is made of three files of this size at most: an output keeps its start and its end,
/// 12 MiB in all, whatever it writes.
const PIECE: u64 = 4 << 20;
/// How long the output's last bytes are waited for once the command ended, before what it left
/// running is ended, then after.
const DRAIN: Duration = Duration::from_secs(2);
const LAST: Duration = Duration::from_secs(1);
/// A line longer than this is looked at up to there.
const LINE: usize = 8 << 10;

/// What a keeper runs.
#[derive(Serialize, Deserialize)]
pub(super) struct Spec {
    pub shell: Interpreter,
    pub line: String,
    /// The file the shell reads the line from (`bang::command`).
    pub script: Option<PathBuf>,
    pub dir: PathBuf,
    pub env: Vec<(String, String)>,
    /// Told at the first line that holds one of these (empty: never).
    pub tell: Vec<String>,
    /// The private desktop it runs on (`alpaa_connectors::bench::desktop`).
    pub desktop: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Ready {
    pub name: String,
    /// Where its windows show, for the a1pa that comes next.
    pub desktop: Option<String>,
}

/// How a command ended.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct End {
    /// None: by a signal.
    pub code: Option<i32>,
    /// When (ms since the epoch).
    pub at: i64,
    /// The bytes of its output its log does not hold.
    pub lost: u64,
    /// What it had left running, ended with it.
    pub left: Vec<String>,
    /// It never started: why, in the system's words.
    pub failed: Option<String>,
    /// Windows it opened stay (`WINDOWS`).
    pub windows: bool,
}

/// Runs the keeper (`ARG`).
pub fn main() -> i32 {
    match std::env::args_os().nth(2) {
        Some(dir) => keep(Path::new(&dir), PIECE),
        None => 2,
    }
}

/// Keeps the command of folder `dir` until it ends.
pub(super) fn keep(dir: &Path, piece: u64) -> i32 {
    let Ok(alive) = lock(&dir.join(ALIVE)) else {
        return 1;
    };
    let (end, hold) = match run(dir, piece) {
        Ok((end, hold)) => (end, Some(hold)),
        Err(e) => {
            let end = End {
                failed: Some(e.to_string()),
                at: crate::conversations::now_ms(),
                ..End::default()
            };
            (end, None)
        }
    };
    // Held before its end is said: a1pa then waits for it.
    let windows = end.windows.then(|| lock(&dir.join(WINDOWS)));
    let code = i32::from(place(dir, END, &end).is_err());
    match (&hold, windows) {
        (Some(hold), Some(Ok(_windows))) => {
            drop(alive);
            hold.windows_closed();
        }
        // Let go of by the system, once this process is gone: its end is told by that alone. Its
        // job too: a stop asked meanwhile still finds it.
        _ => std::mem::forget(alive),
    }
    std::mem::forget(hold);
    code
}

fn run(dir: &Path, piece: u64) -> io::Result<(End, alpaa_connectors::Hold)> {
    let spec = dir.join(SPEC);
    let read = std::fs::read(&spec);
    let _ = std::fs::remove_file(&spec);
    let spec: Spec = serde_json::from_slice(&read?)?;
    let tell = match spec.tell.is_empty() {
        true => None,
        false => Some((Words::new(spec.tell), lock(&dir.join(WATCH))?)),
    };
    let log = Log::new(dir, piece)?;
    let mut cmd = crate::bang::command(&spec.shell, &spec.line, spec.script.as_deref(), &spec.dir);
    if std::env::var_os("PYTHONUNBUFFERED").is_none() {
        // Python holds back what it writes to anything but a terminal: its log would stay empty
        // for minutes.
        cmd.env("PYTHONUNBUFFERED", "1");
    }
    cmd.envs(spec.env).env("GIT_TERMINAL_PROMPT", "0");
    // One pipe for both: the log has the lines in the order they were written.
    let (from, to) = io::pipe()?;
    cmd.stdout(to.try_clone()?).stderr(to);
    // Allocated: its name, once per command.
    let name = format!(
        "a1pa-run-{}-{}",
        std::process::id(),
        crate::conversations::now_ms()
    );
    let mut hold = alpaa_connectors::Hold::start(&mut cmd, &name, &dir.join(ASK))?;
    // The pipe's writing ends left are the command's own.
    drop(cmd);
    // Windows elsewhere than on the private desktop are the user's own.
    let bench = spec.desktop.is_some();
    let ready = Ready {
        name,
        desktop: spec.desktop,
    };
    if let Err(e) = place(dir, READY, &ready) {
        // a1pa could neither show it nor stop it. Asked, not killed first: it ends as by a stop.
        alpaa_connectors::end_held(&ready.name, &dir.join(ASK));
        hold.finish();
        return Err(e);
    }
    let (done, drained) = mpsc::channel();
    // Shared with the thread that reads, which may still run at the end.
    let lost = Arc::new(AtomicU64::new(0));
    let counted = Arc::clone(&lost);
    // Owned: the thread's own.
    let told = dir.to_path_buf();
    std::thread::spawn(move || {
        read_all(from, log, tell, &told, &counted);
        let _ = done.send(());
    });
    hold.wait()?;
    let at = crate::conversations::now_ms();
    // What still writes (the end of a pipeline) gets a moment to finish by itself.
    let whole = drained.recv_timeout(DRAIN).is_ok();
    let done = hold.finish();
    if !whole {
        let _ = drained.recv_timeout(LAST);
    }
    let end = End {
        code: done.code,
        at,
        lost: lost.load(Ordering::Relaxed),
        left: done.left,
        failed: None,
        windows: done.windows && bench,
    };
    Ok((end, hold))
}

/// The output read as it comes, into the log; the first line asked about told, once.
fn read_all(
    mut from: impl Read,
    mut log: Log,
    mut tell: Option<(Words, File)>,
    dir: &Path,
    lost: &AtomicU64,
) {
    // Allocated once: what a read takes.
    let mut buf = vec![0u8; 64 << 10];
    loop {
        let n = match from.read(&mut buf) {
            Ok(0) => return,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return,
        };
        log.add(&buf[..n]);
        lost.store(log.lost, Ordering::Relaxed);
        let seen = tell.as_mut().and_then(|(words, _)| words.seen(&buf[..n]));
        if let Some(line) = seen {
            if let Err(e) = std::fs::write(dir.join(TOLD), line) {
                tracing::debug!("a line of a background command is not told: {e}");
            }
            // Its lock goes: a1pa reads the line.
            tell = None;
        }
    }
}

/// Opens and locks `path`: its lock goes with the file's last handle, however the process ends.
pub(super) fn lock(path: &Path) -> io::Result<File> {
    let file = open_lock(path)?;
    file.lock()?;
    Ok(file)
}

pub(super) fn open_lock(path: &Path) -> io::Result<File> {
    File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
}

/// Writes file `name` of `dir` whole: beside, then in its place.
pub(super) fn place(dir: &Path, name: &str, what: &impl Serialize) -> io::Result<()> {
    let part = dir.join("part");
    std::fs::write(&part, serde_json::to_vec(what)?)?;
    std::fs::rename(&part, dir.join(name))
}

/// The words asked about, and the line being read.
struct Words {
    any: Vec<String>,
    line: Vec<u8>,
}

impl Words {
    fn new(any: Vec<String>) -> Words {
        Words {
            any,
            line: Vec::new(),
        }
    }

    /// `more` read: the first whole line that holds one of the words, whatever their case.
    fn seen(&mut self, more: &[u8]) -> Option<String> {
        let mut rest = more;
        while let Some(end) = rest.iter().position(|&b| b == b'\n' || b == b'\r') {
            self.take(&rest[..end]);
            rest = &rest[end + 1..];
            if self.holds() {
                let line = String::from_utf8_lossy(&self.line);
                return Some(alpaa_connectors::plain_output(&line));
            }
            self.line.clear();
        }
        self.take(rest);
        None
    }

    fn take(&mut self, more: &[u8]) {
        let room = LINE.saturating_sub(self.line.len());
        self.line.extend_from_slice(&more[..more.len().min(room)]);
    }

    fn holds(&self) -> bool {
        self.any.iter().any(|w| {
            self.line
                .windows(w.len().max(1))
                .any(|part| part.eq_ignore_ascii_case(w.as_bytes()))
        })
    }
}

/// The output on the disk: `LOG`, until it is as long as a piece; it then becomes `FIRST`, kept to
/// the end, and each one after it `BEFORE`, in the place of the last.
struct Log {
    dir: PathBuf,
    piece: u64,
    /// None: it could not be opened again; what comes is counted as lost.
    file: Option<File>,
    len: u64,
    lost: u64,
}

impl Log {
    fn new(dir: &Path, piece: u64) -> io::Result<Log> {
        Ok(Log {
            // Owned: the log outlives its opening, once per command.
            dir: dir.to_path_buf(),
            piece,
            file: Some(File::create(dir.join(LOG))?),
            len: 0,
            lost: 0,
        })
    }

    /// Never fails: a full disk loses lines, it does not hold the command.
    fn add(&mut self, more: &[u8]) {
        if self.len >= self.piece || self.file.is_none() {
            self.turn();
        }
        let written = match &mut self.file {
            Some(file) => file.write_all(more).is_ok(),
            None => false,
        };
        match written {
            true => self.len += more.len() as u64,
            false => self.lost += more.len() as u64,
        }
    }

    fn turn(&mut self) {
        self.file = None;
        let log = self.dir.join(LOG);
        let first = self.dir.join(FIRST);
        let to = match first.exists() {
            false => first,
            true => {
                let before = self.dir.join(BEFORE);
                self.lost += std::fs::metadata(&before).map_or(0, |m| m.len());
                before
            }
        };
        // A reader that shares nothing with a rename (Python's `open`) still lets it be read.
        let kept = std::fs::rename(&log, &to).is_ok() || std::fs::copy(&log, &to).is_ok();
        if !kept {
            self.lost += self.len;
        }
        self.len = 0;
        self.file = File::create(&log).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever it writes, an output takes three pieces at most: its start and its end, what is
    /// left out counted.
    #[test]
    fn a_long_output_keeps_its_start_and_its_end() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = Log::new(dir.path(), 100).unwrap();
        for n in 0..100 {
            log.add(format!("line {n:04}\n").as_bytes());
        }
        let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();
        let (first, before, last) = (read(FIRST), read(BEFORE), read(LOG));
        assert!(first.starts_with("line 0000\n"), "{first}");
        assert!(last.ends_with("line 0099\n"), "{last}");
        let kept = first.len() + before.len() + last.len();
        assert!(kept <= 300, "{kept}");
        assert_eq!(kept as u64 + log.lost, 1000);
        // What is kept of the end follows on.
        assert!(format!("{before}{last}").contains("line 0089\nline 0090\n"));
    }

    /// A line asked about is found across two reads, whatever its case, and told without its
    /// colors; a line not ended yet is not.
    #[test]
    fn the_first_line_asked_about_is_seen_whole() {
        let mut words = Words::new(vec!["listening on".into(), "error".into()]);
        assert_eq!(words.seen(b"starting\r\nserver \x1b[32mListen"), None);
        assert_eq!(words.seen(b"ing on\x1b[0m 3000"), None);
        assert_eq!(
            words.seen(b" now\nerror: later\n").as_deref(),
            Some("server Listening on 3000 now")
        );
        assert_eq!(Words::new(vec!["x".into()]).seen(b"a\nb\n"), None);
    }
}
