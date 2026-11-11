//! Where the logs go (AGENTS.md §5), for the window and the terminal alike.
//!
//! - Warnings and errors: `a1pa.log` in the data folder, moved to `a1pa.old.log` once it would
//!   pass 1 MB (2 MB on disk at most). It is opened only when such a line comes: nothing is
//!   written while all goes well.
//! - Everything from debug up: a ring in memory, which the diagnostic carries ("Copy
//!   diagnostic").
//! - `trace` is kept nowhere: conversation content never goes above it.
//! - A panic: written to `a1pa.log` at once, from the thread that panics (the process may be
//!   going down, its writer thread with it), and kept in the ring.
//!
//! A line repeated at once is counted, not kept again. The file is written by a thread of its
//! own (no disk on the thread that logs, the UI's included), and opened for each batch of lines,
//! so a window and a terminal on one folder share it.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::io::Write as _;
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Where a panic is written (`install`): the data folder's `a1pa.log`.
static PANIC_FILE: OnceLock<PathBuf> = OnceLock::new();
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::time::Duration;

use parking_lot::Mutex;
use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

/// Bytes a log file holds at most, before it becomes the old one.
const FILE_MAX: u64 = 1024 * 1024;
/// Bytes of lines the ring keeps.
const RING_MAX: usize = 64 * 1024;
/// Bytes of one line at most (a longer one is cut).
const LINE_MAX: usize = 2048;
/// Lines on their way to the file past which more are dropped (a writer stuck on a slow disk
/// never grows memory).
const ON_THE_WAY: usize = 256;
/// A repeated line's count is written once the repeats stop for this long.
const QUIET: Duration = Duration::from_secs(5);

pub const FILE: &str = "a1pa.log";
pub const OLD_FILE: &str = "a1pa.old.log";

/// Sets where this process's logs go: the warnings in `data`, everything else in memory, and
/// every line on stderr too if `echo` (a debug window, whose console is the developer's). Once
/// per process; a second call changes nothing.
pub fn install(data: &Path, echo: bool) {
    let (tx, rx) = sync_channel::<String>(ON_THE_WAY);
    // Owned by the writer thread, which outlives this call.
    let path = data.join(FILE);
    let logs = Logs { file: tx, echo };
    if tracing::subscriber::set_global_default(logs).is_err() {
        return;
    }
    // Owned by the hook, which lives as long as the process (and kept for `panicked`).
    let _ = PANIC_FILE.set(data.join(FILE));
    let previous = std::panic::take_hook();
    std::panic::set_hook(crash_hook(data.join(FILE), previous));
    let spawned = std::thread::Builder::new()
        .name("a1pa-logs".into())
        .spawn(move || write_lines(&path, FILE_MAX, &rx));
    if spawned.is_err() {
        // No writer: the lines stay in the ring, and the file is never written (this line, owned
        // by the ring, says so once).
        ring()
            .lock()
            .push(now(), "WARN  logs: the log file can't be written".into());
    }
}

/// What a panic hook is.
type Hook = Box<dyn Fn(&PanicHookInfo<'_>) + Send + Sync + 'static>;

/// A panic, written to `path` at once from the thread that panics: the process may be going
/// down, and its writer thread with it. The only disk on the thread that logs, the UI's
/// included: a crash's line must land. Kept in the ring too (a task's panic leaves the process
/// running, and its diagnostic says it), unless the ring's lock is held there. Then the hook that
/// was set before runs (the default one prints it where a console shows it).
fn crash_hook(path: PathBuf, previous: Hook) -> Hook {
    Box::new(move |info| {
        write_panic(&path, info);
        previous(info);
    })
}

/// A panic, as `crash_hook` writes it, for a hook set over it that does not hand it on (the
/// terminal's, off its drawing thread): nothing if the logs were never installed.
pub fn panicked(info: &PanicHookInfo<'_>) {
    if let Some(path) = PANIC_FILE.get() {
        write_panic(path, info);
    }
}

/// One line: the thread, where it panicked, and its message when that is a fixed text. A message
/// made of values (an assertion, a cut in a string) may quote a conversation, which never goes
/// above `trace` (AGENTS.md §5): only that it was there is said.
fn write_panic(path: &Path, info: &PanicHookInfo<'_>) {
    let thread = std::thread::current();
    let place = info
        .location()
        .map_or_else(String::new, |l| format!(" at {}:{}", l.file(), l.line()));
    let said = match info.payload().downcast_ref::<&str>() {
        Some(fixed) => fixed.replace('\n', " "),
        None => "(its message is left out: it may quote data)".to_string(),
    };
    // One line for the file and the ring, and its stamped copy for the file: built once per
    // panic, on the way down.
    let mut text = format!(
        "ERROR panic in thread '{}'{place}: {said}",
        thread.name().unwrap_or("unnamed")
    );
    cut(&mut text, LINE_MAX);
    let at = now();
    append(path, FILE_MAX, &format!("{}\n", stamped(at, &text)));
    if let Some(mut ring) = ring().try_lock() {
        ring.push(at, text);
    }
}

/// A warning written to the file at once, from the calling thread, for a process about to end
/// (the launcher of a version on trial leaves as soon as it is done, before its writer thread
/// would get to the line). Kept in the ring too. Nothing if the logs were never installed.
pub fn warn_at_once(text: &str) {
    let Some(path) = PANIC_FILE.get() else {
        return;
    };
    // One line for the file and the ring, built once: a rare event (a version that did not
    // start), never on a hot path.
    let mut line = format!("WARN  {text}");
    cut(&mut line, LINE_MAX);
    let at = now();
    append(path, FILE_MAX, &format!("{}\n", stamped(at, &line)));
    ring().lock().push(at, line);
}

/// The ring's lines, oldest first, each with its local time.
pub fn recent() -> Vec<String> {
    ring().lock().lines()
}

fn ring() -> &'static Mutex<Ring> {
    static RING: OnceLock<Mutex<Ring>> = OnceLock::new();
    RING.get_or_init(|| Mutex::new(Ring::default()))
}

/// Seconds since the epoch: the local time is worked out only when a line is shown or written.
fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

struct Logs {
    file: SyncSender<String>,
    echo: bool,
}

/// The crates of a1pa: what the others log (GPUI, the HTTP stack) is theirs to say.
fn ours(target: &str) -> bool {
    target.starts_with("alpaa_") || target.starts_with("a1pa")
}

impl Subscriber for Logs {
    fn enabled(&self, meta: &Metadata<'_>) -> bool {
        *meta.level() <= Level::DEBUG && ours(meta.target())
    }

    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(LevelFilter::DEBUG)
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let meta = event.metadata();
        // One buffer per line, built once: the ring keeps it, the file and stderr get copies.
        let mut text = format!("{:<5} {}: ", meta.level(), meta.target());
        event.record(&mut Line(&mut text));
        cut(&mut text, LINE_MAX);
        let at = now();
        if *meta.level() <= Level::WARN {
            // A copy for the writer thread, which owns what it writes; dropped if it lags.
            let _ = self.file.try_send(stamped(at, &text));
        }
        if self.echo {
            eprintln!("{}", stamped(at, &text));
        }
        ring().lock().push(at, text);
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

/// An event's fields, after its level and target: the message, then `name=value`.
struct Line<'a>(&'a mut String);

impl Visit for Line<'_> {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.0.push_str(value);
        } else {
            let _ = write!(self.0, " {}={value}", field.name());
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.0, "{value:?}");
        } else {
            let _ = write!(self.0, " {}={value:?}", field.name());
        }
    }
}

/// `text` cut to `max` bytes at most, on a character's edge.
fn cut(text: &mut String, max: usize) {
    if text.len() > max {
        let mut end = max;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
}

/// The line as written or shown, with its local time: built once per line that leaves the ring.
fn stamped(at: i64, text: &str) -> String {
    let time = chrono::DateTime::from_timestamp(at, 0)
        .map(|t| t.with_timezone(&chrono::Local))
        .map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default();
    format!("{time} {text}")
}

/// The last lines, `RING_MAX` bytes at most, a line repeated at once counted on the first.
#[derive(Default)]
struct Ring {
    lines: VecDeque<(i64, String, u32)>,
    bytes: usize,
}

impl Ring {
    fn push(&mut self, at: i64, text: String) {
        if let Some((_, last, more)) = self.lines.back_mut()
            && *last == text
        {
            *more += 1;
            return;
        }
        self.bytes += text.len();
        self.lines.push_back((at, text, 0));
        while self.bytes > RING_MAX
            && let Some((_, gone, _)) = self.lines.pop_front()
        {
            self.bytes -= gone.len();
        }
    }

    fn lines(&self) -> Vec<String> {
        // Built for the diagnostic, once per copy.
        self.lines
            .iter()
            .map(|(at, text, more)| match more {
                0 => stamped(*at, text),
                n => format!("{} ({n} times more)", stamped(*at, text)),
            })
            .collect()
    }
}

/// The writer thread: each batch of lines appended to `path`, which becomes the old file before
/// it would pass `max` bytes. A line repeated at once is counted, and the count written once
/// another comes or the repeats stop for `QUIET`.
fn write_lines(path: &Path, max: u64, rx: &Receiver<String>) {
    let mut last: Option<(String, u32)> = None;
    loop {
        // A count waits to be written: the thread wakes once the repeats stop; else it sleeps
        // until a line comes.
        let counting = last.as_ref().is_some_and(|(_, more)| *more > 0);
        let first = if counting {
            match rx.recv_timeout(QUIET) {
                Ok(line) => Some(line),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match rx.recv() {
                Ok(line) => Some(line),
                Err(_) => return,
            }
        };
        let quiet = first.is_none();
        // What to write now: the batch waiting, each repeat counted, in one buffer per batch
        // (one opening of the file for many lines).
        let mut batch = String::new();
        for line in first.into_iter().chain(rx.try_iter()) {
            match &mut last {
                Some((text, more)) if same(text, &line) => *more += 1,
                _ => {
                    told(&mut batch, &mut last);
                    batch.push_str(&line);
                    batch.push('\n');
                    // Kept to compare the next line with: the line itself, moved.
                    last = Some((line, 0));
                }
            }
        }
        // Nothing came for a while: the repeats stopped.
        if quiet {
            told(&mut batch, &mut last);
        }
        if !batch.is_empty() {
            append(path, max, &batch);
        }
    }
}

/// Two lines alike but for their time.
fn same(a: &str, b: &str) -> bool {
    fn rest(s: &str) -> Option<&str> {
        s.split_once(' ')
            .and_then(|(_, r)| r.split_once(' '))
            .map(|(_, r)| r)
    }
    rest(a).is_some() && rest(a) == rest(b)
}

/// The count of the line repeated last, if it was, into `batch`.
fn told(batch: &mut String, last: &mut Option<(String, u32)>) {
    if let Some((_, more)) = last
        && *more > 0
    {
        let _ = writeln!(batch, "(the line above, {more} times more)");
        *more = 0;
    }
}

/// `lines` at the end of `path`, which becomes the old file each time the next line would take
/// it past `max`. Failures are dropped: there is nowhere to tell them.
fn append(path: &Path, max: u64, lines: &str) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let open = || {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()
    };
    let Some(mut file) = open() else {
        return;
    };
    let mut size = file.metadata().map_or(0, |m| m.len());
    for line in lines.split_inclusive('\n') {
        let len = line.len() as u64;
        if size > 0 && size + len > max {
            drop(file);
            let _ = std::fs::rename(path, old_file(path));
            let Some(fresh) = open() else {
                return;
            };
            file = fresh;
            size = 0;
        }
        if file.write_all(line.as_bytes()).is_err() {
            return;
        }
        size += len;
    }
}

fn old_file(path: &Path) -> PathBuf {
    path.with_file_name(OLD_FILE)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing is written while nothing goes wrong; warnings fill a file that becomes the old
    /// one before it passes its size, so the two hold the latest lines in that much at most.
    #[test]
    fn warnings_go_to_two_capped_files_and_nothing_is_written_without_them() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let (tx, rx) = sync_channel(ON_THE_WAY);
        drop(tx);
        write_lines(&path, 300, &rx);
        assert!(!path.exists(), "no warning, no file");

        let (tx, rx) = sync_channel(ON_THE_WAY);
        let writer = std::thread::spawn(move || write_lines(&path, 300, &rx));
        for k in 0..40 {
            tx.send(format!(
                "2026-11-09 00:00:{k:02} WARN  alpaa_engine: line {k}"
            ))
            .unwrap();
        }
        drop(tx);
        writer.join().unwrap();
        let new = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        let old = std::fs::read_to_string(dir.path().join(OLD_FILE)).unwrap();
        assert!(
            new.len() <= 300 && old.len() <= 300,
            "{} {}",
            new.len(),
            old.len()
        );
        assert!(new.ends_with("line 39\n"), "{new}");
        assert!(old.lines().count() > 3, "{old}");
    }

    /// A line said again and again is kept once, with its count, in the ring as in the file.
    #[test]
    fn a_line_repeated_is_counted_not_kept_again() {
        let mut ring = Ring::default();
        for _ in 0..3 {
            ring.push(0, "WARN  alpaa_engine: retry".into());
        }
        ring.push(0, "INFO  alpaa_engine: done".into());
        let lines = ring.lines();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].ends_with("retry (2 times more)"), "{lines:?}");

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let (tx, rx) = sync_channel(ON_THE_WAY);
        for k in 0..3 {
            tx.send(format!("2026-11-09 00:00:0{k} WARN  alpaa_engine: retry"))
                .unwrap();
        }
        tx.send("2026-11-09 00:00:09 ERROR alpaa_engine: gave up".into())
            .unwrap();
        drop(tx);
        write_lines(&path, FILE_MAX, &rx);
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{text}");
        assert_eq!(lines[1], "(the line above, 2 times more)");
    }

    /// A panic lands in the log file at once, from the thread that panics, with where it came
    /// from; the hook set before it still runs.
    #[test]
    fn a_panic_is_written_to_the_log_file_at_once() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        // The test binary's own hook goes on running for the other tests' panics meanwhile.
        let original: Arc<Hook> = Arc::new(std::panic::take_hook());
        let ran = Arc::new(AtomicBool::new(false));
        let (o, r) = (Arc::clone(&original), Arc::clone(&ran));
        std::panic::set_hook(crash_hook(
            path.clone(),
            Box::new(move |info| {
                r.store(true, SeqCst);
                o(info)
            }),
        ));
        let _ = std::thread::Builder::new()
            .name("worker".into())
            .spawn(|| panic!("the disk is gone"))
            .unwrap()
            .join();
        // A message made of values may quote a conversation: left out.
        let quoted = "a private plan";
        let _ = std::thread::Builder::new()
            .name("cutter".into())
            .spawn(move || panic!("cut inside {quoted:?}"))
            .unwrap()
            .join();
        std::panic::set_hook(Box::new(move |info| original(info)));
        // Other tests' panics meanwhile land here too: each line is looked at by its thread.
        let text = std::fs::read_to_string(&path).unwrap();
        let of = |thread: &str| -> Vec<&str> {
            let mark = format!("panic in thread '{thread}'");
            text.lines().filter(|l| l.contains(&mark)).collect()
        };
        let (worker, cutter) = (of("worker"), of("cutter"));
        assert!(
            worker.len() == 1
                && worker[0].contains("ERROR panic in thread 'worker' at ")
                && worker[0].contains("logs.rs")
                && worker[0].ends_with(": the disk is gone"),
            "{text}"
        );
        assert!(cutter.len() == 1 && !text.contains(quoted), "{text}");
        // One line per panic: every line of the file starts with its time.
        assert!(text.lines().all(|l| l.starts_with("20")), "{text}");
        assert!(ran.load(SeqCst), "the hook before it ran");
    }

    /// The ring keeps the latest lines in its size, and a long line is cut on a character.
    #[test]
    fn the_ring_keeps_the_latest_lines_in_its_size() {
        let mut ring = Ring::default();
        for k in 0..5_000 {
            ring.push(0, format!("DEBUG alpaa_engine: step {k}"));
        }
        assert!(ring.bytes <= RING_MAX);
        assert!(ring.lines().last().unwrap().ends_with("step 4999"));
        let mut long = "é".repeat(LINE_MAX);
        cut(&mut long, LINE_MAX - 1);
        assert!(long.len() < LINE_MAX && long.chars().all(|c| c == 'é'));
    }
}
