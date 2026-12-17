//! The threads of Codex's own sub-agents in a coding turn of a1pa's, taken off once the call is
//! over (docs/CONNECTORS.md §6.21): each one's rollout and its entry in the account's lists, as
//! Codex leaves them for a sub-agent when it is used alone. Off the turn's way, in the
//! background, by Codex's own app server (`thread/archive`, then `thread/delete`, which takes
//! only an archived thread), never by writing in its database: the user's Codex app may hold it
//! open. A thread it cannot take off stays as Codex left it, logged, and nothing else waits on it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{ChildStdin, ChildStdout};

use crate::platform;

/// How long one answer of the app server is waited for (seen at a real trial: several seconds a
/// thread), and how long it is given to exit once its input closed.
const ANSWER: Duration = Duration::from_secs(60);
const EXIT: Duration = Duration::from_secs(10);

/// Takes `threads` off in the background, through an app server of `bin` of its own (never one
/// the user runs), started with `env` in a steady folder of a1pa's (no project's settings), the
/// account's MCP servers `servers` off: nothing of the user's setup starts for it.
pub(super) fn spawn(
    bin: PathBuf,
    env: Vec<(OsString, OsString)>,
    servers: Vec<String>,
    threads: Vec<String>,
) {
    if threads.is_empty() {
        return;
    }
    tokio::spawn(async move {
        let ran = match crate::cli::steady("codex").await {
            Ok(cwd) => run(&bin, env, &cwd, &servers, &threads).await,
            Err(e) => Err(e),
        };
        match ran {
            Ok(gone) => tracing::debug!(
                "codex: {gone} of {} sub-agent threads taken off",
                threads.len()
            ),
            Err(e) => {
                tracing::warn!("codex: its sub-agents' threads stay, its app server failed: {e}")
            }
        }
    });
}

/// Deletes `threads` for good, through an app server of its own as `spawn` does, and waits for
/// it: a conversation of a1pa's deleted for good takes its thread with it. How many went (Codex
/// gives their pages back to the disk on its own, `incremental_vacuum`).
pub(in crate::cli) async fn delete(
    bin: PathBuf,
    env: Vec<(OsString, OsString)>,
    servers: Vec<String>,
    threads: Vec<String>,
) -> std::io::Result<usize> {
    if threads.is_empty() {
        return Ok(0);
    }
    let cwd = crate::cli::steady("codex").await?;
    run(&bin, env, &cwd, &servers, &threads).await
}

/// The app server's two pipes, and the id of the last request.
struct Link {
    input: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
    last: u64,
}

impl Link {
    async fn send(&mut self, msg: Value) -> std::io::Result<()> {
        // Allocated: one line of the protocol.
        let line = format!("{msg}\n");
        self.input.write_all(line.as_bytes()).await?;
        self.input.flush().await
    }

    /// One request, and whether its answer took it.
    async fn ask(&mut self, method: &str, params: Value) -> std::io::Result<bool> {
        self.last += 1;
        let id = self.last;
        self.send(json!({"id": id, "method": method, "params": params}))
            .await?;
        loop {
            let Ok(read) = tokio::time::timeout(ANSWER, self.lines.next_line()).await else {
                return Err(std::io::Error::other(format!("{method} not answered")));
            };
            let Some(line) = read? else {
                return Err(std::io::Error::other("its output closed"));
            };
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            // Its answer, never a request of its own that would carry the same id.
            if msg["id"] == json!(id) && msg.get("method").is_none() {
                return Ok(msg.get("error").is_none());
            }
        }
    }
}

/// The app server's run: how many threads it took off.
async fn run(
    bin: &Path,
    env: Vec<(OsString, OsString)>,
    cwd: &Path,
    servers: &[String],
    threads: &[String],
) -> std::io::Result<usize> {
    let mut cmd = platform::command(bin);
    cmd.arg("app-server");
    for name in servers {
        // Allocated: an override's words, once per server.
        cmd.arg("-c")
            .arg(format!("mcp_servers.{name}.enabled=false"));
    }
    cmd.env_clear()
        .envs(env)
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd.spawn()?;
    // Under the app's guard, as every CLI it starts: it goes with a1pa, never left behind.
    platform::guard(&child);
    let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        platform::kill(&mut child).await;
        return Err(std::io::Error::other("it started without its pipes"));
    };
    let mut link = Link {
        input,
        lines: BufReader::new(output).lines(),
        last: 0,
    };
    let init = json!({
        "clientInfo": {"name": "a1pa", "title": "a1pa", "version": env!("CARGO_PKG_VERSION")},
        "capabilities": {"experimentalApi": true},
    });
    let mut gone = 0;
    let said = async {
        if !link.ask("initialize", init).await? {
            return Ok::<_, std::io::Error>(());
        }
        link.send(json!({"method": "initialized"})).await?;
        for thread in threads {
            let params = json!({"threadId": thread});
            // Archived first, as `thread/delete` asks; one already archived is deleted all the
            // same. Cloned: the same few words for the second request.
            let archived = link.ask("thread/archive", params.clone()).await?;
            if link.ask("thread/delete", params).await? {
                gone += 1;
            } else {
                tracing::warn!("codex: a thread stays (archived: {archived})");
            }
        }
        Ok(())
    }
    .await;
    // Its input closed, it exits; one that does not is ended.
    drop(link);
    if tokio::time::timeout(EXIT, child.wait()).await.is_err() {
        platform::kill(&mut child).await;
    }
    said.map(|()| gone)
}
