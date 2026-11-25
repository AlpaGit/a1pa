//! A CLI call's process, from its last word to its end: its input written apart, its error
//! output kept as it comes, its exit waited for, all of it bounded, so neither a CLI that does
//! not exit nor a child of it still holding a pipe keeps the call, and a stop ends it at once.

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{Child, ChildStdin};
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::platform;

/// A writer of lines on a CLI's input, apart from the call: a CLI slow to read it (a view of
/// 100 KB and images fill a pipe) never holds the reading of its output, nor a stop. Its sender
/// dropped or its task aborted, the input closes and the CLI ends its session.
pub(crate) fn writer(mut stdin: ChildStdin) -> (UnboundedSender<String>, JoinHandle<()>) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let task = tokio::spawn(async move {
        while let Some(line) = rx.recv().await {
            let written = async {
                stdin.write_all(line.as_bytes()).await?;
                stdin.flush().await
            };
            if let Err(e) = written.await {
                tracing::debug!("a CLI's input could not be written: {e}");
                break;
            }
        }
    });
    (tx, task)
}

/// Silent this long, a CLI is stuck.
pub(crate) const IDLE: Duration = Duration::from_secs(1200);

/// How long a CLI that said its last may take to exit.
pub(crate) const EXIT: Duration = Duration::from_secs(10);

/// How long a CLI's pipes may stay open once it exited: only a child it left behind can hold
/// them then.
#[cfg(not(test))]
pub(crate) const DRAIN: Duration = Duration::from_secs(2);
/// Short in this crate's own tests, which wait it out.
#[cfg(test)]
pub(crate) const DRAIN: Duration = Duration::from_millis(100);

/// How much of a CLI's error output is kept: its head and its tail.
const CAP: usize = 30_000;

/// A CLI's error output, read as it comes into a buffer that keeps `CAP` characters (its head
/// and its tail): what was read stays even if the stream never ends.
pub(crate) struct Errors {
    buf: Arc<Mutex<Clip>>,
    task: JoinHandle<()>,
}

#[derive(Default)]
struct Clip {
    bytes: Vec<u8>,
    /// Bytes cut from the middle.
    gone: usize,
}

impl Clip {
    fn push(&mut self, chunk: &[u8]) {
        self.bytes.extend_from_slice(chunk);
        if self.bytes.len() > 4 * CAP {
            let keep = self.bytes.len() - 2 * CAP;
            self.gone += keep - CAP;
            self.bytes.drain(CAP..keep);
        }
    }

    fn text(&self) -> String {
        let text = String::from_utf8_lossy(&self.bytes).into_owned();
        let chars = text.chars().count();
        if self.gone == 0 && chars <= CAP {
            return text;
        }
        let half = CAP / 2;
        let head: String = text.chars().take(half).collect();
        let tail: String = text.chars().skip(chars.saturating_sub(half)).collect();
        let cut = self.gone + chars.saturating_sub(2 * half);
        format!("{head}\n[... {cut} characters cut ...]\n{tail}")
    }
}

impl Errors {
    /// Starts reading `from`.
    pub(crate) fn read(mut from: impl AsyncRead + Unpin + Send + 'static) -> Errors {
        let buf: Arc<Mutex<Clip>> = Arc::default();
        let into = buf.clone();
        let task = tokio::spawn(async move {
            let mut chunk = [0u8; 8192];
            loop {
                match from.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => lock(&into).push(&chunk[..n]),
                }
            }
        });
        Errors { buf, task }
    }

    /// Whether the stream ended within `wait`.
    pub(crate) async fn ended(&mut self, wait: Duration) -> bool {
        tokio::time::timeout(wait, &mut self.task).await.is_ok()
    }

    /// What was read, whether or not the stream ended.
    pub(crate) fn take(self) -> String {
        self.task.abort();
        lock(&self.buf).text()
    }
}

fn lock(buf: &Mutex<Clip>) -> MutexGuard<'_, Clip> {
    buf.lock().unwrap_or_else(|p| p.into_inner())
}

/// Waits for a CLI that has said its last: its exit (`EXIT` at most, then it is killed with its
/// tree, `platform::kill`), then the end of its error output (`DRAIN` at most: only a child it
/// left behind still holds it, a dev server it started, which outlives the call and dies with the
/// app, `guard`). A stop ends it at once, with all the call started (`platform::stop`). A call
/// that was `answered` needs no error output: it does not wait for it. The exit code, the
/// errors.
pub(crate) async fn finish(
    child: &mut Child,
    mut errors: Errors,
    stop: &CancellationToken,
    answered: bool,
) -> (Option<i32>, String) {
    let exited = tokio::select! {
        s = tokio::time::timeout(EXIT, child.wait()) => s.ok().and_then(Result::ok),
        _ = stop.cancelled() => None,
    };
    let Some(status) = exited else {
        match stop.is_cancelled() {
            true => platform::stop(child).await,
            false => platform::kill(child).await,
        }
        return (None, errors.take());
    };
    if !answered && !errors.ended(DRAIN).await {
        tracing::debug!("a CLI exited and a child of it still holds its error output");
    }
    (status.code(), errors.take())
}

/// How a CLI that said nothing of why it failed ended, in words: its exit code, or none (a
/// process ended by a signal has none).
pub(crate) fn ended_with(name: &str, code: Option<i32>) -> String {
    match code {
        Some(code) => format!("{name} exited with code {code}."),
        None => format!("{name} ended without an exit code."),
    }
}

/// What a CLI's error output says went wrong: its `Error:` line (its warnings and logs come
/// before), else its last line.
pub(crate) fn fatal(errors: &str) -> &str {
    let lines = || errors.lines().map(str::trim).filter(|l| !l.is_empty());
    lines()
        .rfind(|l| l.starts_with("Error:"))
        .or_else(|| lines().next_back())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn long_errors_keep_head_and_tail() {
        let text = format!("{}{}", "a".repeat(100_000), "z".repeat(10));
        let mut errors = Errors::read(std::io::Cursor::new(text.into_bytes()));
        assert!(errors.ended(Duration::from_secs(5)).await);
        let got = errors.take();
        assert!(got.starts_with("aaa") && got.ends_with("zzzzzzzzzz"));
        assert!(got.contains("characters cut"));
        assert!(got.len() < CAP + 100);
        let mut short = Errors::read(std::io::Cursor::new(b"short".to_vec()));
        assert!(short.ended(Duration::from_secs(5)).await);
        assert_eq!(short.take(), "short");
    }

    #[tokio::test]
    async fn what_was_read_stays_when_the_stream_never_ends() {
        let (mut tx, rx) = tokio::io::duplex(64);
        let mut errors = Errors::read(rx);
        tokio::io::AsyncWriteExt::write_all(&mut tx, b"Error: not logged in")
            .await
            .unwrap();
        assert!(!errors.ended(Duration::from_millis(200)).await);
        assert_eq!(
            errors.take(),
            "Error: not logged in",
            "kept, though still open"
        );
        drop(tx);
    }

    /// A call that failed leaves running what its CLI started (a dev server, still holding the
    /// CLI's error output): only the app's end takes it (`platform::guard`).
    #[cfg(unix)]
    #[tokio::test]
    async fn a_failed_call_leaves_what_its_cli_started_running() {
        use std::process::Stdio;
        use tokio::io::AsyncBufReadExt;
        let mut child = platform::command(std::path::Path::new("/bin/sh"))
            .args(["-c", "sleep 30 & echo $!; exit 1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let group = child.id().unwrap();
        let mut out = tokio::io::BufReader::new(child.stdout.take().unwrap());
        let mut server = String::new();
        out.read_line(&mut server).await.unwrap();
        let errors = Errors::read(child.stderr.take().unwrap());
        let (code, _) = finish(&mut child, errors, &CancellationToken::new(), false).await;
        assert_eq!(code, Some(1));
        let ps = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", server.trim()])
            .output()
            .unwrap();
        let state = String::from_utf8_lossy(&ps.stdout).trim().to_string();
        // What it started goes now, as the app's end would take it.
        let _ = std::process::Command::new("kill")
            .args(["-s", "KILL", "--", &format!("-{group}")])
            .status();
        assert!(
            !state.is_empty() && !state.starts_with('Z'),
            "the server the CLI started went with the failed call: {state:?}"
        );
    }

    #[test]
    fn the_fatal_line() {
        let errors = "WARNING: proceeding\nReading prompt from stdin...\n\
            2026-11-07T23:15:06Z ERROR rmcp: worker quit\n\
            Error: thread/start failed: required MCP servers failed to initialize\n";
        assert_eq!(
            fatal(errors),
            "Error: thread/start failed: required MCP servers failed to initialize"
        );
        assert_eq!(fatal("one\ntwo\n"), "two");
        assert_eq!(fatal(""), "");
    }
}
