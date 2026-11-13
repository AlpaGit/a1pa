//! What a program answers to `--version`, for the user's eyes (a provider's diagnostic): its
//! first line that says something, stdout before stderr, read a little at a time and never more
//! than a few KiB of either; the program, and what it started, ended once the answer is in or
//! the time is up, whatever it did (AGENTS.md §8: a look leaves nothing running behind it).

use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};

use crate::platform;

/// How much of a pipe is read for its first line: a `--version` says it in a few bytes.
const CAP: usize = 16 * 1024;
/// How many characters of the line are kept.
const LINE: usize = 200;

/// What the program said (a tag and its words: moved, never copied).
#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    /// Its first line that says something, 200 characters at most.
    Said(String),
    /// It ended, or closed its output, having said nothing.
    Empty,
    /// It did not start: the system's words.
    Failed(String),
    /// Nothing came within this many seconds.
    TimedOut(u64),
}

/// What the program at `bin` answers to `--version`, run in `env` (the connector's own, as its
/// calls run it), `limit` at most.
pub async fn version_answer(bin: &Path, env: Vec<(OsString, OsString)>, limit: Duration) -> Answer {
    let mut cmd = platform::command(bin);
    cmd.arg("--version")
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        // Owned: the system's words travel to the screen.
        Err(e) => return Answer::Failed(e.to_string()),
    };
    platform::guard(&child);
    // Pinned on the heap: the two reads have types of their own, raced below.
    let mut out = Box::pin(first_line(child.stdout.take()));
    let mut err = Box::pin(first_line(child.stderr.take()));
    let deadline = tokio::time::sleep(limit);
    tokio::pin!(deadline);
    let (mut out_done, mut err_done) = (false, false);
    let mut on_err: Option<String> = None;
    let answer = loop {
        tokio::select! {
            line = &mut out, if !out_done => {
                out_done = true;
                if let Some(line) = line {
                    break Answer::Said(line);
                }
                if err_done {
                    break on_err.take().map_or(Answer::Empty, Answer::Said);
                }
            }
            line = &mut err, if !err_done => {
                err_done = true;
                on_err = line;
                if out_done {
                    break on_err.take().map_or(Answer::Empty, Answer::Said);
                }
            }
            _ = &mut deadline => {
                break on_err
                    .take()
                    .map_or(Answer::TimedOut(limit.as_secs()), Answer::Said);
            }
        }
    };
    // Ended whatever it did, with all it started: an npm shim's node, or a program that did not
    // know `--version` and went on with something else.
    platform::stop(&mut child).await;
    answer
}

/// A pipe's first line that says something, read until it comes, the pipe ends, or `CAP` bytes
/// went by; None: nothing said.
async fn first_line(pipe: Option<impl AsyncRead + Unpin>) -> Option<String> {
    let mut pipe = pipe?;
    // What came so far: a line or two, kept until the line ends (grows to `CAP` at most).
    let mut seen: Vec<u8> = Vec::with_capacity(256);
    let mut chunk = [0u8; 1024];
    loop {
        let n = pipe.read(&mut chunk).await.unwrap_or(0);
        if n == 0 {
            break;
        }
        seen.extend_from_slice(&chunk[..n]);
        // A line ended: it says something, or the next one may.
        if let Some(end) = seen.iter().rposition(|&b| b == b'\n')
            && let Some(line) = said(&seen[..end])
        {
            return Some(line);
        }
        if seen.len() >= CAP {
            break;
        }
    }
    said(&seen)
}

/// The first line of `bytes` that says something, cut to `LINE` characters.
fn said(bytes: &[u8]) -> Option<String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        // Owned: the caller keeps it; cut at a character's boundary.
        .map(|l| l.chars().take(LINE).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first line that says something, blank lines skipped, cut to its characters.
    #[test]
    fn the_first_line_that_says_something() {
        assert_eq!(
            said(b"\n  \r\n tool 1.2 \nmore").as_deref(),
            Some("tool 1.2")
        );
        assert_eq!(said(b"  \n\n"), None);
        let long = "é".repeat(300);
        assert_eq!(said(long.as_bytes()).map(|l| l.chars().count()), Some(200));
    }
}
