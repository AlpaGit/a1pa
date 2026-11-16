//! A script's run: its process, started in a shell with no window, in a process group of its own
//! and guarded to die with the app; its output read as it comes (the end of it kept, each change
//! numbered); its end, and a service's health, looked at on a thread of its own. A stop waits for
//! the process to end, so a start right after it starts anew. A scenario starts no process: its
//! runs pretend, for the captures.

use std::io::Read;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use super::{KEEP, Output, Run, SENT, Script, State};
use crate::Inner;

/// How often a run's end is looked for.
const TICK: Duration = Duration::from_millis(100);
/// How often a service's health is looked at: often until it first answers, then less.
const EARLY: Duration = Duration::from_secs(2);
const LATER: Duration = Duration::from_secs(5);
/// How long a look at a service's health waits for its answer.
const ASK: Duration = Duration::from_millis(800);
/// A service that never answered on its port by then is said to run without answering.
const SILENT: Duration = Duration::from_secs(30);
/// How long a stop waits for the process to end, and an end for its output's last bytes.
const STOP_WAIT: Duration = Duration::from_secs(2);
const DRAIN_WAIT: Duration = Duration::from_millis(300);

/// What a run starts from.
pub(super) struct Start<'a> {
    pub root: &'a Path,
    /// The repository its root comes from (the copy's), as `A1PA_SOURCE`.
    pub source: &'a Path,
    pub script: &'a Script,
    pub port: Option<u16>,
    pub neighbours: &'a [(String, String)],
    /// Git Bash on Windows, else `cmd` (None); `/bin/sh` elsewhere (`copies::setup::shell`).
    pub shell: &'a Option<PathBuf>,
    /// A scenario's: no process, a pretended run.
    pub pretend: bool,
}

/// A run at work or ended, as the scripts keep it.
pub(crate) struct Live {
    pub(super) run: Mutex<Run>,
    out: Arc<Kept>,
    child: Mutex<Option<std::process::Child>>,
    stopped: AtomicBool,
    pretend: bool,
}

/// The end of a run's output, and the number of its last change; the readers still at work.
#[derive(Default)]
struct Kept {
    bytes: Mutex<Vec<u8>>,
    seq: AtomicU64,
    readers: AtomicUsize,
}

impl Kept {
    fn add(&self, more: &[u8]) {
        keep(&mut self.bytes.lock(), more);
        self.seq.fetch_add(1, Ordering::SeqCst);
    }
}

/// A port the system gives on this machine, free a moment ago.
pub(super) fn free_port() -> Option<u16> {
    std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .ok()
}

impl Live {
    /// The run of `s.script`, started (or not: the system's words in its state).
    pub(super) fn start(s: Start) -> Live {
        let started = crate::conversations::now_ms();
        let run = |state| Run {
            // Owned: the run keeps where and what it is.
            root: s.root.to_path_buf(),
            name: s.script.name.clone(),
            service: s.script.service,
            state,
            port: s.port,
            started,
        };
        // Shared: the readers write it, the front ends read it.
        let out = Arc::new(Kept::default());
        if s.pretend {
            return Live {
                run: Mutex::new(run(State::Running)),
                out,
                child: Mutex::new(None),
                stopped: AtomicBool::new(false),
                pretend: true,
            };
        }
        let (state, child) = match spawn(&s) {
            Ok(mut child) => {
                // Boxed: the two pipes read by one reader of a single type.
                let streams = [
                    child
                        .stdout
                        .take()
                        .map(|o| Box::new(o) as Box<dyn Read + Send>),
                    child
                        .stderr
                        .take()
                        .map(|e| Box::new(e) as Box<dyn Read + Send>),
                ];
                for stream in streams.into_iter().flatten() {
                    read_into(stream, Arc::clone(&out));
                }
                (State::Running, Some(child))
            }
            // Allocated: the system's words, on a failure only.
            Err(e) => (State::Failed(e.to_string()), None),
        };
        Live {
            run: Mutex::new(run(state)),
            out,
            child: Mutex::new(child),
            stopped: AtomicBool::new(false),
            pretend: false,
        }
    }

    /// Whether it still runs and was not asked to stop: one asked to stop is no answer to a
    /// start (a restart starts anew).
    pub(super) fn live(&self) -> bool {
        self.run.lock().state.running() && !self.stopped.load(Ordering::SeqCst)
    }

    /// The end of its output (`SENT` bytes at most, from a line's start) as text to read, its
    /// escape sequences (colors) and control characters gone, a progress bar's last state kept
    /// (every front end draws it as is, the terminal too); its text only when it changed since
    /// change `seen`.
    pub(crate) fn output(&self, seen: u64) -> Output {
        let seq = self.out.seq.load(Ordering::SeqCst);
        if seq == seen {
            return Output { seq, text: None };
        }
        let bytes = self.out.bytes.lock();
        let from = bytes.len().saturating_sub(SENT);
        let from = match from {
            0 => 0,
            f => bytes[f..]
                .iter()
                .position(|&b| b == b'\n')
                .map_or(f, |k| f + k + 1),
        };
        let text = alpaa_connectors::plain_output(&String::from_utf8_lossy(&bytes[from..]));
        Output {
            seq,
            text: Some(text),
        }
    }

    /// Stops it, with all it started, and waits a moment for it to end; on the calling thread
    /// (it reads the process list). Nothing for one that ended: its process id may be another's
    /// by now.
    pub(super) fn stop(&self) {
        if !self.run.lock().state.running() {
            return;
        }
        self.stopped.store(true, Ordering::SeqCst);
        if self.pretend {
            self.run.lock().state = State::Stopped;
            return;
        }
        let mut child = self.child.lock();
        let Some(c) = child.as_mut() else {
            return;
        };
        alpaa_connectors::end_tree(c.id());
        let _ = c.kill();
        let end = Instant::now() + STOP_WAIT;
        while Instant::now() < end {
            match c.try_wait() {
                Ok(Some(_)) | Err(_) => {
                    self.run.lock().state = State::Stopped;
                    return;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
    }
}

/// Its process: the line in its shell, in its root, with its variables.
fn spawn(s: &Start) -> std::io::Result<std::process::Child> {
    use std::process::Stdio;
    let mut cmd = match s.shell {
        Some(sh) => {
            let mut cmd = std::process::Command::new(sh);
            cmd.arg("-c").arg(&s.script.run);
            cmd
        }
        None => crate::copies::setup::windows_cmd(&s.script.run),
    };
    cmd.current_dir(s.root)
        .envs(alpaa_connectors::login_env().iter().map(|(k, v)| (k, v)))
        .env("A1PA_SOURCE", s.source)
        // Git takes long paths in a copy, deep in the data folder.
        .envs(alpaa_connectors::deep_env(s.root))
        .envs(s.neighbours.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(port) = s.port {
        // Allocated: two short values, once per start.
        cmd.env("A1PA_PORT", port.to_string())
            .env("A1PA_URL", format!("http://127.0.0.1:{port}"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashes for it.
        cmd.creation_flags(0x0800_0000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own group: what it starts ends with it.
        cmd.process_group(0);
    }
    let child = cmd.spawn()?;
    alpaa_connectors::guard_process(&child);
    Ok(child)
}

/// `from` read into `out` as it comes, on a thread of its own (the pipe never fills and holds the
/// process), the last `KEEP` bytes kept.
fn read_into(mut from: Box<dyn Read + Send>, out: Arc<Kept>) {
    out.readers.fetch_add(1, Ordering::SeqCst);
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = from.read(&mut buf) {
            if n == 0 {
                break;
            }
            out.add(&buf[..n]);
        }
        out.readers.fetch_sub(1, Ordering::SeqCst);
    });
}

/// `more` added to `out`, of which the last `KEEP` bytes stay, cut at a line's start.
pub(super) fn keep(out: &mut Vec<u8>, more: &[u8]) {
    out.extend_from_slice(more);
    if out.len() <= KEEP {
        return;
    }
    let over = out.len() - KEEP;
    let cut = out[over..]
        .iter()
        .position(|&b| b == b'\n')
        .map_or(over, |i| over + i + 1);
    out.drain(..cut);
}

/// The run's end, and a service's health, looked at on a thread of its own until it ends; each
/// change told to every front end.
pub(super) fn watch(inner: Arc<Inner>, live: Arc<Live>, health: Option<String>, owner: String) {
    std::thread::spawn(move || {
        let (service, port) = {
            let r = live.run.lock();
            (r.service, r.port)
        };
        if live.pretend {
            pretend(&inner, &live, service);
            return;
        }
        let since = Instant::now();
        let mut next_look = since + EARLY;
        let mut answered = false;
        let mut seen = 0;
        // A project's optional preview URL is read on this background thread, once per run.
        let preview = live.run.lock().root.join(crate::copies::setup::FILE);
        let preview = std::fs::read_to_string(preview).ok().and_then(|text| {
            let value: toml::Value = toml::from_str(&text).ok()?;
            value
                .get("previewUrl")
                .or_else(|| value.get("preview_url"))?
                .as_str()
                .map(str::to_owned)
        });
        loop {
            let output = live.output(seen);
            seen = output.seq;
            if let Some(text) = output.text {
                inner.browser_discover(&owner, &text);
            }
            let ended = live.child.lock().as_mut().map_or(Ok(Some(None)), |c| {
                c.try_wait().map(|s| s.map(|s| s.code()))
            });
            match ended {
                Ok(Some(code)) => {
                    if let Some(child) = live.child.lock().as_ref() {
                        alpaa_connectors::release_process(child);
                    }
                    // Its last words read before its end is told (a test's summary line).
                    let drain = Instant::now() + DRAIN_WAIT;
                    while live.out.readers.load(Ordering::SeqCst) > 0 && Instant::now() < drain {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    let state = match live.stopped.load(Ordering::SeqCst) {
                        true => State::Stopped,
                        false => State::Exited(code),
                    };
                    let failed = matches!(live.run.lock().state, State::Failed(_));
                    if !failed {
                        live.run.lock().state = state;
                    }
                    inner.emit_scripts();
                    return;
                }
                Ok(None) => {}
                // Allocated: the system's words, once.
                Err(e) => {
                    live.run.lock().state = State::Failed(e.to_string());
                    inner.emit_scripts();
                    return;
                }
            }
            if let (true, Some(port)) = (service, port)
                && Instant::now() >= next_look
            {
                let up = answers(port, health.as_deref());
                answered |= up;
                if up {
                    // Owned address lives in the browser's in-memory proposal list.
                    let url = preview
                        .as_ref()
                        .map(|s| s.replace("$A1PA_PORT", &port.to_string()))
                        .unwrap_or_else(|| format!("http://127.0.0.1:{port}/"));
                    inner.browser_propose(&owner, url, preview.is_some());
                }
                let state = match (up, answered) {
                    (true, _) => State::Healthy,
                    (false, true) => State::Unhealthy,
                    (false, false) if since.elapsed() >= SILENT => State::NoAnswer,
                    (false, false) => State::Running,
                };
                let changed = {
                    let mut r = live.run.lock();
                    let changed = r.state != state && r.state.running();
                    if changed {
                        r.state = state;
                    }
                    changed
                };
                if changed {
                    inner.emit_scripts();
                }
                next_look = Instant::now() + if answered { LATER } else { EARLY };
            }
            std::thread::sleep(TICK);
        }
    });
}

/// A scenario's run: a service answers a moment later; the lint writes an error and fails, any
/// other script writes a few lines and ends well. Its words are fixed (a service names its port),
/// for the captures.
fn pretend(inner: &Inner, live: &Live, service: bool) {
    std::thread::sleep(Duration::from_millis(600));
    if live.stopped.load(Ordering::SeqCst) {
        inner.emit_scripts();
        return;
    }
    let (lint, port) = {
        let r = live.run.lock();
        (r.name == "lint", r.port.unwrap_or_default())
    };
    // Allocated: a service's words name its own port, once per pretended start.
    let served = format!(
        "> shop@1.0.0 dev\n> vite --port {port}\n\n  VITE v6.2.0  ready in 412 ms\n\n  Local:   http://127.0.0.1:{port}/\n"
    );
    let (words, state) = match (service, lint) {
        (true, _) => (served.as_str(), State::Healthy),
        (false, true) => (
            "    Checking shop v0.1.0\nerror: unused variable: `total`\n  --> src/cart.rs:42:9\n   |\n42 |     let total = 0;\n   |         ^^^^^ help: prefix it with an underscore: `_total`\n\nerror: could not compile `shop` due to 1 previous error\n",
            State::Exited(Some(1)),
        ),
        (false, false) => (
            "   Compiling shop v0.1.0\n    Finished `test` profile in 3.41s\n     Running unittests src/main.rs\n\nrunning 12 tests\ntest result: ok. 12 passed; 0 failed\n",
            State::Exited(Some(0)),
        ),
    };
    live.out.add(words.as_bytes());
    live.run.lock().state = state;
    inner.emit_scripts();
}

/// Whether a service answers on `port`, on the machine's IPv4 or IPv6 loopback (a server that
/// listens on `localhost` may take either): its `health` path below 500, else its port taking a
/// connection.
fn answers(port: u16, health: Option<&str>) -> bool {
    [
        SocketAddr::from(([127, 0, 0, 1], port)),
        SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], port)),
    ]
    .iter()
    .any(|addr| answers_at(addr, port, health))
}

fn answers_at(addr: &SocketAddr, port: u16, health: Option<&str>) -> bool {
    let Ok(mut stream) = TcpStream::connect_timeout(addr, ASK) else {
        return false;
    };
    let Some(path) = health else {
        return true;
    };
    let path = match path.starts_with('/') {
        true => path.to_string(),
        // Allocated: the path with its leading slash, once per look.
        false => format!("/{path}"),
    };
    let _ = stream.set_read_timeout(Some(ASK));
    let _ = stream.set_write_timeout(Some(ASK));
    let host = match addr {
        SocketAddr::V4(_) => "127.0.0.1",
        SocketAddr::V6(_) => "[::1]",
    };
    // Allocated: the request, once per look.
    let request =
        format!("GET {path} HTTP/1.0\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n");
    if std::io::Write::write_all(&mut stream, request.as_bytes()).is_err() {
        return false;
    }
    let mut head = [0u8; 64];
    let n = stream.read(&mut head).unwrap_or(0);
    status(&head[..n]).is_some_and(|code| code < 500)
}

/// The status code of an HTTP answer's first bytes.
pub(super) fn status(head: &[u8]) -> Option<u16> {
    let text = std::str::from_utf8(head).ok()?;
    let mut words = text.split_whitespace();
    words.next().filter(|w| w.starts_with("HTTP/"))?;
    words.next()?.parse().ok()
}
