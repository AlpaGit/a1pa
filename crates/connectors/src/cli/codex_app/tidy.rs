//! Codex's threads a1pa takes off, by Codex's own app server (`thread/archive`, then
//! `thread/delete`), never by writing in its database: an account's database may be open in
//! another of a1pa's app servers.
//!
//! - The threads of Codex's own sub-agents in a coding turn of a1pa's, once the call is over
//!   (docs/CONNECTORS.md §6.21): each one's rollout and its entry in the account's lists, as Codex
//!   leaves them for a sub-agent when it is used alone. Off the turn's way, in the background.
//! - The thread of a conversation of a1pa's deleted for good (`delete`).
//! - a1pa's threads no conversation names any more (`delete_unnamed`): those of temporary agents,
//!   of a session replaced, of a conversation deleted while its thread lived in another account's
//!   list. Only a thread a1pa made (its originator is a1pa's client name): the account's folder
//!   shares the user's Codex sessions, and Codex may list the user's own threads there.
//!
//! `thread/delete` takes an archived thread, and one whose rollout file is gone (archiving it
//! fails: "no rollout found"); each is asked in turn. A thread it cannot take off stays as Codex
//! left it, logged once a run with Codex's own words, and nothing else waits on it.

use std::collections::HashSet;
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
/// The name a1pa gives itself to Codex (`clientInfo`), which Codex records as the originator of
/// every thread a1pa makes.
const ORIGINATOR: &str = "a1pa";
/// The threads listed a page: a few hundred an account.
const PAGE: u32 = 200;
/// Every kind of thread: the list gives only the interactive ones by default, and a1pa's are of
/// several kinds (its app servers', `codex exec`'s, sub-agents').
const KINDS: [&str; 10] = [
    "cli",
    "vscode",
    "exec",
    "appServer",
    "subAgent",
    "subAgentReview",
    "subAgentCompact",
    "subAgentThreadSpawn",
    "subAgentOther",
    "unknown",
];

/// What an app server of its own does.
enum Job<'a> {
    /// Deletes these threads.
    Delete(&'a [String]),
    /// Deletes the threads a1pa made that `named` does not name (neither them nor the thread a
    /// sub-agent's belongs to), untouched since `before` (seconds since the epoch).
    Unnamed {
        named: &'a HashSet<String>,
        before: i64,
    },
}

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
            Ok(cwd) => run(&bin, env, &cwd, &servers, Job::Delete(&threads)).await,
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
/// it: a conversation of a1pa's deleted for good takes its thread with it. How many went.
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
    run(&bin, env, &cwd, &servers, Job::Delete(&threads)).await
}

/// Deletes for good the threads a1pa made in the account that `named` does not name, untouched
/// since `before` (seconds since the epoch), through an app server of its own as `delete` does.
/// How many went.
pub(in crate::cli) async fn delete_unnamed(
    bin: PathBuf,
    env: Vec<(OsString, OsString)>,
    servers: Vec<String>,
    named: &HashSet<String>,
    before: i64,
) -> std::io::Result<usize> {
    let cwd = crate::cli::steady("codex").await?;
    run(&bin, env, &cwd, &servers, Job::Unnamed { named, before }).await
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

    /// One request: its result, or the error it answered with.
    async fn ask(&mut self, method: &str, params: Value) -> std::io::Result<Result<Value, Value>> {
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
            let Ok(mut msg) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            // Its answer, never a request of its own that would carry the same id.
            if msg["id"] == json!(id) && msg.get("method").is_none() {
                return Ok(match msg.get_mut("error") {
                    Some(e) => Err(e.take()),
                    None => Ok(msg["result"].take()),
                });
            }
        }
    }

    /// The threads a1pa made that `named` does not name, untouched since `before`: archived or
    /// not, of every kind, read in the account's own list (its database only: no rollout file is
    /// read nor brought in from the shared sessions).
    async fn unnamed(
        &mut self,
        named: &HashSet<String>,
        before: i64,
    ) -> std::io::Result<Vec<String>> {
        // Allocated: the threads that go, collected before any goes (a deletion would move the
        // pages).
        let mut found = Vec::new();
        for archived in [false, true] {
            let mut cursor = Value::Null;
            loop {
                let params = json!({
                    "archived": archived,
                    "cursor": cursor,
                    "limit": PAGE,
                    "sourceKinds": KINDS,
                    "modelProviders": [],
                    "useStateDbOnly": true,
                });
                let mut page = self
                    .ask("thread/list", params)
                    .await?
                    .map_err(|e| std::io::Error::other(format!("thread/list: {e}")))?;
                for t in page["data"].as_array().map_or(&[][..], Vec::as_slice) {
                    if let Some(id) = unnamed(t, named, before) {
                        // Owned: the id outlives its page.
                        found.push(id.to_owned());
                    }
                }
                let next = page["nextCursor"].take();
                // A page that gives the cursor it was asked with would never end.
                if !next.is_string() || next == cursor {
                    break;
                }
                cursor = next;
            }
        }
        Ok(found)
    }
}

/// Thread `t` of a list, if a1pa made it, nothing in `named` names it nor the thread it is a
/// sub-agent of, and it is untouched since `before`.
fn unnamed<'t>(t: &'t Value, named: &HashSet<String>, before: i64) -> Option<&'t str> {
    let id = t["id"].as_str()?;
    let ours = t["originator"].as_str() == Some(ORIGINATOR);
    let old = t["updatedAt"].as_i64().is_some_and(|at| at < before);
    let parent = t["parentThreadId"].as_str();
    (ours && old && !named.contains(id) && parent.is_none_or(|p| !named.contains(p))).then_some(id)
}

/// The app server's run: how many threads it took off.
async fn run(
    bin: &Path,
    env: Vec<(OsString, OsString)>,
    cwd: &Path,
    servers: &[String],
    job: Job<'_>,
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
        "clientInfo": {"name": ORIGINATOR, "title": "a1pa", "version": env!("CARGO_PKG_VERSION")},
        "capabilities": {"experimentalApi": true},
    });
    let mut gone = 0;
    let said = async {
        if let Err(e) = link.ask("initialize", init).await? {
            return Err(std::io::Error::other(format!("initialize: {e}")));
        }
        link.send(json!({"method": "initialized"})).await?;
        // Allocated: the threads found unnamed, once a run (a few hundred at most).
        let found;
        let threads = match job {
            Job::Delete(threads) => threads,
            Job::Unnamed { named, before } => {
                found = link.unnamed(named, before).await?;
                &found[..]
            }
        };
        let mut stays = 0;
        let mut first = None;
        for thread in threads {
            let params = json!({"threadId": thread});
            // Archived first, as `thread/delete` asks; one already archived, or whose rollout
            // is gone, is deleted all the same. Cloned: the same few words for the second
            // request. Its refusal says nothing yet: the deletion's answer tells.
            let _ = link.ask("thread/archive", params.clone()).await?;
            match link.ask("thread/delete", params).await? {
                Ok(_) => gone += 1,
                Err(e) => {
                    stays += 1;
                    first.get_or_insert(e);
                }
            }
        }
        if let Some(e) = first {
            tracing::warn!("codex: {stays} threads stay, the first refused with: {e}");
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
